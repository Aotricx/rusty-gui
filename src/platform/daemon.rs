//! Detached daemons: processes that outlive the application that started them, and a way
//! to find and talk to them again after the application restarted or updated.
//!
//! # Starting
//! [`DaemonDir::spawn`] starts a program fully detached:
//!
//! * Unix: its own session (`setsid`), stdin from the null device, stdout and stderr into
//!   the optional log file, and **no inherited descriptors except the ones chosen** with
//!   `DaemonCommand::inherit` (they appear as fds 3, 4, ... in order). On macOS the child
//!   is spawned with `posix_spawn` using `POSIX_SPAWN_SETSID`, `POSIX_SPAWN_CLOEXEC_DEFAULT`
//!   and the responsibility *disclaim* attribute, so the system attributes it (privacy
//!   prompts, activity) to itself instead of to the launching application, and quitting or
//!   replacing the application does not touch it.
//! * Windows: `DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP`, breaking away from the
//!   application's job object when the job allows it. The application's own input and output
//!   stay with it, so whoever reads them sees their end.
//!
//! The application's own reaper thread waits for the child while the application runs, so
//! an exited daemon never lingers as a zombie; after the application quits the daemon is
//! adopted by the system.
//!
//! # Finding and talking
//! Each daemon has a record file `<dir>/<name>.json` holding its pid, its start time, a random token and
//! the endpoint it listens on. The token is also placed in the daemon's environment
//! (`RUSTY_GUI_DAEMON_TOKEN`), so [`DaemonDir::find`] proves the pid still is *that* daemon
//! through the [process table](super::proctable) and never a recycled pid (on Windows,
//! where environments are not readable, it checks the pid and executable name).
//!
//! The daemon itself decides how it listens (a Unix socket, a loopback TCP port) and calls
//! [`publish_endpoint`] once it does. [`DaemonDir::spawn`] returns when the daemon has
//! published, or after the timeout with [`DaemonRecord::endpoint`] still `None`; no polling
//! of the process table is involved. Early abnormal exit fails the launch immediately. [`DaemonDir::connect`] then opens a [`DaemonStream`].

mod runtime;
pub use runtime::DaemonRuntime;

use super::events::{json_parse, json_string};
use crate::crypto::{OsRandom, SecureRandom};
use crate::ipc::json::JsonValue;
use std::fs;
use std::io::{self, Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::Duration;

/// Environment variable holding the path of the daemon's record file.
pub const RECORD_ENV: &str = "RUSTY_GUI_DAEMON_RECORD";
/// Environment variable holding the daemon's token (the marker [`DaemonDir::find`] reads).
pub const TOKEN_ENV: &str = "RUSTY_GUI_DAEMON_TOKEN";
/// Environment variable holding the loopback address on which the starter waits for
/// [`publish_endpoint`].
const READY_ENV: &str = "RUSTY_GUI_DAEMON_READY";

/// Where a daemon listens.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Endpoint {
    /// A Unix domain socket path.
    #[cfg(unix)]
    Unix(PathBuf),
    /// A TCP address (use loopback).
    Tcp(SocketAddr),
}

impl Endpoint {
    fn encode(&self) -> String {
        match self {
            #[cfg(unix)]
            Self::Unix(p) => format!("unix:{}", p.display()),
            Self::Tcp(a) => format!("tcp:{a}"),
        }
    }
    fn decode(s: &str) -> Option<Self> {
        #[cfg(unix)]
        if let Some(p) = s.strip_prefix("unix:") {
            return Some(Self::Unix(PathBuf::from(p)));
        }
        Some(Self::Tcp(s.strip_prefix("tcp:")?.parse().ok()?))
    }
}

/// A connection to a daemon.
#[derive(Debug)]
pub enum DaemonStream {
    /// Unix domain socket.
    #[cfg(unix)]
    Unix(std::os::unix::net::UnixStream),
    /// TCP socket.
    Tcp(TcpStream),
}

