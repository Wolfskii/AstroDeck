//! Settings: the section list on the left and one page of cards on the right.
use super::{glyphs, kit::*, pickers::*, scroll, text::*, SIDE_INSET};
use crate::{
    settings::Change,
    text_input::{InputEvent, TextInput},
    Home,
};
use gpui::{
    div, prelude::*, px, relative, rgb, AnyElement, Context, Div, Entity, Hsla, RenderImage,
    ScrollHandle, SharedString, Stateful, Window,
};
use std::collections::HashMap;
use std::sync::{Arc, OnceLock};
use std::time::Duration;

/// Id, name and description of every background, in the order of the settings page.
pub const BACKGROUNDS: [(&str, &str, &str); 27] = [
    (
        "off",
        "Off",
        "Solid color from the cover art. Best for performance.",
    ),
    (
        "mesh-gradient",
        "Mesh Gradient",
        "Flowing color spots from the cover art.",
    ),
    (
        "dithering",
        "Dithering",
        "Animated dither pattern in cover-art colors.",
    ),
    (
        "neuro-noise",
        "Neuro Noise",
        "Glowing web of lines tinted by the cover.",
    ),
    (
        "grain-gradient",
        "Grain Gradient",
        "Grainy animated bands from the cover palette.",
    ),
    (
        "metaballs",
        "Metaballs",
        "Merging blobs in cover-art colors.",
    ),
    (
        "pulsing-border",
        "Pulsing Border",
        "Glowing animated border around the cover art.",
    ),
    (
        "fluted-glass",
        "Fluted Glass",
        "Ribbed glass over the cover art, slowly animated.",
    ),
    (
        "water",
        "Water",
        "Caustic water over the cover art, tinted by its colors.",
    ),
    (
        "liquid-gradient",
        "Liquid Gradient",
        "Flowing liquid color fields from the cover palette.",
    ),
    (
        "aurora",
        "Aurora",
        "Night sky with curtains of light and stars, tinted by the cover.",
    ),
    (
        "cosmos",
        "Cosmos",
        "A slowly turning galaxy of particles in cover-art colors.",
    ),
    (
        "warp",
        "Warp",
        "Hyperspace streaks flying toward you, tinted by the cover.",
    ),
    (
        "prism",
        "Prism",
        "Floating crystals lit by the cover palette.",
    ),
    (
        "horizon",
        "Horizon",
        "Neon grid and a banded sun, colored from the cover art.",
    ),
    (
        "helix",
        "Helix",
        "A double helix of particles twisting in cover-art colors.",
    ),
    (
        "kaleido",
        "Kaleido",
        "Mirrored color shards that spin with the cover palette.",
    ),
    (
        "spectrum",
        "Spectrum",
        "Circular equalizer bars that rise and spin with the cover palette.",
    ),
    (
        "bokeh",
        "Bokeh",
        "Soft glowing orbs that drift through the cover palette.",
    ),
    (
        "ripple",
        "Ripple",
        "Shockwave rings expanding from the center of the track.",
    ),
    (
        "plasma",
        "Plasma",
        "Classic liquid plasma visualizer tinted by the cover.",
    ),
    (
        "silk",
        "Silk",
        "Iridescent folds that drift like fabric in the cover palette.",
    ),
    (
        "vortex",
        "Vortex",
        "A spiral tunnel pulling inward, colored from the cover art.",
    ),
    (
        "mosaic",
        "Mosaic",
        "Shifting stained-glass cells in cover-art colors.",
    ),
    (
        "rain",
        "Rain",
        "Falling streaks tinted by the cover, drifting with a light wind.",
    ),
    (
        "embers",
        "Embers",
        "Sparks rising and wandering through the cover palette.",
    ),
    (
        "lattice",
        "Lattice",
        "Wireframe crystals turning slowly in cover-art colors.",
    ),
];

const SECTIONS: [(&str, &str, &str); 10] = [
    ("general", "General", glyphs::SECTION_GENERAL),
    ("appearance", "Appearance", glyphs::SECTION_APPEARANCE),
    ("performance", "Performance", glyphs::SECTION_PERFORMANCE),
    ("aiStatus", "AI status", glyphs::SECTION_AI),
    ("clock", "Home", glyphs::SECTION_CLOCK),
    ("customViews", "Apps", glyphs::SECTION_VIEWS),
    ("updates", "Updates", glyphs::SECTION_UPDATES),
    ("spotify", "Spotify", glyphs::SECTION_SPOTIFY),
    ("youtubeMusic", "YouTube Music", glyphs::SECTION_YOUTUBE),
    ("teams", "Microsoft Teams", glyphs::SECTION_TEAMS),
];

const NAV: f32 = 248.0;
const TICK: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16"><path fill="none" stroke="#fff" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round" d="M3.5 8.5 6.5 11.5 12.5 4.8"/></svg>"##;

/// The colors of the light and the dark theme.
#[derive(Clone, Copy)]
pub struct Look {
    pub dark: bool,
    pub surface: u32,
    pub ink: u32,
    pub muted: u32,
    pub line: Hsla,
    pub sidebar: u32,
    pub sidebar_text: u32,
    pub sidebar_muted: u32,
    pub sidebar_hover: u32,
    pub sidebar_active: u32,
    pub blue: u32,
    pub blue_hover: u32,
    pub blue_soft: Hsla,
    pub danger: u32,
    pub row_hover: Hsla,
    pub chip: u32,
    pub chip_hover: u32,
    pub track: u32,
    pub thumb: u32,
    pub thumb_border: u32,
    pub check_border: u32,
    pub check_border_hover: u32,
    pub check: u32,
    pub code: u32,
    pub button: u32,
    pub button_hover: u32,
    pub primary: u32,
    pub primary_ink: u32,
    pub primary_hover: u32,
    pub field_border: u32,
    pub field_border_hover: u32,
    pub field: u32,
    pub field_disabled: u32,
    pub error: u32,
    pub ok: u32,
    pub scene_border: u32,
    pub scene_hover: u32,
    pub scene_active: u32,
    pub scene_active_hover: u32,
    pub tag: u32,
    pub tag_ink: u32,
    pub tag_current: u32,
    pub tag_current_ink: u32,
    pub inset: u32,
}

impl Look {
    fn light() -> Self {
        Self {
            dark: false,
            surface: 0xffffff,
            ink: 0x111827,
            muted: 0x1e293b,
            line: alpha(0x111827, 0.14),
            sidebar: 0x0d0d0d,
            sidebar_text: 0xd4d4d4,
            sidebar_muted: 0xa3a3a3,
            sidebar_hover: 0x1a1a1a,
            sidebar_active: 0x262626,
            blue: 0x2563eb,
            blue_hover: 0x1d4ed8,
            blue_soft: alpha(0x2563eb, 0.16),
            danger: 0xdc2626,
            row_hover: rgb(0xf6f7f9).into(),
            chip: 0xe8eaee,
            chip_hover: 0xd7dbe3,
            track: 0xd5d9e1,
            thumb: 0xffffff,
            thumb_border: 0x111827,
            check_border: 0x9aa3b2,
            check_border_hover: 0x64748b,
            check: 0xffffff,
            code: 0xf3f4f6,
            button: 0xc5cad3,
            button_hover: 0xb4bac4,
            primary: 0x111111,
            primary_ink: 0xffffff,
            primary_hover: 0x2a2a2a,
            field_border: 0xc5cad3,
            field_border_hover: 0x9aa3b2,
            field: 0xffffff,
            field_disabled: 0xf8f9fb,
            error: 0xb91c1c,
            ok: 0x15803d,
            scene_border: 0xc5cad3,
            scene_hover: 0xf7f8fa,
            scene_active: 0xeef0f3,
            scene_active_hover: 0xe7eaee,
            tag: 0x94a3b8,
            tag_ink: 0x0f172a,
            tag_current: 0x111111,
            tag_current_ink: 0xffffff,
            inset: 0xf3f4f6,
        }
    }

    fn dark() -> Self {
        Self {
            dark: true,
            surface: 0x16171d,
            ink: 0xe8e8f0,
            muted: 0xa8aec0,
            line: white(0.1),
            sidebar: 0x08090c,
            sidebar_text: 0xc5c8d4,
            sidebar_muted: 0x8b90a0,
            sidebar_hover: 0x15161c,
            sidebar_active: 0x22232c,
            blue: 0x3b82f6,
            blue_hover: 0x2563eb,
            blue_soft: alpha(0x3b82f6, 0.22),
            danger: 0xf87171,
            row_hover: white(0.04),
            chip: 0x1e1f27,
            chip_hover: 0x2a2b35,
            track: 0x2a2c36,
            thumb: 0x111318,
            thumb_border: 0xe8e8f0,
            check_border: 0x6b7280,
            check_border_hover: 0x9ca3af,
            check: 0x1a1b22,
            code: 0x22232c,
            button: 0x2a2c36,
            button_hover: 0x363846,
            primary: 0xe8e8f0,
            primary_ink: 0x111318,
            primary_hover: 0xf4f4f8,
            field_border: 0x3a3d4a,
            field_border_hover: 0x525566,
            field: 0x1a1b22,
            field_disabled: 0x121318,
            error: 0xfca5a5,
            ok: 0x4ade80,
            scene_border: 0x3a3d4a,
            scene_hover: 0x1e1f27,
            scene_active: 0x25262f,
            scene_active_hover: 0x2c2d38,
            tag: 0x4b5563,
            tag_ink: 0xf8fafc,
            tag_current: 0xe8e8f0,
            tag_current_ink: 0x111318,
            inset: 0x121318,
        }
    }

