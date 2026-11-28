//! Platform window helpers shared by launch and settings.
use serde::{Deserialize, Serialize};

const TOOLWINDOW: isize = 0x0000_0080;
const APPWINDOW: isize = 0x0004_0000;

#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
pub struct SavedWindowState {
    pub width: f64,
    pub height: f64,
    pub x: f64,
    pub y: f64,
    #[serde(default)]
    pub maximized: bool,
    #[serde(default)]
    pub fullscreen: bool,
    #[serde(default = "default_decorated")]
    pub decorated: bool,
}

fn default_decorated() -> bool {
    true
}

impl SavedWindowState {
    pub fn load() -> Option<Self> {
        let directory = dirs::config_dir()?.join("com.astrodeck.app");
        let gpui_state = directory.join("gpui-window-state.json");
        let state = std::fs::read(&gpui_state)
            .ok()
            .and_then(|bytes| serde_json::from_slice::<Self>(&bytes).ok())
            .or_else(|| {
                let data: serde_json::Value = serde_json::from_slice(
                    &std::fs::read(directory.join(".window-state.json")).ok()?,
                )
                .ok()?;
                serde_json::from_value(data.get("main")?.clone()).ok()
            })?;
        Self::validated(state)
    }

    fn validated(state: Self) -> Option<Self> {
        (state.width.is_finite()
            && state.height.is_finite()
            && state.x.is_finite()
            && state.y.is_finite()
            && (320.0..=16_384.0).contains(&state.width)
            && (240.0..=16_384.0).contains(&state.height)
            && state.x.abs() <= 32_768.0
            && state.y.abs() <= 32_768.0)
            .then_some(state)
    }
}

fn persist_geometry(state: SavedWindowState) {
    let Some(state) = SavedWindowState::validated(state) else {
        return;
    };
    let Some(directory) = dirs::config_dir().map(|path| path.join("com.astrodeck.app")) else {
        return;
    };
    if std::fs::create_dir_all(&directory).is_err() {
        return;
    }
    let path = directory.join("gpui-window-state.json");
    if let Ok(bytes) = serde_json::to_vec(&state) {
        if let Ok(mut temporary_file) = tempfile::NamedTempFile::new_in(directory) {
            use std::io::Write;
            if temporary_file
                .write_all(&bytes)
                .and_then(|_| temporary_file.as_file().sync_all())
                .is_ok()
            {
                let _ = temporary_file.persist(path);
            }
        }
    }
}

#[cfg(windows)]
pub fn save_geometry(window: &gpui::Window, fullscreen: bool, decorated: bool) {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use windows::Win32::{
        Foundation::{HWND, RECT},
        UI::WindowsAndMessaging::{GetWindowRect, IsZoomed},
    };
    let Ok(handle) = HasWindowHandle::window_handle(window) else {
        return;
    };
    let RawWindowHandle::Win32(handle) = handle.as_raw() else {
        return;
    };
    let hwnd = HWND(handle.hwnd.get() as *mut std::ffi::c_void);
    let mut rect = RECT::default();
    if unsafe { GetWindowRect(hwnd, &mut rect) }.is_err() {
        return;
    }
    let state = SavedWindowState {
        width: (rect.right - rect.left) as f64,
        height: (rect.bottom - rect.top) as f64,
        x: rect.left as f64,
        y: rect.top as f64,
        maximized: unsafe { IsZoomed(hwnd).as_bool() },
        fullscreen,
        decorated,
    };
    persist_geometry(state);
}

#[cfg(not(windows))]
pub fn save_geometry(window: &gpui::Window, fullscreen: bool, decorated: bool) {
    let bounds = window.bounds();
    persist_geometry(SavedWindowState {
        width: f64::from(bounds.size.width),
        height: f64::from(bounds.size.height),
        x: f64::from(bounds.origin.x),
        y: f64::from(bounds.origin.y),
        maximized: false,
        fullscreen,
        decorated,
    });
}

