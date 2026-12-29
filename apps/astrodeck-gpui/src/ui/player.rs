//! The now-playing view that Spotify, YouTube Music and system media share.
use super::{glyphs, kit::*, pointer::*, sheets::Sheet, text::*, NAV_WIDTH, SIDE_INSET};
use crate::{lyrics::LyricsDocument, media, spotify, youtube, Home, NavTooltip};
use gpui::{
    div, prelude::*, px, rgb, AnyElement, Context, Hsla, MouseButton, RenderImage, SharedString,
    Window,
};
use std::sync::Arc;
use std::time::{Duration, Instant};

const SPOTIFY_GREEN: u32 = 0x1db954;
const BODY: u32 = 0x0a0a0a;
const FOOTER: u32 = 0x0c0808;
const PROGRESS: f32 = 8.0;
const CONTROLS: f32 = 148.0;
const BUTTON: f32 = 104.0;
const THUMB: f32 = 78.0;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Source {
    Spotify,
    YouTube,
    Media,
}

impl Source {
    pub fn app(self) -> &'static str {
        match self {
            Source::Spotify => "spotify",
            Source::YouTube => "youtubeMusic",
            Source::Media => "media",
        }
    }
}

/// What is needed to look up lyrics.
#[derive(Clone, Debug)]
pub struct Song {
    pub id: String,
    pub title: String,
    pub artist: String,
    pub album: Option<String>,
    pub duration_ms: Option<u64>,
}

#[derive(Clone, Default)]
pub struct Track {
    pub id: Option<String>,
    pub name: Option<String>,
    pub artist: Option<String>,
    pub album: Option<String>,
    /// Whether there is a cover, loaded or not.
    pub has_art: bool,
    pub art: Option<Arc<RenderImage>>,
    pub playing: bool,
    pub progress: Option<u64>,
    pub duration: Option<u64>,
    pub volume: u8,
    pub shuffle: bool,
    pub saved: bool,
    /// Seeking and volume work.
    pub controllable: bool,
    pub playlist: Option<String>,
    pub in_playlist: bool,
}

/// A value set by the user that is shown until the service reports it, or for a few seconds.
#[derive(Clone, Copy)]
struct Expected<T>(Option<(T, Instant)>);

impl<T: PartialEq + Copy> Expected<T> {
    fn set(&mut self, value: T) {
        self.0 = Some((value, Instant::now()));
    }
    fn resolve(&self, reported: T) -> T {
        match self.0 {
            Some((value, at)) if at.elapsed() < Duration::from_secs(5) => value,
            _ => reported,
        }
    }
    /// Forget the expected value once it is reported.
    fn settle(&mut self, reported: T) {
        if self
            .0
            .is_some_and(|(value, at)| value == reported || at.elapsed() > Duration::from_secs(5))
        {
            self.0 = None;
        }
    }
}

struct SourceState {
    playing: Expected<bool>,
    shuffle: Expected<bool>,
    saved: Expected<bool>,
    volume: Expected<u8>,
    shown_ms: f64,
    song: String,
    seek_hold: Option<f64>,
    reported: Option<u64>,
    ticked: Instant,
}

impl SourceState {
    fn new() -> Self {
        Self {
            playing: Expected(None),
            shuffle: Expected(None),
            saved: Expected(None),
            volume: Expected(None),
            shown_ms: 0.0,
            song: String::new(),
            seek_hold: None,
            reported: None,
            ticked: Instant::now(),
        }
    }

    /// Follows the reported position without small jumps back and forth.
    fn sync(&mut self, track: &Track, song: String, dragging: bool, frozen: bool) {
        let elapsed = self.ticked.elapsed().as_secs_f64() * 1000.0;
        self.ticked = Instant::now();
        if dragging {
            return;
        }
        if let (true, Some(duration), false) = (track.playing, track.duration, frozen) {
            if duration > 0 {
                self.shown_ms = (self.shown_ms + elapsed).min(duration as f64);
            }
        }
        let Some(reported) = track.progress else {
            return;
        };
        if self.song == song && self.reported == Some(reported) {
            return;
        }
        self.reported = Some(reported);
        let (reported, shown) = (reported as f64, self.shown_ms);
        if self.song != song {
            self.song = song;
            self.seek_hold = None;
            self.shown_ms = reported;
            return;
        }
        if let Some(hold) = self.seek_hold {
            if (reported - hold).abs() <= 2500.0 {
                self.seek_hold = None;
                return;
            }
            if (reported - shown).abs() <= 4000.0 {
                return;
            }
            self.seek_hold = None;
        }
        let delta = reported - shown;
        let restarted = shown >= 2500.0 && reported <= 1500.0;
        let jumped = if track.playing {
            delta >= 4000.0 || delta <= -5000.0
        } else {
            delta.abs() > 4000.0
        };
        if restarted || jumped {
            self.shown_ms = reported;
        }
    }
}

#[derive(Default)]
pub struct Lyrics {
    pub open: bool,
    pub busy: bool,
    pub error: Option<String>,
    pub track: Option<String>,
    pub document: Option<LyricsDocument>,
    line: usize,
    moved: Option<Instant>,
}

struct Cover {
    shown: Option<Arc<RenderImage>>,
    incoming: Option<(Arc<RenderImage>, Instant)>,
    body: ColorFade,
    footer: ColorFade,
}

pub struct PlayerState {
    sources: [SourceState; 3],
    cover: Cover,
    pub lyrics: Lyrics,
    pub volume_open: bool,
    fader_dragging: bool,
    volume_wanted: Option<u8>,
    volume_sent: Instant,
    progress_hovered: bool,
    progress_dragging: bool,
    scrub_ms: f64,
}

impl PlayerState {
    pub fn position(&self, source: Source) -> f64 {
        self.sources[source as usize].shown_ms
    }

    /// Shows the song from its start.
    pub fn restart(&mut self, source: Source) {
        let state = &mut self.sources[source as usize];
        state.shown_ms = 0.0;
        state.seek_hold = Some(0.0);
    }

    pub fn forget_playing(&mut self, source: Source) {
        self.sources[source as usize].playing = Expected(None);
    }

