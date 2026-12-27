//! Controlled anchored popover container integrated with `LayerStack`.
use super::dialog::{Entrance, Layer, place, shifted, surface};
use crate::{
    AccessAction, Canvas, Constraints, CornerRadii, Event, EventResponse, Insets, Key, LayerKind,
    LayerStack, LayoutNode, MouseButton, Pace, Rect, Size, UiContext, Widget, WidgetId, WidgetRole,
    overlay::{AnchorPlacement, popup_area},
};
use std::{cell::RefCell, rc::Rc};

/// Anchors arbitrary popup content to a trigger. Paint after ordinary siblings
/// and dispatch events before them. A handled trigger click toggles the popup.
pub struct Popover<T, C> {
    /// Inline anchor widget.
    pub trigger: T,
    /// Retained popup subtree.
    pub content: C,
    entrance: Entrance,
    layer: Layer,
    popup_id: WidgetId,
    anchor: Rect,
    viewport: Option<Rect>,
    preferred: AnchorPlacement,
    pub(super) max_content_width: f32,
    open: bool,
    popup: Option<Rect>,
    capture_scroll: bool,
    trigger_down: bool,
    content_down: bool,
}
impl<T: Widget, C: Widget> Popover<T, C> {
    /// Creates a closed popover below the trigger.
    pub fn new(trigger: T, content: C) -> Self {
        let mut layer = Layer::new();
        layer.id = trigger.id();
        Self {
            trigger,
            content,
            layer,
            popup_id: WidgetId::next(),
            entrance: Entrance::settled(),
            anchor: Rect::ZERO,
            viewport: None,
            preferred: AnchorPlacement::BottomStart,
            max_content_width: f32::INFINITY,
            open: false,
            popup: None,
            capture_scroll: true,
            trigger_down: false,
            content_down: false,
        }
    }
    /// Connects to the host dismissal stack.
    #[must_use]
    pub fn with_layers(mut self, stack: Rc<RefCell<LayerStack>>) -> Self {
        self.layer.bind(stack);
        self
    }
    /// Selects an initial side and alignment, subject to collision handling.
    #[must_use]
    pub fn with_placement(mut self, preferred: AnchorPlacement) -> Self {
        self.preferred = preferred;
        self
    }
    /// Whether the popup consumes wheel events unhandled by its content.
    #[must_use]
    pub fn with_scroll_capture(mut self, capture: bool) -> Self {
        self.capture_scroll = capture;
        self
    }
    /// Sets window bounds for the next layout.
    pub fn set_viewport(&mut self, r: Rect) {
        self.viewport = Some(r)
    }
    /// Shows on the next layout or immediately dismisses and unregisters.
    pub fn set_open(&mut self, open: bool) {
        if open && !self.open && !self.anchor.is_empty() {
            self.entrance = Entrance::start(Pace::Fast);
        }
        self.open = open;
        if !open {
            self.layer.remove();
            self.popup = None;
            self.trigger_down = false;
            self.content_down = false;
        }
    }
    /// Current open state.
    pub fn is_open(&self) -> bool {
        self.open
    }
    /// Placed popup, including surface padding.
    pub fn overlay_bounds(&self) -> Option<Rect> {
        self.popup
    }
    fn context<'a>(&self, c: &UiContext<'a>) -> UiContext<'a> {
        UiContext {
            focused: if c.is_focused(self.id()) {
                Some(self.content.id())
            } else {
                c.focused
            },
            ..*c
        }
    }
    fn position(&mut self, c: &UiContext<'_>) -> LayoutNode {
        let pad = c.theme.spacing.s2;
        let mut limit = self
            .viewport
            .or_else(popup_area)
            .map_or(Size::new(f32::MAX, f32::MAX), |v| {
                v.inset(Insets::all(pad)).size()
            });
        limit.width = limit.width.min(self.max_content_width);
        let desired = self
            .content
            .measure(Constraints::loose(limit), &self.context(c));
        let popup = place(
            self.anchor,
            Size::new(desired.width + 2. * pad, desired.height + 2. * pad),
            self.viewport,
            self.preferred,
            c,
        );
        self.popup = Some(popup);
        self.layer
            .register(LayerKind::Popover, vec![self.anchor, popup], true);
        let child = self
            .content
            .layout(popup.inset(Insets::all(pad)), &self.context(c));
        LayoutNode::new(self.popup_id, "Popover", WidgetRole::Overlay, popup)
            .with_children(vec![child])
    }
}
impl<T: Widget, C: Widget> Widget for Popover<T, C> {
    fn id(&self) -> WidgetId {
        self.layer.id
    }

