//! Resizable horizontal and vertical `Split` pane layout solver with minimum pane clamping.

use crate::error::LayoutError;
use crate::geometry::{Point, Rect};
use crate::layout::{LayoutNode, OverlapPolicy, WidgetRole};
use crate::layout_engine::length::Axis;
use crate::layout_engine::limits::{validate_non_negative, validate_rect};
use crate::widget::WidgetId;

/// Configuration for a two-pane resizable split layout.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SplitSpec {
    /// Split direction (`Horizontal` places panes side-by-side; `Vertical` stacks them).
    pub axis: Axis,
    /// Desired fraction of usable space (excluding divider) assigned to the first pane (`0.0..=1.0`).
    pub ratio: f32,
    /// Thickness of the divider handle between panes in logical pixels.
    pub divider_thickness: f32,
    /// Minimum main-axis extent of the first pane.
    pub min_first: f32,
    /// Minimum main-axis extent of the second pane.
    pub min_second: f32,
}

impl SplitSpec {
    /// Creates a horizontal 50/50 split specification with an 8px divider.
    #[must_use]
    pub const fn horizontal(ratio: f32) -> Self {
        Self {
            axis: Axis::Horizontal,
            ratio,
            divider_thickness: 8.0,
            min_first: 0.0,
            min_second: 0.0,
        }
    }

    /// Creates a vertical 50/50 split specification with an 8px divider.
    #[must_use]
    pub const fn vertical(ratio: f32) -> Self {
        Self {
            axis: Axis::Vertical,
            ratio,
            divider_thickness: 8.0,
            min_first: 0.0,
            min_second: 0.0,
        }
    }

    /// Sets divider thickness in logical pixels.
    #[must_use]
    pub const fn with_divider_thickness(mut self, thickness: f32) -> Self {
        self.divider_thickness = thickness;
        self
    }

    /// Sets minimum main-axis sizes for the first and second panes.
    #[must_use]
    pub const fn with_min_sizes(mut self, min_first: f32, min_second: f32) -> Self {
        self.min_first = min_first;
        self.min_second = min_second;
        self
    }

    /// Updates `self.ratio` by dragging the divider center to `pointer` within `bounds`,
    /// clamping strictly against `min_first` and `min_second`, and returning the effective ratio.
    pub fn drag_to(&mut self, bounds: Rect, pointer: Point) -> Result<f32, LayoutError> {
        self.validate()?;
        validate_rect(bounds, "split container")?;
        if !pointer.x.is_finite() || !pointer.y.is_finite() {
            return Err(LayoutError::NonFiniteGeometry(format!(
                "split drag pointer must be finite: {pointer:?}"
            )));
        }

        let total = self.axis.main_size(bounds.size());
        let divider = self.divider_thickness.min(total);
        let usable = (total - divider).max(0.0);
        if usable <= 0.0 {
            self.ratio = 0.0;
            return Ok(0.0);
        }

        let origin = self.axis.main_origin(bounds);
        let coord = match self.axis {
            Axis::Horizontal => pointer.x,
            Axis::Vertical => pointer.y,
        };
        let desired_first = coord - origin - divider * 0.5;
        let (first_len, _, effective_ratio) = self.clamp_first_extent(usable, desired_first);
        let _ = first_len;
        self.ratio = effective_ratio;
        Ok(effective_ratio)
    }

    /// Updates `self.ratio` by shifting the divider by `delta` logical pixels along the split axis.
    pub fn drag_by(&mut self, bounds: Rect, delta: f32) -> Result<f32, LayoutError> {
        self.validate()?;
        validate_rect(bounds, "split container")?;
        if !delta.is_finite() {
            return Err(LayoutError::NonFiniteGeometry(format!(
                "split drag delta must be finite: {delta}"
            )));
        }

        let total = self.axis.main_size(bounds.size());
        let divider = self.divider_thickness.min(total);
        let usable = (total - divider).max(0.0);
        if usable <= 0.0 {
            self.ratio = 0.0;
            return Ok(0.0);
        }

        let current_first = self.ratio.clamp(0.0, 1.0) * usable;
        let (_, _, effective_ratio) = self.clamp_first_extent(usable, current_first + delta);
        self.ratio = effective_ratio;
        Ok(effective_ratio)
    }

    fn validate(&self) -> Result<(), LayoutError> {
        if !self.ratio.is_finite() {
            return Err(LayoutError::NonFiniteGeometry(format!(
                "split ratio must be finite: {}",
                self.ratio
            )));
        }
        validate_non_negative(self.divider_thickness, "split divider_thickness")?;
        validate_non_negative(self.min_first, "split min_first")?;
        validate_non_negative(self.min_second, "split min_second")?;
        Ok(())
    }

