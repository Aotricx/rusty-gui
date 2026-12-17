//! Layered `Stack` solver with explicit `OverlapPolicy::AllowIntentional`.

use crate::color::Color;
use crate::error::LayoutError;
use crate::geometry::{Insets, Rect, Size};
use crate::layout::{ContrastSample, LayoutNode, OverlapPolicy, WidgetRole};
use crate::layout_engine::length::{Alignment, Length, Sizing};
use crate::layout_engine::limits::{validate_insets, validate_rect, validate_size};
use crate::widget::WidgetId;

/// Configuration for a `Stack` container whose children intentionally share the same bounds.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct StackSpec {
    /// Internal padding applied around all layers.
    pub padding: Insets,
    /// Default horizontal alignment for layers without an explicit override.
    pub align_x: Alignment,
    /// Default vertical alignment for layers without an explicit override.
    pub align_y: Alignment,
}

impl StackSpec {
    /// Creates a new `StackSpec` with zero padding and start alignment.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            padding: Insets::ZERO,
            align_x: Alignment::Start,
            align_y: Alignment::Start,
        }
    }

    /// Sets stack padding.
    #[must_use]
    pub const fn with_padding(mut self, padding: Insets) -> Self {
        self.padding = padding;
        self
    }

    /// Sets default layer alignment.
    #[must_use]
    pub const fn with_alignment(mut self, align_x: Alignment, align_y: Alignment) -> Self {
        self.align_x = align_x;
        self.align_y = align_y;
        self
    }
}

/// Specification of a single layer inside a `Stack`.
#[derive(Debug, Clone, PartialEq)]
pub struct StackLayer {
    /// Stable widget identifier for the layer's emitted `LayoutNode`.
    pub id: WidgetId,
    /// Human-readable debug label.
    pub label: String,
    /// Semantic role for this layer.
    pub role: WidgetRole,
    /// Width and height sizing strategy.
    pub sizing: Sizing,
    /// Measured intrinsic size.
    pub intrinsic: Size,
    /// Optional per-layer horizontal alignment override.
    pub align_x: Option<Alignment>,
    /// Optional per-layer vertical alignment override.
    pub align_y: Option<Alignment>,
    /// Optional per-layer edge inset inside the stack's padded box (e.g. badge margin).
    pub inset: Insets,
    /// Whether this layer is interactive.
    pub interactive: bool,
    /// Optional contrast pair for automated WCAG verification.
    pub contrast: Option<ContrastSample>,
    /// Optional nested child nodes under this layer.
    pub children: Vec<LayoutNode>,
}

impl StackLayer {
    /// Creates a new stack layer with `Sizing::shrink()`.
    #[must_use]
    pub fn new(id: WidgetId, label: impl Into<String>, role: WidgetRole) -> Self {
        Self {
            id,
            label: label.into(),
            role,
            sizing: Sizing::shrink(),
            intrinsic: Size::ZERO,
            align_x: None,
            align_y: None,
            inset: Insets::ZERO,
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

    /// Overrides horizontal and vertical alignment for this layer.
    #[must_use]
    pub const fn with_align(mut self, align_x: Alignment, align_y: Alignment) -> Self {
        self.align_x = Some(align_x);
        self.align_y = Some(align_y);
        self
    }

    /// Insets this layer inside the stack's inner box.
    #[must_use]
    pub const fn with_inset(mut self, inset: Insets) -> Self {
        self.inset = inset;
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
        validate_size(self.intrinsic, "stack layer intrinsic")?;
        validate_insets(self.inset, "stack layer inset")?;
        Ok(())
    }
}

/// Output of a solved stack layout pass.
#[derive(Debug, Clone, PartialEq)]
pub struct StackOutput {
    /// Parent `LayoutNode` marked with [`OverlapPolicy::AllowIntentional`].
    pub node: LayoutNode,
    /// Padded inner rectangle shared by all layers.
    pub inner_rect: Rect,
    /// Resolved layer rectangles in painter order (back to front).
    pub layer_rects: Vec<Rect>,
}

/// Solves a layered `Stack` layout within `bounds`, emitting a [`LayoutNode`] with
/// [`OverlapPolicy::AllowIntentional`] so intentional layering passes `probe::audit_tree`.
pub fn solve_stack(
    id: WidgetId,
    label: impl Into<String>,
    spec: &StackSpec,
    bounds: Rect,
    layers: &[StackLayer],
) -> Result<StackOutput, LayoutError> {
    validate_rect(bounds, "stack container")?;
    validate_insets(spec.padding, "stack padding")?;
    for layer in layers {
        layer.validate()?;
    }

    let inner_rect = bounds.inset(spec.padding);
    let mut layer_rects = Vec::with_capacity(layers.len());
    let mut child_nodes = Vec::with_capacity(layers.len());

    for layer in layers {
        let slot = inner_rect.inset(layer.inset);
        let ax = layer.align_x.unwrap_or(spec.align_x);
        let ay = layer.align_y.unwrap_or(spec.align_y);

        let w = resolve_layer_dim(layer.sizing.width, layer.intrinsic.width, slot.width, ax);
        let h = resolve_layer_dim(layer.sizing.height, layer.intrinsic.height, slot.height, ay);

        let ox = match ax {
            Alignment::Start | Alignment::Stretch => 0.0,
            Alignment::Center => ((slot.width - w) * 0.5).max(0.0),
            Alignment::End => (slot.width - w).max(0.0),
        };
        let oy = match ay {
            Alignment::Start | Alignment::Stretch => 0.0,
            Alignment::Center => ((slot.height - h) * 0.5).max(0.0),
            Alignment::End => (slot.height - h).max(0.0),
        };

        let rect = Rect::new(slot.x + ox, slot.y + oy, w, h);

        let mut child_node = LayoutNode::new(layer.id, layer.label.clone(), layer.role, rect)
            .with_interactive(layer.interactive);
        if let Some(sample) = layer.contrast {
            child_node = child_node.with_contrast(sample.fg, sample.bg, sample.large_or_ui);
        }
        if !layer.children.is_empty() {
            child_node = child_node.with_children(layer.children.clone());
        }

        layer_rects.push(rect);
        child_nodes.push(child_node);
    }

    let node = LayoutNode::new(id, label, WidgetRole::Container, bounds)
        .with_padding(spec.padding)
        .with_overlap_policy(OverlapPolicy::AllowIntentional)
        .with_children(child_nodes);

    Ok(StackOutput {
        node,
        inner_rect,
        layer_rects,
    })
}

fn resolve_layer_dim(length: Length, intrinsic: f32, avail: f32, align: Alignment) -> f32 {
    let desired = match length {
        Length::Fixed(px) => px,
        Length::Fill | Length::FillPortion(1..) => avail,
        Length::Shrink | Length::FillPortion(0) => {
            if align == Alignment::Stretch {
                avail
            } else {
                intrinsic
            }
        }
    };
    desired.clamp(0.0, avail.max(0.0))
}
