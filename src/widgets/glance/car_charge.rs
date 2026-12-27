//! A car at its charger. The body of the car is the gauge: it is filled as far as the battery.
use super::home_parts::{
    Act, Controls, Deed, Sign, along, card_access, card_methods, draw_sign, ink_on, light, paper,
    run_along, shape, sign_disc, text, tick, warm, well,
};
use super::{GlanceCard, GlanceSize, GlanceState};
use crate::{AccessAction, font, prelude::*, theme_presets::data_color};

/// What the cable does.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CarPlug {
    /// No cable in the car.
    #[default]
    Unplugged,
    /// The cable is in, and no power flows.
    Waiting,
    /// Power flows into the car.
    Charging,
}

/// What a person wants from the charger.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum CarChange {
    /// Start or stop charging.
    Charging(bool),
    /// Charge up to this many percent. Comes once, when the hand lets go.
    Limit(f64),
}

/// The words on a [`CarCharge`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CarWords {
    /// No cable in the car.
    pub unplugged: String,
    /// The cable is in, and no power flows.
    pub waiting: String,
    /// Power flows.
    pub charging: String,
    /// The battery has reached the limit.
    pub full: String,
    /// Below how full it is, when there is no limit.
    pub battery: String,
    /// Below how far it goes.
    pub range: String,
    /// Stands before the time at which it is done.
    pub ready: String,
    /// Name of the bar with the limit. It also stands before its percent.
    pub limit: String,
    /// Names of the button: to start, and to stop.
    pub button: [String; 2],
}
impl Default for CarWords {
    fn default() -> Self {
        Self {
            unplugged: "Not plugged in".into(),
            waiting: "Plugged in".into(),
            charging: "Charging".into(),
            full: "Charged".into(),
            battery: "Battery".into(),
            range: "Range".into(),
            ready: "Ready".into(),
            limit: "Limit".into(),
            button: ["Start charging", "Stop charging"].map(Into::into),
        }
    }
}

const PICTURE: usize = 0;
const TITLE: usize = 1;
const DETAIL: usize = 2;
const BUTTON: usize = 3;
const LIMIT: usize = 4;

