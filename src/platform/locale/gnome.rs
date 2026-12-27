//! The clock that somebody chose in the settings of GNOME, which the region does not tell.
use super::super::{
    appearance::{setting, watch_settings},
    dbus::Value,
};
use crate::locale::Formats;
use std::sync::atomic::{AtomicU8, Ordering};

const SPACE: &str = "org.gnome.desktop.interface";
const KEY: &str = "clock-format";

/// 12 or 24, and 0 while the desktop has not said.
static HOURS: AtomicU8 = AtomicU8::new(0);

/// Asks for the clock and hears it change, beside the start: the answer comes from another program.
pub(crate) fn observe() {
    if !of(&std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_default()) {
        return;
    }
    // Without the thread the clock is the one of the region.
    let _ = std::thread::Builder::new()
        .name("system-clock".into())
        .spawn(|| {
            let watch = watch_settings(|space, key, value| {
                if (space, key) == (SPACE, KEY) {
                    heard(value);
                }
            });
            // It is heard for as long as the program runs.
            std::mem::forget(watch);
            if let Some(value) = setting(SPACE, KEY) {
                heard(&value);
            }
        });
}

/// Whether the desktops that `XDG_CURRENT_DESKTOP` lists keep their clock where GNOME does. Others
/// can have the same setting lying about, unused and with a value that nobody chose.
fn of(desktops: &str) -> bool {
    desktops
        .split(':')
        .any(|name| matches!(name, "GNOME" | "Unity"))
}

fn heard(value: &Value) {
    if let Some(hours) = hours(value) {
        HOURS.store(hours, Ordering::Release);
        crate::locale::refresh();
    }
}

fn hours(value: &Value) -> Option<u8> {
    match value.as_str()? {
        "12h" => Some(12),
        "24h" => Some(24),
        _ => None,
    }
}

pub(crate) fn read() -> Option<Formats> {
    let formats = super::from_variables(|name| std::env::var(name).ok());
    Some(with_clock(formats, HOURS.load(Ordering::Acquire)))
}

fn with_clock(formats: Formats, hours: u8) -> Formats {
    match hours {
        0 => formats,
        // A region with this clock keeps its own way to write it.
        hours if formats.hour12() == (hours == 12) => formats,
        hours => formats.with_hour12(hours == 12),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_clock_chosen_in_gnome_wins_over_the_one_of_the_region() {
        let shown = |tag: &str, said: &str| {
            let hours = hours(&Value::str(said)).unwrap_or(0);
            with_clock(Formats::for_tag(tag), hours).time(14, 5)
        };
        assert_eq!(shown("en_US.UTF-8", "24h"), "14:05");
        assert_eq!(shown("en_US.UTF-8", "12h"), "2:05 PM");
        assert_eq!(shown("de_DE.UTF-8", "12h"), "2:05 PM");
        assert_eq!(shown("de_DE.UTF-8", "24h"), "14:05");
        assert_eq!(shown("en_US.UTF-8", "something new"), "2:05 PM");
        assert!(of("ubuntu:GNOME") && of("GNOME") && of("Unity"));
        assert!(!of("KDE") && !of("X-Cinnamon") && !of(""));
    }
}
