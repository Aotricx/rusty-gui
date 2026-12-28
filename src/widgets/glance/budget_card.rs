//! What may still be spent until payday: a stack of coins for every day until then.
use super::home_parts::{
    Act, Controls, DETAIL, Deed, PICTURE, TITLE, along, card_access, card_methods, light, paper,
    text, tick, warm,
};
use super::time_parts::{oval, slider};
use super::{GlanceCard, GlanceSize, GlanceState};
use crate::{AccessAction, font, prelude::*};

/// Money that goes away before payday, such as a rent.
#[derive(Clone, Debug, PartialEq)]
pub struct ComingBill {
    name: String,
    amount: f64,
    days: u16,
}
impl ComingBill {
    /// What it is, how much, and in how many days.
    pub fn new(name: impl Into<String>, amount: f64, in_days: u16) -> Self {
        Self {
            name: name.into(),
            amount: if amount.is_finite() {
                amount.max(0.)
            } else {
                0.
            },
            days: in_days,
        }
    }
}

/// The words of a [`BudgetCard`].
#[derive(Clone, Debug)]
pub struct BudgetWords {
    /// Behind the money for one day: "a day".
    pub a_day: String,
    /// What the free money is: "free to spend".
    pub free: String,
    /// Said when the bills are more than there is.
    pub short: String,
    /// Name of the control that tries out a price.
    pub what_if: String,
    /// An amount of money, with its currency.
    pub money: fn(f64) -> String,
    /// How long it is until payday: "12 days to payday".
    pub until: fn(u16) -> String,
    /// How long it is until a bill: "in 3 days".
    pub due: fn(u16) -> String,
    /// What would be left for each day after a purchase: "Spend 60: 18 a day".
    pub after: fn(&str, &str) -> String,
}
impl Default for BudgetWords {
    fn default() -> Self {
        Self {
            a_day: "a day".into(),
            free: "free to spend".into(),
            short: "Bills are higher".into(),
            what_if: "Try a price".into(),
            money: |v| {
                let sign = if v <= -0.5 { "−" } else { "" };
                format!("{sign}{:.0}", v.abs())
            },
            until: |days| match days {
                0 | 1 => "Payday tomorrow".into(),
                n => format!("{n} days to payday"),
            },
            due: |days| match days {
                0 => "today".into(),
                1 => "tomorrow".into(),
                n => format!("in {n} days"),
            },
            after: |price, left| format!("Spend {price}: {left} a day"),
        }
    }
}

const PRICE: usize = 0;
/// Bills that have a row in the large layout.
const ROWS: usize = 2;

/// How much money is free until payday, what that is for each day, and which bills still come.
///
/// The card divides what you give it. It knows nothing of accounts.
#[derive(Debug)]
pub struct BudgetCard {
    id: WidgetId,
    card: GlanceCard,
    balance: f64,
    days: u16,
    planned: Option<f64>,
    bills: Vec<ComingBill>,
    words: BudgetWords,
    controls: Controls,
    track: Rect,
    rows: Rect,
    /// A price that a person tries out.
    price: f64,
    /// What is drawn of [`Self::part`].
    high: Animated<f32>,
}
impl BudgetCard {
    /// The money there is, and the days until payday with today.
    pub fn new(balance: f64, days: u16) -> Self {
        Self {
            id: WidgetId::next(),
            card: GlanceCard::new(),
            balance: if balance.is_finite() { balance } else { 0. },
            days: days.max(1),
            planned: None,
            bills: Vec::new(),
            words: BudgetWords::default(),
            controls: Controls::default(),
            track: Rect::ZERO,
            rows: Rect::ZERO,
            price: 0.,
            high: Animated::new(0., Pace::Slow, Easing::EaseOutCubic),
        }
    }
    /// What a day was meant to have. A line on the picture shows it.
    #[must_use]
    pub fn with_planned(mut self, a_day: f64) -> Self {
        self.planned = Some(a_day).filter(|x| x.is_finite() && *x > 0.);
        self
    }
    /// The bills until payday. Their money is not free.
    #[must_use]
    pub fn with_bills(mut self, bills: impl IntoIterator<Item = ComingBill>) -> Self {
        self.bills = bills.into_iter().collect();
        self.bills.sort_by_key(|b| b.days);
        self
    }
    /// Your own words and the currency.
    #[must_use]
    pub fn with_words(mut self, words: BudgetWords) -> Self {
        self.words = words;
        self
    }
    /// The money there is changed, or a day went by.
    pub fn set_balance(&mut self, balance: f64, days: u16) {
        if balance.is_finite() {
            self.balance = balance;
        }
        self.days = days.max(1);
        self.price = self.price.min(self.free().max(0.));
    }
    /// The money without the bills to come. Below zero there is not enough for them.
    #[must_use]
    pub fn free(&self) -> f64 {
        self.balance - self.bills.iter().map(|b| b.amount).sum::<f64>()
    }
    /// What may be spent on each day until payday.
    #[must_use]
    pub fn a_day(&self) -> f64 {
        self.free().max(0.) / f64::from(self.days)
    }
    /// The price a person tries out, or 0.
    #[must_use]
    pub fn tried(&self) -> f64 {
        self.price
    }
    /// Tries out a price, such as the one a person just looked at. It is never more than is free.
    pub fn set_price(&mut self, price: f64) {
        if price.is_finite() {
            self.price = price.clamp(0., self.free().max(0.));
        }
    }
    card_methods!();

