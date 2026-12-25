//! Tools of the system that may wait for a person.
//!
//! `/usr/bin/security` asks for the login Keychain when it is locked or missing, and then waits
//! for an answer without end. Nobody may be there to give one, and the application may end
//! meanwhile. [`run`] ends such a tool after a time, and with the application.

use std::io::{self, Write};
use std::process::{Command, Output, Stdio};
use std::time::Duration;

/// Runs `command` with `input` and waits for its end, `limit` at the longest.
///
/// The tool carries its limit itself, so it ends in time even when the application was killed.
/// When the application exits in the usual way, the tool ends at once. On Windows neither
/// happens: there the call only waits.
///
/// Set where its output goes before; what is piped comes back.
///
/// # Errors
/// [`io::ErrorKind::TimedOut`] after `limit`, or why the tool did not start.
pub fn run(command: &mut Command, input: &[u8], limit: Duration) -> io::Result<Output> {
    limited(command, limit);
    command.stdin(if input.is_empty() {
        Stdio::null()
    } else {
        Stdio::piped()
    });
    let mut child = command.spawn()?;
    let _known = running::Known::new(child.id());
    // Such a tool reads all of it before it says much, so the pipes cannot fill up on each other.
    let written = child
        .stdin
        .take()
        .map_or(Ok(()), |mut pipe| pipe.write_all(input));
    let output = child.wait_with_output()?;
    if running::ran_out(output.status) {
        return Err(io::Error::new(
            io::ErrorKind::TimedOut,
            "nobody answered the question of the system",
        ));
    }
    written?;
    Ok(output)
}

/// Makes the process of `command` end by itself after `limit`, whatever becomes of this one. For
/// callers that wait for it in their own way.
pub fn limited(command: &mut Command, limit: Duration) -> &mut Command {
    running::limited(command, limit);
    command
}

#[cfg(unix)]
mod running {
    use std::ffi::{c_int, c_long};
    use std::os::unix::process::{CommandExt, ExitStatusExt};
    use std::process::{Command, ExitStatus};
    use std::sync::{Mutex, Once, PoisonError};
    use std::time::Duration;

    const SIGKILL: c_int = 9;
    const SIGALRM: c_int = 14;
    const ITIMER_REAL: c_int = 0;

    /// `struct itimerval`. On macOS the microseconds have four bytes and four of padding, which
    /// one little-endian number of eight fills alike.
    #[repr(C)]
    struct Timer {
        again: [c_long; 2],
        first: [c_long; 2],
    }

    unsafe extern "C" {
        fn setitimer(which: c_int, new: *const Timer, old: *mut Timer) -> c_int;
        fn signal(number: c_int, handler: usize) -> usize;
        fn kill(pid: c_int, signal: c_int) -> c_int;
        fn atexit(run: extern "C" fn()) -> c_int;
        #[cfg(target_os = "macos")]
        fn notify_is_valid_token(token: c_int) -> bool;
    }

    static RUNNING: Mutex<Vec<u32>> = Mutex::new(Vec::new());

    extern "C" fn end_all() {
        // Whoever holds the lock now is not going to wait for its tool any more.
        let running = RUNNING.try_lock().map(|r| r.clone()).unwrap_or_default();
        for pid in running {
            if let Ok(pid) = c_int::try_from(pid) {
                // SAFETY: a plain system call. The process is a child nobody has collected.
                unsafe {
                    kill(pid, SIGKILL);
                }
            }
        }
    }

    /// A tool that has to end with this process.
    pub(super) struct Known(u32);

    impl Known {
        pub(super) fn new(pid: u32) -> Self {
            static ONCE: Once = Once::new();
            // SAFETY: the handler only reads the list and sends signals.
            ONCE.call_once(|| unsafe {
                atexit(end_all);
            });
            RUNNING
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .push(pid);
            Self(pid)
        }
    }

    impl Drop for Known {
        fn drop(&mut self) {
            RUNNING
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .retain(|pid| *pid != self.0);
        }
    }

    pub(super) fn limited(command: &mut Command, limit: Duration) {
        let seconds = c_long::try_from(limit.as_secs()).unwrap_or(c_long::MAX);
        // Nothing at all would mean no limit.
        let micros = c_long::from(limit.subsec_micros().max(u32::from(seconds == 0)) as i32);
        // A child of a fork aborts on macOS while another thread initializes libnotify; see the
        // terminal's start.
        // SAFETY: the lookup accepts any number and changes nothing.
        #[cfg(target_os = "macos")]
        unsafe {
            notify_is_valid_token(0);
        }
        // SAFETY: only system calls that are allowed between fork and exec. A timer and the
        // default action of its signal survive exec.
        unsafe {
            command.pre_exec(move || {
                let timer = Timer {
                    again: [0; 2],
                    first: [seconds, micros],
                };
                signal(SIGALRM, 0);
                if setitimer(ITIMER_REAL, &raw const timer, std::ptr::null_mut()) == 0 {
                    Ok(())
                } else {
                    Err(std::io::Error::last_os_error())
                }
            });
        }
    }

    pub(super) fn ran_out(status: ExitStatus) -> bool {
        status.signal() == Some(SIGALRM)
    }
}

#[cfg(not(unix))]
mod running {
    use std::process::{Command, ExitStatus};
    use std::time::Duration;

    pub(super) struct Known;

    impl Known {
        pub(super) fn new(_: u32) -> Self {
            Self
        }
    }

    pub(super) fn limited(_: &mut Command, _: Duration) {}

    pub(super) fn ran_out(_: ExitStatus) -> bool {
        false
    }
}
