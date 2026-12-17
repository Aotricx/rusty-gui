//! Visibility and size-change sensor widget.
use crate::{
    error::LayoutError,
    event::Event,
    geometry::{Constraints, Rect, Size},
    layout::LayoutNode,
    paint::Canvas,
    tree::{DeclarativeWidget, Element, EventStatus, MessageSink, Tree, WidgetOperation},
    widget::UiContext,
};
use std::any::{Any, TypeId};

/// Layout notification, emitted once at mount and thereafter only on changes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Observation {
    /// Actual child bounds.
    pub bounds: Rect,
    /// Whether the child intersects the supplied viewport.
    pub visible: bool,
}
/// Transparent declarative wrapper observing its child's layout.
pub struct Sensor<'a, M> {
    children: [Element<'a, M>; 1],
    viewport: Rect,
    notify: Box<dyn Fn(Observation) + 'a>,
}
impl<'a, M> Sensor<'a, M> {
    /// Observe bounds and visibility. The callback may enqueue a message through a mailbox.
    pub fn new(child: Element<'a, M>, viewport: Rect, notify: impl Fn(Observation) + 'a) -> Self {
        Self {
            children: [child],
            viewport,
            notify: Box::new(notify),
        }
    }
}
impl<M> DeclarativeWidget<M> for Sensor<'_, M> {
    fn tag(&self) -> TypeId {
        TypeId::of::<Option<Observation>>()
    }
    fn state(&self) -> Box<dyn Any> {
        Box::new(None::<Observation>)
    }
    fn children(&self) -> &[Element<'_, M>] {
        &self.children
    }
    fn size(&self) -> Size {
        self.children[0].size()
    }
    fn layout(
        &self,
        t: &mut Tree,
        c: Constraints,
        ctx: &UiContext,
    ) -> Result<LayoutNode, LayoutError> {
        let count = t.children().len();
        let Some((last, [child])) = t.parts_mut::<Option<Observation>>() else {
            return Err(LayoutError::TreeMismatch {
                expected: 1,
                actual: count,
            });
        };
        let node = self.children[0].layout(child, c, ctx)?;
        let next = Observation {
            bounds: node.bounds,
            visible: node
                .bounds
                .intersection(&self.viewport)
                .is_some_and(|r| !r.is_empty()),
        };
        if *last != Some(next) {
            *last = Some(next);
            (self.notify)(next);
        }
        Ok(node)
    }
    fn event(
        &self,
        t: &mut Tree,
        l: &LayoutNode,
        e: &Event,
        ctx: &UiContext,
        out: &mut dyn MessageSink<M>,
    ) -> EventStatus {
        self.children[0].event(&mut t.children_mut()[0], l, e, ctx, out)
    }
    fn draw(&self, t: &Tree, l: &LayoutNode, c: &mut Canvas, ctx: &UiContext) {
        self.children[0].draw(&t.children()[0], l, c, ctx);
    }
    fn operate(&self, t: &mut Tree, l: &LayoutNode, op: &mut dyn WidgetOperation) {
        self.children[0].operate(&mut t.children_mut()[0], l, op);
    }
}
