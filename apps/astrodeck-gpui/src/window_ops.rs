//! The app's window as the system sees it: its place on screen, showing, hiding, taskbar button.
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

/// Where the window goes when it is neither maximized nor fullscreen, in screen pixels.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Serialize)]
pub struct Geometry {
    pub width: f64,
    pub height: f64,
    pub x: f64,
    pub y: f64,
    #[serde(default)]
    pub maximized: bool,
    /// The Tauri app saved the size without the frame around the window.
    #[serde(skip)]
    pub without_frame: bool,
}

/// For tests of the running app: `ASTRODECK_QUIET=1` keeps the window and the tray icon invisible
/// while everything else works as usual.
#[cfg(windows)]
pub fn quiet() -> bool {
    cfg!(debug_assertions) && std::env::var_os("ASTRODECK_QUIET").is_some()
}

fn directory() -> Option<PathBuf> {
    if cfg!(debug_assertions) && std::env::var_os("ASTRODECK_GPUI_PREFERENCES").is_some() {
        return Some(crate::settings::path()?.parent()?.to_path_buf());
    }
    Some(dirs::config_dir()?.join("com.astrodeck.app"))
}

impl Geometry {
    pub fn load() -> Option<Self> {
        let directory = directory()?;
        let own = std::fs::read(directory.join("gpui-window-state.json"))
            .ok()
            .and_then(|bytes| serde_json::from_slice::<Self>(&bytes).ok());
        own.or_else(|| Self::from_tauri(&std::fs::read(directory.join(".window-state.json")).ok()?))
            .filter(Self::valid)
    }

    fn from_tauri(bytes: &[u8]) -> Option<Self> {
        let data: serde_json::Value = serde_json::from_slice(bytes).ok()?;
        let saved: Self = serde_json::from_value(data.get("main")?.clone()).ok()?;
        Some(Self {
            without_frame: true,
            ..saved
        })
    }

    fn valid(&self) -> bool {
        (320.0..=16_384.0).contains(&self.width)
            && (240.0..=16_384.0).contains(&self.height)
            && self.x.abs() <= 32_768.0
            && self.y.abs() <= 32_768.0
    }

    pub fn save(&self) {
        let Some(directory) = directory().filter(|_| self.valid()) else {
            return;
        };
        let write = || -> std::io::Result<()> {
            std::fs::create_dir_all(&directory)?;
            let mut file = tempfile::NamedTempFile::new_in(&directory)?;
            serde_json::to_writer(&mut file, self)?;
            file.as_file().sync_all()?;
            file.persist(directory.join("gpui-window-state.json"))?;
            Ok(())
        };
        if let Err(error) = write() {
            eprintln!("Failed to save the window's place: {error}");
        }
    }
}

#[cfg(windows)]
pub use native::NativeWindow;
#[cfg(not(windows))]
pub use other::NativeWindow;

