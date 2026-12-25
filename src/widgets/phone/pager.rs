use super::{Glide, give, taken};
use crate::{
    AccessAction, AccessActionKind, AccessRole, AccessValue, Animated, Canvas, ClipPolicy,
    Constraints, CornerRadii, Easing, Event, EventResponse, Key, LayoutNode, MouseButton, Pace,
    Point, Rect, Semantics, Size, UiContext, Widget, WidgetId, WidgetRole,
    platform::{Haptic, haptic},
};

struct Page {
    name: String,
    child: Box<dyn Widget>,
}

/// Pages side by side. A finger, or two on a trackpad, swipes from one to the next. The dots below
/// say where one is and take presses, and Ctrl with Page Up and Page Down works from the keyboard.
///
/// What scrolls sideways inside a page keeps the gesture that began on it, and passes the next one
/// on when it stands at its end.
pub struct Pager {
    id: WidgetId,
    dots_id: WidgetId,
    pages: Vec<Page>,
    page: usize,
    /// Which page shows at the left edge, between two of them while it moves.
    at: Animated<f32>,
    /// Where the finger is, past the ends too.
    raw: f32,
    glide: Glide,
    changed: Option<usize>,
    dots: bool,
    /// The keyboard is on the dots and not in the page.
    on_dots: bool,
    scrub: bool,
    /// The page took the press that is still down.
    pressed: bool,
    view: Rect,
    rail: Rect,
}

impl Default for Pager {
    fn default() -> Self {
        Self::new()
    }
}

