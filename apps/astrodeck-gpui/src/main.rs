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
mod log_bus;
#[rustfmt::skip]
#[path = "../../../src-tauri/src/lyrics.rs"]
mod lyrics;
mod media;
mod plugins;
mod settings;
mod speed_test;
mod spotify;
mod teams;
mod text_input;
#[cfg(windows)]
mod tray;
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
    div, linear_color_stop, linear_gradient, point, prelude::*, px, rgb, size, App, AppContext,
    Application, Bounds, Context, MouseButton, Pixels, Window, WindowAppearance, WindowBounds,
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
    settings_result: Option<Receiver<Result<AppPreferences, String>>>,
    settings_status: String,
    activity_log: Vec<String>,
    autostart_enabled: Option<bool>,
    autostart_result: Option<Receiver<Result<bool, String>>>,
    focus: Option<gpui::FocusHandle>,
    tray_available: bool,
    pending_fullscreen: bool,
    youtube_job: Option<youtube::YouTubeJob>,
    youtube_status: Option<astrodeck_youtube::YouTubeStatus>,
    youtube_lyrics: Option<lyrics::LyricsDocument>,
    youtube_lyrics_busy: bool,
    youtube_lyrics_open: bool,
    youtube_lyrics_provider_order: Vec<String>,
    youtube_library: Option<astrodeck_youtube::YouTubeLocalLibrary>,
    youtube_message: String,
    youtube_search: Option<gpui::Entity<text_input::TextInput>>,
    youtube_results: Vec<astrodeck_youtube::YouTubeSearchTrack>,
    youtube_results_heading: String,
    youtube_searching: bool,
    youtube_playlist_name: Option<gpui::Entity<text_input::TextInput>>,
    youtube_playlist_id: Option<String>,
    youtube_add_track: Option<astrodeck_youtube::YouTubeSearchTrack>,
    youtube_playlist_creating: bool,
    youtube_scroll: gpui::ScrollHandle,
    youtube_visible: bool,
    youtube_art_url: Option<String>,
    youtube_art: Option<std::sync::Arc<gpui::RenderImage>>,
    youtube_palette: Option<Vec<u32>>,
    scene_texture_key: Option<String>,
    scene_texture: Option<std::sync::Arc<gpui::RenderImage>>,
    spotify_job: Option<spotify::SpotifyJob>,
    spotify_status: Option<astrodeck_spotify::spotify::SpotifyStatus>,
    spotify_client_config: Option<astrodeck_spotify::spotify::SpotifyClientConfigResponse>,
    spotify_playlists: Option<astrodeck_spotify::spotify::SpotifyPlaylistPage>,
    spotify_playlists_visible: bool,
    spotify_artwork_loader: Option<spotify::ArtworkLoader>,
    spotify_playlist_art: std::collections::HashMap<String, std::sync::Arc<gpui::RenderImage>>,
    spotify_playlist_art_requested: std::collections::HashSet<String>,
    spotify_queue: Option<astrodeck_spotify::spotify::SpotifyQueueView>,
    spotify_lyrics: Option<astrodeck_spotify::spotify::SpotifyTrackLyrics>,
    spotify_art_url: Option<String>,
    spotify_art: Option<std::sync::Arc<gpui::RenderImage>>,
    spotify_palette: Option<Vec<u32>>,
    spotify_playlist_name: Option<gpui::Entity<text_input::TextInput>>,
    spotify_playlist_creating: bool,
    spotify_message: String,
    spotify_config_busy: bool,
    spotify_signing_in: bool,
    spotify_visible: bool,
    location_input: Option<gpui::Entity<text_input::TextInput>>,
    clock_color_input: Option<gpui::Entity<text_input::TextInput>>,
    copilot_token_input: Option<gpui::Entity<text_input::TextInput>>,
    spotify_client_input: Option<gpui::Entity<text_input::TextInput>>,
    clock_border_color_input: Option<gpui::Entity<text_input::TextInput>>,
    clock_background_input: Option<gpui::Entity<text_input::TextInput>>,
    weather_card_color_input: Option<gpui::Entity<text_input::TextInput>>,
    controls_overlay_color_input: Option<gpui::Entity<text_input::TextInput>>,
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
    audio_wave_levels: Vec<f32>,
    custom_view_name_input: Option<gpui::Entity<text_input::TextInput>>,
    custom_view_url_input: Option<gpui::Entity<text_input::TextInput>>,
    custom_view_color_input: Option<gpui::Entity<text_input::TextInput>>,
    custom_view_icon_input: Option<gpui::Entity<text_input::TextInput>>,
    editing_custom_view: Option<String>,
    #[cfg(any(windows, target_os = "macos"))]
    webview: Option<wry::WebView>,
    webview_url: Option<String>,
    webview_error: String,
    update_info: Option<updater::AppUpdateInfo>,
    update_check_result: Option<Receiver<Result<updater::AppUpdateInfo, String>>>,
    update_install_result: Option<Receiver<Result<(), String>>>,
    update_status: String,
    update_prompt: bool,
    location_lookup: Option<Receiver<Result<Vec<weather::Place>, String>>>,
    location_matches: Vec<weather::Place>,
    location_status: String,
    active_slider: Option<&'static str>,
    slider_value: Option<(&'static str, f32)>,
    slider_last_update: Option<Instant>,
}

