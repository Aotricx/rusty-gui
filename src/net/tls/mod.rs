//! Blocking TLS client streams backed by the operating system.
//!
//! | Platform | Backend | Trust store |
//! |---|---|---|
//! | macOS | Network.framework (`nw_connection` with a secure TCP parameter set, TLS 1.3 capable) | System keychain trust settings |
//! | Windows | SChannel through SSPI (`InitializeSecurityContextW`, `EncryptMessage`, `DecryptMessage`) | Windows certificate stores |
//! | Linux and other Unix | System OpenSSL (`libssl.so.3`, `.so.4`, `.so`, `.so.1.1`), loaded with `dlopen` at the first connection | OpenSSL default verify paths (`SSL_CERT_FILE` and `SSL_CERT_DIR` apply) |
//!
//! Certificate chains and the server name are always verified; there is no switch
//! to disable either. [`TlsConfig::with_root_pem`] adds a trust anchor for private PKI
//! and for local test servers; it does not relax hostname checking. When the TLS
//! library is not installed, [`connect`] fails with [`TlsError::Unavailable`] and
//! never falls back to plaintext.
//!
//! # STARTTLS
//!
//! [`upgrade`] runs the handshake over a socket the caller has already used. OpenSSL
//! and SChannel take the socket directly. macOS cannot hand an existing descriptor to
//! Network.framework, so there the socket's bytes are carried through a private
//! loopback relay that Network.framework connects to; see the macOS backend notes.
//!
//! # Failure behaviour
//!
//! A read timeout leaves the stream usable. A write timeout, a protocol error or any
//! other I/O failure poisons it: drop the stream and reconnect. Dropping a
//! stream sends `close_notify` on a best-effort basis; call
//! [`TlsStream::shutdown`] to observe the result.

use std::fmt;
use std::io::{self, Read, Write};
use std::time::Duration;

#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "macos")]
use macos as imp;

#[cfg(all(unix, not(target_os = "macos")))]
mod openssl;
#[cfg(all(unix, not(target_os = "macos")))]
use openssl as imp;

#[cfg(windows)]
mod windows;
#[cfg(windows)]
use windows as imp;

#[cfg(not(any(unix, windows)))]
mod unsupported;
#[cfg(not(any(unix, windows)))]
use unsupported as imp;

/// A TLS protocol version.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum TlsVersion {
    /// TLS 1.2 (RFC 5246).
    Tls12,
    /// TLS 1.3 (RFC 8446).
    Tls13,
}

/// Why a TLS operation failed.
#[derive(Debug)]
pub enum TlsError {
    /// The platform TLS library is missing or lacks a required function.
    Unavailable(String),
    /// The server certificate was rejected (untrusted, expired, wrong host, ...).
    Certificate(String),
    /// The handshake failed for another reason (protocol, version, ALPN, ...).
    Handshake(String),
    /// The connection or handshake did not finish within the configured time.
    Timeout,
    /// The host name or configuration was invalid.
    InvalidInput(&'static str),
    /// The underlying socket failed.
    Io(io::Error),
}

impl fmt::Display for TlsError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unavailable(m) => write!(f, "TLS unavailable: {m}"),
            Self::Certificate(m) => write!(f, "certificate verification failed: {m}"),
            Self::Handshake(m) => write!(f, "TLS handshake failed: {m}"),
            Self::Timeout => f.write_str("TLS connection timed out"),
            Self::InvalidInput(m) => write!(f, "invalid TLS input: {m}"),
            Self::Io(e) => write!(f, "TLS I/O error: {e}"),
        }
    }
}

impl std::error::Error for TlsError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io(e) => Some(e),
            _ => None,
        }
    }
}

impl From<io::Error> for TlsError {
    fn from(e: io::Error) -> Self {
        Self::Io(e)
    }
}

