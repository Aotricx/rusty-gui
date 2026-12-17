//! Layout constraint `Limits` with safe clamping and checked non-finite validation.

use crate::error::LayoutError;
use crate::geometry::{Constraints, Insets, Rect, Size};
use crate::layout_engine::length::{Length, Sizing};

/// Minimum and maximum size bounds passed down during measurement and layout.
///
/// Minimum dimensions are always finite and non-negative. Maximum dimensions may be
/// `f32::INFINITY` along explicitly unbounded measurement axes (such as scroll viewports),
/// while [`Limits::resolve`] always yields finite final geometry.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Limits {
    /// Minimum allowed size (finite, `>= 0.0`).
    pub min: Size,
    /// Maximum allowed size (`>= min`; may be `f32::INFINITY` on unbounded axes).
    pub max: Size,
}

impl Limits {
    /// Completely unconstrained limits (`0..=INFINITY` on both axes).
    pub const NONE: Self = Self {
        min: Size::ZERO,
        max: Size {
            width: f32::INFINITY,
            height: f32::INFINITY,
        },
    };

    /// Creates checked `Limits`, returning [`LayoutError::NonFiniteGeometry`] when `min` is
    /// non-finite or negative, or when `max` is `NaN` or negative.
    ///
    /// If `min` exceeds `max` on an axis, `max` is raised to match `min` so the invariant
    /// `0.0 <= min <= max` always holds.
    pub fn new(min: Size, max: Size) -> Result<Self, LayoutError> {
        if !min.width.is_finite() || !min.height.is_finite() || min.width < 0.0 || min.height < 0.0
        {
            return Err(LayoutError::NonFiniteGeometry(format!(
                "limits min must be finite and non-negative: {min:?}"
            )));
        }
        if max.width.is_nan() || max.height.is_nan() || max.width < 0.0 || max.height < 0.0 {
            return Err(LayoutError::NonFiniteGeometry(format!(
                "limits max must be non-NaN and non-negative: {max:?}"
            )));
        }
        Ok(Self {
            min,
            max: Size {
                width: max.width.max(min.width),
                height: max.height.max(min.height),
            },
        })
    }

    /// Creates loose limits (`0..=max`), sanitizing `NaN` or negative dimensions to `0.0`.
    #[must_use]
    pub fn loose(max: Size) -> Self {
        Self {
            min: Size::ZERO,
            max: Size {
                width: sanitize_max(max.width),
                height: sanitize_max(max.height),
            },
        }
    }

    /// Creates tight limits forcing an exact size, sanitizing non-finite or negative values to `0.0`.
    #[must_use]
    pub fn tight(size: Size) -> Self {
        let s = Size {
            width: sanitize_finite(size.width),
            height: sanitize_finite(size.height),
        };
        Self { min: s, max: s }
    }

    /// Creates checked tight limits, rejecting non-finite or negative dimensions.
    pub fn checked_tight(size: Size) -> Result<Self, LayoutError> {
        if !size.width.is_finite()
            || !size.height.is_finite()
            || size.width < 0.0
            || size.height < 0.0
        {
            return Err(LayoutError::NonFiniteGeometry(format!(
                "tight limits require finite non-negative size: {size:?}"
            )));
        }
        Ok(Self {
            min: size,
            max: size,
        })
    }

    /// Converts legacy [`Constraints`] into validated `Limits`.
    pub fn from_constraints(constraints: Constraints) -> Result<Self, LayoutError> {
        Self::new(
            Size {
                width: constraints.min_width,
                height: constraints.min_height,
            },
            Size {
                width: constraints.max_width,
                height: constraints.max_height,
            },
        )
    }

    /// Validates that `self` preserves finite minimums and non-NaN maximums.
    pub fn validate(self) -> Result<Self, LayoutError> {
        Self::new(self.min, self.max)
    }

    /// Returns a copy with minimum width clamped into `[0.0, self.max.width]`.
    #[must_use]
    pub fn min_width(mut self, min_width: f32) -> Self {
        let w = sanitize_finite(min_width).min(self.max.width);
        self.min.width = self.min.width.max(w);
        self
    }

    /// Returns a copy with maximum width lowered to at most `max_width` (never below `min.width`).
    #[must_use]
    pub fn max_width(mut self, max_width: f32) -> Self {
        let w = sanitize_max(max_width);
        self.max.width = self.max.width.min(w).max(self.min.width);
        self
    }

    /// Returns a copy with minimum height clamped into `[0.0, self.max.height]`.
    #[must_use]
    pub fn min_height(mut self, min_height: f32) -> Self {
        let h = sanitize_finite(min_height).min(self.max.height);
        self.min.height = self.min.height.max(h);
        self
    }

