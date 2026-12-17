//! Scrollable viewport math, wheel chaining, focus-reveal (`scroll_to_rect`), and scrollbar geometry.

use crate::error::LayoutError;
use crate::geometry::{Point, Rect, Size};
use crate::layout::{ClipPolicy, LayoutNode, OverlapPolicy, WidgetRole};
use crate::layout_engine::limits::{validate_rect, validate_size};
use crate::layout_engine::translate_layout_node;
use crate::widget::WidgetId;

/// Enabled scrolling directions for a scrollable viewport.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ScrollAxes {
    /// Allow horizontal scrolling.
    pub horizontal: bool,
    /// Allow vertical scrolling.
    pub vertical: bool,
}

impl ScrollAxes {
    /// Scrolling disabled on both axes.
    pub const NONE: Self = Self {
        horizontal: false,
        vertical: false,
    };
    /// Vertical scrolling only.
    pub const VERTICAL: Self = Self {
        horizontal: false,
        vertical: true,
    };
    /// Horizontal scrolling only.
    pub const HORIZONTAL: Self = Self {
        horizontal: true,
        vertical: false,
    };
    /// Scrolling enabled on both horizontal and vertical axes.
    pub const BOTH: Self = Self {
        horizontal: true,
        vertical: true,
    };
}

/// Consumed and unconsumed wheel delta returned by [`ScrollState::apply_wheel`].
///
/// Ancestor scrollables consume `remaining_x` / `remaining_y` to achieve seamless nested scroll chaining.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WheelOutcome {
    /// Horizontal wheel delta consumed by this scrollable.
    pub consumed_x: f32,
    /// Vertical wheel delta consumed by this scrollable.
    pub consumed_y: f32,
    /// Unconsumed horizontal wheel delta to propagate to parent scrollables.
    pub remaining_x: f32,
    /// Unconsumed vertical wheel delta to propagate to parent scrollables.
    pub remaining_y: f32,
}

impl WheelOutcome {
    /// Returns `true` if any portion of the wheel delta changed the scroll offset.
    #[must_use]
    pub fn consumed_any(&self) -> bool {
        self.consumed_x.abs() > f32::EPSILON || self.consumed_y.abs() > f32::EPSILON
    }

    /// Returns `true` if unconsumed delta remains for ancestor scrollables.
    #[must_use]
    pub fn has_remainder(&self) -> bool {
        self.remaining_x.abs() > f32::EPSILON || self.remaining_y.abs() > f32::EPSILON
    }
}

/// Sizing parameters for scrollbar tracks and thumbs.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ScrollbarSpec {
    /// Track thickness in logical pixels.
    pub thickness: f32,
    /// Margin inset between the track and viewport edges.
    pub margin: f32,
    /// Minimum draggable thumb length along the scroll axis.
    pub min_thumb_length: f32,
}

impl Default for ScrollbarSpec {
    fn default() -> Self {
        Self {
            thickness: 8.0,
            margin: 2.0,
            min_thumb_length: 24.0,
        }
    }
}

/// Computed logical rectangles for a scrollbar track and draggable thumb.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ScrollbarGeometry {
    /// Track rectangle strictly contained inside the viewport.
    pub track: Rect,
    /// Thumb rectangle strictly contained inside `track`.
    pub thumb: Rect,
    /// Normalized scroll progress in `0.0..=1.0`.
    pub ratio: f32,
}

/// Persistent scroll offset and extent state for a scrollable viewport.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct ScrollState {
    /// Current horizontal scroll offset in logical pixels (`>= 0.0`).
    pub offset_x: f32,
    /// Current vertical scroll offset in logical pixels (`>= 0.0`).
    pub offset_y: f32,
    /// Full logical extent of the scrollable content.
    pub content_size: Size,
    /// Visible viewport extent.
    pub viewport_size: Size,
}

impl ScrollState {
    /// Creates a new `ScrollState` positioned at `(0, 0)`.
    #[must_use]
    pub fn new(content_size: Size, viewport_size: Size) -> Self {
        let mut state = Self {
            offset_x: 0.0,
            offset_y: 0.0,
            content_size,
            viewport_size,
        };
        state.clamp();
        state
    }

