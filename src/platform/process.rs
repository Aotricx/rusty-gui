//! Child-process helpers: killing a whole process group and waiting for a child to exit in
//! a way another thread can interrupt.
//!
//! * [`spawn_group_leader`] starts a command as the leader of a new process group (Unix) or
//!   inside a fresh job object (Windows); [`kill_process_group`] then ends the leader *and*
//!   everything it started.
//! * [`ExitWatch`] waits for a process to exit without reaping it, using `pidfd` (Linux),
//!   `kqueue` (macOS) or `WaitForMultipleObjects` (Windows), with a portable polling
//!   fallback ([`WatchStrategy::Polling`]). The paired [`ExitInterrupt`] can be cloned to
//!   other threads and wakes the waiter immediately.
//!
//! * `signal_process` / [`terminate_process`] reach a single process, [`group_alive`] asks
//!   whether anything of a group is still running, and [`assign_to_kill_on_close_job`] ties a
//!   process the host did not spawn itself to the host's lifetime (Windows).
//!
//! Waits are blocking: run them on a worker thread, never the UI thread.

use std::io;
use std::process::{Child, Command};

/// How a wait ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WaitOutcome {
    /// The process exited. It has *not* been reaped: call `Child::wait` for its status.
    Exited,
    /// [`ExitInterrupt::interrupt`] was called (interruption is sticky).
    Interrupted,
    /// The timeout of [`ExitWatch::wait_timeout`] elapsed first.
    TimedOut,
}

/// Which mechanism an [`ExitWatch`] uses.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WatchStrategy {
    /// The best the OS offers (`pidfd`, `kqueue`, `WaitForMultipleObjects`), falling back
    /// to polling when it is unavailable.
    Native,
    /// Poll every 25 ms. Works everywhere; used for tests and as the fallback.
    Polling,
}

#[cfg(unix)]
pub(crate) use unix::process_exists;
#[cfg(unix)]
pub use unix::{
    ExitInterrupt, ExitWatch, group_alive, kill_process_group, release_process_group,
    signal_process, signal_process_group,
};
#[cfg(any(target_os = "linux", target_os = "macos"))]
pub(crate) use unix::{POLLIN, make_pipe, wait_fds};
#[cfg(windows)]
pub(crate) use windows_impl::Job;
#[cfg(windows)]
pub use windows_impl::{
    ExitInterrupt, ExitWatch, group_alive, kill_process_group, release_process_group,
};

/// Asks every process in group `pgid` to terminate: `SIGTERM` on Unix; on Windows, which has
/// no polite group request, the job is terminated like [`kill_process_group`].
///
/// # Errors
/// As [`kill_process_group`].
pub fn terminate_process_group(pgid: u32) -> io::Result<()> {
    #[cfg(unix)]
    {
        signal_process_group(pgid, GroupSignal::Term)
    }
    #[cfg(windows)]
    {
        kill_process_group(pgid)
    }
    #[cfg(not(any(unix, windows)))]
    {
        let _ = pgid;
        Err(io::ErrorKind::Unsupported.into())
    }
}

/// The processes that run in the group of `pgid`, a process id from [`spawn_group_leader`], the
/// leader included while it runs. On Windows these are the processes of its job: what the leader
/// starts joins it and stays, whatever becomes of the process that started it. On Unix a process
/// that moved to another group or session is not listed; a marker in the environment finds those,
/// see [`proctable`](super::proctable).
///
/// # Errors
/// `NotFound` when no job of this id is registered (Windows), or the OS error.
pub fn process_group_members(pgid: u32) -> io::Result<Vec<u32>> {
    #[cfg(windows)]
    {
        windows_impl::process_group_members(pgid)
    }
    #[cfg(not(windows))]
    {
        let rows = super::proctable::list(None)?;
        let of_group = rows.iter().filter(|row| row.pgid == Some(pgid));
        Ok(of_group.map(|row| row.pid).collect())
    }
}

/// Asks one process (not its group) to terminate: `SIGTERM` on Unix; on Windows, which has
/// no polite request, the process is terminated with `TerminateProcess`. A job registered by
/// [`spawn_group_leader`] is left alone; use [`terminate_process_group`] for the tree.
///
/// # Errors
/// `InvalidInput` for ids 0 and 1 (Unix) or 0 (Windows), `NotFound` when no such process
/// exists, otherwise the OS error.
pub fn terminate_process(pid: u32) -> io::Result<()> {
    #[cfg(unix)]
    {
        signal_process(pid, GroupSignal::Term)
    }
    #[cfg(windows)]
    {
        windows_impl::terminate_process(pid)
    }
    #[cfg(not(any(unix, windows)))]
    {
        let _ = pid;
        Err(io::ErrorKind::Unsupported.into())
    }
}

/// Puts the running process `pid` into a job object that kills everything in it when this
/// process exits, however it exits, so a helper the host did not spawn through
/// [`spawn_group_leader`] cannot outlive the host. The job is created on first use, is shared
/// by every process assigned, and lives as long as this process. Children of the assigned
/// process join the job too.
///
/// On Unix there is no equivalent (a child outlives its parent unless it is signalled), so
/// this does nothing and returns `Ok`.
///
/// # Errors
/// Windows only: `NotFound` when no such process exists, otherwise the OS error (for
/// example access denied, or a process already in a job that forbids nesting).
pub fn assign_to_kill_on_close_job(pid: u32) -> io::Result<()> {
    #[cfg(windows)]
    {
        windows_impl::assign_to_kill_on_close_job(pid)
    }
    #[cfg(not(windows))]
    {
        let _ = pid;
        Ok(())
    }
}

/// A signal that can be sent to a process or a whole process group with
/// `signal_process` and `signal_process_group`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GroupSignal {
    /// Polite termination request (`SIGTERM`).
    Term,
    /// Interrupt, like Ctrl+C (`SIGINT`).
    Int,
    /// Hang-up (`SIGHUP`).
    Hup,
    /// Unconditional kill (`SIGKILL`).
    Kill,
}

