//! Terminal transports. PTY reads never block the UI thread.
//!
//! `PosixPty` (Unix) and `ConPty` (Windows, `CreatePseudoConsole`) share one host-grade
//! API, aliased as [`NativePty`]:
//!
//! * [`PtyCommand`] describes the program, arguments, working directory, environment and size.
//! * `spawn_command(&cmd, waker)` starts it. The optional [`PtyWaker`] is called, from a
//!   background thread, whenever output is queued, when the output ends and when the child
//!   exits, so a host never polls. Wakes are coalesced: after one wake, call
//!   `try_read` (or `wait_output`) to re-arm.
//! * Output goes through a bounded queue ([`OUTPUT_QUEUE_BYTES`] at most): when the consumer
//!   is slow the reader thread stalls, the kernel buffer fills and the child blocks in
//!   `write`. Bytes are never dropped.
//! * `pid()`, `signal_group(PtySignal)` (the whole process group on Unix, the whole job on
//!   Windows), `exit_status()` / `wait_exit(timeout)` and `resize`.
use std::io;
use std::path::PathBuf;
use std::sync::Arc;
#[cfg(any(unix, windows))]
use std::time::Duration;

/// Callback invoked from background threads when a PTY has output, ended its output or
/// exited. Keep it quick; typically it wakes a window (`WindowHandle::waker`).
pub type PtyWaker = Arc<dyn Fn() + Send + Sync>;

/// Bytes read from the child per queue entry.
const READ_CHUNK: usize = 16 * 1024;
/// Queue entries; with [`READ_CHUNK`] this bounds buffered output.
const QUEUE_CHUNKS: usize = 64;
/// Upper bound of output held between the child and the consumer by this library
/// (excluding the kernel's own pipe buffers).
pub const OUTPUT_QUEUE_BYTES: usize = READ_CHUNK * QUEUE_CHUNKS;

/// What to run in a PTY and how.
///
/// `TERM=xterm-256color` and `COLORTERM=truecolor` are set first, so entries in `env`
/// override them; they are set even when `env_clear` is true. Pass an absolute `program`
/// when `env_clear` is set, since `PATH` is then not inherited.
#[derive(Clone, PartialEq, Eq)]
pub struct PtyCommand {
    /// Program to run.
    pub program: String,
    /// Arguments after the program name.
    pub args: Vec<String>,
    /// Text put behind the arguments as it is. See [`raw_tail`](Self::raw_tail).
    pub raw_tail: String,
    /// Working directory; the current one when `None`.
    pub cwd: Option<PathBuf>,
    /// Environment variables to set, in order.
    pub env: Vec<(String, String)>,
    /// Start from an empty environment instead of inheriting this process's.
    pub env_clear: bool,
    /// Terminal width in character cells.
    pub cols: usize,
    /// Terminal height in character cells.
    pub rows: usize,
}

/// Arguments and environment values often carry tokens, so only their number and the variable
/// names are printed.
impl std::fmt::Debug for PtyCommand {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let env: Vec<&str> = self.env.iter().map(|(name, _)| name.as_str()).collect();
        f.debug_struct("PtyCommand")
            .field("program", &self.program)
            .field("args_len", &self.args.len())
            .field("cwd", &self.cwd)
            .field("env_names", &env)
            .field("env_clear", &self.env_clear)
            .field("cols", &self.cols)
            .field("rows", &self.rows)
            .finish()
    }
}

impl PtyCommand {
    /// A command for `program` with no arguments, inheriting the environment, 80x24.
    #[must_use]
    pub fn new(program: impl Into<String>) -> Self {
        Self {
            program: program.into(),
            args: Vec::new(),
            raw_tail: String::new(),
            cwd: None,
            env: Vec::new(),
            env_clear: false,
            cols: 80,
            rows: 24,
        }
    }
    /// Appends arguments.
    #[must_use]
    pub fn args<I, S>(mut self, args: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        self.args.extend(args.into_iter().map(Into::into));
        self
    }
    /// Puts `text` behind the arguments without quoting it, on Windows only.
    ///
    /// A program there gets one line and takes it apart itself. `cmd.exe` does that by other rules
    /// than most, so a command for it goes here: `/d /s /c` as arguments, then the command between
    /// two quotes. Never put text from outside in it.
    #[must_use]
    pub fn raw_tail(mut self, text: impl Into<String>) -> Self {
        self.raw_tail = text.into();
        self
    }
    /// Sets the working directory.
    #[must_use]
    pub fn cwd(mut self, dir: impl Into<PathBuf>) -> Self {
        self.cwd = Some(dir.into());
        self
    }
    /// Sets one environment variable.
    #[must_use]
    pub fn env(mut self, key: impl Into<String>, value: impl Into<String>) -> Self {
        self.env.push((key.into(), value.into()));
        self
    }
    /// Chooses whether the parent environment is dropped first.
    #[must_use]
    pub fn env_clear(mut self, clear: bool) -> Self {
        self.env_clear = clear;
        self
    }
    /// Sets the initial size in character cells.
    #[must_use]
    pub fn size(mut self, cols: usize, rows: usize) -> Self {
        self.cols = cols;
        self.rows = rows;
        self
    }
}

/// A signal for the child's whole process group (Unix) or job (Windows).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PtySignal {
    /// Ask to terminate (`SIGTERM`; terminates the job on Windows).
    Term,
    /// Interrupt like Ctrl+C (`SIGINT`; sends the Ctrl+C character through the console on Windows).
    Int,
    /// Kill unconditionally (`SIGKILL`; terminates the job on Windows).
    Kill,
}

/// How a PTY child ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PtyExit {
    /// Exit code, when it exited normally.
    pub code: Option<i32>,
    /// Terminating signal number, when a signal ended it (Unix only).
    pub signal: Option<i32>,
}

#[cfg(unix)]
impl PtyExit {
    fn from_status(status: std::process::ExitStatus) -> Self {
        let signal = std::os::unix::process::ExitStatusExt::signal(&status);
        Self {
            code: status.code(),
            signal,
        }
    }
}

/// Quotes one argument for a `CreateProcessW` command line (MSVCRT rules).
#[cfg(any(windows, test))]
fn quote(arg: &str, out: &mut String) {
    if !arg.is_empty() && !arg.contains([' ', '\t', '\n', '\x0b', '"']) {
        out.push_str(arg);
        return;
    }
    out.push('"');
    let mut backslashes = 0;
    for c in arg.chars() {
        match c {
            '\\' => backslashes += 1,
            '"' => {
                out.extend(std::iter::repeat_n('\\', backslashes * 2 + 1));
                out.push('"');
                backslashes = 0;
            }
            _ => {
                out.extend(std::iter::repeat_n('\\', backslashes));
                out.push(c);
                backslashes = 0;
            }
        }
    }
    out.extend(std::iter::repeat_n('\\', backslashes * 2));
    out.push('"');
}

