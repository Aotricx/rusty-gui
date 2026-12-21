//! Blocking D-Bus connection over a Unix socket with a reader thread.

use super::wire::{
    BusAddress, FLAG_NO_REPLY, Message, MessageType, Value, WireError, parse_address,
};
use std::collections::HashMap;
use std::fmt;
use std::io::{self, Read, Write};
use std::os::unix::net::UnixStream;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

unsafe extern "C" {
    fn getuid() -> u32;
}

/// Failure talking to a bus.
#[derive(Debug)]
pub enum DbusError {
    /// The socket failed.
    Io(io::Error),
    /// A message could not be marshalled or unmarshalled.
    Wire(WireError),
    /// The bus refused authentication.
    Auth(String),
    /// No session bus address could be found or reached.
    NoBus(String),
    /// The peer replied with a D-Bus error.
    Remote {
        /// Error name, e.g. `org.freedesktop.DBus.Error.ServiceUnknown`.
        name: String,
        /// Human-readable message (first string argument of the error).
        message: String,
    },
    /// No reply arrived within the timeout.
    Timeout,
    /// The connection is closed.
    Disconnected,
    /// A reply had an unexpected shape.
    Protocol(&'static str),
}

impl fmt::Display for DbusError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(e) => write!(f, "D-Bus I/O error: {e}"),
            Self::Wire(e) => write!(f, "{e}"),
            Self::Auth(why) => write!(f, "D-Bus authentication failed: {why}"),
            Self::NoBus(why) => write!(f, "no D-Bus session bus: {why}"),
            Self::Remote { name, message } => write!(f, "{name}: {message}"),
            Self::Timeout => f.write_str("D-Bus call timed out"),
            Self::Disconnected => f.write_str("D-Bus connection closed"),
            Self::Protocol(why) => write!(f, "unexpected D-Bus reply: {why}"),
        }
    }
}

impl std::error::Error for DbusError {}

impl From<io::Error> for DbusError {
    fn from(e: io::Error) -> Self {
        Self::Io(e)
    }
}
impl From<WireError> for DbusError {
    fn from(e: WireError) -> Self {
        Self::Wire(e)
    }
}

/// What a method handler answers.
#[derive(Debug, Clone, PartialEq)]
pub enum Reply {
    /// Reply with these arguments.
    Return(Vec<Value>),
    /// Reply with a D-Bus error.
    Error {
        /// Error name.
        name: String,
        /// Error text.
        message: String,
    },
    /// Not handled: the caller gets `org.freedesktop.DBus.Error.UnknownMethod`.
    Unhandled,
}

/// Answers incoming method calls. Runs on the connection's reader thread: it must be quick
/// and must not call [`Connection::call`] (post work to another thread instead).
pub type MethodHandler = Arc<dyn Fn(&Message) -> Reply + Send + Sync>;
/// Observes incoming signals on the reader thread (same rules as [`MethodHandler`]).
pub type SignalHandler = Arc<dyn Fn(&Message) + Send + Sync>;

/// Identifies a registered signal handler.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SignalHandlerId(u64);

type Pending = HashMap<u32, Sender<Message>>;

struct Shared {
    writer: Mutex<UnixStream>,
    closer: UnixStream,
    serial: AtomicU32,
    /// `None` once the connection has closed.
    pending: Mutex<Option<Pending>>,
    closed: AtomicBool,
    method_handler: Mutex<Option<MethodHandler>>,
    signal_handlers: Mutex<Vec<(u64, SignalHandler)>>,
    next_handler: AtomicU64,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|p| p.into_inner())
}

impl Shared {
    fn next_serial(&self) -> u32 {
        loop {
            let s = self.serial.fetch_add(1, Ordering::Relaxed);
            if s != 0 {
                return s;
            }
        }
    }

    fn write(&self, msg: &Message) -> Result<(), DbusError> {
        let bytes = msg.encode()?;
        let mut w = lock(&self.writer);
        w.write_all(&bytes).map_err(|e| {
            self.close();
            DbusError::Io(e)
        })
    }

    fn close(&self) {
        self.closed.store(true, Ordering::SeqCst);
        let _ = self.closer.shutdown(std::net::Shutdown::Both);
        // Dropping the senders wakes every waiter with `Disconnected`.
        lock(&self.pending).take();
    }
}

struct Guard(Arc<Shared>);

impl Drop for Guard {
    fn drop(&mut self) {
        self.0.close();
    }
}

/// A connection to a D-Bus message bus. Cheap to share by reference or `Arc`; dropping the
/// last owner closes the socket. All calls block, so keep them off the UI thread.
pub struct Connection {
    shared: Arc<Shared>,
    unique_name: String,
    _guard: Guard,
}

