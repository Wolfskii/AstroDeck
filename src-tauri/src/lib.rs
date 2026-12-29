mod actions;
mod audio_viz;
mod detectors;
mod layout_engine;
mod lyrics;
mod mode_engine;
mod os_media;
mod plugin_engine;
mod prefs;
use astrodeck_spotify::{spotify, spotify_desktop};
mod speed_test;
mod ai_status;
mod system_stats;
mod teams_api;
mod updater;
mod websocket;
mod no_activate;
mod window_prefs;
mod youtube_music;

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use tauri::{Emitter, Manager};
use tauri::image::Image;
use tauri_plugin_opener::OpenerExt;
use tokio::sync::broadcast;

pub use plugin_engine::PluginConfig;

pub struct AppState {
    pub plugins: Mutex<Vec<PluginConfig>>,
    pub plugin_actions: Mutex<HashMap<String, plugin_engine::ActionSpec>>,
    pub active_scene_id: Mutex<String>,
    pub manual_scene_override: Mutex<Option<String>>,
    pub last_matched_ids: Mutex<Vec<String>>,
    pub os_local_media: Mutex<Option<os_media::OsNowPlaying>>,
    pub spotify: Arc<spotify::SpotifyState>,
    pub youtube_music: youtube_music::YouTubeMusicState,
    pub teams_api: teams_api::TeamsState,
    pub log_bus: broadcast::Sender<String>,
}

impl Default for AppState {
    fn default() -> Self {
        Self::new()
    }
}

impl AppState {
    pub fn new() -> Self {
        let (log_tx, _) = broadcast::channel(512);
        Self {
            plugins: Mutex::new(Vec::new()),
            plugin_actions: Mutex::new(HashMap::new()),
            active_scene_id: Mutex::new("clock".to_string()),
            manual_scene_override: Mutex::new(None),
            last_matched_ids: Mutex::new(Vec::new()),
            os_local_media: Mutex::new(None),
            spotify: Arc::new(spotify::SpotifyState::default()),
            youtube_music: youtube_music::YouTubeMusicState::default(),
            teams_api: teams_api::TeamsState::new(),
            log_bus: log_tx,
        }
    }
}

fn init_spotify(app: &tauri::AppHandle, spotify: &Arc<spotify::SpotifyState>) -> Result<(), String> {
    let base = app.path().app_local_data_dir().map_err(|e| e.to_string())?;
    let home = app.path().home_dir().ok();
    let events_app = app.clone();
    let prefs_app = app.clone();
    let hooks = spotify::SpotifyHooks {
        publish_status: Box::new(move |status| {
            let _ = events_app.emit("spotify-status", status);
            if let Some(state) = events_app.try_state::<AppState>() {
                let payload = serde_json::json!({ "type": "spotifyStatus", "payload": status });
                let _ = state.log_bus.send(payload.to_string());
            }
        }),
        pinned_playlists: Box::new(move || prefs::pinned_playlists(&prefs_app)),
    };
    spotify::init_from_paths(spotify, &base, home.as_deref(), hooks)
}

pub fn apply_scene_change(
    app: &tauri::AppHandle,
    state: &AppState,
    requested_scene_id: String,
    manual_override: bool,
) -> Result<(), String> {
    let plugins = state.plugins.lock().map_err(|e| e.to_string())?;

    let target_id = if requested_scene_id == "idle"
        || plugins.iter().any(|p| p.id == requested_scene_id)
    {
        requested_scene_id
    } else {
        "idle".to_string()
    };

    {
        let mut override_state = state
            .manual_scene_override
            .lock()
            .map_err(|e| e.to_string())?;
        if manual_override {
            *override_state = Some(target_id.clone());
        } else {
            *override_state = None;
        }
    }

    {
        let mut current = state.active_scene_id.lock().map_err(|e| e.to_string())?;
        *current = target_id.clone();
    }

    let layout = layout_engine::get_layout(&target_id, &plugins);
    let available_scenes = plugins.iter().map(|p| p.id.clone()).collect();

    let response = SceneResponse {
        active_scene_id: target_id.clone(),
        layout,
        available_scenes,
    };

    if let Err(e) = app.emit("scene-changed", &response) {
        log::error!("Failed to emit scene-changed event: {}", e);
    }

    Ok(())
}