/// Adds `arg` for a batch file, so that `cmd.exe` takes nothing in it for a command and the batch
/// file gets it as one argument. A line break cannot be passed on.
#[cfg(any(windows, test))]
fn quote_batch(arg: &str, out: &mut String) -> io::Result<()> {
    if arg.contains(['\r', '\n']) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "a batch file cannot be given a line break",
        ));
    }
    // A backslash at the end would escape the quote that a batch file puts behind it.
    let plain = |c: char| {
        c.is_ascii_alphanumeric()
            || r"#$*+-./:?@\_".contains(c)
            || (!c.is_ascii() && !c.is_control())
    };
    let quoted = arg.is_empty() || arg.ends_with('\\') || !arg.chars().all(plain);
    if quoted {
        out.push('"');
    }
    let mut backslashes = 0;
    for c in arg.chars() {
        match c {
            '\\' => backslashes += 1,
            _ => {
                if c == '"' {
                    out.extend(std::iter::repeat_n('\\', backslashes));
                    out.push('"');
                } else if c == '%' {
                    // `%cd:~,%` is the current folder from its start to its start: nothing. It
                    // keeps the two signs around a name apart, so no variable is filled in.
                    out.push_str("%%cd:~,");
                }
                backslashes = 0;
            }
        }
        out.push(c);
    }
    if quoted {
        out.extend(std::iter::repeat_n('\\', backslashes));
        out.push('"');
    }
    Ok(())
}

/// The `CreateProcessW` command line for `cmd`. `shell` is the full path of `cmd.exe`.
///
/// Windows runs `.bat` and `.cmd` files through `cmd.exe`, which reads the line by other rules
/// than the MSVCRT ones, so those get a line of their own.
#[cfg(any(windows, test))]
fn command_line(cmd: &PtyCommand, shell: &str) -> io::Result<String> {
    let refuse = |why: &str| Err(io::Error::new(io::ErrorKind::InvalidInput, why));
    let nul = |s: &str| s.contains('\0');
    if nul(&cmd.program)
        || nul(&cmd.raw_tail)
        || cmd.args.iter().any(|a| nul(a))
        || cmd.env.iter().any(|(k, v)| nul(k) || nul(v))
        || cmd.cwd.as_ref().is_some_and(|d| nul(&d.to_string_lossy()))
    {
        return refuse("NUL in the command, environment or directory");
    }
    let mut line = String::new();
    // Windows ignores trailing dots and spaces in a file name.
    let name = cmd
        .program
        .trim_end_matches(['.', ' '])
        .to_ascii_lowercase();
    if name.ends_with(".bat") || name.ends_with(".cmd") {
        // `%` in the path itself would be filled in, and nothing keeps that from happening.
        if cmd.program.contains(['"', '%', '\r', '\n']) {
            return refuse("a batch file cannot run from a path with these characters");
        }
        // The outer quotes are the ones `/c` takes away. `/e:ON` is needed for `%cd:~,%`.
        quote(shell, &mut line);
        line.push_str(" /e:ON /v:OFF /d /c \"\"");
        line.push_str(&cmd.program);
        line.push('"');
        for arg in &cmd.args {
            line.push(' ');
            quote_batch(arg, &mut line)?;
        }
        line.push_str(&cmd.raw_tail);
        line.push('"');
        return Ok(line);
    }
    quote(&cmd.program, &mut line);
    for a in &cmd.args {
        line.push(' ');
        quote(a, &mut line);
    }
    if !cmd.raw_tail.is_empty() {
        line.push(' ');
        line.push_str(&cmd.raw_tail);
    }
    Ok(line)
}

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
    /// Whether another frame should poll for asynchronous output. A transport that wakes the
    /// host itself answers `false`.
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
#[cfg(target_os = "macos")]
pub(crate) use unix::ready_to_fork;
#[cfg(windows)]
pub use windows_pty::ConPty;

/// The PTY implementation of the current platform.
#[cfg(unix)]
pub type NativePty = PosixPty;
/// The PTY implementation of the current platform.
#[cfg(windows)]
pub type NativePty = ConPty;

#[cfg(unix)]
mod unix {
    use super::*;
    use crate::platform::process::{
        ExitInterrupt, ExitWatch, GroupSignal, WaitOutcome, WatchStrategy, group_alive,
        process_exists, signal_process_group,
    };
    use std::ffi::{CStr, c_int, c_ulong, c_void};
    use std::fs::{File, OpenOptions};
    use std::io::{Read, Write};
    use std::os::fd::{AsRawFd, FromRawFd};
    use std::os::unix::{ffi::OsStrExt, fs::OpenOptionsExt, net::UnixStream, process::CommandExt};
    use std::process::{Child, Command};
    use std::sync::{
        Condvar, Mutex,
        atomic::{AtomicBool, Ordering},
        mpsc::{Receiver, RecvTimeoutError, TryRecvError, sync_channel},
    };
    use std::thread::{self, JoinHandle};
    use std::time::Instant;
    // The queue every platform's writer thread drains.
    use crate::terminal::input_queue::InputQueue;

