//! A pane at the lower edge that is pulled up over what lies behind it.
use super::*;
use crate::{
    AccessActionKind,
    input::CursorIcon,
    overlay::{covered_below, safe_area, set_safe_area, window_viewport},
    platform::{Haptic, haptic},
    widgets::phone::Glide,
};

/// Where a [`PullUpSheet`] comes to rest.
#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub enum SheetStop {
    /// As many pixels high, enough for a title and the first row.
    Height(f32),
    /// A part of the room, from 0 to 1.
    Part(f32),
    /// All of the room but a strip that shows what lies behind.
    Full,
}
impl SheetStop {
    fn height(self, r: Rect, t: &Theme) -> f32 {
        let most = (r.height - t.spacing.s8).max(0.);
        let h = match self {
            Self::Height(h) => h + covered_below(r),
            Self::Part(k) => r.height * k.clamp(0., 1.),
            Self::Full => most,
        };
        if h.is_finite() {
            h.clamp(0., most)
        } else {
            most
        }
    }
}

/// What a [`PullUpSheet`] says aloud.
#[derive(Clone, Debug)]
pub struct SheetWords {
    /// The grip.
    pub grip: String,
    /// The places it rests at, from low to high. One that is missing is said as a number.
    pub stops: Vec<String>,
}
impl Default for SheetWords {
    fn default() -> Self {
        Self {
            grip: "Height of the pane".into(),
            stops: vec!["Low".into(), "Half open".into(), "Open".into()],
        }
    }
}