impl Read for DaemonStream {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        match self {
            #[cfg(unix)]
            Self::Unix(s) => s.read(buf),
            Self::Tcp(s) => s.read(buf),
        }
    }
}
impl Write for DaemonStream {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        match self {
            #[cfg(unix)]
            Self::Unix(s) => s.write(buf),
            Self::Tcp(s) => s.write(buf),
        }
    }
    fn flush(&mut self) -> io::Result<()> {
        match self {
            #[cfg(unix)]
            Self::Unix(s) => s.flush(),
            Self::Tcp(s) => s.flush(),
        }
    }
}

/// What to run as a daemon.
#[derive(Debug)]
pub struct DaemonCommand {
    /// Program to run (resolved through `PATH` on Unix).
    pub program: String,
    /// Arguments.
    pub args: Vec<String>,
    /// Working directory; the current one when `None`.
    pub cwd: Option<PathBuf>,
    /// Environment variables to set.
    pub env: Vec<(String, String)>,
    /// Start from an empty environment instead of inheriting this process's.
    pub env_clear: bool,
    /// File that receives stdout and stderr (appended); the null device when `None`.
    pub log: Option<PathBuf>,
    /// Descriptors the daemon inherits as fds 3, 4, ... (Unix).
    #[cfg(unix)]
    pub inherit: Vec<std::os::fd::OwnedFd>,
}

impl DaemonCommand {
    /// A command for `program` with no arguments.
    #[must_use]
    pub fn new(program: impl Into<String>) -> Self {
        Self {
            program: program.into(),
            args: Vec::new(),
            cwd: None,
            env: Vec::new(),
            env_clear: false,
            log: None,
            #[cfg(unix)]
            inherit: Vec::new(),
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
    /// Sends stdout and stderr to `path`.
    #[must_use]
    pub fn log(mut self, path: impl Into<PathBuf>) -> Self {
        self.log = Some(path.into());
        self
    }
    /// Lets the daemon inherit `fd` as the next descriptor from 3 upward.
    #[cfg(unix)]
    #[must_use]
    pub fn inherit(mut self, fd: std::os::fd::OwnedFd) -> Self {
        self.inherit.push(fd);
        self
    }
}

/// A started daemon as stored in its record file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DaemonRecord {
    /// Name it was started under.
    pub name: String,
    /// Process id (also its process group id on Unix).
    pub pid: u32,
    /// When the process started, in milliseconds since the Unix epoch (see
    /// [`ProcessInfo::start_time_ms`](super::proctable::ProcessInfo::start_time_ms)), read
    /// right after it was spawned. With the pid it identifies one process for good, on
    /// Windows too, where the environment token cannot be read. `None` for a record written
    /// before this field existed or when the platform cannot tell.
    pub started: Option<u64>,
    /// Random identity token, also in the daemon's environment.
    pub token: String,
    /// Where it listens, once it has published.
    pub endpoint: Option<Endpoint>,
}

impl DaemonRecord {
    fn encode(&self) -> String {
        let mut fields = vec![
            ("name".into(), JsonValue::String(self.name.clone())),
            ("pid".into(), JsonValue::Number(f64::from(self.pid))),
            ("token".into(), JsonValue::String(self.token.clone())),
        ];
        if let Some(started) = self.started {
            fields.push(("started".into(), JsonValue::Number(started as f64)));
        }
        if let Some(e) = &self.endpoint {
            fields.push(("endpoint".into(), JsonValue::String(e.encode())));
        }
        json_string(&JsonValue::Object(fields))
    }
    fn decode(text: &str) -> Option<Self> {
        let v = json_parse(text)?;
        Some(Self {
            name: v.get("name")?.as_str()?.to_string(),
            pid: u32::try_from(v.get("pid")?.as_i64()?).ok()?,
            started: v
                .get("started")
                .and_then(JsonValue::as_i64)
                .and_then(|t| u64::try_from(t).ok()),
            token: v.get("token")?.as_str()?.to_string(),
            endpoint: v
                .get("endpoint")
                .and_then(JsonValue::as_str)
                .and_then(Endpoint::decode),
        })
    }
}

fn valid_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 64
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
        && !name.starts_with('.')
}

