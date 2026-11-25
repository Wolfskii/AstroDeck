use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;
use tauri::Manager;

pub use astrodeck_core::{ActionSpec, LayoutConfig, PluginConfig};
use astrodeck_core::plugins::{build_action_registry, collect_plugins_from_dir};

fn builtin_plugins_dir(app_handle: &tauri::AppHandle) -> PathBuf {
    let from_manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("plugins");
    if from_manifest.exists() {
        return from_manifest;
    }

    // Packaged builds bundle `../plugins` as `$RESOURCE/_up_/plugins` (see tauri.conf.json).
    if let Ok(resolved) = app_handle.path().resolve(
        "../plugins",
        tauri::path::BaseDirectory::Resource,
    ) {
        if resolved.exists() {
            return resolved;
        }
        log::warn!("Resolved plugins path missing: {:?}", resolved);
    }

    if let Ok(resource_dir) = app_handle.path().resource_dir() {
        for candidate in [
            resource_dir.join("_up_").join("plugins"),
            resource_dir.join("plugins"),
        ] {
            if candidate.exists() {
                return candidate;
            }
        }
    }

    log::error!("Built-in plugins directory not found; scene layouts will be unavailable");
    PathBuf::from("plugins")
}

fn external_plugins_dir(app_handle: &tauri::AppHandle) -> Option<PathBuf> {
    let home_dir = app_handle.path().home_dir().ok()?;
    let dir = home_dir.join("AstroDeck").join("plugins");
    if let Err(err) = fs::create_dir_all(&dir) {
        log::warn!("Could not create external plugins directory {:?}: {}", dir, err);
        return None;
    }
    Some(dir)
}

pub fn load_plugins(app_handle: &tauri::AppHandle) {
    let builtin_dir = builtin_plugins_dir(app_handle);
    let external_dir = external_plugins_dir(app_handle);

    log::info!("Loading built-in plugins from: {:?}", builtin_dir);
    if let Some(dir) = &external_dir {
        log::info!("Loading external plugins from: {:?}", dir);
    }

    let mut merged: HashMap<String, PluginConfig> = HashMap::new();

    for plugin in collect_plugins_from_dir(&builtin_dir, "builtin") {
        merged.insert(plugin.id.clone(), plugin);
    }

    if let Some(dir) = &external_dir {
        for plugin in collect_plugins_from_dir(dir, "external") {
            if let Some(previous) = merged.get(&plugin.id) {
                log::info!(
                    "External plugin '{}' overrides {} plugin from {:?}",
                    plugin.id,
                    previous.source.kind,
                    previous.source.manifest_path
                );
            }
            merged.insert(plugin.id.clone(), plugin);
        }
    }

    let mut plugins: Vec<PluginConfig> = merged.into_values().collect();
    plugins.sort_by(|a, b| {
        b.priority
            .cmp(&a.priority)
            .then_with(|| a.id.cmp(&b.id))
    });

    let action_registry = build_action_registry(&plugins);

    let state = app_handle.state::<crate::AppState>();
    *state.plugins.lock().expect("failed to lock plugins") = plugins;
    *state
        .plugin_actions
        .lock()
        .expect("failed to lock plugin actions") = action_registry;

    log::info!(
        "Loaded {} plugins total ({} declarative actions)",
        state.plugins.lock().expect("failed to lock plugins").len(),
        state
            .plugin_actions
            .lock()
            .expect("failed to lock plugin actions")
            .len()
    );
}