    /// Returns a copy with maximum height lowered to at most `max_height` (never below `min.height`).
    #[must_use]
    pub fn max_height(mut self, max_height: f32) -> Self {
        let h = sanitize_max(max_height);
        self.max.height = self.max.height.min(h).max(self.min.height);
        self
    }

    /// Applies a horizontal [`Length`] constraint to these limits.
    #[must_use]
    pub fn width(mut self, length: Length) -> Self {
        match length {
            Length::Fixed(px) => {
                let w = sanitize_finite(px).clamp(self.min.width, self.max.width);
                self.min.width = w;
                self.max.width = w;
            }
            Length::Fill | Length::FillPortion(1..) => {
                if self.max.width.is_finite() {
                    self.min.width = self.max.width;
                }
            }
            Length::Shrink | Length::FillPortion(0) => {}
        }
        self
    }

    /// Applies a vertical [`Length`] constraint to these limits.
    #[must_use]
    pub fn height(mut self, length: Length) -> Self {
        match length {
            Length::Fixed(px) => {
                let h = sanitize_finite(px).clamp(self.min.height, self.max.height);
                self.min.height = h;
                self.max.height = h;
            }
            Length::Fill | Length::FillPortion(1..) => {
                if self.max.height.is_finite() {
                    self.min.height = self.max.height;
                }
            }
            Length::Shrink | Length::FillPortion(0) => {}
        }
        self
    }

    /// Shrinks both minimum and maximum bounds by `size`, clamping at `0.0`.
    ///
    /// Unbounded (`f32::INFINITY`) maximum axes remain unbounded.
    #[must_use]
    pub fn shrink(self, size: Size) -> Self {
        let dw = sanitize_finite(size.width);
        let dh = sanitize_finite(size.height);
        let min_w = (self.min.width - dw).max(0.0);
        let min_h = (self.min.height - dh).max(0.0);
        let max_w = if self.max.width.is_finite() {
            (self.max.width - dw).max(min_w)
        } else {
            f32::INFINITY
        };
        let max_h = if self.max.height.is_finite() {
            (self.max.height - dh).max(min_h)
        } else {
            f32::INFINITY
        };
        Self {
            min: Size {
                width: min_w,
                height: min_h,
            },
            max: Size {
                width: max_w,
                height: max_h,
            },
        }
    }

    /// Reduces limits by `padding` insets on all four edges.
    #[must_use]
    pub fn pad(self, padding: Insets) -> Self {
        self.shrink(Size {
            width: sanitize_finite(padding.left) + sanitize_finite(padding.right),
            height: sanitize_finite(padding.top) + sanitize_finite(padding.bottom),
        })
    }

    /// Alias for [`Limits::pad`].
    #[must_use]
    pub fn inset(self, padding: Insets) -> Self {
        self.pad(padding)
    }

    /// Loosens minimum bounds to `Size::ZERO` while preserving `max`.
    #[must_use]
    pub fn loosen(self) -> Self {
        Self {
            min: Size::ZERO,
            max: self.max,
        }
    }

    /// Clamps `size` into `[min, max]`, guaranteeing finite non-negative output.
    #[must_use]
    pub fn clamp(self, size: Size) -> Size {
        Size {
            width: clamp_axis(size.width, self.min.width, self.max.width),
            height: clamp_axis(size.height, self.min.height, self.max.height),
        }
    }

    /// Resolves `(width, height)` against these limits and `intrinsic` size.
    ///
    /// Non-finite inputs are safely clamped so the returned [`Size`] is always finite and
    /// non-negative. Along unbounded axes (`max == INFINITY`), `Length::Fill` falls back to
    /// `intrinsic` clamped at `min`.
    #[must_use]
    pub fn resolve(self, width: Length, height: Length, intrinsic: Size) -> Size {
        Size {
            width: resolve_axis(width, self.min.width, self.max.width, intrinsic.width),
            height: resolve_axis(height, self.min.height, self.max.height, intrinsic.height),
        }
    }

    /// Resolves a [`Sizing`] struct against these limits and `intrinsic` size.
    #[must_use]
    pub fn resolve_sizing(self, sizing: Sizing, intrinsic: Size) -> Size {
        self.resolve(sizing.width, sizing.height, intrinsic)
    }

