//! Delivers text edits from assistive technology along the path typing takes.
//!
//! The host sends an empty [`Event::TextInput`] while the edit waits here. Every container routes
//! the event as it routes typing, and the focused editor the edit was meant for takes it from
//! here. Whatever watches that field for typing sees the edit too, and no container needs to
//! know that accessibility exists. An editor with any other identity leaves the edit alone.

use super::model::AccessAction;
use crate::{Event, WidgetId};
use std::cell::RefCell;
use std::ops::Range;

/// One step of an edit. Ranges are UTF-8 bytes of the value the editor exports.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum TextEdit {
    /// Select a range, or place the caret.
    Select(Range<usize>),
    /// Type text over the selection. Empty text deletes the selection.
    Insert(String),
    /// Replace the whole value.
    Replace(String),
}

impl TextEdit {
    /// The edit `action` asks for, when it is about text.
    pub(crate) fn of(action: &AccessAction) -> Option<Self> {
        match action {
            AccessAction::SetValueText(text) => Some(Self::Replace(text.clone())),
            AccessAction::SetSelectedText(text) => Some(Self::Insert(text.clone())),
            AccessAction::SetTextSelection(range) => {
                Some(Self::Select(range.start..range.end.max(range.start)))
            }
            _ => None,
        }
    }
}

struct Pending {
    target: WidgetId,
    steps: Vec<TextEdit>,
    /// Whether the editor accepted the edit, once it has seen it.
    accepted: Option<bool>,
}

thread_local! {
    static PENDING: RefCell<Option<Pending>> = const { RefCell::new(None) };
}

/// Sends `steps` to the editor `target` with `send`, which dispatches the event it is given.
/// The second result tells whether the editor accepted them, `None` if it was never reached.
pub(crate) fn deliver<R>(
    target: WidgetId,
    steps: Vec<TextEdit>,
    send: impl FnOnce(&Event) -> R,
) -> (R, Option<bool>) {
    let outer = PENDING.replace(Some(Pending {
        target,
        steps,
        accepted: None,
    }));
    let result = send(&Event::TextInput(String::new()));
    let sent = PENDING.replace(outer);
    (result, sent.and_then(|p| p.accepted))
}

/// Called by the focused editor `id` when text arrives. Applies the edit waiting for it, if there
/// is one, and returns whether `apply` accepted every step.
pub(crate) fn receive(
    id: WidgetId,
    event: &Event,
    mut apply: impl FnMut(TextEdit) -> bool,
) -> Option<bool> {
    if !matches!(event, Event::TextInput(text) if text.is_empty()) {
        return None;
    }
    let steps = PENDING.with_borrow_mut(|slot| {
        let waiting = slot
            .as_mut()
            .filter(|p| p.target == id && p.accepted.is_none())?;
        waiting.accepted = Some(false);
        Some(std::mem::take(&mut waiting.steps))
    })?;
    let accepted = steps.into_iter().all(&mut apply);
    PENDING.with_borrow_mut(|slot| {
        if let Some(waiting) = slot {
            waiting.accepted = Some(accepted);
        }
    });
    Some(accepted)
}

/// Called by a widget that stands in for the editor inside it: an edit for `outer` is for `inner`.
pub(crate) fn pass_on(outer: WidgetId, inner: WidgetId) {
    PENDING.with_borrow_mut(|slot| {
        if let Some(waiting) = slot.as_mut().filter(|p| p.target == outer) {
            waiting.target = inner;
        }
    });
}
