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

/// Longest name, status or label a character widget keeps, in bytes.
const MAX_LINE: usize = 400;
/// Longest sentence it keeps, in bytes.
const MAX_SENTENCE: usize = 4_000;

/// `text`, with whatever is beyond `max` bytes replaced by an ellipsis. Agents choose these
/// words, so their length is theirs too.
fn held(text: impl Into<String>, max: usize) -> String {
    let mut text = text.into();
    if text.len() > max {
        text.truncate(crate::text::clamp_to_grapheme_boundary(&text, max));
        text.push('…');
    }
    text
}

/// The name of an agent as shown and read out. One without a name is still "Agent".
fn agent_name(name: &str) -> std::borrow::Cow<'_, str> {
    if name.trim().is_empty() {
        "Agent".into()
    } else {
        one_line(name)
    }
}

/// `text` as it may be shown and read out where there is one line for it.
fn one_line(text: &str) -> std::borrow::Cow<'_, str> {
    let shown = crate::untrusted::display_text(text);
    if shown.contains(['\r', '\n', '\t', '\u{2028}', '\u{2029}']) {
        let words: Vec<&str> = shown.split_whitespace().collect();
        words.join(" ").into()
    } else {
        shown
    }
}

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