    pub fn bar(&self) -> scroll::Bar {
        if self.dark {
            return scroll::Bar {
                thumb: rgb(0x9f9f9f).into(),
                track: rgb(0x2c2c2c).into(),
            };
        }
        scroll::Bar {
            thumb: rgb(0x8b8b8b).into(),
            track: rgb(0xfcfcfc).into(),
        }
    }
}

/// What the settings page waits for from Spotify, to say afterwards what was done.
#[derive(Clone, Copy, PartialEq)]
pub enum SpotifyTask {
    Connect,
    Disconnect,
    SaveClient { cleared: bool },
    Login { official: bool },
}

pub struct SettingsState {
    pub scroll: ScrollHandle,
    pub scroll_to: Option<f32>,
    /// Frames to draw soon because sizes are only known after the first one.
    pub settle: u8,
    /// The button under the pointer, which is lifted a little.
    hover: Option<SharedString>,
    slider: Option<&'static str>,
    steps: HashMap<SharedString, Transition>,
    pub error: Option<String>,
    pub pickers: Pickers,
    pub apps: super::apps::AppsState,
    pub location: Entity<TextInput>,
    pub copilot_token: Entity<TextInput>,
    pub copilot_message: String,
    pub client_id: Entity<TextInput>,
    pub spotify_task: Option<SpotifyTask>,
    pub spotify_hint: Option<String>,
    pub audio_error: Option<String>,
    pub teams_error: Option<String>,
    pub update_error: Option<String>,
    pub notes_scroll: ScrollHandle,
}

impl SettingsState {
    pub fn new(cx: &mut Context<Home>) -> Self {
        let mut input = |placeholder: &str| {
            let input = cx.new(|cx| TextInput::new(placeholder, cx));
            cx.subscribe(&input, |home: &mut Home, input, event, cx| {
                if matches!(event, InputEvent::Submitted) && input == home.ui.settings.location {
                    home.save_location(cx);
                }
                cx.notify();
            })
            .detach();
            input
        };
        let copilot_token = input("GitHub token");
        let (location, client_id) = (
            input("City, for example Stockholm"),
            input("Your Spotify app Client ID"),
        );
        copilot_token.update(cx, |input, _| input.masked = true);
        Self {
            scroll: ScrollHandle::new(),
            scroll_to: None,
            settle: 0,
            hover: None,
            slider: None,
            steps: HashMap::new(),
            error: None,
            pickers: Pickers::new(cx),
            apps: super::apps::AppsState::new(cx),
            location,
            copilot_token,
            copilot_message: String::new(),
            client_id,
            spotify_task: None,
            spotify_hint: None,
            audio_error: None,
            teams_error: None,
            update_error: None,
            notes_scroll: ScrollHandle::new(),
        }
    }
}

fn app_icon() -> Option<&'static Arc<RenderImage>> {
    static ICON: OnceLock<Option<Arc<RenderImage>>> = OnceLock::new();
    ICON.get_or_init(|| {
        crate::media::decode_image(include_bytes!("../../../../src/assets/app-icon.png"), None)
    })
    .as_ref()
}

pub fn title(look: Look, text: impl Into<SharedString>) -> Txt {
    para(text).size(15.68).weight(600.).color(rgb(look.ink))
}

pub fn description(look: Look, text: impl Into<SharedString>) -> Div {
    div()
        .mt(px(4.))
        .child(para(text).size(14.08).leading(1.45).color(rgb(look.muted)))
}

fn words(look: Look, parts: Vec<Piece>) -> Div {
    div()
        .mt(px(4.))
        .child(rich(parts, 14.08, 1.45, look.muted, look.code))
}

fn lead(look: Look, text: &'static str) -> Div {
    div()
        .mt(px(-8.))
        .mb(px(16.))
        .child(para(text).size(15.2).color(rgb(look.muted)))
}

pub fn card(look: Look) -> Div {
    div()
        .flex_none()
        .mb(px(14.))
        .rounded(px(10.))
        .border_1()
        .border_color(look.line)
        .bg(rgb(look.surface))
}

fn padded(look: Look) -> Div {
    card(look).p(px(18.))
}

/// Rows below each other with a line in between.
fn rows(look: Look, rows: Vec<Stateful<Div>>) -> Div {
    let last = rows.len() - 1;
    card(look)
        .overflow_hidden()
        .children(rows.into_iter().enumerate().map(move |(index, row)| {
            row.when(index == 0, |row| row.rounded_t(px(9.)))
                .when(index == last, |row| row.rounded_b(px(9.)))
                .when(index > 0, |row| {
                    row.child(
                        div()
                            .absolute()
                            .top_0()
                            .left_0()
                            .right_0()
                            .h(px(1.))
                            .bg(look.line),
                    )
                })
        }))
}

fn copy(look: Look, heading: &'static str, text: &'static str) -> Div {
    div()
        .flex()
        .flex_col()
        .flex_auto()
        .min_w_0()
        .gap(px(4.))
        .child(title(look, heading))
        .child(description(look, text))
}

/// Cards whose text and buttons share a line when there is room.
fn toolbar(left: Div, right: impl IntoElement) -> Div {
    div()
        .flex()
        .flex_wrap()
        .items_start()
        .justify_between()
        .gap(px(16.))
        .child(left)
        .child(right)
}

fn status_line(look: Look, on: bool, text: impl Into<SharedString>) -> Div {
    div()
        .flex()
        .items_center()
        .gap(px(8.))
        .mt(px(14.))
        .child(div().flex_none().size(px(8.)).rounded_full().bg(rgb(if on {
            0x16a34a
        } else {
            0xf59e0b
        })))
        .child(para(text).size(14.4).color(rgb(look.muted)))
}

pub fn tag(look: Look, text: &'static str, current: bool) -> Div {
    let (back, ink) = if current {
        (look.tag_current, look.tag_current_ink)
    } else {
        (look.tag, look.tag_ink)
    };
    div()
        .flex_none()
        .px(px(14.))
        .py(px(7.))
        .rounded_full()
        .bg(rgb(back))
        .child(
            flat(text)
                .size(12.48)
                .weight(600.)
                .leading(1.2)
                .color(rgb(ink)),
        )
}

#[derive(Clone, Copy, PartialEq)]
pub enum Tone {
    Plain,
    Primary,
    Danger,
}

impl Home {
    pub fn settings_dark(&self, window: &Window) -> bool {
        use gpui::WindowAppearance::{Dark, VibrantDark};
        match self.preferences.settings_theme.as_str() {
            "light" => false,
            "dark" => true,
            _ => matches!(window.appearance(), Dark | VibrantDark),
        }
    }

    pub fn look(&self, window: &Window) -> Look {
        if self.settings_dark(window) {
            Look::dark()
        } else {
            Look::light()
        }
    }

    /// The current value of a short animation towards `to`.
    pub fn step(
        &mut self,
        id: impl Into<SharedString>,
        to: f32,
        ms: u64,
        curve: [f32; 4],
        window: &mut Window,
    ) -> f32 {
        let step = self
            .ui
            .settings
            .steps
            .entry(id.into())
            .or_insert_with(|| Transition::new(to).curve(curve));
        step.set(to, Duration::from_millis(ms));
        if step.active() {
            window.request_animation_frame();
        }
        step.value()
    }

    /// Lifts an element a little while the pointer is over it.
    pub fn lifted(
        &self,
        element: Stateful<Div>,
        id: SharedString,
        by: f32,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let up = self.ui.settings.hover.as_ref() == Some(&id)
            && !PRESSED.load(std::sync::atomic::Ordering::Relaxed);
        element
            .relative()
            .when(up, |element| element.top(px(-by)))
            .on_hover(cx.listener(move |home, inside: &bool, _, cx| {
                let hover = &mut home.ui.settings.hover;
                if *inside {
                    *hover = Some(id.clone());
                } else if hover.as_ref() == Some(&id) {
                    *hover = None;
                }
                cx.notify();
            }))
    }

    #[allow(clippy::too_many_arguments)]
    pub fn button(
        &self,
        look: Look,
        id: impl Into<SharedString>,
        text: impl Into<SharedString>,
        tone: Tone,
        disabled: bool,
        cx: &mut Context<Self>,
        run: impl Fn(&mut Home, &mut Window, &mut Context<Home>) + 'static,
    ) -> Stateful<Div> {
        let id = id.into();
        let (back, hover, ink) = match tone {
            Tone::Plain => (look.button, look.button_hover, look.ink),
            Tone::Primary => (look.primary, look.primary_hover, look.primary_ink),
            Tone::Danger => (look.danger, brighter(look.danger), 0xffffff),
        };
        let glow = if tone == Tone::Primary {
            shadow(6., 16., alpha(0x111827, 0.22))
        } else {
            shadow(4., 12., alpha(0x111827, 0.08))
        };
        // A disabled button fades as one picture, so its text fades toward the page, not the button.
        let faded = |color| {
            if disabled {
                mix(look.surface, color, 0.55)
            } else {
                color
            }
        };
        let (back, ink) = (faded(back), faded(ink));
        let button = div()
            .id(id.clone())
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .min_h(px(44.))
            .py(px(12.))
            .rounded(px(8.))
            .bg(rgb(back))
            // Margins, because layout makes a padded box at least twice as wide as its padding.
            .child(
                div()
                    .mx(px(18.))
                    .child(label(text).size(15.2).weight(500.).color(rgb(ink))),
            );
        if disabled {
            return button.cursor_not_allowed();
        }
        self.lifted(button, id, 1., cx)
            .cursor_pointer()
            .hover(move |style| style.bg(rgb(hover)).shadow(vec![glow.clone()]))
            .on_click(cx.listener(move |home, _, window, cx| {
                run(home, window, cx);
                cx.notify();
            }))
    }