impl fmt::Debug for Connection {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Connection")
            .field("unique_name", &self.unique_name)
            .field("connected", &self.is_connected())
            .finish()
    }
}

/// The next message, or `None` for a well-framed one this client cannot use (an unknown
/// type, one over its limits, or one that does not decode). Any peer on the bus can send
/// those, so they are skipped. An error means the stream itself is unusable.
fn read_message(stream: &mut UnixStream) -> Result<Option<Message>, DbusError> {
    let mut prefix = [0u8; 16];
    stream.read_exact(&mut prefix)?;
    let total = match Message::frame_len(&prefix) {
        Ok(total) => total,
        Err(WireError::TooLarge) => {
            let rest = Message::skippable_len(&prefix).ok_or(WireError::TooLarge)? - 16;
            let drained = io::copy(&mut Read::take(&mut *stream, rest), &mut io::sink())?;
            if drained != rest {
                return Err(io::Error::from(io::ErrorKind::UnexpectedEof).into());
            }
            return Ok(None);
        }
        Err(e) => return Err(e.into()),
    };
    let mut buf = vec![0u8; total];
    buf[..16].copy_from_slice(&prefix);
    stream.read_exact(&mut buf[16..])?;
    Ok(Message::decode(&buf).ok().map(|(message, _)| message))
}

