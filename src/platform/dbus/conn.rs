//! A non-blocking D-Bus connection that integrates with an external `poll` loop.
use super::address::{Address, parse_address_list};
use super::auth::{AuthProgress, ClientAuth, current_uid};
use super::message::{Message, MessageType};
use super::types::Value;
use super::{Error, Result, protocol};
use std::collections::VecDeque;
use std::io::{Read, Write};
use std::os::fd::{AsRawFd, RawFd};
use std::os::unix::net::UnixStream;
use std::time::{Duration, Instant};

/// Largest amount buffered for unsent data before the connection is considered stuck.
const MAX_OUTBOUND: usize = 32 * 1024 * 1024;

/// A D-Bus connection. After construction the socket is non-blocking: call
/// [`Connection::pump`] when its fd is readable (or writable if
/// [`Connection::wants_write`]), then drain [`Connection::next_message`].
#[derive(Debug)]
pub struct Connection {
    stream: UnixStream,
    rbuf: Vec<u8>,
    wbuf: Vec<u8>,
    inbox: VecDeque<Message>,
    next_serial: u32,
    unique_name: Option<String>,
    guid: String,
}

impl Connection {
    /// Connects to the first reachable address in `list`, authenticates with `EXTERNAL`
    /// (blocking, bounded by `timeout`) and switches to non-blocking mode. Does not say
    /// `Hello`; see [`Connection::hello`].
    pub fn connect(list: &str, timeout: Duration) -> Result<Self> {
        let mut last = Error::Address("empty address list".into());
        for addr in parse_address_list(list)? {
            match addr.connect().and_then(|s| Self::from_stream(s, timeout)) {
                Ok(c) => return Ok(c),
                Err(e) => last = e,
            }
        }
        Err(last)
    }

    /// Connects to one parsed address.
    pub fn connect_address(addr: &Address, timeout: Duration) -> Result<Self> {
        Self::from_stream(addr.connect()?, timeout)
    }

    /// Runs client authentication over `stream`, then wraps it.
    pub fn from_stream(mut stream: UnixStream, timeout: Duration) -> Result<Self> {
        stream.set_read_timeout(Some(timeout))?;
        stream.set_write_timeout(Some(timeout))?;
        let mut auth = ClientAuth::new(current_uid());
        stream.write_all(&auth.start())?;
        let deadline = Instant::now() + timeout;
        let mut buf = Vec::new();
        let guid = loop {
            let Some(end) = buf.windows(2).position(|w| w == b"\r\n") else {
                if Instant::now() > deadline || buf.len() > 4096 {
                    return Err(Error::Timeout);
                }
                let mut chunk = [0u8; 256];
                let n = stream.read(&mut chunk)?;
                if n == 0 {
                    return Err(Error::Disconnected);
                }
                buf.extend_from_slice(&chunk[..n]);
                continue;
            };
            let line = String::from_utf8_lossy(&buf[..end]).into_owned();
            buf.drain(..end + 2);
            match auth.feed(&line)? {
                AuthProgress::Send(bytes) => stream.write_all(&bytes)?,
                AuthProgress::Done(bytes, guid) => {
                    stream.write_all(&bytes)?;
                    break guid;
                }
            }
        };
        let mut conn = Self::from_authenticated(stream)?;
        conn.guid = guid;
        // Anything the server sent right after OK is already message data.
        conn.rbuf = buf;
        Ok(conn)
    }

    /// Wraps a stream that is already past the auth phase (used for peer-to-peer tests).
    pub fn from_authenticated(stream: UnixStream) -> Result<Self> {
        stream.set_read_timeout(None)?;
        stream.set_write_timeout(None)?;
        stream.set_nonblocking(true)?;
        Ok(Self {
            stream,
            rbuf: Vec::new(),
            wbuf: Vec::new(),
            inbox: VecDeque::new(),
            next_serial: 1,
            unique_name: None,
            guid: String::new(),
        })
    }

    /// Server GUID reported during authentication.
    #[must_use]
    pub fn guid(&self) -> &str {
        &self.guid
    }

    /// This connection's unique bus name, once [`Connection::hello`] succeeded.
    #[must_use]
    pub fn unique_name(&self) -> Option<&str> {
        self.unique_name.as_deref()
    }

    /// File descriptor to register with `poll(2)` for readability.
    #[must_use]
    pub fn raw_fd(&self) -> RawFd {
        self.stream.as_raw_fd()
    }

