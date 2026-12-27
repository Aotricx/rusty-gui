//! Scrollable viewport widget with clipped painting, translated hit testing, and scrollbars.
use crate::{
    AccessAction, AccessActionKind, AccessRole, Animated, Canvas, ClipPolicy, Constraints,
    CornerRadii, Easing, Event, EventResponse, Insets, Key, LayoutNode, MouseButton, Pace, Point,
    Rect, Semantics, Size, UiContext, Widget, WidgetId, WidgetRole,
    layout_engine::{ScrollAxes, ScrollState, ScrollbarGeometry, ScrollbarSpec, WheelOutcome},
    overlay::with_visible_area,
};
use std::cell::Cell;

use super::{
    rail::{Bars, Drag, HANDLED, Rail, Step},
    window_root::window_margin,
};

// EventResponse has no numeric remainder. Scope the return slot to the synchronous
// child dispatch so a nested viewport can bubble both axes through plain Widgets.
thread_local! {
 static REMAINDER: Cell<Option<Option<WheelOutcome>>> = const {Cell::new(None)};
}
pub(super) fn report_wheel(outcome: WheelOutcome) {
    if REMAINDER.get().is_some() {
        REMAINDER.set(Some(Some(outcome)));
    }
}
thread_local! {
    /// How far a widget wants its page to scroll, while a viewport listens.
    static ASKED: Cell<Option<Point>> = const { Cell::new(None) };
}
/// Asks the page around a widget to scroll, for a card that is held at its edge. Call it while
/// handling an event. The innermost viewport takes what it can and passes the rest on.
pub(super) fn ask_scroll(x: f32, y: f32) {
    if let Some(p) = ASKED.get() {
        ASKED.set(Some(Point::new(p.x + x, p.y + y)));
    }
}
/// Runs `act` and tells how far it asked to scroll.
fn asked<R>(act: impl FnOnce() -> R) -> (R, Point) {
    struct Restore(Option<Point>);
    impl Drop for Restore {
        fn drop(&mut self) {
            ASKED.set(self.0);
        }
    }
    let _restore = Restore(ASKED.replace(Some(Point::ZERO)));
    let result = act();
    (result, ASKED.get().unwrap_or(Point::ZERO))
}
fn child_wheel(
    child: &mut impl Widget,
    e: &Event,
    c: &UiContext<'_>,
) -> (EventResponse, Option<WheelOutcome>) {
    struct Restore(Option<Option<WheelOutcome>>);
    impl Drop for Restore {
        fn drop(&mut self) {
            REMAINDER.set(self.0);
        }
    }
    let _restore = Restore(REMAINDER.replace(Some(None)));
    let response = child.handle_event(e, c);
    (response, REMAINDER.get().flatten())
}

/// Owns only an in-flight transition. Instant input remains authoritative.
#[derive(Default)]
pub(super) struct SmoothScroll(Option<Animated<Point>>);

impl SmoothScroll {
    pub(super) fn cancel(&mut self) {
        self.0 = None;
    }

    pub(super) fn start(
        &mut self,
        state: &mut ScrollState,
        target: ScrollState,
        c: &UiContext<'_>,
    ) -> EventResponse {
        let from = Point::new(state.offset_x, state.offset_y);
        let tween = self
            .0
            .get_or_insert_with(|| Animated::new(from, Pace::Normal, Easing::EaseInOutCubic));
        tween.set_target(
            Point::new(target.offset_x, target.offset_y),
            &c.theme.motion,
        );
        self.advance(state, 0., c)
    }

    pub(super) fn advance(
        &mut self,
        state: &mut ScrollState,
        dt: f32,
        c: &UiContext<'_>,
    ) -> EventResponse {
        let Some(tween) = &mut self.0 else {
            return EventResponse::IGNORED;
        };
        let active = tween.advance(dt, &c.theme.motion);
        let before = *state;
        let pos = tween.value();
        state.set_offset(pos.x, pos.y);
        if !active || pos.x != state.offset_x || pos.y != state.offset_y {
            self.cancel();
        }
        EventResponse {
            needs_repaint: before != *state,
            request_tick: self.0.is_some(),
            ..EventResponse::IGNORED
        }
    }
}

