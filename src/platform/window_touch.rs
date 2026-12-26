//! The fingers on the window of a computer, for whatever widget it shows.
use super::{
    HostInput,
    touch::{self, Hand, Surface, Touch},
    word_menu::WithMenu,
};
use crate::{
    Canvas, Constraints, Event, EventResponse, LayoutNode, Rect, Size, TouchPhase, UiContext,
    Widget, WidgetId,
    input::{CursorIcon, PointerInfo, marks},
};
use std::cell::RefCell;

/// A window while a finger does something on it.
struct Window<'a> {
    input: &'a mut HostInput,
    widget: &'a mut dyn Widget,
    ctx: UiContext<'a>,
    bounds: Rect,
    shown: Option<LayoutNode>,
    response: EventResponse,
}

impl Surface for Window<'_> {
    fn send(&mut self, event: &Event, info: PointerInfo) -> bool {
        self.input.pointer = Some(info);
        let (response, focused) = self.input.dispatch(self.widget, event, self.ctx);
        self.ctx.focused = focused;
        self.ctx.focus_visible = self.input.focus_visible;
        self.response = self.response.merge(response);
        response.handled
    }
    fn shown(&self) -> Option<&LayoutNode> {
        self.shown.as_ref()
    }
    fn layout(&mut self) -> LayoutNode {
        let window = self.input.window.unwrap_or(self.bounds);
        let layout = self
            .input
            .layout(self.widget, window, self.bounds, &self.ctx);
        self.shown = Some(layout.clone());
        layout
    }
    fn cursor(&self) -> CursorIcon {
        self.input.cursor
    }
    fn caret(&self) -> Option<Rect> {
        self.ctx.focused?;
        self.widget.ime_cursor_rect(&self.ctx)
    }
    fn is_empty_field(&mut self) -> bool {
        let query = || {
            self.widget.ime_cursor_rect(&self.ctx);
        };
        let part = crate::input::query_editor(0, query).0;
        part.is_some_and(|part| part.text.is_empty())
    }
    fn is_misspelled_at(&self, p: crate::Point) -> bool {
        self.input.is_misspelled_at(p)
    }
    fn width(&self) -> f32 {
        self.bounds.width
    }
    fn reduced(&self) -> bool {
        self.ctx.theme.motion.reduced
    }
    fn target(&self) -> f32 {
        self.ctx.theme.control_heights.touch
    }
    fn repaint(&mut self) {
        self.response.needs_repaint = true;
    }
}

impl HostInput {
    /// Whether a finger is down or something it threw still moves, which needs every frame.
    pub(super) fn is_touched(&self) -> bool {
        self.touch.as_ref().is_some_and(Touch::needs_tick)
    }

    /// Does for the fingers what `event` means to them. `None` when it means nothing.
    pub(super) fn by_finger(
        &mut self,
        widget: &mut dyn Widget,
        event: &Event,
        ctx: UiContext<'_>,
    ) -> Option<(EventResponse, Option<WidgetId>)> {
        let finger = matches!(event, Event::Touch { .. }) && !touch::layered();
        let minds = finger || self.touch.as_ref().is_some_and(|t| t.minds(event));
        let bounds = self.bounds.filter(|_| minds)?;
        // What the finger does comes back in as events, which must not find it here.
        let mut touch = self.touch.take().unwrap_or_else(Touch::of_a_desk);
        let info = self.pointer;
        let time = self.pointer.map_or(touch.clock, |info| info.time_ms as f64);
        let mut window = Window {
            input: self,
            widget,
            ctx,
            bounds,
            shown: None,
            response: EventResponse::IGNORED,
        };
        if matches!(event, Event::Touch { phase, .. } if *phase != TouchPhase::Moved) {
            window.layout();
        }
        touch.listed = window.input.listed;
        let mut hand = Hand {
            touch: &mut touch,
            on: &mut window,
        };
        match *event {
            Event::Touch { id, phase, pos } => hand.finger(id, phase, pos, time),
            Event::Tick { dt_ms } => hand.tick(dt_ms.max(0.)),
            _ => hand.interrupted(event),
        }
        let (mut response, focused) = (window.response, window.ctx.focused);
        self.touch = Some(touch);
        self.pointer = info.filter(|_| !finger);
        self.keep_time(&mut response);
        Some((response, focused))
    }

    /// Asks for frames while a finger waits for something or what it threw moves.
    pub(super) fn keep_time(&mut self, response: &mut EventResponse) {
        if self.is_touched() {
            response.request_tick = true;
            self.armed = true;
            self.still_ms = 0.;
        }
    }

    /// `widget` with the handles of what a finger selected over it, for a frame of `window`. The
    /// fingers come back with [`WithHandles::done`].
    pub(super) fn handles<'a>(
        &mut self,
        widget: &'a dyn Widget,
        window: Size,
    ) -> Option<WithHandles<'a>> {
        let mut touch = self.touch.take()?;
        touch.listed = self.listed;
        Some(WithHandles {
            widget: self.with_menu(widget),
            window,
            touch: RefCell::new(touch),
        })
    }
}

/// A widget with the handles over it.
pub(super) struct WithHandles<'a> {
    widget: WithMenu<'a>,
    window: Size,
    touch: RefCell<Touch>,
}

impl WithHandles<'_> {
    pub(super) fn done(self) -> Touch {
        self.touch.into_inner()
    }
}

impl Widget for WithHandles<'_> {
    fn id(&self) -> WidgetId {
        self.widget.id()
    }
    fn measure(&self, c: Constraints, ctx: &UiContext<'_>) -> Size {
        self.widget.measure(c, ctx)
    }
    /// Only what is painted passes through here.
    fn layout(&mut self, bounds: Rect, _: &UiContext<'_>) -> LayoutNode {
        LayoutNode::new(self.id(), "Window", crate::WidgetRole::Container, bounds)
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        marks::set_color(None);
        let ((), found) = marks::collect(|| self.widget.paint(c, ctx));
        let mut touch = self.touch.borrow_mut();
        touch.take_marks(found);
        touch.paint(c, self.window, ctx.theme);
    }
    fn handle_event(&mut self, _: &Event, _: &UiContext<'_>) -> EventResponse {
        EventResponse::IGNORED
    }
}