    /// The box of a checkbox. The tick grows in when it is turned on.
    fn check(
        &mut self,
        look: Look,
        id: &'static str,
        on: bool,
        disabled: bool,
        window: &mut Window,
    ) -> Div {
        let grown = self.step(
            id,
            f32::from(u8::from(on)),
            120,
            [0.25, 0.1, 0.25, 1.],
            window,
        );
        let (back, border) = if on {
            (look.blue, look.blue)
        } else {
            (look.check, look.check_border)
        };
        div()
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .size(px(32.))
            .rounded(px(8.))
            .border_2()
            .border_color(rgb(border))
            .bg(rgb(back))
            .when(disabled, |check| check.opacity(0.55))
            .when(!disabled, |check| {
                check.group_hover(id, move |style| {
                    let style = style.shadow(vec![spread(0., 0., 4., alpha(0x2563eb, 0.08))]);
                    if on {
                        style
                            .bg(rgb(look.blue_hover))
                            .border_color(rgb(look.blue_hover))
                    } else {
                        style.border_color(rgb(look.check_border_hover))
                    }
                })
            })
            .when(grown > 0.01, |check| {
                check.child(icon(TICK, 14. * grown).color(rgb(0xffffff)))
            })
    }

    #[allow(clippy::too_many_arguments)]
    fn switch_row(
        &mut self,
        look: Look,
        id: &'static str,
        heading: &'static str,
        text: &'static str,
        on: bool,
        disabled: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
        run: impl Fn(&mut Home, bool, &mut Window, &mut Context<Home>) + 'static,
    ) -> Stateful<Div> {
        self.marked_row(look, None, id, heading, text, on, disabled, window, cx, run)
    }

    /// A row with a checkbox, and a logo in front when there is one.
    #[allow(clippy::too_many_arguments)]
    fn marked_row(
        &mut self,
        look: Look,
        mark: Option<Icon>,
        id: &'static str,
        heading: &'static str,
        text: &'static str,
        on: bool,
        disabled: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
        run: impl Fn(&mut Home, bool, &mut Window, &mut Context<Home>) + 'static,
    ) -> Stateful<Div> {
        let check = self.check(look, id, on, disabled, window);
        div()
            .id(id)
            .group(id)
            .relative()
            .flex()
            .items_center()
            .gap(px(16.))
            .min_h(px(72.))
            .px(px(20.))
            .py(px(18.))
            .when(!disabled, |row| {
                row.cursor_pointer()
                    .hover(move |style| style.bg(look.row_hover))
                    .on_click(cx.listener(move |home, _, window, cx| {
                        run(home, !on, window, cx);
                        cx.notify();
                    }))
            })
            .children(mark)
            .child(copy(look, heading, text))
            .child(check)
    }

