//! A widget whose layout and drawing are kept until something it shows changes.
//!
//! [`Kept`] is for hosts that own their widgets and lay the whole window out for every frame: a
//! grid of panels in which one panel streams text should not pay for the others.
//! [`Lazy`](super::Lazy) does the same for a declarative [`Tree`](crate::tree::Tree).

use crate::{
    Canvas, Constraints, Event, EventResponse, LayoutNode, Point, Rect, Size, Theme, UiContext,
    Widget, WidgetId,
    accessibility::AccessAction,
    input::marks::{self, Marks},
    scene::SceneFragment,
    tree::reuse::{self, MismatchKind, ReuseMismatch},
};
use std::cell::RefCell;

/// Keeps the layout and the drawing of `W` from one frame to the next.
///
/// Both are used again while all of this holds, and made anew otherwise:
///
/// * its rectangle, theme, scale, compact mode, focus, fonts and language are the same;
/// * no event reached it, except ticks and pointer moves it left alone;
/// * it is not animating ([`Widget::wants_tick`]), and was not in the frame before;
/// * nobody called [`Self::invalidate`] or [`Self::edit`];
/// * the [revision](Self::set_revision) is the same.
///
/// The last point is the caller's part. A widget that reads something from outside, such as a
/// model it shares, a clock or a channel, needs a revision that changes with it. A widget that
/// changes only through events and [`Self::edit`] needs none.
///
/// A widget that only moved is laid out again, because it keeps its rectangle for later clicks,
/// and its drawing is moved.
///
/// Work is counted in [`reuse::stats`]. With [`ReuseMode::verify`](reuse::ReuseMode::verify)
/// everything is made anew as well and compared, and [`reuse::take_mismatches`] names each widget
/// that changed without saying so. Tests that drive a whole screen should end with that.
#[derive(Debug)]
pub struct Kept<W> {
    inner: W,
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
    scale: f32,
    compact: bool,
    focused: Option<WidgetId>,
    focus_visible: bool,
    fonts: u64,
    language: u64,
}

impl Conditions {
    fn of(ctx: &UiContext<'_>) -> Self {
        Self {
            scale: ctx.scale_factor,
            compact: ctx.compact,
            focused: ctx.focused,
            focus_visible: ctx.focus_visible,
            fonts: crate::font::generation(),
            language: crate::locale::revision(),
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
}

#[derive(Debug)]
struct Drawn {
    content: u64,
    origin: Point,
    bars: Option<f32>,
    fragment: SceneFragment,
    marks: Option<Marks>,
}

impl<W: Widget> Kept<W> {
    /// Wraps `inner`. Its first frame is made as usual.
    #[must_use]
    pub fn new(inner: W) -> Self {
        Self {
            inner,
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
    pub fn get(&self) -> &W {
        &self.inner
    }

    /// The widget, to change. The next frame is made anew.
    pub fn edit(&mut self) -> &mut W {
        self.invalidate();
        &mut self.inner
    }

    /// Gives the widget back.
    #[must_use]
    pub fn into_inner(self) -> W {
        self.inner
    }

    /// Whether the kept layout still tells the truth, wherever it stands.
    fn is_current(&self, bounds: Rect, ctx: &UiContext<'_>) -> bool {
        self.laid.as_ref().is_some_and(|kept| {
            kept.revision == self.revision
                && kept.bounds.width == bounds.width
                && kept.bounds.height == bounds.height
                && kept.seen.is(ctx)
        }) && !self.inner.wants_tick()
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
        self.inner.id()
    }

    fn measure(&self, constraints: Constraints, ctx: &UiContext<'_>) -> Size {
        self.inner.measure(constraints, ctx)
    }

    fn layout(&mut self, bounds: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        let mode = reuse::mode();
        let current = mode.enabled && !mode.bypass && self.is_current(bounds, ctx);
        let kept = self.laid.take().filter(|_| current);
        if let Some(kept) = kept {
            if kept.bounds == bounds && !mode.verify {
                reuse::count(|s| s.layouts_reused += 1);
                self.reused = self.reused.saturating_add(1);
                let node = kept.node.clone();
                self.laid = Some(kept);
                return node;
            }
            let node = self.inner.layout(bounds, ctx);
            reuse::count(|s| s.layouts_computed += 1);
            if kept.bounds == bounds {
                reuse::count(|s| s.verified += 1);
                self.reused = self.reused.saturating_add(1);
                if let Some(detail) = reuse::layout_difference(&kept.node, &node) {
                    self.report(MismatchKind::Layout, &node, detail);
                }
            } else if reuse::moved_by(&kept.node, &node).is_none() {
                // It looks different elsewhere, so its drawing cannot be moved there.
                self.content += 1;
            }
            // Something can begin to move while it is laid out.
            if !self.inner.wants_tick() {
                self.laid = Some(Laid {
                    bounds,
                    node: node.clone(),
                    ..kept
                });
            }
            return node;
        }
        self.content += 1;
        self.reused = 0;
        let node = self.inner.layout(bounds, ctx);
        reuse::count(|s| s.layouts_computed += 1);
        if mode.enabled && !self.inner.wants_tick() {
            self.laid = Some(Laid {
                seen: Seen {
                    theme: ctx.theme.clone(),
                    rest: Conditions::of(ctx),
                },
                revision: self.revision,
                bounds,
                node: node.clone(),
            });
        }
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
            reuse::count(|s| s.paints_recorded += 1);
            *self.drawn.borrow_mut() = None;
            self.inner.paint(canvas, ctx);
            return;
        };
        let origin = Point::new(laid.bounds.x, laid.bounds.y);
        let bars = marks::bars();
        let mut slot = self.drawn.borrow_mut();
        let hit = slot.take().filter(|drawn| {
            !mode.bypass
                && drawn.content == self.content
                && drawn.bars == bars
                && canvas.fragment_fits(&drawn.fragment)
        });
        if let Some(drawn) = &hit {
            let delta = Point::new(origin.x - drawn.origin.x, origin.y - drawn.origin.y);
            if !mode.verify && canvas.insert_fragment_translated(&drawn.fragment, delta) {
                if let Some(found) = drawn.marks {
                    marks::report(found.moved(delta));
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
        let start = canvas.begin_group();
        let ((), found) = marks::nested(|| self.inner.paint(canvas, ctx));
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
        }
        *slot = Some(Drawn {
            content: self.content,
            origin,
            bars,
            fragment,
            marks: found,
        });
    }

    fn handle_event(&mut self, event: &Event, ctx: &UiContext<'_>) -> EventResponse {
        let response = self.inner.handle_event(event, ctx);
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
        self.inner.ime_cursor_rect(ctx)
    }

    fn wants_tick(&self) -> bool {
        self.inner.wants_tick()
    }

    fn tick_interval_ms(&self) -> Option<f32> {
        self.inner.tick_interval_ms()
    }

    fn handle_accessibility_action(
        &mut self,
        target: WidgetId,
        action: &AccessAction,
        ctx: &UiContext<'_>,
    ) -> EventResponse {
        let response = self.inner.handle_accessibility_action(target, action, ctx);
        if response != EventResponse::IGNORED {
            self.invalidate();
        }
        response
    }
}
