use super::{
    Act, Controls, Deed, Tone, button, draw_lines, middle, part_access, plate, ring, wrap,
};
use crate::scene::ImageData;
use crate::widgets::{draw_icon, line_label};
use crate::{
    AccessAction, AccessRole, IconName, Semantics,
    animation::{Easing, Pace},
    font,
    prelude::*,
};
use std::sync::Arc;

/// Something in a [`Basket`]. Prices are in the smallest coin, such as cents, so that sums are
/// exact.
#[derive(Clone, Debug)]
pub struct BasketItem {
    id: String,
    name: String,
    text: String,
    note: String,
    price: i64,
    count: u32,
    most: u32,
    picture: Option<Arc<ImageData>>,
    removed: bool,
}
impl BasketItem {
    fn picture(&self) -> Option<&Arc<ImageData>> {
        self.picture.as_ref().filter(|data| !data.is_empty())
    }
    /// One piece of something. Give each item an id of its own.
    #[must_use]
    pub fn new(id: impl Into<String>, name: impl Into<String>, price: i64) -> Self {
        Self {
            id: id.into(),
            name: name.into(),
            text: String::new(),
            note: String::new(),
            price,
            count: 1,
            most: 99,
            picture: None,
            removed: false,
        }
    }
    /// What it is exactly, such as "Moss, M".
    #[must_use]
    pub fn with_text(mut self, text: impl Into<String>) -> Self {
        self.text = text.into();
        self
    }
    /// Something a person has to know, such as "Only 2 left".
    #[must_use]
    pub fn with_note(mut self, note: impl Into<String>) -> Self {
        self.note = note.into();
        self
    }
    /// How many, and how many there can be at most.
    #[must_use]
    pub fn with_count(mut self, count: u32, most: u32) -> Self {
        self.most = most.max(1);
        self.count = count.clamp(1, self.most);
        self
    }
    /// A small picture of it.
    #[must_use]
    pub fn with_picture(mut self, picture: Arc<ImageData>) -> Self {
        self.picture = Some(picture);
        self
    }
    /// Its id.
    #[must_use]
    pub fn id(&self) -> &str {
        &self.id
    }
    /// How many of it.
    #[must_use]
    pub fn count(&self) -> u32 {
        self.count
    }
    fn sum(&self) -> i64 {
        self.price.saturating_mul(i64::from(self.count))
    }
}

/// What a person changed in a [`Basket`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BasketChange {
    /// There are more or fewer of an item now.
    Count(String, u32),
    /// An item was taken out. It can come back until something else changes.
    Removed(String),
    /// An item that was taken out is back.
    Restored(String),
}

/// The words of a [`Basket`], for other languages.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BasketWords {
    /// The name of the last line.
    pub total: String,
    /// The button that takes one more. `{}` stands for the name.
    pub more: String,
    /// The button that takes one less.
    pub fewer: String,
    /// The same button when only one is left.
    pub remove: String,
    /// Shown in place of an item that was taken out.
    pub removed: String,
    /// The button that brings it back.
    pub undo: String,
    /// Shown when nothing is in the basket.
    pub empty: String,
}
impl Default for BasketWords {
    fn default() -> Self {
        Self {
            total: "Total".into(),
            more: "One more {}".into(),
            fewer: "One less {}".into(),
            remove: "Remove {}".into(),
            removed: "{} removed".into(),
            undo: "Undo".into(),
            empty: "Your basket is empty.".into(),
        }
    }
}

const LESS: usize = 0;
const MORE: usize = 1;
const UNDO: usize = 2;
const PAY: usize = 1 << 24;
const START: usize = PAY + 1;

