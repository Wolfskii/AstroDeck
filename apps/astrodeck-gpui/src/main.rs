//! Native GPUI port of AstroDeck.

use astrodeck_core::preferences::load_preferences;
use astrodeck_core::preferences::AppPreferences;
use astrodeck_core::system_stats::{get_system_stats, SystemSnapshot};
mod ai_status;
mod audio_viz;
mod autostart;
mod detection;
mod editor;
mod icons;
mod locale;
mod log_bus;
#[rustfmt::skip]
#[path = "../../../src-tauri/src/lyrics.rs"]
mod lyrics;
mod media;
#[cfg(all(windows, debug_assertions))]
mod parity;
mod plugins;
mod scene;
mod settings;
mod speed_test;
mod spotify;
mod teams;
mod text_input;
#[cfg(windows)]
mod tray;
mod ui;
mod updater;
mod weather;
mod window_ops;
mod youtube;

#[cfg(windows)]
struct Identity {
    name: &'static str,
    key: &'static str,
}
#[cfg(windows)]
impl Identity {
    fn mutex_name(&self) -> String {
        format!("Local\\{}-single-instance", self.key)
    }
    fn window_class(&self) -> String {
        format!("{}TrayWindow", self.key)
    }
    fn data_tag(&self) -> usize {
        self.key.bytes().fold(0x5649_414cusize, |h, b| {
            h.wrapping_mul(31).wrapping_add(usize::from(b))
        })
    }
}
#[cfg(windows)]
const IDENTITY: Identity = Identity {
    name: "AstroDeck",
    key: "AstroDeckGpui",
};

use chrono::{Datelike, Local};
use gpui::{
    div, point, prelude::*, px, rgb, size, App, AppContext,
    Application, Bounds, Context, Window, WindowBounds,
    WindowOptions,
};
use std::sync::mpsc::{self, Receiver};
use std::time::{Duration, Instant};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Page {
    Home,
    Performance,
    Weather,
    Media,
    Editor,
    Teams,
    YouTube,
    Spotify,
    Settings,
    AiStatus,
    CustomView(usize),
    Plugin(usize),
}

#[cfg(any(target_os = "linux", test))]
struct X11WebViewParent {
    window_id: std::ffi::c_ulong,
}

#[cfg(any(target_os = "linux", test))]
impl raw_window_handle::HasWindowHandle for X11WebViewParent {
    fn window_handle(
        &self,
    ) -> Result<raw_window_handle::WindowHandle<'_>, raw_window_handle::HandleError> {
        let handle = raw_window_handle::XlibWindowHandle::new(self.window_id);
        // X11 resource IDs share the same 32-bit namespace across XCB and Xlib.
        Ok(unsafe { raw_window_handle::WindowHandle::borrow_raw(handle.into()) })
    }
}

#[cfg(target_os = "linux")]
fn x11_webview_parent(window: &Window) -> Option<X11WebViewParent> {
    use raw_window_handle::RawWindowHandle;

    let handle = raw_window_handle::HasWindowHandle::window_handle(window).ok()?;
    match handle.as_raw() {
        RawWindowHandle::Xcb(handle) => Some(X11WebViewParent {
            window_id: handle.window.get() as std::ffi::c_ulong,
        }),
        _ => None,
    }
}

#[cfg(target_os = "linux")]
fn should_use_xwayland(wayland_display: bool, x11_display: bool) -> bool {
    wayland_display && x11_display
}

#[cfg(target_os = "linux")]
fn prefer_xwayland_for_embedded_webviews() -> bool {
    let wayland_display =
        std::env::var_os("WAYLAND_DISPLAY").is_some_and(|value| !value.is_empty());
    let x11_display = std::env::var_os("DISPLAY")
        .filter(|value| !value.is_empty())
        .is_some_and(|display| x11rb::connect(Some(display.to_string_lossy().as_ref())).is_ok());
    if should_use_xwayland(wayland_display, x11_display) {
        // Wry embeds WebKitGTK as an X11 child. When XWayland is available, use
        // GPUI's X11 backend so that GTK and GPUI share a display connection.
        std::env::remove_var("WAYLAND_DISPLAY");
        true
    } else {
        false
    }
}

struct Home {
    ui: ui::UiState,
    /// False for captures: no background workers and nothing read from the system.
    live: bool,
    preferences: AppPreferences,
    home_hue: u16,
    home_hue_changed: Instant,
    page: Page,
    settings_section: String,
    performance: Option<Receiver<SystemSnapshot>>,
    snapshot: Option<SystemSnapshot>,
    weather_job: Option<WeatherJob>,
    weather: Option<weather::Weather>,
    weather_status: String,
    plugins: Vec<astrodeck_core::PluginConfig>,
    plugin_refresh: Option<Receiver<Vec<astrodeck_core::PluginConfig>>>,
    auto_scene_updates: Option<Receiver<Option<String>>>,
    media_presence: Option<mpsc::SyncSender<(bool, bool)>>,
    action_result: Option<Receiver<Result<(), String>>>,
    action_status: String,
    media_job: Option<media::MediaJob>,
    media_snapshot: Option<media::Snapshot>,
    media_status: String,
    plugin_images: std::collections::HashMap<usize, std::sync::Arc<gpui::RenderImage>>,
    plugin_image_updates: Option<Receiver<(usize, Option<std::sync::Arc<gpui::RenderImage>>)>>,
    teams_job: Option<teams::TeamsJob>,
    teams_status: astrodeck_core::teams::TeamsStatus,
    teams_error: String,
    teams_setup_status: astrodeck_core::teams::TeamsSetupStatus,
    teams_setup_result: Option<Receiver<Result<astrodeck_core::teams::TeamsSetupStatus, String>>>,
    settings_result: Option<Receiver<Result<(), String>>>,
    settings_queue: std::collections::VecDeque<settings::Change>,
    pins_changed: bool,
    autostart_enabled: Option<bool>,
    autostart_result: Option<Receiver<Result<bool, String>>>,
    focus: Option<gpui::FocusHandle>,
    tray_available: bool,
    pending_fullscreen: bool,
    youtube_job: Option<youtube::YouTubeJob>,
    youtube_status: Option<astrodeck_youtube::YouTubeStatus>,
    youtube_lyrics_provider_order: Vec<String>,
    youtube_library: Option<astrodeck_youtube::YouTubeLocalLibrary>,
    youtube_message: String,
    youtube_search: Option<gpui::Entity<text_input::TextInput>>,
    youtube_results: Vec<astrodeck_youtube::YouTubeSearchTrack>,
    youtube_results_heading: String,
    youtube_searching: bool,
    youtube_playlist_name: Option<gpui::Entity<text_input::TextInput>>,
    youtube_playlist_creating: bool,
    youtube_visible: bool,
    youtube_art_url: Option<String>,
    youtube_art: Option<std::sync::Arc<gpui::RenderImage>>,
    youtube_palette: Option<Vec<u32>>,
    spotify_job: Option<spotify::SpotifyJob>,
    spotify_status: Option<astrodeck_spotify::spotify::SpotifyStatus>,
    spotify_client_config: Option<astrodeck_spotify::spotify::SpotifyClientConfigResponse>,
    spotify_playlists: Option<astrodeck_spotify::spotify::SpotifyPlaylistPage>,
    spotify_artwork_loader: Option<spotify::ArtworkLoader>,
    spotify_playlist_art: std::collections::HashMap<String, std::sync::Arc<gpui::RenderImage>>,
    spotify_playlist_art_requested: std::collections::HashSet<String>,
    spotify_art_url: Option<String>,
    spotify_art: Option<std::sync::Arc<gpui::RenderImage>>,
    spotify_palette: Option<Vec<u32>>,
    spotify_message: String,
    spotify_visible: bool,
    ai_sessions: Option<ai_status::AiSessions>,
    ai_sessions_result: Option<Receiver<ai_status::AiSessions>>,
    ai_usage: Option<ai_status::AiUsage>,
    ai_usage_result: Option<Receiver<Result<ai_status::AiUsage, String>>>,
    ai_usage_error: String,
    ai_usage_busy: bool,
    speed_updates: Option<Receiver<speed_test::SpeedProgress>>,
    speed_stop: Option<std::sync::Arc<std::sync::atomic::AtomicBool>>,
    speed_progress: Option<speed_test::SpeedProgress>,
    audio_updates: Option<Receiver<audio_viz::AudioVizFrame>>,
    audio_sender: Option<mpsc::Sender<audio_viz::AudioVizFrame>>,
    audio_frame: Option<audio_viz::AudioVizFrame>,
    audio_capture_active: bool,
    #[cfg(any(windows, target_os = "macos"))]
    webview: Option<wry::WebView>,
    webview_url: Option<String>,
    webview_error: String,
    update_info: Option<updater::AppUpdateInfo>,
    update_check_result: Option<Receiver<Result<updater::AppUpdateInfo, String>>>,
    update_install_result: Option<Receiver<Result<(), String>>>,
    /// Whether the check that runs now may open the update question.
    update_ask: bool,
    update_prompt: bool,
    location_lookup: Option<Receiver<Result<Vec<weather::Place>, String>>>,
    location_matches: Vec<weather::Place>,
    location_error: String,
}

struct WeatherJob {
    updates: Receiver<weather::Update>,
    stop: mpsc::Sender<()>,
}

impl Drop for Home {
    fn drop(&mut self) {
        if let Some(tx) = self.audio_sender.take() {
            audio_viz::sync(&tx, false);
        }
        if let Some(stop) = &self.speed_stop {
            stop.store(true, std::sync::atomic::Ordering::Relaxed);
        }
    }
}

impl Drop for WeatherJob {
    fn drop(&mut self) {
        let _ = self.stop.send(());
    }
}

