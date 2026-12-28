//! Per-user sign-in entry for the GPUI app. It never changes Tauri's entry.
#[cfg(windows)]
const ENTRY: &str = "AstroDeckGpui";
#[cfg(windows)]
const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";

#[cfg_attr(not(windows), allow(dead_code))]
fn command_for(exe: &str) -> Result<String, String> {
    if exe.is_empty() || exe.contains('"') {
        return Err("Invalid executable path".into());
    }
    Ok(format!("\"{exe}\" --autostart"))
}

fn is_startable(exe: &str) -> bool {
    let components = exe.to_ascii_lowercase().replace('\\', "/");
    let components = components.split('/').collect::<Vec<_>>();
    !components.contains(&"debug")
        && !components
            .windows(2)
            .any(|parts| parts == ["release", "deps"])
}

fn executable_path() -> Result<String, String> {
    let exe = std::env::current_exe().map_err(|error| error.to_string())?;
    let exe = exe.to_str().ok_or("Executable path is not valid text")?;
    if !is_startable(exe) {
        return Err("Install a release build before enabling startup".into());
    }
    Ok(exe.to_string())
}

#[cfg(windows)]
pub fn is_enabled() -> Result<bool, String> {
    use windows::core::{HSTRING, PCWSTR};
    use windows::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_SUCCESS};
    use windows::Win32::System::Registry::{RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_SZ};
    let key = HSTRING::from(RUN_KEY);
    let name = HSTRING::from(ENTRY);
    let mut length = 0u32;
    let status = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            PCWSTR(key.as_ptr()),
            PCWSTR(name.as_ptr()),
            RRF_RT_REG_SZ,
            None,
            None,
            Some(&mut length),
        )
    };
    if status == ERROR_SUCCESS {
        Ok(true)
    } else if status == ERROR_FILE_NOT_FOUND {
        Ok(false)
    } else {
        Err(format!("Could not read startup settings: {status:?}"))
    }
}

#[cfg(windows)]
pub fn set_enabled(enabled: bool) -> Result<(), String> {
    use windows::core::{HSTRING, PCWSTR};
    use windows::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_SUCCESS};
    use windows::Win32::System::Registry::{
        RegCloseKey, RegCreateKeyExW, RegDeleteValueW, RegOpenKeyExW, RegSetValueExW, HKEY,
        HKEY_CURRENT_USER, KEY_SET_VALUE, REG_OPTION_NON_VOLATILE, REG_SZ,
    };
    let data = if enabled {
        Some(
            command_for(&executable_path()?)?
                .encode_utf16()
                .chain(Some(0))
                .collect::<Vec<_>>(),
        )
    } else {
        None
    };
    let path = HSTRING::from(RUN_KEY);
    let name = HSTRING::from(ENTRY);
    let mut key = HKEY::default();
    let status = unsafe {
        if enabled {
            RegCreateKeyExW(
                HKEY_CURRENT_USER,
                PCWSTR(path.as_ptr()),
                None,
                PCWSTR::null(),
                REG_OPTION_NON_VOLATILE,
                KEY_SET_VALUE,
                None,
                &mut key,
                None,
            )
        } else {
            RegOpenKeyExW(
                HKEY_CURRENT_USER,
                PCWSTR(path.as_ptr()),
                None,
                KEY_SET_VALUE,
                &mut key,
            )
        }
    };
    if !enabled && status == ERROR_FILE_NOT_FOUND {
        return Ok(());
    }
    if status != ERROR_SUCCESS {
        return Err(format!("Could not open startup settings: {status:?}"));
    }
    let result = unsafe {
        match data {
            Some(data) => {
                let bytes = std::slice::from_raw_parts(data.as_ptr() as *const u8, data.len() * 2);
                RegSetValueExW(key, PCWSTR(name.as_ptr()), None, REG_SZ, Some(bytes))
            }
            None => RegDeleteValueW(key, PCWSTR(name.as_ptr())),
        }
    };
    unsafe {
        let _ = RegCloseKey(key);
    }
    if result == ERROR_SUCCESS || (!enabled && result == ERROR_FILE_NOT_FOUND) {
        Ok(())
    } else {
        Err(format!("Could not update startup settings: {result:?}"))
    }
}