struct WeatherJob {
    updates: Receiver<Result<weather::Weather, String>>,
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

fn weather_icon_image(name: &'static str) -> Option<std::sync::Arc<gpui::RenderImage>> {
    use std::collections::HashMap;
    use std::sync::{Arc, Mutex, OnceLock};
    static CACHE: OnceLock<Mutex<HashMap<&'static str, Arc<gpui::RenderImage>>>> = OnceLock::new();
    let cache = CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    if let Ok(cache) = cache.lock() {
        if let Some(image) = cache.get(name) {
            return Some(image.clone());
        }
    }
    let svg = weather::icon_svg(name).replace("currentColor", "#f5f5f7");
    let image = icons::load_svg(&svg)?;
    if let Ok(mut cache) = cache.lock() {
        cache.insert(name, image.clone());
    }
    Some(image)
}

fn weather_glyph(name: &'static str, size: f32) -> impl IntoElement {
    div()
        .size(px(size))
        .when_some(weather_icon_image(name), |view, image| {
            view.child(
                gpui::img(image)
                    .size(px(size))
                    .object_fit(gpui::ObjectFit::Contain),
            )
        })
}

fn home_waveform(width: f32, phase: f32, bands: Vec<f32>, color: u32) -> gpui::Div {
    let audio_bands = bands
        .iter()
        .enumerate()
        .map(|(index, band)| {
            let before = bands.get(index.saturating_sub(1)).copied().unwrap_or(*band);
            let after = bands.get(index + 1).copied().unwrap_or(*band);
            (before + *band * 2.0 + after) * 0.25
        })
        .collect::<Vec<_>>();
    div().w(px(width)).h(px(24.)).child(
        gpui::canvas(
            |_, _, _| (),
            move |bounds, (), window, _| {
                let mut points = Vec::with_capacity(57);
                for index in 0..=56 {
                    let position = index as f32 / 56.0;
                    let band_position = position * audio_bands.len().saturating_sub(1) as f32;
                    let lower = band_position.floor() as usize;
                    let upper = (lower + 1).min(audio_bands.len().saturating_sub(1));
                    let amount = band_position - lower as f32;
                    let band = audio_bands
                        .get(lower)
                        .zip(audio_bands.get(upper))
                        .map(|(a, b)| a + (b - a) * amount)
                        .unwrap_or_default()
                        .clamp(0.0, 1.0);
                    let from_center = (position - 0.5).abs() * 2.0;
                    let t = phase + index as f32 * 0.62;
                    let wave =
                        t.sin() * 6.4 + (t * 2.15 + 0.8).sin() * 3.1 + (t * 0.45).sin() * 1.4;
                    let y =
                        (12.0 + wave * (1.1 + band * (1.0 - from_center * 0.38))).clamp(1.0, 23.0);
                    points.push(point(
                        bounds.origin.x + bounds.size.width * position,
                        bounds.origin.y + px(y),
                    ));
                }
                let mut path = gpui::PathBuilder::stroke(px(2.4));
                path.move_to(points[0]);
                for index in 0..points.len() - 1 {
                    let start = points[index];
                    let end = points[index + 1];
                    let before = points[index.saturating_sub(1)];
                    let after = points[(index + 2).min(points.len() - 1)];
                    let control_a = point(
                        start.x + (end.x - before.x) / 6.0,
                        start.y + (end.y - before.y) / 6.0,
                    );
                    let control_b = point(
                        end.x - (after.x - start.x) / 6.0,
                        end.y - (after.y - start.y) / 6.0,
                    );
                    path.cubic_bezier_to(end, control_a, control_b);
                }
                if let Ok(path) = path.build() {
                    window.paint_path(path, rgb(color));
                }
            },
        )
        .size_full(),
    )
}

fn lerp_color(from: u32, to: u32, amount: f32) -> u32 {
    let channel = |shift: u32| {
        let a = ((from >> shift) & 0xffu32) as f32;
        let b = ((to >> shift) & 0xffu32) as f32;
        (a + (b - a) * amount.clamp(0.0, 1.0)).round() as u32
    };
    (channel(16) << 16) | (channel(8) << 8) | channel(0)
}

fn scene_backdrop(value: &str, phase: f32, palette: Option<&[u32]>) -> gpui::Background {
    let (start, end, glow) = if value == "off" {
        (0x101116, 0x101116, 0x101116)
    } else if let Some(colors) = palette.filter(|colors| !colors.is_empty()) {
        let color = |index: usize| colors.get(index).copied().unwrap_or(colors[0]);
        (
            lerp_color(0x101116, color(0), 0.82),
            lerp_color(0x101116, color(1), 0.78),
            color(2),
        )
    } else {
        match value {
            "aurora" => (0x07141f, 0x15545b, 0x54a88c),
            "cosmos" => (0x0b1023, 0x37204f, 0x7353bd),
            "horizon" => (0x111826, 0x783e36, 0xd28a58),
            _ => (0x101116, 0x27233c, 0x536a9a),
        }
    };
    let wave = (phase.sin() + 1.0) * 0.5;
    let start = lerp_color(start, glow, wave * 0.12);
    let end = lerp_color(end, glow, (1.0 - wave) * 0.22);
    linear_gradient(
        135. + phase.sin() * 12.0,
        linear_color_stop(rgb(start), 0.),
        linear_color_stop(rgb(end), 1.),
    )
}

fn scene_backdrop_image(
    style: &str,
    palette: Option<&[u32]>,
) -> Option<std::sync::Arc<gpui::RenderImage>> {
    use std::sync::{Arc, Mutex, OnceLock};
    type SceneImageCache = Mutex<Option<(String, Arc<gpui::RenderImage>)>>;

    if style == "off" {
        return None;
    }

    let fallback = match style {
        "aurora" => [0x54a88c, 0x287b83, 0x19364a, 0x78c6aa],
        "cosmos" => [0x7353bd, 0x38265c, 0x191b43, 0x9b7be1],
        "horizon" => [0xd28a58, 0x783e36, 0x344767, 0xf3b77a],
        _ => [0x536a9a, 0x7a4d78, 0x267778, 0xb38254],
    };
    let mut colors = [0u32; 4];
    for (index, target) in colors.iter_mut().enumerate() {
        *target = palette
            .and_then(|items| items.get(index).or_else(|| items.first()))
            .copied()
            .unwrap_or(fallback[index]);
    }
    let key = format!(
        "{style}:{:08x}:{:08x}:{:08x}:{:08x}",
        colors[0], colors[1], colors[2], colors[3]
    );
    static CACHE: OnceLock<SceneImageCache> = OnceLock::new();
    let cache = CACHE.get_or_init(|| Mutex::new(None));
    if let Ok(cache) = cache.lock() {
        if let Some((cached_key, image)) = cache.as_ref() {
            if cached_key == &key {
                return Some(image.clone());
            }
        }
    }

    const WIDTH: u32 = 960;
    const HEIGHT: u32 = 540;
    let centers = match style {
        "aurora" => [(0.12, 0.28), (0.42, 0.2), (0.68, 0.32), (0.9, 0.18)],
        "cosmos" => [(0.25, 0.4), (0.62, 0.52), (0.48, 0.3), (0.76, 0.28)],
        "horizon" => [(0.12, 0.72), (0.4, 0.58), (0.72, 0.7), (0.92, 0.62)],
        _ => [(0.21, 0.35), (0.74, 0.27), (0.44, 0.78), (0.9, 0.74)],
    };
    let mut image = image::RgbaImage::new(WIDTH, HEIGHT);
    for y in 0..HEIGHT {
        let ny = y as f32 / (HEIGHT - 1) as f32;
        for x in 0..WIDTH {
            let nx = x as f32 / (WIDTH - 1) as f32;
            if style == "mesh-gradient" {
                let rgb = mesh_gradient_pixel(nx, ny, &colors);
                let pixel = image.get_pixel_mut(x, y);
                *pixel = image::Rgba([rgb[2], rgb[1], rgb[0], 255]);
                continue;
            }
            let mut weights = [0.0f32; 4];
            let mut total = 0.0f32;
            for (index, (cx, cy)) in centers.into_iter().enumerate() {
                let dx = (nx - cx) * if style == "horizon" { 1.25 } else { 1.0 };
                let dy = ny - cy;
                let weight = (-((dx * dx + dy * dy) * 8.5)).exp();
                weights[index] = weight;
                total += weight;
            }
            let base = if style == "cosmos" { 0.20 } else { 0.30 };
            let mut rgb = [0.0f32; 3];
            for channel in 0..3 {
                let shift = [16, 8, 0][channel];
                let mut value = ((0x101116u32 >> shift) & 0xff) as f32 * base;
                for index in 0..4 {
                    value += ((colors[index] >> shift) & 0xff) as f32
                        * (weights[index] / total.max(0.01))
                        * 0.72;
                }
                rgb[channel] = value;
            }
            if style == "aurora" {
                let bands =
                    ((ny * 11.0 + (nx * 4.4).sin() * 1.4).sin() * 0.5 + 0.5) * (1.0 - ny * 0.62);
                for channel in 0..3 {
                    let shift = [16, 8, 0][channel];
                    rgb[channel] += ((colors[3] >> shift) & 0xff) as f32 * bands * 0.22;
                }
            } else if style == "horizon" {
                let sun = (1.0 - ((ny - 0.48) / 0.15).abs()).clamp(0.0, 1.0);
                let grid = if ny > 0.54 {
                    let line = ((ny - 0.54) * 36.0).fract();
                    if line < 0.055 {
                        0.14
                    } else {
                        0.0
                    }
                } else {
                    0.0
                };
                for value in &mut rgb {
                    *value = *value * (1.0 - sun * 0.38) + 0xff as f32 * sun * 0.38;
                    *value += 0x87 as f32 * grid;
                }
            }
            let mut hash = x.wrapping_mul(0x45d9f3b) ^ y.wrapping_mul(0x119de1f3);
            hash = (hash ^ (hash >> 16)).wrapping_mul(0x45d9f3b);
            let grain = ((hash ^ (hash >> 16)) & 0xff) as f32 / 255.0 - 0.5;
            let pixel = image.get_pixel_mut(x, y);
            *pixel = image::Rgba([
                (rgb[0] + grain * 8.0).clamp(0.0, 255.0) as u8,
                (rgb[1] + grain * 8.0).clamp(0.0, 255.0) as u8,
                (rgb[2] + grain * 8.0).clamp(0.0, 255.0) as u8,
                255,
            ]);
            pixel.0.swap(0, 2);
        }
    }
    let rendered = Arc::new(gpui::RenderImage::new(vec![image::Frame::new(image)]));
    if let Ok(mut cache) = cache.lock() {
        *cache = Some((key, rendered.clone()));
    }
    Some(rendered)
}

fn mesh_gradient_pixel(nx: f32, ny: f32, colors: &[u32; 4]) -> [u8; 3] {
    let fract = |value: f32| value - value.floor();
    let smoothstep = |edge0: f32, edge1: f32, value: f32| {
        let t = ((value - edge0) / (edge1 - edge0)).clamp(0.0, 1.0);
        t * t * (3.0 - 2.0 * t)
    };
    let hash = |x: f32, y: f32| {
        let mut px = fract(x * std::f32::consts::FRAC_1_PI) + 0.1;
        let mut py = fract(y / std::f32::consts::E) + 0.1;
        let dot = px * (px + 19.19) + py * (py + 19.19);
        px += dot;
        py += dot;
        fract(px * py)
    };
    let value_noise = |x: f32, y: f32| {
        let ix = x.floor();
        let iy = y.floor();
        let fx = fract(x);
        let fy = fract(y);
        let ux = fx * fx * (3.0 - 2.0 * fx);
        let uy = fy * fy * (3.0 - 2.0 * fy);
        let a = hash(ix, iy) * (1.0 - ux) + hash(ix + 1.0, iy) * ux;
        let b = hash(ix, iy + 1.0) * (1.0 - ux) + hash(ix + 1.0, iy + 1.0) * ux;
        a * (1.0 - uy) + b * uy
    };
    let t = 0.5 * 41.5;
    let grain = value_noise(nx * 1000.0, ny * 1000.0);
    let mixer_grain = 0.4 * 0.08 * (grain - 0.5);
    let mut uv = [nx, ny];
    let radius = ((nx - 0.5).powi(2) + (ny - 0.5).powi(2)).sqrt();
    let center = 1.0 - smoothstep(0.0, 1.0, radius);
    for i in [1.0f32, 2.0] {
        let y_progress = smoothstep(0.0, 1.0, uv[1]);
        uv[0] += 0.72 * center / i
            * (t + i * 0.4 * y_progress).sin()
            * (i * 2.4 * y_progress + uv[0] * 1.8).cos();
        let x_progress = smoothstep(0.0, 1.0, uv[0]);
        uv[1] += 0.72 * center / i * (t + i * 2.0 * x_progress).cos();
    }
    let angle = -3.0 * 0.22 * radius;
    let (sin, cos) = angle.sin_cos();
    let dx = uv[0] - 0.5;
    let dy = uv[1] - 0.5;
    let rotated = [dx * cos - dy * sin + 0.5, dx * sin + dy * cos + 0.5];

    let mut color = [0.0f32; 3];
    let mut total_weight = 0.0;
    for (index, packed) in colors.iter().enumerate() {
        let i = index as f32;
        let a = i * 0.37;
        let b = 0.6 + fract(i / 3.0) * 0.9;
        let c = 0.8 + fract((i + 1.0) / 4.0);
        let px = 0.5 + 0.5 * (t * b + a).sin() + mixer_grain;
        let py = 0.5 + 0.5 * (t * c + a * 1.5).cos() + mixer_grain;
        let distance = ((rotated[0] - px).powi(2) + (rotated[1] - py).powi(2))
            .sqrt()
            .powf(3.5);
        let weight = 1.0 / (distance + 1e-3);
        for (channel, shift) in [16, 8, 0].iter().enumerate() {
            color[channel] += ((*packed >> shift) & 0xff) as f32 / 255.0 * weight;
        }
        total_weight += weight;
    }
    for channel in &mut color {
        *channel /= total_weight.max(1e-4);
    }

    let rotate_noise = |x: f32, y: f32, angle: f32, ox: f32, oy: f32| {
        let (sin, cos) = angle.sin_cos();
        value_noise(x * cos - y * sin + ox, x * sin + y * cos + oy)
    };
    let grain_uv = [nx * 1000.0, ny * 1000.0];
    let overlay = rotate_noise(grain_uv[0], grain_uv[1], 1.0, 3.0, 0.0) * 0.5
        + rotate_noise(grain_uv[0], grain_uv[1], 2.0, -1.0, 0.0) * 0.5;
    let overlay = overlay.powf(1.3);
    let overlay_value = overlay * 2.0 - 1.0;
    let overlay_strength = (0.06 * overlay_value.abs()).powf(0.8) * 0.35;
    let overlay_color = if overlay_value >= 0.0 { 1.0 } else { 0.0 };
    for channel in &mut color {
        *channel = *channel * (1.0 - overlay_strength) + overlay_color * overlay_strength;
    }

    // Match the stable Tauri mesh shader's mild luminance compression.
    let luma = color[0] * 0.299 + color[1] * 0.587 + color[2] * 0.114;
    let compressed = luma * (1.0 - 0.42) + 0.33 * 0.42;
    let scale = compressed / luma.max(0.06);
    color.map(|channel| (channel * scale * 255.0).clamp(0.0, 255.0) as u8)
}

fn scene_particles(style: &str, phase: f32) -> impl IntoElement {
    let style = style.to_owned();
    let show_stars = matches!(style.as_str(), "cosmos" | "aurora");
    div()
        .absolute()
        .top(px(0.))
        .left(px(0.))
        .w_full()
        .h_full()
        .child(gpui::canvas(
            |_, _, _| (),
            move |bounds, (), window, _| {
                if !show_stars {
                    return;
                }
                for index in 0..96 {
                    let seed = index as f32 + 1.0;
                    let hash = |salt: f32| {
                        let value = (seed * salt).sin() * 43_758.547;
                        value - value.floor()
                    };
                    let (x, y) = if style == "cosmos" && index < 72 {
                        let radius = hash(12.9898).sqrt();
                        let arm = (index % 3) as f32 * std::f32::consts::TAU / 3.0;
                        let angle = radius * 11.0 + arm + phase * 0.035;
                        (
                            bounds.origin.x
                                + bounds.size.width * (0.5 + angle.cos() * radius * 0.46),
                            bounds.origin.y
                                + bounds.size.height * (0.5 + angle.sin() * radius * 0.28),
                        )
                    } else {
                        (
                            bounds.origin.x + bounds.size.width * hash(12.9898),
                            bounds.origin.y + bounds.size.height * hash(78.233),
                        )
                    };
                    let radius = if hash(39.425) > 0.9 { 2.0 } else { 1.0 };
                    let twinkle = ((phase * (0.5 + hash(8.317) * 1.5) + seed).sin() + 1.0) * 0.5;
                    let alpha = 0.16 + twinkle * if style == "aurora" { 0.36 } else { 0.54 };
                    let star = Bounds::new(point(x, y), size(px(radius), px(radius)));
                    window.paint_quad(gpui::fill(star, gpui::hsla(0., 0., 0.96, alpha)));
                }
            },
        ))
}

fn scene_texture_layer(image: std::sync::Arc<gpui::RenderImage>, phase: f32) -> impl IntoElement {
    div()
        .absolute()
        .top(px(0.))
        .left(px(0.))
        .w_full()
        .h_full()
        .overflow_hidden()
        .child(gpui::canvas(
            |_, _, _| (),
            move |bounds, (), window, _| {
                let source_size = image.size(0);
                let source_width = px(source_size.width.0 as f32);
                let source_height = px(source_size.height.0 as f32);
                let cover_scale =
                    (bounds.size.width / source_width).max(bounds.size.height / source_height);
                let zoom = 1.035 + phase.sin() * 0.006;
                let draw_width = source_width * cover_scale * zoom;
                let draw_height = source_height * cover_scale * zoom;
                let travel_x = (draw_width - bounds.size.width).max(px(0.)) * 0.5;
                let travel_y = (draw_height - bounds.size.height).max(px(0.)) * 0.5;
                let x = bounds.origin.x - travel_x * (0.5 + (phase * 0.47).sin() * 0.24);
                let y = bounds.origin.y - travel_y * (0.5 + (phase * 0.31).cos() * 0.24);
                let image_bounds = gpui::Bounds {
                    origin: gpui::point(x, y),
                    size: gpui::size(draw_width, draw_height),
                };
                let _ = window.paint_image(image_bounds, gpui::Corners::default(), image, 0, false);
            },
        ))
        .size_full()
}

fn custom_app_icon(name: &str) -> std::sync::Arc<gpui::RenderImage> {
    static ICONS: std::sync::OnceLock<
        std::collections::HashMap<&'static str, std::sync::Arc<gpui::RenderImage>>,
    > = std::sync::OnceLock::new();
    let icons = ICONS.get_or_init(|| {
        [
            (
                "globe",
                r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><circle cx="12" cy="12" r="9" fill="none" stroke="#ffffff" stroke-width="1.8"/><path d="M3.5 12h17M12 3c2.5 2.5 3.7 5.5 3.7 9s-1.2 6.5-3.7 9c-2.5-2.5-3.7-5.5-3.7-9S9.5 5.5 12 3Z" fill="none" stroke="#ffffff" stroke-width="1.6"/></svg>"##,
            ),
            (
                "browser",
                r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><rect x="3" y="4" width="18" height="16" rx="2" fill="none" stroke="#ffffff" stroke-width="1.8"/><path d="M3 8h18M6 6h.1M9 6h.1M6 11h12M6 14h8" stroke="#ffffff" stroke-width="1.7" stroke-linecap="round"/></svg>"##,
            ),
            (
                "book-open",
                r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path d="M12 6c-2.4-2-5.4-2.2-8-1.4v14c2.6-.8 5.6-.6 8 1.4 2.4-2 5.4-2.2 8-1.4v-14c-2.6-.8-5.6-.6-8 1.4Zm0 0v14" fill="none" stroke="#ffffff" stroke-width="1.8" stroke-linejoin="round"/></svg>"##,
            ),
            (
                "newspaper",
                r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><rect x="4" y="4" width="16" height="16" rx="1.5" fill="none" stroke="#ffffff" stroke-width="1.8"/><path d="M8 8h8M8 11h8M8 14h3M14 14h2M8 17h8" stroke="#ffffff" stroke-width="1.7" stroke-linecap="round"/></svg>"##,
            ),
            (
                "chat-circle",
                r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path d="M20 11.5a8 8 0 0 1-8 8 8.5 8.5 0 0 1-3.7-.8L4 20l1.3-3.5a8.5 8.5 0 0 1-.8-3.7 8 8 0 1 1 15.5-1.3Z" fill="none" stroke="#ffffff" stroke-width="1.8" stroke-linejoin="round"/><path d="M8 12h8M8 9h5" stroke="#ffffff" stroke-width="1.7" stroke-linecap="round"/></svg>"##,
            ),
            (
                "music-notes",
                r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path d="M15 17V5l6-1v12M15 8l6-1M15 17c0 1.7-1.3 3-3 3s-3-1.3-3-3 1.3-3 3-3 3 1.3 3 3Zm6-1c0 1.7-1.3 3-3 3s-3-1.3-3-3 1.3-3 3-3 3 1.3 3 3Z" fill="none" stroke="#ffffff" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"/></svg>"##,
            ),
            (
                "monitor",
                r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><rect x="3" y="4" width="18" height="13" rx="1.5" fill="none" stroke="#ffffff" stroke-width="1.8"/><path d="M8 21h8M12 17v4" stroke="#ffffff" stroke-width="1.8" stroke-linecap="round"/></svg>"##,
            ),
            (
                "house",
                r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path d="m3 11 9-7 9 7M5 10v10h14V10M9 20v-6h6v6" fill="none" stroke="#ffffff" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"/></svg>"##,
            ),
            (
                "code",
                r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path d="m8 7-5 5 5 5M16 7l5 5-5 5M14 4l-4 16" fill="none" stroke="#ffffff" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"/></svg>"##,
            ),
            (
                "gear",
                r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path d="M12 8.5a3.5 3.5 0 1 0 0 7 3.5 3.5 0 0 0 0-7Zm9 4.8v-2.6l-2.1-.6a7.2 7.2 0 0 0-.7-1.7l1.1-1.9-1.9-1.9-1.9 1.1a7.2 7.2 0 0 0-1.7-.7L13.2 3h-2.6L10 5.1a7.2 7.2 0 0 0-1.7.7L6.4 4.7 4.5 6.6l1.1 1.9a7.2 7.2 0 0 0-.7 1.7L2.8 10.8v2.6l2.1.6a7.2 7.2 0 0 0 .7 1.7l-1.1 1.9 1.9 1.9 1.9-1.1a7.2 7.2 0 0 0 1.7.7l.6 2.1h2.6l.6-2.1a7.2 7.2 0 0 0 1.7-.7l1.9 1.1 1.9-1.9-1.1-1.9a7.2 7.2 0 0 0 .7-1.7l2.1-.6Z" fill="none" stroke="#ffffff" stroke-width="1.6" stroke-linejoin="round"/></svg>"##,
            ),
        ]
        .into_iter()
        .filter_map(|(name, svg)| icons::load_svg(svg).map(|icon| (name, icon)))
        .collect()
    });
    icons
        .get(name)
        .or_else(|| icons.get("globe"))
        .expect("the bundled globe icon should render")
        .clone()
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

fn format_home_time(time: chrono::NaiveTime) -> String {
    time.format("%-H:%M").to_string()
}

type HomeClockCache = std::sync::Mutex<Option<(String, std::sync::Arc<gpui::RenderImage>)>>;

fn home_clock_image(
    label: &str,
    preferences: &AppPreferences,
    font_size: f32,
) -> Option<std::sync::Arc<gpui::RenderImage>> {
    use std::sync::OnceLock;

    static CACHE: OnceLock<HomeClockCache> = OnceLock::new();
    let color = parse_color(&preferences.clock_digit_color, 0xf3d37a);
    let outline = preferences.clock_digit_border.then(|| {
        (
            parse_color(&preferences.clock_digit_border_color, 0x111111),
            preferences.clock_digit_border_width.clamp(1, 8),
        )
    });
    let key = format!("{label}:{font_size}:{color:06x}:{outline:?}");
    let cache = CACHE.get_or_init(|| HomeClockCache::new(None));
    if let Ok(cache) = cache.lock() {
        if let Some((cached_key, image)) = cache.as_ref() {
            if cached_key == &key {
                return Some(image.clone());
            }
        }
    }

    let font_bytes = clock_font_bytes()?;
    let font = fontdue::Font::from_bytes(font_bytes, fontdue::FontSettings::default()).ok()?;
    let output_height = (font_size * 1.32).ceil() as u32;
    let source_height = (output_height as f32 / 1.32).ceil() as u32;
    let baseline = font_size * 0.79;
    let mut pen_x = 0.0_f32;
    let mut glyphs = Vec::new();
    for character in label.chars() {
        let (metrics, bitmap) = font.rasterize(character, font_size);
        let bitmap = if character == ':' {
            round_colon_dots(bitmap, metrics.width, metrics.height)
        } else {
            bitmap
        };
        let glyph_y = baseline - metrics.height as f32 - metrics.ymin as f32;
        glyphs.push((pen_x + metrics.xmin as f32, glyph_y, metrics, bitmap));
        pen_x += metrics.advance_width;
    }
    let stroke_width = outline.map(|(_, width)| f32::from(width)).unwrap_or(0.0);
    let source_width = (pen_x + stroke_width.ceil() * 2.0 + 2.0).ceil() as u32;
    let output_width = (source_width as f32 * 1.46).ceil() as u32;
    let mut source = image::RgbaImage::new(source_width, source_height);
    for (x, y, metrics, bitmap) in &glyphs {
        for gy in 0..metrics.height {
            for gx in 0..metrics.width {
                let coverage = bitmap[gy * metrics.width + gx];
                if coverage == 0 {
                    continue;
                }
                let px = (*x + gx as f32).round() as i32;
                let py = (*y + gy as f32).round() as i32;
                for oy in -(stroke_width.ceil() as i32)..=stroke_width.ceil() as i32 {
                    for ox in -(stroke_width.ceil() as i32)..=stroke_width.ceil() as i32 {
                        if (ox * ox + oy * oy) as f32 > stroke_width * stroke_width + 0.5 {
                            continue;
                        }
                        let tx = px + ox;
                        let ty = py + oy;
                        if tx < 0
                            || ty < 0
                            || tx >= source_width as i32
                            || ty >= source_height as i32
                        {
                            continue;
                        }
                        let alpha = (u16::from(coverage) * 255 / 255) as u8;
                        let pixel = source.get_pixel_mut(tx as u32, ty as u32);
                        let (paint, opacity) = if ox == 0 && oy == 0 {
                            (color, alpha)
                        } else {
                            outline
                                .map(|(border, _)| (border, alpha))
                                .unwrap_or((color, 0))
                        };
                        if opacity != 0 {
                            *pixel = image::Rgba([
                                (paint >> 16) as u8,
                                (paint >> 8) as u8,
                                paint as u8,
                                opacity,
                            ]);
                        }
                    }
                }
            }
        }
    }
    let image = image::imageops::resize(
        &source,
        output_width,
        output_height,
        image::imageops::FilterType::Lanczos3,
    );
    let image = std::sync::Arc::new(gpui::RenderImage::new(vec![image::Frame::new(image)]));
    if let Ok(mut cache) = cache.lock() {
        *cache = Some((key, image.clone()));
    }
    Some(image)
}

fn round_colon_dots(mut bitmap: Vec<u8>, width: usize, height: usize) -> Vec<u8> {
    use std::collections::VecDeque;

    let mut visited = vec![false; bitmap.len()];
    for start in 0..bitmap.len() {
        if bitmap[start] == 0 || visited[start] {
            continue;
        }
        let mut queue = VecDeque::from([start]);
        visited[start] = true;
        let (mut min_x, mut min_y) = (width, height);
        let (mut max_x, mut max_y) = (0, 0);
        while let Some(index) = queue.pop_front() {
            let x = index % width;
            let y = index / width;
            min_x = min_x.min(x);
            min_y = min_y.min(y);
            max_x = max_x.max(x);
            max_y = max_y.max(y);
            for neighbor in [
                x.checked_sub(1).map(|nx| y * width + nx),
                (x + 1 < width).then_some(y * width + x + 1),
                y.checked_sub(1).map(|ny| ny * width + x),
                (y + 1 < height).then_some((y + 1) * width + x),
            ]
            .into_iter()
            .flatten()
            {
                if bitmap[neighbor] != 0 && !visited[neighbor] {
                    visited[neighbor] = true;
                    queue.push_back(neighbor);
                }
            }
        }

        let diameter = (max_x - min_x + 1).min(max_y - min_y + 1) as f32;
        let radius = diameter * 0.47;
        let center_x = (min_x + max_x + 1) as f32 * 0.5;
        let center_y = (min_y + max_y + 1) as f32 * 0.5;
        for y in min_y..=max_y {
            for x in min_x..=max_x {
                bitmap[y * width + x] = 0;
            }
        }
        for y in min_y..=max_y {
            for x in min_x..=max_x {
                let dx = x as f32 + 0.5 - center_x;
                let dy = y as f32 + 0.5 - center_y;
                let coverage =
                    ((radius + 0.5 - (dx * dx + dy * dy).sqrt()) * 255.0).clamp(0.0, 255.0) as u8;
                bitmap[y * width + x] = coverage;
            }
        }
    }
    bitmap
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

fn media_time(milliseconds: i64) -> String {
    let seconds = milliseconds.max(0) / 1000;
    format!("{}:{:02}", seconds / 60, seconds % 60)
}

fn controls_overlay(preferences: &AppPreferences) -> gpui::Rgba {
    let use_custom = preferences
        .controls_overlay_custom
        .unwrap_or_else(|| parse_color(&preferences.controls_overlay_color, 0) != 0);
    let color = if use_custom {
        parse_color(&preferences.controls_overlay_color, 0)
    } else {
        0
    };
    let alpha = if preferences.controls_backdrop {
        ((100_u16.saturating_sub(u16::from(preferences.controls_transparency.min(100))) * 255)
            / 100) as u32
    } else {
        0
    };
    gpui::rgba((color << 8) | alpha)
}

fn media_controls(
    cx: &mut Context<Home>,
    prefix: &'static str,
    playing: bool,
    overlay: gpui::Rgba,
    compact: bool,
) -> impl IntoElement {
    let buttons = [
        ("previous", media::Command::Previous),
        ("toggle", media::Command::Toggle),
        ("next", media::Command::Next),
    ];
    div()
        .p(px(if compact { 0. } else { 4. }))
        .rounded(px(12.))
        .flex()
        .gap(px(if compact { 4. } else { 16. }))
        .when(!compact, |controls| controls.bg(overlay))
        .children(buttons.into_iter().map(|(id, command)| {
            div()
                .id(gpui::SharedString::from(format!("{prefix}-{id}")))
                .cursor_pointer()
                .w(px(if compact { 54. } else { 44. }))
                .h(px(if compact { 54. } else { 44. }))
                .flex()
                .items_center()
                .justify_center()
                .when(!compact, |button| {
                    button.p(px(10.)).rounded(px(18.)).bg(rgb(0x30343b))
                })
                .on_click(cx.listener(move |this, _, _, cx| this.send_media(command, cx)))
                .child(gpui::img(home_transport_icon(id, playing)).size(px(24.)))
        }))
        .when(compact, |controls| {
            controls.relative().left(px(762.)).top(px(34.))
        })
}

fn home_transport_icon(name: &'static str, playing: bool) -> std::sync::Arc<gpui::RenderImage> {
    use std::collections::HashMap;
    use std::sync::OnceLock;

    static ICONS: OnceLock<HashMap<&'static str, std::sync::Arc<gpui::RenderImage>>> =
        OnceLock::new();
    let key = match name {
        "previous" => "previous",
        "next" => "next",
        "toggle" if playing => "pause",
        _ => "play",
    };
    ICONS
        .get_or_init(|| {
            [
                ("previous", "M6 6h2v12H6V6zm3.5 6 8.5 6V6l-8.5 6z"),
                ("next", "M6 18l8.5-6L6 6v12zm10-12h2v12h-2V6z"),
                ("play", "M8 5v14l11-7L8 5z"),
                ("pause", "M6 5h4v14H6V5zm8 0h4v14h-4V5z"),
            ]
            .into_iter()
            .filter_map(|(name, path)| {
                let svg = format!(
                    "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"24\" height=\"24\" viewBox=\"0 0 24 24\"><path fill=\"#f5f5f7\" d=\"{path}\"/></svg>"
                );
                icons::load_svg(&svg).map(|image| (name, image))
            })
            .collect()
        })
        .get(key)
        .cloned()
        .unwrap_or_else(|| {
            icons::load_svg(
                "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"24\" height=\"24\" viewBox=\"0 0 24 24\"><path fill=\"#f5f5f7\" d=\"M8 5v14l11-7L8 5z\"/></svg>",
            )
            .expect("static transport icon SVG is valid")
        })
}

fn youtube_controls(
    cx: &mut Context<Home>,
    prefix: &'static str,
    playing: bool,
    overlay: gpui::Rgba,
    compact: bool,
) -> impl IntoElement {
    let buttons = [
        ("previous", youtube::Command::Previous),
        ("toggle", youtube::Command::Toggle),
        ("next", youtube::Command::Next),
    ];
    div()
        .p(px(if compact { 0. } else { 4. }))
        .rounded(px(12.))
        .flex()
        .gap(px(if compact { 4. } else { 16. }))
        .when(!compact, |controls| controls.bg(overlay))
        .children(buttons.into_iter().map(|(id, command)| {
            div()
                .id(gpui::SharedString::from(format!("{prefix}-{id}")))
                .cursor_pointer()
                .w(px(if compact { 54. } else { 44. }))
                .h(px(if compact { 54. } else { 44. }))
                .flex()
                .items_center()
                .justify_center()
                .when(!compact, |button| {
                    button.p(px(10.)).rounded(px(18.)).bg(rgb(0x30343b))
                })
                .on_click(cx.listener(move |this, _, _, cx| this.send_youtube(command.clone(), cx)))
                .child(gpui::img(home_transport_icon(id, playing)).size(px(24.)))
        }))
        .when(compact, |controls| {
            controls.relative().left(px(762.)).top(px(34.))
        })
}

fn setting_button(
    cx: &mut Context<Home>,
    light_theme: bool,
    id: impl Into<gpui::SharedString>,
    label: String,
    change: settings::Change,
    ready: bool,
) -> impl IntoElement {
    let id: gpui::SharedString = id.into();
    let button = div()
        .id(id)
        .px(px(14.))
        .py(px(10.))
        .rounded(px(8.))
        .bg(rgb(if light_theme {
            if ready {
                0xdce4ee
            } else {
                0xe5e9ef
            }
        } else if ready {
            0x303a4a
        } else {
            0x222936
        }))
        .text_color(rgb(if light_theme { 0x19212b } else { 0xf5f5f7 }))
        .child(label);
    if ready {
        button
            .cursor_pointer()
            .on_click(cx.listener(move |this, _, _, cx| this.save_setting(change.clone(), cx)))
    } else {
        button
    }
}

fn settings_option_row(
    light_theme: bool,
    id: &'static str,
    title: &str,
    description: &str,
    checked: bool,
    available: bool,
) -> gpui::Stateful<gpui::Div> {
    div()
        .id(id)
        .w_full()
        .flex()
        .items_center()
        .justify_between()
        .gap(px(20.))
        .px(px(20.))
        .py(px(16.))
        .child(
            div()
                .flex_1()
                .flex()
                .flex_col()
                .gap(px(4.))
                .child(
                    div()
                        .text_size(px(14.))
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .child(title.to_string()),
                )
                .child(
                    div()
                        .text_size(px(13.))
                        .text_color(rgb(if light_theme { 0x68717e } else { 0x9a9ca5 }))
                        .child(description.to_string()),
                ),
        )
        .child(
            div()
                .size(px(32.))
                .flex_none()
                .rounded(px(7.))
                .border_1()
                .border_color(rgb(if checked && available {
                    0x3b82f6
                } else if light_theme {
                    0xb9bec8
                } else {
                    0x62646c
                }))
                .when(checked && available, |toggle| toggle.bg(rgb(0x3b82f6)))
                .flex()
                .items_center()
                .justify_center()
                .text_size(px(18.))
                .font_weight(gpui::FontWeight::BOLD)
                .text_color(rgb(0xffffff))
                .child(if checked && available { "✓" } else { "" }),
        )
}

fn astrodeck_icon() -> Option<std::sync::Arc<gpui::RenderImage>> {
    static ICON: std::sync::OnceLock<Option<std::sync::Arc<gpui::RenderImage>>> =
        std::sync::OnceLock::new();
    ICON.get_or_init(|| {
        media::decode_image(
            include_bytes!("../../../src-tauri/icons/32x32.png"),
            Some(48),
        )
    })
    .clone()
}

fn slider_preview(active: Option<(&'static str, f32)>, id: &'static str) -> Option<f32> {
    active.and_then(|(active_id, value)| (active_id == id).then_some(value))
}

fn interactive_slider(
    id: &'static str,
    value: f32,
    preview: Option<f32>,
    accent: u32,
    cx: &mut Context<Home>,
    on_change: impl Fn(&mut Home, f32, &mut Context<Home>) + 'static,
) -> impl IntoElement {
    use std::{cell::RefCell, rc::Rc};
    let value = preview.unwrap_or(value);
    let track_bounds = Rc::new(RefCell::new(None::<Bounds<Pixels>>));
    let on_change = Rc::new(on_change);

    let click_bounds = track_bounds.clone();
    let click_track = id;
    let mut slider = div()
        .id(click_track)
        .relative()
        .w_full()
        .h(px(20.))
        .cursor_pointer()
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |this, event: &gpui::MouseDownEvent, _, cx| {
                let Some(bounds) = *click_bounds.borrow() else {
                    return;
                };
                let width = f32::from(bounds.size.width);
                if width <= 0.0 {
                    return;
                }
                let value = ((f32::from(event.position.x) - f32::from(bounds.origin.x)) / width)
                    .clamp(0.0, 1.0);
                this.active_slider = Some(click_track);
                this.slider_value = Some((click_track, value));
                this.slider_last_update = Some(Instant::now());
                cx.notify();
            }),
        )
        .child(
            gpui::canvas(
                {
                    let bounds = track_bounds.clone();
                    move |rect, _, _| {
                        *bounds.borrow_mut() = Some(rect);
                    }
                },
                move |bounds, (), window, _| {
                    let filled = Bounds::new(
                        bounds.origin,
                        size(
                            bounds.size.width * value.clamp(0.0, 1.0),
                            bounds.size.height,
                        ),
                    );
                    window.paint_quad(gpui::fill(bounds, rgb(0x343842)));
                    window.paint_quad(gpui::fill(filled, rgb(accent)));
                },
            )
            .absolute()
            .left(px(0.))
            .top(px(8.))
            .w_full()
            .h(px(4.)),
        );

    let move_bounds = track_bounds.clone();
    slider = slider.on_mouse_move(
        cx.listener(move |this, event: &gpui::MouseMoveEvent, _, cx| {
            if this.active_slider != Some(id)
                || this
                    .slider_last_update
                    .is_some_and(|last| last.elapsed().as_millis() < 24)
            {
                return;
            }
            let Some(bounds) = *move_bounds.borrow() else {
                return;
            };
            let width = f32::from(bounds.size.width);
            if width <= 0.0 {
                return;
            }
            let value = ((f32::from(event.position.x) - f32::from(bounds.origin.x)) / width)
                .clamp(0.0, 1.0);
            this.slider_value = Some((id, value));
            this.slider_last_update = Some(Instant::now());
            cx.notify();
        }),
    );

    let up_bounds = track_bounds.clone();
    let up_change = on_change.clone();
    slider = slider.on_mouse_up(
        MouseButton::Left,
        cx.listener(move |this, event: &gpui::MouseUpEvent, _, cx| {
            if this.active_slider == Some(id) {
                let ratio = up_bounds
                    .borrow()
                    .as_ref()
                    .map(|bounds| {
                        let width = f32::from(bounds.size.width);
                        if width > 0.0 {
                            ((f32::from(event.position.x) - f32::from(bounds.origin.x)) / width)
                                .clamp(0.0, 1.0)
                        } else {
                            value
                        }
                    })
                    .unwrap_or(value);
                this.active_slider = None;
                this.slider_value = None;
                this.slider_last_update = None;
                up_change(this, ratio, cx);
            }
        }),
    );
    let out_bounds = track_bounds.clone();
    let out_change = on_change.clone();
    slider = slider.on_mouse_up_out(
        MouseButton::Left,
        cx.listener(move |this, event: &gpui::MouseUpEvent, _, cx| {
            if this.active_slider == Some(id) {
                let ratio = out_bounds
                    .borrow()
                    .as_ref()
                    .map(|bounds| {
                        let width = f32::from(bounds.size.width);
                        if width > 0.0 {
                            ((f32::from(event.position.x) - f32::from(bounds.origin.x)) / width)
                                .clamp(0.0, 1.0)
                        } else {
                            value
                        }
                    })
                    .unwrap_or(value);
                this.active_slider = None;
                this.slider_value = None;
                this.slider_last_update = None;
                out_change(this, ratio, cx);
            }
        }),
    );
    slider
}

fn nav_button(
    id: impl Into<gpui::SharedString>,
    icon: &str,
    label: String,
    selected: bool,
    accent: u32,
) -> impl IntoElement {
    let id: gpui::SharedString = id.into();
    let label_for_tooltip = label.clone();
    let button = div()
        .id(id)
        .flex()
        .items_center()
        .justify_center()
        .w(px(88.))
        .h(px(88.))
        .flex_none()
        .rounded(px(18.))
        .child(gpui::img(nav_app_icon(icon, accent, selected)).size(px(48.)));
    button.tooltip(move |_, cx| cx.new(|_| NavTooltip(label_for_tooltip.clone())).into())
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

fn nav_app_icon(name: &str, accent: u32, selected: bool) -> std::sync::Arc<gpui::RenderImage> {
    use std::collections::HashMap;
    use std::sync::{Arc, Mutex, OnceLock};

    type NavIconCache = Mutex<HashMap<(String, u32), Arc<gpui::RenderImage>>>;
    static CACHE: OnceLock<NavIconCache> = OnceLock::new();
    let color = if selected { accent } else { 0xe3e5e9 };
    let cache = CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    if let Ok(cache) = cache.lock() {
        if let Some(image) = cache.get(&(name.to_owned(), color)) {
            return image.clone();
        }
    }
    let path = match name {
        "clock" => "M4.2 10.6 12 4.2l7.8 6.4V20a1.2 1.2 0 0 1-1.2 1.2h-4.4v-5.6H9.8v5.6H5.4A1.2 1.2 0 0 1 4.2 20v-9.4Z",
        "spotify" => "M12 2a10 10 0 1 0 0 20 10 10 0 0 0 0-20Zm4.6 14.4a.7.7 0 0 1-1 .2c-2.5-1.5-5.6-1.8-9.1-1a.7.7 0 0 1-.3-1.4c3.8-.9 7.2-.5 10.2 1.2.4.2.5.7.2 1Zm1.2-2.8a.8.8 0 0 1-1.1.3c-2.8-1.7-7-2.2-10.4-1.2a.8.8 0 0 1-.5-1.5c3.8-1.2 8.5-.6 11.7 1.4.4.2.5.7.3 1Zm.1-2.9a1 1 0 0 1-1.3.3c-3.2-1.9-8.5-2.1-11.6-1.1a1 1 0 0 1-.6-1.8c3.5-1.1 9.4-.9 13.2 1.3.5.3.6.9.3 1.3Z",
        "youtubeMusic" => "M23 12s0-3.2-.4-4.6a2.4 2.4 0 0 0-1.8-1.8C19.2 5.2 12 5.2 12 5.2s-7.2 0-8.8.4a2.4 2.4 0 0 0-1.8 1.8C1 8.8 1 12 1 12s0 3.2.4 4.6a2.4 2.4 0 0 0 1.8 1.8c1.6.4 8.8.4 8.8.4s7.2 0 8.8-.4a2.4 2.4 0 0 0 1.8-1.8c.4-1.4.4-4.6.4-4.6ZM10 15.5v-7l6.5 3.5z",
        "media" => "M12 2a10 10 0 1 0 0 20 10 10 0 0 0 0-20Zm-2 14V8l7 4z",
        "teams" => "M14.2 7.2a2.4 2.4 0 1 0 0-4.8 2.4 2.4 0 0 0 0 4.8ZM8.6 8.4a2.7 2.7 0 1 0 0-5.4 2.7 2.7 0 0 0 0 5.4ZM16.7 8.6h-2.2a3.7 3.7 0 0 0-1.7.4 4.6 4.6 0 0 1 1.3 3.2v4.6h3.4A2.5 2.5 0 0 0 20 14.3v-3.2a2.5 2.5 0 0 0-2.5-2.5h-.8ZM8.6 9.2C6 9.2 3.2 10.4 3.2 12.8v3.4A2.6 2.6 0 0 0 5.8 19h6.3v-6.8c0-1.7-1.4-3-3.5-3Z",
        "vscode" => "M17.4 2.3 8.7 8.1 5.2 5.4 2.6 6.7v10.6l2.6 1.3 3.5-2.7 8.7 5.8c.7.4 1.6 0 1.6-.9V3.2c0-.9-.9-1.3-1.6-.9ZM8.7 12 5.2 9.3v5.4Zm7.2 4.7-4.6-3.1v-3.2l4.6-3.1z",
        "performance" => "M12 2.5a1.1 1.1 0 0 1 1.1.8l1.3 4.3a3.4 3.4 0 0 0 2.3 2.3l4.3 1.3a1.1 1.1 0 0 1 0 2.2l-4.3 1.3a3.4 3.4 0 0 0-2.3 2.3l-1.3 4.3a1.1 1.1 0 0 1-2.2 0l-1.3-4.3a3.4 3.4 0 0 0-2.3-2.3L3 13.4a1.1 1.1 0 0 1 0-2.2l4.3-1.3a3.4 3.4 0 0 0 2.3-2.3L11 3.3a1.1 1.1 0 0 1 1-.8Z",
        "aiStatus" => "M12 3.2a8.8 8.8 0 0 0-8.6 7.1 1.15 1.15 0 0 0 2.3.4 6.5 6.5 0 0 1 12.6 0 1.15 1.15 0 1 0 2.3-.4A8.8 8.8 0 0 0 12 3.2Zm1 4.5a1.15 1.15 0 0 0-1.5 1.8l2.5 3.5a1.7 1.7 0 1 0 2.6-2.3Z",
        "weather" => "M7.2 16.8h8.4a3.3 3.3 0 0 0 .5-6.55 4.7 4.7 0 0 0-9.1-1.1 3.5 3.5 0 0 0 .2 7.65ZM16.4 6.2a1 1 0 0 1-.3-1.37 4.2 4.2 0 0 1 1.7-1.5 1 1 0 0 1 .8 1.82 2.2 2.2 0 0 0-.9.8 1 1 0 0 1-1.3.25ZM18.9 8.4a1 1 0 0 1 1.2-1.6 4.4 4.4 0 0 1 1.6 1.6 1 1 0 1 1-1.7 1 2.4 2.4 0 0 0-1.1-.9Z",
        "appearance" => "M12 3a9 9 0 0 0 0 18c.83 0 1.5-.67 1.5-1.5 0-.39-.15-.74-.39-1.01-.23-.26-.36-.6-.36-.99A1.5 1.5 0 0 1 14.25 16h1.5A5.25 5.25 0 0 0 21 10.75 9 9 0 0 0 12 3zm-5.25 8.25a1.5 1.5 0 1 1 0-3 1.5 1.5 0 0 1 0 3zm3-4.5a1.5 1.5 0 1 1 0-3 1.5 1.5 0 0 1 0 3zm4.5 0a1.5 1.5 0 1 1 0-3 1.5 1.5 0 0 1 0 3zm3 4.5a1.5 1.5 0 1 1 0-3 1.5 1.5 0 0 1 0 3z",
        "apps" => "M4 5.5A2.5 2.5 0 0 1 6.5 3h11A2.5 2.5 0 0 1 20 5.5v13a2.5 2.5 0 0 1-2.5 2.5h-11A2.5 2.5 0 0 1 4 18.5v-13ZM8 8.2h8V6.8H8v1.4Zm0 4.5h8v-1.4H8v1.4Zm0 4.5h5.2v-1.4H8v1.4Z",
        "updates" => "M12 4a1 1 0 0 1 1 1v5.59l1.3-1.3a1 1 0 1 1 1.4 1.42l-3 3a1 1 0 0 1-1.4 0l-3-3a1 1 0 1 1 1.4-1.42l1.3 1.3V5a1 1 0 0 1 1-1zm-7 9a1 1 0 0 0-1 1 8 8 0 0 0 16 0 1 1 0 1 0-2 0 6 6 0 0 1-12 0 1 1 0 0 0-1-1Z",
        "gear" => "M19.4 13.1a7.7 7.7 0 0 0 .06-1.1 7.7 7.7 0 0 0-.06-1.1l2.02-1.58a.5.5 0 0 0 .12-.64l-1.91-3.3a.5.5 0 0 0-.6-.22l-2.38.96a7.4 7.4 0 0 0-1.9-1.1l-.36-2.53A.5.5 0 0 0 13.9 2h-3.8a.5.5 0 0 0-.49.42l-.36 2.53a7.4 7.4 0 0 0-1.9 1.1l-2.38-.96a.5.5 0 0 0-.6.22l-1.91 3.3a.5.5 0 0 0 .12.64L4.6 10.9c-.04.36-.06.73-.06 1.1s.02.74.06 1.1l-2.02 1.58a.5.5 0 0 0-.12.64l1.91 3.3a.5.5 0 0 0 .6.22l2.38-.96c.58.46 1.22.84 1.9 1.1l.36 2.53a.5.5 0 0 0 .49.42h3.8a.5.5 0 0 0 .49-.42l.36-2.53a7.4 7.4 0 0 0 1.9-1.1l2.38.96a.5.5 0 0 0 .6-.22l1.91-3.3a.5.5 0 0 0-.12-.64L19.4 13.1ZM12 15.5A3.5 3.5 0 1 1 12 8.5a3.5 3.5 0 0 1 0 7Z",
        "game-controller" => "M2.3 7.4c.7-2.3 2.8-3.9 5.2-3.9h9c2.4 0 4.5 1.6 5.2 3.9l1.5 5.5a3.2 3.2 0 0 1-5.4 3l-2.1-2.3h-7l-2.1 2.3a3.2 3.2 0 0 1-5.4-3l1.1-5.5ZM7.8 7v1.8H6v2h1.8v1.8h2v-1.8h1.8v-2H9.8V7h-2Zm8.7 2.2a1.2 1.2 0 1 0 0 2.4 1.2 1.2 0 0 0 0-2.4Zm2.7 2.4a1.2 1.2 0 1 0 0 2.4 1.2 1.2 0 0 0 0-2.4Z",
        _ => return custom_app_icon(name),
    };
    let svg = format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 24 24\"><path fill=\"#{color:06x}\" d=\"{path}\"/></svg>"
    );
    let image = icons::load_svg(&svg).unwrap_or_else(|| custom_app_icon("globe"));
    if let Ok(mut cache) = cache.lock() {
        cache.insert((name.to_owned(), color), image.clone());
    }
    image
}

fn home_media_icon(source: &str) -> std::sync::Arc<gpui::RenderImage> {
    let source = source.to_ascii_lowercase();
    if source.contains("spotify") {
        nav_app_icon("spotify", 0x1db954, true)
    } else if source.contains("youtube") {
        nav_app_icon("youtubeMusic", 0xff0033, true)
    } else {
        nav_app_icon("media", 0xf5f5f7, true)
    }
}

fn home_track_label(title: &str, artist: &str) -> String {
    let title = title.trim();
    let artist = artist.trim();
    if artist.is_empty() {
        title.to_owned()
    } else {
        format!("{title} - {artist}")
    }
}

fn ai_usage_panel(
    title: &'static str,
    report: Option<ai_status::UsageReport>,
    loading: bool,
) -> impl IntoElement {
    let mut panel = div()
        .flex_1()
        .min_w(px(280.))
        .p(px(18.))
        .rounded(px(14.))
        .bg(rgb(0x1b1d27))
        .flex()
        .flex_col()
        .gap(px(14.))
        .child(div().text_size(px(21.)).child(title));
    if let Some(report) = report {
        if report.windows.is_empty() && report.error.is_none() {
            panel = panel.child("No usage limits reported.");
        }
        if let Some(plan) = report.plan {
            panel = panel.child(
                div()
                    .text_size(px(13.))
                    .text_color(rgb(0xb9bfca))
                    .child(plan.replace('_', " ")),
            );
        }
        for window in report.windows {
            let percent = window.percent_used.clamp(0., 100.);
            let bar_color = if percent >= 90. {
                0xe16d70
            } else if percent >= 70. {
                0xd9aa5b
            } else {
                0x69b8a2
            };
            let mut row = div()
                .flex()
                .flex_col()
                .gap(px(6.))
                .child(
                    div()
                        .flex()
                        .justify_between()
                        .child(window.label)
                        .child(format!("{percent:.0}% used")),
                )
                .child(
                    div()
                        .w_full()
                        .h(px(8.))
                        .rounded(px(5.))
                        .bg(rgb(0x30333c))
                        .child(
                            div()
                                .h_full()
                                .w(px(260. * percent as f32 / 100.))
                                .rounded(px(5.))
                                .bg(rgb(bar_color)),
                        ),
                );
            if let Some(detail) = window.detail {
                row = row.child(
                    div()
                        .text_size(px(12.))
                        .text_color(rgb(0xb9bfca))
                        .child(detail),
                );
            }
            if let Some(reset) = window.resets_at {
                row = row.child(
                    div()
                        .text_size(px(12.))
                        .text_color(rgb(0xb9bfca))
                        .child(format!("Resets {reset}")),
                );
            }
            panel = panel.child(row);
        }
        if let Some(error) = report.error {
            panel = panel.child(div().text_color(rgb(0xe2a3a3)).child(error));
        }
    } else {
        panel = panel.child(if loading {
            "Loading usage…"
        } else {
            "Usage has not been loaded."
        });
    }
    panel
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

fn default_lyrics_provider_order() -> Vec<String> {
    settings::DEFAULT_LYRICS_PROVIDER_ORDER
        .iter()
        .map(|provider| (*provider).to_string())
        .collect()
}

impl Home {
    fn record_activity(&mut self, message: impl Into<String>) {
        let timestamp = Local::now().format("%H:%M:%S");
        let message = message.into();
        let level = if message.to_ascii_lowercase().contains("fail") {
            "ERROR"
        } else {
            "INFO"
        };
        self.activity_log
            .push(format!("[{timestamp}] [GPUI] {level} {message}"));
        log_bus::broadcast(&timestamp.to_string(), level, &message);
        if self.activity_log.len() > 300 {
            self.activity_log.drain(..self.activity_log.len() - 300);
        }
    }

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
        self.record_activity("Opened YouTube Music");
        self.page = Page::YouTube;
        self.pause_teams();
        self.pause_sampling();
        self.plugin_image_updates = None;
        self.ensure_youtube();
        cx.notify();
    }

    fn ensure_youtube(&mut self) {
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
        self.record_activity("YouTube Music action requested");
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
        self.record_activity("Opened Spotify");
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
        self.record_activity("Spotify action requested");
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

    fn create_spotify_playlist(&mut self, cx: &mut Context<Self>) {
        if self.spotify_playlist_creating {
            return;
        }
        let name = self
            .spotify_playlist_name
            .as_ref()
            .map(|input| input.read(cx).text())
            .unwrap_or_default();
        if name.trim().is_empty() || name.len() > 100 {
            self.spotify_message = "Enter a playlist name of 1 to 100 characters.".into();
            cx.notify();
            return;
        }
        self.spotify_playlist_creating = true;
        self.send_spotify(spotify::Command::CreatePlaylist(name), cx);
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
        if self.autostart_result.is_some() || self.settings_result.is_some() {
            return;
        }
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let result = autostart::set_enabled(enabled).and_then(|_| autostart::is_enabled());
            let _ = tx.send(result);
        });
        self.autostart_result = Some(rx);
        self.settings_status = "Saving…".into();
        cx.notify();
    }
    fn show_settings(&mut self, cx: &mut Context<Self>) {
        self.record_activity("Opened Settings");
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
        self.record_activity("Opened AI status");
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

    fn add_custom_view(&mut self, cx: &mut Context<Self>) {
        let name = self
            .custom_view_name_input
            .as_ref()
            .map(|input| input.read(cx).text())
            .unwrap_or_default()
            .trim()
            .to_string();
        let url = self
            .custom_view_url_input
            .as_ref()
            .map(|input| input.read(cx).text())
            .unwrap_or_default();
        let color = self
            .custom_view_color_input
            .as_ref()
            .map(|input| input.read(cx).text())
            .unwrap_or_else(|| "#38bdf8".into());
        let icon = self
            .custom_view_icon_input
            .as_ref()
            .map(|input| input.read(cx).text())
            .unwrap_or_else(|| "globe".into());
        if name.is_empty() || name.chars().count() > 40 {
            self.settings_status = "Custom app names must be 1 to 40 characters.".into();
            cx.notify();
            return;
        }
        if self.preferences.custom_views.len() >= 32 {
            self.settings_status = "You can add up to 32 custom apps.".into();
            cx.notify();
            return;
        }
        let mut views = self.preferences.custom_views.clone();
        if let Some(editing_id) = self.editing_custom_view.as_deref() {
            if let Some(view) = views.iter_mut().find(|view| view.id == editing_id) {
                view.name = name;
                view.url = url;
                view.color = color;
                view.icon = icon;
            } else {
                self.settings_status = "That custom app no longer exists.".into();
                cx.notify();
                return;
            }
        } else {
            views.push(astrodeck_core::preferences::CustomViewPref {
                id: format!("view-{}", chrono::Utc::now().timestamp_millis()),
                name,
                url,
                icon,
                color,
            });
        }
        self.save_setting(settings::Change::CustomViews(views), cx);
    }

    fn edit_custom_view(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some(view) = self.preferences.custom_views.get(index) else {
            return;
        };
        self.editing_custom_view = Some(view.id.clone());
        if let Some(input) = &self.custom_view_name_input {
            input.update(cx, |input, cx| input.set_text(&view.name, cx));
        }
        if let Some(input) = &self.custom_view_url_input {
            input.update(cx, |input, cx| input.set_text(&view.url, cx));
        }
        if let Some(input) = &self.custom_view_color_input {
            input.update(cx, |input, cx| input.set_text(&view.color, cx));
        }
        if let Some(input) = &self.custom_view_icon_input {
            input.update(cx, |input, cx| input.set_text(&view.icon, cx));
        }
        cx.notify();
    }

    fn remove_custom_view(&mut self, index: usize, cx: &mut Context<Self>) {
        let mut views = self.preferences.custom_views.clone();
        if index < views.len() {
            let removed = views.remove(index);
            if self.editing_custom_view.as_deref() == Some(removed.id.as_str()) {
                self.editing_custom_view = None;
            }
            self.save_setting(settings::Change::CustomViews(views), cx);
        }
    }

    fn check_for_updates(&mut self, cx: &mut Context<Self>) {
        if self.update_check_result.is_some() || self.update_install_result.is_some() {
            return;
        }
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let _ = tx.send(updater::check_for_app_update());
        });
        self.update_check_result = Some(rx);
        self.update_status = "Checking GitHub releases…".into();
        cx.notify();
    }

