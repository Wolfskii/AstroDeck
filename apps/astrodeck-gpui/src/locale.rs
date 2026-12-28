//! Date and clock formats of the system display language, which is what the web view used.
#[cfg(debug_assertions)]
use std::sync::OnceLock;

/// Lets the parity captures use a fixed locale.
#[cfg(debug_assertions)]
pub static OVERRIDE: OnceLock<String> = OnceLock::new();

#[cfg(windows)]
fn info(kind: u32) -> Option<String> {
    use windows::core::{HSTRING, PCWSTR};
    use windows::Win32::Globalization::{GetLocaleInfoEx, GetUserDefaultUILanguage, LCIDToLocaleName};

    let mut name = [0u16; 85];
    #[cfg(debug_assertions)]
    let forced = OVERRIDE.get().map(HSTRING::from);
    #[cfg(not(debug_assertions))]
    let forced: Option<HSTRING> = None;
    if forced.is_none() {
        let language = unsafe { GetUserDefaultUILanguage() };
        if unsafe { LCIDToLocaleName(u32::from(language), Some(&mut name), 0) } == 0 {
            return None;
        }
    }
    let locale = forced
        .as_ref()
        .map_or(PCWSTR(name.as_ptr()), |forced| PCWSTR(forced.as_ptr()));
    let mut value = [0u16; 80];
    let length = unsafe { GetLocaleInfoEx(locale, kind, Some(&mut value)) };
    (length > 1).then(|| String::from_utf16_lossy(&value[..length as usize - 1]))
}

#[cfg(not(windows))]
fn info(_: u32) -> Option<String> {
    None
}

/// Whether the clock shows AM and PM.
pub fn twelve_hour() -> bool {
    const LOCALE_ITIME: u32 = 0x23;
    match info(LOCALE_ITIME) {
        Some(value) => value == "0",
        None => std::env::var("LC_TIME")
            .or_else(|_| std::env::var("LANG"))
            .is_ok_and(|locale| locale.starts_with("en_US")),
    }
}

/// Short weekday name; 0 is Monday.
pub fn weekday(from_monday: u32) -> String {
    const LOCALE_SABBREVDAYNAME1: u32 = 0x31;
    info(LOCALE_SABBREVDAYNAME1 + from_monday).unwrap_or_else(|| {
        ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"][from_monday as usize % 7].into()
    })
}

/// A date such as "Mon, Dec 28" or "mån 28 dec.".
pub fn short_date(date: chrono::NaiveDate) -> String {
    use chrono::Datelike;
    const LOCALE_SABBREVMONTHNAME1: u32 = 0x44;
    let month = info(LOCALE_SABBREVMONTHNAME1 + date.month0())
        .unwrap_or_else(|| date.format("%b").to_string());
    let day = weekday(date.weekday().num_days_from_monday());
    if twelve_hour() {
        format!("{day}, {month} {}", date.day())
    } else {
        format!("{day} {} {month}", date.day())
    }
}
