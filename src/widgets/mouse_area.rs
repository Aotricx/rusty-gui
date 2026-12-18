//! Pointer interaction, hover, and event-opaque wrapper widgets.
use crate::{
    Canvas, Constraints, Event, EventResponse, LayoutNode, MouseButton, Point, Rect, Size,
    UiContext, Widget, WidgetId, input::CursorIcon,
};

/// Most recent pointer transition observed by an area.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum MouseAction {
    /// Pointer crossed into the area.
    Enter,
    /// Pointer left the area.
    Exit,
    /// Button pressed inside.
    Press(MouseButton),
    /// Captured button released, possibly outside.
    Release(MouseButton),
    /// Horizontal and vertical logical pixel deltas.
    Scroll(f32, f32),
}
/// Pointer observer. Read the action after dispatching each event.
pub struct PointerArea<W, const OPAQUE: bool> {
    /// Retained child widget.
    pub child: W,
    bounds: Rect,
    hovered: bool,
    pressed: Option<MouseButton>,
    action: Option<MouseAction>,
    cursor: Option<CursorIcon>,
}
/// Observes pointer transitions without consuming unhandled events.
pub type MouseArea<W> = PointerArea<W, false>;
/// Hover-state wrapper; use `is_hovered` to choose alternate presentation.
pub type Hover<W> = MouseArea<W>;
/// Prevents pointer events from reaching widgets behind the child.
pub type Opaque<W> = PointerArea<W, true>;
impl<W, const OPAQUE: bool> PointerArea<W, OPAQUE> {
    /// Starts observing a child.
    pub fn new(child: W) -> Self {
        Self {
            child,
            bounds: Rect::ZERO,
            hovered: false,
            pressed: None,
            action: None,
            cursor: None,
        }
    }
    /// Overrides the cursor while hovered.
    #[must_use]
    pub fn with_cursor(mut self, cursor: CursorIcon) -> Self {
        self.cursor = Some(cursor);
        self
    }
    /// Whether the pointer is inside the hit box.
    pub fn is_hovered(&self) -> bool {
        self.hovered
    }
    /// Takes the most recent transition.
    pub fn take_action(&mut self) -> Option<MouseAction> {
        self.action.take()
    }
}
pub(super) fn position(e: &Event) -> Option<Point> {
    match *e {
        Event::PointerMove(pos)
        | Event::PointerDown { pos, .. }
        | Event::PointerUp { pos, .. }
        | Event::Scroll { pos, .. }
        | Event::MultiClick { pos, .. } => Some(pos),
        _ => None,
    }
}
impl<W: Widget, const OPAQUE: bool> Widget for PointerArea<W, OPAQUE> {
    fn id(&self) -> WidgetId {
        self.child.id()
    }

    fn wants_tick(&self) -> bool {
        self.child.wants_tick()
    }
    fn measure(&self, l: Constraints, c: &UiContext<'_>) -> Size {
        self.child.measure(l, c)
    }
    fn layout(&mut self, r: Rect, c: &UiContext<'_>) -> LayoutNode {
        self.bounds = r;
        self.child.layout(r, c)
    }
    fn paint(&self, canvas: &mut Canvas<'_>, c: &UiContext<'_>) {
        self.child.paint(canvas, c)
    }
    fn ime_cursor_rect(&self, c: &UiContext<'_>) -> Option<Rect> {
        self.child.ime_cursor_rect(c)
    }
    fn handle_event(&mut self, e: &Event, c: &UiContext<'_>) -> EventResponse {
        let Some(p) = position(e) else {
            if matches!(e, Event::FocusLost) {
                self.pressed = None;
                self.hovered = false;
            }
            return self.child.handle_event(e, c);
        };
        let inside = self.bounds.contains_half_open(p);
        let captured =
            self.pressed.is_some() && matches!(e, Event::PointerMove(_) | Event::PointerUp { .. });
        let action = match *e {
            Event::PointerMove(_) if inside != self.hovered => {
                self.hovered = inside;
                Some(if inside {
                    MouseAction::Enter
                } else {
                    MouseAction::Exit
                })
            }
            Event::PointerDown { button, .. } if inside => {
                self.pressed = Some(button);
                Some(MouseAction::Press(button))
            }
            Event::PointerUp { button, .. } if self.pressed == Some(button) => {
                self.pressed = None;
                Some(MouseAction::Release(button))
            }
            Event::Scroll {
                delta_x, delta_y, ..
            } if inside => Some(MouseAction::Scroll(delta_x, delta_y)),
            _ => None,
        };
        if !inside && !captured && action.is_none() {
            return EventResponse::IGNORED;
        }
        if action.is_some() {
            self.action = action;
        }
        let mut result = self.child.handle_event(e, c);
        result.handled |= OPAQUE && (inside || captured);
        result.needs_repaint |= action.is_some();
        if inside {
            result.cursor = self.cursor.or(result.cursor);
        }
        result
    }
}
