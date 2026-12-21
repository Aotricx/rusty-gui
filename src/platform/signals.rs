//! Termination requests for command-line programs and daemons: `SIGINT`, `SIGTERM` and
//! `SIGHUP` on Unix, console control events on Windows.
//!
//! [`install`] hooks the signals once per process and returns the process-wide [`Signals`]
//! queue. Delivery is event-driven: the Unix handler writes one byte to a self-pipe and the
//! Windows handler (which the OS runs on its own thread) queues the event and wakes a
//! condition variable, so a blocking loop or a reader thread sleeps in the kernel until a
//! signal arrives. Nothing polls.
//!
//! ```no_run
//! use rusty_gui::platform::signals;
//!
//! let signals = signals::install()?;
//! let signal = signals.recv()?; // sleeps until Ctrl+C, SIGTERM, ...
//! eprintln!("stopping on {signal:?}");
//! # Ok::<(), std::io::Error>(())
//! ```
//!
//! On Windows, `Close`, `Logoff` and `Shutdown` end the process as soon as the handler
//! returns, so the handler stays parked after queueing the event: clean up and exit
//! normally, and the OS ends the process anyway after its own grace period (about five
//! seconds).

use std::io;
use std::time::Duration;

/// A termination request.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Signal {
    /// `SIGINT` (Unix) or `CTRL_C_EVENT` (Windows): the user pressed Ctrl+C.
    Interrupt,
    /// `SIGTERM` (Unix): a polite request to terminate.
    Terminate,
    /// `SIGHUP` (Unix): the controlling terminal went away.
    Hangup,
    /// `CTRL_BREAK_EVENT` (Windows).
    Break,
    /// `CTRL_CLOSE_EVENT` (Windows): the console window is closing.
    Close,
    /// `CTRL_LOGOFF_EVENT` (Windows): the user is logging off.
    Logoff,
    /// `CTRL_SHUTDOWN_EVENT` (Windows): the system is shutting down.
    Shutdown,
}

/// The process-wide queue of signals. Obtain it with [`install`].
///
/// A signal is delivered to exactly one waiting caller, in arrival order; share the
/// reference between threads freely.
pub struct Signals {
    sys: sys::Queue,
}

impl Signals {
    /// Blocks until a signal arrives and returns it.
    ///
    /// # Errors
    /// Only if the OS wakeup channel fails, which does not happen in normal operation.
    pub fn recv(&self) -> io::Result<Signal> {
        loop {
            if let Some(signal) = self.sys.wait(None)? {
                return Ok(signal);
            }
        }
    }

    /// Blocks until a signal arrives or `timeout` elapses; `None` means it elapsed.
    ///
    /// # Errors
    /// As [`recv`](Self::recv).
    pub fn recv_timeout(&self, timeout: Duration) -> io::Result<Option<Signal>> {
        self.sys.wait(Some(timeout))
    }
}

/// Installs the handlers (idempotent) and returns the process-wide queue. Signals that
/// arrive before the first wait are kept. The handlers replace whatever the program or the
/// shell set before, including an ignored `SIGHUP`, and stay for the life of the process.
///
/// # Errors
/// The OS error when a handler cannot be installed; `Unsupported` on other platforms.
pub fn install() -> io::Result<&'static Signals> {
    use std::sync::{Mutex, OnceLock};
    static SIGNALS: OnceLock<Signals> = OnceLock::new();
    static GUARD: Mutex<()> = Mutex::new(());
    if let Some(signals) = SIGNALS.get() {
        return Ok(signals);
    }
    let _held = GUARD.lock().unwrap_or_else(|p| p.into_inner());
    if let Some(signals) = SIGNALS.get() {
        return Ok(signals);
    }
    let signals = Signals {
        sys: sys::Queue::install()?,
    };
    Ok(SIGNALS.get_or_init(|| signals))
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
mod sys {
    use super::Signal;
    use crate::platform::process::{POLLIN, make_pipe, wait_fds};
    use std::ffi::{c_int, c_void};
    use std::io;
    use std::os::fd::{AsRawFd, OwnedFd};
    use std::sync::atomic::{AtomicI32, Ordering};
    use std::time::{Duration, Instant};

