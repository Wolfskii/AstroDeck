//! The side menu.
use super::{glyphs, kit::*, NAV_WIDTH};
use crate::{Home, NavTooltip, Page};
use gpui::{div, prelude::*, px, rgb, AnyElement, Context, SharedString, Window};
use std::time::Duration;

/// Id, name and accent color of every built-in app, in menu order.
pub const APPS: [(&str, &str, u32); 9] = [
    ("clock", "Home", 0xf3d37a),
    ("spotify", "Spotify", 0x1db954),
    ("youtubeMusic", "YouTube", 0xff0033),
    ("media", "System media", 0xf59e0b),
    ("performance", "Performance", 0x8ec5ff),
    ("aiStatus", "AI status", 0xd97757),
    ("teams", "Teams", 0x7b83eb),
    ("vscode", "VS Code", 0x3794ff),
    ("weather", "Weather", 0x38bdf8),
];

pub fn view_icon(id: &str) -> &'static str {
    let find = |id: &str| glyphs::VIEW_ICONS.iter().find(|icon| icon.0 == id);
    find(id).or_else(|| find("globe")).map_or("", |icon| icon.2)
}

pub struct NavState {
    open: Transition,
    pub scroll: gpui::ScrollHandle,
    /// The app that was open before Settings.
    pub last_app: String,
}

impl NavState {
    pub fn new() -> Self {
        Self { open: Transition::new(0.0), scroll: gpui::ScrollHandle::new(), last_app: "clock".into() }
    }
}

impl Home {
    pub fn app_enabled(&self, id: &str) -> bool {
        !self.preferences.disabled_apps.iter().any(|app| app == id)
    }

    fn active_app(&self) -> String {
        match self.page {
            Page::Home => "clock".into(),
            Page::Performance => "performance".into(),
            Page::Weather => "weather".into(),
            Page::Media => "media".into(),
            Page::Editor => "vscode".into(),
            Page::Teams => "teams".into(),
            Page::YouTube => "youtubeMusic".into(),
            Page::Spotify => "spotify".into(),
            Page::Settings => "settings".into(),
            Page::AiStatus => "aiStatus".into(),
            Page::CustomView(index) => self
                .preferences
                .custom_views
                .get(index)
                .map(|view| view.id.clone())
                .unwrap_or_default(),
            Page::Plugin(index) => self
                .plugins
                .get(index)
                .map(|plugin| plugin.id.clone())
                .unwrap_or_default(),
        }
    }

    pub fn open_app(&mut self, id: &str, cx: &mut Context<Self>) {
        self.ui.sheets.close();
        if id == "settings" && self.page != Page::Settings {
            self.ui.nav.last_app = self.active_app();
        }
        match id {
            "clock" => self.show_home(cx),
            "spotify" => self.show_spotify(cx),
            "youtubeMusic" => self.show_youtube(cx),
            "media" => self.show_media(cx),
            "performance" => self.show_performance(cx),
            "aiStatus" => self.show_ai_status(cx),
            "teams" => self.show_teams(cx),
            "vscode" => self.show_editor(cx),
            "weather" => self.show_weather(cx),
            "settings" => self.show_settings(cx),
            _ => {
                if let Some(index) = self.preferences.custom_views.iter().position(|v| v.id == id) {
                    self.show_custom_view(index, cx);
                } else if let Some(index) = self.plugins.iter().position(|p| p.id == id) {
                    self.show_plugin(index, cx);
                }
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn nav_button(
        &self,
        id: &str,
        name: &str,
        svg: &'static str,
        accent: u32,
        active: &str,
        hover: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let selected = active == id;
        let target = id.to_string();
        let tooltip = name.to_string();
        div()
            .id(SharedString::from(format!("nav-{id}")))
            .size(px(88.))
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(18.))
            .cursor_pointer()
            .text_color(if selected { rgb(accent).into() } else { white(0.88) })
            .when(!selected, |button| {
                button
                    .when(hover, |button| button.hover(|style| style.bg(white(0.08))))
                    .active(|style| style.bg(white(0.08)))
            })
            .tooltip(move |_, cx| cx.new(|_| NavTooltip(tooltip.clone())).into())
            .on_click(cx.listener(move |home, _, _, cx| home.open_app(&target, cx)))
            .child(icon(svg, 48.))
            .into_any_element()
    }

    pub fn nav_view(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let open = self.ui.nav.open.value();
        if self.ui.nav.open.active() {
            window.request_animation_frame();
        }
        let hover = self.ui.nav.open.target() > 0.0;
        let active = self.active_app();
        let mut apps = div()
            .id("nav-apps")
            .flex()
            .flex_col()
            .items_center()
            .gap(px(8.))
            .w_full()
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .track_scroll(&self.ui.nav.scroll);
        for (id, name, accent) in APPS {
            if self.app_enabled(id) {
                apps = apps.child(self.nav_button(id, name, glyphs::app(id), accent, &active, hover, cx));
            }
        }
        for view in self.preferences.custom_views.clone() {
            if self.app_enabled(&view.id) {
                let accent = hex(&view.color, 0x38bdf8);
                let svg = view_icon(&view.icon);
                apps = apps.child(self.nav_button(&view.id, &view.name, svg, accent, &active, hover, cx));
            }
        }
        div()
            .id("side-nav")
            .absolute()
            .left_0()
            .top_0()
            .bottom_0()
            .w(px(NAV_WIDTH))
            .occlude()
            .flex()
            .flex_col()
            .items_center()
            .justify_between()
            .px(px(12.))
            .py(px(18.))
            .bg(mix_hsla(alpha(0x111113, 0.42), rgb(0x111113).into(), open))
            .when(open > 0.0, |nav| nav.shadow(vec![shadow(16., 40., black(0.28 * open))]))
            .on_hover(cx.listener(|home, inside: &bool, _, cx| {
                let (to, ms) = if *inside { (1.0, 180) } else { (0.0, 400) };
                home.ui.nav.open.set(to, Duration::from_millis(ms));
                cx.notify();
            }))
            .child(apps)
            .child(self.nav_button("settings", "Settings", glyphs::SETTINGS, 0xe8e8e8, &active, hover, cx))
            .into_any_element()
    }
}