fn invalid(msg: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, msg)
}

/// Writes `record` to `path` atomically, readable by this user only.
fn write_record(path: &Path, record: &DaemonRecord) -> io::Result<()> {
    let tmp = path.with_extension(format!("tmp{}", std::process::id()));
    {
        let mut options = fs::OpenOptions::new();
        options.write(true).create(true).truncate(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
        options.open(&tmp)?.write_all(record.encode().as_bytes())?;
    }
    fs::rename(&tmp, path)
}

/// Called by a daemon once it listens: stores `endpoint` in its record and tells the
/// process that started it. A daemon not started through [`DaemonDir::spawn`] gets
/// `NotFound`.
///
/// # Errors
/// `NotFound` outside a daemon, otherwise the I/O error updating the record.
pub fn publish_endpoint(endpoint: &Endpoint) -> io::Result<()> {
    let path = std::env::var_os(RECORD_ENV)
        .map(PathBuf::from)
        .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "not running as a daemon"))?;
    let mut record = DaemonRecord::decode(&fs::read_to_string(&path)?)
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "unreadable daemon record"))?;
    record.endpoint = Some(endpoint.clone());
    write_record(&path, &record)?;
    if let Some(addr) = std::env::var(READY_ENV)
        .ok()
        .and_then(|a| a.parse::<SocketAddr>().ok())
    {
        // The starter may have given up waiting; that is not an error here.
        let _ = TcpStream::connect_timeout(&addr, Duration::from_secs(2));
    }
    Ok(())
}

/// A directory of daemon records.
#[derive(Debug, Clone)]
pub struct DaemonDir {
    dir: PathBuf,
}

impl DaemonDir {
    /// Uses `dir`, creating it (private to this user) when needed.
    ///
    /// # Errors
    /// The I/O error creating the directory.
    pub fn new(dir: impl Into<PathBuf>) -> io::Result<Self> {
        let dir = dir.into();
        fs::create_dir_all(&dir)?;
        #[cfg(unix)]
        fs::set_permissions(&dir, std::os::unix::fs::PermissionsExt::from_mode(0o700))?;
        Ok(Self { dir })
    }

    fn path(&self, name: &str) -> io::Result<PathBuf> {
        if !valid_name(name) {
            return Err(invalid(
                "daemon names use letters, digits, '-', '_' and '.'",
            ));
        }
        Ok(self.dir.join(format!("{name}.json")))
    }