pub fn launch_spotify_auth(app: &tauri::AppHandle, state: &AppState) -> Result<String, String> {
    let listener = spotify::bind_auth_callback(&state.spotify)?;
    let auth_url = spotify::start_auth_flow(&state.spotify)?;
    app.opener()
        .open_url(&auth_url, None::<&str>)
        .map_err(|e| format!("Failed to open browser for Spotify sign-in: {e}"))?;
    let log_bus = state.log_bus.clone();
    let app_handle = app.clone();
    std::thread::spawn(move || {
        let app_state = app_handle.state::<AppState>();
        let spotify_state = &app_state.spotify;
        match spotify::complete_auth_with_listener(spotify_state, listener) {
            Ok(()) => {
                let payload = serde_json::json!({
                    "type": "spotifyStatus",
                    "payload": spotify::get_status(spotify_state).ok(),
                });
                let _ = log_bus.send(payload.to_string());
                log::info!("Spotify authorization completed");
            }
            Err(e) => {
                log::error!("Spotify authorization failed: {}", e);
                let payload = serde_json::json!({
                    "type": "spotifyAuthError",
                    "payload": { "message": e },
                });
                let _ = log_bus.send(payload.to_string());
            }
        }
    });
    Ok(auth_url)
}

/// Plain sync commands run on the main (UI) thread, so commands that wait on the
/// network go through here to keep the window and tray responsive.
async fn run_blocking<T, F>(app: tauri::AppHandle, f: F) -> Result<T, String>
where
    T: Send + 'static,
    F: FnOnce(&AppState) -> Result<T, String> + Send + 'static,
{
    tauri::async_runtime::spawn_blocking(move || f(&app.state::<AppState>()))
        .await
        .map_err(|e| e.to_string())?
}

#[derive(serde::Serialize, Clone)]
pub struct SceneResponse {
    #[serde(rename = "activeSceneId")]
    pub active_scene_id: String,
    pub layout: Option<plugin_engine::LayoutConfig>,
    #[serde(rename = "availableScenes")]
    pub available_scenes: Vec<String>,
}

#[tauri::command]
fn get_active_scene(state: tauri::State<AppState>) -> Result<SceneResponse, String> {
    let scene_id = state
        .active_scene_id
        .lock()
        .map_err(|e| e.to_string())?
        .clone();
    let plugins = state.plugins.lock().map_err(|e| e.to_string())?;

    let layout = layout_engine::get_layout(&scene_id, &plugins);
    let available_scenes = plugins.iter().map(|p| p.id.clone()).collect();

    Ok(SceneResponse {
        active_scene_id: scene_id,
        layout,
        available_scenes,
    })
}

#[tauri::command]
fn execute_action(action: String, app: tauri::AppHandle, state: tauri::State<AppState>) -> Result<(), String> {
    actions::dispatch(&action, &app, &state)
}

#[tauri::command]
fn execute_action_value(
    action: String,
    value: serde_json::Value,
    app: tauri::AppHandle,
    state: tauri::State<AppState>,
) -> Result<(), String> {
    actions::dispatch_value(&action, value, &app, &state)
}

#[tauri::command]
fn get_plugins(state: tauri::State<AppState>) -> Result<Vec<PluginConfig>, String> {
    let plugins = state.plugins.lock().map_err(|e| e.to_string())?;
    Ok(plugins.clone())
}

/// Manually override the active scene from the settings/debug window.
#[tauri::command]
fn set_active_scene(scene_id: String, state: tauri::State<AppState>, app: tauri::AppHandle) -> Result<(), String> {
    apply_scene_change(&app, &state, scene_id, true)
}

