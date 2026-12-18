//! Blocking client networking over the operating system's TLS stack.
//!
//! | Module | Purpose |
//! |---|---|
//! | [`tls`] | [`tls::TlsStream`] with certificate and hostname verification from the OS trust store |
//! | [`https`] | HTTP/1.1 client with chunked decoding and caller-controlled redirects |
//! | [`sse`] | Server-Sent Events reader and resilient-stream helper |
//! | [`ws`] | RFC 6455 client over `wss://` or `ws://` built on [`crate::ipc::WsConnection`] |
//!
//! All calls block. Run them on a worker or [`crate::runtime::Task::blocking`]
//! from a reactive app. Nothing here is bundled: TLS is provided by Network.framework
//! on macOS, SChannel on Windows and a runtime-loaded system OpenSSL on other Unix
//! systems, so verification follows the platform's own trust decisions.

pub mod https;
pub mod sse;
pub mod tls;
pub mod ws;

use crate::ipc::IpcError;
use std::io::{self, Read, Write};
use std::net::TcpStream;
use std::time::Duration;

pub use https::{HttpsClient, RedirectPolicy, Request, Response, StreamingResponse};
pub use sse::{SseEvent, SseReader, SseStream};
pub use tls::{TlsConfig, TlsError, TlsStream, TlsVersion};
pub use ws::{WsClientConfig, connect_ws};

/// URL scheme understood by this module.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Scheme {
    /// `http`
    Http,
    /// `https`
    Https,
    /// `ws`
    Ws,
    /// `wss`
    Wss,
}

impl Scheme {
    /// Whether the scheme runs over TLS.
    pub fn is_secure(self) -> bool {
        matches!(self, Self::Https | Self::Wss)
    }

    /// The default port for the scheme.
    pub fn default_port(self) -> u16 {
        if self.is_secure() { 443 } else { 80 }
    }

    /// The scheme's text form.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Http => "http",
            Self::Https => "https",
            Self::Ws => "ws",
            Self::Wss => "wss",
        }
    }
}

/// A parsed absolute `http`, `https`, `ws` or `wss` URL without user info or fragment.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Url {
    /// Scheme.
    pub scheme: Scheme,
    /// Host name or IP literal, without brackets.
    pub host: String,
    /// TCP port (the scheme default when omitted).
    pub port: u16,
    /// Origin-form target: path and optional query, always starting with `/`.
    pub path: String,
}

impl Url {
    /// Parses an absolute URL. User info is rejected, the fragment is dropped,
    /// and the target must consist of printable ASCII (encode it first).
    pub fn parse(text: &str) -> Result<Self, IpcError> {
        let bad = IpcError::Protocol("invalid URL");
        let (scheme, rest) = text
            .split_once("://")
            .ok_or(IpcError::Protocol("invalid URL"))?;
        let scheme = match scheme.to_ascii_lowercase().as_str() {
            "http" => Scheme::Http,
            "https" => Scheme::Https,
            "ws" => Scheme::Ws,
            "wss" => Scheme::Wss,
            _ => return Err(IpcError::Protocol("unsupported URL scheme")),
        };
        let rest = rest.split('#').next().unwrap_or_default();
        let end = rest.find(['/', '?']).unwrap_or(rest.len());
        let (authority, tail) = rest.split_at(end);
        if authority.contains('@') {
            return Err(IpcError::Protocol("URL user info is not supported"));
        }
        let (host, port) = if let Some(v6) = authority.strip_prefix('[') {
            let (host, after) = v6.split_once(']').ok_or(bad)?;
            match after {
                "" => (host, None),
                p => (
                    host,
                    Some(
                        p.strip_prefix(':')
                            .ok_or(IpcError::Protocol("invalid URL"))?,
                    ),
                ),
            }
        } else {
            match authority.rsplit_once(':') {
                Some((h, p)) => (h, Some(p)),
                None => (authority, None),
            }
        };
        let port = match port {
            None => scheme.default_port(),
            Some(p) if !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()) => p
                .parse::<u16>()
                .ok()
                .filter(|p| *p != 0)
                .ok_or(IpcError::Protocol("invalid URL port"))?,
            Some(_) => return Err(IpcError::Protocol("invalid URL port")),
        };
        if host.is_empty()
            || !host
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"-._:%".contains(&b))
        {
            return Err(IpcError::Protocol("invalid URL host"));
        }
        let path = match tail {
            "" => "/".to_owned(),
            t if t.starts_with('?') => format!("/{t}"),
            t => t.to_owned(),
        };
        crate::ipc::check_request_target(&path)?;
        Ok(Self {
            scheme,
            host: host.to_ascii_lowercase(),
            port,
            path,
        })
    }

    /// Resolves a `Location`-style reference (absolute, `//host/…`, `/path`,
    /// `?query` or relative path) against this URL.
    pub fn join(&self, reference: &str) -> Result<Self, IpcError> {
        let reference = reference.trim();
        if reference.contains("://") {
            return Self::parse(reference);
        }
        if let Some(rest) = reference.strip_prefix("//") {
            return Self::parse(&format!("{}://{rest}", self.scheme.as_str()));
        }
        let reference = reference.split('#').next().unwrap_or_default();
        let path = if reference.starts_with('/') {
            reference.to_owned()
        } else if let Some(q) = reference.strip_prefix('?') {
            format!("{}?{q}", self.path.split('?').next().unwrap_or("/"))
        } else {
            let base = self.path.split('?').next().unwrap_or("/");
            let dir = &base[..base.rfind('/').map_or(0, |i| i + 1)];
            format!("{dir}{reference}")
        };
        let mut out = self.clone();
        out.path = normalize_path(&path);
        crate::ipc::check_request_target(&out.path)?;
        Ok(out)
    }

    /// Whether both URLs share scheme, host and port (the unit that credentials
    /// may be sent to).
    pub fn same_origin(&self, other: &Self) -> bool {
        self.scheme.is_secure() == other.scheme.is_secure()
            && self.host == other.host
            && self.port == other.port
    }

    /// The value for a `Host` header.
    pub fn host_header(&self) -> String {
        let host = if self.host.contains(':') {
            format!("[{}]", self.host)
        } else {
            self.host.clone()
        };
        if self.port == self.scheme.default_port() {
            host
        } else {
            format!("{host}:{}", self.port)
        }
    }
}

