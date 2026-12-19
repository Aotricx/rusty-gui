//! Disposable declarative `Element<'a, M>` wrapper with optional keying and message mapping.

use std::any::{Any, TypeId};
use std::fmt;
use std::marker::PhantomData;
use std::rc::Rc;

use crate::core::ElementKey;
use crate::error::{LayoutError, ReconcileError};
use crate::event::Event;
use crate::geometry::{Constraints, Size};
use crate::layout::LayoutNode;
use crate::paint::Canvas;
use crate::tree::reconcile::ReconcileReport;
use crate::tree::state::Tree;
use crate::tree::widget::{DeclarativeWidget, EventStatus, MessageSink, WidgetOperation};
use crate::widget::UiContext;

/// A disposable declarative UI element borrowing application data for lifetime `'a`
/// and emitting messages of type `M`.
///
/// Elements are built freshly during each view pass and reconciled against a persistent
/// [`Tree`] so interaction state survives rebuilds while borrowed view references are
/// dropped immediately after dispatch or drawing.
pub struct Element<'a, M> {
    widget: Rc<dyn DeclarativeWidget<M> + 'a>,
    key: Option<ElementKey>,
}

// Only the immutable description is shared. Each mount has its own Tree.
impl<M> Clone for Element<'_, M> {
    fn clone(&self) -> Self {
        Self {
            widget: self.widget.clone(),
            key: self.key.clone(),
        }
    }
}

impl<'a, M> Element<'a, M> {
    /// Wraps any [`DeclarativeWidget<M>`] into a type-erased [`Element`].
    #[must_use]
    pub fn new(widget: impl DeclarativeWidget<M> + 'a) -> Self {
        Self {
            widget: Rc::new(widget),
            key: None,
        }
    }

    /// Attaches an explicit reconciliation [`ElementKey`] so this element preserves its
    /// persistent [`Tree`] state and [`WidgetId`](crate::widget::WidgetId) across sibling reorders.
    #[must_use]
    pub fn key(mut self, key: impl Into<ElementKey>) -> Self {
        self.key = Some(key.into());
        self
    }

    /// Returns this element's explicit reconciliation key, if one was assigned.
    #[must_use]
    pub fn element_key(&self) -> Option<&ElementKey> {
        self.key.as_ref()
    }

    /// Borrows the underlying [`DeclarativeWidget`] trait object.
    #[must_use]
    pub fn as_widget(&self) -> &(dyn DeclarativeWidget<M> + 'a) {
        self.widget.as_ref()
    }

    /// Returns the widget state marker [`TypeId`].
    #[must_use]
    pub fn tag(&self) -> TypeId {
        self.widget.tag()
    }

    /// Returns the widget's intrinsic preferred size hint.
    #[must_use]
    pub fn size(&self) -> Size {
        self.widget.size()
    }

    /// Maps every message emitted by this element from `M` to `N` using `mapper`.
    ///
    /// Both the wrapped widget and `mapper` may borrow for lifetime `'a`, and neither `M`
    /// nor `N` needs to implement `Clone` or `'static`. Any explicit [`ElementKey`] set on
    /// this element is preserved on the mapped element.
    #[must_use]
    pub fn map<N, F>(self, mapper: F) -> Element<'a, N>
    where
        M: 'a,
        N: 'a,
        F: Fn(M) -> N + 'a,
    {
        self.filter_map(move |msg| Some(mapper(msg)))
    }

    /// Maps outputs and consumes messages handled entirely within a component.
    pub fn filter_map<N: 'a, F>(self, mapper: F) -> Element<'a, N>
    where
        M: 'a,
        F: Fn(M) -> Option<N> + 'a,
    {
        Element {
            widget: Rc::new(MapWidget {
                inner: self.widget,
                mapper,
                _marker: PhantomData,
            }),
            key: self.key,
        }
    }

    /// Computes layout for this element using its paired persistent [`Tree`].
    pub fn layout(
        &self,
        tree: &mut Tree,
        constraints: Constraints,
        ctx: &UiContext<'_>,
    ) -> Result<LayoutNode, LayoutError> {
        self.widget.layout(tree, constraints, ctx)
    }

    /// Dispatches an input event to this element using its paired persistent [`Tree`].
    pub fn event(
        &self,
        tree: &mut Tree,
        layout: &LayoutNode,
        event: &Event,
        ctx: &UiContext<'_>,
        messages: &mut dyn MessageSink<M>,
    ) -> EventStatus {
        self.widget.event(tree, layout, event, ctx, messages)
    }

