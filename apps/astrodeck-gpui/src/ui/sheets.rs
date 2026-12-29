//! Full-screen lists and dialogs opened from the player: queue, playlists, add to playlist, and
//! the YouTube Music search and library.
use super::{
    glyphs, kit::*, player::Source, player::Track, pointer::*, scroll::*, text::*, SIDE_INSET,
};
use crate::{settings, spotify, text_input, youtube, Home, NavTooltip};
use astrodeck_spotify::spotify::{
    SpotifyAddPlaylist, SpotifyPlaylist, SpotifyQueueView, TrackPreview,
};
use astrodeck_youtube::YouTubeSearchTrack;
use gpui::{
    div, prelude::*, px, rgb, AnyElement, Context, Div, Entity, Hsla, MouseButton, Pixels, Point,
    RenderImage, ScrollHandle, SharedString, Stateful, Window,
};
use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};
use text_input::{InputEvent, TextInput};

const GREEN: u32 = 0x1db954;
const MUTED: u32 = 0x94a3b8;
const SOFT: u32 = 0xcbd5e1;
const ERROR: u32 = 0xfca5a5;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Sheet {
    Queue,
    Playlists,
    Add(Source),
    Explore,
    Library,
}

/// What a finished action does to the open sheet.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Waiting {
    PlayQueueRow,
    PlayPlaylist,
}

#[derive(Clone)]
struct QueueRow {
    uid: u64,
    track: TrackPreview,
}

struct Drag {
    index: usize,
    start: f32,
    start_scroll: f32,
    pointer: f32,
}

struct Hold {
    id: String,
    at: Point<Pixels>,
    pinned: bool,
}

/// A playlist a song can be added to.
struct AddItem {
    id: String,
    name: String,
    image: Option<String>,
    count: usize,
    contains: bool,
    current: bool,
}

pub struct SheetState {
    pub open: Option<Sheet>,
    waiting: Option<Waiting>,
    scroll: ScrollHandle,

    queue: Option<SpotifyQueueView>,
    rows: Vec<QueueRow>,
    next_uid: u64,
    queue_total: usize,
    queue_more: bool,
    queue_error: Option<String>,
    queue_track: Option<String>,
    busy_row: Option<u64>,
    drag: Option<Drag>,
    shifts: HashMap<u64, Transition>,

    playlists_busy: bool,
    playlists_error: Option<String>,
    playlist_search: Entity<TextInput>,
    playing_playlist: Option<String>,
    hold: Option<Hold>,

    add_search: Entity<TextInput>,
    add_name: Entity<TextInput>,
    add_creating: bool,
    pub add_items: Option<(String, Vec<SpotifyAddPlaylist>)>,
    add_error: Option<String>,
    add_busy: Option<String>,
    member: Option<(String, bool)>,

    discover: &'static str,
    discover_open: bool,
    starting: Option<String>,
    picked: HashMap<String, String>,
    pick_open: Option<String>,
}

const DISCOVER: [(&str, &str); 4] = [
    ("trending", "Trending now"),
    ("popular", "Most popular"),
    ("playlists", "Popular playlists"),
    ("chill", "Chill playlists"),
];

impl SheetState {
    pub fn new(cx: &mut Context<Home>) -> Self {
        let mut input = |placeholder: &str| {
            let input = cx.new(|cx| TextInput::new(placeholder, cx));
            cx.subscribe(&input, |home: &mut Home, input, event, cx| {
                if matches!(event, InputEvent::Submitted) && input == home.ui.sheets.add_name {
                    home.create_from_menu(cx);
                }
                cx.notify();
            })
            .detach();
            input
        };
        Self {
            open: None,
            waiting: None,
            scroll: ScrollHandle::new(),
            queue: None,
            rows: Vec::new(),
            next_uid: 0,
            queue_total: 0,
            queue_more: false,
            queue_error: None,
            queue_track: None,
            busy_row: None,
            drag: None,
            shifts: HashMap::new(),
            playlists_busy: false,
            playlists_error: None,
            playlist_search: input("Search playlists"),
            playing_playlist: None,
            hold: None,
            add_search: input("Find a playlist"),
            add_name: input("Playlist name"),
            add_creating: false,
            add_items: None,
            add_error: None,
            add_busy: None,
            member: None,
            discover: "trending",
            discover_open: false,
            starting: None,
            picked: HashMap::new(),
            pick_open: None,
        }
    }

    pub fn close(&mut self) {
        self.open = None;
        self.drag = None;
        self.hold = None;
        self.waiting = None;
        self.playing_playlist = None;
        self.busy_row = None;
        self.starting = None;
        self.discover_open = false;
        self.pick_open = None;
    }

    /// Whether the playing song is in the playlist it is playing from.
    pub fn membership(&self, track: &Track) -> bool {
        match (&self.member, &track.id) {
            (Some((id, member)), Some(track)) if id == track => *member,
            _ => track.in_playlist,
        }
    }
}

fn plain_error(error: &str) -> String {
    error.trim_start_matches("Error:").trim_start().to_string()
}

/// A text field with the look of a web `<input>`; add size, padding and colors to it.
pub fn field(input: &Entity<TextInput>, cx: &mut Context<Home>) -> Div {
    let focus = input.clone();
    div()
        .flex()
        .items_center()
        .min_w_0()
        .overflow_hidden()
        .font_family("Arial")
        .cursor_text()
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |_, _, window, cx| {
                focus.read(cx).focus(window);
                cx.stop_propagation();
                window.prevent_default();
            }),
        )
        .child(input.clone())
}

fn outline_button(
    id: impl Into<gpui::ElementId>,
    text: &str,
    size: f32,
    weight: f32,
) -> Stateful<Div> {
    div()
        .id(id.into())
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .border_1()
        .border_color(white(0.16))
        .rounded(px(12.))
        .text_color(white(1.))
        .cursor_pointer()
        .child(label(text.to_string()).size(size).weight(weight))
}

impl Home {
    /// A cover from the web, loaded in the background on first use.
    pub fn web_image(&mut self, url: Option<&str>) -> Option<Arc<RenderImage>> {
        let url = url?;
        if let Some(image) = self.spotify_playlist_art.get(url) {
            return Some(image.clone());
        }
        if self.live && self.spotify_playlist_art_requested.insert(url.to_string()) {
            let loader = self
                .spotify_artwork_loader
                .get_or_insert_with(spotify::ArtworkLoader::start);
            let _ = loader.request(url.to_string(), 512);
        }
        None
    }

    pub fn open_sheet(&mut self, sheet: Sheet, window: &mut Window, cx: &mut Context<Self>) {
        let live = self.live;
        let clear = |input: &Entity<TextInput>, cx: &mut Context<Self>| {
            input.update(cx, |input, cx| input.clear(cx));
        };
        self.ui.sheets.close();
        self.ui.sheets.open = Some(sheet);
        self.ui.sheets.scroll = ScrollHandle::new();
        if let Some(focus) = &self.focus {
            window.focus(focus);
        }
        match sheet {
            Sheet::Queue => {
                if live {
                    self.ui.sheets.queue = None;
                    self.ui.sheets.rows.clear();
                    self.ui.sheets.queue_error = None;
                    self.send_spotify(spotify::Command::Queue(0), cx);
                }
            }
            Sheet::Playlists => {
                clear(&self.ui.sheets.playlist_search.clone(), cx);
                self.reload_playlists(cx);
            }
            Sheet::Add(source) => {
                clear(&self.ui.sheets.add_search.clone(), cx);
                clear(&self.ui.sheets.add_name.clone(), cx);
                self.ui.sheets.add_creating = false;
                self.ui.sheets.add_error = None;
                self.ui.sheets.add_busy = None;
                if live {
                    if let (Source::Spotify, Some(track)) = (source, self.track(source).id) {
                        self.send_spotify(spotify::Command::AddPlaylists(track), cx);
                    }
                }
            }
            Sheet::Explore => {
                self.youtube_results.clear();
                self.youtube_message.clear();
                if let Some(input) = self.youtube_search.clone() {
                    clear(&input, cx);
                }
                let empty = self.youtube_library.as_ref().is_some_and(|library| {
                    library.saved_tracks.is_empty() && library.playlists.is_empty()
                });
                if live && empty {
                    self.discover_youtube(self.ui.sheets.discover, cx);
                }
            }
            Sheet::Library => {
                self.youtube_message.clear();
                if live {
                    self.ensure_youtube();
                }
            }
        }
        cx.notify();
    }

    fn close_sheet(&mut self, cx: &mut Context<Self>) {
        self.ui.sheets.close();
        cx.notify();
    }

    fn reload_playlists(&mut self, cx: &mut Context<Self>) {
        if !self.live {
            return;
        }
        self.ui.sheets.playlists_busy = true;
        self.ui.sheets.playlists_error = None;
        self.send_spotify(spotify::Command::Playlists(0), cx);
    }

