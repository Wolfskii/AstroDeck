//! An app's presence in Windows: one running copy (a second launch hands its `--action=<name>` to the
//! first and exits) and a tray icon with a menu. A hidden window on a thread of its own owns both;
//! what happens in it reaches the app through a channel.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;
use std::sync::{Mutex, OnceLock};

use windows::core::{w, HSTRING, PCWSTR};
use windows::Win32::Foundation::{
    CloseHandle, GetLastError, ERROR_ALREADY_EXISTS, HANDLE, HWND, LPARAM, LRESULT, POINT, WPARAM,
};
use windows::Win32::System::DataExchange::COPYDATASTRUCT;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::CreateMutexW;
use windows::Win32::UI::Shell::{
    Shell_NotifyIconW, NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NOTIFYICONDATAW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, CreateWindowExW, DefWindowProcW, DestroyMenu, DispatchMessageW,
    FindWindowW, GetCursorPos, GetMessageW, LoadIconW, PostMessageW, PostQuitMessage,
    RegisterClassW, RegisterWindowMessageW, SendMessageW, SetForegroundWindow, TrackPopupMenu,
    TranslateMessage, IDI_APPLICATION, MF_SEPARATOR, MF_STRING, MSG, TPM_BOTTOMALIGN,
    TPM_RETURNCMD, TPM_RIGHTBUTTON, WM_APP, WM_CLOSE, WM_COPYDATA, WM_DESTROY, WM_LBUTTONUP,
    WM_NULL, WM_RBUTTONUP, WNDCLASSW, WS_EX_TOOLWINDOW,
};

// Adapted from Desqu's native GPUI tray implementation.
use crate::Identity;

/// What the tray thread tells the app.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Event {
    /// A second launch asked for this.
    Action(String),
    /// The icon was clicked.
    Click,
    /// This entry of the icon's menu was chosen.
    Menu(Entry),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Entry {
    Toggle,
    Settings,
    Quit,
}

/// Whether the window is open, which decides what the first menu entry says.
pub static WINDOW_SHOWN: AtomicBool = AtomicBool::new(false);

const TRAY_MESSAGE: u32 = WM_APP + 1;
/// The menu; `None` is a line between entries. Command ids are positions plus one, as 0 means that
/// nothing was chosen.
const MENU: [Option<Entry>; 4] = [
    Some(Entry::Toggle),
    Some(Entry::Settings),
    None,
    Some(Entry::Quit),
];

fn label(entry: Entry, shown: bool) -> PCWSTR {
    match entry {
        Entry::Toggle if shown => w!("Hide AstroDeck"),
        Entry::Toggle => w!("Show AstroDeck"),
        Entry::Settings => w!("Settings"),
        Entry::Quit => w!("Quit AstroDeck"),
    }
}

struct State {
    sink: Mutex<Sender<Event>>,
    tag: usize,
    taskbar_created: u32,
}

static STATE: OnceLock<State> = OnceLock::new();

fn send(event: Event) {
    if let Some(state) = STATE.get() {
        let _ = state
            .sink
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .send(event);
    }
}

/// Held for as long as this is the running copy; letting go of it (dropping it) frees the name again, which
/// is what lets a program only *ask* whether a copy is running.
pub struct SingleInstance(HANDLE);

impl Drop for SingleInstance {
    fn drop(&mut self) {
        // SAFETY: the handle was created by `single_instance` and is closed once.
        unsafe {
            let _ = CloseHandle(self.0);
        }
    }
}

/// `Some` for the first copy; `None` when another one is already running.
pub fn single_instance(id: &Identity) -> Option<SingleInstance> {
    let name = HSTRING::from(id.mutex_name());
    // SAFETY: a named mutex owned for the life of the process.
    unsafe {
        let handle = CreateMutexW(None, true, PCWSTR(name.as_ptr())).ok()?;
        if GetLastError() == ERROR_ALREADY_EXISTS {
            let _ = CloseHandle(handle);
            return None;
        }
        Some(SingleInstance(handle))
    }
}

