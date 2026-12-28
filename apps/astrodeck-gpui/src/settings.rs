//! Small, explicit changes to the shared preference file.
use astrodeck_core::preferences::AppPreferences;
use serde_json::{Map, Value};
use std::{
    io::Write,
    path::{Path, PathBuf},
};

#[derive(Clone)]
pub enum Change {
    LyricsProviderOrder(Vec<String>),
    ShowSettingsTerminal(bool),
    StartMinimized(bool),
    StartFullscreen(bool),
    HideTaskbar(bool),
    TemperatureUnit(&'static str),
    ClockColor(String),
    ClockBackgroundColor(String),
    ClockBorder(bool),
    ClockBorderColor(String),
    ClockBorderWidth(u8),
    WeatherCard(bool),
    ClockBackground(bool),
    ClockLocation(String),
    SceneBackground(String),
    SettingsTheme(String),
    ControlsBackdrop(bool),
    ControlsTransparency(u8),
    ControlsOverlayColor(String),
    ControlsOverlayCustom(bool),
    SpeedTestProvider(String),
    PerformanceFrosted(bool),
    AudioVisualizer(bool),
    ShowUpdatePopups(bool),
    SkippedUpdate(String),
    CustomViews(Vec<astrodeck_core::preferences::CustomViewPref>),
    CopilotToken(String),
    AiProvider { id: &'static str, shown: bool },
    AiNotifyDone(bool),
    AiNotifyLimits(bool),
    PinPlaylist { id: String, pinned: bool },
    AppEnabled { id: String, enabled: bool },
}

impl Change {
    /// A later change of the same kind makes this one pointless.
    pub fn replaces(&self, earlier: &Self) -> bool {
        let several = matches!(
            self,
            Self::PinPlaylist { .. } | Self::AppEnabled { .. } | Self::AiProvider { .. }
        );
        !several && std::mem::discriminant(self) == std::mem::discriminant(earlier)
    }
}

pub const DEFAULT_LYRICS_PROVIDER_ORDER: [&str; 4] = ["lrclib", "musixmatch", "kugou", "netease"];

pub fn load_lyrics_provider_order(path: &Path) -> Vec<String> {
    let parsed = std::fs::read(path)
        .ok()
        .and_then(|bytes| serde_json::from_slice::<Value>(&bytes).ok())
        .and_then(|value| value.get("lyrics_provider_order").cloned())
        .and_then(|value| serde_json::from_value::<Vec<String>>(value).ok());
    parsed
        .filter(|order| {
            order.len() == DEFAULT_LYRICS_PROVIDER_ORDER.len()
                && DEFAULT_LYRICS_PROVIDER_ORDER.iter().all(|provider| {
                    order
                        .iter()
                        .filter(|item| item.as_str() == *provider)
                        .count()
                        == 1
                })
        })
        .unwrap_or_else(|| {
            DEFAULT_LYRICS_PROVIDER_ORDER
                .iter()
                .map(|id| (*id).into())
                .collect()
        })
}

pub fn path() -> Option<PathBuf> {
    #[cfg(debug_assertions)]
    if let Some(path) = std::env::var_os("ASTRODECK_GPUI_PREFERENCES") {
        return Some(PathBuf::from(path));
    }
    dirs::data_local_dir().map(|base| base.join("com.astrodeck.app").join("preferences.json"))
}

pub fn apply(path: &Path, change: Change) -> Result<AppPreferences, String> {
    let mut object = match std::fs::read(path) {
        Ok(bytes) => serde_json::from_slice::<Value>(&bytes)
            .map_err(|_| "Preferences are not valid JSON".to_string())?
            .as_object()
            .cloned()
            .ok_or("Preferences must be a JSON object")?,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Map::new(),
        Err(error) => return Err(format!("Could not read preferences: {error}")),
    };
    // Do not overwrite a file that the app itself cannot parse.
    serde_json::from_value::<AppPreferences>(Value::Object(object.clone()))
        .map_err(|_| "Preferences have an unsupported format")?;
    edit(&mut object, change)?;
    let value = Value::Object(object);
    let prefs = serde_json::from_value::<AppPreferences>(value.clone())
        .map_err(|_| "Preferences have an unsupported format")?;
    let parent = path.parent().ok_or("Invalid preferences path")?;
    std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    let mut file = tempfile::NamedTempFile::new_in(parent).map_err(|e| e.to_string())?;
    if let Ok(metadata) = std::fs::metadata(path) {
        file.as_file()
            .set_permissions(metadata.permissions())
            .map_err(|e| e.to_string())?;
    }
    serde_json::to_writer_pretty(&mut file, &value).map_err(|e| e.to_string())?;
    file.write_all(b"\n")
        .and_then(|_| file.as_file().sync_all())
        .map_err(|e| e.to_string())?;
    file.persist(path)
        .map_err(|e| format!("Could not save preferences: {}", e.error))?;
    Ok(prefs)
}

/// The preferences as they will be once `change` is saved.
pub fn preview(preferences: &AppPreferences, change: Change) -> Result<AppPreferences, String> {
    let Ok(Value::Object(mut object)) = serde_json::to_value(preferences) else {
        return Err("Preferences have an unsupported format".into());
    };
    edit(&mut object, change)?;
    serde_json::from_value(Value::Object(object))
        .map_err(|_| "Preferences have an unsupported format".into())
}

fn edit(object: &mut Map<String, Value>, change: Change) -> Result<(), String> {
    match change {
        Change::ShowSettingsTerminal(value) => {
            object.insert("show_settings_terminal".into(), value.into());
        }
        Change::LyricsProviderOrder(order)
            if order.len() == DEFAULT_LYRICS_PROVIDER_ORDER.len()
                && DEFAULT_LYRICS_PROVIDER_ORDER.iter().all(|provider| {
                    order
                        .iter()
                        .filter(|item| item.as_str() == *provider)
                        .count()
                        == 1
                }) =>
        {
            object.insert(
                "lyrics_provider_order".into(),
                serde_json::to_value(order).map_err(|error| error.to_string())?,
            );
        }
        Change::StartMinimized(value) => {
            object.insert("start_minimized".into(), value.into());
        }
        Change::StartFullscreen(value) => {
            object.insert("start_fullscreen".into(), value.into());
        }
        Change::HideTaskbar(value) => {
            object.insert("hide_taskbar_icon".into(), value.into());
        }
        Change::TemperatureUnit(value) if matches!(value, "celsius" | "fahrenheit") => {
            object.insert("temperature_unit".into(), value.into());
        }
        Change::ClockColor(value) if valid_hex_color(&value) => {
            object.insert("clock_digit_color".into(), value.into());
        }
        Change::ClockBackgroundColor(value) if valid_hex_color(&value) => {
            object.insert("clock_bg_color".into(), value.into());
        }
        Change::ClockBorder(value) => {
            object.insert("clock_digit_border".into(), value.into());
        }
        Change::ClockBorderColor(value) if valid_hex_color(&value) => {
            object.insert("clock_digit_border_color".into(), value.into());
        }
        Change::ClockBorderWidth(value) if (1..=16).contains(&value) => {
            object.insert("clock_digit_border_width".into(), value.into());
        }
        Change::WeatherCard(value) => {
            object.insert("clock_weather_card".into(), value.into());
        }
        Change::ClockBackground(value) => {
            object.insert("clock_bg_color_custom".into(), value.into());
        }
        Change::ClockLocation(value) if value.len() <= 120 && !value.contains('\0') => {
            object.insert("clock_location".into(), value.trim().into());
        }
        Change::SceneBackground(value)
            if crate::ui::settings::BACKGROUNDS
                .iter()
                .any(|known| known.0 == value) =>
        {
            object.insert("scene_background".into(), value.into());
        }
        Change::SettingsTheme(value) if matches!(value.as_str(), "system" | "light" | "dark") => {
            object.insert("settings_theme".into(), value.into());
        }
        Change::ControlsBackdrop(value) => {
            object.insert("controls_backdrop".into(), value.into());
        }
        Change::ControlsTransparency(value) if value <= 100 => {
            object.insert("controls_transparency".into(), value.into());
        }
        Change::ControlsOverlayColor(value) if valid_hex_color(&value) => {
            object.insert("controls_overlay_color".into(), value.into());
        }
        Change::ControlsOverlayCustom(value) => {
            object.insert("controls_overlay_custom".into(), value.into());
        }
        Change::CopilotToken(value) if value.len() <= 2048 && !value.contains('\0') => {
            object.insert("copilot_token".into(), value.trim().into());
        }
        Change::AiProvider { id, shown } => {
            let known = object.get("ai_providers").cloned();
            let known = known.and_then(|known| serde_json::from_value::<Vec<String>>(known).ok());
            let known = known.unwrap_or_else(astrodeck_core::preferences::default_ai_providers);
            let providers = crate::ai_status::PROVIDERS
                .iter()
                .map(|provider| provider.id);
            let shown: Vec<&str> = providers
                .filter(|&one| {
                    if one == id {
                        shown
                    } else {
                        known.iter().any(|known| known == one)
                    }
                })
                .collect();
            object.insert("ai_providers".into(), shown.into());
        }
        Change::AiNotifyDone(value) => {
            object.insert("ai_notify_done".into(), value.into());
        }
        Change::AiNotifyLimits(value) => {
            object.insert("ai_notify_limits".into(), value.into());
        }
        Change::SpeedTestProvider(value)
            if matches!(value.as_str(), "cloudflare" | "fast" | "bredbandskollen") =>
        {
            object.insert("speed_test_provider".into(), value.into());
        }
        Change::PerformanceFrosted(value) => {
            object.insert("performance_frosted".into(), value.into());
        }
        Change::AudioVisualizer(value) => {
            object.insert("audio_visualizer".into(), value.into());
        }
        Change::ShowUpdatePopups(value) => {
            object.insert("show_update_popups".into(), value.into());
        }
        Change::SkippedUpdate(value) => {
            object.insert(
                "skipped_update_version".into(),
                value.trim().trim_start_matches('v').into(),
            );
        }
        Change::CustomViews(value) if value.len() > 30 => {
            return Err("You can add up to 30 apps".into())
        }
        Change::CustomViews(value) => {
            let mut views = Vec::with_capacity(value.len());
            let mut ids = std::collections::HashSet::new();
            for mut view in value {
                view.id = view.id.trim().to_string();
                view.name = view.name.trim().to_string();
                view.url = normalize_url(&view.url)?;
                if view.id.is_empty()
                    || view.id.len() > 64
                    || !view
                        .id
                        .bytes()
                        .all(|byte| byte.is_ascii_alphanumeric() || b"-_".contains(&byte))
                    || !ids.insert(view.id.clone())
                    || view.name.is_empty()
                    || view.name.chars().count() > 40
                {
                    return Err("Custom app name or id is invalid".into());
                }
                if !valid_hex_color(&view.color) {
                    view.color = "#38bdf8".into();
                }
                if !valid_custom_icon(&view.icon) {
                    view.icon = "globe".into();
                }
                views.push(view);
            }
            object.insert(
                "custom_views".into(),
                serde_json::to_value(views).map_err(|e| e.to_string())?,
            );
        }
        Change::PinPlaylist { id, pinned } if !id.is_empty() && id.len() <= 256 => {
            let mut items = object
                .get("pinned_playlists")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();
            items.retain(|item| item.as_str() != Some(id.as_str()));
            if pinned {
                items.insert(0, Value::String(id));
            }
            object.insert("pinned_playlists".into(), Value::Array(items));
        }
        Change::AppEnabled { id, enabled } => {
            let valid_id = !id.is_empty()
                && id.len() <= 64
                && id
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || b"-_".contains(&byte));
            if !valid_id {
                return Err("Unsupported app id".into());
            }
            let mut disabled = object
                .get("disabled_apps")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();
            disabled.retain(|item| item.as_str() != Some(id.as_str()));
            if !enabled {
                disabled.push(id.into());
            }
            object.insert("disabled_apps".into(), disabled.into());
        }
        _ => return Err("Unsupported preference value".into()),
    }
    Ok(())
}

fn valid_hex_color(value: &str) -> bool {
    value.len() == 7
        && value.starts_with('#')
        && value[1..].bytes().all(|byte| byte.is_ascii_hexdigit())
}

fn valid_custom_icon(value: &str) -> bool {
    crate::ui::glyphs::VIEW_ICONS
        .iter()
        .any(|icon| icon.0 == value)
}

fn normalize_url(value: &str) -> Result<String, String> {
    let value = value.trim();
    if value.is_empty() || value.len() > 2000 {
        return Err("Enter a website address of 1 to 2000 characters".into());
    }
    let candidate = if value.contains("://") {
        value.to_string()
    } else {
        format!("https://{value}")
    };
    let url =
        url::Url::parse(&candidate).map_err(|_| "Enter a valid website address".to_string())?;
    if !matches!(url.scheme(), "http" | "https")
        || url.host_str().is_none()
        || !url.username().is_empty()
        || url.password().is_some()
    {
        return Err(
            "Website addresses must use http or https and cannot include credentials".into(),
        );
    }
    Ok(url.to_string())
}

pub fn normalize_custom_url(value: &str) -> Result<String, String> {
    normalize_url(value)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn preserves_unrelated_fields_and_unknown_values() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("preferences.json");
        std::fs::write(
            &path,
            r#"{"copilot_token":"private","future":{"value":1},"disabled_apps":["spotify"]}"#,
        )
        .unwrap();
        let prefs = apply(
            &path,
            Change::AppEnabled {
                id: "weather".into(),
                enabled: false,
            },
        )
        .unwrap();
        assert_eq!(prefs.disabled_apps, ["spotify", "weather"]);
        let value: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        assert_eq!(value["copilot_token"], "private");
        assert_eq!(value["future"]["value"], 1);
    }
    #[test]
    fn refuses_corrupt_or_unsupported_inputs_without_overwriting() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("preferences.json");
        std::fs::write(&path, b"{broken").unwrap();
        assert!(apply(&path, Change::StartMinimized(false)).is_err());
        assert_eq!(std::fs::read(&path).unwrap(), b"{broken");
        std::fs::write(&path, b"{}").unwrap();
        assert!(apply(&path, Change::TemperatureUnit("kelvin")).is_err());
        assert_eq!(std::fs::read(&path).unwrap(), b"{}");
    }

    #[test]
    fn saves_fullscreen_and_taskbar_without_losing_other_fields() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("preferences.json");
        std::fs::write(&path, r#"{"future":7}"#).unwrap();
        apply(&path, Change::StartFullscreen(true)).unwrap();
        apply(&path, Change::ShowSettingsTerminal(true)).unwrap();
        let prefs = apply(&path, Change::HideTaskbar(true)).unwrap();
        assert!(prefs.start_fullscreen && prefs.hide_taskbar_icon && prefs.show_settings_terminal);
        let saved: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        assert_eq!(saved["future"], 7);
    }

    #[test]
    fn previews_match_what_is_saved() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("preferences.json");
        let mut shown = AppPreferences::default();
        for change in [
            Change::SceneBackground("plasma".into()),
            Change::ClockBorderWidth(16),
            Change::ControlsOverlayColor("#7b2d8e".into()),
            Change::ControlsOverlayCustom(false),
            Change::AppEnabled {
                id: "clock".into(),
                enabled: false,
            },
            Change::SkippedUpdate("v1.2.3".into()),
        ] {
            shown = preview(&shown, change.clone()).unwrap();
            let saved = apply(&path, change).unwrap();
            let json = |preferences| serde_json::to_value(preferences).unwrap();
            assert_eq!(json(&shown), json(&saved));
        }
        assert_eq!(shown.controls_overlay_custom, Some(false));
        assert_eq!(shown.skipped_update_version.as_deref(), Some("1.2.3"));
        assert!(preview(&shown, Change::ClockBorderWidth(17)).is_err());
        assert!(Change::ClockBorderWidth(2).replaces(&Change::ClockBorderWidth(1)));
        assert!(!Change::StartMinimized(true).replaces(&Change::ClockBorderWidth(1)));
    }

    #[test]
    fn ai_providers_start_from_the_default_and_keep_their_order() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("preferences.json");
        let show = |id, shown| {
            apply(&path, Change::AiProvider { id, shown })
                .unwrap()
                .ai_providers
        };
        assert_eq!(show("claude", false), ["codex", "copilot"]);
        assert_eq!(show("opencode", true), ["codex", "copilot", "opencode"]);
        assert_eq!(
            show("claude", true),
            ["claude", "codex", "copilot", "opencode"]
        );
    }

    #[test]
    fn persists_and_validates_lyrics_provider_order() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("preferences.json");
        std::fs::write(&path, "{}").unwrap();
        let order = vec!["kugou", "lrclib", "netease", "musixmatch"]
            .into_iter()
            .map(str::to_string)
            .collect::<Vec<_>>();
        apply(&path, Change::LyricsProviderOrder(order.clone())).unwrap();
        assert_eq!(load_lyrics_provider_order(&path), order);
        assert!(apply(
            &path,
            Change::LyricsProviderOrder(vec!["lrclib".into(), "lrclib".into()])
        )
        .is_err());
        assert_eq!(load_lyrics_provider_order(&path), order);
    }
}