/// Lets the process of `cmd` have its three standard streams and nothing else of this one. Call it
/// before every start of a process that lives longer than a moment.
///
/// macOS cannot make a pipe that no child inherits in one step, so the standard library makes it and
/// closes it to children right after. A process that another thread starts in between gets the
/// writing end and keeps it as long as it lives, and `Command::output` on the first thread waits for
/// the end of that pipe: for good, when the other process stays. The windows of programs that ask
/// something of the system while they open never came. Here the new process closes what it was not
/// meant to have. Other systems have no such gap, and nothing happens there.
///
/// [`spawn_group_leader`], the terminals, the daemons and `helper` do this themselves.
pub fn inherit_nothing(cmd: &mut Command) -> &mut Command {
    #[cfg(target_os = "macos")]
    unix::inherit_nothing(cmd);
    cmd
}

/// Starts `cmd` as the leader of a new process group, so that [`kill_process_group`] with
/// the returned child's id ends it and all of its descendants. On Windows the child is
/// placed in a new job object that is registered under its process id (descendants
/// started before the assignment completes can escape; this window is a few microseconds).
///
/// When this program was started from a terminal, the child gets a session of its own on Unix, as
/// if the program had been started from a menu. Otherwise the system stops the child as soon as
/// it reaches for the terminal, which every interactive shell does, and it never ends.
///
/// An executable that was just written (by an installer, an updater or another thread) can still
/// be open for writing in a child forked elsewhere in the process until that child execs, and
/// `exec` then fails with `ETXTBSY`. The window is short, so the start is retried briefly
/// (up to half a second) on that error alone; any other failure returns at once.
///
/// # Errors
/// Whatever spawning (or job creation on Windows) reports.
pub fn spawn_group_leader(cmd: &mut Command) -> io::Result<Child> {
    #[cfg(unix)]
    {
        unix::lead(cmd);
        let mut attempt = 0u32;
        loop {
            match cmd.spawn() {
                Err(e) if e.kind() == io::ErrorKind::ExecutableFileBusy && attempt < 50 => {
                    attempt += 1;
                    std::thread::sleep(std::time::Duration::from_millis(10));
                }
                other => return other,
            }
        }
    }
    #[cfg(windows)]
    {
        let child = cmd.spawn()?;
        if let Err(err) = windows_impl::adopt(&child) {
            let mut child = child;
            let _ = child.kill();
            let _ = child.wait();
            return Err(err);
        }
        Ok(child)
    }
    #[cfg(not(any(unix, windows)))]
    {
        cmd.spawn()
    }
}

#[cfg(unix)]
mod unix {
    use super::{GroupSignal, WaitOutcome, WatchStrategy};
    use std::ffi::c_int;
    use std::io;
    use std::os::fd::{AsRawFd, FromRawFd, OwnedFd, RawFd};
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::time::{Duration, Instant};

    unsafe extern "C" {
        fn kill(pid: i32, sig: c_int) -> c_int;
        #[cfg(not(any(target_os = "linux", target_os = "android")))]
        fn pipe(fds: *mut c_int) -> c_int;
        #[cfg(any(target_os = "linux", target_os = "android"))]
        fn pipe2(fds: *mut c_int, flags: c_int) -> c_int;
        #[cfg(not(any(target_os = "linux", target_os = "android")))]
        fn fcntl(fd: c_int, cmd: c_int, ...) -> c_int;
        fn poll(fds: *mut std::ffi::c_void, n: NfdsT, timeout: c_int) -> c_int;
        fn waitid(idtype: c_int, id: u32, info: *mut u8, options: c_int) -> c_int;
        fn setsid() -> c_int;
    }

    /// See [`super::spawn_group_leader`].
    pub(super) fn lead(cmd: &mut std::process::Command) {
        use std::os::unix::process::CommandExt;
        super::inherit_nothing(cmd);
        if std::fs::File::open("/dev/tty").is_err() {
            cmd.process_group(0);
            return;
        }
        #[cfg(target_os = "macos")]
        crate::terminal::pty::ready_to_fork();
        // SAFETY: setsid may be called between fork and exec. It fails only for a child that has
        // its session already, when the same command starts twice.
        unsafe {
            cmd.pre_exec(|| {
                setsid();
                Ok(())
            });
        }
    }

    /// See [`super::inherit_nothing`].
    #[cfg(target_os = "macos")]
    pub(super) fn inherit_nothing(cmd: &mut std::process::Command) {
        use std::os::unix::process::CommandExt;
        // The lowest free number is taken first, so what other threads open until the fork is not
        // far above what is open now.
        const MORE: c_int = 512;
        let open = std::fs::read_dir("/dev/fd").map(|all| {
            let names = all.flatten().map(|entry| entry.file_name());
            names
                .filter_map(|n| n.to_str()?.parse::<c_int>().ok())
                .max()
        });
        let end = open.ok().flatten().unwrap_or(4096).saturating_add(MORE);
        crate::terminal::pty::ready_to_fork();
        // SAFETY: fcntl may be called between fork and exec. It changes only numbers of the child,
        // which exec then closes, and fails without harm for one that is not open.
        unsafe {
            cmd.pre_exec(move || {
                for fd in 3..end {
                    fcntl(fd, F_SETFD, FD_CLOEXEC);
                }
                Ok(())
            });
        }
    }

    #[cfg(any(target_os = "linux", target_os = "android"))]
    type NfdsT = std::ffi::c_ulong;
    #[cfg(not(any(target_os = "linux", target_os = "android")))]
    type NfdsT = std::ffi::c_uint;

    #[repr(C)]
    struct PollFd {
        fd: c_int,
        events: i16,
        revents: i16,
    }

