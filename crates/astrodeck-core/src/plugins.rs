use crate::{ActionSpec, ButtonConfig, PluginConfig, PluginSourceMeta};
use base64::engine::general_purpose::STANDARD;
use base64::Engine;
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

pub fn build_action_registry(plugins: &[PluginConfig]) -> HashMap<String, ActionSpec> {
    let mut registry = HashMap::new();

    for plugin in plugins {
        for button in &plugin.layout.buttons {
            collect_button_action(&mut registry, button);
        }

        if let Some(media) = plugin.view.media_player.as_ref() {
            for button in [
                media.previous.as_ref(),
                media.play_pause.as_ref(),
                media.next.as_ref(),
                media.like.as_ref(),
            ]
            .into_iter()
            .flatten()
            {
                collect_button_action(&mut registry, button);
            }
        }
    }

    registry
}

fn collect_button_action(registry: &mut HashMap<String, ActionSpec>, button: &ButtonConfig) {
    if let Some(action_spec) = button.action_spec.clone() {
        registry.insert(button.action.clone(), action_spec);
    }
}

pub fn collect_plugins_from_dir(dir: &Path, source_kind: &str) -> Vec<PluginConfig> {
    let entries = match fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(err) => {
            log::warn!("Could not read plugins directory {:?}: {}", dir, err);
            return Vec::new();
        }
    };

    let mut plugins = Vec::new();

    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            if let Some(manifest_path) = plugin_manifest_in_dir(&path) {
                if let Some(plugin) = load_plugin_manifest(&manifest_path, source_kind) {
                    plugins.push(plugin);
                }
            }
            continue;
        }

        if path.extension().and_then(|ext| ext.to_str()) == Some("json") {
            if let Some(plugin) = load_plugin_manifest(&path, source_kind) {
                plugins.push(plugin);
            }
        }
    }

    plugins
}

fn plugin_manifest_in_dir(dir: &Path) -> Option<PathBuf> {
    for candidate in ["plugin.json", "manifest.json"] {
        let path = dir.join(candidate);
        if path.exists() {
            return Some(path);
        }
    }
    None
}

fn load_plugin_manifest(manifest_path: &Path, source_kind: &str) -> Option<PluginConfig> {
    let contents = match fs::read_to_string(manifest_path) {
        Ok(contents) => contents,
        Err(err) => {
            log::error!(
                "Failed to read plugin manifest {:?}: {}",
                manifest_path,
                err
            );
            return None;
        }
    };

    let mut plugin = match serde_json::from_str::<PluginConfig>(&contents) {
        Ok(plugin) => plugin,
        Err(err) => {
            log::error!(
                "Failed to parse plugin manifest {:?}: {}",
                manifest_path,
                err
            );
            return None;
        }
    };

    if let Err(err) = finalize_plugin(&mut plugin, manifest_path, source_kind) {
        log::error!("Failed to normalize plugin {:?}: {}", manifest_path, err);
        return None;
    }

    log::info!(
        "Loaded {} plugin: {} (priority {})",
        source_kind,
        plugin.name,
        plugin.priority
    );
    Some(plugin)
}

fn finalize_plugin(
    plugin: &mut PluginConfig,
    manifest_path: &Path,
    source_kind: &str,
) -> Result<(), String> {
    let base_dir = manifest_path.parent().ok_or_else(|| {
        format!(
            "Plugin manifest {:?} has no parent directory",
            manifest_path
        )
    })?;

    plugin.source = PluginSourceMeta {
        kind: source_kind.to_string(),
        manifest_path: Some(manifest_path.to_string_lossy().to_string()),
        base_dir: Some(base_dir.to_string_lossy().to_string()),
    };

    for button in &mut plugin.layout.buttons {
        finalize_button(button, base_dir, &plugin.id, None)?;
    }

    if let Some(media) = plugin.view.media_player.as_mut() {
        if let Some(button) = media.previous.as_mut() {
            finalize_button(button, base_dir, &plugin.id, Some("previous"))?;
        }
        if let Some(button) = media.play_pause.as_mut() {
            finalize_button(button, base_dir, &plugin.id, Some("playPause"))?;
        }
        if let Some(button) = media.next.as_mut() {
            finalize_button(button, base_dir, &plugin.id, Some("next"))?;
        }
        if let Some(button) = media.like.as_mut() {
            finalize_button(button, base_dir, &plugin.id, Some("like"))?;
        }
    }

    if plugin.view.kind.is_empty() {
        plugin.view.kind = "grid".to_string();
    }

    Ok(())
}