/// The battery of a car in three sizes. The body of the car fills up, and light runs along the
/// cable while power flows.
///
/// Small says how full it is and when it is ready. Medium adds the range and the button. Large
/// adds the limit, which a person moves by hand or with the arrow keys.
///
/// ```
/// use rusty_gui::{CarCharge, CarPlug};
/// let car = CarCharge::new("Family car", 62.)
///     .with_plug(CarPlug::Charging)
///     .with_power("11 kW")
///     .with_range("248 km")
///     .with_ready(6 * 60 + 40)
///     .with_limit(80., [50., 100.]);
/// assert_eq!(car.limit(), Some(80.));
/// ```
#[derive(Debug)]
pub struct CarCharge {
    id: WidgetId,
    card: GlanceCard,
    controls: Controls,
    name: String,
    level: f64,
    plug: CarPlug,
    power: Option<String>,
    range: Option<String>,
    ready: Option<u16>,
    limit: Option<f64>,
    limits: [f64; 2],
    words: CarWords,
    change: Option<CarChange>,
    before: Option<f64>,
    fill: Animated<f32>,
    /// From 0 without a cable to 1 with it.
    cable: Animated<f32>,
    run: f32,
    waited: f32,
    lively: bool,
    shown: bool,
    places: Places,
}
#[derive(Clone, Copy, Debug, Default)]
struct Places {
    title: Rect,
    detail: Rect,
    range: Rect,
    facts: Rect,
    limit: Rect,
    button: Rect,
}
impl CarCharge {
    /// A car whose battery is `level` percent full.
    pub fn new(name: impl Into<String>, level: f64) -> Self {
        let still = || Animated::new(0., Pace::Slow, Easing::EaseOutCubic);
        Self {
            id: WidgetId::next(),
            card: GlanceCard::new(),
            controls: Controls::default(),
            name: name.into(),
            level: percent(level),
            plug: CarPlug::default(),
            power: None,
            range: None,
            ready: None,
            limit: None,
            limits: [50., 100.],
            words: CarWords::default(),
            change: None,
            before: None,
            fill: still(),
            cable: still(),
            run: 0.,
            waited: 0.,
            lively: true,
            shown: false,
            places: Places::default(),
        }
    }
    /// What the cable does.
    #[must_use]
    pub fn with_plug(mut self, plug: CarPlug) -> Self {
        self.plug = plug;
        self
    }
    /// The power that flows, in the words of the app, such as "11 kW".
    #[must_use]
    pub fn with_power(mut self, power: impl Into<String>) -> Self {
        self.power = Some(power.into());
        self
    }
    /// How far it goes, in the words of the app, such as "248 km".
    #[must_use]
    pub fn with_range(mut self, range: impl Into<String>) -> Self {
        self.range = Some(range.into());
        self
    }
    /// The minute of the day at which it is done.
    #[must_use]
    pub fn with_ready(mut self, minute: u16) -> Self {
        self.set_ready(Some(minute));
        self
    }
    /// Up to how many percent it charges, and between which ends a person can choose.
    #[must_use]
    pub fn with_limit(mut self, limit: f64, [low, high]: [f64; 2]) -> Self {
        let low = percent(low);
        self.limits = [low, percent(high).max(low + 1.)];
        self.limit = Some(self.fit(limit));
        self
    }
    /// Other words.
    #[must_use]
    pub fn with_words(mut self, words: CarWords) -> Self {
        self.words = words;
        self
    }
    /// How full the battery is, in percent.
    #[must_use]
    pub fn level(&self) -> f64 {
        self.level
    }
    /// What the cable does.
    #[must_use]
    pub fn plug(&self) -> CarPlug {
        self.plug
    }
    /// Up to how many percent it charges.
    #[must_use]
    pub fn limit(&self) -> Option<f64> {
        self.limit
    }
    /// A new measurement of the battery.
    pub fn set_level(&mut self, level: f64) {
        self.level = percent(level);
    }
    /// Says what the cable does.
    pub fn set_plug(&mut self, plug: CarPlug) {
        self.plug = plug;
    }
    /// Sets the power that flows.
    pub fn set_power(&mut self, power: Option<String>) {
        self.power = power;
    }
    /// Sets how far it goes.
    pub fn set_range(&mut self, range: Option<String>) {
        self.range = range;
    }
    /// Sets the minute of the day at which it is done.
    pub fn set_ready(&mut self, minute: Option<u16>) {
        self.ready = minute.map(|m| m.min(1439));
    }
    /// Sets the limit, unless a hand is moving it.
    pub fn set_limit(&mut self, limit: f64) {
        if self.before.is_none() {
            self.limit = Some(self.fit(limit));
        }
    }
    /// What a person changed since the last call.
    pub fn take_change(&mut self) -> Option<CarChange> {
        self.change.take()
    }
    card_methods!();