    const SIGKILL: c_int = 9;
    pub(crate) const POLLIN: i16 = 1;
    #[cfg(not(any(target_os = "linux", target_os = "android")))]
    const F_SETFD: c_int = 2;
    #[cfg(not(any(target_os = "linux", target_os = "android")))]
    const F_SETFL: c_int = 4;
    #[cfg(not(any(target_os = "linux", target_os = "android")))]
    const FD_CLOEXEC: c_int = 1;
    #[cfg(any(target_os = "linux", target_os = "android"))]
    const O_NONBLOCK: c_int = 0o4000;
    #[cfg(not(any(target_os = "linux", target_os = "android")))]
    const O_NONBLOCK: c_int = 4;
    #[cfg(any(target_os = "linux", target_os = "android"))]
    const O_CLOEXEC: c_int = 0o2_000_000;
    const P_PID: c_int = 1;
    const WEXITED: c_int = 4;
    const WNOHANG: c_int = 1;
    #[cfg(target_os = "linux")]
    const WNOWAIT: c_int = 0x0100_0000;
    #[cfg(not(target_os = "linux"))]
    const WNOWAIT: c_int = 0x20;
    const ESRCH: i32 = 3;
    const EPERM: i32 = 1;
    const ECHILD: i32 = 10;

    fn check_pid(pid: u32) -> io::Result<i32> {
        match i32::try_from(pid) {
            // 0 and 1 would signal our own group or init; `-1` would signal everything.
            Ok(p) if p > 1 => Ok(p),
            _ => Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "refusing to signal process id 0, 1 or out of range",
            )),
        }
    }

    /// Sends SIGKILL to every process in group `pgid` (`kill(-pgid, SIGKILL)`).
    ///
    /// The ids 0 and 1 and anything above `i32::MAX` are refused with `InvalidInput`,
    /// because `kill` would otherwise signal the caller's own group or every process.
    ///
    /// # Errors
    /// `InvalidInput` as above, `NotFound` when no such group exists, otherwise the OS error.
    pub fn kill_process_group(pgid: u32) -> io::Result<()> {
        signal_process_group(pgid, GroupSignal::Kill)
    }

    /// Sends `signal` to every process in group `pgid` (`kill(-pgid, signal)`), with the
    /// same validation and errors as [`kill_process_group`].
    ///
    /// # Errors
    /// `InvalidInput`, `NotFound` when no such group exists, otherwise the OS error.
    pub fn signal_process_group(pgid: u32, signal: GroupSignal) -> io::Result<()> {
        send(-check_pid(pgid)?, signal, "no such process group")
    }

    /// Sends `signal` to the single process `pid` (`kill(pid, signal)`), with the same
    /// validation as `signal_process_group`. Its children are not signalled.
    ///
    /// # Errors
    /// `InvalidInput` for the ids 0 and 1 and anything above `i32::MAX`, `NotFound` when no
    /// such process exists, otherwise the OS error.
    pub fn signal_process(pid: u32, signal: GroupSignal) -> io::Result<()> {
        send(check_pid(pid)?, signal, "no such process")
    }

    /// Whether any process of group `pgid` still exists (`kill(-pgid, 0)`). A group that
    /// exists but belongs to another user counts as alive. Zombies not yet reaped count too.
    /// The ids 0 and 1 and anything above `i32::MAX` are never a group of ours: `false`.
    pub fn group_alive(pgid: u32) -> bool {
        let Ok(pgid) = check_pid(pgid) else {
            return false;
        };
        // SAFETY: signal 0 only probes for existence; the negated id is a validated group.
        unsafe { kill(-pgid, 0) == 0 || io::Error::last_os_error().raw_os_error() == Some(EPERM) }
    }

    /// Whether a process (a zombie included) currently has the id `pid`.
    pub(crate) fn process_exists(pid: u32) -> bool {
        let Ok(pid) = check_pid(pid) else {
            return false;
        };
        // SAFETY: signal 0 only probes for existence of a validated process id.
        unsafe { kill(pid, 0) == 0 || io::Error::last_os_error().raw_os_error() == Some(EPERM) }
    }

    fn send(target: i32, signal: GroupSignal, missing: &'static str) -> io::Result<()> {
        let number = match signal {
            GroupSignal::Hup => 1,
            GroupSignal::Int => 2,
            GroupSignal::Kill => SIGKILL,
            GroupSignal::Term => 15,
        };
        // SAFETY: plain syscall on a validated process or (negated) group id.
        if unsafe { kill(target, number) } == 0 {
            return Ok(());
        }
        let err = io::Error::last_os_error();
        if err.raw_os_error() == Some(ESRCH) {
            Err(io::Error::new(io::ErrorKind::NotFound, missing))
        } else {
            Err(err)
        }
    }

    /// Releases bookkeeping for a group. Nothing to do on Unix; see the Windows build.
    pub fn release_process_group(_pgid: u32) {}

    pub(crate) fn make_pipe() -> io::Result<(OwnedFd, OwnedFd)> {
        let mut fds = [0 as c_int; 2];
        // Atomic, so a spawn on another thread cannot inherit either end.
        #[cfg(any(target_os = "linux", target_os = "android"))]
        // SAFETY: `fds` has room for two descriptors.
        let made = unsafe { pipe2(fds.as_mut_ptr(), O_CLOEXEC | O_NONBLOCK) };
        #[cfg(not(any(target_os = "linux", target_os = "android")))]
        // SAFETY: `fds` has room for two descriptors.
        let made = unsafe { pipe(fds.as_mut_ptr()) };
        if made != 0 {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: the call returned two fresh descriptors that we now own.
        let (r, w) = unsafe { (OwnedFd::from_raw_fd(fds[0]), OwnedFd::from_raw_fd(fds[1])) };
        #[cfg(not(any(target_os = "linux", target_os = "android")))]
        for fd in [&r, &w] {
            // SAFETY: valid descriptors; both flag changes are plain fcntl calls.
            unsafe {
                fcntl(fd.as_raw_fd(), F_SETFD, FD_CLOEXEC);
                fcntl(fd.as_raw_fd(), F_SETFL, O_NONBLOCK);
            }
        }
        Ok((r, w))
    }

    struct Shared {
        interrupted: AtomicBool,
        wake_write: std::fs::File,
    }

    /// Wakes an [`ExitWatch`] from any thread. Cloneable, `Send + Sync`.
    #[derive(Clone)]
    pub struct ExitInterrupt(Arc<Shared>);

    impl ExitInterrupt {
        /// Makes the paired watch's current and future waits return
        /// [`WaitOutcome::Interrupted`]. Never blocks; calling it again is harmless.
        pub fn interrupt(&self) {
            self.0.interrupted.store(true, Ordering::SeqCst);
            use std::io::Write;
            // A full pipe (EAGAIN) already holds a wake byte, so errors are ignorable.
            let _ = (&self.0.wake_write).write(&[1]);
        }
    }

    enum Backend {
        Poll,
        #[cfg(target_os = "linux")]
        Pidfd(OwnedFd),
        #[cfg(target_os = "macos")]
        Kqueue(OwnedFd),
    }

    /// Waits for a process to exit, interruptibly and without reaping it.
    pub struct ExitWatch {
        pid: i32,
        wake_read: OwnedFd,
        shared: Arc<Shared>,
        backend: Backend,
        exited: AtomicBool,
    }

    impl ExitWatch {
        /// Watches `pid` with the best native mechanism. Works for children and for
        /// unrelated processes.
        ///
        /// # Errors
        /// `InvalidInput` for ids 0/1/out of range, or the OS error creating the wake pipe.
        pub fn new(pid: u32) -> io::Result<(Self, ExitInterrupt)> {
            Self::with_strategy(pid, WatchStrategy::Native)
        }

        /// Like [`ExitWatch::new`] with an explicit [`WatchStrategy`].
        ///
        /// # Errors
        /// See [`ExitWatch::new`].
        pub fn with_strategy(
            pid: u32,
            strategy: WatchStrategy,
        ) -> io::Result<(Self, ExitInterrupt)> {
            let pid = check_pid(pid)?;
            let (wake_read, wake_write) = make_pipe()?;
            let shared = Arc::new(Shared {
                interrupted: AtomicBool::new(false),
                wake_write: std::fs::File::from(wake_write),
            });
            let mut watch = ExitWatch {
                pid,
                wake_read,
                shared: shared.clone(),
                backend: Backend::Poll,
                exited: AtomicBool::new(false),
            };
            if strategy == WatchStrategy::Native {
                watch.arm_native();
            }
            Ok((watch, ExitInterrupt(shared)))
        }

        #[cfg(target_os = "linux")]
        fn arm_native(&mut self) {
            unsafe extern "C" {
                fn syscall(num: std::ffi::c_long, ...) -> std::ffi::c_long;
            }
            const SYS_PIDFD_OPEN: std::ffi::c_long = 434;
            // SAFETY: pidfd_open(pid, 0) takes two integers and returns a descriptor or -1.
            let fd = unsafe { syscall(SYS_PIDFD_OPEN, std::ffi::c_long::from(self.pid), 0) };
            if fd >= 0 {
                // SAFETY: a successful pidfd_open returned a fresh descriptor we own.
                let fd = unsafe { OwnedFd::from_raw_fd(fd as c_int) };
                self.backend = Backend::Pidfd(fd);
            } else if io::Error::last_os_error().raw_os_error() == Some(ESRCH) {
                // Gone already (reaped): every later wait is an immediate `Exited`.
                self.exited.store(true, Ordering::SeqCst);
            }
        }

        #[cfg(target_os = "macos")]
        fn arm_native(&mut self) {
            if let Some(kq) = kqueue_sys::register(self.pid, self.wake_read.as_raw_fd()) {
                match kq {
                    Ok(fd) => self.backend = Backend::Kqueue(fd),
                    Err(()) => self.exited.store(true, Ordering::SeqCst),
                }
            }
        }

        #[cfg(not(any(target_os = "linux", target_os = "macos")))]
        fn arm_native(&mut self) {}

        /// Blocks until the process exits or the watch is interrupted.
        ///
        /// # Errors
        /// The OS error from the underlying wait.
        pub fn wait(&self) -> io::Result<WaitOutcome> {
            self.wait_until(None)
        }

        /// Blocks until exit, interruption, or `timeout`.
        ///
        /// # Errors
        /// The OS error from the underlying wait.
        pub fn wait_timeout(&self, timeout: Duration) -> io::Result<WaitOutcome> {
            // A timeout too long to add to the clock never expires.
            self.wait_until(Instant::now().checked_add(timeout))
        }

        fn wait_until(&self, deadline: Option<Instant>) -> io::Result<WaitOutcome> {
            loop {
                if self.shared.interrupted.load(Ordering::SeqCst) {
                    return Ok(WaitOutcome::Interrupted);
                }
                if self.exited.load(Ordering::SeqCst) {
                    return Ok(WaitOutcome::Exited);
                }
                let remaining = match deadline {
                    None => None,
                    Some(d) => {
                        let left = d.saturating_duration_since(Instant::now());
                        if left.is_zero() {
                            return Ok(WaitOutcome::TimedOut);
                        }
                        Some(left)
                    }
                };
                match &self.backend {
                    Backend::Poll => {
                        if process_exited(self.pid) {
                            self.exited.store(true, Ordering::SeqCst);
                            continue;
                        }
                        let slice = remaining
                            .unwrap_or(Duration::from_millis(25))
                            .min(Duration::from_millis(25));
                        wait_fds(&[(self.wake_read.as_raw_fd(), POLLIN)], Some(slice))?;
                    }
                    #[cfg(target_os = "linux")]
                    Backend::Pidfd(fd) => {
                        let ready = wait_fds(
                            &[
                                (fd.as_raw_fd(), POLLIN),
                                (self.wake_read.as_raw_fd(), POLLIN),
                            ],
                            remaining,
                        )?;
                        if ready[0] {
                            self.exited.store(true, Ordering::SeqCst);
                        }
                    }
                    #[cfg(target_os = "macos")]
                    Backend::Kqueue(kq) => {
                        if kqueue_sys::wait(kq.as_raw_fd(), remaining)?.0 {
                            self.exited.store(true, Ordering::SeqCst);
                        }
                    }
                }
            }
        }
    }

    /// Polls descriptors; returns which became readable. `None` waits forever.
    pub(crate) fn wait_fds(
        fds: &[(RawFd, i16)],
        timeout: Option<Duration>,
    ) -> io::Result<Vec<bool>> {
        let mut polls: Vec<PollFd> = fds
            .iter()
            .map(|&(fd, events)| PollFd {
                fd,
                events,
                revents: 0,
            })
            .collect();
        let ms = timeout.map_or(-1, |t| {
            // Round up so a 1 ns remainder does not spin.
            c_int::try_from(t.as_micros().div_ceil(1000)).unwrap_or(c_int::MAX)
        });
        // SAFETY: `polls` is a live array of `polls.len()` pollfd structures.
        let n = unsafe { poll(polls.as_mut_ptr().cast(), polls.len() as NfdsT, ms) };
        if n < 0 {
            let err = io::Error::last_os_error();
            if err.kind() == io::ErrorKind::Interrupted {
                return Ok(vec![false; fds.len()]);
            }
            return Err(err);
        }
        Ok(polls.iter().map(|p| p.revents != 0).collect())
    }

    /// Whether `pid` has exited, without reaping it. Children are probed with
    /// `waitid(WNOWAIT)`; unrelated processes with signal 0.
    fn process_exited(pid: i32) -> bool {
        // `siginfo_t` is 128 bytes on Linux and 104 on macOS; `si_signo` leads both and is
        // zero when nothing changed state.
        #[repr(C, align(8))]
        struct Info([u8; 128]);
        let mut info = Info([0; 128]);
        // SAFETY: the buffer is at least as large as `siginfo_t` on every supported OS.
        let r = unsafe {
            waitid(
                P_PID,
                pid as u32,
                info.0.as_mut_ptr(),
                WEXITED | WNOHANG | WNOWAIT,
            )
        };
        if r == 0 {
            return u32::from_ne_bytes([info.0[0], info.0[1], info.0[2], info.0[3]]) != 0;
        }
        if io::Error::last_os_error().raw_os_error() == Some(ECHILD) {
            // Not our child (or already reaped): the process table is the only witness.
            // SAFETY: signal 0 only tests for existence.
            let gone = unsafe { kill(pid, 0) } != 0
                && io::Error::last_os_error().raw_os_error() == Some(ESRCH);
            return gone;
        }
        false
    }

    #[cfg(target_os = "macos")]
    mod kqueue_sys {
        use std::ffi::{c_int, c_void};
        use std::io;
        use std::os::fd::{FromRawFd, OwnedFd};
        use std::time::Duration;

        #[repr(C)]
        #[derive(Clone, Copy)]
        struct KEvent {
            ident: usize,
            filter: i16,
            flags: u16,
            fflags: u32,
            data: isize,
            udata: *mut c_void,
        }
        #[repr(C)]
        struct Timespec {
            sec: i64,
            nsec: i64,
        }
        unsafe extern "C" {
            fn kqueue() -> c_int;
            fn kevent(
                kq: c_int,
                changes: *const KEvent,
                nchanges: c_int,
                events: *mut KEvent,
                nevents: c_int,
                timeout: *const Timespec,
            ) -> c_int;
        }
        const EVFILT_READ: i16 = -1;
        const EVFILT_PROC: i16 = -5;
        const EV_ADD: u16 = 1;
        const EV_ONESHOT: u16 = 0x10;
        const EV_ERROR: u16 = 0x4000;
        const NOTE_EXIT: u32 = 0x8000_0000;
        const ESRCH: i64 = 3;

        fn event(ident: usize, filter: i16, flags: u16, fflags: u32) -> KEvent {
            KEvent {
                ident,
                filter,
                flags,
                fflags,
                data: 0,
                udata: std::ptr::null_mut(),
            }
        }

        /// `None`: kqueue unavailable (use polling). `Some(Err)`: the process is gone.
        pub fn register(pid: i32, wake_fd: c_int) -> Option<Result<OwnedFd, ()>> {
            // SAFETY: kqueue() takes no arguments and returns a descriptor or -1.
            let kq = unsafe { kqueue() };
            if kq < 0 {
                return None;
            }
            // SAFETY: fresh descriptor we own.
            let kq = unsafe { OwnedFd::from_raw_fd(kq) };
            use std::os::fd::AsRawFd;
            let changes = [
                event(pid as usize, EVFILT_PROC, EV_ADD | EV_ONESHOT, NOTE_EXIT),
                event(wake_fd as usize, EVFILT_READ, EV_ADD, 0),
            ];
            let mut out = [event(0, 0, 0, 0); 2];
            let zero = Timespec { sec: 0, nsec: 0 };
            // SAFETY: arrays are live and sized as declared; the zero timeout never blocks.
            let n = unsafe {
                kevent(
                    kq.as_raw_fd(),
                    changes.as_ptr(),
                    2,
                    out.as_mut_ptr(),
                    2,
                    &zero,
                )
            };
            if n < 0 {
                return None;
            }
            for e in &out[..n as usize] {
                if e.flags & EV_ERROR != 0 && e.data as i64 == ESRCH && e.filter == EVFILT_PROC {
                    return Some(Err(()));
                }
            }
            Some(Ok(kq))
        }

        /// Returns `(process_exited, wake_fired)`.
        pub fn wait(kq: c_int, timeout: Option<Duration>) -> io::Result<(bool, bool)> {
            let ts = timeout.map(|t| Timespec {
                sec: t.as_secs() as i64,
                nsec: i64::from(t.subsec_nanos()),
            });
            let mut out = [event(0, 0, 0, 0); 2];
            // SAFETY: `out` holds two events; `ts` outlives the call.
            let n = unsafe {
                kevent(
                    kq,
                    std::ptr::null(),
                    0,
                    out.as_mut_ptr(),
                    2,
                    ts.as_ref()
                        .map_or(std::ptr::null(), |t| t as *const Timespec),
                )
            };
            if n < 0 {
                let err = io::Error::last_os_error();
                return if err.kind() == io::ErrorKind::Interrupted {
                    Ok((false, false))
                } else {
                    Err(err)
                };
            }
            let mut exited = false;
            let mut woke = false;
            for e in &out[..n as usize] {
                match e.filter {
                    EVFILT_PROC => exited = true,
                    EVFILT_READ => woke = true,
                    _ => {}
                }
            }
            Ok((exited, woke))
        }
    }
}