    fn wants_tick(&self) -> bool {
        self.trigger.wants_tick()
            || (self.open && (self.entrance.pending() || self.content.wants_tick()))
    }
    fn measure(&self, l: Constraints, c: &UiContext<'_>) -> Size {
        self.trigger.measure(l, c)
    }
    fn layout(&mut self, r: Rect, c: &UiContext<'_>) -> LayoutNode {
        self.anchor = r;
        let mut root = self.trigger.layout(r, c);
        if let Some(trigger) = &mut root.semantics {
            trigger.states.expanded = Some(self.open);
        }
        if self.open {
            self.entrance.prepare(c);
            root.children.push(self.position(c));
        }
        root
    }
    fn paint(&self, canvas: &mut Canvas<'_>, c: &UiContext<'_>) {
        self.trigger.paint(canvas, c);
        if let Some(r) = self.popup {
            self.entrance
                .paint_popup(canvas, self.anchor, r, c, |canvas, delta| {
                    surface(
                        canvas,
                        shifted(r, delta),
                        CornerRadii::all(c.theme.radii.lg),
                        3,
                        c,
                    );
                    // Reveal arbitrary retained content in place without moving its hit targets.
                    self.content.paint(canvas, &self.context(c));
                });
        }
    }
    fn ime_cursor_rect(&self, c: &UiContext<'_>) -> Option<Rect> {
        if self.open {
            self.content.ime_cursor_rect(&self.context(c))
        } else {
            self.trigger.ime_cursor_rect(c)
        }
    }
    fn handle_accessibility_action(
        &mut self,
        target: WidgetId,
        action: &AccessAction,
        c: &UiContext<'_>,
    ) -> EventResponse {
        if target == self.id() {
            // Enter goes to the content while the popup is open. A press on the
            // trigger must never run a command inside it.
            match action {
                AccessAction::Press | AccessAction::Collapse if self.open => {
                    if self.popup.is_some() && !self.layer.top() {
                        return EventResponse::IGNORED;
                    }
                    self.content
                        .handle_event(&Event::FocusLost, &self.context(c));
                    self.set_open(false);
                    return EventResponse {
                        request_focus: true,
                        ..EventResponse::HANDLED_REPAINT
                    };
                }
                AccessAction::Press | AccessAction::Expand if !self.open => {
                    return crate::widget::keyboard_action(self, target, &AccessAction::Press, c);
                }
                AccessAction::Expand | AccessAction::Collapse => return EventResponse::IGNORED,
                _ => return self.trigger.handle_accessibility_action(target, action, c),
            }
        }
        if self.open {
            let ctx = self.context(c);
            let response = self
                .content
                .handle_accessibility_action(target, action, &ctx);
            if super::claimed(&response) {
                return response;
            }
        }
        self.trigger.handle_accessibility_action(target, action, c)
    }
    fn handle_event(&mut self, e: &Event, c: &UiContext<'_>) -> EventResponse {
        let response = self.input(e, c);
        if self.open {
            response.merge(self.entrance.advance(e, c))
        } else {
            response
        }
    }
}
impl<T: Widget, C: Widget> Popover<T, C> {
    fn input(&mut self, e: &Event, c: &UiContext<'_>) -> EventResponse {
        // Frames reach both subtrees, whichever has the input.
        if self.popup.is_some() && matches!(e, Event::Tick { .. }) {
            let trigger = self.trigger.handle_event(e, c);
            return trigger.merge(self.content.handle_event(e, &self.context(c)));
        }
        if let Some(popup) = self.popup {
            if self.layer.top_id() == Some(self.content.id()) {
                return self.content.handle_event(e, &self.context(c));
            }
            if !self.layer.top() {
                return EventResponse::IGNORED;
            }
            if let Some(response) = self.layer.dismissal(e) {
                self.content
                    .handle_event(&Event::FocusLost, &self.context(c));
                self.set_open(false);
                return response;
            }
            let route = match *e {
                Event::PointerDown { pos, .. } => {
                    self.content_down = popup.contains_half_open(pos);
                    self.content_down
                }
                Event::PointerUp { .. } => std::mem::take(&mut self.content_down),
                Event::PointerMove(p) => {
                    self.content_down || (!self.trigger_down && popup.contains_half_open(p))
                }
                Event::Scroll { pos, .. } | Event::MultiClick { pos, .. } => {
                    popup.contains_half_open(pos)
                }
                Event::KeyDown { key: Key::Tab, .. }
                    if self.content.handle_event(e, &self.context(c)).handled =>
                {
                    return EventResponse::HANDLED_REPAINT;
                }
                Event::FocusLost | Event::KeyDown { key: Key::Tab, .. } => {
                    self.content
                        .handle_event(&Event::FocusLost, &self.context(c));
                    self.set_open(false);
                    return EventResponse {
                        needs_repaint: true,
                        ..EventResponse::IGNORED
                    };
                }
                _ => true,
            };
            if route {
                let mut result = self.content.handle_event(e, &self.context(c));
                if self.capture_scroll || !matches!(e, Event::Scroll { .. }) {
                    result.handled = true;
                }
                return result;
            }
        }
        if let Event::PointerDown { pos, .. } = *e {
            if !self.anchor.contains_half_open(pos) {
                return EventResponse::IGNORED;
            }
        }
        let response = self.trigger.handle_event(e, c);
        let toggle = match *e {
            Event::PointerDown {
                button: MouseButton::Left,
                ..
            } => {
                self.trigger_down = response.handled;
                false
            }
            Event::PointerUp {
                pos,
                button: MouseButton::Left,
                ..
            } => {
                std::mem::take(&mut self.trigger_down)
                    && self.anchor.contains_half_open(pos)
                    && response.handled
            }
            Event::KeyDown {
                key: Key::Enter | Key::Character(' '),
                ..
            } => response.handled,
            Event::FocusLost => {
                self.trigger_down = false;
                false
            }
            _ => false,
        };
        if toggle {
            self.set_open(!self.open);
            if self.open {
                self.position(c);
            }
            return response.merge(EventResponse::HANDLED_REPAINT);
        }
        response
    }
}