    /// Maximum valid horizontal scroll offset.
    #[must_use]
    pub fn max_offset_x(&self) -> f32 {
        let raw = self.content_size.width - self.viewport_size.width;
        if raw.is_finite() && raw > 0.0 {
            raw
        } else {
            0.0
        }
    }

    /// Maximum valid vertical scroll offset.
    #[must_use]
    pub fn max_offset_y(&self) -> f32 {
        let raw = self.content_size.height - self.viewport_size.height;
        if raw.is_finite() && raw > 0.0 {
            raw
        } else {
            0.0
        }
    }

    /// Returns `true` if content overflows horizontally.
    #[must_use]
    pub fn can_scroll_x(&self) -> bool {
        self.max_offset_x() > 0.0
    }

    /// Returns `true` if content overflows vertically.
    #[must_use]
    pub fn can_scroll_y(&self) -> bool {
        self.max_offset_y() > 0.0
    }

    /// Clamps `offset_x` and `offset_y` to `[0.0, max_offset]` and sanitizes non-finite values.
    pub fn clamp(&mut self) {
        let ox = if self.offset_x.is_finite() {
            self.offset_x
        } else {
            0.0
        };
        let oy = if self.offset_y.is_finite() {
            self.offset_y
        } else {
            0.0
        };
        self.offset_x = ox.clamp(0.0, self.max_offset_x());
        self.offset_y = oy.clamp(0.0, self.max_offset_y());
    }

    /// Sets the scroll offset and clamps it within bounds.
    pub fn set_offset(&mut self, x: f32, y: f32) {
        self.offset_x = x;
        self.offset_y = y;
        self.clamp();
    }

    /// Applies wheel/trackpad scroll deltas along `axes`, clamping at scroll bounds and returning
    /// both the consumed portion and any unconsumed remainder for nested scroll chaining.
    pub fn apply_wheel(&mut self, delta_x: f32, delta_y: f32, axes: ScrollAxes) -> WheelOutcome {
        self.clamp();
        let dx = if delta_x.is_finite() { delta_x } else { 0.0 };
        let dy = if delta_y.is_finite() { delta_y } else { 0.0 };

        let (consumed_x, remaining_x) = if axes.horizontal {
            let prev = self.offset_x;
            let next = (prev + dx).clamp(0.0, self.max_offset_x());
            self.offset_x = next;
            let consumed = next - prev;
            (consumed, dx - consumed)
        } else {
            (0.0, dx)
        };

        let (consumed_y, remaining_y) = if axes.vertical {
            let prev = self.offset_y;
            let next = (prev + dy).clamp(0.0, self.max_offset_y());
            self.offset_y = next;
            let consumed = next - prev;
            (consumed, dy - consumed)
        } else {
            (0.0, dy)
        };

        WheelOutcome {
            consumed_x,
            consumed_y,
            remaining_x,
            remaining_y,
        }
    }

    /// Adjusts `offset_x` and `offset_y` minimally so that `target` (in content-local coordinates)
    /// is visible within the viewport with optional breathing room `margin`.
    ///
    /// Returns `true` if either scroll offset changed. Already-visible targets leave offsets untouched.
    pub fn scroll_to_rect(&mut self, target: Rect, margin: f32) -> bool {
        self.clamp();
        if !target.x.is_finite()
            || !target.y.is_finite()
            || !target.width.is_finite()
            || !target.height.is_finite()
        {
            return false;
        }
        let m = if margin.is_finite() && margin > 0.0 {
            margin
        } else {
            0.0
        };

        let prev_x = self.offset_x;
        let prev_y = self.offset_y;

        self.offset_x = reveal_axis(
            self.offset_x,
            self.viewport_size.width,
            target.x,
            target.width,
            m,
        );
        self.offset_y = reveal_axis(
            self.offset_y,
            self.viewport_size.height,
            target.y,
            target.height,
            m,
        );
        self.clamp();

        (self.offset_x - prev_x).abs() > f32::EPSILON
            || (self.offset_y - prev_y).abs() > f32::EPSILON
    }

