//! The interface. Layout, sizes and colors follow the Svelte app; see `scripts/parity`.
pub mod ai;
pub mod apps;
pub mod backdrop;
pub mod glyphs;
pub mod home;
pub mod kit;
pub mod logs;
pub mod marks;
pub mod nav;
pub mod notices;
pub mod performance;
pub mod pickers;
pub mod player;
pub mod pointer;
pub mod scenes;
pub mod scroll;
pub mod settings;
pub mod sheets;
pub mod text;
pub mod updates;
pub mod weather;

use crate::{Home, Page};
use gpui::{
    canvas, div, prelude::*, px, rgb, AnyElement, Context, DispatchPhase, MouseButton,
    MouseDownEvent, MouseMoveEvent, MouseUpEvent, Window,
};
use kit::{rem, View};
use std::time::Instant;
use text::txt;

pub const TEXT: u32 = 0xe8e8f0;
pub const TEXT_DIM: u32 = 0x8888a0;
pub const ACCENT: u32 = 0x6366f1;
/// Content keeps this distance from the left window edge, clear of the side menu.
pub const SIDE_INSET: f32 = 144.0;
pub const NAV_WIDTH: f32 = 120.0;

/// Interface state that is not part of the app's data.
pub struct UiState {
    pub backdrop: backdrop::BackdropState,
    pub nav: nav::NavState,
    pub player: player::PlayerState,
    pub sheets: sheets::SheetState,
    pub performance: performance::PerformanceState,
    pub ai: ai::AiState,
    pub weather: weather::WeatherState,
    pub scenes: scenes::SceneState,
    pub settings: settings::SettingsState,
    pub logs: logs::LogState,
    pub notices: notices::NoticeState,
    /// The source that played last, which Home keeps showing after a pause.
    pub home_source: Option<player::Source>,
    /// Wave line on Home: phase and smoothed loudness per point.
    pub wave_phase: f32,
    pub wave_levels: Vec<f32>,
    pub wave_frame: Instant,
    /// The scrollbar being dragged and where on its thumb it was grabbed.
    pub scroll_drag: Option<(&'static str, f32)>,
    /// A fixed clock for captures.
    pub now: Option<chrono::NaiveDateTime>,
}

impl UiState {
    pub fn new(cx: &mut Context<Home>) -> Self {
        Self {
            backdrop: backdrop::BackdropState::new(),
            nav: nav::NavState::new(),
            player: player::PlayerState::new(),
            sheets: sheets::SheetState::new(cx),
            performance: performance::PerformanceState::new(),
            ai: ai::AiState::default(),
            weather: weather::WeatherState::default(),
            scenes: scenes::SceneState::default(),
            settings: settings::SettingsState::new(cx),
            logs: logs::LogState::new(),
            notices: notices::NoticeState::new(),
            home_source: None,
            wave_phase: 0.0,
            wave_levels: vec![0.84; home::WAVE_POINTS],
            wave_frame: Instant::now(),
            scroll_drag: None,
            now: None,
        }
    }