    /// The change was refused, so show again what the service says.
    fn forget(&mut self, source: Source, change: &str) {
        let state = &mut self.sources[source as usize];
        match change {
            "Play/Pause" => state.playing = Expected(None),
            "Shuffle" => state.shuffle = Expected(None),
            "Like" => state.saved = Expected(None),
            "Volume" => state.volume = Expected(None),
            "Seek" => {
                state.seek_hold = None;
                state.reported = None;
            }
            _ => {}
        }
    }

    pub fn new() -> Self {
        Self {
            sources: [SourceState::new(), SourceState::new(), SourceState::new()],
            cover: Cover {
                shown: None,
                incoming: None,
                body: ColorFade::new(BODY),
                footer: ColorFade::new(FOOTER),
            },
            lyrics: Lyrics::default(),
            volume_open: false,
            fader_dragging: false,
            volume_wanted: None,
            volume_sent: Instant::now(),
            progress_hovered: false,
            progress_dragging: false,
            scrub_ms: 0.0,
        }
    }
}

/// `Microsoft.ZuneMusic` becomes `Zune Music`.
fn friendly_source(source: &str) -> String {
    let raw = source.trim();
    if raw.is_empty() {
        return "System media".into();
    }
    let cut = raw.len().saturating_sub(4);
    let raw = match raw.get(cut..) {
        Some(end) if end.eq_ignore_ascii_case(".exe") => &raw[..cut],
        _ => raw,
    };
    let token = raw
        .split(['\\', '/', '!', '.'])
        .rfind(|part| !part.is_empty())
        .unwrap_or(raw);
    let mut name = String::new();
    let mut lower = false;
    for letter in token.chars() {
        if lower && letter.is_ascii_uppercase() {
            name.push(' ');
        }
        lower = letter.is_ascii_lowercase();
        name.push(letter);
    }
    name
}

impl Home {
    pub fn track(&self, source: Source) -> Track {
        let state = &self.ui.player.sources[source as usize];
        let mut track = match source {
            Source::Spotify => match &self.spotify_status {
                Some(status) => Track {
                    id: status.current_item_id.clone(),
                    name: status.current_track_name.clone(),
                    artist: status.current_artist_name.clone(),
                    album: status.current_album_name.clone(),
                    has_art: status.current_cover_art_url.is_some(),
                    art: self.spotify_art.clone(),
                    playing: status.is_playing,
                    progress: status.progress_ms,
                    duration: status.duration_ms,
                    volume: status.current_volume_percent.unwrap_or(80),
                    shuffle: status.is_shuffle,
                    saved: status.is_current_track_saved == Some(true),
                    controllable: status.has_active_device,
                    playlist: status.current_playlist_id.clone(),
                    in_playlist: status.current_track_in_owned_playlist,
                },
                None => Track {
                    volume: 80,
                    ..Default::default()
                },
            },
            Source::YouTube => match &self.youtube_status {
                Some(status) if status.current_item_id.is_some() => Track {
                    id: status.current_item_id.clone(),
                    name: status.current_track_name.clone(),
                    artist: status.current_artist_name.clone(),
                    album: status.current_album_name.clone(),
                    has_art: status.current_cover_art_url.is_some(),
                    art: self.youtube_art.clone(),
                    playing: status.is_playing,
                    progress: status.progress_ms,
                    duration: status.duration_ms,
                    volume: status.current_volume_percent,
                    shuffle: status.is_shuffle,
                    saved: status.is_current_track_saved,
                    controllable: true,
                    playlist: status.current_playlist_id.clone(),
                    in_playlist: self.youtube_track_in_playlist(status),
                },
                _ => Track {
                    volume: 80,
                    controllable: true,
                    ..Default::default()
                },
            },
            Source::Media => match &self.media_snapshot {
                Some(media) => Track {
                    name: Some(media.title.clone()),
                    artist: Some(media.artist.clone()),
                    album: media.album.clone(),
                    has_art: media.artwork.is_some(),
                    art: media.artwork.clone(),
                    playing: media.playing,
                    progress: media.progress_ms.map(|ms| ms.max(0) as u64),
                    duration: media.duration_ms.map(|ms| ms.max(0) as u64),
                    volume: media.volume.unwrap_or(80),
                    controllable: true,
                    ..Default::default()
                },
                None => Track {
                    volume: 80,
                    controllable: true,
                    ..Default::default()
                },
            },
        };
        track.playing = state.playing.resolve(track.playing);
        track.shuffle = state.shuffle.resolve(track.shuffle);
        track.saved = state.saved.resolve(track.saved);
        track.volume = state.volume.resolve(track.volume);
        track
    }

    fn youtube_track_in_playlist(&self, status: &astrodeck_youtube::YouTubeStatus) -> bool {
        let (Some(playlist), Some(track), Some(library)) = (
            &status.current_playlist_id,
            &status.current_item_id,
            &self.youtube_library,
        ) else {
            return false;
        };
        library
            .playlists
            .iter()
            .any(|item| &item.id == playlist && item.track_ids.contains(track))
    }

    fn player_titles(&self, source: Source, track: &Track) -> (String, String) {
        match source {
            Source::Spotify => {
                let status = self.spotify_status.as_ref();
                let title = track.name.clone().unwrap_or_else(|| {
                    match status {
                        Some(status) if !status.is_configured => "Spotify setup required",
                        Some(status) if !status.is_authenticated => "Connect Spotify",
                        _ => "Nothing playing",
                    }
                    .into()
                });
                let subtitle = track.artist.clone().unwrap_or_else(|| {
                    status.map_or("Tray → Settings: Connect Spotify".into(), |status| {
                        status.message.clone()
                    })
                });
                (title, subtitle)
            }
            Source::YouTube => (
                track
                    .name
                    .clone()
                    .unwrap_or_else(|| "Search YouTube Music".into()),
                track
                    .artist
                    .clone()
                    .unwrap_or_else(|| "Guest playback".into()),
            ),
            Source::Media => {
                let clean = |text: &Option<String>| {
                    text.as_deref()
                        .map(str::trim)
                        .filter(|text| !text.is_empty())
                        .map(str::to_string)
                };
                let source = self
                    .media_snapshot
                    .as_ref()
                    .map_or("", |media| media.source.as_str());
                (
                    clean(&track.name).unwrap_or_else(|| "Nothing playing".into()),
                    clean(&track.artist).unwrap_or_else(|| friendly_source(source)),
                )
            }
        }
    }

