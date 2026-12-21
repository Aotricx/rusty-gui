//! Dyn-compatible declarative widget contract, message sinks, event status, and tree operations.

use std::any::{Any, TypeId};
use std::collections::VecDeque;

use crate::error::{LayoutError, ReconcileError};
use crate::event::Event;
use crate::geometry::{Constraints, Rect, Size};
use crate::input::{ActionId, KeyContext};
use crate::layout::LayoutNode;
use crate::paint::Canvas;
use crate::tree::element::Element;
use crate::tree::reconcile::{
    ReconcileReport, reconcile_children_validated, validate_sibling_keys,
};
use crate::tree::state::Tree;
use crate::widget::{UiContext, WidgetId};

/// Result of dispatching an input event to a [`DeclarativeWidget`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum EventStatus {
    /// The widget did not consume the event; propagation may continue.
    #[default]
    Ignored,
    /// The widget consumed the event; further propagation should stop.
    Captured,
}

impl EventStatus {
    /// Returns `true` if the event was captured.
    #[must_use]
    pub const fn is_captured(self) -> bool {
        matches!(self, Self::Captured)
    }
}

/// Sink that receives messages emitted by declarative widgets during event handling.
///
/// Using a dyn-compatible sink trait instead of `&mut Vec<M>` enables zero-allocation
/// message mapping across [`Element::map`] boundaries without requiring `M: Clone`.
pub trait MessageSink<M> {
    /// Emits a single application message into the sink.
    fn emit(&mut self, msg: M);
}

impl<M> MessageSink<M> for Vec<M> {
    fn emit(&mut self, msg: M) {
        self.push(msg);
    }
}

impl<M> MessageSink<M> for VecDeque<M> {
    fn emit(&mut self, msg: M) {
        self.push_back(msg);
    }
}

/// Imperative traversal operation executed across declarative widgets and their persistent [`Tree`].
///
/// Operations decouple runtime concerns like focus search, scroll-to-widget, or state inspection
/// from individual widget implementations.
pub trait WidgetOperation {
    /// Visits a container node before descending into its children.
    ///
    /// Returns `true` (the default) to traverse the container's children, or `false` to skip
    /// this subtree.
    fn enter_container(&mut self, id: WidgetId, bounds: Rect) -> bool {
        let _ = (id, bounds);
        true
    }

    /// Visits a container node after finishing traversal of its children.
    ///
    /// Called only when [`Self::enter_container`] returned `true`.
    fn exit_container(&mut self, id: WidgetId, bounds: Rect) {
        let _ = (id, bounds);
    }

    /// Visits a focusable widget node.
    fn focusable(&mut self, id: WidgetId, bounds: Rect, focused: bool) {
        let _ = (id, bounds, focused);
    }

    /// Visits a key scope: a node contributing a [`KeyContext`] and declaring handled actions.
    /// Called between `enter_container` and the scope's children.
    fn key_scope(&mut self, id: WidgetId, context: &KeyContext, actions: &[ActionId]) {
        let _ = (id, context, actions);
    }

    /// Visits a widget's mutable type-erased state payload for custom operations.
    fn custom(&mut self, id: WidgetId, bounds: Rect, state: &mut dyn Any) {
        let _ = (id, bounds, state);
    }

    /// Whether this operation only reads the tree.
    ///
    /// Read-only operations (for example key-scope discovery) must not mutate widget state
    /// through [`Self::custom`], so cached `Lazy` subtrees stay valid after they run. The default
    /// is `false`, which conservatively invalidates cached subtrees the operation visits.
    fn is_read_only(&self) -> bool {
        false
    }

    /// Whether the traversal's callbacks (return values of `enter_container` included) depend
    /// only on the visited tree, never on the operation's own state, so a memoized subtree may
    /// replay a recorded traversal instead of walking itself. Only meaningful for read-only
    /// operations that never use [`Self::custom`]; the default is `false`.
    fn replayable(&self) -> bool {
        false
    }
}

impl dyn WidgetOperation + '_ {
    /// Convenience helper that brackets `visit_children` with [`WidgetOperation::enter_container`]
    /// and [`WidgetOperation::exit_container`].
    pub fn traverse_container(
        &mut self,
        id: WidgetId,
        bounds: Rect,
        visit_children: impl FnOnce(&mut dyn WidgetOperation),
    ) {
        if self.enter_container(id, bounds) {
            visit_children(self);
            self.exit_container(id, bounds);
        }
    }
}

/// Dyn-compatible declarative widget description whose transient view borrows application data
/// while keeping persistent interaction state inside a [`Tree`].
pub trait DeclarativeWidget<M> {
    /// Returns the stable type tag identifying this widget's persistent state representation.
    ///
    /// Widgets borrowing non-`'static` data should return the [`TypeId`] of an owned state struct
    /// or dedicated `'static` marker type.
    fn tag(&self) -> TypeId;

    /// Constructs the initial persistent state stored in [`Tree`] when this widget is mounted.
    fn state(&self) -> Box<dyn Any> {
        Box::new(())
    }

    /// Returns this widget's declarative child elements.
    fn children(&self) -> &[Element<'_, M>] {
        &[]
    }

    /// Builds initial persistent child [`Tree`] nodes for this widget's children.
    ///
    /// Ordinary widgets rely on the default implementation over [`Self::children`].
    /// Message-mapping adapters override this to construct child trees directly from their
    /// wrapped widget without transforming child element slices.
    fn build_children(&self) -> Vec<Tree> {
        self.children().iter().map(Tree::new).collect()
    }