    /// Translates a content-local rectangle into window coordinates for a viewport at `origin`.
    #[must_use]
    pub fn content_to_viewport(&self, viewport_origin: Point, content_rect: Rect) -> Rect {
        Rect::new(
            viewport_origin.x + content_rect.x - self.offset_x,
            viewport_origin.y + content_rect.y - self.offset_y,
            content_rect.width,
            content_rect.height,
        )
    }

    /// Translates a window-space pointer position into content-local coordinates.
    #[must_use]
    pub fn viewport_to_content(&self, viewport_origin: Point, window_point: Point) -> Point {
        Point::new(
            window_point.x - viewport_origin.x + self.offset_x,
            window_point.y - viewport_origin.y + self.offset_y,
        )
    }

    /// Computes vertical scrollbar track and thumb geometry strictly inside `viewport`,
    /// or `None` when vertical scrolling is unnecessary.
    #[must_use]
    pub fn vertical_scrollbar(
        &self,
        viewport: Rect,
        spec: ScrollbarSpec,
        reserve_corner: bool,
    ) -> Option<ScrollbarGeometry> {
        let max_y = self.max_offset_y();
        if max_y <= 0.0 || viewport.is_empty() || !self.content_size.height.is_finite() {
            return None;
        }
        let margin = sanitize_non_negative(spec.margin);
        let thickness =
            sanitize_non_negative(spec.thickness).min((viewport.width - margin * 2.0).max(0.0));
        let corner = if reserve_corner {
            thickness + margin
        } else {
            0.0
        };
        let track_h = (viewport.height - margin * 2.0 - corner).max(0.0);
        if thickness <= 0.0 || track_h <= 0.0 {
            return None;
        }

        let track = Rect::new(
            viewport.right() - margin - thickness,
            viewport.y + margin,
            thickness,
            track_h,
        );

        let visible_fraction =
            (self.viewport_size.height / self.content_size.height).clamp(0.0, 1.0);
        let min_thumb = sanitize_non_negative(spec.min_thumb_length).min(track.height);
        let thumb_h = (track.height * visible_fraction).clamp(min_thumb, track.height);
        let ratio = (self.offset_y / max_y).clamp(0.0, 1.0);
        let travel = (track.height - thumb_h).max(0.0);
        let thumb = Rect::new(track.x, track.y + ratio * travel, track.width, thumb_h);

        Some(ScrollbarGeometry {
            track,
            thumb,
            ratio,
        })
    }

    /// Computes horizontal scrollbar track and thumb geometry strictly inside `viewport`,
    /// or `None` when horizontal scrolling is unnecessary.
    #[must_use]
    pub fn horizontal_scrollbar(
        &self,
        viewport: Rect,
        spec: ScrollbarSpec,
        reserve_corner: bool,
    ) -> Option<ScrollbarGeometry> {
        let max_x = self.max_offset_x();
        if max_x <= 0.0 || viewport.is_empty() || !self.content_size.width.is_finite() {
            return None;
        }
        let margin = sanitize_non_negative(spec.margin);
        let thickness =
            sanitize_non_negative(spec.thickness).min((viewport.height - margin * 2.0).max(0.0));
        let corner = if reserve_corner {
            thickness + margin
        } else {
            0.0
        };
        let track_w = (viewport.width - margin * 2.0 - corner).max(0.0);
        if thickness <= 0.0 || track_w <= 0.0 {
            return None;
        }

        let track = Rect::new(
            viewport.x + margin,
            viewport.bottom() - margin - thickness,
            track_w,
            thickness,
        );

        let visible_fraction = (self.viewport_size.width / self.content_size.width).clamp(0.0, 1.0);
        let min_thumb = sanitize_non_negative(spec.min_thumb_length).min(track.width);
        let thumb_w = (track.width * visible_fraction).clamp(min_thumb, track.width);
        let ratio = (self.offset_x / max_x).clamp(0.0, 1.0);
        let travel = (track.width - thumb_w).max(0.0);
        let thumb = Rect::new(track.x + ratio * travel, track.y, thumb_w, track.height);

        Some(ScrollbarGeometry {
            track,
            thumb,
            ratio,
        })
    }