fn parse_color(value: &str, fallback: u32) -> u32 {
    let value = value.trim();
    if value.len() != 7 || !value.starts_with('#') {
        return fallback;
    }
    u32::from_str_radix(&value[1..], 16).unwrap_or(fallback)
}

fn color_hsv(color: u32) -> (f32, f32, f32) {
    let r = ((color >> 16) & 0xff) as f32 / 255.0;
    let g = ((color >> 8) & 0xff) as f32 / 255.0;
    let b = (color & 0xff) as f32 / 255.0;
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let delta = max - min;
    let hue = if delta == 0.0 {
        0.0
    } else if max == r {
        60.0 * ((g - b) / delta).rem_euclid(6.0)
    } else if max == g {
        60.0 * ((b - r) / delta + 2.0)
    } else {
        60.0 * ((r - g) / delta + 4.0)
    };
    (hue, if max == 0.0 { 0.0 } else { delta / max }, max)
}

fn hsv_color(hue: f32, saturation: f32, value: f32) -> u32 {
    let chroma = value * saturation;
    let sector = (hue.rem_euclid(360.0) / 60.0).rem_euclid(6.0);
    let x = chroma * (1.0 - (sector.rem_euclid(2.0) - 1.0).abs());
    let (r, g, b) = match sector as u8 {
        0 => (chroma, x, 0.0),
        1 => (x, chroma, 0.0),
        2 => (0.0, chroma, x),
        3 => (0.0, x, chroma),
        4 => (x, 0.0, chroma),
        _ => (chroma, 0.0, x),
    };
    let m = value - chroma;
    let channel = |component: f32| ((component + m) * 255.0).round() as u32;
    (channel(r) << 16) | (channel(g) << 8) | channel(b)
}

fn home_shader_palette(preferences: &AppPreferences, random_hue: u16) -> [u32; 4] {
    let (hue, saturation, value) = if preferences.clock_bg_color_custom {
        color_hsv(parse_color(&preferences.clock_bg_color, 0x3b82f6))
    } else {
        color_hsv(parse_color(&preferences.clock_digit_color, 0xf3d37a))
    };
    let stronger = !preferences.clock_bg_color_custom && saturation < 0.14 && value > 0.82;
    let hue = if stronger {
        f32::from(random_hue)
    } else if preferences.clock_bg_color_custom {
        hue
    } else {
        (hue + 180.0) % 360.0
    };
    let tones = if stronger {
        [
            (0.46, -18.0, 0.86),
            (0.34, 16.0, 0.90),
            (0.22, 34.0, 0.78),
            (0.52, -8.0, 0.74),
        ]
    } else {
        [
            (0.72, -18.0, 0.72),
            (0.58, 16.0, 0.80),
            (0.42, 34.0, 0.66),
            (0.84, -8.0, 0.55),
        ]
    };
    tones.map(|(value, shift, saturation)| hsv_color(hue + shift, saturation, value))
}

/// A random number from 0 to 1, for decoration.
fn chance() -> f32 {
    use std::hash::{BuildHasher, Hasher};
    let random = std::hash::RandomState::new().build_hasher().finish();
    (random >> 40) as f32 / (1u64 << 24) as f32
}

fn format_home_date(date: chrono::NaiveDate) -> String {
    let day = date.day();
    let suffix = match day % 100 {
        11..=13 => "th",
        _ => match day % 10 {
            1 => "st",
            2 => "nd",
            3 => "rd",
            _ => "th",
        },
    };
    format!(
        "{}, {day}{suffix} of {}",
        date.format("%A"),
        date.format("%B")
    )
}

fn clock_font_bytes() -> Option<Vec<u8>> {
    use std::sync::{Arc, OnceLock};
    static FONT: OnceLock<Option<Arc<Vec<u8>>>> = OnceLock::new();
    FONT.get_or_init(|| {
        let candidates = [
            std::path::PathBuf::from(r"C:\Windows\Fonts\ARIALNB.TTF"),
            std::path::PathBuf::from(r"C:\Windows\Fonts\ARIALBD.TTF"),
            std::path::PathBuf::from("/System/Library/Fonts/Supplemental/Arial Narrow Bold.ttf"),
            std::path::PathBuf::from("/Library/Fonts/Arial Narrow Bold.ttf"),
            std::path::PathBuf::from(
                "/usr/share/fonts/truetype/msttcorefonts/Arial_Narrow_Bold.ttf",
            ),
            std::path::PathBuf::from(
                "/usr/share/fonts/truetype/liberation/LiberationSansNarrow-Bold.ttf",
            ),
            std::path::PathBuf::from(
                "/usr/share/fonts/truetype/liberation2/LiberationSans-Bold.ttf",
            ),
            std::path::PathBuf::from(
                "/usr/share/fonts/truetype/dejavu/DejaVuSansCondensed-Bold.ttf",
            ),
        ];
        candidates
            .iter()
            .find_map(|path| std::fs::read(path).ok())
            .map(Arc::new)
    })
    .as_ref()
    .map(|bytes| bytes.as_ref().clone())
}

fn editor_plugin() -> &'static astrodeck_core::PluginConfig {
    static PLUGIN: std::sync::OnceLock<astrodeck_core::PluginConfig> = std::sync::OnceLock::new();
    PLUGIN.get_or_init(|| {
        serde_json::from_str(include_str!("../../../plugins/vscode/plugin.json"))
            .expect("bundled VS Code plugin")
    })
}

fn teams_plugin() -> &'static astrodeck_core::PluginConfig {
    static PLUGIN: std::sync::OnceLock<astrodeck_core::PluginConfig> = std::sync::OnceLock::new();
    PLUGIN.get_or_init(|| {
        serde_json::from_str(include_str!("../../../plugins/teams/plugin.json"))
            .expect("bundled Teams plugin")
    })
}

struct NavTooltip(String);

impl Render for NavTooltip {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .px(px(10.))
            .py(px(6.))
            .rounded(px(6.))
            .bg(rgb(0x252832))
            .text_color(rgb(0xf5f5f7))
            .child(self.0.clone())
    }
}

fn existing_preferences() -> AppPreferences {
    if let Some(path) = settings::path() {
        return load_preferences(&path).unwrap_or_else(|error| {
            eprintln!("Unable to load AstroDeck preferences: {error}");
            AppPreferences::default()
        });
    }
    AppPreferences::default()
}

fn saved_lyrics_provider_order() -> Vec<String> {
    settings::path()
        .as_deref()
        .map(settings::load_lyrics_provider_order)
        .unwrap_or_else(default_lyrics_provider_order)
}

fn default_lyrics_provider_order() -> Vec<String> {
    settings::DEFAULT_LYRICS_PROVIDER_ORDER
        .iter()
        .map(|provider| (*provider).to_string())
        .collect()
}

impl Home {
    fn create_youtube_playlist(&mut self, cx: &mut Context<Self>) {
        if self.youtube_playlist_creating {
            return;
        }
        let name = self
            .youtube_playlist_name
            .as_ref()
            .map(|input| input.read(cx).text())
            .unwrap_or_default();
        let name = name.trim();
        if name.is_empty() || name.chars().count() > 100 {
            self.youtube_message = "Enter a playlist name of 100 characters or fewer.".into();
            cx.notify();
            return;
        }
        let result = self
            .youtube_job
            .as_ref()
            .ok_or_else(|| "YouTube Music is unavailable".to_string())
            .and_then(|job| job.send(youtube::Command::CreatePlaylist(name.to_string())));
        match result {
            Ok(()) => {
                self.youtube_playlist_creating = true;
                self.youtube_message = "Creating playlist…".into();
            }
            Err(error) => self.youtube_message = error,
        }
        cx.notify();
    }
    fn search_youtube(&mut self, cx: &mut Context<Self>) {
        if self.youtube_searching {
            return;
        }
        let query = self
            .youtube_search
            .as_ref()
            .map(|input| input.read(cx).text())
            .unwrap_or_default();
        let query = query.trim();
        if query.is_empty() {
            self.youtube_message = "Enter a search term.".into();
            cx.notify();
            return;
        }
        if query.chars().count() > 200 {
            self.youtube_message = "Search terms must be 200 characters or fewer.".into();
            cx.notify();
            return;
        }
        let result = self
            .youtube_job
            .as_ref()
            .ok_or_else(|| "YouTube Music is unavailable".to_string())
            .and_then(|job| job.send(youtube::Command::Search(query.to_string())));
        match result {
            Ok(()) => {
                self.youtube_searching = true;
                self.youtube_results.clear();
                self.youtube_results_heading = "Search results".into();
                self.youtube_message = "Searching…".into();
            }
            Err(error) => {
                self.youtube_message = error;
            }
        }
        cx.notify();
    }
    fn discover_youtube(&mut self, category: &str, cx: &mut Context<Self>) {
        if self.youtube_searching {
            return;
        }
        let label = match category {
            "popular" => "Most popular",
            "playlists" => "Popular playlists",
            "chill" => "Chill playlists",
            _ => "Trending now",
        };
        match self
            .youtube_job
            .as_ref()
            .ok_or_else(|| "YouTube Music is unavailable".to_string())
            .and_then(|job| job.send(youtube::Command::Discover(category.into())))
        {
            Ok(()) => {
                self.youtube_searching = true;
                self.youtube_results.clear();
                self.youtube_results_heading = label.into();
                self.youtube_message =
                    format!("Loading {label_lower}…", label_lower = label.to_lowercase());
            }
            Err(error) => self.youtube_message = error,
        }
        cx.notify();
    }
    fn show_youtube(&mut self, cx: &mut Context<Self>) {
        self.log("Scenes", "Opened YouTube Music");
        self.page = Page::YouTube;
        self.pause_teams();
        self.pause_sampling();
        self.plugin_image_updates = None;
        self.ensure_youtube();
        cx.notify();
    }