    fn fit(&self, limit: f64) -> f64 {
        let [low, high] = self.limits;
        percent(limit).clamp(low, high)
    }
    fn is_full(&self) -> bool {
        self.level >= self.limit.unwrap_or(100.)
    }
    fn is_running(&self) -> bool {
        self.plug == CarPlug::Charging && self.card.state().is_live()
    }
    /// Whether the button does something.
    fn can_switch(&self) -> bool {
        self.usable()
            && match self.plug {
                CarPlug::Unplugged => false,
                CarPlug::Waiting => !self.is_full(),
                CarPlug::Charging => true,
            }
    }
    fn act(&mut self, act: Act) {
        let limit = self.limit.unwrap_or(100.);
        let want = |car: &mut Self, v: f64| {
            let v = car.fit(v);
            if car.limit != Some(v) {
                car.limit = Some(v);
                car.change = Some(CarChange::Limit(v));
            }
        };
        match act {
            Act::Press(_) => {
                let on = self.plug != CarPlug::Charging;
                self.plug = if on {
                    CarPlug::Charging
                } else {
                    CarPlug::Waiting
                };
                self.change = Some(CarChange::Charging(on));
            }
            Act::Drag(_, pos) => {
                self.before.get_or_insert(limit);
                let part = along(self.places.limit, pos.x) * 100.;
                self.limit = Some(self.fit((part / 5.).round() * 5.));
            }
            Act::Drop(_) => {
                if self.before.take().is_some_and(|old| old != limit) {
                    self.change = Some(CarChange::Limit(limit));
                }
            }
            Act::Undo(_) => {
                if let Some(old) = self.before.take() {
                    self.limit = Some(old);
                }
            }
            Act::Step(_, n) => want(self, (limit / 5.).round() * 5. + n * 5.),
            Act::End(_, most) => want(self, self.limits[usize::from(most)]),
            Act::Set(_, v) => want(self, v),
        }
    }
    fn say_level(&self) -> String {
        if self.card.state().has_value() {
            format!("{:.0}%", self.level)
        } else {
            "–".into()
        }
    }
    fn say_ready(&self) -> Option<String> {
        let minute = self.ready.filter(|_| self.plug == CarPlug::Charging)?;
        let time = crate::locale::current().minutes(minute);
        Some(format!("{} {time}", self.words.ready))
    }
    fn status(&self) -> &str {
        let w = &self.words;
        match self.plug {
            CarPlug::Charging => &w.charging,
            CarPlug::Waiting if self.is_full() => &w.full,
            CarPlug::Waiting => &w.waiting,
            CarPlug::Unplugged => &w.unplugged,
        }
    }
    /// What happens, with the power.
    fn detail(&self) -> String {
        let power = self.power.as_ref();
        match power.filter(|_| self.plug == CarPlug::Charging) {
            Some(power) => format!("{}  ·  {power}", self.status()),
            None => self.status().to_owned(),
        }
    }
    /// Everything on the card in one sentence.
    fn summary(&self) -> String {
        let mut out = format!("{}, {}", self.name, self.say_level());
        if self.card.state().has_value() {
            out += &format!(", {}", self.detail().replace("  ·  ", ", "));
            for more in [self.say_ready(), self.range.clone()].into_iter().flatten() {
                out += &format!(", {more}");
            }
        }
        if let Some(words) = self.card.state().words() {
            out += &format!(", {words}");
        }
        crate::untrusted::display_text(&out).into_owned()
    }
    /// Green, or amber while there is little left.
    fn color(&self, t: &Theme) -> Color {
        let color = if self.level < 15. {
            warm(t, 0.35)
        } else {
            data_color(t, 5)
        };
        self.card.state().tint(color, t)
    }
    fn aims(&self) -> (f32, f32) {
        let known = self.card.state().has_value();
        let level = if known { self.level as f32 / 100. } else { 0. };
        (level, f32::from(self.plug != CarPlug::Unplugged))
    }

