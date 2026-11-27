//! Platform window helpers shared by launch and settings.
const TOOLWINDOW: isize = 0x0000_0080;
const APPWINDOW: isize = 0x0004_0000;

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