    fn ensure_youtube(&mut self) {
        if !self.live {
            return;
        }
        if self.youtube_job.is_none() {
            let base =
                settings::path().and_then(|path| path.parent().map(std::path::Path::to_path_buf));
            match youtube::start(base) {
                Ok(job) => self.youtube_job = Some(job),
                Err(error) => self.youtube_message = error,
            }
        }
        if let Some(job) = &self.youtube_job {
            if let Err(error) = job.send(youtube::Command::RefreshLibrary) {
                self.youtube_message = error;
            }
        }
    }

    fn send_youtube(&mut self, command: youtube::Command, cx: &mut Context<Self>) {
        self.log("YouTube Music", "YouTube Music action requested");
        let starts_playback = matches!(command, youtube::Command::Play(_, _))
            || (matches!(command, youtube::Command::Toggle)
                && self
                    .youtube_status
                    .as_ref()
                    .is_some_and(|status| !status.is_playing));
        if starts_playback {
            if let Some(job) = &self.spotify_job {
                if let Err(error) = job.send(spotify::Command::StopLocal) {
                    self.youtube_message = error;
                    cx.notify();
                    return;
                }
            }
        }
        self.youtube_message = match self
            .youtube_job
            .as_ref()
            .ok_or_else(|| "YouTube Music is unavailable".to_string())
            .and_then(|job| job.send(command))
        {
            Ok(()) => "Working…".into(),
            Err(error) => error,
        };
        cx.notify();
    }
    fn ensure_spotify(&mut self) {
        if !self.live {
            return;
        }
        if self.spotify_artwork_loader.is_none() {
            self.spotify_artwork_loader = Some(spotify::ArtworkLoader::start());
        }
        if self.spotify_job.is_none() {
            let preferences = settings::path();
            if let Some(base) = preferences.as_ref().and_then(|path| path.parent()) {
                match spotify::start(base.to_path_buf(), dirs::home_dir(), preferences.clone()) {
                    Ok(job) => self.spotify_job = Some(job),
                    Err(error) => self.spotify_message = error,
                }
            } else {
                self.spotify_message = "Could not locate Spotify's data directory.".into();
            }
        }
    }
    fn show_spotify(&mut self, cx: &mut Context<Self>) {
        self.log("Scenes", "Opened Spotify");
        self.page = Page::Spotify;
        self.pause_teams();
        self.pause_sampling();
        self.plugin_image_updates = None;
        self.resume_media();
        self.ensure_spotify();
        if self.spotify_job.is_some() {
            self.send_spotify(spotify::Command::Refresh, cx);
        } else {
            cx.notify();
        }
    }

    fn send_spotify(&mut self, command: spotify::Command, cx: &mut Context<Self>) {
        self.log("Spotify", "Spotify action requested");
        let starts_playback = matches!(
            command,
            spotify::Command::PlayPlaylist(_) | spotify::Command::QueuePlay(_, _, _)
        ) || (matches!(command, spotify::Command::Transport("togglePlay"))
            && self
                .spotify_status
                .as_ref()
                .is_some_and(|status| !status.is_playing));
        if starts_playback {
            if let Some(job) = &self.youtube_job {
                if self
                    .youtube_status
                    .as_ref()
                    .is_some_and(|status| status.is_playing)
                {
                    if let Err(error) = job.send(youtube::Command::Pause) {
                        self.spotify_message = error;
                        cx.notify();
                        return;
                    }
                }
            }
        }
        self.spotify_message = match self
            .spotify_job
            .as_ref()
            .ok_or_else(|| "Spotify is unavailable".to_string())
            .and_then(|job| job.send(command))
        {
            Ok(()) => "Working…".into(),
            Err(error) => error,
        };
        cx.notify();
    }

