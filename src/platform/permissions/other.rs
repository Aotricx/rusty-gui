//! Linux and other Unix: no readable privacy gates.
use super::{Permission, Status};
use std::io;

pub(super) fn status(_: &Permission) -> Status {
    Status::NotApplicable
}
pub(super) fn request(_: &Permission) -> Status {
    Status::NotApplicable
}
pub(super) fn settings_url(_: &Permission) -> Option<&'static str> {
    None
}
pub(super) fn open_url(_: &str) -> io::Result<()> {
    Err(io::Error::new(
        io::ErrorKind::Unsupported,
        "no settings page",
    ))
}