    /// A button or slider did not work: says so in the log and shows what the service has.
    pub fn player_failed(&mut self, source: Source, name: &str, error: &str) {
        let service = match source {
            Source::Spotify => "spotify",
            Source::YouTube => "youtubeMusic",
            Source::Media => "media",
        };
        let message = match name {
            "Volume" => format!("Failed to set volume via {service}.setVolume: {error}"),
            "Seek" => format!("Failed to seek via {service}.seek: {error}"),
            _ => format!("{name} failed: {error}"),
        };
        self.log_error(&format!("{} window", self.scene), message);
        self.ui.player.forget(source, name);
    }

    pub fn player_toggle(&mut self, source: Source, cx: &mut Context<Self>) {
        let playing = self.track(source).playing;
        match source {
            Source::Spotify => self.send_spotify(spotify::Command::Transport("togglePlay"), cx),
            Source::YouTube => self.send_youtube(youtube::Command::Toggle, cx),
            Source::Media => self.send_media(media::Command::Toggle, cx),
        }
        self.ui.player.sources[source as usize]
            .playing
            .set(!playing);
    }

    pub fn player_previous(&mut self, source: Source, cx: &mut Context<Self>) {
        match source {
            Source::Spotify => self.skip_spotify(false, cx),
            Source::YouTube => self.send_youtube(youtube::Command::Previous, cx),
            Source::Media => self.send_media(media::Command::Previous, cx),
        }
    }

    pub fn player_next(&mut self, source: Source, cx: &mut Context<Self>) {
        match source {
            Source::Spotify => self.skip_spotify(true, cx),
            Source::YouTube => self.send_youtube(youtube::Command::Next, cx),
            Source::Media => self.send_media(media::Command::Next, cx),
        }
    }

    pub fn player_shuffle(&mut self, source: Source, cx: &mut Context<Self>) {
        let shuffle = self.track(source).shuffle;
        match source {
            Source::Spotify => {
                if let Some(status) = &mut self.spotify_status {
                    status.next_track_preview = None;
                }
                self.send_spotify(spotify::Command::Shuffle, cx);
            }
            Source::YouTube => self.send_youtube(youtube::Command::Shuffle, cx),
            Source::Media => return,
        }
        self.ui.player.sources[source as usize]
            .shuffle
            .set(!shuffle);
    }

    pub fn player_like(&mut self, source: Source, cx: &mut Context<Self>) {
        let saved = self.track(source).saved;
        match source {
            Source::Spotify => self.send_spotify(spotify::Command::Like, cx),
            Source::YouTube => self.send_youtube(youtube::Command::SetSaved(!saved), cx),
            Source::Media => return,
        }
        self.ui.player.sources[source as usize].saved.set(!saved);
    }

    fn player_seek(&mut self, source: Source, ms: f64, cx: &mut Context<Self>) {
        let state = &mut self.ui.player.sources[source as usize];
        state.seek_hold = Some(ms);
        state.shown_ms = ms;
        match source {
            Source::Spotify => self.send_spotify(spotify::Command::Seek(ms as u64), cx),
            Source::YouTube => self.send_youtube(youtube::Command::Seek(ms as u64), cx),
            Source::Media => self.send_media(media::Command::Seek(ms as i64), cx),
        }
    }

    /// Sends the wanted volume, at most every 80 ms while dragging.
    fn flush_volume(&mut self, source: Source, force: bool, cx: &mut Context<Self>) {
        if !force && self.ui.player.volume_sent.elapsed() < Duration::from_millis(80) {
            return;
        }
        let Some(volume) = self.ui.player.volume_wanted.take() else {
            return;
        };
        self.ui.player.volume_sent = Instant::now();
        match source {
            Source::Spotify => self.send_spotify(spotify::Command::Volume(volume), cx),
            Source::YouTube => self.send_youtube(youtube::Command::Volume(volume), cx),
            Source::Media => self.send_media(media::Command::Volume(volume), cx),
        }
    }

    /// Volume changes are sent while dragging, except through a user's own Spotify app, which
    /// has a low request limit.
    fn live_volume(&self, source: Source) -> bool {
        source != Source::Spotify
            || !self.spotify_client_config.as_ref().is_some_and(|config| {
                config.auth_mode == astrodeck_spotify::spotify::SpotifyAuthMode::Custom
            })
    }

    fn load_lyrics(
        &mut self,
        source: Source,
        track: &Track,
        title: &str,
        artist: &str,
        cx: &mut Context<Self>,
    ) {
        let lyrics = &mut self.ui.player.lyrics;
        let Some(id) = &track.id else {
            lyrics.document = None;
            lyrics.track = None;
            lyrics.busy = false;
            lyrics.error = Some("Nothing is playing".into());
            return;
        };
        if lyrics.track.as_ref() == Some(id) || !self.live {
            return;
        }
        lyrics.track = Some(id.clone());
        lyrics.document = None;
        lyrics.busy = true;
        lyrics.error = None;
        let song = Song {
            id: id.clone(),
            title: title.to_string(),
            artist: artist.to_string(),
            album: track.album.clone(),
            duration_ms: track.duration,
        };
        let providers = self.youtube_lyrics_provider_order.clone();
        match source {
            Source::Spotify => self.send_spotify(spotify::Command::SongLyrics(song, providers), cx),
            Source::YouTube => self.send_youtube(
                youtube::Command::FetchLyrics {
                    track_id: song.id,
                    title: song.title,
                    artist: song.artist,
                    album: song.album,
                    duration_ms: song.duration_ms,
                    provider_order: providers,
                },
                cx,
            ),
            Source::Media => {}
        }
    }

    pub fn lyrics_arrived(&mut self, id: Option<&str>, result: Result<LyricsDocument, String>) {
        let lyrics = &mut self.ui.player.lyrics;
        if id.is_some() && lyrics.track.as_deref() != id {
            return;
        }
        lyrics.busy = false;
        match result {
            Ok(document) => {
                lyrics.error = (!document.available)
                    .then(|| "Lyrics aren't available for this track".to_string());
                lyrics.document = Some(document);
            }
            Err(error) => {
                let lower = error.to_lowercase();
                let refused = ["403", "forbidden", "permission denied"]
                    .iter()
                    .any(|word| lower.contains(word));
                lyrics.document = None;
                lyrics.error = Some(if refused {
                    "Lyrics could not be loaded for this track.".into()
                } else if error.is_empty() {
                    "Spotify lyrics could not be loaded".into()
                } else {
                    error
                });
            }
        }
    }