    fn arrange(&mut self, r: Rect, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        let (s, a) = (t.spacing, t.type_scale);
        let size = self.card.begin(r, ctx);
        let margin = GlanceCard::margin(t);
        let (area, inner) = (r.inset(Insets::all(margin)), self.card.content(t));
        let small = size == GlanceSize::Small;
        let disc = t.control_heights.md;
        let first = font::line_height(match size {
            GlanceSize::Small => a.copy_lg,
            GlanceSize::Medium => a.display,
            GlanceSize::Large => a.heading,
        });
        let second = font::line_height(if small { a.meta } else { a.copy });
        let words = first + s.s0_5 + second;
        let mut p = Places::default();
        let (picture, y, wide);
        match size {
            GlanceSize::Small => {
                y = inner.bottom() - words;
                wide = inner.width;
                picture = Rect::new(area.x, area.y, area.width, y - s.s2 - area.y);
            }
            GlanceSize::Medium => {
                let left = (area.width * 0.39).round();
                picture = Rect::new(area.x + left, area.y, area.width - left, area.height);
                y = inner.y;
                wide = picture.x - s.s3 - inner.x;
                p.range = Rect::new(inner.x, y + words + s.s0_5, wide, second);
                p.button = Rect::new(inner.x, inner.bottom() - disc, disc, disc);
            }
            GlanceSize::Large => {
                let mut bottom = inner.bottom();
                if self.limit.is_some() {
                    let bar = ctx.control_height();
                    p.limit = Rect::new(inner.x, bottom - bar, inner.width, bar);
                    bottom = p.limit.y - s.s4;
                }
                let high = font::line_height(a.copy_lg) + font::line_height(a.meta);
                p.facts = Rect::new(inner.x, bottom - high, inner.width, high);
                y = p.facts.y - s.s3 - words;
                wide = inner.width - disc - s.s3;
                picture = Rect::new(area.x, area.y, area.width, y - s.s3 - area.y);
                p.button = Rect::new(inner.right() - disc, y + (words - disc) * 0.5, disc, disc);
            }
        }
        p.title = Rect::new(inner.x, y, wide, first);
        p.detail = Rect::new(inner.x, y + first + s.s0_5, wide, second);
        for (key, place) in [(PICTURE, picture), (TITLE, p.title), (DETAIL, p.detail)] {
            self.card.part(key, place, ctx);
        }
        if !p.button.is_empty() {
            self.card.part(BUTTON, p.button, ctx);
        }
        self.places = p;

        let (usable, can) = (self.usable(), self.can_switch());
        self.controls.start();
        let room = ((ctx.control_height() - disc) * 0.5).max(0.);
        let on = self.plug == CarPlug::Charging;
        if !p.button.is_empty() {
            let name = &self.words.button[usize::from(on)];
            let place = p.button.inflate(room);
            self.controls.add(BUTTON, place, name, Deed::Press, can);
        }
        if let Some(limit) = self.limit {
            let [low, high] = self.limits;
            let deed = Deed::Turn([limit, low, high, 5.], format!("{limit:.0}%"));
            let name = &self.words.limit;
            self.controls.add(LIMIT, p.limit, name, deed, usable);
        }
    }

