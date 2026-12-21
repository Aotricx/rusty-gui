//! Blocking, dependency-free transports for local services. Use a worker or
//! [`crate::runtime::Task::blocking`] for socket operations in a reactive app.
//! TCP connections here are plaintext; see [`crate::net`] for TLS. Discard a stream after a framing or I/O
//! failure, as the peer may have sent or received only part of a message.

pub mod crypto;
pub mod http;
pub mod json;
pub mod rpc;
pub mod ws;

pub use crypto::*;
pub use http::*;
pub use json::*;
pub use rpc::*;
pub use ws::*;

use std::{fmt, io};

/// Failure reading, writing or interpreting an IPC message.
#[derive(Debug)]
pub enum IpcError {
    /// The underlying transport failed.
    Io(io::Error),
    /// Invalid JSON at a zero-based byte offset.
    Json(usize),
    /// A protocol rule was violated.
    Protocol(&'static str),
    /// A configured size or complexity bound was exceeded.
    Limit(&'static str),
    /// A JSON-RPC peer returned an error object for this call.
    Remote(JsonValue),
}

/// Whether the same operation may simply be tried again on the same stream.
pub(crate) fn is_retryable(kind: io::ErrorKind) -> bool {
    matches!(
        kind,
        io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut | io::ErrorKind::Interrupted
    )
}

impl From<io::Error> for IpcError {
    fn from(err: io::Error) -> Self {
        Self::Io(err)
    }
}

impl fmt::Display for IpcError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(e) => e.fmt(f),
            Self::Json(pos) => write!(f, "invalid JSON at byte {pos}"),
            Self::Protocol(msg) => f.write_str(msg),
            Self::Limit(name) => write!(f, "IPC limit exceeded: {name}"),
            Self::Remote(value) => write!(f, "JSON-RPC error: {}", to_json_string(value)),
        }
    }
}

impl std::error::Error for IpcError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io(e) => Some(e),
            _ => None,
        }
    }
}
