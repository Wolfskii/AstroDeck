//! Photographs screens filled with fixture data, to compare them with the Tauri app.
//! `scripts/parity/capture-gpui.mjs` writes the plan and starts the app with `ASTRODECK_PARITY`
//! set to it. The windows are cloaked: they draw as usual but never appear on the desktop.
use crate::{media, text_input, ui, weather, AppPreferences, Home, Page};
use gpui::{point, prelude::*, px, size, App, AsyncApp, Bounds, WindowBounds, WindowOptions};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use serde::Deserialize;
use serde_json::Value;
use std::{path::PathBuf, rc::Rc, time::Duration};
use windows::Win32::{
    Foundation::{HWND, RECT},
    Graphics::{Dwm::*, Gdi::*},
    Storage::Xps::{PrintWindow, PRINT_WINDOW_FLAGS},
    UI::{HiDpi::*, WindowsAndMessaging::*},
};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Plan {
    out: PathBuf,
    settle_ms: u64,
    sizes: Vec<PlanSize>,
    screens: Vec<Screen>,
}

#[derive(Deserialize)]
struct PlanSize {
    name: String,
    width: i32,
    height: i32,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Screen {
    id: String,
    page: String,
    section: Option<String>,
    action: Option<String>,
    scroll: f32,
    now: chrono::NaiveDateTime,
    hue: u16,
    city: String,
    country: String,
    data: Value,
}

pub fn plan() -> Option<PathBuf> {
    std::env::var_os("ASTRODECK_PARITY").map(PathBuf::from)
}

pub fn run(path: PathBuf) {
    let plan = std::fs::read_to_string(&path)
        .map_err(|error| error.to_string())
        .and_then(|text| serde_json::from_str::<Plan>(&text).map_err(|error| error.to_string()))
        .unwrap_or_else(|error| panic!("read the capture plan: {error}"));
    let _ = crate::locale::OVERRIDE.set("sv-SE".into());
    // One physical pixel per layout pixel, whatever the monitor is set to.
    unsafe { SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_UNAWARE) };
    gpui::Application::new()
        .with_assets(ui::kit::InlineSvgs)
        .run(move |cx: &mut App| {
            text_input::bind_keys(cx);
            let plan = Rc::new(plan);
            const WINDOWS: usize = 6;
            let mut captures = Vec::new();
            for at in 0..plan.sizes.len() {
                for lane in 0..WINDOWS {
                    let plan = plan.clone();
                    captures.push(cx.spawn(async move |cx| {
                        let screens = plan.screens.iter().skip(lane).step_by(WINDOWS);
                        capture(&plan, &plan.sizes[at], screens, cx).await
                    }));
                }
            }
            cx.spawn(async move |cx| {
                let mut failed = 0;
                for capture in captures {
                    failed += capture.await;
                }
                if failed > 0 {
                    std::process::exit(1);
                }
                let _ = cx.update(|cx| cx.quit());
            })
            .detach();
        });
}

