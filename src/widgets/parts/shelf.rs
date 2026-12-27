//! A row of anything that goes on to the side.
use super::*;
use crate::widgets::phone::{Glide, give, taken};

const BACK: usize = 1;
const ON: usize = 2;
const ALL: usize = 3;

/// What a [`Shelf`] says aloud.
#[derive(Clone, Debug)]
pub struct ShelfWords {
    /// The button that goes back.
    pub back: String,
    /// The button that goes on.
    pub on: String,
}
impl Default for ShelfWords {
    fn default() -> Self {
        Self {
            back: "Go back".into(),
            on: "Show more".into(),
        }
    }
}

/// The title of a shelf and its buttons.
struct Head {
    id: WidgetId,
    title: String,
    all: String,
    pressed: bool,
    step: i32,
    words: ShelfWords,
    controls: Controls,
    bounds: Rect,
}
impl Head {
    fn act(&mut self, act: Act, _: &UiContext<'_>) {
        match act {
            Act::Press(BACK) => self.step = -1,
            Act::Press(ON) => self.step = 1,
            Act::Press(ALL) => self.pressed = true,
            _ => {}
        }
    }
    fn is_empty(&self) -> bool {
        self.title.is_empty() && self.all.is_empty()
    }
}
impl Head {
    fn arrange(&mut self, r: Rect, [back, on]: [bool; 2], ctx: &UiContext<'_>) -> LayoutNode {
        let (t, s) = (ctx.theme, ctx.theme.spacing);
        self.bounds = r;
        self.controls.start();
        let mut right = r.right();
        // A finger swipes. A pointer gets buttons when there is more than fits.
        if (back || on) && !ctx.compact {
            for (key, name, can) in [(ON, &self.words.on, on), (BACK, &self.words.back, back)] {
                right -= r.height;
                let at = Rect::new(right, r.y, r.height, r.height);
                self.controls.add(key, at, name.as_str(), Deed::Press, can);
                right -= s.s1;
            }
            right -= s.s1;
        }
        if !self.all.is_empty() {
            let wide = font::measure_text(&self.all, t.type_scale.copy, FontWeight::Medium).width;
            let wide = (wide + s.s2 * 2.).ceil().min(r.width * 0.5);
            let wide = wide.max(r.height);
            let x = right - wide + if right == r.right() { s.s2 } else { 0. };
            let at = Rect::new(x.min(r.right() - wide), r.y, wide, r.height);
            self.controls
                .add(ALL, at, self.all.as_str(), Deed::Press, true);
            right = at.x - s.s2;
        }
        let name = Rect::new(r.x, r.y, (right - r.x).max(0.), r.height);
        let p = &t.palette;
        let mut children = self.controls.nodes();
        if !self.title.is_empty() {
            let title = LayoutNode::new(self.id, &self.title, WidgetRole::Text, name);
            children.insert(0, title.with_contrast(p.text, p.bg, false));
        }
        LayoutNode::new(self.id, "", WidgetRole::Container, r).with_children(children)
    }
}
impl Widget for Head {
    fn id(&self) -> WidgetId {
        self.id
    }
    fn measure(&self, c: Constraints, ctx: &UiContext<'_>) -> Size {
        let high = if self.is_empty() {
            0.
        } else {
            ctx.control_height()
        };
        c.constrain(Size::new(c.max_width, high))
    }
    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        self.arrange(r, [false; 2], ctx)
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let (t, p) = (ctx.theme, &ctx.theme.palette);
        let r = self.bounds;
        let mut right = r.right();
        for (key, icon) in [(BACK, IconName::ChevronLeft), (ON, IconName::ChevronRight)] {
            if !self.controls.has(key) {
                continue;
            }
            let at = self.controls.rect(key);
            right = right.min(at.x);
            let look = self.controls.look(self.id, key, ctx);
            let round = CornerRadii::all(at.height * 0.5);
            if look.hover || look.press {
                c.fill_rounded_rect(at, round, plate(look, p.surface, t));
            }
            c.stroke_rounded_rect(at, round, t.border_width(), p.control_border(look.hover));
            ring(c, at, round, look, t);
            let ink = if self.controls.enabled(key) {
                p.text
            } else {
                p.border_strong
            };
            let width = t.focus_width * 0.75;
            draw_icon(c, middle(at, t.spacing.s4), icon, width, ink);
        }
        if self.controls.has(ALL) {
            let at = self.controls.rect(ALL);
            right = right.min(at.x);
            let look = self.controls.look(self.id, ALL, ctx);
            button(c, at, &self.all, (Tone::Plain, look, true), t);
        }
        let name = Rect {
            width: (right - r.x - t.spacing.s2).max(0.),
            ..r
        };
        let size = t.type_scale.heading;
        line_label(
            c,
            name,
            &self.title,
            size,
            FontWeight::SemiBold,
            p.text,
            false,
        );
    }
    fn handle_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        let (response, act) = self.controls.event(self.id, e, ctx);
        if let Some(act) = act {
            self.act(act, ctx);
        }
        response
    }
    part_access!();
}