/// Forward a JSON-encoded LogEntry from the Tauri webview to the WS log bus
/// so that browser clients at http://localhost:1420 can receive live logs.
#[tauri::command]
fn log_to_bus(entry: String, state: tauri::State<AppState>) -> Result<(), String> {
    let _ = state.log_bus.send(entry);
    Ok(())
}

#[tauri::command]
fn get_os_now_playing(state: tauri::State<AppState>) -> Option<os_media::OsNowPlaying> {
    os_media::current_local(&state)
}

#[tauri::command]
fn get_output_volume() -> Result<u8, String> {
    os_media::get_output_volume()
}

#[tauri::command]
fn get_teams_setup_status() -> teams_api::TeamsSetupStatus {
    teams_api::setup_status()
}

#[tauri::command]
fn get_teams_status(state: tauri::State<AppState>) -> teams_api::TeamsStatus {
    teams_api::status(&state.teams_api)
}

#[tauri::command]
fn setup_teams_integration() -> Result<teams_api::TeamsSetupStatus, String> {
    teams_api::setup()
}

#[tauri::command]
async fn get_spotify_status(
    fresh: Option<bool>,
    app: tauri::AppHandle,
) -> Result<spotify::SpotifyStatus, String> {
    run_blocking(app, move |state| {
        if fresh.unwrap_or(false) {
            spotify::get_status_fresh(&state.spotify)
        } else {
            spotify::get_status(&state.spotify)
        }
    })
    .await
}

#[tauri::command]
async fn get_lyrics(
    track_id: String,
    title: String,
    artist: String,
    album: Option<String>,
    duration_ms: Option<u64>,
    provider_order: Vec<String>,
    app: tauri::AppHandle,
) -> Result<lyrics::LyricsDocument, String> {
    run_blocking(app, move |_| {
        lyrics::fetch(
            &provider_order,
            &track_id,
            &title,
            &artist,
            album.as_deref(),
            duration_ms,
        )
    })
    .await
}

#[tauri::command]
async fn search_youtube_music(
    query: String,
    app: tauri::AppHandle,
) -> Result<Vec<youtube_music::YouTubeSearchTrack>, String> {
    run_blocking(app, move |state| youtube_music::search(&state.youtube_music, &query)).await
}

#[tauri::command]
async fn discover_youtube_music(
    category: String,
    app: tauri::AppHandle,
) -> Result<Vec<youtube_music::YouTubeSearchTrack>, String> {
    run_blocking(app, move |state| {
        youtube_music::discover(&state.youtube_music, &category)
    })
    .await
}

#[tauri::command]
fn get_youtube_music_status(
    state: tauri::State<AppState>,
) -> youtube_music::YouTubeStatus {
    youtube_music::status(&state.youtube_music)
}

#[tauri::command]
fn get_youtube_music_library(
    state: tauri::State<AppState>,
) -> Result<youtube_music::YouTubeLocalLibrary, String> {
    youtube_music::get_library(&state.youtube_music)
}

#[tauri::command]
fn save_youtube_music_track(
    track: youtube_music::YouTubeSearchTrack,
    state: tauri::State<AppState>,
) -> Result<youtube_music::YouTubeLocalLibrary, String> {
    youtube_music::save_track(&state.youtube_music, track)
}

#[tauri::command]
fn create_youtube_music_playlist(
    name: String,
    state: tauri::State<AppState>,
) -> Result<youtube_music::YouTubeLocalLibrary, String> {
    youtube_music::create_playlist(&state.youtube_music, name)
}

#[tauri::command]
fn add_youtube_music_track_to_playlist(
    playlist_id: String,
    track_id: String,
    state: tauri::State<AppState>,
) -> Result<youtube_music::YouTubeLocalLibrary, String> {
    youtube_music::add_track_to_playlist(&state.youtube_music, playlist_id, track_id)
}