    pub fn now(&self) -> chrono::NaiveDateTime {
        self.now
            .unwrap_or_else(|| chrono::Local::now().naive_local())
    }
}

impl Home {
    pub fn view(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let view = View::of(window);
        let settings = self.page == Page::Settings;
        let light = !self.settings_dark(window);
        let logs = (settings && self.preferences.show_settings_terminal).then_some(view.h * 0.46);
        let background = match (settings, light) {
            (true, true) => 0xeceef2,
            (true, false) => 0x0b0c10,
            _ => 0x0f0f13,
        };
        self.ui.backdrop.glow_size = None;
        self.leave_performance();
        self.leave_ai_status();
        self.leave_weather(window, cx);
        let main = match self.page {
            Page::Home => self.home_view(view, window, cx),
            Page::Spotify => self.player_view(player::Source::Spotify, view, window, cx),
            Page::YouTube => self.player_view(player::Source::YouTube, view, window, cx),
            Page::Media => self.player_view(player::Source::Media, view, window, cx),
            Page::Performance => self.performance_view(view, window, cx),
            Page::AiStatus => self.ai_status_view(view, window, cx),
            Page::Weather => self.weather_view(view, window, cx),
            Page::Teams => self.teams_view(cx),
            Page::Editor => self.vscode_view(view, cx),
            Page::Plugin(index) => self.plugin_view(index, view, cx),
            Page::Settings => self.settings_view(view, view.h - logs.unwrap_or(0.), window, cx),
            Page::CustomView(_) => self.website_view(),
        };
        let logs = logs.map(|height| self.logs_view(height, window, cx));
        let dialog = self.update_dialog(view, cx);
        let sheet = self.sheet_view(view, window, cx);
        let notices = self.notices_view(view, window, cx);
        self.step_backdrop(view, window, cx);
        let scene = if self.full_backdrop() {
            self.backdrop_picture()
        } else {
            None
        };
        div()
            .relative()
            .size_full()
            .overflow_hidden()
            .flex()
            .flex_col()
            .map(|mut page| {
                // Browsers move letter pairs like "Te" closer together; gpui only when asked.
                let kern = gpui::FontFeatures(std::sync::Arc::new(vec![("kern".into(), 1)]));
                page.text_style()
                    .get_or_insert_with(Default::default)
                    .font_features = Some(kern);
                page
            })
            .font_family("Segoe UI")
            .text_size(px(rem(1.0)))
            .text_color(rgb(TEXT))
            // On Windows the app is drawn above the website, which shows where nothing is painted.
            .map(|page| {
                if self.websites.on_screen() {
                    let side = div()
                        .absolute()
                        .top_0()
                        .left_0()
                        .bottom_0()
                        .w(px(NAV_WIDTH));
                    page.child(side.bg(rgb(background)))
                } else {
                    page.bg(rgb(background))
                }
            })
            .children(scene)
            .child(
                div()
                    .relative()
                    .flex()
                    .flex_1()
                    .min_h_0()
                    .overflow_hidden()
                    .child(main),
            )
            .children(logs)
            .children(sheet)
            .child(self.nav_view(window, cx))
            .children(dialog)
            .children(notices)
            .into_any_element()
    }
}

impl Home {
    /// The website itself is a window of its own on top of this; here is only what went wrong.
    fn website_view(&self) -> AnyElement {
        div()
            .flex()
            .size_full()
            .pl(px(NAV_WIDTH))
            .child(centered_note(&self.websites.error))
            .into_any_element()
    }
}

/// Text in the middle of an empty area.
pub fn centered_note(text: &str) -> gpui::Div {
    div()
        .flex_1()
        .flex()
        .items_center()
        .justify_center()
        .child(txt(text.to_string()).size(rem(0.9)).color(rgb(TEXT_DIM)))
}

/// Follows the pointer for the whole window: pressed icons shrink, a moved press is no long press.
pub fn press_tracker(cx: &Context<Home>) -> impl IntoElement {
    let home = cx.weak_entity();
    canvas(
        |_, _, _| (),
        move |_, (), window, _| {
            let down = home.clone();
            window.on_mouse_event(move |event: &MouseDownEvent, phase, _, cx| {
                if phase == DispatchPhase::Capture && event.button == MouseButton::Left {
                    kit::PRESSED.store(true, std::sync::atomic::Ordering::Relaxed);
                    let _ = down.update(cx, |_, cx| cx.notify());
                }
            });
            let up = home.clone();
            window.on_mouse_event(move |event: &MouseUpEvent, phase, _, cx| {
                if phase == DispatchPhase::Capture && event.button == MouseButton::Left {
                    kit::PRESSED.store(false, std::sync::atomic::Ordering::Relaxed);
                    let _ = up.update(cx, |_, cx| cx.notify());
                }
            });
            window.on_mouse_event(move |event: &MouseMoveEvent, phase, _, cx| {
                if phase == DispatchPhase::Capture {
                    let _ = home.update(cx, |home, _| home.hold_moved(event.position));
                }
            });
        },
    )
    .absolute()
    .size_0()
}