    fn after(&self) -> f64 {
        (self.free() - self.price).max(0.) / f64::from(self.days)
    }
    /// The step of a price: 1, 5, 10, 50 and so on, about fifty to the end.
    fn step(&self) -> f64 {
        let about = (self.free() / 50.).max(1e-6);
        let ten = 10_f64.powf(about.log10().floor());
        let steps = [1., 2., 5., 10.].map(|k| k * ten);
        steps.into_iter().find(|s| *s >= about).unwrap_or(about)
    }
    fn act(&mut self, act: Act) {
        let most = self.free().max(0.);
        let step = self.step();
        let to = match act {
            Act::Drag(_, pos) => along(self.track, pos.x) * most,
            // The hand leaves, and the price goes back with it.
            Act::Drop(_) | Act::Undo(_) => 0.,
            Act::Step(_, n) => self.price + n * step,
            Act::End(_, last) => f64::from(u8::from(last)) * most,
            Act::Set(_, v) => v,
            Act::Press(_) => return,
        };
        self.price = ((to / step).round() * step).clamp(0., most);
    }
    /// Coins in the stack of a day that is as good as planned.
    fn full(&self) -> f32 {
        match self.card.size() {
            GlanceSize::Large => 14.,
            _ => 7.,
        }
    }
    /// What a day has, as a part of what was planned for it.
    fn part(&self) -> f32 {
        if !self.known() {
            return 0.;
        }
        let whole = self.planned.unwrap_or(self.a_day()).max(1e-9);
        (self.after() / whole).clamp(0., 1.4) as f32
    }
    fn say(&self, v: f64) -> String {
        if self.card.state().has_value() {
            (self.words.money)(v)
        } else {
            "–".into()
        }
    }
    fn known(&self) -> bool {
        self.card.state().has_value()
    }
    fn a_day_words(&self) -> String {
        format!("{} {}", self.say(self.after()), self.words.a_day)
    }
    fn about(&self) -> String {
        if self.free() < 0. {
            self.words.short.clone()
        } else {
            self.words.free.clone()
        }
    }
    fn summary(&self) -> String {
        let mut parts = Vec::new();
        if self.known() {
            parts.push(format!("{} {}", self.say(self.free()), self.about()));
            parts.push(self.a_day_words());
            parts.push((self.words.until)(self.days));
            for bill in &self.bills {
                let due = (self.words.due)(bill.days);
                parts.push(format!("{} {} {due}", bill.name, self.say(bill.amount)));
            }
        }
        parts.extend(self.card.state().words().map(Into::into));
        crate::untrusted::display_text(&parts.join(", ")).into_owned()
    }