impl Pager {
    /// Creates a pager without pages.
    #[must_use]
    pub fn new() -> Self {
        Self {
            id: WidgetId::next(),
            dots_id: WidgetId::next(),
            pages: vec![],
            page: 0,
            at: Animated::new(0., Pace::Slow, Easing::EaseOutCubic),
            raw: 0.,
            glide: Glide::default(),
            changed: None,
            dots: true,
            on_dots: false,
            scrub: false,
            pressed: false,
            view: Rect::ZERO,
            rail: Rect::ZERO,
        }
    }
    /// Appends a page. The name is read aloud when a person gets there.
    #[must_use]
    pub fn push(mut self, name: impl Into<String>, page: impl Widget + 'static) -> Self {
        self.pages.push(Page {
            name: name.into(),
            child: Box::new(page),
        });
        self
    }
    /// Leaves out the dots, for an app that shows tabs of its own.
    #[must_use]
    pub fn with_dots(mut self, dots: bool) -> Self {
        self.dots = dots;
        self
    }
    /// The page that shows, or that it is on the way to.
    #[must_use]
    pub fn page(&self) -> usize {
        self.page
    }
    /// How many pages there are.
    #[must_use]
    pub fn len(&self) -> usize {
        self.pages.len()
    }
    /// Whether there is no page.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.pages.is_empty()
    }
    /// Which page shows at the left edge, between two of them while it moves. An app that draws
    /// tabs of its own moves their mark along.
    #[must_use]
    pub fn position(&self) -> f32 {
        self.at.value()
    }
    /// The page a person went to since the last call.
    pub fn take_change(&mut self) -> Option<usize> {
        self.changed.take()
    }
    /// Goes to a page. Merge the response into the one of the event that is handled.
    pub fn set_page(&mut self, page: usize, ctx: &UiContext<'_>) -> EventResponse {
        let page = page.min(self.pages.len().saturating_sub(1));
        let to = page as f32;
        let mut response = EventResponse::IGNORED;
        if page != self.page {
            let sub = self.context(ctx);
            if let Some(old) = self.pages.get_mut(self.page) {
                response = old.child.handle_event(&Event::FocusLost, &sub);
                let away = Event::PointerMove(Point::new(-1., -1.));
                response = response.merge(old.child.handle_event(&away, &sub));
                response.release_focus |= ctx.is_focused(self.id) && !self.on_dots;
            }
            // Of a long way only the last step is shown.
            let from = self.at.value();
            if (to - from).abs() > 1. {
                self.at.snap_to(to - (to - from).signum());
            }
            self.page = page;
            self.pressed = false;
        }
        self.at.set_target(to, &ctx.theme.motion);
        self.raw = to;
        EventResponse {
            handled: true,
            needs_repaint: true,
            request_tick: self.at.active(),
            ..response
        }
    }
    fn last(&self) -> f32 {
        self.pages.len().saturating_sub(1) as f32
    }
    fn context<'a>(&self, ctx: &UiContext<'a>) -> UiContext<'a> {
        let page = self.pages.get(self.page).filter(|_| !self.on_dots);
        UiContext {
            focused: if ctx.is_focused(self.id) {
                page.map(|p| p.child.id())
            } else {
                ctx.focused
            },
            ..*ctx
        }
    }
    fn go(&mut self, page: usize, ctx: &UiContext<'_>) -> EventResponse {
        let page = page.min(self.pages.len().saturating_sub(1));
        if page != self.page {
            self.changed = Some(page);
        }
        self.set_page(page, ctx)
    }
    /// Follows the finger by `d` points.
    fn follow(&mut self, d: f32, ctx: &UiContext<'_>) -> EventResponse {
        self.glide.moved(d);
        self.raw += d / self.view.width.max(1.);
        let end = self.raw.clamp(0., self.last());
        let past = if ctx.theme.motion.reduced {
            self.raw = end;
            0.
        } else {
            give(self.raw - end)
        };
        self.at.snap_to(end + past);
        EventResponse::HANDLED_REPAINT
    }
    /// The fingers left it between two pages.
    fn release(&mut self, thrown: f32, ctx: &UiContext<'_>) -> EventResponse {
        let at = self.at.value();
        let next = if thrown > 0. {
            at.floor() + 1.
        } else if thrown < 0. {
            at.ceil() - 1.
        } else {
            at.round()
        };
        let here = self.page as f32;
        let next = next.clamp((here - 1.).max(0.), (here + 1.).min(self.last()));
        self.go(next as usize, ctx)
    }
    /// The pages that show.
    fn shown(&self) -> std::ops::RangeInclusive<usize> {
        let at = self.at.value().clamp(0., self.last());
        at.floor() as usize..=at.ceil() as usize
    }
    fn moving(&self) -> bool {
        self.at.value() != self.page as f32
    }
    /// The page whose dot is there. Each has an equal part of the row.
    fn slot_at(&self, x: f32) -> usize {
        let w = self.rail.width / self.pages.len().max(1) as f32;
        let i = ((x - self.rail.x) / w.max(1.)).max(0.) as usize;
        i.min(self.pages.len().saturating_sub(1))
    }
    fn on_dots_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> Option<EventResponse> {
        if self.rail.is_empty() {
            return None;
        }
        match *e {
            Event::PointerDown {
                pos,
                button: MouseButton::Left,
                ..
            } if self.rail.contains_half_open(pos) => {
                self.scrub = true;
                self.on_dots = true;
                Some(EventResponse {
                    request_focus: true,
                    ..self.go(self.slot_at(pos.x), ctx)
                })
            }
            Event::PointerMove(pos) if self.scrub => {
                let to = self.slot_at(pos.x);
                if to == self.page {
                    return Some(EventResponse {
                        handled: true,
                        request_tick: self.at.active(),
                        ..EventResponse::IGNORED
                    });
                }
                haptic(Haptic::Selection);
                Some(self.go(to, ctx))
            }
            Event::PointerUp { .. } if self.scrub => {
                self.scrub = false;
                Some(EventResponse::HANDLED_REPAINT)
            }
            _ => None,
        }
    }
    fn key(&mut self, e: &Event, ctx: &UiContext<'_>) -> Option<EventResponse> {
        let Event::KeyDown { key, modifiers, .. } = e else {
            return None;
        };
        let next = (self.page + 1).min(self.pages.len().saturating_sub(1));
        let before = self.page.saturating_sub(1);
        let on = self.on_dots && ctx.is_focused(self.id);
        let to = match key {
            Key::PageDown if modifiers.ctrl => next,
            Key::PageUp if modifiers.ctrl => before,
            Key::ArrowRight | Key::ArrowUp if on => next,
            Key::ArrowLeft | Key::ArrowDown if on => before,
            Key::Home if on => 0,
            Key::End if on => self.pages.len().saturating_sub(1),
            _ => return None,
        };
        let response = self.go(to, ctx);
        // The keyboard never waits for a movement.
        self.at.snap_to(self.page as f32);
        Some(EventResponse {
            request_tick: false,
            ..response
        })
    }
    fn child(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        let sub = self.context(ctx);
        let Some(page) = self.pages.get_mut(self.page) else {
            return EventResponse::IGNORED;
        };
        let response = page.child.handle_event(e, &sub);
        if response.request_focus {
            self.on_dots = false;
        }
        match e {
            Event::PointerDown { .. } => self.pressed = response.handled,
            Event::PointerUp { .. } => self.pressed = false,
            _ => {}
        }
        response
    }
}

