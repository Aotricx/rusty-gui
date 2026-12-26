//! One running instance per user: a second launch forwards "show" plus its arguments to
//! the first and exits.
//!
//! ```no_run
//! use rusty_gui::platform::single_instance::{InstanceConfig, Launch, acquire};
//! use rusty_gui::platform::events::channel_sink;
//!
//! let argv: Vec<String> = std::env::args().collect();
//! match acquire(&InstanceConfig::new("com.example.app"), &argv)? {
//!     Launch::Forwarded => return Ok(()), // the first instance was told to show itself
//!     Launch::Primary(primary) => {
//!         let (sink, requests) = channel_sink();
//!         let _server = primary.serve(sink)?; // keep alive for the process lifetime
//!         // ... run the app; each later launch arrives on `requests` ...
//!         # drop(requests);
//!     }
//! }
//! # Ok::<(), std::io::Error>(())
//! ```
//!
//! # How it works
//!
//! * Ownership is an exclusive lock on `<id>.lock` (`flock` on Unix, a share-mode-0 open on
//!   Windows). The kernel drops it when the process dies, so a crash never wedges later
//!   launches, and the winner of a race is unambiguous.
//! * The winner removes any stale endpoint and binds a Unix socket `<id>.sock` in the
//!   runtime directory (`$XDG_RUNTIME_DIR`, else the per-user temp directory), mode `0600`.
//!   On Windows, and with [`Transport::Loopback`], it listens on `127.0.0.1:<random>` and
//!   writes `<id>.port` (port and a random secret) that other local users cannot read; a
//!   request without the secret is refused.
//! * A launch that loses the lock sends one JSON line (command, arguments, working
//!   directory) and waits for `ok`, so it never exits before the first instance has the
//!   request.
//!
//! The sink runs on the server thread: post to your window ([`window_sink`]) instead of
//! doing work there.
//!
//! [`window_sink`]: super::events::window_sink

use super::events::{EventSink, ServiceEvent, json_parse, json_string};
#[cfg(unix)]
use crate::crypto::sha256;
use crate::crypto::{OsRandom, SecureRandom, hex_encode};
use crate::ipc::json::JsonValue;
use std::fs::File;
use std::io::{self, Read, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, channel};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

const MAX_LINE: u64 = 64 * 1024;
const IO_TIMEOUT: Duration = Duration::from_secs(2);
/// Total time one client may take to send its request. Under [`IO_TIMEOUT`], so a launch
/// queued behind a slow client is still waiting when its turn comes.
const REQUEST_DEADLINE: Duration = Duration::from_millis(1500);
const FORWARD_DEADLINE: Duration = Duration::from_secs(6);
const PROTOCOL: f64 = 1.0;

/// How instances reach each other.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Transport {
    /// A Unix socket on Unix, a loopback port with a secret on Windows.
    #[default]
    Native,
    /// A loopback TCP port with a secret, everywhere.
    Loopback,
}

/// Where and as whom to rendezvous.
#[derive(Debug, Clone)]
pub struct InstanceConfig {
    app_id: String,
    dir: Option<PathBuf>,
    transport: Transport,
}

impl InstanceConfig {
    /// A config for `app_id`; characters other than `[A-Za-z0-9._-]` are replaced by `_`.
    pub fn new(app_id: &str) -> Self {
        let mut id: String = app_id
            .chars()
            .take(64)
            .map(|c| {
                if c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.') {
                    c
                } else {
                    '_'
                }
            })
            .collect();
        if id.is_empty() || id.starts_with('.') {
            id.insert(0, '_');
        }
        Self {
            app_id: id,
            dir: None,
            transport: Transport::Native,
        }
    }

    /// Uses `dir` for the lock, socket and port files instead of the per-user runtime
    /// directory (tests, portable installs). It is created if missing, private to you. On
    /// Unix an existing one must be yours and not writable by group or others.
    #[must_use]
    pub fn with_dir(mut self, dir: impl Into<PathBuf>) -> Self {
        self.dir = Some(dir.into());
        self
    }

    /// Chooses the [`Transport`].
    #[must_use]
    pub fn with_transport(mut self, transport: Transport) -> Self {
        self.transport = transport;
        self
    }

    fn loopback(&self) -> bool {
        cfg!(windows) || self.transport == Transport::Loopback
    }
}