#[tauri::command]
fn remove_youtube_music_track_from_playlist(
    playlist_id: String,
    track_id: String,
    state: tauri::State<AppState>,
) -> Result<youtube_music::YouTubeLocalLibrary, String> {
    youtube_music::remove_track_from_playlist(&state.youtube_music, playlist_id, track_id)
}

#[tauri::command]
fn add_current_youtube_music_track_to_playlist(
    playlist_id: String,
    state: tauri::State<AppState>,
) -> Result<youtube_music::YouTubeLocalLibrary, String> {
    youtube_music::add_current_track_to_playlist(&state.youtube_music, playlist_id)
}

#[tauri::command]
fn play_youtube_music(
    track: youtube_music::YouTubeSearchTrack,
    playlist_id: Option<String>,
    state: tauri::State<AppState>,
) -> Result<(), String> {
    youtube_music::play(&state.youtube_music, track, playlist_id)
}

#[tauri::command]
fn toggle_youtube_music_play(
    state: tauri::State<AppState>,
) -> Result<(), String> {
    youtube_music::toggle_play(&state.youtube_music)
}

#[tauri::command]
fn set_youtube_music_volume(
    volume_percent: u8,
    state: tauri::State<AppState>,
) -> Result<u8, String> {
    youtube_music::set_volume(&state.youtube_music, volume_percent)
}

#[tauri::command]
fn seek_youtube_music(
    position_ms: u64,
    state: tauri::State<AppState>,
) -> Result<(), String> {
    youtube_music::seek(&state.youtube_music, position_ms)
}

#[tauri::command]
fn peek_spotify_skip_track(
    direction: String,
    state: tauri::State<AppState>,
) -> Option<spotify::TrackPreview> {
    spotify::apply_optimistic_skip(&state.spotify, &direction)
}

#[tauri::command]
fn set_spotify_volume(
    volume_percent: u8,
    state: tauri::State<AppState>,
) -> Result<u8, String> {
    let next = spotify::set_volume(&state.spotify, volume_percent.clamp(0, 100), None)?;
    if let Ok(status) = spotify::get_status(&state.spotify) {
        let payload = serde_json::json!({
            "type": "spotifyStatus",
            "payload": status,
        });
        let _ = state.log_bus.send(payload.to_string());
    }
    Ok(next)
}

#[tauri::command]
fn start_spotify_auth(app: tauri::AppHandle, state: tauri::State<AppState>) -> Result<String, String> {
    launch_spotify_auth(&app, &state)
}

#[tauri::command]
fn disconnect_spotify(state: tauri::State<AppState>) -> Result<(), String> {
    spotify::disconnect(&state.spotify)
}

#[tauri::command]
fn get_spotify_client_config(
    state: tauri::State<AppState>,
) -> Result<spotify::SpotifyClientConfigResponse, String> {
    Ok(spotify::get_client_config_for_ui(&state.spotify))
}

#[tauri::command]
fn set_spotify_client_id(client_id: String, state: tauri::State<AppState>) -> Result<(), String> {
    spotify::set_client_id_from_settings(&state.spotify, &client_id)?;
    if let Ok(status) = spotify::get_status(&state.spotify) {
        let payload = serde_json::json!({
            "type": "spotifyStatus",
            "payload": status,
        });
        let _ = state.log_bus.send(payload.to_string());
    }
    Ok(())
}

#[tauri::command]
async fn list_spotify_playlists(
    offset: Option<u32>,
    limit: Option<u32>,
    app: tauri::AppHandle,
) -> Result<spotify::SpotifyPlaylistPage, String> {
    run_blocking(app, move |state| {
        spotify::list_playlists(&state.spotify, offset.unwrap_or(0), limit.unwrap_or(50))
    })
    .await
}

