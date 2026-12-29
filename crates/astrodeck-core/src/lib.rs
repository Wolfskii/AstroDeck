//! Framework-independent AstroDeck data structures.

pub mod detection;
pub mod plugins;
pub mod preferences;
pub mod system_stats;
pub mod teams;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PluginConfig {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(rename = "schemaVersion", default = "default_schema_version")]
    pub schema_version: u32,
    #[serde(default)]
    pub priority: i32,
    #[serde(default)]
    pub triggers: PluginTriggers,
    #[serde(default)]
    pub view: PluginViewConfig,
    pub layout: LayoutConfig,
    #[serde(default, skip_deserializing)]
    pub source: PluginSourceMeta,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct PluginTriggers {
    pub process: Option<String>,
    #[serde(rename = "processGlob")]
    pub process_glob: Option<String>,
    #[serde(rename = "processesAny", default)]
    pub processes_any: Vec<String>,
    #[serde(rename = "processesAll", default)]
    pub processes_all: Vec<String>,
    #[serde(rename = "excludeProcesses", default)]
    pub exclude_processes: Vec<String>,
    #[serde(rename = "windowTitleContains")]
    pub window_title_contains: Option<String>,
    #[serde(rename = "windowTitleGlob")]
    pub window_title_glob: Option<String>,
    #[serde(rename = "windowTitlesAny", default)]
    pub window_titles_any: Vec<String>,
    #[serde(rename = "excludeWindowTitles", default)]
    pub exclude_window_titles: Vec<String>,
}

impl PluginTriggers {
    pub fn has_rules(&self) -> bool {
        self.process.is_some()
            || self.process_glob.is_some()
            || !self.processes_any.is_empty()
            || !self.processes_all.is_empty()
            || !self.exclude_processes.is_empty()
            || self.window_title_contains.is_some()
            || self.window_title_glob.is_some()
            || !self.window_titles_any.is_empty()
            || !self.exclude_window_titles.is_empty()
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LayoutConfig {
    pub grid: (u32, u32),
    #[serde(default)]
    pub buttons: Vec<ButtonConfig>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ButtonConfig {
    #[serde(default)]
    pub id: Option<String>,
    pub label: String,
    #[serde(default)]
    pub emoji: Option<String>,
    #[serde(default)]
    pub image: Option<String>,
    #[serde(default)]
    pub action: String,
    #[serde(rename = "actionSpec", default)]
    pub action_spec: Option<ActionSpec>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum ActionSpec {
    OpenUrl {
        url: String,
    },
    OpenPath {
        path: String,
    },
    Launch {
        program: String,
        #[serde(default)]
        args: Vec<String>,
    },
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct PluginViewConfig {
    #[serde(rename = "type", default = "default_view_type")]
    pub kind: String,
    #[serde(rename = "mediaPlayer", default)]
    pub media_player: Option<MediaPlayerViewConfig>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct MediaPlayerViewConfig {
    #[serde(default)]
    pub previous: Option<ButtonConfig>,
    #[serde(rename = "playPause", default)]
    pub play_pause: Option<ButtonConfig>,
    #[serde(default)]
    pub next: Option<ButtonConfig>,
    #[serde(default)]
    pub like: Option<ButtonConfig>,
    #[serde(default)]
    pub shuffle: Option<ButtonConfig>,
    #[serde(rename = "volumeAction", default)]
    pub volume_action: Option<String>,
    #[serde(rename = "seekAction", default)]
    pub seek_action: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct PluginSourceMeta {
    pub kind: String,
    #[serde(rename = "manifestPath")]
    pub manifest_path: Option<String>,
    #[serde(rename = "baseDir")]
    pub base_dir: Option<String>,
}

fn default_schema_version() -> u32 {
    1
}

fn default_view_type() -> String {
    "grid".to_string()
}

#[cfg(test)]
mod tests {
    use super::PluginConfig;

    #[test]
    fn bundled_manifests_remain_compatible() {
        let manifests = [
            include_str!("../../../plugins/clock/plugin.json"),
            include_str!("../../../plugins/media/plugin.json"),
            include_str!("../../../plugins/spotify/plugin.json"),
            include_str!("../../../plugins/teams/plugin.json"),
            include_str!("../../../plugins/vscode/plugin.json"),
            include_str!("../../../plugins/youtubeMusic/plugin.json"),
        ];
        for manifest in manifests {
            let plugin: PluginConfig = serde_json::from_str(manifest).unwrap();
            assert!(!plugin.id.is_empty());
            let serialized = serde_json::to_string(&plugin).unwrap();
            let round_trip: PluginConfig = serde_json::from_str(&serialized).unwrap();
            assert_eq!(round_trip.id, plugin.id);
            assert_eq!(round_trip.layout.grid, plugin.layout.grid);
        }
    }
}