/// A row of cards, covers or anything else that goes on to the side.
///
/// It chooses how many fit and lets a part of the next one look in, so that everybody sees that
/// there is more. A swipe comes to rest at the beginning of an item, a mouse gets two buttons, and
/// the keyboard brings along what it reaches.
///
/// ```
/// use rusty_gui::{Shelf, prelude::*};
///
/// let mut near = Shelf::new("Near you")
///     .with_action("Show all")
///     .with_item_width(240.);
/// for name in ["Pier House", "Old Mill", "Garden Loft"] {
///     near = near.push(Card::new().with_title(name).with_action(true));
/// }
/// assert_eq!(near.len(), 3);
/// ```
pub struct Shelf {
    id: WidgetId,
    head: Head,
    items: Vec<Box<dyn Widget>>,

    router: Router<usize>,
    wish: f32,
    edge: f32,
    at: Animated<f32>,
    raw: f32,
    glide: Glide,
    /// The time since a wheel turned that has no end of its own.
    idle: Option<f32>,
    view: Rect,
    step: f32,
    width: f32,
    changed: Option<usize>,
    first: usize,
}
impl Shelf {
    /// A shelf with a title. Leave the title empty for none.
    #[must_use]
    pub fn new(title: impl Into<String>) -> Self {
        Self {
            id: WidgetId::next(),
            head: Head {
                id: WidgetId::next(),
                title: title.into(),
                all: String::new(),
                pressed: false,
                step: 0,
                words: ShelfWords::default(),
                controls: Controls::default(),
                bounds: Rect::ZERO,
            },
            items: Vec::new(),
            router: Router::new(),
            wish: 240.,
            edge: 0.,
            at: Animated::new(0., Pace::Slow, Easing::EaseOutCubic),
            raw: 0.,
            glide: Glide::default(),
            idle: None,
            view: Rect::ZERO,
            step: 1.,
            width: 0.,
            changed: None,
            first: 0,
        }
    }
    /// Appends an item.
    #[must_use]
    pub fn push(mut self, item: impl Widget + 'static) -> Self {
        self.add(item);
        self
    }
    /// Appends an item to a shelf that is there already.
    pub fn add(&mut self, item: impl Widget + 'static) {
        self.items.push(Box::new(item));
    }
    /// Takes all items off, before others are added.
    pub fn clear(&mut self) {
        self.items.clear();
        self.router = Router::new();
        self.at.snap_to(0.);
        self.first = 0;
    }
    /// How wide an item is at least. They become a little wider to fill the room.
    #[must_use]
    pub fn with_item_width(mut self, width: f32) -> Self {
        self.wish = if width.is_finite() {
            width.max(24.)
        } else {
            240.
        };
        self
    }
    /// A button beside the title, such as "Show all".
    #[must_use]
    pub fn with_action(mut self, label: impl Into<String>) -> Self {
        self.head.all = label.into();
        self
    }
    /// Room before the first item and after the last one. Give the shelf the whole width of the
    /// screen and the margin of the page here, and the items slide out under its edge.
    #[must_use]
    pub fn with_edge(mut self, edge: f32) -> Self {
        self.edge = edge.max(0.);
        self
    }
    /// The words in another language.
    #[must_use]
    pub fn with_words(mut self, words: ShelfWords) -> Self {
        self.head.words = words;
        self
    }
    /// How many items there are.
    #[must_use]
    pub fn len(&self) -> usize {
        self.items.len()
    }
    /// Whether there is nothing on it.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }
    /// The first item that shows, or that it is on the way to.
    #[must_use]
    pub fn first(&self) -> usize {
        self.first
    }
    /// Goes to an item. Ask for a frame afterwards, so that it moves.
    pub fn set_first(&mut self, item: usize) {
        self.first = item.min(self.last());
    }
    /// The item a person moved to since the last call. Load more when it comes near the end.
    pub fn take_change(&mut self) -> Option<usize> {
        self.changed.take()
    }
    /// Whether the button beside the title was pressed since the last call.
    pub fn take_action(&mut self) -> bool {
        std::mem::take(&mut self.head.pressed)
    }
    /// The first item when the end is reached.
    fn last(&self) -> usize {
        let fit =
            ((self.view.width - self.edge * 2. + self.gap()) / self.step.max(1.) + 0.01) as usize;
        self.items.len().saturating_sub(fit.max(1))
    }
    fn gap(&self) -> f32 {
        self.step - self.width
    }
    /// How far it can go, in pixels.
    fn end(&self) -> f32 {
        let all = self.step * self.items.len() as f32 - self.gap() + self.edge * 2.;
        (all - self.view.width).max(0.)
    }
    fn aim(&self) -> f32 {
        (self.first as f32 * self.step).min(self.end())
    }
    fn go(&mut self, first: usize) {
        let first = first.min(self.last());
        if first != self.first {
            self.first = first;
            self.changed = Some(first);
        }
    }
    fn rest(&mut self, far: f32) {
        let end = self.end();
        // At the end the last item is whole, wherever the first one is.
        let to = if far >= end - 1. {
            self.last()
        } else {
            (far.max(0.) / self.step.max(1.)).round() as usize
        };
        self.go(to);
    }
    fn follow(&mut self, by: f32) {
        self.glide.moved(by);
        self.raw += by;
        let (end, wide) = (self.end(), self.view.width.max(1.));
        let shown = if self.raw < 0. {
            give(self.raw / wide) * wide
        } else if self.raw > end {
            end + give((self.raw - end) / wide) * wide
        } else {
            self.raw
        };
        self.at.snap_to(shown);
    }
    fn place(&self, i: usize) -> Rect {
        let x = self.view.x + self.edge + i as f32 * self.step - self.at.value();
        Rect::new(x, self.view.y, self.width, self.view.height)
    }
    fn is_shown(&self, i: usize) -> bool {
        let r = self.place(i);
        r.right() > self.view.x - 8. && r.x < self.view.right() + 8.
    }
    fn sizes(&self, wide: f32, ctx: &UiContext<'_>) -> (f32, f32) {
        let s = ctx.theme.spacing;
        let gap = if ctx.compact { s.s3 } else { s.s4 };
        let room = (wide - self.edge * 2.).max(1.);
        let fit = ((room + gap) / (self.wish + gap)).floor().max(1.);
        if self.items.len() as f32 <= fit {
            // Everything fits. A single row of three does not become three posters.
            let each = (room + gap) / self.items.len().max(1) as f32 - gap;
            return (each.min(self.wish * 1.25), gap);
        }
        let look = s.s8 + if ctx.compact { 0. } else { s.s4 } - self.edge.min(s.s4);
        let fit = if fit * (self.wish + gap) + look > room && fit > 1. {
            fit - 1.
        } else {
            fit
        };
        let each = (room - look) / fit - gap;
        (each.max(self.wish.min(room - look - gap)), gap)
    }
    fn route(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        let view = self.view;
        let places: Vec<_> = (0..self.items.len()).map(|i| self.place(i)).collect();
        let mut items = vec![RouteItem::nested(0, self.head.bounds, &mut self.head)];
        for (i, item) in self.items.iter_mut().enumerate() {
            let shown = places[i].intersection(&view).unwrap_or(Rect::ZERO);
            items.push(RouteItem::nested(i + 1, shown, &mut **item));
        }
        let before = self.router.focused().copied();
        let response = self.router.route(self.id, &mut items, e, ctx);
        let now = self.router.focused().copied();
        if let (true, Some(i)) = (now != before, now.and_then(|k| k.checked_sub(1))) {
            self.reveal(i, matches!(e, Event::KeyDown { .. }));
        }
        match std::mem::take(&mut self.head.step) {
            0 => {}
            n => {
                let many = (self.view.width / self.step.max(1.)).floor().max(1.) as isize;
                self.go(self.first.saturating_add_signed(many * n as isize));
            }
        }
        response
    }
    /// Shows all of an item that got the keyboard. That one does not wait for a movement.
    fn reveal(&mut self, i: usize, key: bool) {
        let r = self.place(i);
        if r.x < self.view.x - 1. {
            self.go(i);
        } else if r.right() > self.view.right() + 1. {
            let fit = ((self.view.width - self.edge) / self.step.max(1.))
                .floor()
                .max(1.) as usize;
            self.go((i + 1).saturating_sub(fit));
        } else {
            return;
        }
        if key {
            self.at.snap_to(self.aim());
        }
    }
    fn input(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        match *e {
            Event::ScrollPhase { pos, .. } => {
                let mine = self.glide.mine() || self.glide.tail();
                if !mine && !self.view.contains_half_open(pos) {
                    return EventResponse::IGNORED;
                }
                let held = self.at.active() && self.at.value() != self.aim();
                let (now, end) = (self.at.value(), self.end());
                self.raw = if now > end {
                    let wide = self.view.width.max(1.);
                    end + taken((now - end) / wide) * wide
                } else {
                    now
                };
                let speed = self.glide.speed();
                if self.glide.phase(e, held).is_some() {
                    // It rolls on as far as it was thrown, and stops at an item.
                    self.rest(self.at.value() + speed * 14.);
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
                if self.glide.mine() {
                    self.follow(delta_x);
                    return EventResponse::HANDLED_REPAINT;
                }
                if self.glide.tail() {
                    return EventResponse {
                        handled: true,
                        ..EventResponse::IGNORED
                    };
                }
                let response = self.route(e, ctx);
                if response.handled || !self.view.contains_half_open(pos) {
                    self.glide.leave_inside();
                    return response;
                }
                let over = if modifiers.shift && delta_x == 0. {
                    delta_y
                } else {
                    delta_x
                };
                let sideways = over != 0. && over.abs() >= delta_y.abs();
                if !sideways || self.end() <= 0. {
                    self.glide.leave_inside();
                    return response;
                }
                if self.glide.open() {
                    self.glide.take();
                    self.raw = self.at.value();
                    self.follow(over);
                    return EventResponse::HANDLED_REPAINT;
                }
                let to = (self.at.value() + over).clamp(0., self.end());
                if to == self.at.value() {
                    return response;
                }
                self.at.snap_to(to);
                self.idle = Some(0.);
                EventResponse::HANDLED_REPAINT
            }
            _ => self.route(e, ctx),
        }
    }
}
impl Widget for Shelf {
    fn id(&self) -> WidgetId {
        self.id
    }
    fn fills_width(&self) -> bool {
        true
    }
    fn wants_tick(&self) -> bool {
        let moves = !self.glide.mine() && self.at.value() != self.aim();
        moves
            || self.idle.is_some()
            || self
                .items
                .iter()
                .enumerate()
                .any(|(i, w)| self.is_shown(i) && w.wants_tick())
    }
    fn measure(&self, c: Constraints, ctx: &UiContext<'_>) -> Size {
        let wide = if c.max_width.is_finite() {
            c.max_width
        } else {
            self.wish * 3.
        };
        let (each, _) = self.sizes(wide, ctx);
        let room = Constraints::loose(Size::new(each, f32::INFINITY));
        let high = |w: &dyn Widget| w.measure(room, ctx).height;
        let high = self.items.iter().map(|w| high(&**w)).fold(0., f32::max);
        let head = self.head.measure(c, ctx).height;
        let gap = if head > 0. { ctx.theme.spacing.s2 } else { 0. };
        c.constrain(Size::new(wide, head + gap + high))
    }
    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        let head = self.head.measure(Constraints::loose(r.size()), ctx).height;
        let gap = if head > 0. { ctx.theme.spacing.s2 } else { 0. };
        self.view = Rect::new(
            r.x,
            r.y + head + gap,
            r.width,
            (r.height - head - gap).max(0.),
        );
        let (width, between) = self.sizes(r.width, ctx);
        let resized = self.width != width;
        (self.width, self.step) = (width, width + between);
        self.first = self.first.min(self.last());
        let still = !self.glide.mine() && self.idle.is_none();
        if resized || (ctx.theme.motion.reduced && still) {
            self.at.snap_to(self.aim());
        }
        let bar = Rect::new(r.x + self.edge, r.y, r.width - self.edge * 2., head);
        let head_ctx = self.router.child_ctx(self.id, &0, self.head.id, ctx);
        let can = [self.first > 0, self.first < self.last()];
        let mut children = Vec::new();
        if head > 0. {
            children.push(self.head.arrange(bar, can, &head_ctx));
        } else {
            self.head.bounds = Rect::ZERO;
        }
        let mut row = LayoutNode::new(self.id, &self.head.title, WidgetRole::Container, self.view)
            .with_clip_policy(crate::ClipPolicy::ScrollViewport);
        for i in 0..self.items.len() {
            let place = self.place(i);
            let own = self.items[i].id();
            let of = self.router.child_ctx(self.id, &(i + 1), own, ctx);
            row.children.push(self.items[i].layout(place, &of));
        }
        let name = if self.head.title.is_empty() {
            "Shelf"
        } else {
            &self.head.title
        };
        row = row.with_semantics(Semantics::new(AccessRole::List).named(name));
        children.push(row);
        LayoutNode::new(self.id, "Shelf", WidgetRole::Container, r).with_children(children)
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        if !self.head.bounds.is_empty() {
            let of = self.router.child_ctx(self.id, &0, self.head.id, ctx);
            self.head.paint(c, &of);
        }
        // Shadows and rings may stand out above and below, but not at the sides.
        let hang = ctx.theme.spacing.s2;
        let start = if self.at.value() <= 0.5 { hang } else { 0. };
        let clip = Rect::new(
            self.view.x - start,
            self.view.y - hang,
            self.view.width + start,
            self.view.height + hang * 2.,
        );
        c.push_clip(clip);
        for i in 0..self.items.len() {
            if self.is_shown(i) {
                let of = self
                    .router
                    .child_ctx(self.id, &(i + 1), self.items[i].id(), ctx);
                self.items[i].paint(c, &of);
            }
        }
        c.pop_clip();
    }
    fn ime_cursor_rect(&self, ctx: &UiContext<'_>) -> Option<Rect> {
        let key = self.router.focused()?;
        let item = self.items.get(key.checked_sub(1)?)?;
        item.ime_cursor_rect(&self.router.child_ctx(self.id, key, item.id(), ctx))
    }
    fn handle_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        let mut response = self.input(e, ctx);
        if let Event::Tick { dt_ms } = *e {
            if let Some(idle) = &mut self.idle {
                *idle += dt_ms;
                if *idle > 160. {
                    self.idle = None;
                    self.rest(self.at.value());
                }
            } else if !self.glide.mine() {
                let (before, aim) = (self.at.value(), self.aim());
                self.at.set_target(aim, &ctx.theme.motion);
                self.at.advance(dt_ms, &ctx.theme.motion);
                response.needs_repaint |= self.at.value() != before;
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
        for key in 0..=self.items.len() {
            let own = match key {
                0 => self.head.id,
                i => self.items[i - 1].id(),
            };
            let of = self.router.child_ctx(self.id, &key, own, ctx);
            let response = match key {
                0 => self.head.handle_accessibility_action(id, action, &of),
                i => self.items[i - 1].handle_accessibility_action(id, action, &of),
            };
            if response.handled {
                if response.request_focus {
                    self.router.set_focused(Some(key));
                    if let Some(i) = key.checked_sub(1) {
                        self.reveal(i, true);
                    }
                }
                let step = std::mem::take(&mut self.head.step);
                if step != 0 {
                    self.go(self.first.saturating_add_signed(step as isize));
                }
                return EventResponse {
                    request_tick: response.request_tick || self.wants_tick(),
                    ..response
                };
            }
        }
        EventResponse::IGNORED
    }
}
