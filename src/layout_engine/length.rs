//! Sizing primitives (`Length`, `Alignment`, `Axis`, and `Sizing`) for constraint layout.

use crate::error::LayoutError;
use crate::geometry::{Rect, Size};

/// Sizing strategy along a single axis.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub enum Length {
    /// Occupy all remaining available space (equivalent to `FillPortion(1)`).
    Fill,
    /// Occupy a weighted fraction of remaining available space relative to sibling fill portions.
    FillPortion(u16),
    /// Size to intrinsic content dimensions.
    #[default]
    Shrink,
    /// Occupy an exact size in logical pixels.
    Fixed(f32),
}

impl Length {
    /// Creates a checked `Length::Fixed`, rejecting negative or non-finite values.
    pub fn fixed(px: f32) -> Result<Self, LayoutError> {
        if !px.is_finite() || px < 0.0 {
            return Err(LayoutError::NonFiniteGeometry(format!(
                "invalid fixed length: {px}"
            )));
        }
        Ok(Self::Fixed(px))
    }

    /// Creates a checked `Length::FillPortion`, rejecting zero weight.
    pub fn fill_portion(weight: u16) -> Result<Self, LayoutError> {
        if weight == 0 {
            return Err(LayoutError::NonFiniteGeometry(
                "fill portion weight must be at least 1".to_string(),
            ));
        }
        Ok(Self::FillPortion(weight))
    }

    /// Validates that this length contains finite, non-negative geometry.
    pub fn validate(self) -> Result<Self, LayoutError> {
        match self {
            Self::Fixed(px) if !px.is_finite() || px < 0.0 => Err(LayoutError::NonFiniteGeometry(
                format!("invalid fixed length: {px}"),
            )),
            _ => Ok(self),
        }
    }

    /// Returns the flex fill weight of this length (`1` for `Fill`, `w` for `FillPortion(w)`, `0` otherwise).
    #[must_use]
    pub const fn fill_weight(self) -> u16 {
        match self {
            Self::Fill => 1,
            Self::FillPortion(w) => w,
            Self::Shrink | Self::Fixed(_) => 0,
        }
    }

    /// Returns `true` if this length participates in proportional remaining-space distribution.
    #[must_use]
    pub const fn is_fill(self) -> bool {
        self.fill_weight() > 0
    }
}

/// Alignment of a child along a layout axis.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Alignment {
    /// Align to the leading edge (left or top).
    #[default]
    Start,
    /// Center within the available span.
    Center,
    /// Align to the trailing edge (right or bottom).
    End,
    /// Stretch to occupy the full available span.
    Stretch,
}

impl Alignment {
    /// Computes `(offset, resolved_size)` for a child of desired size `child` within `available`.
    ///
    /// Returns finite, non-negative coordinates clamped so the child never overflows `available`
    /// when `available` is finite.
    #[must_use]
    pub fn resolve_span(self, available: f32, child: f32) -> (f32, f32) {
        let avail = if available.is_finite() && available > 0.0 {
            available
        } else {
            0.0
        };
        let desired = if child.is_finite() && child > 0.0 {
            child
        } else {
            0.0
        };

        match self {
            Self::Start => (0.0, desired.min(avail)),
            Self::Center => {
                let size = desired.min(avail);
                let offset = ((avail - size) * 0.5).max(0.0);
                (offset, size)
            }
            Self::End => {
                let size = desired.min(avail);
                let offset = (avail - size).max(0.0);
                (offset, size)
            }
            Self::Stretch => (0.0, avail),
        }
    }

    /// Computes only the leading offset for a child of size `child` within `available`.
    #[must_use]
    pub fn offset(self, available: f32, child: f32) -> f32 {
        self.resolve_span(available, child).0
    }
}

/// Principal layout direction.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Axis {
    /// Left-to-right main axis (`Row`).
    #[default]
    Horizontal,
    /// Top-to-bottom main axis (`Column`).
    Vertical,
}

