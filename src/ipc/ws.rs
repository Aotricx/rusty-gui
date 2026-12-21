//! RFC 6455 version 13, without extensions or subprotocol negotiation.
//! Each connection owns one blocking stream. Use [`WsConnection::recv`]
//! regularly to service peer pings and close requests.
//!
//! # Servers a browser can reach
//!
//! Any web page a person visits can open a WebSocket to any host, their own machine
//! included, and the browser sends their cookies along. Accept such connections with
//! [`WsConnection::accept_from`] and an [`OriginPolicy`] (or check the request yourself
//! with [`WsConnection::accept_if`]), never with [`WsConnection::accept`]; for a plain TCP
//! socket prefer [`WsConnection::accept_tcp`], which also bounds a silent peer. An allowed
//! origin is not a signed-in person: authenticate as well.
use super::{IpcError, base64_decode, base64_encode, http, is_retryable, sha1};
use IpcError::{Limit, Protocol};
use std::io::{self, Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::time::Duration;

/// Maximum size of both a frame and an entire reassembled data message.
pub const MAX_WS_MESSAGE_BYTES: usize = 16 * 1024 * 1024;
const GUID: &str = "258EAFA5-E914-47DA-95CA-C5AB0DC85B11";

/// A complete message or an individual control frame.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WsMessage {
    /// Valid UTF-8 text.
    Text(String),
    /// Arbitrary application bytes.
    Binary(Vec<u8>),
    /// Ping. Receiving this also sends a matching pong automatically.
    Ping(Vec<u8>),
    /// Pong.
    Pong(Vec<u8>),
    /// Close with an optional status and UTF-8 reason.
    Close(Option<(u16, String)>),
}

/// Client handshake parameters for [`WsConnection::connect_with_options`].
#[derive(Clone, PartialEq, Eq)]
pub struct WsHandshake {
    /// Origin-form request target such as `/socket?x=1`.
    pub path: String,
    /// Value of the Host header (`host` or `host:port`).
    pub host: String,
    /// Extra request headers. Handshake-controlled names are rejected.
    pub headers: Vec<(String, String)>,
    /// Offered `Sec-WebSocket-Protocol` values, in preference order.
    pub protocols: Vec<String>,
}

/// Redacts credentials: header values and the query are hidden and subprotocols, which some
/// services use to carry tokens, are only counted.
impl std::fmt::Debug for WsHandshake {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("WsHandshake")
            .field("path", &http::redact_target(&self.path))
            .field("host", &self.host)
            .field("headers", &http::redact_headers(&self.headers))
            .field("protocols", &self.protocols.len())
            .finish()
    }
}

impl WsHandshake {
    /// A handshake with no extra headers or subprotocols.
    pub fn new(path: impl Into<String>, host: impl Into<String>) -> Self {
        Self {
            path: path.into(),
            host: host.into(),
            headers: vec![],
            protocols: vec![],
        }
    }
}

macro_rules! refusals {
    ($($status:literal)*) => {
        [$((
            $status,
            concat!("WebSocket upgrade refused with status ", stringify!($status)),
        )),*]
    };
}

/// The statuses [`IpcError::upgrade_status`] can report.
const REFUSALS: [(u16, &str); 23] = refusals!(
    200 301 302 303 307 308 400 401 402 403 404 407 408 409 410 421 426 429 500 501 502 503 504
);

impl IpcError {
    /// The HTTP status a server answered a WebSocket handshake with instead of upgrading,
    /// so an expired token (401) can be told from a network fault. Reported for the usual
    /// redirect, client error and server error statuses.
    pub fn upgrade_status(&self) -> Option<u16> {
        let Protocol(message) = self else {
            return None;
        };
        REFUSALS
            .iter()
            .find(|(_, m)| m == message)
            .map(|(status, _)| *status)
    }
}

/// Which browser requests may open a WebSocket: an allow-list of `Origin` and `Host`
/// values for [`WsConnection::accept_from`]. Matching is exact apart from letter case, and
/// an empty list allows nothing.
///
/// Checking `Origin` stops other web sites from using a visitor's cookies; checking `Host`
/// stops DNS rebinding, where a hostile name is pointed at your server.
///
/// ```
/// use rusty_gui::ipc::OriginPolicy;
/// let policy = OriginPolicy::new()
///     .allow_origin("https://app.example.com")
///     .allow_host("relay.example.com");
/// ```
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct OriginPolicy {
    origins: Vec<String>,
    hosts: Vec<String>,
    without_origin: bool,
    handshake_timeout: Option<Duration>,
}