    fn step_cover(&mut self, track: &Track) {
        let cover = &mut self.ui.player.cover;
        let settled = cover
            .incoming
            .as_ref()
            .is_some_and(|(_, at)| at.elapsed() >= Duration::from_millis(550));
        if settled {
            cover.shown = cover.incoming.take().map(|(image, _)| image);
        }
        let known = cover
            .incoming
            .as_ref()
            .map(|(image, _)| image)
            .or(cover.shown.as_ref());
        match (&track.art, track.has_art) {
            (Some(art), _) if known.is_none_or(|known| !Arc::ptr_eq(known, art)) => {
                let base = media::album_colors(art).first().copied();
                let fade = Duration::from_millis(700);
                cover
                    .body
                    .set(base.map_or(BODY, |color| mix(color, 0, 0.78)), fade);
                cover
                    .footer
                    .set(base.map_or(FOOTER, |color| mix(color, 0, 0.84)), fade);
                if cover.shown.is_none() {
                    cover.shown = Some(art.clone());
                } else {
                    cover.incoming = Some((art.clone(), Instant::now()));
                }
            }
            (None, false) if known.is_some() => {
                cover.shown = None;
                cover.incoming = None;
                cover.body.set(BODY, Duration::from_millis(700));
                cover.footer.set(FOOTER, Duration::from_millis(700));
            }
            _ => {}
        }
    }

    pub fn player_view(
        &mut self,
        source: Source,
        view: View,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let track = self.track(source);
        self.step_cover(&track);
        let frozen = self.ui.now.is_some();
        {
            let reported = match source {
                Source::Spotify => self.spotify_status.as_ref().map(|s| {
                    (
                        s.is_playing,
                        s.is_shuffle,
                        s.is_current_track_saved == Some(true),
                        s.current_volume_percent.unwrap_or(80),
                    )
                }),
                Source::YouTube => self.youtube_status.as_ref().map(|s| {
                    (
                        s.is_playing,
                        s.is_shuffle,
                        s.is_current_track_saved,
                        s.current_volume_percent,
                    )
                }),
                Source::Media => self
                    .media_snapshot
                    .as_ref()
                    .map(|s| (s.playing, false, false, s.volume.unwrap_or(80))),
            };
            let song = format!(
                "{}\0{}",
                track.name.as_deref().unwrap_or(""),
                track.album.as_deref().unwrap_or("")
            );
            let player = &mut self.ui.player;
            let state = &mut player.sources[source as usize];
            state.sync(&track, song, player.progress_dragging, frozen);
            if let Some((playing, shuffle, saved, volume)) = reported {
                state.playing.settle(playing);
                state.shuffle.settle(shuffle);
                state.saved.settle(saved);
                if !player.fader_dragging {
                    state.volume.settle(volume);
                }
            }
        }
        if self.ui.player.fader_dragging && self.live_volume(source) {
            self.flush_volume(source, false, cx);
        }
        let (title, subtitle) = self.player_titles(source, &track);
        if self.ui.player.lyrics.open {
            self.load_lyrics(source, &track, &title, &subtitle, cx);
        }
        let cover = &self.ui.player.cover;
        if track.playing || cover.incoming.is_some() || cover.body.active() {
            window.request_animation_frame();
        }

        let style = self.preferences.scene_background.as_str();
        let shader = style != "off" && style != "pulsing-border";
        let glow = style == "pulsing-border";
        let body = cover.body.value();
        let footer: Hsla = if shader && self.preferences.controls_backdrop {
            let picked = hex(&self.preferences.controls_overlay_color, 0);
            let custom = self
                .preferences
                .controls_overlay_custom
                .unwrap_or(picked != 0);
            alpha(
                if custom { picked } else { 0 },
                (100 - self.preferences.controls_transparency.min(100)) as f32 / 100.0,
            )
        } else {
            rgb(cover.footer.value()).into()
        };
        let body_height = view.h - PROGRESS - CONTROLS;
        let art = (body_height - 20.0 - 88.0).max(0.0);

        let playing =
            div()
                .absolute()
                .top(px(64.))
                .left(px(SIDE_INSET + view.vw(4.)))
                .right(px(36.))
                .h(px(art))
                .flex()
                .items_center()
                .child({
                    self.ui.backdrop.glow_size = glow.then_some(art);
                    self.cover_view(art, glow)
                })
                .child(if self.ui.player.lyrics.open {
                    self.lyrics_view(source, &title, &subtitle, view, window)
                } else {
                    div()
                        .flex()
                        .flex_col()
                        .flex_1()
                        .min_w_0()
                        .ml(px(72.))
                        .max_w(px(rem(36.).min(view.vw(50.))))
                        .gap(px(14.))
                        .children(track.album.clone().filter(|album| !album.is_empty()).map(
                            |album| {
                                txt(album)
                                    .size(view.fluid(1., 1.9, 1.35))
                                    .weight(500.)
                                    .color(rgb(0xb3b3b3))
                            },
                        ))
                        .child(
                            para(title.clone())
                                .break_words()
                                .clamp(2)
                                .size(view.fluid(2.1, 5., 3.5))
                                .weight(800.)
                                .leading(1.2)
                                .spacing(-0.02),
                        )
                        .child(
                            txt(subtitle.clone())
                                .size(view.fluid(1.35, 2.8, 2.1))
                                .weight(500.)
                                .color(rgb(0xe8e8e8)),
                        )
                        .into_any_element()
                });

        div()
            .absolute()
            .inset_0()
            .overflow_hidden()
            .text_color(rgb(0xf5f5f5))
            .when(!shader, |player| player.bg(rgb(body)))
            .when(shader, |player| {
                player
                    .child(
                        gradient(
                            true,
                            &[(0., black(0.42)), (0.55, black(0.22)), (1., black(0.28))],
                        )
                        .bottom(px(PROGRESS + CONTROLS)),
                    )
                    .child(
                        div()
                            .absolute()
                            .left_0()
                            .bottom_0()
                            .w(px(NAV_WIDTH))
                            .h(px(PROGRESS + CONTROLS))
                            .bg(black(0.4)),
                    )
            })
            .child(playing)
            .child(self.player_top_buttons(source, cx))
            .child(self.player_controls(source, &track, footer, view, cx))
            .child(self.player_progress(source, &track, footer, cx))
            .children(
                self.ui
                    .player
                    .volume_open
                    .then(|| self.volume_fader(source, &track, shader, view, cx)),
            )
            .child(self.volume_button(&track, cx))
            .into_any_element()
    }

