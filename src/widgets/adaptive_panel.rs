//! Fit a retained panel inline or open the same content from a pill.
use crate::{
    Button, Canvas, Constraints, Event, EventResponse, LayerStack, LayoutNode, Popover, Rect,
    Scrollable, Size, UiContext, Widget, WidgetId, WidgetRole,
};
use std::{cell::RefCell, rc::Rc};

/// Replaces a panel that exceeds its vertical budget with one rounded trigger.
/// Give the trigger at least one control height. Paint open panels after siblings.
pub struct AdaptivePanel<W> {
    popup: Popover<Button, Scrollable<W>>,
    limit: f32,
    collapsed: bool,
}
impl<W: Widget> AdaptivePanel<W> {
    /// The label describes the action available from the collapsed state.
    pub fn new(label: impl Into<String>, child: W) -> Self {
        Self {
            popup: Popover::new(Button::new(label).with_round(true), Scrollable::new(child)),
            limit: f32::INFINITY,
            collapsed: false,
        }
    }
    /// Sets an inline height limit in addition to the parent's constraints.
    #[must_use]
    pub fn with_height_limit(mut self, height: f32) -> Self {
        self.limit = height.max(0.);
        self
    }
    /// Shares dismissal ordering with the host's other overlays.
    #[must_use]
    pub fn with_layers(mut self, layers: Rc<RefCell<LayerStack>>) -> Self {
        self.popup = self.popup.with_layers(layers);
        self
    }
    /// Bounds the expanded view, enabling scrolling for long content.
    pub fn set_viewport(&mut self, r: Rect) {
        self.popup.set_viewport(r)
    }
    /// Whether the last layout used a trigger.
    #[must_use]
    pub fn is_collapsed(&self) -> bool {
        self.collapsed
    }
    /// Whether the popover is visible.
    #[must_use]
    pub fn is_open(&self) -> bool {
        self.popup.is_open()
    }
    /// Dismiss the popover.
    pub fn close(&mut self) {
        self.popup.set_open(false)
    }
    /// Retained widget shared by both presentations.
    pub fn content(&self) -> &W {
        &self.popup.content.child
    }
    /// Mutable access to the retained widget and its pending actions.
    pub fn content_mut(&mut self) -> &mut W {
        &mut self.popup.content.child
    }
    fn natural(&self, width: f32, c: &UiContext<'_>) -> Size {
        self.content()
            .measure(Constraints::loose(Size::new(width, f32::INFINITY)), c)
    }
    fn child_context<'a>(&self, c: &UiContext<'a>) -> UiContext<'a> {
        UiContext {
            focused: if c.is_focused(self.id()) {
                Some(self.content().id())
            } else {
                c.focused
            },
            ..*c
        }
    }
}
impl<W: Widget> Widget for AdaptivePanel<W> {
    fn id(&self) -> WidgetId {
        self.popup.id()
    }
    fn wants_tick(&self) -> bool {
        if self.collapsed {
            self.popup.wants_tick()
        } else {
            self.content().wants_tick()
        }
    }
    fn measure(&self, l: Constraints, c: &UiContext<'_>) -> Size {
        let size = self.natural(l.max_width, c);
        if size.height > self.limit.min(l.max_height) {
            self.popup.measure(l, c)
        } else {
            l.constrain(size)
        }
    }
    fn layout(&mut self, r: Rect, c: &UiContext<'_>) -> LayoutNode {
        let size = self.natural(r.width, c);
        let collapse = size.height > self.limit.min(r.height);
        if collapse != self.collapsed {
            self.close();
            let ctx = self.child_context(c);
            self.content_mut().handle_event(&Event::FocusLost, &ctx);
        }
        self.collapsed = collapse;
        if collapse {
            self.popup.max_content_width = c.theme.spacing.s8 * 18.;
            let pill = self.popup.measure(Constraints::loose(r.size()), c);
            self.popup
                .layout(Rect::new(r.x, r.y, pill.width, pill.height), c)
        } else {
            let ctx = self.child_context(c);
            let child = self.content_mut().layout(r, &ctx);
            LayoutNode::new(self.id(), "AdaptivePanel", WidgetRole::Container, r)
                .with_children(vec![child])
        }
    }
    fn paint(&self, canvas: &mut Canvas<'_>, c: &UiContext<'_>) {
        if self.collapsed {
            self.popup.paint(canvas, c)
        } else {
            self.content().paint(canvas, &self.child_context(c))
        }
    }
    fn handle_event(&mut self, e: &Event, c: &UiContext<'_>) -> EventResponse {
        if self.collapsed {
            let was_open = self.is_open();
            let response = self.popup.handle_event(e, c);
            if !was_open && self.is_open() {
                self.popup.content.focus_content()
            }
            response
        } else {
            let ctx = self.child_context(c);
            self.content_mut().handle_event(e, &ctx)
        }
    }
    fn handle_accessibility_action(
        &mut self,
        target: WidgetId,
        action: &crate::AccessAction,
        c: &UiContext<'_>,
    ) -> EventResponse {
        if target == self.id() {
            return crate::widget::keyboard_action(self, target, action, c);
        }
        if self.is_collapsed() && !self.is_open() {
            return EventResponse::IGNORED;
        }
        let ctx = self.child_context(c);
        self.content_mut()
            .handle_accessibility_action(target, action, &ctx)
    }
    fn ime_cursor_rect(&self, c: &UiContext<'_>) -> Option<Rect> {
        if self.collapsed {
            self.popup.ime_cursor_rect(c)
        } else {
            self.content().ime_cursor_rect(&self.child_context(c))
        }
    }
}
