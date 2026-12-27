//! No keep-awake mechanism on this target.
use super::{Mechanism, PowerError};

pub(super) const MECHANISM: Mechanism = Mechanism::SystemdInhibit;

pub(super) struct Hold;

impl Hold {
    pub(super) fn acquire_lid(_reason: &str) -> Result<Self, PowerError> {
        Err(PowerError::Unavailable(
            "this platform has no sleep inhibitor".into(),
        ))
    }

    pub(super) fn acquire(_reason: &str) -> Result<Self, PowerError> {
        Err(PowerError::Unavailable(
            "this platform has no sleep inhibitor".into(),
        ))
    }
}

pub(super) fn supply() -> Option<super::Supply> {
    None
}

pub(super) fn saving() -> bool {
    false
}

pub(super) fn wait_through_sleep(_time: std::time::Duration) -> bool {
    false
}
