use super::{Glide, give};
use crate::{
    AccessAction, Animated, Canvas, ClipPolicy, Color, Constraints, Easing, Event, EventResponse,
    FontWeight, IconName, LayoutNode, MouseButton, OverlapPolicy, Pace, Point, Rect, Size, Theme,
    UiContext, Widget, WidgetId, WidgetRole, font,
    platform::{Haptic, haptic},
    widgets::{icon::symbol, line_label},
};
use std::cell::Cell;

/// What an action of a row does to it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SwipeTone {
    /// It can be undone, or leaves the row where it is.
    #[default]
    Neutral,
    /// It takes something away.
    Danger,
}

/// The side of a row its actions are on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SwipeSide {
    /// They come out on the left, when the row is swiped to the right.
    Leading,
    /// They come out on the right, when the row is swiped to the left.
    Trailing,
}

/// An action that stands behind a row.
#[derive(Clone, Debug)]
pub struct SwipeAction {
    id: WidgetId,
    label: String,
    icon: Option<IconName>,
    tone: SwipeTone,
}
impl SwipeAction {
    /// Creates a neutral action.
    #[must_use]
    pub fn new(label: impl Into<String>) -> Self {
        Self {
            id: WidgetId::next(),
            label: label.into(),
            icon: None,
            tone: SwipeTone::Neutral,
        }
    }
    /// Adds a symbol over the label.
    #[must_use]
    pub fn with_icon(mut self, icon: IconName) -> Self {
        self.icon = Some(icon);
        self
    }
    /// Says what the action does to the row.
    #[must_use]
    pub fn with_tone(mut self, tone: SwipeTone) -> Self {
        self.tone = tone;
        self
    }
    fn width(&self, t: &Theme) -> f32 {
        let text = font::measure_text(&self.label, t.type_scale.label, FontWeight::Medium).width;
        (text + 2. * t.spacing.s3).max(t.spacing.s8 * 2.25).ceil()
    }
    fn colors(&self, t: &Theme, down: bool) -> (Color, Color) {
        let p = &t.palette;
        let bg = match self.tone {
            SwipeTone::Neutral => p.surface_sunken.mix(p.text, 0.14),
            SwipeTone::Danger => p.danger,
        };
        let bg = if down { bg.mix(p.text, 0.12) } else { bg };
        let ink = [p.text, p.bg]
            .into_iter()
            .max_by(|a, b| a.contrast_ratio(bg).total_cmp(&b.contrast_ratio(bg)));
        (bg, ink.unwrap_or(p.text))
    }
}

thread_local! {
    /// Only one row stands open.
    static OPEN: Cell<Option<WidgetId>> = const { Cell::new(None) };
}

/// A row that a finger, or two on a trackpad, swipes aside to get at its actions.
///
/// Letting go past half of the actions leaves them open. Swiping on takes the outer action at once,
/// with a tap of the device when it is far enough. Everything here has to be in a menu or behind the
/// row too, since neither a mouse nor a person who has the screen read aloud swipes.
pub struct SwipeActions<W> {
    /// The row.
    pub child: W,
    key: WidgetId,
    leading: Vec<SwipeAction>,
    trailing: Vec<SwipeAction>,
    full: bool,
    glide: Glide,
    raw: f32,
    /// How far the row is moved, to the left when negative.
    at: Animated<f32>,
    armed: bool,
    down: Option<(SwipeSide, usize)>,
    /// A press on the open row, which only closes it.
    closing: bool,
    done: Option<(SwipeSide, usize)>,
    bounds: Rect,
}

impl<W> Drop for SwipeActions<W> {
    fn drop(&mut self) {
        if OPEN.get() == Some(self.key) {
            OPEN.set(None);
        }
    }
}