    fn install_update(&mut self, cx: &mut Context<Self>) {
        if self.update_install_result.is_some() {
            return;
        }
        let Some(download_url) = self
            .update_info
            .as_ref()
            .and_then(|info| info.download_url.clone())
        else {
            self.update_status = "No installer is available for this release.".into();
            cx.notify();
            return;
        };
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let _ = tx.send(updater::download_and_install_update(download_url));
        });
        self.update_install_result = Some(rx);
        self.update_status = "Downloading update…".into();
        cx.notify();
    }

    fn refresh_ai_sessions(&mut self, cx: &mut Context<Self>) {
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
        if self.ai_usage_busy {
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
        if let Some(stop) = &self.speed_stop {
            stop.store(true, std::sync::atomic::Ordering::Relaxed);
        }
        self.speed_stop = None;
        self.speed_updates = None;
        self.speed_progress = None;
        cx.notify();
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
        self.settings_status = "Enabling Teams integration…".into();
        cx.notify();
    }

    fn save_setting(&mut self, change: settings::Change, cx: &mut Context<Self>) {
        if self.settings_result.is_some() || self.autostart_result.is_some() {
            return;
        }
        let (tx, rx) = mpsc::channel();
        self.record_activity("Saving application preference");
        std::thread::spawn(move || {
            let result = settings::path()
                .ok_or_else(|| "Could not locate preferences".to_string())
                .and_then(|path| settings::apply(&path, change));
            let _ = tx.send(result);
        });
        self.settings_result = Some(rx);
        self.settings_status = "Saving…".into();
        cx.notify();
    }
    fn search_location(&mut self, cx: &mut Context<Self>) {
        if self.location_lookup.is_some() || self.settings_result.is_some() {
            return;
        }
        let query = self
            .location_input
            .as_ref()
            .map(|input| input.read(cx).text())
            .unwrap_or_default()
            .trim()
            .to_string();
        if query.is_empty() {
            self.location_matches.clear();
            self.location_status = "Using device location".into();
            self.save_setting(settings::Change::ClockLocation(String::new()), cx);
            return;
        }
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let _ = tx.send(weather::search_places(&query));
        });
        self.location_lookup = Some(rx);
        self.location_matches.clear();
        self.location_status = "Looking up places…".into();
        cx.notify();
    }
    fn choose_location(&mut self, place: weather::Place, cx: &mut Context<Self>) {
        let value = place.display_name();
        self.record_activity(format!("Selected weather location: {value}"));
        self.location_matches.clear();
        self.location_status.clear();
        self.save_setting(settings::Change::ClockLocation(value.clone()), cx);
        if let Some(input) = &self.location_input {
            input.update(cx, |input, cx| input.set_text(&value, cx));
        }
    }
    fn resume_teams(&mut self) {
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
        self.record_activity("Opened Microsoft Teams");
        self.page = Page::Teams;
        self.plugin_image_updates = None;
        self.pause_sampling();
        self.resume_teams();
        cx.notify();
    }

    fn run_teams_action(&mut self, action: &str, cx: &mut Context<Self>) {
        self.record_activity(format!("Teams action: {action}"));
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
        self.record_activity(format!("System media action: {action}"));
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
        if self.weather_job.is_some() {
            return;
        }
        let (updates_tx, updates) = mpsc::channel();
        let (stop, stop_rx) = mpsc::channel();
        let location = self.preferences.clock_location.clone();
        let unit = self.preferences.temperature_unit.clone();
        std::thread::spawn(move || loop {
            let result = weather::fetch(&location, &unit);
            if updates_tx.send(result).is_err() {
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
        self.record_activity("Opened performance stats");
        self.page = Page::Performance;
        self.pause_teams();
        self.plugin_image_updates = None;
        self.resume_sampling();
        cx.notify();
    }

    fn resume_sampling(&mut self) {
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
        self.record_activity("Opened Home");
        self.page = Page::Home;
        self.pause_teams();
        self.plugin_image_updates = None;
        self.pause_sampling();
        cx.notify();
    }

    fn show_weather(&mut self, cx: &mut Context<Self>) {
        self.record_activity("Opened Weather");
        self.page = Page::Weather;
        self.pause_teams();
        self.plugin_image_updates = None;
        self.pause_sampling();
        cx.notify();
    }

    fn show_media(&mut self, cx: &mut Context<Self>) {
        self.record_activity("Opened system media");
        self.page = Page::Media;
        self.pause_teams();
        self.plugin_image_updates = None;
        self.pause_sampling();
        cx.notify();
    }

    fn show_editor(&mut self, cx: &mut Context<Self>) {
        self.record_activity("Opened VS Code shortcuts");
        self.page = Page::Editor;
        self.pause_teams();
        self.action_status.clear();
        self.plugin_image_updates = None;
        self.pause_sampling();
        cx.notify();
    }

    fn run_editor_action(&mut self, action: String, cx: &mut Context<Self>) {
        self.record_activity(format!("VS Code shortcut: {action}"));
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
            self.record_activity(format!("Opened plugin: {}", plugin.name));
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
        self.record_activity("Plugin action requested");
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
        self.apply_pending_fullscreen(window);
        let media_controls_overlay = controls_overlay(&self.preferences);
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
                        position: wry::dpi::LogicalPosition::new(112.0, 0.0).into(),
                        size: wry::dpi::LogicalSize::new(
                            (f32::from(bounds.size.width) - 112.0).max(1.0),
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
                        position: wry::dpi::LogicalPosition::new(112.0, 0.0).into(),
                        size: wry::dpi::LogicalSize::new(
                            (f32::from(bounds.size.width) - 112.0).max(1.0),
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
                        position: wry::dpi::LogicalPosition::new(112.0, 0.0).into(),
                        size: wry::dpi::LogicalSize::new(
                            (f32::from(bounds.size.width) - 112.0).max(1.0),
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
                        position: wry::dpi::LogicalPosition::new(112.0, 0.0).into(),
                        size: wry::dpi::LogicalSize::new(
                            (f32::from(bounds.size.width) - 112.0).max(1.0),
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
        let spotify_visible = self.page == Page::Spotify;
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
                    self.update_prompt = info.available && self.preferences.show_update_popups;
                    self.update_status = if info.available {
                        "A new version is available.".into()
                    } else if info.latest_version.is_some() {
                        "A Tauri release is available, but there is no GPUI installer yet.".into()
                    } else {
                        "AstroDeck is up to date.".into()
                    };
                    self.update_info = Some(info);
                }
                Err(error) => self.update_status = format!("Could not check for updates: {error}"),
            }
        }
        if let Some(result) = self
            .update_install_result
            .as_ref()
            .and_then(|rx| rx.try_recv().ok())
        {
            self.update_install_result = None;
            match result {
                Ok(()) => {
                    self.update_status = "Installer launched. Closing AstroDeck…".into();
                    cx.quit();
                }
                Err(error) => self.update_status = format!("Could not install update: {error}"),
            }
        }
        if let Some(job) = &self.teams_job {
            while let Ok(status) = job.updates.try_recv() {
                self.teams_status = status;
            }
        }
        let mut youtube_art_request = None;
        let mut youtube_lyrics_request = None;
        if let Some(job) = &self.youtube_job {
            while let Ok(update) = job.updates.try_recv() {
                match update {
                    youtube::Update::Status(status) => {
                        if self
                            .youtube_status
                            .as_ref()
                            .and_then(|old| old.current_item_id.as_ref())
                            != status.current_item_id.as_ref()
                        {
                            self.youtube_lyrics = None;
                            self.youtube_lyrics_busy = false;
                            if self.youtube_lyrics_open {
                                if let Some(track_id) = status.current_item_id.clone() {
                                    self.youtube_lyrics_busy = true;
                                    youtube_lyrics_request = Some((
                                        track_id,
                                        status.current_track_name.clone().unwrap_or_default(),
                                        status.current_artist_name.clone().unwrap_or_default(),
                                        status.current_album_name.clone(),
                                        status.duration_ms,
                                    ));
                                }
                            }
                        }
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
                            if self.youtube_playlist_id.as_ref().is_some_and(|id| {
                                !library.playlists.iter().any(|playlist| &playlist.id == id)
                            }) {
                                self.youtube_playlist_id = None;
                            }
                            self.youtube_library = Some(library);
                        }
                        Err(error) => {
                            self.youtube_message = error;
                        }
                    },
                    youtube::Update::Action(result) => {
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
                        self.youtube_lyrics_busy = false;
                        match result {
                            Ok(document) => self.youtube_lyrics = Some(document),
                            Err(error) => self.youtube_message = error,
                        }
                    }
                }
            }
        }
        if let Some(url) = youtube_art_request {
            self.send_youtube(youtube::Command::Artwork(url), cx);
        }
        if let Some((track_id, title, artist, album, duration_ms)) = youtube_lyrics_request {
            self.send_youtube(
                youtube::Command::FetchLyrics {
                    track_id,
                    title,
                    artist,
                    album,
                    duration_ms,
                    provider_order: self.youtube_lyrics_provider_order.clone(),
                },
                cx,
            );
        }
        if let Some(job) = &self.spotify_job {
            while let Ok(update) = job.updates.try_recv() {
                match update {
                    spotify::Update::Status(Ok(status)) => {
                        if self
                            .spotify_status
                            .as_ref()
                            .and_then(|current| current.current_item_id.as_deref())
                            != status.current_item_id.as_deref()
                        {
                            self.spotify_lyrics = None;
                            self.spotify_art_url = None;
                            self.spotify_art = None;
                            self.spotify_palette = None;
                        }
                        if !status.is_authenticated {
                            self.spotify_playlists = None;
                            self.spotify_playlists_visible = false;
                            self.spotify_queue = None;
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
                                    job.send(spotify::Command::Artwork(url.clone(), 512))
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
                    spotify::Update::Playlists(Ok(playlists)) => {
                        if let Some(loader) = &self.spotify_artwork_loader {
                            for url in playlists
                                .items
                                .iter()
                                .filter_map(|playlist| playlist.image_url.as_ref())
                                .filter(|url| {
                                    self.spotify_playlist_art_requested.insert((*url).clone())
                                })
                            {
                                if let Err(error) = loader.request(url.clone(), 192) {
                                    self.spotify_message = error;
                                    break;
                                }
                            }
                        }
                        self.spotify_playlists = Some(playlists);
                        self.spotify_message.clear();
                        if self.spotify_playlist_creating {
                            self.spotify_playlist_creating = false;
                            if let Some(input) = &self.spotify_playlist_name {
                                input.update(cx, |input, cx| input.clear(cx));
                            }
                        }
                    }
                    spotify::Update::Playlists(Err(error)) => self.spotify_message = error,
                    spotify::Update::Queue(Ok(queue)) => {
                        self.spotify_queue = Some(queue);
                        if self.spotify_message == "Working…" {
                            self.spotify_message.clear();
                        }
                    }
                    spotify::Update::Queue(Err(error)) => self.spotify_message = error,
                    spotify::Update::Lyrics(Ok(lyrics)) => self.spotify_lyrics = Some(lyrics),
                    spotify::Update::Lyrics(Err(error)) => self.spotify_message = error,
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
                        self.spotify_config_busy = false;
                        self.spotify_message.clear();
                        if self.spotify_playlist_creating {
                            self.spotify_playlist_creating = false;
                            if let Some(input) = &self.spotify_playlist_name {
                                input.update(cx, |input, cx| input.clear(cx));
                            }
                        }
                    }
                    spotify::Update::Action(Err(error)) => {
                        self.spotify_config_busy = false;
                        self.spotify_playlist_creating = false;
                        self.spotify_message = error;
                    }
                    spotify::Update::SigningIn(value) => self.spotify_signing_in = value,
                    spotify::Update::ClientConfig(config) => {
                        if let Some(input) = &self.spotify_client_input {
                            input.update(cx, |input, cx| {
                                input.set_text(&config.client_id, cx);
                            });
                        }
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
                Ok(status) => {
                    self.teams_setup_status = status;
                    self.settings_status =
                        "Teams integration enabled. Restart Teams if it is already running.".into();
                }
                Err(error) => self.settings_status = format!("Could not enable Teams: {error}"),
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
                    self.location_status = "No matching place. Try a city name.".into();
                    self.location_matches.clear();
                }
                Ok(places) => {
                    self.location_matches = places;
                    self.location_status = "Choose a place to save it.".into();
                }
                Err(error) => {
                    self.location_status = error;
                    self.location_matches.clear();
                }
            }
        }
        if let Some(result) = self
            .settings_result
            .as_ref()
            .and_then(|rx| rx.try_recv().ok())
        {
            match result {
                Ok(preferences) => {
                    self.record_activity("Application preferences saved");
                    let copilot_token_changed =
                        preferences.copilot_token != self.preferences.copilot_token;
                    let weather_changed = preferences.temperature_unit
                        != self.preferences.temperature_unit
                        || preferences.clock_location != self.preferences.clock_location;
                    let taskbar_changed =
                        preferences.hide_taskbar_icon != self.preferences.hide_taskbar_icon;
                    let pins_changed =
                        preferences.pinned_playlists != self.preferences.pinned_playlists;
                    let overlay_color_changed = preferences.controls_overlay_color
                        != self.preferences.controls_overlay_color;
                    let overlay_color = preferences.controls_overlay_color.clone();
                    self.preferences = preferences;
                    if overlay_color_changed {
                        if let Some(input) = &self.controls_overlay_color_input {
                            input.update(cx, move |input, cx| input.set_text(&overlay_color, cx));
                        }
                    }
                    if copilot_token_changed && self.page == Page::AiStatus {
                        self.refresh_ai_usage(true, cx);
                    }
                    if pins_changed {
                        if let (Some(job), Some(page)) =
                            (&self.spotify_job, &self.spotify_playlists)
                        {
                            let _ = job.send(spotify::Command::Playlists(page.offset));
                        }
                    }
                    if weather_changed {
                        self.pause_weather();
                        self.weather = None;
                        self.weather_status = "Loading weather…".into();
                        self.resume_weather();
                    }
                    self.settings_status = if taskbar_changed && self.tray_available {
                        match window_ops::set_taskbar_hidden(
                            window,
                            self.preferences.hide_taskbar_icon,
                        ) {
                            Ok(()) => "Saved".into(),
                            Err(error) => format!("Saved, but could not update taskbar: {error}"),
                        }
                    } else {
                        "Saved".into()
                    };
                }
                Err(error) => {
                    self.record_activity(format!("Preference save failed: {error}"));
                    self.settings_status = format!("Could not save: {error}");
                }
            }
            self.youtube_lyrics_provider_order = settings::path()
                .as_deref()
                .map(settings::load_lyrics_provider_order)
                .unwrap_or_else(default_lyrics_provider_order);
            self.settings_result = None;
        }
        if let Some(result) = self
            .autostart_result
            .as_ref()
            .and_then(|rx| rx.try_recv().ok())
        {
            match result {
                Ok(enabled) => {
                    self.autostart_enabled = Some(enabled);
                    self.settings_status = "Saved".into();
                }
                Err(error) => {
                    self.settings_status = format!("Could not save: {error}");
                }
            }
            self.autostart_result = None;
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
                    Ok(weather) => {
                        self.weather = Some(weather);
                        self.weather_status.clear();
                    }
                    Err(error) => {
                        self.weather = None;
                        self.weather_status = error;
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
        let now = Local::now();
        let home_playing = self
            .media_snapshot
            .as_ref()
            .is_some_and(|media| media.playing)
            || self
                .youtube_status
                .as_ref()
                .is_some_and(|status| status.is_playing)
            || self
                .spotify_status
                .as_ref()
                .is_some_and(|status| status.is_playing);
        let (_, accent_saturation, accent_value) =
            color_hsv(parse_color(&self.preferences.clock_digit_color, 0xf3d37a));
        if self.page == Page::Home
            && !home_playing
            && !self.preferences.clock_bg_color_custom
            && accent_saturation < 0.14
            && accent_value > 0.82
            && self.home_hue_changed.elapsed() >= Duration::from_secs(18)
        {
            let jump = 50 + (now.timestamp_millis().unsigned_abs() % 160) as u16;
            self.home_hue = (self.home_hue + jump) % 360;
            self.home_hue_changed = Instant::now();
        }
        let fallback_home_palette = home_shader_palette(&self.preferences, self.home_hue);
        let home_palette = if self.page == Page::Home && home_playing {
            self.media_snapshot
                .as_ref()
                .filter(|media| media.playing)
                .and_then(|media| media.artwork.as_deref())
                .map(media::album_palette)
                .filter(|palette| !palette.is_empty())
                .or_else(|| {
                    self.spotify_palette
                        .clone()
                        .filter(|palette| !palette.is_empty())
                })
                .or_else(|| {
                    self.youtube_palette
                        .clone()
                        .filter(|palette| !palette.is_empty())
                })
                .unwrap_or_else(|| fallback_home_palette.to_vec())
        } else {
            fallback_home_palette.to_vec()
        };
        let window_bounds = window.bounds();
        let clock_size = (f32::from(window_bounds.size.height) * 0.60)
            .min(f32::from(window_bounds.size.width) * 0.17)
            .max(48.0);
        let date_size = (f32::from(window_bounds.size.width) * 0.0215).clamp(19.2, 28.8);
        let home_vertical_adjust = (667.0 - f32::from(window_bounds.size.height)) * 0.68;
        let home_has_track = self.media_snapshot.is_some()
            || self
                .youtube_status
                .as_ref()
                .is_some_and(|status| status.is_playing)
            || self
                .spotify_status
                .as_ref()
                .is_some_and(|status| status.is_playing);
        let home_media_adjust = if home_has_track { 40.0 } else { 0.0 };
        let background = if self.preferences.clock_bg_color_custom {
            parse_color(&self.preferences.clock_bg_color, 0x3b82f6)
        } else {
            0x000000
        };
        let audio_bands = self
            .audio_frame
            .as_ref()
            .filter(|frame| frame.active)
            .map(|frame| frame.bands.as_slice())
            .unwrap_or(&[]);
        let audio_beat = self
            .audio_frame
            .as_ref()
            .filter(|frame| frame.active)
            .map_or(0.0, |frame| frame.beat);
        if self.audio_wave_levels.len() != audio_bands.len() {
            self.audio_wave_levels = vec![0.84; audio_bands.len()];
        }
        for (level, band) in self.audio_wave_levels.iter_mut().zip(audio_bands) {
            let target = (band * 1.1 + audio_beat * 0.25).min(1.0);
            *level += (target - *level) * if target > *level { 0.5 } else { 0.16 };
        }
        let home_wave = home_waveform(
            clock_size * 2.86,
            (now.timestamp_millis() as f64 / 1_000.0 * 6.6 % std::f64::consts::TAU) as f32,
            self.audio_wave_levels.clone(),
            parse_color(&self.preferences.clock_digit_color, 0xf3d37a),
        );
        let time_label = format_home_time(now.time());
        let clock_digits = div()
            .relative()
            .left(px(-15.))
            .top(px(clock_size * 0.105
                + home_vertical_adjust
                + home_media_adjust))
            .when_some(
                home_clock_image(&time_label, &self.preferences, clock_size),
                |view, image| view.child(gpui::img(image)),
            );
        let clock = div()
            .id("home-clock")
            .relative()
            .flex()
            .flex_col()
            .items_start()
            .child(div().w(px(0.)).h(px(date_size + 12.)))
            .child(
                div()
                    .absolute()
                    .right(px(60.))
                    .top(px(clock_size * 0.07
                        + home_vertical_adjust
                        + home_media_adjust))
                    .text_size(px(date_size))
                    .font_family("Segoe UI")
                    .font_weight(gpui::FontWeight::NORMAL)
                    .text_color(rgb(0xbec2ca))
                    .child(format_home_date(now.date_naive())),
            )
            .child(clock_digits)
            .when_some(
                self.media_snapshot.as_ref().filter(|_| {
                    !self
                        .youtube_status
                        .as_ref()
                        .is_some_and(|status| status.is_playing)
                }),
                |view, media| {
                    view.child(
                        div()
                            .id("home-now-playing")
                            .relative()
                            .left(px(13.))
                            .top(px(71. - home_media_adjust * 0.5))
                            .flex()
                            .items_center()
                            .gap(px(8.))
                            .cursor_pointer()
                            .text_size(px(22.))
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_color(rgb(0xf5f5f7))
                            .on_click(cx.listener(|this, _, _, cx| this.show_media(cx)))
                            .child(gpui::img(home_media_icon(&media.source)).size(px(32.)))
                            .child(home_track_label(&media.title, &media.artist)),
                    )
                    .child(media_controls(
                        cx,
                        "home-media",
                        media.playing,
                        media_controls_overlay,
                        true,
                    ))
                },
            )
            .when_some(
                self.youtube_status
                    .as_ref()
                    .filter(|status| status.is_playing),
                |view, status| {
                    view.child(
                        div()
                            .id("home-now-playing-youtube")
                            .relative()
                            .left(px(13.))
                            .top(px(71. - home_media_adjust * 0.5))
                            .flex()
                            .items_center()
                            .gap(px(8.))
                            .cursor_pointer()
                            .text_size(px(22.))
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_color(rgb(0xf5f5f7))
                            .on_click(cx.listener(|this, _, _, cx| this.show_youtube(cx)))
                            .child(gpui::img(home_media_icon("YouTube Music")).size(px(32.)))
                            .child(home_track_label(
                                status
                                    .current_track_name
                                    .as_deref()
                                    .unwrap_or("YouTube Music"),
                                status.current_artist_name.as_deref().unwrap_or(""),
                            )),
                    )
                    .child(youtube_controls(
                        cx,
                        "home-youtube",
                        status.is_playing,
                        media_controls_overlay,
                        true,
                    ))
                },
            )
            .when_some(
                self.spotify_status
                    .as_ref()
                    .filter(|status| status.is_playing),
                |view, status| {
                    view.child(
                        div()
                            .id("home-now-playing-spotify")
                            .relative()
                            .left(px(13.))
                            .top(px(71. - home_media_adjust * 0.5))
                            .flex()
                            .items_center()
                            .gap(px(8.))
                            .cursor_pointer()
                            .text_size(px(22.))
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .text_color(rgb(0xf5f5f7))
                            .on_click(cx.listener(|this, _, _, cx| this.show_spotify(cx)))
                            .child(gpui::img(home_media_icon("Spotify")).size(px(32.)))
                            .child(home_track_label(
                                status.current_track_name.as_deref().unwrap_or("Spotify"),
                                status.current_artist_name.as_deref().unwrap_or(""),
                            )),
                    )
                    .child(
                        div()
                            .relative()
                            .left(px(762.))
                            .top(px(34.))
                            .flex()
                            .gap(px(4.))
                            .children(
                                [
                                    ("previous", "prevTrack"),
                                    ("toggle", "togglePlay"),
                                    ("next", "nextTrack"),
                                ]
                                .into_iter()
                                .map(|(icon, command)| {
                                    div()
                                        .id(gpui::SharedString::from(format!(
                                            "home-spotify-{command}"
                                        )))
                                        .cursor_pointer()
                                        .w(px(54.))
                                        .h(px(54.))
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            this.send_spotify(
                                                spotify::Command::Transport(command),
                                                cx,
                                            )
                                        }))
                                        .child(
                                            gpui::img(home_transport_icon(icon, status.is_playing))
                                                .size(px(24.)),
                                        )
                                }),
                            ),
                    )
                },
            );
        let details = if let Some(stats) = &self.snapshot {
            let gpu = stats
                .gpu_percent
                .map(|v| format!("{v:.0}%"))
                .unwrap_or_else(|| "Unavailable".into());
            let memory = if stats.memory_total == 0 {
                0.0
            } else {
                stats.memory_used as f64 / stats.memory_total as f64 * 100.0
            };
            let mut lines = vec![
                format!(
                    "CPU  {:.0}%  ·  {:.2} GHz  ·  {} cores",
                    stats.cpu_percent, stats.cpu_ghz, stats.cpu_cores
                ),
                stats.cpu_name.clone(),
                format!(
                    "Memory  {memory:.0}%  ·  {:.1} / {:.1} GiB",
                    stats.memory_used as f64 / 1073741824.0,
                    stats.memory_total as f64 / 1073741824.0
                ),
                format!("GPU  {gpu}  ·  {}", stats.gpu_name),
                format!(
                    "Network  ↓ {:.1}  ↑ {:.1} MiB/s",
                    stats.net_down_bps as f64 / 1048576.0,
                    stats.net_up_bps as f64 / 1048576.0
                ),
            ];
            for disk in &stats.disks {
                lines.push(format!(
                    "{}  {:.1} / {:.1} GiB",
                    disk.name,
                    disk.used as f64 / 1073741824.0,
                    disk.total as f64 / 1073741824.0
                ));
            }
            lines
        } else {
            vec!["Collecting system statistics…".into()]
        };
        let mut speed_section = div()
            .p(px(18.))
            .rounded(px(14.))
            .bg(rgb(0x1b1d27))
            .flex()
            .flex_col()
            .gap(px(12.))
            .child(div().text_size(px(21.)).child("Internet speed"))
            .child("Measures latency, download speed, and upload speed.");
        speed_section = speed_section.child(
            div().flex().gap(px(8.)).children(
                [
                    ("cloudflare", "Cloudflare"),
                    ("fast", "Fast.com"),
                    ("bredbandskollen", "Bredbandskollen"),
                ]
                .into_iter()
                .map(|(provider, label)| {
                    let selected = self.preferences.speed_test_provider == provider;
                    let busy = self.settings_result.is_some() || self.speed_stop.is_some();
                    let mut button = div()
                        .id(gpui::SharedString::from(format!(
                            "speed-provider-{provider}"
                        )))
                        .px(px(10.))
                        .py(px(7.))
                        .rounded(px(8.))
                        .bg(rgb(if selected { 0x35574c } else { 0x303a4a }))
                        .child(label);
                    if !selected && !busy {
                        button =
                            button
                                .cursor_pointer()
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.save_setting(
                                        settings::Change::SpeedTestProvider(provider.to_string()),
                                        cx,
                                    );
                                }));
                    }
                    button
                }),
            ),
        );
        if let Some(progress) = &self.speed_progress {
            let phase = match progress.phase.as_str() {
                "ping" => "Measuring latency…",
                "download" => "Measuring download…",
                "upload" => "Measuring upload…",
                "done" => "Complete",
                "error" => "Could not complete test",
                _ => progress.phase.as_str(),
            };
            let result =
                |value: Option<f64>| value.map_or("—".into(), |value| format!("{value:.1}"));
            speed_section = speed_section
                .child(phase.to_string())
                .child(format!(
                    "Ping  {} ms  ·  jitter  {} ms  ·  loss  {}%",
                    result(progress.ping_ms),
                    result(progress.jitter_ms),
                    result(progress.loss_percent)
                ))
                .child(format!(
                    "Download  {} Mbps  ·  upload  {} Mbps",
                    result(progress.down_mbps),
                    result(progress.up_mbps)
                ))
                .when_some(progress.server.clone(), |view, server| {
                    view.child(format!(
                        "{}{}",
                        server,
                        progress
                            .location
                            .as_ref()
                            .map(|location| format!(" · {location}"))
                            .unwrap_or_default()
                    ))
                })
                .when_some(progress.error.clone(), |view, error| {
                    view.child(div().text_color(rgb(0xe2a3a3)).child(error))
                });
        }
        let speed_busy = self.speed_stop.is_some();
        speed_section = speed_section.child(
            div()
                .id("speed-test-action")
                .px(px(14.))
                .py(px(9.))
                .rounded(px(8.))
                .bg(rgb(if speed_busy { 0x653b43 } else { 0x35574c }))
                .cursor_pointer()
                .on_click(cx.listener(move |this, _, _, cx| {
                    if speed_busy {
                        this.cancel_speed_test(cx);
                    } else {
                        this.start_speed_test(cx);
                    }
                }))
                .child(if speed_busy {
                    "Cancel test"
                } else {
                    "Run speed test"
                }),
        );
        let panel = div()
            .id("performance-panel")
            .flex()
            .flex_col()
            .h_full()
            .py(px(24.))
            .overflow_y_scroll()
            .gap(px(18.))
            .text_color(rgb(0xf5f5f7))
            .text_size(px(20.))
            .child(div().text_size(px(32.)).child("Performance"))
            .children(details.into_iter().map(|line| div().child(line)))
            .child(speed_section)
            .when(!self.preferences.performance_frosted, |panel| {
                panel.bg(rgb(0x101116))
            });
        let weather_enabled = !self
            .preferences
            .disabled_apps
            .iter()
            .any(|id| id == "weather");
        let weather = div()
            .id("home-weather")
            .flex()
            .flex_col()
            .items_start()
            .justify_center()
            .gap(px(0.))
            .pl(px(if self.preferences.clock_weather_card {
                86.4
            } else {
                0.
            }))
            .pr(px(if self.preferences.clock_weather_card {
                131.2
            } else {
                0.
            }))
            .pt(px(if self.preferences.clock_weather_card {
                86.
            } else {
                0.
            }))
            .pb(px(if self.preferences.clock_weather_card {
                89.6
            } else {
                0.
            }))
            .rounded(px(32.))
            .when(self.preferences.clock_weather_card, |view| {
                view.bg(gpui::rgba(0x0a0e2261))
            })
            .text_color(rgb(0xf5f5f7))
            .when_some(self.weather.as_ref(), |view, weather| {
                view.child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(18.4))
                        .child(weather_glyph(weather.icon, 91.))
                        .child(
                            div()
                                .text_size(px(40.8))
                                .font_weight(gpui::FontWeight::SEMIBOLD)
                                .child(weather.label),
                        ),
                )
                .child(
                    div()
                        .text_size(px(216.))
                        .line_height(px(194.4))
                        .font_weight(gpui::FontWeight::BOLD)
                        .child(format!("{:.0}°", weather.temperature)),
                )
                .child(
                    div()
                        .mt(px(10.))
                        .text_size(px(30.4))
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .text_color(rgb(0x8c8d94))
                        .child(weather.city.clone()),
                )
            })
            .when(self.weather.is_none(), |view| {
                view.child(div().text_size(px(21.6)).child(self.weather_status.clone()))
            })
            .when(weather_enabled, |view| {
                view.cursor_pointer()
                    .on_click(cx.listener(|this, _, _, cx| this.show_weather(cx)))
            });
        let forecast = div()
            .id("weather-forecast")
            .h_full()
            .w_full()
            .p(px(32.))
            .overflow_y_scroll()
            .flex()
            .flex_row()
            .flex_wrap()
            .items_center()
            .justify_center()
            .gap(px(18.))
            .text_color(rgb(0xf5f5f7))
            .when_some(self.weather.as_ref(), |view, weather| {
                let view = view
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(240.))
                            .p(px(26.))
                            .rounded(px(20.))
                            .bg(rgb(0x1a202b))
                            .flex()
                            .flex_col()
                            .items_center()
                            .gap(px(8.))
                            .child(
                                div()
                                    .text_size(px(20.))
                                    .text_color(rgb(0xc6ccd6))
                                    .child(weather.city.clone()),
                            )
                            .child(weather_glyph(weather.icon, 58.))
                            .child(
                                div()
                                    .text_size(px(74.))
                                    .font_weight(gpui::FontWeight::LIGHT)
                                    .child(format!("{:.0}°", weather.temperature)),
                            )
                            .child(div().text_size(px(23.)).child(weather.label))
                            .when_some(weather.rain_chance, |card, rain| {
                                card.child(
                                    div()
                                        .text_color(rgb(0xc6ccd6))
                                        .child(format!("Chance of rain {rain:.0}%")),
                                )
                            })
                            .when_some(weather.humidity, |card, humidity| {
                                card.child(
                                    div()
                                        .text_color(rgb(0xc6ccd6))
                                        .child(format!("Humidity {humidity:.0}%")),
                                )
                            }),
                    )
                    .children(weather.days.iter().map(|day| {
                        let date = chrono::NaiveDate::parse_from_str(&day.date, "%Y-%m-%d")
                            .map(|date| {
                                format!(
                                    "{}\n{}",
                                    date.format("%d"),
                                    date.format("%a").to_string().to_uppercase()
                                )
                            })
                            .unwrap_or_else(|_| day.date.clone());
                        let rain = day
                            .rain_chance
                            .map(|rain| format!("Rain {rain:.0}%"))
                            .unwrap_or_else(|| "—".into());
                        div()
                            .w(px(154.))
                            .p(px(18.))
                            .rounded(px(18.))
                            .bg(rgb(0x1a202b))
                            .flex()
                            .flex_col()
                            .items_center()
                            .gap(px(9.))
                            .child(div().text_size(px(17.)).child(date))
                            .child(weather_glyph(day.icon, 40.))
                            .child(div().text_size(px(15.)).child(day.label))
                            .child(
                                div()
                                    .text_size(px(18.))
                                    .child(format!("{:.0}° / {:.0}°", day.low, day.high)),
                            )
                            .child(
                                div()
                                    .text_size(px(13.))
                                    .text_color(rgb(0xc6ccd6))
                                    .child(rain),
                            )
                    }));
                view
            })
            .when(self.weather.is_none(), |view| {
                view.child(self.weather_status.clone())
            });
        let mut ai_view = div()
            .id("ai-status-view")
            .w_full()
            .h_full()
            .p(px(24.))
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .gap(px(16.))
            .text_color(rgb(0xf5f5f7))
            .child(div().text_size(px(30.)).child("AI status"));
        if let Some(sessions) = &self.ai_sessions {
            let active = sessions
                .claude_sessions
                .iter()
                .filter(|session| {
                    matches!(
                        session.status.to_ascii_lowercase().as_str(),
                        "busy" | "working" | "running" | "active"
                    )
                })
                .count();
            let mut session_panel = div()
                .p(px(18.))
                .rounded(px(14.))
                .bg(rgb(0x1b1d27))
                .flex()
                .flex_col()
                .gap(px(10.))
                .child(
                    div()
                        .flex()
                        .justify_between()
                        .child(div().text_size(px(21.)).child("Claude Code sessions"))
                        .child(format!(
                            "{} · {active} working",
                            sessions.claude_sessions.len()
                        )),
                );
            if sessions.claude_sessions.is_empty() {
                session_panel = session_panel.child("No Claude Code sessions are running.");
            }
            for session in &sessions.claude_sessions {
                let project = session
                    .cwd
                    .rsplit(['\\', '/'])
                    .find(|part| !part.is_empty())
                    .unwrap_or("Claude Code");
                session_panel = session_panel.child(
                    div()
                        .p(px(10.))
                        .rounded(px(9.))
                        .bg(rgb(0x252834))
                        .flex()
                        .justify_between()
                        .items_center()
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .gap(px(3.))
                                .child(session.name.clone())
                                .child(
                                    div()
                                        .text_size(px(12.))
                                        .text_color(rgb(0xb9bfca))
                                        .child(format!("{project} · {}", session.cwd)),
                                ),
                        )
                        .child(format!("{} · {}", session.entrypoint, session.status)),
                );
            }
            let desktop = if sessions.claude_desktop_running {
                "Claude Desktop is running"
            } else {
                "Claude Desktop is not running"
            };
            let copilot = if sessions.copilot_installed {
                if sessions.vscode_running {
                    "Copilot is available in VS Code"
                } else {
                    "Copilot installed · VS Code is not running"
                }
            } else {
                "Copilot extension not found"
            };
            session_panel = session_panel.child(desktop).child(copilot);
            ai_view = ai_view.child(session_panel);
        } else {
            ai_view = ai_view.child("Looking for AI sessions…");
        }
        let mut ai_controls = div().flex().gap(px(10.));
        let session_refresh = div()
            .id("ai-refresh-sessions")
            .cursor_pointer()
            .px(px(14.))
            .py(px(9.))
            .rounded(px(8.))
            .bg(rgb(0x303a4a))
            .on_click(cx.listener(|this, _, _, cx| this.refresh_ai_sessions(cx)))
            .child(if self.ai_sessions_result.is_some() {
                "Refreshing sessions…"
            } else {
                "Refresh sessions"
            });
        let usage_refresh = div()
            .id("ai-refresh-usage")
            .cursor_pointer()
            .px(px(14.))
            .py(px(9.))
            .rounded(px(8.))
            .bg(rgb(0x303a4a))
            .on_click(cx.listener(|this, _, _, cx| this.refresh_ai_usage(true, cx)))
            .child(if self.ai_usage_busy {
                "Refreshing usage…"
            } else {
                "Refresh usage"
            });
        ai_controls = ai_controls.child(session_refresh).child(usage_refresh);
        ai_view = ai_view.child(ai_controls);
        if !self.ai_usage_error.is_empty() {
            ai_view = ai_view.child(
                div()
                    .text_color(rgb(0xe2a3a3))
                    .child(self.ai_usage_error.clone()),
            );
        }
        if let Some(usage) = &self.ai_usage {
            ai_view = ai_view.child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap(px(14.))
                    .child(ai_usage_panel(
                        "Claude",
                        Some(usage.claude.clone()),
                        self.ai_usage_busy,
                    ))
                    .child(ai_usage_panel(
                        "GitHub Copilot",
                        Some(usage.copilot.clone()),
                        self.ai_usage_busy,
                    )),
            );
        } else {
            ai_view = ai_view.child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap(px(14.))
                    .child(ai_usage_panel("Claude", None, self.ai_usage_busy))
                    .child(ai_usage_panel("GitHub Copilot", None, self.ai_usage_busy)),
            );
        }
        let media_panel = div()
            .id("media-player")
            .w_full()
            .h_full()
            .min_w(px(0.))
            .p(px(30.))
            .flex()
            .flex_col()
            .justify_between()
            .gap(px(20.))
            .text_color(rgb(0xf5f5f7))
            .child(div().text_size(px(28.)).child("System media"))
            .when_some(self.media_snapshot.as_ref(), |view, media| {
                let progress = media.progress_ms.unwrap_or(0);
                let duration = media.duration_ms.unwrap_or(0);
                let before = progress.saturating_sub(10_000);
                let after = if duration > 0 {
                    progress.saturating_add(10_000).min(duration)
                } else {
                    progress.saturating_add(10_000)
                };
                let artwork = div()
                    .id("media-artwork-frame")
                    .size(px(300.))
                    .flex_none()
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(6.))
                    .overflow_hidden()
                    .bg(rgb(0x1a1a1a))
                    .when_some(media.artwork.clone(), |frame, artwork| {
                        frame.child(
                            gpui::img(artwork)
                                .size(px(300.))
                                .object_fit(gpui::ObjectFit::Cover),
                        )
                    })
                    .when(media.artwork.is_none(), |frame| {
                        frame
                            .text_size(px(72.))
                            .text_color(rgb(0x777777))
                            .child("♪")
                    });
                let track_info = div()
                    .flex_1()
                    .min_w(px(0.))
                    .flex()
                    .flex_col()
                    .justify_center()
                    .gap(px(10.))
                    .child(
                        div()
                            .text_size(px(38.))
                            .font_weight(gpui::FontWeight::BOLD)
                            .child(media.title.clone()),
                    )
                    .child(
                        div()
                            .text_size(px(23.))
                            .text_color(rgb(0xe8e8e8))
                            .child(media.artist.clone()),
                    );
                let player = div()
                    .flex_1()
                    .min_w(px(0.))
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .justify_center()
                    .gap(px(42.))
                    .child(artwork)
                    .child(track_info);
                let view = view
                    .child(player)
                    .child(media_controls(
                        cx,
                        "media",
                        media.playing,
                        media_controls_overlay,
                        false,
                    ))
                    .when(media.progress_ms.is_some() && duration > 0, |view| {
                        let ratio = if duration > 0 {
                            (progress as f32 / duration as f32).clamp(0., 1.)
                        } else {
                            0.
                        };
                        view.child(
                            div()
                                .flex()
                                .flex_col()
                                .gap(px(6.))
                                .p(px(8.))
                                .rounded(px(8.))
                                .bg(media_controls_overlay)
                                .child(interactive_slider(
                                    "media-seek",
                                    ratio,
                                    slider_preview(self.slider_value, "media-seek"),
                                    0x8ec5ff,
                                    cx,
                                    move |this, ratio, cx| {
                                        this.send_media(
                                            media::Command::Seek(
                                                (duration as f32 * ratio).round() as i64
                                            ),
                                            cx,
                                        );
                                    },
                                ))
                                .child(
                                    div()
                                        .flex()
                                        .gap(px(12.))
                                        .items_center()
                                        .child(
                                            div()
                                                .id("seek-back")
                                                .cursor_pointer()
                                                .on_click(cx.listener(move |this, _, _, cx| {
                                                    this.send_media(
                                                        media::Command::Seek(before),
                                                        cx,
                                                    )
                                                }))
                                                .child("−10s"),
                                        )
                                        .child(format!(
                                            "{} / {}",
                                            media_time(progress),
                                            if duration > 0 {
                                                media_time(duration)
                                            } else {
                                                "—".into()
                                            }
                                        ))
                                        .child(
                                            div()
                                                .id("seek-forward")
                                                .cursor_pointer()
                                                .on_click(cx.listener(move |this, _, _, cx| {
                                                    this.send_media(media::Command::Seek(after), cx)
                                                }))
                                                .child("+10s"),
                                        ),
                                ),
                        )
                    });
                view.when_some(media.volume, |view, volume| {
                    view.child(
                        div()
                            .flex_col()
                            .gap(px(4.))
                            .child(format!(
                                "{} {volume}%",
                                if cfg!(target_os = "linux") {
                                    "Player volume"
                                } else {
                                    "System volume"
                                }
                            ))
                            .child(interactive_slider(
                                "media-volume",
                                volume as f32 / 100.0,
                                slider_preview(self.slider_value, "media-volume"),
                                0x8ec5ff,
                                cx,
                                |this, ratio, cx| {
                                    this.send_media(
                                        media::Command::Volume(
                                            (ratio * 100.0).round().clamp(0.0, 100.0) as u8,
                                        ),
                                        cx,
                                    );
                                },
                            ))
                            .child(
                                div()
                                    .flex()
                                    .gap(px(12.))
                                    .items_center()
                                    .child(
                                        div()
                                            .id("volume-down")
                                            .cursor_pointer()
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                this.send_media(
                                                    media::Command::Volume(
                                                        volume.saturating_sub(5),
                                                    ),
                                                    cx,
                                                )
                                            }))
                                            .child("−"),
                                    )
                                    .child(
                                        div()
                                            .id("volume-up")
                                            .cursor_pointer()
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                this.send_media(
                                                    media::Command::Volume(
                                                        volume.saturating_add(5).min(100),
                                                    ),
                                                    cx,
                                                )
                                            }))
                                            .child("+"),
                                    ),
                            ),
                    )
                })
            })
            .when(self.media_snapshot.is_none(), |view| {
                view.child(if self.media_status.is_empty() {
                    "No local media playing".to_string()
                } else {
                    self.media_status.clone()
                })
            })
            .when(
                !self.media_status.is_empty() && self.media_snapshot.is_some(),
                |view| view.child(self.media_status.clone()),
            );
        let mut youtube_view = div()
            .id("youtube-view")
            .w_full()
            .min_w(px(0.))
            .h_full()
            .p(px(24.))
            .overflow_y_scroll()
            .track_scroll(&self.youtube_scroll)
            .flex()
            .flex_col()
            .gap(px(14.))
            .text_color(rgb(0xf5f5f7))
            .child(div().text_size(px(28.)).child("YouTube Music"));
        if let Some(input) = &self.youtube_search {
            let mut search_button = div()
                .id("youtube-search-submit")
                .flex_none()
                .px(px(16.))
                .py(px(10.))
                .rounded(px(8.))
                .bg(rgb(0x9f232d))
                .child(if self.youtube_searching {
                    "Searching…"
                } else {
                    "Search"
                });
            if !self.youtube_searching {
                search_button = search_button
                    .cursor_pointer()
                    .on_click(cx.listener(|this, _, _, cx| this.search_youtube(cx)));
            }
            youtube_view = youtube_view.child(
                div()
                    .flex()
                    .min_w(px(0.))
                    .items_center()
                    .gap(px(10.))
                    .child(div().flex_1().min_w(px(0.)).child(input.clone()))
                    .child(search_button),
            );
        }
        youtube_view = youtube_view.child(
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .gap(px(8.))
                .child(div().text_color(rgb(0xb5b5bb)).child("Discover"))
                .children(
                    [
                        ("trending", "Trending now"),
                        ("popular", "Most popular"),
                        ("playlists", "Popular playlists"),
                        ("chill", "Chill playlists"),
                    ]
                    .into_iter()
                    .map(|(category, label)| {
                        let selected = self.youtube_results_heading == label;
                        let mut button = div()
                            .id(gpui::SharedString::from(format!(
                                "youtube-discover-{category}"
                            )))
                            .px(px(12.))
                            .py(px(8.))
                            .rounded(px(8.))
                            .bg(rgb(if selected { 0x6c2730 } else { 0x29292d }))
                            .child(label);
                        if !self.youtube_searching {
                            button = button.cursor_pointer().on_click(cx.listener(
                                move |this, _, _, cx| this.discover_youtube(category, cx),
                            ));
                        }
                        button
                    }),
                ),
        );
        if let Some(input) = &self.youtube_playlist_name {
            let mut create = div()
                .id("youtube-create-playlist")
                .flex_none()
                .px(px(16.))
                .py(px(10.))
                .rounded(px(8.))
                .bg(rgb(0x38383d))
                .child(if self.youtube_playlist_creating {
                    "Creating…"
                } else {
                    "Create playlist"
                });
            if !self.youtube_playlist_creating {
                create = create
                    .cursor_pointer()
                    .on_click(cx.listener(|this, _, _, cx| this.create_youtube_playlist(cx)));
            }
            youtube_view = youtube_view.child(
                div()
                    .flex()
                    .min_w(px(0.))
                    .items_center()
                    .gap(px(10.))
                    .child(div().flex_1().min_w(px(0.)).child(input.clone()))
                    .child(create),
            );
        }
        if let Some(status) = &self.youtube_status {
            if status.current_item_id.is_some() {
                let volume = status.current_volume_percent;
                let artwork = div()
                    .size(px(380.))
                    .flex_none()
                    .rounded(px(8.))
                    .overflow_hidden()
                    .bg(rgb(0x1a1a1a))
                    .flex()
                    .items_center()
                    .justify_center()
                    .when_some(self.youtube_art.clone(), |frame, art| {
                        frame.child(
                            gpui::img(art)
                                .size(px(380.))
                                .object_fit(gpui::ObjectFit::Cover),
                        )
                    })
                    .when(self.youtube_art.is_none(), |frame| {
                        frame
                            .text_size(px(88.))
                            .text_color(rgb(0x777777))
                            .child("♫")
                    });
                let track_info = div()
                    .flex_1()
                    .min_w(px(0.))
                    .flex()
                    .flex_col()
                    .justify_center()
                    .gap(px(10.))
                    .child(
                        div()
                            .text_size(px(14.))
                            .text_color(rgb(0xc5c5c5))
                            .child("NOW PLAYING"),
                    )
                    .child(
                        div()
                            .text_size(px(48.))
                            .font_weight(gpui::FontWeight::BOLD)
                            .child(status.current_track_name.clone().unwrap_or_default()),
                    )
                    .child(
                        div()
                            .text_size(px(28.))
                            .text_color(rgb(0xe2e2e2))
                            .child(status.current_artist_name.clone().unwrap_or_default()),
                    )
                    .when_some(status.current_album_name.clone(), |view, album| {
                        view.child(div().text_color(rgb(0xb5b5bb)).child(album))
                    });
                youtube_view = youtube_view.child(
                    div()
                        .flex_1()
                        .min_h(px(360.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .gap(px(72.))
                        .pl(px(100.))
                        .pr(px(56.))
                        .child(artwork)
                        .child(track_info),
                );
                youtube_view = youtube_view
                    .child(youtube_controls(
                        cx,
                        "youtube",
                        status.is_playing,
                        media_controls_overlay,
                        false,
                    ))
                    .child({
                        let saved = status.is_current_track_saved;
                        let shuffle = status.is_shuffle;
                        div()
                            .flex()
                            .gap(px(12.))
                            .child(
                                div()
                                    .id("youtube-like")
                                    .cursor_pointer()
                                    .p(px(8.))
                                    .rounded(px(8.))
                                    .bg(rgb(0x38383d))
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.send_youtube(youtube::Command::SetSaved(!saved), cx)
                                    }))
                                    .child(if saved { "Unlike" } else { "Like" }),
                            )
                            .child(
                                div()
                                    .id("youtube-shuffle")
                                    .cursor_pointer()
                                    .p(px(8.))
                                    .rounded(px(8.))
                                    .bg(rgb(0x38383d))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.send_youtube(youtube::Command::Shuffle, cx)
                                    }))
                                    .child(if shuffle {
                                        "Shuffle: on"
                                    } else {
                                        "Shuffle: off"
                                    }),
                            )
                    })
                    .when_some(status.progress_ms, |view, position| {
                        let earlier = position.saturating_sub(15_000);
                        let later = status
                            .duration_ms
                            .map_or(position.saturating_add(15_000), |duration| {
                                position.saturating_add(15_000).min(duration)
                            });
                        let clock = |ms: u64| format!("{}:{:02}", ms / 60_000, (ms / 1000) % 60);
                        let time = status.duration_ms.map_or_else(
                            || clock(position),
                            |end| format!("{} / {}", clock(position), clock(end)),
                        );
                        let mut seek_controls = div().flex_col().gap(px(6.));
                        if let Some(duration) = status.duration_ms.filter(|duration| *duration > 0)
                        {
                            seek_controls = seek_controls.child(interactive_slider(
                                "youtube-seek",
                                position as f32 / duration as f32,
                                slider_preview(self.slider_value, "youtube-seek"),
                                0xff6565,
                                cx,
                                move |this, ratio, cx| {
                                    this.send_youtube(
                                        youtube::Command::Seek(
                                            (duration as f32 * ratio).round() as u64
                                        ),
                                        cx,
                                    );
                                },
                            ));
                        }
                        view.child(
                            seek_controls.child(
                                div()
                                    .flex()
                                    .gap(px(12.))
                                    .items_center()
                                    .child(
                                        div()
                                            .id("youtube-seek-back")
                                            .cursor_pointer()
                                            .p(px(8.))
                                            .rounded(px(8.))
                                            .bg(rgb(0x38383d))
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                this.send_youtube(
                                                    youtube::Command::Seek(earlier),
                                                    cx,
                                                )
                                            }))
                                            .child("−15s"),
                                    )
                                    .child(time)
                                    .child(
                                        div()
                                            .id("youtube-seek-forward")
                                            .cursor_pointer()
                                            .p(px(8.))
                                            .rounded(px(8.))
                                            .bg(rgb(0x38383d))
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                this.send_youtube(youtube::Command::Seek(later), cx)
                                            }))
                                            .child("+15s"),
                                    ),
                            ),
                        )
                    })
                    .child(
                        div()
                            .flex_col()
                            .gap(px(4.))
                            .child(format!("Volume {volume}%"))
                            .child(interactive_slider(
                                "youtube-volume",
                                volume as f32 / 100.0,
                                slider_preview(self.slider_value, "youtube-volume"),
                                0xff6565,
                                cx,
                                |this, ratio, cx| {
                                    this.send_youtube(
                                        youtube::Command::Volume(
                                            (ratio * 100.0).round().clamp(0.0, 100.0) as u8,
                                        ),
                                        cx,
                                    );
                                },
                            )),
                    );
                let track_id = status.current_item_id.clone().unwrap_or_default();
                let lyrics_track_id = track_id.clone();
                let track_title = status.current_track_name.clone().unwrap_or_default();
                let track_artist = status.current_artist_name.clone().unwrap_or_default();
                let track_album = status.current_album_name.clone();
                let duration_ms = status.duration_ms;
                let lyrics_toggle = div()
                    .id("youtube-lyrics-toggle")
                    .cursor_pointer()
                    .px(px(12.))
                    .py(px(8.))
                    .rounded(px(8.))
                    .bg(rgb(if self.youtube_lyrics_open {
                        0x6c2730
                    } else {
                        0x38383d
                    }))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.youtube_lyrics_open = !this.youtube_lyrics_open;
                        if this.youtube_lyrics_open
                            && this
                                .youtube_lyrics
                                .as_ref()
                                .map(|doc| doc.track_id.as_str())
                                != Some(track_id.as_str())
                            && !this.youtube_lyrics_busy
                        {
                            this.youtube_lyrics_busy = true;
                            this.youtube_lyrics = None;
                            this.send_youtube(
                                youtube::Command::FetchLyrics {
                                    track_id: track_id.clone(),
                                    title: track_title.clone(),
                                    artist: track_artist.clone(),
                                    album: track_album.clone(),
                                    duration_ms,
                                    provider_order: this.youtube_lyrics_provider_order.clone(),
                                },
                                cx,
                            );
                        }
                        cx.notify();
                    }))
                    .child(if self.youtube_lyrics_open {
                        "Hide lyrics"
                    } else {
                        "♫ Lyrics"
                    });
                youtube_view = youtube_view.child(lyrics_toggle);
                if self.youtube_lyrics_open {
                    let mut lyrics_view = div()
                        .flex()
                        .flex_col()
                        .gap(px(8.))
                        .mt(px(12.))
                        .p(px(16.))
                        .rounded(px(10.))
                        .bg(rgb(0x202024))
                        .child(div().text_size(px(20.)).child("Lyrics"));
                    if self.youtube_lyrics_busy {
                        lyrics_view = lyrics_view.child("Loading lyrics…");
                    } else if let Some(document) = self
                        .youtube_lyrics
                        .as_ref()
                        .filter(|document| document.track_id == lyrics_track_id)
                    {
                        if !document.available {
                            lyrics_view =
                                lyrics_view.child("Lyrics aren’t available for this track.");
                        } else {
                            for line in &document.lines {
                                let active = status
                                    .progress_ms
                                    .is_some_and(|position| line.start_time_ms <= position)
                                    && !document.lines.iter().any(|next| {
                                        next.start_time_ms > line.start_time_ms
                                            && status.progress_ms.is_some_and(|position| {
                                                next.start_time_ms <= position
                                            })
                                    });
                                lyrics_view = lyrics_view.child(
                                    div()
                                        .text_size(px(if active { 20. } else { 16. }))
                                        .text_color(rgb(if active { 0xffffff } else { 0xb5b5bb }))
                                        .child(line.words.clone()),
                                );
                            }
                        }
                    } else if !self.youtube_lyrics_busy {
                        lyrics_view = lyrics_view.child("Open lyrics to search this track.");
                    }
                    youtube_view = youtube_view.child(lyrics_view);
                }
            }
        }
        if !self.youtube_message.is_empty() {
            youtube_view = youtube_view.child(self.youtube_message.clone());
        }
        if let Some(track) = &self.youtube_add_track {
            let mut picker = div()
                .flex()
                .flex_col()
                .gap(px(8.))
                .p(px(12.))
                .rounded(px(8.))
                .bg(rgb(0x29292d))
                .child(format!("Add {} to:", track.title));
            if let Some(library) = &self.youtube_library {
                if library.playlists.is_empty() {
                    picker = picker.child("Create a playlist first.");
                }
                for (index, playlist) in library.playlists.iter().enumerate() {
                    let playlist_id = playlist.id.clone();
                    let selected = track.clone();
                    picker = picker.child(
                        div()
                            .id(gpui::SharedString::from(format!(
                                "youtube-pick-playlist-{index}"
                            )))
                            .cursor_pointer()
                            .p(px(8.))
                            .bg(rgb(0x38383d))
                            .rounded(px(6.))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.youtube_add_track = None;
                                this.send_youtube(
                                    youtube::Command::AddToPlaylist(
                                        playlist_id.clone(),
                                        selected.clone(),
                                    ),
                                    cx,
                                );
                            }))
                            .child(playlist.name.clone()),
                    );
                }
            }
            picker = picker.child(
                div()
                    .id("youtube-pick-cancel")
                    .cursor_pointer()
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.youtube_add_track = None;
                        cx.notify();
                    }))
                    .child("Cancel"),
            );
            youtube_view = youtube_view.child(picker);
        }
        if !self.youtube_results.is_empty() {
            youtube_view = youtube_view.child(
                div()
                    .text_size(px(20.))
                    .child(self.youtube_results_heading.clone()),
            );
            for (index, track) in self.youtube_results.iter().enumerate() {
                let play_track = track.clone();
                let save_track = track.clone();
                let add_track = track.clone();
                let saved = self.youtube_library.as_ref().is_some_and(|library| {
                    library
                        .saved_tracks
                        .iter()
                        .any(|item| item.video_id == track.video_id)
                });
                let mut save_button = div()
                    .id(gpui::SharedString::from(format!("youtube-save-{index}")))
                    .flex_none()
                    .px(px(12.))
                    .py(px(8.))
                    .rounded(px(8.))
                    .bg(rgb(0x38383d))
                    .child(if saved { "Saved" } else { "Save" });
                if !saved {
                    save_button = save_button.cursor_pointer().on_click(cx.listener(
                        move |this, _, _, cx| {
                            this.send_youtube(youtube::Command::Save(save_track.clone()), cx)
                        },
                    ));
                }
                youtube_view = youtube_view.child(
                    div()
                        .flex()
                        .min_w(px(0.))
                        .items_center()
                        .gap(px(10.))
                        .child(
                            div()
                                .id(gpui::SharedString::from(format!("youtube-result-{index}")))
                                .flex_1()
                                .min_w(px(0.))
                                .p(px(10.))
                                .rounded(px(8.))
                                .bg(rgb(0x29292d))
                                .cursor_pointer()
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.send_youtube(
                                        youtube::Command::Play(play_track.clone(), None),
                                        cx,
                                    )
                                }))
                                .child(
                                    div()
                                        .overflow_hidden()
                                        .whitespace_nowrap()
                                        .text_ellipsis()
                                        .child(format!(
                                            "{}  ·  {}",
                                            track.title, track.artist_name
                                        )),
                                ),
                        )
                        .child(save_button)
                        .child(
                            div()
                                .id(gpui::SharedString::from(format!("youtube-add-{index}")))
                                .flex_none()
                                .px(px(12.))
                                .py(px(8.))
                                .rounded(px(8.))
                                .bg(rgb(0x38383d))
                                .cursor_pointer()
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.youtube_add_track = Some(add_track.clone());
                                    this.youtube_scroll.set_offset(point(px(0.), px(0.)));
                                    cx.notify();
                                }))
                                .child("Add…"),
                        ),
                );
            }
        }
        if let Some(library) = &self.youtube_library {
            youtube_view = youtube_view.child(div().text_size(px(20.)).child("Playlists"));
            youtube_view = youtube_view.child(
                div()
                    .id("youtube-all-songs")
                    .cursor_pointer()
                    .p(px(8.))
                    .rounded(px(8.))
                    .bg(rgb(if self.youtube_playlist_id.is_none() {
                        0x49494f
                    } else {
                        0x29292d
                    }))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.youtube_playlist_id = None;
                        cx.notify();
                    }))
                    .child("All saved songs"),
            );
            for (index, playlist) in library.playlists.iter().enumerate() {
                let id = playlist.id.clone();
                let selected = self.youtube_playlist_id.as_deref() == Some(id.as_str());
                youtube_view = youtube_view.child(
                    div()
                        .id(gpui::SharedString::from(format!(
                            "youtube-playlist-{index}"
                        )))
                        .cursor_pointer()
                        .p(px(8.))
                        .rounded(px(8.))
                        .bg(rgb(if selected { 0x49494f } else { 0x29292d }))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.youtube_playlist_id = Some(id.clone());
                            cx.notify();
                        }))
                        .child(format!(
                            "{}  ·  {} songs",
                            playlist.name,
                            playlist.track_ids.len()
                        )),
                );
            }
            let selected_playlist = self
                .youtube_playlist_id
                .as_ref()
                .and_then(|id| library.playlists.iter().find(|playlist| &playlist.id == id));
            if let Some(playlist) = selected_playlist.filter(|playlist| playlist.id != "liked") {
                let delete_id = playlist.id.clone();
                let rename_id = playlist.id.clone();
                youtube_view = youtube_view.child(
                    div()
                        .flex()
                        .gap(px(8.))
                        .items_center()
                        .child(div().text_size(px(20.)).child(playlist.name.clone()))
                        .child(
                            div()
                                .id("youtube-rename-selected")
                                .cursor_pointer()
                                .p(px(8.))
                                .rounded(px(8.))
                                .bg(rgb(0x38383d))
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    let name = this
                                        .youtube_playlist_name
                                        .as_ref()
                                        .map(|input| input.read(cx).text())
                                        .unwrap_or_default();
                                    this.send_youtube(
                                        youtube::Command::RenamePlaylist(rename_id.clone(), name),
                                        cx,
                                    );
                                }))
                                .child("Rename from name field"),
                        )
                        .child(
                            div()
                                .id("youtube-delete-selected")
                                .cursor_pointer()
                                .p(px(8.))
                                .rounded(px(8.))
                                .bg(rgb(0x53343a))
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.send_youtube(
                                        youtube::Command::DeletePlaylist(delete_id.clone()),
                                        cx,
                                    )
                                }))
                                .child("Delete playlist"),
                        ),
                );
            }
            let tracks: Vec<&astrodeck_youtube::YouTubeSearchTrack> = if let Some(playlist) =
                selected_playlist
            {
                if playlist.id == "liked" {
                    youtube_view =
                        youtube_view.child(div().text_size(px(20.)).child(playlist.name.clone()));
                }
                let tracks: Vec<_> = playlist
                    .track_ids
                    .iter()
                    .filter_map(|id| {
                        library
                            .saved_tracks
                            .iter()
                            .chain(library.playlist_tracks.iter())
                            .find(|track| &track.video_id == id)
                    })
                    .collect();
                if tracks.len() < playlist.track_ids.len() {
                    youtube_view =
                        youtube_view.child("Some songs are missing from the guest library.");
                }
                tracks
            } else {
                youtube_view = youtube_view.child(div().text_size(px(20.)).child("Saved songs"));
                library.saved_tracks.iter().collect()
            };
            if tracks.is_empty() {
                youtube_view = youtube_view.child("No songs here yet.");
            }
            for (index, track) in tracks.into_iter().enumerate() {
                let selected = track.clone();
                let add_track = track.clone();
                let playback_playlist = selected_playlist.map(|playlist| playlist.id.clone());
                let mut row = div()
                    .flex()
                    .min_w(px(0.))
                    .items_center()
                    .gap(px(10.))
                    .child(
                        div()
                            .id(gpui::SharedString::from(format!("youtube-track-{index}")))
                            .flex_1()
                            .min_w(px(0.))
                            .p(px(10.))
                            .rounded(px(8.))
                            .bg(rgb(0x29292d))
                            .cursor_pointer()
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.send_youtube(
                                    youtube::Command::Play(
                                        selected.clone(),
                                        playback_playlist.clone(),
                                    ),
                                    cx,
                                )
                            }))
                            .child(
                                div()
                                    .overflow_hidden()
                                    .whitespace_nowrap()
                                    .text_ellipsis()
                                    .child(format!("{}  ·  {}", track.title, track.artist_name)),
                            ),
                    );
                row = row.child(
                    div()
                        .id(gpui::SharedString::from(format!(
                            "youtube-library-add-{index}"
                        )))
                        .flex_none()
                        .px(px(12.))
                        .py(px(8.))
                        .rounded(px(8.))
                        .bg(rgb(0x38383d))
                        .cursor_pointer()
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.youtube_add_track = Some(add_track.clone());
                            this.youtube_scroll.set_offset(point(px(0.), px(0.)));
                            cx.notify();
                        }))
                        .child("Add…"),
                );
                if let Some(playlist) = selected_playlist {
                    let playlist_id = playlist.id.clone();
                    let track_id = track.video_id.clone();
                    row = row.child(
                        div()
                            .id(gpui::SharedString::from(format!("youtube-remove-{index}")))
                            .flex_none()
                            .px(px(12.))
                            .py(px(8.))
                            .rounded(px(8.))
                            .bg(rgb(0x38383d))
                            .cursor_pointer()
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.send_youtube(
                                    youtube::Command::RemoveFromPlaylist(
                                        playlist_id.clone(),
                                        track_id.clone(),
                                    ),
                                    cx,
                                )
                            }))
                            .child("Remove"),
                    );
                }
                youtube_view = youtube_view.child(row);
            }
        } else {
            youtube_view = youtube_view.child("Loading saved songs…");
        }
        let ready = self.settings_result.is_none() && self.autostart_result.is_none();
        let temp_unit = self.preferences.temperature_unit.as_str();
        let spotify_status = self.spotify_status.as_ref();
        let use_spotify = spotify_status
            .is_some_and(|status| status.is_authenticated && status.current_track_name.is_some());
        let system_track = (!use_spotify)
            .then_some(self.media_snapshot.as_ref())
            .flatten();
        let mut spotify_view = div()
            .id("spotify-view")
            .w_full()
            .h_full()
            .relative()
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .text_color(rgb(0xf5f5f7));
        let top_actions = div()
            .absolute()
            .top(px(0.))
            .right(px(0.))
            .w_full()
            .flex()
            .justify_end()
            .gap(px(12.))
            .p(px(18.))
            .child(
                div()
                    .id("spotify-show-queue")
                    .cursor_pointer()
                    .px(px(18.))
                    .py(px(10.))
                    .rounded(px(24.))
                    .bg(rgb(0x171719))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.send_spotify(spotify::Command::Queue(0), cx)
                    }))
                    .child("☷  Queue"),
            )
            .child(
                div()
                    .id("spotify-show-playlists")
                    .cursor_pointer()
                    .px(px(18.))
                    .py(px(10.))
                    .rounded(px(24.))
                    .bg(rgb(0x171719))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.spotify_playlists_visible = !this.spotify_playlists_visible;
                        if this.spotify_playlists_visible {
                            this.send_spotify(spotify::Command::Playlists(0), cx)
                        } else {
                            cx.notify();
                        }
                    }))
                    .child("♫  Playlists"),
            )
            .when(!use_spotify && !self.spotify_signing_in, |bar| {
                bar.child(
                    div()
                        .id("spotify-signin")
                        .cursor_pointer()
                        .px(px(18.))
                        .py(px(10.))
                        .rounded(px(24.))
                        .bg(rgb(0x1db954))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.send_spotify(spotify::Command::SignIn, cx)
                        }))
                        .child("Connect Spotify"),
                )
            });
        spotify_view = spotify_view.child(top_actions);
        let playing = if use_spotify {
            spotify_status.is_some_and(|status| status.is_playing)
        } else {
            system_track.is_some_and(|media| media.playing)
        };
        let art_image = if use_spotify {
            self.spotify_art.clone()
        } else {
            system_track.and_then(|media| media.artwork.clone())
        };
        let album_art = div()
            .size(px(400.))
            .flex_none()
            .rounded(px(6.))
            .overflow_hidden()
            .bg(rgb(0x1a1a1a))
            .flex()
            .items_center()
            .justify_center()
            .when_some(art_image, |frame, art| {
                frame.child(
                    gpui::img(art)
                        .size(px(400.))
                        .object_fit(gpui::ObjectFit::Cover),
                )
            })
            .when(
                self.spotify_art.is_none()
                    && system_track.is_none_or(|media| media.artwork.is_none()),
                |frame| {
                    frame
                        .text_size(px(96.))
                        .text_color(rgb(0x777777))
                        .child("♫")
                },
            );
        let title = if use_spotify {
            spotify_status
                .and_then(|status| status.current_track_name.clone())
                .unwrap_or_default()
        } else {
            system_track
                .map(|media| media.title.clone())
                .unwrap_or_else(|| "Nothing playing".into())
        };
        let artist = if use_spotify {
            spotify_status
                .and_then(|status| status.current_artist_name.clone())
                .unwrap_or_default()
        } else {
            system_track
                .map(|media| media.artist.clone())
                .unwrap_or_else(|| "Connect Spotify to play your music".into())
        };
        let album = use_spotify
            .then(|| spotify_status.and_then(|status| status.current_album_name.clone()))
            .flatten()
            .filter(|album| !album.trim().is_empty());
        let track_info = div()
            .flex_1()
            .min_w(px(0.))
            .flex()
            .flex_col()
            .justify_center()
            .gap(px(10.))
            .child(
                div()
                    .text_size(px(14.))
                    .text_color(rgb(0xc5c5c5))
                    .child(album.unwrap_or_else(|| "NOW PLAYING".into())),
            )
            .child(
                div()
                    .text_size(px(52.))
                    .font_weight(gpui::FontWeight::BOLD)
                    .child(title),
            )
            .child(
                div()
                    .text_size(px(30.))
                    .text_color(rgb(0xe2e2e2))
                    .child(artist),
            );
        spotify_view = spotify_view.child(
            div()
                .flex_none()
                .h(px(400.))
                .mt(px(64.))
                .flex()
                .items_center()
                .justify_center()
                .gap(px(72.))
                .pl(px(100.))
                .pr(px(56.))
                .child(album_art)
                .child(track_info),
        );
        let mut transport = Vec::new();
        let is_shuffle = spotify_status.is_some_and(|status| status.is_shuffle);
        let is_saved =
            spotify_status.is_some_and(|status| status.is_current_track_saved == Some(true));
        if use_spotify {
            let like_label = if is_saved { "♥" } else { "♡" };
            transport.push(("add", "⊕", "add"));
            transport.push(("shuffle", "⤨", "shuffle"));
            transport.push(("previous", "◀|", "prevTrack"));
            transport.push(("toggle", if playing { "Ⅱ" } else { "▶" }, "togglePlay"));
            transport.push(("next", "|▶", "nextTrack"));
            transport.push(("like", like_label, "like"));
            transport.push(("lyrics", "♫", "lyrics"));
        } else {
            transport.push(("previous", "◀|", "prevTrack"));
            transport.push(("toggle", if playing { "Ⅱ" } else { "▶" }, "togglePlay"));
            transport.push(("next", "|▶", "nextTrack"));
        }
        let transport_controls = div()
            .flex()
            .items_center()
            .justify_center()
            .gap(px(if use_spotify { 90. } else { 56. }))
            .py(px(12.))
            .children(transport.into_iter().map(|(id, label, action)| {
                let is_play = id == "toggle";
                div()
                    .id(gpui::SharedString::from(format!("spotify-player-{id}")))
                    .cursor_pointer()
                    .text_size(px(if is_play { 34. } else { 26. }))
                    .text_color(rgb(if is_play {
                        0xffffff
                    } else if (action == "shuffle" && is_shuffle) || (action == "like" && is_saved)
                    {
                        0x1db954
                    } else {
                        0xeeeeee
                    }))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if use_spotify {
                            match action {
                                "shuffle" => this.send_spotify(spotify::Command::Shuffle, cx),
                                "like" => this.send_spotify(spotify::Command::Like, cx),
                                "lyrics" => this.send_spotify(spotify::Command::Lyrics, cx),
                                "add" => {
                                    this.spotify_playlists_visible = true;
                                    this.send_spotify(spotify::Command::Playlists(0), cx)
                                }
                                _ => this.send_spotify(spotify::Command::Transport(action), cx),
                            }
                        } else {
                            this.send_media(
                                match action {
                                    "prevTrack" => media::Command::Previous,
                                    "nextTrack" => media::Command::Next,
                                    _ => media::Command::Toggle,
                                },
                                cx,
                            )
                        }
                    }))
                    .child(label)
            }));
        let volume = if use_spotify {
            spotify_status.and_then(|status| status.current_volume_percent)
        } else {
            system_track.and_then(|media| media.volume)
        };
        let volume_control = div()
            .w(px(180.))
            .flex()
            .items_center()
            .gap(px(10.))
            .when_some(volume, |control, volume| {
                control
                    .child("🔊")
                    .child(div().w(px(140.)).child(interactive_slider(
                        "spotify-volume",
                        volume as f32 / 100.0,
                        slider_preview(self.slider_value, "spotify-volume"),
                        0xeeeeee,
                        cx,
                        move |this, ratio, cx| {
                            if use_spotify {
                                this.send_spotify(
                                    spotify::Command::Volume(
                                        (ratio * 100.0).round().clamp(0.0, 100.0) as u8,
                                    ),
                                    cx,
                                )
                            } else {
                                this.send_media(
                                    media::Command::Volume(
                                        (ratio * 100.0).round().clamp(0.0, 100.0) as u8,
                                    ),
                                    cx,
                                )
                            }
                        },
                    )))
            });
        let player_controls = div()
            .w_full()
            .flex()
            .items_center()
            .justify_between()
            .px(px(42.))
            .child(div().w(px(180.)))
            .child(transport_controls)
            .child(volume_control);
        spotify_view = spotify_view.child(
            div()
                .w_full()
                .mt(px(17.))
                .p(px(20.))
                .pt(px(31.))
                .pb(px(29.))
                .flex()
                .flex_col()
                .gap(px(10.))
                .bg(media_controls_overlay)
                .when_some(
                    if use_spotify {
                        spotify_status.and_then(|status| status.progress_ms.zip(status.duration_ms))
                    } else {
                        system_track.and_then(|media| {
                            Some((media.progress_ms? as u64, media.duration_ms? as u64))
                                .filter(|(_, end)| *end > 0)
                        })
                    },
                    |footer, (position, duration)| {
                        let ratio = (position as f32 / duration.max(1) as f32).clamp(0., 1.);
                        let clock = |ms: u64| format!("{}:{:02}", ms / 60_000, (ms / 1000) % 60);
                        let progress = interactive_slider(
                            "spotify-seek",
                            ratio,
                            slider_preview(self.slider_value, "spotify-seek"),
                            0xeeeeee,
                            cx,
                            move |this, ratio, cx| {
                                if use_spotify {
                                    this.send_spotify(
                                        spotify::Command::Seek(
                                            (duration as f32 * ratio).round() as u64
                                        ),
                                        cx,
                                    )
                                } else {
                                    this.send_media(
                                        media::Command::Seek(
                                            (duration as f32 * ratio).round() as i64
                                        ),
                                        cx,
                                    )
                                }
                            },
                        );
                        footer.child(
                            div()
                                .flex()
                                .flex_col()
                                .gap(px(6.))
                                .px(px(64.))
                                .child(progress)
                                .child(
                                    div()
                                        .flex()
                                        .justify_between()
                                        .text_size(px(12.))
                                        .text_color(rgb(0xc5c5c5))
                                        .child(clock(position))
                                        .child(clock(duration)),
                                ),
                        )
                    },
                )
                .child(player_controls),
        );
        if self.spotify_signing_in {
            spotify_view = spotify_view.child("Finish signing in in your browser…");
        }
        if let Some(queue) = &self.spotify_queue {
            spotify_view = spotify_view.child(div().text_size(px(20.)).child("Up next"));
            spotify_view = spotify_view.child(
                div()
                    .id("spotify-queue-hide")
                    .cursor_pointer()
                    .p(px(8.))
                    .bg(rgb(0x303a4a))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.spotify_queue = None;
                        cx.notify();
                    }))
                    .child("Hide queue"),
            );
            if let Some(message) = &queue.message {
                spotify_view = spotify_view.child(message.clone());
            }
            if queue.up_next.is_empty() {
                spotify_view = spotify_view.child("No upcoming tracks.");
            }
            for (index, track) in queue.up_next.iter().enumerate() {
                let absolute = queue.offset as usize + index;
                let offset = queue.offset;
                let track_id = track.item_id.clone();
                let mut row = div().flex().gap(px(8.)).items_center();
                let label = format!(
                    "{} · {}",
                    track.track_name,
                    track.artist_name.as_deref().unwrap_or("")
                );
                let mut title = div()
                    .id(gpui::SharedString::from(format!(
                        "spotify-queue-track-{index}"
                    )))
                    .flex_1()
                    .min_w(px(0.))
                    .p(px(8.))
                    .rounded(px(8.))
                    .bg(rgb(0x29292d))
                    .child(
                        div()
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .text_ellipsis()
                            .child(label),
                    );
                if queue.editable {
                    let id = track_id.clone();
                    title = title
                        .cursor_pointer()
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.send_spotify(
                                spotify::Command::QueuePlay(absolute, id.clone(), offset),
                                cx,
                            )
                        }));
                }
                row = row.child(title);
                if queue.editable {
                    let id = track_id.clone();
                    row = row.child(
                        div()
                            .id(gpui::SharedString::from(format!(
                                "spotify-queue-remove-{index}"
                            )))
                            .cursor_pointer()
                            .p(px(8.))
                            .bg(rgb(0x303a4a))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.send_spotify(
                                    spotify::Command::QueueRemove(absolute, id.clone(), offset),
                                    cx,
                                )
                            }))
                            .child("Remove"),
                    );
                    if absolute > 0 {
                        let id = track_id.clone();
                        row = row.child(
                            div()
                                .id(gpui::SharedString::from(format!(
                                    "spotify-queue-up-{index}"
                                )))
                                .cursor_pointer()
                                .p(px(8.))
                                .bg(rgb(0x303a4a))
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.send_spotify(
                                        spotify::Command::QueueMove(
                                            absolute,
                                            absolute - 1,
                                            id.clone(),
                                            offset,
                                        ),
                                        cx,
                                    )
                                }))
                                .child("↑"),
                        );
                    }
                    if absolute + 1 < queue.total as usize {
                        let id = track_id;
                        row = row.child(
                            div()
                                .id(gpui::SharedString::from(format!(
                                    "spotify-queue-down-{index}"
                                )))
                                .cursor_pointer()
                                .p(px(8.))
                                .bg(rgb(0x303a4a))
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.send_spotify(
                                        spotify::Command::QueueMove(
                                            absolute,
                                            absolute + 1,
                                            id.clone(),
                                            offset,
                                        ),
                                        cx,
                                    )
                                }))
                                .child("↓"),
                        );
                    }
                }
                spotify_view = spotify_view.child(row);
            }
            let mut pages = div().flex().gap(px(12.)).items_center();
            if queue.offset > 0 {
                let previous = queue.offset.saturating_sub(50);
                pages = pages.child(
                    div()
                        .id("spotify-queue-previous")
                        .cursor_pointer()
                        .p(px(8.))
                        .bg(rgb(0x303a4a))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.send_spotify(spotify::Command::Queue(previous), cx)
                        }))
                        .child("Previous"),
                );
            }
            pages = pages.child(format!(
                "{} of {}",
                queue.offset.saturating_add(queue.up_next.len() as u32),
                queue.total
            ));
            if queue.offset.saturating_add(queue.up_next.len() as u32) < queue.total
                && !queue.up_next.is_empty()
            {
                let next = queue.offset.saturating_add(queue.up_next.len() as u32);
                pages = pages.child(
                    div()
                        .id("spotify-queue-next")
                        .cursor_pointer()
                        .p(px(8.))
                        .bg(rgb(0x303a4a))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.send_spotify(spotify::Command::Queue(next), cx)
                        }))
                        .child("Next"),
                );
            }
            spotify_view = spotify_view.child(pages);
        }
        if let Some(lyrics) = &self.spotify_lyrics {
            spotify_view = spotify_view.child(div().text_size(px(20.)).child("Lyrics"));
            if !lyrics.available {
                spotify_view = spotify_view.child("Lyrics are unavailable for this track.");
            }
            for (index, line) in lyrics.lines.iter().enumerate() {
                let next_start = lyrics
                    .lines
                    .get(index + 1)
                    .map(|next| next.start_time_ms)
                    .unwrap_or(u64::MAX);
                let active = self
                    .spotify_status
                    .as_ref()
                    .and_then(|status| status.progress_ms)
                    .is_some_and(|position| {
                        position >= line.start_time_ms && position < next_start
                    });
                spotify_view = spotify_view.child(
                    div()
                        .p(px(6.))
                        .text_size(px(if active { 18. } else { 15. }))
                        .text_color(rgb(if active { 0xffffff } else { 0x9da2ab }))
                        .child(line.words.clone()),
                );
            }
        }
        if let Some(playlists) = self
            .spotify_playlists
            .as_ref()
            .filter(|_| self.spotify_playlists_visible)
        {
            spotify_view = spotify_view.child(div().text_size(px(20.)).child("Playlists"));
            if let Some(input) = &self.spotify_playlist_name {
                spotify_view = spotify_view.child(
                    div()
                        .flex()
                        .gap(px(10.))
                        .items_center()
                        .child(div().flex_1().min_w(px(0.)).child(input.clone()))
                        .child(
                            div()
                                .id("spotify-create-playlist")
                                .cursor_pointer()
                                .px(px(14.))
                                .py(px(10.))
                                .rounded(px(8.))
                                .bg(rgb(0x303a4a))
                                .on_click(
                                    cx.listener(|this, _, _, cx| this.create_spotify_playlist(cx)),
                                )
                                .child(if self.spotify_playlist_creating {
                                    "Creating…"
                                } else {
                                    "Create playlist"
                                }),
                        ),
                );
            }
            let cards = div().flex().flex_wrap().gap(px(16.)).children(
                playlists.items.iter().enumerate().map(|(index, playlist)| {
                    let id = playlist.uri.clone();
                    let playlist_id = playlist.id.clone();
                    let add_playlist_id = playlist.id.clone();
                    let image_url = playlist.image_url.clone();
                    let pinned = self
                        .preferences
                        .pinned_playlists
                        .iter()
                        .any(|item| item == &playlist.id);
                    let art = image_url
                        .as_ref()
                        .and_then(|url| self.spotify_playlist_art.get(url))
                        .cloned();
                    let has_art = art.is_some();
                    let mut card = div()
                        .id(gpui::SharedString::from(format!(
                            "spotify-playlist-{index}"
                        )))
                        .w(px(196.))
                        .flex_none()
                        .cursor_pointer()
                        .p(px(12.))
                        .rounded(px(12.))
                        .bg(rgb(0x202126))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.send_spotify(spotify::Command::PlayPlaylist(id.clone()), cx)
                        }))
                        .child(
                            div()
                                .size(px(172.))
                                .rounded(px(8.))
                                .bg(rgb(0x303a4a))
                                .flex()
                                .items_center()
                                .justify_center()
                                .when_some(art, |frame, art| {
                                    frame.child(
                                        gpui::img(art)
                                            .size(px(172.))
                                            .rounded(px(8.))
                                            .object_fit(gpui::ObjectFit::Cover),
                                    )
                                })
                                .when(!has_art, |frame| {
                                    frame.child(div().text_size(px(44.)).child("♪"))
                                }),
                        )
                        .child(
                            div()
                                .mt(px(10.))
                                .overflow_hidden()
                                .whitespace_nowrap()
                                .text_ellipsis()
                                .text_size(px(15.))
                                .child(playlist.name.clone()),
                        )
                        .child(
                            div()
                                .mt(px(3.))
                                .text_size(px(12.))
                                .text_color(rgb(0xa9adb7))
                                .child(format!(
                                    "{} · {} tracks",
                                    playlist.owner_name.as_deref().unwrap_or("Spotify"),
                                    playlist.track_count
                                )),
                        )
                        .child(
                            div()
                                .id(gpui::SharedString::from(format!("spotify-pin-{index}")))
                                .mt(px(6.))
                                .cursor_pointer()
                                .text_color(rgb(if pinned { 0xf3d37a } else { 0xc5c8ce }))
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.save_setting(
                                        settings::Change::PinPlaylist {
                                            id: playlist_id.clone(),
                                            pinned: !pinned,
                                        },
                                        cx,
                                    );
                                    cx.stop_propagation();
                                }))
                                .child(if pinned {
                                    "★ Pinned"
                                } else {
                                    "☆ Pin playlist"
                                }),
                        );
                    if self
                        .spotify_status
                        .as_ref()
                        .is_some_and(|status| status.current_item_id.is_some())
                    {
                        card = card.child(
                            div()
                                .id(gpui::SharedString::from(format!(
                                    "spotify-add-current-{index}"
                                )))
                                .mt(px(4.))
                                .cursor_pointer()
                                .text_color(rgb(0x72d99a))
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.send_spotify(
                                        spotify::Command::AddCurrentToPlaylist(
                                            add_playlist_id.clone(),
                                        ),
                                        cx,
                                    );
                                    cx.stop_propagation();
                                }))
                                .child("Add current track"),
                        );
                    }
                    card
                }),
            );
            spotify_view = spotify_view.child(cards);
            let mut pages = div().flex().gap(px(12.)).items_center();
            if playlists.offset > 0 {
                let previous = playlists.offset.saturating_sub(50);
                pages = pages.child(
                    div()
                        .id("spotify-playlists-previous")
                        .cursor_pointer()
                        .p(px(8.))
                        .rounded(px(8.))
                        .bg(rgb(0x303a4a))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.send_spotify(spotify::Command::Playlists(previous), cx)
                        }))
                        .child("Previous"),
                );
            }
            pages = pages.child(format!(
                "{}–{} of {}",
                playlists
                    .offset
                    .saturating_add(u32::from(!playlists.items.is_empty())),
                playlists
                    .offset
                    .saturating_add(playlists.items.len() as u32),
                playlists.total
            ));
            if let Some(next) = playlists.next_offset {
                pages = pages.child(
                    div()
                        .id("spotify-playlists-next")
                        .cursor_pointer()
                        .p(px(8.))
                        .rounded(px(8.))
                        .bg(rgb(0x303a4a))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.send_spotify(spotify::Command::Playlists(next), cx)
                        }))
                        .child("Next"),
                );
            }
            spotify_view = spotify_view.child(pages);
        }
        if !self.spotify_message.is_empty() {
            spotify_view = spotify_view.child(self.spotify_message.clone());
        }

        let settings_light = match self.preferences.settings_theme.as_str() {
            "light" => true,
            "dark" => false,
            _ => matches!(
                window.appearance(),
                WindowAppearance::Light | WindowAppearance::VibrantLight
            ),
        };
        let mut settings_view = div()
            .id("settings-content")
            .flex_1()
            .min_w(px(0.))
            .h_full()
            .p(px(48.))
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .gap(px(14.))
            .bg(rgb(if settings_light { 0xf3f5f8 } else { 0x101116 }))
            .text_color(rgb(if settings_light { 0x202731 } else { 0xf5f5f7 }));
        let mut settings_nav = div().flex().flex_col().gap(px(8.));
        for (id, label) in [
            ("general", "General"),
            ("appearance", "Appearance"),
            ("performance", "Performance"),
            ("ai-status", "AI status"),
            ("home", "Home"),
            ("apps", "Apps"),
            ("updates", "Updates"),
            ("spotify", "Spotify"),
            ("youtube-music", "YouTube Music"),
            ("teams", "Microsoft Teams"),
            ("scenes", "Scenes"),
        ] {
            let selected = self.settings_section == id;
            let mut tab = div()
                .id(gpui::SharedString::from(format!("settings-section-{id}")))
                .w_full()
                .px(px(14.))
                .py(px(12.))
                .rounded(px(8.))
                .bg(rgb(if selected {
                    if settings_light {
                        0xdce4ee
                    } else {
                        0x25262c
                    }
                } else if settings_light {
                    0xe8ecf2
                } else {
                    0x171a22
                }))
                .text_color(rgb(if settings_light { 0x19212b } else { 0xf5f5f7 }))
                .child(
                    gpui::img(nav_app_icon(
                        match id {
                            "general" => "gear",
                            "appearance" => "appearance",
                            "performance" => "performance",
                            "ai-status" => "aiStatus",
                            "home" => "clock",
                            "apps" => "apps",
                            "updates" => "updates",
                            "spotify" => "spotify",
                            "youtube-music" => "youtubeMusic",
                            "teams" => "teams",
                            "scenes" => "game-controller",
                            _ => "media",
                        },
                        0xe3e5e9,
                        true,
                    ))
                    .size(px(18.))
                    .flex_none(),
                )
                .child(label);
            if !selected {
                let section = id.to_string();
                tab = tab
                    .cursor_pointer()
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.settings_section = section.clone();
                        cx.notify();
                    }));
            }
            settings_nav = settings_nav.child(tab);
        }
        settings_view = settings_view.child(
            div()
                .text_size(px(24.))
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .child(match self.settings_section.as_str() {
                    "appearance" => "Appearance",
                    "performance" => "Performance",
                    "home" => "Home",
                    "scenes" => "Scenes",
                    "teams" => "Microsoft Teams",
                    "youtube-music" => "YouTube Music",
                    "spotify" => "Spotify",
                    "ai-status" => "AI status",
                    "apps" => "Apps",
                    "updates" => "Updates",
                    _ => "General",
                }),
        );
        if self.settings_section == "general" {
            let dark = !settings_light;
            let mut card = div()
                .w_full()
                .rounded(px(10.))
                .overflow_hidden()
                .border_1()
                .border_color(rgb(if dark { 0x2b2c33 } else { 0xd9dde4 }))
                .bg(rgb(if dark { 0x15161b } else { 0xffffff }));
            let mut rows = Vec::new();
            let mut start = settings_option_row(
                settings_light,
                "start-with-sign-in",
                "Start when this computer starts",
                "Launch AstroDeck in the background after you sign in.",
                self.autostart_enabled == Some(true),
                ready && self.autostart_enabled.is_some(),
            );
            if ready {
                if let Some(enabled) = self.autostart_enabled {
                    start = start.cursor_pointer().on_click(
                        cx.listener(move |this, _, _, cx| this.set_autostart(!enabled, cx)),
                    );
                }
            }
            rows.push(start);
            if cfg!(windows) {
                let enabled = self.preferences.start_minimized;
                let row = settings_option_row(settings_light, "start-minimized", "Start minimized in the tray", "Stay in the tray until you open AstroDeck yourself. Turn this off to restore the last position, size, and mode when VS Code, Cursor, Teams, Spotify, or a local media player opens.", enabled, ready);
                rows.push(
                    row.cursor_pointer()
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.save_setting(settings::Change::StartMinimized(!enabled), cx)
                        })),
                );
            }
            if cfg!(windows) && self.tray_available {
                let enabled = self.preferences.hide_taskbar_icon;
                let row = settings_option_row(
                    settings_light,
                    "hide-taskbar",
                    "Hide the taskbar icon",
                    "Keep AstroDeck off the Windows taskbar while the window is open. The tray icon still shows the window, hides it, and quits the app.",
                    enabled,
                    ready,
                );
                rows.push(
                    row.cursor_pointer()
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.save_setting(settings::Change::HideTaskbar(!enabled), cx)
                        })),
                );
            }
            let enabled = self.preferences.start_fullscreen;
            let row = settings_option_row(
                settings_light,
                "start-fullscreen",
                "Fullscreen mode",
                "Fill this display with no window chrome. The app also starts in the mode selected here. F11 also toggles this. Press F11 or Esc to leave fullscreen.",
                enabled,
                ready,
            );
            rows.push(
                row.cursor_pointer()
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.save_setting(settings::Change::StartFullscreen(!enabled), cx)
                    })),
            );
            let enabled = self.preferences.show_settings_terminal;
            let row = settings_option_row(
                settings_light,
                "show-settings-terminal",
                "Show activity terminal in Settings",
                "Show the activity log under Settings. Off by default in the installed app.",
                enabled,
                ready,
            );
            rows.push(
                row.cursor_pointer()
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.save_setting(settings::Change::ShowSettingsTerminal(!enabled), cx)
                    })),
            );
            for (index, row) in rows.into_iter().enumerate() {
                if index > 0 {
                    card = card.child(div().w_full().h(px(1.)).bg(rgb(if dark {
                        0x2b2c33
                    } else {
                        0xe5e7eb
                    })));
                }
                card = card.child(row);
            }
            settings_view = settings_view.child(card);
        }
        if self.settings_section == "appearance" {
            settings_view = settings_view
                .child(div().text_size(px(18.)).child("Appearance"))
                .child(
                    div()
                        .text_size(px(14.))
                        .text_color(rgb(if settings_light { 0x566170 } else { 0xbec2ca }))
                        .child("Choose System, Light, or Dark for the Settings page."),
                );
            let mut theme_choices = div().flex().gap(px(8.));
            for (id, label) in [("system", "System"), ("light", "Light"), ("dark", "Dark")] {
                let selected = self.preferences.settings_theme == id;
                theme_choices = theme_choices.child(setting_button(
                    cx,
                    settings_light,
                    format!("settings-theme-{id}"),
                    format!("{label}{}", if selected { " ✓" } else { "" }),
                    settings::Change::SettingsTheme(id.to_string()),
                    ready,
                ));
            }
            settings_view = settings_view.child(theme_choices);
            let backdrop_enabled = self.preferences.controls_backdrop;
            settings_view = settings_view
            .child(div().text_size(px(18.)).child("Media controls appearance"))
            .child(
                div()
                    .text_color(rgb(if settings_light { 0x566170 } else { 0xbec2ca }))
                    .child(
                        "Add a tint behind playback controls while letting the scene show through.",
                    ),
            )
            .child(setting_button(
                cx,
                settings_light,
                "controls-backdrop",
                format!(
                    "Control backdrop: {}",
                    if backdrop_enabled { "On" } else { "Off" }
                ),
                settings::Change::ControlsBackdrop(!backdrop_enabled),
                ready,
            ))
            .child(
                div()
                    .text_color(rgb(if settings_light { 0x566170 } else { 0xbec2ca }))
                    .child(format!(
                        "Background transparency: {}%",
                        self.preferences.controls_transparency.min(100)
                    )),
            )
            .child(interactive_slider(
                "controls-transparency",
                self.preferences.controls_transparency.min(100) as f32 / 100.0,
                slider_preview(self.slider_value, "controls-transparency"),
                0x8ec5ff,
                cx,
                |this, ratio, cx| {
                    this.save_setting(
                        settings::Change::ControlsTransparency(
                            (ratio * 100.0).round().clamp(0.0, 100.0) as u8,
                        ),
                        cx,
                    );
                },
            ));
            let mut overlay_colors = div().flex().flex_wrap().gap(px(8.));
            for (id, label, color) in [
                ("black", "Black", "#000000"),
                ("navy", "Navy", "#162333"),
                ("plum", "Plum", "#321c3d"),
            ] {
                let selected = self
                    .preferences
                    .controls_overlay_color
                    .eq_ignore_ascii_case(color);
                overlay_colors = overlay_colors.child(setting_button(
                    cx,
                    settings_light,
                    format!("controls-overlay-{id}"),
                    format!("{label}{}", if selected { " ✓" } else { "" }),
                    settings::Change::ControlsOverlayColor(color.into()),
                    ready,
                ));
            }
            settings_view = settings_view.child(overlay_colors);
            settings_view = settings_view.child(
                div()
                    .text_color(rgb(if settings_light { 0x566170 } else { 0xbec2ca }))
                    .child("Custom control tint (#RRGGBB)"),
            );
            if let Some(input) = &self.controls_overlay_color_input {
                settings_view = settings_view.child(
                    div()
                        .flex()
                        .gap(px(10.))
                        .items_center()
                        .child(div().flex_1().min_w(px(0.)).child(input.clone()))
                        .child(
                            div()
                                .id("save-controls-overlay-color")
                                .cursor_pointer()
                                .px(px(14.))
                                .py(px(10.))
                                .rounded(px(8.))
                                .bg(rgb(if settings_light { 0xdce4ee } else { 0x303a4a }))
                                .text_color(rgb(if settings_light { 0x19212b } else { 0xf5f5f7 }))
                                .on_click(cx.listener(|this, _, _, cx| {
                                    if let Some(input) = &this.controls_overlay_color_input {
                                        this.save_setting(
                                            settings::Change::ControlsOverlayColor(
                                                input.read(cx).text(),
                                            ),
                                            cx,
                                        );
                                    }
                                }))
                                .child("Save tint"),
                        ),
                );
            }
        }
        if self.settings_section == "home" {
            settings_view = settings_view
                .child(div().text_size(px(18.)).child("Home"))
                .child(
                    div()
                        .text_size(px(14.))
                        .text_color(rgb(if settings_light { 0x566170 } else { 0xbec2ca }))
                        .child("Weather location (blank uses device location)"),
                );
            if let Some(input) = &self.location_input {
                settings_view = settings_view
                    .child(
                        div()
                            .flex()
                            .gap(px(10.))
                            .items_center()
                            .child(div().flex_1().min_w(px(0.)).child(input.clone()))
                            .child(
                                div()
                                    .id("save-location")
                                    .cursor_pointer()
                                    .px(px(14.))
                                    .py(px(10.))
                                    .rounded(px(8.))
                                    .bg(rgb(if settings_light { 0xdce4ee } else { 0x303a4a }))
                                    .text_color(rgb(if settings_light {
                                        0x19212b
                                    } else {
                                        0xf5f5f7
                                    }))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.search_location(cx);
                                    }))
                                    .child(if self.location_lookup.is_some() {
                                        "Searching…"
                                    } else {
                                        "Search places"
                                    }),
                            ),
                    )
                    .child(
                        div()
                            .id("use-automatic-location")
                            .cursor_pointer()
                            .px(px(14.))
                            .py(px(10.))
                            .rounded(px(8.))
                            .bg(rgb(if settings_light { 0xdce4ee } else { 0x303a4a }))
                            .text_color(rgb(if settings_light { 0x19212b } else { 0xf5f5f7 }))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.location_matches.clear();
                                this.location_status = "Using device location".into();
                                if let Some(input) = &this.location_input {
                                    input.update(cx, |input, cx| input.clear(cx));
                                }
                                this.save_setting(
                                    settings::Change::ClockLocation(String::new()),
                                    cx,
                                );
                            }))
                            .child("Use device location"),
                    );
            }
            if !self.location_status.is_empty() {
                settings_view = settings_view.child(
                    div()
                        .text_color(rgb(if settings_light { 0x566170 } else { 0xbec2ca }))
                        .child(self.location_status.clone()),
                );
            }
            for (index, place) in self.location_matches.iter().cloned().enumerate() {
                let label = place.display_name();
                settings_view = settings_view.child(
                    div()
                        .id(gpui::SharedString::from(format!("location-match-{index}")))
                        .cursor_pointer()
                        .px(px(14.))
                        .py(px(10.))
                        .rounded(px(8.))
                        .bg(rgb(if settings_light { 0xdce4ee } else { 0x303a4a }))
                        .text_color(rgb(if settings_light { 0x19212b } else { 0xf5f5f7 }))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.choose_location(place.clone(), cx);
                        }))
                        .child(label),
                );
            }
            settings_view = settings_view
                .child(setting_button(
                    cx,
                    settings_light,
                    "temperature-unit",
                    format!(
                        "Temperature: {}",
                        if temp_unit == "fahrenheit" {
                            "°F"
                        } else {
                            "°C"
                        }
                    ),
                    settings::Change::TemperatureUnit(if temp_unit == "fahrenheit" {
                        "celsius"
                    } else {
                        "fahrenheit"
                    }),
                    ready,
                ))
                .child(div().child("Clock color"))
                .child(
                    div()
                        .flex()
                        .gap(px(10.))
                        .child(setting_button(
                            cx,
                            settings_light,
                            "color-gold",
                            "Gold".into(),
                            settings::Change::ClockColor("#f3d37a".into()),
                            ready,
                        ))
                        .child(setting_button(
                            cx,
                            settings_light,
                            "color-white",
                            "White".into(),
                            settings::Change::ClockColor("#ffffff".into()),
                            ready,
                        ))
                        .child(setting_button(
                            cx,
                            settings_light,
                            "color-blue",
                            "Blue".into(),
                            settings::Change::ClockColor("#8ec5ff".into()),
                            ready,
                        )),
                )
                .child(
                    div()
                        .text_color(rgb(if settings_light { 0x566170 } else { 0xbec2ca }))
                        .child("Custom clock color (#RRGGBB)"),
                );
            if let Some(input) = &self.clock_color_input {
                settings_view = settings_view.child(
                    div()
                        .flex()
                        .gap(px(10.))
                        .items_center()
                        .child(div().flex_1().min_w(px(0.)).child(input.clone()))
                        .child(
                            div()
                                .id("save-clock-color")
                                .cursor_pointer()
                                .px(px(14.))
                                .py(px(10.))
                                .rounded(px(8.))
                                .bg(rgb(if settings_light { 0xdce4ee } else { 0x303a4a }))
                                .text_color(rgb(if settings_light { 0x19212b } else { 0xf5f5f7 }))
                                .on_click(cx.listener(|this, _, _, cx| {
                                    if let Some(input) = &this.clock_color_input {
                                        this.save_setting(
                                            settings::Change::ClockColor(input.read(cx).text()),
                                            cx,
                                        );
                                    }
                                }))
                                .child("Save clock color"),
                        ),
                );
            }
            settings_view = settings_view.child(setting_button(
                cx,
                settings_light,
                "clock-border",
                format!(
                    "Clock digit outline: {}",
                    if self.preferences.clock_digit_border {
                        "On"
                    } else {
                        "Off"
                    }
                ),
                settings::Change::ClockBorder(!self.preferences.clock_digit_border),
                ready,
            ));
            settings_view = settings_view.child(
                div()
                    .text_color(rgb(if settings_light { 0x566170 } else { 0xbec2ca }))
                    .child("Clock outline width"),
            );
            settings_view = settings_view.child(div().flex().gap(px(10.)).children(
                [2u8, 4, 6, 8].into_iter().map(|width| {
                    setting_button(
                        cx,
                        settings_light,
                        match width {
                            2 => "clock-outline-width-2",
                            4 => "clock-outline-width-4",
                            6 => "clock-outline-width-6",
                            _ => "clock-outline-width-8",
                        },
                        format!("{width}px"),
                        settings::Change::ClockBorderWidth(width),
                        ready,
                    )
                }),
            ));
            settings_view = settings_view.child(
                div()
                    .text_color(rgb(if settings_light { 0x566170 } else { 0xbec2ca }))
                    .child("Clock outline color (#RRGGBB)"),
            );
            if let Some(input) = &self.clock_border_color_input {
                settings_view = settings_view.child(
                    div()
                        .flex()
                        .gap(px(10.))
                        .items_center()
                        .child(div().flex_1().min_w(px(0.)).child(input.clone()))
                        .child(
                            div()
                                .id("save-clock-outline-color")
                                .cursor_pointer()
                                .px(px(14.))
                                .py(px(10.))
                                .rounded(px(8.))
                                .bg(rgb(if settings_light { 0xdce4ee } else { 0x303a4a }))
                                .text_color(rgb(if settings_light { 0x19212b } else { 0xf5f5f7 }))
                                .on_click(cx.listener(|this, _, _, cx| {
                                    if let Some(input) = &this.clock_border_color_input {
                                        this.save_setting(
                                            settings::Change::ClockBorderColor(
                                                input.read(cx).text(),
                                            ),
                                            cx,
                                        );
                                    }
                                }))
                                .child("Save outline color"),
                        ),
                );
            }
            settings_view = settings_view
                .child(setting_button(
                    cx,
                    settings_light,
                    "weather-card",
                    format!(
                        "Weather card: {}",
                        if self.preferences.clock_weather_card {
                            "On"
                        } else {
                            "Off"
                        }
                    ),
                    settings::Change::WeatherCard(!self.preferences.clock_weather_card),
                    ready,
                ))
                .child(setting_button(
                    cx,
                    settings_light,
                    "custom-clock-background",
                    format!(
                        "Custom clock background: {}",
                        if self.preferences.clock_bg_color_custom {
                            "On"
                        } else {
                            "Off"
                        }
                    ),
                    settings::Change::ClockBackground(!self.preferences.clock_bg_color_custom),
                    ready,
                ));
            if let Some(input) = &self.clock_background_input {
                settings_view = settings_view.child(
                    div()
                        .flex()
                        .gap(px(10.))
                        .items_center()
                        .child(div().flex_1().min_w(px(0.)).child(input.clone()))
                        .child(
                            div()
                                .id("save-clock-background-color")
                                .cursor_pointer()
                                .px(px(14.))
                                .py(px(10.))
                                .rounded(px(8.))
                                .bg(rgb(if settings_light { 0xdce4ee } else { 0x303a4a }))
                                .text_color(rgb(if settings_light { 0x19212b } else { 0xf5f5f7 }))
                                .on_click(cx.listener(|this, _, _, cx| {
                                    if let Some(input) = &this.clock_background_input {
                                        this.save_setting(
                                            settings::Change::ClockBackgroundColor(
                                                input.read(cx).text(),
                                            ),
                                            cx,
                                        );
                                    }
                                }))
                                .child("Save clock background color"),
                        ),
                );
            }
            settings_view = settings_view.child(
                div()
                    .text_color(rgb(if settings_light { 0x566170 } else { 0xbec2ca }))
                    .child("Home weather card color (#RRGGBB)"),
            );
            if let Some(input) = &self.weather_card_color_input {
                settings_view = settings_view.child(
                    div()
                        .flex()
                        .gap(px(10.))
                        .items_center()
                        .child(div().flex_1().min_w(px(0.)).child(input.clone()))
                        .child(
                            div()
                                .id("save-weather-card-color")
                                .cursor_pointer()
                                .px(px(14.))
                                .py(px(10.))
                                .rounded(px(8.))
                                .bg(rgb(if settings_light { 0xdce4ee } else { 0x303a4a }))
                                .text_color(rgb(if settings_light { 0x19212b } else { 0xf5f5f7 }))
                                .on_click(cx.listener(|this, _, _, cx| {
                                    if let Some(input) = &this.weather_card_color_input {
                                        this.save_setting(
                                            settings::Change::WeatherCardColor(
                                                input.read(cx).text(),
                                            ),
                                            cx,
                                        );
                                    }
                                }))
                                .child("Save weather card color"),
                        ),
                );
            }
        }
        if self.settings_section == "performance" {
            settings_view = settings_view
            .child(div().text_size(px(18.)).child("System audio visualizer"))
            .child(div().text_color(rgb(if settings_light { 0x566170 } else { 0xbec2ca })).child(
                if audio_viz::supported() {
                    "When enabled, speaker audio drives the Home scene bars. Capture runs only on Home."
                } else {
                    "System audio capture is currently available on Windows."
                },
            ));
            if self.preferences.audio_visualizer {
                let status = audio_viz::status(true);
                let status_text = status.error.unwrap_or_else(|| {
                    if status.running {
                        "Audio capture is running".into()
                    } else if self.page == Page::Home {
                        "Waiting for system audio…".into()
                    } else {
                        "Capture starts when Home is open".into()
                    }
                });
                settings_view = settings_view.child(
                    div()
                        .text_color(rgb(if settings_light { 0x566170 } else { 0xbec2ca }))
                        .child(format!("Status: {status_text}")),
                );
            }
            settings_view = settings_view.child(setting_button(
                cx,
                settings_light,
                "audio-visualizer-toggle",
                format!(
                    "React to system audio: {}",
                    if self.preferences.audio_visualizer {
                        "On"
                    } else {
                        "Off"
                    }
                ),
                settings::Change::AudioVisualizer(!self.preferences.audio_visualizer),
                ready && audio_viz::supported(),
            ));
            settings_view = settings_view
            .child(div().text_size(px(18.)).child("Performance appearance"))
            .child(div().text_color(rgb(if settings_light { 0x566170 } else { 0xbec2ca })).child(
                "Choose a transparent panel over the scene background or a solid dark surface.",
            ))
            .child(setting_button(
                cx, settings_light,
                "performance-frosted",
                format!(
                    "Frosted performance panel: {}",
                    if self.preferences.performance_frosted {
                        "On"
                    } else {
                        "Off"
                    }
                ),
                settings::Change::PerformanceFrosted(!self.preferences.performance_frosted),
                ready,
            ));
        }
        if self.settings_section == "appearance" {
            settings_view = settings_view
            .child(div().text_size(px(18.)).child("Scene background"))
            .child(div().text_color(rgb(if settings_light { 0x566170 } else { 0xbec2ca })).child(
                "GPUI uses native gradients and textured color fields; Tauri's shader animation is not available here.",
            ));
            for (id, label) in [
                ("off", "Off"),
                ("mesh-gradient", "Mesh gradient"),
                ("aurora", "Aurora"),
                ("cosmos", "Cosmos"),
                ("horizon", "Horizon"),
            ] {
                let selected = self.preferences.scene_background == id;
                settings_view = settings_view.child(setting_button(
                    cx,
                    settings_light,
                    match id {
                        "off" => "background-off",
                        "mesh-gradient" => "background-mesh",
                        "aurora" => "background-aurora",
                        "cosmos" => "background-cosmos",
                        _ => "background-horizon",
                    },
                    if selected {
                        format!("{label} ✓")
                    } else {
                        label.into()
                    },
                    settings::Change::SceneBackground(id.into()),
                    ready,
                ));
            }
        }
        if self.settings_section == "scenes" {
            for plugin in &self.plugins {
                let enabled = !self
                    .preferences
                    .disabled_apps
                    .iter()
                    .any(|disabled| disabled == &plugin.id);
                settings_view = settings_view.child(setting_button(
                    cx,
                    settings_light,
                    format!("enable-plugin-{}", plugin.id),
                    format!("{}: {}", plugin.name, if enabled { "On" } else { "Off" }),
                    settings::Change::AppEnabled {
                        id: plugin.id.clone(),
                        enabled: !enabled,
                    },
                    ready,
                ));
            }
            settings_view = settings_view
                .child(div().text_size(px(18.)).child("Automatic scene switching"))
                .child(
                    div()
                        .text_color(rgb(if settings_light { 0x566170 } else { 0xbec2ca }))
                        .child("Choose which detected apps can switch AstroDeck scenes."),
                );
            let auto_switch_scenes = [
                ("teams", "Teams"),
                ("spotify", "Spotify"),
                ("media", "System media"),
                ("vscode", "VS Code"),
            ];
            for (id, label) in auto_switch_scenes {
                let enabled = self
                    .preferences
                    .auto_switch_scenes
                    .get(id)
                    .copied()
                    .unwrap_or(true);
                settings_view = settings_view.child(setting_button(
                    cx,
                    settings_light,
                    &format!("auto-switch-{id}"),
                    format!("{label}: {}", if enabled { "On" } else { "Off" }),
                    settings::Change::AutoSwitchScene {
                        id: id.to_string(),
                        enabled: !enabled,
                    },
                    ready,
                ));
            }
            for plugin in self
                .plugins
                .iter()
                .filter(|plugin| plugin.triggers.has_rules())
            {
                let enabled = self
                    .preferences
                    .auto_switch_scenes
                    .get(&plugin.id)
                    .copied()
                    .unwrap_or(true);
                settings_view = settings_view.child(setting_button(
                    cx,
                    settings_light,
                    &format!("auto-switch-{}", plugin.id),
                    format!("{}: {}", plugin.name, if enabled { "On" } else { "Off" }),
                    settings::Change::AutoSwitchScene {
                        id: plugin.id.clone(),
                        enabled: !enabled,
                    },
                    ready,
                ));
            }
        }
        if self.settings_section == "teams" {
            settings_view = settings_view
                .child(div().text_size(px(18.)).child("Microsoft Teams"))
                .child(
                    div()
                        .text_color(rgb(if settings_light { 0x566170 } else { 0xbec2ca }))
                        .child(self.teams_setup_status.message.clone()),
                );
            if let Some(path) = &self.teams_setup_status.path {
                settings_view = settings_view.child(
                    div()
                        .text_size(px(12.))
                        .text_color(rgb(if settings_light { 0x657080 } else { 0x9298a4 }))
                        .child(path.clone()),
                );
            }
            if self.teams_setup_status.supported {
                settings_view = settings_view.child(
                    div()
                        .id("enable-teams-integration")
                        .px(px(14.))
                        .py(px(10.))
                        .rounded(px(8.))
                        .bg(rgb(if settings_light { 0xdce4ee } else { 0x303a4a }))
                        .text_color(rgb(if settings_light { 0x19212b } else { 0xf5f5f7 }))
                        .when(self.teams_setup_result.is_none(), |button| {
                            button
                                .cursor_pointer()
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.setup_teams(cx);
                                }))
                        })
                        .child(if self.teams_setup_status.configured {
                            "Teams integration enabled"
                        } else if self.teams_setup_result.is_some() {
                            "Enabling Teams integration…"
                        } else {
                            "Enable Teams integration"
                        }),
                );
            }
        }
        if self.settings_section == "youtube-music" {
            settings_view = settings_view
                .child(div().text_size(px(18.)).child("YouTube Music guest account"))
                .child(
                    div()
                        .text_color(rgb(if settings_light { 0x566170 } else { 0xbec2ca }))
                        .child("Search and play without Google sign-in. Saved songs and playlists stay in the local guest profile."),
                );
            let status = self.youtube_status.as_ref();
            settings_view =
                settings_view.child(if status.is_some_and(|status| status.has_active_device) {
                    format!(
                        "Playing {}",
                        status
                            .and_then(|status| status.current_track_name.as_deref())
                            .unwrap_or("YouTube Music")
                    )
                } else {
                    "Ready — open YouTube Music to search and play.".into()
                });
            let saved_count = self
                .youtube_library
                .as_ref()
                .map_or(0, |library| library.saved_tracks.len());
            let playlist_count = self
                .youtube_library
                .as_ref()
                .map_or(0, |library| library.playlists.len());
            settings_view = settings_view
                .child(format!(
                    "Local profile: {saved_count} saved songs · {playlist_count} playlists"
                ))
                .child(
                    div()
                        .id("youtube-refresh-library-settings")
                        .cursor_pointer()
                        .px(px(14.))
                        .py(px(10.))
                        .rounded(px(8.))
                        .bg(rgb(if settings_light { 0xdce4ee } else { 0x303a4a }))
                        .text_color(rgb(if settings_light { 0x19212b } else { 0xf5f5f7 }))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.send_youtube(youtube::Command::RefreshLibrary, cx);
                        }))
                        .child("Refresh local profile"),
                );
            settings_view = settings_view
                .child(
                    div()
                        .mt(px(16.))
                        .text_size(px(18.))
                        .child("YouTube lyrics providers"),
                )
                .child("GPUI searches synced lyrics in this order.");
            for (index, provider) in self.youtube_lyrics_provider_order.iter().enumerate() {
                let label = match provider.as_str() {
                    "lrclib" => "LRCLIB",
                    "musixmatch" => "Musixmatch",
                    "kugou" => "Kugou",
                    "netease" => "NetEase",
                    _ => "Unknown provider",
                };
                let current = self.youtube_lyrics_provider_order.clone();
                let mut row = div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .child(div().w(px(24.)).child(format!("{}.", index + 1)))
                    .child(div().flex_1().child(label));
                if index > 0 {
                    row = row.child(
                        div()
                            .id(gpui::SharedString::from(format!(
                                "lyrics-provider-up-{index}"
                            )))
                            .cursor_pointer()
                            .px(px(8.))
                            .py(px(4.))
                            .rounded(px(5.))
                            .bg(rgb(if settings_light { 0xdce4ee } else { 0x303a4a }))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                if this.settings_result.is_none() {
                                    let mut order = current.clone();
                                    order.swap(index, index - 1);
                                    this.youtube_lyrics_provider_order = order.clone();
                                    this.save_setting(
                                        settings::Change::LyricsProviderOrder(order),
                                        cx,
                                    );
                                }
                            }))
                            .child("↑"),
                    );
                }
                if index + 1 < self.youtube_lyrics_provider_order.len() {
                    let current = self.youtube_lyrics_provider_order.clone();
                    row = row.child(
                        div()
                            .id(gpui::SharedString::from(format!(
                                "lyrics-provider-down-{index}"
                            )))
                            .cursor_pointer()
                            .px(px(8.))
                            .py(px(4.))
                            .rounded(px(5.))
                            .bg(rgb(if settings_light { 0xdce4ee } else { 0x303a4a }))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                if this.settings_result.is_none() {
                                    let mut order = current.clone();
                                    order.swap(index, index + 1);
                                    this.youtube_lyrics_provider_order = order.clone();
                                    this.save_setting(
                                        settings::Change::LyricsProviderOrder(order),
                                        cx,
                                    );
                                }
                            }))
                            .child("↓"),
                    );
                }
                settings_view = settings_view.child(row);
            }
        }
        if self.settings_section == "spotify" {
            let spotify_locked = self
                .spotify_client_config
                .as_ref()
                .is_some_and(|config| config.locked_by_env);
            let spotify_mode = self
                .spotify_client_config
                .as_ref()
                .map(|config| match config.auth_mode {
                    astrodeck_spotify::spotify::SpotifyAuthMode::Official => {
                        "Official desktop sign-in"
                    }
                    astrodeck_spotify::spotify::SpotifyAuthMode::Custom => "Custom Web API client",
                })
                .unwrap_or("Loading Spotify sign-in settings…");
            settings_view = settings_view
                .child(div().text_size(px(18.)).child("Spotify sign-in"))
                .child(
                    div()
                        .text_color(rgb(if settings_light { 0x566170 } else { 0xbec2ca }))
                        .child(format!("Current method: {spotify_mode}")),
                );
            if self
                .spotify_status
                .as_ref()
                .is_some_and(|status| status.is_authenticated)
            {
                settings_view = settings_view.child(
                    div()
                        .id("spotify-disconnect")
                        .cursor_pointer()
                        .px(px(14.))
                        .py(px(10.))
                        .rounded(px(8.))
                        .bg(rgb(if settings_light { 0xdce4ee } else { 0x303a4a }))
                        .text_color(rgb(if settings_light { 0x19212b } else { 0xf5f5f7 }))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.ensure_spotify();
                            this.send_spotify(spotify::Command::Disconnect, cx);
                        }))
                        .child("Disconnect Spotify"),
                );
            }
            if spotify_locked {
                settings_view = settings_view.child(
                    div()
                        .text_color(rgb(if settings_light { 0x566170 } else { 0xbec2ca }))
                        .child("SPOTIFY_CLIENT_ID is set in the environment."),
                );
            }
            if let Some(input) = &self.spotify_client_input {
                settings_view = settings_view.child(
                    div()
                        .flex()
                        .gap(px(10.))
                        .items_center()
                        .child(div().flex_1().min_w(px(0.)).child(input.clone()))
                        .child(
                            div()
                                .id("save-spotify-client-id")
                                .px(px(14.))
                                .py(px(10.))
                                .rounded(px(8.))
                                .bg(rgb(if settings_light { 0xdce4ee } else { 0x303a4a }))
                                .text_color(rgb(if settings_light { 0x19212b } else { 0xf5f5f7 }))
                                .when(
                                    self.spotify_client_config.is_some()
                                        && !spotify_locked
                                        && !self.spotify_config_busy,
                                    |button| {
                                        button.cursor_pointer().on_click(cx.listener(
                                            |this, _, _, cx| {
                                                if let Some(input) = &this.spotify_client_input {
                                                    this.spotify_config_busy = true;
                                                    this.send_spotify(
                                                        spotify::Command::SaveClientId(
                                                            input.read(cx).text(),
                                                        ),
                                                        cx,
                                                    );
                                                }
                                            },
                                        ))
                                    },
                                )
                                .child(if self.spotify_config_busy {
                                    "Saving…"
                                } else {
                                    "Save Client ID"
                                }),
                        ),
                );
            }
            settings_view = settings_view.child(
                div().flex().gap(px(10.)).children(
                    [
                        (
                            "spotify-auth-official",
                            "Official login",
                            astrodeck_spotify::spotify::SpotifyAuthMode::Official,
                        ),
                        (
                            "spotify-auth-custom",
                            "Custom API",
                            astrodeck_spotify::spotify::SpotifyAuthMode::Custom,
                        ),
                    ]
                    .into_iter()
                    .map(|(id, label, mode)| {
                        let enabled = !spotify_locked
                            && !self.spotify_config_busy
                            && self
                                .spotify_client_config
                                .as_ref()
                                .is_some_and(|config| config.auth_mode != mode);
                        let mut button = div()
                            .id(id)
                            .px(px(14.))
                            .py(px(10.))
                            .rounded(px(8.))
                            .bg(rgb(if settings_light { 0xdce4ee } else { 0x303a4a }))
                            .text_color(rgb(if settings_light { 0x19212b } else { 0xf5f5f7 }))
                            .child(label);
                        if enabled {
                            button = button.cursor_pointer().on_click(cx.listener(
                                move |this, _, _, cx| {
                                    this.spotify_config_busy = true;
                                    this.send_spotify(spotify::Command::SetAuthMode(mode), cx);
                                },
                            ));
                        }
                        button
                    }),
                ),
            );
            if !self.spotify_message.is_empty() {
                settings_view = settings_view.child(
                    div()
                        .text_color(rgb(if settings_light { 0xa12d3a } else { 0xe4a5a5 }))
                        .child(self.spotify_message.clone()),
                );
            }
        }
        if self.settings_section == "ai-status" {
            settings_view = settings_view
                .child(div().text_size(px(18.)).child("AI status"))
                .child(
                    div()
                        .text_color(rgb(if settings_light { 0x566170 } else { 0xbec2ca }))
                        .child(
                            "Optional GitHub token for Copilot usage. It is sent only to GitHub.",
                        ),
                );
            if let Some(input) = &self.copilot_token_input {
                settings_view = settings_view.child(
                    div()
                        .flex()
                        .gap(px(10.))
                        .items_center()
                        .child(div().flex_1().min_w(px(0.)).child(input.clone()))
                        .child(
                            div()
                                .id("save-copilot-token")
                                .px(px(14.))
                                .py(px(10.))
                                .rounded(px(8.))
                                .bg(rgb(if settings_light { 0xdce4ee } else { 0x303a4a }))
                                .text_color(rgb(if settings_light { 0x19212b } else { 0xf5f5f7 }))
                                .cursor_pointer()
                                .on_click(cx.listener(|this, _, _, cx| {
                                    if let Some(input) = &this.copilot_token_input {
                                        let token = input.read(cx).text();
                                        input.update(cx, |input, cx| input.set_text("", cx));
                                        this.save_setting(
                                            settings::Change::CopilotToken(token),
                                            cx,
                                        );
                                    }
                                }))
                                .child(if self.preferences.copilot_token.is_empty() {
                                    "Save token"
                                } else {
                                    "Replace or clear token"
                                }),
                        ),
                );
            }
        }
        if self.settings_section == "apps" {
            settings_view = settings_view.child(div().text_size(px(18.)).child("Apps"));
            for (id, label) in [
                ("aiStatus", "AI status"),
                ("spotify", "Spotify"),
                ("youtubeMusic", "YouTube Music"),
                ("media", "System media"),
                ("performance", "Performance"),
                ("teams", "Teams"),
                ("vscode", "VS Code"),
                ("weather", "Weather"),
            ] {
                let enabled = !self
                    .preferences
                    .disabled_apps
                    .iter()
                    .any(|disabled| disabled == id);
                settings_view = settings_view.child(setting_button(
                    cx,
                    settings_light,
                    id,
                    format!("{label}: {}", if enabled { "On" } else { "Off" }),
                    settings::Change::AppEnabled {
                        id: id.to_string(),
                        enabled: !enabled,
                    },
                    ready,
                ));
            }
            settings_view = settings_view
            .child(div().text_size(px(18.)).child("Custom websites"))
            .child(div().text_color(rgb(if settings_light { 0x566170 } else { 0xbec2ca })).child(
                "Add a website as an AstroDeck app. Only http and https addresses are allowed.",
            ));
            if let (Some(name), Some(url), Some(color), Some(icon)) = (
                &self.custom_view_name_input,
                &self.custom_view_url_input,
                &self.custom_view_color_input,
                &self.custom_view_icon_input,
            ) {
                settings_view = settings_view
                    .child(name.clone())
                    .child(url.clone())
                    .child(color.clone())
                    .child(icon.clone())
                    .child(
                        div().flex().flex_wrap().gap(px(6.)).children(
                            [
                                ("globe", "Web"),
                                ("browser", "Browser"),
                                ("book-open", "Book"),
                                ("newspaper", "News"),
                                ("chat-circle", "Chat"),
                                ("music-notes", "Music"),
                                ("monitor", "Monitor"),
                                ("house", "Home"),
                                ("code", "Code"),
                            ]
                            .into_iter()
                            .map(|(icon_name, label)| {
                                div()
                                    .id(gpui::SharedString::from(format!(
                                        "custom-icon-{icon_name}"
                                    )))
                                    .px(px(8.))
                                    .py(px(6.))
                                    .rounded(px(7.))
                                    .bg(rgb(if settings_light { 0xdce4ee } else { 0x303a4a }))
                                    .text_color(rgb(if settings_light {
                                        0x19212b
                                    } else {
                                        0xf5f5f7
                                    }))
                                    .cursor_pointer()
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        if let Some(input) = &this.custom_view_icon_input {
                                            input.update(cx, |input, cx| {
                                                input.set_text(icon_name, cx)
                                            });
                                        }
                                    }))
                                    .child(label)
                            }),
                        ),
                    )
                    .child(
                        div()
                            .id("add-custom-view")
                            .w(px(160.))
                            .px(px(14.))
                            .py(px(9.))
                            .rounded(px(8.))
                            .bg(rgb(if settings_light { 0xdce4ee } else { 0x303a4a }))
                            .text_color(rgb(if settings_light { 0x19212b } else { 0xf5f5f7 }))
                            .when(ready, |button| {
                                button
                                    .cursor_pointer()
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.add_custom_view(cx);
                                    }))
                            })
                            .child(if self.editing_custom_view.is_some() {
                                "Save website"
                            } else {
                                "Add website"
                            }),
                    );
            }
            for (index, view) in self.preferences.custom_views.iter().enumerate() {
                let enabled = !self.preferences.disabled_apps.contains(&view.id);
                let mut row = div()
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .child(div().flex_1().child(view.name.clone()))
                    .child(
                        div()
                            .id(gpui::SharedString::from(format!(
                                "open-custom-view-{index}"
                            )))
                            .px(px(10.))
                            .py(px(7.))
                            .rounded(px(8.))
                            .bg(rgb(if settings_light { 0xdce4ee } else { 0x303a4a }))
                            .text_color(rgb(if settings_light { 0x19212b } else { 0xf5f5f7 }))
                            .cursor_pointer()
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.show_custom_view(index, cx);
                            }))
                            .child("Open"),
                    )
                    .child(
                        div()
                            .id(gpui::SharedString::from(format!(
                                "edit-custom-view-{index}"
                            )))
                            .px(px(10.))
                            .py(px(7.))
                            .rounded(px(8.))
                            .bg(rgb(if settings_light { 0xdce4ee } else { 0x303a4a }))
                            .text_color(rgb(if settings_light { 0x19212b } else { 0xf5f5f7 }))
                            .cursor_pointer()
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.edit_custom_view(index, cx);
                            }))
                            .child("Edit"),
                    )
                    .child(
                        div()
                            .id(gpui::SharedString::from(format!(
                                "toggle-custom-view-{index}"
                            )))
                            .px(px(10.))
                            .py(px(7.))
                            .rounded(px(8.))
                            .bg(rgb(if settings_light { 0xdce4ee } else { 0x303a4a }))
                            .text_color(rgb(if settings_light { 0x19212b } else { 0xf5f5f7 }))
                            .when(ready, |button| {
                                let id = view.id.clone();
                                button.cursor_pointer().on_click(cx.listener(
                                    move |this, _, _, cx| {
                                        this.save_setting(
                                            settings::Change::AppEnabled {
                                                id: id.clone(),
                                                enabled: !enabled,
                                            },
                                            cx,
                                        );
                                    },
                                ))
                            })
                            .child(if enabled { "Hide" } else { "Show" }),
                    );
                let remove = div()
                    .id(gpui::SharedString::from(format!(
                        "remove-custom-view-{index}"
                    )))
                    .px(px(10.))
                    .py(px(7.))
                    .rounded(px(8.))
                    .bg(rgb(0x45333a))
                    .text_color(rgb(0xf5f5f7))
                    .child("Remove");
                if ready {
                    row = row.child(remove.cursor_pointer().on_click(
                        cx.listener(move |this, _, _, cx| this.remove_custom_view(index, cx)),
                    ));
                } else {
                    row = row.child(remove);
                }
                settings_view = settings_view.child(row).child(
                    div()
                        .text_size(px(12.))
                        .text_color(rgb(if settings_light { 0x657080 } else { 0x9298a4 }))
                        .child(view.url.clone()),
                );
            }
        }
        if self.settings_section == "updates" {
            settings_view = settings_view
                .child(div().text_size(px(18.)).child("Software updates"))
                .child(
                    div()
                        .text_color(rgb(if settings_light { 0x566170 } else { 0xbec2ca }))
                        .child(format!(
                            "Current version {} · updates are checked against GitHub releases.",
                            updater::current_app_version()
                        )),
                );
            let update_checking = self.update_check_result.is_some();
            let check_update = div()
                .id("check-for-updates")
                .px(px(14.))
                .py(px(9.))
                .rounded(px(8.))
                .bg(rgb(if settings_light { 0xdce4ee } else { 0x303a4a }))
                .text_color(rgb(if settings_light { 0x19212b } else { 0xf5f5f7 }))
                .when(
                    !update_checking && self.update_install_result.is_none(),
                    |button| {
                        button
                            .cursor_pointer()
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.check_for_updates(cx);
                            }))
                    },
                )
                .child(if update_checking {
                    "Checking…"
                } else {
                    "Check for updates"
                });
            settings_view = settings_view.child(check_update);
            if let Some(info) = &self.update_info {
                if info.available {
                    settings_view = settings_view.child(format!(
                        "Version {} is available{}",
                        info.latest_version.as_deref().unwrap_or("unknown"),
                        info.release_name
                            .as_ref()
                            .map(|name| format!(" · {name}"))
                            .unwrap_or_default()
                    ));
                    if let Some(notes) = &info.release_notes {
                        settings_view = settings_view.child(
                            div()
                                .id("release-notes")
                                .max_h(px(150.))
                                .overflow_y_scroll()
                                .text_size(px(13.))
                                .text_color(rgb(if settings_light { 0x566170 } else { 0xbec2ca }))
                                .child(notes.chars().take(3000).collect::<String>()),
                        );
                    }
                    if info.download_url.is_some() {
                        settings_view = settings_view.child(
                            div()
                                .id("install-update")
                                .px(px(14.))
                                .py(px(9.))
                                .rounded(px(8.))
                                .bg(rgb(0x35574c))
                                .text_color(rgb(0xf5f5f7))
                                .when(self.update_install_result.is_none(), |button| {
                                    button.cursor_pointer().on_click(
                                        cx.listener(|this, _, _, cx| this.install_update(cx)),
                                    )
                                })
                                .child(if self.update_install_result.is_some() {
                                    "Downloading / launching installer…"
                                } else {
                                    "Update now"
                                }),
                        );
                    }
                } else if let Some(version) = &info.latest_version {
                    settings_view = settings_view.child(format!(
                    "Tauri version {version} is available; a GPUI installer has not been published yet."
                ));
                    if let Some(url) = info.release_url.clone() {
                        settings_view = settings_view.child(
                            div()
                                .id("open-update-release")
                                .px(px(12.))
                                .py(px(8.))
                                .rounded(px(8.))
                                .bg(rgb(if settings_light { 0xdce4ee } else { 0x303a4a }))
                                .text_color(rgb(if settings_light { 0x19212b } else { 0xf5f5f7 }))
                                .cursor_pointer()
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.run_plugin_action(
                                        astrodeck_core::ActionSpec::OpenUrl { url: url.clone() },
                                        cx,
                                    );
                                }))
                                .child("Open release page"),
                        );
                    }
                } else if !update_checking {
                    settings_view = settings_view.child("No update is currently available.");
                }
            }
            settings_view = settings_view.child(setting_button(
                cx,
                settings_light,
                "update-popups",
                format!(
                    "Show update popups: {}",
                    if self.preferences.show_update_popups {
                        "On"
                    } else {
                        "Off"
                    }
                ),
                settings::Change::ShowUpdatePopups(!self.preferences.show_update_popups),
                ready,
            ));
            if !self.update_status.is_empty() {
                settings_view = settings_view.child(self.update_status.clone());
            }
            if !self.settings_status.is_empty() {
                settings_view = settings_view.child(self.settings_status.clone());
            }
        }
        if self.preferences.show_settings_terminal {
            let log_toolbar = div()
                .flex()
                .items_center()
                .justify_between()
                .child(div().text_size(px(12.)).child(format!(
                    "GPUI activity · AstroDeck {} · {} · {} entries",
                    env!("CARGO_PKG_VERSION"),
                    self.settings_section,
                    self.activity_log.len()
                )))
                .child(
                    div()
                        .flex()
                        .gap(px(6.))
                        .child(
                            div()
                                .id("copy-gpui-activity-log")
                                .px(px(8.))
                                .py(px(4.))
                                .rounded(px(4.))
                                .bg(rgb(0x293548))
                                .cursor_pointer()
                                .on_click(cx.listener(|this, _, _, cx| {
                                    cx.write_to_clipboard(gpui::ClipboardItem::new_string(
                                        this.activity_log.join("\n"),
                                    ));
                                    this.record_activity("Copied activity log to clipboard");
                                    cx.notify();
                                }))
                                .child("Copy"),
                        )
                        .child(
                            div()
                                .id("clear-gpui-activity-log")
                                .px(px(8.))
                                .py(px(4.))
                                .rounded(px(4.))
                                .bg(rgb(0x293548))
                                .cursor_pointer()
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.activity_log.clear();
                                    this.record_activity("Cleared activity log");
                                    cx.notify();
                                }))
                                .child("Clear"),
                        ),
                );
            let mut terminal = div()
                .id("settings-activity-terminal")
                .flex()
                .flex_col()
                .gap(px(3.))
                .max_h(px(180.))
                .overflow_y_scroll()
                .p(px(10.))
                .rounded(px(6.))
                .bg(rgb(0x11151a))
                .text_color(rgb(0xb8c5d3))
                .child(log_toolbar);
            for line in &self.activity_log {
                terminal = terminal.child(div().text_size(px(11.)).child(line.clone()));
            }
            settings_view = settings_view
                .child(
                    div()
                        .mt(px(8.))
                        .text_size(px(14.))
                        .child("Activity terminal"),
                )
                .child(terminal);
        }
        let settings_sidebar = div()
            .w(px(280.))
            .flex_none()
            .h_full()
            .p(px(24.))
            .flex()
            .flex_col()
            .gap(px(16.))
            .bg(rgb(if settings_light { 0xe8ecf2 } else { 0x171a22 }))
            .text_color(rgb(if settings_light { 0x202731 } else { 0xf5f5f7 }))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(12.))
                    .pb(px(12.))
                    .when_some(astrodeck_icon(), |header, icon| {
                        header.child(gpui::img(icon).size(px(36.)))
                    })
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(2.))
                            .child(
                                div()
                                    .text_size(px(15.))
                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                    .child("AstroDeck"),
                            )
                            .child(
                                div()
                                    .text_size(px(12.))
                                    .text_color(rgb(if settings_light {
                                        0x68717e
                                    } else {
                                        0x9a9ca5
                                    }))
                                    .child("Settings"),
                            ),
                    ),
            )
            .child(settings_nav);
        let settings_view = div()
            .id("settings-view")
            .w_full()
            .h_full()
            .flex()
            .gap(px(0.))
            .bg(rgb(if settings_light { 0xf3f5f8 } else { 0x101116 }))
            .text_color(rgb(if settings_light { 0x202731 } else { 0xf5f5f7 }))
            .child(settings_sidebar)
            .child(settings_view);
        let mut teams_view = div()
            .id("teams-view")
            .w_full()
            .h_full()
            .p(px(24.))
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .gap(px(12.))
            .bg(rgb(0x20243a))
            .text_color(rgb(0xf3f3f3))
            .child(
                div()
                    .text_size(px(16.))
                    .text_color(rgb(0xb8bfff))
                    .child("MICROSOFT TEAMS"),
            )
            .child(div().text_size(px(24.)).child("Meeting"))
            .child(if self.teams_error.is_empty() {
                self.teams_status.message.clone()
            } else {
                self.teams_error.clone()
            });
        if self.teams_status.is_connected {
            let mut indicators = vec![
                if self.teams_status.is_muted {
                    "Microphone muted"
                } else {
                    "Microphone on"
                },
                if self.teams_status.is_video_on {
                    "Camera on"
                } else {
                    "Camera off"
                },
            ];
            if self.teams_status.is_hand_raised {
                indicators.push("Hand raised");
            }
            if self.teams_status.is_sharing {
                indicators.push("Sharing screen");
            }
            if self.teams_status.is_recording_on {
                indicators.push("Meeting recorded");
            }
            if self.teams_status.has_unread_messages {
                indicators.push("Unread chat messages");
            }
            teams_view = teams_view.child(div().flex().flex_wrap().gap(px(8.)).children(
                indicators.into_iter().map(|label| {
                    div()
                        .px(px(10.))
                        .py(px(6.))
                        .rounded(px(12.))
                        .bg(rgb(0x303447))
                        .text_size(px(13.))
                        .child(label)
                }),
            ));
            if !self.teams_status.is_in_meeting {
                teams_view =
                    teams_view.child(div().p(px(12.)).rounded(px(10.)).bg(rgb(0x303447)).child(
                        "Teams is connected. Join a meeting to enable reactions and call controls.",
                    ));
            }
        } else if self.teams_status.can_pair {
            teams_view = teams_view.child(div().p(px(12.)).rounded(px(10.)).bg(rgb(0x303447))
                .child("Enable the Teams device API in AstroDeck settings, then approve the GPUI pairing request in Teams."));
        }
        for (row_index, buttons) in teams_plugin().layout.buttons.chunks(3).enumerate() {
            let mut row = div().flex().gap(px(12.));
            for (column_index, button) in buttons.iter().enumerate() {
                let action = if button.action == "teams.shareScreen" && self.teams_status.is_sharing
                {
                    "teams.stopSharing".to_string()
                } else {
                    button.action.clone()
                };
                let enabled = if action == "teams.stopSharing" {
                    self.teams_status.is_connected
                        && self.teams_status.is_in_meeting
                        && self.teams_status.can_stop_sharing
                } else {
                    teams::enabled(&self.teams_status, &action)
                };
                let label = match button.action.as_str() {
                    "teams.toggleMute" if self.teams_status.is_muted => "Unmute",
                    "teams.toggleCamera" if !self.teams_status.is_video_on => "Turn camera on",
                    "teams.shareScreen" if self.teams_status.is_sharing => "Stop sharing",
                    "teams.raiseHand" if self.teams_status.is_hand_raised => "Lower hand",
                    _ => button.label.as_str(),
                };
                let active = (button.action == "teams.toggleMute" && self.teams_status.is_muted)
                    || (button.action == "teams.toggleCamera" && !self.teams_status.is_video_on)
                    || (button.action == "teams.shareScreen" && self.teams_status.is_sharing)
                    || (button.action == "teams.raiseHand" && self.teams_status.is_hand_raised);
                let mut tile = div()
                    .id(gpui::SharedString::from(format!(
                        "teams-{row_index}-{column_index}"
                    )))
                    .flex_1()
                    .p(px(12.))
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap(px(6.))
                    .rounded(px(12.))
                    .bg(rgb(if active {
                        0x8a343b
                    } else if enabled {
                        0x555b91
                    } else {
                        0x303447
                    }))
                    .when_some(button.emoji.clone(), |tile, emoji| {
                        tile.child(div().text_size(px(26.)).child(emoji))
                    })
                    .child(label.to_string());
                if enabled {
                    tile = tile
                        .cursor_pointer()
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.run_teams_action(action.trim_start_matches("teams.").as_ref(), cx)
                        }));
                }
                row = row.child(tile);
            }
            teams_view = teams_view.child(row);
        }
        let mut editor_view = div()
            .w_full()
            .h_full()
            .p(px(24.))
            .flex()
            .flex_col()
            .gap(px(14.))
            .bg(rgb(0x1e1e1e))
            .text_color(rgb(0xf3f3f3))
            .child(
                div()
                    .text_size(px(16.))
                    .text_color(rgb(0x9cdcfe))
                    .child("VS CODE / CURSOR"),
            )
            .child(div().text_size(px(24.)).child("Workspace"));
        for (row_index, buttons) in editor_plugin().layout.buttons.chunks(3).enumerate() {
            let mut row = div().flex().flex_1().gap(px(14.));
            for (column_index, button) in buttons.iter().enumerate() {
                let action = button.action.clone();
                row = row.child(
                    div()
                        .id(gpui::SharedString::from(format!(
                            "editor-{row_index}-{column_index}"
                        )))
                        .flex_1()
                        .flex()
                        .flex_col()
                        .items_center()
                        .justify_center()
                        .gap(px(8.))
                        .rounded(px(16.))
                        .bg(rgb(0x292d34))
                        .cursor_pointer()
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.run_editor_action(action.clone(), cx)
                        }))
                        .when_some(button.emoji.clone(), |tile, emoji| {
                            tile.child(div().text_size(px(32.)).child(emoji))
                        })
                        .child(button.label.clone()),
                );
            }
            editor_view = editor_view.child(row);
        }
        if !self.action_status.is_empty() && self.page == Page::Editor {
            editor_view = editor_view.child(self.action_status.clone());
        }
        let plugin_index = if let Page::Plugin(index) = self.page {
            Some(index)
        } else {
            None
        };
        let mut plugin_view = div()
            .id("plugin-view")
            .h_full()
            .w_full()
            .p(px(24.))
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .gap(px(12.))
            .text_color(rgb(0xf5f5f7));
        if let Some(plugin) = plugin_index.and_then(|index| self.plugins.get(index)) {
            plugin_view = plugin_view.child(div().text_size(px(28.)).child(plugin.name.clone()));
            let columns = (plugin.layout.grid.1 as usize).clamp(1, 8);
            for (row_index, buttons) in plugin.layout.buttons.chunks(columns).enumerate() {
                let mut row = div().flex().gap(px(12.));
                for (column_index, button) in buttons.iter().enumerate() {
                    let image = self
                        .plugin_images
                        .get(&(row_index * columns + column_index))
                        .cloned();
                    let mut tile = div()
                        .id(gpui::SharedString::from(format!(
                            "plugin-button-{row_index}-{column_index}"
                        )))
                        .flex_1()
                        .p(px(18.))
                        .flex()
                        .flex_col()
                        .items_center()
                        .justify_center()
                        .gap(px(8.))
                        .rounded(px(12.))
                        .bg(rgb(0x252b35))
                        .when_some(image, |tile, image| {
                            tile.child(
                                gpui::img(image)
                                    .size(px(40.))
                                    .object_fit(gpui::ObjectFit::Contain),
                            )
                        })
                        .when(button.image.is_none(), |tile| {
                            tile.when_some(button.emoji.clone(), |tile, emoji| {
                                tile.child(div().text_size(px(32.)).child(emoji))
                            })
                        })
                        .child(button.label.clone());
                    if let Some(action) = button.action_spec.clone() {
                        tile =
                            tile.cursor_pointer()
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.run_plugin_action(action.clone(), cx)
                                }));
                    } else if !button.action.is_empty() {
                        let action = button.action.clone();
                        tile =
                            tile.cursor_pointer()
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.run_plugin_action_string(action.clone(), cx)
                                }));
                    } else {
                        tile = tile.child(
                            div()
                                .text_size(px(12.))
                                .text_color(rgb(0x9ba3af))
                                .child("Action not yet supported"),
                        );
                    }
                    row = row.child(tile);
                }
                plugin_view = plugin_view.child(row);
            }
            if !self.action_status.is_empty() {
                plugin_view = plugin_view.child(self.action_status.clone());
            }
        }
        let scene_page = matches!(
            self.page,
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
        );
        let scene_palette = match self.page {
            Page::Home => Some(home_palette.as_slice()),
            Page::Spotify => self.spotify_palette.as_deref(),
            Page::YouTube => self.youtube_palette.as_deref(),
            _ => None,
        };
        let scene_texture = if scene_page {
            let key = format!("{}:{scene_palette:?}", self.preferences.scene_background);
            if self.scene_texture_key.as_deref() != Some(key.as_str()) {
                self.scene_texture_key = Some(key.clone());
                self.scene_texture = None;
                let style = self.preferences.scene_background.clone();
                let palette = scene_palette.map(<[u32]>::to_vec);
                let task = cx
                    .background_executor()
                    .spawn(async move { scene_backdrop_image(&style, palette.as_deref()) });
                cx.spawn(async move |this, cx| {
                    let image = task.await;
                    let _ = this.update(cx, |view, cx| {
                        if view.scene_texture_key.as_deref() == Some(key.as_str()) {
                            view.scene_texture = image;
                            cx.notify();
                        }
                    });
                })
                .detach();
            }
            self.scene_texture.clone()
        } else {
            None
        };
        let page_background = if self.page == Page::Home {
            if self.preferences.scene_background == "off" {
                rgb(background).into()
            } else {
                scene_backdrop(
                    &self.preferences.scene_background,
                    now.timestamp_millis() as f32 / 7_000.0,
                    Some(&home_palette),
                )
            }
        } else if scene_page {
            scene_backdrop(
                &self.preferences.scene_background,
                Local::now().timestamp_millis() as f32 / 7_000.0,
                scene_palette,
            )
        } else {
            rgb(0x101116).into()
        };
        let particles_style = if scene_page {
            self.preferences.scene_background.as_str()
        } else {
            "off"
        };
        let update_version = self
            .update_info
            .as_ref()
            .and_then(|info| info.latest_version.clone())
            .unwrap_or_else(|| "new version".into());
        let update_notice = div()
            .id("update-notice")
            .flex()
            .items_center()
            .gap(px(12.))
            .p(px(14.))
            .rounded(px(12.))
            .bg(rgb(0x242a34))
            .text_color(rgb(0xf5f5f7))
            .child(format!("AstroDeck {update_version} is available"))
            .child(
                div()
                    .id("install-update-notice")
                    .px(px(12.))
                    .py(px(8.))
                    .rounded(px(8.))
                    .bg(rgb(0x35574c))
                    .cursor_pointer()
                    .on_click(cx.listener(|this, _, _, cx| this.install_update(cx)))
                    .child("Update"),
            )
            .child(
                div()
                    .id("dismiss-update-notice")
                    .px(px(12.))
                    .py(px(8.))
                    .rounded(px(8.))
                    .bg(rgb(0x303a4a))
                    .cursor_pointer()
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.update_prompt = false;
                        cx.notify();
                    }))
                    .child("Later"),
            );
        div()
            .id("astrodeck-root")
            .when_some(self.focus.as_ref(), |view, focus| view.track_focus(focus))
            .on_key_down(cx.listener(|this, event: &gpui::KeyDownEvent, window, cx| {
                if !event.is_held
                    && ((event.keystroke.key == "escape" && window.is_fullscreen())
                        || event.keystroke.key == "f11")
                {
                    window.toggle_fullscreen();
                    cx.stop_propagation();
                } else if !event.is_held
                    && event.keystroke.key == "enter"
                    && this.page == Page::YouTube
                    && this
                        .youtube_search
                        .as_ref()
                        .is_some_and(|input| input.read(cx).is_focused(window))
                {
                    this.search_youtube(cx);
                    cx.stop_propagation();
                } else if !event.is_held
                    && event.keystroke.key == "enter"
                    && this.page == Page::YouTube
                    && this
                        .youtube_playlist_name
                        .as_ref()
                        .is_some_and(|input| input.read(cx).is_focused(window))
                {
                    this.create_youtube_playlist(cx);
                    cx.stop_propagation();
                } else if !event.is_held
                    && event.keystroke.key == "enter"
                    && this.page == Page::Spotify
                    && this
                        .spotify_playlist_name
                        .as_ref()
                        .is_some_and(|input| input.read(cx).is_focused(window))
                {
                    this.create_spotify_playlist(cx);
                    cx.stop_propagation();
                }
            }))
            .size_full()
            .relative()
            .flex()
            .bg(page_background)
            .font_family("Segoe UI")
            .when_some(scene_texture, |view, image| {
                view.child(scene_texture_layer(
                    image,
                    Local::now().timestamp_millis() as f32 / 7_000.0,
                ))
            })
            .child(scene_particles(
                particles_style,
                Local::now().timestamp_millis() as f32 / 1_000.0,
            ))
            .child(
                div()
                    .id("navigation")
                    .w(px(120.))
                    .flex_none()
                    .whitespace_nowrap()
                    .h_full()
                    .overflow_y_scroll()
                    .flex()
                    .flex_col()
                    .gap(px(8.))
                    .px(px(12.))
                    .pt(px(18.))
                    .pb(px(18.))
                    .bg(gpui::rgba(0x1111136b))
                    .text_color(rgb(0xf5f5f7))
                    .child(
                        div()
                            .id("home")
                            .cursor_pointer()
                            .on_click(cx.listener(|this, _, _, cx| this.show_home(cx)))
                            .child(nav_button("home-link", "clock", "Home".into(), self.page == Page::Home, 0xf3d37a)),
                    )
                    .when(
                        !self
                            .preferences
                            .disabled_apps
                            .iter()
                            .any(|id| id == "spotify"),
                        |nav| {
                            nav.child(
                                div()
                                    .id("spotify")
                                    .cursor_pointer()
                                    .on_click(cx.listener(|this, _, _, cx| this.show_spotify(cx)))
                                    .child(nav_button("spotify-link", "spotify", "Spotify".into(), self.page == Page::Spotify, 0x1db954)),
                            )
                        },
                    )
                    .when(
                        !self
                            .preferences
                            .disabled_apps
                            .iter()
                            .any(|id| id == "aiStatus"),
                        |nav| {
                            nav.child(
                                div()
                                    .id("ai-status")
                                    .cursor_pointer()
                                    .on_click(cx.listener(|this, _, _, cx| this.show_ai_status(cx)))
                                    .child(nav_button("ai-status-link", "aiStatus", "AI status".into(), self.page == Page::AiStatus, 0x8b7cf6)),
                            )
                        },
                    )
                    .when(
                        !self
                            .preferences
                            .disabled_apps
                            .iter()
                            .any(|id| id == "performance"),
                        |nav| {
                            nav.child(
                                div()
                                    .id("performance")
                                    .cursor_pointer()
                                    .on_click(
                                        cx.listener(|this, _, _, cx| this.show_performance(cx)),
                                    )
                                    .child(nav_button("performance-link", "performance", "Stats".into(), self.page == Page::Performance, 0x54c6cf)),
                            )
                        },
                    )
                    .when(
                        !self
                            .preferences
                            .disabled_apps
                            .iter()
                            .any(|id| id == "youtubeMusic"),
                        |nav| {
                            nav.child(
                                div()
                                    .id("youtube-music")
                                    .cursor_pointer()
                                    .on_click(cx.listener(|this, _, _, cx| this.show_youtube(cx)))
                                    .child(nav_button("youtube-link", "youtubeMusic", "YouTube".into(), self.page == Page::YouTube, 0xff6565)),
                            )
                        },
                    )
                    .when(
                        !self
                            .preferences
                            .disabled_apps
                            .iter()
                            .any(|id| id == "teams"),
                        |nav| {
                            nav.child(
                                div()
                                    .id("teams")
                                    .cursor_pointer()
                                    .on_click(cx.listener(|this, _, _, cx| this.show_teams(cx)))
                                    .child(nav_button("teams-link", "teams", "Teams".into(), self.page == Page::Teams, 0x8b7cf6)),
                            )
                        },
                    )
                    .when(weather_enabled, |nav| {
                        nav.child(
                            div()
                                .id("weather")
                                .cursor_pointer()
                                .on_click(cx.listener(|this, _, _, cx| this.show_weather(cx)))
                                .child(nav_button("weather-link", "weather", "Weather".into(), self.page == Page::Weather, 0x6cb6ff)),
                        )
                    })
                    .when(
                        !self
                            .preferences
                            .disabled_apps
                            .iter()
                            .any(|id| id == "media"),
                        |nav| {
                            nav.child(
                                div()
                                    .id("system-media")
                                    .cursor_pointer()
                                    .on_click(cx.listener(|this, _, _, cx| this.show_media(cx)))
                                    .child(nav_button("media-link", "media", "Media".into(), self.page == Page::Media, 0x1db954)),
                            )
                        },
                    )
                    .when(
                        !self
                            .preferences
                            .disabled_apps
                            .iter()
                            .any(|id| id == "vscode"),
                        |nav| {
                            nav.child(
                                div()
                                    .id("editor")
                                    .cursor_pointer()
                                    .on_click(cx.listener(|this, _, _, cx| this.show_editor(cx)))
                                    .child(nav_button("editor-link", "vscode", "VS Code".into(), self.page == Page::Editor, 0x48a8f5)),
                            )
                        },
                    )
                    .children(
                        self.preferences
                            .custom_views
                            .iter()
                            .enumerate()
                            .filter(|(_, view)| !self.preferences.disabled_apps.contains(&view.id))
                            .map(|(index, view)| {
                                div()
                                    .id(gpui::SharedString::from(format!("custom-nav-wrapper-{index}")))
                                    .cursor_pointer()
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.show_custom_view(index, cx)
                                    }))
                                    .child(nav_button(
                                        gpui::SharedString::from(format!("custom-app-{index}")),
                                        &view.icon,
                                        view.name.clone(),
                                        matches!(self.page, Page::CustomView(active) if active == index),
                                        parse_color(&view.color, 0x38bdf8),
                                    ))
                            }),
                    )
                    .children(
                        self.plugins
                            .iter()
                            .enumerate()
                            .filter(|(_, plugin)| {
                                !self.preferences.disabled_apps.contains(&plugin.id)
                            })
                            .map(|(index, plugin)| {
                                div()
                                    .id(gpui::SharedString::from(format!("plugin-nav-wrapper-{index}")))
                                    .cursor_pointer()
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.show_plugin(index, cx)
                                    }))
                                    .child(nav_button(
                                        gpui::SharedString::from(format!("plugin-{index}")),
                                        "globe",
                                        plugin.name.clone(),
                                        matches!(self.page, Page::Plugin(active) if active == index),
                                        0x67c6ef,
                                    ))
                            }),
                    )
                    .child(
                        div()
                            .id("settings")
                            .cursor_pointer()
                            .on_click(cx.listener(|this, _, _, cx| this.show_settings(cx)))
                            .child(nav_button("settings-link", "gear", "Settings".into(), self.page == Page::Settings, 0xe3e5e9)),
                    ),
            )
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.))
                    .h_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .when(self.page == Page::Performance, |view| view.child(panel))
                    .when(self.page == Page::AiStatus, |view| view.child(ai_view))
                    .when(self.page == Page::Weather, |view| view.child(forecast))
                    .when(self.page == Page::Media, |view| view.child(media_panel))
                    .when(self.page == Page::YouTube, |view| view.child(youtube_view))
                    .when(self.page == Page::Spotify, |view| view.child(spotify_view))
                    .when(self.page == Page::Editor, |view| view.child(editor_view))
                    .when(self.page == Page::Teams, |view| view.child(teams_view))
                    .when(self.page == Page::Settings, |view| {
                        view.child(settings_view)
                    })
                    .when(matches!(self.page, Page::CustomView(_)), |view| {
                        view.child(
                            div()
                                .id("custom-view-status")
                                .p(px(18.))
                                .text_color(rgb(0xf5f5f7))
                                .child(self.webview_error.clone()),
                        )
                    })
                    .when(plugin_index.is_some(), |view| view.child(plugin_view))
                    .when(self.page == Page::Home, |view| {
                        view.child(
                            div()
                                .id("home-dashboard")
                                .relative()
                                .w_full()
                                .h_full()
                                .flex()
                                .justify_between()
                                .items_center()
                                .gap(px(32.))
                                .pl(px(64.))
                                .pr(px(96.))
                                .when(!self.preferences.clock_weather_card, |row| {
                                    row.bg(rgb(background))
                                })
                                .child(clock)
                                .when(self.update_prompt, |row| row.child(update_notice))
                                .when(weather_enabled, |row| row.child(weather))
                                .when(
                                    self.media_snapshot.is_some()
                                        || self
                                            .youtube_status
                                            .as_ref()
                                            .is_some_and(|status| {
                                                status.is_playing || status.current_track_name.is_some()
                                            })
                                        || self
                                            .spotify_status
                                            .as_ref()
                                            .is_some_and(|status| {
                                                status.is_playing || status.current_track_name.is_some()
                                            })
                                        || (self.preferences.audio_visualizer
                                            && audio_viz::supported()),
                                    |row| {
                                        row.child(home_wave.absolute().left(px(74.)).top(px(
                                            f32::from(window_bounds.size.height) * 0.85
                                                - (f32::from(window_bounds.size.height) - 667.0)
                                                    * 1.14,
                                        )))
                                    },
                                ),
                        )
                    }),
            )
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

