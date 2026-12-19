//! A from-scratch D-Bus client implementation in pure Rust `std`.
//!
//! The module implements just enough of the [D-Bus specification] to host AT-SPI accessibility
//! objects on Linux, but it is complete for the wire format itself:
//!
//! * [`Type`] / [`Value`] — the full type system (`y b n q i u x t d s o g a() {} v h`), with
//!   signature parsing and validation.
//! * [`Writer`] / [`Reader`] — little-endian marshalling with spec-exact alignment; the reader
//!   also accepts big-endian peers and rejects malformed input with an [`Error`] instead of
//!   panicking.
//! * [`Message`] — method calls, replies, errors and signals with all header fields.
//! * [`ClientAuth`] / [`ServerAuth`] — the SASL `EXTERNAL` handshake.
//! * [`Address`] — `unix:path=` and (on Linux) `unix:abstract=` address parsing and connecting.
//! * [`Connection`] — a non-blocking, poll-friendly connection with serial allocation, `Hello`,
//!   and a bounded blocking call helper used only during start-up.
//! * [`PropertySource`] / [`handle_properties`] / [`introspect_xml`] — server-side helpers for
//!   `org.freedesktop.DBus.Properties`, `Introspectable` and `Peer`.
//!
//! [D-Bus specification]: https://dbus.freedesktop.org/doc/dbus-specification.html
//!
//! File descriptor passing (`h`) is marshalled as an index but never negotiated.

mod address;
mod auth;
mod conn;
mod helpers;
mod message;
mod types;
mod wire;

pub use address::{Address, UnixTarget, parse_address_list, session_bus_address};
pub use auth::{AuthProgress, ClientAuth, ServerAuth, current_uid, hex_decode, hex_encode};
pub use conn::Connection;
pub use helpers::{
    ArgInfo, InterfaceInfo, MethodInfo, PropertyInfo, PropertySource, SignalInfo, handle_peer,
    handle_properties, introspect_call, introspect_xml, properties_get, properties_get_all,
    properties_set,
};
pub use message::{Message, MessageType, flags};
pub use types::{Type, Value, parse_signature};
pub use wire::{Reader, Writer};

use std::fmt;

/// Well-known error names used by this crate.
pub mod errors {
    /// Generic failure.
    pub const FAILED: &str = "org.freedesktop.DBus.Error.Failed";
    /// The called object path does not exist.
    pub const UNKNOWN_OBJECT: &str = "org.freedesktop.DBus.Error.UnknownObject";
    /// The called interface does not exist.
    pub const UNKNOWN_INTERFACE: &str = "org.freedesktop.DBus.Error.UnknownInterface";
    /// The called method does not exist.
    pub const UNKNOWN_METHOD: &str = "org.freedesktop.DBus.Error.UnknownMethod";
    /// The property does not exist.
    pub const UNKNOWN_PROPERTY: &str = "org.freedesktop.DBus.Error.UnknownProperty";
    /// The property is read-only.
    pub const PROPERTY_READ_ONLY: &str = "org.freedesktop.DBus.Error.PropertyReadOnly";
    /// Method arguments had the wrong signature or value.
    pub const INVALID_ARGS: &str = "org.freedesktop.DBus.Error.InvalidArgs";
}

/// Errors produced by the D-Bus client.
#[derive(Debug)]
pub enum Error {
    /// Underlying socket failure.
    Io(std::io::Error),
    /// Malformed or unsupported wire data, or an invalid value passed for marshalling.
    Protocol(String),
    /// SASL authentication failed.
    Auth(String),
    /// Unparsable or unusable bus address.
    Address(String),
    /// The peer closed the connection.
    Disconnected,
    /// A blocking operation did not complete in time.
    Timeout,
    /// The remote peer answered a call with an error message.
    Remote {
        /// D-Bus error name.
        name: String,
        /// Human-readable text (first string argument), possibly empty.
        message: String,
    },
}

/// Result alias for this module.
pub type Result<T> = std::result::Result<T, Error>;

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(e) => write!(f, "D-Bus I/O error: {e}"),
            Self::Protocol(m) => write!(f, "D-Bus protocol error: {m}"),
            Self::Auth(m) => write!(f, "D-Bus authentication failed: {m}"),
            Self::Address(m) => write!(f, "invalid D-Bus address: {m}"),
            Self::Disconnected => f.write_str("D-Bus connection closed"),
            Self::Timeout => f.write_str("D-Bus operation timed out"),
            Self::Remote { name, message } => write!(f, "D-Bus error {name}: {message}"),
        }
    }
}

impl std::error::Error for Error {}

impl From<std::io::Error> for Error {
    fn from(e: std::io::Error) -> Self {
        match e.kind() {
            std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut => Self::Timeout,
            _ => Self::Io(e),
        }
    }
}

pub(crate) fn protocol<T>(msg: impl Into<String>) -> Result<T> {
    Err(Error::Protocol(msg.into()))
}
