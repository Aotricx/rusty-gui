//! An in-process fake message bus for tests: no real desktop, no daemon.
//!
//! [`FakeBus`] listens on a private Unix socket, accepts [`Connection`](super::Connection)s,
//! answers the bus's own methods (`Hello`, `RequestName`, `AddMatch`, ...), records every
//! message, lets a test script replies to other destinations, broadcast signals and call
//! methods on a connected client.

use super::conn::DbusError;
use super::wire::{Message, MessageType, Value};
use std::collections::HashMap;
use std::io::{Read, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant};

/// What the fake answers for a call it does not handle itself.
#[derive(Debug, Clone, PartialEq)]
pub enum FakeReply {
    /// Reply with these arguments.
    Return(Vec<Value>),
    /// Reply with an error `(name, message)`.
    Error(String, String),
    /// Do not reply (for timeout tests).
    Ignore,
}

type FakeHandler = Arc<dyn Fn(&Message) -> FakeReply + Send + Sync>;

struct Client {
    name: String,
    writer: Mutex<UnixStream>,
}

struct Inner {
    received: Mutex<Vec<Message>>,
    changed: Condvar,
    clients: Mutex<Vec<Arc<Client>>>,
    names: Mutex<Vec<(String, String)>>,
    handler: Mutex<Option<FakeHandler>>,
    waiting: Mutex<HashMap<(String, u32), Sender<Message>>>,
    next_client: AtomicU32,
    serial: AtomicU32,
    stop: AtomicBool,
    reject_auth: bool,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|p| p.into_inner())
}

/// A scripted fake D-Bus daemon (see the module docs).
pub struct FakeBus {
    inner: Arc<Inner>,
    dir: PathBuf,
    socket: PathBuf,
}

impl FakeBus {
    /// Starts a bus on a fresh private socket.
    ///
    /// # Errors
    /// Fails if the socket cannot be created.
    pub fn start() -> std::io::Result<Self> {
        Self::start_with(false)
    }

    /// Starts a bus that rejects every authentication attempt.
    ///
    /// # Errors
    /// Fails if the socket cannot be created.
    pub fn rejecting_auth() -> std::io::Result<Self> {
        Self::start_with(true)
    }

