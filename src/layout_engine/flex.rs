//! Constraint-based single-axis Flexbox (`Row` and `Column`) layout solver.

use crate::color::Color;
use crate::error::LayoutError;
use crate::geometry::{Insets, Rect, Size};
use crate::layout::{ContrastSample, LayoutNode, OverlapPolicy, WidgetRole};
use crate::layout_engine::length::{Alignment, Axis, Length, Sizing};
use crate::layout_engine::limits::{
    Limits, validate_insets, validate_max_size, validate_non_negative, validate_rect, validate_size,
};
use crate::widget::WidgetId;

/// Configuration for a horizontal (`Row`) or vertical (`Column`) flex container.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FlexSpec {
    /// Principal layout axis (`Horizontal` for `Row`, `Vertical` for `Column`).
    pub axis: Axis,
    /// Gap inserted between adjacent children along the main axis.
    pub spacing: f32,
    /// Internal padding inset around the flex container's children.
    pub padding: Insets,
    /// Cross-axis alignment applied to children.
    pub align_items: Alignment,
}

impl FlexSpec {
    /// Creates a horizontal `Row` specification with zero spacing and padding.
    #[must_use]
    pub const fn row() -> Self {
        Self {
            axis: Axis::Horizontal,
            spacing: 0.0,
            padding: Insets::ZERO,
            align_items: Alignment::Start,
        }
    }

    /// Creates a vertical `Column` specification with zero spacing and padding.
    #[must_use]
    pub const fn column() -> Self {
        Self {
            axis: Axis::Vertical,
            spacing: 0.0,
            padding: Insets::ZERO,
            align_items: Alignment::Start,
        }
    }

    /// Sets inter-child spacing along the main axis.
    #[must_use]
    pub const fn with_spacing(mut self, spacing: f32) -> Self {
        self.spacing = spacing;
        self
    }

    /// Sets internal padding around the container.
    #[must_use]
    pub const fn with_padding(mut self, padding: Insets) -> Self {
        self.padding = padding;
        self
    }

    /// Sets cross-axis alignment for children.
    #[must_use]
    pub const fn with_align_items(mut self, align_items: Alignment) -> Self {
        self.align_items = align_items;
        self
    }
}

impl Default for FlexSpec {
    fn default() -> Self {
        Self::row()
    }
}

/// Description of a single child participating in a flex layout pass.
#[derive(Debug, Clone, PartialEq)]
pub struct FlexItem {
    /// Stable widget identifier for the emitted `LayoutNode`.
    pub id: WidgetId,
    /// Human-readable debug label for automated geometry probes.
    pub label: String,
    /// Semantic role for the emitted `LayoutNode`.
    pub role: WidgetRole,
    /// Width and height sizing strategy.
    pub sizing: Sizing,
    /// Measured intrinsic content size used for `Length::Shrink` or unbounded axes.
    pub intrinsic: Size,
    /// Minimum allowed size for this child.
    pub min_size: Size,
    /// Maximum allowed size for this child (`f32::INFINITY` for unbounded).
    pub max_size: Size,
    /// Whether this child is interactive for hit-target probes.
    pub interactive: bool,
    /// Optional contrast pair attached to the emitted `LayoutNode`.
    pub contrast: Option<ContrastSample>,
    /// Pre-laid-out child nodes attached under this item's emitted `LayoutNode`.
    pub children: Vec<LayoutNode>,
}

impl FlexItem {
    /// Creates a new flex item with `Sizing::shrink()` and unconstrained bounds.
    #[must_use]
    pub fn new(id: WidgetId, label: impl Into<String>, role: WidgetRole) -> Self {
        Self {
            id,
            label: label.into(),
            role,
            sizing: Sizing::shrink(),
            intrinsic: Size::ZERO,
            min_size: Size::ZERO,
            max_size: Size {
                width: f32::INFINITY,
                height: f32::INFINITY,
            },
            interactive: role == WidgetRole::Control,
            contrast: None,
            children: Vec::new(),
        }
    }