    /// Fetches the next page of playlists: near the end of the list, or all of them for a search.
    fn more_playlists(&mut self, cx: &mut Context<Self>) {
        let next = self
            .spotify_playlists
            .as_ref()
            .and_then(|page| page.next_offset);
        let Some(next) = next.filter(|_| !self.ui.sheets.playlists_busy && self.live) else {
            return;
        };
        let searching = !self
            .ui
            .sheets
            .playlist_search
            .read(cx)
            .text()
            .trim()
            .is_empty();
        if searching || remaining(&self.ui.sheets.scroll) <= 320.0 {
            self.ui.sheets.playlists_busy = true;
            self.send_spotify(spotify::Command::Playlists(next), cx);
        }
    }

    pub fn playlists_arrived(
        &mut self,
        result: Result<astrodeck_spotify::spotify::SpotifyPlaylistPage, String>,
    ) {
        self.ui.sheets.playlists_busy = false;
        match result {
            Ok(page) => {
                self.ui.sheets.playlists_error = None;
                match &mut self.spotify_playlists {
                    Some(known) if page.offset > 0 => {
                        for item in page.items {
                            if !known.items.iter().any(|playlist| playlist.id == item.id) {
                                known.items.push(item);
                            }
                        }
                        known.total = page.total;
                        known.next_offset = page.next_offset;
                    }
                    known => *known = Some(page),
                }
            }
            Err(error) => {
                if self.spotify_playlists.is_none() || self.ui.sheets.open == Some(Sheet::Playlists)
                {
                    self.ui.sheets.playlists_error = Some(error);
                }
            }
        }
    }

    pub fn queue_arrived(&mut self, result: Result<SpotifyQueueView, String>) {
        let sheets = &mut self.ui.sheets;
        sheets.queue_more = false;
        match result {
            Ok(mut queue) => {
                let tracks = std::mem::take(&mut queue.up_next);
                if queue.offset == 0 {
                    sheets.rows.clear();
                }
                for track in tracks {
                    sheets.next_uid += 1;
                    sheets.rows.push(QueueRow {
                        uid: sheets.next_uid,
                        track,
                    });
                }
                sheets.queue_total = queue.total as usize;
                if queue.offset == 0 || sheets.queue.is_none() {
                    sheets.queue_track = queue.current.as_ref().map(|track| track.item_id.clone());
                    sheets.queue = Some(queue);
                }
                sheets.queue_error = None;
            }
            Err(error) => sheets.queue_error = Some(plain_error(&error)),
        }
    }

    pub fn add_playlists_arrived(
        &mut self,
        track: String,
        result: Result<Vec<SpotifyAddPlaylist>, String>,
    ) {
        let sheets = &mut self.ui.sheets;
        sheets.add_busy = None;
        match result {
            Ok(items) => {
                let member = items
                    .iter()
                    .any(|item| item.is_current && item.contains_track);
                sheets.member = Some((track.clone(), member));
                sheets.add_items = Some((track, items));
                sheets.add_error = None;
                sheets.add_creating = false;
            }
            Err(error) => sheets.add_error = Some(plain_error(&error)),
        }
    }

    /// An action of the open sheet finished.
    pub fn sheet_action_done(&mut self, result: &Result<(), String>, cx: &mut Context<Self>) {
        match self.ui.sheets.waiting.take() {
            Some(Waiting::PlayQueueRow) => {
                self.ui.sheets.busy_row = None;
                if let Err(error) = result {
                    self.ui.sheets.queue_error = Some(plain_error(error));
                }
            }
            Some(Waiting::PlayPlaylist) => {
                self.ui.sheets.playing_playlist = None;
                match result {
                    Ok(()) => self.close_sheet(cx),
                    Err(error) => self.ui.sheets.playlists_error = Some(error.clone()),
                }
            }
            None => {
                if let (Some(Sheet::Queue), Err(error)) = (self.ui.sheets.open, result) {
                    self.ui.sheets.queue_error = Some(plain_error(error));
                }
            }
        }
    }

    /// A YouTube Music action of the open sheet finished.
    pub fn youtube_action_done(&mut self, result: &Result<(), String>, cx: &mut Context<Self>) {
        self.ui.sheets.add_busy = None;
        if let Err(error) = result {
            self.ui.sheets.add_error = Some(plain_error(error));
        }
        if self.ui.sheets.starting.take().is_some() && result.is_ok() {
            self.close_sheet(cx);
        }
    }

    pub fn sheet_view(
        &mut self,
        view: View,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        // The playlist lists are looked up ahead of time, so the menu opens without waiting.
        if self.page == crate::Page::Spotify && self.live {
            let track = self.track(Source::Spotify).id;
            let known = self.ui.sheets.add_items.as_ref().map(|(id, _)| id.clone());
            if let Some(track) = track.filter(|track| known.as_ref() != Some(track)) {
                self.ui.sheets.add_items = Some((track.clone(), Vec::new()));
                self.send_spotify(spotify::Command::AddPlaylists(track), cx);
            }
        }
        Some(match self.ui.sheets.open? {
            Sheet::Queue => self.queue_sheet(view, window, cx),
            Sheet::Playlists => self.playlist_sheet(view, cx),
            Sheet::Add(source) => self.add_sheet(source, view, cx),
            Sheet::Explore => self.explore_sheet(view, cx),
            Sheet::Library => self.library_sheet(view, cx),
        })
    }

