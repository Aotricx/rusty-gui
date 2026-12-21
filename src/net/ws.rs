//! WebSocket client connections over `wss://` (OS TLS) or `ws://` (plain TCP).
//!
//! The protocol itself, RFC 6455 framing, masking, ping/pong, close codes and
//! fragment reassembly, lives in [`crate::ipc::WsConnection`]; this module opens
//! the transport and performs the handshake. Redirects are not followed.
use super::{NetStream, Scheme, TlsConfig, Url};
use crate::crypto::{OsRandom, SecureRandom};
use crate::ipc::{IpcError, WsConnection, WsHandshake};
use std::io::{self, Read};
use std::time::Duration;

/// Options for [`connect_ws`].
#[derive(Debug, Clone)]
pub struct WsClientConfig {
    /// TLS settings for `wss://`.
    pub tls: TlsConfig,
    /// Connect, handshake and (initially) per-I/O timeout.
    pub timeout: Duration,
    /// Extra handshake headers such as `Authorization` or `Origin`. They are sent
    /// to this URL's host only; the client never follows redirects.
    pub headers: Vec<(String, String)>,
    /// Offered subprotocols.
    pub protocols: Vec<String>,
    /// Permit plaintext `ws://` (use for loopback fakes).
    pub allow_plain: bool,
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
    let stream = NetStream::connect(&url, &config.tls, config.timeout, config.allow_plain)?;
    let mut handshake = WsHandshake::new(url.path.clone(), url.host_header());
    handshake.headers = config.headers.clone();
    handshake.protocols = config.protocols.clone();
    WsConnection::connect_with_options(stream, &handshake, MaskSource)
}