    /// Starts `command` detached under `name` and waits up to `ready_timeout` for it to
    /// call [`publish_endpoint`].
    ///
    /// # Errors
    /// `AlreadyExists` when a live daemon of that name exists, `InvalidInput` for a bad
    /// name, otherwise the error from spawning or storing the record.
    pub fn spawn(
        &self,
        name: &str,
        mut command: DaemonCommand,
        ready_timeout: Duration,
    ) -> io::Result<DaemonRecord> {
        let path = self.path(name)?;
        if self.find(name)?.is_some() {
            return Err(io::Error::new(
                io::ErrorKind::AlreadyExists,
                "a daemon of that name is running",
            ));
        }
        let mut raw = [0u8; 16];
        OsRandom
            .fill(&mut raw)
            .map_err(|_| io::Error::other("secure random source unavailable"))?;
        let token: String = raw.iter().map(|b| format!("{b:02x}")).collect();

        let ready = TcpListener::bind(("127.0.0.1", 0))?;
        ready.set_nonblocking(true)?;
        command
            .env
            .push((RECORD_ENV.into(), path.display().to_string()));
        command.env.push((TOKEN_ENV.into(), token.clone()));
        command
            .env
            .push((READY_ENV.into(), ready.local_addr()?.to_string()));

        // The record exists (without a pid) before the daemon can publish into it.
        let mut record = DaemonRecord {
            name: name.to_string(),
            pid: 0,
            started: None,
            token,
            endpoint: None,
        };
        write_record(&path, &record)?;
        let (tx, rx) = mpsc::channel();
        let pid = match sys::spawn(command, tx) {
            Ok(pid) => pid,
            Err(e) => {
                let _ = fs::remove_file(&path);
                return Err(e);
            }
        };
        record.pid = pid;
        record.started = super::proctable::list(None).ok().and_then(|all| {
            all.iter()
                .find(|p| p.pid == pid)
                .and_then(|p| p.start_time_ms)
        });
        // Keep the listener scoped to this launch. A failed exec or a timeout
        // must not strand a thread in accept(). The existing child reaper
        // wakes us immediately if the loader exits without publishing.
        let start = std::time::Instant::now();
        loop {
            match ready.accept() {
                Ok(_) => break,
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => {}
                Err(e) => return Err(e),
            }
            let remaining = ready_timeout.saturating_sub(start.elapsed());
            if remaining.is_zero() {
                break;
            }
            match rx.recv_timeout(remaining.min(Duration::from_millis(10))) {
                Ok(status) if status.success() => break,
                Ok(status) => {
                    let _ = fs::remove_file(&path);
                    return Err(io::Error::other(format!(
                        "daemon exited before readiness ({status})"
                    )));
                }
                Err(mpsc::RecvTimeoutError::Timeout) => {}
                Err(mpsc::RecvTimeoutError::Disconnected) => {
                    return Err(io::Error::other("daemon reaper unavailable"));
                }
            }
        }
        record.endpoint = fs::read_to_string(&path)
            .ok()
            .and_then(|t| DaemonRecord::decode(&t))
            .filter(|r| r.token == record.token)
            .and_then(|r| r.endpoint);
        write_record(&path, &record)?;
        Ok(record)
    }

    /// The live daemon called `name`, or `None`. A record whose process is gone (or whose
    /// pid now belongs to something else) is deleted.
    ///
    /// # Errors
    /// `InvalidInput` for a bad name, otherwise the I/O error reading the record.
    pub fn find(&self, name: &str) -> io::Result<Option<DaemonRecord>> {
        let path = self.path(name)?;
        let text = match fs::read_to_string(&path) {
            Ok(t) => t,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(e),
        };
        let Some(record) = DaemonRecord::decode(&text).filter(|r| r.pid > 1) else {
            // A record without a pid belongs to a spawn in progress or one that failed.
            return Ok(None);
        };
        if is_that_daemon(&record) {
            Ok(Some(record))
        } else {
            let _ = fs::remove_file(&path);
            Ok(None)
        }
    }

    /// Connects to the daemon called `name`.
    ///
    /// # Errors
    /// `NotFound` when it is not running, `NotConnected` when it has not published an
    /// endpoint, otherwise the connection error.
    pub fn connect(&self, name: &str) -> io::Result<DaemonStream> {
        let record = self
            .find(name)?
            .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "no such daemon"))?;
        match record.endpoint {
            #[cfg(unix)]
            Some(Endpoint::Unix(p)) => Ok(DaemonStream::Unix(
                std::os::unix::net::UnixStream::connect(p)?,
            )),
            Some(Endpoint::Tcp(a)) => Ok(DaemonStream::Tcp(TcpStream::connect_timeout(
                &a,
                Duration::from_secs(5),
            )?)),
            None => Err(io::Error::new(
                io::ErrorKind::NotConnected,
                "the daemon has not published an endpoint",
            )),
        }
    }
}

#[cfg(unix)]
fn is_that_daemon(record: &DaemonRecord) -> bool {
    use super::proctable::{Marker, list};
    list(Some(TOKEN_ENV)).is_ok_and(|all| {
        all.iter().any(|p| {
            p.pid == record.pid
                && matches!(&p.marker, Marker::Value(v) if *v == record.token)
                && same_start(record, p.start_time_ms)
        })
    })
}

