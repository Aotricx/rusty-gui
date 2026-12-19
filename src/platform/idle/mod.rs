//! How long the user has been away: seconds since the last keyboard, pointer or touch
//! input, system-wide (not just this app's windows). For auto-away, idle screens and
//! presence.
//!
//! | Platform | Source |
//! |---|---|
//! | macOS | The `HIDIdleTime` property of the `IOHIDSystem` registry entry (nanoseconds) |
//! | Linux | X11 MIT-SCREEN-SAVER (`XScreenSaverQueryInfo` from `libXss`, loaded at run time) when `DISPLAY` is set; otherwise the session's D-Bus idle monitor (`org.gnome.Mutter.IdleMonitor.GetIdletime`, then `org.freedesktop.ScreenSaver.GetSessionIdleTime`) |
//! | Windows | `GetLastInputInfo` against `GetTickCount` |
//!
//! A reading is a point-in-time query and takes microseconds on macOS and Windows and a
//! round trip on Linux: call it from a worker thread, at the cadence the feature needs.

use std::fmt;
use std::time::Duration;

#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "macos")]
use macos as imp;

#[cfg(all(unix, not(target_os = "macos")))]
mod linux;
#[cfg(all(unix, not(target_os = "macos")))]
use linux as imp;
#[cfg(all(unix, not(target_os = "macos")))]
pub use linux::{idle_from_bus, idle_from_x11};

#[cfg(windows)]
mod windows;
#[cfg(windows)]
use windows as imp;

#[cfg(not(any(unix, windows)))]
mod unsupported;
#[cfg(not(any(unix, windows)))]
use unsupported as imp;

/// Why the idle time could not be read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum IdleError {
    /// No source is available here (headless session, no X11 screen-saver extension, no
    /// idle monitor on the bus).
    Unavailable(String),
}

impl fmt::Display for IdleError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unavailable(m) => write!(f, "idle time unavailable: {m}"),
        }
    }
}

impl std::error::Error for IdleError {}

/// Time since the last user input anywhere on the system.
///
/// # Errors
/// [`IdleError::Unavailable`] when the platform offers no reading.
pub fn idle_time() -> Result<Duration, IdleError> {
    imp::idle_time()
}

/// [`idle_time`] in whole seconds.
///
/// # Errors
/// See [`idle_time`].
pub fn idle_seconds() -> Result<u64, IdleError> {
    idle_time().map(|d| d.as_secs())
}