impl<W: Widget> SwipeActions<W> {
    /// Wraps a row.
    #[must_use]
    pub fn new(child: W) -> Self {
        Self {
            child,
            key: WidgetId::next(),
            leading: vec![],
            trailing: vec![],
            full: true,
            glide: Glide::default(),
            raw: 0.,
            at: Animated::new(0., Pace::Slow, Easing::EaseOutCubic),
            armed: false,
            down: None,
            closing: false,
            done: None,
            bounds: Rect::ZERO,
        }
    }
    /// Sets the actions of a side, the outer one first.
    #[must_use]
    pub fn with_actions(
        mut self,
        side: SwipeSide,
        actions: impl IntoIterator<Item = SwipeAction>,
    ) -> Self {
        let all = actions.into_iter().collect();
        match side {
            SwipeSide::Leading => self.leading = all,
            SwipeSide::Trailing => self.trailing = all,
        }
        self
    }
    /// Whether swiping on takes the outer action. It does unless switched off.
    #[must_use]
    pub fn with_full_swipe(mut self, full: bool) -> Self {
        self.full = full;
        self
    }
    /// The action a person took since the last call, counted from the outer one.
    pub fn take_action(&mut self) -> Option<(SwipeSide, usize)> {
        self.done.take()
    }
    /// The side whose actions stand open.
    #[must_use]
    pub fn open_side(&self) -> Option<SwipeSide> {
        self.side()
    }
    /// Covers the actions again.
    pub fn close(&mut self, ctx: &UiContext<'_>) -> EventResponse {
        self.slide(0., ctx)
    }
    /// Opens the actions of a side, such as from a menu entry.
    pub fn open(&mut self, side: SwipeSide, ctx: &UiContext<'_>) -> EventResponse {
        let width = self.room(side, ctx.theme);
        let way = if side == SwipeSide::Leading { 1. } else { -1. };
        self.slide(width * way, ctx)
    }
    fn slide(&mut self, to: f32, ctx: &UiContext<'_>) -> EventResponse {
        self.armed = false;
        if to != 0. {
            OPEN.set(Some(self.key));
        } else {
            self.forget();
        }
        self.at.set_target(to, &ctx.theme.motion);
        EventResponse {
            request_tick: self.at.active(),
            ..EventResponse::HANDLED_REPAINT
        }
    }
    fn forget(&self) {
        if OPEN.get() == Some(self.key) {
            OPEN.set(None);
        }
    }
    fn side(&self) -> Option<SwipeSide> {
        let at = self.at.value();
        if at > 0. {
            Some(SwipeSide::Leading)
        } else {
            (at < 0.).then_some(SwipeSide::Trailing)
        }
    }
    fn actions(&self, side: SwipeSide) -> &[SwipeAction] {
        match side {
            SwipeSide::Leading => &self.leading,
            SwipeSide::Trailing => &self.trailing,
        }
    }
    fn room(&self, side: SwipeSide, t: &Theme) -> f32 {
        self.actions(side).iter().map(|a| a.width(t)).sum()
    }
    fn follow(&mut self, d: f32, ctx: &UiContext<'_>) -> EventResponse {
        self.glide.moved(d);
        self.raw -= d;
        let side = if self.raw > 0. {
            SwipeSide::Leading
        } else {
            SwipeSide::Trailing
        };
        let room = self.room(side, ctx.theme);
        let (way, far) = (self.raw.signum(), self.raw.abs());
        let w = self.bounds.width.max(1.);
        let shown = if room == 0. {
            give(far / w) * w * 0.3
        } else if self.full || far <= room {
            far.min(w)
        } else {
            room + give((far - room) / w) * w
        };
        let armed = self.full && room > 0. && far > (room + w * 0.2).max(w * 0.55);
        if armed != self.armed {
            haptic(Haptic::Pickup);
        }
        self.armed = armed;
        self.at.snap_to(way * shown);
        EventResponse::HANDLED_REPAINT
    }
    fn release(&mut self, thrown: f32, ctx: &UiContext<'_>) -> EventResponse {
        let Some(side) = self.side() else {
            return self.close(ctx);
        };
        if self.armed {
            self.done = Some((side, 0));
            return self.close(ctx);
        }
        let out = if side == SwipeSide::Leading { -1. } else { 1. };
        let room = self.room(side, ctx.theme);
        let open = if thrown == 0. {
            self.at.value().abs() > room * 0.5
        } else {
            thrown == out
        };
        if open && room > 0. {
            self.open(side, ctx)
        } else {
            self.close(ctx)
        }
    }
    /// Where the actions show, from the outer one inwards.
    fn places(&self, t: &Theme) -> Vec<Rect> {
        let Some(side) = self.side() else {
            return vec![];
        };
        let (b, shown) = (self.bounds, self.at.value().abs());
        let all = self.actions(side);
        let room = self.room(side, t).max(1.);
        let mut from = 0.;
        let part = |i: usize, a: &SwipeAction| {
            if self.armed {
                if i == 0 { shown } else { 0. }
            } else {
                a.width(t) / room * shown
            }
        };
        let place = |(i, a): (usize, &SwipeAction)| {
            let w = part(i, a);
            let x = match side {
                SwipeSide::Leading => b.x + from,
                SwipeSide::Trailing => b.right() - from - w,
            };
            from += w;
            Rect::new(x, b.y, w, b.height)
        };
        all.iter().enumerate().map(place).collect()
    }
    fn action_at(&self, p: Point, t: &Theme) -> Option<(SwipeSide, usize)> {
        let side = self.side()?;
        let places = self.places(t);
        let i = places.iter().position(|r| r.contains_half_open(p))?;
        Some((side, i))
    }
    fn input(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        match *e {
            Event::ScrollPhase { pos, .. } => {
                let mine = self.glide.mine() || self.glide.tail();
                if !mine && !self.bounds.contains_half_open(pos) {
                    return EventResponse::IGNORED;
                }
                if let Some(thrown) = self.glide.phase(e, false) {
                    return self.release(thrown, ctx);
                }
                if mine {
                    return EventResponse::IGNORED;
                }
                return self.child.handle_event(e, ctx);
            }
            Event::Scroll {
                pos,
                delta_x,
                delta_y,
                ..
            } => {
                if self.glide.mine() {
                    return self.follow(delta_x, ctx);
                }
                if self.glide.tail() {
                    return EventResponse {
                        handled: true,
                        ..EventResponse::IGNORED
                    };
                }
                if !self.bounds.contains_half_open(pos) {
                    return EventResponse::IGNORED;
                }
                let response = self.child.handle_event(e, ctx);
                if !self.glide.open() {
                    return response;
                }
                let any = !self.leading.is_empty() || !self.trailing.is_empty();
                if response.handled || delta_y.abs() > delta_x.abs() {
                    self.glide.leave_inside();
                    if self.side().is_some() {
                        return self.close(ctx).merge(EventResponse {
                            handled: response.handled,
                            ..response
                        });
                    }
                } else if delta_x != 0. && any {
                    self.glide.take();
                    self.raw = self.at.value();
                    return self.follow(delta_x, ctx);
                }
                return response;
            }
            Event::PointerDown {
                pos,
                button: MouseButton::Left,
                ..
            } if self.side().is_some() => {
                self.down = self.action_at(pos, ctx.theme);
                self.closing = self.down.is_none();
                return EventResponse::HANDLED_REPAINT;
            }
            // While another row stands open, a tap on this one only closes that.
            Event::PointerDown { pos, .. }
                if OPEN.get().is_some_and(|key| key != self.key)
                    && self.bounds.contains_half_open(pos) =>
            {
                OPEN.set(None);
                self.closing = true;
                return EventResponse {
                    request_tick: true,
                    ..EventResponse::HANDLED_REPAINT
                };
            }
            Event::FocusLost if self.side().is_some() => {
                let lost = self.child.handle_event(e, ctx);
                return self.close(ctx).merge(lost);
            }
            Event::PointerMove(_) if self.down.is_some() || self.closing => {
                return EventResponse {
                    handled: true,
                    ..EventResponse::IGNORED
                };
            }
            Event::PointerUp { pos, .. } if self.down.is_some() || self.closing => {
                let down = self.down.take();
                self.closing = false;
                if down.is_some() && self.action_at(pos, ctx.theme) == down {
                    self.done = down;
                } else if down.is_some() {
                    return EventResponse::HANDLED_REPAINT;
                }
                return self.close(ctx);
            }
            _ => {}
        }
        self.child.handle_event(e, ctx)
    }
}

