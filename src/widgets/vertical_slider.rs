//! Vertical slider control with keyboard and pointer dragging.

/// A stepped slider with its maximum at the top. Page keys move ten steps.
pub type VerticalSlider = super::slider::OrientedSlider<true>;
