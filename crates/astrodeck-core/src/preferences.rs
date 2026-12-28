//! Shared preference schema and defaults.

use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::Path;

/// Read the existing preferences format without modifying the file.
pub fn load_preferences(path: &Path) -> Result<AppPreferences, String> {
    match std::fs::read(path) {
        Ok(contents) => serde_json::from_slice(&contents).map_err(|error| error.to_string()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(AppPreferences::default()),
        Err(error) => Err(error.to_string()),
    }
}

#[derive(Debug, Deserialize, Serialize)]
pub struct AppPreferences {
    #[serde(default = "default_start_minimized")]
    pub start_minimized: bool,
    /// Keep the open window off the OS taskbar. The tray icon still opens, hides, and quits.
    #[serde(default)]
    pub hide_taskbar_icon: bool,
    #[serde(default)]
    pub start_fullscreen: bool,
    #[serde(default = "default_show_update_popups")]
    pub show_update_popups: bool,
    /// Version the user chose to skip in the update popup. Newer versions still prompt.
    #[serde(default)]
    pub skipped_update_version: Option<String>,
    #[serde(default = "default_scene_background")]
    pub scene_background: String,
    #[serde(default)]
    pub show_settings_terminal: bool,
    #[serde(default = "default_controls_backdrop")]
    pub controls_backdrop: bool,
    #[serde(default = "default_controls_transparency")]
    pub controls_transparency: u8,
    #[serde(default = "default_controls_overlay_color")]
    pub controls_overlay_color: String,
    #[serde(default)]
    pub controls_overlay_custom: Option<bool>,
    #[serde(default)]
    pub audio_visualizer: bool,
    /// Frosted performance panel. Off is a solid panel.
    #[serde(default = "default_performance_frosted")]
    pub performance_frosted: bool,
    /// cloudflare, fast, or bredbandskollen.
    #[serde(default = "default_speed_test_provider")]
    pub speed_test_provider: String,
    #[serde(default = "default_settings_theme")]
    pub settings_theme: String,
    #[serde(default)]
    pub auto_switch_scenes: HashMap<String, bool>,
    #[serde(default = "default_temperature_unit")]
    pub temperature_unit: String,
    #[serde(default)]
    pub clock_location: String,
    #[serde(default = "default_clock_digit_color")]
    pub clock_digit_color: String,
    #[serde(default)]
    pub clock_digit_border: bool,
    #[serde(default = "default_clock_digit_border_color")]
    pub clock_digit_border_color: String,
    #[serde(default = "default_clock_digit_border_width")]
    pub clock_digit_border_width: u8,
    #[serde(default)]
    pub clock_bg_color_custom: bool,
    #[serde(default = "default_clock_bg_color")]
    pub clock_bg_color: String,
    #[serde(default)]
    pub clock_weather_card: bool,
    #[serde(default = "default_clock_weather_card_color")]
    pub clock_weather_card_color: String,
    #[serde(default)]
    pub custom_views: Vec<CustomViewPref>,
    #[serde(default)]
    pub disabled_apps: Vec<String>,
    /// Spotify playlists pinned to the top of the playlist browser, newest pin first.
    #[serde(default)]
    pub pinned_playlists: Vec<String>,
    /// GitHub token used only to read Copilot usage. Never sent to the frontend.
    #[serde(default)]
    pub copilot_token: String,
    /// The assistants shown under AI status.
    #[serde(default = "default_ai_providers")]
    pub ai_providers: Vec<String>,
    /// Notifications about finished and waiting AI tasks.
    #[serde(default = "default_ai_notify")]
    pub ai_notify_done: bool,
    /// Notifications about plan limits of AI assistants.
    #[serde(default = "default_ai_notify")]
    pub ai_notify_limits: bool,
}

impl Default for AppPreferences {
    fn default() -> Self {
        Self {
            start_minimized: default_start_minimized(),
            hide_taskbar_icon: false,
            start_fullscreen: false,
            show_update_popups: default_show_update_popups(),
            skipped_update_version: None,
            scene_background: default_scene_background(),
            show_settings_terminal: false,
            controls_backdrop: default_controls_backdrop(),
            controls_transparency: default_controls_transparency(),
            controls_overlay_color: default_controls_overlay_color(),
            controls_overlay_custom: None,
            audio_visualizer: false,
            performance_frosted: default_performance_frosted(),
            speed_test_provider: default_speed_test_provider(),
            settings_theme: default_settings_theme(),
            auto_switch_scenes: HashMap::new(),
            temperature_unit: default_temperature_unit(),
            clock_location: String::new(),
            clock_digit_color: default_clock_digit_color(),
            clock_digit_border: false,
            clock_digit_border_color: default_clock_digit_border_color(),
            clock_digit_border_width: default_clock_digit_border_width(),
            clock_bg_color_custom: false,
            clock_bg_color: default_clock_bg_color(),
            clock_weather_card: false,
            clock_weather_card_color: default_clock_weather_card_color(),
            custom_views: Vec::new(),
            disabled_apps: Vec::new(),
            pinned_playlists: Vec::new(),
            copilot_token: String::new(),
            ai_providers: default_ai_providers(),
            ai_notify_done: default_ai_notify(),
            ai_notify_limits: default_ai_notify(),
        }
    }
}

pub fn default_ai_providers() -> Vec<String> {
    ["claude", "codex", "copilot"].map(String::from).to_vec()
}

pub fn default_ai_notify() -> bool {
    true
}

pub fn default_start_minimized() -> bool {
    true
}

pub fn default_show_update_popups() -> bool {
    true
}

pub fn default_scene_background() -> String {
    "mesh-gradient".to_string()
}

pub fn default_controls_backdrop() -> bool {
    true
}

pub fn default_controls_transparency() -> u8 {
    35
}

pub fn default_controls_overlay_color() -> String {
    "#000000".to_string()
}

pub fn default_settings_theme() -> String {
    "system".to_string()
}

pub fn default_temperature_unit() -> String {
    "celsius".to_string()
}

pub fn default_clock_digit_color() -> String {
    "#f3d37a".to_string()
}

pub fn default_clock_digit_border_color() -> String {
    "#111111".to_string()
}

pub fn default_clock_digit_border_width() -> u8 {
    4
}

pub fn default_clock_bg_color() -> String {
    "#3b82f6".to_string()
}

pub fn default_clock_weather_card_color() -> String {
    "#c5dbe8".to_string()
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct CustomViewPref {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub url: String,
    #[serde(default)]
    pub icon: String,
    #[serde(default)]
    pub color: String,
}

pub fn default_performance_frosted() -> bool {
    true
}

pub fn default_speed_test_provider() -> String {
    "cloudflare".to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_fields_use_the_same_defaults_as_a_new_install() {
        let from_empty: AppPreferences = serde_json::from_str("{}").unwrap();
        assert_eq!(
            serde_json::to_value(from_empty).unwrap(),
            serde_json::to_value(AppPreferences::default()).unwrap()
        );
    }

    #[test]
    fn existing_preferences_and_unknown_fields_are_read() {
        let prefs: AppPreferences = serde_json::from_str(r##"{"clock_digit_color":"#abcdef","disabled_apps":["spotify"],"future_setting":true}"##).unwrap();
        assert_eq!(prefs.clock_digit_color, "#abcdef");
        assert_eq!(prefs.disabled_apps, ["spotify"]);
        assert!(prefs.start_minimized);
    }
}