    /// Checked variant of [`Limits::resolve`] that returns [`LayoutError::NonFiniteGeometry`]
    /// if `self`, `width`, `height`, or `intrinsic` contains non-finite or negative values.
    pub fn resolve_checked(
        self,
        width: Length,
        height: Length,
        intrinsic: Size,
    ) -> Result<Size, LayoutError> {
        self.validate()?;
        width.validate()?;
        height.validate()?;
        if !intrinsic.width.is_finite()
            || !intrinsic.height.is_finite()
            || intrinsic.width < 0.0
            || intrinsic.height < 0.0
        {
            return Err(LayoutError::NonFiniteGeometry(format!(
                "intrinsic size must be finite and non-negative: {intrinsic:?}"
            )));
        }
        Ok(self.resolve(width, height, intrinsic))
    }
}

impl From<Constraints> for Limits {
    fn from(c: Constraints) -> Self {
        let min_w = sanitize_finite(c.min_width);
        let min_h = sanitize_finite(c.min_height);
        let max_w = sanitize_max(c.max_width).max(min_w);
        let max_h = sanitize_max(c.max_height).max(min_h);
        Self {
            min: Size {
                width: min_w,
                height: min_h,
            },
            max: Size {
                width: max_w,
                height: max_h,
            },
        }
    }
}

impl From<Limits> for Constraints {
    fn from(limits: Limits) -> Self {
        Self {
            min_width: limits.min.width,
            max_width: limits.max.width,
            min_height: limits.min.height,
            max_height: limits.max.height,
        }
    }
}

pub(crate) fn validate_rect(rect: Rect, context: &str) -> Result<Rect, LayoutError> {
    if !rect.x.is_finite()
        || !rect.y.is_finite()
        || !rect.width.is_finite()
        || !rect.height.is_finite()
        || rect.width < 0.0
        || rect.height < 0.0
    {
        return Err(LayoutError::NonFiniteGeometry(format!(
            "{context} has invalid bounds: {rect:?}"
        )));
    }
    Ok(rect)
}

pub(crate) fn validate_insets(insets: Insets, context: &str) -> Result<Insets, LayoutError> {
    if !insets.top.is_finite()
        || !insets.right.is_finite()
        || !insets.bottom.is_finite()
        || !insets.left.is_finite()
        || insets.top < 0.0
        || insets.right < 0.0
        || insets.bottom < 0.0
        || insets.left < 0.0
    {
        return Err(LayoutError::NonFiniteGeometry(format!(
            "{context} has invalid insets: {insets:?}"
        )));
    }
    Ok(insets)
}

pub(crate) fn validate_non_negative(value: f32, context: &str) -> Result<f32, LayoutError> {
    if !value.is_finite() || value < 0.0 {
        return Err(LayoutError::NonFiniteGeometry(format!(
            "{context} must be finite and non-negative: {value}"
        )));
    }
    Ok(value)
}

pub(crate) fn validate_size(size: Size, context: &str) -> Result<Size, LayoutError> {
    if !size.width.is_finite() || !size.height.is_finite() || size.width < 0.0 || size.height < 0.0
    {
        return Err(LayoutError::NonFiniteGeometry(format!(
            "{context} must have finite non-negative size: {size:?}"
        )));
    }
    Ok(size)
}

pub(crate) fn validate_max_size(size: Size, context: &str) -> Result<Size, LayoutError> {
    if size.width.is_nan() || size.height.is_nan() || size.width < 0.0 || size.height < 0.0 {
        return Err(LayoutError::NonFiniteGeometry(format!(
            "{context} must have non-NaN non-negative max size: {size:?}"
        )));
    }
    Ok(size)
}

fn sanitize_finite(v: f32) -> f32 {
    if v.is_finite() && v > 0.0 { v } else { 0.0 }
}

fn sanitize_max(v: f32) -> f32 {
    if v.is_nan() || v <= 0.0 { 0.0 } else { v }
}

fn clamp_axis(value: f32, min: f32, max: f32) -> f32 {
    let lo = sanitize_finite(min);
    let hi = sanitize_max(max).max(lo);
    let v = sanitize_finite(value);
    if hi.is_finite() {
        v.clamp(lo, hi)
    } else {
        v.max(lo)
    }
}

fn resolve_axis(length: Length, min: f32, max: f32, intrinsic: f32) -> f32 {
    let lo = sanitize_finite(min);
    let hi = sanitize_max(max).max(lo);
    let intr = sanitize_finite(intrinsic);

    let desired = match length {
        Length::Fixed(px) => sanitize_finite(px),
        Length::Fill | Length::FillPortion(1..) => {
            if hi.is_finite() {
                hi
            } else {
                intr
            }
        }
        Length::Shrink | Length::FillPortion(0) => intr,
    };

    if hi.is_finite() {
        desired.clamp(lo, hi)
    } else {
        desired.max(lo)
    }
}
