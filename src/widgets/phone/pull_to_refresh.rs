use super::{Glide, give, taken};
use crate::{
    AccessAction, Animated, Canvas, Constraints, Easing, Event, EventResponse, Key, LayoutNode,
    Pace, ProgressRing, Rect, Size, Theme, UiContext, Widget, WidgetId, WidgetRole,
    platform::{Haptic, haptic},
};

/// A list that loads anew when it is pulled down at its top.
///
/// The content follows the finger, and a ring above it fills. When it is full the device taps, and
/// letting go asks for the refresh: [`Self::take_request`] says so once. The ring turns until the
/// app calls [`Self::set_refreshing`] with `false`. F5 and Cmd or Ctrl with R do the same.
///
/// A pull is out of reach for a person who has the screen read aloud, so an app has the same as a
/// button or in a menu too.
pub struct PullToRefresh<W> {
    /// What scrolls.
    pub child: W,
    ring: ProgressRing,
    glide: Glide,
    /// How far the finger pulled.
    raw: f32,
    /// How far the content moved down.
    shown: Animated<f32>,
    full: bool,
    refreshing: bool,
    asked: bool,
    next: Option<bool>,
    view: Rect,
}

impl<W: Widget> PullToRefresh<W> {
    /// Wraps what scrolls, such as a [`Scrollable`](crate::Scrollable) or a list.
    #[must_use]
    pub fn new(child: W) -> Self {
        Self {
            child,
            ring: ProgressRing::new(Some(0)),
            glide: Glide::default(),
            raw: 0.,
            shown: Animated::new(0., Pace::Slow, Easing::EaseOutCubic),
            full: false,
            refreshing: false,
            asked: false,
            next: None,
            view: Rect::ZERO,
        }
    }
    /// Whether a person asked for new content since the last call.
    pub fn take_request(&mut self) -> bool {
        std::mem::take(&mut self.asked)
    }
    /// Whether the ring turns.
    #[must_use]
    pub fn is_refreshing(&self) -> bool {
        self.refreshing
    }
    /// Shows that content loads, or that it is there. Merge the response into the one of the event
    /// that is handled.
    pub fn set_refreshing(&mut self, refreshing: bool, ctx: &UiContext<'_>) -> EventResponse {
        self.refreshing = refreshing;
        self.full = false;
        self.ring.set_progress((!refreshing).then_some(0));
        if self.glide.mine() {
            return EventResponse::HANDLED_REPAINT;
        }
        let rest = if refreshing { room(ctx) } else { 0. };
        self.shown.set_target(rest, &ctx.theme.motion);
        EventResponse {
            request_tick: self.wants_tick(),
            ..EventResponse::HANDLED_REPAINT
        }
    }
    /// [`Self::set_refreshing`] with the next layout, for an app that reacts after the event and has
    /// no context, as in [`WindowRoot::on_event`](crate::WindowRoot::on_event). Call
    /// [`WindowRoot::request_tick`](crate::WindowRoot::request_tick) too, so that it moves.
    pub fn show_refreshing(&mut self, refreshing: bool) {
        self.next = (refreshing != self.refreshing).then_some(refreshing);
    }
    fn ask(&mut self, ctx: &UiContext<'_>) -> EventResponse {
        self.asked |= !self.refreshing;
        self.set_refreshing(true, ctx)
    }
    fn follow(&mut self, d: f32, ctx: &UiContext<'_>) {
        self.glide.moved(d);
        self.raw += d;
        let h = self.view.height.max(1.);
        self.shown.snap_to((give(self.raw.max(0.) / h) * h).round());
        if self.refreshing {
            return;
        }
        let part = self.shown.value() / enough(ctx);
        if part >= 1. && !self.full {
            haptic(Haptic::Pickup);
        }
        self.full = part >= 1.;
        self.ring
            .set_progress(Some((part * 100.).clamp(0., 100.) as u8));
    }
}

/// The ring turns in a calm theme too: one that stands still looks like a list that hangs.
fn turning(ctx: &UiContext<'_>) -> Theme {
    let mut theme = ctx.theme.clone();
    theme.motion.lively = !theme.motion.reduced;
    theme
}
/// The height the ring takes while content loads.
fn room(ctx: &UiContext<'_>) -> f32 {
    ctx.theme.control_heights.touch + ctx.theme.spacing.s1
}
/// How far to pull until letting go refreshes.
fn enough(ctx: &UiContext<'_>) -> f32 {
    ctx.theme.spacing.s8 * 2.5
}