    const SIGHUP: c_int = 1;
    const SIGINT: c_int = 2;
    const SIGTERM: c_int = 15;

    #[cfg(target_os = "linux")]
    const SA_RESTART: c_int = 0x1000_0000;
    #[cfg(target_os = "macos")]
    const SA_RESTART: c_int = 0x0002;

    /// `struct sigaction` as glibc and musl lay it out.
    #[cfg(target_os = "linux")]
    #[repr(C)]
    struct SigAction {
        handler: usize,
        mask: [u64; 16],
        flags: c_int,
        restorer: usize,
    }
    /// `struct sigaction` as macOS lays it out.
    #[cfg(target_os = "macos")]
    #[repr(C)]
    struct SigAction {
        handler: usize,
        mask: u32,
        flags: c_int,
    }

    unsafe extern "C" {
        fn sigaction(sig: c_int, act: *const SigAction, old: *mut SigAction) -> c_int;
        fn write(fd: c_int, buf: *const c_void, len: usize) -> isize;
        fn read(fd: c_int, buf: *mut c_void, len: usize) -> isize;
        #[cfg(target_os = "linux")]
        fn __errno_location() -> *mut c_int;
        #[cfg(target_os = "macos")]
        fn __error() -> *mut c_int;
    }

    /// Write end of the self-pipe, read by the handler. `-1` until installed.
    static WRITE_FD: AtomicI32 = AtomicI32::new(-1);

    extern "C" fn on_signal(sig: c_int) {
        let fd = WRITE_FD.load(Ordering::Relaxed);
        let byte = sig as u8;
        // SAFETY: `errno` is thread-local; saving and restoring it keeps the interrupted
        // code unaware of the handler. `write` is async-signal-safe, and a full pipe
        // (EAGAIN) already holds pending wake bytes, so the result is ignored.
        unsafe {
            #[cfg(target_os = "linux")]
            let errno = __errno_location();
            #[cfg(target_os = "macos")]
            let errno = __error();
            let saved = *errno;
            write(fd, (&raw const byte).cast(), 1);
            *errno = saved;
        }
    }

    pub struct Queue {
        read_end: OwnedFd,
        // Kept open for the life of the process: the handler writes to it.
        _write_end: OwnedFd,
    }

    impl Queue {
        pub fn install() -> io::Result<Self> {
            let (read_end, write_end) = make_pipe()?;
            WRITE_FD.store(write_end.as_raw_fd(), Ordering::Relaxed);
            // SAFETY: all-zero is a valid `SigAction` (empty mask, no flags).
            let mut action: SigAction = unsafe { std::mem::zeroed() };
            action.handler = on_signal as extern "C" fn(c_int) as usize;
            action.flags = SA_RESTART;
            for sig in [SIGHUP, SIGINT, SIGTERM] {
                // SAFETY: `action` is a live, correctly laid out `struct sigaction`.
                if unsafe { sigaction(sig, &action, std::ptr::null_mut()) } != 0 {
                    return Err(io::Error::last_os_error());
                }
            }
            Ok(Self {
                read_end,
                _write_end: write_end,
            })
        }

        pub fn wait(&self, timeout: Option<Duration>) -> io::Result<Option<Signal>> {
            // A timeout too long to add to the clock never expires.
            let deadline = timeout.and_then(|t| Instant::now().checked_add(t));
            loop {
                let mut byte = 0u8;
                // SAFETY: one writable byte; the descriptor is non-blocking.
                let n = unsafe { read(self.read_end.as_raw_fd(), (&raw mut byte).cast(), 1) };
                if n == 1 {
                    if let Some(signal) = from_number(byte as c_int) {
                        return Ok(Some(signal));
                    }
                    continue;
                }
                if n < 0 {
                    let err = io::Error::last_os_error();
                    match err.kind() {
                        io::ErrorKind::WouldBlock | io::ErrorKind::Interrupted => {}
                        _ => return Err(err),
                    }
                }
                let left = match deadline {
                    None => None,
                    Some(d) => {
                        let left = d.saturating_duration_since(Instant::now());
                        if left.is_zero() {
                            return Ok(None);
                        }
                        Some(left)
                    }
                };
                wait_fds(&[(self.read_end.as_raw_fd(), POLLIN)], left)?;
            }
        }
    }