impl Axis {
    /// Returns the perpendicular axis.
    #[must_use]
    pub const fn cross(self) -> Self {
        match self {
            Self::Horizontal => Self::Vertical,
            Self::Vertical => Self::Horizontal,
        }
    }

    /// Extracts the main-axis dimension from `size`.
    #[must_use]
    pub const fn main_size(self, size: Size) -> f32 {
        match self {
            Self::Horizontal => size.width,
            Self::Vertical => size.height,
        }
    }

    /// Extracts the cross-axis dimension from `size`.
    #[must_use]
    pub const fn cross_size(self, size: Size) -> f32 {
        match self {
            Self::Horizontal => size.height,
            Self::Vertical => size.width,
        }
    }

    /// Combines main-axis and cross-axis dimensions into a `Size`.
    #[must_use]
    pub fn pack_size(self, main: f32, cross: f32) -> Size {
        match self {
            Self::Horizontal => Size::new(main, cross),
            Self::Vertical => Size::new(cross, main),
        }
    }

    /// Extracts the main-axis origin coordinate of `rect`.
    #[must_use]
    pub const fn main_origin(self, rect: Rect) -> f32 {
        match self {
            Self::Horizontal => rect.x,
            Self::Vertical => rect.y,
        }
    }

    /// Extracts the cross-axis origin coordinate of `rect`.
    #[must_use]
    pub const fn cross_origin(self, rect: Rect) -> f32 {
        match self {
            Self::Horizontal => rect.y,
            Self::Vertical => rect.x,
        }
    }

    /// Combines main-axis and cross-axis origins and spans into a `Rect`.
    #[must_use]
    pub fn pack_rect(self, main_pos: f32, cross_pos: f32, main_len: f32, cross_len: f32) -> Rect {
        match self {
            Self::Horizontal => Rect::new(main_pos, cross_pos, main_len, cross_len),
            Self::Vertical => Rect::new(cross_pos, main_pos, cross_len, main_len),
        }
    }
}

/// Paired width and height sizing rules for a layout item.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Sizing {
    /// Horizontal sizing rule.
    pub width: Length,
    /// Vertical sizing rule.
    pub height: Length,
}

impl Sizing {
    /// Creates a `Sizing` from explicit width and height `Length` rules.
    #[must_use]
    pub const fn new(width: Length, height: Length) -> Self {
        Self { width, height }
    }

    /// Fills both width and height.
    #[must_use]
    pub const fn fill() -> Self {
        Self {
            width: Length::Fill,
            height: Length::Fill,
        }
    }

    /// Shrinks both width and height to intrinsic content size.
    #[must_use]
    pub const fn shrink() -> Self {
        Self {
            width: Length::Shrink,
            height: Length::Shrink,
        }
    }

    /// Fixes both width and height to exact pixel dimensions.
    #[must_use]
    pub const fn fixed(width: f32, height: f32) -> Self {
        Self {
            width: Length::Fixed(width),
            height: Length::Fixed(height),
        }
    }

    /// Replaces the width sizing rule.
    #[must_use]
    pub const fn with_width(mut self, width: Length) -> Self {
        self.width = width;
        self
    }

    /// Replaces the height sizing rule.
    #[must_use]
    pub const fn with_height(mut self, height: Length) -> Self {
        self.height = height;
        self
    }

    /// Returns the `Length` along `axis`.
    #[must_use]
    pub const fn main(self, axis: Axis) -> Length {
        match axis {
            Axis::Horizontal => self.width,
            Axis::Vertical => self.height,
        }
    }

    /// Returns the `Length` perpendicular to `axis`.
    #[must_use]
    pub const fn cross(self, axis: Axis) -> Length {
        match axis {
            Axis::Horizontal => self.height,
            Axis::Vertical => self.width,
        }
    }

    /// Validates both width and height `Length` values.
    pub fn validate(self) -> Result<Self, LayoutError> {
        self.width.validate()?;
        self.height.validate()?;
        Ok(self)
    }
}