#[cfg(windows)]
mod native {
    use super::Geometry;
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
    use windows::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_CLOAK};
    use windows::Win32::Graphics::Gdi::*;
    use windows::Win32::System::Threading::GetCurrentThreadId;
    use windows::Win32::UI::HiDpi::GetDpiForWindow;
    use windows::Win32::UI::WindowsAndMessaging::*;

    /// Apart from reading, use this only while nothing holds on to the app: the system reports
    /// changes to the window right away, and gpui misses reports it cannot take in.
    #[derive(Clone, Copy)]
    pub struct NativeWindow(HWND);

    unsafe extern "system" fn refuse_activation(
        code: i32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        if code == HCBT_ACTIVATE as i32 {
            return LRESULT(1);
        }
        unsafe { CallNextHookEx(None, code, wparam, lparam) }
    }

    impl NativeWindow {
        pub fn of(window: &gpui::Window) -> Option<Self> {
            let handle = HasWindowHandle::window_handle(window).ok()?;
            let RawWindowHandle::Win32(handle) = handle.as_raw() else {
                return None;
            };
            Some(Self(HWND(handle.hwnd.get() as *mut std::ffi::c_void)))
        }

        pub fn key(self) -> isize {
            self.0 .0 as isize
        }

        pub fn is_visible(self) -> bool {
            unsafe { IsWindowVisible(self.0) }.as_bool()
        }

        pub fn is_minimized(self) -> bool {
            unsafe { IsIconic(self.0) }.as_bool()
        }

        pub fn geometry(self) -> Option<Geometry> {
            let mut placement = WINDOWPLACEMENT {
                length: std::mem::size_of::<WINDOWPLACEMENT>() as u32,
                ..Default::default()
            };
            let mut rect = RECT::default();
            let maximized = unsafe {
                GetWindowPlacement(self.0, &mut placement).ok()?;
                if !IsZoomed(self.0).as_bool() && !self.is_minimized() {
                    GetWindowRect(self.0, &mut rect).ok()?;
                    false
                } else {
                    // This rectangle counts from the area beside the taskbar.
                    let mut monitor = MONITORINFO {
                        cbSize: std::mem::size_of::<MONITORINFO>() as u32,
                        ..Default::default()
                    };
                    let nearest = MonitorFromWindow(self.0, MONITOR_DEFAULTTONEAREST);
                    let _ = GetMonitorInfoW(nearest, &mut monitor);
                    let (dx, dy) = (
                        monitor.rcWork.left - monitor.rcMonitor.left,
                        monitor.rcWork.top - monitor.rcMonitor.top,
                    );
                    rect = placement.rcNormalPosition;
                    let _ = OffsetRect(&mut rect, dx, dy);
                    IsZoomed(self.0).as_bool() || placement.flags.contains(WPF_RESTORETOMAXIMIZED)
                }
            };
            Some(Geometry {
                width: f64::from(rect.right - rect.left),
                height: f64::from(rect.bottom - rect.top),
                x: f64::from(rect.left),
                y: f64::from(rect.top),
                maximized,
                without_frame: false,
            })
        }

        /// Puts the still hidden window in its place, 800 × 600 where Windows likes when there is
        /// no saved one.
        pub fn place(self, saved: Option<Geometry>) {
            let (mut outer, mut inner) = (RECT::default(), RECT::default());
            unsafe {
                let _ = GetWindowRect(self.0, &mut outer);
                let _ = GetClientRect(self.0, &mut inner);
                let scale = f64::from(GetDpiForWindow(self.0)) / 96.0;
                let target = saved.unwrap_or(Geometry {
                    width: 800.0 * scale,
                    height: 600.0 * scale,
                    x: f64::from(outer.left),
                    y: f64::from(outer.top),
                    maximized: false,
                    without_frame: true,
                });
                let (mut width, mut height) = (target.width as i32, target.height as i32);
                if target.without_frame {
                    width += (outer.right - outer.left) - inner.right;
                    height += (outer.bottom - outer.top) - inner.bottom;
                }
                let (x, y) = (target.x as i32, target.y as i32);
                let wanted = RECT {
                    left: x,
                    top: y,
                    right: x + width,
                    bottom: y + height,
                };
                let mut flags = SWP_NOACTIVATE | SWP_NOZORDER;
                // Its monitor may be gone.
                if MonitorFromRect(&wanted, MONITOR_DEFAULTTONULL).is_invalid() {
                    flags |= SWP_NOMOVE;
                }
                // Moving to a monitor with another scale changes the size, so set it again.
                for _ in 0..2 {
                    let _ = SetWindowPos(self.0, None, x, y, width, height, flags);
                }
            }
        }

        /// Shows the window and leaves the focus where it is.
        pub fn show(self, maximize: bool) {
            unsafe {
                if self.is_minimized() {
                    let mut placement = WINDOWPLACEMENT {
                        length: std::mem::size_of::<WINDOWPLACEMENT>() as u32,
                        ..Default::default()
                    };
                    if GetWindowPlacement(self.0, &mut placement).is_ok() {
                        placement.showCmd = SW_SHOWNOACTIVATE.0 as u32;
                        let _ = SetWindowPlacement(self.0, &placement);
                    }
                }
                if !maximize {
                    let _ = ShowWindow(self.0, SW_SHOWNA);
                    return;
                }
                // Windows wants to activate what it maximizes; this hook turns that down.
                let hook =
                    SetWindowsHookExW(WH_CBT, Some(refuse_activation), None, GetCurrentThreadId());
                let _ = ShowWindow(self.0, SW_SHOWMAXIMIZED);
                if let Ok(hook) = hook {
                    let _ = UnhookWindowsHookEx(hook);
                }
            }
        }

        pub fn cloak(self) {
            let on = windows::core::BOOL::from(true);
            unsafe {
                let _ = DwmSetWindowAttribute(self.0, DWMWA_CLOAK, (&raw const on).cast(), 4);
            }
        }

        pub fn hide(self) {
            unsafe {
                let _ = ShowWindow(self.0, SW_HIDE);
            }
        }

        pub fn set_taskbar_hidden(self, hide: bool) {
            let (tool, app) = (WS_EX_TOOLWINDOW.0 as isize, WS_EX_APPWINDOW.0 as isize);
            unsafe {
                let style = GetWindowLongPtrW(self.0, GWL_EXSTYLE);
                let next = if hide {
                    (style | tool) & !app
                } else {
                    (style & !tool) | app
                };
                SetWindowLongPtrW(self.0, GWL_EXSTYLE, next);
                let flags =
                    SWP_FRAMECHANGED | SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER;
                let _ = SetWindowPos(self.0, None, 0, 0, 0, 0, flags);
            }
        }
    }
}

