//! Pointer ownership for the window's active drag.

use crate::WidgetId;

/// Routes the active pointer to a single widget even outside its hitbox.
#[derive(Debug, Default)]
pub struct CaptureManager {
    owner: Option<WidgetId>,
}

impl CaptureManager {
    /// Creates an idle manager.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Transfers capture to the given widget.
    pub fn capture(&mut self, id: WidgetId) {
        self.owner = Some(id);
    }

    /// Releases capture only if the caller still owns it.
    pub fn release(&mut self, id: WidgetId) {
        if self.owner == Some(id) {
            self.release_all();
        }
    }

    /// Cancels the active drag, for example on pointer cancellation.
    pub fn release_all(&mut self) {
        self.owner = None;
    }

    /// Returns the destination for pointer events before ordinary hit testing.
    #[must_use]
    pub fn captured(&self) -> Option<WidgetId> {
        self.owner
    }

    /// Drops capture if its owner disappeared during reconciliation.
    pub fn on_widgets_removed(&mut self, removed: &[WidgetId]) {
        if self.owner.is_some_and(|id| removed.contains(&id)) {
            self.release_all();
        }
    }

    /// Cancels capture when the window loses focus.
    pub fn on_window_blur(&mut self) {
        self.release_all();
    }
}
