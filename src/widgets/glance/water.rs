//! Water through the day: the card is the vessel, and it fills.
use super::home_parts::{
    Act, Controls, Deed, card_access, card_methods, ink_on, round_button, text, well,
};
use super::{GlanceCard, GlanceSize, GlanceState, draw_icon, glance_color, reading};
use crate::widgets::data_viz::Fill;
use crate::{AccessAction, font, prelude::*, untrusted::display_text};
use std::f32::consts::TAU;

const TANK: usize = 0;
const NUMBER: usize = 1;
const DETAIL: usize = 2;
const ADD: usize = 10;
const UNDO: usize = 20;
/// Milliseconds until the water is calm again.
const CALM: f32 = 1800.;
/// The part of the vessel that a reached goal fills. The rest is room for the waves.
const FULL: f32 = 0.88;

/// What a person did on a [`WaterDay`]. The card shows it at once.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum WaterAction {
    /// Drank this much.
    Add(f64),
    /// Took this much back, as it was pressed by mistake.
    Undo(f64),
}

/// The words of [`WaterDay`], in English until the app sets others.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WaterWords {
    /// Spoken name of the card.
    pub name: String,
    /// `{goal}` stands for the amount to reach.
    pub goal: String,
    /// Shown when it was reached.
    pub reached: String,
    /// Spoken name of a button. `{amount}` stands for what it adds.
    pub add: String,
    /// Spoken name of the button that takes the last drink back.
    pub undo: String,
    /// Said without a reading.
    pub no_reading: String,
}
impl Default for WaterWords {
    fn default() -> Self {
        Self {
            name: "Water".into(),
            goal: "of {goal}".into(),
            reached: "Goal reached".into(),
            add: "Add {amount}".into(),
            undo: "Take back".into(),
            no_reading: "No reading".into(),
        }
    }
}

type Format = Box<dyn Fn(f64) -> (String, String)>;

/// The water somebody drank today, in three sizes: a card that fills with it, the same with a
/// button for another glass, or with every drink of the day and several amounts to add.
///
/// The water moves for a moment when some is added, and rests otherwise.
///
/// ```
/// use rusty_gui::WaterDay;
/// // At 8:10 and 10:30, in milliliters.
/// let water = WaterDay::new(2000.).with_drinks([(490, 250.), (630, 400.)]);
/// assert_eq!(water.total(), 650.);
/// ```
pub struct WaterDay {
    id: WidgetId,
    card: GlanceCard,
    words: WaterWords,
    goal: f64,
    drinks: Vec<(u16, f64)>,
    /// What was pressed and is not in the app's list yet.
    pressed: Vec<f64>,
    amounts: Vec<f64>,
    level: Fill,
    /// Milliseconds since the last drink.
    since: f32,
    controls: Controls,
    action: Option<WaterAction>,
    format: Format,
}
impl WaterDay {
    card_methods!();
    /// A day with an amount to reach, in any unit.
    #[must_use]
    pub fn new(goal: f64) -> Self {
        Self {
            id: WidgetId::next(),
            card: GlanceCard::new(),
            words: WaterWords::default(),
            goal: if goal.is_finite() { goal.max(0.) } else { 0. },
            drinks: Vec::new(),
            pressed: Vec::new(),
            amounts: vec![250.],
            level: Fill::new(0.),
            since: CALM,
            controls: Controls::default(),
            action: None,
            format: Box::new(|v| (format!("{v:.0}"), "ml".into())),
        }
    }
    /// The drinks of today, each with its minute of the day and its amount.
    #[must_use]
    pub fn with_drinks(mut self, drinks: impl IntoIterator<Item = (u16, f64)>) -> Self {
        self.set_drinks(drinks);
        self.level = Fill::new(self.part());
        self.since = CALM;
        self
    }
    /// Up to three amounts to add. The first one is the button in Medium.
    #[must_use]
    pub fn with_amounts(mut self, amounts: impl IntoIterator<Item = f64>) -> Self {
        let good = amounts.into_iter().filter(|a| a.is_finite() && *a > 0.);
        self.amounts = good.take(3).collect();
        self
    }
    /// Writes an amount as a number and its unit, such as `("1.4", "L")`.
    #[must_use]
    pub fn with_format(mut self, format: impl Fn(f64) -> (String, String) + 'static) -> Self {
        self.format = Box::new(format);
        self
    }
    /// Other words than the English ones.
    #[must_use]
    pub fn with_words(mut self, words: WaterWords) -> Self {
        self.words = words;
        self
    }
    /// The drinks as the app knows them now. They take the place of what was pressed on the card.
    pub fn set_drinks(&mut self, drinks: impl IntoIterator<Item = (u16, f64)>) {
        self.pressed.clear();
        let good = drinks.into_iter().filter(|d| d.1.is_finite() && d.1 > 0.);
        self.drinks = good.map(|(at, much)| (at % 1440, much)).collect();
        self.drinks.sort_by_key(|d| d.0);
        self.aim();
    }
    /// All of today.
    #[must_use]
    pub fn total(&self) -> f64 {
        self.drinks
            .iter()
            .map(|d| d.1)
            .chain(self.pressed.iter().copied())
            // The sum of nothing is a negative zero, which people would read as "-0".
            .fold(0., |all, much| all + much)
    }
    /// What a person did since the last call.
    pub fn take_action(&mut self) -> Option<WaterAction> {
        self.action.take()
    }

