//! Date and clock formats of the system display language, which is what the web view used.
#[cfg(debug_assertions)]
use std::sync::OnceLock;

/// Lets the parity captures use a fixed locale.
#[cfg(debug_assertions)]
#[cfg_attr(not(windows), allow(dead_code))]
pub static OVERRIDE: OnceLock<String> = OnceLock::new();

/// The display language, such as "sv-SE".
#[cfg(windows)]
fn language() -> Option<String> {
    use windows::Win32::Globalization::{GetUserDefaultUILanguage, LCIDToLocaleName};

    #[cfg(debug_assertions)]
    if let Some(forced) = OVERRIDE.get() {
        return Some(forced.clone());
    }
    let mut name = [0u16; 85];
    let language = unsafe { GetUserDefaultUILanguage() };
    let length = unsafe { LCIDToLocaleName(u32::from(language), Some(&mut name), 0) };
    (length > 1).then(|| String::from_utf16_lossy(&name[..length as usize - 1]))
}

#[cfg(windows)]
fn info(kind: u32) -> Option<String> {
    use windows::core::HSTRING;
    use windows::Win32::Globalization::GetLocaleInfoEx;

    let mut value = [0u16; 80];
    let length = unsafe { GetLocaleInfoEx(&HSTRING::from(language()?), kind, Some(&mut value)) };
    (length > 1).then(|| String::from_utf16_lossy(&value[..length as usize - 1]))
}

/// A date with the fields of an ICU skeleton such as "MMMEd". Browsers use the same library, so
/// the order, the dots and the names are the same.
#[cfg(windows)]
fn icu_date(date: chrono::NaiveDate, skeleton: &str) -> Option<String> {
    use windows::core::{HSTRING, PCSTR};
    use windows::Win32::Globalization::{
        udat_close, udat_format, udat_open, udatpg_close, udatpg_getBestPattern, udatpg_open,
        UDAT_PATTERN, U_ZERO_ERROR,
    };

    let locale = std::ffi::CString::new(language()?).ok()?;
    let locale = PCSTR(locale.as_ptr().cast());
    let (skeleton, zone) = (HSTRING::from(skeleton), HSTRING::from("Etc/UTC"));
    let noon = date.and_hms_opt(12, 0, 0)?.and_utc().timestamp_millis() as f64;
    let mut status = U_ZERO_ERROR;
    let (mut pattern, mut text) = ([0u16; 80], [0u16; 120]);
    // Every ICU call does nothing once `status` holds an error.
    let length = unsafe {
        let patterns = udatpg_open(locale, &mut status);
        let length = udatpg_getBestPattern(
            patterns,
            skeleton.as_ptr(),
            skeleton.len() as i32,
            pattern.as_mut_ptr(),
            pattern.len() as i32,
            &mut status,
        );
        if !patterns.is_null() {
            udatpg_close(patterns);
        }
        let style = UDAT_PATTERN;
        let format = udat_open(
            style,
            style,
            locale,
            zone.as_ptr(),
            zone.len() as i32,
            pattern.as_ptr(),
            length,
            &mut status,
        );
        let length = udat_format(
            format.cast(),
            noon,
            text.as_mut_ptr(),
            text.len() as i32,
            std::ptr::null_mut(),
            &mut status,
        );
        if !format.is_null() {
            udat_close(format);
        }
        length
    };
    (status.0 <= 0 && length > 0).then(|| String::from_utf16_lossy(&text[..length as usize]))
}

#[cfg(not(windows))]
fn icu_date(_: chrono::NaiveDate, _: &str) -> Option<String> {
    None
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

/// The time now, with seconds.
pub fn time_of_day() -> String {
    let format = if twelve_hour() {
        "%-I:%M:%S %p"
    } else {
        "%H:%M:%S"
    };
    chrono::Local::now().format(format).to_string()
}

/// Short weekday name.
pub fn weekday(date: chrono::NaiveDate) -> String {
    icu_date(date, "EEE").unwrap_or_else(|| date.format("%a").to_string())
}

/// A date such as "Mon, Dec 28" or "mån 28 dec.".
pub fn short_date(date: chrono::NaiveDate) -> String {
    icu_date(date, "MMMEd").unwrap_or_else(|| date.format("%a, %b %-d").to_string())
}

#[cfg(all(test, windows))]
mod tests {
    #[test]
    fn dates_follow_the_display_language() {
        let _ = super::OVERRIDE.set("sv-SE".into());
        let date = chrono::NaiveDate::from_ymd_opt(2026, 12, 31).unwrap();
        assert_eq!(super::weekday(date), "tors");
        assert_eq!(super::short_date(date), "tors 31 dec.");
    }
}