    fn arrange(&mut self, r: Rect, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        let (s, a) = (t.spacing, t.type_scale);
        let size = self.card.begin(r, ctx);
        let (area, inner) = (
            r.inset(Insets::all(GlanceCard::margin(t))),
            self.card.content(t),
        );
        let copy = font::line_height(a.copy);
        self.track = Rect::ZERO;
        self.rows = Rect::ZERO;
        let (picture, title, detail);
        match size {
            GlanceSize::Small => {
                let (first, second) = (font::line_height(a.copy_lg), font::line_height(a.meta));
                let y = inner.bottom() - first - s.s0_5 - second;
                picture = Rect::new(area.x, area.y, area.width, y - s.s2 - area.y);
                title = Rect::new(inner.x, y, inner.width, first);
                detail = Rect::new(inner.x, title.bottom() + s.s0_5, inner.width, second);
            }
            GlanceSize::Medium => {
                // The money lies along the whole card, and the words stand above it.
                title = Rect::new(inner.x, inner.y, inner.width, font::line_height(a.display));
                detail = Rect::new(inner.x, title.bottom(), inner.width, copy);
                let y = detail.bottom() + s.s2;
                picture = Rect::new(area.x, y, area.width, area.bottom() - y);
            }
            GlanceSize::Large => {
                let mut bottom = inner.bottom();
                let rows = self.bills.len().min(ROWS) as f32;
                if rows > 0. {
                    let high = rows * (copy + s.s0_5);
                    self.rows = Rect::new(inner.x, bottom - high, inner.width, high);
                    bottom = self.rows.y - s.s2;
                }
                let high = s.s6;
                self.track = Rect::new(inner.x, bottom - high, inner.width, high);
                let y = self.track.y - s.s1 - copy;
                detail = Rect::new(inner.x, y, inner.width, copy);
                picture = Rect::new(area.x, area.y, area.width, y - s.s2 - area.y);
                title = Rect::new(
                    picture.x + s.s2,
                    picture.y + s.s2,
                    picture.width - s.s4,
                    font::line_height(a.display),
                );
            }
        }
        for (key, place) in [(PICTURE, picture), (TITLE, title), (DETAIL, detail)] {
            self.card.part(key, place, ctx);
        }
        self.controls.start();
        if !self.track.is_empty() {
            let most = self.free().max(0.);
            let said = self.tries();
            let on = self.known() && most > 0.;
            let end = if most > 0. { most } else { 1. };
            let deed = Deed::Turn([self.price, 0., end, self.step()], said);
            let name = self.words.what_if.clone();
            // The line above it belongs to it, so that a finger finds it.
            let place = Rect::new(
                inner.x,
                detail.y,
                inner.width,
                self.track.bottom() - detail.y,
            );
            self.controls.add(PRICE, place, name, deed, on);
        }
    }
    /// What the line above the price says.
    fn tries(&self) -> String {
        if self.price > 0. {
            let (price, left) = (self.say(self.price), self.say(self.after()));
            (self.words.after)(&price, &left)
        } else {
            self.words.what_if.clone()
        }
    }

