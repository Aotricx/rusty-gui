//! Layout tree metadata emitted during layout for automated geometry, alignment,
//! hit-target, clipping, and contrast probing.

use crate::accessibility::Semantics;
use crate::color::Color;
use crate::geometry::{Insets, Rect};
use crate::input::GroupOrientation;
use crate::widget::WidgetId;

/// Semantic role of a node in the laid-out widget tree.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WidgetRole {
    /// Structural layout container (stack, page, grid).
    Container,
    /// Framed surface (card, tile, panel).
    Surface,
    /// Interactive control (button, textbox, switch, tab, select).
    Control,
    /// Text run (label, heading, body, helper).
    Text,
    /// Floating overlay (popover, menu, dialog, tooltip).
    Overlay,
}

/// Keyboard-focus traversal hints a node contributes to the host's focus registry.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct FocusPolicy {
    /// `tabindex`: positive values are visited first in ascending order, `0` follows document
    /// order, negative values are focusable programmatically (or by pointer) but skipped by Tab.
    pub tab_index: i32,
    /// When set, this node is a roving-tabindex group: Tab visits one interactive descendant
    /// and arrow keys on the given axis move between them.
    pub group: Option<GroupOrientation>,
    /// When set, this node traps focus: only its descendants are reachable by Tab while it is
    /// laid out (modal dialogs). Focus returns to the previous control when it disappears.
    pub trap: bool,
}

/// Recorded contrast pair to be checked by `probe::audit_tree`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ContrastSample {
    /// Foreground color (text, icon, or indicator).
    pub fg: Color,
    /// Effective opaque background color behind the foreground.
    pub bg: Color,
    /// `true` for non-text UI indicators / large text (`3.0:1`), `false` for normal text (`4.5:1`).
    pub large_or_ui: bool,
}

/// Policy controlling whether children of a node may overlap each other in geometry probes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum OverlapPolicy {
    /// Sibling overlap is reported as a probe finding (default for rows, columns, grids).
    #[default]
    Forbid,
    /// Children intentionally overlap (e.g. `Stack` layers, badges, floating overlays).
    AllowIntentional,
}

/// Policy controlling how children are checked against parent and viewport bounds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ClipPolicy {
    /// Children must remain within parent and viewport bounds (default).
    #[default]
    Normal,
    /// Node is a scrolling viewport clipping children intentionally outside its visible box.
    ScrollViewport,
}

/// A single laid-out node describing exact geometry and accessibility contracts.
#[derive(Debug, Clone, PartialEq)]
pub struct LayoutNode {
    /// Stable widget identifier.
    pub id: WidgetId,
    /// Human-readable debug name (e.g. `"TextBox(email)"`).
    pub label: String,
    /// Semantic role.
    pub role: WidgetRole,
    /// Outer border-box rectangle in logical window coordinates.
    pub bounds: Rect,
    /// Inner content box (e.g. text slot) when distinct from `bounds`.
    pub content_bounds: Option<Rect>,
    /// Applied internal padding.
    pub padding: Insets,
    /// Whether this node accepts pointer/keyboard interaction.
    pub interactive: bool,
    /// Sibling overlap policy for this node's direct children.
    pub overlap_policy: OverlapPolicy,
    /// Clipping policy for this node's descendants.
    pub clip_policy: ClipPolicy,
    /// Optional foreground/background pair for automated contrast verification.
    pub contrast: Option<ContrastSample>,
    /// Optional accessibility semantics; defaults derive from [`Self::role`].
    pub semantics: Option<Semantics>,
    /// Keyboard traversal hints (tab index, roving group, focus trap).
    pub focus: FocusPolicy,
    /// An [`WidgetRole::Overlay`] that only draws on top (tooltip, cover, pointer marker) and
    /// never takes input away from its siblings.
    pub passive: bool,
    /// Child layout nodes.
    pub children: Vec<LayoutNode>,
}

impl LayoutNode {
    /// Creates a new layout node with sensible defaults.
    #[must_use]
    pub fn new(id: WidgetId, label: impl Into<String>, role: WidgetRole, bounds: Rect) -> Self {
        Self {
            id,
            label: label.into(),
            role,
            bounds,
            content_bounds: None,
            padding: Insets::ZERO,
            interactive: role == WidgetRole::Control,
            overlap_policy: OverlapPolicy::Forbid,
            clip_policy: ClipPolicy::Normal,
            contrast: None,
            semantics: None,
            focus: FocusPolicy::default(),
            passive: false,
            children: Vec::new(),
        }
    }

    /// Sets the sibling overlap policy for direct children.
    #[must_use]
    pub fn with_overlap_policy(mut self, policy: OverlapPolicy) -> Self {
        self.overlap_policy = policy;
        self
    }

    /// Sets the clipping policy for descendants.
    #[must_use]
    pub fn with_clip_policy(mut self, policy: ClipPolicy) -> Self {
        self.clip_policy = policy;
        self
    }

    /// Attaches inner content bounds.
    #[must_use]
    pub fn with_content_bounds(mut self, rect: Rect) -> Self {
        self.content_bounds = Some(rect);
        self
    }

    /// Attaches padding metadata.
    #[must_use]
    pub fn with_padding(mut self, padding: Insets) -> Self {
        self.padding = padding;
        self
    }

    /// Marks interactivity explicitly.
    #[must_use]
    pub fn with_interactive(mut self, interactive: bool) -> Self {
        self.interactive = interactive;
        self
    }

    /// Attaches a foreground/background contrast sample.
    #[must_use]
    pub fn with_contrast(mut self, fg: Color, bg: Color, large_or_ui: bool) -> Self {
        self.contrast = Some(ContrastSample {
            fg,
            bg,
            large_or_ui,
        });
        self
    }

    /// Attaches accessibility semantics.
    #[must_use]
    pub fn with_semantics(mut self, semantics: Semantics) -> Self {
        self.semantics = Some(semantics);
        self
    }

    /// Sets the `tabindex` (see [`FocusPolicy::tab_index`]).
    #[must_use]
    pub fn with_tab_index(mut self, index: i32) -> Self {
        self.focus.tab_index = index;
        self
    }

    /// Makes this node a roving focus group on `orientation`'s axis.
    #[must_use]
    pub fn with_focus_group(mut self, orientation: GroupOrientation) -> Self {
        self.focus.group = Some(orientation);
        self
    }

    /// Makes this node a focus trap (modal): Tab cycles only through its descendants.
    #[must_use]
    pub fn with_focus_trap(mut self) -> Self {
        self.focus.trap = true;
        self
    }

    /// Marks an overlay as decoration that never takes input (see [`Self::passive`]).
    #[must_use]
    pub fn with_passive(mut self) -> Self {
        self.passive = true;
        self
    }

    /// Whether this subtree shows an overlay. A closed one has empty bounds and does not count;
    /// with `modal`, neither does a [`Self::passive`] one.
    pub(crate) fn has_overlay(&self, modal: bool) -> bool {
        (self.role == WidgetRole::Overlay && !self.bounds.is_empty() && !(modal && self.passive))
            || self.children.iter().any(|child| child.has_overlay(modal))
    }

    /// Appends child nodes.
    #[must_use]
    pub fn with_children(mut self, children: Vec<LayoutNode>) -> Self {
        self.children = children;
        self
    }
}
