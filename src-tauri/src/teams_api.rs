use tauri::{Emitter, Manager};
pub use astrodeck_core::teams::{command, setup, setup_status, status, TeamsState, TeamsStatus, TeamsSetupStatus};

pub fn init(app: &tauri::AppHandle, state: &TeamsState) {
    let Ok(base) = app.path().app_local_data_dir() else { return };
    let Ok(token) = astrodeck_core::teams::initialize(state, &base) else { return };
    let app = app.clone();
    let callback = std::sync::Arc::new(move |status| { let _ = app.emit("teams-status", status); });
    tauri::async_runtime::spawn(astrodeck_core::teams::connection_loop(callback, state.clone(), token));
}
