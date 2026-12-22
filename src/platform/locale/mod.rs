//! Reads the date and time settings of the system for [`crate::locale`].
//!
//! | Platform | Source |
//! |---|---|
//! | macOS | `CFLocaleCopyCurrent` and `CFCalendarCopyCurrent`, with a CoreFoundation notice of changes |
//! | Windows | `GetLocaleInfoEx` for the user, read again on `WM_SETTINGCHANGE` |
//! | Linux | The region of `LC_ALL`, `LC_TIME` or `LANG` |

#[cfg(target_os = "macos")]
mod macos;
#[cfg(all(test, target_os = "macos"))]
pub(crate) use macos::read_named;
#[cfg(target_os = "macos")]
pub(crate) use macos::{observe, read};

#[cfg(windows)]
mod windows;
#[cfg(windows)]
pub(crate) use windows::{observe, read};

#[cfg(not(any(target_os = "macos", windows)))]
pub(crate) fn observe() {}

#[cfg(not(any(target_os = "macos", windows)))]
pub(crate) fn read() -> Option<crate::locale::Formats> {
    Some(from_variables(|name| std::env::var(name).ok()))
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
