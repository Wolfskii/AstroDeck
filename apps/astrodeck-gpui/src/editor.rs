//! VS Code and Cursor shortcuts. The original Tauri action dispatcher has no VS Code handler.
#[derive(Clone, Copy)]
struct Shortcut {
    key: u16,
    ctrl: bool,
    shift: bool,
}

fn shortcut(action: &str) -> Option<Shortcut> {
    let (key, ctrl, shift) = match action {
        "vscode.terminal" => (0xc0, true, false),
        "vscode.run" => (0x74, true, false),
        "vscode.debug" => (0x74, false, false),
        "vscode.git" => (0x47, true, true),
        "vscode.search" => (0x46, true, true),
        "vscode.extensions" => (0x58, true, true),
        _ => return None,
    };
    Some(Shortcut { key, ctrl, shift })
}

fn matches_editor(executable: &str) -> bool {
    let name = executable.rsplit(['\\', '/']).next().unwrap_or("");
    ["code.exe", "code - insiders.exe", "cursor.exe"]
        .iter()
        .any(|expected| name.eq_ignore_ascii_case(expected))
}

#[cfg(windows)]
pub fn execute(action: &str) -> Result<(), String> {
    use windows::core::BOOL;
    use windows::core::PWSTR;
    use windows::Win32::Foundation::{CloseHandle, HWND, LPARAM};
    use windows::Win32::System::Threading::{
        OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_FORMAT,
        PROCESS_QUERY_LIMITED_INFORMATION,
    };
    use windows::Win32::UI::Input::KeyboardAndMouse::{
        SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYBD_EVENT_FLAGS, KEYEVENTF_KEYUP,
        VIRTUAL_KEY,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        EnumWindows, GetForegroundWindow, GetWindowTextLengthW, GetWindowThreadProcessId, IsIconic,
        IsWindowVisible, SetForegroundWindow, ShowWindow, SW_RESTORE,
    };

    unsafe extern "system" fn find_window(hwnd: HWND, parameter: LPARAM) -> BOOL {
        if !unsafe { IsWindowVisible(hwnd) }.as_bool() || unsafe { GetWindowTextLengthW(hwnd) } <= 0
        {
            return BOOL(1);
        }
        let mut pid = 0;
        unsafe {
            GetWindowThreadProcessId(hwnd, Some(&mut pid));
        }
        let Ok(process) = (unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) })
        else {
            return BOOL(1);
        };
        let mut buffer = [0u16; 32768];
        let mut length = buffer.len() as u32;
        let read = unsafe {
            QueryFullProcessImageNameW(
                process,
                PROCESS_NAME_FORMAT(0),
                PWSTR(buffer.as_mut_ptr()),
                &mut length,
            )
        };
        let _ = unsafe { CloseHandle(process) };
        if read.is_ok()
            && super::editor::matches_editor(&String::from_utf16_lossy(&buffer[..length as usize]))
        {
            unsafe {
                *(parameter.0 as *mut Option<HWND>) = Some(hwnd);
            }
            BOOL(0)
        } else {
            BOOL(1)
        }
    }

    let shortcut = shortcut(action).ok_or("Unknown VS Code action")?;
    let mut target = None;
    unsafe {
        let _ = EnumWindows(Some(find_window), LPARAM(&mut target as *mut _ as isize));
    }
    let target = target.ok_or("No VS Code or Cursor window found")?;
    unsafe {
        if IsIconic(target).as_bool() {
            let _ = ShowWindow(target, SW_RESTORE);
        }
        if !SetForegroundWindow(target).as_bool() || GetForegroundWindow() != target {
            return Err("Could not focus the editor; no shortcut was sent".into());
        }
    }
    fn key(code: u16, up: bool) -> INPUT {
        INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: VIRTUAL_KEY(code),
                    dwFlags: if up {
                        KEYEVENTF_KEYUP
                    } else {
                        KEYBD_EVENT_FLAGS(0)
                    },
                    ..Default::default()
                },
            },
        }
    }
    let mut inputs = Vec::new();
    if shortcut.ctrl {
        inputs.push(key(0x11, false));
    }
    if shortcut.shift {
        inputs.push(key(0x10, false));
    }
    inputs.push(key(shortcut.key, false));
    inputs.push(key(shortcut.key, true));
    if shortcut.shift {
        inputs.push(key(0x10, true));
    }
    if shortcut.ctrl {
        inputs.push(key(0x11, true));
    }
    if unsafe { GetForegroundWindow() } != target {
        return Err("Editor lost focus; no shortcut was sent".into());
    }
    let sent = unsafe { SendInput(&inputs, std::mem::size_of::<INPUT>() as i32) } as usize;
    if sent != inputs.len() {
        // Release any modifiers that may have been pressed by a partial batch.
        let release = [key(shortcut.key, true), key(0x10, true), key(0x11, true)];
        unsafe {
            SendInput(&release, std::mem::size_of::<INPUT>() as i32);
        }
        return Err("Windows did not send the complete shortcut".into());
    }
    Ok(())
}

#[cfg(not(windows))]
pub fn execute(_: &str) -> Result<(), String> {
    Err("VS Code shortcuts are not available on this platform yet".into())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn accepts_only_editor_executables() {
        assert!(matches_editor(
            r"C:\Users\me\AppData\Local\Programs\Microsoft VS Code\Code.exe"
        ));
        assert!(matches_editor("cursor.exe"));
        assert!(!matches_editor("codec.exe"));
        assert!(!matches_editor("my-code.exe"));
    }
    #[test]
    fn maps_expected_shortcuts_and_rejects_unknown_actions() {
        let debug = shortcut("vscode.debug").unwrap();
        assert_eq!(debug.key, 0x74);
        assert!(!debug.ctrl && !debug.shift);
        let search = shortcut("vscode.search").unwrap();
        assert!(search.ctrl && search.shift);
        assert!(shortcut("vscode.unknown").is_none());
    }
}