    fn part(&self) -> f32 {
        if self.goal > 0. {
            (self.total() / self.goal).clamp(0., 1.) as f32
        } else {
            0.
        }
    }
    fn aim(&mut self) {
        let part = self.part();
        if part != self.level.target {
            self.level.target = part;
            self.since = 0.;
        }
    }
    fn written(&self, amount: f64) -> String {
        let (number, unit) = (self.format)(amount);
        format!("{number} {unit}").trim_end().into()
    }
    fn reached(&self) -> bool {
        self.goal > 0. && self.total() >= self.goal
    }
    fn detail(&self) -> String {
        if self.reached() && self.card.state().has_value() {
            self.words.reached.clone()
        } else {
            self.words.goal.replace("{goal}", &self.written(self.goal))
        }
    }
    fn act(&mut self, act: Act) {
        match act {
            Act::Press(UNDO) => {
                let last = self
                    .pressed
                    .pop()
                    .or_else(|| self.drinks.pop().map(|d| d.1));
                self.action = last.map(WaterAction::Undo);
            }
            Act::Press(key) if key >= ADD => {
                if let Some(amount) = self.amounts.get(key - ADD).copied() {
                    self.pressed.push(amount);
                    self.action = Some(WaterAction::Add(amount));
                    // Even a full vessel answers.
                    self.since = 0.;
                }
            }
            _ => {}
        }
        self.aim();
    }

