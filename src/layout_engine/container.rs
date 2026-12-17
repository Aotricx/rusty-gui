//! Single-child `Container` solver with padding, max bounds, alignment, and concentric radii.

use crate::color::Color;
use crate::error::LayoutError;
use crate::geometry::{CornerRadii, Insets, Rect, Size};
use crate::layout::{ContrastSample, LayoutNode, OverlapPolicy, WidgetRole};
use crate::layout_engine::length::{Alignment, Length, Sizing};
use crate::layout_engine::limits::{
    Limits, validate_insets, validate_non_negative, validate_rect, validate_size,
};
use crate::widget::WidgetId;

/// Configuration for a padded, optionally max-constrained, aligned container.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct ContainerSpec {
    /// Internal padding applied inside the container's outer bounds.
    pub padding: Insets,
    /// Optional maximum width for the child content area (e.g. centered readable column).
    pub max_width: Option<f32>,
    /// Optional maximum height for the child content area.
    pub max_height: Option<f32>,
    /// Horizontal alignment of the child inside the padded content box.
    pub align_x: Alignment,
    /// Vertical alignment of the child inside the padded content box.
    pub align_y: Alignment,
}

impl ContainerSpec {
    /// Creates an empty container spec with zero padding and start alignment.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            padding: Insets::ZERO,
            max_width: None,
            max_height: None,
            align_x: Alignment::Start,
            align_y: Alignment::Start,
        }
    }

    /// Sets container edge padding.
    #[must_use]
    pub const fn with_padding(mut self, padding: Insets) -> Self {
        self.padding = padding;
        self
    }

    /// Sets an optional maximum content width.
    #[must_use]
    pub const fn with_max_width(mut self, max_width: f32) -> Self {
        self.max_width = Some(max_width);
        self
    }

    /// Sets an optional maximum content height.
    #[must_use]
    pub const fn with_max_height(mut self, max_height: f32) -> Self {
        self.max_height = Some(max_height);
        self
    }

    /// Sets horizontal and vertical alignment for the child.
    #[must_use]
    pub const fn with_alignment(mut self, align_x: Alignment, align_y: Alignment) -> Self {
        self.align_x = align_x;
        self.align_y = align_y;
        self
    }

    fn validate(&self) -> Result<(), LayoutError> {
        validate_insets(self.padding, "container padding")?;
        if let Some(w) = self.max_width {
            validate_non_negative(w, "container max_width")?;
        }
        if let Some(h) = self.max_height {
            validate_non_negative(h, "container max_height")?;
        }
        Ok(())
    }
}

/// Specification of the single child hosted inside a `Container`.
#[derive(Debug, Clone, PartialEq)]
pub struct ContainerChild {
    /// Stable widget identifier for the child's emitted `LayoutNode`.
    pub id: WidgetId,
    /// Human-readable label for geometry probes.
    pub label: String,
    /// Semantic role for the child's emitted `LayoutNode`.
    pub role: WidgetRole,
    /// Width and height sizing strategy.
    pub sizing: Sizing,
    /// Measured intrinsic content size.
    pub intrinsic: Size,
    /// Whether this child is interactive.
    pub interactive: bool,
    /// Optional contrast pair attached to the child node.
    pub contrast: Option<ContrastSample>,
    /// Optional nested child nodes under this child.
    pub children: Vec<LayoutNode>,
}

impl ContainerChild {
    /// Creates a new container child specification with `Sizing::shrink()`.
    #[must_use]
    pub fn new(id: WidgetId, label: impl Into<String>, role: WidgetRole) -> Self {
        Self {
            id,
            label: label.into(),
            role,
            sizing: Sizing::shrink(),
            intrinsic: Size::ZERO,
            interactive: role == WidgetRole::Control,
            contrast: None,
            children: Vec::new(),
        }
    }

    /// Sets width and height sizing rules.
    #[must_use]
    pub const fn with_sizing(mut self, sizing: Sizing) -> Self {
        self.sizing = sizing;
        self
    }

    /// Sets measured intrinsic size.
    #[must_use]
    pub const fn with_intrinsic(mut self, intrinsic: Size) -> Self {
        self.intrinsic = intrinsic;
        self
    }

    /// Explicitly marks interactivity.
    #[must_use]
    pub const fn with_interactive(mut self, interactive: bool) -> Self {
        self.interactive = interactive;
        self
    }

    /// Attaches a WCAG contrast sample.
    #[must_use]
    pub const fn with_contrast(mut self, fg: Color, bg: Color, large_or_ui: bool) -> Self {
        self.contrast = Some(ContrastSample {
            fg,
            bg,
            large_or_ui,
        });
        self
    }

    /// Attaches nested child nodes.
    #[must_use]
    pub fn with_children(mut self, children: Vec<LayoutNode>) -> Self {
        self.children = children;
        self
    }

    fn validate(&self) -> Result<(), LayoutError> {
        self.sizing.validate()?;
        validate_size(self.intrinsic, "container child intrinsic")?;
        Ok(())
    }
}

/// Output of a solved container layout pass.
#[derive(Debug, Clone, PartialEq)]
pub struct ContainerOutput {
    /// Laid-out parent `LayoutNode` containing the resolved child node (if any).
    pub node: LayoutNode,
    /// Padded interior rectangle of the container.
    pub inner_rect: Rect,
    /// Resolved rectangle of the child (or `inner_rect` when empty).
    pub child_rect: Rect,
}

