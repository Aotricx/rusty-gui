//! A minimal, dependency-free D-Bus client, enough for the freedesktop desktop services
//! (StatusNotifierItem, Notifications, Secret Service, FileManager1).
//!
//! * [`wire`] marshals messages and parses bus addresses on every platform.
//! * [`Connection`] (Unix) authenticates with `EXTERNAL`, says `Hello`, and runs one reader
//!   thread that routes replies to blocked callers, signals to subscribers and method calls
//!   to a handler. Every call blocks: keep them off the UI thread.
//! * [`fake::FakeBus`] is an in-process bus for tests, so nothing touches the real desktop.
//!
//! Limitations: no file-descriptor passing, no `DBUS_COOKIE_SHA1` auth, session-bus
//! addresses of kind `unix:` only, and no object-tree helper beyond a method handler.

mod wire;
pub use wire::*;

#[cfg(unix)]
mod conn;
#[cfg(unix)]
pub use conn::{Connection, DbusError, MethodHandler, Reply, SignalHandler, SignalHandlerId};
#[cfg(unix)]
pub mod fake;