#[tauri::command]
async fn play_spotify_playlist(
    playlist: String,
    app: tauri::AppHandle,
) -> Result<(), String> {
    run_blocking(app, move |state| {
        youtube_music::pause(&state.youtube_music);
        spotify::play_playlist(&state.spotify, &playlist)?;
        if let Ok(status) = spotify::get_status_fresh(&state.spotify) {
            let payload = serde_json::json!({
                "type": "spotifyStatus",
                "payload": status,
            });
            let _ = state.log_bus.send(payload.to_string());
        }
        Ok(())
    })
    .await
}

#[tauri::command]
async fn get_spotify_queue(
    offset: Option<u32>,
    limit: Option<u32>,
    app: tauri::AppHandle,
) -> Result<spotify::SpotifyQueueView, String> {
    run_blocking(app, move |state| {
        spotify::get_queue(&state.spotify, offset.unwrap_or(0), limit.unwrap_or(50).min(100))
    })
    .await
}

#[tauri::command]
async fn move_spotify_queue_item(
    from: usize,
    to: usize,
    item_id: String,
    app: tauri::AppHandle,
) -> Result<(), String> {
    run_blocking(app, move |state| {
        spotify::move_queue_item(&state.spotify, from, to, &item_id)
    })
    .await
}

#[tauri::command]
async fn remove_spotify_queue_item(
    index: usize,
    item_id: String,
    app: tauri::AppHandle,
) -> Result<(), String> {
    run_blocking(app, move |state| {
        spotify::remove_queue_item(&state.spotify, index, &item_id)
    })
    .await
}

#[tauri::command]
async fn play_spotify_queue_item(
    index: usize,
    item_id: String,
    app: tauri::AppHandle,
) -> Result<(), String> {
    run_blocking(app, move |state| {
        youtube_music::pause(&state.youtube_music);
        spotify::play_queue_item(&state.spotify, index, &item_id)
    })
    .await
}

#[tauri::command]
async fn list_spotify_add_playlists(
    track_id: String,
    app: tauri::AppHandle,
) -> Result<Vec<spotify::SpotifyAddPlaylist>, String> {
    run_blocking(app, move |state| {
        spotify::list_add_playlists(&state.spotify, &track_id)
    })
    .await
}

#[tauri::command]
async fn set_spotify_playlist_track(
    playlist_id: String,
    track_id: String,
    add: bool,
    app: tauri::AppHandle,
) -> Result<Vec<spotify::SpotifyAddPlaylist>, String> {
    run_blocking(app, move |state| {
        spotify::set_playlist_track(&state.spotify, &playlist_id, &track_id, add)
    })
    .await
}

#[tauri::command]
async fn create_spotify_playlist(
    name: String,
    track_id: Option<String>,
    app: tauri::AppHandle,
) -> Result<Vec<spotify::SpotifyAddPlaylist>, String> {
    run_blocking(app, move |state| {
        spotify::create_owned_playlist(&state.spotify, &name, track_id.as_deref())
    })
    .await
}

#[tauri::command]
async fn get_spotify_lyrics(
    track_id: Option<String>,
    app: tauri::AppHandle,
) -> Result<spotify::SpotifyTrackLyrics, String> {
    run_blocking(app, move |state| {
        let track_id = track_id
            .map(|id| id.trim().to_string())
            .filter(|id| !id.is_empty())
            .or_else(|| {
                spotify::get_status(&state.spotify)
                    .ok()
                    .and_then(|status| status.current_item_id)
            })
            .ok_or_else(|| "Spotify has no current track for lyrics".to_string())?;
        spotify::get_track_lyrics(&state.spotify, &track_id)
    })
    .await
}

#[tauri::command]
fn set_spotify_auth_mode(
    auth_mode: spotify::SpotifyAuthMode,
    state: tauri::State<AppState>,
) -> Result<(), String> {
    spotify::set_auth_mode_from_settings(&state.spotify, auth_mode)?;
    if let Ok(status) = spotify::get_status(&state.spotify) {
        let payload = serde_json::json!({
            "type": "spotifyStatus",
            "payload": status,
        });
        let _ = state.log_bus.send(payload.to_string());
    }
    Ok(())
}