    fn color(&self, t: &Theme) -> Color {
        let color = glance_color(t, 0).mix(glance_color(t, 2), 0.35);
        self.card.state().tint(color, t)
    }
    /// Height of the water at `x`. `back` is the wave behind.
    fn surface(&self, r: Rect, x: f32, back: bool, t: &Theme) -> f32 {
        let part = self.level.value(t);
        // Room above for the wave, and a little water to see from the first sip on.
        let base = r.bottom() - r.height * FULL * part;
        if part <= 0. {
            return r.bottom() + 1.;
        }
        let (left, high) = (self.unrest(t), self.waves(r, t));
        let turn = if back { 0.42 } else { 0. } - self.since / 900. * left.sqrt();
        let long = if back { 118. } else { 152. };
        base - (TAU * ((x - r.x) / long + turn)).sin() * high - if back { high * 0.9 } else { 0. }
    }
    fn paint_water(&self, c: &mut Canvas<'_>, r: Rect, t: &Theme) {
        let p = &t.palette;
        let color = self.color(t);
        let soft = if t.mode == ThemeMode::Dark {
            0.13
        } else {
            0.09
        };
        c.fill_rect(r, p.surface.mix(color, soft));
        if !self.card.state().has_value() {
            let count = (r.width / t.spacing.s2).floor();
            for i in 0..count as usize {
                let x = r.x + r.width * (i as f32 + 0.5) / count;
                let y = r.y + r.height * 0.5;
                c.fill_circle(Point::new(x, y), t.border_width(), p.border_strong);
            }
            return;
        }
        if self.level.value(t) <= 0. {
            return;
        }
        for back in [true, false] {
            let steps = (r.width / 3.).ceil() as usize;
            let mut shape: Vec<_> = (0..=steps)
                .map(|i| {
                    let x = r.x + r.width * i as f32 / steps as f32;
                    Point::new(x, self.surface(r, x, back, t).max(r.y))
                })
                .collect();
            shape.push(Point::new(r.right(), r.bottom() + 1.));
            shape.push(Point::new(r.x, r.bottom() + 1.));
            let ink = if back {
                p.surface.mix(color, 0.45)
            } else {
                color
            };
            c.fill_polygon(&shape, ink);
        }
        // It gets deeper towards the ground.
        let scale = c.scale_factor().max(1.);
        let high = self.waves(r, t);
        let top = r.bottom() - r.height * FULL * self.level.value(t) + high + 1.;
        let top = (top * scale).ceil() / scale;
        if top < r.bottom() {
            let below = Rect::new(r.x, top, r.width, r.bottom() - top);
            reading::deepen(c, below, color, self.ground(t));
        }
    }
    /// The color at the bottom of the vessel.
    fn ground(&self, t: &Theme) -> Color {
        let deep = self.card.state().tint(glance_color(t, 0), t);
        match t.mode {
            ThemeMode::Light => deep.mix(t.palette.text, 0.18),
            ThemeMode::Dark => deep,
        }
    }
    /// How high the waves are right now.
    fn waves(&self, r: Rect, t: &Theme) -> f32 {
        let left = self.unrest(t);
        1.6 + left * left * r.height * 0.05
    }
    /// From 1 right after a drink to 0 when the water is calm.
    fn unrest(&self, t: &Theme) -> f32 {
        if t.motion.reduced {
            0.
        } else {
            (1. - self.since / CALM).clamp(0., 1.)
        }
    }
    /// Draws words inside `area` in one ink above the water and in another one below its surface.
    fn on_water(
        &self,
        c: &mut Canvas<'_>,
        area: Rect,
        tank: Rect,
        [dry, wet]: [Color; 2],
        t: &Theme,
        draw: impl Fn(&mut Canvas<'_>, Color),
    ) {
        if !self.card.state().has_value() {
            draw(c, dry);
            return;
        }
        // Steep waves need finer steps, or the words show a stair.
        let step = if self.unrest(t) > 0. { 1. } else { 4. };
        let count = (area.width / step).ceil().max(1.) as usize;
        let line = |i: usize| self.surface(tank, area.x + (i as f32 + 0.5) * step, false, t);
        let high = (0..count).map(line).fold(f32::MAX, f32::min);
        let low = (0..count).map(line).fold(f32::MIN, f32::max);
        if low <= area.y || high >= area.bottom() {
            draw(c, if low <= area.y { wet } else { dry });
            return;
        }
        for i in 0..count {
            let (x, y) = (
                area.x + i as f32 * step,
                line(i).clamp(area.y, area.bottom()),
            );
            for (from, to, ink) in [(area.y, y, dry), (y, area.bottom(), wet)] {
                if to > from {
                    c.push_clip(Rect::new(x, from, step, to - from));
                    draw(c, ink);
                    c.pop_clip();
                }
            }
        }
    }
    fn tank(&self, t: &Theme) -> Rect {
        let b = self.card.bounds();
        let inner = b.inset(Insets::all(GlanceCard::margin(t)));
        if self.card.size() == GlanceSize::Large {
            let high = GlanceSize::Medium.ideal_size().height + t.spacing.s8;
            Rect::new(inner.x, inner.y, inner.width, high.min(inner.height))
        } else {
            inner
        }
    }
    fn paint_words(&self, c: &mut Canvas<'_>, tank: Rect, t: &Theme) {
        let (p, a, s) = (&t.palette, t.type_scale, t.spacing);
        let small = self.card.size() == GlanceSize::Small;
        let color = self.color(t);
        let wet = ink_on(color, t);
        let known = self.card.state().has_value();
        let (number, unit) = (self.format)(self.total());
        let r = self.card.drawn(NUMBER);
        let ink = self.card.state().ink(t);
        self.on_water(c, r, tank, [ink, wet], t, |c, ink| {
            if known {
                reading::figures(c, r, &[(&number, &unit)], [ink, ink], t);
            } else {
                reading::figure(c, r, "\u{2013}", "", ink, t);
            }
        });
        let row = self.card.drawn(DETAIL);
        let size = if small { a.meta } else { a.copy };
        // Quiet words on the tinted glass still read well.
        let dry = p.muted.mix(p.text, 0.25);
        let words = self.card.state().words().map(str::to_owned);
        let icon = match self.card.state().icon() {
            Some(icon) => Some(icon),
            None => (self.reached() && known).then_some(IconName::Check),
        };
        let words = words.unwrap_or_else(|| self.detail());
        self.on_water(c, row, tank, [dry, wet], t, |c, ink| {
            let mut row = row;
            if let Some(icon) = icon {
                let side = Rect::new(row.x, row.center().y - size * 0.5, size, size);
                draw_icon(c, side, icon, t.input_border_width(), ink);
                row.x += size + s.s1;
                row.width -= size + s.s1;
            }
            text(c, t, row, &words, (size, FontWeight::Medium), ink, 0.);
        });
    }

    /// The button that adds amount `i`.
    fn paint_amount(&self, c: &mut Canvas<'_>, i: usize, shown: f32, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        let (r, Some(amount)) = (self.controls.rect(ADD + i), self.amounts.get(i)) else {
            return;
        };
        if r.is_empty() {
            return;
        }
        let look = self.controls.look(self.id, ADD + i, ctx);
        let on = self.controls.enabled(ADD + i);
        let words = self.written(*amount);
        // On the water the button has the color of the card, and a sign for what it does.
        let (icon, ground) = if self.card.size() == GlanceSize::Medium {
            (Some(IconName::Plus), t.palette.surface)
        } else {
            (None, well(t))
        };
        reading::pill(c, r, (icon, &words), (look, on), (ground, shown), t);
    }

