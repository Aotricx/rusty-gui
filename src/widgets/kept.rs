//! A widget whose layout and drawing are kept until something it shows changes.
//!
//! [`Kept`] is for hosts that own their widgets and lay the whole window out for every frame: a
//! grid of panels in which one panel streams text should not pay for the others.
//! [`Lazy`](super::Lazy) does the same for a declarative [`Tree`](crate::tree::Tree).

use crate::{
    Canvas, Constraints, Event, EventResponse, LayoutNode, Point, Rect, Size, Theme, UiContext,
    Widget, WidgetId,
    accessibility::AccessAction,
    input::{
        marks::{self, Marks},
        ring,
    },
    scene::SceneFragment,
    tree::reuse::{self, MismatchKind, ReuseMismatch, ReuseMode, Surroundings},
};
use std::cell::{Cell, Ref, RefCell};

/// Keeps the layout and the drawing of `W` from one frame to the next.
///
/// Both are used again while all of this holds, and made anew otherwise:
///
/// * its size, visible part, theme, scale, compact mode, focus, fonts, language and what a
///   phone draws over the window are the same;
/// * it has no open overlay, whose place also depends on the window;
/// * no event reached it, except ticks and pointer moves it left alone;
/// * it is not animating ([`Widget::wants_tick`]), and was not in the frame before;
/// * nobody called [`Self::invalidate`] or [`Self::edit`];
/// * the [revision](Self::set_revision) is the same.
///
/// The last point is the caller's part. A widget that reads something from outside, such as a
/// model it shares, a clock or a channel, needs a revision that changes with it. A widget that
/// changes only through events and [`Self::edit`] needs none.
///
/// Of a widget that only moved, as in a list that scrolls, the layout and the drawing are moved.
/// It hears of its new place before the next event it has to act on.
///
/// Work is counted in [`reuse::stats`]. With [`ReuseMode::verify`](reuse::ReuseMode::verify)
/// everything is made anew as well and compared, and [`reuse::take_mismatches`] names each widget
/// that changed without saying so, for as long as it does not. Tests that drive a whole screen
/// should end with that.
#[derive(Debug)]
pub struct Kept<W> {
    inner: RefCell<W>,
    /// Where the kept layout stands while the widget itself still knows an earlier place.
    unplaced: Cell<Option<Rect>>,
    revision: u64,
    /// Changes with everything but the place, so that a drawing can be matched to a layout.
    content: u64,
    reused: u32,
    laid: Option<Laid>,
    drawn: RefCell<Option<Drawn>>,
}

/// What a layout or drawing was made for, besides the widget itself.
#[derive(Debug, Clone, PartialEq)]
struct Seen {
    theme: Theme,
    rest: Conditions,
}

/// The part of [`Seen`] that costs nothing to collect.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Conditions {
    around: Surroundings,
    focused: Option<WidgetId>,
    focus_visible: bool,
}

impl Conditions {
    fn of(ctx: &UiContext<'_>) -> Self {
        Self {
            around: Surroundings::of(ctx),
            focused: ctx.focused,
            focus_visible: ctx.focus_visible,
        }
    }
}

impl Seen {
    fn is(&self, ctx: &UiContext<'_>) -> bool {
        self.rest == Conditions::of(ctx) && self.theme == *ctx.theme
    }
}

#[derive(Debug)]
struct Laid {
    seen: Seen,
    revision: u64,
    bounds: Rect,
    node: LayoutNode,
    visible: Rect,
    /// How much of its lower end the system draws over, which also changes with its place.
    covered: f32,
}

// Visibility is a layout input. A scroll area can change it without moving its
// child, and a panel can move under a stationary clip. Compare in panel space.
fn visible_part(bounds: Rect) -> Rect {
    let area = crate::overlay::visible_area().unwrap_or(bounds);
    match bounds.intersection(&area) {
        Some(r) => Rect::new(r.x - bounds.x, r.y - bounds.y, r.width, r.height),
        None => Rect::ZERO,
    }
}

#[derive(Debug)]
struct Drawn {
    content: u64,
    origin: Point,
    bars: Option<f32>,
    fragment: SceneFragment,
    marks: Option<Marks>,
    ring: Option<Rect>,
    /// Nothing was cut off, so that no part of it is missing elsewhere.
    whole: bool,
}

impl<W: Widget> Kept<W> {
    /// Wraps `inner`. Its first frame is made as usual.
    #[must_use]
    pub fn new(inner: W) -> Self {
        Self {
            inner: RefCell::new(inner),
            unplaced: Cell::new(None),
            revision: 0,
            content: 0,
            reused: 0,
            laid: None,
            drawn: RefCell::new(None),
        }
    }

    /// Says which state of the outside world the widget shows from now on. Another number than
    /// before makes the next frame anew. Combine several with a hash or a counter.
    pub fn set_revision(&mut self, revision: u64) {
        self.revision = revision;
    }

    /// The number last given to [`Self::set_revision`].
    #[must_use]
    pub fn revision(&self) -> u64 {
        self.revision
    }