const WINDOW_ICON_PNG: &[u8] = include_bytes!("../icons/128x128.png");

fn apply_window_icon(window: &tauri::WebviewWindow) {
    if let Ok(icon) = Image::from_bytes(WINDOW_ICON_PNG) {
        let _ = window.set_icon(icon);
    }
}

/// Create or focus the dedicated settings window from the tray or buttons.
#[tauri::command]
fn open_settings_window(app: tauri::AppHandle) -> Result<(), String> {
    let label = "settings";

    if let Some(window) = app.get_webview_window(label) {
        let _ = window.show();
        let _ = window.unminimize();
        let _ = window.set_focus();
        return Ok(());
    }

    // Use the same app URL as the main window; in dev this is mapped to the Vite dev server
    // via `build.devUrl` in `tauri.conf.json`.
    tauri::WebviewWindowBuilder::new(&app, label, tauri::WebviewUrl::App("index.html".into()))
    .title("AstroDeck Settings")
    .inner_size(900.0, 700.0)
    .resizable(true)
    .build()
    .map_err(|e| e.to_string())?;

    if let Some(window) = app.get_webview_window(label) {
        apply_window_icon(&window);
        window_prefs::apply_taskbar_button(&window, prefs::hide_taskbar_icon(&app));
    }

    Ok(())
}

#[tauri::command]
fn persist_window_state(app: tauri::AppHandle) -> Result<(), String> {
    window_prefs::persist(&app);
    Ok(())
}

#[tauri::command]
fn begin_text_input() {
    no_activate::begin_text_input();
}

#[tauri::command]
fn end_text_input() {
    no_activate::end_text_input();
}

#[tauri::command]
fn show_main_window_no_activate(app: tauri::AppHandle) -> Result<(), String> {
    let window = app
        .get_webview_window("main")
        .ok_or_else(|| "Main window is not available".to_string())?;
    no_activate::show_without_activating(&window)?;
    window_prefs::refresh_taskbar_button(&app);
    Ok(())
}

#[tauri::command]
fn restore_window_show_state(app: tauri::AppHandle) -> Result<(), String> {
    if let Some(window) = app.get_webview_window("main") {
        window_prefs::restore_show_state(&window, prefs::start_fullscreen(&app));
    }
    Ok(())
}

