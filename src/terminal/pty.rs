//! Terminal transports. PTY reads never block the UI thread.
use std::io;

/// Byte-oriented connection between a terminal and its child.
pub trait Pty {
    /// Drain currently available output without blocking.
    fn try_read(&mut self) -> Vec<u8>;
    /// Send input to the child.
    fn write_all(&mut self, bytes: &[u8]) -> io::Result<()>;
    /// Update the child terminal's dimensions in character cells.
    fn resize(&mut self, cols: usize, rows: usize) -> io::Result<()>;
    /// Check for child exit and reap finished children.
    fn is_alive(&mut self) -> bool;
    /// Whether another frame should poll for asynchronous output.
    fn needs_poll(&mut self) -> bool {
        self.is_alive()
    }
}

/// Synchronous byte-for-byte loopback, with no threads or platform resources.
#[derive(Default, Debug)]
pub struct MemoryPty {
    output: Vec<u8>,
    size: (usize, usize),
}
impl MemoryPty {
    /// Most recent dimensions in columns and rows.
    pub fn size(&self) -> (usize, usize) {
        self.size
    }
}
impl Pty for MemoryPty {
    fn try_read(&mut self) -> Vec<u8> {
        std::mem::take(&mut self.output)
    }
    fn write_all(&mut self, bytes: &[u8]) -> io::Result<()> {
        self.output.extend_from_slice(bytes);
        Ok(())
    }
    fn resize(&mut self, cols: usize, rows: usize) -> io::Result<()> {
        self.size = (cols, rows);
        Ok(())
    }
    fn is_alive(&mut self) -> bool {
        true
    }
    fn needs_poll(&mut self) -> bool {
        !self.output.is_empty()
    }
}

#[cfg(unix)]
pub use unix::PosixPty;