    /// Reconciles `children` in place against this widget's declarative children.
    ///
    /// Ordinary widgets rely on the default implementation over [`Self::children`].
    /// Message-mapping adapters override this to forward reconciliation directly to the
    /// wrapped widget.
    fn diff_children(&self, children: &mut Vec<Tree>) -> Result<ReconcileReport, ReconcileError> {
        reconcile_children_validated(children, self.children())
    }

    /// Validates that no sibling list in this widget's subtree contains duplicate explicit keys.
    ///
    /// Ordinary widgets rely on the default implementation over [`Self::children`].
    fn validate_keys(&self) -> Result<(), ReconcileError> {
        validate_sibling_keys(self.children())
    }

    /// Whether reconciliation may skip this node's whole subtree because its description is
    /// known to be identical to the one the subtree was last reconciled against. Only
    /// memoizing wrappers such as [`Lazy`](crate::widgets::Lazy) return `true`.
    fn reuses_subtree(&self, _tree: &Tree) -> bool {
        false
    }

    /// Called after this widget's description was mounted or reconciled into `tree`, so a
    /// memoizing wrapper can record which description the subtree now reflects.
    fn reconciled(&self, _tree: &mut Tree) {}

    /// Returns the intrinsic preferred size hint of this widget in logical pixels.
    fn size(&self) -> Size;

    /// Computes layout geometry within `constraints` using persistent state in `tree`.
    fn layout(
        &self,
        tree: &mut Tree,
        constraints: Constraints,
        ctx: &UiContext<'_>,
    ) -> Result<LayoutNode, LayoutError>;

    /// Handles an input event, optionally mutating persistent state in `tree` and emitting
    /// messages into `messages`.
    fn event(
        &self,
        tree: &mut Tree,
        layout: &LayoutNode,
        event: &Event,
        ctx: &UiContext<'_>,
        messages: &mut dyn MessageSink<M>,
    ) -> EventStatus;

    /// Renders this widget onto `canvas` using its laid-out geometry and persistent `tree` state.
    fn draw(&self, tree: &Tree, layout: &LayoutNode, canvas: &mut Canvas<'_>, ctx: &UiContext<'_>);

    /// Applies an imperative [`WidgetOperation`] to this widget and its children.
    ///
    /// The default traverses [`Self::children`], pairing each child with its persistent
    /// [`Tree`] and with the layout node carrying the same [`WidgetId`] (searched among the
    /// descendants of `layout`; the parent's layout is used when a child produced no node of
    /// its own). Custom containers therefore stay discoverable by operations such as
    /// [`KeyScope`](crate::widgets::KeyScope) discovery without forwarding anything. Widgets
    /// that override this must visit their children themselves, exactly once.
    fn operate(&self, tree: &mut Tree, layout: &LayoutNode, operation: &mut dyn WidgetOperation) {
        let children = self.children();
        if children.is_empty() {
            return;
        }
        let id = tree.id();
        operation.traverse_container(id, layout.bounds, |op| {
            for (index, (child, subtree)) in children.iter().zip(tree.children_mut()).enumerate() {
                let node = child_layout(layout, index, subtree.id()).unwrap_or(layout);
                child.operate(subtree, node, op);
            }
        });
    }

    /// Runs the handler `target` declared for `action`, emitting its messages.
    ///
    /// Returns `true` when `target` (this widget or a descendant) handled the action. The default
    /// searches the declarative children; [`KeyScope`](crate::widgets::KeyScope) overrides it.
    fn invoke_action(
        &self,
        tree: &mut Tree,
        target: WidgetId,
        action: ActionId,
        messages: &mut dyn MessageSink<M>,
    ) -> bool {
        let children = self.children();
        children
            .iter()
            .zip(tree.children_mut())
            .any(|(child, t)| child.invoke_action(t, target, action, messages))
    }
}

/// The layout node of the child at `index`: usually the node at that position, so a wide
/// container is not searched once per child on every key press.
fn child_layout(layout: &LayoutNode, index: usize, id: WidgetId) -> Option<&LayoutNode> {
    layout
        .children
        .get(index)
        .filter(|node| node.id == id)
        .or_else(|| find_layout(layout, id))
}

/// Finds the layout node with `id` strictly below `node`.
fn find_layout(node: &LayoutNode, id: WidgetId) -> Option<&LayoutNode> {
    node.children
        .iter()
        .find_map(|c| (c.id == id).then_some(c).or_else(|| find_layout(c, id)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Rect, WidgetRole};

    #[test]
    fn a_child_is_found_at_its_own_position_before_any_search() {
        let node = |id: u64, label: &str, children| {
            LayoutNode::new(
                WidgetId::from_raw(id),
                label,
                WidgetRole::Container,
                Rect::default(),
            )
            .with_children(children)
        };
        let decoy = node(2, "nested", vec![]);
        let parent = node(
            9,
            "parent",
            vec![node(1, "a", vec![decoy]), node(2, "direct", vec![])],
        );
        let found = |index, id| {
            child_layout(&parent, index, WidgetId::from_raw(id)).map(|n| n.label.as_str())
        };
        assert_eq!(found(1, 2), Some("direct"));
        // Wrapped or reordered children are still found.
        assert_eq!(found(5, 1), Some("a"));
        assert_eq!(found(0, 7), None);
    }
}