async fn capture(
    plan: &Plan,
    frame: &PlanSize,
    screens: impl Iterator<Item = &Screen>,
    cx: &mut AsyncApp,
) -> usize {
    let bounds = Bounds::new(
        point(px(40.), px(40.)),
        size(px(frame.width as f32), px(frame.height as f32)),
    );
    let folder = plan.out.join(&frame.name);
    std::fs::create_dir_all(&folder).expect("create the capture folder");
    let window = cx
        .open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                show: false,
                focus: false,
                ..Default::default()
            },
            |_, cx| cx.new(|cx| Home::new(AppPreferences::default(), false, false, cx)),
        )
        .expect("open a capture window");
    let hwnd = window
        .update(cx, |_, window, _| {
            let RawWindowHandle::Win32(handle) = window.window_handle().unwrap().as_raw() else {
                unreachable!()
            };
            HWND(handle.hwnd.get() as *mut _)
        })
        .unwrap();
    show_cloaked(hwnd, frame.width, frame.height);
    // The first frames of a new window come late.
    cx.background_executor()
        .timer(Duration::from_millis(600))
        .await;
    let mut failed = 0;
    for screen in screens {
        let shown = window.update(cx, |_, window, cx| {
            let mut result = Ok(());
            window.replace_root(cx, |window, cx| {
                let mut home = Home::new(AppPreferences::default(), false, false, cx);
                result = home.show_fixture(screen, window, cx);
                home
            });
            result
        });
        if let Err(error) = shown.unwrap() {
            eprintln!("{}: {error}", screen.id);
            failed += 1;
            continue;
        }
        // Keeps drawing so fades and other animations finish.
        for _ in 0..plan.settle_ms.div_ceil(50) {
            cx.background_executor()
                .timer(Duration::from_millis(50))
                .await;
            let _ = window.update(cx, |_, window, _| window.refresh());
            paint(hwnd);
        }
        // Then waits for the animated background, which shows one fixed moment.
        for _ in 0..100 {
            let ready = window.update(cx, |root, window, _| {
                window.refresh();
                root.ui.backdrop.ready()
            });
            paint(hwnd);
            cx.background_executor()
                .timer(Duration::from_millis(50))
                .await;
            if ready.unwrap_or(true) {
                break;
            }
        }
        let path = folder.join(format!("{}.png", screen.id));
        if let Err(error) = save(hwnd, &path) {
            eprintln!("{} ({}): {error}", screen.id, frame.name);
            failed += 1;
        }
    }
    failed
}

fn show_cloaked(hwnd: HWND, width: i32, height: i32) {
    unsafe {
        let on = windows::core::BOOL(1);
        DwmSetWindowAttribute(hwnd, DWMWA_CLOAK, (&raw const on).cast(), 4)
            .expect("cloak the capture window");
        let style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
        SetWindowLongPtrW(
            hwnd,
            GWL_EXSTYLE,
            (style & !(WS_EX_APPWINDOW.0 as isize))
                | WS_EX_TOOLWINDOW.0 as isize
                | WS_EX_NOACTIVATE.0 as isize,
        );
        let (mut outer, mut client) = (RECT::default(), RECT::default());
        let _ = GetWindowRect(hwnd, &mut outer);
        let _ = GetClientRect(hwnd, &mut client);
        let _ = SetWindowPos(
            hwnd,
            None,
            0,
            0,
            width + (outer.right - outer.left) - client.right,
            height + (outer.bottom - outer.top) - client.bottom,
            SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED,
        );
        let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
    }
}

/// Draws now: Windows may leave out windows nobody sees.
fn paint(hwnd: HWND) {
    let _ = unsafe { RedrawWindow(Some(hwnd), None, None, RDW_INVALIDATE | RDW_UPDATENOW) };
}

fn save(hwnd: HWND, path: &std::path::Path) -> Result<(), String> {
    unsafe {
        let mut client = RECT::default();
        GetClientRect(hwnd, &mut client).map_err(|error| error.to_string())?;
        let (width, height) = (client.right, client.bottom);
        let screen = GetDC(None);
        let memory = CreateCompatibleDC(Some(screen));
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: width,
                biHeight: -height,
                biPlanes: 1,
                biBitCount: 32,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut bits = std::ptr::null_mut();
        let bitmap = CreateDIBSection(Some(memory), &info, DIB_RGB_COLORS, &mut bits, None, 0)
            .map_err(|error| error.to_string())?;
        let old = SelectObject(memory, bitmap.into());
        // Client area only, including what DirectX drew.
        let drawn = PrintWindow(hwnd, memory, PRINT_WINDOW_FLAGS(3)).as_bool();
        let _ = GdiFlush();
        let mut pixels =
            std::slice::from_raw_parts(bits.cast::<u8>(), (width * height * 4) as usize).to_vec();
        SelectObject(memory, old);
        let _ = DeleteObject(bitmap.into());
        let _ = DeleteDC(memory);
        ReleaseDC(None, screen);
        if !drawn {
            return Err("PrintWindow failed".into());
        }
        for pixel in pixels.as_chunks_mut::<4>().0 {
            pixel.swap(0, 2);
            pixel[3] = 255;
        }
        image::RgbaImage::from_raw(width as u32, height as u32, pixels)
            .ok_or("no pixels")?
            .save(path)
            .map_err(|error| error.to_string())
    }
}