    fn paint_scene(&self, c: &mut Canvas<'_>, r: Rect, t: &Theme) {
        let state = self.card.state();
        let dark = t.mode == ThemeMode::Dark;
        let n = &t.palette.neutral_scale;
        let size = self.card.size();
        let gold = state.tint(warm(t, 0.02), t);
        let wall = n.step(if dark { 1 } else { 3 });
        let wall = wall.mix(gold, if dark { 0.07 } else { 0.16 });
        c.fill_rect(r, wall);
        let small = size == GlanceSize::Small;
        let days = usize::from(self.days);
        // Small has today and the days after it behind, the others as many as there is room for.
        let least = 21.;
        let room = if small {
            3
        } else {
            ((r.width - 24.) / least) as usize
        };
        let shown = days.min(room);
        let wide = if small {
            r.width * 0.3
        } else {
            ((r.width - 16.) / shown as f32).min(r.height * 0.42)
        };
        let half = (wide * 0.43).min(if small { 24. } else { 19. });
        let floor = r.bottom() - half * 0.55 - t.spacing.s1_5;
        let top = floor - half * 1.1;
        let table = Rect::new(r.x, top, r.width, r.bottom() - top);
        c.fill_rect(table, n.step(if dark { 3 } else { 1 }));
        let first = r.center().x - wide * (shown as f32 - 1.) * 0.5;
        let place = |i: usize| -> (Point, f32) {
            if small {
                // One in front and two behind it.
                let at = [(0.42, 0., 1.), (0.74, -0.34, 0.8), (0.95, -0.55, 0.66)][i.min(2)];
                (Point::new(r.x + r.width * at.0, floor + half * at.1), at.2)
            } else {
                (Point::new(first + wide * i as f32, floor), 1.)
            }
        };
        let words = match size {
            GlanceSize::Large => r.height * 0.42,
            _ => r.height * 0.1,
        };
        let full = self.full();
        let coin = ((floor - half * 0.5 - r.y - words) / (full * 1.3)).min(half * 0.42);
        let (today, scale) = place(0);
        let glow = Point::new(today.x, today.y - coin * full * 0.5 * scale);
        let reach = r.height * 0.85;
        let strength = if dark { 0.4 } else { 0.5 };
        light(c, r, 0., glow, Point::new(reach, reach), gold, strength);
        if !self.known() {
            return;
        }
        if self.planned.is_some() && !small {
            // What a day was meant to have.
            let y = floor - full * coin;
            let (from, to) = (r.x + t.spacing.s2, r.right() - t.spacing.s2);
            let ink = t.palette.muted.with_alpha(0.7);
            let mut x = from;
            while x < to {
                c.draw_line(Point::new(x, y), Point::new((x + 4.).min(to), y), 1., ink);
                x += 8.;
            }
        }
        let high = self.high.value() * full;
        for i in (0..shown).rev() {
            let (foot, scale) = place(i);
            let last = i + 1 == shown && days > shown;
            // The days after today go into the distance.
            let far = if i == 0 {
                0.
            } else {
                0.22 + 0.2 * i as f32 / shown as f32
            };
            let far = if last { 0.62 } else { far };
            let metal = gold.mix(wall, far);
            stack(c, foot, (half * scale, coin * scale), high, metal, i, t);
            let bill = self.bills.iter().any(|b| usize::from(b.days) == i);
            if bill && !small {
                let up = floor - high.max(0.) * coin;
                // Over a high stack it hangs down in front of the coins.
                let y = (up - half * 0.7).max(r.y + t.spacing.s1 + half * 1.5);
                self.paint_note(c, Point::new(foot.x, y), half, t);
            }
        }
    }
    /// A slip of paper over the day a bill comes.
    fn paint_note(&self, c: &mut Canvas<'_>, foot: Point, half: f32, t: &Theme) {
        let state = self.card.state();
        let dark = t.mode == ThemeMode::Dark;
        let shade = t.palette.neutral_scale.step(if dark { 1 } else { 12 });
        let sheet = state.tint(paper(t), t);
        let (w, h) = (half * 1.15, half * 1.5);
        let (x, y) = (foot.x - w * 0.5, foot.y - h);
        let mut points = vec![Point::new(x, y), Point::new(x + w, y)];
        for i in 0..=6 {
            let up = if i % 2 == 0 { 0. } else { -h * 0.12 };
            points.push(Point::new(x + w * (1. - i as f32 / 6.), foot.y + up));
        }
        let below: Vec<_> = points
            .iter()
            .map(|p| Point::new(p.x + 1., p.y + 1.5))
            .collect();
        c.fill_polygon(&below, shade.with_alpha(0.25));
        c.fill_polygon(&points, sheet);
        for (i, long) in [0.7, 0.5, 0.6].into_iter().enumerate() {
            let y = y + h * (0.22 + 0.2 * i as f32);
            let from = Point::new(x + w * 0.16, y);
            let to = Point::new(from.x + w * long, y);
            c.draw_line(from, to, (h * 0.07).max(0.8), shade.with_alpha(0.45));
        }
    }
    fn paint_words(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>, seen: f32) {
        let t = ctx.theme;
        let (p, a) = (&t.palette, t.type_scale);
        let state = self.card.state();
        let bold = FontWeight::SemiBold;
        let ink = state.ink(t);
        let (title, detail) = (self.card.drawn(TITLE), self.card.drawn(DETAIL));
        let regular = (a.copy, FontWeight::Regular);
        let live = state.is_live();
        match self.card.size() {
            GlanceSize::Small => {
                let words = self.a_day_words();
                let words = if self.known() { words } else { "–".into() };
                text(c, t, title, &words, (a.copy_lg, bold), ink, 0.);
                let below = if self.free() < 0. {
                    self.words.short.clone()
                } else {
                    (self.words.until)(self.days)
                };
                self.card
                    .paint_detail(c, detail, &below, a.meta, p.muted, t);
            }
            GlanceSize::Medium => {
                let value = self.say(self.free());
                text(c, t, title, &value, (a.display, bold), ink, 0.);
                self.card
                    .paint_detail(c, detail, &self.about(), a.copy, p.muted, t);
                if live {
                    let each = self.a_day_words();
                    text(
                        c,
                        t,
                        title,
                        &each,
                        (a.heading, bold),
                        ink.with_alpha(seen),
                        1.,
                    );
                    let until = (self.words.until)(self.days);
                    text(c, t, detail, &until, regular, p.muted.with_alpha(seen), 1.);
                }
            }
            GlanceSize::Large => {
                let value = self.say(self.free());
                text(c, t, title, &value, (a.display, bold), ink, 0.);
                let below = Rect::new(title.x, title.bottom(), title.width, detail.height);
                let words = (a.copy, FontWeight::Medium);
                let on = p.text.with_alpha(seen);
                self.card
                    .paint_detail(c, below, &self.about(), a.copy, on, t);
                if live {
                    let each = self.a_day_words();
                    text(
                        c,
                        t,
                        title,
                        &each,
                        (a.heading, bold),
                        ink.with_alpha(seen),
                        1.,
                    );
                    text(c, t, below, &(self.words.until)(self.days), words, on, 1.);
                }
                let tries = if self.price > 0. { p.text } else { p.muted };
                text(
                    c,
                    t,
                    detail,
                    &self.tries(),
                    words,
                    tries.with_alpha(seen),
                    0.,
                );
                let most = self.free().max(1e-9);
                let at = (self.price / most) as f32;
                let look = self.controls.look(self.id, PRICE, ctx);
                let tone = state.tint(warm(t, 0.12), t);
                let on = self.known() && self.free() > 0.;
                slider(c, self.track, [0., at], (tone, on), (look, seen), t);
                self.paint_rows(c, t, seen);
            }
        }
    }
    fn paint_rows(&self, c: &mut Canvas<'_>, t: &Theme, seen: f32) {
        let (p, a, s) = (&t.palette, t.type_scale, t.spacing);
        let rows = self.bills.len().min(ROWS);
        if rows == 0 || !self.known() {
            return;
        }
        let high = self.rows.height / rows as f32;
        let regular = (a.copy, FontWeight::Regular);
        let (ink, muted) = (p.text.with_alpha(seen), p.muted.with_alpha(seen));
        let left = self.bills.len() - rows;
        let measure = |bill: &ComingBill| {
            let amount = self.say(bill.amount);
            font::measure_text(&amount, a.copy, FontWeight::Medium)
                .width
                .ceil()
                + 1.
        };
        let wide = self.bills.iter().take(rows).map(measure).fold(0., f32::max);
        for (i, bill) in self.bills.iter().take(rows).enumerate() {
            let row = Rect::new(
                self.rows.x,
                self.rows.y + high * i as f32,
                self.rows.width,
                high,
            );
            let amount = self.say(bill.amount);

            text(c, t, row, &amount, (a.copy, FontWeight::Medium), ink, 1.);
            let mut due = (self.words.due)(bill.days);
            if i + 1 == rows && left > 0 {
                due = format!("{due} · +{left}");
            }
            let after = font::measure_text(&due, a.copy, regular.1).width.ceil() + 1.;
            let place = Rect::new(row.right() - wide - s.s3 - after, row.y, after, high);
            text(c, t, place, &due, regular, muted, 0.);
            let name = Rect::new(row.x, row.y, (place.x - s.s2 - row.x).max(0.), high);
            text(c, t, name, &bill.name, regular, ink, 0.);
        }
    }
}

