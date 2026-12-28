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
    /// The website that was open before Settings.
    pub website: Option<String>,
}

impl NavState {
    pub fn new() -> Self {
        Self {
            open: Transition::new(0.0),
            scroll: gpui::ScrollHandle::new(),
            website: None,
        }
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

    /// The page of a scene.
    fn scene_page(&self, id: &str) -> Page {
        match id {
            "spotify" => Page::Spotify,
            "youtubeMusic" => Page::YouTube,
            "media" => Page::Media,
            "teams" => Page::Teams,
            "vscode" => Page::Editor,
            _ => self
                .plugins
                .iter()
                .position(|p| p.id == id)
                .map_or(Page::Home, Page::Plugin),
        }
    }

    /// Opens what the user chose, from the side menu or elsewhere.
    pub fn open_app(&mut self, id: &str, cx: &mut Context<Self>) {
        self.ui.sheets.close();
        let website = self
            .preferences
            .custom_views
            .iter()
            .position(|view| view.id == id);
        match (id, website) {
            ("settings", _) => {
                if self.page != Page::Settings {
                    let open = self.active_app();
                    self.ui.nav.website = matches!(self.page, Page::CustomView(_)).then_some(open);
                }
                self.show(Page::Settings, cx);
            }
            ("performance", _) => self.show(Page::Performance, cx),
            ("aiStatus", _) => self.show(Page::AiStatus, cx),
            ("weather", _) => self.show(Page::Weather, cx),
            ("clock", _) if self.scene == "clock" => self.show(Page::Home, cx),
            (_, Some(index)) if self.app_enabled(id) => self.show(Page::CustomView(index), cx),
            (_, Some(_)) => {}
            (_, None) => self.select_scene(id, cx),
        }
    }

    /// Switches the scene by hand, which holds until the programs with a scene are gone.
    fn select_scene(&mut self, id: &str, cx: &mut Context<Self>) {
        if !self.app_enabled(id) {
            return;
        }
        self.scenes.lock().pick(id);
        self.log("Settings window", format!("Manually selected scene: {id}"));
        self.log("Scenes", format!("Scene changed to: {id}"));
        self.scene = id.into();
        self.show(self.scene_page(id), cx);
    }

    /// The scene changed by itself. Pages in front of it stay open.
    pub fn scene_changed(&mut self, id: String, cx: &mut Context<Self>) {
        self.log("Scenes", format!("Scene changed to: {id}"));
        self.scene = id;
        let in_front = matches!(
            self.page,
            Page::Settings
                | Page::Performance
                | Page::AiStatus
                | Page::Weather
                | Page::CustomView(_)
        );
        if !in_front {
            self.ui.sheets.close();
            self.show(self.scene_page(&self.scene), cx);
        } else if self.scene == "spotify" {
            self.ask_spotify(true);
        }
        let website = match self.page {
            Page::Settings => self.ui.nav.website.is_some(),
            page => matches!(page, Page::CustomView(_)),
        };
        if !website {
            if !self.shown && self.page == Page::Settings && !self.preferences.start_minimized {
                self.leave_settings(cx);
            }
            self.sync_presence();
        }
        if !website && self.page != Page::Weather {
            self.leave_disabled_app(cx);
        }
    }

    /// Takes the window out of the tray for the scene, unless the user wants to do that.
    pub fn sync_presence(&mut self) {
        if !self.shown && !self.preferences.start_minimized {
            self.wish = Some(crate::Wish::Show);
            self.log("Scenes", format!("Opened AstroDeck for {}", self.scene));
        }
    }

    /// Goes elsewhere when the app on screen is turned off.
    fn leave_disabled_app(&mut self, cx: &mut Context<Self>) {
        if self.page == Page::Settings || self.app_enabled(&self.active_app()) {
            return;
        }
        if self.app_enabled(&self.scene) {
            self.show(self.scene_page(&self.scene), cx);
        } else if self.app_enabled("clock") {
            self.select_scene("clock", cx);
        } else {
            self.show(Page::Settings, cx);
        }
    }

    pub fn leave_settings(&mut self, cx: &mut Context<Self>) {
        let website = self.ui.nav.website.take();
        let website = self
            .preferences
            .custom_views
            .iter()
            .position(|view| Some(&view.id) == website.as_ref());
        self.show(
            website.map_or_else(|| self.scene_page(&self.scene), Page::CustomView),
            cx,
        );
        // With Home turned off too, this would lead straight back to Settings.
        if self.app_enabled("clock") {
            self.leave_disabled_app(cx);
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
            .text_color(if selected {
                rgb(accent).into()
            } else {
                white(0.88)
            })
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
                apps = apps.child(self.nav_button(
                    id,
                    name,
                    glyphs::app(id),
                    accent,
                    &active,
                    hover,
                    cx,
                ));
            }
        }
        for view in self.preferences.custom_views.clone() {
            if self.app_enabled(&view.id) {
                let accent = hex(&view.color, 0x38bdf8);
                let svg = view_icon(&view.icon);
                apps = apps
                    .child(self.nav_button(&view.id, &view.name, svg, accent, &active, hover, cx));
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
            .when(open > 0.0, |nav| {
                nav.shadow(vec![shadow(16., 40., black(0.28 * open))])
            })
            .on_hover(cx.listener(|home, inside: &bool, _, cx| {
                let (to, ms) = if *inside { (1.0, 180) } else { (0.0, 400) };
                home.ui.nav.open.set(to, Duration::from_millis(ms));
                cx.notify();
            }))
            .child(apps)
            .child(self.nav_button(
                "settings",
                "Settings",
                glyphs::SETTINGS,
                0xe8e8e8,
                &active,
                hover,
                cx,
            ))
            .into_any_element()
    }
}