#[cfg(windows)]
fn is_that_daemon(record: &DaemonRecord) -> bool {
    // Environments are not readable on Windows: the pid must exist and not be a zombie
    // of an older run (record files are removed whenever `find` sees the pid missing).
    super::proctable::list(None).is_ok_and(|all| {
        all.iter()
            .any(|p| p.pid == record.pid && same_start(record, p.start_time_ms))
    })
}

/// Whether the process that now has the record's pid started when the record says. A
/// record without a start time, or a platform that cannot tell, matches on the pid (and on
/// Unix the token) alone.
fn same_start(record: &DaemonRecord, now: Option<u64>) -> bool {
    match (record.started, now) {
        (Some(then), Some(now)) => then == now,
        _ => true,
    }
}

#[cfg(unix)]
use unix_spawn as sys;
#[cfg(windows)]
use windows_spawn as sys;

#[cfg(unix)]
mod unix_spawn {
    use super::*;
    use std::ffi::c_int;
    use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};

    unsafe extern "C" {
        fn fcntl(fd: c_int, cmd: c_int, ...) -> c_int;
        #[cfg(not(target_vendor = "apple"))]
        fn getdtablesize() -> c_int;
        #[cfg(target_vendor = "apple")]
        fn waitpid(pid: c_int, status: *mut c_int, options: c_int) -> c_int;
    }
    const F_DUPFD_CLOEXEC: c_int = if cfg!(target_vendor = "apple") {
        67
    } else {
        1030
    };

    /// Moves the chosen descriptors to numbers at or above `floor` (close-on-exec), so
    /// that assigning them to 3.. cannot overwrite one another.
    fn lift(fds: &[OwnedFd], floor: usize) -> io::Result<Vec<OwnedFd>> {
        fds.iter()
            .map(|fd| {
                // SAFETY: duplicating a live descriptor; the result is owned below.
                let high = unsafe { fcntl(fd.as_raw_fd(), F_DUPFD_CLOEXEC, floor as c_int) };
                if high < 0 {
                    return Err(io::Error::last_os_error());
                }
                // SAFETY: a successful F_DUPFD_CLOEXEC returned a fresh descriptor.
                Ok(unsafe { OwnedFd::from_raw_fd(high) })
            })
            .collect()
    }

    #[cfg(not(target_vendor = "apple"))]
    fn open_log(command: &DaemonCommand) -> io::Result<fs::File> {
        match &command.log {
            Some(p) => fs::OpenOptions::new().create(true).append(true).open(p),
            None => fs::OpenOptions::new().write(true).open("/dev/null"),
        }
    }

    /// Waits for the child on its own thread so it never lingers as a zombie while the
    /// application runs.
    #[cfg(target_vendor = "apple")]
    fn reap(pid: i32, exit: mpsc::Sender<std::process::ExitStatus>) {
        let _ = std::thread::Builder::new()
            .name("daemon-reaper".into())
            .spawn(move || {
                let mut status = 0;
                // SAFETY: waiting on our own child.
                while unsafe { waitpid(pid, &mut status, 0) } < 0
                    && io::Error::last_os_error().kind() == io::ErrorKind::Interrupted
                {
                }
                use std::os::unix::process::ExitStatusExt;
                let _ = exit.send(std::process::ExitStatus::from_raw(status));
            });
    }

    #[cfg(not(target_vendor = "apple"))]
    pub(super) fn spawn(
        command: DaemonCommand,
        exit: mpsc::Sender<std::process::ExitStatus>,
    ) -> io::Result<u32> {
        use std::os::unix::process::CommandExt;
        use std::process::{Command, Stdio};
        unsafe extern "C" {
            fn dup2(old: c_int, new: c_int) -> c_int;
            fn close(fd: c_int) -> c_int;
            fn setsid() -> c_int;
        }
        let count = command.inherit.len();
        let high = lift(&command.inherit, 3 + count)?;
        // SAFETY: a question without arguments.
        let limit = unsafe { getdtablesize() }.clamp(64, 65536);
        let sources: Vec<std::os::fd::RawFd> = high.iter().map(AsRawFd::as_raw_fd).collect();
        let mut cmd = Command::new(&command.program);
        cmd.args(&command.args);
        if command.env_clear {
            cmd.env_clear();
        }
        cmd.envs(command.env.iter().map(|(k, v)| (k, v)));
        if let Some(dir) = &command.cwd {
            cmd.current_dir(dir);
        }
        let log = open_log(&command)?;
        cmd.stdin(Stdio::null())
            .stdout(log.try_clone()?)
            .stderr(log);
        // SAFETY: only async-signal-safe calls (setsid, dup2, close) on plain integers.
        unsafe {
            cmd.pre_exec(move || {
                if setsid() < 0 {
                    return Err(io::Error::last_os_error());
                }
                for (i, &src) in sources.iter().enumerate() {
                    if dup2(src, 3 + i as c_int) < 0 {
                        return Err(io::Error::last_os_error());
                    }
                }
                for fd in (3 + sources.len() as c_int)..limit {
                    close(fd);
                }
                Ok(())
            });
        }
        let child = cmd.spawn()?;
        drop(cmd);
        drop(high);
        let pid = child.id();
        // Rust's `Child` would reap on `wait`; keep it alive on the reaper thread.
        let _ = std::thread::Builder::new()
            .name("daemon-reaper".into())
            .spawn(move || {
                let mut child = child;
                if let Ok(status) = child.wait() {
                    let _ = exit.send(status);
                }
            });
        Ok(pid)
    }

    #[cfg(target_vendor = "apple")]
    pub(super) fn spawn(
        command: DaemonCommand,
        exit: mpsc::Sender<std::process::ExitStatus>,
    ) -> io::Result<u32> {
        use std::ffi::{CString, c_char, c_void};
        use std::os::unix::ffi::OsStrExt;
        type Attr = *mut c_void;
        type Actions = *mut c_void;
        unsafe extern "C" {
            fn posix_spawnattr_init(attr: *mut Attr) -> c_int;
            fn posix_spawnattr_destroy(attr: *mut Attr) -> c_int;
            fn posix_spawnattr_setflags(attr: *mut Attr, flags: i16) -> c_int;
            fn posix_spawn_file_actions_init(actions: *mut Actions) -> c_int;
            fn posix_spawn_file_actions_destroy(actions: *mut Actions) -> c_int;
            fn posix_spawn_file_actions_adddup2(
                actions: *mut Actions,
                fd: c_int,
                to: c_int,
            ) -> c_int;
            fn posix_spawn_file_actions_addopen(
                actions: *mut Actions,
                fd: c_int,
                path: *const c_char,
                flags: c_int,
                mode: u16,
            ) -> c_int;
            fn posix_spawn_file_actions_addchdir_np(
                actions: *mut Actions,
                path: *const c_char,
            ) -> c_int;
            fn posix_spawnp(
                pid: *mut c_int,
                file: *const c_char,
                actions: *const Actions,
                attr: *const Attr,
                argv: *const *mut c_char,
                envp: *const *mut c_char,
            ) -> c_int;
            fn dlsym(handle: *mut c_void, symbol: *const c_char) -> *mut c_void;
        }
        const POSIX_SPAWN_SETSID: i16 = 0x0400;
        const POSIX_SPAWN_CLOEXEC_DEFAULT: i16 = 0x4000;
        const RTLD_DEFAULT: *mut c_void = -2isize as *mut c_void;
        const O_RDONLY: c_int = 0;
        const O_WRONLY: c_int = 1;
        const O_APPEND: c_int = 8;
        const O_CREAT: c_int = 0x200;

        let cstr = |s: &std::ffi::OsStr| {
            CString::new(s.as_bytes()).map_err(|_| invalid("embedded NUL in a spawn argument"))
        };
        let program = cstr(command.program.as_ref())?;
        let mut argv = vec![program.clone()];
        for a in &command.args {
            argv.push(cstr(a.as_ref())?);
        }
        // Environment: inherited (unless cleared) with the overrides applied last.
        let mut vars: Vec<(Vec<u8>, Vec<u8>)> = Vec::new();
        if !command.env_clear {
            for (k, v) in std::env::vars_os() {
                vars.push((k.as_bytes().to_vec(), v.as_bytes().to_vec()));
            }
        }
        for (k, v) in &command.env {
            vars.retain(|(ek, _)| ek != k.as_bytes());
            vars.push((k.as_bytes().to_vec(), v.as_bytes().to_vec()));
        }
        let envp: Vec<CString> = vars
            .into_iter()
            .map(|(k, v)| {
                let mut e = k;
                e.push(b'=');
                e.extend(v);
                CString::new(e).map_err(|_| invalid("embedded NUL in the environment"))
            })
            .collect::<io::Result<_>>()?;
        let mut argv_ptrs: Vec<*mut c_char> = argv.iter().map(|c| c.as_ptr().cast_mut()).collect();
        argv_ptrs.push(std::ptr::null_mut());
        let mut env_ptrs: Vec<*mut c_char> = envp.iter().map(|c| c.as_ptr().cast_mut()).collect();
        env_ptrs.push(std::ptr::null_mut());

        let count = command.inherit.len();
        let high = lift(&command.inherit, 3 + count)?;
        let dev_null = CString::new("/dev/null").map_err(|_| invalid("path"))?;
        let log_path = match &command.log {
            Some(p) => cstr(p.as_os_str())?,
            None => dev_null.clone(),
        };
        let cwd = command
            .cwd
            .as_ref()
            .map(|d| cstr(d.as_os_str()))
            .transpose()?;

        let mut attr: Attr = std::ptr::null_mut();
        let mut actions: Actions = std::ptr::null_mut();
        let check = |rc: c_int| {
            if rc == 0 {
                Ok(())
            } else {
                Err(io::Error::from_raw_os_error(rc))
            }
        };
        // SAFETY: attr/actions are initialised before use and destroyed on every path.
        unsafe {
            check(posix_spawnattr_init(&mut attr))?;
            check(posix_spawn_file_actions_init(&mut actions)).inspect_err(|_| {
                posix_spawnattr_destroy(&mut attr);
            })?;
        }
        let result = (|| -> io::Result<u32> {
            // SAFETY: every pointer is a live NUL-terminated string or initialised object.
            unsafe {
                check(posix_spawnattr_setflags(
                    &mut attr,
                    POSIX_SPAWN_SETSID | POSIX_SPAWN_CLOEXEC_DEFAULT,
                ))?;
                // Disclaim responsibility: not in public headers, so look it up and skip
                // quietly on a system that lacks it.
                let sym = dlsym(
                    RTLD_DEFAULT,
                    c"responsibility_spawnattrs_setdisclaim".as_ptr(),
                );
                if !sym.is_null() {
                    let disclaim: unsafe extern "C" fn(*mut Attr, c_int) -> c_int =
                        std::mem::transmute(sym);
                    check(disclaim(&mut attr, 1))?;
                }
                check(posix_spawn_file_actions_addopen(
                    &mut actions,
                    0,
                    dev_null.as_ptr(),
                    O_RDONLY,
                    0,
                ))?;
                for fd in [1, 2] {
                    check(posix_spawn_file_actions_addopen(
                        &mut actions,
                        fd,
                        log_path.as_ptr(),
                        O_WRONLY | O_CREAT | O_APPEND,
                        0o600,
                    ))?;
                }
                for (i, fd) in high.iter().enumerate() {
                    check(posix_spawn_file_actions_adddup2(
                        &mut actions,
                        fd.as_raw_fd(),
                        3 + i as c_int,
                    ))?;
                }
                if let Some(dir) = &cwd {
                    check(posix_spawn_file_actions_addchdir_np(
                        &mut actions,
                        dir.as_ptr(),
                    ))?;
                }
                let mut pid: c_int = 0;
                check(posix_spawnp(
                    &mut pid,
                    program.as_ptr(),
                    &actions,
                    &attr,
                    argv_ptrs.as_ptr(),
                    env_ptrs.as_ptr(),
                ))?;
                Ok(pid as u32)
            }
        })();
        // SAFETY: both were initialised above.
        unsafe {
            posix_spawn_file_actions_destroy(&mut actions);
            posix_spawnattr_destroy(&mut attr);
        }
        drop(high);
        let pid = result?;
        reap(pid as i32, exit);
        Ok(pid)
    }
}

