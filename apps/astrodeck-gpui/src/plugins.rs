//! User-installed grid plugins. Only declarative actions are implemented here.
use astrodeck_core::{plugins::collect_plugins_from_dir, ActionSpec, PluginConfig};
use std::process::Command;

const BUILTIN_IDS: &[&str] = &[
    "clock",
    "spotify",
    "youtubeMusic",
    "media",
    "performance",
    "aiStatus",
    "teams",
    "vscode",
    "weather",
    "settings",
];

pub fn load_external() -> Vec<PluginConfig> {
    #[cfg(windows)]
    let home = std::env::var_os("USERPROFILE");
    #[cfg(not(windows))]
    let home = std::env::var_os("HOME");
    let Some(home) = home else { return Vec::new() };
    let path = std::path::PathBuf::from(home)
        .join("AstroDeck")
        .join("plugins");
    select_plugins(collect_plugins_from_dir(&path, "external"))
}

fn select_plugins(mut plugins: Vec<PluginConfig>) -> Vec<PluginConfig> {
    plugins
        .retain(|plugin| !BUILTIN_IDS.contains(&plugin.id.as_str()) && plugin.view.kind == "grid");
    plugins.sort_by(|a, b| b.priority.cmp(&a.priority).then_with(|| a.id.cmp(&b.id)));
    plugins
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plugin(id: &str, priority: i32, kind: &str) -> PluginConfig {
        serde_json::from_value(serde_json::json!({
            "id":id, "name":id, "priority":priority,
            "view":{"type":kind}, "layout":{"grid":[1,1]}
        }))
        .unwrap()
    }

    #[test]
    fn only_external_grid_apps_are_listed_in_priority_order() {
        let selected = select_plugins(vec![
            plugin("z", 1, "grid"),
            plugin("spotify", 4, "grid"),
            plugin("media-app", 5, "mediaPlayer"),
            plugin("a", 1, "grid"),
            plugin("first", 3, "grid"),
        ]);
        assert_eq!(
            selected.iter().map(|p| p.id.as_str()).collect::<Vec<_>>(),
            ["first", "a", "z"]
        );
    }

    #[test]
    fn launch_errors_are_reported() {
        let action = ActionSpec::Launch {
            program: String::new(),
            args: vec![],
        };
        assert!(execute(&action).is_err());
    }
}

pub fn execute(action: &ActionSpec) -> Result<(), String> {
    match action {
        ActionSpec::OpenUrl { url } => open_target(url),
        ActionSpec::OpenPath { path } => open_target(path),
        ActionSpec::Launch { program, args } => Command::new(program)
            .args(args)
            .spawn()
            .map(|_| ())
            .map_err(|e| e.to_string()),
    }
}

#[cfg(windows)]
fn open_target(target: &str) -> Result<(), String> {
    use windows::core::{w, HSTRING, PCWSTR};
    use windows::Win32::UI::Shell::ShellExecuteW;
    use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
    if target.contains('\0') {
        return Err("Invalid target".into());
    }
    let target = HSTRING::from(target);
    let result = unsafe {
        ShellExecuteW(
            None,
            w!("open"),
            PCWSTR(target.as_ptr()),
            PCWSTR::null(),
            PCWSTR::null(),
            SW_SHOWNORMAL,
        )
    };
    let code = result.0 as isize;
    if code <= 32 {
        Err(format!("Could not open target (Windows error {code})"))
    } else {
        Ok(())
    }
}

#[cfg(not(windows))]
fn open_target(target: &str) -> Result<(), String> {
    #[cfg(target_os = "macos")]
    let program = "open";
    #[cfg(not(target_os = "macos"))]
    let program = "xdg-open";
    Command::new(program)
        .arg(target)
        .spawn()
        .map(|_| ())
        .map_err(|e| e.to_string())
}