/// What a second launch asked the first to do.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LaunchRequest {
    /// The command; launches send `"show"`.
    pub command: String,
    /// The second launch's full argument vector.
    pub argv: Vec<String>,
    /// The second launch's working directory, when known.
    pub cwd: Option<String>,
}

impl ServiceEvent for LaunchRequest {
    const TAG: u64 = 0x5247_0003;

    fn encode(&self) -> String {
        let mut members = vec![
            (
                "command".to_string(),
                JsonValue::String(self.command.clone()),
            ),
            (
                "argv".to_string(),
                JsonValue::Array(self.argv.iter().cloned().map(JsonValue::String).collect()),
            ),
        ];
        if let Some(cwd) = &self.cwd {
            members.push(("cwd".into(), JsonValue::String(cwd.clone())));
        }
        json_string(&JsonValue::Object(members))
    }

    fn decode(data: &str) -> Option<Self> {
        let v = json_parse(data)?;
        Some(Self {
            command: v.get("command")?.as_str()?.to_string(),
            argv: strings(v.get("argv")?)?,
            cwd: v.get("cwd").and_then(JsonValue::as_str).map(str::to_string),
        })
    }
}

fn strings(v: &JsonValue) -> Option<Vec<String>> {
    v.as_array()?
        .iter()
        .map(|s| s.as_str().map(str::to_string))
        .collect()
}

/// The outcome of [`acquire`].
pub enum Launch {
    /// This process is the first instance: call [`PrimaryInstance::serve`].
    Primary(PrimaryInstance),
    /// Another instance exists and was told to show; this process should exit.
    Forwarded,
}

enum Listener {
    #[cfg(unix)]
    Unix(std::os::unix::net::UnixListener),
    Tcp(TcpListener),
}

/// The first instance: owns the lock and the bound endpoint.
pub struct PrimaryInstance {
    listener: Listener,
    // Declared before the lock: the endpoint is removed while the lock is still held.
    guard: EndpointGuard,
    _lock: File,
    token: Option<String>,
}

/// Removes the endpoint file when dropped, and then the lock file, while its lock is still held.
struct EndpointGuard {
    endpoint: PathBuf,
    /// Windows removes no file that is open.
    #[cfg_attr(not(unix), allow(dead_code))]
    lock: PathBuf,
}

impl Drop for EndpointGuard {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.endpoint);
        #[cfg(unix)]
        let _ = std::fs::remove_file(&self.lock);
    }
}

/// A running server; dropping it stops the thread and removes the endpoint.
pub struct InstanceServer {
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
    /// Disconnects when the server thread ends.
    /// In a mutex only so the server stays `Sync`.
    done: Mutex<Receiver<()>>,
    wake: Wake,
    _guard: EndpointGuard,
    _lock: File,
}

enum Wake {
    #[cfg(unix)]
    Unix(PathBuf),
    Tcp(SocketAddr),
}

#[cfg(unix)]
unsafe extern "C" {
    fn flock(fd: i32, operation: i32) -> i32;
    fn getuid() -> u32;
}

fn lock_exclusive(path: &Path) -> io::Result<Option<File>> {
    #[cfg(unix)]
    {
        use std::os::fd::AsRawFd;
        let file = std::fs::OpenOptions::new()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .open(path)?;
        // LOCK_EX | LOCK_NB
        // SAFETY: valid descriptor owned by `file`.
        if unsafe { flock(file.as_raw_fd(), 2 | 4) } == 0 {
            // The instance before may have ended and taken the file away since it was opened.
            // Whoever comes next would lock another one, so this lock is worth nothing.
            use std::os::unix::fs::MetadataExt;
            let id = |m: std::fs::Metadata| (m.dev(), m.ino());
            let locked = id(file.metadata()?);
            match std::fs::symlink_metadata(path).map(id) {
                Ok(now) => Ok((now == locked).then_some(file)),
                Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
                Err(e) => Err(e),
            }
        } else {
            let err = io::Error::last_os_error();
            if err.kind() == io::ErrorKind::WouldBlock {
                Ok(None)
            } else {
                Err(err)
            }
        }
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        match std::fs::OpenOptions::new()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .share_mode(0)
            .open(path)
        {
            Ok(file) => Ok(Some(file)),
            // ERROR_SHARING_VIOLATION / ERROR_LOCK_VIOLATION
            Err(e) if matches!(e.raw_os_error(), Some(32 | 33)) => Ok(None),
            Err(e) => Err(e),
        }
    }
    #[cfg(not(any(unix, windows)))]
    {
        let _ = path;
        Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "unsupported platform",
        ))
    }
}