    /// Sets the item's width/height sizing rules.
    #[must_use]
    pub const fn with_sizing(mut self, sizing: Sizing) -> Self {
        self.sizing = sizing;
        self
    }

    /// Sets the item's measured intrinsic size.
    #[must_use]
    pub const fn with_intrinsic(mut self, intrinsic: Size) -> Self {
        self.intrinsic = intrinsic;
        self
    }

    /// Sets the item's minimum size constraint.
    #[must_use]
    pub const fn with_min_size(mut self, min_size: Size) -> Self {
        self.min_size = min_size;
        self
    }

    /// Sets the item's maximum size constraint.
    #[must_use]
    pub const fn with_max_size(mut self, max_size: Size) -> Self {
        self.max_size = max_size;
        self
    }

    /// Explicitly sets whether this item is interactive.
    #[must_use]
    pub const fn with_interactive(mut self, interactive: bool) -> Self {
        self.interactive = interactive;
        self
    }

    /// Attaches a WCAG contrast sample to the emitted `LayoutNode`.
    #[must_use]
    pub const fn with_contrast(mut self, fg: Color, bg: Color, large_or_ui: bool) -> Self {
        self.contrast = Some(ContrastSample {
            fg,
            bg,
            large_or_ui,
        });
        self
    }

    /// Attaches nested child `LayoutNode`s under this item.
    #[must_use]
    pub fn with_children(mut self, children: Vec<LayoutNode>) -> Self {
        self.children = children;
        self
    }

    fn validate(&self) -> Result<(), LayoutError> {
        self.sizing.validate()?;
        validate_size(self.intrinsic, "flex item intrinsic")?;
        validate_size(self.min_size, "flex item min_size")?;
        validate_max_size(self.max_size, "flex item max_size")?;
        Ok(())
    }
}

/// Output of a solved flex layout pass.
#[derive(Debug, Clone, PartialEq)]
pub struct FlexOutput {
    /// Parent `LayoutNode` with `OverlapPolicy::Forbid` and laid-out child nodes.
    pub node: LayoutNode,
    /// Inner padded content rectangle of the container.
    pub content_rect: Rect,
    /// Exact resolved logical rectangles for every child, in input order.
    pub item_rects: Vec<Rect>,
    /// Total occupied content size including container padding.
    pub content_size: Size,
}

impl FlexOutput {
    /// Replaces the parent node's children with custom nested subtrees (for composed layouts).
    #[must_use]
    pub fn into_node_with_children(mut self, children: Vec<LayoutNode>) -> LayoutNode {
        self.node.children = children;
        self.node
    }
}

/// Measures the natural size required by a flex container within `limits`.
pub fn measure_flex(
    spec: &FlexSpec,
    limits: Limits,
    items: &[FlexItem],
) -> Result<Size, LayoutError> {
    limits.validate()?;
    validate_non_negative(spec.spacing, "flex spacing")?;
    validate_insets(spec.padding, "flex padding")?;
    for item in items {
        item.validate()?;
    }

    let axis = spec.axis;
    let total_gap = spec.spacing * (items.len().saturating_sub(1) as f32);
    let mut main_sum = total_gap;
    let mut max_cross = 0.0_f32;

    for item in items {
        let min_m = axis.main_size(item.min_size);
        let max_m = axis.main_size(item.max_size).max(min_m);
        let item_main = match item.sizing.main(axis) {
            Length::Fixed(px) => px.clamp(min_m, max_m),
            Length::Shrink | Length::Fill | Length::FillPortion(_) => {
                axis.main_size(item.intrinsic).clamp(min_m, max_m)
            }
        };
        main_sum += item_main;

        let min_c = axis.cross_size(item.min_size);
        let max_c = axis.cross_size(item.max_size).max(min_c);
        let item_cross = match item.sizing.cross(axis) {
            Length::Fixed(px) => px.clamp(min_c, max_c),
            Length::Shrink | Length::Fill | Length::FillPortion(_) => {
                axis.cross_size(item.intrinsic).clamp(min_c, max_c)
            }
        };
        max_cross = max_cross.max(item_cross);
    }

    let packed = axis.pack_size(main_sum, max_cross);
    let with_pad = Size::new(
        packed.width + spec.padding.horizontal(),
        packed.height + spec.padding.vertical(),
    );
    Ok(limits.clamp(with_pad))
}