#[tauri::command]
fn quit_app(app: tauri::AppHandle) {
    window_prefs::persist(&app);
    app.exit(0);
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let _ = dotenv::dotenv();
    env_logger::init();

    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .plugin(window_prefs::plugin())
        .plugin(tauri_plugin_autostart::Builder::new().build())
        .manage(AppState::new())
        .invoke_handler(tauri::generate_handler![
            get_active_scene,
            execute_action,
            execute_action_value,
            get_plugins,
            set_active_scene,
            log_to_bus,
            get_os_now_playing,
            system_stats::get_system_stats,
            ai_status::get_ai_sessions,
            ai_status::get_ai_usage,
            prefs::set_copilot_token,
            prefs::get_pinned_playlists,
            prefs::set_playlist_pinned,
            get_output_volume,
            get_teams_setup_status,
            get_teams_status,
            setup_teams_integration,
            get_spotify_status,
            get_lyrics,
            search_youtube_music,
            discover_youtube_music,
            get_youtube_music_status,
            get_youtube_music_library,
            save_youtube_music_track,
            create_youtube_music_playlist,
            add_youtube_music_track_to_playlist,
            remove_youtube_music_track_from_playlist,
            add_current_youtube_music_track_to_playlist,
            play_youtube_music,
            toggle_youtube_music_play,
            set_youtube_music_volume,
            seek_youtube_music,
            peek_spotify_skip_track,
            set_spotify_volume,
            start_spotify_auth,
            disconnect_spotify,
            get_spotify_client_config,
            set_spotify_client_id,
            set_spotify_auth_mode,
            list_spotify_playlists,
            play_spotify_playlist,
            get_spotify_queue,
            move_spotify_queue_item,
            remove_spotify_queue_item,
            play_spotify_queue_item,
            list_spotify_add_playlists,
            set_spotify_playlist_track,
            create_spotify_playlist,
            get_spotify_lyrics,
            open_settings_window,
            persist_window_state,
            restore_window_show_state,
            show_main_window_no_activate,
            begin_text_input,
            end_text_input,
            quit_app,
            updater::get_app_version,
            updater::check_for_app_update,
            updater::download_and_install_update,
            prefs::get_update_popups_enabled,
            prefs::set_update_popups_enabled,
            prefs::get_skipped_update_version,
            prefs::set_skipped_update_version,
            prefs::get_start_minimized,
            prefs::set_start_minimized,
            prefs::get_hide_taskbar_icon,
            prefs::set_hide_taskbar_icon,
            prefs::get_custom_views,
            prefs::set_custom_views,
            prefs::get_disabled_apps,
            prefs::set_app_enabled,
            prefs::get_start_fullscreen,
            prefs::set_start_fullscreen,
            prefs::get_scene_background,
            prefs::set_scene_background,
            prefs::get_show_settings_terminal,
            prefs::set_show_settings_terminal,
            prefs::get_controls_backdrop_enabled,
            prefs::set_controls_backdrop_enabled,
            prefs::get_controls_transparency,
            prefs::set_controls_transparency,
            prefs::get_controls_overlay_color,
            prefs::set_controls_overlay_color,
            prefs::get_controls_overlay_custom,
            prefs::set_controls_overlay_custom,
            prefs::get_audio_visualizer_enabled,
            prefs::set_audio_visualizer_enabled,
            prefs::get_performance_frosted,
            prefs::set_performance_frosted,
            prefs::get_speed_test_provider,
            prefs::set_speed_test_provider,
            speed_test::start_speed_test,
            speed_test::cancel_speed_test,
            prefs::get_audio_visualizer_status,
            prefs::set_audio_visualizer_emit,
            prefs::get_settings_theme,
            prefs::set_settings_theme,
            prefs::get_clock_settings,
            prefs::set_clock_settings,
            prefs::get_auto_switch_scenes,
            prefs::set_auto_switch_scene,
        ])
        .on_window_event(|window, event| {
            if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                api.prevent_close();
                let _ = window.hide();
                window_prefs::persist(window.app_handle());
            }
        })
        .setup(|app| {
            let app_handle = app.handle().clone();

            if let Some(window) = app.get_webview_window("main") {
                apply_window_icon(&window);
                no_activate::install(&window);
                window_prefs::apply_launch_state(
                    &window,
                    prefs::start_minimized(&app_handle),
                    prefs::start_fullscreen(&app_handle),
                );
                window_prefs::apply_taskbar_button(&window, prefs::hide_taskbar_icon(&app_handle));
            }

            plugin_engine::load_plugins(&app_handle);
            detectors::start_detection_loop(app_handle.clone());
            os_media::start(app_handle.clone());
            crate::audio_viz::sync(&app_handle, prefs::audio_visualizer_enabled(&app_handle));
            init_spotify(&app_handle, &app.state::<AppState>().spotify)?;
            youtube_music::init(&app_handle, &app.state::<AppState>().youtube_music);
            teams_api::init(&app_handle, &app.state::<AppState>().teams_api);

            // Start WebSocket log bus so browser clients see live logs
            let log_tx = app.state::<AppState>().log_bus.clone();
            let port = std::env::var("WEBSOCKET_PORT")
                .unwrap_or_else(|_| "3211".to_string())
                .parse::<u16>()
                .unwrap_or(3211);
            let ws_app_handle = app_handle.clone();

            tauri::async_runtime::spawn(async move {
                websocket::start_log_bus(port, ws_app_handle, log_tx).await;
            });

            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("error running AstroDeck");
}
