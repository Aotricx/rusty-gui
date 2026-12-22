//! Placeholder backend for targets without an operating-system TLS binding.
use super::{TlsConfig, TlsError, TlsVersion};
use std::io;
use std::time::Duration;

pub(super) struct Stream;

pub(super) fn handshake(
    _: std::net::TcpStream,
    _: &str,
    _: &TlsConfig,
) -> Result<Stream, TlsError> {
    Err(TlsError::Unavailable(
        "no TLS backend for this platform".into(),
    ))
}

pub(super) fn connect(_: &str, _: u16, _: &TlsConfig) -> Result<Stream, TlsError> {
    Err(TlsError::Unavailable(
        "no TLS backend for this platform".into(),
    ))
}

impl Stream {
    pub(super) fn arm_deadline(
        &mut self,
        _: Option<std::time::Instant>,
    ) -> io::Result<Option<crate::net::Watchdog>> {
        Ok(None)
    }
    pub(super) fn alpn_protocol(&self) -> Option<&str> {
        None
    }
    pub(super) fn protocol_version(&self) -> Option<TlsVersion> {
        None
    }
    pub(super) fn set_read_timeout(&mut self, _: Option<Duration>) -> io::Result<()> {
        Ok(())
    }
    pub(super) fn set_write_timeout(&mut self, _: Option<Duration>) -> io::Result<()> {
        Ok(())
    }
    pub(super) fn shutdown(&mut self) -> io::Result<()> {
        Ok(())
    }
    pub(super) fn read(&mut self, _: &mut [u8]) -> io::Result<usize> {
        Err(io::ErrorKind::Unsupported.into())
    }
    pub(super) fn write(&mut self, _: &[u8]) -> io::Result<usize> {
        Err(io::ErrorKind::Unsupported.into())
    }
    pub(super) fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}