    /// Applies a pointer drag delta along the vertical scrollbar track to `offset_y`.
    pub fn drag_vertical_thumb(&mut self, track: Rect, thumb_height: f32, delta_y: f32) {
        let travel = (track.height - thumb_height).max(0.0);
        if travel <= 0.0 || !delta_y.is_finite() {
            return;
        }
        let ratio_delta = delta_y / travel;
        self.offset_y += ratio_delta * self.max_offset_y();
        self.clamp();
    }

    /// Applies a pointer drag delta along the horizontal scrollbar track to `offset_x`.
    pub fn drag_horizontal_thumb(&mut self, track: Rect, thumb_width: f32, delta_x: f32) {
        let travel = (track.width - thumb_width).max(0.0);
        if travel <= 0.0 || !delta_x.is_finite() {
            return;
        }
        let ratio_delta = delta_x / travel;
        self.offset_x += ratio_delta * self.max_offset_x();
        self.clamp();
    }
}

/// Output of a solved scrollable viewport pass.
#[derive(Debug, Clone, PartialEq)]
pub struct ScrollableOutput {
    /// Viewport `LayoutNode` marked with [`ClipPolicy::ScrollViewport`] and scrolled children.
    pub node: LayoutNode,
    /// Clipped viewport rectangle in window coordinates.
    pub viewport: Rect,
    /// Computed vertical scrollbar geometry when enabled and content overflows vertically.
    pub vertical_scrollbar: Option<ScrollbarGeometry>,
    /// Computed horizontal scrollbar geometry when enabled and content overflows horizontally.
    pub horizontal_scrollbar: Option<ScrollbarGeometry>,
}

/// Solves a scrollable viewport, clamping `state`, translating content-local `content_children`
/// into scrolled window coordinates, computing scrollbar thumb geometry, and emitting a
/// [`LayoutNode`] marked with [`ClipPolicy::ScrollViewport`].
pub fn solve_scrollable(
    id: WidgetId,
    label: impl Into<String>,
    viewport: Rect,
    state: &mut ScrollState,
    axes: ScrollAxes,
    scrollbar_spec: ScrollbarSpec,
    mut content_children: Vec<LayoutNode>,
) -> Result<ScrollableOutput, LayoutError> {
    validate_rect(viewport, "scrollable viewport")?;
    validate_size(state.content_size, "scrollable content_size")?;

    state.viewport_size = viewport.size();
    state.clamp();

    let dx = viewport.x - if axes.horizontal { state.offset_x } else { 0.0 };
    let dy = viewport.y - if axes.vertical { state.offset_y } else { 0.0 };
    for child in &mut content_children {
        translate_layout_node(child, dx, dy);
    }

    let show_v = axes.vertical && state.can_scroll_y();
    let show_h = axes.horizontal && state.can_scroll_x();
    let reserve_corner = show_v && show_h;

    let vertical_scrollbar = if show_v {
        state.vertical_scrollbar(viewport, scrollbar_spec, reserve_corner)
    } else {
        None
    };
    let horizontal_scrollbar = if show_h {
        state.horizontal_scrollbar(viewport, scrollbar_spec, reserve_corner)
    } else {
        None
    };

    let node = LayoutNode::new(id, label, WidgetRole::Container, viewport)
        .with_clip_policy(ClipPolicy::ScrollViewport)
        .with_overlap_policy(OverlapPolicy::Forbid)
        .with_children(content_children);

    Ok(ScrollableOutput {
        node,
        viewport,
        vertical_scrollbar,
        horizontal_scrollbar,
    })
}

fn reveal_axis(
    offset: f32,
    viewport_len: f32,
    target_pos: f32,
    target_len: f32,
    margin: f32,
) -> f32 {
    if viewport_len <= 0.0 {
        return offset;
    }
    let desired_start = target_pos - margin;
    let desired_end = target_pos + target_len + margin;
    let view_end = offset + viewport_len;

    if desired_start < offset {
        desired_start
    } else if desired_end > view_end {
        if (desired_end - desired_start) > viewport_len {
            desired_start
        } else {
            desired_end - viewport_len
        }
    } else {
        offset
    }
}

fn sanitize_non_negative(v: f32) -> f32 {
    if v.is_finite() && v > 0.0 { v } else { 0.0 }
}