    /// Makes the next frame anew.
    pub fn invalidate(&mut self) {
        self.laid = None;
    }

    /// How many layouts in a row were taken from the kept one. A host that cannot name everything
    /// a widget reads may invalidate the oldest now and then.
    #[must_use]
    pub fn times_reused(&self) -> u32 {
        self.reused
    }

    /// The widget, to look at.
    #[must_use]
    pub fn get(&self) -> Ref<'_, W> {
        self.inner.borrow()
    }

    /// The widget, to change. The next frame is made anew.
    pub fn edit(&mut self) -> &mut W {
        self.invalidate();
        self.inner.get_mut()
    }

    /// Gives the widget back.
    #[must_use]
    pub fn into_inner(self) -> W {
        self.inner.into_inner()
    }

    /// Tells the widget where it stands, if it moved without hearing of it.
    fn place(&self, ctx: &UiContext<'_>) {
        if let Some(bounds) = self.unplaced.take() {
            self.inner.borrow_mut().layout(bounds, ctx);
        }
    }

    /// How far the kept drawing has to move to stand at `bounds`, if it can. A step of whole
    /// pixels keeps everything that a layout rounds.
    fn step(&self, bounds: Rect) -> Option<Point> {
        let drawn = self.drawn.borrow();
        let drawn = drawn.as_ref().filter(|d| d.content == self.content)?;
        let step = Point::new(bounds.x - drawn.origin.x, bounds.y - drawn.origin.y);
        (drawn.whole && step.x.fract() == 0. && step.y.fract() == 0.).then_some(step)
    }

    /// Whether the kept layout still tells the truth, wherever it stands.
    fn is_current(&self, bounds: Rect, ctx: &UiContext<'_>) -> bool {
        self.laid.as_ref().is_some_and(|kept| {
            kept.revision == self.revision
                && kept.bounds.width == bounds.width
                && kept.bounds.height == bounds.height
                && kept.visible == visible_part(bounds)
                && kept.covered == crate::overlay::covered_below(bounds)
                && kept.seen.is(ctx)
        }) && !self.inner.borrow().wants_tick()
    }

    /// Lays the widget out and keeps that, unless it is moving.
    fn lay(&mut self, bounds: Rect, ctx: &UiContext<'_>, mode: ReuseMode) -> LayoutNode {
        self.content += 1;
        self.reused = 0;
        self.unplaced.set(None);
        let inner = self.inner.get_mut();
        let node = inner.layout(bounds, ctx);
        reuse::count(|s| s.layouts_computed += 1);
        // A menu may need to flip even when the trigger stayed put. Its layer also
        // needs the actual hit rectangles after a move, not a translated picture.
        if mode.enabled && !inner.wants_tick() && !node.has_overlay(false) {
            self.laid = Some(Laid {
                seen: Seen {
                    theme: ctx.theme.clone(),
                    rest: Conditions::of(ctx),
                },
                revision: self.revision,
                bounds,
                node: node.clone(),
                visible: visible_part(bounds),
                covered: crate::overlay::covered_below(bounds),
            });
        }
        node
    }

    fn report(&self, kind: MismatchKind, node: &LayoutNode, detail: String) {
        reuse::report_mismatch(ReuseMismatch {
            id: node.id,
            label: node.label.clone(),
            kind,
            detail,
        });
    }
}

impl<W: Widget> Widget for Kept<W> {
    fn id(&self) -> WidgetId {
        self.inner.borrow().id()
    }

    fn measure(&self, constraints: Constraints, ctx: &UiContext<'_>) -> Size {
        self.inner.borrow().measure(constraints, ctx)
    }

    fn layout(&mut self, bounds: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        let mode = reuse::mode();
        let current = mode.enabled && !mode.bypass && self.is_current(bounds, ctx);
        let Some(mut kept) = self.laid.take().filter(|_| current) else {
            return self.lay(bounds, ctx, mode);
        };
        let stays = kept.bounds == bounds;
        if !stays && self.step(bounds).is_none() {
            // The drawing cannot follow. Fractions can also change what is rounded.
            let node = self.lay(bounds, ctx, mode);
            return node;
        }
        if !stays {
            let step = Point::new(bounds.x - kept.bounds.x, bounds.y - kept.bounds.y);
            shift(&mut kept.node, step);
            kept.bounds = bounds;
            self.unplaced.set(Some(bounds));
        }
        self.reused = self.reused.saturating_add(1);
        reuse::count(|s| s.layouts_reused += 1);
        let node = kept.node.clone();
        if mode.verify {
            self.unplaced.set(None);
            let fresh = self.inner.get_mut().layout(bounds, ctx);
            reuse::count(|s| s.verified += 1);
            if let Some(detail) = reuse::layout_difference(&node, &fresh) {
                self.report(MismatchKind::Layout, &fresh, detail);
            }
            // What is kept stays as it is, so that a difference is named until the widget says so.
            if !self.inner.get_mut().wants_tick() {
                self.laid = Some(kept);
            }
            return fresh;
        }
        self.laid = Some(kept);
        node
    }