/// Solves a horizontal (`Row`) or vertical (`Column`) flex layout within `bounds`.
///
/// Allocates fixed and intrinsic children first, distributes remaining space proportionally across
/// `Fill` and `FillPortion(w)` children with iterative min/max clamping and residual redistribution,
/// aligns children along the cross axis, and emits a probe-ready [`LayoutNode`] tree.
pub fn solve_flex(
    id: WidgetId,
    label: impl Into<String>,
    spec: &FlexSpec,
    bounds: Rect,
    items: &[FlexItem],
) -> Result<FlexOutput, LayoutError> {
    validate_rect(bounds, "flex container")?;
    validate_non_negative(spec.spacing, "flex spacing")?;
    validate_insets(spec.padding, "flex padding")?;
    for item in items {
        item.validate()?;
    }

    let inner = bounds.inset(spec.padding);
    let axis = spec.axis;

    if items.is_empty() {
        let node = LayoutNode::new(id, label, WidgetRole::Container, bounds)
            .with_padding(spec.padding)
            .with_overlap_policy(OverlapPolicy::Forbid);
        return Ok(FlexOutput {
            node,
            content_rect: inner,
            item_rects: Vec::new(),
            content_size: Size::new(spec.padding.horizontal(), spec.padding.vertical()),
        });
    }

    let n = items.len();
    let total_gap = spec.spacing * ((n - 1) as f32);
    let avail_main = (axis.main_size(inner.size()) - total_gap).max(0.0);
    let avail_cross = axis.cross_size(inner.size()).max(0.0);

    // Step 1: Resolve non-flexible children and collect flexible candidates.
    let mut main_sizes = vec![0.0_f32; n];
    let mut min_mains = vec![0.0_f32; n];
    let mut max_mains = vec![f32::INFINITY; n];
    let mut flex_weights = vec![0_u32; n];
    let mut fixed_total = 0.0_f64;

    for (i, item) in items.iter().enumerate() {
        let min_m = axis.main_size(item.min_size);
        let max_m = axis.main_size(item.max_size).max(min_m);
        min_mains[i] = min_m;
        max_mains[i] = max_m;

        match item.sizing.main(axis) {
            Length::Fixed(px) => {
                let len = px.clamp(min_m, max_m);
                main_sizes[i] = len;
                fixed_total += f64::from(len);
            }
            Length::Shrink | Length::FillPortion(0) => {
                let len = axis.main_size(item.intrinsic).clamp(min_m, max_m);
                main_sizes[i] = len;
                fixed_total += f64::from(len);
            }
            Length::Fill => {
                flex_weights[i] = 1;
            }
            Length::FillPortion(w) => {
                flex_weights[i] = u32::from(w);
            }
        }
    }

    // Step 2: Water-filling weighted distribution with min/max clamping & residual redistribution.
    let mut active: Vec<usize> = (0..n).filter(|&i| flex_weights[i] > 0).collect();
    let mut remaining = (f64::from(avail_main) - fixed_total).max(0.0);

    while !active.is_empty() {
        let total_weight: f64 = active.iter().map(|&i| f64::from(flex_weights[i])).sum();
        if total_weight <= 0.0 {
            break;
        }

        let mut newly_frozen = Vec::new();
        // Space that clamping would add to (min) or take from (max) the others.
        let mut violation = 0.0_f64;
        for &i in &active {
            let share = remaining * (f64::from(flex_weights[i]) / total_weight);
            let min_m = f64::from(min_mains[i]);
            let max_m = f64::from(max_mains[i]);
            if share < min_m {
                newly_frozen.push((i, min_m));
                violation += min_m - share;
            } else if share > max_m {
                newly_frozen.push((i, max_m));
                violation += max_m - share;
            }
        }
        // As in CSS flexbox, freeze only the side that dominates: resolving it moves every
        // other share, which can satisfy the opposite limit without clamping it.
        if violation > 0.0 {
            newly_frozen.retain(|&(i, len)| len == f64::from(min_mains[i]));
        } else if violation < 0.0 {
            newly_frozen.retain(|&(i, len)| len == f64::from(max_mains[i]));
        }

        if newly_frozen.is_empty() {
            for &i in &active {
                let share = remaining * (f64::from(flex_weights[i]) / total_weight);
                main_sizes[i] = share as f32;
            }
            break;
        }

        for &(i, frozen_len) in &newly_frozen {
            main_sizes[i] = frozen_len as f32;
            remaining = (remaining - frozen_len).max(0.0);
        }
        active.retain(|idx| {
            !newly_frozen
                .iter()
                .any(|&(frozen_idx, _)| frozen_idx == *idx)
        });
    }

    // Step 3: Position children along cumulative f64 main-axis boundaries to prevent drift.
    let main_start = f64::from(axis.main_origin(inner));
    let cross_start = axis.cross_origin(inner);
    let mut cursor = main_start;
    let mut max_child_cross = 0.0_f32;
    let mut item_rects = Vec::with_capacity(n);
    let mut child_nodes = Vec::with_capacity(n);

    for (i, item) in items.iter().enumerate() {
        let main_len = f64::from(main_sizes[i].max(0.0));
        let start = cursor as f32;
        let end = (cursor + main_len) as f32;
        let exact_main = (end - start).max(0.0);
        let min_c = axis.cross_size(item.min_size);
        let max_c = axis.cross_size(item.max_size).max(min_c);

        let desired_cross = match item.sizing.cross(axis) {
            Length::Fixed(px) => px.clamp(min_c, max_c),
            Length::Fill | Length::FillPortion(1..) => {
                if avail_cross >= min_c {
                    avail_cross.min(max_c)
                } else {
                    min_c
                }
            }
            Length::Shrink | Length::FillPortion(0) => {
                if spec.align_items == Alignment::Stretch {
                    if avail_cross >= min_c {
                        avail_cross.min(max_c)
                    } else {
                        min_c
                    }
                } else {
                    axis.cross_size(item.intrinsic).clamp(min_c, max_c)
                }
            }
        };

        let cross_offset = match spec.align_items {
            Alignment::Start | Alignment::Stretch => 0.0,
            Alignment::Center => ((avail_cross - desired_cross) * 0.5).max(0.0),
            Alignment::End => (avail_cross - desired_cross).max(0.0),
        };

        let rect = axis.pack_rect(start, cross_start + cross_offset, exact_main, desired_cross);
        cursor += main_len;
        if i + 1 < n {
            cursor += f64::from(spec.spacing);
        }
        max_child_cross = max_child_cross.max(desired_cross);

        let mut child_node = LayoutNode::new(item.id, item.label.clone(), item.role, rect)
            .with_interactive(item.interactive);
        if let Some(sample) = item.contrast {
            child_node = child_node.with_contrast(sample.fg, sample.bg, sample.large_or_ui);
        }
        if !item.children.is_empty() {
            child_node = child_node.with_children(item.children.clone());
        }

        item_rects.push(rect);
        child_nodes.push(child_node);
    }

    let occupied_main = ((cursor - main_start).max(0.0)) as f32;
    let occupied = axis.pack_size(occupied_main, max_child_cross);
    let content_size = Size::new(
        occupied.width + spec.padding.horizontal(),
        occupied.height + spec.padding.vertical(),
    );

    let node = LayoutNode::new(id, label, WidgetRole::Container, bounds)
        .with_padding(spec.padding)
        .with_overlap_policy(OverlapPolicy::Forbid)
        .with_children(child_nodes);

    Ok(FlexOutput {
        node,
        content_rect: inner,
        item_rects,
        content_size,
    })
}