impl OriginPolicy {
    /// A policy that allows nothing yet.
    pub fn new() -> Self {
        Self::default()
    }

    /// Allows pages served from `origin`, written as browsers send it: scheme, host and
    /// any non-default port, such as `https://app.example.com`. The opaque origin `null`,
    /// which any sandboxed page can claim, never matches.
    pub fn allow_origin(mut self, origin: &str) -> Self {
        self.origins.push(origin.trim_end_matches('/').to_owned());
        self
    }

    /// Allows requests addressed to `host`, the `Host` header value: the server's own
    /// name with any non-default port, such as `127.0.0.1:8080`.
    pub fn allow_host(mut self, host: &str) -> Self {
        self.hosts.push(host.to_owned());
        self
    }

    /// Also allows requests with no `Origin` header. Browsers always send one, so this
    /// admits only programs, which can send any headers they like anyway.
    pub fn allow_missing_origin(mut self) -> Self {
        self.without_origin = true;
        self
    }

    /// Changes how long a peer may take over its handshake request once it has started
    /// to send it (ten seconds by default).
    pub fn with_handshake_timeout(mut self, timeout: Duration) -> Self {
        self.handshake_timeout = Some(timeout);
        self
    }

    fn handshake_timeout(&self) -> Duration {
        self.handshake_timeout.unwrap_or(http::REQUEST_HEAD_TIMEOUT)
    }

    /// Whether `request` satisfies the policy. Repeated `Origin` or `Host` headers never do.
    pub fn allows(&self, request: &http::HttpRequest) -> bool {
        let listed =
            |list: &[String], value: &str| list.iter().any(|item| item.eq_ignore_ascii_case(value));
        let host = matches!(
            http::single(&request.headers, "Host"),
            Ok(Some(host)) if listed(&self.hosts, host)
        );
        let origin = match http::single(&request.headers, "Origin") {
            Ok(Some(origin)) => origin != "null" && listed(&self.origins, origin),
            Ok(None) => self.without_origin,
            Err(_) => false,
        };
        host && origin
    }
}

fn accept_key(key: &str) -> String {
    base64_encode(&sha1(format!("{key}{GUID}").as_bytes()))
}

fn check_upgrade(headers: &[(String, String)]) -> Result<(), IpcError> {
    for (field, value) in [("Connection", "upgrade"), ("Upgrade", "websocket")] {
        if !http::values(headers, field)
            .flat_map(|s| s.split(','))
            .any(|s| s.trim_matches([' ', '\t']).eq_ignore_ascii_case(value))
        {
            return Err(Protocol("missing WebSocket upgrade"));
        }
    }
    if http::single(headers, "Transfer-Encoding")?.is_some()
        || !matches!(http::single(headers, "Content-Length")?, None | Some("0"))
    {
        return Err(Protocol("unexpected WebSocket handshake body"));
    }
    Ok(())
}

fn valid_code(code: u16) -> bool {
    matches!(code,1000..=1003|1007..=1014|3000..=4999)
}

/// Blocking WebSocket endpoint. After sending Close, read until peer Close,
/// then drop the connection.
///
/// A read timeout is not fatal: [`Self::recv`] returns an [`IpcError::Io`] of kind
/// `TimedOut` or `WouldBlock`, keeps what has arrived of the current message, and may be
/// called again. So a short read timeout lets one thread alternate between receiving and
/// sending. A dead peer looks the same as a quiet one, so ping it. After any other receive
/// or transport error, reconnect.
pub struct WsConnection<S: Read + Write> {
    stream: S,
    // Only clients mask. The entropy source must yield fresh bytes per frame.
    random: Option<Box<dyn Read + Send>>,
    fragmented: Option<(u8, Vec<u8>)>,
    /// The part of the next frame that has arrived.
    inbound: Vec<u8>,
    subprotocol: Option<String>,
    closing: bool,
    finished: bool,
}

