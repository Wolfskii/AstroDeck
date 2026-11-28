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
    WeatherCardColor(String),
    ClockBackground(bool),
    ClockLocation(String),
    SceneBackground(String),
    SettingsTheme(String),
    ControlsBackdrop(bool),
    ControlsTransparency(u8),
    ControlsOverlayColor(String),
    SpeedTestProvider(String),
    PerformanceFrosted(bool),
    AudioVisualizer(bool),
    ShowUpdatePopups(bool),
    CustomViews(Vec<astrodeck_core::preferences::CustomViewPref>),
    CopilotToken(String),
    PinPlaylist { id: String, pinned: bool },
    AppEnabled { id: String, enabled: bool },
    AutoSwitchScene { id: String, enabled: bool },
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
        Change::ClockBorderWidth(value) if (1..=8).contains(&value) => {
            object.insert("clock_digit_border_width".into(), value.into());
        }
        Change::WeatherCard(value) => {
            object.insert("clock_weather_card".into(), value.into());
        }
        Change::WeatherCardColor(value) if valid_hex_color(&value) => {
            object.insert("clock_weather_card_color".into(), value.into());
        }
        Change::ClockBackground(value) => {
            object.insert("clock_bg_color_custom".into(), value.into());
        }
        Change::ClockLocation(value) if value.len() <= 120 && !value.contains('\0') => {
            object.insert("clock_location".into(), value.trim().into());
        }
        Change::SceneBackground(value)
            if matches!(
                value.as_str(),
                "off" | "mesh-gradient" | "aurora" | "cosmos" | "horizon"
            ) =>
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
            object.insert("controls_overlay_color".into(), value.clone().into());
            object.insert(
                "controls_overlay_custom".into(),
                (!value.eq_ignore_ascii_case("#000000")).into(),
            );
        }
        Change::CopilotToken(value) if value.len() <= 2048 && !value.contains('\0') => {
            object.insert("copilot_token".into(), value.trim().into());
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
        Change::CustomViews(value) if value.len() <= 32 => {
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
            let builtin = matches!(
                id.as_str(),
                "media"
                    | "aiStatus"
                    | "performance"
                    | "teams"
                    | "vscode"
                    | "weather"
                    | "youtubeMusic"
                    | "spotify"
            );
            let custom = object
                .get("custom_views")
                .and_then(Value::as_array)
                .is_some_and(|views| {
                    views
                        .iter()
                        .any(|view| view.get("id").and_then(Value::as_str) == Some(id.as_str()))
                });
            let valid_external_id = !id.is_empty()
                && id.len() <= 64
                && id
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || b"-_".contains(&byte));
            if !builtin && !custom && !valid_external_id {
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
        Change::AutoSwitchScene { id, enabled }
            if !id.is_empty()
                && id.len() <= 64
                && id
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || b"-_".contains(&byte)) =>
        {
            let mut scenes = object
                .get("auto_switch_scenes")
                .and_then(Value::as_object)
                .cloned()
                .unwrap_or_default();
            scenes.insert(id, enabled.into());
            object.insert("auto_switch_scenes".into(), Value::Object(scenes));
        }
        _ => return Err("Unsupported preference value".into()),
    }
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

fn valid_hex_color(value: &str) -> bool {
    value.len() == 7
        && value.starts_with('#')
        && value[1..].bytes().all(|byte| byte.is_ascii_hexdigit())
}

fn valid_custom_icon(value: &str) -> bool {
    matches!(
        value,
        "globe"
            | "browser"
            | "book-open"
            | "newspaper"
            | "chat-circle"
            | "music-notes"
            | "monitor"
            | "house"
            | "code"
    )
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