#[cfg(windows)]
mod windows_impl {
    use super::{WaitOutcome, WatchStrategy};
    use std::collections::HashMap;
    use std::ffi::c_void;
    use std::io;
    use std::os::windows::io::AsRawHandle;
    use std::process::Child;
    use std::sync::{Arc, Mutex, OnceLock};
    use std::time::Duration;

    type Handle = *mut c_void;

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn CreateJobObjectW(attrs: *const c_void, name: *const u16) -> Handle;
        fn SetInformationJobObject(job: Handle, class: i32, info: *const c_void, len: u32) -> i32;
        fn AssignProcessToJobObject(job: Handle, process: Handle) -> i32;
        fn TerminateJobObject(job: Handle, code: u32) -> i32;
        fn OpenProcess(access: u32, inherit: i32, pid: u32) -> Handle;
        fn TerminateProcess(process: Handle, code: u32) -> i32;
        fn GetExitCodeProcess(process: Handle, code: *mut u32) -> i32;
        fn QueryInformationJobObject(
            job: Handle,
            class: i32,
            info: *mut c_void,
            len: u32,
            returned: *mut u32,
        ) -> i32;
        fn CloseHandle(handle: Handle) -> i32;
        fn CreateEventW(
            attrs: *const c_void,
            manual: i32,
            initial: i32,
            name: *const u16,
        ) -> Handle;
        fn SetEvent(event: Handle) -> i32;
        fn WaitForMultipleObjects(n: u32, handles: *const Handle, all: i32, ms: u32) -> u32;
    }

    const JOB_OBJECT_EXTENDED_LIMIT_INFORMATION_CLASS: i32 = 9;
    const JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE: u32 = 0x2000;
    const JOB_OBJECT_BASIC_PROCESS_ID_LIST_CLASS: i32 = 3;
    const PROCESS_TERMINATE: u32 = 0x0001;
    const PROCESS_SET_QUOTA: u32 = 0x0100;
    const PROCESS_QUERY_LIMITED_INFORMATION: u32 = 0x1000;
    const STILL_ACTIVE: u32 = 259;
    const ERROR_ACCESS_DENIED: i32 = 5;
    const ERROR_MORE_DATA: i32 = 234;
    const SYNCHRONIZE: u32 = 0x0010_0000;
    const WAIT_OBJECT_0: u32 = 0;
    const WAIT_TIMEOUT: u32 = 258;
    const INFINITE: u32 = 0xFFFF_FFFF;

    #[repr(C)]
    #[derive(Default)]
    struct BasicLimits {
        per_process_user_time: i64,
        per_job_user_time: i64,
        limit_flags: u32,
        min_working_set: usize,
        max_working_set: usize,
        active_process_limit: u32,
        affinity: usize,
        priority_class: u32,
        scheduling_class: u32,
    }
    #[repr(C)]
    #[derive(Default)]
    struct IoCounters([u64; 6]);
    #[repr(C)]
    #[derive(Default)]
    struct ExtendedLimits {
        basic: BasicLimits,
        io: IoCounters,
        process_memory: usize,
        job_memory: usize,
        peak_process_memory: usize,
        peak_job_memory: usize,
    }

    /// An owned kernel handle.
    struct Owned(Handle);
    // SAFETY: kernel handles may be used and closed from any thread.
    unsafe impl Send for Owned {}
    // SAFETY: see above; all operations on them are thread-safe syscalls.
    unsafe impl Sync for Owned {}
    impl Drop for Owned {
        fn drop(&mut self) {
            // SAFETY: the handle is owned and closed exactly once.
            unsafe { CloseHandle(self.0) };
        }
    }

    fn jobs() -> &'static Mutex<HashMap<u32, Owned>> {
        static JOBS: OnceLock<Mutex<HashMap<u32, Owned>>> = OnceLock::new();
        JOBS.get_or_init(|| Mutex::new(HashMap::new()))
    }

    /// A kill-on-close job object.
    pub(crate) struct Job(Owned);
    impl Job {
        /// Creates an anonymous job whose processes die when it is closed.
        pub(crate) fn new() -> io::Result<Self> {
            // SAFETY: null attributes and name create an anonymous job.
            let job = unsafe { CreateJobObjectW(std::ptr::null(), std::ptr::null()) };
            if job.is_null() {
                return Err(io::Error::last_os_error());
            }
            let job = Owned(job);
            let limits = ExtendedLimits {
                basic: BasicLimits {
                    limit_flags: JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
                    ..BasicLimits::default()
                },
                ..ExtendedLimits::default()
            };
            // SAFETY: `limits` is a live, correctly laid out JOBOBJECT_EXTENDED_LIMIT_INFORMATION.
            let ok = unsafe {
                SetInformationJobObject(
                    job.0,
                    JOB_OBJECT_EXTENDED_LIMIT_INFORMATION_CLASS,
                    (&raw const limits).cast(),
                    std::mem::size_of::<ExtendedLimits>() as u32,
                )
            };
            if ok == 0 {
                return Err(io::Error::last_os_error());
            }
            Ok(Job(job))
        }
        /// Adds the process behind `process` to the job.
        pub(crate) fn assign(&self, process: Handle) -> io::Result<()> {
            // SAFETY: both handles are valid for the call.
            if unsafe { AssignProcessToJobObject((self.0).0, process) } == 0 {
                return Err(io::Error::last_os_error());
            }
            Ok(())
        }
        /// The ids of the processes in the job.
        pub(crate) fn members(&self) -> io::Result<Vec<u32>> {
            job_members((self.0).0)
        }
        /// Terminates every process in the job.
        pub(crate) fn terminate(&self) -> io::Result<()> {
            // SAFETY: valid job handle.
            if unsafe { TerminateJobObject((self.0).0, 1) } != 0 {
                Ok(())
            } else {
                Err(io::Error::last_os_error())
            }
        }
    }

    /// Puts a freshly spawned child into its own kill-on-close job object.
    pub(super) fn adopt(child: &Child) -> io::Result<()> {
        let job = Job::new()?;
        job.assign(child.as_raw_handle())?;
        jobs()
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .insert(child.id(), job.0);
        Ok(())
    }

    /// Terminates the job registered for `pgid` (a process id from
    /// [`spawn_group_leader`](super::spawn_group_leader)); a process that was not started
    /// that way is terminated alone.
    ///
    /// # Errors
    /// `NotFound` when the process does not exist, otherwise the OS error.
    pub fn kill_process_group(pgid: u32) -> io::Result<()> {
        if pgid == 0 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "process id 0 is not a process group",
            ));
        }
        let job = jobs()
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .remove(&pgid);
        if let Some(job) = job {
            // SAFETY: valid job handle; exit code 1 for terminated processes.
            return if unsafe { TerminateJobObject(job.0, 1) } != 0 {
                Ok(())
            } else {
                Err(io::Error::last_os_error())
            };
        }
        terminate_process(pgid)
    }

    /// Terminates the single process `pid` with `TerminateProcess`.
    ///
    /// # Errors
    /// `InvalidInput` for id 0, `NotFound` when the process does not exist, otherwise the
    /// OS error.
    pub fn terminate_process(pid: u32) -> io::Result<()> {
        if pid == 0 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "process id 0 is not a process",
            ));
        }
        // SAFETY: opening by id with terminate access; the handle is owned below.
        let process = unsafe { OpenProcess(PROCESS_TERMINATE, 0, pid) };
        if process.is_null() {
            return Err(io::Error::new(io::ErrorKind::NotFound, "no such process"));
        }
        let process = Owned(process);
        // SAFETY: valid process handle.
        if unsafe { TerminateProcess(process.0, 1) } != 0 {
            Ok(())
        } else {
            Err(io::Error::last_os_error())
        }
    }

    fn shared_job() -> &'static Mutex<Option<Job>> {
        static JOB: OnceLock<Mutex<Option<Job>>> = OnceLock::new();
        JOB.get_or_init(|| Mutex::new(None))
    }

    /// See [`assign_to_kill_on_close_job`](super::assign_to_kill_on_close_job).
    pub fn assign_to_kill_on_close_job(pid: u32) -> io::Result<()> {
        // SAFETY: opening by id with the two rights `AssignProcessToJobObject` needs.
        let process = unsafe { OpenProcess(PROCESS_SET_QUOTA | PROCESS_TERMINATE, 0, pid) };
        if process.is_null() {
            let err = io::Error::last_os_error();
            return Err(if err.raw_os_error() == Some(ERROR_ACCESS_DENIED) {
                err
            } else {
                io::Error::new(io::ErrorKind::NotFound, "no such process")
            });
        }
        let process = Owned(process);
        let mut slot = shared_job().lock().unwrap_or_else(|p| p.into_inner());
        if slot.is_none() {
            *slot = Some(Job::new()?);
        }
        match slot.as_ref() {
            Some(job) => job.assign(process.0),
            None => Err(io::Error::other("job object missing")),
        }
    }

    /// Whether any process of the job registered for `pgid` still runs; for a process that
    /// was not started by [`spawn_group_leader`](super::spawn_group_leader), whether that
    /// process itself runs. A process that exists but cannot be opened counts as alive.
    pub fn group_alive(pgid: u32) -> bool {
        if pgid == 0 {
            return false;
        }
        {
            let jobs = jobs().lock().unwrap_or_else(|p| p.into_inner());
            if let Some(job) = jobs.get(&pgid) {
                return job_has_processes(job.0);
            }
        }
        // SAFETY: opening by id for a status query; the handle is owned below.
        let process = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pgid) };
        if process.is_null() {
            return io::Error::last_os_error().raw_os_error() == Some(ERROR_ACCESS_DENIED);
        }
        let process = Owned(process);
        let mut code = 0u32;
        // SAFETY: valid process handle and a writable exit-code slot.
        unsafe { GetExitCodeProcess(process.0, &mut code) != 0 && code == STILL_ACTIVE }
    }

    /// See [`process_group_members`](super::process_group_members).
    pub fn process_group_members(pgid: u32) -> io::Result<Vec<u32>> {
        let jobs = jobs().lock().unwrap_or_else(|p| p.into_inner());
        match jobs.get(&pgid) {
            Some(job) => job_members(job.0),
            None => Err(io::Error::new(io::ErrorKind::NotFound, "no such job")),
        }
    }

    /// The ids of the processes in `job`.
    fn job_members(job: Handle) -> io::Result<Vec<u32>> {
        const WORD: usize = std::mem::size_of::<usize>();
        // JOBOBJECT_BASIC_PROCESS_ID_LIST: two u32 counts, then one pointer-sized id each.
        let head = 8 / WORD;
        let mut room = 32;
        for _ in 0..8 {
            let mut list = vec![0usize; head + room];
            let mut returned = 0u32;
            // SAFETY: `list` is a live buffer of the length passed, aligned for its ids.
            let ok = unsafe {
                QueryInformationJobObject(
                    job,
                    JOB_OBJECT_BASIC_PROCESS_ID_LIST_CLASS,
                    list.as_mut_ptr().cast(),
                    (list.len() * WORD) as u32,
                    &mut returned,
                )
            };
            // The counts are filled in even when the ids do not fit.
            let error = io::Error::last_os_error();
            let counts: Vec<u8> = list
                .iter()
                .take(head)
                .flat_map(|w| w.to_ne_bytes())
                .collect();
            let count = |at: usize| {
                let bytes = counts.get(at..at + 4).and_then(|b| b.try_into().ok());
                bytes.map_or(0, u32::from_ne_bytes) as usize
            };
            let (assigned, listed) = (count(0), count(4));
            if ok != 0 && listed >= assigned {
                let ids = list.iter().skip(head).take(listed);
                return Ok(ids.map(|id| *id as u32).collect());
            }
            if ok == 0 && error.raw_os_error() != Some(ERROR_MORE_DATA) {
                return Err(error);
            }
            room = assigned.max(room) + 32;
        }
        Err(io::Error::other("the job kept growing"))
    }

    fn job_has_processes(job: Handle) -> bool {
        // JOBOBJECT_BASIC_PROCESS_ID_LIST with room for one id; the counts are filled in
        // even when the list does not fit (ERROR_MORE_DATA).
        #[repr(C)]
        #[derive(Default)]
        struct IdList {
            assigned: u32,
            listed: u32,
            first: usize,
        }
        let mut list = IdList::default();
        let mut returned = 0u32;
        // SAFETY: `list` is a live, correctly laid out buffer of the length passed.
        let ok = unsafe {
            QueryInformationJobObject(
                job,
                JOB_OBJECT_BASIC_PROCESS_ID_LIST_CLASS,
                (&raw mut list).cast(),
                std::mem::size_of::<IdList>() as u32,
                &mut returned,
            )
        };
        (ok != 0 || io::Error::last_os_error().raw_os_error() == Some(ERROR_MORE_DATA))
            && list.assigned > 0
    }

    /// Drops the job registered for `pgid`. Because jobs are kill-on-close, any process
    /// still in it ends; call this after the leader and its tree are done.
    pub fn release_process_group(pgid: u32) {
        jobs()
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .remove(&pgid);
    }

    /// Wakes an [`ExitWatch`] from any thread. Cloneable, `Send + Sync`.
    #[derive(Clone)]
    pub struct ExitInterrupt(Arc<Owned>);

    impl ExitInterrupt {
        /// Makes the paired watch's current and future waits return
        /// [`WaitOutcome::Interrupted`]. Never blocks.
        pub fn interrupt(&self) {
            // SAFETY: valid event handle.
            unsafe { SetEvent((self.0).0) };
        }
    }

    /// Waits for a process to exit, interruptibly and without reaping it.
    pub struct ExitWatch {
        process: Owned,
        event: Arc<Owned>,
    }

    impl ExitWatch {
        /// Watches `pid`.
        ///
        /// # Errors
        /// `NotFound` when the process cannot be opened, or the OS error creating the event.
        pub fn new(pid: u32) -> io::Result<(Self, ExitInterrupt)> {
            Self::with_strategy(pid, WatchStrategy::Native)
        }

        /// Like [`ExitWatch::new`]; Windows always waits natively, so the strategy is
        /// accepted for API parity only.
        ///
        /// # Errors
        /// See [`ExitWatch::new`].
        pub fn with_strategy(
            pid: u32,
            _strategy: WatchStrategy,
        ) -> io::Result<(Self, ExitInterrupt)> {
            // SAFETY: opening by id with synchronize access.
            let process = unsafe { OpenProcess(SYNCHRONIZE, 0, pid) };
            if process.is_null() {
                return Err(io::Error::new(io::ErrorKind::NotFound, "no such process"));
            }
            // SAFETY: manual-reset, initially unsignalled, anonymous event.
            let event = unsafe { CreateEventW(std::ptr::null(), 1, 0, std::ptr::null()) };
            if event.is_null() {
                let err = io::Error::last_os_error();
                drop(Owned(process));
                return Err(err);
            }
            let event = Arc::new(Owned(event));
            Ok((
                ExitWatch {
                    process: Owned(process),
                    event: event.clone(),
                },
                ExitInterrupt(event),
            ))
        }

        /// Blocks until the process exits or the watch is interrupted.
        ///
        /// # Errors
        /// The OS error from the wait.
        pub fn wait(&self) -> io::Result<WaitOutcome> {
            self.wait_ms(INFINITE)
        }

        /// Blocks until exit, interruption, or `timeout`.
        ///
        /// # Errors
        /// The OS error from the wait.
        pub fn wait_timeout(&self, timeout: Duration) -> io::Result<WaitOutcome> {
            self.wait_ms(timeout.as_millis().min(u128::from(INFINITE - 1)) as u32)
        }

        fn wait_ms(&self, ms: u32) -> io::Result<WaitOutcome> {
            // The interrupt event is first so a sticky interrupt wins over an exit.
            let handles = [self.event.0, self.process.0];
            // SAFETY: two valid handles in a live array.
            let r = unsafe { WaitForMultipleObjects(2, handles.as_ptr(), 0, ms) };
            match r {
                x if x == WAIT_OBJECT_0 => Ok(WaitOutcome::Interrupted),
                x if x == WAIT_OBJECT_0 + 1 => Ok(WaitOutcome::Exited),
                WAIT_TIMEOUT => Ok(WaitOutcome::TimedOut),
                _ => Err(io::Error::last_os_error()),
            }
        }
    }
}

#[cfg(all(test, unix))]
mod timeout_tests {
    use super::*;

    #[test]
    fn a_timeout_beyond_the_clock_waits_for_the_interrupt() {
        let watched = ExitWatch::new(std::process::id());
        assert!(watched.is_ok());
        if let Ok((watch, interrupt)) = watched {
            interrupt.interrupt();
            let outcome = watch.wait_timeout(std::time::Duration::MAX);
            assert!(matches!(outcome, Ok(WaitOutcome::Interrupted)));
        }
    }
}