    fn list_sheet(
        &self,
        title: &str,
        subtitle: String,
        gap: f32,
        view: View,
        cx: &mut Context<Self>,
    ) -> Div {
        div()
            .absolute()
            .inset_0()
            .occlude()
            .flex()
            .flex_col()
            .gap(px(gap))
            .pt(px(28.))
            .pr(px(32.))
            .pb(px(28.))
            .pl(px(SIDE_INSET + 12.))
            .bg(rgb(0x141414))
            .text_color(rgb(0xf8fafc))
            .overflow_hidden()
            .child(radial("sheet-glow", GREEN, 0.12, |w, h| {
                let reach = ((w * 0.9).powi(2) + h * h).sqrt() * 0.32;
                (w * 0.1, 0.0, reach, reach)
            }))
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_start()
                    .justify_between()
                    .gap(px(16.))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .min_w_0()
                            .child(
                                txt(title.to_string())
                                    .size(view.fluid(1.8, 3., 2.7))
                                    .weight(700.)
                                    .leading(1.1),
                            )
                            .child(
                                div()
                                    .mt(px(4.))
                                    .child(para(subtitle).size(rem(1.)).color(rgb(SOFT))),
                            ),
                    )
                    .child(
                        outline_button("sheet-close", "Close", rem(1.), 650.)
                            .h(px(52.))
                            .px(px(18.))
                            .on_click(cx.listener(|home, _, _, cx| home.close_sheet(cx))),
                    ),
            )
    }

    fn square_art(
        &self,
        image: Option<Arc<RenderImage>>,
        size: f32,
        radius: f32,
        back: u32,
        note: &str,
    ) -> Div {
        match image {
            Some(image) => cover(&image, radius).size(px(size)).flex_none(),
            None => div()
                .size(px(size))
                .flex_none()
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(radius))
                .bg(rgb(back))
                .child(flat(note.to_string()).color(rgb(MUTED))),
        }
    }

    // ---- Queue ----

    fn load_more_queue(&mut self, cx: &mut Context<Self>) {
        let sheets = &mut self.ui.sheets;
        if sheets.queue_more || sheets.queue.is_none() || sheets.rows.len() >= sheets.queue_total {
            return;
        }
        sheets.queue_more = true;
        let offset = sheets.rows.len() as u32;
        self.send_spotify(spotify::Command::Queue(offset), cx);
    }

    fn drop_index(&self) -> Option<(usize, usize, f32)> {
        const PITCH: f32 = 84.0;
        let sheets = &self.ui.sheets;
        let drag = sheets.drag.as_ref()?;
        let scrolled = -f32::from(sheets.scroll.offset().y) - drag.start_scroll;
        let offset = drag.pointer - drag.start + scrolled;
        let target = drag.index as i64 + (offset / PITCH).round() as i64;
        let last = sheets.rows.len().saturating_sub(1) as i64;
        Some((drag.index, target.clamp(0, last) as usize, offset))
    }

    fn end_drag(&mut self, cx: &mut Context<Self>) {
        let moved = self.drop_index();
        self.ui.sheets.drag = None;
        self.ui.sheets.shifts.clear();
        if let Some((from, to, _)) = moved.filter(|(from, to, _)| from != to) {
            let row = self.ui.sheets.rows.remove(from);
            let id = row.track.item_id.clone();
            self.ui.sheets.rows.insert(to, row);
            self.send_spotify(spotify::Command::QueueMove(from, to, id, 0), cx);
        }
        cx.notify();
    }

    fn queue_copy(name: &str, artist: Option<&str>, arial: bool, color: Hsla) -> Div {
        let family = if arial { "Arial" } else { "Segoe UI" };
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .gap(px(4.))
            .child(
                txt(name.to_string())
                    .family(family)
                    .size(rem(1.08))
                    .weight(700.)
                    .color(color),
            )
            .child(
                txt(artist.unwrap_or("").to_string())
                    .family(family)
                    .size(rem(0.95))
                    .color(rgb(MUTED)),
            )
    }

    fn queue_sheet(
        &mut self,
        view: View,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        // A new track moves the queue along, so show it again.
        let playing = self.track(Source::Spotify).id;
        let sheets = &self.ui.sheets;
        if self.live
            && sheets.queue.is_some()
            && sheets.drag.is_none()
            && playing.is_some()
            && playing != sheets.queue_track
        {
            self.ui.sheets.queue_track = playing;
            self.send_spotify(spotify::Command::Queue(0), cx);
        }
        // Holding a dragged row near the top or bottom edge scrolls the list under it.
        if let Some(drag) = &self.ui.sheets.drag {
            let handle = &self.ui.sheets.scroll;
            let (top, bottom) = (
                f32::from(handle.bounds().top()),
                f32::from(handle.bounds().bottom()),
            );
            let step = if drag.pointer < top + 72.0 {
                14.0
            } else if drag.pointer > bottom - 72.0 {
                -14.0
            } else {
                0.0
            };
            let now = f32::from(handle.offset().y);
            let next = (now + step).clamp(-f32::from(handle.max_offset().height), 0.0);
            if next != now {
                handle.set_offset(gpui::point(px(0.), px(next)));
            }
            window.request_animation_frame();
        } else if overflows(&self.ui.sheets.scroll) && remaining(&self.ui.sheets.scroll) <= 320.0 {
            self.load_more_queue(cx);
        }

        let (queue, total) = (self.ui.sheets.queue.clone(), self.ui.sheets.queue_total);
        let editable = queue.as_ref().is_some_and(|queue| queue.editable);
        let mut subtitle = match queue.as_ref().and_then(|queue| queue.context_name.clone()) {
            Some(name) => format!("Playing from {name}"),
            None if total > 0 => {
                format!("{total} track{} up next", if total == 1 { "" } else { "s" })
            }
            None => "What plays next".into(),
        };
        if editable && self.ui.sheets.rows.len() > 1 {
            subtitle.push_str(" · Drag a track by its handle to move it");
        }
        let status = |text: String, color: u32| para(text).color(rgb(color));
        let mut sheet = self.list_sheet("Queue", subtitle, 16., view, cx);
        if let Some(message) = queue.as_ref().and_then(|queue| queue.message.clone()) {
            sheet = sheet.child(status(message, SOFT));
        }
        if let Some(error) = self.ui.sheets.queue_error.clone() {
            sheet = sheet.child(status(error, ERROR));
        }
        let Some(queue) = queue else {
            if self.ui.sheets.queue_error.is_none() {
                sheet = sheet.child(status("Loading the queue…".into(), SOFT));
            }
            return sheet.into_any_element();
        };

        let section = |text: String| {
            div().flex_none().mt(px(12.)).mb(px(2.)).child(
                txt(text.to_uppercase())
                    .size(rem(0.95))
                    .weight(700.)
                    .spacing(0.04)
                    .color(rgb(MUTED)),
            )
        };
        let mut list = div()
            .id("queue-list")
            .flex()
            .flex_col()
            .gap(px(8.))
            .pr(px(16.))
            .pb(px(20.));
        if let Some(current) = &queue.current {
            let art = self.web_image(current.cover_art_url.as_deref());
            list = list.child(section("Now playing".into())).child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(px(14.))
                    .min_h(px(76.))
                    .p(px(8.))
                    .pr(px(16.))
                    .border_1()
                    .border_color(alpha(GREEN, 0.6))
                    .rounded(px(14.))
                    .bg(rgb(0x1c1c1c))
                    .child(self.square_art(art, 56., 8., 0x2a2a2a, "♪"))
                    .child(Self::queue_copy(
                        &current.track_name,
                        current.artist_name.as_deref(),
                        false,
                        rgb(0x1ed760).into(),
                    ))
                    .children(
                        current
                            .duration_ms
                            .map(|ms| flat(clock_time(ms)).size(rem(0.95)).color(rgb(MUTED))),
                    ),
            );
        }
        list = list.child(section(if total > 0 {
            format!("Next up · {total}")
        } else {
            "Next up".into()
        }));
        if self.ui.sheets.rows.is_empty() {
            list = list.child(status("Nothing is queued after this track.".into(), SOFT));
        }
        let dragging = self.drop_index();
        for (index, row) in self.ui.sheets.rows.clone().into_iter().enumerate() {
            let held = dragging.is_some_and(|(from, ..)| from == index);
            let shift = match dragging {
                Some((_, _, offset)) if held => offset,
                Some((from, to, _)) => {
                    let target = if from < index && index <= to {
                        -84.0
                    } else if to <= index && index < from {
                        84.0
                    } else {
                        0.0
                    };
                    let shift = self
                        .ui
                        .sheets
                        .shifts
                        .entry(row.uid)
                        .or_insert(Transition::new(0.0));
                    shift.set(target, Duration::from_millis(160));
                    shift.value()
                }
                None => 0.0,
            };
            let art = self.web_image(row.track.cover_art_url.as_deref());
            list = list.child(self.queue_row(index, row, art, editable, held, shift, cx));
        }
        if self.ui.sheets.queue_more {
            list = list.child(
                div().flex_none().mt(px(8.)).mb(px(4.)).p(px(18.)).child(
                    para("Loading more tracks…")
                        .weight(650.)
                        .center()
                        .color(rgb(SOFT)),
                ),
            );
        } else if self.ui.sheets.rows.len() < total {
            let left = total - self.ui.sheets.rows.len();
            list = list.child(
                div()
                    .flex()
                    .flex_none()
                    .justify_center()
                    .mt(px(8.))
                    .mb(px(4.))
                    .child(
                        outline_button(
                            "queue-more",
                            &format!("Show more ({left} more)"),
                            rem(1.),
                            650.,
                        )
                        .h(px(52.))
                        .px(px(18.))
                        .on_click(cx.listener(|home, _, _, cx| home.load_more_queue(cx))),
                    ),
            );
        }
        let handle = self.ui.sheets.scroll.clone();
        sheet
            .child(scroller("queue-bar", &handle, Bar::dark(), list, cx).flex_1())
            .child(pointer_area(cx, |home, pointer, _, cx| {
                if let Some(drag) = &mut home.ui.sheets.drag {
                    match pointer.phase {
                        Phase::Move => {
                            drag.pointer = pointer.at.y.into();
                            cx.notify();
                        }
                        Phase::Up => home.end_drag(cx),
                        Phase::Down => {}
                    }
                }
            }))
            .into_any_element()
    }

    #[allow(clippy::too_many_arguments)]
    fn queue_row(
        &self,
        index: usize,
        row: QueueRow,
        art: Option<Arc<RenderImage>>,
        editable: bool,
        held: bool,
        shift: f32,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let sheets = &self.ui.sheets;
        let busy = sheets.busy_row;
        let tool = |id: (&'static str, usize), svg: &'static str, title: &'static str| {
            div()
                .id(id)
                .flex()
                .flex_none()
                .items_center()
                .justify_center()
                .w(px(56.))
                .h(px(64.))
                .rounded(px(12.))
                .text_color(rgb(if held { 0x1ed760 } else { MUTED }))
                .hover(|style| style.text_color(white(1.)).bg(white(0.06)))
                .tooltip(move |_, cx| cx.new(|_| NavTooltip(title.into())).into())
                .child(icon(svg, 26.))
        };
        let time = if busy == Some(row.uid) {
            "Starting…".to_string()
        } else {
            row.track.duration_ms.map(clock_time).unwrap_or_default()
        };
        let playable = editable && busy.is_none();
        let id = row.track.item_id.clone();
        let uid = row.uid;
        let view = div()
            .relative()
            .top(px(shift))
            .flex()
            .flex_none()
            .items_center()
            .gap(px(6.))
            .h(px(76.))
            .border_1()
            .rounded(px(14.))
            .border_color(if held { alpha(GREEN, 0.8) } else { white(0.08) })
            .bg(rgb(if held { 0x2a2a2a } else { 0x1c1c1c }))
            .when(held, |row| row.shadow(vec![shadow(14., 30., black(0.5))]))
            .when(editable, |view| {
                view.child(
                    tool(("queue-handle", index), glyphs::DRAG, "Drag to move")
                        .cursor_grab()
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |home, event: &gpui::MouseDownEvent, _, cx| {
                                let y = f32::from(event.position.y);
                                home.ui.sheets.shifts.clear();
                                home.ui.sheets.drag = Some(Drag {
                                    index,
                                    start: y,
                                    pointer: y,
                                    start_scroll: -f32::from(home.ui.sheets.scroll.offset().y),
                                });
                                cx.notify();
                            }),
                        ),
                )
            })
            .child(
                div()
                    .id(("queue-track", index))
                    .flex()
                    .flex_1()
                    .items_center()
                    .gap(px(14.))
                    .min_w_0()
                    .min_h(px(64.))
                    .px(px(8.))
                    .py(px(6.))
                    .rounded(px(12.))
                    .when(playable, |track| {
                        track
                            .cursor_pointer()
                            .hover(|style| style.bg(white(0.05)))
                            .on_click(cx.listener(move |home, _, _, cx| {
                                home.ui.sheets.busy_row = Some(uid);
                                home.ui.sheets.waiting = Some(Waiting::PlayQueueRow);
                                home.send_spotify(
                                    spotify::Command::QueuePlay(index, id.clone(), 0),
                                    cx,
                                );
                            }))
                    })
                    .when(editable, |track| {
                        track.tooltip(|_, cx| {
                            cx.new(|_| NavTooltip("Play this track now".into())).into()
                        })
                    })
                    .child(self.square_art(art, 56., 8., 0x2a2a2a, "♪"))
                    .child(Self::queue_copy(
                        &row.track.track_name,
                        row.track.artist_name.as_deref(),
                        true,
                        rgb(0xf8fafc).into(),
                    ))
                    .child(flat(time).family("Arial").size(rem(0.95)).color(rgb(MUTED))),
            )
            .when(editable, |view| {
                let id = row.track.item_id.clone();
                view.child(
                    tool(("queue-remove", index), glyphs::CLOSE, "Remove from queue")
                        .cursor_pointer()
                        .on_click(cx.listener(move |home, _, _, cx| {
                            let sheets = &mut home.ui.sheets;
                            sheets.rows.retain(|row| row.uid != uid);
                            sheets.queue_total = sheets.queue_total.saturating_sub(1);
                            home.send_spotify(
                                spotify::Command::QueueRemove(index, id.clone(), 0),
                                cx,
                            );
                        })),
                )
            });
        if held {
            gpui::deferred(view).into_any_element()
        } else {
            view.into_any_element()
        }
    }

    // ---- Playlists ----

    fn toggle_pin(&mut self, id: &str, cx: &mut Context<Self>) {
        let pinned = !self
            .preferences
            .pinned_playlists
            .iter()
            .any(|pin| pin == id);
        self.save_setting(
            settings::Change::PinPlaylist {
                id: id.to_string(),
                pinned,
            },
            cx,
        );
    }

    fn playlist_sheet(&mut self, view: View, cx: &mut Context<Self>) -> AnyElement {
        self.more_playlists(cx);
        let total = self.spotify_playlists.as_ref().map_or(0, |page| page.total);
        let query = self
            .ui
            .sheets
            .playlist_search
            .read(cx)
            .text()
            .trim()
            .to_lowercase();
        let playlists: Vec<SpotifyPlaylist> = self
            .spotify_playlists
            .iter()
            .flat_map(|page| &page.items)
            .filter(|playlist| {
                query.is_empty()
                    || playlist.name.to_lowercase().contains(&query)
                    || playlist
                        .owner_name
                        .as_ref()
                        .is_some_and(|owner| owner.to_lowercase().contains(&query))
            })
            .cloned()
            .collect();
        let count = if total > 0 {
            format!("{total} playlist{}", if total == 1 { "" } else { "s" })
        } else {
            "Choose a playlist to play".into()
        };
        let known = self.spotify_playlists.is_some();
        let busy = self.ui.sheets.playlists_busy;
        let error = self.ui.sheets.playlists_error.clone();
        let search = self.ui.sheets.playlist_search.clone();
        let status = |text: String, color: u32| {
            div()
                .flex_none()
                .mt(px(12.))
                .child(para(text).color(rgb(color)))
        };
        let sheet = self
            .list_sheet(
                "Playlists",
                format!("{count} · Press and hold a playlist to pin it"),
                20.,
                view,
                cx,
            )
            .child(
                field(&search, cx)
                    .flex_none()
                    .h(px(56.))
                    .px(px(16.))
                    .border_1()
                    .border_color(white(0.14))
                    .rounded(px(14.))
                    .bg(rgb(0x0d0d0d))
                    .text_color(white(1.))
                    .text_size(px(rem(1.1))),
            );
        if !known && error.is_none() {
            let text = "Loading playlists… Spotify may need a few seconds right after sign-in.";
            return sheet.child(status(text.into(), SOFT)).into_any_element();
        }
        if let (false, Some(error)) = (known, error.clone()) {
            return sheet
                .child(status(error, ERROR))
                .child(
                    outline_button("playlists-retry", "Try again", rem(1.), 650.)
                        .h(px(52.))
                        .px(px(18.))
                        .on_click(cx.listener(|home, _, _, cx| home.reload_playlists(cx))),
                )
                .into_any_element();
        }
        if playlists.is_empty() {
            let text = if busy && !query.is_empty() {
                "Searching all playlists…"
            } else {
                "No playlists match that search."
            };
            return sheet.child(status(text.into(), SOFT)).into_any_element();
        }
        let bar = if overflows(&self.ui.sheets.scroll) {
            15.0
        } else {
            0.0
        };
        let width = view.w - (SIDE_INSET + 12.0) - 32.0 - bar - 16.0;
        let columns = (((width + 18.0) / 238.0).floor()).max(1.0);
        let card = (width - (columns - 1.0) * 18.0) / columns;
        let current = self.track(Source::Spotify).playlist;
        let mut grid = div().grid().grid_cols(columns as u16).gap(px(18.));
        for (index, playlist) in playlists.into_iter().enumerate() {
            let playing = current.as_ref() == Some(&playlist.id);
            grid = grid.child(self.playlist_card(index, playlist, card, playing, cx));
        }
        let mut list = div()
            .id("playlist-list")
            .pr(px(16.))
            .pb(px(20.))
            .child(grid);
        if busy && known {
            let text = if query.is_empty() {
                "Loading more playlists…"
            } else {
                "Searching all playlists…"
            };
            let more = self
                .spotify_playlists
                .as_ref()
                .is_some_and(|page| page.next_offset.is_some());
            if more {
                list = list.child(
                    div()
                        .mt(px(26.))
                        .mb(px(4.))
                        .p(px(18.))
                        .child(para(text).weight(650.).center().color(rgb(SOFT))),
                );
            }
        }
        let handle = self.ui.sheets.scroll.clone();
        sheet
            .children(error.map(|error| status(error, ERROR)))
            .child(scroller("playlist-bar", &handle, Bar::dark(), list, cx).flex_1())
            .into_any_element()
    }

    fn playlist_card(
        &mut self,
        index: usize,
        playlist: SpotifyPlaylist,
        width: f32,
        playing: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let art = self.web_image(playlist.image_url.as_deref());
        let size = width - 26.0;
        let starting = self.ui.sheets.playing_playlist.as_ref() == Some(&playlist.id);
        let pinned = self.preferences.pinned_playlists.contains(&playlist.id);
        let (hold_id, click_id, uri, pin_id) = (
            playlist.id.clone(),
            playlist.id.clone(),
            playlist.uri.clone(),
            playlist.id.clone(),
        );
        let right_id = playlist.id.clone();
        let owner = playlist
            .owner_name
            .as_ref()
            .map_or(String::new(), |owner| format!("{owner} · "));
        let plural = if playlist.track_count == 1 { "" } else { "s" };
        div()
            .relative()
            .flex()
            .min_w_0()
            .child(
                div()
                    .id(("playlist", index))
                    .relative()
                    .flex()
                    .flex_col()
                    .w_full()
                    .min_h(px(300.))
                    .p(px(12.))
                    .border_1()
                    .border_color(if playing {
                        alpha(GREEN, 0.8)
                    } else {
                        white(0.08)
                    })
                    .rounded(px(16.))
                    .bg(rgb(0x1c1c1c))
                    .when(playing, |card| {
                        card.shadow(vec![spread(0., 0., 2., alpha(GREEN, 0.16))])
                    })
                    .when(!starting, |card| {
                        card.cursor_pointer()
                            .hover(|style| style.bg(rgb(0x262626)).border_color(white(0.18)))
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(move |home, event: &gpui::MouseDownEvent, _, cx| {
                                    home.start_hold(hold_id.clone(), event.position, cx);
                                }),
                            )
                            .on_mouse_down(
                                MouseButton::Right,
                                cx.listener(move |home, _, _, cx| home.toggle_pin(&right_id, cx)),
                            )
                            .on_click(cx.listener(move |home, _, _, cx| {
                                // The press that just pinned a playlist must not also start it.
                                if home.ui.sheets.hold.take().is_some_and(|hold| hold.pinned) {
                                    return;
                                }
                                home.ui.sheets.playing_playlist = Some(click_id.clone());
                                home.ui.sheets.waiting = Some(Waiting::PlayPlaylist);
                                home.send_spotify(spotify::Command::PlayPlaylist(uri.clone()), cx);
                            }))
                    })
                    .child(
                        div()
                            .relative()
                            .flex_none()
                            .size(px(size))
                            .mb(px(14.))
                            .child(match art {
                                Some(image) => cover(&image, 12.).size_full(),
                                None => div()
                                    .size_full()
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .rounded(px(12.))
                                    .bg(rgb(0x2a2a2a))
                                    .child(label("♪").size(rem(1.3)).color(rgb(MUTED))),
                            })
                            .when(playing, |art| {
                                let bar = |height: f32| {
                                    div()
                                        .w(px(2.))
                                        .h(px(height))
                                        .rounded(px(1.))
                                        .bg(rgb(0x071b0d))
                                };
                                art.child(
                                    div()
                                        .absolute()
                                        .right(px(10.))
                                        .bottom(px(10.))
                                        .flex()
                                        .items_center()
                                        .gap(px(7.))
                                        .h(px(32.))
                                        .px(px(10.))
                                        .rounded_full()
                                        .bg(rgb(GREEN))
                                        .child(
                                            div()
                                                .flex()
                                                .items_end()
                                                .gap(px(2.))
                                                .h(px(13.))
                                                .child(bar(8.))
                                                .child(bar(13.))
                                                .child(bar(10.)),
                                        )
                                        .child(
                                            label("Now playing")
                                                .size(rem(0.8))
                                                .weight(800.)
                                                .color(rgb(0x071b0d)),
                                        ),
                                )
                            }),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .flex_grow()
                            .gap(px(8.))
                            .min_w_0()
                            .min_h(px(3.8 * 13.333))
                            .child(
                                para(playlist.name.clone())
                                    .family("Arial")
                                    .clamp(2)
                                    .size(rem(1.15))
                                    .weight(700.)
                                    .leading(1.25),
                            )
                            .child(
                                label(format!("{owner}{} track{plural}", playlist.track_count))
                                    .size(rem(0.95))
                                    .color(rgb(MUTED)),
                            ),
                    )
                    .when(starting, |card| {
                        card.child(
                            div().flex().mt(px(14.)).child(
                                div()
                                    .min_w(px(72.))
                                    .px(px(14.))
                                    .py(px(10.))
                                    .rounded(px(10.))
                                    .bg(alpha(0x22c55e, 0.1))
                                    .child(
                                        label("Starting…")
                                            .weight(700.)
                                            .size(13.333)
                                            .center()
                                            .color(rgb(0x22c55e)),
                                    ),
                            ),
                        )
                    }),
            )
            .when(pinned, |card| {
                card.child(
                    div()
                        .id(("playlist-pin", index))
                        .absolute()
                        .top(px(20.))
                        .left(px(20.))
                        .size(px(46.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded_full()
                        .bg(rgb(GREEN))
                        .cursor_pointer()
                        .occlude()
                        .tooltip(|_, cx| cx.new(|_| NavTooltip("Unpin".into())).into())
                        .on_click(cx.listener(move |home, _, _, cx| home.toggle_pin(&pin_id, cx)))
                        .child(
                            icon(glyphs::PIN, 24.)
                                .color(rgb(0x04130a))
                                .turned(35. / 360.),
                        ),
                )
            })
            .into_any_element()
    }

    /// Pressing and holding a card for 0.6 s pins the playlist.
    fn start_hold(&mut self, id: String, at: Point<Pixels>, cx: &mut Context<Self>) {
        self.ui.sheets.hold = Some(Hold {
            id: id.clone(),
            at,
            pinned: false,
        });
        let started = Instant::now();
        cx.spawn(async move |home, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(600))
                .await;
            let _ = home.update(cx, |home, cx| {
                let pressed = PRESSED.load(std::sync::atomic::Ordering::Relaxed);
                let Some(hold) = &mut home.ui.sheets.hold else {
                    return;
                };
                if hold.id == id
                    && !hold.pinned
                    && pressed
                    && started.elapsed() < Duration::from_secs(2)
                {
                    hold.pinned = true;
                    home.toggle_pin(&id, cx);
                }
            });
        })
        .detach();
    }

    /// Moving the pointer means scrolling or dragging, not holding.
    pub fn hold_moved(&mut self, at: Point<Pixels>) {
        let limit = px(12.);
        if self.ui.sheets.hold.as_ref().is_some_and(|hold| {
            !hold.pinned && ((hold.at.x - at.x).abs() > limit || (hold.at.y - at.y).abs() > limit)
        }) {
            self.ui.sheets.hold = None;
        }
    }

    // ---- Add to playlist ----

    fn add_choices(&self, source: Source, track: Option<&str>) -> Option<Vec<AddItem>> {
        match source {
            Source::Spotify => {
                let (_, items) = self
                    .ui
                    .sheets
                    .add_items
                    .as_ref()
                    .filter(|(id, _)| Some(id.as_str()) == track)?;
                Some(
                    items
                        .iter()
                        .map(|item| AddItem {
                            id: item.id.clone(),
                            name: item.name.clone(),
                            image: item.image_url.clone(),
                            count: item.track_count as usize,
                            contains: item.contains_track,
                            current: item.is_current,
                        })
                        .collect(),
                )
            }
            _ => {
                let current = self.track(source).playlist;
                let mut items: Vec<_> = self
                    .youtube_library
                    .as_ref()?
                    .playlists
                    .iter()
                    .map(|playlist| AddItem {
                        id: playlist.id.clone(),
                        name: playlist.name.clone(),
                        image: None,
                        count: playlist.track_ids.len(),
                        contains: track
                            .is_some_and(|track| playlist.track_ids.iter().any(|id| id == track)),
                        current: current.as_ref() == Some(&playlist.id),
                    })
                    .collect();
                items.sort_by_key(|item| (!item.current, !item.contains));
                Some(items)
            }
        }
    }

    fn youtube_current(&self) -> Option<YouTubeSearchTrack> {
        let status = self.youtube_status.as_ref()?;
        Some(YouTubeSearchTrack {
            video_id: status.current_item_id.clone()?,
            title: status.current_track_name.clone().unwrap_or_default(),
            artist_name: status.current_artist_name.clone().unwrap_or_default(),
            album_name: status.current_album_name.clone(),
            cover_art_url: status.current_cover_art_url.clone(),
            duration_ms: status.duration_ms,
        })
    }

    fn toggle_membership(
        &mut self,
        source: Source,
        playlist: String,
        add: bool,
        cx: &mut Context<Self>,
    ) {
        let Some(track) = self.track(source).id else {
            return;
        };
        if self.ui.sheets.add_busy.is_some() {
            return;
        }
        self.ui.sheets.add_busy = Some(playlist.clone());
        self.ui.sheets.add_error = None;
        match source {
            Source::Spotify => {
                self.send_spotify(spotify::Command::SetPlaylistTrack(playlist, track, add), cx)
            }
            _ if add => {
                if let Some(current) = self.youtube_current() {
                    self.send_youtube(youtube::Command::AddToPlaylist(playlist, current), cx);
                }
            }
            _ => self.send_youtube(youtube::Command::RemoveFromPlaylist(playlist, track), cx),
        }
    }

    fn create_from_menu(&mut self, cx: &mut Context<Self>) {
        let name = self.ui.sheets.add_name.read(cx).text().trim().to_string();
        let Some(Sheet::Add(source)) = self.ui.sheets.open else {
            return;
        };
        if name.is_empty() || self.ui.sheets.add_busy.is_some() {
            return;
        }
        self.ui.sheets.add_busy = Some("new".into());
        self.ui.sheets.add_error = None;
        match source {
            Source::Spotify => {
                let track = self.track(source).id;
                self.send_spotify(spotify::Command::CreatePlaylistWith(name, track), cx);
            }
            _ => {
                let track = self.youtube_current();
                self.send_youtube(youtube::Command::CreatePlaylistWith(name, track), cx);
                self.ui.sheets.add_creating = false;
            }
        }
        let input = self.ui.sheets.add_name.clone();
        input.update(cx, |input, cx| input.clear(cx));
    }

    fn add_sheet(&mut self, source: Source, view: View, cx: &mut Context<Self>) -> AnyElement {
        let track = self.track(source).id;
        let choices = self.add_choices(source, track.as_deref());
        let waiting = choices.is_none();
        let choices = choices.unwrap_or_default();
        let query = self
            .ui
            .sheets
            .add_search
            .read(cx)
            .text()
            .trim()
            .to_lowercase();
        let (saved, rest): (Vec<_>, Vec<_>) = choices
            .into_iter()
            .filter(|item| query.is_empty() || item.name.to_lowercase().contains(&query))
            .partition(|item| item.contains);
        let error = self.ui.sheets.add_error.clone();
        let empty = saved.is_empty() && rest.is_empty();
        let (search, name) = (
            self.ui.sheets.add_search.clone(),
            self.ui.sheets.add_name.clone(),
        );
        let input = |input: &Entity<TextInput>, cx: &mut Context<Self>| {
            field(input, cx)
                .h(px(52.))
                .px(px(16.))
                .border_1()
                .border_color(white(0.12))
                .rounded_full()
                .bg(rgb(0x2a2a2a))
                .text_color(white(1.))
                .text_size(px(rem(1.05)))
        };
        let width = (view.w - 36.0).min(900.0);
        let inner = width - 36.0;
        let mut sheet = div()
            .id("add-sheet")
            .w(px(width))
            .max_h(px((view.h * 0.94).min(840.)))
            .flex()
            .flex_col()
            .gap(px(14.))
            .pt(px(20.))
            .px(px(18.))
            .pb(px(18.))
            .overflow_hidden()
            .rounded(px(22.))
            .bg(rgb(0x121212))
            .text_color(white(1.))
            .shadow(vec![shadow(18., 60., black(0.45))])
            .occlude()
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .justify_between()
                    .gap(px(12.))
                    .child(txt("Add to playlist").size(rem(1.35)).weight(700.))
                    .child(
                        outline_button("add-close", "Close", 13.333, 700.)
                            .h(px(44.))
                            .px(px(14.))
                            .on_click(cx.listener(|home, _, _, cx| home.close_sheet(cx))),
                    ),
            )
            .child(input(&search, cx).flex_none().w_full())
            .child(if self.ui.sheets.add_creating {
                div()
                    .flex()
                    .flex_none()
                    .gap(px(10.))
                    .child(input(&name, cx).flex_1())
                    .child(
                        div()
                            .id("add-create")
                            .flex()
                            .items_center()
                            .h(px(52.))
                            .px(px(14.))
                            .border_1()
                            .border_color(rgb(GREEN))
                            .rounded(px(12.))
                            .bg(rgb(GREEN))
                            .cursor_pointer()
                            .child(
                                label("Create")
                                    .size(13.333)
                                    .weight(700.)
                                    .color(rgb(0x071b0d)),
                            )
                            .on_click(cx.listener(|home, _, _, cx| home.create_from_menu(cx))),
                    )
                    .into_any_element()
            } else {
                div()
                    .id("add-new")
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(px(14.))
                    .min_h(px(64.))
                    .px(px(8.))
                    .py(px(10.))
                    .rounded(px(12.))
                    .cursor_pointer()
                    .hover(|style| style.bg(rgb(0x1a1a1a)))
                    .on_click(cx.listener(|home, _, window, cx| {
                        home.ui.sheets.add_creating = true;
                        home.ui.sheets.add_name.read(cx).focus(window);
                        cx.notify();
                    }))
                    .child(
                        div()
                            .size(px(48.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded(px(10.))
                            .bg(rgb(0x2a2a2a))
                            .child(label("+").size(rem(1.8)).weight(750.).leading(1.)),
                    )
                    .child(label("New playlist").size(rem(1.05)).weight(750.))
                    .into_any_element()
            });
        let status = |text: String, color: u32| {
            div()
                .flex_none()
                .mt(px(8.))
                .child(para(text).color(rgb(color)))
        };
        if waiting && error.is_none() {
            sheet = sheet.child(status("Loading your playlists…".into(), SOFT));
        } else if let (true, Some(error)) = (empty, error.clone()) {
            sheet = sheet.child(status(error, ERROR));
        } else if empty {
            sheet = sheet.child(status(
                "No playlists yet. Create one to save this song.".into(),
                SOFT,
            ));
        } else {
            let heading = |text: &str| {
                div().flex_none().child(
                    txt(text.to_uppercase())
                        .size(rem(0.82))
                        .weight(800.)
                        .spacing(0.06)
                        .color(rgb(0xb3b3b3)),
                )
            };
            let bar = if overflows(&self.ui.sheets.scroll) {
                15.0
            } else {
                0.0
            };
            let room = inner - 8.0 - bar;
            let columns = ((room + 14.0) / 354.0).floor().max(1.0) as u16;
            let title = if saved.is_empty() {
                "Playlists"
            } else {
                "Your playlists"
            };
            let mut list = div()
                .id("add-list")
                .flex()
                .flex_col()
                .gap(px(12.))
                .pr(px(8.));
            list = list.children(error.map(|error| status(error, ERROR)));
            for (heading_text, items) in [("Saved in", saved), (title, rest)] {
                if items.is_empty() {
                    continue;
                }
                let mut grid = div()
                    .flex_none()
                    .grid()
                    .grid_cols(columns)
                    .gap_x(px(14.))
                    .gap_y(px(2.));
                for item in items {
                    grid = grid.child(self.add_row(source, item, cx));
                }
                list = list.child(heading(heading_text)).child(grid);
            }
            let handle = self.ui.sheets.scroll.clone();
            sheet = sheet.child(scroller("add-bar", &handle, Bar::dark(), list, cx).flex_shrink());
        }
        self.dialog("add-overlay", 0.55, sheet, cx)
    }

    /// A dimmed layer that closes the sheet when it is pressed next to the dialog.
    fn dialog(
        &self,
        id: &'static str,
        dim: f32,
        sheet: Stateful<Div>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        div()
            .id(id)
            .absolute()
            .inset_0()
            .occlude()
            .flex()
            .items_center()
            .justify_center()
            .bg(black(dim))
            .when(id == "add-overlay", |overlay| {
                overlay.on_click(cx.listener(|home, _, _, cx| home.close_sheet(cx)))
            })
            .child(sheet.on_click(|_, _, cx| cx.stop_propagation()))
            .into_any_element()
    }

    fn add_row(&mut self, source: Source, item: AddItem, cx: &mut Context<Self>) -> AnyElement {
        let art = self.web_image(item.image.as_deref());
        let add = !item.contains;
        let id = item.id.clone();
        let now = if item.contains && item.current {
            " · Now playing"
        } else {
            ""
        };
        div()
            .id(SharedString::from(format!("add-{}", item.id)))
            .flex()
            .items_center()
            .gap(px(14.))
            .min_w_0()
            .min_h(px(64.))
            .px(px(8.))
            .py(px(10.))
            .rounded(px(12.))
            .cursor_pointer()
            .when(item.contains && item.current, |row| {
                row.bg(alpha(GREEN, 0.08))
            })
            .hover(|style| style.bg(rgb(0x1a1a1a)))
            .on_click(cx.listener(move |home, _, _, cx| {
                home.toggle_membership(source, id.clone(), add, cx)
            }))
            .child(match art {
                Some(image) => cover(&image, 8.).size(px(48.)).flex_none(),
                None => div()
                    .size(px(48.))
                    .flex_none()
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(8.))
                    .bg(rgb(0x2a2a2a))
                    .child(label("♫").size(13.333).color(rgb(MUTED))),
            })
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .gap(px(2.))
                    .child(label(item.name).size(13.333).weight(700.))
                    .child(
                        label(format!("{} songs{now}", item.count))
                            .size(rem(0.9))
                            .color(rgb(0xb3b3b3)),
                    ),
            )
            .child(if item.contains {
                div()
                    .size(px(28.))
                    .flex_none()
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded_full()
                    .bg(rgb(GREEN))
                    .child(icon(glyphs::CHECK, 20.).color(rgb(0x121212)))
            } else {
                div()
                    .size(px(28.))
                    .flex_none()
                    .rounded_full()
                    .border_2()
                    .border_color(rgb(0x7a7a7a))
            })
            .into_any_element()
    }

    // ---- YouTube Music ----

    fn play_youtube(
        &mut self,
        track: YouTubeSearchTrack,
        playlist: Option<String>,
        cx: &mut Context<Self>,
    ) {
        self.ui.sheets.starting = Some(track.video_id.clone());
        self.send_youtube(youtube::Command::Play(track, playlist), cx);
    }

    fn explore_sheet(&mut self, view: View, cx: &mut Context<Self>) -> AnyElement {
        let library = self.youtube_library.clone().unwrap_or_default();
        let (Some(search), Some(name)) = (
            self.youtube_search.clone(),
            self.youtube_playlist_name.clone(),
        ) else {
            return div().into_any_element();
        };
        let busy = self.youtube_searching;
        let can_search = !busy && !search.read(cx).text().trim().is_empty();
        let error = Some(self.youtube_message.clone())
            .filter(|text| !text.is_empty() && !busy && text != "Working…" && !text.ends_with('…'));
        let width = (view.w - 48.0).min(720.0);
        let selected = self.ui.sheets.discover;
        let selected_label = DISCOVER
            .iter()
            .find(|item| item.0 == selected)
            .map_or("", |item| item.1);
        let menu_open = self.ui.sheets.discover_open;
        let green_edge = |amount: f32| alpha(GREEN, amount);

        let discover = div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(12.))
            .child(txt("Discover").weight(750.).color(rgb(SOFT)))
            .child(
                div()
                    .relative()
                    .flex_1()
                    .child(
                        div()
                            .id("discover")
                            .flex()
                            .items_center()
                            .justify_between()
                            .h(px(54.))
                            .pl(px(15.))
                            .pr(px(16.))
                            .border_1()
                            .border_color(green_edge(0.5))
                            .rounded(px(14.))
                            .bg(rgb(0x0c0c0c))
                            .cursor_pointer()
                            .on_click(cx.listener(|home, _, _, cx| {
                                home.ui.sheets.discover_open = !home.ui.sheets.discover_open;
                                cx.notify();
                            }))
                            .child(label(selected_label).size(rem(1.05)).weight(750.))
                            .child(icon(glyphs::CHEVRON, 22.)),
                    )
                    .when(menu_open, |anchor| {
                        let menu = div()
                            .absolute()
                            .top(px(62.))
                            .left_0()
                            .right_0()
                            .flex()
                            .flex_col()
                            .gap(px(4.))
                            .p(px(7.))
                            .border_1()
                            .border_color(mix_hsla(rgb(0x151515).into(), rgb(GREEN).into(), 0.55))
                            .rounded(px(14.))
                            .bg(rgb(0x151515))
                            .shadow(vec![shadow(18., 42., black(0.55))])
                            .occlude()
                            .children(DISCOVER.map(|(id, name)| {
                                let active = id == selected;
                                div()
                                    .id(id)
                                    .flex()
                                    .items_center()
                                    .h(px(48.))
                                    .px(px(12.))
                                    .rounded(px(9.))
                                    .cursor_pointer()
                                    .text_color(rgb(if active { GREEN } else { 0xe8edf2 }))
                                    .when(active, |item| item.bg(green_edge(0.18)))
                                    .hover(move |style| {
                                        style.bg(green_edge(0.18)).text_color(rgb(GREEN))
                                    })
                                    .on_click(cx.listener(move |home, _, _, cx| {
                                        home.ui.sheets.discover = id;
                                        home.ui.sheets.discover_open = false;
                                        home.discover_youtube(id, cx);
                                    }))
                                    .child(label(name).size(rem(1.)).weight(700.))
                            }));
                        anchor.child(gpui::deferred(menu).with_priority(1))
                    }),
            );

        let results = self.youtube_results.clone();
        let mut list = div().id("youtube-results").flex().flex_col().gap(px(10.));
        for (index, track) in results.into_iter().enumerate() {
            list = list.child(self.explore_row(index, track, &library.playlists, cx));
        }
        let handle = self.ui.sheets.scroll.clone();
        let bar = Bar {
            thumb: rgb(0x8b8b8b).into(),
            track: rgb(0xfcfcfc).into(),
        };
        let named = !name.read(cx).text().trim().is_empty();
        let sheet = div()
            .id("explore-sheet")
            .w(px(width))
            .max_h(px((view.h - 48.0).min(760.)))
            .flex()
            .flex_col()
            .gap(px(18.))
            .p(px(24.))
            .border_1()
            .border_color(mix_hsla(rgb(0x141414).into(), white(1.), 0.12))
            .rounded(px(20.))
            .bg(rgb(0x141414))
            .text_color(white(1.))
            .shadow(vec![shadow(22., 80., black(0.5))])
            .occlude()
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_start()
                    .justify_between()
                    .gap(px(16.))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .child(
                                txt("GUEST PLAYBACK")
                                    .size(rem(0.85))
                                    .weight(800.)
                                    .spacing(0.08)
                                    .color(rgb(GREEN)),
                            )
                            .child(txt("YouTube Music").size(rem(1.8)).weight(700.)),
                    )
                    .child(
                        outline_button("explore-close", "Close", 13.333, 700.)
                            .h(px(48.))
                            .px(px(16.))
                            .on_click(cx.listener(|home, _, _, cx| home.close_sheet(cx))),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_none()
                    .gap(px(10.))
                    .child(
                        field(&search, cx)
                            .flex_1()
                            .h(px(52.))
                            .px(px(15.))
                            .border_1()
                            .border_color(white(0.14))
                            .rounded(px(12.))
                            .bg(rgb(0x090909))
                            .text_size(px(rem(1.))),
                    )
                    .child(
                        div()
                            .id("explore-search")
                            .flex()
                            .items_center()
                            .h(px(52.))
                            .px(px(17.))
                            .rounded(px(12.))
                            .bg(rgb(GREEN))
                            .when(!can_search, |button| button.opacity(0.45))
                            .when(can_search, |button| {
                                button
                                    .cursor_pointer()
                                    .on_click(cx.listener(|home, _, _, cx| home.search_youtube(cx)))
                            })
                            .child(
                                label(if busy { "Searching…" } else { "Search" })
                                    .size(13.333)
                                    .weight(700.)
                                    .color(rgb(0x071b0d)),
                            ),
                    ),
            )
            .child(discover)
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .justify_between()
                    .gap(px(12.))
                    .child(
                        para(format!(
                            "Local guest library: {} saved songs · {} playlists",
                            library.saved_tracks.len(),
                            library.playlists.len()
                        ))
                        .size(rem(0.88))
                        .color(rgb(0xaab4c0)),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_none()
                            .gap(px(6.))
                            .child(
                                field(&name, cx)
                                    .w(px(150.))
                                    .h(px(38.))
                                    .px(px(9.))
                                    .border_1()
                                    .border_color(white(0.14))
                                    .rounded(px(8.))
                                    .bg(rgb(0x090909))
                                    .text_size(px(13.333)),
                            )
                            .child(
                                small_green("explore-create", "Create").when(named, |button| {
                                    button.cursor_pointer().on_click(cx.listener(
                                        |home, _, _, cx| home.create_youtube_playlist(cx),
                                    ))
                                }),
                            ),
                    ),
            )
            .children(error.map(|error| div().flex_none().child(para(error).color(rgb(ERROR)))))
            .child(scroller("explore-bar", &handle, bar, list, cx).flex_shrink());
        self.dialog("explore-overlay", 0.7, sheet, cx)
    }

    fn explore_row(
        &mut self,
        index: usize,
        track: YouTubeSearchTrack,
        playlists: &[astrodeck_youtube::YouTubeLocalPlaylist],
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let art = self.web_image(track.cover_art_url.as_deref());
        let starting = self.ui.sheets.starting.as_ref() == Some(&track.video_id);
        let artist = match &track.album_name {
            Some(album) if !album.is_empty() => format!("{} · {album}", track.artist_name),
            _ => track.artist_name.clone(),
        };
        let (play, save, add) = (track.clone(), track.clone(), track.clone());
        let group = SharedString::from(format!("result-{index}"));
        let id = track.video_id.clone();
        let picked = self.ui.sheets.picked.get(&id).cloned();
        let picked_name = playlists
            .iter()
            .find(|playlist| Some(&playlist.id) == picked.as_ref())
            .map_or("Add to playlist…".to_string(), |playlist| {
                playlist.name.clone()
            });
        let open = self.ui.sheets.pick_open.as_ref() == Some(&id);
        let mut row = div()
            .group(group.clone())
            .flex()
            .flex_none()
            .flex_col()
            .gap(px(14.))
            .min_h(px(80.))
            .p(px(8.))
            .border_1()
            .border_color(clear())
            .rounded(px(14.))
            .bg(rgb(0x1d1d1d))
            .hover(|style| style.border_color(alpha(GREEN, 0.55)).bg(rgb(0x252525)))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(14.))
                    .child(
                        div()
                            .id(("result-play", index))
                            .flex()
                            .flex_1()
                            .items_center()
                            .gap(px(14.))
                            .min_w_0()
                            .cursor_pointer()
                            .on_click(cx.listener(move |home, _, _, cx| {
                                home.play_youtube(play.clone(), None, cx)
                            }))
                            .child(match art {
                                Some(image) => cover(&image, 9.).size(px(64.)).flex_none(),
                                None => div()
                                    .size(px(64.))
                                    .flex_none()
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .rounded(px(9.))
                                    .bg(rgb(0x2b2b2b))
                                    .child(label("♪").size(rem(1.4)).color(rgb(MUTED))),
                            })
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .flex_1()
                                    .min_w_0()
                                    .gap(px(5.))
                                    .child(label(track.title.clone()).size(13.333).weight(700.))
                                    .child(label(artist).size(rem(0.9)).color(rgb(0xaab4c0))),
                            )
                            .child(
                                div()
                                    .flex_none()
                                    .px(px(12.))
                                    .py(px(10.))
                                    .rounded(px(10.))
                                    .bg(alpha(GREEN, 0.14))
                                    .child(
                                        label(if starting { "Starting…" } else { "Play" })
                                            .size(13.333)
                                            .weight(800.)
                                            .color(rgb(GREEN)),
                                    ),
                            ),
                    )
                    .child(
                        div()
                            .id(("result-save", index))
                            .flex()
                            .flex_none()
                            .items_center()
                            .h(px(42.))
                            .px(px(12.))
                            .border_1()
                            .border_color(white(0.14))
                            .rounded(px(10.))
                            .text_color(rgb(SOFT))
                            .cursor_pointer()
                            .hover(|style| style.border_color(rgb(GREEN)).text_color(rgb(GREEN)))
                            .on_click(cx.listener(move |home, _, _, cx| {
                                home.send_youtube(youtube::Command::Save(save.clone()), cx);
                            }))
                            .child(label("Save").size(13.333).weight(750.)),
                    ),
            );
        if !playlists.is_empty() {
            let menu_id = id.clone();
            row = row.child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(14.))
                    .child(
                        div()
                            .relative()
                            .child(
                                div()
                                    .id(("result-pick", index))
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .w(px(150.))
                                    .h(px(38.))
                                    .px(px(5.))
                                    .border_1()
                                    .border_color(white(0.14))
                                    .rounded(px(8.))
                                    .bg(rgb(0x090909))
                                    .text_color(rgb(SOFT))
                                    .cursor_pointer()
                                    .on_click(cx.listener(move |home, _, _, cx| {
                                        let open = &mut home.ui.sheets.pick_open;
                                        *open = if open.as_ref() == Some(&menu_id) {
                                            None
                                        } else {
                                            Some(menu_id.clone())
                                        };
                                        cx.notify();
                                    }))
                                    .child(label(picked_name).size(13.333))
                                    .child(icon(glyphs::CHEVRON, 14.)),
                            )
                            .when(open, |anchor| {
                                let menu = div()
                                    .absolute()
                                    .top(px(40.))
                                    .left_0()
                                    .min_w(px(150.))
                                    .border_1()
                                    .border_color(rgb(0x3a3a3a))
                                    .bg(rgb(0x090909))
                                    .text_color(rgb(SOFT))
                                    .occlude()
                                    .children(playlists.iter().map(|playlist| {
                                        let (track, list) = (id.clone(), playlist.id.clone());
                                        div()
                                            .id(SharedString::from(format!("pick-{}", playlist.id)))
                                            .px(px(6.))
                                            .py(px(4.))
                                            .hover(|style| {
                                                style.bg(rgb(0x1e90ff)).text_color(white(1.))
                                            })
                                            .on_click(cx.listener(move |home, _, _, cx| {
                                                home.ui
                                                    .sheets
                                                    .picked
                                                    .insert(track.clone(), list.clone());
                                                home.ui.sheets.pick_open = None;
                                                cx.notify();
                                            }))
                                            .child(label(playlist.name.clone()).size(13.333))
                                    }));
                                anchor.child(gpui::deferred(menu).with_priority(1))
                            }),
                    )
                    .child(small_green(("result-add", index), "Add").when_some(
                        picked,
                        |button, playlist| {
                            button
                                .cursor_pointer()
                                .on_click(cx.listener(move |home, _, _, cx| {
                                    home.send_youtube(
                                        youtube::Command::AddToPlaylist(
                                            playlist.clone(),
                                            add.clone(),
                                        ),
                                        cx,
                                    );
                                }))
                        },
                    )),
            );
        }
        row.into_any_element()
    }

    fn library_sheet(&mut self, view: View, cx: &mut Context<Self>) -> AnyElement {
        let side = view.vw(4.).clamp(18., 54.);
        let status =
            |text: &str, color: u32| para(text.to_string()).color(rgb(color)).into_any_element();
        let mut sheet = div()
            .id("library-sheet")
            .flex()
            .flex_col()
            .gap(px(22.))
            .h_full()
            .py(px(28.))
            .px(px(side))
            .text_color(white(1.))
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_start()
                    .justify_between()
                    .gap(px(16.))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(5.))
                            .child(
                                txt("LOCAL GUEST PROFILE")
                                    .size(rem(0.85))
                                    .weight(800.)
                                    .spacing(0.08)
                                    .color(rgb(GREEN)),
                            )
                            .child(
                                txt("Saved YouTube Music")
                                    .size(view.fluid(1.7, 3., 2.6))
                                    .weight(700.),
                            ),
                    )
                    .child(
                        outline_button("library-close", "Close", 13.333, 750.)
                            .h(px(48.))
                            .px(px(17.))
                            .on_click(cx.listener(|home, _, _, cx| home.close_sheet(cx))),
                    ),
            );
        let Some(library) = self.youtube_library.clone() else {
            return div()
                .absolute()
                .inset_0()
                .occlude()
                .bg(rgb(0x090909))
                .child(sheet.child(status("Loading local library…", SOFT)))
                .into_any_element();
        };
        let bar = if overflows(&self.ui.sheets.scroll) {
            15.0
        } else {
            0.0
        };
        let width = view.w - side * 2.0 - bar;
        let columns = ((width + 16.0) / 196.0).floor().max(1.0);
        let card = (width - (columns - 1.0) * 16.0) / columns;
        let section = |title: &str, body: AnyElement| {
            div()
                .flex()
                .flex_none()
                .flex_col()
                .gap(px(12.))
                .child(txt(title.to_string()).size(rem(1.15)).weight(700.))
                .child(body)
        };
        let grid = || div().grid().grid_cols(columns as u16).gap(px(16.));
        if !library.playlists.is_empty() {
            let mut cards = grid();
            for playlist in &library.playlists {
                let track = playlist.track_ids.iter().find_map(|id| {
                    library
                        .saved_tracks
                        .iter()
                        .chain(&library.playlist_tracks)
                        .find(|track| &track.video_id == id)
                        .cloned()
                });
                let caption = format!("{} saved songs", playlist.track_ids.len());
                cards = cards.child(self.library_card(
                    &playlist.name,
                    caption,
                    track,
                    Some(playlist.id.clone()),
                    card,
                    cx,
                ));
            }
            sheet = sheet.child(section("Playlists", cards.into_any_element()));
        }
        let songs = if library.saved_tracks.is_empty() {
            status("No saved songs yet. Save tracks from Explore.", SOFT)
        } else {
            let mut cards = grid();
            for track in &library.saved_tracks {
                cards = cards.child(self.library_card(
                    &track.title,
                    track.artist_name.clone(),
                    Some(track.clone()),
                    None,
                    card,
                    cx,
                ));
            }
            cards.into_any_element()
        };
        sheet = sheet.child(section("Liked songs", songs));
        let handle = self.ui.sheets.scroll.clone();
        let light = Bar {
            thumb: rgb(0x8b8b8b).into(),
            track: rgb(0xfcfcfc).into(),
        };
        div()
            .absolute()
            .inset_0()
            .occlude()
            .bg(rgb(0x090909))
            .child(scroller("library-bar", &handle, light, sheet, cx).size_full())
            .into_any_element()
    }

    fn library_card(
        &mut self,
        name: &str,
        caption: String,
        track: Option<YouTubeSearchTrack>,
        playlist: Option<String>,
        width: f32,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let art = self.web_image(
            track
                .as_ref()
                .and_then(|track| track.cover_art_url.as_deref()),
        );
        let key = playlist
            .clone()
            .or_else(|| track.as_ref().map(|track| track.video_id.clone()));
        div()
            .id(SharedString::from(format!(
                "library-{}",
                key.unwrap_or_default()
            )))
            .flex()
            .flex_col()
            .gap(px(6.))
            .min_w_0()
            .p(px(10.))
            .border_1()
            .border_color(white(0.1))
            .rounded(px(15.))
            .bg(rgb(0x1a1a1a))
            .when_some(track, |card, track| {
                card.cursor_pointer()
                    .hover(|style| style.border_color(rgb(GREEN)).bg(rgb(0x242424)))
                    .on_click(cx.listener(move |home, _, _, cx| {
                        home.play_youtube(track.clone(), playlist.clone(), cx)
                    }))
            })
            .child(match art {
                Some(image) => cover(&image, 10.).size(px(width - 22.)),
                None => div()
                    .size(px(width - 22.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(10.))
                    .bg(rgb(0x292929))
                    .child(label("♫").size(rem(2.)).color(rgb(GREEN))),
            })
            .child(label(name.to_string()).size(13.333).weight(700.))
            .child(label(caption).size(rem(0.85)).color(rgb(0xaab4c0)))
            .into_any_element()
    }
}

fn small_green(id: impl Into<gpui::ElementId>, text: &str) -> Stateful<Div> {
    div()
        .id(id.into())
        .flex()
        .flex_none()
        .items_center()
        .h(px(38.))
        .px(px(10.))
        .border_1()
        .border_color(white(0.14))
        .rounded(px(8.))
        .bg(alpha(GREEN, 0.14))
        .child(
            label(text.to_string())
                .size(13.333)
                .weight(750.)
                .color(rgb(GREEN)),
        )
}