    fn apply_pending_fullscreen(&mut self, window: &Window) {
        if self.pending_fullscreen && window_ops::is_visible(window) {
            self.pending_fullscreen = false;
            if !window.is_fullscreen() {
                window.toggle_fullscreen();
            }
        }
    }
    fn set_autostart(&mut self, enabled: bool, cx: &mut Context<Self>) {
        if self.autostart_result.is_some() {
            return;
        }
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let result = autostart::set_enabled(enabled).and_then(|_| autostart::is_enabled());
            let _ = tx.send(result);
        });
        self.autostart_result = Some(rx);
        self.ui.settings.error = None;
        cx.notify();
    }

    /// Switches fullscreen and remembers it for the next start.
    fn set_fullscreen(&mut self, on: bool, window: &mut Window, cx: &mut Context<Self>) {
        if window.is_fullscreen() != on {
            window.toggle_fullscreen();
        }
        self.save_setting(settings::Change::StartFullscreen(on), cx);
    }

    fn show_settings(&mut self, cx: &mut Context<Self>) {
        self.log("Scenes", "Opened Settings");
        self.page = Page::Settings;
        self.ensure_spotify();
        self.teams_setup_status = astrodeck_core::teams::setup_status();
        self.pause_teams();
        self.pause_sampling();
        self.plugin_image_updates = None;
        if self.autostart_result.is_none() {
            self.autostart_enabled = autostart::is_enabled().ok();
        }
        cx.notify();
    }

    fn show_ai_status(&mut self, cx: &mut Context<Self>) {
        self.log("Scenes", "Opened AI status");
        self.page = Page::AiStatus;
        self.pause_teams();
        self.pause_sampling();
        self.plugin_image_updates = None;
        self.refresh_ai_sessions(cx);
        self.refresh_ai_usage(false, cx);
        cx.notify();
    }

    fn show_custom_view(&mut self, index: usize, cx: &mut Context<Self>) {
        if index >= self.preferences.custom_views.len() {
            return;
        }
        self.page = Page::CustomView(index);
        self.pause_teams();
        self.pause_sampling();
        self.plugin_image_updates = None;
        cx.notify();
    }

    fn check_for_updates(&mut self, cx: &mut Context<Self>) {
        if !self.live || self.update_check_result.is_some() || self.update_install_result.is_some() {
            return;
        }
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let _ = tx.send(updater::check_for_app_update());
        });
        self.update_check_result = Some(rx);
        self.ui.settings.update_error = None;
        cx.notify();
    }

    fn install_update(&mut self, cx: &mut Context<Self>) {
        if self.update_install_result.is_some() {
            return;
        }
        let Some(info) = &self.update_info else { return };
        let Some(download_url) = info.download_url.clone().filter(|_| info.available) else { return };
        let name = info.installer_name.clone().unwrap_or_else(|| "release asset".into());
        self.log("Updater", format!("Downloading update from {name}"));
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let _ = tx.send(updater::download_and_install_update(download_url));
        });
        self.update_install_result = Some(rx);
        self.ui.settings.update_error = None;
        self.update_prompt = false;
        cx.notify();
    }

    fn refresh_ai_sessions(&mut self, cx: &mut Context<Self>) {
        if !self.live {
            return;
        }
        if self.ai_sessions_result.is_some() {
            return;
        }
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let _ = tx.send(ai_status::get_ai_sessions());
        });
        self.ai_sessions_result = Some(rx);
        cx.notify();
    }

    fn refresh_ai_usage(&mut self, force: bool, cx: &mut Context<Self>) {
        if !self.live || self.ai_usage_busy {
            return;
        }
        let token = self.preferences.copilot_token.clone();
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let _ = tx.send(ai_status::get_ai_usage(token, force));
        });
        self.ai_usage_busy = true;
        self.ai_usage_result = Some(rx);
        cx.notify();
    }

    fn start_speed_test(&mut self, cx: &mut Context<Self>) {
        if self.speed_stop.is_some() {
            return;
        }
        let id = format!("gpui-{}", chrono::Utc::now().timestamp_millis());
        let provider = self.preferences.speed_test_provider.clone();
        let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let worker_stop = stop.clone();
        let (tx, rx) = mpsc::channel();
        self.speed_updates = Some(rx);
        self.speed_stop = Some(stop);
        self.speed_progress = Some(speed_test::SpeedProgress {
            id: id.clone(),
            phase: "ping".into(),
            ping_ms: None,
            jitter_ms: None,
            loss_percent: None,
            down_mbps: None,
            up_mbps: None,
            server: None,
            location: None,
            error: None,
        });
        std::thread::spawn(move || {
            let _ = speed_test::run_speed_test(tx, id, provider, worker_stop);
        });
        cx.notify();
    }

    fn cancel_speed_test(&mut self, cx: &mut Context<Self>) {
        self.stop_speed_test();
        cx.notify();
    }

    fn stop_speed_test(&mut self) {
        if let Some(stop) = &self.speed_stop {
            stop.store(true, std::sync::atomic::Ordering::Relaxed);
        }
        self.speed_stop = None;
        self.speed_updates = None;
        self.speed_progress = None;
    }

    fn sync_audio_capture(&mut self, should_run: bool) {
        if self.audio_capture_active == should_run {
            return;
        }
        self.audio_capture_active = should_run;
        if should_run {
            let (tx, rx) = mpsc::channel();
            audio_viz::sync(&tx, true);
            self.audio_sender = Some(tx);
            self.audio_updates = Some(rx);
        } else if let Some(tx) = self.audio_sender.take() {
            audio_viz::sync(&tx, false);
            self.audio_updates = None;
            self.audio_frame = None;
        }
    }

    fn setup_teams(&mut self, cx: &mut Context<Self>) {
        if self.teams_setup_result.is_some() {
            return;
        }
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let _ = tx.send(astrodeck_core::teams::setup());
        });
        self.teams_setup_result = Some(rx);
        self.ui.settings.teams_error = None;
        cx.notify();
    }

    /// Applies a change right away and writes it to the preferences file in the background.
    fn save_setting(&mut self, change: settings::Change, cx: &mut Context<Self>) {
        let next = match settings::preview(&self.preferences, change.clone()) {
            Ok(next) => next,
            Err(error) => {
                self.log_error("Settings", error.clone());
                self.ui.settings.error = Some(error);
                return cx.notify();
            }
        };
        self.ui.settings.error = None;
        let before = std::mem::replace(&mut self.preferences, next);
        let now = &self.preferences;
        let weather_changed = now.temperature_unit != before.temperature_unit
            || now.clock_location != before.clock_location;
        let pins_changed = now.pinned_playlists != before.pinned_playlists;
        if weather_changed {
            self.pause_weather();
            self.weather = None;
            self.weather_status = "Loading weather…".into();
            self.resume_weather();
        }
        if pins_changed {
            self.pins_changed = true;
        }
        if !self.live {
            return cx.notify();
        }
        if self.settings_queue.back().is_some_and(|last| change.replaces(last)) {
            self.settings_queue.pop_back();
        }
        self.settings_queue.push_back(change);
        self.write_settings();
        cx.notify();
    }

    /// Saves the next change once the one before it is written.
    fn write_settings(&mut self) {
        if self.settings_result.is_some() {
            return;
        }
        let Some(change) = self.settings_queue.pop_front() else { return };
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let result = settings::path()
                .ok_or_else(|| "Could not locate preferences".to_string())
                .and_then(|path| settings::apply(&path, change));
            let _ = tx.send(result.map(|_| ()));
        });
        self.settings_result = Some(rx);
    }

    /// Saves the typed place, or the location of this computer when nothing was typed.
    fn save_location(&mut self, cx: &mut Context<Self>) {
        if self.location_lookup.is_some() {
            return;
        }
        let query = self.ui.settings.location.read(cx).text().trim().to_string();
        self.location_matches.clear();
        self.location_error.clear();
        if query.is_empty() {
            return self.choose_location(query, cx);
        }
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let _ = tx.send(weather::search_places(&query));
        });
        self.location_lookup = Some(rx);
        cx.notify();
    }

    fn choose_location(&mut self, place: String, cx: &mut Context<Self>) {
        self.location_matches.clear();
        self.location_error.clear();
        self.ui.settings.location.update(cx, |input, cx| input.set_text(&place, cx));
        self.save_setting(settings::Change::ClockLocation(place), cx);
    }

    fn resume_teams(&mut self) {
        if !self.live {
            return;
        }
        if self.page != Page::Teams || self.teams_job.is_some() {
            return;
        }
        match teams::start() {
            Ok(job) => {
                self.teams_job = Some(job);
                self.teams_error.clear();
            }
            Err(error) => {
                self.teams_error = error;
            }
        }
    }

    fn pause_teams(&mut self) {
        self.teams_job = None;
        self.teams_status = astrodeck_core::teams::TeamsStatus::default();
    }

    fn show_teams(&mut self, cx: &mut Context<Self>) {
        self.log("Scenes", "Opened Microsoft Teams");
        self.page = Page::Teams;
        self.plugin_image_updates = None;
        self.pause_sampling();
        self.resume_teams();
        cx.notify();
    }

    fn run_teams_action(&mut self, action: &str, cx: &mut Context<Self>) {
        self.log("Teams", format!("Teams action: {action}"));
        if matches!(
            action,
            "goCalendar"
                | "goActivity"
                | "toggleMute"
                | "toggleCamera"
                | "shareScreen"
                | "raiseHand"
                | "leaveMeeting"
        ) {
            self.teams_error = editor::execute(&format!("teams.{action}"))
                .err()
                .unwrap_or_default();
            cx.notify();
            return;
        }
        self.teams_error = self
            .teams_job
            .as_ref()
            .ok_or_else(|| "Teams is not connected".to_string())
            .and_then(|job| {
                astrodeck_core::teams::command(&job.state, action.trim_start_matches("teams."))
            })
            .err()
            .unwrap_or_default();
        cx.notify();
    }
    fn resume_media(&mut self) {
        if !self.live {
            return;
        }
        if self.media_job.is_none() {
            self.media_job = Some(media::start());
        }
    }

    fn pause_media(&mut self) {
        self.media_job = None;
        self.media_snapshot = None;
    }

    fn send_media(&mut self, command: media::Command, cx: &mut Context<Self>) {
        let action = match command {
            media::Command::Toggle => "toggle playback",
            media::Command::Previous => "previous track",
            media::Command::Next => "next track",
            media::Command::Seek(_) => "seek track",
            media::Command::Volume(_) => "change system volume",
        };
        self.log("System media", format!("System media action: {action}"));
        self.media_status.clear();
        if matches!(
            command,
            media::Command::Toggle | media::Command::Next | media::Command::Previous
        ) && self
            .youtube_status
            .as_ref()
            .is_some_and(|status| status.is_playing)
        {
            if let Some(job) = &self.youtube_job {
                if let Err(error) = job.send(youtube::Command::Pause) {
                    self.media_status = error;
                    cx.notify();
                    return;
                }
            }
        }
        if self
            .media_job
            .as_ref()
            .is_none_or(|job| job.commands.send(command).is_err())
        {
            self.media_status = "System media unavailable.".into();
        }
        cx.notify();
    }

    fn resume_weather(&mut self) {
        if !self.live {
            return;
        }
        if self.weather_job.is_some() {
            return;
        }
        let (updates_tx, updates) = mpsc::channel();
        let (stop, stop_rx) = mpsc::channel();
        let location = self.preferences.clock_location.clone();
        let unit = self.preferences.temperature_unit.clone();
        std::thread::spawn(move || loop {
            let status = |text| {
                let _ = updates_tx.send(weather::Update::Status(text));
            };
            let result = weather::fetch(&location, &unit, status);
            if updates_tx.send(weather::Update::Done(result)).is_err() {
                break;
            }
            match stop_rx.recv_timeout(Duration::from_secs(15 * 60)) {
                Err(mpsc::RecvTimeoutError::Timeout) => {}
                Ok(()) | Err(mpsc::RecvTimeoutError::Disconnected) => break,
            }
        });
        self.weather_job = Some(WeatherJob { updates, stop });
    }

    fn pause_weather(&mut self) {
        self.weather_job = None;
    }

    fn show_performance(&mut self, cx: &mut Context<Self>) {
        self.log("Scenes", "Opened performance stats");
        self.page = Page::Performance;
        self.pause_teams();
        self.plugin_image_updates = None;
        self.resume_sampling();
        cx.notify();
    }

    fn resume_sampling(&mut self) {
        if !self.live {
            return;
        }
        if self.page != Page::Performance {
            return;
        }
        if self.performance.is_some() {
            return;
        }
        let (tx, rx) = mpsc::sync_channel(1);
        std::thread::spawn(move || loop {
            if tx.send(get_system_stats()).is_err() {
                break;
            }
            std::thread::sleep(Duration::from_secs(1));
        });
        self.performance = Some(rx);
    }

    fn pause_sampling(&mut self) {
        self.performance = None;
        self.snapshot = None;
    }

    fn show_home(&mut self, cx: &mut Context<Self>) {
        self.log("Scenes", "Opened Home");
        self.page = Page::Home;
        self.pause_teams();
        self.plugin_image_updates = None;
        self.pause_sampling();
        cx.notify();
    }

    fn show_weather(&mut self, cx: &mut Context<Self>) {
        self.log("Scenes", "Opened Weather");
        self.page = Page::Weather;
        self.pause_teams();
        self.plugin_image_updates = None;
        self.pause_sampling();
        cx.notify();
    }

    fn show_media(&mut self, cx: &mut Context<Self>) {
        self.log("Scenes", "Opened system media");
        self.page = Page::Media;
        self.pause_teams();
        self.plugin_image_updates = None;
        self.pause_sampling();
        cx.notify();
    }

    fn show_editor(&mut self, cx: &mut Context<Self>) {
        self.log("Scenes", "Opened VS Code shortcuts");
        self.page = Page::Editor;
        self.pause_teams();
        self.action_status.clear();
        self.plugin_image_updates = None;
        self.pause_sampling();
        cx.notify();
    }

    fn run_editor_action(&mut self, action: String, cx: &mut Context<Self>) {
        self.log("VS Code", format!("VS Code shortcut: {action}"));
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let _ = tx.send(editor::execute(&action));
        });
        self.action_result = Some(rx);
        self.action_status = "Sending shortcut…".into();
        cx.notify();
    }

    fn show_plugin(&mut self, index: usize, cx: &mut Context<Self>) {
        if let Some(plugin) = self.plugins.get(index) {
            let name = plugin.name.clone();
            self.log("Scenes", format!("Opened plugin: {name}"));
        }
        self.page = Page::Plugin(index);
        self.pause_teams();
        self.action_status.clear();
        self.pause_sampling();
        self.plugin_images.clear();
        self.plugin_image_updates = None;
        self.resume_plugin_images();
        cx.notify();
    }

    fn resume_plugin_images(&mut self) {
        if !self.live {
            return;
        }
        let Page::Plugin(index) = self.page else {
            return;
        };
        if self.plugin_image_updates.is_some() {
            return;
        }
        let Some(plugin) = self.plugins.get(index) else {
            return;
        };
        let images: Vec<_> = plugin
            .layout
            .buttons
            .iter()
            .enumerate()
            .filter_map(|(index, button)| button.image.clone().map(|source| (index, source)))
            .collect();
        if images.is_empty() {
            return;
        }
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            for (index, source) in images {
                if tx.send((index, icons::load(&source))).is_err() {
                    break;
                }
            }
        });
        self.plugin_image_updates = Some(rx);
    }

    fn run_plugin_action(&mut self, action: astrodeck_core::ActionSpec, cx: &mut Context<Self>) {
        self.log("Plugins", "Plugin action requested");
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let _ = tx.send(plugins::execute(&action));
        });
        self.action_result = Some(rx);
        self.action_status = "Opening…".into();
        cx.notify();
    }

    fn run_plugin_action_string(&mut self, action: String, cx: &mut Context<Self>) {
        let Some((namespace, command)) = action.split_once('.') else {
            self.action_status = format!("Invalid action: {action}");
            cx.notify();
            return;
        };
        match namespace {
            "core" => match command {
                "settings" => self.show_settings(cx),
                "refresh" => {
                    self.resume_plugin_images();
                    self.action_status = "Refreshed".into();
                    cx.notify();
                }
                "plugins" | "info" => {
                    self.action_status = "Done".into();
                    cx.notify();
                }
                _ => {
                    self.action_status = format!("Unknown core action: {command}");
                    cx.notify();
                }
            },
            "teams" => {
                self.show_teams(cx);
                self.run_teams_action(command, cx);
            }
            "vscode" => self.run_editor_action(action, cx),
            "spotify" => {
                let command = match command {
                    "togglePlay" => spotify::Command::Transport("togglePlay"),
                    "nextTrack" => spotify::Command::Transport("nextTrack"),
                    "prevTrack" => spotify::Command::Transport("prevTrack"),
                    "toggleShuffle" => spotify::Command::Shuffle,
                    "like" => spotify::Command::Like,
                    _ => {
                        self.action_status = format!("Unknown Spotify action: {command}");
                        cx.notify();
                        return;
                    }
                };
                self.ensure_spotify();
                self.send_spotify(command, cx);
            }
            "youtubeMusic" => {
                let command = match command {
                    "togglePlay" => youtube::Command::Toggle,
                    "prevTrack" => youtube::Command::Previous,
                    "nextTrack" => youtube::Command::Next,
                    "toggleShuffle" => youtube::Command::Shuffle,
                    "like" => youtube::Command::SetSaved(
                        !self
                            .youtube_status
                            .as_ref()
                            .is_some_and(|status| status.is_current_track_saved),
                    ),
                    _ => {
                        self.action_status = format!("Unknown YouTube Music action: {command}");
                        cx.notify();
                        return;
                    }
                };
                self.ensure_youtube();
                self.send_youtube(command, cx);
            }
            "media" => {
                let command = match command {
                    "togglePlay" => media::Command::Toggle,
                    "prevTrack" => media::Command::Previous,
                    "nextTrack" => media::Command::Next,
                    _ => {
                        self.action_status = format!("Unknown media action: {command}");
                        cx.notify();
                        return;
                    }
                };
                self.show_media(cx);
                self.send_media(command, cx);
            }
            _ => {
                self.action_status = format!("Unknown action namespace: {namespace}");
                cx.notify();
            }
        }
    }
}