impl<W: Widget> Widget for SwipeActions<W> {
    fn id(&self) -> WidgetId {
        self.child.id()
    }
    fn wants_tick(&self) -> bool {
        self.at.active() || self.child.wants_tick()
    }
    fn fills_width(&self) -> bool {
        self.child.fills_width()
    }
    fn measure(&self, c: Constraints, ctx: &UiContext<'_>) -> Size {
        self.child.measure(c, ctx)
    }
    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        self.bounds = r;
        if self.side().is_some() && OPEN.get() != Some(self.key) && !self.glide.mine() {
            self.at.set_target(0., &ctx.theme.motion);
        }
        let at = self.at.value();
        let row = Rect::new(r.x + at, r.y, r.width, r.height);
        let mut node = LayoutNode::new(self.id(), "SwipeActions", WidgetRole::Container, r)
            .with_children(vec![self.child.layout(row, ctx)]);
        let Some(side) = self.side() else {
            return node;
        };
        node = node
            .with_clip_policy(ClipPolicy::ScrollViewport)
            .with_overlap_policy(OverlapPolicy::AllowIntentional);
        for (action, place) in self.actions(side).iter().zip(self.places(ctx.theme)) {
            let (bg, ink) = action.colors(ctx.theme, false);
            node.children.push(
                LayoutNode::new(action.id, &action.label, WidgetRole::Control, place)
                    .with_contrast(ink, bg, false),
            );
        }
        node
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let Some(side) = self.side() else {
            self.child.paint(c, ctx);
            return;
        };
        c.push_clip(self.bounds);
        self.child.paint(c, ctx);
        let t = ctx.theme;
        let places = self.places(t);
        for (i, (action, place)) in self.actions(side).iter().zip(places).enumerate() {
            let (bg, ink) = action.colors(t, self.down == Some((side, i)));
            c.fill_rect(place, bg);
            if i > 0 {
                let x = match side {
                    SwipeSide::Leading => place.x,
                    SwipeSide::Trailing => place.right() - t.border_width(),
                };
                let line = Rect::new(x, place.y, t.border_width(), place.height);
                c.fill_rect(line, t.palette.border);
            }
            // The words keep their size and come out from under the row.
            let w = if self.armed {
                place.width
            } else {
                action.width(t)
            };
            let x = match side {
                SwipeSide::Leading => place.right() - w,
                SwipeSide::Trailing => place.x,
            };
            let line = font::line_height(t.type_scale.label);
            let side = t.spacing.s5;
            let tall = action.icon.is_some() && place.height >= line + side + t.spacing.s3;
            let used = if tall {
                line + side + t.spacing.s1
            } else {
                line
            };
            let mut y = place.center().y - used * 0.5;
            c.push_clip(place);
            if let Some(icon) = action.icon.filter(|_| tall) {
                let at = Rect::new(x + (w - side) * 0.5, y, side, side);
                symbol(c, at, icon, ink, ctx);
                y += side + t.spacing.s1;
            }
            let text = Rect::new(x, y, w, line);
            let size = t.type_scale.label;
            line_label(c, text, &action.label, size, FontWeight::Medium, ink, true);
            c.pop_clip();
        }
        c.pop_clip();
    }
    fn ime_cursor_rect(&self, ctx: &UiContext<'_>) -> Option<Rect> {
        self.child.ime_cursor_rect(ctx)
    }
    fn handle_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        if let Event::Tick { dt_ms } = *e {
            let moved = self.at.active();
            let more = self.at.advance(dt_ms, &ctx.theme.motion);
            let mut response = self.child.handle_event(e, ctx);
            response.needs_repaint |= moved;
            response.request_tick |= more;
            return response;
        }
        let mut response = self.input(e, ctx);
        // The host replaces the request for frames with every event.
        response.request_tick |= self.at.active();
        response
    }
    fn handle_accessibility_action(
        &mut self,
        target: WidgetId,
        action: &AccessAction,
        ctx: &UiContext<'_>,
    ) -> EventResponse {
        if let Some(side) = self.side() {
            let found = self.actions(side).iter().position(|a| a.id == target);
            if let (Some(i), AccessAction::Press) = (found, action) {
                self.done = Some((side, i));
                return self.close(ctx);
            }
        }
        let response = self.child.handle_accessibility_action(target, action, ctx);
        let wants = target == self.id() && *action == AccessAction::ShowMenu;
        if wants && !response.handled && !self.trailing.is_empty() {
            return self.open(SwipeSide::Trailing, ctx);
        }
        response
    }
}
