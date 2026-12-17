//! Responsive breakpoint classification and compact-mode viewport helpers.

use crate::geometry::{Rect, Size};

/// Default upper exclusive bound for [`Breakpoint::Compact`] in logical pixels.
pub const COMPACT_MAX_WIDTH: f32 = 768.0;
/// Default upper exclusive bound for [`Breakpoint::Medium`] in logical pixels.
pub const MEDIUM_MAX_WIDTH: f32 = 1200.0;

/// Semantic viewport width class for responsive layout switching.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Breakpoint {
    /// Compact / phone / narrow sidebar viewport (`width < 768.0`).
    Compact,
    /// Medium / tablet / split-window viewport (`768.0 <= width < 1200.0`).
    Medium,
    /// Expanded / desktop viewport (`width >= 1200.0`).
    Expanded,
}

impl Breakpoint {
    /// Resolves a [`Breakpoint`] from a logical viewport `width`.
    ///
    /// Non-finite `NaN` or negative widths safely fall back to [`Breakpoint::Compact`].
    #[must_use]
    pub fn from_width(width: f32) -> Self {
        ResponsiveThresholds::DEFAULT.resolve(width)
    }

    /// Resolves a [`Breakpoint`] from a viewport [`Size`].
    #[must_use]
    pub fn from_size(size: Size) -> Self {
        Self::from_width(size.width)
    }

    /// Resolves a [`Breakpoint`] from a viewport [`Rect`].
    #[must_use]
    pub fn from_rect(rect: Rect) -> Self {
        Self::from_width(rect.width)
    }

    /// Returns `true` when this breakpoint is [`Breakpoint::Compact`].
    #[must_use]
    pub const fn is_compact(self) -> bool {
        matches!(self, Self::Compact)
    }

    /// Returns `true` when this breakpoint is [`Breakpoint::Medium`].
    #[must_use]
    pub const fn is_medium(self) -> bool {
        matches!(self, Self::Medium)
    }

    /// Returns `true` when this breakpoint is [`Breakpoint::Expanded`].
    #[must_use]
    pub const fn is_expanded(self) -> bool {
        matches!(self, Self::Expanded)
    }

    /// Selects one of three values matching this breakpoint.
    #[must_use]
    pub fn select<T>(self, compact: T, medium: T, expanded: T) -> T {
        match self {
            Self::Compact => compact,
            Self::Medium => medium,
            Self::Expanded => expanded,
        }
    }
}

/// Configurable width thresholds for resolving [`Breakpoint`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ResponsiveThresholds {
    /// Exclusive upper bound for [`Breakpoint::Compact`].
    pub compact_max: f32,
    /// Exclusive upper bound for [`Breakpoint::Medium`].
    pub medium_max: f32,
}

impl ResponsiveThresholds {
    /// Standard thresholds (`768.0` Compact, `1200.0` Medium).
    pub const DEFAULT: Self = Self {
        compact_max: COMPACT_MAX_WIDTH,
        medium_max: MEDIUM_MAX_WIDTH,
    };

    /// Resolves a [`Breakpoint`] for `width` using these thresholds.
    #[must_use]
    pub fn resolve(self, width: f32) -> Breakpoint {
        if width.is_nan() || width < self.compact_max {
            Breakpoint::Compact
        } else if width < self.medium_max {
            Breakpoint::Medium
        } else {
            Breakpoint::Expanded
        }
    }
}

impl Default for ResponsiveThresholds {
    fn default() -> Self {
        Self::DEFAULT
    }
}

/// Convenience helper returning `true` when `width` falls into [`Breakpoint::Compact`] (`< 768.0`).
#[must_use]
pub fn is_compact_viewport(width: f32) -> bool {
    Breakpoint::from_width(width).is_compact()
}