impl Render for Home {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.poll(window, cx);
        let content = self.view(window, cx);
        div()
            .id("astrodeck-root")
            .size_full()
            .when_some(self.focus.as_ref(), |view, focus| view.track_focus(focus))
            .on_key_down(cx.listener(|this, event: &gpui::KeyDownEvent, window, cx| {
                if event.is_held {
                    return;
                }
                match event.keystroke.key.as_str() {
                    "escape" if this.ui.sheets.open.is_some() => this.ui.sheets.close(),
                    "escape" if window.is_fullscreen() => this.set_fullscreen(false, window, cx),
                    "f11" => this.set_fullscreen(!window.is_fullscreen(), window, cx),
                    _ => return,
                }
                cx.notify();
                cx.stop_propagation();
            }))
            .child(ui::press_tracker(cx))
            .child(content)
    }
}

impl Home {
    /// Takes in what the background workers reported since the last frame.
    fn poll(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.apply_pending_fullscreen(window);
        let requested_custom_url = match self.page {
            Page::CustomView(index) => self
                .preferences
                .custom_views
                .get(index)
                .map(|view| view.url.clone()),
            _ => None,
        };
        let custom_url =
            requested_custom_url.and_then(|url| match settings::normalize_custom_url(&url) {
                Ok(url) => Some(url),
                Err(error) => {
                    self.webview_error = error;
                    None
                }
            });
        #[cfg(any(windows, target_os = "macos"))]
        {
            if let Some(url) = custom_url.as_deref() {
                if self.webview_url.as_deref() != Some(url) {
                    self.webview = None;
                    self.webview_url = None;
                    self.webview_error.clear();
                    let bounds = window.bounds();
                    let size = wry::Rect {
                        position: wry::dpi::LogicalPosition::new(120.0, 0.0).into(),
                        size: wry::dpi::LogicalSize::new(
                            (f32::from(bounds.size.width) - 120.0).max(1.0),
                            f32::from(bounds.size.height).max(1.0),
                        )
                        .into(),
                    };
                    match wry::WebViewBuilder::new()
                        .with_url(url)
                        .with_bounds(size)
                        .build_as_child(window)
                    {
                        Ok(webview) => {
                            self.webview = Some(webview);
                            self.webview_url = Some(url.to_string());
                        }
                        Err(error) => {
                            self.webview_error = format!("Could not open website: {error}")
                        }
                    }
                }
                if let Some(webview) = &self.webview {
                    let bounds = window.bounds();
                    let _ = webview.set_bounds(wry::Rect {
                        position: wry::dpi::LogicalPosition::new(120.0, 0.0).into(),
                        size: wry::dpi::LogicalSize::new(
                            (f32::from(bounds.size.width) - 120.0).max(1.0),
                            f32::from(bounds.size.height).max(1.0),
                        )
                        .into(),
                    });
                }
            } else {
                self.webview = None;
                self.webview_url = None;
            }
        }
        #[cfg(not(any(windows, target_os = "macos", target_os = "linux")))]
        if custom_url.is_some() {
            self.webview_error = "Embedded websites are unavailable on this platform.".into();
        }
        #[cfg(target_os = "linux")]
        if let Some(url) = custom_url.as_deref() {
            let parent = x11_webview_parent(window);
            if parent.is_none() {
                self.webview = None;
                self.webview_url = None;
                self.webview_error =
                    "Embedded websites on Linux currently require an X11 session.".into();
            } else if !gtk::is_initialized_main_thread() {
                match gtk::init() {
                    Ok(()) => self.webview_error.clear(),
                    Err(error) => {
                        self.webview = None;
                        self.webview_url = None;
                        self.webview_error = format!("Could not initialize WebKitGTK: {error}");
                    }
                }
            }
            if parent.is_some() && gtk::is_initialized_main_thread() {
                self.webview_error.clear();
                if self.webview_url.as_deref() != Some(url) {
                    self.webview = None;
                    self.webview_url = None;
                    self.webview_error.clear();
                    let bounds = window.bounds();
                    let size = wry::Rect {
                        position: wry::dpi::LogicalPosition::new(120.0, 0.0).into(),
                        size: wry::dpi::LogicalSize::new(
                            (f32::from(bounds.size.width) - 120.0).max(1.0),
                            f32::from(bounds.size.height).max(1.0),
                        )
                        .into(),
                    };
                    match wry::WebViewBuilder::new()
                        .with_url(url)
                        .with_bounds(size)
                        .build_as_child(parent.as_ref().expect("X11 parent was validated"))
                    {
                        Ok(webview) => {
                            self.webview = Some(webview);
                            self.webview_url = Some(url.to_string());
                        }
                        Err(error) => {
                            self.webview_error = format!("Could not open website: {error}")
                        }
                    }
                }
                if let Some(webview) = &self.webview {
                    let bounds = window.bounds();
                    let _ = webview.set_bounds(wry::Rect {
                        position: wry::dpi::LogicalPosition::new(120.0, 0.0).into(),
                        size: wry::dpi::LogicalSize::new(
                            (f32::from(bounds.size.width) - 120.0).max(1.0),
                            f32::from(bounds.size.height).max(1.0),
                        )
                        .into(),
                    });
                    let _ = gtk::main_iteration_do(false);
                }
            }
        }
        #[cfg(target_os = "linux")]
        if custom_url.is_none() {
            self.webview = None;
            self.webview_url = None;
            self.webview_error.clear();
        }
        self.sync_audio_capture(self.page == Page::Home && self.preferences.audio_visualizer);
        if let Some(rx) = &self.audio_updates {
            while let Ok(frame) = rx.try_recv() {
                self.audio_frame = Some(frame);
            }
        }
        if self.page != Page::Performance && self.speed_stop.is_some() {
            if let Some(stop) = &self.speed_stop {
                stop.store(true, std::sync::atomic::Ordering::Relaxed);
            }
            self.speed_stop = None;
            self.speed_updates = None;
            self.speed_progress = None;
        }
        let youtube_visible =
            self.youtube_job.is_some() && matches!(self.page, Page::YouTube | Page::Home);
        if self.youtube_visible != youtube_visible {
            self.youtube_visible = youtube_visible;
            if let Some(job) = &self.youtube_job {
                if let Err(error) = job.send(youtube::Command::SetVisible(youtube_visible)) {
                    self.youtube_message = error;
                }
            }
        }
        let spotify_visible = matches!(self.page, Page::Spotify | Page::Settings);
        if self.spotify_visible != spotify_visible {
            self.spotify_visible = spotify_visible;
            if let Some(job) = &self.spotify_job {
                if let Err(error) = job.send(spotify::Command::SetVisible(spotify_visible)) {
                    self.spotify_message = error;
                }
            }
        }
        if let Some(rx) = &self.performance {
            while let Ok(snapshot) = rx.try_recv() {
                self.snapshot = Some(snapshot);
            }
        }
        if let Some(job) = &self.media_job {
            while let Ok(update) = job.updates.try_recv() {
                if let (Ok(snapshot), Some(media_presence)) = (&update, &self.media_presence) {
                    let state = match snapshot {
                        Some(snapshot) => (true, snapshot.playing),
                        None => (false, false),
                    };
                    let _ = media_presence.try_send(state);
                }
                match update {
                    Ok(snapshot) => {
                        self.media_snapshot = snapshot;
                        if !self.media_status.starts_with("Action failed:") {
                            self.media_status.clear();
                        }
                    }
                    Err(error) => {
                        self.media_status = error;
                    }
                }
            }
        }
        if let Some(sessions) = self
            .ai_sessions_result
            .as_ref()
            .and_then(|rx| rx.try_recv().ok())
        {
            self.ai_sessions = Some(sessions);
            self.ai_sessions_result = None;
        }
        if let Some(result) = self
            .ai_usage_result
            .as_ref()
            .and_then(|rx| rx.try_recv().ok())
        {
            self.ai_usage_busy = false;
            self.ai_usage_result = None;
            match result {
                Ok(usage) => {
                    self.ai_usage = Some(usage);
                    self.ai_usage_error.clear();
                }
                Err(error) => self.ai_usage_error = error,
            }
        }
        let mut speed_finished = false;
        if let Some(rx) = &self.speed_updates {
            while let Ok(progress) = rx.try_recv() {
                speed_finished = matches!(progress.phase.as_str(), "done" | "error");
                let progress = match self.speed_progress.take() {
                    Some(known) => progress.keep(known),
                    None => progress,
                };
                self.speed_progress = Some(progress);
            }
        }
        if speed_finished {
            self.speed_stop = None;
            self.speed_updates = None;
        }
        if let Some(result) = self
            .update_check_result
            .as_ref()
            .and_then(|rx| rx.try_recv().ok())
        {
            self.update_check_result = None;
            match result {
                Ok(info) => {
                    if let Some(version) = info.latest_version.as_ref().filter(|_| info.available) {
                        self.log("Updater", format!("Update available: {version} (current {})", info.current_version));
                        self.update_prompt = std::mem::take(&mut self.update_ask)
                            && self.preferences.show_update_popups
                            && self.preferences.skipped_update_version.as_ref() != Some(version);
                    }
                    self.update_info = Some(info);
                }
                Err(error) => {
                    self.log_error("Updater", format!("Update check failed: {error}"));
                    self.ui.settings.update_error = Some(error);
                }
            }
            self.update_ask = false;
        }
        if let Some(result) = self
            .update_install_result
            .as_ref()
            .and_then(|rx| rx.try_recv().ok())
        {
            self.update_install_result = None;
            match result {
                Ok(()) => cx.quit(),
                Err(error) => {
                    self.log_error("Updater", format!("Update install failed: {error}"));
                    self.ui.settings.update_error = Some(error);
                    self.update_prompt = true;
                }
            }
        }
        if let Some(job) = &self.teams_job {
            while let Ok(status) = job.updates.try_recv() {
                self.teams_status = status;
            }
        }
        let mut youtube_art_request = None;
        let updates: Vec<_> = self
            .youtube_job
            .iter()
            .flat_map(|job| job.updates.try_iter())
            .collect();
        {
            for update in updates {
                match update {
                    youtube::Update::Status(status) => {
                        if let Some(url) = status
                            .current_cover_art_url
                            .as_ref()
                            .filter(|url| self.youtube_art_url.as_deref() != Some(url.as_str()))
                            .cloned()
                        {
                            self.youtube_art_url = Some(url.clone());
                            self.youtube_art = None;
                            self.youtube_palette = None;
                            youtube_art_request = Some(url);
                        } else if status.current_cover_art_url.is_none() {
                            self.youtube_art_url = None;
                            self.youtube_art = None;
                            self.youtube_palette = None;
                        }
                        self.youtube_status = Some(status);
                    }
                    youtube::Update::Search(result) => {
                        self.youtube_searching = false;
                        match result {
                            Ok(tracks) => {
                                self.youtube_message = if tracks.is_empty() {
                                    "No YouTube Music results found.".into()
                                } else {
                                    String::new()
                                };
                                self.youtube_results = tracks;
                            }
                            Err(error) => {
                                self.youtube_message = error;
                            }
                        }
                    }
                    youtube::Update::PlaylistCreated(result) => {
                        self.youtube_playlist_creating = false;
                        match result {
                            Ok(library) => {
                                self.youtube_library = Some(library);
                                self.youtube_message.clear();
                                if let Some(input) = &self.youtube_playlist_name {
                                    input.update(cx, |input, cx| input.clear(cx));
                                }
                            }
                            Err(error) => self.youtube_message = error,
                        }
                    }
                    youtube::Update::Library(result) => match result {
                        Ok(library) => {
                            self.youtube_library = Some(library);
                        }
                        Err(error) => {
                            self.youtube_message = error;
                        }
                    },
                    youtube::Update::Action(result) => {
                        self.youtube_action_done(&result, cx);
                        if let Err(error) = result {
                            self.youtube_message = error;
                        } else if !self.youtube_searching {
                            self.youtube_message.clear();
                        }
                    }
                    youtube::Update::Artwork(url, image) => {
                        if self.youtube_art_url.as_deref() == Some(url.as_str()) {
                            self.youtube_palette = image.as_deref().map(media::album_palette);
                            self.youtube_art = image;
                        }
                    }
                    youtube::Update::Lyrics(result) => {
                        let id = result.as_ref().ok().map(|lyrics| lyrics.track_id.clone());
                        self.lyrics_arrived(id.as_deref(), result);
                    }
                }
            }
        }
        if let Some(url) = youtube_art_request {
            self.send_youtube(youtube::Command::Artwork(url), cx);
        }
        let updates: Vec<_> = self
            .spotify_job
            .iter()
            .flat_map(|job| job.updates.try_iter())
            .collect();
        {
            for update in updates {
                match update {
                    spotify::Update::Status(Ok(status)) => {
                        if self
                            .spotify_status
                            .as_ref()
                            .and_then(|current| current.current_item_id.as_deref())
                            != status.current_item_id.as_deref()
                        {
                            self.spotify_art_url = None;
                            self.spotify_art = None;
                            self.spotify_palette = None;
                        }
                        if status.is_authenticated && self.ui.settings.spotify_task.is_none() {
                            self.ui.settings.spotify_hint = None;
                        }
                        if !status.is_authenticated {
                            self.spotify_playlists = None;
                        }
                        self.spotify_status = Some(status.clone());
                        if let Some(url) = status
                            .current_cover_art_url
                            .as_ref()
                            .filter(|url| self.spotify_art_url.as_deref() != Some(url.as_str()))
                        {
                            self.spotify_art_url = Some(url.clone());
                            self.spotify_art = None;
                            self.spotify_palette = None;
                            if let Some(job) = &self.spotify_job {
                                if let Err(error) =
                                    job.send(spotify::Command::Artwork(url.clone(), 1024))
                                {
                                    self.spotify_message = error;
                                }
                            }
                        }
                        if self.spotify_message == "Working…" {
                            self.spotify_message.clear();
                        }
                    }
                    spotify::Update::Status(Err(error)) => self.spotify_message = error,
                    spotify::Update::Playlists(result) => self.playlists_arrived(result),
                    spotify::Update::Queue(result) => self.queue_arrived(result),
                    spotify::Update::AddPlaylists(track, result) => {
                        self.add_playlists_arrived(track, result)
                    }
                    spotify::Update::SongLyrics(id, result) => {
                        self.lyrics_arrived(Some(&id), result)
                    }
                    spotify::Update::Artwork(url, image) => {
                        if self.spotify_art_url.as_deref() == Some(url.as_str()) {
                            self.spotify_palette = image.as_deref().map(media::album_palette);
                            self.spotify_art = image.clone();
                        }
                        if let Some(image) = image {
                            self.spotify_playlist_art.insert(url, image);
                        }
                    }
                    spotify::Update::Action(Ok(())) => {
                        self.sheet_action_done(&Ok(()), cx);
                        self.spotify_task_done(Ok(()));
                        self.spotify_message.clear();
                    }
                    spotify::Update::Action(Err(error)) => {
                        self.sheet_action_done(&Err(error.clone()), cx);
                        self.spotify_task_done(Err(error.clone()));
                        self.spotify_message = error;
                    }
                    spotify::Update::SigningIn(true) => self.spotify_task_done(Ok(())),
                    spotify::Update::SigningIn(false) => {}
                    spotify::Update::ClientConfig(config) => {
                        let input = self.ui.settings.client_id.clone();
                        input.update(cx, |input, cx| input.set_text(&config.client_id, cx));
                        self.spotify_client_config = Some(config);
                    }
                }
            }
        }
        if let Some(loader) = &self.spotify_artwork_loader {
            while let Ok((url, image)) = loader.updates.try_recv() {
                if let Some(image) = image {
                    self.spotify_playlist_art.insert(url, image);
                }
            }
        }
        if let Some(result) = self
            .teams_setup_result
            .as_ref()
            .and_then(|rx| rx.try_recv().ok())
        {
            self.teams_setup_result = None;
            match result {
                Ok(status) => self.teams_setup_status = status,
                Err(error) => {
                    self.log_error("Teams", format!("Failed to enable the Teams integration: {error}"));
                    self.ui.settings.teams_error = Some(error);
                }
            }
        }
        if let Some(result) = self
            .location_lookup
            .as_ref()
            .and_then(|rx| rx.try_recv().ok())
        {
            self.location_lookup = None;
            match result {
                Ok(places) if places.is_empty() => {
                    self.location_error = "No matching place. Try a city name.".into();
                }
                Ok(places) if places.len() == 1 => self.choose_location(places[0].display_name(), cx),
                Ok(places) => self.location_matches = places,
                Err(error) => self.location_error = error,
            }
        }
        if let Some(result) = self.settings_result.as_ref().and_then(|rx| rx.try_recv().ok()) {
            self.settings_result = None;
            if let Err(error) = result {
                self.log_error("Settings", format!("Failed to save preferences: {error}"));
                self.ui.settings.error = Some(error);
                self.settings_queue.clear();
                // Show again what is really saved.
                self.preferences = existing_preferences();
                self.youtube_lyrics_provider_order = saved_lyrics_provider_order();
            } else if std::mem::take(&mut self.pins_changed) {
                if let (Some(job), Some(page)) = (&self.spotify_job, &self.spotify_playlists) {
                    let _ = job.send(spotify::Command::Playlists(page.offset));
                }
            }
            self.write_settings();
        }
        if let Some(result) = self.autostart_result.as_ref().and_then(|rx| rx.try_recv().ok()) {
            self.autostart_result = None;
            match result {
                Ok(enabled) => {
                    self.autostart_enabled = Some(enabled);
                    self.log("Settings", if enabled {
                        "Enabled start on computer sign-in"
                    } else {
                        "Disabled start on computer sign-in"
                    });
                }
                Err(error) => {
                    self.log_error("Settings", format!("Failed to update start on boot: {error}"));
                    self.ui.settings.error = Some(error);
                }
            }
        }
        if let Some(rx) = &self.plugin_image_updates {
            while let Ok((index, image)) = rx.try_recv() {
                if let Some(image) = image {
                    self.plugin_images.insert(index, image);
                }
            }
        }
        if let Some(rx) = &self.plugin_refresh {
            let mut refreshed = None;
            while let Ok(plugins) = rx.try_recv() {
                refreshed = Some(plugins);
            }
            if let Some(plugins) = refreshed {
                let old = serde_json::to_value(&self.plugins).ok();
                let new = serde_json::to_value(&plugins).ok();
                if old != new {
                    let selected_id = match self.page {
                        Page::Plugin(index) => {
                            self.plugins.get(index).map(|plugin| plugin.id.clone())
                        }
                        _ => None,
                    };
                    self.plugins = plugins;
                    self.plugin_images.clear();
                    self.plugin_image_updates = None;
                    if let Some(selected_id) = selected_id {
                        if let Some(index) = self
                            .plugins
                            .iter()
                            .position(|plugin| plugin.id == selected_id)
                        {
                            self.page = Page::Plugin(index);
                            self.resume_plugin_images();
                        } else {
                            self.page = Page::Home;
                        }
                    }
                    cx.notify();
                }
            }
        }
        if let Some(rx) = &self.auto_scene_updates {
            let mut latest = None;
            while let Ok(scene) = rx.try_recv() {
                latest = Some(scene);
            }
            if let Some(scene) = latest {
                match scene.as_deref() {
                    Some("teams") if self.page != Page::Teams => self.show_teams(cx),
                    Some("spotify") if self.page != Page::Spotify => self.show_spotify(cx),
                    Some("media") if self.page != Page::Media => self.show_media(cx),
                    Some("vscode") if self.page != Page::Editor => self.show_editor(cx),
                    Some(id) => {
                        if let Some(index) = self.plugins.iter().position(|plugin| plugin.id == id)
                        {
                            if self.page != Page::Plugin(index) {
                                self.show_plugin(index, cx);
                            }
                        }
                    }
                    None if self.page != Page::Home => self.show_home(cx),
                    _ => {}
                }
            }
        }
        if let Some(job) = &self.weather_job {
            while let Ok(update) = job.updates.try_recv() {
                match update {
                    weather::Update::Status(status) => self.weather_status = status.into(),
                    weather::Update::Done(Ok(weather)) => {
                        self.weather = Some(weather);
                        self.weather_status.clear();
                    }
                    weather::Update::Done(Err(error)) => {
                        self.weather = None;
                        self.weather_status = error.into();
                    }
                }
            }
        }
        if let Some(result) = self
            .action_result
            .as_ref()
            .and_then(|rx| rx.try_recv().ok())
        {
            self.action_status = match result {
                Ok(()) => String::new(),
                Err(error) => format!("Action failed: {error}"),
            };
            self.action_result = None;
        }
    }
}