    /// A row with a choice between a few options.
    #[allow(clippy::too_many_arguments)]
    fn choice_row(
        &self,
        look: Look,
        id: &'static str,
        heading: &'static str,
        text: &'static str,
        options: &[(&'static str, &'static str)],
        current: &str,
        narrow: bool,
        cx: &mut Context<Self>,
        run: impl Fn(&mut Home, &'static str, &mut Context<Home>) + 'static,
    ) -> Stateful<Div> {
        let run = std::rc::Rc::new(run);
        let buttons = options.iter().map(|&(value, name)| {
            let (active, run) = (value == current, run.clone());
            div()
                .id(value)
                .flex()
                .items_center()
                .justify_center()
                .when(narrow, |button| button.flex_1())
                .min_h(px(36.))
                .px(px(14.))
                .py(px(8.))
                .rounded(px(7.))
                .cursor_pointer()
                .text_color(rgb(if active { look.ink } else { look.muted }))
                .hover(move |style| style.text_color(rgb(look.ink)))
                .when(active, |button| {
                    button
                        .bg(rgb(look.surface))
                        .shadow(vec![shadow(1., 2., alpha(0x111827, 0.12))])
                })
                .on_click(cx.listener(move |home, _, _, cx| {
                    run(home, value, cx);
                    cx.notify();
                }))
                .child(label(name).size(14.08).weight(600.))
                .into_any_element()
        });
        div()
            .id(id)
            .relative()
            .flex()
            .flex_wrap()
            .items_center()
            .gap_x(px(18.))
            .gap_y(px(14.))
            .min_h(px(72.))
            .px(px(20.))
            .py(px(18.))
            .cursor_pointer()
            .hover(move |style| style.bg(look.row_hover))
            .child(copy(look, heading, text))
            .child(
                div()
                    .flex()
                    .flex_none()
                    .when(narrow, |segment| segment.w_full())
                    .p(px(4.))
                    .rounded(px(10.))
                    .border_1()
                    .border_color(look.line)
                    .bg(rgb(look.chip))
                    .children(buttons),
            )
    }

    /// `at` is the position from 0 to 1; `run` gets the new one while dragging.
    #[allow(clippy::too_many_arguments)]
    fn setting_slider(
        &self,
        look: Look,
        id: &'static str,
        value: String,
        at: f32,
        color: u32,
        cx: &mut Context<Self>,
        run: impl Fn(&mut Home, f32, &mut Context<Home>) + 'static,
    ) -> Div {
        use super::pointer::*;
        let bar = |color: Hsla| {
            div()
                .absolute()
                .left_0()
                .top(px(12.))
                .h(px(8.))
                .rounded_full()
                .bg(color)
        };
        div()
            .flex()
            .items_center()
            .gap(px(14.))
            .child(
                div().flex_none().w(px(67.2)).child(
                    txt(value)
                        .size(15.2)
                        .weight(650.)
                        .right()
                        .color(rgb(look.ink)),
                ),
            )
            .child(
                div()
                    .relative()
                    .flex_1()
                    .h(px(32.))
                    .cursor_pointer()
                    .child(bar(rgb(look.track).into()).right_0())
                    .child(bar(rgb(color).into()).w(relative(at)))
                    .child(
                        div()
                            .absolute()
                            .top(px(5.))
                            .left(relative(at))
                            .ml(px(-22. * at))
                            .size(px(22.))
                            .rounded_full()
                            .border_2()
                            .border_color(rgb(look.thumb_border))
                            .bg(rgb(look.thumb))
                            .shadow(vec![shadow(2., 8., alpha(0x111827, 0.22))]),
                    )
                    .child(pointer_area(cx, move |home, pointer, _, cx| {
                        let slider = &mut home.ui.settings.slider;
                        match pointer.phase {
                            Phase::Down if pointer.inside => *slider = Some(id),
                            Phase::Up if *slider == Some(id) => {
                                *slider = None;
                                return;
                            }
                            Phase::Move if *slider == Some(id) => {}
                            _ => return,
                        }
                        // The middle of the thumb stays 11 px away from both ends.
                        let room = f32::from(pointer.bounds.size.width) - 22.;
                        let x = f32::from(pointer.at.x - pointer.bounds.left()) - 11.;
                        run(home, (x / room.max(1.)).clamp(0., 1.), cx);
                        cx.notify();
                    })),
            )
    }

    fn slider_row(look: Look, id: &'static str) -> Stateful<Div> {
        div()
            .id(id)
            .relative()
            .flex()
            .flex_col()
            .gap(px(14.))
            .px(px(20.))
            .py(px(18.))
            .cursor_default()
            .hover(move |style| style.bg(look.row_hover))
    }

    /// The look of a text field. `height` is its smallest height.
    pub fn text_field(
        &self,
        look: Look,
        input: &Entity<TextInput>,
        disabled: bool,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let focused = input.read(cx).is_focused(window);
        super::sheets::field(input, cx)
            .min_h(px(44.))
            .px(px(14.))
            .py(px(12.))
            .rounded(px(8.))
            .border_1()
            .border_color(rgb(if focused {
                look.blue
            } else {
                look.field_border
            }))
            .when(!focused && !disabled, |field| {
                field.hover(move |style| style.border_color(rgb(look.field_border_hover)))
            })
            .when(focused, |field| {
                field.shadow(vec![spread(0., 0., 3., look.blue_soft)])
            })
            .bg(rgb(if disabled {
                look.field_disabled
            } else {
                look.field
            }))
            .text_size(px(15.2))
            .line_height(px(17.))
            .text_color(rgb(look.ink))
    }

    fn wide_field(
        &self,
        look: Look,
        input: &Entity<TextInput>,
        disabled: bool,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Div {
        self.text_field(look, input, disabled, window, cx)
            .flex_grow()
            .flex_shrink()
            .flex_basis(px(220.))
    }

    pub fn open_section(&mut self, section: &str) {
        self.settings_section = section.into();
        self.ui.settings.scroll.set_offset(Default::default());
        self.ui.settings.settle = 3;
    }

    pub fn settings_view(
        &mut self,
        view: View,
        height: f32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let look = self.look(window);
        let narrow = view.w <= 720.;
        let handle = self.ui.settings.scroll.clone();
        if self.ui.settings.settle > 0 {
            self.ui.settings.settle -= 1;
            window.request_animation_frame();
        }
        if let Some(to) = self.ui.settings.scroll_to {
            let limit = f32::from(handle.max_offset().height);
            handle.set_offset(gpui::point(px(0.), px(-to.min(limit))));
        }
        let scrolled = if scroll::overflows(&handle) { 15. } else { 0. };
        // Inside the page: its padding is 24 and 32 px on each side, its border 1.
        // The sections and "Back to deck" set the least height; a lower window cuts the page off there.
        let height = if narrow { height } else { height.max(630.) };
        let width = view.w - SIDE_INSET - if narrow { 0. } else { NAV } - scrolled - 48. - 2. - 64.;
        let section = self.settings_section.clone();
        let heading = SECTIONS
            .iter()
            .find(|known| known.0 == section)
            .map_or("General", |known| known.1);
        let page: Vec<AnyElement> = match section.as_str() {
            "appearance" => self.appearance_section(look, width, narrow, window, cx),
            "performance" => self.performance_section(look, narrow, window, cx),
            "aiStatus" => self.ai_section(look, window, cx),
            "clock" => self.clock_section(look, width, narrow, window, cx),
            "customViews" => self.apps_section(look, width, window, cx),
            "updates" => self.updates_section(look, window, cx),
            "spotify" => self.spotify_section(look, width, narrow, window, cx),
            "youtubeMusic" => self.youtube_section(look, cx),
            "teams" => self.teams_section(look, cx),
            _ => self.general_section(look, window, cx),
        };
        let lift = if look.dark {
            [0.24, 0.32]
        } else {
            [0.04, 0.06]
        };
        let shade = if look.dark { 0x000000 } else { 0x111827 };
        let content = div()
            .flex()
            .flex_col()
            .min_h(px(height - 44.))
            .px(px(32.))
            .pt(px(28.))
            .pb(px(36.))
            .rounded(px(16.))
            .border_1()
            .border_color(look.line)
            .bg(rgb(look.surface))
            .shadow(vec![
                shadow(1., 2., alpha(shade, lift[0])),
                shadow(14., 40., alpha(shade, lift[1])),
            ])
            .when(narrow, |content| {
                content.child(
                    div().flex().child(
                        div()
                            .id("settings-back-inline")
                            .flex()
                            .items_center()
                            .mb(px(12.))
                            .min_h(px(44.))
                            .px(px(14.))
                            .py(px(10.))
                            .rounded(px(8.))
                            .bg(rgb(look.chip))
                            .hover(move |style| style.bg(rgb(look.chip_hover)))
                            .cursor_pointer()
                            .on_click(cx.listener(|home, _, _, cx| home.leave_settings(cx)))
                            .child(
                                label("← Back to deck")
                                    .size(13.333)
                                    .weight(500.)
                                    .color(rgb(look.ink)),
                            ),
                    ),
                )
            })
            .child(
                div()
                    .mb(px(22.))
                    .child(flat(heading).size(23.2).weight(600.).color(rgb(look.ink))),
            )
            .children(page);
        let scrolling = div()
            .id("settings-main")
            .child(div().pt(px(20.)).px(px(24.)).pb(px(24.)).child(content));
        div()
            .flex()
            .when(narrow, |shell| shell.flex_col())
            .w_full()
            .h(px(height))
            .pl(px(SIDE_INSET))
            .child(self.settings_nav(look, narrow, cx))
            .child(scroll::scroller("settings", &handle, look.bar(), scrolling, cx).flex_1())
            .into_any_element()
    }

    fn settings_nav(&self, look: Look, narrow: bool, cx: &mut Context<Self>) -> Div {
        let badge = self.update_info.as_ref().is_some_and(|info| info.available);
        let items = SECTIONS.map(|(id, name, svg)| {
            let active = self.settings_section == id;
            div()
                .id(SharedString::from(format!("section-{id}")))
                .flex()
                .flex_none()
                .items_center()
                .gap(px(10.))
                .min_h(px(44.))
                .px(px(14.))
                .py(px(12.))
                .rounded(px(8.))
                .cursor_pointer()
                .text_color(rgb(if active { 0xffffff } else { look.sidebar_text }))
                .when(active, |item| item.bg(rgb(look.sidebar_active)))
                .when(!active, |item| {
                    item.hover(move |style| {
                        style.bg(rgb(look.sidebar_hover)).text_color(rgb(0xffffff))
                    })
                })
                .on_click(cx.listener(move |home, _, _, cx| {
                    home.open_section(id);
                    cx.notify();
                }))
                .child(icon(svg, 18.))
                .child(div().flex_1().child(label(name).size(15.2).weight(500.)))
                .when(id == "updates" && badge, |item| {
                    item.child(
                        div()
                            .flex()
                            .justify_center()
                            .min_w(px(20.))
                            .px(px(6.))
                            .py(px(1.))
                            .rounded(px(6.))
                            .bg(rgb(look.blue))
                            .child(label("1").size(11.52).weight(600.)),
                    )
                })
        });
        let brand = div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(12.))
            .px(px(10.))
            .pt(px(4.))
            .pb(px(24.))
            .children(app_icon().map(|image| contain(image, 0.).size(px(36.))))
            .child(
                div()
                    .child(
                        flat("AstroDeck")
                            .size(16.)
                            .weight(600.)
                            .color(rgb(0xffffff)),
                    )
                    .child(flat("Settings").size(12.8).color(rgb(look.sidebar_muted))),
            );
        let list = div()
            .id("settings-sections")
            .flex()
            .flex_none()
            .gap(px(4.))
            .children(items);
        let list = if narrow {
            list.overflow_x_scroll()
        } else {
            list.flex_col()
        };
        div()
            .flex()
            .flex_none()
            .flex_col()
            .when(!narrow, |nav| nav.w(px(NAV)).h_full())
            .pt(px(20.))
            .px(px(12.))
            .pb(px(16.))
            .bg(rgb(look.sidebar))
            .overflow_hidden()
            .child(brand)
            .child(list)
            .when(!narrow, |nav| {
                nav.child(div().flex_1().min_h(px(8.))).child(
                    div()
                        .id("settings-back")
                        .flex()
                        .flex_none()
                        .items_center()
                        .justify_center()
                        .min_h(px(44.))
                        .px(px(14.))
                        .py(px(12.))
                        .rounded(px(8.))
                        .bg(rgb(look.sidebar_hover))
                        .text_color(rgb(look.sidebar_text))
                        .cursor_pointer()
                        .hover(move |style| {
                            style.bg(rgb(look.sidebar_active)).text_color(rgb(0xffffff))
                        })
                        .on_click(cx.listener(|home, _, _, cx| home.leave_settings(cx)))
                        .child(label("← Back to deck").size(13.333).weight(500.)),
                )
            })
    }

    fn general_section(
        &mut self,
        look: Look,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let list = vec![
            self.switch_row(
                look,
                "start-on-boot",
                "Start when this computer starts",
                "Launch AstroDeck in the background after you sign in.",
                self.autostart_enabled.unwrap_or_default(),
                self.autostart_result.is_some(),
                window,
                cx,
                |home, on, _, cx| home.set_autostart(on, cx),
            ),
            self.switch_row(
                look,
                "start-minimized",
                "Start minimized in the tray",
                "Stay in the tray until you open AstroDeck yourself. Turn this off to restore the last position, size, and mode when VS Code, Cursor, Teams, Spotify, or a local media player opens.",
                self.preferences.start_minimized,
                false,
                window,
                cx,
                |home, on, _, cx| {
                    home.save_setting(Change::StartMinimized(on), cx);
                    home.log("Settings", if on {
                        "Stay in the tray until you open AstroDeck yourself"
                    } else {
                        "AstroDeck will open when VS Code, Cursor, Teams, Spotify, or a local media player is running"
                    });
                },
            ),
            self.switch_row(
                look,
                "hide-taskbar-icon",
                "Hide the taskbar icon",
                "Keep AstroDeck off the Windows taskbar while the window is open. The tray icon still shows the window, hides it, and quits the app.",
                self.preferences.hide_taskbar_icon,
                false,
                window,
                cx,
                |home, on, _, cx| {
                    home.save_setting(Change::HideTaskbar(on), cx);
                    home.log("Settings", if on {
                        "AstroDeck stays off the Windows taskbar while the window is open"
                    } else {
                        "AstroDeck shows a Windows taskbar button while the window is open"
                    });
                },
            ),
            self.switch_row(
                look,
                "start-fullscreen",
                "Fullscreen mode",
                "Fill this display with no window chrome. The app also starts in the mode selected here. F11 also toggles this. Press F11 or Esc to leave fullscreen.",
                self.preferences.start_fullscreen,
                false,
                window,
                cx,
                |home, on, window, cx| {
                    home.set_fullscreen(on, window, cx);
                    home.log("Settings", if on { "Enabled fullscreen mode" } else { "Disabled fullscreen mode" });
                },
            ),
            self.switch_row(
                look,
                "show-settings-terminal",
                "Show terminal in Settings",
                "Show the activity log under Settings. Off by default in the installed app.",
                self.preferences.show_settings_terminal,
                false,
                window,
                cx,
                |home, on, _, cx| {
                    home.save_setting(Change::ShowSettingsTerminal(on), cx);
                    home.log("Settings", if on { "Enabled Settings terminal" } else { "Disabled Settings terminal" });
                },
            ),
        ];
        let mut page = vec![rows(look, list).into_any_element()];
        if let Some(error) = self.ui.settings.error.clone() {
            page.push(
                div()
                    .mt(px(10.))
                    .child(para(error).size(14.4).color(rgb(look.error)))
                    .into_any_element(),
            );
        }
        page
    }

    fn background_card(&self, look: Look, index: usize, cx: &mut Context<Self>) -> AnyElement {
        let (id, name, text) = BACKGROUNDS[index];
        let active = self.preferences.scene_background == id;
        let (back, hover) = if active {
            (look.scene_active, look.scene_active_hover)
        } else {
            (look.surface, look.scene_hover)
        };
        let border = if active {
            look.field_border_hover
        } else {
            look.scene_border
        };
        let card = div()
            .id(id)
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .gap(px(8.))
            .p(px(18.))
            .min_h(px(120.))
            .rounded(px(10.))
            .border_1()
            .border_color(rgb(border))
            .bg(rgb(back))
            .cursor_pointer();
        self.lifted(card, id.into(), 2., cx)
            .hover(move |style| {
                style
                    .bg(rgb(hover))
                    .border_color(rgb(look.field_border_hover))
                    .shadow(vec![shadow(8., 20., alpha(0x111827, 0.08))])
            })
            .on_click(cx.listener(move |home, _, _, cx| {
                home.save_setting(Change::SceneBackground(id.into()), cx)
            }))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(12.))
                    .child(label(name).size(13.333).weight(600.).color(rgb(look.ink)))
                    .when(active, |top| {
                        top.child(tag(look, "current", true).font_family("Arial"))
                    }),
            )
            .child(
                div().min_h(px(36.)).child(
                    para(text)
                        .family("Arial")
                        .size(14.4)
                        .leading(1.4)
                        .color(rgb(look.muted)),
                ),
            )
            .into_any_element()
    }

    fn appearance_section(
        &mut self,
        look: Look,
        width: f32,
        narrow: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let theme = self.choice_row(
            look,
            "settings-theme",
            "Settings theme",
            "Follow this computer's light or dark mode, or lock Settings to Light or Dark.",
            &[("system", "System"), ("light", "Light"), ("dark", "Dark")],
            &self.preferences.settings_theme,
            narrow,
            cx,
            |home, value, cx| home.save_setting(Change::SettingsTheme(value.into()), cx),
        );
        let columns = (((width + 12.) / 232.).floor() as usize).max(1);
        let mut grid = div().flex().flex_none().flex_col().gap(px(12.)).mb(px(22.));
        for start in (0..BACKGROUNDS.len()).step_by(columns) {
            let cards = (start..start + columns).map(|index| {
                if index < BACKGROUNDS.len() {
                    self.background_card(look, index, cx)
                } else {
                    div().flex_1().into_any_element()
                }
            });
            grid = grid.child(
                div()
                    .flex()
                    .gap(px(12.))
                    .children(cards.collect::<Vec<_>>()),
            );
        }
        let supported = !self.live || crate::audio_viz::supported();
        let audio = self.switch_row(
            look,
            "audio-visualizer",
            "React to system audio",
            "Drive the now-playing background from this computer's speaker output. Off uses a timed pulse. Nothing is recorded or sent.",
            self.preferences.audio_visualizer,
            !supported,
            window,
            cx,
            |home, on, _, cx| {
                home.ui.settings.audio_error = None;
                home.save_setting(Change::AudioVisualizer(on), cx);
            },
        );
        let audio_error = self.ui.settings.audio_error.clone();
        let note = |text: String, color: u32| {
            div()
                .px(px(18.))
                .pb(px(16.))
                .child(para(text).size(14.4).color(rgb(color)))
        };
        let audio = rows(look, vec![audio.when(!supported, |row| row.opacity(0.55))])
            .when(!supported, |card| {
                card.child(note("Speaker capture is available in the Windows desktop app. The browser preview cannot tap the system audio mix.".into(), look.muted))
            })
            .when_some(audio_error.filter(|_| supported), |card, error| card.child(note(error, look.error)));

        let enabled = self.preferences.controls_backdrop;
        let custom = self
            .preferences
            .controls_overlay_custom
            .unwrap_or_else(|| hex(&self.preferences.controls_overlay_color, 0) != 0);
        let color = if custom {
            hex(&self.preferences.controls_overlay_color, 0)
        } else {
            0
        };
        let clear = self.preferences.controls_transparency.min(100);
        let behind = self.switch_row(
            look,
            "controls-backdrop",
            "Background behind controls",
            "Continue the scene background through the playback bar, with a dark overlay.",
            enabled,
            false,
            window,
            cx,
            |home, on, _, cx| home.save_setting(Change::ControlsBackdrop(on), cx),
        );
        let transparency = Self::slider_row(look, "transparency-row")
            .child(copy(
                look,
                "Control bar transparency",
                "Higher values let more of the background show through the playback controls.",
            ))
            .child(self.setting_slider(
                look,
                "controls-transparency",
                format!("{clear}%"),
                f32::from(clear) / 100.,
                color,
                cx,
                |home, at, cx| {
                    if home.preferences.controls_backdrop {
                        home.save_setting(
                            Change::ControlsTransparency((at * 100.).round() as u8),
                            cx,
                        );
                    }
                },
            ));
        let tint_check = self.check(look, "controls-overlay-custom", custom, !enabled, window);
        let tint = Self::slider_row(look, "tint-row")
            .group("controls-overlay-custom")
            .child(
                div()
                    .id("controls-overlay-toggle")
                    .flex()
                    .items_center()
                    .gap(px(16.))
                    .cursor_pointer()
                    .when(enabled, |row| {
                        row.on_click(cx.listener(move |home, _, _, cx| {
                            home.save_setting(Change::ControlsOverlayCustom(!custom), cx)
                        }))
                    })
                    .child(copy(
                        look,
                        "Control bar colour",
                        "Use a custom tint on the playback bar. Off uses a dark overlay.",
                    ))
                    .child(tint_check),
            )
            .when(custom, |row| {
                row.child(self.spectrum_picker(look, enabled, cx))
            });
        let dimmed = |row: Stateful<Div>| row.when(!enabled, |row| row.opacity(0.45));
        vec![
            rows(look, vec![theme]).into_any_element(),
            lead(look, "Backgrounds pick colors from the current cover art. They apply to the Spotify player first; other views will follow later.").into_any_element(),
            grid.into_any_element(),
            audio.into_any_element(),
            rows(look, vec![behind, dimmed(transparency), dimmed(tint)]).into_any_element(),
        ]
    }

    fn performance_section(
        &mut self,
        look: Look,
        narrow: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let frost = self.switch_row(
            look,
            "performance-frost",
            "Frosted performance panel",
            "See-through, like now, so the background shows through. Turn this off for a solid panel.",
            self.preferences.performance_frosted,
            false,
            window,
            cx,
            |home, on, _, cx| home.save_setting(Change::PerformanceFrosted(on), cx),
        );
        let test = self.choice_row(
            look,
            "speed-provider",
            "Test speed",
            "Cloudflare, Fast.com, or Bredbandskollen. The performance card measures against the one you pick.",
            &[("cloudflare", "Cloudflare"), ("fast", "Fast.com"), ("bredbandskollen", "Bredbandskollen")],
            &self.preferences.speed_test_provider,
            narrow,
            cx,
            |home, value, cx| home.save_setting(Change::SpeedTestProvider(value.into()), cx),
        );
        vec![
            lead(look, "Options for the Performance app: the frosted panel and which internet speed test to use.").into_any_element(),
            rows(look, vec![frost, test]).into_any_element(),
        ]
    }

    fn ai_section(
        &mut self,
        look: Look,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let saved = !self.preferences.copilot_token.is_empty()
            || (!self.live
                && self
                    .ai_usage
                    .as_ref()
                    .is_some_and(|usage| usage.copilot_token_saved));
        let input = self.ui.settings.copilot_token.clone();
        let placeholder = if saved {
            "Token saved. Paste a new one to replace it"
        } else {
            "GitHub token"
        };
        input.update(cx, |input, _| input.set_placeholder(placeholder));
        let empty = input.read(cx).text().trim().is_empty();
        let message = self.ui.settings.copilot_message.clone();
        let token = padded(look)
            .child(title(look, "GitHub token for Copilot usage"))
            .child(words(look, vec![
                Piece::Text("Paste a GitHub token to show Copilot premium request usage. If you leave this empty and the GitHub CLI (".into()),
                Piece::Code("gh".into()),
                Piece::Text(") is signed in, its token is used. The token is saved on this computer and never shown again.".into()),
            ]))
            .child(
                field_row()
                    .child(self.wide_field(look, &input, false, window, cx))
                    .child(self.button(look, "copilot-save", "Save", Tone::Primary, empty, cx, |home, _, cx| {
                        let token = home.ui.settings.copilot_token.read(cx).text();
                        home.save_copilot_token(token, cx);
                    }))
                    .when(saved, |row| {
                        row.child(self.button(look, "copilot-remove", "Remove", Tone::Plain, false, cx, |home, _, cx| {
                            home.save_copilot_token(String::new(), cx)
                        }))
                    }),
            )
            .when(!message.is_empty(), |card| card.child(description(look, message)));
        let mut providers = Vec::new();
        for provider in &crate::ai_status::PROVIDERS {
            let (mark, color) = super::marks::assistant(provider.id);
            // The white logos turn dark on a light page.
            let color = if color == 0xf4f7fb { look.ink } else { color };
            let text = match provider.id {
                "claude" => "Sessions and plan limits. Uses the login Claude Code keeps on this computer, sent only to Anthropic.",
                "codex" => "Tasks and plan limits. Uses the login Codex keeps on this computer, sent only to OpenAI.",
                "copilot" => "Sessions and premium requests. Needs a GitHub token or the GitHub CLI.",
                _ => "Tasks, while OpenCode runs. It has no plan limits of its own.",
            };
            let (id, on) = (
                provider.id,
                self.preferences
                    .ai_providers
                    .iter()
                    .any(|shown| shown == provider.id),
            );
            let mark = Some(icon(mark, 26.).color(rgb(color)));
            providers.push(self.marked_row(
                look,
                mark,
                id,
                provider.name,
                text,
                on,
                false,
                window,
                cx,
                move |home, shown, _, cx| {
                    home.save_setting(Change::AiProvider { id, shown }, cx);
                    home.refresh_ai_usage(false, cx);
                },
            ));
        }
        let done = self.switch_row(
            look,
            "ai-notify-done",
            "Finished tasks",
            "Tell me when a task is done, needs my answer or stops with an error. Answers within 10 seconds do not count.",
            self.preferences.ai_notify_done,
            false,
            window,
            cx,
            |home, on, _, cx| home.save_setting(Change::AiNotifyDone(on), cx),
        );
        let limits = self.switch_row(
            look,
            "ai-notify-limits",
            "Plan limits",
            "Tell me when a limit is almost reached, used up or starts over. Checks your usage every 5 to 30 minutes.",
            self.preferences.ai_notify_limits,
            false,
            window,
            cx,
            |home, on, _, cx| home.save_setting(Change::AiNotifyLimits(on), cx),
        );
        let example = self.button(
            look,
            "ai-notify-example",
            "Show an example",
            Tone::Plain,
            false,
            cx,
            |home, _, cx| home.show_example_notice(cx),
        );
        let copilot = self
            .preferences
            .ai_providers
            .iter()
            .any(|shown| shown == "copilot");
        let heading = |text: &'static str| {
            div()
                .mt(px(8.))
                .mb(px(10.))
                .child(title(look, text))
                .into_any_element()
        };
        let mut page = vec![
            lead(look, "The AI status app shows what your AI assistants are doing and how much of your plans is used. Hide it any time under Apps.").into_any_element(),
            heading("Providers"),
            rows(look, providers).into_any_element(),
        ];
        page.extend(copilot.then(|| token.into_any_element()));
        page.extend([
            heading("Notifications"),
            rows(look, vec![done, limits]).into_any_element(),
            div().flex().child(example).into_any_element(),
        ]);
        page
    }

    fn save_copilot_token(&mut self, token: String, cx: &mut Context<Self>) {
        let saved = !token.trim().is_empty();
        self.save_setting(Change::CopilotToken(token), cx);
        self.ui
            .settings
            .copilot_token
            .update(cx, |input, cx| input.clear(cx));
        self.ui.settings.copilot_message = if saved {
            "Token saved."
        } else {
            "Token removed."
        }
        .into();
        // The AI status app picks up the new token.
        self.refresh_ai_usage(true, cx);
    }

    fn clock_section(
        &mut self,
        look: Look,
        width: f32,
        narrow: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let unit = self.choice_row(
            look,
            "temperature-unit",
            "Temperature",
            "Weather on the home view uses Celsius unless you switch it.",
            &[("celsius", "Celsius"), ("fahrenheit", "Fahrenheit")],
            &self.preferences.temperature_unit,
            narrow,
            cx,
            |home, value, cx| home.save_setting(Change::TemperatureUnit(value), cx),
        );
        // Pickers sit in a padded card.
        let room = width - 38.;
        let digits = padded(look)
            .child(title(look, "Digit color"))
            .child(description(
                look,
                "Color of the clock numbers. Drag the field, or type a hex value.",
            ))
            .child(self.color_picker(Target::Digit, room, window, cx));
        let (border, thick) = (
            self.preferences.clock_digit_border,
            self.preferences.clock_digit_border_width,
        );
        let color = hex(&self.preferences.clock_digit_border_color, 0x111111);
        let outline = padded(look)
            .child(self.switch_row(
                look,
                "clock-digit-border",
                "Digit border",
                "Draw an outline around the clock numbers.",
                border,
                false,
                window,
                cx,
                |home, on, _, cx| home.save_setting(Change::ClockBorder(on), cx),
            ))
            .when(border, |card| {
                card.child(title(look, "Border color"))
                    .child(self.color_picker(Target::Border, room, window, cx))
                    .child(
                        Self::slider_row(look, "border-width-row")
                            .child(copy(look, "Border thickness", "How heavy the outline is."))
                            .child(self.setting_slider(
                                look,
                                "clock-border-width",
                                format!("{thick}px"),
                                f32::from(thick.saturating_sub(1)) / 15.,
                                color,
                                cx,
                                |home, at, cx| {
                                    home.save_setting(
                                        Change::ClockBorderWidth(1 + (at * 15.).round() as u8),
                                        cx,
                                    )
                                },
                            )),
                    )
            });
        let custom = self.preferences.clock_bg_color_custom;
        let background = padded(look)
            .child(self.switch_row(
                look,
                "clock-bg-color",
                "Background color",
                "Optional. Off follows the clock digits. On uses the color you pick for the Home background.",
                custom,
                false,
                window,
                cx,
                |home, on, _, cx| home.save_setting(Change::ClockBackground(on), cx),
            ))
            .when(custom, |card| card.child(self.color_picker(Target::Background, room, window, cx)));
        let glass = padded(look).child(self.switch_row(
            look,
            "clock-weather-card",
            "Weather glass",
            "Optional liquid-glass background behind the Home weather.",
            self.preferences.clock_weather_card,
            false,
            window,
            cx,
            |home, on, _, cx| home.save_setting(Change::WeatherCard(on), cx),
        ));
        let busy = self.location_lookup.is_some();
        let input = self.ui.settings.location.clone();
        let place = self.preferences.clock_location.clone();
        let using = if place.is_empty() {
            "Using this computer's location.".into()
        } else {
            format!("Using {place}.")
        };
        let matches: Vec<_> = self
            .location_matches
            .clone()
            .into_iter()
            .enumerate()
            .map(|(index, found)| {
                let name = found.display_name();
                self.button(
                    look,
                    format!("place-{index}"),
                    name.clone(),
                    Tone::Plain,
                    false,
                    cx,
                    move |home, _, cx| home.choose_location(name.clone(), cx),
                )
            })
            .collect();
        let location = padded(look)
            .child(title(look, "Location"))
            .child(description(
                look,
                "Leave this empty to use this computer's location. Enter a city to override it.",
            ))
            .child(
                field_row()
                    .child(self.wide_field(look, &input, busy, window, cx))
                    .child(self.button(
                        look,
                        "location-save",
                        if busy { "Saving…" } else { "Save location" },
                        Tone::Primary,
                        busy,
                        cx,
                        |home, _, cx| home.save_location(cx),
                    ))
                    .child(self.button(
                        look,
                        "location-automatic",
                        "Use automatic",
                        Tone::Plain,
                        busy || place.is_empty(),
                        cx,
                        |home, _, cx| home.choose_location(String::new(), cx),
                    )),
            )
            .child(description(look, using))
            .when(!self.location_error.is_empty(), |card| {
                card.child(
                    div().px(px(18.)).pb(px(16.)).child(
                        para(self.location_error.clone())
                            .size(14.4)
                            .color(rgb(look.error)),
                    ),
                )
            })
            .when(matches.len() > 1, |card| {
                card.child(field_row().children(matches))
            });
        vec![
            rows(look, vec![unit]).into_any_element(),
            digits.into_any_element(),
            outline.into_any_element(),
            background.into_any_element(),
            glass.into_any_element(),
            location.into_any_element(),
        ]
    }

    fn updates_section(
        &mut self,
        look: Look,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let checking = self.update_check_result.is_some();
        let installing = self.update_install_result.is_some();
        let found = self.update_info.clone().filter(|info| info.available);
        let version = div()
            .flex()
            .mt(px(6.))
            .child(flat("Current version ").size(15.2).color(rgb(look.ink)))
            .child(
                flat(crate::updater::current_app_version())
                    .size(15.2)
                    .weight(600.)
                    .color(rgb(look.ink)),
            );
        let left = div()
            .child(title(look, "Software updates"))
            .child(version)
            .child(description(
                look,
                "AstroDeck checks GitHub for a newer installer when it starts.",
            ));
        let check = self.button(
            look,
            "check-updates",
            if checking {
                "Checking…"
            } else {
                "Check for updates"
            },
            Tone::Plain,
            checking,
            cx,
            |home, _, cx| home.check_for_updates(cx),
        );
        let error = self.ui.settings.update_error.clone();
        let status = if checking {
            "Checking for updates…"
        } else {
            "No update is currently available."
        };
        let card = padded(look)
            .child(toolbar(left, check))
            .when_some(error, |card, error| {
                card.child(
                    div()
                        .px(px(18.))
                        .pb(px(16.))
                        .child(para(error).size(14.4).color(rgb(look.error))),
                )
            });
        let card = match found {
            Some(info) => {
                let notes = super::updates::NoteColors {
                    heading: look.ink,
                    text: look.muted,
                    back: look.inset,
                    border: look.line,
                    mark: look.blue,
                    bar: look.bar(),
                };
                card.child(
                    div()
                        .relative()
                        .flex()
                        .flex_col()
                        .gap(px(12.))
                        .mt(px(16.))
                        .pt(px(16.))
                        .child(
                            div()
                                .absolute()
                                .top_0()
                                .left_0()
                                .right_0()
                                .h(px(1.))
                                .bg(look.line),
                        )
                        .child(
                            para(format!(
                                "Version {} is available",
                                info.latest_version.unwrap_or_default()
                            ))
                            .weight(700.)
                            .color(rgb(look.ink)),
                        )
                        .child(self.release_notes(
                            info.release_notes.as_deref().unwrap_or_default(),
                            notes,
                            cx,
                        ))
                        .child(self.button(
                            look,
                            "install-update",
                            if installing {
                                "Installing…"
                            } else {
                                "Update now"
                            },
                            Tone::Primary,
                            installing,
                            cx,
                            |home, _, cx| home.install_update(cx),
                        )),
                )
            }
            None => card.child(
                div()
                    .mt(px(14.))
                    .child(para(status).size(15.2).color(rgb(look.muted))),
            ),
        };
        let popups = self.switch_row(
            look,
            "show-update-popups",
            "Show update popups",
            "Ask to install when a new version is found at startup.",
            self.preferences.show_update_popups,
            false,
            window,
            cx,
            |home, on, _, cx| home.save_setting(Change::ShowUpdatePopups(on), cx),
        );
        vec![
            card.into_any_element(),
            rows(look, vec![popups]).into_any_element(),
        ]
    }

    #[allow(clippy::too_many_arguments)]
    fn login_card(
        &self,
        look: Look,
        id: &'static str,
        name: &'static str,
        text: &'static str,
        standard: bool,
        active: bool,
        locked: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        div()
            .id(id)
            .flex()
            .flex_col()
            .gap(px(6.))
            .px(px(16.))
            .py(px(14.))
            .rounded(px(10.))
            .border_1()
            .border_color(if active {
                rgb(look.field_border_hover).into()
            } else {
                look.line
            })
            .bg(rgb(if active {
                look.scene_active
            } else {
                look.surface
            }))
            .when(locked, |card| card.opacity(0.6).cursor_not_allowed())
            .when(!locked, |card| {
                card.cursor_pointer()
                    .hover(move |style| {
                        let style = style.border_color(rgb(look.field_border_hover));
                        if active {
                            style
                        } else {
                            style.bg(look.row_hover)
                        }
                    })
                    .on_click(
                        cx.listener(move |home, _, _, cx| home.choose_spotify_login(standard, cx)),
                    )
            })
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(12.))
                    .child(title(look, name).family("Arial"))
                    .when(standard, |top| {
                        top.child(tag(look, "default", true).font_family("Arial"))
                    }),
            )
            .child(
                para(text)
                    .family("Arial")
                    .size(14.08)
                    .leading(1.45)
                    .color(rgb(look.muted)),
            )
            .into_any_element()
    }

    fn choose_spotify_login(&mut self, official: bool, cx: &mut Context<Self>) {
        use astrodeck_spotify::spotify::SpotifyAuthMode;
        let mode = if official {
            SpotifyAuthMode::Official
        } else {
            SpotifyAuthMode::Custom
        };
        if self.ui.settings.spotify_task.is_some() || self.spotify_official() == official {
            return;
        }
        self.start_spotify_task(
            SpotifyTask::Login { official },
            crate::spotify::Command::SetAuthMode(mode),
            cx,
        );
    }

    fn spotify_official(&self) -> bool {
        use astrodeck_spotify::spotify::SpotifyAuthMode;
        self.spotify_client_config
            .as_ref()
            .is_none_or(|config| config.auth_mode == SpotifyAuthMode::Official)
    }

    fn start_spotify_task(
        &mut self,
        task: SpotifyTask,
        command: crate::spotify::Command,
        cx: &mut Context<Self>,
    ) {
        self.ui.settings.spotify_hint = None;
        self.ui.settings.spotify_task = Some(task);
        self.send_spotify(command, cx);
        if self.spotify_job.is_none() {
            self.spotify_task_done(Err(self.spotify_message.clone()));
        }
    }

    /// Says how the last thing asked from Spotify on this page went.
    pub fn spotify_task_done(&mut self, result: Result<(), String>) {
        let Some(task) = self.ui.settings.spotify_task.take() else {
            // The sign-in in the browser can still fail later.
            if let (Err(error), true) = (result, self.ui.settings.spotify_hint.is_some()) {
                self.ui.settings.spotify_hint = Some(error);
            }
            return;
        };
        let hint = match (result, task) {
            (Err(error), _) => {
                self.log_error("Spotify", error.clone());
                Some(error)
            }
            (Ok(()), SpotifyTask::Connect) => {
                self.log(
                    "Spotify",
                    "Opened Spotify authorization page in the default browser",
                );
                Some("Finish signing in in your browser. When you return here, status updates automatically.".into())
            }
            (Ok(()), SpotifyTask::Disconnect) => {
                self.log("Spotify", "Disconnected Spotify");
                None
            }
            (Ok(()), SpotifyTask::SaveClient { cleared: true }) => {
                Some("Cleared saved Client ID.".into())
            }
            (Ok(()), SpotifyTask::SaveClient { .. }) => {
                Some("Client ID saved. Connect Spotify to use your developer app.".into())
            }
            (Ok(()), SpotifyTask::Login { official: true }) => Some(
                "Using Spotify desktop login. Connect to sign in — no developer app needed.".into(),
            ),
            (Ok(()), SpotifyTask::Login { .. }) => {
                Some("Using your Spotify developer app. Save a Client ID, then Connect.".into())
            }
        };
        self.ui.settings.spotify_hint = hint;
    }

    fn spotify_section(
        &mut self,
        look: Look,
        width: f32,
        narrow: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        use crate::spotify::Command;
        let task = self.ui.settings.spotify_task;
        let busy = matches!(task, Some(SpotifyTask::Connect | SpotifyTask::Disconnect));
        let saving = matches!(task, Some(SpotifyTask::SaveClient { .. }));
        let status = self.spotify_status.clone();
        let signed_in = status
            .as_ref()
            .is_some_and(|status| status.is_authenticated);
        let official = self.spotify_official();
        let locked = self
            .spotify_client_config
            .as_ref()
            .is_some_and(|config| config.locked_by_env);
        let account = if official {
            "Sign in with your Spotify account. AstroDeck streams playback itself, so the Spotify desktop app is not required — no developer app and no Web API. Premium is required."
        } else {
            "Connect once to enable track liking, shuffle, and Spotify-device volume through the Web API, plus OS media keys."
        };
        let connect = if busy {
            "Connecting…"
        } else if signed_in {
            "Reconnect"
        } else {
            "Connect"
        };
        let buttons = field_row()
            .child(self.button(
                look,
                "spotify-connect",
                connect,
                Tone::Primary,
                busy,
                cx,
                |home, _, cx| home.start_spotify_task(SpotifyTask::Connect, Command::SignIn, cx),
            ))
            .child(self.button(
                look,
                "spotify-disconnect",
                "Disconnect",
                Tone::Danger,
                busy || !signed_in,
                cx,
                |home, _, cx| {
                    home.start_spotify_task(SpotifyTask::Disconnect, Command::Disconnect, cx)
                },
            ));
        let message = match (
            &status,
            self.spotify_job.is_none() && !self.spotify_message.is_empty(),
        ) {
            (Some(status), _) => status.message.clone(),
            (None, true) => self.spotify_message.clone(),
            _ => "Waiting for Spotify status…".to_string(),
        };
        let mut page = vec![padded(look)
            .child(toolbar(
                div()
                    .child(title(look, "Account"))
                    .child(description(look, account)),
                buttons,
            ))
            .child(status_line(look, signed_in, message))
            .when_some(self.ui.settings.spotify_hint.clone(), |card, hint| {
                let color = if hint.starts_with("Finish") {
                    look.ok
                } else {
                    look.error
                };
                card.child(
                    div()
                        .mt(px(10.))
                        .child(para(hint).size(14.08).color(rgb(color))),
                )
            })
            .into_any_element()];

        let choosing = locked || matches!(task, Some(SpotifyTask::Login { .. }));
        page.push(
            padded(look)
                .child(title(look, "Login method"))
                .child(description(look, "Desktop login is the default. Playback, playlists, and likes stream in AstroDeck without a developer app. Switch to a developer app if you need Web API device control."))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(10.))
                        .mt(px(14.))
                        .child(self.login_card(
                            look,
                            "login-official",
                            "Spotify desktop login",
                            "Sign in with your Spotify account. Playlists, likes, transport, volume, and seek stream in AstroDeck — not api.spotify.com and not Spotify.exe. Requires Spotify Premium.",
                            true,
                            official,
                            choosing,
                            cx,
                        ))
                        .child(self.login_card(
                            look,
                            "login-custom",
                            "Your Spotify developer app",
                            "Use a Client ID from the Spotify Developer Dashboard. Enables Web API like, shuffle, Spotify-device volume, and playlist play on the active device, plus OS media keys.",
                            false,
                            !official,
                            choosing,
                            cx,
                        )),
                )
                .when(locked, |card| {
                    card.child(words(look, vec![
                        Piece::Text("Using ".into()),
                        Piece::Code("SPOTIFY_CLIENT_ID".into()),
                        Piece::Text(" from the environment, so developer-app login is locked. Unset it to change the method here.".into()),
                    ]))
                })
                .into_any_element(),
        );

        if !official {
            let input = self.ui.settings.client_id.clone();
            page.push(
                padded(look)
                    .child(title(look, "Spotify Client ID"))
                    .child(words(look, vec![
                        Piece::Text("Create a Spotify app, add redirect URI ".into()),
                        Piece::Code("http://127.0.0.1:43821/callback".into()),
                        Piece::Text(", then paste the Client ID. Or set ".into()),
                        Piece::Code("SPOTIFY_CLIENT_ID".into()),
                        Piece::Text(" in the environment.".into()),
                    ]))
                    .child(
                        field_row()
                            .child(self.wide_field(look, &input, locked || saving, window, cx))
                            .child(self.button(look, "spotify-dashboard", "Open dashboard", Tone::Plain, false, cx, |home, _, _| {
                                let url = "https://developer.spotify.com/dashboard".to_string();
                                if let Err(error) = crate::plugins::execute(&astrodeck_core::ActionSpec::OpenUrl { url }) {
                                    home.log_error("Spotify", format!("Failed to open Spotify dashboard: {error}"));
                                }
                            }))
                            .child(self.button(look, "spotify-client-save", if saving { "Saving…" } else { "Save" }, Tone::Primary, locked || saving, cx, |home, _, cx| {
                                let id = home.ui.settings.client_id.read(cx).text().trim().to_string();
                                let task = SpotifyTask::SaveClient { cleared: id.is_empty() };
                                home.start_spotify_task(task, Command::SaveClientId(id), cx)
                            })),
                    )
                    .when(locked, |card| {
                        card.child(words(look, vec![
                            Piece::Text("Using ".into()),
                            Piece::Code("SPOTIFY_CLIENT_ID".into()),
                            Piece::Text(" from the environment; unset it to edit the saved Client ID here.".into()),
                        ]))
                    })
                    .into_any_element(),
            );
        }

        if let Some(status) = status.as_ref().filter(|status| {
            status.current_cover_art_url.is_some() || status.current_track_name.is_some()
        }) {
            let text =
                |value: &Option<String>, other: &str| value.clone().unwrap_or_else(|| other.into());
            page.push(
                padded(look)
                    .flex()
                    .items_center()
                    .gap(px(14.))
                    .when_some(
                        self.spotify_art
                            .as_ref()
                            .filter(|_| status.current_cover_art_url.is_some()),
                        |card, art| card.child(cover(art, 10.).flex_none().size(px(64.))),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(
                                div().mb(px(4.)).child(
                                    flat(status.playback_state.to_uppercase())
                                        .size(11.52)
                                        .weight(600.)
                                        .color(rgb(look.muted)),
                                ),
                            )
                            .child(title(
                                look,
                                text(&status.current_track_name, "Nothing active"),
                            ))
                            .child(description(
                                look,
                                text(&status.current_artist_name, "No artist information"),
                            )),
                    )
                    .into_any_element(),
            );
        }

        let device = status
            .as_ref()
            .and_then(|status| status.active_device_name.clone())
            .unwrap_or_else(|| "No active device".into());
        let volume = status
            .as_ref()
            .and_then(|status| status.current_volume_percent)
            .map_or("Unavailable".into(), |volume| format!("{volume}%"));
        let saved = match status
            .as_ref()
            .and_then(|status| status.is_current_track_saved)
        {
            None => "Unavailable",
            Some(true) => "Saved",
            Some(false) => "Not saved",
        };
        let columns = (((width - 2.) / 140.).floor() as usize).clamp(1, 3);
        let facts = [
            ("Device", device),
            ("Volume", volume),
            ("Saved", saved.into()),
        ];
        let mut table = card(look);
        for (row, line) in facts.chunks(columns).enumerate() {
            let cells = line.iter().enumerate().map(|(at, (name, value))| {
                let edge = div().absolute().top_0().left_0().bg(look.line);
                div()
                    .relative()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .gap(px(4.))
                    .px(px(18.))
                    .py(px(14.))
                    .when(at + row > 0, |cell| {
                        cell.child(if narrow {
                            edge.right_0().h(px(1.))
                        } else {
                            edge.bottom_0().w(px(1.))
                        })
                    })
                    .child(
                        txt(name.to_uppercase())
                            .size(12.)
                            .spacing(0.04)
                            .color(rgb(look.muted)),
                    )
                    .child(
                        para(value.clone())
                            .size(15.2)
                            .weight(600.)
                            .color(rgb(look.ink)),
                    )
                    .into_any_element()
            });
            let blank = (line.len()..columns).map(|_| div().flex_1().into_any_element());
            table = table.child(
                div()
                    .flex()
                    .children(cells.chain(blank).collect::<Vec<_>>()),
            );
        }
        page.push(table.into_any_element());
        page
    }

    fn youtube_section(&mut self, look: Look, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let status = self.youtube_status.as_ref();
        let playing = status.is_some_and(|status| status.has_active_device);
        let song = status
            .and_then(|status| status.current_track_name.clone())
            .unwrap_or_else(|| "YouTube Music".into());
        let line = if playing {
            format!("Playing {song}")
        } else {
            "Ready — open the YouTube Music scene to search".into()
        };
        let (songs, lists) = self.youtube_library.as_ref().map_or((0, 0), |library| {
            (library.saved_tracks.len(), library.playlists.len())
        });
        let account = padded(look)
            .child(toolbar(
                div().child(title(look, "YouTube Music guest account")).child(description(
                    look,
                    "Search and play YouTube Music without Google sign-in. AstroDeck keeps saved songs and local playlists in a local guest profile.",
                )),
                tag(look, "guest", true),
            ))
            .child(status_line(look, playing, line))
            .child(description(look, format!("Local profile: {songs} saved songs · {lists} playlists")));
        let order = self.youtube_lyrics_provider_order.clone();
        let last = order.len().saturating_sub(1);
        let providers: Vec<_> = order
            .iter()
            .enumerate()
            .map(|(index, id)| {
                let name = match id.as_str() {
                    "lrclib" => "LRCLIB",
                    "musixmatch" => "Musixmatch",
                    "kugou" => "Kugou",
                    _ => "NetEase",
                };
                let swap = move |to: usize| {
                    move |home: &mut Home, _: &mut Window, cx: &mut Context<Home>| {
                        home.youtube_lyrics_provider_order.swap(index, to);
                        let order = home.youtube_lyrics_provider_order.clone();
                        home.save_setting(Change::LyricsProviderOrder(order), cx);
                    }
                };
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .min_h(px(48.))
                    .px(px(8.))
                    .py(px(6.))
                    .rounded(px(10.))
                    .border_1()
                    .border_color(look.line)
                    .child(
                        div()
                            .flex()
                            .flex_none()
                            .items_center()
                            .justify_center()
                            .size(px(26.))
                            .mr(px(2.))
                            .rounded_full()
                            .bg(rgb(look.sidebar))
                            .child(
                                flat((index + 1).to_string())
                                    .weight(800.)
                                    .color(rgb(0xffffff)),
                            ),
                    )
                    .child(div().flex_1().min_w_0().child(title(look, name)))
                    .child(self.button(
                        look,
                        format!("{id}-up"),
                        "Up",
                        Tone::Plain,
                        index == 0,
                        cx,
                        swap(index.saturating_sub(1)),
                    ))
                    .child(self.button(
                        look,
                        format!("{id}-down"),
                        "Down",
                        Tone::Plain,
                        index == last,
                        cx,
                        swap((index + 1).min(last)),
                    ))
            })
            .collect();
        let lyrics = padded(look)
            .child(title(look, "YouTube lyrics providers"))
            .child(description(look, "YouTube lyrics use this fallback order. Spotify continues using Spotify’s native lyrics."))
            .child(div().flex().flex_col().gap(px(8.)).mt(px(16.)).children(providers));
        vec![account.into_any_element(), lyrics.into_any_element()]
    }

    fn teams_section(&mut self, look: Look, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let status = self.teams_setup_status.clone();
        let message = if status.message.is_empty() {
            "Checking Teams setup…".into()
        } else {
            status.message
        };
        let card = padded(look)
            .child(toolbar(
                div().child(title(look, "Teams third-party device API")).child(description(
                    look,
                    "Enable the local Teams API used for reactions, chat, and state feedback. Restart Teams after setup, then approve AstroDeck if Teams asks for permission.",
                )),
                tag(look, if status.configured { "enabled" } else { "setup" }, status.configured),
            ))
            .child(status_line(look, status.configured, message))
            .when_some(status.path, |card, path| card.child(words(look, vec![Piece::Code(path)])))
            .child(field_row().child(self.button(
                look,
                "teams-setup",
                "Enable Teams integration",
                Tone::Primary,
                !status.supported || self.teams_setup_result.is_some(),
                cx,
                |home, _, cx| home.setup_teams(cx),
            )))
            .when_some(self.ui.settings.teams_error.clone(), |card, error| {
                card.child(div().mt(px(10.)).child(para(error).size(14.4).color(rgb(look.error))))
            });
        vec![card.into_any_element()]
    }
}

fn field_row() -> Div {
    div()
        .flex()
        .flex_wrap()
        .items_center()
        .gap(px(10.))
        .mt(px(12.))
}

/// `filter: brightness(1.08)`
pub fn brighter(color: u32) -> u32 {
    let channel =
        |shift: u32| ((((color >> shift) & 0xff) as f32 * 1.08).round() as u32).min(255) << shift;
    channel(16) | channel(8) | channel(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_background_can_be_drawn_and_saved() {
        for (id, _, _) in BACKGROUNDS {
            let preferences = crate::AppPreferences::default();
            let saved =
                crate::settings::preview(&preferences, Change::SceneBackground(id.into())).unwrap();
            assert_eq!(saved.scene_background, id);
        }
    }

    #[test]
    fn brightness_stops_at_white() {
        assert_eq!(brighter(0xdc2664), 0xee296c);
        assert_eq!(brighter(0xffffff), 0xffffff);
    }
}