impl WsConnection<TcpStream> {
    /// Connects with a ten-second per-operation timeout. Adjust it with
    /// [`Self::get_mut`] after upgrade. Uses the Unix OS random device.
    /// On other platforms use [`Self::connect_with_random`] with OS entropy.
    pub fn connect_tcp(addr: impl ToSocketAddrs, path: &str, host: &str) -> Result<Self, IpcError> {
        #[cfg(unix)]
        {
            let random = std::fs::File::open("/dev/urandom")?;
            let stream = http::dial(addr, Duration::from_secs(10))?;
            Self::connect_with_random(stream, path, host, random)
        }
        #[cfg(not(unix))]
        {
            let _ = (addr, path, host);
            Err(Protocol("provide system entropy via connect_with_random"))
        }
    }
}

impl WsConnection<TcpStream> {
    /// [`Self::accept_from`] for a TCP socket, with a silent peer bounded too: the
    /// handshake runs under read and write timeouts of at most the policy's handshake
    /// timeout. The socket's own timeouts are restored afterwards.
    pub fn accept_tcp(stream: TcpStream, policy: &OriginPolicy) -> Result<Self, IpcError> {
        let limit = policy.handshake_timeout();
        let (read, write) = (stream.read_timeout()?, stream.write_timeout()?);
        let within = |own: Option<Duration>| Some(own.map_or(limit, |own| own.min(limit)));
        stream.set_read_timeout(within(read))?;
        stream.set_write_timeout(within(write))?;
        let connection = Self::accept_from(stream, policy)?;
        connection.stream.set_read_timeout(read)?;
        connection.stream.set_write_timeout(write)?;
        Ok(connection)
    }
}

impl<S: Read + Write> WsConnection<S> {
    fn new(stream: S, random: Option<Box<dyn Read + Send>>) -> Self {
        Self {
            stream,
            random,
            fragmented: None,
            inbound: Vec::new(),
            subprotocol: None,
            closing: false,
            finished: false,
        }
    }

    /// Runs the client handshake over a connected stream. Supply a strong,
    /// unpredictable byte source for the nonce and every frame mask.
    pub fn connect_with_random(
        stream: S,
        path: &str,
        host: &str,
        random: impl Read + Send + 'static,
    ) -> Result<Self, IpcError> {
        Self::connect_with_options(stream, &WsHandshake::new(path, host), random)
    }