#[cfg(windows)]
fn set_window_visible(window: &Window, visible: bool) -> bool {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use windows::Win32::Foundation::HWND;
    use windows::Win32::UI::WindowsAndMessaging::{ShowWindow, SW_HIDE, SW_SHOW};
    let Ok(handle) = HasWindowHandle::window_handle(window) else {
        return false;
    };
    let RawWindowHandle::Win32(handle) = handle.as_raw() else {
        return false;
    };
    let hwnd = HWND(handle.hwnd.get() as *mut std::ffi::c_void);
    unsafe {
        let _ = ShowWindow(hwnd, if visible { SW_SHOW } else { SW_HIDE });
    }
    true
}

impl Home {
    /// Draws again as often as what is on screen needs.
    fn redraw(cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| loop {
            let interval = this
                .update(cx, |view: &mut Home, cx| {
                    cx.notify();
                    let home_wave_active = view.page == Page::Home
                        && (view
                            .media_snapshot
                            .as_ref()
                            .is_some_and(|media| media.playing)
                            || view
                                .youtube_status
                                .as_ref()
                                .is_some_and(|status| status.is_playing)
                            || view
                                .spotify_status
                                .as_ref()
                                .is_some_and(|status| status.is_playing));
                    if view.audio_capture_active {
                        Duration::from_millis(33)
                    } else if home_wave_active
                        || (cfg!(target_os = "linux") && view.webview.is_some())
                    {
                        Duration::from_millis(16)
                    } else if view.preferences.scene_background != "off"
                        && matches!(
                            view.page,
                            Page::Home
                                | Page::Performance
                                | Page::Weather
                                | Page::Media
                                | Page::Editor
                                | Page::Teams
                                | Page::YouTube
                                | Page::Spotify
                                | Page::CustomView(_)
                                | Page::Plugin(_)
                        )
                    {
                        Duration::from_millis(33)
                    } else {
                        Duration::from_secs(1)
                    }
                })
                .unwrap_or(Duration::from_secs(1));
            cx.background_executor().timer(interval).await;
            if this.update(cx, |_, _| ()).is_err() {
                break;
            }
        })
        .detach();
    }

    /// `live` starts the background workers. Without it nothing on the system is read, which the
    /// screenshots for the comparison with the Tauri app rely on.
    fn new(
        preferences: AppPreferences,
        tray_available: bool,
        live: bool,
        cx: &mut Context<Self>,
    ) -> Self {
        let home_hue = Local::now().timestamp_millis().unsigned_abs() as u16 % 360;
        let youtube_search =
            cx.new(|cx| text_input::TextInput::new("Search YouTube Music", cx));
        let youtube_playlist_name =
            cx.new(|cx| text_input::TextInput::new("New local playlist", cx));
        cx.subscribe(&youtube_search, |home: &mut Home, input, event, cx| {
            if matches!(event, text_input::InputEvent::Submitted) && !input.read(cx).text().trim().is_empty() {
                home.search_youtube(cx);
            }
            cx.notify();
        })
        .detach();
        cx.subscribe(&youtube_playlist_name, |home: &mut Home, input, event, cx| {
            if matches!(event, text_input::InputEvent::Submitted) && !input.read(cx).text().trim().is_empty() {
                home.create_youtube_playlist(cx);
            }
            cx.notify();
        })
        .detach();
        let (plugin_tx, plugin_refresh) = mpsc::sync_channel(1);
        if live {
            std::thread::spawn(move || loop {
                std::thread::sleep(Duration::from_secs(3));
                if plugin_tx.send(plugins::load_external()).is_err() {
                    break;
                }
            });
        }
        let (scene_tx, auto_scene_updates) = mpsc::sync_channel(4);
        let (media_presence_tx, media_presence_rx) = mpsc::sync_channel(1);
        if live {
            detection::start(settings::path(), scene_tx, media_presence_rx);
            Self::redraw(cx);
        }
        let mut home = Home {
            ui: ui::UiState::new(cx),
            live,
            preferences,
            home_hue,
            home_hue_changed: Instant::now(),
            page: Page::Home,
            settings_section: "general".into(),
            performance: None,
            snapshot: None,
            weather_job: None,
            weather: None,
            weather_status: "Finding location…".into(),
            plugins: if live { plugins::load_external() } else { Vec::new() },
            plugin_refresh: live.then_some(plugin_refresh),
            auto_scene_updates: live.then_some(auto_scene_updates),
            media_presence: live.then_some(media_presence_tx),
            action_result: None,
            action_status: String::new(),
            media_job: None,
            media_snapshot: None,
            media_status: String::new(),
            plugin_images: std::collections::HashMap::new(),
            plugin_image_updates: None,
            teams_job: None,
            teams_status: astrodeck_core::teams::TeamsStatus::default(),
            teams_error: String::new(),
            teams_setup_status: if live {
                astrodeck_core::teams::setup_status()
            } else {
                Default::default()
            },
            teams_setup_result: None,
            settings_result: None,
            settings_queue: Default::default(),
            pins_changed: false,
            autostart_enabled: live.then(|| autostart::is_enabled().ok()).flatten(),
            autostart_result: None,
            focus: Some(cx.focus_handle()),
            tray_available,
            pending_fullscreen: false,
            youtube_job: None,
            youtube_status: None,
            youtube_lyrics_provider_order: if live {
                saved_lyrics_provider_order()
            } else {
                default_lyrics_provider_order()
            },
            youtube_library: None,
            youtube_message: String::new(),
            youtube_search: Some(youtube_search),
            youtube_results: Vec::new(),
            youtube_results_heading: String::new(),
            youtube_searching: false,
            youtube_playlist_name: Some(youtube_playlist_name),
            youtube_playlist_creating: false,
            youtube_visible: false,
            youtube_art_url: None,
            youtube_art: None,
            youtube_palette: None,
            spotify_job: None,
            spotify_status: None,
            spotify_client_config: None,
            spotify_playlists: None,
            spotify_artwork_loader: None,
            spotify_playlist_art: std::collections::HashMap::new(),
            spotify_playlist_art_requested: std::collections::HashSet::new(),
            spotify_art_url: None,
            spotify_art: None,
            spotify_palette: None,
            spotify_message: String::new(),
            spotify_visible: false,
            location_lookup: None,
            location_matches: Vec::new(),
            location_error: String::new(),
            ai_sessions: None,
            ai_sessions_result: None,
            ai_usage: None,
            ai_usage_result: None,
            ai_usage_error: String::new(),
            ai_usage_busy: false,
            speed_updates: None,
            speed_stop: None,
            speed_progress: None,
            audio_updates: None,
            audio_sender: None,
            audio_frame: None,
            audio_capture_active: false,
            #[cfg(any(windows, target_os = "macos"))]
            webview: None,
            webview_url: None,
            webview_error: String::new(),
            update_info: None,
            update_check_result: None,
            update_install_result: None,
            update_ask: false,
            update_prompt: false,
        };
        if live {
            home.resume_weather();
            home.resume_media();
            home.log("App", "AstroDeck started");
            let place = home.preferences.clock_location.clone();
            home.ui.settings.location.update(cx, |input, cx| input.set_text(&place, cx));
            home.update_ask = true;
            home.check_for_updates(cx);
        }
        home
    }
}