/// Whether only this user can create files in `dir`: otherwise another could plant the
/// socket or the token file and be told our arguments.
#[cfg(unix)]
fn owned_and_unshared(dir: &Path) -> io::Result<bool> {
    use std::os::unix::fs::MetadataExt;
    let meta = std::fs::metadata(dir)?;
    // SAFETY: getuid has no preconditions.
    let uid = unsafe { getuid() };
    Ok(meta.is_dir() && meta.uid() == uid && meta.mode() & 0o022 == 0)
}

/// Creates `dir` if needed and checks that it is safe to rendezvous in.
fn prepare_dir(dir: &Path) -> io::Result<()> {
    let mut builder = std::fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        builder.mode(0o700);
    }
    builder.create(dir)?;
    #[cfg(unix)]
    if !owned_and_unshared(dir)? {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            format!("{} is not a private directory of yours", dir.display()),
        ));
    }
    Ok(())
}

/// A private directory under the temp root, for when no runtime directory exists.
#[cfg(unix)]
fn private_fallback_dir() -> io::Result<PathBuf> {
    use std::os::unix::fs::{DirBuilderExt, MetadataExt};
    // SAFETY: getuid has no preconditions.
    let uid = unsafe { getuid() };
    let dir = PathBuf::from(format!("/tmp/rusty-gui-{uid}"));
    match std::fs::DirBuilder::new().mode(0o700).create(&dir) {
        Ok(()) => {}
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
        Err(e) => return Err(e),
    }
    let meta = std::fs::symlink_metadata(&dir)?;
    if !meta.is_dir() || meta.uid() != uid || meta.mode() & 0o077 != 0 {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            format!(
                "{} exists but is not a private directory of yours",
                dir.display()
            ),
        ));
    }
    Ok(dir)
}

fn default_dir() -> io::Result<PathBuf> {
    #[cfg(unix)]
    {
        if let Some(dir) = std::env::var_os("XDG_RUNTIME_DIR") {
            let dir = PathBuf::from(dir);
            if dir.is_absolute() && owned_and_unshared(&dir).unwrap_or(false) {
                return Ok(dir);
            }
        }
        #[cfg(target_os = "macos")]
        {
            // On macOS the per-user temp directory is private to the user, unless
            // `TMPDIR` points somewhere shared.
            let tmp = std::env::temp_dir();
            if tmp.is_absolute() && owned_and_unshared(&tmp).unwrap_or(false) {
                return Ok(tmp);
            }
        }
        private_fallback_dir()
    }
    #[cfg(windows)]
    {
        let base = std::env::var_os("LOCALAPPDATA")
            .map(PathBuf::from)
            .unwrap_or_else(std::env::temp_dir);
        let dir = base.join("rusty-gui");
        std::fs::create_dir_all(&dir)?;
        Ok(dir)
    }
    #[cfg(not(any(unix, windows)))]
    {
        Ok(std::env::temp_dir())
    }
}

/// Everything needed to find (or become) the first instance.
struct Paths {
    lock: PathBuf,
    endpoint: PathBuf,
    loopback: bool,
}

fn paths(cfg: &InstanceConfig) -> io::Result<Paths> {
    let dir = match &cfg.dir {
        Some(dir) => {
            prepare_dir(dir)?;
            dir.clone()
        }
        None => default_dir()?,
    };
    let loopback = cfg.loopback();
    let ext = if loopback { "port" } else { "sock" };
    #[cfg_attr(not(unix), allow(unused_mut))]
    let mut endpoint = dir.join(format!("{}.{ext}", cfg.app_id));
    #[cfg(unix)]
    if !loopback && endpoint.as_os_str().len() > 100 {
        // sockaddr_un paths are limited to ~104 bytes: use a short hashed name instead.
        let hash = hex_encode(&sha256(endpoint.as_os_str().as_encoded_bytes()))[..16].to_string();
        endpoint = private_fallback_dir()?.join(format!("{hash}.sock"));
    }
    let lock = endpoint.with_extension("lock");
    Ok(Paths {
        lock,
        endpoint,
        loopback,
    })
}