#[cfg(not(windows))]
mod other {
    use super::Geometry;

    /// These systems have no tray icon yet, so the window is always there.
    #[derive(Clone, Copy)]
    pub struct NativeWindow(Geometry);

    impl NativeWindow {
        pub fn of(window: &gpui::Window) -> Option<Self> {
            let bounds = window.bounds();
            Some(Self(Geometry {
                width: f64::from(bounds.size.width),
                height: f64::from(bounds.size.height),
                x: f64::from(bounds.origin.x),
                y: f64::from(bounds.origin.y),
                maximized: window.is_maximized(),
                without_frame: false,
            }))
        }

        pub fn is_visible(self) -> bool {
            true
        }

        pub fn is_minimized(self) -> bool {
            false
        }

        pub fn geometry(self) -> Option<Geometry> {
            Some(self.0)
        }
    }
}

/// Leaves parts of a website to the window behind it, which gets the clicks there. A part is left,
/// top, width and height in pixels, from the corner of the website, with rounded corners.
#[cfg(windows)]
pub fn open_holes(website: &wry::WebView, parts: &[[i32; 4]], corner: i32) {
    use wry::WebViewExtWindows;
    let mut target = Default::default();
    if unsafe { website.controller().ParentWindow(&mut target) }.is_ok() {
        cut(windows::Win32::Foundation::HWND(target.0), parts, corner);
    }
}

#[cfg(windows)]
fn cut(target: windows::Win32::Foundation::HWND, parts: &[[i32; 4]], corner: i32) {
    use windows::Win32::Graphics::Gdi::*;
    unsafe {
        if parts.is_empty() {
            SetWindowRgn(target, None, true);
            return;
        }
        // Larger than any window, so the region also fits after the window is resized.
        let region = CreateRectRgn(0, 0, 32_000, 32_000);
        for &[left, top, width, height] in parts {
            // The website still reaches a pixel under the soft edge.
            let (right, bottom) = (left + width, top + height);
            let hole = CreateRoundRectRgn(left + 1, top + 1, right, bottom, corner * 2, corner * 2);
            CombineRgn(Some(region), Some(region), Some(hole), RGN_DIFF);
            let _ = DeleteObject(hole.into());
        }
        // The window owns the region from here on.
        SetWindowRgn(target, Some(region), true);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn takes_over_the_place_the_tauri_app_saved() {
        let saved = br#"{"main":{"width":1280,"height":720,"x":-8,"y":40,"prev_x":0,"prev_y":0,
            "maximized":true,"visible":true,"decorated":true,"fullscreen":false}}"#;
        let geometry = Geometry::from_tauri(saved).unwrap();
        assert_eq!((geometry.width, geometry.height), (1280.0, 720.0));
        assert_eq!((geometry.x, geometry.y), (-8.0, 40.0));
        assert!(geometry.maximized && geometry.without_frame && geometry.valid());
    }

    #[test]
    fn a_broken_saved_place_is_not_used() {
        let place = |width, x| Geometry {
            width,
            height: 600.0,
            x,
            y: 0.0,
            maximized: false,
            without_frame: false,
        };
        assert!(place(800.0, 0.0).valid());
        assert!(!place(12.0, 0.0).valid());
        assert!(!place(800.0, 1e9).valid());
        assert!(!place(f64::NAN, 0.0).valid());
    }

    #[cfg(windows)]
    #[test]
    fn only_the_notification_is_cut_out() {
        use windows::core::w;
        use windows::Win32::{Graphics::Gdi::*, UI::WindowsAndMessaging::*};
        unsafe {
            // Never shown.
            let style = WINDOW_EX_STYLE(0);
            let made = CreateWindowExW(
                style,
                w!("STATIC"),
                w!(""),
                WS_POPUP,
                0,
                0,
                1100,
                700,
                None,
                None,
                None,
                None,
            );
            let target = made.unwrap();
            let takes = |x, y| {
                let region = CreateRectRgn(0, 0, 0, 0);
                let cut = GetWindowRgn(target, region) != RGN_ERROR;
                let inside = !cut || PtInRegion(region, x, y).as_bool();
                let _ = DeleteObject(region.into());
                inside
            };
            cut(target, &[[300, 18, 460, 84], [300, 112, 460, 84]], 24);
            assert!(!takes(500, 60) && !takes(500, 150));
            assert!(takes(500, 107) && takes(500, 400) && takes(100, 60));
            assert!(takes(301, 19), "the corners are round");
            cut(target, &[], 24);
            assert!(takes(500, 60));
            DestroyWindow(target).unwrap();
        }
    }
}
