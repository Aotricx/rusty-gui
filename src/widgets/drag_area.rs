//! Dragging what a view shows onto the places another view shows.
use super::{
    card::child_ctx,
    drag_targets::{DragTarget, DragTargets},
};
use crate::{
    AccessAction, Canvas, Constraints, Event, EventResponse, LayoutNode, MouseButton, Point, Rect,
    Size, UiContext, Widget, WidgetId, WidgetRole,
};

/// Holds the views between which things are moved, such as mails beside folders.
///
/// A press of the mouse that goes on over the source drags what `source` names there. A finger
/// scrolls, so give the rows a command as well, which is also the way for the keyboard: it may
/// call [`start_move`](Self::start_move) or show a list of the places.
///
/// ```
/// use rusty_gui::{prelude::*, shared, widgets::DragArea};
///
/// let mails = shared(List::new(vec![ListRowItem::new("7", "Opening hours")]));
/// let folders = shared(NavigationTree::new([NavigationNode::new("archive", "Archive")]));
/// let both = Row::new().push(folders.clone()).push(mails.clone());
/// let mut area = DragArea::new(
///     both,
///     move |at| mails.borrow().ids_at(at),
///     move || folders.borrow().drag_targets(),
/// );
/// // After each event:
/// if let Some((mails, folder)) = area.take_move() {
///     println!("{} into {folder}", mails.len());
/// }
/// ```
pub struct DragArea {
    id: WidgetId,
    child: Box<dyn Widget>,
    source: Source,
    places: Places,
    drag: DragTargets<String>,
    bounds: Rect,
    held: bool,
}
type Source = Box<dyn Fn(Point) -> Vec<String>>;
type Places = Box<dyn Fn() -> Vec<DragTarget<String>>>;

impl DragArea {
    /// `source` returns the keys of what a press at a point takes along, and nothing beside it.
    /// `places` returns where it can go. It is asked after each layout.
    pub fn new(
        child: impl Widget + 'static,
        source: impl Fn(Point) -> Vec<String> + 'static,
        places: impl Fn() -> Vec<DragTarget<String>> + 'static,
    ) -> Self {
        Self {
            id: WidgetId::next(),
            child: Box::new(child),
            source: Box::new(source),
            places: Box::new(places),
            drag: DragTargets::new(),
            bounds: Rect::default(),
            held: false,
        }
    }
    /// Lets a person choose the place with the arrow keys and Enter. Escape leaves all as it was.
    pub fn start_move(&mut self, keys: impl IntoIterator<Item = String>) {
        self.held = false;
        self.drag.command(keys);
    }
    /// Whether something is on its way.
    #[must_use]
    pub fn is_moving(&self) -> bool {
        self.drag.preview().is_some() || self.choosing()
    }
    /// The keys that were dropped and the key of the place, once. Nothing has moved yet.
    pub fn take_move(&mut self) -> Option<(Vec<String>, String)> {
        self.drag.take_move()
    }
    /// A closed folder on which a drag rests, once. Open it.
    pub fn take_open(&mut self) -> Option<String> {
        self.drag.take_open()
    }
    /// A move with the keyboard, for which no button is held.
    fn choosing(&self) -> bool {
        self.drag.active() && !self.held
    }
}

impl Widget for DragArea {
    fn id(&self) -> WidgetId {
        self.id
    }
    fn measure(&self, constraints: Constraints, ctx: &UiContext<'_>) -> Size {
        self.child.measure(constraints, ctx)
    }
    fn layout(&mut self, bounds: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        self.bounds = bounds;
        let child = self
            .child
            .layout(bounds, &child_ctx(ctx, self.id, self.child.id()));
        self.drag.set_targets((self.places)());
        // While a place is chosen, the places are all that a reader and Tab can reach.
        let inside = if self.choosing() {
            self.drag.nodes(ctx)
        } else {
            vec![child]
        };
        LayoutNode::new(self.id, "Move", WidgetRole::Container, bounds).with_children(inside)
    }
    fn paint(&self, canvas: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let inside = if self.choosing() {
            UiContext {
                focused: None,
                ..*ctx
            }
        } else {
            child_ctx(ctx, self.id, self.child.id())
        };
        self.child.paint(canvas, &inside);
        if self.is_moving() {
            self.drag.paint(canvas, self.bounds, ctx);
        }
    }
    fn handle_event(&mut self, event: &Event, ctx: &UiContext<'_>) -> EventResponse {
        let ctx = &child_ctx(ctx, self.id, self.child.id());
        if self.choosing() {
            let response = self.drag.event(event);
            // A press elsewhere ends the choice and does what it always does.
            if response.handled || !matches!(event, Event::PointerDown { .. }) {
                return response;
            }
            self.drag.cancel();
        }
        if self.held {
            let was = self.drag.preview().is_some();
            let response = self.drag.event(event);
            self.held = self.drag.active();
            if was {
                return response;
            }
            if self.drag.preview().is_some() {
                // The row under the press must not be clicked when the button is let go.
                self.child.handle_event(&Event::FocusLost, ctx);
                return response;
            }
        }
        if let Event::PointerDown {
            pos,
            button: MouseButton::Left,
            ..
        } = *event
        {
            if !crate::input::marks::finger() {
                self.held = self.drag.begin((self.source)(pos), event).handled;
            }
        }
        self.child.handle_event(event, ctx)
    }
    fn ime_cursor_rect(&self, ctx: &UiContext<'_>) -> Option<Rect> {
        self.child
            .ime_cursor_rect(&child_ctx(ctx, self.id, self.child.id()))
    }
    fn wants_tick(&self) -> bool {
        self.drag.wants_tick() || self.child.wants_tick()
    }
    fn tick_interval_ms(&self) -> Option<f32> {
        if self.drag.wants_tick() {
            None
        } else {
            self.child.tick_interval_ms()
        }
    }
    fn handle_accessibility_action(
        &mut self,
        target: WidgetId,
        action: &AccessAction,
        ctx: &UiContext<'_>,
    ) -> EventResponse {
        if self.choosing() {
            return self.drag.action(target, action);
        }
        let ctx = &child_ctx(ctx, self.id, self.child.id());
        self.child.handle_accessibility_action(target, action, ctx)
    }
}