    fn start_with(reject_auth: bool) -> std::io::Result<Self> {
        static COUNTER: AtomicU32 = AtomicU32::new(0);
        let dir = std::env::temp_dir().join(format!(
            "rg-bus-{}-{}",
            std::process::id(),
            COUNTER.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir_all(&dir)?;
        let socket = dir.join("s");
        let listener = UnixListener::bind(&socket)?;
        listener.set_nonblocking(true)?;
        let inner = Arc::new(Inner {
            received: Mutex::new(Vec::new()),
            changed: Condvar::new(),
            clients: Mutex::new(Vec::new()),
            names: Mutex::new(Vec::new()),
            handler: Mutex::new(None),
            waiting: Mutex::new(HashMap::new()),
            next_client: AtomicU32::new(1),
            serial: AtomicU32::new(1),
            stop: AtomicBool::new(false),
            reject_auth,
        });
        let accept = inner.clone();
        std::thread::spawn(move || {
            while !accept.stop.load(Ordering::SeqCst) {
                match listener.accept() {
                    Ok((stream, _)) => {
                        let _ = stream.set_nonblocking(false);
                        let inner = accept.clone();
                        std::thread::spawn(move || serve(&inner, stream));
                    }
                    Err(_) => std::thread::sleep(Duration::from_millis(5)),
                }
            }
        });
        Ok(Self { inner, dir, socket })
    }

    /// The address to hand to [`Connection::connect_address`](super::Connection::connect_address).
    #[must_use]
    pub fn address(&self) -> String {
        format!("unix:path={}", self.socket.display())
    }

    /// Scripts the answers to calls the fake does not handle itself.
    pub fn set_handler(&self, handler: impl Fn(&Message) -> FakeReply + Send + Sync + 'static) {
        *lock(&self.inner.handler) = Some(Arc::new(handler));
    }

    /// Every message received so far, oldest first.
    #[must_use]
    pub fn received(&self) -> Vec<Message> {
        lock(&self.inner.received).clone()
    }

    /// Waits up to `timeout` for a received message matching `pred`.
    #[must_use]
    pub fn wait_for(&self, pred: impl Fn(&Message) -> bool, timeout: Duration) -> Option<Message> {
        let deadline = Instant::now() + timeout;
        let mut received = lock(&self.inner.received);
        loop {
            if let Some(m) = received.iter().find(|m| pred(m)) {
                return Some(m.clone());
            }
            let left = deadline.checked_duration_since(Instant::now())?;
            received = self
                .inner
                .changed
                .wait_timeout(received, left)
                .unwrap_or_else(|p| p.into_inner())
                .0;
        }
    }

    /// Unique names of the connected clients.
    #[must_use]
    pub fn client_names(&self) -> Vec<String> {
        lock(&self.inner.clients)
            .iter()
            .map(|c| c.name.clone())
            .collect()
    }

    /// The unique name owning the well-known `name`.
    #[must_use]
    pub fn owner_of(&self, name: &str) -> Option<String> {
        lock(&self.inner.names)
            .iter()
            .find(|(n, _)| n == name)
            .map(|(_, owner)| owner.clone())
    }

    /// Delivers `signal` to every connected client.
    pub fn emit(&self, mut signal: Message) {
        signal.serial = self.inner.serial.fetch_add(1, Ordering::Relaxed);
        signal.sender = Some("org.freedesktop.DBus".into());
        if let Ok(bytes) = signal.encode() {
            for c in lock(&self.inner.clients).iter() {
                let _ = lock(&c.writer).write_all(&bytes);
            }
        }
    }

    /// Writes `bytes` to every connected client exactly as given, to test messages a
    /// client cannot use.
    pub fn emit_raw(&self, bytes: &[u8]) {
        for c in lock(&self.inner.clients).iter() {
            let _ = lock(&c.writer).write_all(bytes);
        }
    }

    /// Calls a method on the client with unique name `client` and waits for its reply.
    ///
    /// # Errors
    /// [`DbusError::Remote`] for error replies, [`DbusError::Timeout`], or wire/I-O errors.
    pub fn call_client(
        &self,
        client: &str,
        mut call: Message,
        timeout: Duration,
    ) -> Result<Message, DbusError> {
        let target = lock(&self.inner.clients)
            .iter()
            .find(|c| c.name == client)
            .cloned()
            .ok_or(DbusError::Disconnected)?;
        call.serial = self.inner.serial.fetch_add(1, Ordering::Relaxed);
        call.sender = Some("org.freedesktop.DBus".into());
        let (tx, rx) = mpsc::channel();
        lock(&self.inner.waiting).insert((client.to_string(), call.serial), tx);
        lock(&target.writer).write_all(&call.encode()?)?;
        match rx.recv_timeout(timeout) {
            Ok(r) if r.kind == MessageType::Error => Err(DbusError::Remote {
                name: r.error_name.clone().unwrap_or_default(),
                message: r
                    .body
                    .first()
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .into(),
            }),
            Ok(r) => Ok(r),
            Err(_) => {
                lock(&self.inner.waiting).remove(&(client.to_string(), call.serial));
                Err(DbusError::Timeout)
            }
        }
    }

    /// Closes every client socket, as if the bus daemon had died.
    pub fn disconnect_all(&self) {
        for c in lock(&self.inner.clients).iter() {
            let _ = lock(&c.writer).shutdown(std::net::Shutdown::Both);
        }
    }
}

impl Drop for FakeBus {
    fn drop(&mut self) {
        self.inner.stop.store(true, Ordering::SeqCst);
        self.disconnect_all();
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn serve(inner: &Arc<Inner>, mut stream: UnixStream) {
    // Authentication: NUL, "AUTH EXTERNAL <hex>", then "BEGIN".
    let mut first = [0u8; 1];
    if stream.read_exact(&mut first).is_err() {
        return;
    }
    let read_line = |stream: &mut UnixStream| -> Option<String> {
        let mut line = Vec::new();
        let mut b = [0u8; 1];
        while !line.ends_with(b"\r\n") {
            stream.read_exact(&mut b).ok()?;
            line.push(b[0]);
        }
        Some(String::from_utf8_lossy(&line).into_owned())
    };
    let Some(auth) = read_line(&mut stream) else {
        return;
    };
    if inner.reject_auth || !auth.starts_with("AUTH EXTERNAL") {
        let _ = stream.write_all(b"REJECTED EXTERNAL\r\n");
        return;
    }
    if stream
        .write_all(b"OK 0123456789abcdef0123456789abcdef\r\n")
        .is_err()
    {
        return;
    }
    if read_line(&mut stream).as_deref() != Some("BEGIN\r\n") {
        return;
    }

    let name = format!(":1.{}", inner.next_client.fetch_add(1, Ordering::Relaxed));
    let Ok(writer) = stream.try_clone() else {
        return;
    };
    let client = Arc::new(Client {
        name: name.clone(),
        writer: Mutex::new(writer),
    });
    lock(&inner.clients).push(client.clone());

    loop {
        let mut prefix = [0u8; 16];
        if stream.read_exact(&mut prefix).is_err() {
            break;
        }
        let Ok(total) = Message::frame_len(&prefix) else {
            break;
        };
        let mut buf = vec![0u8; total];
        buf[..16].copy_from_slice(&prefix);
        if stream.read_exact(&mut buf[16..]).is_err() {
            break;
        }
        let Ok((mut m, _)) = Message::decode(&buf) else {
            break;
        };
        m.sender = Some(name.clone());
        match m.kind {
            MessageType::MethodReturn | MessageType::Error => {
                let waiter = m
                    .reply_serial
                    .and_then(|serial| lock(&inner.waiting).remove(&(name.clone(), serial)));
                if let Some(tx) = waiter {
                    let _ = tx.send(m);
                }
                continue;
            }
            _ => {}
        }
        lock(&inner.received).push(m.clone());
        inner.changed.notify_all();
        if m.kind != MessageType::MethodCall {
            continue;
        }
        let Some(reply) = answer(inner, &client, &m) else {
            continue;
        };
        let mut out = match reply {
            FakeReply::Return(body) => Message::method_return(&m, body),
            FakeReply::Error(n, t) => Message::error_reply(&m, &n, &t),
            FakeReply::Ignore => continue,
        };
        out.serial = inner.serial.fetch_add(1, Ordering::Relaxed);
        out.sender = Some("org.freedesktop.DBus".into());
        let sent = out
            .encode()
            .map(|bytes| lock(&client.writer).write_all(&bytes).is_ok())
            .unwrap_or(true);
        if !sent {
            break;
        }
    }
    lock(&inner.clients).retain(|c| c.name != name);
    lock(&inner.names).retain(|(_, owner)| *owner != name);
}

fn answer(inner: &Arc<Inner>, client: &Arc<Client>, m: &Message) -> Option<FakeReply> {
    if m.destination.as_deref() == Some("org.freedesktop.DBus") {
        let arg = m.body.first().and_then(Value::as_str).unwrap_or_default();
        return Some(match m.member.as_deref() {
            Some("Hello") => FakeReply::Return(vec![Value::str(client.name.clone())]),
            Some("RequestName") => {
                let mut names = lock(&inner.names);
                if names.iter().any(|(n, _)| n == arg) {
                    FakeReply::Return(vec![Value::U32(3)])
                } else {
                    names.push((arg.to_string(), client.name.clone()));
                    FakeReply::Return(vec![Value::U32(1)])
                }
            }
            Some("ReleaseName") => {
                lock(&inner.names).retain(|(n, _)| n != arg);
                FakeReply::Return(vec![Value::U32(1)])
            }
            Some("AddMatch" | "RemoveMatch") => FakeReply::Return(vec![]),
            Some("NameHasOwner") => FakeReply::Return(vec![Value::Bool(
                lock(&inner.names).iter().any(|(n, _)| n == arg)
                    || lock(&inner.clients).iter().any(|c| c.name == arg),
            )]),
            Some("GetNameOwner") => match lock(&inner.names).iter().find(|(n, _)| n == arg) {
                Some((_, owner)) => FakeReply::Return(vec![Value::str(owner.clone())]),
                None => FakeReply::Error(
                    "org.freedesktop.DBus.Error.NameHasNoOwner".into(),
                    format!("{arg} has no owner"),
                ),
            },
            _ => FakeReply::Error(
                "org.freedesktop.DBus.Error.UnknownMethod".into(),
                "unsupported by the fake bus".into(),
            ),
        });
    }
    let handler = lock(&inner.handler).clone();
    Some(match handler {
        Some(h) => h(m),
        None => FakeReply::Error(
            "org.freedesktop.DBus.Error.ServiceUnknown".into(),
            format!(
                "nothing is listening for {}",
                m.destination.as_deref().unwrap_or("?")
            ),
        ),
    })
}