    /// Every drink as a drop at its hour, as large as it was.
    fn paint_day(&self, c: &mut Canvas<'_>, r: Rect, shown: f32, t: &Theme) {
        let (s, p, size) = (t.spacing, &t.palette, t.type_scale.meta);
        let show = |ink: Color| p.surface.mix(ink, shown);
        let line = font::line_height(size);
        let axis = r.bottom() - line - s.s1;
        // The hours somebody is awake, and more when a drink was outside of them.
        let hour = |d: Option<&(u16, f64)>| d.map(|d| d.0 / 60);
        let from = hour(self.drinks.first()).unwrap_or(6).min(6);
        let to = (hour(self.drinks.last()).unwrap_or(21) + 1).max(22);
        let edge = s.s3;
        let x = |minute: f32| {
            let part = (minute / 60. - f32::from(from)) / f32::from(to - from);
            r.x + edge + (r.width - edge * 2.) * part
        };
        let (a, b) = (Point::new(r.x, axis), Point::new(r.right(), axis));
        c.draw_line(a, b, t.border_width(), show(p.border));
        let formats = crate::locale::current();
        let mut free = r.x;
        for at in (from..=to).filter(|h| h % 4 == 0) {
            let name = formats.hour((at % 24) as u8);
            let wide = font::measure_text(&name, size, FontWeight::Regular).width;
            let middle = x(f32::from(at) * 60.);
            let left = (middle - wide * 0.5).clamp(r.x, (r.right() - wide).max(r.x));
            if left < free {
                continue;
            }
            free = left + wide + s.s2;
            let at = Point::new(left, axis + s.s1);
            c.draw_text(&name, at, size, FontWeight::Regular, show(p.muted));
        }
        if !self.card.state().has_value() {
            return;
        }
        let most = self.drinks.iter().map(|d| d.1).fold(1e-9, f64::max);
        let room = (axis - r.y).min(s.s8 + s.s3);
        let color = self.color(t);
        for (at, much) in &self.drinks {
            // The surface of a drop goes with its amount.
            let high = room * 0.86 * (much / most).sqrt().max(0.4) as f32;
            let foot = Point::new(x(f32::from(*at)), axis - s.s1_5);
            // A thin edge keeps drinks apart that followed each other.
            let edge = s.s0_5 * 0.75;
            let around = Point::new(foot.x, foot.y + edge);
            droplet(c, around, high + edge * 3., p.surface);
            droplet(c, foot, high, show(color));
        }
    }
}

/// A drop that stands on `foot`.
fn droplet(c: &mut Canvas<'_>, foot: Point, high: f32, ink: Color) {
    let half = high * 0.5;
    let shape: Vec<_> = (0..56)
        .map(|i| {
            let turn = TAU * i as f32 / 56.;
            let wide = turn.sin() * (turn * 0.5).sin().abs().powf(1.6);
            let y = foot.y - half - turn.cos() * half;
            Point::new(foot.x + wide * half * 0.95, y)
        })
        .collect();
    c.fill_polygon(&shape, ink);
}