    /// Draws this element onto `canvas` using its paired persistent [`Tree`].
    pub fn draw(
        &self,
        tree: &Tree,
        layout: &LayoutNode,
        canvas: &mut Canvas<'_>,
        ctx: &UiContext<'_>,
    ) {
        self.widget.draw(tree, layout, canvas, ctx);
    }

    /// Runs the action handler declared by the widget `target`; see
    /// [`DeclarativeWidget::invoke_action`].
    pub fn invoke_action(
        &self,
        tree: &mut Tree,
        target: crate::widget::WidgetId,
        action: crate::input::ActionId,
        messages: &mut dyn MessageSink<M>,
    ) -> bool {
        self.widget.invoke_action(tree, target, action, messages)
    }

    /// Executes an imperative [`WidgetOperation`] against this element and its [`Tree`].
    pub fn operate(
        &self,
        tree: &mut Tree,
        layout: &LayoutNode,
        operation: &mut dyn WidgetOperation,
    ) {
        self.widget.operate(tree, layout, operation);
    }
}

impl<M> fmt::Debug for Element<'_, M> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Element")
            .field("tag", &self.widget.tag())
            .field("key", &self.key)
            .finish()
    }
}

/// Zero-allocation [`MessageSink`] adapter translating messages from `M` into `N`.
struct MappedSink<'a, N, F> {
    sink: &'a mut dyn MessageSink<N>,
    mapper: &'a F,
    local_change: bool,
}

impl<M, N, F> MessageSink<M> for MappedSink<'_, N, F>
where
    F: Fn(M) -> Option<N>,
{
    fn emit(&mut self, msg: M) {
        if let Some(mapped) = (self.mapper)(msg) {
            self.sink.emit(mapped);
        } else {
            self.local_change = true;
        }
    }
}

/// Internal adapter implementing [`DeclarativeWidget<N>`] over a shared [`DeclarativeWidget<M>`].
struct MapWidget<'a, M, N, F> {
    inner: Rc<dyn DeclarativeWidget<M> + 'a>,
    mapper: F,
    _marker: PhantomData<fn(M) -> N>,
}

impl<'a, M, N, F> DeclarativeWidget<N> for MapWidget<'a, M, N, F>
where
    F: Fn(M) -> Option<N> + 'a,
{
    fn tag(&self) -> TypeId {
        self.inner.tag()
    }

    fn state(&self) -> Box<dyn Any> {
        self.inner.state()
    }

    fn build_children(&self) -> Vec<Tree> {
        self.inner.build_children()
    }

    fn diff_children(&self, children: &mut Vec<Tree>) -> Result<ReconcileReport, ReconcileError> {
        self.inner.diff_children(children)
    }

    fn validate_keys(&self) -> Result<(), ReconcileError> {
        self.inner.validate_keys()
    }

    fn reuses_subtree(&self, tree: &Tree) -> bool {
        self.inner.reuses_subtree(tree)
    }

    fn reconciled(&self, tree: &mut Tree) {
        self.inner.reconciled(tree);
    }

    fn size(&self) -> Size {
        self.inner.size()
    }

    fn layout(
        &self,
        tree: &mut Tree,
        constraints: Constraints,
        ctx: &UiContext<'_>,
    ) -> Result<LayoutNode, LayoutError> {
        self.inner.layout(tree, constraints, ctx)
    }

    fn event(
        &self,
        tree: &mut Tree,
        layout: &LayoutNode,
        event: &Event,
        ctx: &UiContext<'_>,
        messages: &mut dyn MessageSink<N>,
    ) -> EventStatus {
        let mut mapped = MappedSink {
            sink: messages,
            mapper: &self.mapper,
            local_change: false,
        };
        let status = self.inner.event(tree, layout, event, ctx, &mut mapped);
        if mapped.local_change {
            tree.mark_dirty(crate::core::Invalidation::ALL);
        }
        status
    }

    fn draw(&self, tree: &Tree, layout: &LayoutNode, canvas: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        self.inner.draw(tree, layout, canvas, ctx);
    }

    fn operate(&self, tree: &mut Tree, layout: &LayoutNode, operation: &mut dyn WidgetOperation) {
        self.inner.operate(tree, layout, operation);
    }

    fn invoke_action(
        &self,
        tree: &mut Tree,
        target: crate::widget::WidgetId,
        action: crate::input::ActionId,
        messages: &mut dyn MessageSink<N>,
    ) -> bool {
        let mut mapped = MappedSink {
            sink: messages,
            mapper: &self.mapper,
            local_change: false,
        };
        let handled = self.inner.invoke_action(tree, target, action, &mut mapped);
        if mapped.local_change {
            tree.mark_dirty(crate::core::Invalidation::ALL);
        }
        handled
    }
}