#[cfg(windows)]
pub fn restore_geometry(window: &gpui::Window, state: SavedWindowState) {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use windows::Win32::{
        Foundation::HWND,
        UI::WindowsAndMessaging::{
            SetWindowPos, ShowWindow, SWP_NOACTIVATE, SWP_NOZORDER, SW_MAXIMIZE, SW_RESTORE,
        },
    };
    let Ok(handle) = HasWindowHandle::window_handle(window) else {
        return;
    };
    let RawWindowHandle::Win32(handle) = handle.as_raw() else {
        return;
    };
    let hwnd = HWND(handle.hwnd.get() as *mut std::ffi::c_void);
    unsafe {
        let _ = ShowWindow(hwnd, SW_RESTORE);
        let _ = SetWindowPos(
            hwnd,
            None,
            state.x.round() as i32,
            state.y.round() as i32,
            state.width.round() as i32,
            state.height.round() as i32,
            SWP_NOACTIVATE | SWP_NOZORDER,
        );
        if state.maximized {
            let _ = ShowWindow(hwnd, SW_MAXIMIZE);
        }
    }
}

#[cfg(not(windows))]
pub fn restore_geometry(_: &gpui::Window, _: SavedWindowState) {}

fn taskbar_style(style: isize, hide: bool) -> isize {
    if hide {
        (style | TOOLWINDOW) & !APPWINDOW
    } else {
        (style & !TOOLWINDOW) | APPWINDOW
    }
}

#[cfg(windows)]
pub fn is_visible(window: &gpui::Window) -> bool {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use windows::Win32::Foundation::HWND;
    use windows::Win32::UI::WindowsAndMessaging::IsWindowVisible;
    let Ok(handle) = HasWindowHandle::window_handle(window) else {
        return false;
    };
    let RawWindowHandle::Win32(handle) = handle.as_raw() else {
        return false;
    };
    unsafe { IsWindowVisible(HWND(handle.hwnd.get() as *mut std::ffi::c_void)).as_bool() }
}

#[cfg(not(windows))]
pub fn is_visible(_: &gpui::Window) -> bool {
    true
}

#[cfg(windows)]
pub fn set_taskbar_hidden(window: &gpui::Window, hide: bool) -> Result<(), String> {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use windows::Win32::Foundation::{GetLastError, SetLastError, ERROR_SUCCESS, HWND};
    use windows::Win32::UI::WindowsAndMessaging::{
        GetWindowLongPtrW, SetWindowLongPtrW, SetWindowPos, GWL_EXSTYLE, SWP_FRAMECHANGED,
        SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER,
    };
    let handle = HasWindowHandle::window_handle(window).map_err(|e| e.to_string())?;
    let RawWindowHandle::Win32(handle) = handle.as_raw() else {
        return Err("Not a Windows window".into());
    };
    let hwnd = HWND(handle.hwnd.get() as *mut std::ffi::c_void);
    unsafe {
        SetLastError(ERROR_SUCCESS);
        let current = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
        let error = GetLastError();
        if current == 0 && error != ERROR_SUCCESS {
            return Err(format!("Could not read window style: {error:?}"));
        }
        let next = taskbar_style(current, hide);
        SetLastError(ERROR_SUCCESS);
        let previous = SetWindowLongPtrW(hwnd, GWL_EXSTYLE, next);
        let error = GetLastError();
        if previous == 0 && error != ERROR_SUCCESS {
            return Err(format!("Could not update window style: {error:?}"));
        }
        SetWindowPos(
            hwnd,
            None,
            0,
            0,
            0,
            0,
            SWP_FRAMECHANGED | SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER,
        )
        .map_err(|e| e.to_string())?;
    }
    Ok(())
}

#[cfg(not(windows))]
pub fn set_taskbar_hidden(_: &gpui::Window, _: bool) -> Result<(), String> {
    Err("Taskbar visibility is not available on this platform yet".into())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn taskbar_style_preserves_unrelated_bits() {
        let original = 0x20 | APPWINDOW;
        let hidden = taskbar_style(original, true);
        assert_eq!(hidden, 0x20 | TOOLWINDOW);
        assert_eq!(taskbar_style(hidden, false), original);
    }
}
