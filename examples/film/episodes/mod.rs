//! The films. Add one here and it can be made by name.
use crate::make::{Episode, Fault};
use std::env;

mod friends;
mod glance;
mod live;
pub mod takes;

/// Every film, and the one described by `--plan`.
pub fn all() -> Result<Vec<Episode>, Fault> {
    let mut all = Vec::from(friends::episodes());
    all.extend(glance::episodes());
    all.extend(live::episodes());
    if let Some(path) = env::args().skip_while(|a| a != "--plan").nth(1) {
        all.push(takes::episode(&path)?);
    }
    Ok(all)
}