impl std::fmt::Display for Url {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "{}://{}{}",
            self.scheme.as_str(),
            self.host_header(),
            self.path
        )
    }
}

fn normalize_path(path: &str) -> String {
    let (p, q) = match path.split_once('?') {
        Some((p, q)) => (p, Some(q)),
        None => (path, None),
    };
    let mut out: Vec<&str> = vec![];
    let mut trailing = false;
    for seg in p.split('/').skip(1) {
        trailing = false;
        match seg {
            "." => trailing = true,
            ".." => {
                out.pop();
                trailing = true;
            }
            s => out.push(s),
        }
    }
    let mut result = format!("/{}", out.join("/"));
    if trailing && !result.ends_with('/') {
        result.push('/');
    }
    if let Some(q) = q {
        result.push('?');
        result.push_str(q);
    }
    result
}

/// A TCP connection, optionally wrapped in TLS.
pub enum NetStream {
    /// Plaintext TCP.
    Plain(TcpStream),
    /// TLS from the operating system.
    Tls(Box<TlsStream>),
}

impl NetStream {
    /// Connects to `url`'s host and port, using TLS for `https` and `wss`.
    /// Plaintext schemes are only accepted when `allow_plain` is true.
    pub fn connect(
        url: &Url,
        tls: &TlsConfig,
        timeout: Duration,
        allow_plain: bool,
    ) -> Result<Self, IpcError> {
        if url.scheme.is_secure() {
            let cfg = tls.clone().with_timeouts(timeout, timeout);
            let stream = tls::connect(&url.host, url.port, &cfg)
                .map_err(|e| IpcError::Io(io::Error::from(e)))?;
            Ok(Self::Tls(Box::new(stream)))
        } else if allow_plain {
            Ok(Self::Plain(crate::ipc::dial_tcp(
                (url.host.as_str(), url.port),
                timeout,
            )?))
        } else {
            Err(IpcError::Protocol("plaintext connections are disabled"))
        }
    }

    /// Sets the read timeout (`None` blocks indefinitely).
    pub fn set_read_timeout(&mut self, timeout: Option<Duration>) -> io::Result<()> {
        match self {
            Self::Plain(s) => s.set_read_timeout(timeout),
            Self::Tls(s) => s.set_read_timeout(timeout),
        }
    }

    /// Negotiated ALPN protocol for TLS connections.
    pub fn alpn_protocol(&self) -> Option<&str> {
        match self {
            Self::Plain(_) => None,
            Self::Tls(s) => s.alpn_protocol(),
        }
    }
}

impl Read for NetStream {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        match self {
            Self::Plain(s) => s.read(buf),
            Self::Tls(s) => s.read(buf),
        }
    }
}

impl Write for NetStream {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        match self {
            Self::Plain(s) => s.write(buf),
            Self::Tls(s) => s.write(buf),
        }
    }
    fn flush(&mut self) -> io::Result<()> {
        match self {
            Self::Plain(s) => s.flush(),
            Self::Tls(s) => s.flush(),
        }
    }
}