/// A stack of coins, seen a little from above. The last coin may be a part of one.
fn stack(
    c: &mut Canvas<'_>,
    foot: Point,
    (half, thick): (f32, f32),
    coins: f32,
    metal: Color,
    seed: usize,
    t: &Theme,
) {
    const FLAT: f32 = 0.34;
    let dark = t.mode == ThemeMode::Dark;
    let shade = t.palette.neutral_scale.step(if dark { 1 } else { 12 });
    let below = Point::new(foot.x + half * 0.05, foot.y + half * 0.06);
    let seen = if dark { 0.5 } else { 0.16 };
    oval(c, below, half * 1.12, FLAT, shade.with_alpha(seen));
    let (rim, face) = (metal.mix(shade, 0.26), metal.mix(paper(t), 0.18));
    let whole = coins.max(0.).ceil() as usize;
    for i in 0..whole {
        let part = (coins - i as f32).min(1.);
        // They do not lie exactly on each other.
        let shift = ((i * 7 + seed * 3) % 5) as f32 / 4. - 0.5;
        // The last one is as thick as the money that is left for it.
        let high = thick * part.max(0.12);
        let at = Point::new(foot.x + shift * half * 0.13, foot.y - thick * i as f32);
        let up = Point::new(at.x, at.y - high * 0.86);
        let mut side = Vec::with_capacity(50);
        for k in 0..=24 {
            let turn = std::f32::consts::PI * k as f32 / 24.;
            let (x, y) = (turn.cos() * half, turn.sin() * half * FLAT);
            side.push(Point::new(at.x + x, at.y + y));
        }
        for k in (0..=24).rev() {
            let turn = std::f32::consts::PI * k as f32 / 24.;
            let (x, y) = (turn.cos() * half, turn.sin() * half * FLAT);
            side.push(Point::new(up.x + x, up.y + y));
        }
        c.fill_polygon(&side, rim);
        // Light on the left of the rim.
        let mark = |k: f32| {
            let turn = std::f32::consts::PI * k;
            Point::new(
                up.x + turn.cos() * half,
                at.y + turn.sin() * half * FLAT - high * 0.43,
            )
        };
        c.draw_line(mark(0.66), mark(0.8), high * 0.4, face);
        oval(c, up, half, FLAT, face);
        if i + 1 == whole {
            oval(c, up, half * 0.72, FLAT, metal.mix(shade, 0.08));
            let inner = Point::new(up.x, up.y + half * 0.025);
            oval(c, inner, half * 0.64, FLAT, face);
        }
    }
}

