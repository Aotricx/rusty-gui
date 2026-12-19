//! No idle source on this target.
use super::IdleError;
use std::time::Duration;

pub(super) fn idle_time() -> Result<Duration, IdleError> {
    Err(IdleError::Unavailable(
        "this platform has no idle source".into(),
    ))
}
