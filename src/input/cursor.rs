//! Platform-neutral cursor requests.

/// Cursor shown over a hitbox or during capture.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum CursorIcon {
    /// Platform arrow.
    #[default]
    Default,
    /// Pointing hand over a clickable target.
    Pointer,
    /// Text insertion beam.
    Text,
    /// Open hand over a draggable target.
    Grab,
    /// Closed hand during a drag.
    Grabbing,
    /// Horizontal resize.
    ResizeEW,
    /// Vertical resize.
    ResizeNS,
    /// Operation unavailable.
    NotAllowed,
    /// Precision selection or drawing tool.
    Crosshair,
}