#[cfg(windows)]
mod windows_spawn {
    use super::*;
    use std::os::windows::process::CommandExt;
    use std::process::{Command, Stdio};

    const DETACHED_PROCESS: u32 = 0x0000_0008;
    const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;
    const CREATE_BREAKAWAY_FROM_JOB: u32 = 0x0100_0000;

    /// Keeps the input and output of this program out of the daemon. Windows hands on every handle
    /// that may be inherited, and those this program got from its own starter may be. Whoever
    /// collected our output then waited for its end as long as the daemon ran. Programs that are
    /// to share them still get copies of their own from the standard library.
    fn keep_own_streams() {
        #[link(name = "kernel32")]
        unsafe extern "system" {
            fn GetStdHandle(which: u32) -> *mut std::ffi::c_void;
            fn SetHandleInformation(handle: *mut std::ffi::c_void, mask: u32, flags: u32) -> i32;
        }
        const HANDLE_FLAG_INHERIT: u32 = 1;
        // STD_INPUT_HANDLE, STD_OUTPUT_HANDLE and STD_ERROR_HANDLE.
        for which in [-10_i32, -11, -12] {
            // SAFETY: both take any value, and a stream that is missing or closed is an error that
            // needs no answer.
            unsafe {
                SetHandleInformation(GetStdHandle(which as u32), HANDLE_FLAG_INHERIT, 0);
            }
        }
    }

