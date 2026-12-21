//! RFC 6455 version 13, without extensions or subprotocol negotiation.
//! Each connection owns one blocking stream. Use [`WsConnection::recv`]
//! regularly to service peer pings and close requests.
use super::{IpcError, base64_decode, base64_encode, http, sha1};
use IpcError::{Limit, Protocol};
use std::io::{Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
#[cfg(unix)]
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
#[derive(Debug, Clone, PartialEq, Eq)]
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
/// then drop the connection. After a receive or transport error, reconnect.
pub struct WsConnection<S: Read + Write> {
    stream: S,
    // Only clients mask. The entropy source must yield fresh bytes per frame.
    random: Option<Box<dyn Read + Send>>,
    fragmented: Option<(u8, Vec<u8>)>,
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

impl<S: Read + Write> WsConnection<S> {
    fn new(stream: S, random: Option<Box<dyn Read + Send>>) -> Self {
        Self {
            stream,
            random,
            fragmented: None,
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
        check_upgrade(&res.headers)?;
        let selected = http::single(&res.headers, "Sec-WebSocket-Protocol")?.map(str::to_owned);
        if res.status != 101
            || http::single(&res.headers, "Sec-WebSocket-Accept")?
                != Some(accept_key(&key).as_str())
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

    /// Accepts an upgrade from a trusted peer. For browser-facing services
    /// use [`Self::accept_if`] to restrict Origin, Host and path before upgrading.
    pub fn accept(stream: S) -> Result<Self, IpcError> {
        Self::accept_if(stream, |_| true)
    }

    /// Checks request metadata with a caller-supplied policy before upgrading.
    pub fn accept_if(
        mut stream: S,
        allow: impl FnOnce(&http::HttpRequest) -> bool,
    ) -> Result<Self, IpcError> {
        let req = http::request_head(&mut stream)?;
        check_upgrade(&req.headers)?;
        let key = http::single(&req.headers, "Sec-WebSocket-Key")?
            .ok_or(Protocol("missing WebSocket key"))?;
        if req.method != http::HttpMethod::Get
            || !req.path.starts_with('/')
            || http::single(&req.headers, "Sec-WebSocket-Version")? != Some("13")
            || key.len() != 24
            || base64_decode(key)?.len() != 16
            || !allow(&req)
        {
            return Err(Protocol("rejected WebSocket upgrade"));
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
        let mut head = Vec::with_capacity(14);
        head.push(if fin { 128 } else { 0 } | opcode);
        match data.len() {
            n @ 0..=125 => head.push(mask | n as u8),
            n @ 126..=65535 => {
                head.push(mask | 126);
                head.extend_from_slice(&(n as u16).to_be_bytes());
            }
            n => {
                head.push(mask | 127);
                head.extend_from_slice(&(n as u64).to_be_bytes());
            }
        }
        // A partial write poisons the connection.
        self.finished = true;
        if let Some(random) = &mut self.random {
            let mut key = [0; 4];
            random.read_exact(&mut key)?;
            head.extend_from_slice(&key);
            self.stream.write_all(&head)?;
            let mut buf = [0; 8192];
            for chunk in data.chunks(buf.len()) {
                for (i, &b) in chunk.iter().enumerate() {
                    buf[i] = b ^ key[i % 4];
                }
                self.stream.write_all(&buf[..chunk.len()])?;
            }
        } else {
            self.stream.write_all(&head)?;
            self.stream.write_all(data)?;
        }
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

    fn read<const N: usize>(&mut self) -> Result<[u8; N], IpcError> {
        let mut buf = [0; N];
        self.stream.read_exact(&mut buf)?;
        Ok(buf)
    }

    fn read_message(&mut self) -> Result<WsMessage, IpcError> {
        loop {
            let [first, second] = self.read()?;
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
            let len = match tag {
                126 => u16::from_be_bytes(self.read()?) as u64,
                127 => u64::from_be_bytes(self.read()?),
                n => n as u64,
            };
            if (tag == 126 && len < 126)
                || (tag == 127 && !(65536..=i64::MAX as u64).contains(&len))
            {
                return Err(Protocol("invalid WebSocket length encoding"));
            }
            let (kind, mut bytes) = if opcode == 0 {
                self.fragmented.take().ok_or(Protocol("missing fragment"))?
            } else {
                (opcode, Vec::new())
            };
            let start = bytes.len();
            if len > (MAX_WS_MESSAGE_BYTES - start) as u64 {
                return Err(Limit("WebSocket message"));
            }
            let key = if masked {
                Some(self.read::<4>()?)
            } else {
                None
            };
            bytes.resize(start + len as usize, 0);
            self.stream.read_exact(&mut bytes[start..])?;
            if let Some(key) = key {
                for (i, b) in bytes[start..].iter_mut().enumerate() {
                    *b ^= key[i % 4];
                }
            }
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