    /// Like [`Self::connect_with_random`] with extra request headers (for example
    /// `Authorization` or `Origin`) and offered subprotocols. A response that
    /// selects a subprotocol that was not offered is rejected.
    pub fn connect_with_options(
        mut stream: S,
        options: &WsHandshake,
        mut random: impl Read + Send + 'static,
    ) -> Result<Self, IpcError> {
        let (path, host) = (options.path.as_str(), options.host.as_str());
        http::check_target(path)?;
        http::check_host(host)?;
        if !path.starts_with('/') || host.len() + path.len() + 200 > http::MAX_HTTP_HEADER_BYTES {
            return Err(Protocol("invalid WebSocket endpoint"));
        }
        let mut nonce = [0; 16];
        random.read_exact(&mut nonce)?;
        let key = base64_encode(&nonce);
        let mut head = format!(
            "GET {path} HTTP/1.1\r\nHost: {host}\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Key: {key}\r\nSec-WebSocket-Version: 13\r\n"
        );
        for (name, value) in &options.headers {
            let reserved = [
                "host",
                "upgrade",
                "connection",
                "sec-websocket-key",
                "sec-websocket-version",
                "sec-websocket-protocol",
                "sec-websocket-extensions",
                "content-length",
                "transfer-encoding",
            ];
            if reserved.iter().any(|r| name.eq_ignore_ascii_case(r))
                || name.is_empty()
                || !name
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"!#$%&'*+-.^_|~".contains(&b))
                || value.bytes().any(|b| b.is_ascii_control() && b != b'\t')
            {
                return Err(Protocol("invalid WebSocket handshake header"));
            }
            head.push_str(&format!("{name}: {value}\r\n"));
        }
        if !options.protocols.is_empty() {
            for p in &options.protocols {
                if p.is_empty()
                    || !p
                        .bytes()
                        .all(|b| b.is_ascii_graphic() && !b"()<>@,;:\\\"/[]?={}".contains(&b))
                {
                    return Err(Protocol("invalid WebSocket subprotocol"));
                }
            }
            head.push_str(&format!(
                "Sec-WebSocket-Protocol: {}\r\n",
                options.protocols.join(", ")
            ));
        }
        head.push_str("\r\n");
        if head.len() > http::MAX_HTTP_HEADER_BYTES {
            return Err(Protocol("invalid WebSocket endpoint"));
        }
        stream.write_all(head.as_bytes())?;
        stream.flush()?;
        let res = http::response_head(&mut stream)?;
        if res.status != 101 {
            return Err(Protocol(
                REFUSALS
                    .iter()
                    .find(|(status, _)| *status == res.status)
                    .map_or("WebSocket upgrade refused", |&(_, message)| message),
            ));
        }
        check_upgrade(&res.headers)?;
        let selected = http::single(&res.headers, "Sec-WebSocket-Protocol")?.map(str::to_owned);
        if http::single(&res.headers, "Sec-WebSocket-Accept")? != Some(accept_key(&key).as_str())
            || res.header("Sec-WebSocket-Extensions").is_some()
            || selected
                .as_ref()
                .is_some_and(|s| !options.protocols.iter().any(|p| p == s))
        {
            return Err(Protocol("invalid WebSocket handshake response"));
        }
        let mut conn = Self::new(stream, Some(Box::new(random)));
        conn.subprotocol = selected;
        Ok(conn)
    }

    /// The subprotocol the server selected during the client handshake.
    pub fn subprotocol(&self) -> Option<&str> {
        self.subprotocol.as_deref()
    }

    /// Sends one text or binary message split into frames of at most
    /// `fragment_size` payload bytes (RFC 6455 section 5.4). Control frames
    /// cannot be fragmented.
    pub fn send_fragmented(
        &mut self,
        message: &WsMessage,
        fragment_size: usize,
    ) -> Result<(), IpcError> {
        if self.finished || self.closing {
            return Err(Protocol("WebSocket closing"));
        }
        let (opcode, data): (u8, &[u8]) = match message {
            WsMessage::Text(s) => (1, s.as_bytes()),
            WsMessage::Binary(b) => (2, b),
            _ => return Err(Protocol("only data messages can be fragmented")),
        };
        if fragment_size == 0 || data.len() > MAX_WS_MESSAGE_BYTES {
            return Err(Limit("WebSocket payload"));
        }
        let count = data.len().div_ceil(fragment_size).max(1);
        for (i, chunk) in data
            .chunks(fragment_size)
            .chain(data.is_empty().then_some(&[][..]))
            .enumerate()
        {
            let op = if i == 0 { opcode } else { 0 };
            self.write_frame_fin(op, chunk, i + 1 == count)?;
        }
        Ok(())
    }

    /// Accepts an upgrade **whatever its `Origin` and `Host`**. Only for peers a web page
    /// cannot reach, such as a Unix socket. For anything a browser can reach, a loopback
    /// port included, use [`Self::accept_from`].
    pub fn accept(stream: S) -> Result<Self, IpcError> {
        Self::accept_if(stream, |_| true)
    }

    /// Accepts an upgrade that `policy` allows, answering any other with `403 Forbidden`.
    /// This is the way to accept connections a browser can make.
    ///
    /// A request that has not fully arrived within the policy's handshake timeout of its
    /// first byte fails, however slowly it drips. A peer that sends nothing is bounded
    /// only by the stream's own read timeout: set one first, or use
    /// [`WsConnection::accept_tcp`] for a TCP socket.
    pub fn accept_from(stream: S, policy: &OriginPolicy) -> Result<Self, IpcError> {
        Self::upgrade(
            stream,
            policy.handshake_timeout(),
            |request| policy.allows(request),
            Some("WebSocket origin or host not allowed"),
        )
    }

    /// Checks request metadata with a caller-supplied policy before upgrading.
    pub fn accept_if(
        stream: S,
        allow: impl FnOnce(&http::HttpRequest) -> bool,
    ) -> Result<Self, IpcError> {
        Self::upgrade(stream, http::REQUEST_HEAD_TIMEOUT, allow, None)
    }

    /// The server handshake. With `forbidden`, a request `allow` turns down is answered
    /// with a 403 and reported with that message.
    fn upgrade(
        mut stream: S,
        limit: Duration,
        allow: impl FnOnce(&http::HttpRequest) -> bool,
        forbidden: Option<&'static str>,
    ) -> Result<Self, IpcError> {
        let req = http::request_head_within(&mut stream, limit)?;
        check_upgrade(&req.headers)?;
        let key = http::single(&req.headers, "Sec-WebSocket-Key")?
            .ok_or(Protocol("missing WebSocket key"))?;
        if req.method != http::HttpMethod::Get
            || !req.path.starts_with('/')
            || http::single(&req.headers, "Sec-WebSocket-Version")? != Some("13")
            || key.len() != 24
            || base64_decode(key)?.len() != 16
        {
            return Err(Protocol("rejected WebSocket upgrade"));
        }
        if !allow(&req) {
            let Some(message) = forbidden else {
                return Err(Protocol("rejected WebSocket upgrade"));
            };
            // Best effort: the refusal stands whether or not the peer reads it.
            let _ = stream.write_all(
                b"HTTP/1.1 403 Forbidden\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
            );
            let _ = stream.flush();
            return Err(Protocol(message));
        }
        write!(
            stream,
            "HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Accept: {}\r\n\r\n",
            accept_key(key)
        )?;
        stream.flush()?;
        Ok(Self::new(stream, None))
    }

    /// Accesses transport settings. Direct I/O can desynchronize framing.
    pub fn get_mut(&mut self) -> &mut S {
        &mut self.stream
    }

    /// Sends and flushes one message, validating all sizes before writing.
    pub fn send(&mut self, message: &WsMessage) -> Result<(), IpcError> {
        if self.finished || self.closing {
            return Err(Protocol("WebSocket closing"));
        }
        let mut close = Vec::new();
        let (opcode, data): (u8, &[u8]) = match message {
            WsMessage::Text(s) => (1, s.as_bytes()),
            WsMessage::Binary(b) => (2, b),
            WsMessage::Ping(b) => (9, b),
            WsMessage::Pong(b) => (10, b),
            WsMessage::Close(reason) => {
                if let Some((code, text)) = reason {
                    if !valid_code(*code) || text.len() > 123 {
                        return Err(Protocol("invalid close status or reason"));
                    }
                    close.extend_from_slice(&code.to_be_bytes());
                    close.extend_from_slice(text.as_bytes());
                }
                (8, &close)
            }
        };
        if data.len() > MAX_WS_MESSAGE_BYTES || (opcode >= 8 && data.len() > 125) {
            return Err(Limit("WebSocket payload"));
        }
        self.write_frame(opcode, data)?;
        self.closing = opcode == 8;
        Ok(())
    }

    fn write_frame(&mut self, opcode: u8, data: &[u8]) -> Result<(), IpcError> {
        self.write_frame_fin(opcode, data, true)
    }

    fn write_frame_fin(&mut self, opcode: u8, data: &[u8], fin: bool) -> Result<(), IpcError> {
        let mask = if self.random.is_some() { 128 } else { 0 };
        // Header and payload go out in one write: two small writes wait on the peer's ACK.
        let mut frame = Vec::with_capacity(14 + data.len());
        frame.push(if fin { 128 } else { 0 } | opcode);
        match data.len() {
            n @ 0..=125 => frame.push(mask | n as u8),
            n @ 126..=65535 => {
                frame.push(mask | 126);
                frame.extend_from_slice(&(n as u16).to_be_bytes());
            }
            n => {
                frame.push(mask | 127);
                frame.extend_from_slice(&(n as u64).to_be_bytes());
            }
        }
        // A partial write poisons the connection.
        self.finished = true;
        if let Some(random) = &mut self.random {
            let mut key = [0; 4];
            random.read_exact(&mut key)?;
            frame.extend_from_slice(&key);
            frame.extend(data.iter().zip(key.iter().cycle()).map(|(b, k)| b ^ k));
        } else {
            frame.extend_from_slice(data);
        }
        self.stream.write_all(&frame)?;
        self.stream.flush()?;
        self.finished = false;
        Ok(())
    }

    /// Receives a message, reassembling fragments across control frames.
    /// Returns Ping after replying, and Close after completing the handshake.
    pub fn recv(&mut self) -> Result<WsMessage, IpcError> {
        if self.finished {
            return Err(Protocol("WebSocket closed"));
        }
        let result = self.read_message();
        if let Err(err) = &result {
            // `finished` is already set when the failure was a partial write.
            if !self.finished && matches!(err, IpcError::Io(e) if is_retryable(e.kind())) {
                return result;
            }
            if !self.closing && !self.finished && !matches!(err, IpcError::Io(_)) {
                let code: u16 = match err {
                    Limit(_) => 1009,
                    Protocol("invalid WebSocket UTF-8") => 1007,
                    _ => 1002,
                };
                let _ = self.write_frame(8, &code.to_be_bytes());
            }
            self.finished = true;
        }
        result
    }

    /// Reads until `inbound` holds `n` bytes, never past them. What has arrived is kept
    /// when a read fails.
    fn fill(&mut self, n: usize) -> Result<(), IpcError> {
        while self.inbound.len() < n {
            let have = self.inbound.len();
            // Grow as bytes arrive, not by what the peer's length field promises.
            self.inbound.resize(n.min(have + 65536), 0);
            match self.stream.read(&mut self.inbound[have..]) {
                Ok(0) => {
                    self.inbound.truncate(have);
                    return Err(IpcError::Io(io::ErrorKind::UnexpectedEof.into()));
                }
                Ok(got) => self.inbound.truncate(have + got),
                Err(e) => {
                    self.inbound.truncate(have);
                    if e.kind() != io::ErrorKind::Interrupted {
                        return Err(e.into());
                    }
                }
            }
        }
        Ok(())
    }

    fn read_message(&mut self) -> Result<WsMessage, IpcError> {
        loop {
            self.fill(2)?;
            let (first, second) = (self.inbound[0], self.inbound[1]);
            let fin = first & 128 != 0;
            let opcode = first & 15;
            let masked = second & 128 != 0;
            if first & 112 != 0 || masked == self.random.is_some() || !matches!(opcode,0..=2|8..=10)
            {
                return Err(Protocol("invalid WebSocket frame header"));
            }
            let tag = second & 127;
            if opcode >= 8 && (!fin || tag > 125) {
                return Err(Protocol("invalid control frame"));
            }
            if opcode < 8 && (opcode == 0) != self.fragmented.is_some() {
                return Err(Protocol("incorrect continuation"));
            }
            let extended = match tag {
                126 => 2,
                127 => 8,
                _ => 0,
            };
            self.fill(2 + extended)?;
            let len = if extended == 0 {
                u64::from(tag)
            } else {
                self.inbound[2..2 + extended]
                    .iter()
                    .fold(0u64, |n, &b| (n << 8) | u64::from(b))
            };
            if (tag == 126 && len < 126)
                || (tag == 127 && !(65536..=i64::MAX as u64).contains(&len))
            {
                return Err(Protocol("invalid WebSocket length encoding"));
            }
            let start = match &self.fragmented {
                Some((_, bytes)) if opcode == 0 => bytes.len(),
                _ => 0,
            };
            if len > (MAX_WS_MESSAGE_BYTES - start) as u64 {
                return Err(Limit("WebSocket message"));
            }
            let header = 2 + extended + if masked { 4 } else { 0 };
            self.fill(header + len as usize)?;
            let mut payload = std::mem::take(&mut self.inbound);
            if masked {
                let mut key = [0; 4];
                key.copy_from_slice(&payload[header - 4..header]);
                for (i, b) in payload[header..].iter_mut().enumerate() {
                    *b ^= key[i % 4];
                }
            }
            payload.drain(..header);
            let (kind, bytes) = if opcode == 0 {
                let (kind, mut bytes) =
                    self.fragmented.take().ok_or(Protocol("missing fragment"))?;
                bytes.append(&mut payload);
                (kind, bytes)
            } else {
                (opcode, payload)
            };
            if !fin {
                self.fragmented = Some((kind, bytes));
                continue;
            }
            return match kind {
                1 => Ok(WsMessage::Text(text(bytes)?)),
                2 => Ok(WsMessage::Binary(bytes)),
                8 => {
                    let reason = match bytes.as_slice() {
                        [] => None,
                        [a, b, rest @ ..] if valid_code(u16::from_be_bytes([*a, *b])) => {
                            Some((u16::from_be_bytes([*a, *b]), text(rest.to_vec())?))
                        }
                        _ => return Err(Protocol("invalid close frame")),
                    };
                    if !self.closing {
                        self.write_frame(8, &bytes)?;
                    }
                    self.finished = true;
                    Ok(WsMessage::Close(reason))
                }
                9 => {
                    self.write_frame(10, &bytes)?;
                    Ok(WsMessage::Ping(bytes))
                }
                10 => Ok(WsMessage::Pong(bytes)),
                _ => Err(Protocol("unknown WebSocket opcode")),
            };
        }
    }
}

fn text(bytes: Vec<u8>) -> Result<String, IpcError> {
    String::from_utf8(bytes).map_err(|_| Protocol("invalid WebSocket UTF-8"))
}
