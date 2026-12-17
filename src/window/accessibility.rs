//! Platform-neutral accessibility snapshots derived from layout metadata.
/// Semantic roles currently provided by the layout engine.
pub use crate::WidgetRole as Role;
use crate::{LayoutNode, Rect, WidgetId};

/// A semantic element in logical window coordinates.
#[derive(Debug, Clone, PartialEq)]
pub struct AccessibilityNode {
    /// Stable element identity.
    pub id: WidgetId,
    /// Layout-provided label.
    pub label: String,
    /// Semantic category.
    pub role: Role,
    /// Element bounds relative to the window content area.
    pub bounds: Rect,
    /// Whether the element accepts input.
    pub interactive: bool,
    /// Whether the element has keyboard focus.
    pub focused: bool,
    /// Descendants in document order.
    pub children: Vec<Self>,
}

/// A window's accessible content at one layout pass.
#[derive(Debug, Clone, PartialEq)]
pub struct AccessibilityTree {
    /// Root of the content subtree.
    pub root: AccessibilityNode,
}
impl AccessibilityTree {
    /// Snapshot geometry, semantic roles, and state without retaining the layout.
    pub fn from_layout(root: &LayoutNode, focused: Option<WidgetId>) -> Self {
        fn visit(node: &LayoutNode, focused: Option<WidgetId>) -> AccessibilityNode {
            AccessibilityNode {
                id: node.id,
                label: node.label.clone(),
                role: node.role,
                bounds: node.bounds,
                interactive: node.interactive,
                focused: Some(node.id) == focused,
                children: node
                    .children
                    .iter()
                    .map(|child| visit(child, focused))
                    .collect(),
            }
        }
        Self {
            root: visit(root, focused),
        }
    }
}