impl<W: Widget> Widget for PullToRefresh<W> {
    fn id(&self) -> WidgetId {
        self.child.id()
    }
    fn wants_tick(&self) -> bool {
        self.next.is_some()
            || self.shown.active()
            || (self.refreshing && self.ring.wants_tick())
            || self.child.wants_tick()
    }
    fn measure(&self, c: Constraints, ctx: &UiContext<'_>) -> Size {
        self.child.measure(c, ctx)
    }
    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        self.view = r;
        if let Some(refreshing) = self.next.take() {
            self.set_refreshing(refreshing, ctx);
        }
        let down = self.shown.value().min(r.height);
        let below = Rect::new(r.x, r.y + down, r.width, r.height - down);
        let mut all = vec![self.child.layout(below, ctx)];
        let side = ctx.theme.spacing.s6;
        if down >= side {
            let x = r.center().x - side * 0.5;
            // It comes out from under the edge with the content and stays in the middle of the gap.
            let y = r.y + (down - side) * 0.5;
            let theme = turning(ctx);
            let ctx = UiContext {
                theme: &theme,
                ..*ctx
            };
            all.push(self.ring.layout(Rect::new(x, y, side, side), &ctx));
        }
        LayoutNode::new(self.id(), "PullToRefresh", WidgetRole::Container, r).with_children(all)
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        if self.shown.value() >= ctx.theme.spacing.s6 {
            self.ring.paint(c, ctx);
        }
        self.child.paint(c, ctx);
    }
    fn ime_cursor_rect(&self, ctx: &UiContext<'_>) -> Option<Rect> {
        self.child.ime_cursor_rect(ctx)
    }
    fn handle_accessibility_action(
        &mut self,
        target: WidgetId,
        action: &AccessAction,
        ctx: &UiContext<'_>,
    ) -> EventResponse {
        self.child.handle_accessibility_action(target, action, ctx)
    }
    fn handle_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        if let Some(refreshing) = self.next.take() {
            self.set_refreshing(refreshing, ctx);
        }
        if let Event::Tick { dt_ms } = *e {
            let moved = self.shown.active();
            let more = self.shown.advance(dt_ms, &ctx.theme.motion);
            let mut response = self.child.handle_event(e, ctx);
            if self.refreshing {
                let theme = turning(ctx);
                let ctx = UiContext {
                    theme: &theme,
                    ..*ctx
                };
                response = response.merge(self.ring.handle_event(e, &ctx));
            }
            response.needs_repaint |= moved;
            response.request_tick |= more;
            return response;
        }
        let mut response = self.input(e, ctx);
        // The host replaces the request for frames with every event.
        response.request_tick |= self.shown.active() || self.refreshing && self.ring.wants_tick();
        response
    }
}
impl<W: Widget> PullToRefresh<W> {
    fn input(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        match *e {
            Event::ScrollPhase { pos, .. } => {
                let mine = self.glide.mine() || self.glide.tail();
                if !mine && !self.view.contains_half_open(pos) {
                    return EventResponse::IGNORED;
                }
                // A finger holds on to what still moves.
                let held = self.shown.active();
                let h = self.view.height.max(1.);
                self.raw = taken(self.shown.value() / h) * h;
                if self.glide.phase(e, held).is_some() {
                    return if self.full {
                        self.ask(ctx)
                    } else {
                        self.set_refreshing(self.refreshing, ctx)
                    };
                }
                if held && self.glide.mine() {
                    self.shown.snap_to(self.shown.value());
                }
                if mine {
                    return EventResponse::IGNORED;
                }
                self.child.handle_event(e, ctx)
            }
            Event::Scroll {
                pos,
                delta_x,
                delta_y,
                modifiers,
            } => {
                if self.glide.tail() {
                    return EventResponse {
                        handled: true,
                        ..EventResponse::IGNORED
                    };
                }
                if self.glide.mine() {
                    self.follow(-delta_y, ctx);
                    if self.raw >= 0. {
                        return EventResponse::HANDLED_REPAINT;
                    }
                    // Pushed back up: the rest of the way scrolls again.
                    let rest = Event::Scroll {
                        pos,
                        delta_x: 0.,
                        delta_y: -self.raw,
                        modifiers,
                    };
                    self.raw = 0.;
                    self.glide.reopen();
                    return self
                        .child
                        .handle_event(&rest, ctx)
                        .merge(EventResponse::HANDLED_REPAINT);
                }
                let response = self.child.handle_event(e, ctx);
                let pull = delta_y < 0. && delta_y.abs() > delta_x.abs();
                if self.glide.open() && !response.handled && pull {
                    self.glide.take();
                    self.follow(-delta_y, ctx);
                    return EventResponse::HANDLED_REPAINT;
                }
                response
            }
            _ => {
                let response = self.child.handle_event(e, ctx);
                if response.handled {
                    return response;
                }
                match e {
                    Event::KeyDown { key, .. } if key.function_number() == Some(5) => self.ask(ctx),
                    Event::KeyDown {
                        key: Key::Character('r'),
                        modifiers,
                        ..
                    } if (modifiers.ctrl || modifiers.meta)
                        && !modifiers.shift
                        && !modifiers.alt =>
                    {
                        self.ask(ctx)
                    }
                    _ => response,
                }
            }
        }
    }
}
