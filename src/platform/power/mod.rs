//! Keep-awake: stop the computer idle-sleeping while work is running, such as long agent
//! turns or a pending automatic continue. Hold a [`KeepAwake`] for as long as the machine
//! must stay up; dropping it releases the hold.
//!
//! | Platform | Mechanism |
//! |---|---|
//! | macOS | `IOPMAssertionCreateWithName` with `PreventUserIdleSystemSleep`, plus `PreventSystemSleep` (honoured on mains power) |
//! | Linux | A `systemd-inhibit --mode=block` child (logind's inhibitor lock; the lock lives as long as the child), `idle:sleep` first and `idle` alone where polkit refuses the sleep lock (remote logins). The child also ends when this process does, so a crash never leaves the machine awake |
//! | Windows | `SetThreadExecutionState(ES_CONTINUOUS \| ES_SYSTEM_REQUIRED)` held by a dedicated thread (the state is per thread), cleared on drop |
//!
//! [`KeepAwake::acquire_lid`] is a hold of its own for a closed lid. Only logind offers one.
//!
//! [`supply`] tells what the computer runs on: mains or its battery, and how much is left.
//! [`saving`] tells whether it is asked to save energy. [`wait_through_sleep`] waits by the time
//! that passes for the person, so a program can act as soon as the computer wakes.
//!
//! The display may still dim and lock: only idle sleep of the system is prevented.
//! Acquiring and releasing block briefly (a process start on Linux): keep them off the UI
//! thread.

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

#[cfg(windows)]
mod windows;
#[cfg(windows)]
use windows as imp;

#[cfg(not(any(unix, windows)))]
mod unsupported;
#[cfg(not(any(unix, windows)))]
use unsupported as imp;

/// How the hold is implemented on this machine.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mechanism {
    /// macOS power assertions.
    IoPmAssertion,
    /// A logind inhibitor lock held through `systemd-inhibit`.
    SystemdInhibit,
    /// `SetThreadExecutionState` on a dedicated thread.
    ExecutionState,
}

/// Why a hold could not be taken.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PowerError {
    /// This machine has no way to inhibit sleep (for example no systemd-logind).
    Unavailable(String),
    /// The mechanism exists but refused.
    Failed(String),
}

impl fmt::Display for PowerError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unavailable(m) => write!(f, "keep-awake unavailable: {m}"),
            Self::Failed(m) => write!(f, "keep-awake failed: {m}"),
        }
    }
}

impl std::error::Error for PowerError {}

/// A hold that keeps the machine from idle-sleeping. Released on drop.
pub struct KeepAwake {
    _hold: imp::Hold,
}

impl fmt::Debug for KeepAwake {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("KeepAwake")
            .field("mechanism", &imp::MECHANISM)
            .finish()
    }
}

impl KeepAwake {
    /// Takes the hold. `reason` is shown by the OS in its power diagnostics
    /// (`pmset -g assertions`, `systemd-inhibit --list`).
    ///
    /// # Errors
    /// [`PowerError::Unavailable`] when the OS cannot inhibit sleep, [`PowerError::Failed`]
    /// when it refused.
    pub fn acquire(reason: &str) -> Result<Self, PowerError> {
        Ok(Self {
            _hold: imp::Hold::acquire(reason)?,
        })
    }

    /// Takes a hold that keeps a laptop running when its lid closes, where the system lets a
    /// program ask for that: Linux with logind, for a person at the computer. It says nothing
    /// about idle sleep, so take it together with [`KeepAwake::acquire`]. A closed laptop in a
    /// bag gets hot and empties its battery, so take it only when the person chose it.
    ///
    /// # Errors
    /// [`PowerError::Unavailable`] on macOS, which sleeps with a closed lid unless a display
    /// and power are connected, on Windows, where the power plan decides, and where logind
    /// refuses.
    pub fn acquire_lid(reason: &str) -> Result<Self, PowerError> {
        Ok(Self {
            _hold: imp::Hold::acquire_lid(reason)?,
        })
    }

    /// The mechanism holding the machine awake.
    pub fn mechanism(&self) -> Mechanism {
        imp::MECHANISM
    }
}

/// What the computer runs on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Supply {
    /// Whether it runs on its battery (or a UPS) now.
    pub on_battery: bool,
    /// What its own battery holds, 0 to 100. `None` without a battery, as on a desktop, or when
    /// the system does not tell.
    pub percent: Option<u8>,
    /// Whether it has a battery of its own, so it is a laptop.
    pub battery: bool,
}

/// Reads what the computer runs on. `None` where the system does not say, as in a container. The
/// reading takes well under a millisecond, so once a minute costs nothing.
#[must_use]
pub fn supply() -> Option<Supply> {
    imp::supply()
}

/// Whether the person or the system asked the computer to save energy now: Low Power Mode of macOS,
/// the battery saver of Windows, the `low-power` platform profile of Linux (what the power saver of
/// GNOME and KDE sets where the firmware has one). Decoration that moves by itself should rest
/// then. Takes microseconds. False where the system does not say.
#[must_use]
pub fn saving() -> bool {
    imp::saving()
}

/// Waits for `time`, and counts the time the computer sleeps. [`std::thread::sleep`], a `Condvar`
/// and the timeout of a socket all stand still meanwhile: a wait of an hour that began before a
/// night is not over in the morning. This one is over as soon as the computer wakes, when its time
/// has passed. A thread that compares the wall clock before and after so learns of a sleep at once,
/// for a few wakes a minute. It does not wake the computer.
///
/// Uses `CLOCK_BOOTTIME` on Linux and Android, a `kqueue` timer of continuous time on macOS and a
/// waitable timer on Windows. Elsewhere, and where the system refuses one, it is an ordinary sleep.
pub fn wait_through_sleep(time: Duration) {
    if !imp::wait_through_sleep(time) {
        std::thread::sleep(time);
    }
}

#[cfg(all(test, any(target_os = "linux", target_os = "macos", windows)))]
mod tests {
    /// Falling back to the ordinary sleep would look the same until a computer sleeps.
    #[test]
    fn the_system_has_the_wait_that_counts_sleep() {
        for ms in [0, 20] {
            assert!(super::imp::wait_through_sleep(
                super::Duration::from_millis(ms)
            ));
        }
    }
}