/// Becomes the first instance, or forwards `argv` to the one that is running.
///
/// Blocks for up to a few seconds while a first instance that is still starting up begins
/// serving, so call it before creating any window.
///
/// # Errors
/// I/O errors preparing the endpoint, `PermissionDenied` for a directory others can write
/// to, `InvalidInput` when the running instance refuses the request (or `argv` is over
/// 64 KiB), or `TimedOut` when it holds the lock but never answers.
pub fn acquire(cfg: &InstanceConfig, argv: &[String]) -> io::Result<Launch> {
    let paths = paths(cfg)?;
    let deadline = Instant::now() + FORWARD_DEADLINE;
    loop {
        if let Some(lock) = lock_exclusive(&paths.lock)? {
            return bind(paths, lock).map(Launch::Primary);
        }
        // Someone else holds the lock: they are, or are about to be, serving.
        match forward(&paths, argv) {
            Ok(true) => return Ok(Launch::Forwarded),
            // A refusal is an answer: asking again would get the same one.
            Ok(false) => {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    "the running instance refused the request",
                ));
            }
            Err(e) if e.kind() == io::ErrorKind::InvalidInput => return Err(e),
            Err(e) if Instant::now() >= deadline => {
                return Err(io::Error::new(
                    io::ErrorKind::TimedOut,
                    format!("another instance holds the lock but did not answer: {e}"),
                ));
            }
            Err(_) => std::thread::sleep(Duration::from_millis(50)),
        }
    }
}

fn bind(paths: Paths, lock: File) -> io::Result<PrimaryInstance> {
    // We hold the lock, so anything at the endpoint belongs to a dead instance.
    let _ = std::fs::remove_file(&paths.endpoint);
    if paths.loopback {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
        let port = listener.local_addr()?.port();
        let token = hex_encode(
            &OsRandom
                .bytes::<16>()
                .map_err(|e| io::Error::other(e.to_string()))?,
        );
        write_private(&paths.endpoint, format!("{port}\n{token}\n").as_bytes())?;
        return Ok(PrimaryInstance {
            _lock: lock,
            listener: Listener::Tcp(listener),
            guard: EndpointGuard {
                endpoint: paths.endpoint,
                lock: paths.lock,
            },
            token: Some(token),
        });
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let listener = std::os::unix::net::UnixListener::bind(&paths.endpoint)?;
        std::fs::set_permissions(&paths.endpoint, std::fs::Permissions::from_mode(0o600))?;
        Ok(PrimaryInstance {
            _lock: lock,
            listener: Listener::Unix(listener),
            guard: EndpointGuard {
                endpoint: paths.endpoint,
                lock: paths.lock,
            },
            token: None,
        })
    }
    #[cfg(not(unix))]
    {
        let _ = lock;
        Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "no native transport",
        ))
    }
}

fn write_private(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let mut options = std::fs::OpenOptions::new();
    // `bind` removed any stale file, so one that exists now was planted.
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    options.open(path)?.write_all(bytes)
}

trait Stream: Read + Write {
    fn set_timeouts(&self, t: Duration) -> io::Result<()>;
}
impl Stream for TcpStream {
    fn set_timeouts(&self, t: Duration) -> io::Result<()> {
        self.set_read_timeout(Some(t))?;
        self.set_write_timeout(Some(t))
    }
}
#[cfg(unix)]
impl Stream for std::os::unix::net::UnixStream {
    fn set_timeouts(&self, t: Duration) -> io::Result<()> {
        self.set_read_timeout(Some(t))?;
        self.set_write_timeout(Some(t))
    }
}