impl Widget for WaterDay {
    fn id(&self) -> WidgetId {
        self.id
    }
    fn wants_tick(&self) -> bool {
        self.card.is_moving() || self.level.pending() || self.since < CALM
    }
    fn measure(&self, c: Constraints, _: &UiContext<'_>) -> Size {
        self.card.measure(c)
    }
    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        let t = ctx.theme;
        let (s, a) = (t.spacing, t.type_scale);
        let size = self.card.begin(r, ctx);
        let small = size == GlanceSize::Small;
        let tank = self.tank(t);
        self.card.part(TANK, tank, ctx);
        let pad = if small { s.s3 } else { s.s4 };
        let button = t.control_heights.touch;
        let usable = self.usable();
        self.controls.start();
        let mut wide = tank.width - pad * 2.;
        if size == GlanceSize::Medium && !self.amounts.is_empty() {
            let words = self.written(self.amounts[0]);
            let long = reading::pill_width(&words, t).min(wide * 0.5);
            let place = Rect::new(
                tank.right() - pad - long,
                tank.bottom() - pad - button,
                long,
                button,
            );
            wide -= long + s.s3;
            let name = self
                .words
                .add
                .replace("{amount}", &self.written(self.amounts[0]));
            self.controls.add(ADD, place, name, Deed::Press, usable);
        }
        let high = reading::height(size, t);
        let detail = font::line_height(if small { a.meta } else { a.copy });
        let foot = tank.bottom() - pad * 0.75;
        let line = Rect::new(tank.x + pad, foot - detail, wide, detail);
        self.card.part(DETAIL, line, ctx);
        let number = Rect::new(line.x, line.y - high, wide, high);
        self.card.part(NUMBER, number, ctx);
        if size == GlanceSize::Large {
            let words = self.card.content(t);
            let gap = if ctx.compact { s.touch_gap } else { s.s2 };
            let count = self.amounts.len() as f32;
            let row = Rect::new(words.x, words.bottom() - button, words.width, button);
            let wide = (row.width - button - gap * count) / count.max(1.);
            for (i, amount) in self.amounts.iter().enumerate() {
                let left = row.x + (wide + gap) * i as f32;
                let name = self.words.add.replace("{amount}", &self.written(*amount));
                let place = Rect::new(left, row.y, wide, button);
                self.controls.add(ADD + i, place, name, Deed::Press, usable);
            }
            let some = !self.drinks.is_empty() || !self.pressed.is_empty();
            let place = Rect::new(row.right() - button, row.y, button, button);
            let undo = self.words.undo.clone();
            self.controls
                .add(UNDO, place, undo, Deed::Press, usable && some);
        }
        let name = display_text(&self.words.name).into_owned();
        let mut parts = Vec::new();
        parts.extend(self.card.state().words().map(str::to_owned));
        if self.card.state().has_value() {
            let (total, goal) = (self.written(self.total()), self.written(self.goal));
            parts.push(format!(
                "{total} {}",
                self.words.goal.replace("{goal}", &goal)
            ));
            if self.reached() {
                parts.push(self.words.reached.clone());
            }
        } else {
            parts.push(self.words.no_reading.clone());
        }
        LayoutNode::new(self.id, &name, WidgetRole::Surface, r)
            .with_semantics(
                Semantics::new(AccessRole::Group)
                    .named(&name)
                    .described(display_text(&parts.join(", "))),
            )
            .with_contrast(t.palette.muted, t.palette.surface, true)
            .with_children(self.controls.nodes())
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        let r = self.card.bounds();
        if c.current_clip().intersection(&r).is_none() {
            return;
        }
        self.card.paint_card(c, t);
        c.push_clip(self.card.open_area(r, t));
        let tank = self.card.drawn(TANK);
        self.card
            .paint_picture(c, tank, None, t, |c, r| self.paint_water(c, r, t));
        self.paint_words(c, tank, t);
        let (s, p) = (t.spacing, &t.palette);
        match self.card.size() {
            GlanceSize::Small => {}
            GlanceSize::Medium => self.paint_amount(c, 0, 1., ctx),
            GlanceSize::Large => {
                let late = ((self.seen(t) - 0.4) / 0.6).max(0.);
                let words = self.card.content(t);
                let top = self.tank(t).bottom() + s.s3;
                let row = words.bottom() - t.control_heights.touch;
                let day = Rect::new(words.x, top, words.width, row - s.s3 - top);
                self.paint_day(c, day, late, t);
                let show = |ink: Color| p.surface.mix(ink, late);
                for i in 0..self.amounts.len() {
                    self.paint_amount(c, i, late, ctx);
                }
                let look = self.controls.look(self.id, UNDO, ctx);
                let (r, on) = (self.controls.rect(UNDO), self.controls.enabled(UNDO));
                round_button(c, r, look, on, t, |c, r, ink| {
                    draw_icon(c, r, IconName::Undo, t.input_border_width(), show(ink));
                });
            }
        }
        c.pop_clip();
    }
    fn handle_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        let (mut response, act) = self.controls.event(self.id, e, ctx);
        if let Some(act) = act {
            self.act(act);
        }
        let motion = &ctx.theme.motion;
        if motion.reduced {
            self.since = CALM;
        }
        if let Event::Tick { dt_ms } = e {
            response.needs_repaint |= self.card.advance(*dt_ms, motion);
            if self.since < CALM {
                self.since = (self.since + dt_ms.max(0.)).min(CALM);
                response.needs_repaint = true;
            }
        }
        response = response.merge(self.level.tick(e, ctx));
        response.request_tick |= self.wants_tick();
        response
    }
    card_access!();
}