#[cfg(unix)]
mod unix {
    use super::*;
    use std::ffi::{CStr, c_int, c_ulong, c_void};
    use std::fs::{File, OpenOptions};
    use std::io::{Read, Write};
    use std::os::fd::{AsRawFd, FromRawFd};
    use std::os::unix::{ffi::OsStrExt, fs::OpenOptionsExt, process::CommandExt};
    use std::process::{Child, Command};
    use std::sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::{Receiver, sync_channel},
    };
    use std::thread::{self, JoinHandle};
    use std::time::{Duration, Instant};

    #[cfg(any(target_os = "linux", target_os = "android"))]
    mod abi {
        use super::*;
        pub const NOCTTY: c_int = 0x100;
        pub const NONBLOCK: c_int = 0x800;
        pub const SET_CTTY: c_ulong = 0x540e;
        pub const SET_SIZE: c_ulong = 0x5414;
        pub type Count = c_ulong;
    }
    #[cfg(not(any(target_os = "linux", target_os = "android")))]
    mod abi {
        use super::*;
        pub const NOCTTY: c_int = 0x20000;
        pub const NONBLOCK: c_int = 4;
        pub const SET_CTTY: c_ulong = 0x20007461;
        pub const SET_SIZE: c_ulong = 0x80087467;
        pub type Count = u32;
    }
    #[cfg(target_vendor = "apple")]
    fn slave_name(fd: c_int, buf: &mut [u8; 128]) -> io::Result<()> {
        // SAFETY: Darwin TIOCPTYGNAME writes a 128-byte name. Unlike
        // ptsname it cannot race another thread's static return buffer.
        check(unsafe { ioctl(fd, 0x40807453, buf.as_mut_ptr()) })
    }
    #[cfg(not(target_vendor = "apple"))]
    fn slave_name(fd: c_int, buf: &mut [u8; 128]) -> io::Result<()> {
        unsafe extern "C" {
            fn ptsname_r(fd: c_int, buf: *mut std::ffi::c_char, len: usize) -> c_int;
        }
        // SAFETY: buf has exactly the supplied writable extent.
        let result = unsafe { ptsname_r(fd, buf.as_mut_ptr().cast(), buf.len()) };
        if result == 0 {
            Ok(())
        } else {
            Err(io::Error::from_raw_os_error(result))
        }
    }

    #[repr(C)]
    struct PollFd {
        fd: c_int,
        events: i16,
        revents: i16,
    }

    unsafe extern "C" {
        fn posix_openpt(flags: c_int) -> c_int;
        fn grantpt(fd: c_int) -> c_int;
        fn unlockpt(fd: c_int) -> c_int;
        fn kill(pid: c_int, signal: c_int) -> c_int;
        fn setsid() -> c_int;
        #[cfg(target_os = "macos")]
        fn notify_is_valid_token(token: c_int) -> bool;
        fn ioctl(fd: c_int, request: c_ulong, ...) -> c_int;
        fn fcntl(fd: c_int, cmd: c_int, ...) -> c_int;
        fn poll(fds: *mut c_void, nfds: abi::Count, timeout_ms: c_int) -> c_int;
    }
    fn check(rc: c_int) -> io::Result<()> {
        if rc < 0 {
            Err(io::Error::last_os_error())
        } else {
            Ok(())
        }
    }
    fn ready(fd: c_int, events: i16, timeout: c_int) -> io::Result<bool> {
        let mut p = PollFd {
            fd,
            events,
            revents: 0,
        };
        // SAFETY: poll may update one valid descriptor record.
        let rc = unsafe { poll((&mut p as *mut PollFd).cast::<c_void>(), 1, timeout) };
        check(rc)?;
        Ok(rc != 0)
    }
    fn size(master: &File, cols: usize, rows: usize) -> io::Result<()> {
        let cells = |n: usize| n.clamp(1, u16::MAX as usize) as u16;
        let ws = [cells(rows), cells(cols), 0, 0];
        // SAFETY: winsize is four consecutive unsigned shorts.
        check(unsafe { ioctl(master.as_raw_fd(), abi::SET_SIZE, ws.as_ptr()) })
    }
    fn pair() -> io::Result<(File, File)> {
        // SAFETY: take ownership only on success. File closes the descriptor
        // on every subsequent failure path.
        let fd = unsafe { posix_openpt(2 | abi::NOCTTY) };
        check(fd)?;
        let master = unsafe { File::from_raw_fd(fd) };
        // SAFETY: all operations use the live master descriptor. Set
        // FD_CLOEXEC and O_NONBLOCK before starting any child or reader.
        unsafe {
            check(fcntl(fd, 2, 1 as c_int))?;
            check(fcntl(fd, 4, abi::NONBLOCK))?;
            check(grantpt(fd))?;
            check(unlockpt(fd))?;
        }
        let mut buf = [0; 128];
        slave_name(fd, &mut buf)?;
        let name =
            CStr::from_bytes_until_nul(&buf).map_err(|_| io::Error::other("invalid PTY name"))?;
        let slave = OpenOptions::new()
            .read(true)
            .write(true)
            .custom_flags(abi::NOCTTY)
            .open(std::ffi::OsStr::from_bytes(name.to_bytes()))?;
        Ok((master, slave))
    }

    /// Unix PTY with a bounded output queue and an owned child session.
    pub struct PosixPty {
        master: Option<File>,
        child: Option<Child>,
        output: Option<Receiver<Vec<u8>>>,
        reader: Option<JoinHandle<()>>,
        stop: Arc<AtomicBool>,
    }
    impl PosixPty {
        /// Run a program with the slave as controlling terminal and all three
        /// standard streams. The program is resolved using the caller's PATH.
        pub fn spawn(program: &str, args: &[&str], cols: usize, rows: usize) -> io::Result<Self> {
            let (master, slave) = pair()?;
            size(&master, cols, rows)?;
            let mut input = master.try_clone()?;
            let mut cmd = Command::new(program);
            cmd.args(args)
                .env("TERM", "xterm-256color")
                .env("COLORTERM", "truecolor")
                .stdin(slave.try_clone()?)
                .stdout(slave.try_clone()?)
                .stderr(slave);
            // Command owns fork, dup2, exec and the exec-error pipe. Only
            // async-signal-safe descriptor/session setup runs after fork.
            // SAFETY: stdin already refers to the slave, no allocation or locks.
            unsafe {
                cmd.pre_exec(|| {
                    check(setsid())?;
                    check(ioctl(0, abi::SET_CTTY, 0 as c_int))
                });
            }
            // On macOS, fork can snapshot libnotify's once guard while another
            // thread initializes it. _notify_fork_child then aborts before exec,
            // leaving the master at EOF. Finish initialization in the parent.
            // SAFETY: notify_is_valid_token accepts any integer. This lookup
            // neither registers nor posts a notification.
            #[cfg(target_os = "macos")]
            unsafe {
                notify_is_valid_token(0);
            }
            let child = cmd.spawn()?;
            drop(cmd);
            let (send, recv) = sync_channel(64);
            let stop = Arc::new(AtomicBool::new(false));
            let mut pty = Self {
                master: Some(master),
                child: Some(child),
                reader: None,
                output: Some(recv),
                stop: stop.clone(),
            };
            pty.reader = Some(thread::Builder::new().name("pty-reader".into()).spawn(
                move || {
                    let mut buf = [0u8; 8192];
                    while !stop.load(Ordering::Acquire) {
                        match ready(input.as_raw_fd(), 1, 50) {
                            Ok(false) => continue,
                            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                            Err(_) => break,
                            Ok(true) => (),
                        }
                        match input.read(&mut buf) {
                            Ok(0) => break,
                            Ok(n) => {
                                if send.send(buf[..n].to_vec()).is_err() {
                                    break;
                                }
                            }
                            Err(e)
                                if matches!(
                                    e.kind(),
                                    io::ErrorKind::Interrupted | io::ErrorKind::WouldBlock
                                ) =>
                            {
                                continue;
                            }
                            Err(_) => break,
                        }
                    }
                },
            )?);
            Ok(pty)
        }
    }
    impl Pty for PosixPty {
        fn try_read(&mut self) -> Vec<u8> {
            let mut out = Vec::new();
            if let Some(rx) = &self.output {
                // Bound work per frame even for a continuous producer.
                for chunk in rx.try_iter().take(64) {
                    out.extend(chunk);
                }
            }
            out
        }
        fn write_all(&mut self, mut bytes: &[u8]) -> io::Result<()> {
            let master = self.master.as_mut().ok_or(io::ErrorKind::BrokenPipe)?;
            while !bytes.is_empty() {
                match master.write(bytes) {
                    Ok(0) => return Err(io::ErrorKind::WriteZero.into()),
                    Ok(n) => bytes = &bytes[n..],
                    Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                    Err(e) if e.kind() == io::ErrorKind::WouldBlock => {
                        if !ready(master.as_raw_fd(), 4, 50)? {
                            return Err(e);
                        }
                    }
                    Err(e) => return Err(e),
                }
            }
            Ok(())
        }
        fn resize(&mut self, cols: usize, rows: usize) -> io::Result<()> {
            let master = self.master.as_ref().ok_or(io::ErrorKind::BrokenPipe)?;
            size(master, cols, rows)
        }
        fn is_alive(&mut self) -> bool {
            self.child.as_mut().is_some_and(running)
        }
        fn needs_poll(&mut self) -> bool {
            self.is_alive() || self.reader.as_ref().is_some_and(|t| !t.is_finished())
        }
    }
    // Child::try_wait uses waitpid(WNOHANG) and caches an observed exit.
    // Never signal a cached (potentially recycled) PID.
    fn running(child: &mut Child) -> bool {
        match child.try_wait() {
            Ok(status) => status.is_none(),
            Err(error) => error.kind() == io::ErrorKind::Interrupted,
        }
    }

    fn reap_within(child: &mut Child, budget: Duration) -> bool {
        let start = Instant::now();
        while running(child) {
            if start.elapsed() >= budget {
                return false;
            }
            thread::sleep(Duration::from_millis(2));
        }
        true
    }

    impl Drop for PosixPty {
        fn drop(&mut self) {
            self.stop.store(true, Ordering::Release);
            self.output.take(); // unblock a full queue before joining
            if let Some(reader) = self.reader.take() {
                // The reader has a 50 ms poll timeout and nonblocking reads.
                let _ = reader.join();
            }
            // Close both master handles before waiting. A child blocked on
            // terminal output may otherwise never finish tearing down its tty.
            self.master.take();
            let Some(mut child) = self.child.take() else {
                return;
            };
            if !running(&mut child) {
                return;
            }
            const SIGHUP: c_int = 1;
            // SAFETY: this is our unreaped child, not a process group.
            unsafe { kill(child.id() as c_int, SIGHUP) };
            if reap_within(&mut child, Duration::from_millis(100)) {
                return;
            }
            let _ = child.kill();
            if !reap_within(&mut child, Duration::from_millis(250)) {
                // A task stuck in kernel I/O can outlive SIGKILL. Retain
                // ownership until it exits without blocking the UI thread.
                let _ = thread::Builder::new()
                    .name("pty-reaper".into())
                    .spawn(move || {
                        while running(&mut child) {
                            thread::sleep(Duration::from_millis(100));
                        }
                    });
            }
        }
    }
}