/// Windows lets only the program a person just started come to the front, and that is this one.
/// It hands the right over, or the window of the first instance would only blink in the task bar.
#[cfg(windows)]
fn let_it_come_forward() {
    #[link(name = "user32")]
    unsafe extern "system" {
        fn AllowSetForegroundWindow(process: u32) -> i32;
    }
    const ANY_PROCESS: u32 = u32::MAX;
    // SAFETY: a plain value crosses, and a refusal changes nothing.
    unsafe { AllowSetForegroundWindow(ANY_PROCESS) };
}

/// Sends the request; `false` when the instance answered that it will not take it.
fn forward(paths: &Paths, argv: &[String]) -> io::Result<bool> {
    #[cfg(windows)]
    let_it_come_forward();
    let (mut stream, token): (Box<dyn Stream>, Option<String>) = if paths.loopback {
        let text = std::fs::read_to_string(&paths.endpoint)?;
        let mut lines = text.lines();
        let bad = || io::Error::new(io::ErrorKind::InvalidData, "malformed port file");
        let port: u16 = lines.next().ok_or_else(bad)?.parse().map_err(|_| bad())?;
        let token = lines.next().ok_or_else(bad)?.to_string();
        let s = TcpStream::connect_timeout(
            &SocketAddr::from((Ipv4Addr::LOCALHOST, port)),
            Duration::from_millis(500),
        )?;
        (Box::new(s), Some(token))
    } else {
        #[cfg(unix)]
        {
            (
                Box::new(std::os::unix::net::UnixStream::connect(&paths.endpoint)?),
                None,
            )
        }
        #[cfg(not(unix))]
        {
            return Err(io::Error::new(
                io::ErrorKind::Unsupported,
                "no native transport",
            ));
        }
    };
    stream.set_timeouts(IO_TIMEOUT)?;
    let mut members = vec![("v".to_string(), JsonValue::Number(PROTOCOL))];
    if let Some(token) = token {
        members.push(("token".into(), JsonValue::String(token)));
    }
    members.push(("cmd".into(), JsonValue::String("show".into())));
    members.push((
        "argv".into(),
        JsonValue::Array(argv.iter().cloned().map(JsonValue::String).collect()),
    ));
    if let Ok(cwd) = std::env::current_dir() {
        members.push((
            "cwd".into(),
            JsonValue::String(cwd.to_string_lossy().into_owned()),
        ));
    }
    let mut line = json_string(&JsonValue::Object(members));
    line.push('\n');
    if line.len() as u64 > MAX_LINE {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "the arguments are too long to forward",
        ));
    }
    stream.write_all(line.as_bytes())?;
    let mut reply = [0u8; 3];
    stream.read_exact(&mut reply)?;
    match &reply {
        b"ok\n" => Ok(true),
        b"err" => Ok(false),
        _ => Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "malformed reply",
        )),
    }
}

impl PrimaryInstance {
    /// Starts answering later launches on a background thread, calling `sink` for each.
    ///
    /// # Errors
    /// Fails if the thread cannot be spawned or the endpoint cannot be inspected.
    pub fn serve(self, sink: EventSink<LaunchRequest>) -> io::Result<InstanceServer> {
        let stop = Arc::new(AtomicBool::new(false));
        let wake = match &self.listener {
            #[cfg(unix)]
            Listener::Unix(_) => Wake::Unix(self.guard.endpoint.clone()),
            Listener::Tcp(l) => Wake::Tcp(l.local_addr()?),
        };
        let PrimaryInstance {
            listener,
            guard,
            _lock,
            token,
        } = self;
        let flag = stop.clone();
        let (finished, done) = channel::<()>();
        let thread = std::thread::Builder::new()
            .name("rusty-gui-single-instance".into())
            .spawn(move || {
                run(listener, token, &flag, &sink);
                drop(finished);
            })?;
        Ok(InstanceServer {
            stop,
            thread: Some(thread),
            done: Mutex::new(done),
            wake,
            _guard: guard,
            _lock,
        })
    }
}

