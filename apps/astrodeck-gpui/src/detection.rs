//! Automatic scene selection shared with the Tauri detection rules.
use astrodeck_core::{
    detection::{should_match_plugin, DetectionContext},
    preferences::{load_preferences, AppPreferences},
    PluginConfig,
};
use std::{path::PathBuf, sync::mpsc::SyncSender, time::Duration};
use sysinfo::System;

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

pub fn start(path: Option<PathBuf>, updates: SyncSender<Option<String>>) {
    std::thread::spawn(move || {
        let mut system = System::new();
        let mut plugins = builtins();
        let media_job = crate::media::start();
        let mut local_media: Option<crate::media::Snapshot> = None;
        let mut last_external_refresh = std::time::Instant::now();
        let mut last_scene: Option<String> = None;
        loop {
            system.refresh_processes(sysinfo::ProcessesToUpdate::All, true);
            while let Ok(update) = media_job.updates.try_recv() {
                if let Ok(snapshot) = update {
                    local_media = snapshot;
                }
            }
            if last_external_refresh.elapsed() >= Duration::from_secs(3) {
                plugins = builtins();
                plugins.extend(crate::plugins::load_external());
                last_external_refresh = std::time::Instant::now();
            }

            let preferences = path
                .as_deref()
                .and_then(|path| load_preferences(path).ok())
                .unwrap_or_else(AppPreferences::default);
            let context = collect_context(&system);
            let spotify_detected = plugins
                .iter()
                .find(|plugin| plugin.id == "spotify")
                .is_some_and(|plugin| should_match_plugin(plugin, false, &context));
            let scene = plugins
                .iter()
                .filter(|plugin| {
                    !preferences.disabled_apps.iter().any(|id| id == &plugin.id)
                        && preferences
                            .auto_switch_scenes
                            .get(&plugin.id)
                            .copied()
                            .unwrap_or(true)
                })
                .filter(|plugin| {
                    if plugin.id == "media" {
                        local_media
                            .as_ref()
                            .is_some_and(|snapshot| snapshot.playing || !spotify_detected)
                    } else {
                        should_match_plugin(plugin, false, &context)
                    }
                })
                .max_by_key(|plugin| plugin.priority)
                .map(|plugin| plugin.id.clone());

            if scene != last_scene {
                last_scene = scene.clone();
                if updates.try_send(scene).is_err() {
                    // The UI can briefly be busy; the next poll recomputes the current scene.
                }
            }
            std::thread::sleep(Duration::from_secs(2));
        }
    });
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