    /// Whether unsent bytes remain (also poll for writability).
    #[must_use]
    pub fn wants_write(&self) -> bool {
        !self.wbuf.is_empty()
    }

    /// Allocates the next serial (never zero).
    pub fn allocate_serial(&mut self) -> u32 {
        let s = self.next_serial;
        self.next_serial = self.next_serial.checked_add(1).unwrap_or(1);
        s
    }

    /// Queues `msg` (assigning a serial if it has none), writes what the socket accepts, and
    /// returns the serial. Never blocks.
    pub fn send(&mut self, mut msg: Message) -> Result<u32> {
        if msg.serial == 0 {
            msg.serial = self.allocate_serial();
        }
        let bytes = msg.encode()?;
        if self.wbuf.len() + bytes.len() > MAX_OUTBOUND {
            return protocol("outbound queue full");
        }
        self.wbuf.extend_from_slice(&bytes);
        self.flush()?;
        Ok(msg.serial)
    }

    /// Writes as much queued data as the socket accepts.
    pub fn flush(&mut self) -> Result<()> {
        while !self.wbuf.is_empty() {
            match self.stream.write(&self.wbuf) {
                Ok(0) => return Err(Error::Disconnected),
                Ok(n) => {
                    self.wbuf.drain(..n);
                }
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => break,
                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
                Err(e) => return Err(Error::Io(e)),
            }
        }
        Ok(())
    }

    /// Reads everything currently available and decodes complete messages into the inbox.
    /// Returns `Err(Disconnected)` on EOF.
    pub fn pump(&mut self) -> Result<()> {
        self.flush()?;
        let mut eof = false;
        let mut chunk = [0u8; 8192];
        loop {
            match self.stream.read(&mut chunk) {
                Ok(0) => {
                    eof = true;
                    break;
                }
                Ok(n) => {
                    self.rbuf.extend_from_slice(&chunk[..n]);
                    if self.rbuf.len() > 256 * 1024 {
                        self.decode_buffered()?;
                    }
                }
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => break,
                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
                Err(e) => return Err(Error::Io(e)),
            }
        }
        self.decode_buffered()?;
        if eof {
            Err(Error::Disconnected)
        } else {
            Ok(())
        }
    }

    fn decode_buffered(&mut self) -> Result<()> {
        loop {
            let Some(total) = Message::frame_len(&self.rbuf)? else {
                return Ok(());
            };
            if self.rbuf.len() < total {
                return Ok(());
            }
            let msg = Message::decode(&self.rbuf[..total]);
            self.rbuf.drain(..total);
            self.inbox.push_back(msg?);
        }
    }

    /// Pops the next received message.
    pub fn next_message(&mut self) -> Option<Message> {
        self.inbox.pop_front()
    }

    /// Sends `call` and waits (polling the socket, up to `timeout`) for its reply. Unrelated
    /// messages stay queued in order. Intended for start-up only.
    pub fn call_blocking(&mut self, call: Message, timeout: Duration) -> Result<Vec<Value>> {
        let serial = self.send(call)?;
        let deadline = Instant::now() + timeout;
        loop {
            // A reply that arrived just before EOF must still be delivered.
            let pumped = self.pump();
            if let Some(i) = self
                .inbox
                .iter()
                .position(|m| m.reply_serial == Some(serial) && m.kind != MessageType::MethodCall)
            {
                let Some(reply) = self.inbox.remove(i) else {
                    return protocol("reply vanished");
                };
                return match reply.kind {
                    MessageType::Error => Err(Error::Remote {
                        name: reply.error_name.unwrap_or_default(),
                        message: reply
                            .body
                            .first()
                            .and_then(Value::as_str)
                            .unwrap_or_default()
                            .to_owned(),
                    }),
                    _ => Ok(reply.body),
                };
            }
            pumped?;
            if Instant::now() >= deadline {
                return Err(Error::Timeout);
            }
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    /// Performs `org.freedesktop.DBus.Hello` and records the unique name.
    pub fn hello(&mut self, timeout: Duration) -> Result<String> {
        let call = Message::method_call(
            Some("org.freedesktop.DBus"),
            "/org/freedesktop/DBus",
            Some("org.freedesktop.DBus"),
            "Hello",
        );
        let body = self.call_blocking(call, timeout)?;
        let Some(name) = body.first().and_then(Value::as_str) else {
            return protocol("Hello reply lacks a name");
        };
        self.unique_name = Some(name.to_owned());
        Ok(name.to_owned())
    }
}