/// A clipped child viewport. Layout and input both use window coordinates:
/// the child is laid out at the translated content origin, even during drags.
///
/// A scroll bar takes presses in a wider area than it paints, over the edge of the child. A tap
/// there belongs to the control below, and moves the view only if nothing below takes it; a
/// press that travels drags the thumb. A mouse on the painted line works the bar at once.
pub struct Scrollable<W> {
    id: WidgetId,
    /// Retained content.
    pub child: W,
    bounds: Rect,
    size: Option<Size>,
    axes: ScrollAxes,
    state: ScrollState,
    smooth: SmoothScroll,
    bar: ScrollbarSpec,
    rail: Rail,
    captured: bool,
    /// The child took the latest press.
    pressed: bool,
    /// The pressed child is following the pointer, so it needs the real release position.
    child_drag: bool,
    inside: bool,
    child_focus: bool,
    /// Union of the child's open overlay layers (dropdown popups), which escape the viewport.
    overlay: Option<Rect>,
    ahead: Option<Ahead>,
    /// The page of a window: its margin scrolls along, so that the bar stands at the edge.
    page: bool,
}

/// Where to scroll once the size is known.
#[derive(Clone, Copy, Debug)]
enum Ahead {
    Pages(f32),
    Widget(WidgetId),
}

/// Union of every `Overlay` node's bounds below `node`.
fn overlay_union(node: &LayoutNode) -> Option<Rect> {
    // A closed or passive layer must not widen the area that captures the pointer.
    let own = (node.role == WidgetRole::Overlay && !node.bounds.is_empty() && !node.passive)
        .then_some(node.bounds);
    node.children
        .iter()
        .filter_map(overlay_union)
        .chain(own)
        .reduce(|a, b| {
            let x = a.x.min(b.x);
            let y = a.y.min(b.y);
            Rect::new(
                x,
                y,
                a.right().max(b.right()) - x,
                a.bottom().max(b.bottom()) - y,
            )
        })
}

