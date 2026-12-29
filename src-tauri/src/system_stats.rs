use astrodeck_core::system_stats::SystemSnapshot;

#[tauri::command]
pub fn get_system_stats() -> SystemSnapshot {
    astrodeck_core::system_stats::get_system_stats()
}