    fn paint(&self, canvas: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let mode = reuse::mode();
        // Without a kept layout something is moving, or an event came after the layout.
        let laid = self
            .laid
            .as_ref()
            .filter(|laid| mode.enabled && laid.revision == self.revision && laid.seen.is(ctx));
        let Some(laid) = laid else {
            if ring::asking() {
                self.place(ctx);
                self.inner.borrow().paint(canvas, ctx);
                return;
            }
            reuse::count(|s| s.paints_recorded += 1);
            *self.drawn.borrow_mut() = None;
            self.place(ctx);
            self.inner.borrow().paint(canvas, ctx);
            return;
        };
        let origin = Point::new(laid.bounds.x, laid.bounds.y);
        let bars = marks::bars();
        let mut slot = self.drawn.borrow_mut();
        let hit = slot.take().filter(|drawn| {
            !mode.bypass
                && drawn.content == self.content
                && drawn.bars == bars
                && (drawn.whole || drawn.origin == origin)
                && canvas.fragment_fits(&drawn.fragment)
        });
        if let Some(drawn) = &hit {
            let delta = Point::new(origin.x - drawn.origin.x, origin.y - drawn.origin.y);
            if !mode.verify && canvas.insert_fragment_translated(&drawn.fragment, delta) {
                if let Some(found) = drawn.marks {
                    marks::report(found.moved(delta));
                }
                if let Some(drawn) = drawn.ring {
                    ring::note(moved(drawn, delta));
                }
                reuse::count(|s| {
                    s.paints_reused += 1;
                    s.commands_reused += drawn.fragment.len() as u64;
                    s.paints_moved += u64::from(delta != Point::ZERO);
                });
                // The first place stays the origin, so that small moves do not add up.
                *slot = hit;
                return;
            }
        }
        self.place(ctx);
        let whole = canvas.current_clip().intersection(&laid.bounds) == Some(laid.bounds);
        let start = canvas.begin_group();
        let (((), found), ring) =
            ring::nested(|| marks::nested(|| self.inner.borrow().paint(canvas, ctx)));
        reuse::count(|s| s.paints_recorded += 1);
        let Some(fragment) = start.and_then(|start| canvas.end_group(start)) else {
            return;
        };
        if let Some(drawn) = hit.filter(|_| mode.verify) {
            let delta = Point::new(origin.x - drawn.origin.x, origin.y - drawn.origin.y);
            reuse::count(|s| s.verified += 1);
            let difference = drawn
                .fragment
                .moved(delta)
                .and_then(|kept| kept.difference(&fragment));
            if let Some(detail) = difference {
                self.report(MismatchKind::Paint, &laid.node, detail);
            }
            *slot = Some(drawn);
            return;
        }
        *slot = Some(Drawn {
            content: self.content,
            origin,
            bars,
            fragment,
            marks: found,
            ring,
            whole,
        });
    }

    fn handle_event(&mut self, event: &Event, ctx: &UiContext<'_>) -> EventResponse {
        // A tick is about time, not about a place.
        if !matches!(event, Event::Tick { .. }) {
            self.place(ctx);
        }
        let response = self.inner.get_mut().handle_event(event, ctx);
        // These come all the time, so a widget says when they change it. For everything else a
        // frame made for nothing is cheaper than a wrong one.
        let quiet = matches!(event, Event::Tick { .. } | Event::PointerMove(_))
            && !response.needs_repaint
            && !response.request_tick
            && (!response.handled || matches!(event, Event::Tick { .. }));
        if !quiet {
            self.invalidate();
        }
        response
    }

    fn ime_cursor_rect(&self, ctx: &UiContext<'_>) -> Option<Rect> {
        self.place(ctx);
        self.inner.borrow().ime_cursor_rect(ctx)
    }

    fn wants_tick(&self) -> bool {
        self.inner.borrow().wants_tick()
    }

    fn tick_interval_ms(&self) -> Option<f32> {
        self.inner.borrow().tick_interval_ms()
    }

    fn handle_accessibility_action(
        &mut self,
        target: WidgetId,
        action: &AccessAction,
        ctx: &UiContext<'_>,
    ) -> EventResponse {
        self.place(ctx);
        let response = self
            .inner
            .get_mut()
            .handle_accessibility_action(target, action, ctx);
        if response != EventResponse::IGNORED {
            self.invalidate();
        }
        response
    }
}

fn moved(r: Rect, step: Point) -> Rect {
    Rect::new(r.x + step.x, r.y + step.y, r.width, r.height)
}

/// Moves a layout with everything in it.
fn shift(node: &mut LayoutNode, step: Point) {
    for r in std::iter::once(&mut node.bounds).chain(&mut node.content_bounds) {
        *r = moved(*r, step);
    }
    node.children
        .iter_mut()
        .for_each(|child| shift(child, step));
}
