//! The spelling checkers of the systems for [`crate::spelling`]. Each is made and used on the
//! thread that checks.

#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "macos")]
use macos as own;

#[cfg(windows)]
mod windows;
#[cfg(windows)]
use windows as own;

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "linux")]
use linux as own;

/// The checker of the system, or `None` when there is none or it has no dictionary.
pub(crate) fn system() -> Option<Box<dyn crate::spelling::Checker>> {
    #[cfg(any(target_os = "macos", target_os = "linux", windows))]
    return own::system();
    #[cfg(not(any(target_os = "macos", target_os = "linux", windows)))]
    None
}
