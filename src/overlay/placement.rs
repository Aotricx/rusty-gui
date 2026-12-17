//! Viewport-aware placement in logical window coordinates.

use crate::{Insets, Point, Rect, Size};

/// Preferred side and alignment for an overlay.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AnchorPlacement {
    /// Below the anchor, left edges aligned.
    BottomStart,
    /// Below the anchor, right edges aligned.
    BottomEnd,
    /// Above the anchor, left edges aligned.
    TopStart,
    /// Above the anchor, right edges aligned.
    TopEnd,
    /// Right of the anchor, top edges aligned.
    RightStart,
    /// Left of the anchor, top edges aligned.
    LeftStart,
    /// Centered in the viewport, independent of the anchor and offset.
    Center,
}

/// Measured overlay and current window geometry.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PlacementRequest {
    /// Trigger bounds after applying any scroll offsets.
    pub anchor: Rect,
    /// Desired content size before viewport constraints.
    pub overlay_size: Size,
    /// Available window rectangle.
    pub viewport: Rect,
    /// Initial side and alignment.
    pub preferred: AnchorPlacement,
    /// Gap between anchor and overlay on its placement axis.
    pub offset: f32,
    /// Minimum inset from viewport edges, limited to half each dimension.
    pub margin: f32,
}

/// Final geometry shared by painting, hit testing and dismissal.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PlacementResult {
    /// Constrained rectangle in window coordinates.
    pub bounds: Rect,
    /// Selected side and alignment.
    pub resolved: AnchorPlacement,
    /// Whether the opposite side was selected.
    pub flipped: bool,
    /// Whether keeping the overlay in bounds moved it after side selection.
    pub shifted: bool,
}

/// Places an overlay inside the inset viewport. If the preferred side is too
/// small, the roomier side wins. When neither side fits, the overlay may overlap
/// the anchor to retain as much content as possible.
#[must_use]
pub fn compute_placement(req: PlacementRequest) -> PlacementResult {
    use AnchorPlacement::*;

    let PlacementRequest {
        anchor,
        overlay_size,
        viewport,
        preferred,
        offset,
        margin,
    } = req;
    let margin = margin.max(0.);
    let area = viewport.inset(Insets::symmetric(
        margin.min(viewport.width * 0.5),
        margin.min(viewport.height * 0.5),
    ));
    let size = Size::new(
        overlay_size.width.min(area.width),
        overlay_size.height.min(area.height),
    );
    let above = anchor.y - offset - area.y;
    let below = area.bottom() - anchor.bottom() - offset;
    let left = anchor.x - offset - area.x;
    let right = area.right() - anchor.right() - offset;
    let resolved = match preferred {
        BottomStart if below < size.height && above > below => TopStart,
        BottomEnd if below < size.height && above > below => TopEnd,
        TopStart if above < size.height && below > above => BottomStart,
        TopEnd if above < size.height && below > above => BottomEnd,
        RightStart if right < size.width && left > right => LeftStart,
        LeftStart if left < size.width && right > left => RightStart,
        _ => preferred,
    };
    let x = match resolved {
        TopStart | BottomStart => anchor.x,
        TopEnd | BottomEnd => anchor.right() - size.width,
        RightStart => anchor.right() + offset,
        LeftStart => anchor.x - offset - size.width,
        Center => area.x + (area.width - size.width) * 0.5,
    };
    let y = match resolved {
        BottomStart | BottomEnd => anchor.bottom() + offset,
        TopStart | TopEnd => anchor.y - offset - size.height,
        LeftStart | RightStart => anchor.y,
        Center => area.y + (area.height - size.height) * 0.5,
    };
    let origin = Point::new(
        x.clamp(area.x, area.x + (area.width - size.width)),
        y.clamp(area.y, area.y + (area.height - size.height)),
    );
    PlacementResult {
        bounds: Rect::from_origin_size(origin, size),
        resolved,
        flipped: resolved != preferred,
        shifted: origin != Point::new(x, y),
    }
}