    fn paint_scene(&self, c: &mut Canvas<'_>, r: Rect, t: &Theme) {
        let p = &t.palette;
        let n = &p.neutral_scale;
        let dark = t.mode == ThemeMode::Dark;
        let state = self.card.state();
        let small = self.card.size() == GlanceSize::Small;
        let (level, cable) = if t.motion.reduced {
            self.aims()
        } else {
            (self.fill.value(), self.cable.value())
        };
        let color = self.color(t);
        let wall = n.step(if dark { 2 } else { 3 });
        c.fill_rect(r, wall);
        // The car, 240 long and 76 high in its own measure.
        let unit = (r.width / 290.).min(r.height / 112.);
        let ground = r.y + r.height * if small { 0.83 } else { 0.76 };
        let x = r.x + (r.width - 240. * unit) * 0.5 + 14. * unit;
        let at = |px: f32, py: f32| Point::new(x + px * unit, ground + (py - 76.) * unit);
        let floor = n.step(4);
        c.fill_rect(
            Rect::new(
                r.x,
                ground - 6. * unit,
                r.width,
                r.bottom() - ground + 6. * unit,
            ),
            floor,
        );
        let shines = self.plug == CarPlug::Charging && state.has_value();
        if shines {
            // The light of the charge on the wall and on the floor.
            let reach = Point::new(r.width * 0.62, r.height * 0.8);
            let strength = if dark { 0.42 } else { 0.4 };
            light(c, r, 0., at(110., 44.), reach, color, strength);
        }
        let shade = if dark { n.step(1) } else { n.step(9) };
        let under = Rect::new(at(6., 0.).x, ground - 5. * unit, 228. * unit, 10. * unit);
        light(
            c,
            r,
            0.,
            under.center(),
            Point::new(under.width * 0.58, under.height * 1.5),
            shade,
            0.75,
        );

        // The charger on the wall, and its cable.
        let metal = n.step(if dark { 7 } else { 1 });
        let post = Rect::new(r.x + 9. * unit, ground - 74. * unit, 17. * unit, 30. * unit);
        let ink = n.step(11);
        let port = at(17., 40.);
        let from = Point::new(post.center().x, post.bottom() - 2. * unit);
        if cable > 0.01 {
            let low = ground - 10. * unit;
            let path: Vec<Point> = (0..=24)
                .map(|i| {
                    let k = i as f32 / 24.;
                    let (a, b) = ((1. - k) * (1. - k), k * k);
                    let mid = 2. * k * (1. - k);
                    let bend = Point::new(from.x + 1. * unit, low + 26. * unit);
                    Point::new(
                        a * from.x + mid * bend.x + b * port.x,
                        a * from.y + mid * bend.y + b * port.y,
                    )
                })
                .collect();
            let part = ((path.len() - 1) as f32 * cable).round() as usize;
            let path = &path[..=part.max(1)];
            let line = if shines { ink.mix(color, 0.55) } else { ink };
            for pair in path.windows(2) {
                c.draw_line(pair[0], pair[1], 3.4 * unit, line);
            }
            if shines {
                let bright = color.mix(paper(t), 0.4);
                run_along(
                    c,
                    path,
                    self.run * RUN * unit,
                    [RUN, 22., 3.8].map(|v| v * unit),
                    [line, bright],
                );
            }
        }
        c.fill_rounded_rect(post, CornerRadii::all(5. * unit), metal);
        if !dark {
            c.stroke_rounded_rect(
                post,
                CornerRadii::all(5. * unit),
                t.border_width(),
                p.border,
            );
        }
        let lamp = if shines { color } else { n.step(8) };
        c.fill_circle(
            Point::new(post.center().x, post.y + 10. * unit),
            3.2 * unit,
            lamp,
        );

        // The body: pale where the battery is empty, and full of color as far as it is charged.
        let body = shape(BODY, at, unit);
        let empty = n.step(if dark { 6 } else { 1 });
        let mark = at(8., 0.).x + 222. * unit * level;
        for part in &body {
            c.fill_polygon(part, empty);
        }
        let edge = 10. * unit;
        let deep = color.mix(n.step(if dark { 1 } else { 12 }), 0.12);
        if level > 0. {
            c.push_clip(Rect::new(r.x, r.y, mark - r.x, r.height));
            for part in &body {
                c.fill_polygon(part, color);
            }
            c.pop_clip();
            // The front of the charge is brighter while it moves on.
            if shines {
                for i in 0..5 {
                    let x = mark - edge * (1. - i as f32 / 5.);
                    c.push_clip(Rect::new(x, r.y, edge / 5., r.height));
                    let k = (i as f32 + 1.) / 5.;
                    for part in &body {
                        c.fill_polygon(part, color.mix(paper(t), 0.4 * k * k));
                    }
                    c.pop_clip();
                }
            }
        }
        // The lower side lies in the shade.
        let line = |filled: Color, bare: Color, x: f32| if x < mark { filled } else { bare };
        let bare = empty.mix(n.step(if dark { 1 } else { 9 }), 0.22);

        let sill = [at(70., 58.), at(168., 58.), at(169., 63.), at(69., 63.)];
        c.push_clip(Rect::new(r.x, r.y, mark - r.x, r.height));
        c.fill_polygon(&sill, deep);
        c.pop_clip();
        c.push_clip(Rect::new(mark, r.y, r.right() - mark, r.height));
        c.fill_polygon(&sill, bare);
        c.pop_clip();
        // Doors and handles.
        for (a, b) in [
            ((107., 12.), (107., 56.)),
            ((62., 30.), (66., 56.)),
            ((158., 30.), (155., 56.)),
        ] {
            let (from, to) = (at(a.0, a.1), at(b.0, b.1));
            c.draw_line(from, to, 0.9 * unit, line(deep, bare, from.x));
        }
        for x in [70., 114.] {
            let (from, to) = (at(x, 35.), at(x + 9., 35.));
            c.draw_line(from, to, 1.8 * unit, line(deep, bare, from.x));
        }
        // Glass.
        let glass = state.tint(n.step(if dark { 3 } else { 11 }), t);
        for part in shape(GLASS, at, unit) {
            c.fill_polygon(&part, glass);
        }
        let sheen = glass.mix(paper(t), 0.16);
        for part in shape(SHEEN, at, unit) {
            c.fill_polygon(&part, sheen);
        }
        // Lights.
        for part in shape(LAMPS, at, unit) {
            c.fill_polygon(
                &part,
                state.tint(warm(t, 0.).mix(paper(t), if dark { 0.75 } else { 0.45 }), t),
            );
        }
        let tail = state.tint(warm(t, 1.), t);
        for part in shape(TAIL, at, unit) {
            c.fill_polygon(&part, tail);
        }
        for x in WHEELS {
            let o = at(x, 62.);
            let tire = n.step(if dark { 1 } else { 12 });
            // The arch above the wheel is dark.
            c.fill_circle(o, 16.6 * unit, n.step(if dark { 2 } else { 10 }));
            let rim = n.step(if dark { 9 } else { 5 });
            c.fill_circle(o, 14.4 * unit, tire);
            c.fill_circle(o, 9.6 * unit, rim);
            for i in 0..5 {
                let (sin, cos) = (std::f32::consts::TAU * i as f32 / 5.).sin_cos();
                let end = Point::new(o.x + sin * 8. * unit, o.y - cos * 8. * unit);
                c.draw_line(o, end, 1.7 * unit, rim.mix(tire, 0.55));
            }
            c.fill_circle(o, 2.6 * unit, tire);
        }
        // The plug sits in front of all.
        if cable > 0.99 {
            let plug = if shines {
                color.mix(paper(t), 0.3)
            } else {
                ink
            };
            c.fill_circle(port, 4.6 * unit, ink);
            c.fill_circle(port, 2.6 * unit, plug);
        }
    }