impl Widget for Pager {
    fn id(&self) -> WidgetId {
        self.id
    }
    fn wants_tick(&self) -> bool {
        self.at.active()
            || self
                .pages
                .get(self.page)
                .is_some_and(|p| p.child.wants_tick())
    }
    fn measure(&self, c: Constraints, ctx: &UiContext<'_>) -> Size {
        let rail = self.rail_height(ctx);
        let inner = Constraints {
            max_height: (c.max_height - rail).max(0.),
            min_height: 0.,
            ..c
        };
        let tall = |p: &Page| p.child.measure(inner, ctx).height;
        let height = self.pages.iter().map(tall).fold(0., f32::max);
        c.constrain(Size::new(c.max_width, height + rail))
    }
    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        let rail = self.rail_height(ctx).min(r.height);
        // The dots stay above the bar to leave the app. Without them the page has all the room.
        let low = if rail > 0. {
            crate::overlay::covered_below(r)
        } else {
            0.
        };
        let tall = (r.height - rail - low).max(0.);
        self.view = Rect::new(r.x, r.y, r.width, tall);
        let slot = if ctx.compact {
            ctx.theme.control_heights.touch
        } else {
            ctx.theme.control_heights.xs
        };
        let width = (slot * self.pages.len() as f32).min(r.width);
        self.rail = if rail > 0. {
            let x = r.x + (r.width - width) * 0.5;
            Rect::new(x, self.view.bottom(), width, rail)
        } else {
            Rect::ZERO
        };
        let sub = self.context(ctx);
        let (at, view) = (self.at.value(), self.view);
        let mut pages = LayoutNode::new(self.id, "Pages", WidgetRole::Container, view);
        if self.moving() {
            pages = pages.with_clip_policy(ClipPolicy::ScrollViewport);
        }
        for i in self.shown() {
            let Some(page) = self.pages.get_mut(i) else {
                continue;
            };
            let x = view.x + (i as f32 - at) * view.width;
            let node = page
                .child
                .layout(Rect::new(x, view.y, view.width, view.height), &sub);
            pages.children.push(node);
        }
        let name = self.pages.get(self.page).map_or("", |p| &p.name);
        pages = pages.with_semantics(Semantics::new(AccessRole::Group).named(name));
        let mut all = vec![pages];
        if !self.rail.is_empty() {
            let n = self.pages.len();
            let value = AccessValue::Number {
                now: (self.page + 1) as f64,
                min: 1.,
                max: n as f64,
                step: 1.,
                text: Some(format!("{name}, {} of {n}", self.page + 1)),
            };
            let dots = LayoutNode::new(self.dots_id, "Page", WidgetRole::Control, self.rail)
                .with_semantics(
                    Semantics::new(AccessRole::Slider)
                        .named("Page")
                        .with_value(value)
                        .with_actions(&[
                            AccessActionKind::Focus,
                            AccessActionKind::Increment,
                            AccessActionKind::Decrement,
                        ]),
                );
            all.push(dots);
        }
        LayoutNode::new(self.id, "Pager", WidgetRole::Container, r).with_children(all)
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let sub = self.context(ctx);
        let moving = self.moving();
        if moving {
            c.push_clip(self.view);
        }
        for i in self.shown() {
            if let Some(page) = self.pages.get(i) {
                page.child.paint(c, &sub);
            }
        }
        if moving {
            c.pop_clip();
        }
        if self.rail.is_empty() {
            return;
        }
        let (s, p) = (ctx.theme.spacing, &ctx.theme.palette);
        let pill = CornerRadii::all(ctx.theme.radii.pill);
        let at = self.at.value().clamp(0., self.last());
        // The dots stand close together in the middle of the places that take the finger.
        let step = s.s4.min(self.rail.width / self.pages.len() as f32);
        let left = self.rail.center().x - step * self.last() * 0.5;
        for i in 0..self.pages.len() {
            let near = (1. - (i as f32 - at).abs()).max(0.);
            let w = s.s1_5 + (s.s3 - s.s1_5) * near;
            let x = left + i as f32 * step - w * 0.5;
            let y = self.rail.center().y - s.s1_5 * 0.5;
            let ink = p.muted.mix(p.text, near);
            c.fill_rounded_rect(Rect::new(x, y, w, s.s1_5), pill, ink);
        }
        if self.on_dots && ctx.is_focus_visible(self.id) {
            let w = step * self.pages.len() as f32 + s.s2;
            let ring = Rect::new(
                self.rail.center().x - w * 0.5,
                self.rail.center().y - s.s2,
                w,
                s.s4,
            );
            let t = ctx.theme;
            c.draw_focus_ring(ring, pill, t.focus_width, t.focus_offset, p.focus);
        }
    }
    fn handle_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        if self.pages.is_empty() {
            return EventResponse::IGNORED;
        }
        if let Event::Tick { dt_ms } = *e {
            let moved = self.at.active();
            let more = self.at.advance(dt_ms, &ctx.theme.motion);
            let own = EventResponse {
                needs_repaint: moved,
                request_tick: more,
                ..EventResponse::IGNORED
            };
            return self.child(e, ctx).merge(own);
        }
        // The host replaces the request for frames with every event.
        let mut response = self.input(e, ctx);
        response.request_tick |= self.at.active();
        response
    }
    fn handle_accessibility_action(
        &mut self,
        target: WidgetId,
        action: &AccessAction,
        ctx: &UiContext<'_>,
    ) -> EventResponse {
        if target != self.dots_id {
            let sub = self.context(ctx);
            let Some(page) = self.pages.get_mut(self.page) else {
                return EventResponse::IGNORED;
            };
            let response = page.child.handle_accessibility_action(target, action, &sub);
            self.on_dots &= !response.request_focus;
            return response;
        }
        match action {
            AccessAction::Increment => self.go(self.page + 1, ctx),
            AccessAction::Decrement => self.go(self.page.saturating_sub(1), ctx),
            AccessAction::Focus => {
                self.on_dots = true;
                EventResponse {
                    request_focus: true,
                    ..EventResponse::HANDLED_REPAINT
                }
            }
            _ => EventResponse::IGNORED,
        }
    }
    fn ime_cursor_rect(&self, ctx: &UiContext<'_>) -> Option<Rect> {
        let page = self.pages.get(self.page).filter(|_| !self.on_dots)?;
        page.child.ime_cursor_rect(&self.context(ctx))
    }
}