    fn build(command: &DaemonCommand, flags: u32) -> io::Result<Command> {
        let mut cmd = Command::new(&command.program);
        cmd.args(&command.args);
        if command.env_clear {
            cmd.env_clear();
        }
        cmd.envs(command.env.iter().map(|(k, v)| (k, v)));
        if let Some(dir) = &command.cwd {
            cmd.current_dir(dir);
        }
        let log = match &command.log {
            Some(p) => fs::OpenOptions::new().create(true).append(true).open(p)?,
            None => fs::OpenOptions::new().write(true).open("NUL")?,
        };
        cmd.stdin(Stdio::null())
            .stdout(log.try_clone()?)
            .stderr(log)
            .creation_flags(flags);
        Ok(cmd)
    }

    pub(super) fn spawn(
        command: DaemonCommand,
        exit: mpsc::Sender<std::process::ExitStatus>,
    ) -> io::Result<u32> {
        keep_own_streams();
        let base = DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP;
        // A job that forbids breakaway rejects the flag: then the daemon stays in the
        // job (and ends with it) because Windows offers no other way out.
        let child = match build(&command, base | CREATE_BREAKAWAY_FROM_JOB)?.spawn() {
            Ok(c) => c,
            Err(e) if e.kind() == io::ErrorKind::PermissionDenied => {
                build(&command, base)?.spawn()?
            }
            Err(e) => return Err(e),
        };
        let pid = child.id();
        let _ = std::thread::Builder::new()
            .name("daemon-reaper".into())
            .spawn(move || {
                let mut child = child;
                if let Ok(status) = child.wait() {
                    let _ = exit.send(status);
                }
            });
        Ok(pid)
    }
}