    fn paint_facts(&self, c: &mut Canvas<'_>, t: &Theme, seen: f32) {
        let (r, a) = (self.places.facts, t.type_scale);
        if r.is_empty() {
            return;
        }
        let ink = self.card.state().ink(t).with_alpha(seen);
        let muted = t.palette.muted.with_alpha(seen);
        let known = self.card.state().has_value();
        let w = &self.words;
        // The limit follows the hand here, where the hand does not cover it.
        let limit = self.limit.filter(|_| known);
        let limit = limit.map(|v| format!("{} {v:.0}%", w.limit));
        let ready = self.ready.filter(|_| self.plug == CarPlug::Charging);
        let ready = ready.map(|m| crate::locale::current().minutes(m));
        let facts: Vec<_> = [
            (Some(self.say_level()), limit.as_ref().unwrap_or(&w.battery)),
            (self.range.clone().filter(|_| known), &w.range),
            (ready.filter(|_| known), &w.ready),
        ]
        .into_iter()
        .filter_map(|(value, word)| Some((value?, word)))
        .collect();
        let step = r.width / 3.;
        let high = font::line_height(a.copy_lg);
        for (i, (value, word)) in facts.iter().enumerate() {
            let cell = Rect::new(r.x + step * i as f32, r.y, step - t.spacing.s2, high);
            text(c, cell, value, (a.copy_lg, FontWeight::SemiBold), ink, 0.);
            let below = Rect::new(cell.x, cell.bottom(), cell.width, r.height - high);
            text(c, below, word, (a.meta, FontWeight::Regular), muted, 0.);
        }
    }
    /// One bar for the charge and the limit: strong up to the charge, pale up to the limit.
    fn paint_limit(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>, seen: f32) {
        let r = self.places.limit;
        let Some(limit) = self.limit.filter(|_| !r.is_empty()) else {
            return;
        };
        let t = ctx.theme;
        let (p, s) = (&t.palette, t.spacing);
        let look = self.controls.look(self.id, LIMIT, ctx);
        let corner = t.radii.control().max(t.radii.lg).min(r.height * 0.5);
        let round = CornerRadii::all(corner);
        c.fill_rounded_rect(r, round, well(t).with_alpha(seen));
        let color = self.color(t);
        let end = r.height * 0.5;
        let reach = |v: f32| end + (r.width - end * 2.) * v;
        let bar = |c: &mut Canvas<'_>, wide: f32, color: Color| {
            let fill = Rect::new(r.x, r.y, wide.min(r.width), r.height);
            let left = (r.width - fill.width).clamp(0., corner);
            let soft = corner - left.min(corner - t.radii.xs);
            let mut radii = round;
            (radii.top_right, radii.bottom_right) = (soft, soft);
            c.fill_rounded_rect(fill, radii, color.with_alpha(seen));
        };
        let pale = p.surface.mix(
            color,
            if t.mode == ThemeMode::Dark {
                0.34
            } else {
                0.32
            },
        );
        let grip = reach(limit as f32 / 100.);
        bar(c, grip + s.s1_5, pale);
        let level = if t.motion.reduced {
            self.aims().0
        } else {
            self.fill.value()
        };
        if level > 0. {
            bar(c, reach(level).min(grip + s.s1_5), color);
        }
        let ground = if level * 100. >= limit as f32 {
            color
        } else {
            pale
        };
        let high = r.height * if look.hover { 0.6 } else { 0.5 };
        let wide = s.s0_5 * 1.5;
        let line = Rect::new(
            r.x + grip - wide * 0.5,
            r.center().y - high * 0.5,
            wide,
            high,
        );
        let ink = ink_on(ground, t).with_alpha(seen);
        c.fill_rounded_rect(line, CornerRadii::all(s.s0_5), ink);
        if look.focus {
            c.draw_focus_ring(r, round, t.focus_width, t.focus_offset, p.focus);
        }
    }
}
const BODY: &str = "M9 60C6.5 53 7 44 11.5 36C14 31.5 22 29.5 34 27.5C56 14 78 6.5 107 6.5C136 6.5 153 15.5 171 28.5C196 30.5 219 35 227.5 45C231.5 50 231.5 57 228 61.5L204.5 63.5A17.5 17.5 0 0 0 169.5 63.5L68.5 63.5A17.5 17.5 0 0 0 33.5 63.5L12 62.5C10.5 62.5 9.5 61.5 9 60Z";
const GLASS: &str =
    "M45 28.5C62 18 81 12 104 11.6L104 28.5ZM110 11.6C131 12 144.5 18 158.5 28.5L110 28.5Z";
