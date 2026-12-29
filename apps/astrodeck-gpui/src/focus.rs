//! Keeps the window from taking the focus away from other programs.
//!
//! Games on another monitor minimize or let go of the mouse when a click activates AstroDeck.
//! The window still gets clicks and drags. Only a click in a text field activates it, for typing,
//! and leaving the field gives the focus back.
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering::SeqCst};
use std::sync::{Mutex, MutexGuard};
use windows::core::BOOL;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::UI::Accessibility::{SetWinEventHook, HWINEVENTHOOK};
use windows::Win32::UI::WindowsAndMessaging::*;

static MAIN: AtomicIsize = AtomicIsize::new(0);
/// The window of another program that had the focus last.
static OTHER: AtomicIsize = AtomicIsize::new(0);
static TYPING: AtomicBool = AtomicBool::new(false);
/// The window procedures that ours stands in front of, by window.
static BEFORE: Mutex<Option<HashMap<isize, isize>>> = Mutex::new(None);

type Procedure = unsafe extern "system" fn(HWND, u32, WPARAM, LPARAM) -> LRESULT;

fn window(key: isize) -> HWND {
    HWND(key as *mut std::ffi::c_void)
}

fn before() -> MutexGuard<'static, Option<HashMap<isize, isize>>> {
    BEFORE
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Call once with the app's window, on the thread that owns it.
pub fn install(main: isize) {
    MAIN.store(main, SeqCst);
    cover(main);
    unsafe {
        let _ = SetWinEventHook(
            EVENT_SYSTEM_FOREGROUND,
            EVENT_SYSTEM_FOREGROUND,
            None,
            Some(foreground_changed),
            0,
            0,
            WINEVENT_OUTOFCONTEXT,
        );
    }
}

/// Takes in the window and every window inside it. Already covered ones are left alone.
pub fn cover(root: isize) {
    unsafe extern "system" fn visit(child: HWND, _: LPARAM) -> BOOL {
        cover_one(child);
        true.into()
    }
    cover_one(window(root));
    unsafe {
        let _ = EnumChildWindows(Some(window(root)), Some(visit), LPARAM(0));
    }
}

fn cover_one(target: HWND) {
    let key = target.0 as isize;
    if key == 0 || before().get_or_insert_default().contains_key(&key) {
        return;
    }
    unsafe {
        let style = GetWindowLongPtrW(target, GWL_EXSTYLE);
        SetWindowLongPtrW(target, GWL_EXSTYLE, style | WS_EX_NOACTIVATE.0 as isize);
        // Fails with 0 for the parts of a web view that live in another process.
        let previous = SetWindowLongPtrW(
            target,
            GWLP_WNDPROC,
            procedure as Procedure as usize as isize,
        );
        before().get_or_insert_default().insert(key, previous);
    }
}

unsafe extern "system" fn procedure(
    target: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let typing = TYPING.load(SeqCst);
    match message {
        WM_MOUSEACTIVATE => {
            remember_other();
            if !typing {
                return LRESULT(MA_NOACTIVATE as isize);
            }
        }
        WM_PARENTNOTIFY if wparam.0 & 0xffff == WM_CREATE as usize => cover_one(window(lparam.0)),
        WM_ACTIVATE if wparam.0 & 0xffff != 0 && !typing => give_back(),
        _ => {}
    }
    let key = target.0 as isize;
    let previous = {
        let mut before = before();
        let windows = before.get_or_insert_default();
        // The number of a closed window can come back for a new one.
        let found = if message == WM_NCDESTROY {
            windows.remove(&key)
        } else {
            windows.get(&key).copied()
        };
        found.unwrap_or(0)
    };
    unsafe {
        if previous == 0 {
            return DefWindowProcW(target, message, wparam, lparam);
        }
        CallWindowProcW(
            Some(std::mem::transmute::<isize, Procedure>(previous)),
            target,
            message,
            wparam,
            lparam,
        )
    }
}

fn ours(target: HWND) -> bool {
    let main = MAIN.load(SeqCst);
    main != 0
        && (target.0 as isize == main || unsafe { GetAncestor(target, GA_ROOT) }.0 as isize == main)
}

fn remember_other() {
    let current = unsafe { GetForegroundWindow() };
    if !current.is_invalid() && !ours(current) {
        OTHER.store(current.0 as isize, SeqCst);
    }
}

fn give_back() {
    let other = window(OTHER.load(SeqCst));
    if !other.is_invalid() && !ours(other) {
        unsafe {
            let _ = SetForegroundWindow(other);
        }
    }
}

unsafe extern "system" fn foreground_changed(
    _: HWINEVENTHOOK,
    _: u32,
    target: HWND,
    _: i32,
    _: i32,
    _: u32,
    _: u32,
) {
    if target.is_invalid() {
        return;
    }
    if !ours(target) {
        OTHER.store(target.0 as isize, SeqCst);
    } else if !TYPING.load(SeqCst) {
        give_back();
    }
}

/// Lets the window have the focus while a text field is in use.
pub fn set_typing(typing: bool) {
    if MAIN.load(SeqCst) == 0 || TYPING.load(SeqCst) == typing {
        return;
    }
    if typing {
        remember_other();
        TYPING.store(true, SeqCst);
        unsafe {
            let _ = SetForegroundWindow(window(MAIN.load(SeqCst)));
        }
    } else {
        TYPING.store(false, SeqCst);
        give_back();
    }
}