fn open_window(cx: &mut App, tray_available: bool) -> gpui::WindowHandle<Home> {
    let preferences = existing_preferences();
    let hide_taskbar = tray_available && preferences.hide_taskbar_icon;
    let saved_window = window_ops::SavedWindowState::load();
    let start_fullscreen = saved_window
        .map(|state| state.fullscreen)
        .unwrap_or(preferences.start_fullscreen);
    let decorated = saved_window
        .map(|state| state.decorated)
        .unwrap_or(!start_fullscreen);
    let default_bounds = Bounds::new(point(px(120.), px(80.)), size(px(800.), px(600.)));
    let bounds = if cfg!(windows) {
        default_bounds
    } else {
        saved_window
            .map(|state| {
                Bounds::new(
                    point(px(state.x as f32), px(state.y as f32)),
                    size(px(state.width as f32), px(state.height as f32)),
                )
            })
            .unwrap_or(default_bounds)
    };
    let handle = cx
        .open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                titlebar: decorated.then_some(gpui::TitlebarOptions {
                    title: Some("AstroDeck".into()),
                    ..Default::default()
                }),
                ..Default::default()
            },
            move |window, cx| {
                if let Some(state) = saved_window {
                    window_ops::restore_geometry(window, state);
                }
                let view = cx.new(|cx| {
                    let mut home = Home::new(preferences, tray_available, true, cx);
                    home.pending_fullscreen = start_fullscreen;
                    home
                });
                if let Some(focus) = view.read(cx).focus.as_ref() {
                    window.focus(focus);
                }
                if hide_taskbar {
                    let _ = window_ops::set_taskbar_hidden(window, true);
                }
                #[cfg(windows)]
                {
                    let view = view.downgrade();
                    let decorated = decorated;
                    window.on_window_should_close(cx, move |window, cx| {
                        window_ops::save_geometry(window, window.is_fullscreen(), decorated);
                        if !tray_available {
                            return true;
                        }
                        if !set_window_visible(window, false) {
                            return true;
                        }
                        let _ = view.update(cx, |view, cx| {
                            view.ui.backdrop.hidden = true;
                            view.pause_sampling();
                            view.pause_weather();
                            view.pause_media();
                            view.pause_teams();
                            view.plugin_image_updates = None;
                            cx.notify();
                        });
                        false
                    });
                }
                #[cfg(not(windows))]
                {
                    let decorated = decorated;
                    window.on_window_should_close(cx, move |window, _cx| {
                        window_ops::save_geometry(window, window.is_fullscreen(), decorated);
                        true
                    });
                }
                view
            },
        )
        .expect("open GPUI window");
    handle
}

