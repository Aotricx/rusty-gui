//! Controls for making and arranging things.
use super::agent::common::{Chrome, Doc, Model, Shell, Stop, metrics, model_widget};
use crate::{
    AccessRole, ButtonVariant, Event, EventResponse, Key, Point, Rect, Semantics, UiContext,
};
mod shortcut;
pub use shortcut::ShortcutRecorder;
mod permissions;
pub use permissions::PermissionMatrix;
mod repeat;
pub use repeat::RepeatEditor;
mod rule;
pub use rule::{Frequency, RepeatEnd, RepeatRule};
mod seats;
pub use seats::SeatMap;