#[cfg(not(windows))]
pub fn is_enabled() -> Result<bool, String> {
    startup_path().map(|path| path.is_file())
}
#[cfg(not(windows))]
pub fn set_enabled(enabled: bool) -> Result<(), String> {
    use std::io::Write;

    let path = startup_path()?;
    if !enabled {
        match std::fs::remove_file(path) {
            Ok(()) => return Ok(()),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
            Err(error) => return Err(format!("Could not remove startup entry: {error}")),
        }
    }
    let exe = executable_path()?;
    let entry = startup_entry(&exe);
    let directory = path
        .parent()
        .ok_or("Could not determine startup directory")?;
    std::fs::create_dir_all(directory)
        .map_err(|error| format!("Could not create startup directory: {error}"))?;
    let mut temporary = tempfile::NamedTempFile::new_in(directory)
        .map_err(|error| format!("Could not create startup entry: {error}"))?;
    temporary
        .write_all(entry.as_bytes())
        .and_then(|_| temporary.as_file().sync_all())
        .map_err(|error| format!("Could not write startup entry: {error}"))?;
    temporary
        .persist(path)
        .map_err(|error| format!("Could not save startup entry: {}", error.error))?;
    Ok(())
}

#[cfg(target_os = "linux")]
fn startup_path() -> Result<std::path::PathBuf, String> {
    dirs::config_dir()
        .map(|path| path.join("autostart").join("astrodeck-gpui.desktop"))
        .ok_or_else(|| "Could not locate the user configuration directory".into())
}

#[cfg(target_os = "macos")]
fn startup_path() -> Result<std::path::PathBuf, String> {
    dirs::home_dir()
        .map(|path| path.join("Library/LaunchAgents/com.astrodeck.gpui.plist"))
        .ok_or_else(|| "Could not locate the home directory".into())
}

#[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
fn startup_path() -> Result<std::path::PathBuf, String> {
    Err("Start at sign-in is not available on this platform".into())
}

#[cfg(target_os = "linux")]
fn startup_entry(exe: &str) -> String {
    let escaped = exe
        .replace('\\', "\\\\")
        .replace('"', "\\\"")
        .replace('$', "\\$")
        .replace('`', "\\`")
        .replace('%', "%%");
    format!(
        "[Desktop Entry]\nType=Application\nName=AstroDeck\nComment=AstroDeck desktop dashboard\nExec=\"{escaped}\" --autostart\nTerminal=false\nX-GNOME-Autostart-enabled=true\n"
    )
}

#[cfg(target_os = "macos")]
fn startup_entry(exe: &str) -> String {
    let escaped = exe
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;");
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n<plist version=\"1.0\"><dict><key>Label</key><string>com.astrodeck.gpui</string><key>ProgramArguments</key><array><string>{escaped}</string><string>--autostart</string></array><key>RunAtLoad</key><true/></dict></plist>\n"
    )
}

#[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
fn startup_entry(_: &str) -> String {
    String::new()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn commands_quote_paths_and_reject_bad_values() {
        assert_eq!(
            command_for(r"C:\Program Files\AstroDeck\astrodeck-gpui.exe").unwrap(),
            r#""C:\Program Files\AstroDeck\astrodeck-gpui.exe" --autostart"#
        );
        assert!(command_for("bad\"path").is_err());
    }
    #[test]
    fn refuses_ephemeral_debug_builds() {
        assert!(!is_startable(r"C:\work\target\debug\astrodeck-gpui.exe"));
        assert!(!is_startable("C:/work/target/release/deps/test.exe"));
        assert!(is_startable(r"C:\Apps\AstroDeck\astrodeck-gpui.exe"));
    }
    #[cfg(windows)]
    #[test]
    fn startup_status_can_be_queried() {
        assert!(is_enabled().is_ok());
    }
}