impl<W: Widget> Scrollable<W> {
    /// Creates a vertical viewport sized from the child's measurement.
    pub fn new(child: W) -> Self {
        Self {
            id: WidgetId::next(),
            child,
            bounds: Rect::ZERO,
            size: None,
            axes: ScrollAxes::VERTICAL,
            state: ScrollState::default(),
            smooth: SmoothScroll::default(),
            bar: ScrollbarSpec::default(),
            rail: Rail::default(),
            captured: false,
            pressed: false,
            child_drag: false,
            inside: false,
            child_focus: false,
            overlay: None,
            ahead: None,
            page: false,
        }
    }
    /// The page of a window, see [`WindowRoot::scrolling`](super::WindowRoot::scrolling).
    pub(super) fn page(child: W) -> Self {
        Self {
            page: true,
            ..Self::new(child)
        }
    }
    /// The room around the content that scrolls along with it.
    fn room(&self, c: &UiContext<'_>) -> f32 {
        if self.page { window_margin(c) } else { 0. }
    }
    /// A rectangle of the content, counted from the edge of what scrolls.
    fn inside(&self, r: Rect, c: &UiContext<'_>) -> Rect {
        let room = self.room(c);
        Rect::new(r.x + room, r.y + room, r.width, r.height)
    }
    /// What the content may paint on: the view, and a little beyond where nothing is hidden, so
    /// that a focus ring or a button over the corner of a card is whole.
    fn open_area(&self, c: &UiContext<'_>) -> Rect {
        let hang = c.theme.spacing.s2;
        let state = &self.state;
        let (most_x, most_y) = (
            state.content_size.width - state.viewport_size.width,
            state.content_size.height - state.viewport_size.height,
        );
        let side = |open: bool| if open { hang } else { 0. };
        let (left, top) = (side(state.offset_x <= 0.), side(state.offset_y <= 0.));
        let v = self.bounds;
        Rect::new(
            v.x - left,
            v.y - top,
            v.width + left + side(state.offset_x >= most_x),
            v.height + top + side(state.offset_y >= most_y),
        )
    }
    /// Sets the permitted directions.
    #[must_use]
    pub fn with_axes(mut self, axes: ScrollAxes) -> Self {
        self.axes = axes;
        self
    }
    /// Overrides the intrinsic content extent along scrollable axes.
    #[must_use]
    pub fn with_content_size(mut self, size: Size) -> Self {
        self.size = Some(size);
        self
    }
    /// Hands keyboard focus to the content, as a press on it does. Call it for a page that opens
    /// with one of its controls focused; until then keys scroll the page and typing is lost.
    pub fn focus_content(&mut self) {
        self.child_focus = true;
    }
    /// Scrolls down by this share of what is in sight, or up when it is negative, at the next
    /// picture. For a key of the application, as Space in a list that turns the page of the mail
    /// beside it: 0.88 keeps the last lines in sight.
    pub fn scroll_pages(&mut self, pages: f32) {
        self.ahead = Some(Ahead::Pages(pages));
    }
    /// Brings the top of the widget `id` to the top at the next picture, without giving it the
    /// keyboard. For a page that opens at one of its parts.
    pub fn scroll_to_widget(&mut self, id: WidgetId) {
        self.ahead = Some(Ahead::Widget(id));
    }
    /// Current offset and clamped extents.
    pub fn state(&self) -> ScrollState {
        self.state
    }
    /// Vertical hit rail and draggable thumb.
    pub fn vertical_scrollbar(&self) -> Option<ScrollbarGeometry> {
        self.state
            .vertical_scrollbar(self.bounds, self.bar, self.state.can_scroll_x())
    }
    /// Horizontal hit rail and draggable thumb.
    pub fn horizontal_scrollbar(&self) -> Option<ScrollbarGeometry> {
        self.state
            .horizontal_scrollbar(self.bounds, self.bar, self.state.can_scroll_y())
    }
    /// Animates to a clamped content offset in logical pixels after layout.
    /// Merge the returned response into the host event to schedule frames.
    pub fn scroll_to_smooth(&mut self, offset: Point, c: &UiContext<'_>) -> EventResponse {
        if self.rail.dragging() {
            return EventResponse::IGNORED;
        }
        let mut target = self.state;
        target.set_offset(offset.x, offset.y);
        let response = self.smooth.start(&mut self.state, target, c);
        if response.needs_repaint {
            self.arrange(c);
        }
        response
    }
    /// Smoothly reveals a content-local rectangle with the minimum displacement.
    pub fn scroll_to_rect_smooth(&mut self, target: Rect, c: &UiContext<'_>) -> EventResponse {
        let mut dest = self.state;
        dest.scroll_to_rect(self.inside(target, c), 0.);
        self.scroll_to_smooth(Point::new(dest.offset_x, dest.offset_y), c)
    }
    /// Minimally reveals a content-local target and immediately updates child hit testing.
    pub fn scroll_to_rect(&mut self, target: Rect, margin: f32, c: &UiContext<'_>) -> bool {
        self.smooth.cancel();
        let changed = self.state.scroll_to_rect(self.inside(target, c), margin);
        if changed {
            self.arrange(c);
        }
        changed
    }
    /// Scrolls by logical pixels, returning any excess for an ancestor.
    pub fn scroll_by(&mut self, x: f32, y: f32, c: &UiContext<'_>) -> WheelOutcome {
        self.smooth.cancel();
        let result = self.state.apply_wheel(x, y, self.axes);
        if result.consumed_any() {
            self.arrange(c);
        }
        result
    }
    fn context<'a>(&self, c: &UiContext<'a>) -> UiContext<'a> {
        if c.is_focused(self.id) && self.child_focus {
            UiContext {
                focused: Some(self.child.id()),
                ..*c
            }
        } else {
            *c
        }
    }
    fn arrange(&mut self, c: &UiContext<'_>) -> LayoutNode {
        let r = self.state.content_to_viewport(
            Point::new(self.bounds.x, self.bounds.y),
            Rect::from_origin_size(Point::ZERO, self.state.content_size),
        );
        let r = r.inset(Insets::all(self.room(c)));
        let ctx = self.context(c);
        let node = with_visible_area(self.bounds, || self.child.layout(r, &ctx));
        self.overlay = overlay_union(&node);
        node
    }
    /// Whether `pos` is inside an open overlay that extends beyond the viewport.
    fn in_overlay(&self, pos: Point) -> bool {
        self.overlay.is_some_and(|o| o.contains_half_open(pos))
    }
    fn move_thumb(&mut self, d: Drag, pos: Point, c: &UiContext<'_>) {
        if d.vertical {
            if let Some(bar) = self.vertical_scrollbar() {
                self.state.drag_vertical_thumb(
                    bar.track,
                    bar.thumb.height,
                    pos.y - d.grab - bar.thumb.y,
                );
            }
        } else if let Some(bar) = self.horizontal_scrollbar() {
            self.state.drag_horizontal_thumb(
                bar.track,
                bar.thumb.width,
                pos.x - d.grab - bar.thumb.x,
            );
        }
        self.arrange(c);
    }
}
impl<W: Widget> Widget for Scrollable<W> {
    fn id(&self) -> WidgetId {
        self.id
    }

