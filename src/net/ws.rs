//! WebSocket client connections over `wss://` (OS TLS) or `ws://` (plain TCP).
//!
//! The protocol itself, RFC 6455 framing, masking, ping/pong, close codes and
//! fragment reassembly, lives in [`crate::ipc::WsConnection`]; this module opens
//! the transport and performs the handshake. Redirects are not followed.
use super::{NetStream, Scheme, TlsConfig, Url};
use crate::crypto::{OsRandom, SecureRandom};
use crate::ipc::{IpcError, WsConnection, WsHandshake, http::redact_headers};
use std::io::{self, Read};
use std::time::{Duration, Instant};

/// Options for [`connect_ws`].
#[derive(Clone)]
pub struct WsClientConfig {
    /// TLS settings for `wss://`.
    pub tls: TlsConfig,
    /// Bounds connecting and the whole handshake, and is (initially) the per-I/O timeout.
    pub timeout: Duration,
    /// Extra handshake headers such as `Authorization` or `Origin`. They are sent
    /// to this URL's host only; the client never follows redirects.
    pub headers: Vec<(String, String)>,
    /// Offered subprotocols.
    pub protocols: Vec<String>,
    /// Permit plaintext `ws://` (use for loopback fakes).
    pub allow_plain: bool,
}

/// Redacts credentials: header values are hidden and subprotocols, which some services use
/// to carry tokens, are only counted.
impl std::fmt::Debug for WsClientConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("WsClientConfig")
            .field("tls", &self.tls)
            .field("timeout", &self.timeout)
            .field("headers", &redact_headers(&self.headers))
            .field("protocols", &self.protocols.len())
            .field("allow_plain", &self.allow_plain)
            .finish()
    }
}

impl Default for WsClientConfig {
    fn default() -> Self {
        Self {
            tls: TlsConfig::new(),
            timeout: Duration::from_secs(10),
            headers: vec![],
            protocols: vec![],
            allow_plain: false,
        }
    }
}

/// System entropy for frame masks, read in small batches.
struct MaskSource;

impl Read for MaskSource {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        OsRandom
            .fill(buf)
            .map_err(|_| io::Error::other("system randomness unavailable"))?;
        Ok(buf.len())
    }
}

/// Connects to a `ws://` or `wss://` URL and completes the opening handshake. TLS
/// verification is the same as for [`super::tls::connect`]; plaintext needs
/// [`WsClientConfig::allow_plain`].
pub fn connect_ws(url: &str, config: &WsClientConfig) -> Result<WsConnection<NetStream>, IpcError> {
    let url = Url::parse(url)?;
    if !matches!(url.scheme, Scheme::Ws | Scheme::Wss) {
        return Err(IpcError::Protocol("not a WebSocket URL"));
    }
    let deadline = Instant::now().checked_add(config.timeout);
    let mut stream = NetStream::connect(&url, &config.tls, config.timeout, config.allow_plain)?;
    let mut handshake = WsHandshake::new(url.path.clone(), url.host_header());
    handshake.headers = config.headers.clone();
    handshake.protocols = config.protocols.clone();
    let watchdog = stream.arm_deadline(deadline)?;
    let result = WsConnection::connect_with_options(stream, &handshake, MaskSource);
    let mut connection = match result {
        Ok(connection) => connection,
        Err(e) => {
            let late = watchdog.is_some_and(super::Watchdog::disarm)
                || deadline.is_some_and(|at| Instant::now() >= at);
            return Err(if late {
                IpcError::Io(io::ErrorKind::TimedOut.into())
            } else {
                e
            });
        }
    };
    if connection.get_mut().disarm_deadline(watchdog) {
        return Err(IpcError::Io(io::ErrorKind::TimedOut.into()));
    }
    Ok(connection)
}
