use crate::plugin_engine::PluginConfig;
use crate::{AppState, SceneResponse};
use tauri::{Emitter, Manager};

fn is_presence_scene(id: &str) -> bool {
    matches!(id, "teams" | "spotify" | "vscode" | "media")
}

fn emit_scene(app_handle: &tauri::AppHandle, scene_id: String, plugins: &[PluginConfig]) {
    let layout = crate::layout_engine::get_layout(&scene_id, plugins);
    let available_scenes: Vec<String> = plugins.iter().map(|p| p.id.clone()).collect();
    let response = SceneResponse {
        active_scene_id: scene_id,
        layout,
        available_scenes,
    };
    if let Err(e) = app_handle.emit("scene-changed", &response) {
        log::error!("Failed to emit scene-changed event: {}", e);
    }
}

/// Given a list of matched plugin IDs from detectors, resolve the highest-priority
/// active scene. Emits a `scene-changed` event if the scene actually changed.
pub fn resolve(app_handle: &tauri::AppHandle, matched_ids: &[String]) {
    let state = app_handle.state::<AppState>();
    let plugins = state.plugins.lock().expect("failed to lock plugins");
    let has_presence = matched_ids.iter().any(|id| is_presence_scene(id));

    if !has_presence {
        let sticky = state
            .manual_scene_override
            .lock()
            .ok()
            .and_then(|guard| guard.clone())
            .filter(|id| id == "clock");
        if let Some(scene) = sticky {
            let mut current = state.active_scene_id.lock().expect("failed to lock scene id");
            if *current != scene {
                *current = scene.clone();
                emit_scene(app_handle, scene, &plugins);
            }
            return;
        }
        if let Ok(mut override_state) = state.manual_scene_override.lock() {
            *override_state = None;
        }
    } else if let Some(override_scene) = state
        .manual_scene_override
        .lock()
        .expect("failed to lock manual override")
        .clone()
    {
        let mut current = state.active_scene_id.lock().expect("failed to lock scene id");
        if *current != override_scene {
            *current = override_scene.clone();
            emit_scene(app_handle, override_scene, &plugins);
        }
        return;
    }

    let best = plugins
        .iter()
        .filter(|p| matched_ids.contains(&p.id))
        .max_by_key(|p| p.priority);

    let new_scene_id = best
        .map(|p| p.id.clone())
        .unwrap_or_else(|| "clock".to_string());

    let mut current = state.active_scene_id.lock().expect("failed to lock scene id");
    if *current != new_scene_id {
        log::info!("Scene changed: {} -> {}", *current, new_scene_id);
        *current = new_scene_id.clone();
        emit_scene(app_handle, new_scene_id, &plugins);
    }
}

pub use astrodeck_core::detection::should_match_plugin;
