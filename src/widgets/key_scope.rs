//! Declarative key scope: contributes a [`KeyContext`] to the focus path and declares the
//! actions it handles.
//!
//! Wrap any element in a `KeyScope` to make key bindings context-aware. When an
//! [`ApplicationHost`](crate::runtime::ApplicationHost) with installed key bindings resolves a
//! keystroke, the scopes that are ancestors of the focused widget form the context stack, and
//! the matched action is delivered to the deepest scope that declared a handler for it.
//!
//! Containers between scopes need no special support: the default
//! `DeclarativeWidget::operate` traverses `children()`, so scopes below custom containers are
//! discovered. Widgets that override `operate` must visit their children themselves.

use crate::{
    error::LayoutError,
    event::Event,
    geometry::Constraints,
    input::{ActionId, KeyContext},
    layout::{LayoutNode, WidgetRole},
    paint::Canvas,
    tree::{DeclarativeWidget, Element, EventStatus, MessageSink, Tree, WidgetOperation},
    widget::{UiContext, WidgetId},
};
use std::any::TypeId;

struct ScopeTag;

type Handler<'a, M> = (ActionId, Box<dyn Fn() -> M + 'a>);

/// Transparent wrapper adding a key context and action handlers around one child.
pub struct KeyScope<'a, M> {
    children: [Element<'a, M>; 1],
    context: KeyContext,
    handlers: Vec<Handler<'a, M>>,
}

impl<'a, M> KeyScope<'a, M> {
    /// Wraps `child` with an empty context.
    #[must_use]
    pub fn new(child: Element<'a, M>) -> Self {
        Self {
            children: [child],
            context: KeyContext::new(),
            handlers: Vec::new(),
        }
    }

    /// Sets the key context this scope contributes (e.g. parsed from `"Editor mode=full"`).
    #[must_use]
    pub fn context(mut self, context: KeyContext) -> Self {
        self.context = context;
        self
    }

    /// Declares that this scope handles `action` by emitting the message built by `handler`.
    #[must_use]
    pub fn on(mut self, action: ActionId, handler: impl Fn() -> M + 'a) -> Self {
        self.handlers.push((action, Box::new(handler)));
        self
    }
}

impl<M> DeclarativeWidget<M> for KeyScope<'_, M> {
    fn tag(&self) -> TypeId {
        TypeId::of::<ScopeTag>()
    }

    fn children(&self) -> &[Element<'_, M>] {
        &self.children
    }

    fn size(&self) -> crate::geometry::Size {
        self.children[0].size()
    }

    fn layout(
        &self,
        t: &mut Tree,
        c: Constraints,
        ctx: &UiContext,
    ) -> Result<LayoutNode, LayoutError> {
        let count = t.children().len();
        let id = t.id();
        let Some(child_tree) = t.children_mut().first_mut() else {
            return Err(LayoutError::TreeMismatch {
                expected: 1,
                actual: count,
            });
        };
        let node = self.children[0].layout(child_tree, c, ctx)?;
        Ok(
            LayoutNode::new(id, "KeyScope", WidgetRole::Container, node.bounds)
                .with_children(vec![node]),
        )
    }

    fn event(
        &self,
        t: &mut Tree,
        l: &LayoutNode,
        e: &Event,
        ctx: &UiContext,
        out: &mut dyn MessageSink<M>,
    ) -> EventStatus {
        match (t.children_mut().first_mut(), l.children.first()) {
            (Some(tree), Some(layout)) => self.children[0].event(tree, layout, e, ctx, out),
            _ => EventStatus::Ignored,
        }
    }

    fn draw(&self, t: &Tree, l: &LayoutNode, c: &mut Canvas, ctx: &UiContext) {
        if let (Some(tree), Some(layout)) = (t.children().first(), l.children.first()) {
            self.children[0].draw(tree, layout, c, ctx);
        }
    }

    fn operate(&self, t: &mut Tree, l: &LayoutNode, op: &mut dyn WidgetOperation) {
        let id = t.id();
        let actions: Vec<ActionId> = self.handlers.iter().map(|(a, _)| *a).collect();
        let (Some(tree), Some(layout)) = (t.children_mut().first_mut(), l.children.first()) else {
            return;
        };
        op.traverse_container(id, l.bounds, |op| {
            op.key_scope(id, &self.context, &actions);
            self.children[0].operate(tree, layout, op);
        });
    }

    fn invoke_action(
        &self,
        tree: &mut Tree,
        target: WidgetId,
        action: ActionId,
        messages: &mut dyn MessageSink<M>,
    ) -> bool {
        if tree.id() == target {
            if let Some((_, handler)) = self.handlers.iter().find(|(a, _)| *a == action) {
                messages.emit(handler());
                return true;
            }
            return false;
        }
        tree.children_mut()
            .first_mut()
            .is_some_and(|t| self.children[0].invoke_action(t, target, action, messages))
    }
}
