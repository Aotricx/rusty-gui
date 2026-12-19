//! In-house developer tools: a frame-statistics **debug overlay** and an element
//! **inspector**. Both are opt-in, painted straight into the scene after the frame (they never
//! take part in layout, reuse or invalidation) and styled exclusively from theme tokens.
//!
//! Enable them on an [`ApplicationHost`](crate::runtime::ApplicationHost) with
//! [`set_debug_overlay`](crate::runtime::ApplicationHost::set_debug_overlay) /
//! [`set_inspector`](crate::runtime::ApplicationHost::set_inspector), or install
//! [`default_bindings`] so [`TOGGLE_DEBUG_OVERLAY`] and [`TOGGLE_INSPECTOR`] flip them at runtime.

pub mod inspector;
pub mod overlay;
pub(crate) mod panel;

use crate::input::{ActionId, KeyBindings};
use std::{collections::VecDeque, time::Duration};

/// Layer the developer tools paint on, above every application layer.
pub const LAYER: crate::core::LayerId = crate::core::LayerId(u32::MAX - 1);

pub use inspector::{Inspector, InspectorReport};
pub use overlay::OverlaySnapshot;

/// Action toggling the debug overlay.
pub const TOGGLE_DEBUG_OVERLAY: ActionId = ActionId("devtools::toggle_debug_overlay");
/// Action toggling the inspector.
pub const TOGGLE_INSPECTOR: ActionId = ActionId("devtools::toggle_inspector");

/// Bindings for the two toggle actions (`ctrl-shift-d`, `ctrl-shift-i`).
#[must_use]
pub fn default_bindings() -> KeyBindings {
    let mut bindings = KeyBindings::new();
    // The literals are valid keystroke syntax; a failure would only leave the action unbound.
    let _ = bindings.bind("ctrl-shift-d", TOGGLE_DEBUG_OVERLAY, None);
    let _ = bindings.bind("ctrl-shift-i", TOGGLE_INSPECTOR, None);
    bindings
}

/// Rolling window of frame durations with percentile queries.
#[derive(Debug, Clone)]
pub struct FrameTimes {
    window: usize,
    samples: VecDeque<Duration>,
}

impl Default for FrameTimes {
    fn default() -> Self {
        Self::new(120)
    }
}

impl FrameTimes {
    /// Keeps the most recent `window` frames (at least one).
    #[must_use]
    pub fn new(window: usize) -> Self {
        Self {
            window: window.max(1),
            samples: VecDeque::new(),
        }
    }

    /// Records one frame, evicting the oldest beyond the window.
    pub fn record(&mut self, frame: Duration) {
        if self.samples.len() == self.window {
            self.samples.pop_front();
        }
        self.samples.push_back(frame);
    }

    /// Number of frames currently held.
    #[must_use]
    pub fn len(&self) -> usize {
        self.samples.len()
    }

    /// Whether no frame was recorded yet.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.samples.is_empty()
    }

    /// Nearest-rank percentile (`0.0..=100.0`) of the window; zero when empty.
    #[must_use]
    pub fn percentile(&self, percent: f32) -> Duration {
        if self.samples.is_empty() {
            return Duration::ZERO;
        }
        let mut sorted: Vec<Duration> = self.samples.iter().copied().collect();
        sorted.sort_unstable();
        let rank = (percent.clamp(0., 100.) / 100. * sorted.len() as f32).ceil() as usize;
        sorted[rank.clamp(1, sorted.len()) - 1]
    }
}
