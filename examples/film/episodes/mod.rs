//! The films. Add one here and it can be made by name.
use crate::make::Episode;

mod friends;

pub fn all() -> Vec<Episode> {
    vec![friends::episode()]
}