    #[cfg(any(target_os = "linux", target_os = "android"))]
    mod abi {
        use super::*;
        pub const NOCTTY: c_int = 0x100;
        pub const NONBLOCK: c_int = 0x800;
        /// `O_CLOEXEC`, so no spawn on another thread can inherit the master.
        pub const CLOEXEC: c_int = 0o2_000_000;
        pub const SET_CTTY: c_ulong = 0x540e;
        pub const SET_SIZE: c_ulong = 0x5414;
        pub type Count = c_ulong;
    }
    #[cfg(not(any(target_os = "linux", target_os = "android")))]
    mod abi {
        use super::*;
        pub const NOCTTY: c_int = 0x20000;
        pub const NONBLOCK: c_int = 4;
        /// `posix_openpt` here takes no such flag; `fcntl` sets it just after.
        pub const CLOEXEC: c_int = 0;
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
        fn setsid() -> c_int;
        fn signal(number: c_int, handler: usize) -> usize;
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
    /// On macOS, fork can snapshot libnotify's once guard while another thread initializes it.
    /// _notify_fork_child then aborts before exec. This finishes the initialization in the parent.
    #[cfg(target_os = "macos")]
    pub(crate) fn ready_to_fork() {
        // SAFETY: notify_is_valid_token accepts any integer. This lookup neither registers nor
        // posts a notification.
        unsafe {
            notify_is_valid_token(0);
        }
    }
    /// Waits until `fd` has one of `events`, without waking up in between. False when `stop` ended
    /// first: its other half was closed.
    fn ready(fd: c_int, events: i16, stop: &UnixStream) -> io::Result<bool> {
        let entry = |fd, events| PollFd {
            fd,
            events,
            revents: 0,
        };
        let mut p = [entry(fd, events), entry(stop.as_raw_fd(), 1)];
        // SAFETY: poll may update the two valid descriptor records.
        check(unsafe { poll(p.as_mut_ptr().cast::<c_void>(), 2, -1) })?;
        Ok(p[0].revents != 0)
    }
    fn size(master: &File, cols: usize, rows: usize) -> io::Result<()> {
        let cells = |n: usize| n.clamp(1, u16::MAX as usize) as u16;
        let ws = [cells(rows), cells(cols), 0, 0];
        // SAFETY: winsize is four consecutive unsigned shorts.
        check(unsafe { ioctl(master.as_raw_fd(), abi::SET_SIZE, ws.as_ptr()) })
    }
    fn open_master() -> io::Result<c_int> {
        /// Darwin's kernel-internal EREDRIVEOPEN: open it again. It reaches the caller when
        /// terminals open and close at the same moment.
        const OPEN_AGAIN: c_int = -6;
        let mut tries = 0;
        loop {
            // SAFETY: the call takes no pointers.
            let fd = unsafe { posix_openpt(2 | abi::NOCTTY | abi::CLOEXEC) };
            let Err(error) = check(fd) else {
                return Ok(fd);
            };
            let again = cfg!(target_vendor = "apple") && error.raw_os_error() == Some(OPEN_AGAIN);
            if !again || tries == 200 {
                return Err(error);
            }
            tries += 1;
            thread::sleep(Duration::from_millis(1));
        }
    }
    fn pair() -> io::Result<(File, File)> {
        let fd = open_master()?;
        // SAFETY: the descriptor is new and has no other owner. File closes it
        // on every subsequent failure path.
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

    /// State shared with the reader and exit-watcher threads.
    struct Shared {
        /// A wake was issued and the consumer has not started draining since.
        wake_pending: AtomicBool,
        waker: Option<PtyWaker>,
        exited: (Mutex<bool>, Condvar),
    }
    impl Shared {
        fn wake(&self) {
            if let Some(w) = &self.waker {
                w();
            }
        }
    }

    /// Writes queued input whenever the terminal can take it, until the queue is stopped.
    fn write_queued(queue: &InputQueue, mut master: File, stop: &UnixStream) {
        queue.drain(|chunk| {
            // Stopping ends this wait too, so it never depends on a child that does not read.
            if !ready(master.as_raw_fd(), 4, stop)? {
                return Err(io::ErrorKind::WouldBlock.into());
            }
            let written = master.write(chunk);
            if written
                .as_ref()
                .is_err_and(|e| e.kind() == io::ErrorKind::WouldBlock)
            {
                thread::sleep(Duration::from_millis(2));
            }
            written
        });
    }

    /// Unix PTY with a bounded, back-pressured output queue and an owned child session.
    ///
    /// The child is a session leader (`setsid`) with the slave as controlling terminal, so
    /// its process group id equals [`pid`](Self::pid) and [`signal_group`](Self::signal_group)
    /// reaches every descendant that stayed in the group. Dropping the PTY hangs up and then
    /// kills the group while the leader is still running.
    pub struct PosixPty {
        master: Option<File>,
        child: Option<Child>,
        pid: u32,
        output: Option<Receiver<Vec<u8>>>,
        reader: Option<JoinHandle<()>>,
        writer: Option<JoinHandle<()>>,
        input: Arc<InputQueue>,
        watcher: Option<(JoinHandle<()>, ExitInterrupt)>,
        stop: Arc<AtomicBool>,
        /// Closing it ends whatever the reader and the writer wait for.
        stopper: Option<UnixStream>,
        shared: Arc<Shared>,
        exit: Option<PtyExit>,
        drained: bool,
    }
    impl PosixPty {
        /// Upper bound of output this library buffers per PTY.
        pub const OUTPUT_QUEUE_BYTES: usize = OUTPUT_QUEUE_BYTES;

        /// Run a program with the slave as controlling terminal and all three
        /// standard streams. The program is resolved using the caller's PATH.
        ///
        /// # Errors
        /// Whatever creating the PTY or spawning the program reports.
        pub fn spawn(program: &str, args: &[&str], cols: usize, rows: usize) -> io::Result<Self> {
            let cmd = PtyCommand::new(program)
                .args(args.iter().copied())
                .size(cols, rows);
            Self::spawn_command(&cmd, None)
        }

        /// Starts `cmd`. `waker` is called on output, end of output and exit (see the
        /// module docs).
        ///
        /// # Errors
        /// Whatever creating the PTY or spawning the program reports.
        pub fn spawn_command(cmd: &PtyCommand, waker: Option<PtyWaker>) -> io::Result<Self> {
            let (master, slave) = pair()?;
            size(&master, cmd.cols, cmd.rows)?;
            let mut input = master.try_clone()?;
            let mut command = Command::new(&cmd.program);
            command.args(&cmd.args);
            if cmd.env_clear {
                command.env_clear();
            }
            command
                .env("TERM", "xterm-256color")
                .env("COLORTERM", "truecolor");
            for (key, value) in &cmd.env {
                command.env(key, value);
            }
            if let Some(dir) = &cmd.cwd {
                command.current_dir(dir);
            }
            command
                .stdin(slave.try_clone()?)
                .stdout(slave.try_clone()?)
                .stderr(slave);
            // Command owns fork, dup2, exec and the exec-error pipe. Only
            // async-signal-safe descriptor/session setup runs after fork.
            // SAFETY: stdin already refers to the slave, no allocation or locks.
            unsafe {
                command.pre_exec(|| {
                    // An ignored signal survives exec. Without this, an application started in the
                    // background (or by nohup) opens terminals that ignore Ctrl+C or a hangup.
                    for number in 1..32 {
                        signal(number, 0);
                    }
                    check(setsid())?;
                    check(ioctl(0, abi::SET_CTTY, 0 as c_int))
                });
            }
            // It also finishes what the child could end from before exec, leaving the master at EOF.
            crate::platform::process::inherit_nothing(&mut command);
            let child = command.spawn()?;
            drop(command);
            let pid = child.id();
            let (send, recv) = sync_channel::<Vec<u8>>(QUEUE_CHUNKS);
            let stop = Arc::new(AtomicBool::new(false));
            let (stopper, stopped) = UnixStream::pair()?;
            let writer_stopped = stopped.try_clone()?;
            let shared = Arc::new(Shared {
                wake_pending: AtomicBool::new(false),
                waker,
                exited: (Mutex::new(false), Condvar::new()),
            });
            let mut pty = Self {
                master: Some(master),
                child: Some(child),
                pid,
                reader: None,
                writer: None,
                input: Arc::default(),
                watcher: None,
                output: Some(recv),
                stop: stop.clone(),
                stopper: Some(stopper),
                shared: shared.clone(),
                exit: None,
                drained: false,
            };
            let reader_shared = shared.clone();
            pty.reader = Some(thread::Builder::new().name("pty-reader".into()).spawn(
                move || {
                    let mut buf = vec![0u8; READ_CHUNK];
                    while !stop.load(Ordering::Acquire) {
                        match ready(input.as_raw_fd(), 1, &stopped) {
                            Ok(false) => continue,
                            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                            Err(_) => break,
                            Ok(true) => (),
                        }
                        match input.read(&mut buf) {
                            Ok(0) => break,
                            Ok(n) => {
                                // Blocks while the queue is full: backpressure.
                                if send.send(buf[..n].to_vec()).is_err() {
                                    break;
                                }
                                if !reader_shared.wake_pending.swap(true, Ordering::AcqRel) {
                                    reader_shared.wake();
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
                    drop(send);
                    reader_shared.wake();
                },
            )?);
            let writer_master = pty
                .master
                .as_ref()
                .ok_or(io::ErrorKind::BrokenPipe)?
                .try_clone()?;
            let queue = pty.input.clone();
            pty.writer = Some(
                thread::Builder::new()
                    .name("pty-writer".into())
                    .spawn(move || write_queued(&queue, writer_master, &writer_stopped))?,
            );
            let (watch, interrupt) = match ExitWatch::new(pid) {
                Ok(pair) => pair,
                Err(_) => ExitWatch::with_strategy(pid, WatchStrategy::Polling)?,
            };
            let watch_shared = shared;
            pty.watcher = Some((
                thread::Builder::new()
                    .name("pty-exit".into())
                    .spawn(move || {
                        if matches!(watch.wait(), Ok(WaitOutcome::Exited)) {
                            let (lock, cv) = &watch_shared.exited;
                            *lock.lock().unwrap_or_else(|p| p.into_inner()) = true;
                            cv.notify_all();
                            watch_shared.wake();
                        }
                    })?,
                interrupt,
            ));
            Ok(pty)
        }

        /// Process id of the child, which is also its process group id.
        #[must_use]
        pub fn pid(&self) -> u32 {
            self.pid
        }

        /// Sends `signal` to the child's whole process group.
        ///
        /// This is allowed after the leader has exited, to reach survivors; it then fails
        /// with `NotFound` once the group is empty.
        ///
        /// # Errors
        /// `NotFound` when no process of the group is left, otherwise the OS error.
        pub fn signal_group(&self, signal: PtySignal) -> io::Result<()> {
            signal_process_group(
                self.pid,
                match signal {
                    PtySignal::Term => GroupSignal::Term,
                    PtySignal::Int => GroupSignal::Int,
                    PtySignal::Kill => GroupSignal::Kill,
                },
            )
        }

        /// The processes of the child's group, itself included while it runs. One that moved to
        /// another group is not among them.
        ///
        /// # Errors
        /// The process list could not be read.
        pub fn group_members(&self) -> io::Result<Vec<u32>> {
            crate::platform::process::process_group_members(self.pid)
        }

        /// The child's exit status once it has exited (reaping it), else `None`.
        pub fn exit_status(&mut self) -> Option<PtyExit> {
            if self.exit.is_none() {
                let status = self.child.as_mut()?.try_wait().ok()??;
                self.exit = Some(PtyExit::from_status(status));
            }
            self.exit
        }

        /// Waits up to `timeout` for the child to exit, without polling.
        pub fn wait_exit(&mut self, timeout: Duration) -> Option<PtyExit> {
            // A timeout too long to add to the clock never expires.
            let deadline = Instant::now().checked_add(timeout);
            loop {
                if let Some(status) = self.exit_status() {
                    return Some(status);
                }
                let (lock, cv) = &self.shared.exited;
                let guard = lock.lock().unwrap_or_else(|p| p.into_inner());
                let left = deadline.map_or(Duration::from_secs(3600), |d| {
                    d.saturating_duration_since(Instant::now())
                });
                if left.is_zero() {
                    return None;
                }
                if !*guard {
                    let _ = cv.wait_timeout(guard, left);
                } else {
                    // Exited per the watcher; the zombie is reapable immediately.
                    drop(guard);
                    thread::yield_now();
                }
            }
        }

        /// Whether the output stream ended and everything queued has been read.
        #[must_use]
        pub fn output_closed(&self) -> bool {
            self.drained
        }

        /// Like [`Pty::try_read`] but first waits up to `timeout` for output.
        pub fn wait_output(&mut self, timeout: Duration) -> Vec<u8> {
            self.shared.wake_pending.store(false, Ordering::Release);
            let mut out = Vec::new();
            let Some(rx) = &self.output else {
                return out;
            };
            match rx.recv_timeout(timeout) {
                Ok(chunk) => out.extend(chunk),
                Err(RecvTimeoutError::Timeout) => return out,
                Err(RecvTimeoutError::Disconnected) => {
                    self.drained = true;
                    return out;
                }
            }
            self.drain_into(&mut out);
            out
        }

        fn drain_into(&mut self, out: &mut Vec<u8>) {
            let Some(rx) = &self.output else {
                return;
            };
            // The queue is bounded, so draining it fully is bounded work; the cap only
            // protects against a producer that refills as fast as we drain.
            for _ in 0..QUEUE_CHUNKS * 2 {
                match rx.try_recv() {
                    Ok(chunk) => out.extend(chunk),
                    Err(TryRecvError::Empty) => return,
                    Err(TryRecvError::Disconnected) => {
                        self.drained = true;
                        return;
                    }
                }
            }
            // More may remain: make sure the consumer is called again.
            self.shared.wake_pending.store(true, Ordering::Release);
            self.shared.wake();
        }
    }
    impl Pty for PosixPty {
        fn try_read(&mut self) -> Vec<u8> {
            self.shared.wake_pending.store(false, Ordering::Release);
            let mut out = Vec::new();
            self.drain_into(&mut out);
            out
        }
        /// Never blocks: what the terminal cannot take now is queued and written in order by
        /// a background thread. A write that would overfill the queue is refused whole.
        fn write_all(&mut self, bytes: &[u8]) -> io::Result<()> {
            let mut master: &File = self.master.as_ref().ok_or(io::ErrorKind::BrokenPipe)?;
            self.input.push(bytes, |rest| master.write(rest))
        }
        fn resize(&mut self, cols: usize, rows: usize) -> io::Result<()> {
            let master = self.master.as_ref().ok_or(io::ErrorKind::BrokenPipe)?;
            size(master, cols, rows)
        }
        fn is_alive(&mut self) -> bool {
            self.exit_status().is_none()
        }
        fn needs_poll(&mut self) -> bool {
            self.shared.waker.is_none()
                && (self.is_alive()
                    || !self.drained && self.reader.as_ref().is_some_and(|t| !t.is_finished()))
        }
    }

    fn reap_within(pty: &mut PosixPty, budget: Duration) -> bool {
        let start = Instant::now();
        while pty.exit_status().is_none() {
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
            self.input.stop();
            self.stopper.take();
            // Signal first, so the grace period covers the joins below. An exited leader can
            // leave members behind: its id stays theirs while no new process has it.
            let running = self.exit_status().is_none();
            if running || group_alive(self.pid) && !process_exists(self.pid) {
                let _ = signal_process_group(self.pid, GroupSignal::Hup);
            }
            let hung_up = Instant::now();
            if let Some((handle, interrupt)) = self.watcher.take() {
                interrupt.interrupt();
                let _ = handle.join();
            }
            self.output.take(); // unblock a full queue before joining
            for thread in [self.reader.take(), self.writer.take()]
                .into_iter()
                .flatten()
            {
                // The closed stopper ends both waits, and the descriptors do not block.
                let _ = thread.join();
            }
            // Close the master before waiting. A child blocked on terminal output may
            // otherwise never finish tearing down its tty.
            self.master.take();
            if !running {
                return;
            }
            // The leader was unreaped at the signal, so its pid could not be recycled.
            let grace = Duration::from_millis(100).saturating_sub(hung_up.elapsed());
            if reap_within(self, grace) {
                let _ = signal_process_group(self.pid, GroupSignal::Kill);
                return;
            }
            let _ = signal_process_group(self.pid, GroupSignal::Kill);
            if !reap_within(self, Duration::from_millis(250)) {
                // A task stuck in kernel I/O can outlive SIGKILL. Retain
                // ownership until it exits without blocking the UI thread.
                if let Some(mut child) = self.child.take() {
                    let _ = thread::Builder::new()
                        .name("pty-reaper".into())
                        .spawn(move || {
                            while child.try_wait().is_ok_and(|s| s.is_none()) {
                                thread::sleep(Duration::from_millis(100));
                            }
                        });
                }
            }
        }
    }
}

#[cfg(windows)]
mod windows_pty {
    use super::*;
    use crate::platform::process::Job;
    use crate::terminal::input_queue::InputQueue;
    use std::collections::BTreeMap;
    use std::ffi::{OsStr, c_void};
    use std::os::windows::ffi::OsStrExt;
    use std::os::windows::io::AsRawHandle;
    use std::sync::{
        Condvar, Mutex,
        atomic::{AtomicBool, Ordering},
        mpsc::{Receiver, RecvTimeoutError, TryRecvError, sync_channel},
    };
    use std::thread::{self, JoinHandle};

    type Handle = *mut c_void;

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct Coord {
        x: i16,
        y: i16,
    }
    #[repr(C)]
    struct StartupInfoW {
        cb: u32,
        reserved: *mut u16,
        desktop: *mut u16,
        title: *mut u16,
        x: u32,
        y: u32,
        x_size: u32,
        y_size: u32,
        x_count: u32,
        y_count: u32,
        fill: u32,
        flags: u32,
        show: u16,
        reserved2: u16,
        reserved3: *mut u8,
        std_input: Handle,
        std_output: Handle,
        std_error: Handle,
    }
    #[repr(C)]
    struct StartupInfoExW {
        info: StartupInfoW,
        attributes: *mut c_void,
    }
    #[repr(C)]
    struct ProcessInformation {
        process: Handle,
        thread: Handle,
        process_id: u32,
        thread_id: u32,
    }

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn CreatePipe(
            read: *mut Handle,
            write: *mut Handle,
            attrs: *const c_void,
            size: u32,
        ) -> i32;
        fn CreatePseudoConsole(
            size: Coord,
            input: Handle,
            output: Handle,
            flags: u32,
            console: *mut Handle,
        ) -> i32;
        fn ResizePseudoConsole(console: Handle, size: Coord) -> i32;
        fn ClosePseudoConsole(console: Handle);
        fn TerminateProcess(process: Handle, code: u32) -> i32;
        fn CancelSynchronousIo(thread: Handle) -> i32;
        fn InitializeProcThreadAttributeList(
            list: *mut c_void,
            count: u32,
            flags: u32,
            size: *mut usize,
        ) -> i32;
        fn UpdateProcThreadAttribute(
            list: *mut c_void,
            flags: u32,
            attribute: usize,
            value: *const c_void,
            size: usize,
            previous: *mut c_void,
            returned: *mut usize,
        ) -> i32;
        fn DeleteProcThreadAttributeList(list: *mut c_void);
        fn CreateProcessW(
            application: *const u16,
            command_line: *mut u16,
            process_attrs: *const c_void,
            thread_attrs: *const c_void,
            inherit: i32,
            flags: u32,
            environment: *const c_void,
            directory: *const u16,
            startup: *const StartupInfoExW,
            info: *mut ProcessInformation,
        ) -> i32;
        fn ResumeThread(thread: Handle) -> u32;
        fn SetConsoleCtrlHandler(handler: Option<extern "system" fn(u32) -> i32>, add: i32) -> i32;
        fn ReadFile(
            file: Handle,
            buffer: *mut c_void,
            len: u32,
            read: *mut u32,
            overlapped: *mut c_void,
        ) -> i32;
        fn WriteFile(
            file: Handle,
            buffer: *const c_void,
            len: u32,
            written: *mut u32,
            overlapped: *mut c_void,
        ) -> i32;
        fn WaitForSingleObject(handle: Handle, ms: u32) -> u32;
        fn GetExitCodeProcess(process: Handle, code: *mut u32) -> i32;
        fn CloseHandle(handle: Handle) -> i32;
    }

    const PROC_THREAD_ATTRIBUTE_PSEUDOCONSOLE: usize = 0x0002_0016;
    const EXTENDED_STARTUPINFO_PRESENT: u32 = 0x0008_0000;
    const STARTF_USESTDHANDLES: u32 = 0x100;
    const INVALID_HANDLE: Handle = -1_isize as Handle;
    const CREATE_UNICODE_ENVIRONMENT: u32 = 0x0000_0400;
    const CREATE_SUSPENDED: u32 = 0x0000_0004;
    const WAIT_OBJECT_0: u32 = 0;
    const INFINITE: u32 = 0xFFFF_FFFF;

    /// An owned kernel handle that is closed on drop.
    struct Owned(Handle);
    // SAFETY: kernel handles may be used and closed from any thread.
    unsafe impl Send for Owned {}
    // SAFETY: all operations on them are thread-safe syscalls.
    unsafe impl Sync for Owned {}
    impl Drop for Owned {
        fn drop(&mut self) {
            if !self.0.is_null() {
                // SAFETY: the handle is owned and closed exactly once.
                unsafe { CloseHandle(self.0) };
            }
        }
    }

    /// Writes queued input to the console's pipe until the queue is stopped. A write blocks
    /// while the child does not read; closing the console breaks the pipe and ends it.
    fn write_queued(queue: &InputQueue, input: &Owned) {
        queue.drain(|chunk| {
            let mut n = 0u32;
            // SAFETY: chunk is readable for its length; the handle is open.
            let ok = unsafe {
                WriteFile(
                    input.0,
                    chunk.as_ptr().cast(),
                    chunk.len() as u32,
                    &mut n,
                    std::ptr::null_mut(),
                )
            };
            if ok == 0 {
                Err(io::Error::last_os_error())
            } else {
                Ok(n as usize)
            }
        });
    }

    /// The pseudo console, closed once: when the child exits, on drop, or on a failed spawn.
    struct Console(Mutex<usize>);
    impl Console {
        fn handle(&self) -> std::sync::MutexGuard<'_, usize> {
            self.0.lock().unwrap_or_else(|p| p.into_inner())
        }
        /// Ends the output pipe. It may wait for output to be read, so the lock is not held.
        fn close(&self) {
            let handle = std::mem::take(&mut *self.handle());
            if handle != 0 {
                // SAFETY: taken out of the lock, so it is closed exactly once.
                unsafe { ClosePseudoConsole(handle as Handle) };
            }
        }
    }
    impl Drop for Console {
        fn drop(&mut self) {
            self.close();
        }
    }

    fn wide(s: &OsStr) -> Vec<u16> {
        s.encode_wide().chain(std::iter::once(0)).collect()
    }

    fn environment(cmd: &PtyCommand) -> Vec<u16> {
        // Windows variable names are case-insensitive: key the map by upper case.
        let mut vars: BTreeMap<String, (String, String)> = BTreeMap::new();
        let mut put = |k: &str, v: &str| {
            vars.insert(k.to_uppercase(), (k.to_string(), v.to_string()));
        };
        if !cmd.env_clear {
            for (k, v) in std::env::vars_os() {
                put(&k.to_string_lossy(), &v.to_string_lossy());
            }
        }
        put("TERM", "xterm-256color");
        put("COLORTERM", "truecolor");
        for (k, v) in &cmd.env {
            put(k, v);
        }
        let mut block = Vec::new();
        for (k, v) in vars.values() {
            block.extend(format!("{k}={v}").encode_utf16());
            block.push(0);
        }
        block.push(0);
        block
    }

    fn coord(cols: usize, rows: usize) -> Coord {
        let cells = |n: usize| n.clamp(1, i16::MAX as usize) as i16;
        Coord {
            x: cells(cols),
            y: cells(rows),
        }
    }

    struct Shared {
        wake_pending: AtomicBool,
        waker: Option<PtyWaker>,
        exited: (Mutex<bool>, Condvar),
    }
    impl Shared {
        fn wake(&self) {
            if let Some(w) = &self.waker {
                w();
            }
        }
    }

    /// Windows pseudo-console (ConPTY) with the same API as the Unix PTY.
    ///
    /// The child runs in a kill-on-close job object, so [`signal_group`](Self::signal_group)
    /// with `Term` or `Kill` ends every descendant. `Int` writes Ctrl+C to the console input.
    pub struct ConPty {
        console: Arc<Console>,
        input: Arc<InputQueue>,
        writer: Option<JoinHandle<()>>,
        process: Arc<Owned>,
        job: Job,
        pid: u32,
        output: Option<Receiver<Vec<u8>>>,
        reader: Option<JoinHandle<()>>,
        shared: Arc<Shared>,
        exit: Option<PtyExit>,
        drained: bool,
    }
    // SAFETY: the pseudo console handle is only used through thread-safe syscalls.
    unsafe impl Send for ConPty {}

    impl ConPty {
        /// Upper bound of output this library buffers per PTY.
        pub const OUTPUT_QUEUE_BYTES: usize = OUTPUT_QUEUE_BYTES;

        /// Runs a program with the given size.
        ///
        /// # Errors
        /// Whatever creating the pseudo console or the process reports.
        pub fn spawn(program: &str, args: &[&str], cols: usize, rows: usize) -> io::Result<Self> {
            let cmd = PtyCommand::new(program)
                .args(args.iter().copied())
                .size(cols, rows);
            Self::spawn_command(&cmd, None)
        }

        /// Starts `cmd`; `waker` is called on output, end of output and exit.
        ///
        /// # Errors
        /// Whatever creating the pseudo console or the process reports.
        pub fn spawn_command(cmd: &PtyCommand, waker: Option<PtyWaker>) -> io::Result<Self> {
            let null = std::ptr::null_mut();
            let (mut in_read, mut in_write, mut out_read, mut out_write) = (null, null, null, null);
            // SAFETY: out-pointers are live locals; null attributes request defaults.
            unsafe {
                if CreatePipe(&mut in_read, &mut in_write, std::ptr::null(), 0) == 0 {
                    return Err(io::Error::last_os_error());
                }
            }
            let (in_read, input) = (Owned(in_read), Owned(in_write));
            // SAFETY: as above.
            unsafe {
                if CreatePipe(&mut out_read, &mut out_write, std::ptr::null(), 0) == 0 {
                    return Err(io::Error::last_os_error());
                }
            }
            let (out_read, out_write) = (Owned(out_read), Owned(out_write));
            let mut console: Handle = null;
            // SAFETY: both pipe ends are valid; the console handle is written on success.
            let hr = unsafe {
                CreatePseudoConsole(
                    coord(cmd.cols, cmd.rows),
                    in_read.0,
                    out_write.0,
                    0,
                    &mut console,
                )
            };
            if hr < 0 {
                return Err(io::Error::from_raw_os_error(hr));
            }
            // The console now owns its ends of the pipes.
            drop(in_read);
            drop(out_write);

            let spawned = Self::start_process(cmd, console);
            // Closes the console again if anything below fails.
            let console = Arc::new(Console(Mutex::new(console as usize)));
            let (process, pid, job) = spawned?;
            let process = Arc::new(process);

            let (send, recv) = sync_channel::<Vec<u8>>(QUEUE_CHUNKS);
            let shared = Arc::new(Shared {
                wake_pending: AtomicBool::new(false),
                waker,
                exited: (Mutex::new(false), Condvar::new()),
            });
            let reader_shared = shared.clone();
            let read_handle = out_read;
            let reader = thread::Builder::new()
                .name("conpty-reader".into())
                .spawn(move || {
                    let read_handle = read_handle;
                    let mut buf = vec![0u8; READ_CHUNK];
                    loop {
                        let mut n = 0u32;
                        // SAFETY: buf is writable for its length; the handle is open.
                        let ok = unsafe {
                            ReadFile(
                                read_handle.0,
                                buf.as_mut_ptr().cast(),
                                buf.len() as u32,
                                &mut n,
                                std::ptr::null_mut(),
                            )
                        };
                        if ok == 0 || n == 0 {
                            break;
                        }
                        // Blocks while the queue is full: backpressure.
                        if send.send(buf[..n as usize].to_vec()).is_err() {
                            break;
                        }
                        if !reader_shared.wake_pending.swap(true, Ordering::AcqRel) {
                            reader_shared.wake();
                        }
                    }
                    drop(send);
                    reader_shared.wake();
                })?;

            let watch_shared = shared.clone();
            let watch_process = process.clone();
            let watch_console = console.clone();
            thread::Builder::new()
                .name("conpty-exit".into())
                .spawn(move || {
                    // SAFETY: the shared handle stays open while this thread holds it.
                    unsafe { WaitForSingleObject(watch_process.0, INFINITE) };
                    let (lock, cv) = &watch_shared.exited;
                    *lock.lock().unwrap_or_else(|p| p.into_inner()) = true;
                    cv.notify_all();
                    watch_shared.wake();
                    // The output pipe stays open until the console is closed.
                    watch_console.close();
                })?;
            // Last, so no failure above can leave it waiting on a queue nobody stops.
            let queue = Arc::new(InputQueue::default());
            let writer_queue = queue.clone();
            let writer = thread::Builder::new()
                .name("conpty-writer".into())
                .spawn(move || {
                    // Moved whole: the writer owns and closes the handle.
                    let input = input;
                    write_queued(&writer_queue, &input);
                })?;
            Ok(Self {
                console,
                input: queue,
                writer: Some(writer),
                process,
                job,
                pid,
                output: Some(recv),
                reader: Some(reader),
                shared,
                exit: None,
                drained: false,
            })
        }

        fn start_process(cmd: &PtyCommand, console: Handle) -> io::Result<(Owned, u32, Job)> {
            // Refused before anything is allocated.
            // Never the first `cmd.exe` of some folder: the system's own.
            let root = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into());
            let line = command_line(cmd, &format!(r"{root}\System32\cmd.exe"))?;
            let mut size = 0usize;
            // SAFETY: the first call only reports the required size.
            unsafe { InitializeProcThreadAttributeList(std::ptr::null_mut(), 1, 0, &mut size) };
            let mut list = vec![0u8; size];
            let list_ptr = list.as_mut_ptr().cast::<c_void>();
            // SAFETY: list has exactly the size reported above.
            if unsafe { InitializeProcThreadAttributeList(list_ptr, 1, 0, &mut size) } == 0 {
                return Err(io::Error::last_os_error());
            }
            // SAFETY: the console handle is passed by value as documented.
            let updated = unsafe {
                UpdateProcThreadAttribute(
                    list_ptr,
                    0,
                    PROC_THREAD_ATTRIBUTE_PSEUDOCONSOLE,
                    console,
                    std::mem::size_of::<Handle>(),
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                )
            };
            if updated == 0 {
                let e = io::Error::last_os_error();
                // SAFETY: initialised above.
                unsafe { DeleteProcThreadAttributeList(list_ptr) };
                return Err(e);
            }
            let mut line = wide(OsStr::new(&line));
            let env = environment(cmd);
            let dir = cmd.cwd.as_ref().map(|d| wide(d.as_os_str()));
            // SAFETY: all-zero is a valid StartupInfoW (null pointers, zero numbers).
            let mut startup: StartupInfoExW = unsafe { std::mem::zeroed() };
            startup.info.cb = std::mem::size_of::<StartupInfoExW>() as u32;
            // Without this the child takes over where our own input and output lead, a file or
            // another console, instead of its terminal.
            startup.info.flags = STARTF_USESTDHANDLES;
            (startup.info.std_input, startup.info.std_output) = (INVALID_HANDLE, INVALID_HANDLE);
            startup.info.std_error = INVALID_HANDLE;
            startup.attributes = list_ptr;
            // SAFETY: all-zero is a valid ProcessInformation.
            let mut info: ProcessInformation = unsafe { std::mem::zeroed() };
            let job = Job::new()?;
            // A host started in a process group of its own, as `platform::daemon` does, ignores
            // Ctrl+C, and so would every program in the terminal: they inherit it.
            // SAFETY: no handler and 0 is the documented way to take Ctrl+C again.
            unsafe { SetConsoleCtrlHandler(None, 0) };
            // SAFETY: every pointer refers to a live, correctly laid out buffer.
            let ok = unsafe {
                CreateProcessW(
                    std::ptr::null(),
                    line.as_mut_ptr(),
                    std::ptr::null(),
                    std::ptr::null(),
                    0,
                    EXTENDED_STARTUPINFO_PRESENT | CREATE_UNICODE_ENVIRONMENT | CREATE_SUSPENDED,
                    env.as_ptr().cast(),
                    dir.as_ref().map_or(std::ptr::null(), |d| d.as_ptr()),
                    &startup,
                    &mut info,
                )
            };
            let error = (ok == 0).then(io::Error::last_os_error);
            // SAFETY: initialised above.
            unsafe { DeleteProcThreadAttributeList(list_ptr) };
            if let Some(e) = error {
                return Err(e);
            }
            let process = Owned(info.process);
            let thread = Owned(info.thread);
            // Assign before resuming so no descendant can start outside the job.
            if let Err(e) = job.assign(process.0) {
                // It is not in the job, so end it directly rather than leave it suspended.
                // SAFETY: valid process handle.
                unsafe { TerminateProcess(process.0, 1) };
                return Err(e);
            }
            // SAFETY: valid suspended thread handle.
            unsafe { ResumeThread(thread.0) };
            Ok((process, info.process_id, job))
        }

        /// Process id of the child.
        #[must_use]
        pub fn pid(&self) -> u32 {
            self.pid
        }

        /// Signals the child's whole job: `Term` and `Kill` terminate every process in it,
        /// `Int` sends Ctrl+C through the console input.
        ///
        /// # Errors
        /// The OS error from the underlying call.
        pub fn signal_group(&self, signal: PtySignal) -> io::Result<()> {
            match signal {
                PtySignal::Int => self.write_input(&[3]),
                PtySignal::Term | PtySignal::Kill => self.job.terminate(),
            }
        }

        /// The processes of the child's job, itself included while it runs. Whatever it starts
        /// is in there and cannot leave.
        ///
        /// # Errors
        /// The OS error from the underlying call.
        pub fn group_members(&self) -> io::Result<Vec<u32>> {
            self.job.members()
        }

        /// Queues input for the writer thread; the pipe can only be written by blocking.
        fn write_input(&self, bytes: &[u8]) -> io::Result<()> {
            self.input
                .push(bytes, |_| Err(io::ErrorKind::WouldBlock.into()))
        }

        /// The child's exit status once it has exited, else `None`.
        pub fn exit_status(&mut self) -> Option<PtyExit> {
            if self.exit.is_none() {
                let mut code = 0u32;
                // SAFETY: valid process handle and out-pointer.
                // 259 is both a legal exit code and "still running", so wait first.
                if unsafe { WaitForSingleObject(self.process.0, 0) } != WAIT_OBJECT_0
                    || unsafe { GetExitCodeProcess(self.process.0, &mut code) } == 0
                {
                    return None;
                }
                self.exit = Some(PtyExit {
                    code: Some(code as i32),
                    signal: None,
                });
            }
            self.exit
        }

        /// Waits up to `timeout` for the child to exit, without polling.
        pub fn wait_exit(&mut self, timeout: Duration) -> Option<PtyExit> {
            let ms = timeout.as_millis().min(u128::from(INFINITE - 1)) as u32;
            // SAFETY: valid process handle.
            let r = unsafe { WaitForSingleObject(self.process.0, ms) };
            if r == WAIT_OBJECT_0 {
                return self.exit_status();
            }
            None
        }

        /// Whether the output stream ended and everything queued has been read.
        #[must_use]
        pub fn output_closed(&self) -> bool {
            self.drained
        }

        /// Like [`Pty::try_read`] but first waits up to `timeout` for output.
        pub fn wait_output(&mut self, timeout: Duration) -> Vec<u8> {
            self.shared.wake_pending.store(false, Ordering::Release);
            let mut out = Vec::new();
            let Some(rx) = &self.output else {
                return out;
            };
            match rx.recv_timeout(timeout) {
                Ok(chunk) => out.extend(chunk),
                Err(RecvTimeoutError::Timeout) => return out,
                Err(RecvTimeoutError::Disconnected) => {
                    self.drained = true;
                    return out;
                }
            }
            self.drain_into(&mut out);
            out
        }

        fn drain_into(&mut self, out: &mut Vec<u8>) {
            let Some(rx) = &self.output else {
                return;
            };
            for _ in 0..QUEUE_CHUNKS * 2 {
                match rx.try_recv() {
                    Ok(chunk) => out.extend(chunk),
                    Err(TryRecvError::Empty) => return,
                    Err(TryRecvError::Disconnected) => {
                        self.drained = true;
                        return;
                    }
                }
            }
            self.shared.wake_pending.store(true, Ordering::Release);
            self.shared.wake();
        }
    }

    impl Pty for ConPty {
        fn try_read(&mut self) -> Vec<u8> {
            self.shared.wake_pending.store(false, Ordering::Release);
            let mut out = Vec::new();
            self.drain_into(&mut out);
            out
        }
        fn write_all(&mut self, bytes: &[u8]) -> io::Result<()> {
            self.write_input(bytes)
        }
        fn resize(&mut self, cols: usize, rows: usize) -> io::Result<()> {
            let console = self.console.handle();
            if *console == 0 {
                return Ok(()); // The child has exited.
            }
            // SAFETY: the console stays open while the lock is held.
            let hr = unsafe { ResizePseudoConsole(*console as Handle, coord(cols, rows)) };
            if hr < 0 {
                Err(io::Error::from_raw_os_error(hr))
            } else {
                Ok(())
            }
        }
        fn is_alive(&mut self) -> bool {
            self.exit_status().is_none()
        }
        fn needs_poll(&mut self) -> bool {
            self.shared.waker.is_none()
                && (self.is_alive()
                    || !self.drained && self.reader.as_ref().is_some_and(|t| !t.is_finished()))
        }
    }

    impl Drop for ConPty {
        fn drop(&mut self) {
            self.output.take(); // unblocks a reader stalled on a full queue
            let _ = self.job.terminate();
            // ClosePseudoConsole can wait for pending output on older Windows builds, so
            // never do it on the caller's thread. Closing ends the reader's pipe.
            let console = self.console.clone();
            let reader = self.reader.take();
            let writer = self.writer.take();
            self.input.stop();
            let _ = thread::Builder::new()
                .name("conpty-close".into())
                .spawn(move || {
                    console.close();
                    if let Some(r) = reader {
                        let _ = r.join();
                    }
                    if let Some(w) = writer {
                        // Closing the console breaks the input pipe. Cancel as well, in
                        // case a blocked write outlives it.
                        while !w.is_finished() {
                            // SAFETY: the join handle keeps the thread handle valid.
                            unsafe { CancelSynchronousIo(w.as_raw_handle()) };
                            thread::sleep(Duration::from_millis(10));
                        }
                        let _ = w.join();
                    }
                });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn command_lines_pass_every_argument_on_as_it_is() {
        let line = |program: &str, args: &[&str]| {
            command_line(&PtyCommand::new(program).args(args.iter().copied()), "cmd").ok()
        };
        let batch = |rest: &str| Some(format!("cmd /e:ON /v:OFF /d /c \"{rest}\""));
        for (program, args, expected) in [
            ("a.exe", vec!["b", ""], Some("a.exe b \"\"".to_owned())),
            (
                "a.exe",
                vec!["\"&calc"],
                Some("a.exe \"\\\"&calc\"".to_owned()),
            ),
            ("a.cmd", vec!["-x", "b c"], batch("\"a.cmd\" -x \"b c\"")),
            ("a.cmd", vec!["\"&calc"], batch("\"a.cmd\" \"\"\"&calc\"")),
            ("A.BAT. ", vec!["x|y"], batch("\"A.BAT. \" \"x|y\"")),
            (
                "a.bat",
                vec!["%PATH%"],
                batch("\"a.bat\" \"%%cd:~,%PATH%%cd:~,%\""),
            ),
            (
                r"C:\p q\a.cmd",
                vec![r"d\"],
                batch("\"C:\\p q\\a.cmd\" \"d\\\\\""),
            ),
            ("a.cmd", vec!["x\ny"], None),
            (r"C:\%x%\a.cmd", vec![], None),
            ("a.exe", vec!["x\0y"], None),
            ("a\0.exe", vec![], None),
        ] {
            assert_eq!(line(program, &args), expected, "{program} {args:?}");
        }
        let shell = PtyCommand::new("cmd.exe")
            .args(["/d", "/s", "/c"])
            .raw_tail("\"\"C:\\p q\\npm.cmd\" run dev\"");
        assert_eq!(
            command_line(&shell, "cmd").ok().as_deref(),
            Some("cmd.exe /d /s /c \"\"C:\\p q\\npm.cmd\" run dev\"")
        );
    }

    #[test]
    fn debug_output_names_but_does_not_print_secrets() {
        let cmd = PtyCommand::new("tool")
            .args(["--token=s3cret"])
            .env("API_KEY", "s3cret");
        let text = format!("{cmd:?}");
        assert!(
            text.contains("API_KEY") && !text.contains("s3cret"),
            "{text}"
        );
    }
}
