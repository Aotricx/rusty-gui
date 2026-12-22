//! Operating-system privacy permissions: probe, request, and open the matching settings
//! page. For the sign-in gate (which lists what the app still needs) and desktop control
//! (screenshots, synthetic input, other apps).
//!
//! | Permission | macOS | Windows | Linux |
//! |---|---|---|---|
//! | [`Permission::ScreenRecording`] | `CGPreflightScreenCaptureAccess` / `CGRequestScreenCaptureAccess` | not applicable | not applicable |
//! | [`Permission::Accessibility`] | `AXIsProcessTrustedWithOptions` (prompt on request) | not applicable | not applicable |
//! | [`Permission::Microphone`] | `AVCaptureDevice` authorization status / `requestAccess` | the `CapabilityAccessManager` consent value (HKCU, then HKLM) | not applicable |
//! | [`Permission::Automation`] | `AEDeterminePermissionToAutomateTarget` for a bundle id | not applicable | not applicable |
//! | [`Permission::FullDiskAccess`] | reads the protected TCC database (the system has no prompt) | not applicable | not applicable |
//! | [`Permission::Notifications`] | `UNUserNotificationCenter`, for an app bundle | not applicable | not applicable |
//!
//! "Not applicable" is reported as [`Status::NotApplicable`] so a caller can hide the row:
//! those systems gate the capability differently (a Wayland portal dialog per capture, no
//! gate on X11 or Win32 input), not through a status the process can read ahead of time.
//!
//! macOS judges the *responsible process*: the app bundle when launched as one, otherwise
//! the terminal or parent that started it. Screen Recording also only takes effect for a
//! process that started after it was granted ([`Status::Granted`] from a preflight made
//! earlier can still capture blank frames until relaunch).

use std::fmt;
use std::io;

#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "macos")]
use macos as imp;

#[cfg(windows)]
mod windows;
#[cfg(windows)]
use windows as imp;

#[cfg(not(any(target_os = "macos", windows)))]
mod other;
#[cfg(not(any(target_os = "macos", windows)))]
use other as imp;

/// A privacy permission the app can need.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Permission {
    /// Capturing other apps' windows and the screen.
    ScreenRecording,
    /// Controlling the computer with synthetic input and reading other apps' UI.
    Accessibility,
    /// Recording from the microphone.
    Microphone,
    /// Sending Apple events to the app with this bundle identifier (for example
    /// `com.apple.finder`).
    Automation(String),
    /// Reading protected folders such as other apps' data.
    FullDiskAccess,
    /// Showing notifications ([`notify`](super::notify)). A bare macOS binary has none to give and
    /// reports [`Status::NotApplicable`]. Every process of an app bundle can read the status; only
    /// the running application can ask.
    Notifications,
}

/// What the system says about a permission.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    /// Allowed.
    Granted,
    /// The user refused; only System Settings can change it.
    Denied,
    /// Never asked; [`request`] will show the system prompt (or, where the system has no
    /// prompt, the settings page is the only route).
    NotDetermined,
    /// Blocked by policy (parental controls, MDM); the user cannot change it.
    Restricted,
    /// This system has no such gate, or the target of an automation request is not running.
    NotApplicable,
}

/// Reads a permission without prompting.
pub fn status(permission: &Permission) -> Status {
    imp::status(permission)
}

/// Asks the system to grant a permission and returns the resulting status.
///
/// Where the system has a prompt (Accessibility, Microphone, Automation, Screen
/// Recording) it is shown once; later calls on a denied permission return
/// [`Status::Denied`] without prompting, and the caller should [`open_settings`]. Where it
/// has none (Full Disk Access) this only reports the status. The call **blocks until the
/// user answers** a Microphone, Automation or Notifications prompt: run it on a worker thread.
/// On the main thread the Notifications prompt is not shown and only the status returns.
pub fn request(permission: &Permission) -> Status {
    imp::request(permission)
}

/// The deep link to the settings page for a permission, `None` where there is no page.
pub fn settings_url(permission: &Permission) -> Option<&'static str> {
    imp::settings_url(permission)
}

/// Opens the settings page for a permission in the system settings app.
///
/// # Errors
/// `Unsupported` when the platform has no page for it, otherwise the launcher's error.
pub fn open_settings(permission: &Permission) -> io::Result<()> {
    let url = settings_url(permission).ok_or_else(|| {
        io::Error::new(
            io::ErrorKind::Unsupported,
            "no settings page for this permission",
        )
    })?;
    imp::open_url(url)
}

impl fmt::Display for Permission {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::ScreenRecording => f.write_str("Screen Recording"),
            Self::Accessibility => f.write_str("Accessibility"),
            Self::Microphone => f.write_str("Microphone"),
            Self::Automation(target) => write!(f, "Automation ({target})"),
            Self::FullDiskAccess => f.write_str("Full Disk Access"),
            Self::Notifications => f.write_str("Notifications"),
        }
    }
}