/// Computes mathematically concentric corner radii for a surface nested inside a rounded parent.
///
/// Follows the design-system nested-radius rule (`child_r = max(0, parent_r - inset)`), using
/// each corner's minimum adjacent inset so inner fills, tracks, and overlays never leave
/// concentric corner seams.
#[must_use]
pub fn nested_corner_radii(parent: CornerRadii, padding: Insets) -> CornerRadii {
    let tl = padding.top.min(padding.left).max(0.0);
    let tr = padding.top.min(padding.right).max(0.0);
    let br = padding.bottom.min(padding.right).max(0.0);
    let bl = padding.bottom.min(padding.left).max(0.0);
    CornerRadii {
        top_left: (parent.top_left - tl).max(0.0),
        top_right: (parent.top_right - tr).max(0.0),
        bottom_right: (parent.bottom_right - br).max(0.0),
        bottom_left: (parent.bottom_left - bl).max(0.0),
    }
}

/// Computes concentric corner radii for a uniform `inset` using [`CornerRadii::inner`].
#[must_use]
pub fn nested_radius_uniform(parent: CornerRadii, inset: f32) -> CornerRadii {
    let clamped = if inset.is_finite() && inset > 0.0 {
        inset
    } else {
        0.0
    };
    parent.inner(clamped)
}

/// Measures the natural size required by a container wrapping an optional child within `limits`.
pub fn measure_container(
    spec: &ContainerSpec,
    limits: Limits,
    child: Option<&ContainerChild>,
) -> Result<Size, LayoutError> {
    limits.validate()?;
    spec.validate()?;
    let mut inner_limits = limits.pad(spec.padding);
    if let Some(mw) = spec.max_width {
        inner_limits = inner_limits.max_width(mw);
    }
    if let Some(mh) = spec.max_height {
        inner_limits = inner_limits.max_height(mh);
    }

    let child_size = match child {
        Some(c) => {
            c.validate()?;
            inner_limits.resolve_sizing(c.sizing, c.intrinsic)
        }
        None => Size::ZERO,
    };

    let total = Size::new(
        child_size.width + spec.padding.horizontal(),
        child_size.height + spec.padding.vertical(),
    );
    Ok(limits.clamp(total))
}

/// Solves a container layout within `bounds`, applying padding, optional `max_width`/`max_height`
/// clamping, and horizontal/vertical child alignment.
pub fn solve_container(
    id: WidgetId,
    label: impl Into<String>,
    role: WidgetRole,
    spec: &ContainerSpec,
    bounds: Rect,
    child: Option<&ContainerChild>,
) -> Result<ContainerOutput, LayoutError> {
    validate_rect(bounds, "container")?;
    spec.validate()?;

    let inner_rect = bounds.inset(spec.padding);
    let max_w = match spec.max_width {
        Some(mw) => inner_rect.width.min(mw),
        None => inner_rect.width,
    };
    let max_h = match spec.max_height {
        Some(mh) => inner_rect.height.min(mh),
        None => inner_rect.height,
    };

    let Some(child_spec) = child else {
        let node = LayoutNode::new(id, label, role, bounds)
            .with_padding(spec.padding)
            .with_content_bounds(inner_rect)
            .with_overlap_policy(OverlapPolicy::Forbid);
        return Ok(ContainerOutput {
            node,
            inner_rect,
            child_rect: inner_rect,
        });
    };

    child_spec.validate()?;

    let child_w = resolve_container_dim(
        child_spec.sizing.width,
        child_spec.intrinsic.width,
        max_w,
        spec.align_x,
    );
    let child_h = resolve_container_dim(
        child_spec.sizing.height,
        child_spec.intrinsic.height,
        max_h,
        spec.align_y,
    );

    let offset_x = match spec.align_x {
        Alignment::Start | Alignment::Stretch => 0.0,
        Alignment::Center => ((inner_rect.width - child_w) * 0.5).max(0.0),
        Alignment::End => (inner_rect.width - child_w).max(0.0),
    };
    let offset_y = match spec.align_y {
        Alignment::Start | Alignment::Stretch => 0.0,
        Alignment::Center => ((inner_rect.height - child_h) * 0.5).max(0.0),
        Alignment::End => (inner_rect.height - child_h).max(0.0),
    };

    let child_rect = Rect::new(
        inner_rect.x + offset_x,
        inner_rect.y + offset_y,
        child_w,
        child_h,
    );

    let mut child_node = LayoutNode::new(
        child_spec.id,
        child_spec.label.clone(),
        child_spec.role,
        child_rect,
    )
    .with_interactive(child_spec.interactive);
    if let Some(sample) = child_spec.contrast {
        child_node = child_node.with_contrast(sample.fg, sample.bg, sample.large_or_ui);
    }
    if !child_spec.children.is_empty() {
        child_node = child_node.with_children(child_spec.children.clone());
    }

    let node = LayoutNode::new(id, label, role, bounds)
        .with_padding(spec.padding)
        .with_content_bounds(child_rect)
        .with_overlap_policy(OverlapPolicy::Forbid)
        .with_children(vec![child_node]);

    Ok(ContainerOutput {
        node,
        inner_rect,
        child_rect,
    })
}

fn resolve_container_dim(length: Length, intrinsic: f32, max_dim: f32, align: Alignment) -> f32 {
    let desired = match length {
        Length::Fixed(px) => px,
        Length::Fill | Length::FillPortion(1..) => max_dim,
        Length::Shrink | Length::FillPortion(0) => {
            if align == Alignment::Stretch {
                max_dim
            } else {
                intrinsic
            }
        }
    };
    desired.clamp(0.0, max_dim.max(0.0))
}
