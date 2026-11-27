//! Windows sign-in entry for the experimental GPUI app. It never changes Tauri's entry.
#[cfg(windows)]
const ENTRY: &str = "AstroDeckGpui";
#[cfg(windows)]
const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";

fn command_for(exe: &str) -> Result<String, String> {
    if exe.is_empty() || exe.contains('"') {
        return Err("Invalid executable path".into());
    }
    Ok(format!("\"{exe}\" --autostart"))
}

fn is_startable(exe: &str) -> bool {
    let path = exe.to_lowercase().replace('/', "\\");
    !(path.contains("\\target\\debug\\") || path.contains("\\target\\release\\deps\\"))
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
        let exe = std::env::current_exe().map_err(|e| e.to_string())?;
        let exe = exe.to_str().ok_or("Executable path is not valid text")?;
        if !is_startable(exe) {
            return Err("Install a release build before enabling startup".into());
        }
        Some(
            command_for(exe)?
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
    Err("Start at sign-in is not available on this platform yet".into())
}
#[cfg(not(windows))]
pub fn set_enabled(_: bool) -> Result<(), String> {
    Err("Start at sign-in is not available on this platform yet".into())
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