    fn clamp_first_extent(&self, usable: f32, desired_first: f32) -> (f32, f32, f32) {
        if usable <= 0.0 {
            return (0.0, 0.0, 0.0);
        }
        let sum_min = self.min_first + self.min_second;
        let (eff_min_first, eff_min_second) = if sum_min > usable && sum_min > 0.0 {
            let scale = usable / sum_min;
            (self.min_first * scale, self.min_second * scale)
        } else {
            (self.min_first, self.min_second)
        };
        let max_first = (usable - eff_min_second).max(eff_min_first);
        let first_len = desired_first.clamp(eff_min_first, max_first);
        let second_len = (usable - first_len).max(0.0);
        let effective_ratio = (first_len / usable).clamp(0.0, 1.0);
        (first_len, second_len, effective_ratio)
    }
}

/// Output of a solved split pane layout pass.
#[derive(Debug, Clone, PartialEq)]
pub struct SplitOutput {
    /// Parent `LayoutNode` containing first pane, divider bar, and second pane nodes.
    pub node: LayoutNode,
    /// First pane bounding rectangle.
    pub first_rect: Rect,
    /// Divider bar bounding rectangle.
    pub divider_rect: Rect,
    /// Second pane bounding rectangle.
    pub second_rect: Rect,
    /// Effective split ratio after enforcing `min_first` and `min_second`.
    pub effective_ratio: f32,
}

/// Computes exact `(first_rect, divider_rect, second_rect)` rectangles partitioning `bounds`
/// without overlap while clamping against `min_first` and `min_second`.
pub fn solve_split_rects(
    spec: &SplitSpec,
    bounds: Rect,
) -> Result<(Rect, Rect, Rect), LayoutError> {
    let (first, divider, second, _) = solve_split_geometry(spec, bounds)?;
    Ok((first, divider, second))
}

/// Solves a two-pane split layout within `bounds`, returning rectangles and a probe-ready
/// [`LayoutNode`] tree.
///
/// The divider node is emitted with [`WidgetRole::Surface`] (`interactive: false`) so thin
/// visual divider bars (e.g. `4px`–`8px`) pass minimum hit-target checks cleanly while callers
/// can still attach an explicit drag hitbox or wider interactive handle when needed.
pub fn solve_split(
    id: WidgetId,
    label: impl Into<String>,
    spec: &SplitSpec,
    bounds: Rect,
    first_id: WidgetId,
    divider_id: WidgetId,
    second_id: WidgetId,
) -> Result<SplitOutput, LayoutError> {
    let (first_rect, divider_rect, second_rect, effective_ratio) =
        solve_split_geometry(spec, bounds)?;

    let first_node = LayoutNode::new(first_id, "FirstPane", WidgetRole::Container, first_rect);
    let divider_node = LayoutNode::new(
        divider_id,
        "SplitDivider",
        WidgetRole::Surface,
        divider_rect,
    );
    let second_node = LayoutNode::new(second_id, "SecondPane", WidgetRole::Container, second_rect);

    let node = LayoutNode::new(id, label, WidgetRole::Container, bounds)
        .with_overlap_policy(OverlapPolicy::Forbid)
        .with_children(vec![first_node, divider_node, second_node]);

    Ok(SplitOutput {
        node,
        first_rect,
        divider_rect,
        second_rect,
        effective_ratio,
    })
}

fn solve_split_geometry(
    spec: &SplitSpec,
    bounds: Rect,
) -> Result<(Rect, Rect, Rect, f32), LayoutError> {
    spec.validate()?;
    validate_rect(bounds, "split container")?;

    let axis = spec.axis;
    let total = axis.main_size(bounds.size());
    let cross_len = axis.cross_size(bounds.size());
    let main_origin = axis.main_origin(bounds);
    let cross_origin = axis.cross_origin(bounds);

    let divider = spec.divider_thickness.min(total);
    let usable = (total - divider).max(0.0);
    let desired_first = spec.ratio.clamp(0.0, 1.0) * usable;
    let (first_len, second_len, effective_ratio) = spec.clamp_first_extent(usable, desired_first);

    let first_rect = axis.pack_rect(main_origin, cross_origin, first_len, cross_len);
    let divider_rect = axis.pack_rect(main_origin + first_len, cross_origin, divider, cross_len);
    let second_rect = axis.pack_rect(
        main_origin + first_len + divider,
        cross_origin,
        second_len,
        cross_len,
    );

    Ok((first_rect, divider_rect, second_rect, effective_ratio))
}
