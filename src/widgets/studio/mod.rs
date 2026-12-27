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

// Keep long compounds together at the largest available text token that fits.
fn word_size(text: &str, width: f32, ctx: &UiContext<'_>) -> f32 {
    let m = metrics(ctx);
    [m.copy, ctx.theme.type_scale.copy]
        .into_iter()
        .find(|&size| {
            text.split_whitespace()
                .all(|v| super::agent::common::text_width(v, size) <= width)
        })
        .unwrap_or(m.label)
}

mod query;
pub use query::{QueryBuilder, QueryField, QueryKind, QueryOp, QueryRule};
