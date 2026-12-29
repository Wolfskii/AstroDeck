//! Automatic scene selection shared with the Tauri detection rules.
use astrodeck_core::{
    detection::{should_match_plugin, DetectionContext},
    preferences::load_preferences,
    PluginConfig,
};
use astrodeck_spotify::{spotify, spotify_desktop};
use std::{
    path::PathBuf,
    sync::{mpsc, Arc, Mutex, MutexGuard},
    time::{Duration, Instant},
};
use sysinfo::System;

/// Scenes of programs that are really there, as opposed to scenes picked by hand.
const PRESENCE: [&str; 4] = ["teams", "spotify", "vscode", "media"];

/// Which scene is on, and what decides it.
pub struct Choice {
    pub active: String,
    /// The scene the user picked. It stays until every program with a scene is gone.
    manual: Option<String>,
    /// Whether something other than Spotify has media open, and whether it plays.
    media: (bool, bool),
    spotify: Option<Arc<spotify::SpotifyState>>,
}

impl Default for Choice {
    fn default() -> Self {
        Self {
            active: "clock".into(),
            manual: None,
            media: (false, false),
            spotify: None,
        }
    }
}

impl Choice {
    pub fn pick(&mut self, id: &str) {
        self.active = id.into();
        self.manual = Some(id.into());
    }

    /// Takes the ids of the scenes that fit right now, the most important one first.
    fn resolve(&mut self, matched: &[String]) {
        let present = matched.iter().any(|id| PRESENCE.contains(&id.as_str()));
        if !present && self.manual.as_deref() != Some("clock") {
            self.manual = None;
        }
        let best = self.manual.clone().or_else(|| matched.first().cloned());
        self.active = best.unwrap_or_else(|| "clock".into());
    }
}

/// The scene choice, shared by the interface and the detection thread.
#[derive(Clone)]
pub struct Scenes {
    choice: Arc<Mutex<Choice>>,
    changed: Option<mpsc::Sender<()>>,
}

impl Scenes {
    /// Without `live` nothing is detected; scenes only change by hand.
    pub fn start(live: bool, preferences: Option<PathBuf>) -> Self {
        let choice = Arc::new(Mutex::new(Choice::default()));
        let changed = live.then(|| {
            let (changed, wake) = mpsc::channel();
            let choice = choice.clone();
            std::thread::spawn(move || detect(preferences, choice, wake));
            changed
        });
        Self { choice, changed }
    }

    pub fn lock(&self) -> MutexGuard<'_, Choice> {
        lock(&self.choice)
    }

    /// Looks again right away when media starts, stops or goes away.
    pub fn set_media(&self, media: (bool, bool)) {
        let before = std::mem::replace(&mut self.lock().media, media);
        if let Some(changed) = self.changed.as_ref().filter(|_| before != media) {
            let _ = changed.send(());
        }
    }

    pub fn set_spotify(&self, spotify: Arc<spotify::SpotifyState>) {
        self.lock().spotify = Some(spotify);
    }
}

fn lock(choice: &Mutex<Choice>) -> MutexGuard<'_, Choice> {
    choice
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn builtins() -> Vec<PluginConfig> {
    [
        include_str!("../../../plugins/teams/plugin.json"),
        include_str!("../../../plugins/spotify/plugin.json"),
        include_str!("../../../plugins/media/plugin.json"),
        include_str!("../../../plugins/vscode/plugin.json"),
    ]
    .into_iter()
    .filter_map(|json| serde_json::from_str(json).ok())
    .collect()
}

fn all_plugins() -> Vec<PluginConfig> {
    let mut plugins = builtins();
    plugins.extend(crate::plugins::load_external());
    plugins.sort_by(|a, b| b.priority.cmp(&a.priority).then_with(|| a.id.cmp(&b.id)));
    plugins
}

fn detect(path: Option<PathBuf>, choice: Arc<Mutex<Choice>>, wake: mpsc::Receiver<()>) {
    let mut system = System::new();
    let mut plugins = all_plugins();
    let mut loaded = Instant::now();
    loop {
        system.refresh_processes(sysinfo::ProcessesToUpdate::All, true);
        if loaded.elapsed() >= Duration::from_secs(3) {
            plugins = all_plugins();
            loaded = Instant::now();
        }
        let preferences = path
            .as_deref()
            .and_then(|path| load_preferences(path).ok())
            .unwrap_or_default();
        let context = collect_context(&system);
        let (media, spotify) = {
            let choice = lock(&choice);
            (choice.media, choice.spotify.clone())
        };
        let signed_in = spotify.as_deref().is_some_and(spotify::has_saved_tokens);
        let playing_here = spotify
            .as_deref()
            .is_some_and(spotify_desktop::should_show_spotify_scene);
        let spotify_runs = plugins
            .iter()
            .any(|plugin| plugin.id == "spotify" && should_match_plugin(plugin, false, &context));
        let matched: Vec<String> = plugins
            .iter()
            .filter(|plugin| match plugin.id.as_str() {
                "media" => media.0 && (media.1 || !spotify_runs),
                "spotify" => spotify_runs && signed_in || playing_here,
                _ => should_match_plugin(plugin, false, &context),
            })
            .map(|plugin| plugin.id.clone())
            .filter(|id| {
                preferences
                    .auto_switch_scenes
                    .get(id)
                    .copied()
                    .unwrap_or(true)
            })
            .collect();
        lock(&choice).resolve(&matched);

        match wake.recv_timeout(Duration::from_secs(2)) {
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
            _ => while wake.try_recv().is_ok() {},
        }
    }
}