    fn wants_tick(&self) -> bool {
        self.child.wants_tick()
    }
    fn fills_width(&self) -> bool {
        self.child.fills_width()
    }
    fn measure(&self, l: Constraints, c: &UiContext<'_>) -> Size {
        let room = self.room(c) * 2.;
        let size = self.size.unwrap_or_else(|| {
            let size = Size::new(l.max_width - room, l.max_height - room);
            let inner = if room > 0. {
                Constraints::loose(size)
            } else {
                l
            };
            self.child.measure(inner, &self.context(c))
        });
        l.constrain(Size::new(size.width + room, size.height + room))
    }
    fn layout(&mut self, r: Rect, c: &UiContext<'_>) -> LayoutNode {
        self.bounds = r;
        let hit = if c.compact {
            c.control_height()
        } else {
            c.theme.control_heights.xs
        };
        self.bar = ScrollbarSpec {
            thickness: hit,
            min_thumb_length: hit,
            margin: 0.,
        };
        let room = self.room(c) * 2.;
        let mut measured = self.size.unwrap_or_else(|| {
            self.child.measure(
                Constraints::loose(Size::new(
                    if self.axes.horizontal {
                        f32::INFINITY
                    } else {
                        (r.width - room).max(0.)
                    },
                    if self.axes.vertical {
                        f32::INFINITY
                    } else {
                        (r.height - room).max(0.)
                    },
                )),
                &self.context(c),
            )
        });
        measured.width += room;
        measured.height += room;
        self.state.content_size = Size::new(
            if self.axes.horizontal && measured.width.is_finite() {
                measured.width.max(r.width)
            } else {
                r.width
            },
            if self.axes.vertical && measured.height.is_finite() {
                (measured.height + crate::overlay::covered_below(r)).max(r.height)
            } else {
                r.height
            },
        );
        self.state.viewport_size = r.size();
        self.state.clamp();
        self.smooth.advance(&mut self.state, 0., c);
        let mut content = self.arrange(c);
        if let Some(ahead) = self.ahead.take() {
            let by = match ahead {
                Ahead::Pages(pages) => pages * r.height,
                Ahead::Widget(id) => find_rect(&content, id).map_or(0., |to| to.y - r.y),
            };
            if self.scroll_by(0., by, c).consumed_any() {
                content = self.arrange(c);
            }
        }
        LayoutNode::new(self.id, "Scrollable", WidgetRole::Container, r)
            .with_semantics(
                Semantics::new(AccessRole::ScrollArea)
                    .with_actions(&[AccessActionKind::ScrollIntoView]),
            )
            .with_clip_policy(ClipPolicy::ScrollViewport)
            .with_children(vec![content])
    }
    fn paint(&self, canvas: &mut Canvas<'_>, c: &UiContext<'_>) {
        let t = c.theme;
        if c.is_focus_visible(self.id) && !self.child_focus {
            canvas.draw_focus_ring(
                self.bounds,
                CornerRadii::all(t.radii.md),
                t.focus_width,
                t.focus_offset,
                t.palette.focus,
            );
        }
        let open = self.open_area(c);
        canvas.push_clip(open);
        self.child.paint(canvas, &self.context(c));
        self.rail.paint(canvas, &self.bars(), c);
        canvas.pop_clip();
        // Open overlays sit above the scrollbars and are not clipped to the viewport: repaint
        // the child where the overlay crosses a scrollbar or leaves the viewport. What is
        // already on screen is left alone, as a second shadow over the first would darken it.
        if let Some(o) = self.overlay {
            let v = open;
            let strips = [
                Rect::new(o.x, o.y, o.width, (v.y - o.y).min(o.height)),
                Rect::new(
                    o.x,
                    v.bottom().max(o.y),
                    o.width,
                    o.bottom() - v.bottom().max(o.y),
                ),
                Rect::new(o.x, o.y, (v.x - o.x).min(o.width), o.height),
                Rect::new(
                    v.right().max(o.x),
                    o.y,
                    o.right() - v.right().max(o.x),
                    o.height,
                ),
            ];
            let bars = self.bars().into_iter().flatten();
            let covered = bars.filter_map(|bar| bar.track.intersection(&o)?.intersection(&v));
            for region in covered.chain(strips) {
                if region.width > 0. && region.height > 0. {
                    canvas.push_clip(region);
                    self.child.paint(canvas, &self.context(c));
                    canvas.pop_clip();
                }
            }
        }
    }
    fn handle_accessibility_action(
        &mut self,
        target: WidgetId,
        action: &AccessAction,
        c: &UiContext<'_>,
    ) -> EventResponse {
        let response = self
            .child
            .handle_accessibility_action(target, action, &self.context(c));
        if response.request_focus {
            self.child_focus = true;
        } else if response.release_focus {
            self.child_focus = false;
        }
        if matches!(action, AccessAction::ScrollIntoView) {
            let layout = self.arrange(c);
            if let Some(rect) = find_rect(&layout, target) {
                let view = self.bounds;
                let dy = if rect.y < view.y {
                    rect.y - view.y
                } else if rect.bottom() > view.bottom() {
                    rect.bottom() - view.bottom()
                } else {
                    0.
                };
                let dx = if rect.x < view.x {
                    rect.x - view.x
                } else if rect.right() > view.right() {
                    rect.right() - view.right()
                } else {
                    0.
                };
                self.smooth.cancel();
                self.state
                    .set_offset(self.state.offset_x + dx, self.state.offset_y + dy);
                self.state.clamp();
                self.arrange(c);
                return response.merge(EventResponse::HANDLED_REPAINT);
            }
        }
        response
    }
    fn ime_cursor_rect(&self, c: &UiContext<'_>) -> Option<Rect> {
        self.child
            .ime_cursor_rect(&self.context(c))?
            .intersection(&self.bounds)
    }
    fn handle_event(&mut self, e: &Event, c: &UiContext<'_>) -> EventResponse {
        let (mut response, asked) = asked(|| self.input(e, c));
        if asked != Point::ZERO {
            let out = self.scroll_by(asked.x, asked.y, c);
            ask_scroll(out.remaining_x, out.remaining_y);
            response.needs_repaint |= out.consumed_any();
        }
        let dt = match *e {
            Event::Tick { dt_ms } => dt_ms,
            _ => 0.,
        };
        let motion = self.smooth.advance(&mut self.state, dt, c);
        if motion.needs_repaint {
            self.arrange(c);
        }
        response.merge(motion)
    }
}
impl<W: Widget> Scrollable<W> {
    fn bars(&self) -> Bars {
        [self.vertical_scrollbar(), self.horizontal_scrollbar()]
    }
    /// Scrolls the control inside that has the keyboard into view, as its focus ring tells.
    fn reveal_focus(&mut self, c: &UiContext<'_>) -> bool {
        self.arrange(c);
        let view = crate::overlay::uncovered(self.bounds);
        let window = Size::new(self.bounds.right(), self.bounds.bottom());
        let ring = crate::input::ring::within(&self.child, window, c);
        let Some(ring) = ring.filter(|r| r.height <= view.height && r.width <= view.width) else {
            return false;
        };
        let off = |near: f32, far: f32, from: f32, to: f32| {
            if near < from {
                near - from
            } else {
                (far - to).max(0.)
            }
        };
        let room = c.theme.focus_offset + c.theme.focus_width;
        let ring = ring.inflate(room);
        let dx = off(ring.x, ring.right(), view.x, view.right());
        let dy = off(ring.y, ring.bottom(), view.y, view.bottom());
        if dx == 0. && dy == 0. {
            return false;
        }
        self.smooth.cancel();
        self.state
            .set_offset(self.state.offset_x + dx, self.state.offset_y + dy);
        self.state.clamp();
        self.arrange(c);
        true
    }
    fn input(&mut self, e: &Event, c: &UiContext<'_>) -> EventResponse {
        // An open layer covers the bars, so a press on it is never theirs.
        let covered = matches!(*e, Event::PointerDown { pos, .. } if self.in_overlay(pos));
        let step = if covered {
            self.rail.reset();
            Step::Pass
        } else {
            self.rail.feed(e, &self.bars(), c)
        };
        match step {
            Step::Pass => self.route(e, c),
            Step::Hold => {
                // The view stands still under a press, so the tap meets what it aimed at.
                self.smooth.cancel();
                HANDLED
            }
            Step::Move { drag, to, start } => self.drag_to(drag, to, start, c),
            Step::Tap(press) => {
                let response = press.replay(|e| self.route(e, c));
                // A finger does not aim at a bar.
                if self.pressed || crate::input::marks::finger() {
                    return response;
                }
                // Nothing lies below: the view moves to that place.
                let (drag, at) = press.target();
                response.merge(self.drag_to(drag, at, true, c))
            }
        }
    }
    /// Moves the thumb of `d` to the pointer. A drag that starts takes the focus.
    fn drag_to(&mut self, d: Drag, to: Point, start: bool, c: &UiContext<'_>) -> EventResponse {
        if start {
            self.smooth.cancel();
            self.child_focus = false;
        }
        self.move_thumb(d, to, c);
        EventResponse {
            request_focus: start,
            ..EventResponse::HANDLED_REPAINT
        }
    }
    /// Handles whatever is not the scroll bars'.
    fn route(&mut self, e: &Event, c: &UiContext<'_>) -> EventResponse {
        let child_ctx = self.context(c);
        match *e {
            Event::Scroll {
                pos,
                delta_x,
                delta_y,
                ..
            } => {
                if self.in_overlay(pos) {
                    return self.child.handle_event(e, &child_ctx);
                }
                if !self.bounds.contains_half_open(pos) {
                    return EventResponse::IGNORED;
                }
                self.smooth.cancel();
                let (response, rest) = child_wheel(&mut self.child, e, &child_ctx);
                let (x, y) = match rest {
                    Some(out) => (out.remaining_x, out.remaining_y),
                    None if response.handled => return response,
                    None => (delta_x, delta_y),
                };
                let out = self.scroll_by(x, y, c);
                report_wheel(out);
                return if out.consumed_any() {
                    response.merge(EventResponse::HANDLED_REPAINT)
                } else {
                    response
                };
            }
            Event::PointerDown {
                pos,
                button,
                modifiers,
            } => {
                if self.overlay.is_some()
                    && !self.in_overlay(pos)
                    && !self.bounds.contains_half_open(pos)
                {
                    // An open dropdown still sees outside presses (to dismiss) but nothing
                    // scrolled out of view may be hit through them.
                    return self.child.handle_event(
                        &Event::PointerDown {
                            pos: Point::new(f32::MIN, f32::MIN),
                            button,
                            modifiers,
                        },
                        &child_ctx,
                    );
                }
                if self.in_overlay(pos) && !self.bounds.contains_half_open(pos) {
                    self.captured = true;
                    return self.child.handle_event(e, &child_ctx);
                }
                if !self.bounds.contains_half_open(pos) {
                    return EventResponse::IGNORED;
                }
                self.captured = true;
                self.child_drag = false;
                // A finger comes down without having moved here, and has to be seen leaving.
                self.inside = true;
            }
            Event::PointerMove(pos) => {
                let was = self.inside;
                self.inside = self.bounds.contains_half_open(pos);
                if !self.inside && self.in_overlay(pos) {
                    return self.child.handle_event(e, &child_ctx);
                }
                if !self.inside && !self.captured {
                    if was {
                        return self.child.handle_event(
                            &Event::PointerMove(Point::new(f32::MIN, f32::MIN)),
                            &child_ctx,
                        );
                    }
                    return EventResponse::IGNORED;
                }
            }
            Event::PointerUp {
                pos,
                button,
                modifiers,
            } => {
                let dragged = std::mem::take(&mut self.child_drag);
                if !std::mem::take(&mut self.captured) {
                    return EventResponse::IGNORED;
                }
                // A release outside cancels a press. A drag keeps its real position, so a
                // value being dragged does not jump.
                if !dragged && !self.bounds.contains_half_open(pos) && !self.in_overlay(pos) {
                    return self.child.handle_event(
                        &Event::PointerUp {
                            pos: Point::new(f32::MIN, f32::MIN),
                            button,
                            modifiers,
                        },
                        &child_ctx,
                    );
                }
            }
            Event::MultiClick { pos, .. } if !self.bounds.contains_half_open(pos) => {
                return EventResponse::IGNORED;
            }
            Event::FocusLost => {
                self.captured = false;
                self.child_drag = false;
                self.inside = false;
            }
            _ => {}
        }
        // Tab goes on into the content. Until one of its controls takes the keyboard, the area
        // itself has it and the content does not know.
        let entering = matches!(*e, Event::KeyDown { key: Key::Tab, .. })
            && c.is_focused(self.id)
            && !self.child_focus;
        let child_ctx = if entering {
            UiContext {
                focused: Some(self.child.id()),
                ..child_ctx
            }
        } else {
            child_ctx
        };
        let mut response = self.child.handle_event(e, &child_ctx);
        if matches!(e, Event::LongPress { .. }) && response.handled {
            // The finger carries on what it holds, also over the edge.
            (self.captured, self.child_drag) = (true, true);
        } else if e.is_leave() {
            (self.captured, self.child_drag) = (false, false);
        }
        if entering && response.handled && !response.release_focus {
            self.child_focus = true;
        }
        if matches!(e, Event::PointerMove(_)) && self.captured && response.handled {
            self.child_drag = true;
        }
        if response.request_focus {
            self.child_focus = true
        }
        if response.release_focus {
            self.child_focus = false
        }
        if matches!(e, Event::PointerDown { .. }) {
            self.pressed = response.handled;
        }
        if matches!(
            e,
            Event::PointerDown {
                button: MouseButton::Left,
                ..
            }
        ) && !response.handled
        {
            self.child_focus = false;
            response.request_focus = true;
            response.release_focus = false;
            response = response.merge(EventResponse::HANDLED_REPAINT);
        }
        if let Event::KeyDown { key, .. } = *e {
            let moves = matches!(
                key,
                Key::Tab | Key::ArrowUp | Key::ArrowDown | Key::ArrowLeft | Key::ArrowRight
            );
            if moves && response.handled && self.child_focus && self.reveal_focus(c) {
                response = response.merge(EventResponse::HANDLED_REPAINT);
            }
            if !response.handled && c.is_focused(self.id) {
                let step = c.control_height();
                let page = self.bounds.height;
                let (x, y) = match key {
                    Key::ArrowDown => (0., step),
                    Key::ArrowUp => (0., -step),
                    Key::ArrowLeft => (-step, 0.),
                    Key::ArrowRight => (step, 0.),
                    Key::PageUp => (0., -page),
                    Key::PageDown => (0., page),
                    Key::Home => (-self.state.offset_x, -self.state.offset_y),
                    Key::End => (self.state.max_offset_x(), self.state.max_offset_y()),
                    _ => return response,
                };
                if self.scroll_by(x, y, c).consumed_any() {
                    return response.merge(EventResponse::HANDLED_REPAINT);
                }
            }
        }
        response
    }
}

fn find_rect(node: &LayoutNode, id: WidgetId) -> Option<Rect> {
    if node.id == id {
        return Some(node.bounds);
    }
    node.children.iter().find_map(|c| find_rect(c, id))
}
