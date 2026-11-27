use tauri::{Emitter, Manager};
pub use astrodeck_youtube::*;

pub fn init(app: &tauri::AppHandle, state: &YouTubeMusicState) {
    let base = app.path().app_local_data_dir().ok();
    let status_app = app.clone();
    let on_status = std::sync::Arc::new(move |status: YouTubeStatus| {
        let _ = status_app.emit("youtube-status", &status);
        if let Some(state) = status_app.try_state::<crate::AppState>() {
            let payload = serde_json::json!({ "type": "youtubeStatus", "payload": status });
            let _ = state.log_bus.send(payload.to_string());
        }
    });
    let play_app = app.clone();
    let before_play = std::sync::Arc::new(move || {
        let state = play_app.state::<crate::AppState>();
        crate::spotify_desktop::stop(&state.spotify);
    });
    astrodeck_youtube::init(state, base.as_deref(), Some(on_status), Some(before_play));
}