fn read<T: serde::de::DeserializeOwned>(data: &Value, key: &str) -> Result<Option<T>, String> {
    match data.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(value) => serde_json::from_value(value.clone())
            .map(Some)
            .map_err(|error| format!("{key}: {error}")),
    }
}

impl Home {
    fn show_fixture(
        &mut self,
        screen: &Screen,
        window: &mut gpui::Window,
        cx: &mut gpui::Context<Self>,
    ) -> Result<(), String> {
        let data = &screen.data;
        self.preferences = read(data, "preferences")?.unwrap_or_default();
        self.ui.now = Some(screen.now);
        self.home_hue = screen.hue;

        // Covers are files; every web image the screens use is loaded up front.
        for path in read::<Vec<String>>(data, "covers")?.unwrap_or_default() {
            let bytes = std::fs::read(&path).map_err(|error| format!("{path}: {error}"))?;
            let image = media::decode_artwork(&bytes).ok_or("unreadable cover")?;
            self.spotify_playlist_art.insert(path, image);
        }
        let cover = |home: &Home, url: Option<&String>| {
            url.and_then(|url| home.spotify_playlist_art.get(url).cloned())
        };

        if let Some(playing) = data.get("media").filter(|value| !value.is_null()) {
            let text = |key: &str| playing[key].as_str().unwrap_or_default().to_string();
            self.media_snapshot = Some(media::Snapshot {
                source: text("source"),
                title: text("title"),
                artist: text("artist"),
                album: playing["album"].as_str().map(str::to_string),
                playing: playing["isPlaying"].as_bool().unwrap_or_default(),
                progress_ms: playing["progressMs"].as_i64(),
                duration_ms: playing["durationMs"].as_i64(),
                volume: playing["volume"].as_u64().map(|volume| volume as u8),
                artwork: cover(self, Some(&text("coverArtUrl"))),
            });
        }
        self.spotify_status = read(data, "spotify")?;
        let url = self
            .spotify_status
            .as_ref()
            .and_then(|s| s.current_cover_art_url.clone());
        self.spotify_art = cover(self, url.as_ref());
        self.spotify_palette = self.spotify_art.as_deref().map(media::album_palette);
        self.spotify_client_config = read(data, "spotifyClientConfig")?;
        self.youtube_status = read(data, "youtube")?;
        let url = self
            .youtube_status
            .as_ref()
            .and_then(|s| s.current_cover_art_url.clone());
        self.youtube_art = cover(self, url.as_ref());
        self.youtube_palette = self.youtube_art.as_deref().map(media::album_palette);
        self.youtube_library = read(data, "youtubeLibrary")?;
        self.spotify_playlists = read(data, "spotifyPlaylists")?;

        if let Some(forecast) = data.get("forecast") {
            self.weather = Some(weather::parse_weather(
                &screen.city,
                &screen.country,
                forecast,
            )?);
            self.weather_status.clear();
        }
        self.snapshot = read(data, "system")?;
        self.ui.performance.ip = read(data, "publicIp")?;
        self.speed_progress = read(data, "speedTest")?;
        self.ai_sessions = read(data, "aiSessions")?;
        self.ai_usage = read(data, "aiUsage")?;
        self.teams_status = read(data, "teams")?.unwrap_or_default();
        self.teams_setup_status = read(data, "teamsSetup")?.unwrap_or_default();
        self.autostart_enabled = Some(false);
        for notice in data["notices"].as_array().into_iter().flatten() {
            let text = |key: &str| notice[key].as_str().unwrap_or_default().to_string();
            let (mark, color) = ui::marks::assistant(&text("provider"));
            self.ui.notices.add(ui::notices::Notice {
                app: "aiStatus".into(),
                mark,
                color,
                title: text("title"),
                text: text("text"),
                lasts: Duration::from_secs(1000),
            });
        }
        self.update_info = read(data, "update")?;
        self.update_prompt = self.update_info.as_ref().is_some_and(|info| info.available);

        // The web app opens on Home, and later screens keep the colors of the cover there.
        self.page = Page::Home;
        if screen.page != "Plugin" {
            self.follow_cover();
        }
        self.page = match screen.page.as_str() {
            "Home" => Page::Home,
            "Spotify" => Page::Spotify,
            "YouTube" => Page::YouTube,
            "System media" => Page::Media,
            "Performance" => Page::Performance,
            "AI status" => Page::AiStatus,
            "Teams" => Page::Teams,
            "VS Code" => Page::Editor,
            "Weather" => Page::Weather,
            "Plugin" => {
                self.plugins = read(data, "plugins")?.unwrap_or_default();
                Page::Plugin(0)
            }
            "Settings" => Page::Settings,
            other => return Err(format!("unknown page {other}")),
        };
        if let Some(section) = &screen.section {
            self.settings_section = section.clone();
            self.ui.settings.scroll_to = Some(screen.scroll);
            let place = self.preferences.clock_location.clone();
            self.ui
                .settings
                .location
                .update(cx, |input, cx| input.set_text(&place, cx));
            self.update_prompt = false;
            for (source, message) in [
                ("App", "App mounted in Tauri environment (main)"),
                ("Tray", "Initializing system tray"),
                ("Scenes", "Active scene: clock"),
            ] {
                let timestamp = screen.now.format("%H:%M:%S").to_string();
                let (message, source) = (message.into(), source.into());
                self.ui.logs.entries.push(crate::log_bus::LogEntry {
                    level: "info",
                    message,
                    timestamp,
                    source,
                });
            }
        }
        let source = match self.page {
            Page::YouTube => ui::player::Source::YouTube,
            _ => ui::player::Source::Spotify,
        };
        match screen.action.as_deref() {
            None => {}
            Some("queue") => {
                self.open_sheet(ui::sheets::Sheet::Queue, window, cx);
                self.queue_arrived(Ok(read(data, "spotifyQueue")?.ok_or("no queue")?));
            }
            Some("playlists") => self.open_sheet(ui::sheets::Sheet::Playlists, window, cx),
            Some("add") => {
                self.open_sheet(ui::sheets::Sheet::Add(source), window, cx);
                if let Some(track) = self.track(source).id {
                    let items = read(data, "spotifyAddPlaylists")?.ok_or("no playlists")?;
                    self.add_playlists_arrived(track, Ok(items));
                }
            }
            Some("explore") => {
                self.open_sheet(ui::sheets::Sheet::Explore, window, cx);
                self.youtube_results = read(data, "youtubeResults")?.unwrap_or_default();
            }
            Some("library") => self.open_sheet(ui::sheets::Sheet::Library, window, cx),
            Some("lyrics") => {
                self.ui.player.lyrics.open = true;
                self.ui.player.lyrics.track = self.track(source).id;
                let id = self.ui.player.lyrics.track.clone();
                self.lyrics_arrived(id.as_deref(), Ok(read(data, "lyrics")?.ok_or("no lyrics")?));
            }
            Some("volume") => self.ui.player.volume_open = true,
            Some("picker") => self.ui.settings.pickers.overlay_open = true,
            Some("form") => self.open_app_form(None, cx),
            Some("edit") => self.open_app_form(self.preferences.custom_views.first().cloned(), cx),
            Some(other) => return Err(format!("unknown action {other}")),
        }
        Ok(())
    }
}