    fn cover_view(&self, size: f32, glow: bool) -> AnyElement {
        let plate = if glow { size * 0.84 } else { size };
        let cover = &self.ui.player.cover;
        let layer = |image: &Arc<RenderImage>| {
            contain(image, 4.)
                .absolute()
                .inset_0()
                .rounded(px(4.))
                .bg(rgb(0x1a1a1a))
                .shadow(vec![shadow(8., 24., black(0.45))])
        };
        let base = match &cover.shown {
            Some(image) => layer(image).into_any_element(),
            None => div()
                .absolute()
                .inset_0()
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(4.))
                .bg(rgb(0x1a1a1a))
                .shadow(vec![shadow(8., 24., black(0.45))])
                .child(flat("♪").size(rem(3.)).color(rgb(0x666666)))
                .into_any_element(),
        };
        div()
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .relative()
            .size(px(size))
            .children(if glow { self.backdrop_picture() } else { None })
            .child(div().relative().size(px(plate)).child(base).children(
                cover.incoming.as_ref().map(|(image, at)| {
                    let t = (at.elapsed().as_secs_f32() / 0.55).min(1.0);
                    layer(image).opacity(bezier(t, 0.25, 0.1, 0.25, 1.0))
                }),
            ))
            .into_any_element()
    }

    fn lyrics_view(
        &mut self,
        source: Source,
        title: &str,
        artist: &str,
        view: View,
        window: &mut Window,
    ) -> AnyElement {
        let at = self.ui.player.sources[source as usize].shown_ms;
        let lyrics = &mut self.ui.player.lyrics;
        let status = |text: String| {
            para(text)
                .size(view.fluid(1.2, 2.4, 1.7))
                .weight(600.)
                .color(white(0.62))
                .into_any_element()
        };
        let content = if lyrics.busy {
            status("Loading lyrics…".into())
        } else if let Some(document) = lyrics
            .document
            .as_ref()
            .filter(|document| document.available)
        {
            let synced = matches!(
                document.sync_type.as_str(),
                "LINE_SYNCED" | "SYLLABLE_SYNCED"
            );
            let current = if synced {
                document
                    .lines
                    .iter()
                    .take_while(|line| line.start_time_ms as f64 <= at)
                    .count()
                    .saturating_sub(1)
            } else {
                0
            };
            if current != lyrics.line {
                lyrics.moved = (current == lyrics.line + 1).then(Instant::now);
                lyrics.line = current;
            }
            let moved = lyrics
                .moved
                .map_or(1.0, |at| at.elapsed().as_secs_f32() / 0.45);
            if moved < 1.0 {
                window.request_animation_frame();
            }
            // Font size, opacity and color of the previous, current and next line.
            let look = |role: usize| match role {
                0 => (view.fluid(1.15, 2.5, 1.7), 0.56, alpha(0xe8e8e8, 0.58)),
                1 => (view.fluid(1.7, 3.5, 2.45), 1.0, white(1.0)),
                _ => (view.fluid(1.15, 2.5, 1.7), 0.5, alpha(0xe8e8e8, 0.5)),
            };
            let line = |role: usize| {
                let index = (current + role).checked_sub(1)?;
                let words = document.lines.get(index)?.words.clone();
                let (size, opacity, color) = look(role);
                // Each line had the next role before the song moved on.
                let (from_size, from_opacity, from_color) = if role < 2 {
                    look(role + 1)
                } else {
                    (size, opacity, color)
                };
                let ease = bezier(moved.min(1.0), 0.25, 0.1, 0.25, 1.0);
                let grow = bezier(moved.min(1.0), 0.22, 1.0, 0.36, 1.0);
                Some(
                    div()
                        .px(px(12.))
                        .w_full()
                        .opacity(from_opacity + (opacity - from_opacity) * ease)
                        .child(
                            para(words)
                                .break_words()
                                .clamp(2)
                                .leading(1.15)
                                .size(from_size + (size - from_size) * grow)
                                .weight(if role == 1 { 800. } else { 600. })
                                .spacing(if role == 1 { -0.02 } else { 0. })
                                .color(mix_hsla(from_color, color, ease)),
                        ),
                )
            };
            let row = |role: usize| line(role).unwrap_or_else(div);
            div()
                .flex()
                .flex_col()
                .gap(px(rem(0.45)))
                .w_full()
                .max_w(px(rem(60.)))
                .child(row(0))
                .child(row(1))
                .child(row(2))
                .into_any_element()
        } else {
            status(
                lyrics
                    .error
                    .clone()
                    .unwrap_or_else(|| "Lyrics aren't available for this track".into()),
            )
        };
        div()
            .relative()
            .top(px(-10.))
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .ml(px(72.))
            .child(
                div()
                    .relative()
                    .top(px(-6.))
                    .flex()
                    .flex_col()
                    .gap(px(4.))
                    .mb(px(34.))
                    .px(px(12.))
                    .child(
                        txt(title.to_string())
                            .size(view.fluid(1.35, 2.8, 2.))
                            .weight(800.)
                            .spacing(-0.02)
                            .color(white(1.)),
                    )
                    .child(
                        txt(artist.to_string())
                            .size(view.fluid(1., 2., 1.35))
                            .weight(600.)
                            .color(white(0.78)),
                    ),
            )
            .child(content)
            .into_any_element()
    }

    fn player_top_buttons(&self, source: Source, cx: &mut Context<Self>) -> AnyElement {
        let pill = |id: &'static str, title: &'static str, sheet: Sheet| {
            div()
                .id(id)
                .flex()
                .items_center()
                .h(px(56.))
                .rounded_full()
                .border_1()
                .border_color(white(0.16))
                .bg(alpha(0x0c0c0c, 0.55))
                .text_color(white(1.))
                .cursor_pointer()
                .hover(|style| style.bg(white(0.12)))
                .tooltip(move |_, cx| cx.new(|_| NavTooltip(title.into())).into())
                .on_click(
                    cx.listener(move |home, _, window, cx| home.open_sheet(sheet, window, cx)),
                )
        };
        let row = div().absolute().top(px(18.)).right(px(20.));
        match source {
            Source::Spotify => row
                .flex()
                .gap(px(10.))
                .children(
                    [
                        ("Queue", glyphs::QUEUE, Sheet::Queue),
                        ("Playlists", glyphs::PLAYLISTS, Sheet::Playlists),
                    ]
                    .map(|(name, svg, sheet)| {
                        pill(name, name, sheet)
                            .px(px(16.))
                            .gap(px(10.))
                            .child(icon(svg, 26.))
                            .child(label(name).size(rem(1.)).weight(650.))
                    }),
                )
                .into_any_element(),
            Source::YouTube => div()
                .child(
                    pill("youtube-explore", "Search YouTube Music", Sheet::Explore)
                        .absolute()
                        .top(px(18.))
                        .right(px(180.))
                        .px(px(15.))
                        .gap(px(8.))
                        .child(
                            label("YT")
                                .size(rem(0.78))
                                .weight(900.)
                                .color(rgb(0xff0033)),
                        )
                        .child(label("Explore").size(rem(0.95)).weight(700.)),
                )
                .child(
                    pill("youtube-library", "Saved YouTube Music", Sheet::Library)
                        .absolute()
                        .top(px(18.))
                        .right(px(20.))
                        .px(px(15.))
                        .gap(px(8.))
                        .child(
                            label("▦")
                                .size(rem(1.25))
                                .weight(900.)
                                .color(rgb(SPOTIFY_GREEN)),
                        )
                        .child(label("Library").size(rem(0.95)).weight(700.)),
                )
                .into_any_element(),
            Source::Media => div().into_any_element(),
        }
    }

    fn player_controls(
        &self,
        source: Source,
        track: &Track,
        footer: Hsla,
        view: View,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let live = source != Source::Media;
        let has_id = |id: &Option<String>| id.is_some();
        let lyrics = live
            && (self
                .spotify_status
                .as_ref()
                .is_some_and(|status| has_id(&status.current_item_id))
                || self
                    .youtube_status
                    .as_ref()
                    .is_some_and(|status| has_id(&status.current_item_id)));
        let green: Hsla = rgb(SPOTIFY_GREEN).into();
        let button = |id: &'static str, svg: &'static str, size: f32, on: bool| {
            div()
                .id(id)
                .size(px(BUTTON))
                .flex()
                .items_center()
                .justify_center()
                .rounded_full()
                .cursor_pointer()
                .text_color(if on { green } else { white(0.92) })
                .when(!on, |button| {
                    button.hover(|style| style.text_color(white(1.)))
                })
                .active(|style| style)
                .child(icon(svg, size).pressable(BUTTON))
        };
        let mut row: Vec<Option<AnyElement>> = Vec::new();
        if live {
            let added = self.ui.sheets.membership(track);
            let add = if added {
                button("player-add", "", 0., false).child(
                    div()
                        .size(px(48.))
                        .rounded_full()
                        .flex()
                        .items_center()
                        .justify_center()
                        .bg(green)
                        .child(
                            icon(glyphs::CHECK, 28.).color(rgb(self
                                .ui
                                .player
                                .cover
                                .footer
                                .value())),
                        ),
                )
            } else {
                button("player-add", glyphs::ADD, 56., false)
            };
            row.push(Some(
                if track.id.is_some() {
                    add.on_click(cx.listener(move |home, _, window, cx| {
                        home.open_sheet(Sheet::Add(source), window, cx)
                    }))
                } else {
                    add.opacity(0.35).cursor_default()
                }
                .into_any_element(),
            ));
            row.push(Some(
                button("player-shuffle", glyphs::SHUFFLE, 56., track.shuffle)
                    .on_click(cx.listener(move |home, _, _, cx| home.player_shuffle(source, cx)))
                    .into_any_element(),
            ));
        } else {
            row.push(None);
        }
        row.push(Some(
            button("player-previous", glyphs::PREVIOUS, 56., false)
                .on_click(cx.listener(move |home, _, _, cx| home.player_previous(source, cx)))
                .into_any_element(),
        ));
        row.push(Some(
            button(
                "player-toggle",
                if track.playing {
                    glyphs::PAUSE
                } else {
                    glyphs::PLAY
                },
                60.,
                false,
            )
            .on_click(cx.listener(move |home, _, _, cx| home.player_toggle(source, cx)))
            .into_any_element(),
        ));
        row.push(Some(
            button("player-next", glyphs::NEXT, 56., false)
                .on_click(cx.listener(move |home, _, _, cx| home.player_next(source, cx)))
                .into_any_element(),
        ));
        if live {
            row.push(Some(
                button(
                    "player-like",
                    if track.saved {
                        glyphs::HEART_FILLED
                    } else {
                        glyphs::HEART_OUTLINE
                    },
                    56.,
                    track.saved,
                )
                .on_click(cx.listener(move |home, _, _, cx| home.player_like(source, cx)))
                .into_any_element(),
            ));
        } else {
            row.push(None);
        }
        if lyrics {
            let state = &self.ui.player.lyrics;
            let missing = state
                .error
                .as_deref()
                .is_some_and(|error| error.contains("aren't available"));
            let toggle = button(
                "player-lyrics",
                if missing {
                    glyphs::MIC_OFF
                } else {
                    glyphs::MIC
                },
                48.,
                state.open,
            );
            row.push(Some(
                if track.id.is_some() {
                    toggle.on_click(cx.listener(|home, _, _, cx| {
                        home.ui.player.lyrics.open = !home.ui.player.lyrics.open;
                        cx.notify();
                    }))
                } else {
                    toggle.opacity(0.35).cursor_default()
                }
                .into_any_element(),
            ));
        }
        // Equal columns that shrink below the button size in narrow windows.
        let count = row.len() as f32;
        let room = view.w - NAV_WIDTH - 48.0;
        let limit = match row.len() {
            7 => 980.0,
            6 => 860.0,
            _ => 720.0_f32,
        };
        let width = (count * BUTTON + (count - 1.0) * 12.0).min(limit).min(room);
        let column = (width - (count - 1.0) * 12.0) / count;
        let start = 24.0 + (room - width) / 2.0;
        div()
            .absolute()
            .left(px(NAV_WIDTH))
            .right_0()
            .bottom_0()
            .h(px(CONTROLS))
            .bg(footer)
            .children(row.into_iter().enumerate().filter_map(|(index, button)| {
                let left = start + index as f32 * (column + 12.0) + (column - BUTTON) / 2.0;
                Some(
                    div()
                        .absolute()
                        .top(px((CONTROLS - BUTTON) / 2.0))
                        .left(px(left))
                        .child(button?),
                )
            }))
            .into_any_element()
    }

    fn player_progress(
        &self,
        source: Source,
        track: &Track,
        footer: Hsla,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let duration = track.duration.unwrap_or(0) as f64;
        let enabled = track.controllable && duration > 0.0;
        let player = &self.ui.player;
        let share = |ms: f64| {
            if duration > 0.0 {
                (ms / duration).clamp(0.0, 1.0) as f32
            } else {
                0.0
            }
        };
        let played = share(player.sources[source as usize].shown_ms);
        let scrub = share(player.scrub_ms);
        let active = enabled && (player.progress_hovered || player.progress_dragging);
        let at = |share: f32| {
            div()
                .absolute()
                .left(gpui::relative(share))
                .top(px(PROGRESS / 2.))
                .size(px(0.))
        };
        let tooltip = SharedString::from(clock_time(player.scrub_ms as u64));
        div()
            .id("player-progress")
            .absolute()
            .left(px(NAV_WIDTH))
            .right_0()
            .bottom(px(CONTROLS))
            .h(px(PROGRESS))
            .bg(footer)
            .when(!enabled, |bar| bar.opacity(0.45))
            .child(div().absolute().inset_0().bg(white(0.14)))
            .child(
                div()
                    .absolute()
                    .left_0()
                    .top_0()
                    .bottom_0()
                    .w(gpui::relative(played))
                    .bg(rgb(if active { SPOTIFY_GREEN } else { 0xffffff })),
            )
            .when(active && scrub > played, |bar| {
                bar.child(
                    div()
                        .absolute()
                        .top_0()
                        .bottom_0()
                        .left(gpui::relative(played))
                        .w(gpui::relative(scrub - played))
                        .bg(white(1.)),
                )
            })
            .when(active, |bar| {
                bar.child(
                    at(played).child(
                        div()
                            .absolute()
                            .left(px(-14.))
                            .top(px(-14.))
                            .size(px(28.))
                            .rounded_full()
                            .bg(white(1.))
                            .shadow(vec![shadow(2., 8., black(0.4))]),
                    ),
                )
                .child(at(scrub).child(progress_tooltip(tooltip)))
            })
            .when(enabled, |bar| {
                bar.cursor_pointer()
                    .child(pointer_area(cx, move |home, pointer, _, cx| {
                        let duration = home.track(source).duration.unwrap_or(0) as f64;
                        let player = &mut home.ui.player;
                        let target = f64::from(pointer.across()) * duration;
                        match pointer.phase {
                            Phase::Down if pointer.inside => {
                                player.progress_dragging = true;
                                player.scrub_ms = target;
                            }
                            Phase::Move if player.progress_dragging || pointer.inside => {
                                player.progress_hovered = pointer.inside;
                                player.scrub_ms = target;
                            }
                            Phase::Move if player.progress_hovered => {
                                player.progress_hovered = false
                            }
                            Phase::Up if player.progress_dragging => {
                                player.progress_dragging = false;
                                player.progress_hovered = pointer.inside;
                                player.scrub_ms = target;
                                home.player_seek(source, target, cx);
                            }
                            _ => return,
                        }
                        let player = &mut home.ui.player;
                        if player.progress_dragging {
                            let state = &mut player.sources[source as usize];
                            state.shown_ms = target;
                            state.seek_hold = Some(target);
                        }
                        cx.notify();
                    }))
            })
            .into_any_element()
    }

    fn volume_button(&self, track: &Track, cx: &mut Context<Self>) -> AnyElement {
        let muted = track.volume == 0;
        let title = if muted { "Muted" } else { "Volume" };
        div()
            .id("player-volume")
            .absolute()
            .right(px(18.))
            .bottom(px(22.))
            .size(px(BUTTON))
            .flex()
            .items_center()
            .justify_center()
            .cursor_pointer()
            .text_color(white(if self.ui.player.volume_open { 1. } else { 0.92 }))
            .hover(|style| style.text_color(white(1.)))
            .active(|style| style)
            .tooltip(move |_, cx| cx.new(|_| NavTooltip(title.into())).into())
            .on_click(cx.listener(|home, _, _, cx| {
                home.ui.player.volume_open = !home.ui.player.volume_open;
                cx.notify();
            }))
            .child(icon(if muted { glyphs::MUTED } else { glyphs::VOLUME }, 56.).pressable(BUTTON))
            .into_any_element()
    }

    fn volume_fader(
        &self,
        source: Source,
        track: &Track,
        shader: bool,
        view: View,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let height = view.h - 16.0 - 166.0;
        // Below the number, which the track overlaps by 10 px.
        let track_top = 10.0 + 20.0 + rem(2.05) - 10.0;
        let track_height = (height - track_top - 8.0).max(120.0);
        let travel = track_height - THUMB;
        let thumb_top = f32::from(100 - track.volume.min(100)) / 100.0 * travel;
        let dragging = self.ui.player.fader_dragging;
        let ticks = |right: bool| {
            div()
                .absolute()
                .inset_0()
                .children((0..21).map(move |index| {
                    let (width, plain, shaded) = match index {
                        0 | 10 | 20 => (11., 0.3, 0x6a6a6a),
                        _ if index % 5 == 0 => (8., 0.22, 0x5a5a5a),
                        _ => (5., 0.14, 0x4a4a4a),
                    };
                    let top = THUMB / 2.0 + index as f32 * (travel - 1.0) / 20.0;
                    let left = if right { 100.0 - 14.0 } else { 14.0 - width };
                    div()
                        .absolute()
                        .top(px(top))
                        .left(px(left))
                        .w(px(width))
                        .h(px(1.))
                        .bg(if shader {
                            rgb(shaded).into()
                        } else {
                            white(plain)
                        })
                }))
        };
        let grow = if dragging { 1.02 } else { 1.0 };
        let panel = div()
            .id("volume-panel")
            .absolute()
            .top(px(16.))
            .right(px(12.))
            .w(px(124.))
            .h(px(height))
            .rounded(px(18.))
            .occlude()
            .bg(rgb(self.ui.player.cover.footer.value()))
            .shadow(vec![shadow(18., 40., black(0.45))])
            .child(
                div().absolute().top(px(30.)).left_0().right_0().child(
                    txt(track.volume.to_string())
                        .size(rem(2.05))
                        .weight(750.)
                        .leading(1.)
                        .center()
                        .color(white(1.)),
                ),
            )
            .child(
                div()
                    .absolute()
                    .top(px(track_top))
                    .left(px(12.))
                    .w(px(100.))
                    .h(px(track_height))
                    .when(!track.controllable, |track| track.opacity(0.45))
                    .child(ticks(false))
                    .child(ticks(true))
                    .child(
                        div()
                            .absolute()
                            .left(px(40.))
                            .w(px(20.))
                            .top(px(THUMB / 2.0))
                            .h(px(travel))
                            .rounded(px(10.))
                            .map(|line| {
                                if shader {
                                    line.bg(rgb(0x3a3a3a)).border_1().border_color(mix_hsla(
                                        rgb(0x3a3a3a).into(),
                                        white(1.),
                                        0.06,
                                    ))
                                } else {
                                    line.bg(white(0.16))
                                }
                            }),
                    )
                    .child(
                        div()
                            .absolute()
                            .left(px(50. - 25.5 * grow))
                            .top(px(thumb_top + THUMB / 2.0 * (1.0 - grow)))
                            .w(px(51. * grow))
                            .h(px(THUMB * grow))
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded(px(6.))
                            .border_1()
                            .border_color(mix_hsla(rgb(0x424242).into(), white(1.), 0.1))
                            .bg(rgb(if dragging { 0x4a4a4a } else { 0x424242 }))
                            .shadow(vec![if dragging {
                                shadow(3., 8., black(0.42))
                            } else {
                                shadow(2., 5., black(0.38))
                            }])
                            .child(
                                div()
                                    .w(gpui::relative(0.72))
                                    .h(px(2.))
                                    .rounded(px(1.))
                                    .bg(white(0.92)),
                            ),
                    )
                    .when(track.controllable, |area| {
                        area.cursor_pointer().child(pointer_area(
                            cx,
                            move |home, pointer, _, cx| {
                                let player = &mut home.ui.player;
                                match pointer.phase {
                                    Phase::Down if pointer.inside => player.fader_dragging = true,
                                    Phase::Move | Phase::Up if player.fader_dragging => {}
                                    _ => return,
                                }
                                if pointer.phase != Phase::Up {
                                    let height = f32::from(pointer.bounds.size.height);
                                    let y = f32::from(pointer.at.y - pointer.bounds.top())
                                        - THUMB / 2.0;
                                    let share =
                                        1.0 - (y / (height - THUMB).max(1.0)).clamp(0.0, 1.0);
                                    let volume = (share * 100.0).round() as u8;
                                    player.sources[source as usize].volume.set(volume);
                                    player.volume_wanted = Some(volume);
                                    if home.live_volume(source) {
                                        home.flush_volume(source, false, cx);
                                    }
                                } else {
                                    player.fader_dragging = false;
                                    home.flush_volume(source, true, cx);
                                }
                                cx.notify();
                            },
                        ))
                    }),
            );
        div()
            .absolute()
            .inset_0()
            .child(
                div()
                    .id("volume-backdrop")
                    .absolute()
                    .inset_0()
                    .occlude()
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|home, _, _, cx| {
                            home.ui.player.volume_open = false;
                            cx.notify();
                        }),
                    ),
            )
            .child(panel)
            .into_any_element()
    }
}

