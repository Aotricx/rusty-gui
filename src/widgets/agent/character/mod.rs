//! Characters and reactions: little figures that act out what agents do, and the marks people
//! leave on what they say.
//!
//! All of them are drawn from vector parts and theme colors. One rig moves every species, so a
//! state looks the same in a [`Companion`], a [`CompanionBubble`] and a [`CompanionCrew`].
pub(crate) mod actor;
pub mod bubble;
pub mod celebration;
pub mod companion;
pub mod crew;
pub mod figure;
pub(crate) mod ink;
pub mod mood_meter;
pub mod peek;
pub mod pose;
pub mod reaction;
pub mod reaction_burst;
pub mod reaction_picker;

pub use bubble::CompanionBubble;
pub use celebration::Celebration;
pub use companion::{Companion, CompanionSize};
pub use crew::{CompanionCrew, CrewEvent, CrewMember, HandOff};
pub use figure::Species;
pub use mood_meter::{MoodMeter, MoodReason, MoodScale};
pub use peek::CompanionPeek;
pub use pose::CompanionState;
pub use reaction::Reaction;
pub use reaction_burst::ReactionBurst;
pub use reaction_picker::{ReactionChange, ReactionCount, ReactionPicker};