/// What somebody is about to buy: how many of each, what comes on top, and a total that rolls to
/// its new value. Taking the last one of an item out can be undone.
///
/// It is as high as what is in it. Put it into the page that scrolls.
pub struct Basket {
    id: WidgetId,
    items: Vec<BasketItem>,
    extras: Vec<(String, i64)>,
    money: Box<dyn Fn(i64) -> String>,
    words: BasketWords,
    pay: String,
    start: String,
    changes: Vec<BasketChange>,
    paid: bool,
    started: bool,
    controls: Controls,
    bounds: Rect,
    lines: Vec<Rect>,
    /// The total before and how far the digits rolled.
    before: String,
    roll: Animated<f32>,
    falls: bool,
}
impl std::fmt::Debug for Basket {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Basket")
            .field("items", &self.items)
            .field("total", &self.total())
            .finish_non_exhaustive()
    }
}
/// `$` and two decimals.
fn dollars(cents: i64) -> String {
    let sign = if cents < 0 { "−" } else { "" };
    let all = cents.unsigned_abs();
    let mut whole = (all / 100).to_string();
    let mut at = whole.len();
    while at > 3 {
        at -= 3;
        whole.insert(at, ',');
    }
    format!("{sign}${whole}.{:02}", all % 100)
}
impl Basket {
    /// A basket with items in it.
    #[must_use]
    pub fn new(items: impl IntoIterator<Item = BasketItem>) -> Self {
        Self {
            id: WidgetId::next(),
            items: items.into_iter().collect(),
            extras: Vec::new(),
            money: Box::new(dollars),
            words: BasketWords::default(),
            pay: String::new(),
            start: String::new(),
            changes: Vec::new(),
            paid: false,
            started: false,
            controls: Controls::default(),
            bounds: Rect::ZERO,
            lines: Vec::new(),
            before: String::new(),
            roll: Animated::new(1., Pace::Slow, Easing::EaseOutCubic),
            falls: false,
        }
    }
    /// How a price is written. Without it, dollars and cents.
    #[must_use]
    pub fn with_money(mut self, money: impl Fn(i64) -> String + 'static) -> Self {
        self.money = Box::new(money);
        self
    }
    /// A line below the items that counts for the total, such as the way to the door. A discount
    /// is less than zero.
    #[must_use]
    pub fn with_extra(mut self, name: impl Into<String>, price: i64) -> Self {
        self.extras.push((name.into(), price));
        self
    }
    /// The button that goes on to paying.
    #[must_use]
    pub fn with_checkout(mut self, label: impl Into<String>) -> Self {
        self.pay = label.into();
        self
    }
    /// A button in the empty basket, such as "Look around".
    #[must_use]
    pub fn with_start(mut self, label: impl Into<String>) -> Self {
        self.start = label.into();
        self
    }
    /// The words in another language.
    #[must_use]
    pub fn with_words(mut self, words: BasketWords) -> Self {
        self.words = words;
        self
    }
    /// What is in it, without what was taken out.
    pub fn items(&self) -> impl Iterator<Item = &BasketItem> {
        self.items.iter().filter(|i| !i.removed)
    }
    /// How many pieces are in it.
    #[must_use]
    pub fn count(&self) -> u32 {
        self.items().map(|i| i.count).sum()
    }
    /// The items and the lines below them. Nothing when the basket is empty.
    #[must_use]
    pub fn total(&self) -> i64 {
        if self.count() == 0 {
            return 0;
        }
        let items: i64 = self.items().map(BasketItem::sum).sum();
        items + self.extras.iter().map(|e| e.1).sum::<i64>()
    }
    /// Puts something in. More of what is in it already adds to the count.
    pub fn add(&mut self, item: BasketItem) {
        let before = self.total();
        if let Some(own) = self.items.iter_mut().find(|i| i.id == item.id) {
            let had = if own.removed { 0 } else { own.count };
            let count = (had + item.count).min(item.most);
            *own = BasketItem { count, ..item };
        } else {
            self.items.push(item);
        }
        self.turn(before);
    }
    /// Replaces the lines below the items.
    pub fn set_extras(&mut self, extras: impl IntoIterator<Item = (String, i64)>) {
        let before = self.total();
        self.extras = extras.into_iter().collect();
        self.turn(before);
    }
    /// Takes everything out, such as after it was paid.
    pub fn clear(&mut self) {
        let before = self.total();
        self.items.clear();
        self.turn(before);
    }
    /// The oldest change by a person that was not read yet.
    pub fn take_change(&mut self) -> Option<BasketChange> {
        (!self.changes.is_empty()).then(|| self.changes.remove(0))
    }
    /// Whether the button that goes on to paying was pressed since the last call.
    pub fn take_checkout(&mut self) -> bool {
        std::mem::take(&mut self.paid)
    }
    /// Whether the button in the empty basket was pressed since the last call.
    pub fn take_start(&mut self) -> bool {
        std::mem::take(&mut self.started)
    }
    /// Lets the digits roll from the total before.
    fn turn(&mut self, before: i64) {
        let now = self.total();
        if now != before {
            self.before = (self.money)(before);
            self.falls = now < before;
            self.roll.snap_to(0.);
        }
    }
    fn act(&mut self, act: Act, _: &UiContext<'_>) {
        let Act::Press(key) = act else { return };
        if key == PAY {
            self.paid = true;
            return;
        }
        if key == START {
            self.started = true;
            return;
        }
        let before = self.total();
        let i = key / 4;
        if i >= self.items.len() {
            return;
        }
        // What was taken out earlier is gone for good now.
        let mut at = 0;
        let own = self.items[i].id.clone();
        self.items.retain(|item| {
            at += 1;
            !item.removed || at == i + 1
        });
        let Some(i) = self.items.iter().position(|item| item.id == own) else {
            return;
        };
        let item = &mut self.items[i];
        let change = match key % 4 {
            MORE if item.count < item.most => {
                item.count += 1;
                BasketChange::Count(own, item.count)
            }
            LESS if item.count > 1 => {
                item.count -= 1;
                BasketChange::Count(own, item.count)
            }
            LESS => {
                item.removed = true;
                self.controls.set_focus(Some(i * 4 + UNDO));
                BasketChange::Removed(own)
            }
            UNDO => {
                item.removed = false;
                self.controls.set_focus(Some(i * 4 + LESS));
                BasketChange::Restored(own)
            }
            _ => return,
        };
        self.changes.push(change);
        self.turn(before);
    }
    fn inset(item: &BasketItem, ctx: &UiContext<'_>) -> f32 {
        if item.picture().is_some() {
            Self::side(ctx) + ctx.theme.spacing.s3
        } else {
            0.
        }
    }
    fn side(ctx: &UiContext<'_>) -> f32 {
        ctx.theme.spacing.s8 * if ctx.compact { 2.25 } else { 2.5 }
    }
    // Short notes stay beside the stepper. Give a longer one the width of the item.
    fn note_below(item: &BasketItem, wide: f32, ctx: &UiContext<'_>) -> bool {
        let t = ctx.theme;
        let room = wide
            - Self::inset(item, ctx)
            - 2. * Self::step_height(ctx)
            - t.spacing.s8
            - t.spacing.s3;
        !item.note.is_empty()
            && (item.note.contains('\n')
                || font::measure_text(&item.note, t.type_scale.label, FontWeight::Medium).width
                    > room)
    }
    // Height of the item and the space under its stepper.
    fn item_heights(&self, item: &BasketItem, wide: f32, ctx: &UiContext<'_>) -> (f32, f32) {
        let (t, s) = (ctx.theme, ctx.theme.spacing);
        if item.removed {
            return (ctx.control_height(), 0.);
        }
        let column = wide - Self::inset(item, ctx);
        let words = column - self.price_width(item, t) - s.s2;
        let name = wrap(&item.name, (t.type_scale.copy, FontWeight::SemiBold), words);
        let mut high = name.size.height;
        if !item.text.is_empty() {
            high += wrap(&item.text, (t.type_scale.copy, FontWeight::Regular), column)
                .size
                .height;
        }
        let below = if Self::note_below(item, wide, ctx) {
            s.s2 + wrap(&item.note, (t.type_scale.label, FontWeight::Medium), wide)
                .size
                .height
        } else {
            0.
        };
        let picture = if item.picture().is_some() {
            Self::side(ctx)
        } else {
            0.
        };
        (
            (high + s.s2 + Self::step_height(ctx)).max(picture) + below,
            below,
        )
    }
    fn step_height(ctx: &UiContext<'_>) -> f32 {
        ctx.control_height()
    }
    fn price_width(&self, item: &BasketItem, t: &Theme) -> f32 {
        let words = (self.money)(item.sum());
        font::measure_text(&words, t.type_scale.copy, FontWeight::SemiBold)
            .width
            .ceil()
            + 1.
    }
    fn extra_height(t: &Theme) -> f32 {
        font::line_height(t.type_scale.copy) + t.spacing.s1_5
    }
    fn total_height(t: &Theme) -> f32 {
        font::line_height(t.type_scale.heading) + t.spacing.s2
    }
    fn height(&self, wide: f32, ctx: &UiContext<'_>) -> f32 {
        let (t, s) = (ctx.theme, ctx.theme.spacing);
        if self.items.is_empty() {
            let button = if self.start.is_empty() {
                0.
            } else {
                s.s4 + ctx.control_height()
            };
            return s.s8 * 3. + font::line_height(t.type_scale.copy) + s.s3 + button;
        }
        let gap = s.s4 * 2.;
        let items: f32 = self
            .items
            .iter()
            .map(|i| self.item_heights(i, wide, ctx).0 + gap)
            .sum();
        let extras = self.extras.len() as f32 * Self::extra_height(t);
        let pay = if self.pay.is_empty() {
            0.
        } else {
            s.s4 + self.pay_height(ctx)
        };
        items - gap * 0.5 + s.s3 + extras + Self::total_height(t) + pay
    }
    fn pay_height(&self, ctx: &UiContext<'_>) -> f32 {
        ctx.control_height().max(ctx.theme.control_heights.lg)
    }
}
impl Widget for Basket {
    fn id(&self) -> WidgetId {
        self.id
    }
    fn measure(&self, c: Constraints, ctx: &UiContext<'_>) -> Size {
        let wide = c.max_width.min(ctx.theme.spacing.s8 * 18.);
        c.constrain(Size::new(wide, self.height(wide, ctx).ceil()))
    }
    fn fills_width(&self) -> bool {
        true
    }
    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        let (t, p, s) = (ctx.theme, &ctx.theme.palette, ctx.theme.spacing);
        self.bounds = r;
        self.controls.start();
        self.lines.clear();
        if t.motion.reduced {
            self.roll.snap_to(1.);
        }
        let mut children = Vec::new();
        let mut y = r.y;
        let step = Self::step_height(ctx);
        for i in 0..self.items.len() {
            let item = &self.items[i];
            let (high, below) = self.item_heights(item, r.width, ctx);
            let at = Rect::new(r.x, y, r.width, high);
            y += high + s.s4 * 2.;
            let name = |words: &str| words.replace("{}", &item.name);
            let mut words = item.name.clone();
            if item.removed {
                let size = t.type_scale.copy;
                let wide = font::measure_text(&self.words.undo, size, FontWeight::Medium).width;
                let wide = (wide + s.s3 * 2.).ceil().max(step);
                let undo = Rect::new(at.right() - wide, at.y, wide, high);
                self.controls.add(
                    i * 4 + UNDO,
                    undo,
                    self.words.undo.clone(),
                    Deed::Press,
                    true,
                );
                words = name(&self.words.removed);
            } else {
                let x = at.x + Self::inset(item, ctx);
                let less = Rect::new(x, at.bottom() - below - step, step, step);
                let count = s.s8;
                let more = Rect::new(less.right() + count, less.y, step, step);
                let less_name = if item.count > 1 {
                    name(&self.words.fewer)
                } else {
                    name(&self.words.remove)
                };
                let more_name = name(&self.words.more);
                let can = item.count < item.most;
                self.controls
                    .add(i * 4 + LESS, less, less_name, Deed::Press, true);
                self.controls
                    .add(i * 4 + MORE, more, more_name, Deed::Press, can);
                for more in [&item.text, &item.note] {
                    if !more.is_empty() {
                        words = format!("{words}, {more}");
                    }
                }
                words = format!("{words}, {}, {}", item.count, (self.money)(item.sum()));
            }
            let node = LayoutNode::new(self.id, &words, WidgetRole::Text, at)
                .with_semantics(Semantics::new(AccessRole::ListItem).named(&words));
            children.push(node.with_contrast(p.text, p.bg, false));
            self.lines.push(at);
        }
        if self.items.is_empty() {
            let line = font::line_height(t.type_scale.copy);
            let at = Rect::new(r.x, r.y + s.s8 * 2.5, r.width, line);
            children.push(LayoutNode::new(
                self.id,
                &self.words.empty,
                WidgetRole::Text,
                at,
            ));
            if !self.start.is_empty() {
                let size = t.type_scale.copy;
                let wide = font::measure_text(&self.start, size, FontWeight::Medium).width;
                let wide = (wide + s.s4 * 2.).ceil().min(r.width);
                let x = r.center().x - wide * 0.5;
                let at = Rect::new(x, at.bottom() + s.s4, wide, ctx.control_height());
                self.controls
                    .add(START, at, self.start.clone(), Deed::Press, true);
            }
        } else {
            y += s.s3 - s.s4;
            for (name, price) in &self.extras {
                let at = Rect::new(r.x, y, r.width, Self::extra_height(t));
                let words = format!("{name}, {}", (self.money)(*price));
                children.push(LayoutNode::new(self.id, words, WidgetRole::Text, at));
                y = at.bottom();
            }
            let at = Rect::new(r.x, y, r.width, Self::total_height(t));
            let words = format!("{}, {}", self.words.total, (self.money)(self.total()));
            children.push(
                LayoutNode::new(self.id, &words, WidgetRole::Text, at)
                    .with_semantics(Semantics::new(AccessRole::Status).named(&words)),
            );
            y = at.bottom() + s.s4;
            if !self.pay.is_empty() {
                let at = Rect::new(r.x, y, r.width, self.pay_height(ctx));
                let can = self.count() > 0;
                self.controls
                    .add(PAY, at, self.pay.clone(), Deed::Press, can);
            }
        }
        // The buttons of an item belong to its line.
        let mut nodes = self.controls.nodes();
        for (item, at) in children.iter_mut().zip(&self.lines) {
            let (own, rest) = (nodes.into_iter()).partition(|n| at.contains(n.bounds.center()));
            nodes = rest;
            item.children = own;
        }
        children.extend(nodes);
        LayoutNode::new(self.id, "Basket", WidgetRole::Container, r)
            .with_semantics(Semantics::new(AccessRole::Group).named("Basket"))
            .with_children(children)
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let (t, p, s) = (ctx.theme, &ctx.theme.palette, ctx.theme.spacing);
        let r = self.bounds;
        let size = t.type_scale.copy;
        if self.items.is_empty() {
            let o = Point::new(r.center().x, r.y + s.s8 * 1.25);
            paint_bag(c, o, s.s8, t);
            let line = font::line_height(size);
            let at = Rect::new(r.x, r.y + s.s8 * 2.5, r.width, line);
            line_label(
                c,
                at,
                &self.words.empty,
                size,
                FontWeight::Regular,
                p.muted,
                true,
            );
            if self.controls.has(START) {
                let look = self.controls.look(self.id, START, ctx);
                let at = self.controls.rect(START);
                button(c, at, &self.start, (Tone::Quiet, look, true), t);
            }
            return;
        }
        let line = t.border_width();
        for (i, at) in self.lines.iter().enumerate() {
            self.paint_item(c, i, *at, ctx);
            let rule = Rect::new(r.x, at.bottom() + s.s4 - line, r.width, line);
            c.fill_rect(rule, p.border_subtle);
        }
        let end = self.lines.last().map_or(r.y, |l| l.bottom());
        let mut y = end + s.s4 + s.s3;
        for (name, price) in &self.extras {
            let at = Rect::new(r.x, y, r.width, font::line_height(size));
            y += Self::extra_height(t);
            line_label(c, at, name, size, FontWeight::Regular, p.muted, false);
            let ink = if *price < 0 { p.success } else { p.text };
            let words = (self.money)(*price);
            super::text(c, t, at, &words, (size, FontWeight::Medium), ink, 1.);
        }
        let size = t.type_scale.heading;
        let at = Rect::new(r.x, y + s.s1, r.width, font::line_height(size));
        let name = &self.words.total;
        let small = t.type_scale.copy_lg;
        line_label(c, at, name, small, FontWeight::SemiBold, p.text, false);
        self.paint_total(c, t, at, size, p.text);
        if self.controls.has(PAY) {
            let look = self.controls.look(self.id, PAY, ctx);
            let can = self.controls.enabled(PAY);
            let at = self.controls.rect(PAY);
            button(c, at, &self.pay, (Tone::Main, look, can), t);
        }
    }
    fn wants_tick(&self) -> bool {
        self.roll.value() < 1.
    }
    fn handle_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        if let Event::Tick { dt_ms } = *e {
            let before = self.roll.value();
            self.roll.set_target(1., &ctx.theme.motion);
            self.roll.advance(dt_ms, &ctx.theme.motion);
            return EventResponse {
                needs_repaint: before != self.roll.value(),
                request_tick: self.wants_tick(),
                ..EventResponse::IGNORED
            };
        }
        let (mut response, act) = self.controls.event(self.id, e, ctx);
        if let Some(act) = act {
            self.act(act, ctx);
        }
        response.request_tick |= self.wants_tick();
        response
    }
    part_access!();
}
/// A bag with nothing in it.
fn paint_bag(c: &mut Canvas<'_>, o: Point, side: f32, t: &Theme) {
    let (p, w) = (&t.palette, t.focus_width);
    let ink = p.border_strong;
    let body = Rect::new(o.x - side * 0.5, o.y - side * 0.3, side, side * 0.85);
    c.stroke_rounded_rect(body, CornerRadii::all(t.radii.md), w, ink);
    let grip = Rect::new(
        o.x - side * 0.24,
        o.y - side * 0.62,
        side * 0.48,
        side * 0.64,
    );
    c.push_clip(Rect {
        height: side * 0.32 + w,
        ..grip.inflate(w)
    });
    c.stroke_rounded_rect(grip, CornerRadii::all(grip.width * 0.5), w, ink);
    c.pop_clip();
}
impl Basket {
    fn paint_item(&self, c: &mut Canvas<'_>, i: usize, r: Rect, ctx: &UiContext<'_>) {
        let (t, p, s) = (ctx.theme, &ctx.theme.palette, ctx.theme.spacing);
        let item = &self.items[i];
        let size = t.type_scale.copy;
        if item.removed {
            let key = i * 4 + UNDO;
            let undo = self.controls.rect(key);
            let look = self.controls.look(self.id, key, ctx);
            let words = self.words.removed.replace("{}", &item.name);
            let at = Rect {
                width: (undo.x - r.x - s.s2).max(0.),
                ..r
            };
            line_label(c, at, &words, size, FontWeight::Regular, p.muted, false);
            button(c, undo, &self.words.undo, (Tone::Plain, look, true), t);
            return;
        }
        if let Some(data) = item.picture() {
            let side = Self::side(ctx);
            let picture = Rect::new(r.x, r.y, side, side);
            let round = CornerRadii::all(t.radii.lg);
            c.fill_rounded_rect(picture, round, p.surface_sunken);
            let (w, h) = (data.width() as f32, data.height() as f32);
            let k = (side / w).max(side / h);
            let o = picture.center();
            let map = Rect::new(o.x - w * k * 0.5, o.y - h * k * 0.5, w * k, h * k);
            c.draw_shared_image(data, map, picture, round, 1.);
        }
        let x = r.x + Self::inset(item, ctx);
        let price = self.price_width(item, t);
        let words_wide = r.right() - x - price - s.s2;
        let name = wrap(&item.name, (size, FontWeight::SemiBold), words_wide);
        let high = name.size.height;
        let at = Rect::new(x, r.y, words_wide, high);
        draw_lines(c, &name, at, name.lines.len(), p.text);
        let line = font::line_height(size);
        let sum = (self.money)(item.sum());
        let at = Rect::new(r.right() - price, r.y, price, line);
        super::text(c, t, at, &sum, (size, FontWeight::SemiBold), p.text, 1.);
        if !item.text.is_empty() {
            let detail = wrap(&item.text, (size, FontWeight::Regular), r.right() - x);
            let at = Rect::new(x, r.y + high, r.right() - x, detail.size.height);
            draw_lines(c, &detail, at, detail.lines.len(), p.muted);
        }
        // Minus, how many, plus.
        let (less, more) = (i * 4 + LESS, i * 4 + MORE);
        let (a, b) = (self.controls.rect(less), self.controls.rect(more));
        let frame = Rect::new(a.x, a.y, b.right() - a.x, a.height);
        let round = CornerRadii::all(t.radii.control().min(frame.height * 0.5));
        c.fill_rounded_rect(frame, round, p.surface_sunken);
        for (key, at) in [(less, a), (more, b)] {
            let look = self.controls.look(self.id, key, ctx);
            let can = self.controls.enabled(key);
            if can && (look.hover || look.press) {
                c.fill_rounded_rect(at, round, plate(look, p.surface_sunken, t));
            }
            ring(c, at, round, look, t);
            let icon = match key % 4 {
                MORE => IconName::Plus,
                _ if item.count == 1 => IconName::Trash,
                _ => IconName::Minus,
            };
            let ink = if can { p.text } else { p.border_strong };
            draw_icon(c, middle(at, s.s4), icon, t.focus_width * 0.75, ink);
        }
        let at = Rect::new(a.right(), a.y, b.x - a.right(), a.height);
        let count = item.count.to_string();
        line_label(c, at, &count, size, FontWeight::SemiBold, p.text, true);
        let size = t.type_scale.label;
        if Self::note_below(item, r.width, ctx) {
            let words = wrap(&item.note, (size, FontWeight::Medium), r.width);
            let at = Rect::new(r.x, frame.bottom() + s.s2, r.width, words.size.height);
            draw_lines(c, &words, at, words.lines.len(), p.warning);
        } else if !item.note.is_empty() {
            let x = frame.right() + s.s3;
            let at = Rect::new(x, a.y, (r.right() - x).max(0.), a.height);
            line_label(
                c,
                at,
                &item.note,
                size,
                FontWeight::Medium,
                p.warning,
                false,
            );
        }
    }
    /// The total at the right. Digits that changed roll in: up for more, down for less.
    fn paint_total(&self, c: &mut Canvas<'_>, t: &Theme, r: Rect, size: f32, ink: Color) {
        let weight = FontWeight::SemiBold;
        let now = (self.money)(self.total());
        let k = self.roll.value();
        if k >= 1. {
            super::text(c, t, r, &now, (size, weight), ink, 1.);
            return;
        }
        let digit = ('0'..='9')
            .map(|d| font::measure_text(&d.to_string(), size, weight).width)
            .fold(0., f32::max);
        let wide = |ch: char| {
            if ch.is_ascii_digit() {
                digit
            } else {
                font::measure_text(&ch.to_string(), size, weight).width
            }
        };
        let mut x = r.right();
        let mut old = self.before.chars().rev();
        let way = if self.falls { -1. } else { 1. };
        c.push_clip(r);
        for ch in now.chars().rev() {
            let before = old.next();
            let own = wide(ch);
            x -= own;
            let at = Rect::new(x, r.y, own + 1., r.height);
            if before == Some(ch) {
                line_label(c, at, &ch.to_string(), size, weight, ink, true);
                continue;
            }
            let move_by = |y: f32| Rect {
                y: r.y + y * r.height,
                ..at
            };
            let into = move_by((1. - k) * way);
            line_label(
                c,
                into,
                &ch.to_string(),
                size,
                weight,
                ink.with_alpha(k),
                true,
            );
            if let Some(before) = before {
                let out = move_by(-k * way);
                let ink = ink.with_alpha(1. - k);
                line_label(c, out, &before.to_string(), size, weight, ink, true);
            }
        }
        c.pop_clip();
    }
}