fn main() {
    #[cfg(all(windows, debug_assertions))]
    if let Some(plan) = parity::plan() {
        return parity::run(plan);
    }
    log_bus::start();
    #[cfg(target_os = "linux")]
    let _using_xwayland = prefer_xwayland_for_embedded_webviews();
    #[cfg(windows)]
    let Some(_instance) = tray::single_instance(&IDENTITY) else {
        if !std::env::args().any(|arg| arg == "--autostart")
            && !tray::forward_action(&IDENTITY, "show")
        {
            eprintln!("Could not contact the running AstroDeck");
        }
        return;
    };

    #[cfg(windows)]
    let force_show_window = std::env::args().any(|argument| argument == "--show");
    Application::new().with_assets(ui::kit::InlineSvgs).run(move |cx: &mut App| {
        text_input::bind_keys(cx);
        #[cfg(windows)]
        {
            use std::{cell::RefCell, rc::Rc};
            let (tx, rx) = mpsc::channel();
            match tray::start(&IDENTITY, &["Open AstroDeck", "Quit"], tx) {
                Ok(tray) => {
                    let window = Rc::new(RefCell::new(None::<gpui::WindowHandle<Home>>));
                    if force_show_window || !existing_preferences().start_minimized {
                        *window.borrow_mut() = Some(open_window(cx, true));
                        cx.activate(true);
                    }
                    cx.spawn(async move |cx| {
                        let _tray = tray;
                        loop {
                            while let Ok(event) = rx.try_recv() {
                                match event {
                                    event
                                        if event == tray::Event::Menu(0)
                                            || event == tray::Event::Action("show".into()) =>
                                    {
                                        let window = window.clone();
                                        let _ = cx.update(|cx| {
                                            let active =
                                                window.borrow().as_ref().is_some_and(|handle| {
                                                    handle
                                                        .update(cx, |view, window, cx| {
                                                            set_window_visible(window, true);
                                                            view.ui.backdrop.hidden = false;
                                                            view.apply_pending_fullscreen(window);
                                                            if view.tray_available
                                                                && view
                                                                    .preferences
                                                                    .hide_taskbar_icon
                                                            {
                                                                let _ =
                                                                    window_ops::set_taskbar_hidden(
                                                                        window, true,
                                                                    );
                                                            }
                                                            view.resume_sampling();
                                                            view.resume_weather();
                                                            view.resume_media();
                                                            view.resume_teams();
                                                            view.resume_plugin_images();
                                                            cx.notify();
                                                            window.activate_window()
                                                        })
                                                        .is_ok()
                                                });
                                            if !active {
                                                *window.borrow_mut() = Some(open_window(cx, true));
                                            }
                                            cx.activate(true);
                                        });
                                    }
                                    tray::Event::Menu(1) => {
                                        let _ = cx.update(|cx| cx.quit());
                                        return;
                                    }
                                    _ => {}
                                }
                            }
                            cx.background_executor()
                                .timer(Duration::from_millis(100))
                                .await;
                        }
                    })
                    .detach();
                }
                Err(error) => {
                    eprintln!("Could not start tray: {error}");
                    open_window(cx, false);
                    cx.activate(true);
                }
            }
        }
        #[cfg(not(windows))]
        {
            open_window(cx, false);
            cx.activate(true);
        }
    });
}

#[cfg(test)]
mod tests {
    use gpui::AppContext;

    use super::{
        format_home_date, home_shader_palette, parse_color, AppPreferences, Home, Page, X11WebViewParent,
    };

    #[cfg(target_os = "linux")]
    #[test]
    fn embedded_webviews_prefer_xwayland_only_when_available() {
        assert!(!super::should_use_xwayland(false, true));
        assert!(!super::should_use_xwayland(true, false));
        assert!(super::should_use_xwayland(true, true));
    }

    #[test]
    fn wry_x11_parent_preserves_the_shared_xcb_window_id() {
        use raw_window_handle::{HasWindowHandle, RawWindowHandle};

        let parent = X11WebViewParent { window_id: 42 };
        let handle = parent.window_handle().unwrap();
        assert!(matches!(
            handle.as_raw(),
            RawWindowHandle::Xlib(window) if window.window == 42
        ));
    }

    #[test]
    fn date_matches_home_ordinal_format() {
        let date = |day| chrono::NaiveDate::from_ymd_opt(2026, 11, day).unwrap();
        assert_eq!(format_home_date(date(1)), "Sunday, 1st of November");
        assert_eq!(format_home_date(date(2)), "Monday, 2nd of November");
        assert_eq!(format_home_date(date(3)), "Tuesday, 3rd of November");
        assert_eq!(format_home_date(date(11)), "Wednesday, 11th of November");
        assert_eq!(format_home_date(date(21)), "Saturday, 21st of November");
    }

    #[test]
    fn invalid_colors_fall_back() {
        assert_eq!(parse_color("#abcdef", 0), 0xabcdef);
        assert_eq!(parse_color("#xyzxyz", 42), 42);
        assert_eq!(parse_color("#fff", 42), 42);
        assert_eq!(parse_color("ééé", 42), 42);
    }

    #[test]
    fn home_shader_palette_uses_neutral_accent_hue_and_custom_background() {
        let mut preferences =
            AppPreferences { clock_digit_color: "#f5f5f7".into(), ..Default::default() };
        assert_ne!(
            home_shader_palette(&preferences, 35),
            home_shader_palette(&preferences, 220)
        );
        preferences.clock_bg_color_custom = true;
        preferences.clock_bg_color = "#3b82f6".into();
        assert_eq!(
            home_shader_palette(&preferences, 35),
            home_shader_palette(&preferences, 220)
        );
    }

    #[gpui::test]
    fn sampling_can_pause_and_resume_without_losing_selected_view(cx: &mut gpui::TestAppContext) {
        let view = cx.new(|cx| Home::new(AppPreferences::default(), false, false, cx));
        view.update(cx, |view, _| {
            view.live = true;
            view.page = Page::Performance;
            view.resume_sampling();
            assert!(view.performance.is_some());
            view.pause_sampling();
            assert!(view.performance.is_none());
            assert!(view.page == Page::Performance);
            view.resume_sampling();
            assert!(view.performance.is_some());
            view.pause_sampling();
        });
    }
}
