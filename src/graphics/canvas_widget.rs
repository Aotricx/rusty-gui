use super::{CacheKey, Frame, GeometryCache};
pub use crate::tree::EventStatus;
use crate::{
    Canvas, Constraints, CornerRadii, Event, EventResponse, LayoutNode, MouseButton, Point, Rect,
    Size, Theme, UiContext, Widget, WidgetId, WidgetRole,
};

/// Cursor preference for hosts with cursor support.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CursorIcon {
    /// Platform arrow.
    #[default]
    Default,
    /// Precision pen or point selection.
    Crosshair,
    /// Clickable target.
    Pointer,
}

/// Event services for a canvas program. Captured presses automatically
/// retain pointer delivery through release and request keyboard focus.
pub struct CanvasEventContext<'a, M> {
    /// Theme used by the host for layout and drawing.
    pub theme: &'a Theme,
    messages: &'a mut Vec<M>,
    captured: bool,
    redraw: bool,
}
impl<M> CanvasEventContext<'_, M> {
    /// Queues a message for the owner of the widget.
    pub fn publish(&mut self, message: M) {
        self.messages.push(message);
    }
    /// Requests a new drawing even when the event propagates.
    pub fn request_redraw(&mut self) {
        self.redraw = true;
    }
    /// Reports an ongoing captured drag, including the release event.
    pub fn is_captured(&self) -> bool {
        self.captured
    }
}

/// A persistent custom drawing program. Bounds and events use local logical coordinates.
pub trait CanvasProgram<M = ()> {
    /// Per-widget state retained across frames.
    type State: Default + 'static;
    /// Handles an event. Capturing an event also invalidates the drawing.
    fn update(
        &self,
        _state: &mut Self::State,
        _event: &Event,
        _bounds: Rect,
        _ctx: &mut CanvasEventContext<'_, M>,
    ) -> EventStatus {
        EventStatus::Ignored
    }
    /// Records a frame when the drawing is invalidated.
    fn draw(&self, state: &Self::State, frame: &mut Frame, theme: &Theme, bounds: Rect);
    /// Supplies a cursor preference to hosts with cursor support.
    fn cursor(&self, _state: &Self::State, _point: Point) -> CursorIcon {
        CursorIcon::Default
    }
}

/// A cached vector surface for native windows and headless hosts.
pub struct VectorCanvas<P: CanvasProgram<M>, M = ()> {
    id: WidgetId,
    program: P,
    state: P::State,
    messages: Vec<M>,
    bounds: Rect,
    captured: Option<MouseButton>,
    theme: Option<Theme>,
    theme_revision: u64,
    content_revision: u64,
    cache: GeometryCache,
}
impl<P: CanvasProgram<M>, M> VectorCanvas<P, M> {
    /// Creates a fresh widget with default program state.
    pub fn new(program: P) -> Self {
        Self {
            id: WidgetId::next(),
            program,
            state: P::State::default(),
            messages: Vec::new(),
            bounds: Rect::ZERO,
            captured: None,
            theme: None,
            theme_revision: 0,
            content_revision: 0,
            cache: GeometryCache::new(),
        }
    }
    /// Drains published messages in event order.
    pub fn take_messages(&mut self) -> Vec<M> {
        std::mem::take(&mut self.messages)
    }
    /// Returns the current program state.
    pub fn state(&self) -> &P::State {
        &self.state
    }
    /// Invalidates the drawing and returns mutable access to the program state.
    pub fn state_mut(&mut self) -> &mut P::State {
        self.invalidate();
        &mut self.state
    }
    /// Forces the next paint to rebuild after external content changes.
    pub fn invalidate(&mut self) {
        self.content_revision = self.content_revision.wrapping_add(1);
    }
    /// Returns the backing cache for inspection or explicit invalidation.
    pub fn cache(&self) -> &GeometryCache {
        &self.cache
    }
    /// Returns the program's cursor preference at a local point.
    pub fn cursor(&self, point: Point) -> CursorIcon {
        self.program.cursor(&self.state, point)
    }
    fn local_bounds(&self) -> Rect {
        Rect::from_origin_size(Point::ZERO, self.bounds.size())
    }
}

impl<P: CanvasProgram<M>, M> Widget for VectorCanvas<P, M> {
    fn id(&self) -> WidgetId {
        self.id
    }
    fn measure(&self, c: Constraints, ctx: &UiContext<'_>) -> Size {
        let side = ctx.control_height();
        let finite = |v: f32| if v.is_finite() { v } else { side };
        c.constrain(Size::new(finite(c.max_width), finite(c.max_height)))
    }
    fn layout(&mut self, bounds: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        self.bounds = bounds;
        if self.theme.as_ref() != Some(ctx.theme) {
            self.theme = Some(ctx.theme.clone());
            self.theme_revision = self.theme_revision.wrapping_add(1);
        }
        LayoutNode::new(self.id, "Vector canvas", WidgetRole::Control, bounds)
            .with_interactive(true)
    }
    fn paint(&self, canvas: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        if self.bounds.is_empty() {
            return;
        }
        let key = CacheKey::new(
            self.bounds.size(),
            (ctx.scale_factor * 10.).round() as u32,
            self.theme_revision,
            self.content_revision,
        );
        let g = self.cache.draw_at(key, ctx.scale_factor, |f| {
            self.program
                .draw(&self.state, f, ctx.theme, self.local_bounds())
        });
        g.paint(canvas, Point::new(self.bounds.x, self.bounds.y));
        if ctx.is_focus_visible(self.id) {
            let t = ctx.theme;
            canvas.draw_focus_ring(
                self.bounds,
                CornerRadii::all(t.radii.xl),
                t.focus_width,
                t.focus_offset,
                t.palette.focus,
            );
        }
    }
    fn handle_event(&mut self, event: &Event, ctx: &UiContext<'_>) -> EventResponse {
        let mut local = event.clone();
        match &mut local {
            Event::PointerMove(p)
            | Event::PointerDown { pos: p, .. }
            | Event::PointerUp { pos: p, .. }
            | Event::MultiClick { pos: p, .. }
            | Event::Scroll { pos: p, .. } => {
                let drag = self.captured.is_some()
                    && matches!(event, Event::PointerMove(_) | Event::PointerUp { .. });
                if !drag && !self.bounds.contains_half_open(*p) {
                    return EventResponse::IGNORED;
                }
                p.x -= self.bounds.x;
                p.y -= self.bounds.y;
            }
            Event::KeyDown { .. } | Event::KeyUp { .. } | Event::TextInput(_)
                if !ctx.is_focused(self.id) =>
            {
                return EventResponse::IGNORED;
            }
            _ => {}
        }
        let bounds = self.local_bounds();
        let mut services = CanvasEventContext {
            theme: ctx.theme,
            messages: &mut self.messages,
            captured: self.captured.is_some(),
            redraw: false,
        };
        let handled = self
            .program
            .update(&mut self.state, &local, bounds, &mut services)
            .is_captured();
        let repaint = handled || services.redraw;
        if repaint {
            self.invalidate();
        }
        let mut focus = false;
        match event {
            Event::PointerDown { button, .. } if handled => {
                self.captured = Some(*button);
                focus = true;
            }
            Event::PointerUp { button, .. } if self.captured == Some(*button) => {
                self.captured = None
            }
            Event::FocusLost => self.captured = None,
            _ => {}
        }
        EventResponse {
            handled,
            needs_repaint: repaint,
            request_focus: focus,
            release_focus: matches!(event, Event::FocusLost) && ctx.is_focused(self.id),
            ..EventResponse::IGNORED
        }
    }
}
