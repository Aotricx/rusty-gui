//! Reads the date and time settings of the system for [`crate::locale`].
//!
//! | Platform | Source |
//! |---|---|
//! | macOS | `CFLocaleCopyCurrent` and `CFCalendarCopyCurrent`, with a CoreFoundation notice of changes |
//! | Windows | `GetLocaleInfoEx` for the user, read again on `WM_SETTINGCHANGE` |
//! | Linux | The region of `LC_ALL`, `LC_TIME` or `LANG`, and in GNOME the clock of its settings |

#[cfg(target_os = "macos")]
mod macos;
#[cfg(all(test, target_os = "macos"))]
pub(crate) use macos::read_named;
#[cfg(target_os = "macos")]
pub(crate) use macos::{observe, read};

#[cfg(windows)]
mod windows;
#[cfg(windows)]
pub(crate) use windows::{language, observe, read, today};

#[cfg(target_os = "linux")]
mod gnome;
#[cfg(target_os = "linux")]
pub(crate) use gnome::{observe, read};

#[cfg(not(any(target_os = "macos", target_os = "linux", windows)))]
pub(crate) fn observe() {}

#[cfg(not(any(target_os = "macos", target_os = "linux", windows)))]
pub(crate) fn read() -> Option<crate::locale::Formats> {
    Some(from_variables(|name| std::env::var(name).ok()))
}

/// The language the user reads, such as `zh_TW.UTF-8`. macOS picks faces for it by itself.
#[cfg(not(windows))]
pub(crate) fn language() -> Option<String> {
    let of = |name: &str| std::env::var(name).ok().filter(|v| !v.is_empty());
    let mut names = ["LC_ALL", "LC_CTYPE", "LANG"].into_iter();
    names
        .find_map(of)
        .filter(|_| cfg!(not(target_os = "macos")))
}

/// The formats that a POSIX environment asks for. `C` is the American order with a 24-hour clock.
#[cfg_attr(any(target_os = "macos", windows), allow(dead_code))]
pub(crate) fn from_variables(variable: impl Fn(&str) -> Option<String>) -> crate::locale::Formats {
    let tag = ["LC_ALL", "LC_TIME", "LANG"]
        .into_iter()
        .find_map(|name| variable(name).filter(|v| !v.is_empty()))
        .unwrap_or_default();
    let name = tag.split(['.', '@']).next().unwrap_or_default();
    let formats = crate::locale::Formats::for_tag(&tag);
    if matches!(name, "C" | "POSIX") {
        formats.with_hour12(false)
    } else {
        formats
    }
}