impl Pager {
    fn rail_height(&self, ctx: &UiContext<'_>) -> f32 {
        if !self.dots || self.pages.len() < 2 {
            0.
        } else if ctx.compact {
            ctx.theme.control_heights.touch
        } else {
            ctx.theme.control_heights.xs
        }
    }
    fn input(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        if let Some(response) = self.on_dots_event(e, ctx) {
            return response;
        }
        match *e {
            Event::ScrollPhase { pos, .. } => {
                let inside = self.view.contains_half_open(pos);
                if !inside && !self.glide.mine() && !self.glide.tail() {
                    return EventResponse::IGNORED;
                }
                let held = self.moving();
                if held {
                    let end = self.at.value().clamp(0., self.last());
                    self.raw = end + taken(self.at.value() - end);
                }
                let mine = self.glide.mine() || self.glide.tail();
                if let Some(thrown) = self.glide.phase(e, held) {
                    return self.release(thrown, ctx);
                }
                if mine || self.glide.mine() {
                    return EventResponse::IGNORED;
                }
                return self.child(e, ctx);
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
                if !self.view.contains_half_open(pos) {
                    return EventResponse::IGNORED;
                }
                let response = self.child(e, ctx);
                if !self.glide.open() {
                    return response;
                }
                if response.handled || delta_y.abs() > delta_x.abs() {
                    self.glide.leave_inside();
                } else if delta_x != 0. && self.pages.len() > 1 {
                    self.glide.take();
                    self.raw = self.at.value();
                    return self.follow(delta_x, ctx);
                }
                return response;
            }
            _ => {}
        }
        // A page that is on its way takes no presses.
        let at = e.pointer_position();
        if at.is_some_and(|p| !self.view.contains_half_open(p)) && !self.pressed {
            return match e {
                Event::PointerMove(_) => self.child(e, ctx),
                _ => EventResponse::IGNORED,
            };
        }
        if self.moving() && matches!(e, Event::PointerDown { .. } | Event::MultiClick { .. }) {
            self.at.snap_to(self.page as f32);
            return EventResponse::HANDLED_REPAINT;
        }
        let response = self.child(e, ctx);
        if response.handled {
            return response;
        }
        self.key(e, ctx).unwrap_or(response)
    }
}