impl From<TlsError> for io::Error {
    /// Keeps the [`TlsError`] as the error source so callers can downcast it.
    fn from(e: TlsError) -> Self {
        let kind = match &e {
            TlsError::Timeout => io::ErrorKind::TimedOut,
            TlsError::Unavailable(_) => io::ErrorKind::Unsupported,
            TlsError::InvalidInput(_) => io::ErrorKind::InvalidInput,
            TlsError::Io(inner) => inner.kind(),
            _ => io::ErrorKind::InvalidData,
        };
        io::Error::new(kind, e)
    }
}

/// Client-side TLS settings. Defaults: ALPN `http/1.1`, TLS 1.2 minimum, ten-second
/// connect and I/O timeouts, system trust only.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TlsConfig {
    alpn: Vec<String>,
    min_version: TlsVersion,
    connect_timeout: Duration,
    io_timeout: Duration,
    roots: Vec<Vec<u8>>,
}

impl Default for TlsConfig {
    fn default() -> Self {
        Self::new()
    }
}

impl TlsConfig {
    /// The default configuration.
    pub fn new() -> Self {
        Self {
            alpn: vec!["http/1.1".to_owned()],
            min_version: TlsVersion::Tls12,
            connect_timeout: Duration::from_secs(10),
            io_timeout: Duration::from_secs(10),
            roots: vec![],
        }
    }

    /// Replaces the offered ALPN protocols (empty offers none).
    pub fn with_alpn(mut self, protocols: &[&str]) -> Self {
        self.alpn = protocols.iter().map(|p| (*p).to_owned()).collect();
        self
    }

    /// Sets the lowest acceptable protocol version. TLS 1.0 and 1.1 are never offered.
    pub fn with_min_version(mut self, version: TlsVersion) -> Self {
        self.min_version = version;
        self
    }

    /// Sets the time allowed to establish TCP and finish the handshake, and the
    /// default per-operation read and write timeout afterwards.
    pub fn with_timeouts(mut self, connect: Duration, io: Duration) -> Self {
        self.connect_timeout = connect;
        self.io_timeout = io;
        self
    }

    /// Trusts the certificates in `pem` (one or more `CERTIFICATE` blocks) in
    /// addition to the system roots. Intended for private PKI and local test
    /// servers; the host name must still match. Not supported by the Windows backend,
    /// where [`connect`] returns [`TlsError::InvalidInput`].
    pub fn with_root_pem(mut self, pem: &[u8]) -> Result<Self, TlsError> {
        let ders = pem_certificates(pem)?;
        self.roots.extend(ders);
        Ok(self)
    }

    /// Like [`Self::with_root_pem`] for a single DER certificate.
    pub fn with_root_der(mut self, der: &[u8]) -> Self {
        self.roots.push(der.to_vec());
        self
    }

    /// Offered ALPN protocols.
    pub fn alpn(&self) -> &[String] {
        &self.alpn
    }

    /// Minimum protocol version.
    pub fn min_version(&self) -> TlsVersion {
        self.min_version
    }

    /// Connect and handshake timeout.
    pub fn connect_timeout(&self) -> Duration {
        self.connect_timeout
    }

    /// Per-operation I/O timeout.
    pub fn io_timeout(&self) -> Duration {
        self.io_timeout
    }

    #[cfg(any(unix, windows))]
    pub(crate) fn root_ders(&self) -> &[Vec<u8>] {
        &self.roots
    }
}

fn pem_certificates(pem: &[u8]) -> Result<Vec<Vec<u8>>, TlsError> {
    const BEGIN: &str = "-----BEGIN CERTIFICATE-----";
    const END: &str = "-----END CERTIFICATE-----";
    let text = std::str::from_utf8(pem).map_err(|_| TlsError::InvalidInput("PEM is not UTF-8"))?;
    let mut out = vec![];
    let mut rest = text;
    while let Some(start) = rest.find(BEGIN) {
        let after = &rest[start + BEGIN.len()..];
        let end = after
            .find(END)
            .ok_or(TlsError::InvalidInput("unterminated PEM certificate"))?;
        let b64: String = after[..end].split_whitespace().collect();
        let der = crate::ipc::base64_decode(&b64)
            .map_err(|_| TlsError::InvalidInput("invalid PEM base64"))?;
        out.push(der);
        rest = &after[end + END.len()..];
    }
    if out.is_empty() {
        return Err(TlsError::InvalidInput("no certificate in PEM"));
    }
    Ok(out)
}

