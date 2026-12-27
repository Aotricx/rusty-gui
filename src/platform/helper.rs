//! Tools of the system that may wait for a person.
//!
//! `/usr/bin/security` asks for the login Keychain when it is locked or missing, and then waits
//! for an answer without end. Nobody may be there to give one, and the application may end
//! meanwhile. [`run`] ends such a tool after a time, and with the application.

use std::io::{self, Read, Write};
use std::process::{Command, Output, Stdio};
use std::sync::mpsc::{Receiver, sync_channel};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

/// How long the output of a tool may take to arrive once the tool has ended.
const LATE: Duration = Duration::from_millis(500);

/// Runs `command` with `input` and waits for its end, `limit` at the longest.
///
/// The tool carries its limit itself, so it ends in time even when the application was killed.
/// When the application exits in the usual way, the tool ends at once. On Windows neither
/// happens: there the call only waits.
///
/// Set where its output goes before; what is piped comes back. It is not waited for any longer once
/// the tool has ended: a process the tool left behind, or one of the application that got hold of
/// the pipe, may keep it open for good.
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
    // Stop tracking the PID as soon as we reap it, before draining either pipe.
    let (status, said, failed, written) = {
        let (mut child, _known) = running::spawn(command)?;
        let said = child.stdout.take().map(Said::listen);
        let failed = child.stderr.take().map(Said::listen);
        let written = child
            .stdin
            .take()
            .map_or(Ok(()), |mut pipe| pipe.write_all(input));
        (child.wait()?, said, failed, written)
    };
    let output = Output {
        status,
        stdout: said.map_or_else(Vec::new, Said::so_far),
        stderr: failed.map_or_else(Vec::new, Said::so_far),
    };
    if running::ran_out(output.status) {
        return Err(io::Error::new(
            io::ErrorKind::TimedOut,
            "nobody answered the question of the system",
        ));
    }
    written?;
    Ok(output)
}

/// What comes out of a pipe, read on a thread of its own, which goes with the end of the pipe.
struct Said(Arc<Mutex<Vec<u8>>>, Receiver<()>);

impl Said {
    fn listen(mut pipe: impl Read + Send + 'static) -> Self {
        let (ended, end) = sync_channel(0);
        let text = Arc::new(Mutex::new(Vec::new()));
        let all = text.clone();
        // Without a thread nothing is heard, as from a tool that says nothing.
        let _ = std::thread::Builder::new()
            .name("rusty-gui-helper".into())
            .spawn(move || {
                let _ended = ended;
                let mut part = [0; 8192];
                loop {
                    match pipe.read(&mut part) {
                        Ok(0) => break,
                        Ok(n) => all
                            .lock()
                            .unwrap_or_else(PoisonError::into_inner)
                            .extend_from_slice(&part[..n]),
                        Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
                        Err(_) => break,
                    }
                }
            });
        Self(text, end)
    }

    /// Everything, or what came until shortly after the tool ended.
    fn so_far(self) -> Vec<u8> {
        let _ = self.1.recv_timeout(LATE);
        std::mem::take(&mut *self.0.lock().unwrap_or_else(PoisonError::into_inner))
    }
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
    use std::process::{Child, Command, ExitStatus};
    use std::sync::{Mutex, OnceLock, PoisonError};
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
    }

    // None once shutdown has taken the list. The lock covers launch and
    // registration together, never the time the tool spends waiting for a person.
    static RUNNING: Mutex<Option<Vec<u32>>> = Mutex::new(Some(Vec::new()));

    extern "C" fn end_all() {
        let mut running = RUNNING.lock().unwrap_or_else(PoisonError::into_inner);
        for pid in running.take().unwrap_or_default() {
            if let Ok(pid) = c_int::try_from(pid) {
                // SAFETY: a plain system call targeting a tool this process started.
                unsafe {
                    kill(pid, SIGKILL);
                }
            }
        }
    }

    /// A tool that has to end with this process.
    pub(super) struct Known(u32);

    pub(super) fn spawn(command: &mut Command) -> std::io::Result<(Child, Known)> {
        static REGISTERED: OnceLock<bool> = OnceLock::new();
        // SAFETY: the callback only needs the static list and sends signals.
        if !REGISTERED.get_or_init(|| unsafe { atexit(end_all) == 0 }) {
            return Err(std::io::Error::other("cannot arrange tool cleanup"));
        }
        let mut running = RUNNING.lock().unwrap_or_else(PoisonError::into_inner);
        let tools = running
            .as_mut()
            .ok_or_else(|| std::io::Error::other("application is exiting"))?;
        // The child can already be running before spawn returns its PID.
        let child = command.spawn()?;
        let known = Known(child.id());
        tools.push(known.0);
        Ok((child, known))
    }

    impl Drop for Known {
        fn drop(&mut self) {
            let mut running = RUNNING.lock().unwrap_or_else(PoisonError::into_inner);
            if let Some(tools) = running.as_mut() {
                tools.retain(|pid| *pid != self.0);
            }
        }
    }

    pub(super) fn limited(command: &mut Command, limit: Duration) {
        let seconds = c_long::try_from(limit.as_secs()).unwrap_or(c_long::MAX);
        // Nothing at all would mean no limit.
        let micros = c_long::from(limit.subsec_micros().max(u32::from(seconds == 0)) as i32);
        super::super::process::inherit_nothing(command);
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
    use std::process::{Child, Command, ExitStatus};
    use std::time::Duration;

    pub(super) fn spawn(command: &mut Command) -> std::io::Result<(Child, ())> {
        Ok((command.spawn()?, ()))
    }

    pub(super) fn limited(_: &mut Command, _: Duration) {}

    pub(super) fn ran_out(_: ExitStatus) -> bool {
        false
    }
}