/// Hands an action to the running copy. Returns whether it was delivered.
pub fn forward_action(id: &Identity, action: &str) -> bool {
    let class = HSTRING::from(id.window_class());
    // SAFETY: the data outlives the synchronous SendMessage.
    unsafe {
        let Ok(target) = FindWindowW(PCWSTR(class.as_ptr()), None) else {
            return false;
        };
        let bytes = action.as_bytes();
        let data = COPYDATASTRUCT {
            dwData: id.data_tag(),
            cbData: bytes.len() as u32,
            lpData: bytes.as_ptr() as *mut _,
        };
        SendMessageW(
            target,
            WM_COPYDATA,
            Some(WPARAM(0)),
            Some(LPARAM(&data as *const _ as isize)),
        )
        .0 != 0
    }
}

pub struct Tray {
    hwnd: isize,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl Drop for Tray {
    fn drop(&mut self) {
        // SAFETY: asks the tray thread's window to close itself (which removes the icon).
        unsafe {
            let _ = PostMessageW(
                Some(HWND(self.hwnd as *mut _)),
                WM_CLOSE,
                WPARAM(0),
                LPARAM(0),
            );
        }
        // Without waiting, the app can be gone before its icon is.
        let _ = self.thread.take().map(std::thread::JoinHandle::join);
    }
}

fn add_icon(hwnd: HWND, tooltip: &str) -> bool {
    if crate::window_ops::quiet() {
        return true;
    }
    // SAFETY: plain shell calls with a fully initialised structure.
    unsafe {
        let mut nid = NOTIFYICONDATAW {
            cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: hwnd,
            uID: 1,
            ..Default::default()
        };
        nid.uFlags = NIF_ICON | NIF_MESSAGE | NIF_TIP;
        nid.uCallbackMessage = TRAY_MESSAGE;
        // The icon the app's build embedded (resource 1); the stock application icon if there is none.
        let instance = GetModuleHandleW(None).unwrap_or_default();
        #[allow(clippy::manual_dangling_ptr)]
        // resource id 1 as a pointer: the Windows MAKEINTRESOURCE idiom
        let resource = PCWSTR(1 as *const u16);
        nid.hIcon = LoadIconW(Some(instance.into()), resource)
            .or_else(|_| LoadIconW(None, IDI_APPLICATION))
            .unwrap_or_default();
        for (i, c) in tooltip.encode_utf16().take(nid.szTip.len() - 1).enumerate() {
            nid.szTip[i] = c;
        }
        Shell_NotifyIconW(NIM_ADD, &nid).as_bool()
    }
}

fn remove_icon(hwnd: HWND) {
    // SAFETY: removes the icon added above.
    unsafe {
        let nid = NOTIFYICONDATAW {
            cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: hwnd,
            uID: 1,
            ..Default::default()
        };
        let _ = Shell_NotifyIconW(NIM_DELETE, &nid);
    }
}

fn show_menu(hwnd: HWND) {
    // SAFETY: a popup menu used and destroyed here; the window is brought forward first so that the
    // menu closes when the user clicks elsewhere (documented Shell_NotifyIcon behaviour).
    unsafe {
        let Ok(menu) = CreatePopupMenu() else { return };
        let shown = WINDOW_SHOWN.load(Ordering::Relaxed);
        for (i, entry) in MENU.iter().enumerate() {
            let _ = match entry {
                Some(entry) => AppendMenuW(menu, MF_STRING, i + 1, label(*entry, shown)),
                None => AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null()),
            };
        }
        let mut at = POINT::default();
        let _ = GetCursorPos(&mut at);
        let _ = SetForegroundWindow(hwnd);
        let cmd = TrackPopupMenu(
            menu,
            TPM_RETURNCMD | TPM_RIGHTBUTTON | TPM_BOTTOMALIGN,
            at.x,
            at.y,
            None,
            hwnd,
            None,
        );
        let _ = PostMessageW(Some(hwnd), WM_NULL, WPARAM(0), LPARAM(0));
        let _ = DestroyMenu(menu);
        let chosen = (cmd.0 as usize)
            .checked_sub(1)
            .and_then(|at| MENU.get(at).copied().flatten());
        if let Some(entry) = chosen {
            send(Event::Menu(entry));
        }
    }
}