fn finalize_button(
    button: &mut ButtonConfig,
    base_dir: &Path,
    plugin_id: &str,
    fallback_id: Option<&str>,
) -> Result<(), String> {
    if let Some(action_spec) = button.action_spec.as_mut() {
        normalize_action_spec_paths(action_spec, base_dir);
    }

    if let Some(image) = button.image.clone() {
        if is_local_asset_path(&image) {
            let asset_path = base_dir.join(&image);
            match encode_local_asset(&asset_path) {
                Some(data_url) => button.image = Some(data_url),
                None => {
                    log::warn!(
                        "Could not resolve plugin image {:?} for button '{}'",
                        asset_path,
                        button.label
                    );
                }
            }
        }
    }

    if button.action.trim().is_empty() && button.action_spec.is_some() {
        let generated_id = button
            .id
            .clone()
            .or_else(|| fallback_id.map(ToString::to_string))
            .unwrap_or_else(|| slugify(&button.label));
        button.id = Some(generated_id.clone());
        button.action = format!("plugin.{}.{}", plugin_id, generated_id);
    }

    if button.action.trim().is_empty() {
        return Err(format!(
            "Button '{}' is missing both 'action' and 'actionSpec'",
            button.label
        ));
    }

    Ok(())
}

fn normalize_action_spec_paths(action_spec: &mut ActionSpec, base_dir: &Path) {
    match action_spec {
        ActionSpec::OpenPath { path } => {
            if is_local_asset_path(path) {
                let relative = path.clone();
                *path = base_dir.join(relative).to_string_lossy().to_string();
            }
        }
        ActionSpec::Launch { program, .. } => {
            if is_local_asset_path(program) {
                let relative = program.clone();
                *program = base_dir.join(relative).to_string_lossy().to_string();
            }
        }
        ActionSpec::OpenUrl { .. } => {}
    }
}

fn is_local_asset_path(value: &str) -> bool {
    !value.starts_with("http://")
        && !value.starts_with("https://")
        && !value.starts_with("data:")
        && !Path::new(value).is_absolute()
}

fn encode_local_asset(path: &Path) -> Option<String> {
    let bytes = fs::read(path).ok()?;
    let mime = mime_for_path(path);
    Some(format!("data:{};base64,{}", mime, STANDARD.encode(bytes)))
}

fn mime_for_path(path: &Path) -> &'static str {
    match path
        .extension()
        .and_then(|ext| ext.to_str())
        .unwrap_or_default()
    {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "svg" => "image/svg+xml",
        "ico" => "image/x-icon",
        _ => "application/octet-stream",
    }
}

fn slugify(value: &str) -> String {
    let mut slug = String::new();
    let mut prev_dash = false;

    for ch in value.chars() {
        if ch.is_ascii_alphanumeric() {
            slug.push(ch.to_ascii_lowercase());
            prev_dash = false;
        } else if !prev_dash {
            slug.push('-');
            prev_dash = true;
        }
    }

    slug.trim_matches('-').to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_and_registers_declarative_actions() {
        let mut plugin: PluginConfig = serde_json::from_str(
            r#"{"id":"example","name":"Example","layout":{"grid":[1,1],"buttons":[{"label":"Open notes","actionSpec":{"kind":"openPath","path":"notes.txt"}}]}}"#,
        ).unwrap();
        let manifest = Path::new("example").join("plugin.json");
        finalize_plugin(&mut plugin, &manifest, "external").unwrap();
        let button = &plugin.layout.buttons[0];
        assert_eq!(button.action, "plugin.example.open-notes");
        let registry = build_action_registry(&[plugin]);
        match &registry["plugin.example.open-notes"] {
            ActionSpec::OpenPath { path } => {
                assert_eq!(Path::new(path), Path::new("example").join("notes.txt"))
            }
            _ => panic!("wrong action type"),
        }
    }

    #[test]
    fn rejects_buttons_without_actions() {
        let mut plugin: PluginConfig = serde_json::from_str(
            r#"{"id":"example","name":"Example","layout":{"grid":[1,1],"buttons":[{"label":"Broken"}]}}"#,
        ).unwrap();
        assert!(finalize_plugin(&mut plugin, Path::new("plugin.json"), "builtin").is_err());
    }
}