fn collect_context(system: &System) -> DetectionContext {
    let processes = system
        .processes()
        .values()
        .flat_map(|process| {
            let mut names = vec![process.name().to_string_lossy().to_string()];
            if let Some(exe) = process
                .exe()
                .and_then(|path| path.file_name())
                .and_then(|name| name.to_str())
            {
                names.push(exe.to_string());
            }
            names
        })
        .collect();
    DetectionContext {
        processes,
        window_titles: collect_window_titles(),
    }
}

#[cfg(windows)]
fn collect_window_titles() -> Vec<String> {
    use windows::core::BOOL;
    use windows::Win32::{
        Foundation::{HWND, LPARAM},
        Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED},
        UI::WindowsAndMessaging::{
            EnumWindows, GetWindowTextLengthW, GetWindowTextW, IsWindowVisible,
        },
    };
    unsafe extern "system" fn visit(hwnd: HWND, data: LPARAM) -> BOOL {
        if !unsafe { IsWindowVisible(hwnd) }.as_bool() {
            return true.into();
        }
        let mut cloaked = 0u32;
        if unsafe {
            DwmGetWindowAttribute(
                hwnd,
                DWMWA_CLOAKED,
                &mut cloaked as *mut u32 as *mut _,
                std::mem::size_of::<u32>() as u32,
            )
        }
        .is_ok()
            && cloaked != 0
        {
            return true.into();
        }
        let len = unsafe { GetWindowTextLengthW(hwnd) };
        if len <= 0 {
            return true.into();
        }
        let mut buffer = vec![0u16; len as usize + 1];
        let written = unsafe { GetWindowTextW(hwnd, &mut buffer) };
        if written > 0 {
            let title = String::from_utf16_lossy(&buffer[..written as usize]);
            let title = title.trim();
            if !title.is_empty() {
                unsafe { &mut *(data.0 as *mut Vec<String>) }.push(title.to_string());
            }
        }
        true.into()
    }
    let mut titles = Vec::new();
    unsafe {
        let _ = EnumWindows(
            Some(visit),
            LPARAM(&mut titles as *mut Vec<String> as isize),
        );
    }
    titles
}

#[cfg(not(windows))]
fn collect_window_titles() -> Vec<String> {
    Vec::new()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn after(choice: &mut Choice, matched: &[&str]) -> String {
        let matched: Vec<String> = matched.iter().map(|id| id.to_string()).collect();
        choice.resolve(&matched);
        choice.active.clone()
    }

    #[test]
    fn the_most_important_program_decides_the_scene() {
        let mut choice = Choice::default();
        assert_eq!(after(&mut choice, &["teams", "vscode"]), "teams");
        assert_eq!(after(&mut choice, &["vscode"]), "vscode");
        assert_eq!(after(&mut choice, &[]), "clock");
    }

    #[test]
    fn a_picked_scene_stays_until_the_programs_are_gone() {
        let mut choice = Choice::default();
        choice.pick("youtubeMusic");
        assert_eq!(after(&mut choice, &["teams", "vscode"]), "youtubeMusic");
        assert_eq!(after(&mut choice, &[]), "clock");
        assert_eq!(after(&mut choice, &["vscode"]), "vscode");
    }

    #[test]
    fn home_picked_by_hand_stays_even_without_programs() {
        let mut choice = Choice::default();
        choice.pick("clock");
        assert_eq!(after(&mut choice, &[]), "clock");
        assert_eq!(after(&mut choice, &["vscode"]), "clock");
        assert_eq!(after(&mut choice, &["my-plugin"]), "clock");
    }

    #[test]
    fn scenes_come_in_order_of_importance() {
        let plugins = builtins();
        let find = |id: &str| {
            plugins
                .iter()
                .find(|plugin| plugin.id == id)
                .unwrap()
                .priority
        };
        assert!(find("teams") > find("spotify"));
        assert!(find("spotify") > find("media"));
        assert!(find("media") > find("vscode"));
    }
}