impl Drop for InstanceServer {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        // Unblock `accept` with a throw-away connection.
        let woken = match &self.wake {
            #[cfg(unix)]
            Wake::Unix(path) => std::os::unix::net::UnixStream::connect(path).is_ok(),
            Wake::Tcp(addr) => TcpStream::connect_timeout(addr, Duration::from_millis(500)).is_ok(),
        };
        // Someone may have removed or replaced the socket, and then `accept` never
        // returns: join only a thread that is seen to finish.
        let done = self.done.get_mut().unwrap_or_else(|p| p.into_inner());
        let finished =
            woken && done.recv_timeout(IO_TIMEOUT) == Err(RecvTimeoutError::Disconnected);
        if let Some(t) = self.thread.take() {
            if finished {
                let _ = t.join();
            }
        }
    }
}

fn run(
    listener: Listener,
    token: Option<String>,
    stop: &AtomicBool,
    sink: &EventSink<LaunchRequest>,
) {
    loop {
        let accepted: io::Result<Box<dyn Stream>> = match &listener {
            #[cfg(unix)]
            Listener::Unix(l) => l.accept().map(|(s, _)| Box::new(s) as Box<dyn Stream>),
            Listener::Tcp(l) => l.accept().map(|(s, _)| Box::new(s) as Box<dyn Stream>),
        };
        if stop.load(Ordering::SeqCst) {
            return;
        }
        let Ok(mut stream) = accepted else {
            std::thread::sleep(Duration::from_millis(20));
            continue;
        };
        if stream.set_timeouts(IO_TIMEOUT).is_err() {
            continue;
        }
        let reply: &[u8] = match read_request(&mut *stream, token.as_deref()) {
            Some(request) => {
                sink(request);
                b"ok\n"
            }
            None => b"err\n",
        };
        let _ = stream.write_all(reply);
    }
}

/// The request line, if all of it arrives within [`REQUEST_DEADLINE`].
fn read_line(stream: &mut dyn Stream) -> Option<Vec<u8>> {
    let deadline = Instant::now() + REQUEST_DEADLINE;
    let mut line = Vec::new();
    let mut buf = [0u8; 4096];
    loop {
        // A per-read timeout restarts with every byte, so give each read what is left.
        let left = deadline.checked_duration_since(Instant::now())?;
        if left.is_zero() {
            return None;
        }
        // macOS rejects this once the peer has closed; reading then cannot block anyway.
        let _ = stream.set_timeouts(left);
        let n = match stream.read(&mut buf) {
            Ok(0) => return None,
            Ok(n) => n,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(_) => return None,
        };
        let end = buf[..n].iter().position(|&b| b == b'\n');
        line.extend_from_slice(&buf[..end.map_or(n, |at| at + 1)]);
        if line.len() as u64 > MAX_LINE {
            return None;
        }
        if end.is_some() {
            return Some(line);
        }
    }
}

fn read_request(stream: &mut dyn Stream, token: Option<&str>) -> Option<LaunchRequest> {
    let line = read_line(stream)?;
    let v = json_parse(std::str::from_utf8(&line).ok()?)?;
    if v.get("v")?.as_f64()? != PROTOCOL {
        return None;
    }
    if let Some(expected) = token {
        let given = v.get("token")?.as_str()?;
        if !crate::crypto::constant_time_eq(given.as_bytes(), expected.as_bytes()) {
            return None;
        }
    }
    let command = v.get("cmd")?.as_str()?;
    if command.is_empty() || command.len() > 32 || !command.bytes().all(|b| b.is_ascii_lowercase())
    {
        return None;
    }
    Some(LaunchRequest {
        command: command.to_string(),
        argv: strings(v.get("argv")?)?,
        cwd: v.get("cwd").and_then(JsonValue::as_str).map(str::to_string),
    })
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    #[test]
    fn a_directory_others_can_write_to_is_refused() -> io::Result<()> {
        let dir = std::env::temp_dir().join(format!("rg-si-{}-shared", std::process::id()));
        std::fs::create_dir_all(&dir)?;
        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o777))?;
        let result = acquire(&InstanceConfig::new("app").with_dir(&dir), &[]);
        let planted = std::fs::read_dir(&dir)?.count();
        std::fs::remove_dir_all(&dir)?;
        assert_eq!(
            result.err().map(|e| e.kind()),
            Some(io::ErrorKind::PermissionDenied)
        );
        assert_eq!(planted, 0);
        Ok(())
    }
}