unsafe extern "system" fn proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    let state = STATE.get();
    match msg {
        TRAY_MESSAGE => {
            match lparam.0 as u32 {
                WM_LBUTTONUP => send(Event::Click),
                WM_RBUTTONUP => show_menu(hwnd),
                _ => {}
            }
            LRESULT(0)
        }
        WM_COPYDATA => {
            // SAFETY: for WM_COPYDATA `lparam` points to the sender's COPYDATASTRUCT for this call.
            let data = unsafe { &*(lparam.0 as *const COPYDATASTRUCT) };
            if state.is_some_and(|s| data.dwData == s.tag) && !data.lpData.is_null() {
                // SAFETY: the sender gave `cbData` readable bytes at `lpData`.
                let bytes = unsafe {
                    std::slice::from_raw_parts(data.lpData as *const u8, data.cbData as usize)
                };
                send(Event::Action(String::from_utf8_lossy(bytes).into_owned()));
                return LRESULT(1);
            }
            LRESULT(0)
        }
        WM_CLOSE => {
            remove_icon(hwnd);
            // SAFETY: ends this thread's message loop.
            unsafe { PostQuitMessage(0) };
            LRESULT(0)
        }
        WM_DESTROY => LRESULT(0),
        m if state.is_some_and(|s| s.taskbar_created == m) => {
            // Explorer restarted: its tray is empty again.
            let _ = add_icon(hwnd, TOOLTIP.get().map_or("AstroDeck", String::as_str));
            LRESULT(0)
        }
        // SAFETY: default handling for everything else.
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}

static TOOLTIP: OnceLock<String> = OnceLock::new();

/// Starts the tray icon (tooltip = the app's name) and the window that receives actions from
/// second launches.
pub fn start(id: &Identity, events: Sender<Event>) -> Result<Tray, String> {
    let class = id.window_class();
    let (ready_tx, ready_rx) = std::sync::mpsc::channel::<Result<isize, String>>();
    let _ = TOOLTIP.set(id.name.to_string());
    let tooltip = id.name.to_string();
    // SAFETY: registered once per process; the callback only uses the shared state.
    let taskbar_created = unsafe { RegisterWindowMessageW(w!("TaskbarCreated")) };
    let _ = STATE.set(State {
        sink: Mutex::new(events),
        tag: id.data_tag(),
        taskbar_created,
    });
    let thread = std::thread::Builder::new()
        .name("tray".into())
        .spawn(move || {
            let class = HSTRING::from(class);
            // SAFETY: a window class and a hidden window used only on this thread.
            unsafe {
                let instance = GetModuleHandleW(None).unwrap_or_default();
                let wc = WNDCLASSW {
                    lpfnWndProc: Some(proc),
                    hInstance: instance.into(),
                    lpszClassName: PCWSTR(class.as_ptr()),
                    ..Default::default()
                };
                RegisterClassW(&wc);
                let title = HSTRING::from(tooltip.as_str());
                let hwnd = match CreateWindowExW(
                    WS_EX_TOOLWINDOW,
                    PCWSTR(class.as_ptr()),
                    PCWSTR(title.as_ptr()),
                    Default::default(),
                    0,
                    0,
                    0,
                    0,
                    None,
                    None,
                    Some(instance.into()),
                    None,
                ) {
                    Ok(h) => h,
                    Err(e) => {
                        let _ = ready_tx.send(Err(e.to_string()));
                        return;
                    }
                };
                if !add_icon(hwnd, &tooltip) {
                    let _ = ready_tx.send(Err("Windows did not accept the tray icon".into()));
                    return;
                }
                let _ = ready_tx.send(Ok(hwnd.0 as isize));
                let mut msg = MSG::default();
                while GetMessageW(&mut msg, None, 0, 0).as_bool() {
                    let _ = TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
            }
        })
        .map_err(|e| e.to_string())?;
    let hwnd = ready_rx.recv().map_err(|e| e.to_string())??;
    Ok(Tray {
        hwnd,
        thread: Some(thread),
    })
}