fn validate_host(host: &str) -> Result<(), TlsError> {
    if host.is_empty()
        || host.len() > 253
        || !host
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-._:".contains(&b))
    {
        return Err(TlsError::InvalidInput("invalid host name"));
    }
    Ok(())
}

/// A verified, encrypted client connection. Implements [`Read`] and [`Write`].
pub struct TlsStream {
    inner: imp::Stream,
}

impl fmt::Debug for TlsStream {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("TlsStream")
            .field("alpn", &self.alpn_protocol())
            .field("version", &self.protocol_version())
            .finish_non_exhaustive()
    }
}

/// Connects to `host:port`, performs the TLS handshake and verifies the server
/// certificate chain against the operating system's trust store and `host`.
/// `host` may be a DNS name or an IP literal (which must then appear in the
/// certificate's subject alternative names).
pub fn connect(host: &str, port: u16, config: &TlsConfig) -> Result<TlsStream, TlsError> {
    validate_host(host)?;
    if port == 0 {
        return Err(TlsError::InvalidInput("port must not be zero"));
    }
    Ok(TlsStream {
        inner: imp::connect(host, port, config)?,
    })
}

/// Upgrades an already connected, already used TCP socket to TLS (STARTTLS for IMAP,
/// SMTP and similar protocols) and verifies the server certificate chain and `host`
/// exactly as [`connect`] does. The configured connect timeout bounds the handshake and
/// the I/O timeout applies afterwards.
///
/// The caller performs the plaintext exchange (greeting, `STARTTLS` command, the
/// server's go-ahead) itself and must not hold unread plaintext: when the server's
/// reply is the last plaintext line, read exactly that line (unbuffered, or with a
/// buffer that is verified empty) before calling this. Bytes the server sent after the
/// go-ahead would be taken as part of the handshake. The socket is consumed; on error
/// it is closed and nothing is ever sent in plaintext afterwards.
pub fn upgrade(
    stream: std::net::TcpStream,
    host: &str,
    config: &TlsConfig,
) -> Result<TlsStream, TlsError> {
    validate_host(host)?;
    Ok(TlsStream {
        inner: imp::handshake(stream, host, config)?,
    })
}

impl TlsStream {
    /// Bounds all I/O by `deadline` until called again with `None`.
    pub(crate) fn arm_deadline(
        &mut self,
        deadline: Option<std::time::Instant>,
    ) -> io::Result<Option<super::Watchdog>> {
        self.inner.arm_deadline(deadline)
    }

    /// The ALPN protocol the server selected, if any.
    pub fn alpn_protocol(&self) -> Option<&str> {
        self.inner.alpn_protocol()
    }

    /// The negotiated protocol version when the backend reports it.
    pub fn protocol_version(&self) -> Option<TlsVersion> {
        self.inner.protocol_version()
    }

    /// Sets the read timeout (`None` waits indefinitely). A timed-out read returns
    /// [`io::ErrorKind::TimedOut`] (or `WouldBlock`) and may be retried.
    pub fn set_read_timeout(&mut self, timeout: Option<Duration>) -> io::Result<()> {
        self.inner.set_read_timeout(timeout)
    }

    /// Sets the write timeout (`None` waits indefinitely).
    pub fn set_write_timeout(&mut self, timeout: Option<Duration>) -> io::Result<()> {
        self.inner.set_write_timeout(timeout)
    }

    /// Sends `close_notify` and closes the connection. Further I/O fails.
    pub fn shutdown(&mut self) -> io::Result<()> {
        self.inner.shutdown()
    }
}

impl Read for TlsStream {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        self.inner.read(buf)
    }
}

impl Write for TlsStream {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.inner.write(buf)
    }
    fn flush(&mut self) -> io::Result<()> {
        self.inner.flush()
    }
}
