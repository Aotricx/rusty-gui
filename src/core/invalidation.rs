//! Dirty flags and demand-driven redraw scheduling requests.

use crate::runtime::Instant;

/// Tracks which pipeline passes must re-run for a window or subtree.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Invalidation {
    /// View must be rebuilt and reconciled against the persistent widget tree.
    pub view: bool,
    /// Layout constraints and node bounds must be recomputed.
    pub layout: bool,
    /// Scene draw commands and rendered surface must be repainted.
    pub paint: bool,
    /// Hitbox index must be regenerated.
    pub hit_test: bool,
    /// Semantic accessibility tree must be updated.
    pub accessibility: bool,
}

impl Invalidation {
    /// No work pending.
    pub const NONE: Self = Self {
        view: false,
        layout: false,
        paint: false,
        hit_test: false,
        accessibility: false,
    };

    /// Marks every pass dirty.
    pub const ALL: Self = Self {
        view: true,
        layout: true,
        paint: true,
        hit_test: true,
        accessibility: true,
    };

    /// Marks only repainting dirty (e.g. hover color or caret blink).
    pub const PAINT: Self = Self {
        view: false,
        layout: false,
        paint: true,
        hit_test: false,
        accessibility: false,
    };

    /// Returns `true` if any pass is dirty.
    #[must_use]
    pub const fn any(self) -> bool {
        self.view || self.layout || self.paint || self.hit_test || self.accessibility
    }

    /// Merges two invalidation sets.
    #[must_use]
    pub const fn merge(self, other: Self) -> Self {
        Self {
            view: self.view || other.view,
            layout: self.layout || other.layout,
            paint: self.paint || other.paint,
            hit_test: self.hit_test || other.hit_test,
            accessibility: self.accessibility || other.accessibility,
        }
    }
}

/// Demand-driven frame scheduling request returned by widgets and animations.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum RedrawRequest {
    /// Idle: no future frame needed until an external event arrives.
    #[default]
    None,
    /// Request the next display refresh frame immediately.
    NextFrame,
    /// Schedule a future redraw at or after `Instant` (e.g. caret blink or delayed tooltip).
    At(Instant),
}

impl RedrawRequest {
    /// Combines two redraw requests, selecting the earliest required wakeup.
    #[must_use]
    pub fn merge(self, other: Self) -> Self {
        match (self, other) {
            (Self::NextFrame, _) | (_, Self::NextFrame) => Self::NextFrame,
            (Self::At(a), Self::At(b)) => Self::At(a.min(b)),
            (Self::At(t), Self::None) | (Self::None, Self::At(t)) => Self::At(t),
            (Self::None, Self::None) => Self::None,
        }
    }
}