fn error_text(m: &Message) -> String {
    m.body
        .first()
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

impl Connection {
    /// Connects to the session bus named by `DBUS_SESSION_BUS_ADDRESS`, or to
    /// `$XDG_RUNTIME_DIR/bus`.
    ///
    /// # Errors
    /// [`DbusError::NoBus`] when none is configured or reachable, or an auth/IO error.
    pub fn session() -> Result<Self, DbusError> {
        let addr = std::env::var("DBUS_SESSION_BUS_ADDRESS").unwrap_or_default();
        if !addr.is_empty() {
            return Self::connect_address(&addr);
        }
        if let Ok(dir) = std::env::var("XDG_RUNTIME_DIR") {
            let path = std::path::Path::new(&dir).join("bus");
            if path.exists() {
                return Self::connect_address(&format!("unix:path={}", path.display()));
            }
        }
        Err(DbusError::NoBus(
            "DBUS_SESSION_BUS_ADDRESS is not set".into(),
        ))
    }

    /// Connects to a bus address string such as `unix:path=/run/user/1000/bus`.
    ///
    /// # Errors
    /// [`DbusError::NoBus`] for unsupported or unreachable addresses, or an auth/IO error.
    pub fn connect_address(address: &str) -> Result<Self, DbusError> {
        let alternatives = parse_address(address);
        if alternatives.is_empty() {
            return Err(DbusError::NoBus(
                "only unix: bus addresses are supported".into(),
            ));
        }
        let mut last = DbusError::NoBus("no reachable address".into());
        for alt in alternatives {
            let stream = match alt {
                BusAddress::Path(p) => UnixStream::connect(p).map_err(DbusError::Io),
                BusAddress::Abstract(name) => connect_abstract(&name),
            };
            match stream {
                Ok(stream) => return Self::from_stream(stream),
                Err(e) => last = e,
            }
        }
        Err(last)
    }

    /// Authenticates over an already-connected socket and says `Hello`.
    ///
    /// # Errors
    /// Auth, I/O or protocol failures.
    pub fn from_stream(mut stream: UnixStream) -> Result<Self, DbusError> {
        stream.set_read_timeout(Some(Duration::from_secs(10)))?;
        stream.set_write_timeout(Some(Duration::from_secs(10)))?;
        // SAFETY: getuid has no preconditions.
        let uid = unsafe { getuid() };
        let hex: String = uid
            .to_string()
            .bytes()
            .map(|b| format!("{b:02x}"))
            .collect();
        stream.write_all(format!("\0AUTH EXTERNAL {hex}\r\n").as_bytes())?;
        let line = read_line(&mut stream)?;
        if !line.starts_with("OK") {
            return Err(DbusError::Auth(line));
        }
        stream.write_all(b"BEGIN\r\n")?;

        let mut hello = Message::method_call(
            "org.freedesktop.DBus",
            "/org/freedesktop/DBus",
            "org.freedesktop.DBus",
            "Hello",
        );
        hello.serial = 1;
        stream.write_all(&hello.encode()?)?;
        let unique_name = loop {
            let Some(m) = read_message(&mut stream)? else {
                continue;
            };
            match (m.kind, m.reply_serial) {
                (MessageType::MethodReturn, Some(1)) => {
                    break m
                        .body
                        .first()
                        .and_then(Value::as_str)
                        .ok_or(DbusError::Protocol("Hello returned no name"))?
                        .to_string();
                }
                (MessageType::Error, Some(1)) => {
                    return Err(DbusError::Remote {
                        name: m.error_name.clone().unwrap_or_default(),
                        message: error_text(&m),
                    });
                }
                _ => {}
            }
        };
        stream.set_read_timeout(None)?;

        let shared = Arc::new(Shared {
            writer: Mutex::new(stream.try_clone()?),
            closer: stream.try_clone()?,
            serial: AtomicU32::new(2),
            pending: Mutex::new(Some(HashMap::new())),
            closed: AtomicBool::new(false),
            method_handler: Mutex::new(None),
            signal_handlers: Mutex::new(Vec::new()),
            next_handler: AtomicU64::new(1),
        });
        let reader_shared = shared.clone();
        std::thread::Builder::new()
            .name("rusty-gui-dbus".into())
            .spawn(move || reader_loop(&reader_shared, stream))?;
        Ok(Connection {
            _guard: Guard(shared.clone()),
            shared,
            unique_name,
        })
    }

    /// This connection's unique name on the bus (`:1.42`).
    #[must_use]
    pub fn unique_name(&self) -> &str {
        &self.unique_name
    }

    /// Whether the socket is still open.
    #[must_use]
    pub fn is_connected(&self) -> bool {
        !self.shared.closed.load(Ordering::SeqCst)
    }

    /// Sends `msg` and returns its serial without waiting for a reply.
    ///
    /// # Errors
    /// [`DbusError::Disconnected`], or marshalling / I/O errors.
    pub fn send(&self, mut msg: Message) -> Result<u32, DbusError> {
        if !self.is_connected() {
            return Err(DbusError::Disconnected);
        }
        msg.serial = self.shared.next_serial();
        self.shared.write(&msg)?;
        Ok(msg.serial)
    }

    /// Sends a method call and waits up to `timeout` for the reply.
    ///
    /// A reply this client cannot decode, such as one carrying a byte array of about 1 MiB
    /// or more (see [`Message::decode`]), is dropped, so the call ends in
    /// [`DbusError::Timeout`].
    ///
    /// # Errors
    /// [`DbusError::Remote`] for an error reply, [`DbusError::Timeout`],
    /// [`DbusError::Disconnected`], or marshalling / I/O errors.
    pub fn call(&self, mut msg: Message, timeout: Duration) -> Result<Message, DbusError> {
        msg.flags &= !FLAG_NO_REPLY;
        let serial = self.shared.next_serial();
        msg.serial = serial;
        let (tx, rx) = mpsc::channel();
        match lock(&self.shared.pending).as_mut() {
            Some(pending) => {
                pending.insert(serial, tx);
            }
            None => return Err(DbusError::Disconnected),
        }
        if let Err(e) = self.shared.write(&msg) {
            if let Some(p) = lock(&self.shared.pending).as_mut() {
                p.remove(&serial);
            }
            return Err(e);
        }
        match rx.recv_timeout(timeout) {
            Ok(reply) if reply.kind == MessageType::Error => Err(DbusError::Remote {
                name: reply.error_name.clone().unwrap_or_default(),
                message: error_text(&reply),
            }),
            Ok(reply) => Ok(reply),
            Err(mpsc::RecvTimeoutError::Timeout) => {
                if let Some(p) = lock(&self.shared.pending).as_mut() {
                    p.remove(&serial);
                }
                Err(DbusError::Timeout)
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => Err(DbusError::Disconnected),
        }
    }

    /// Shorthand for [`Connection::call`] building the method call.
    ///
    /// # Errors
    /// See [`Connection::call`].
    pub fn call_method(
        &self,
        destination: &str,
        path: &str,
        interface: &str,
        member: &str,
        body: Vec<Value>,
        timeout: Duration,
    ) -> Result<Message, DbusError> {
        self.call(
            Message::method_call(destination, path, interface, member).with_body(body),
            timeout,
        )
    }

    /// Claims a well-known name; `true` when this connection became its owner.
    ///
    /// # Errors
    /// See [`Connection::call`].
    pub fn request_name(&self, name: &str) -> Result<bool, DbusError> {
        // DBUS_NAME_FLAG_DO_NOT_QUEUE: fail rather than wait behind the current owner.
        let r = self.call_method(
            "org.freedesktop.DBus",
            "/org/freedesktop/DBus",
            "org.freedesktop.DBus",
            "RequestName",
            vec![Value::str(name), Value::U32(4)],
            Duration::from_secs(5),
        )?;
        Ok(matches!(r.body.first(), Some(Value::U32(1 | 4))))
    }

    /// Asks the bus to deliver signals matching `rule` to this connection.
    ///
    /// # Errors
    /// See [`Connection::call`].
    pub fn add_match(&self, rule: &str) -> Result<(), DbusError> {
        self.call_method(
            "org.freedesktop.DBus",
            "/org/freedesktop/DBus",
            "org.freedesktop.DBus",
            "AddMatch",
            vec![Value::str(rule)],
            Duration::from_secs(5),
        )
        .map(drop)
    }

    /// Installs the handler for incoming method calls (replacing any previous one).
    pub fn set_method_handler(&self, handler: MethodHandler) {
        *lock(&self.shared.method_handler) = Some(handler);
    }

    /// Registers a handler for every incoming signal; filter inside it by member. Messages
    /// this client cannot decode (see [`Message::decode`]) never arrive.
    pub fn on_signal(&self, handler: SignalHandler) -> SignalHandlerId {
        let id = self.shared.next_handler.fetch_add(1, Ordering::Relaxed);
        lock(&self.shared.signal_handlers).push((id, handler));
        SignalHandlerId(id)
    }

    /// Removes a handler registered with [`Connection::on_signal`].
    pub fn remove_signal_handler(&self, id: SignalHandlerId) {
        lock(&self.shared.signal_handlers).retain(|(i, _)| *i != id.0);
    }
}

fn read_line(stream: &mut UnixStream) -> Result<String, DbusError> {
    let mut line = Vec::new();
    let mut byte = [0u8; 1];
    while !line.ends_with(b"\r\n") {
        if line.len() > 1024 {
            return Err(DbusError::Auth("authentication reply too long".into()));
        }
        stream.read_exact(&mut byte)?;
        line.push(byte[0]);
    }
    line.truncate(line.len() - 2);
    Ok(String::from_utf8_lossy(&line).into_owned())
}

#[cfg(target_os = "linux")]
fn connect_abstract(name: &str) -> Result<UnixStream, DbusError> {
    use std::os::linux::net::SocketAddrExt;
    use std::os::unix::net::SocketAddr;
    let addr = SocketAddr::from_abstract_name(name.as_bytes())?;
    Ok(UnixStream::connect_addr(&addr)?)
}

#[cfg(not(target_os = "linux"))]
fn connect_abstract(_name: &str) -> Result<UnixStream, DbusError> {
    Err(DbusError::NoBus(
        "abstract sockets exist only on Linux".into(),
    ))
}

fn reader_loop(shared: &Arc<Shared>, mut stream: UnixStream) {
    while let Ok(message) = read_message(&mut stream) {
        if let Some(message) = message {
            dispatch(shared, message);
        }
    }
    shared.close();
}

fn dispatch(shared: &Arc<Shared>, m: Message) {
    match m.kind {
        MessageType::MethodReturn | MessageType::Error => {
            let Some(serial) = m.reply_serial else { return };
            let tx = lock(&shared.pending)
                .as_mut()
                .and_then(|p| p.remove(&serial));
            if let Some(tx) = tx {
                let _ = tx.send(m);
            }
        }
        MessageType::Signal => {
            let handlers: Vec<SignalHandler> = lock(&shared.signal_handlers)
                .iter()
                .map(|(_, h)| h.clone())
                .collect();
            for h in handlers {
                let _ = catch_unwind(AssertUnwindSafe(|| h(&m)));
            }
        }
        MessageType::MethodCall => {
            let reply = if m.interface.as_deref() == Some("org.freedesktop.DBus.Peer") {
                match m.member.as_deref() {
                    Some("Ping") => Reply::Return(vec![]),
                    Some("GetMachineId") => Reply::Return(vec![Value::str("0".repeat(32))]),
                    _ => Reply::Unhandled,
                }
            } else {
                let handler = lock(&shared.method_handler).clone();
                match handler {
                    Some(h) => catch_unwind(AssertUnwindSafe(|| h(&m))).unwrap_or(Reply::Error {
                        name: "org.freedesktop.DBus.Error.Failed".into(),
                        message: "the method handler panicked".into(),
                    }),
                    None => Reply::Unhandled,
                }
            };
            if m.flags & FLAG_NO_REPLY != 0 {
                return;
            }
            let mut out = match reply {
                Reply::Return(body) => Message::method_return(&m, body),
                Reply::Error { name, message } => Message::error_reply(&m, &name, &message),
                Reply::Unhandled => Message::error_reply(
                    &m,
                    "org.freedesktop.DBus.Error.UnknownMethod",
                    &format!(
                        "no method {} on {}",
                        m.member.as_deref().unwrap_or("?"),
                        m.path.as_deref().unwrap_or("?")
                    ),
                ),
            };
            out.serial = shared.next_serial();
            // A failed write means the connection is closing; the reader loop notices.
            let _ = shared.write(&out);
        }
    }
}