fn progress_tooltip(text: SharedString) -> AnyElement {
    // A zero-width anchor: the bubble centers itself on it with equal negative margins.
    div()
        .absolute()
        .bottom(px(14.))
        .left(px(-100.))
        .w(px(200.))
        .flex()
        .flex_col()
        .items_center()
        .child(
            div()
                .px(px(16.))
                .py(px(8.))
                .rounded(px(6.))
                .bg(rgb(0x282828))
                .shadow(vec![shadow(4., 12., black(0.45))])
                .child(
                    flat(text)
                        .size(rem(1.44))
                        .weight(600.)
                        .leading(1.)
                        .color(white(1.)),
                ),
        )
        .child(
            gpui::canvas(
                |_, _, _| (),
                |bounds, (), window, _| {
                    let mut path = gpui::PathBuilder::fill();
                    path.move_to(bounds.origin);
                    path.line_to(bounds.top_right());
                    path.line_to(gpui::point(bounds.center().x, bounds.bottom()));
                    path.close();
                    if let Ok(path) = path.build() {
                        window.paint_path(path, rgb(0x282828));
                    }
                },
            )
            .absolute()
            .top_full()
            .w(px(12.))
            .h(px(6.)),
        )
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn media_app_names_are_readable() {
        assert_eq!(friendly_source("Microsoft.ZuneMusic"), "Zune Music");
        assert_eq!(friendly_source("chrome.exe"), "chrome");
        assert_eq!(friendly_source(r"C:\Apps\MediaPlayer.EXE"), "Media Player");
        assert_eq!(friendly_source(" "), "System media");
    }

    #[test]
    fn progress_ignores_small_differences_and_follows_seeks() {
        let track = |progress| Track {
            progress: Some(progress),
            duration: Some(200_000),
            ..Default::default()
        };
        let mut state = SourceState::new();
        state.sync(&track(50_000), "a".into(), false, true);
        assert_eq!(state.shown_ms, 50_000.0);
        state.sync(&track(52_000), "a".into(), false, true);
        assert_eq!(
            state.shown_ms, 50_000.0,
            "a small difference is not worth a jump"
        );
        state.sync(&track(90_000), "a".into(), false, true);
        assert_eq!(state.shown_ms, 90_000.0);
        state.sync(&track(500), "a".into(), false, true);
        assert_eq!(state.shown_ms, 500.0, "the song started again");
        state.sync(&track(700), "b".into(), false, true);
        assert_eq!(state.shown_ms, 700.0);
    }
}