fn open_window(cx: &mut App, tray_available: bool) -> gpui::WindowHandle<Home> {
    let preferences = existing_preferences();
    let home_hue = Local::now().timestamp_millis().unsigned_abs() as u16 % 360;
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
                    let youtube_search =
                        cx.new(|cx| text_input::TextInput::new("Search YouTube Music", cx));
                    let youtube_playlist_name =
                        cx.new(|cx| text_input::TextInput::new("New playlist name", cx));
                    let spotify_client_input =
                        cx.new(|cx| text_input::TextInput::new("Spotify Web API Client ID", cx));
                    let copilot_token_input =
                        cx.new(|cx| text_input::TextInput::new("GitHub token (optional)", cx));
                    let custom_view_name_input =
                        cx.new(|cx| text_input::TextInput::new("Website app name", cx));
                    let custom_view_url_input =
                        cx.new(|cx| text_input::TextInput::new("https://example.com", cx));
                    let custom_view_color_input =
                        cx.new(|cx| text_input::TextInput::with_text("#38bdf8", "#38bdf8", cx));
                    let custom_view_icon_input =
                        cx.new(|cx| text_input::TextInput::with_text("Icon", "globe", cx));
                    let location_value = preferences.clock_location.clone();
                    let location_input = cx.new(|cx| {
                        text_input::TextInput::with_text("City or region", &location_value, cx)
                    });
                    let clock_color_value = preferences.clock_digit_color.clone();
                    let clock_color_input = cx.new(|cx| {
                        text_input::TextInput::with_text("#f3d37a", &clock_color_value, cx)
                    });
                    let clock_border_color_value = preferences.clock_digit_border_color.clone();
                    let clock_border_color_input = cx.new(|cx| {
                        text_input::TextInput::with_text("#111111", &clock_border_color_value, cx)
                    });
                    let clock_background_value = preferences.clock_bg_color.clone();
                    let clock_background_input = cx.new(|cx| {
                        text_input::TextInput::with_text("#3b82f6", &clock_background_value, cx)
                    });
                    let weather_card_color_value = preferences.clock_weather_card_color.clone();
                    let weather_card_color_input = cx.new(|cx| {
                        text_input::TextInput::with_text("#c5dbe8", &weather_card_color_value, cx)
                    });
                    let controls_overlay_color_value = preferences.controls_overlay_color.clone();
                    let controls_overlay_color_input = cx.new(|cx| {
                        text_input::TextInput::with_text(
                            "#000000",
                            &controls_overlay_color_value,
                            cx,
                        )
                    });
                    let (plugin_tx, plugin_refresh) = mpsc::sync_channel(1);
                    std::thread::spawn(move || loop {
                        std::thread::sleep(Duration::from_secs(3));
                        if plugin_tx.send(plugins::load_external()).is_err() {
                            break;
                        }
                    });
                    let (scene_tx, auto_scene_updates) = mpsc::sync_channel(4);
                    let (media_presence_tx, media_presence_rx) = mpsc::sync_channel(1);
                    detection::start(settings::path(), scene_tx, media_presence_rx);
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
                    let mut home = Home {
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
                        plugins: plugins::load_external(),
                        plugin_refresh: Some(plugin_refresh),
                        auto_scene_updates: Some(auto_scene_updates),
                        media_presence: Some(media_presence_tx),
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
                        teams_setup_status: astrodeck_core::teams::setup_status(),
                        teams_setup_result: None,
                        settings_result: None,
                        settings_status: String::new(),
                        activity_log: vec![format!(
                            "[{}] GPUI session started",
                            Local::now().format("%H:%M:%S")
                        )],
                        autostart_enabled: autostart::is_enabled().ok(),
                        autostart_result: None,
                        focus: Some(cx.focus_handle()),
                        tray_available,
                        pending_fullscreen: start_fullscreen,
                        youtube_job: None,
                        youtube_status: None,
                        youtube_lyrics: None,
                        youtube_lyrics_busy: false,
                        youtube_lyrics_open: false,
                        youtube_lyrics_provider_order: settings::path()
                            .as_deref()
                            .map(settings::load_lyrics_provider_order)
                            .unwrap_or_else(default_lyrics_provider_order),
                        youtube_library: None,
                        youtube_message: String::new(),
                        youtube_search: Some(youtube_search),
                        youtube_results: Vec::new(),
                        youtube_results_heading: String::new(),
                        youtube_searching: false,
                        youtube_playlist_name: Some(youtube_playlist_name),
                        youtube_playlist_id: None,
                        youtube_add_track: None,
                        youtube_playlist_creating: false,
                        youtube_scroll: gpui::ScrollHandle::new(),
                        youtube_visible: false,
                        youtube_art_url: None,
                        youtube_art: None,
                        youtube_palette: None,
                        scene_texture_key: None,
                        scene_texture: None,
                        spotify_job: None,
                        spotify_status: None,
                        spotify_client_config: None,
                        spotify_playlists: None,
                        spotify_playlists_visible: false,
                        spotify_artwork_loader: None,
                        spotify_playlist_art: std::collections::HashMap::new(),
                        spotify_playlist_art_requested: std::collections::HashSet::new(),
                        spotify_queue: None,
                        spotify_lyrics: None,
                        spotify_art_url: None,
                        spotify_art: None,
                        spotify_palette: None,
                        spotify_message: String::new(),
                        spotify_config_busy: false,
                        spotify_signing_in: false,
                        spotify_visible: false,
                        location_input: Some(location_input),
                        copilot_token_input: Some(copilot_token_input),
                        spotify_client_input: Some(spotify_client_input),
                        clock_color_input: Some(clock_color_input),
                        clock_border_color_input: Some(clock_border_color_input),
                        clock_background_input: Some(clock_background_input),
                        weather_card_color_input: Some(weather_card_color_input),
                        controls_overlay_color_input: Some(controls_overlay_color_input),
                        location_lookup: None,
                        location_matches: Vec::new(),
                        location_status: String::new(),
                        active_slider: None,
                        slider_value: None,
                        slider_last_update: None,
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
                        audio_wave_levels: vec![0.84; 32],
                        custom_view_name_input: Some(custom_view_name_input),
                        custom_view_url_input: Some(custom_view_url_input),
                        custom_view_color_input: Some(custom_view_color_input),
                        custom_view_icon_input: Some(custom_view_icon_input),
                        editing_custom_view: None,
                        #[cfg(any(windows, target_os = "macos"))]
                        webview: None,
                        webview_url: None,
                        webview_error: String::new(),
                        update_info: None,
                        update_check_result: None,
                        update_install_result: None,
                        update_status: String::new(),
                        update_prompt: false,
                        spotify_playlist_name: Some(
                            cx.new(|cx| text_input::TextInput::new("New Spotify playlist", cx)),
                        ),
                        spotify_playlist_creating: false,
                    };
                    home.resume_weather();
                    home.resume_media();
                    if home.preferences.show_update_popups {
                        home.check_for_updates(cx);
                    }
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
    Application::new().run(move |cx: &mut App| {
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
    use super::{
        format_home_date, format_home_time, home_shader_palette, parse_color, scene_backdrop_image,
        AppPreferences, Home, Page, X11WebViewParent,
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
    fn home_clock_matches_unpadded_tauri_hour_format() {
        assert_eq!(
            format_home_time(chrono::NaiveTime::from_hms_opt(0, 6, 0).unwrap()),
            "0:06"
        );
        assert_eq!(
            format_home_time(chrono::NaiveTime::from_hms_opt(9, 41, 0).unwrap()),
            "9:41"
        );
        assert_eq!(
            format_home_time(chrono::NaiveTime::from_hms_opt(14, 2, 0).unwrap()),
            "14:02"
        );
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
        let mut preferences = AppPreferences::default();
        preferences.clock_digit_color = "#f5f5f7".into();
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

    #[test]
    fn scene_backdrop_images_are_cached_by_style_and_palette() {
        let first = scene_backdrop_image("mesh-gradient", None).unwrap();
        let pixels = first.as_bytes(0).unwrap();
        assert_eq!(pixels.len(), 960 * 540 * 4);
        assert!(pixels[..3].iter().all(|channel| *channel < 255));
        let same = scene_backdrop_image("mesh-gradient", None).unwrap();
        assert!(std::sync::Arc::ptr_eq(&first, &same));
        let cover_palette =
            scene_backdrop_image("mesh-gradient", Some(&[0x7b4c31, 0x3d7188])).unwrap();
        assert!(!std::sync::Arc::ptr_eq(&first, &cover_palette));
        assert!(scene_backdrop_image("off", None).is_none());
    }

    #[test]
    fn sampling_can_pause_and_resume_without_losing_selected_view() {
        let mut view = Home {
            preferences: AppPreferences::default(),
            home_hue: 45,
            home_hue_changed: std::time::Instant::now(),
            page: Page::Performance,
            settings_section: "general".into(),
            performance: None,
            snapshot: None,
            weather_job: None,
            weather: None,
            weather_status: String::new(),
            plugins: Vec::new(),
            plugin_refresh: None,
            auto_scene_updates: None,
            media_presence: None,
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
            teams_setup_status: astrodeck_core::teams::setup_status(),
            teams_setup_result: None,
            settings_result: None,
            settings_status: String::new(),
            activity_log: Vec::new(),
            autostart_enabled: None,
            autostart_result: None,
            focus: None,
            tray_available: false,
            pending_fullscreen: false,
            youtube_job: None,
            youtube_status: None,
            youtube_lyrics: None,
            youtube_lyrics_busy: false,
            youtube_lyrics_open: false,
            youtube_lyrics_provider_order: super::settings::DEFAULT_LYRICS_PROVIDER_ORDER
                .iter()
                .map(|provider| (*provider).to_string())
                .collect(),
            youtube_library: None,
            youtube_message: String::new(),
            youtube_search: None,
            youtube_results: Vec::new(),
            youtube_results_heading: String::new(),
            youtube_searching: false,
            youtube_playlist_name: None,
            youtube_playlist_id: None,
            youtube_add_track: None,
            youtube_playlist_creating: false,
            youtube_scroll: gpui::ScrollHandle::new(),
            youtube_visible: false,
            youtube_art_url: None,
            youtube_art: None,
            youtube_palette: None,
            scene_texture_key: None,
            scene_texture: None,
            spotify_job: None,
            spotify_status: None,
            spotify_client_config: None,
            spotify_playlists: None,
            spotify_playlists_visible: false,
            spotify_artwork_loader: None,
            spotify_playlist_art: std::collections::HashMap::new(),
            spotify_playlist_art_requested: std::collections::HashSet::new(),
            spotify_queue: None,
            spotify_lyrics: None,
            spotify_art_url: None,
            spotify_art: None,
            spotify_palette: None,
            spotify_message: String::new(),
            spotify_config_busy: false,
            spotify_signing_in: false,
            spotify_visible: false,
            location_input: None,
            copilot_token_input: None,
            spotify_client_input: None,
            clock_color_input: None,
            clock_border_color_input: None,
            clock_background_input: None,
            weather_card_color_input: None,
            controls_overlay_color_input: None,
            location_lookup: None,
            location_matches: Vec::new(),
            location_status: String::new(),
            active_slider: None,
            slider_value: None,
            slider_last_update: None,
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
            audio_wave_levels: vec![0.84; 32],
            custom_view_name_input: None,
            custom_view_url_input: None,
            custom_view_color_input: None,
            custom_view_icon_input: None,
            editing_custom_view: None,
            #[cfg(any(windows, target_os = "macos"))]
            webview: None,
            webview_url: None,
            webview_error: String::new(),
            update_info: None,
            update_check_result: None,
            update_install_result: None,
            update_status: String::new(),
            update_prompt: false,
            spotify_playlist_name: None,
            spotify_playlist_creating: false,
        };
        view.resume_sampling();
        assert!(view.performance.is_some());
        view.pause_sampling();
        assert!(view.performance.is_none());
        assert!(view.page == Page::Performance);
        view.resume_sampling();
        assert!(view.performance.is_some());
        view.pause_sampling();
    }
}