/// The line one takes hold of.
struct Grip {
    id: WidgetId,
    bounds: Rect,
    words: SheetWords,
    stop: usize,
    many: usize,
    hovered: bool,
    /// Where it was taken, and where the pointer is.
    held: Option<(f32, f32)>,
    /// How far it went since the parent asked.
    moved: f32,
    let_go: bool,
    travelled: bool,
    step: i32,
}
impl Grip {
    fn spoken(&self) -> String {
        let name = self.words.stops.get(self.stop).cloned();
        name.unwrap_or_else(|| format!("{} of {}", self.stop + 1, self.many))
    }
    fn high(ctx: &UiContext<'_>) -> f32 {
        if ctx.compact {
            ctx.theme.spacing.s6
        } else {
            ctx.theme.control_heights.xs
        }
    }
}
impl Widget for Grip {
    fn id(&self) -> WidgetId {
        self.id
    }
    fn measure(&self, c: Constraints, ctx: &UiContext<'_>) -> Size {
        c.constrain(Size::new(c.max_width, Self::high(ctx)))
    }
    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        self.bounds = r;
        let p = &ctx.theme.palette;
        let least = ctx.control_height();
        // A finger takes it a little above and below the line.
        let hold = Rect::new(r.x, r.bottom() - least, r.width, least);
        LayoutNode::new(self.id, &self.words.grip, WidgetRole::Control, hold)
            .with_grip(hold)
            .with_contrast(p.muted, p.surface, true)
            .with_semantics(
                Semantics::new(AccessRole::Slider)
                    .named(&self.words.grip)
                    .with_actions(&[AccessActionKind::Increment, AccessActionKind::Decrement])
                    .with_value(AccessValue::Number {
                        now: self.stop as f64,
                        min: 0.,
                        max: self.many.saturating_sub(1).max(1) as f64,
                        step: 1.,
                        text: Some(self.spoken()),
                    }),
            )
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let (t, p, s) = (ctx.theme, &ctx.theme.palette, ctx.theme.spacing);
        let o = self.bounds.center();
        let wide = if self.held.is_some() || self.hovered {
            s.s8 * 1.5
        } else {
            s.s8 + s.s1
        };
        let r = Rect::new(o.x - wide * 0.5, o.y - s.s0_5, wide, s.s1);
        let round = CornerRadii::all(s.s0_5);
        let ink = if self.held.is_some() { p.text } else { p.muted };
        c.fill_rounded_rect(r, round, ink);
        if ctx.is_focus_visible(self.id) {
            let (around, round) = (r.inflate(s.s1), CornerRadii::all(s.s1 + s.s0_5));
            c.draw_focus_ring(around, round, t.focus_width, t.focus_offset, p.focus);
        }
    }
    fn handle_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        const DONE: EventResponse = EventResponse::HANDLED_REPAINT;
        match *e {
            Event::PointerDown {
                pos,
                button: MouseButton::Left,
                ..
            } => {
                self.held = Some((pos.y, pos.y));
                self.travelled = false;
                EventResponse {
                    request_focus: true,
                    ..DONE
                }
            }
            Event::PointerMove(pos) => {
                if let Some((from, last)) = self.held {
                    self.moved += last - pos.y;
                    self.travelled |= (pos.y - from).abs() > ctx.theme.spacing.s1;
                    self.held = Some((from, pos.y));
                    return EventResponse {
                        cursor: Some(CursorIcon::ResizeNS),
                        ..DONE
                    };
                }
                let over = pos != Point::new(-1., -1.);
                let changed = over != std::mem::replace(&mut self.hovered, over);
                EventResponse {
                    needs_repaint: changed,
                    cursor: over.then_some(CursorIcon::ResizeNS),
                    ..EventResponse::IGNORED
                }
            }
            Event::PointerUp { .. } if self.held.take().is_some() => {
                if self.travelled {
                    self.let_go = true;
                } else {
                    // A press opens it, and closes it when it is open.
                    self.step = if self.stop + 1 < self.many {
                        1
                    } else {
                        i32::MIN
                    };
                }
                DONE
            }
            Event::FocusLost => {
                self.let_go = self.held.take().is_some();
                EventResponse {
                    needs_repaint: true,
                    ..EventResponse::IGNORED
                }
            }
            Event::KeyDown { key, .. } if ctx.is_focused(self.id) => {
                self.step = match key {
                    Key::ArrowUp | Key::ArrowRight => 1,
                    Key::ArrowDown | Key::ArrowLeft => -1,
                    Key::Home => i32::MIN,
                    Key::End => i32::MAX,
                    Key::Enter | Key::Character(' ') if self.stop + 1 < self.many => 1,
                    Key::Enter | Key::Character(' ') => i32::MIN,
                    _ => return EventResponse::IGNORED,
                };
                DONE
            }
            _ => EventResponse::IGNORED,
        }
    }
}