    fn from_number(sig: c_int) -> Option<Signal> {
        match sig {
            SIGHUP => Some(Signal::Hangup),
            SIGINT => Some(Signal::Interrupt),
            SIGTERM => Some(Signal::Terminate),
            _ => None,
        }
    }
}

#[cfg(windows)]
mod sys {
    use super::Signal;
    use std::collections::VecDeque;
    use std::io;
    use std::sync::{Condvar, Mutex};
    use std::time::{Duration, Instant};

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn SetConsoleCtrlHandler(handler: Option<extern "system" fn(u32) -> i32>, add: i32) -> i32;
    }

    const CTRL_C_EVENT: u32 = 0;
    const CTRL_BREAK_EVENT: u32 = 1;
    const CTRL_CLOSE_EVENT: u32 = 2;
    const CTRL_LOGOFF_EVENT: u32 = 5;
    const CTRL_SHUTDOWN_EVENT: u32 = 6;

    static PENDING: Mutex<VecDeque<Signal>> = Mutex::new(VecDeque::new());
    static ARRIVED: Condvar = Condvar::new();

    /// Runs on a thread the OS creates for each event.
    extern "system" fn on_event(kind: u32) -> i32 {
        let signal = match kind {
            CTRL_C_EVENT => Signal::Interrupt,
            CTRL_BREAK_EVENT => Signal::Break,
            CTRL_CLOSE_EVENT => Signal::Close,
            CTRL_LOGOFF_EVENT => Signal::Logoff,
            CTRL_SHUTDOWN_EVENT => Signal::Shutdown,
            _ => return 0,
        };
        PENDING
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .push_back(signal);
        ARRIVED.notify_one();
        if matches!(signal, Signal::Close | Signal::Logoff | Signal::Shutdown) {
            // The process ends when this handler returns: stay parked so the program can
            // clean up and exit by itself (the OS ends it after its grace period anyway).
            loop {
                std::thread::park();
            }
        }
        1
    }

    pub struct Queue;

    impl Queue {
        pub fn install() -> io::Result<Self> {
            // SAFETY: registers a handler that only touches process-wide statics.
            if unsafe { SetConsoleCtrlHandler(Some(on_event), 1) } == 0 {
                return Err(io::Error::last_os_error());
            }
            Ok(Self)
        }

        pub fn wait(&self, timeout: Option<Duration>) -> io::Result<Option<Signal>> {
            // A timeout too long to add to the clock never expires.
            let deadline = timeout.and_then(|t| Instant::now().checked_add(t));
            let mut pending = PENDING.lock().unwrap_or_else(|p| p.into_inner());
            loop {
                if let Some(signal) = pending.pop_front() {
                    return Ok(Some(signal));
                }
                pending = match deadline {
                    None => ARRIVED.wait(pending).unwrap_or_else(|p| p.into_inner()),
                    Some(d) => {
                        let left = d.saturating_duration_since(Instant::now());
                        if left.is_zero() {
                            return Ok(None);
                        }
                        ARRIVED
                            .wait_timeout(pending, left)
                            .unwrap_or_else(|p| p.into_inner())
                            .0
                    }
                };
            }
        }
    }
}

#[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
mod sys {
    use super::Signal;
    use std::io;
    use std::time::Duration;

    pub struct Queue;
    impl Queue {
        pub fn install() -> io::Result<Self> {
            Err(io::ErrorKind::Unsupported.into())
        }
        pub fn wait(&self, _: Option<Duration>) -> io::Result<Option<Signal>> {
            Err(io::ErrorKind::Unsupported.into())
        }
    }
}