const SHEEN: &str = "M66 28.5L82 14.6C86 13.6 89 13 92 12.6L76 28.5ZM124 28.5L131 14C134 14.8 136 15.6 138 16.5L132 28.5Z";
const LAMPS: &str = "M212 39.5C218 41 223 43.5 226 47.5L214 45.5C211.5 45 210.5 43 212 39.5Z";
const TAIL: &str = "M10.6 38C12 34.6 14.5 33.2 19 32.4L17.5 36.8C15.5 37.6 13 38 10.6 38Z";
const WHEELS: [f32; 2] = [51., 187.];
/// From one drop of light to the next, in the measure of the car.
const RUN: f32 = 46.;
/// Milliseconds between two pictures while only the light runs.
const FRAME: f32 = 40.;

fn percent(v: f64) -> f64 {
    if v.is_finite() { v.clamp(0., 100.) } else { 0. }
}

impl Widget for CarCharge {
    fn id(&self) -> WidgetId {
        self.id
    }
    fn measure(&self, c: Constraints, _: &UiContext<'_>) -> Size {
        self.card.measure(c)
    }
    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        if !std::mem::replace(&mut self.shown, true) {
            let (level, cable) = self.aims();
            self.fill.snap_to(level);
            self.cable.snap_to(cable);
        }
        self.lively = !ctx.theme.motion.reduced;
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
        let (p, a) = (&t.palette, t.type_scale);
        let size = self.card.size();
        let seen = self.seen(t);
        self.card.paint_card(c, t);
        let picture = self.card.drawn(PICTURE);
        self.card
            .paint_picture(c, picture, None, t, |c, r| self.paint_scene(c, r, t));
        let (title, detail) = (self.card.drawn(TITLE), self.card.drawn(DETAIL));
        let (first, font) = match size {
            GlanceSize::Small => (self.say_level(), a.copy_lg),
            GlanceSize::Medium => (self.say_level(), a.display),
            GlanceSize::Large => (self.name.clone(), a.heading),
        };
        let second = match size {
            GlanceSize::Small => self.say_ready().unwrap_or_else(|| self.status().to_owned()),
            GlanceSize::Medium => self.name.clone(),
            GlanceSize::Large => self.detail(),
        };
        let ink = if size == GlanceSize::Large {
            p.text
        } else {
            self.card.state().ink(t)
        };
        text(c, title, &first, (font, FontWeight::SemiBold), ink, 0.);
        let font = if size == GlanceSize::Small {
            a.meta
        } else {
            a.copy
        };
        self.card.paint_detail(c, detail, &second, font, p.muted, t);
        self.paint_facts(c, t, seen);
        // In Medium: when it is ready, or how far it goes.
        let known = self.card.state().has_value();
        let more = self.say_ready().or_else(|| self.range.clone());
        if let Some(more) = more.filter(|_| known && !self.places.range.is_empty()) {
            let ink = p.muted.with_alpha(seen);
            let font = (a.copy, FontWeight::Regular);
            text(c, self.places.range, &more, font, ink, 0.);
        }
        self.paint_limit(c, ctx, seen);
        if !self.places.button.is_empty() {
            let look = self.controls.look(self.id, BUTTON, ctx);
            let on = self.plug == CarPlug::Charging && self.usable();
            let tone = on.then(|| self.color(t));
            let r = self.card.drawn(BUTTON);
            sign_disc(c, r, look, tone, self.can_switch(), t, |c, r, ink| {
                draw_sign(c, r, Sign::Bolt, t.input_border_width() * 1.15, ink);
            });
        }
    }
    fn wants_tick(&self) -> bool {
        self.moves() || (self.lively && self.is_running())
    }
    fn tick_interval_ms(&self) -> Option<f32> {
        (!self.moves() && self.is_running()).then_some(FRAME)
    }
    fn handle_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        let (mut response, act) = self.controls.event(self.id, e, ctx);
        if let Some(act) = act {
            self.act(act);
        }
        let motion = &ctx.theme.motion;
        self.lively = !motion.reduced;
        if let Event::Tick { dt_ms } = e {
            response.needs_repaint |= self.card.advance(*dt_ms, motion);
            if self.lively && self.is_running() {
                self.waited += dt_ms.max(0.);
                if self.waited >= FRAME - 1. {
                    let seconds = (std::mem::take(&mut self.waited) / 1000.).min(0.1);
                    self.run = (self.run + seconds * 0.8).rem_euclid(1.);
                    response.needs_repaint = true;
                }
            }
        }
        let (level, cable) = self.aims();
        response = response
            .merge(tick(&mut self.fill, level, e, ctx.theme))
            .merge(tick(&mut self.cable, cable, e, ctx.theme));
        response.request_tick |= self.wants_tick();
        response
    }
    card_access!();
}
impl CarCharge {
    /// Whether something is on its way to its place.
    fn moves(&self) -> bool {
        let (level, cable) = self.aims();
        self.card.is_moving() || self.fill.value() != level || self.cable.value() != cable
    }
}