/// What lies behind knows how much of it is covered.
struct Behind {
    child: Box<dyn Widget>,
    covered: f32,
}
impl Behind {
    fn with<R>(&self, body: impl FnOnce(&Self) -> R) -> R {
        let _back = Self::cover(self.covered);
        body(self)
    }
    fn with_mut<R>(&mut self, body: impl FnOnce(&mut Self) -> R) -> R {
        let _back = Self::cover(self.covered);
        body(self)
    }
    fn cover(covered: f32) -> impl Drop {
        struct Back(Insets);
        impl Drop for Back {
            fn drop(&mut self) {
                set_safe_area(self.0);
            }
        }
        let before = safe_area();
        set_safe_area(Insets {
            bottom: before.bottom.max(covered),
            ..before
        });
        Back(before)
    }
}
impl Widget for Behind {
    fn id(&self) -> WidgetId {
        self.child.id()
    }
    fn measure(&self, c: Constraints, ctx: &UiContext<'_>) -> Size {
        self.child.measure(c, ctx)
    }
    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        self.with_mut(|b| b.child.layout(r, ctx))
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        self.with(|b| b.child.paint(c, ctx));
    }
    fn handle_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        self.with_mut(|b| b.child.handle_event(e, ctx))
    }
    fn wants_tick(&self) -> bool {
        self.child.wants_tick()
    }
    fn tick_interval_ms(&self) -> Option<f32> {
        self.child.tick_interval_ms()
    }
    fn ime_cursor_rect(&self, ctx: &UiContext<'_>) -> Option<Rect> {
        self.child.ime_cursor_rect(ctx)
    }
    fn handle_accessibility_action(
        &mut self,
        id: WidgetId,
        action: &AccessAction,
        ctx: &UiContext<'_>,
    ) -> EventResponse {
        self.with_mut(|b| b.child.handle_accessibility_action(id, action, ctx))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Side {
    Behind,
    Grip,
    Pane,
}

/// A pane that rests at the lower edge of a phone and is pulled up over a map, a player or a
/// picture. On a wide window the same pane stands beside it.
///
/// It stops at places of your choice, and a throw takes it to the next one. While it is not all
/// the way up, scrolling its content pulls it up first. Pulling down at the beginning of the
/// content lowers it again. What lies behind learns how much of it is covered: a scroll area gets
/// room at its end, and a [`MapView`] keeps its middle where it can be seen.
///
/// ```
/// use rusty_gui::{PullUpSheet, SheetStop, prelude::*};
///
/// let page = Scrollable::new(Column::new().push(Text::new("Places near you")));
/// let mut home = PullUpSheet::new(Text::new("A map"), page)
///     .with_stops([SheetStop::Height(120.), SheetStop::Part(0.5), SheetStop::Full]);
/// home.set_stop(1);
/// assert_eq!(home.stop(), 1);
/// ```
pub struct PullUpSheet {
    id: WidgetId,
    behind: Behind,
    grip: Grip,
    pane: Box<dyn Widget>,
    router: Router<Side>,
    stops: Vec<SheetStop>,
    stop: usize,
    /// How high it is now.
    high: Animated<f32>,
    raw: f32,
    glide: Glide,
    trail: f32,
    changed: Option<usize>,
    side_width: f32,
    wide_from: f32,
    beside: bool,
    bounds: Rect,
    sheet: Rect,
    heights: Vec<f32>,
    shown: bool,
}
impl PullUpSheet {
    /// `pane` in front of `behind`. Put a [`Scrollable`](crate::Scrollable) into the pane when its
    /// content can be longer.
    #[must_use]
    pub fn new(behind: impl Widget + 'static, pane: impl Widget + 'static) -> Self {
        Self {
            id: WidgetId::next(),
            behind: Behind {
                child: Box::new(behind),
                covered: 0.,
            },
            grip: Grip {
                id: WidgetId::next(),
                bounds: Rect::ZERO,
                words: SheetWords::default(),
                stop: 0,
                many: 3,
                hovered: false,
                held: None,
                moved: 0.,
                let_go: false,
                travelled: false,
                step: 0,
            },
            pane: Box::new(pane),
            router: Router::new(),
            stops: vec![
                SheetStop::Height(120.),
                SheetStop::Part(0.5),
                SheetStop::Full,
            ],
            stop: 0,
            high: Animated::new(0., Pace::Slow, Easing::EaseOutCubic),
            raw: 0.,
            glide: Glide::default(),
            trail: 0.,
            changed: None,
            side_width: 380.,
            wide_from: 800.,
            beside: false,
            bounds: Rect::ZERO,
            sheet: Rect::ZERO,
            heights: Vec::new(),
            shown: false,
        }
    }
    /// Where the pane rests, from low to high. With one place it stays there.
    #[must_use]
    pub fn with_stops(mut self, stops: impl IntoIterator<Item = SheetStop>) -> Self {
        let stops: Vec<_> = stops.into_iter().collect();
        if !stops.is_empty() {
            self.stops = stops;
        }
        self.stop = self.stop.min(self.stops.len() - 1);
        self
    }
    /// Where the pane is at first.
    #[must_use]
    pub fn with_stop(mut self, stop: usize) -> Self {
        self.set_stop(stop);
        self
    }
    /// The width of the pane beside, and from which width of the whole it stands there. Infinity
    /// keeps it at the lower edge always.
    #[must_use]
    pub fn with_side(mut self, width: f32, from: f32) -> Self {
        (self.side_width, self.wide_from) = (width.max(0.), from.max(0.));
        self
    }
    /// The words in another language.
    #[must_use]
    pub fn with_words(mut self, words: SheetWords) -> Self {
        self.grip.words = words;
        self
    }
    /// Where the pane rests, or is on the way to.
    #[must_use]
    pub fn stop(&self) -> usize {
        self.stop
    }
    /// Whether the pane stands beside, because there is room.
    #[must_use]
    pub fn is_beside(&self) -> bool {
        self.beside
    }
    /// Sends the pane to a place. Ask for a frame afterwards, so that it moves.
    pub fn set_stop(&mut self, stop: usize) {
        self.stop = stop.min(self.stops.len() - 1);
    }
    /// The place a person pulled it to since the last call.
    pub fn take_change(&mut self) -> Option<usize> {
        self.changed.take()
    }
    fn aim(&self) -> f32 {
        self.heights.get(self.stop).copied().unwrap_or(0.)
    }
    fn go(&mut self, stop: usize) {
        let stop = stop.min(self.stops.len() - 1);
        if stop != self.stop {
            self.stop = stop;
            self.changed = Some(stop);
            haptic(Haptic::Selection);
        }
        self.raw = self.high.value();
    }
    /// Follows a finger. Returns what is left when it is all the way up.
    fn follow(&mut self, by: f32) -> f32 {
        let (low, top) = (
            self.heights.first().copied().unwrap_or(0.),
            self.heights.last().copied().unwrap_or(0.),
        );
        self.raw += by;
        let rest = (self.raw - top).max(0.);
        self.raw = self.raw.min(top);
        // Below the lowest place it gives way a little.
        let shown = if self.raw < low {
            low + (self.raw - low) * 0.25
        } else {
            self.raw
        };
        self.high.snap_to(shown.max(low * 0.6));
        self.trail = self.trail * 0.4 + by * 0.6;
        rest
    }
    /// Lets go: to the nearest place, or the next one in the direction it was thrown.
    fn release(&mut self, thrown: f32) {
        let now = self.high.value();
        let all = self.heights.iter().enumerate();
        let near = |h: f32| (h - now).abs();
        let to = if thrown > 0. {
            all.clone().find(|(_, h)| **h > now + 1.).map(|x| x.0)
        } else if thrown < 0. {
            all.clone().rev().find(|(_, h)| **h < now - 1.).map(|x| x.0)
        } else {
            None
        };
        let nearest = all.min_by(|a, b| near(*a.1).total_cmp(&near(*b.1)));
        let to = to.or(nearest.map(|x| x.0)).unwrap_or(0);
        self.go(to);
        self.trail = 0.;
    }
    fn is_up(&self) -> bool {
        self.high.value() >= self.heights.last().copied().unwrap_or(0.) - 0.5
    }
    fn route(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        let covers = !self.beside;
        let behind = self.behind_rect();
        let grip = Rect {
            y: self.sheet.y,
            height: Grip::high(ctx),
            ..self.sheet
        };
        let pulled = covers && self.stops.len() > 1;
        let mut items = vec![
            RouteItem::nested(Side::Behind, behind, &mut self.behind),
            RouteItem::nested(Side::Pane, self.sheet, &mut *self.pane),
        ];
        if pulled {
            // The keyboard comes to the grip before it comes to the pane.
            let hold = reach(grip, if ctx.compact { 44. } else { 0. });
            let hold = Rect {
                y: grip.bottom() - hold.height,
                ..hold
            };
            items.insert(1, RouteItem::leaf(Side::Grip, hold, &mut self.grip));
            // The part of the hold that reaches into the pane belongs to the grip.
            items.swap(1, 2);
        }
        let response = self.router.route(self.id, &mut items, e, ctx);
        if !pulled {
            return response;
        }
        let by = std::mem::take(&mut self.grip.moved);
        if by != 0. {
            if self.trail == 0. {
                self.raw = self.high.value();
            }
            self.follow(by);
        }
        if std::mem::take(&mut self.grip.let_go) {
            let thrown = if self.trail.abs() > 2. {
                self.trail.signum()
            } else {
                0.
            };
            self.release(thrown);
        }
        match std::mem::take(&mut self.grip.step) {
            0 => {}
            i32::MIN => self.go(0),
            i32::MAX => self.go(self.stops.len() - 1),
            n => self.go(self.stop.saturating_add_signed(n as isize)),
        }
        response
    }
    fn behind_rect(&self) -> Rect {
        if self.beside {
            let x = self.sheet.right();
            Rect::new(
                x,
                self.bounds.y,
                self.bounds.right() - x,
                self.bounds.height,
            )
        } else {
            self.bounds
        }
    }
    fn input(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        if self.beside || self.stops.len() < 2 {
            return self.route(e, ctx);
        }
        match *e {
            Event::ScrollPhase { pos, .. } => {
                let mine = self.glide.mine() || self.glide.tail();
                if !mine && !self.sheet.contains_half_open(pos) {
                    return self.route(e, ctx);
                }
                let held = self.high.active();
                self.raw = self.high.value();
                if let Some(thrown) = self.glide.phase(e, held) {
                    self.release(thrown);
                    return EventResponse::HANDLED_REPAINT;
                }
                if mine {
                    return EventResponse::IGNORED;
                }
                self.route(e, ctx)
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
                    self.glide.moved(delta_y);
                    let rest = self.follow(delta_y);
                    if rest <= 0. {
                        return EventResponse::HANDLED_REPAINT;
                    }
                    // All the way up: the rest of the way scrolls the content.
                    self.glide.reopen();
                    self.stop = self.stops.len() - 1;
                    self.changed = Some(self.stop);
                    let rest = Event::Scroll {
                        pos,
                        delta_x: 0.,
                        delta_y: rest,
                        modifiers,
                    };
                    return self.route(&rest, ctx).merge(EventResponse::HANDLED_REPAINT);
                }
                if !self.sheet.contains_half_open(pos) || !self.glide.open() {
                    return self.route(e, ctx);
                }
                let upright = delta_y.abs() > delta_x.abs();
                if upright && delta_y > 0. && !self.is_up() {
                    self.glide.take();
                    self.follow(delta_y);
                    return EventResponse::HANDLED_REPAINT;
                }
                let response = self.route(e, ctx);
                if response.handled {
                    return response;
                }
                if upright && delta_y < 0. {
                    self.glide.take();
                    self.follow(delta_y);
                    return EventResponse::HANDLED_REPAINT;
                }
                response
            }
            _ => {
                let before = self.router.focused().copied();
                let response = self.route(e, ctx);
                // What gets the keyboard must be seen.
                let now = self.router.focused().copied();
                let key = matches!(e, Event::KeyDown { .. });
                if key && now == Some(Side::Pane) && before != now && self.stop == 0 {
                    self.go(1);
                }
                let escape = matches!(
                    e,
                    Event::KeyDown {
                        key: Key::Escape,
                        ..
                    }
                );
                if escape && !response.handled && self.stop > 0 && now != Some(Side::Behind) {
                    self.go(0);
                    return response.merge(EventResponse::HANDLED_REPAINT);
                }
                response
            }
        }
    }
}
impl Widget for PullUpSheet {
    fn id(&self) -> WidgetId {
        self.id
    }
    fn measure(&self, c: Constraints, ctx: &UiContext<'_>) -> Size {
        let side = ctx.theme.spacing.s8 * 16.;
        let wide = if c.max_width.is_finite() {
            c.max_width
        } else {
            side
        };
        let high = if c.max_height.is_finite() {
            c.max_height
        } else {
            side
        };
        c.constrain(Size::new(wide, high))
    }
    fn fills_width(&self) -> bool {
        true
    }
    fn wants_tick(&self) -> bool {
        let moves = !self.beside
            && !self.glide.mine()
            && self.grip.held.is_none()
            && self.high.value() != self.aim();
        moves || self.behind.wants_tick() || self.pane.wants_tick()
    }
    fn tick_interval_ms(&self) -> Option<f32> {
        let moves = !self.beside && self.high.value() != self.aim();
        let own = |w: &dyn Widget| w.wants_tick().then(|| w.tick_interval_ms().unwrap_or(0.));
        let all = [own(&self.behind), own(&*self.pane), moves.then_some(0.)];
        let least = all.into_iter().flatten().fold(f32::INFINITY, f32::min);
        (least > 0. && least.is_finite()).then_some(least)
    }
    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        let t = ctx.theme;
        self.bounds = r;
        self.beside = r.width >= self.wide_from;
        let mut order: Vec<_> = self.stops.iter().map(|s| s.height(r, t)).collect();
        order.sort_by(f32::total_cmp);
        self.heights = order;
        let first = !std::mem::replace(&mut self.shown, true);
        let still = first || t.motion.reduced && !self.glide.mine();
        if still && self.grip.held.is_none() {
            self.high.snap_to(self.aim());
        }
        (self.grip.stop, self.grip.many) = (self.stop, self.stops.len());
        let mut children = Vec::new();
        if self.beside {
            let wide = self.side_width.min(r.width * 0.5);
            self.sheet = Rect::new(r.x, r.y, wide, r.height);
            self.behind.covered = 0.;
        } else {
            let high = self.high.value().round();
            self.sheet = Rect::new(r.x, r.bottom() - high, r.width, high);
            let below = window_viewport().map_or(0., |w| (w.bottom() - r.bottom()).max(0.));
            self.behind.covered = high + below;
        }
        let behind = self.behind_rect();
        let behind_ctx = self
            .router
            .child_ctx(self.id, &Side::Behind, self.behind.id(), ctx);
        children.push(self.behind.layout(behind, &behind_ctx));
        let pane_ctx = self
            .router
            .child_ctx(self.id, &Side::Pane, self.pane.id(), ctx);
        let pulled = !self.beside && self.stops.len() > 1;
        let head = if pulled { Grip::high(ctx) } else { 0. };
        // While it moves the content is as high as it will be, and does not jump.
        let high = if self.beside {
            r.height
        } else {
            self.sheet.height.max(self.aim())
        };
        let room = Rect::new(
            self.sheet.x,
            self.sheet.y + head,
            self.sheet.width,
            (high - head).max(0.),
        );
        let pane = self.pane.layout(room, &pane_ctx);
        let mut inside = vec![pane];
        if pulled {
            let line = Rect::new(r.x, self.sheet.y, r.width, head);
            let grip_ctx = self
                .router
                .child_ctx(self.id, &Side::Grip, self.grip.id, ctx);
            inside.insert(0, self.grip.layout(line, &grip_ctx));
        }
        let sheet = LayoutNode::new(self.id, "Pane", WidgetRole::Overlay, self.sheet)
            .with_clip_policy(crate::ClipPolicy::ScrollViewport)
            .with_overlap_policy(crate::OverlapPolicy::AllowIntentional)
            .with_semantics(Semantics::new(AccessRole::Group))
            .with_children(inside);
        children.push(sheet);
        LayoutNode::new(self.id, "PullUpSheet", WidgetRole::Container, r)
            .with_overlap_policy(crate::OverlapPolicy::AllowIntentional)
            .with_children(children)
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let (t, p) = (ctx.theme, &ctx.theme.palette);
        let of = |side: Side, id: WidgetId| self.router.child_ctx(self.id, &side, id, ctx);
        c.push_clip(self.behind_rect());
        self.behind.paint(c, &of(Side::Behind, self.behind.id()));
        c.pop_clip();
        c.push_clip(self.bounds);
        if self.beside {
            c.fill_rect(self.sheet, p.surface);
            let edge = t.border_width();
            let line = Rect::new(
                self.sheet.right() - edge,
                self.sheet.y,
                edge,
                self.sheet.height,
            );
            c.fill_rect(line, p.border);
        } else {
            // What is behind steps back as the pane covers most of it.
            let half = self.bounds.height * 0.55;
            let k = (self.sheet.height - half) / (self.bounds.height - half).max(1.);
            if k > 0. {
                let a = f32::from(p.scrim.a) / 255. * k.min(1.) * 0.8;
                c.fill_rect(self.bounds, p.scrim.with_alpha(a));
            }
            let round = CornerRadii {
                bottom_left: 0.,
                bottom_right: 0.,
                ..CornerRadii::all(t.radii.xxl)
            };
            c.draw_elevation_shadow(self.sheet, round, 3, t.mode);
            c.fill_rounded_rect(self.sheet, round, p.surface);
            c.stroke_rounded_rect(
                Rect {
                    height: self.sheet.height + t.radii.xxl,
                    ..self.sheet
                },
                round,
                t.border_width(),
                p.border,
            );
        }
        c.push_clip(self.sheet);
        self.pane.paint(c, &of(Side::Pane, self.pane.id()));
        if !self.beside && self.stops.len() > 1 {
            self.grip.paint(c, &of(Side::Grip, self.grip.id));
        }
        c.pop_clip();
        c.pop_clip();
    }
    fn ime_cursor_rect(&self, ctx: &UiContext<'_>) -> Option<Rect> {
        let side = self.router.focused()?;
        let of = |id: WidgetId| self.router.child_ctx(self.id, side, id, ctx);
        match side {
            Side::Behind => self.behind.ime_cursor_rect(&of(self.behind.id())),
            Side::Pane => self.pane.ime_cursor_rect(&of(self.pane.id())),
            Side::Grip => None,
        }
    }
    fn handle_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        let mut response = self.input(e, ctx);
        if let Event::Tick { dt_ms } = *e {
            if !self.beside && !self.glide.mine() && self.grip.held.is_none() {
                let before = self.high.value();
                let aim = self.aim();
                self.high.set_target(aim, &ctx.theme.motion);
                self.high.advance(dt_ms, &ctx.theme.motion);
                response.needs_repaint |= self.high.value() != before;
            }
        }
        response.request_tick |= self.wants_tick();
        response
    }
    fn handle_accessibility_action(
        &mut self,
        id: WidgetId,
        action: &AccessAction,
        ctx: &UiContext<'_>,
    ) -> EventResponse {
        if id == self.grip.id && !self.beside {
            match action {
                AccessAction::Increment => self.go(self.stop + 1),
                AccessAction::Decrement => self.go(self.stop.saturating_sub(1)),
                AccessAction::SetValueNumber(v) if v.is_finite() => self.go(v.max(0.) as usize),
                AccessAction::Focus => {}
                _ => return EventResponse::IGNORED,
            }
            self.router.set_focused(Some(Side::Grip));
            return EventResponse {
                request_focus: true,
                request_tick: true,
                ..EventResponse::HANDLED_REPAINT
            };
        }
        for side in [Side::Pane, Side::Behind] {
            let own = match side {
                Side::Pane => self.pane.id(),
                _ => self.behind.id(),
            };
            let of = self.router.child_ctx(self.id, &side, own, ctx);
            let response = match side {
                Side::Pane => self.pane.handle_accessibility_action(id, action, &of),
                _ => self.behind.handle_accessibility_action(id, action, &of),
            };
            if response.handled {
                if response.request_focus {
                    self.router.set_focused(Some(side));
                    if side == Side::Pane && self.stop == 0 && self.stops.len() > 1 {
                        self.go(1);
                    }
                }
                return response;
            }
        }
        EventResponse::IGNORED
    }
}