impl Widget for BudgetCard {
    fn id(&self) -> WidgetId {
        self.id
    }
    fn measure(&self, c: Constraints, _: &UiContext<'_>) -> Size {
        self.card.measure(c)
    }
    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        if self.card.bounds().is_empty() {
            let part = self.part();
            self.high.snap_to(part);
        }
        self.arrange(r, ctx);
        let p = &ctx.theme.palette;
        let name = self.summary();
        LayoutNode::new(self.id, &name, WidgetRole::Surface, r)
            .with_semantics(Semantics::new(AccessRole::Group).named(&name))
            .with_contrast(p.muted, p.surface, false)
            .with_children(self.controls.nodes())
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        self.card.paint_card(c, t);
        c.push_clip(self.card.open_area(c.current_clip(), t));
        let picture = self.card.drawn(PICTURE);
        self.card
            .paint_picture(c, picture, None, t, |c, r| self.paint_scene(c, r, t));
        self.paint_words(c, ctx, self.seen(t));
        c.pop_clip();
    }
    fn wants_tick(&self) -> bool {
        self.card.is_moving() || self.high.value() != self.part()
    }
    fn handle_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        let (mut response, act) = self.controls.event(self.id, e, ctx);
        if let Some(act) = act {
            self.act(act);
        }
        if let Event::Tick { dt_ms } = e {
            response.needs_repaint |= self.card.advance(*dt_ms, &ctx.theme.motion);
        }
        let part = self.part();
        response = response.merge(tick(&mut self.high, part, e, ctx.theme));
        response.request_tick |= self.wants_tick();
        response
    }
    card_access!();
}
