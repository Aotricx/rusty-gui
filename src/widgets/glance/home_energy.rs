//! The power of a house: what the sun gives, what the battery holds, what the house uses and what
//! goes through the meter, drawn as light that runs along the cables.
use super::home_parts::{
    Act, Controls, Deed, Sign, card_access, card_methods, cool, draw_sign, light, paper, text,
    tick, warm,
};
use super::{GlanceCard, GlanceSize, GlanceState};
use crate::{
    AccessAction, font, prelude::*, scene::ImageData, theme_presets::data_color, widgets::draw_icon,
};
use std::f32::consts::PI;

/// The power in a house at one moment, all in kilowatts.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct EnergyReading {
    /// What the house uses.
    pub house: f64,
    /// What the panels give, or `None` without panels.
    pub solar: Option<f64>,
    /// How full the battery is in percent, and what goes in. Below zero it gives power.
    pub battery: Option<(f64, f64)>,
    /// What comes from the grid. Below zero the house sells.
    pub grid: Option<f64>,
}
impl EnergyReading {
    /// A house that uses this much.
    #[must_use]
    pub fn new(house: f64) -> Self {
        Self {
            house: sound(house).max(0.),
            ..Self::default()
        }
    }
    /// What the panels give.
    #[must_use]
    pub fn with_solar(mut self, power: f64) -> Self {
        self.solar = Some(sound(power).max(0.));
        self
    }
    /// How full the battery is in percent, and what goes in. Below zero it gives power.
    #[must_use]
    pub fn with_battery(mut self, percent: f64, power: f64) -> Self {
        self.battery = Some((sound(percent).clamp(0., 100.), sound(power)));
        self
    }
    /// What comes from the grid. Below zero the house sells.
    #[must_use]
    pub fn with_grid(mut self, power: f64) -> Self {
        self.grid = Some(sound(power));
        self
    }
    /// What the house takes from the sun, the battery and the grid, in this order of choice.
    fn shares(&self) -> [f64; 3] {
        let sun = self.solar.unwrap_or(0.).min(self.house);
        let gives = self.battery.map_or(0., |(_, power)| (-power).max(0.));
        let battery = gives.min(self.house - sun);
        let buys = self.grid.unwrap_or(0.).max(0.);
        [sun, battery, buys.min(self.house - sun - battery)]
    }
    /// The one that gives the most.
    fn source(&self) -> Option<usize> {
        let shares = self.shares();
        let most = (0..3).max_by(|a, b| shares[*a].total_cmp(&shares[*b]));
        most.filter(|i| shares[*i] >= LEAST)
    }
    /// The share that is not bought, in percent.
    fn own(&self) -> Option<f64> {
        let [sun, battery, _] = self.shares();
        (self.house >= LEAST).then(|| ((sun + battery) / self.house * 100.).round())
    }
    /// The three cables: power into the house, below zero out of it.
    fn flows(&self) -> [f64; 3] {
        [
            self.solar.unwrap_or(0.),
            self.battery.map_or(0., |(_, power)| -power),
            self.grid.unwrap_or(0.),
        ]
    }
}
fn sound(v: f64) -> f64 {
    if v.is_finite() { v } else { 0. }
}
/// Less power than this is what an idle meter shows.
const LEAST: f64 = 0.05;

/// The words on a [`HomeEnergy`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EnergyWords {
    /// Names of the sun, the house, the battery and the grid.
    pub names: [String; 4],
    /// What feeds the house most: the sun, the battery or the grid.
    pub from: [String; 3],
    /// Instead of them, while the house uses nothing.
    pub idle: String,
    /// Stands behind the share that is not bought, such as "80% own power".
    pub own: String,
    /// The battery takes power, or gives it.
    pub battery: [String; 2],
    /// Power is bought, or sold.
    pub grid: [String; 2],
    /// Name of the bar with the day.
    pub day: String,
}
impl Default for EnergyWords {
    fn default() -> Self {
        Self {
            names: ["Sun", "House", "Battery", "Grid"].map(Into::into),
            from: ["From the sun", "From the battery", "From the grid"].map(Into::into),
            idle: "Nothing in use".into(),
            own: "own power".into(),
            battery: ["Charging", "In use"].map(Into::into),
            grid: ["Buying", "Selling"].map(Into::into),
            day: "Day".into(),
        }
    }
}

const PICTURE: usize = 0;
const TITLE: usize = 1;
const DETAIL: usize = 2;
const DAY: usize = 3;
const SUN: usize = 0;
const HOUSE: usize = 1;
const BATTERY: usize = 2;
const GRID: usize = 3;

/// The power of a house in three sizes. Light runs along the cables, from where the power comes
/// to where it goes, and faster when there is more of it.
///
/// Small says what the house uses and who gives it. Medium lists all four. Large adds the day: a
/// person drags through it, or uses the arrow keys, and the picture shows that hour.
///
/// ```
/// use rusty_gui::{EnergyReading, HomeEnergy};
/// let now = EnergyReading::new(1.3)
///     .with_solar(4.2)
///     .with_battery(82., 1.8)
///     .with_grid(-1.1);
/// let mut home = HomeEnergy::new("Home", now).with_time(13 * 60);
/// home.set_reading(EnergyReading::new(0.4).with_grid(0.4));
/// assert_eq!(home.reading().house, 0.4);
/// ```
#[derive(Debug)]
pub struct HomeEnergy {
    id: WidgetId,
    card: GlanceCard,
    controls: Controls,
    name: String,
    now: EnergyReading,
    minute: u32,
    daylight: [u32; 2],
    day: Vec<(u32, EnergyReading)>,
    /// The moment of the day a person looks at.
    look: Option<usize>,
    words: EnergyWords,
    format: fn(f64) -> String,
    /// Minute of the day the picture shows, and how full its battery is.
    clock: Animated<f32>,
    level: Animated<f32>,
    /// How far the light in each cable has run.
    run: [f32; 3],
    /// Whether the light may run at all.
    lively: bool,
    /// Time since the last picture of the running light.
    waited: f32,
    shown: bool,
    places: Places,
}
#[derive(Clone, Copy, Debug, Default)]
struct Places {
    title: Rect,
    detail: Rect,
    time: Rect,
    values: Rect,
    chart: Rect,
    hours: Rect,
}
impl HomeEnergy {
    /// The card with what the house does now.
    pub fn new(name: impl Into<String>, now: EnergyReading) -> Self {
        let still = || Animated::new(0., Pace::Slow, Easing::EaseOutCubic);
        Self {
            id: WidgetId::next(),
            card: GlanceCard::new(),
            controls: Controls::default(),
            name: name.into(),
            now,
            minute: 720,
            daylight: [390, 1170],
            day: Vec::new(),
            look: None,
            words: EnergyWords::default(),
            format: |kw| {
                if kw > 0. {
                    format!("{kw:.1} kW")
                } else {
                    "0 kW".into()
                }
            },
            clock: still(),
            level: still(),
            run: [0.; 3],
            lively: true,
            waited: 0.,
            shown: false,
            places: Places::default(),
        }
    }
    /// Minute of the day, for the height of the sun and the mark in the day.
    #[must_use]
    pub fn with_time(mut self, minute: u32) -> Self {
        self.set_time(minute);
        self
    }
    /// Minutes of sunrise and sunset. Without it they are 6:30 and 19:30.
    #[must_use]
    pub fn with_daylight(mut self, [rise, set]: [u32; 2]) -> Self {
        let rise = rise.min(1438);
        self.daylight = [rise, set.clamp(rise + 1, 1439)];
        self
    }
    /// Readings of the day with their minutes, for Large. What lies ahead is a forecast and pale.
    #[must_use]
    pub fn with_day(mut self, day: impl IntoIterator<Item = (u32, EnergyReading)>) -> Self {
        self.set_day(day);
        self
    }
    /// Other words.
    #[must_use]
    pub fn with_words(mut self, words: EnergyWords) -> Self {
        self.words = words;
        self
    }
    /// How a power is written, such as "1.3 kW".
    #[must_use]
    pub fn with_format(mut self, format: fn(f64) -> String) -> Self {
        self.format = format;
        self
    }
    /// What the house does now.
    #[must_use]
    pub fn reading(&self) -> EnergyReading {
        self.now
    }
    /// A new measurement.
    pub fn set_reading(&mut self, now: EnergyReading) {
        self.now = now;
    }
    /// Sets the minute of the day.
    pub fn set_time(&mut self, minute: u32) {
        self.minute = minute.min(1439);
    }
    /// Replaces the readings of the day.
    pub fn set_day(&mut self, day: impl IntoIterator<Item = (u32, EnergyReading)>) {
        self.day = day.into_iter().filter(|(m, _)| *m < 1440).collect();
        self.day.sort_by_key(|(minute, _)| *minute);
        self.look = self.look.filter(|i| *i < self.day.len());
    }
    /// The minute of the day a person looks at, or `None` for now.
    #[must_use]
    pub fn looked_at(&self) -> Option<u32> {
        self.look.map(|i| self.day[i].0)
    }
    card_methods!();

    /// The reading of the day that counts as now.
    fn latest(&self) -> usize {
        let past = self.day.iter().filter(|(m, _)| *m <= self.minute).count();
        past.saturating_sub(1)
    }
    /// What the card shows, and when that was.
    fn seen_now(&self) -> (u32, EnergyReading) {
        self.look.map_or((self.minute, self.now), |i| self.day[i])
    }
    fn go(&mut self, i: f64) {
        let last = self.day.len().saturating_sub(1);
        let i = (i.round().max(0.) as usize).min(last);
        self.look = (i != self.latest() && !self.day.is_empty()).then_some(i);
    }
    fn act(&mut self, act: Act) {
        let at = self.look.unwrap_or_else(|| self.latest()) as f64;
        match act {
            Act::Drag(_, pos) => {
                let r = self.places.chart;
                let minute = (pos.x - r.x) / r.width.max(1.) * 1440.;
                let far = |i: &usize| (self.day[*i].0 as f32 - minute).abs();
                let near = (0..self.day.len()).min_by(|a, b| far(a).total_cmp(&far(b)));
                if let Some(i) = near {
                    self.go(i as f64);
                    self.clock.snap_to(self.seen_now().0 as f32);
                }
            }
            // The hand lets go of the day, and it is now again.
            Act::Drop(_) | Act::Undo(_) => self.look = None,
            Act::Step(_, n) => self.go(at + n),
            Act::End(_, most) => self.go(if most { f64::MAX } else { 0. }),
            Act::Set(_, i) => self.go(i),
            Act::Press(_) => {}
        }
    }
    fn say(&self, kw: f64) -> String {
        (self.format)(if kw.abs() < LEAST { 0. } else { kw.abs() })
    }
    /// The value and the word of the sun, the house, the battery and the grid.
    fn row(&self, i: usize) -> Option<(String, &str)> {
        let (_, now) = self.seen_now();
        let w = &self.words;
        let name = &w.names[i];
        let (value, word) = match i {
            SUN => (self.say(now.solar?), name),
            HOUSE => (self.say(now.house), name),
            BATTERY => {
                let (level, power) = now.battery?;
                let word = match power {
                    p if p >= LEAST => &w.battery[0],
                    p if p <= -LEAST => &w.battery[1],
                    _ => name,
                };
                (format!("{level:.0}%"), word)
            }
            _ => {
                let power = now.grid?;
                let word = match power {
                    p if p >= LEAST => &w.grid[0],
                    p if p <= -LEAST => &w.grid[1],
                    _ => name,
                };
                (self.say(power), word)
            }
        };
        let known = self.card.state().has_value();
        Some((if known { value } else { "–".into() }, word))
    }
    fn from(&self) -> &str {
        let source = self.seen_now().1.source();
        source.map_or(&self.words.idle, |i| &self.words.from[i])
    }
    /// Everything on the card in one sentence.
    fn summary(&self) -> String {
        let mut out = self.name.clone();
        if self.card.state().has_value() {
            out += &format!(", {}", self.describe());
        }
        if let Some(words) = self.card.state().words() {
            out += &format!(", {words}");
        }
        crate::untrusted::display_text(&out).into_owned()
    }
    fn describe(&self) -> String {
        let now = self.seen_now().1;
        let mut out = self.from().to_owned();
        for i in [HOUSE, SUN, BATTERY, GRID] {
            let Some((value, word)) = self.row(i) else {
                continue;
            };
            let name = &self.words.names[i];
            out += &format!(", {name} {value}");
            if word != name {
                out += &format!(", {word}");
            }
            if let (BATTERY, Some((_, power))) = (i, now.battery) {
                if power.abs() >= LEAST {
                    out += &format!(" {}", self.say(power));
                }
            }
        }
        out
    }
    fn time(&self) -> String {
        crate::locale::current().minutes(self.seen_now().0 as u16)
    }
    /// The colors of the sun, the battery and the grid.
    fn color(&self, cable: usize, t: &Theme) -> Color {
        let color = match cable {
            0 => warm(t, 0.08),
            1 => data_color(t, 5),
            _ => cool(t, 0.25),
        };
        self.card.state().tint(color, t)
    }
    /// Where the sun and the battery of the picture go.
    fn aims(&self) -> (f32, f32) {
        let (minute, now) = self.seen_now();
        (minute as f32, now.battery.map_or(0., |(v, _)| v as f32))
    }
    /// Whether light runs in a cable.
    fn is_running(&self) -> bool {
        let flows = self.seen_now().1.flows();
        self.card.state().is_live() && flows.iter().any(|kw| kw.abs() >= LEAST)
    }

    fn arrange(&mut self, r: Rect, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        let (s, a) = (t.spacing, t.type_scale);
        let size = self.card.begin(r, ctx);
        let margin = GlanceCard::margin(t);
        let (area, inner) = (r.inset(Insets::all(margin)), self.card.content(t));
        let small = size == GlanceSize::Small;
        let first = font::line_height(if small { a.copy_lg } else { a.heading });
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
                let left = (area.width * 0.44).round();
                picture = Rect::new(area.x + left, area.y, area.width - left, area.height);
                y = inner.y;
                wide = picture.x - s.s4 - inner.x;
                let top = y + words + s.s2;
                p.values = Rect::new(inner.x, top, wide, inner.bottom() - top);
            }
            GlanceSize::Large => {
                wide = (inner.width * 0.7).round();
                let mut bottom = inner.bottom();
                if !self.day.is_empty() {
                    let hours = font::line_height(a.meta);
                    p.hours = Rect::new(inner.x, bottom - hours, inner.width, hours);
                    let high = ctx.control_height().max(s.s8 + s.s2);
                    p.chart = Rect::new(inner.x, p.hours.y - s.s0_5 - high, inner.width, high);
                    bottom = p.chart.y - s.s3;
                }
                let high = font::line_height(a.copy_lg) + font::line_height(a.meta);
                p.values = Rect::new(inner.x, bottom - high, inner.width, high);
                y = p.values.y - s.s3 - words;
                picture = Rect::new(area.x, area.y, area.width, y - s.s3 - area.y);
                p.time = Rect::new(inner.x + wide, y, inner.width - wide, first);
            }
        }
        p.title = Rect::new(inner.x, y, wide, first);
        p.detail = Rect::new(inner.x, y + first + s.s0_5, wide, second);
        if size == GlanceSize::Large {
            p.detail.width = inner.width;
        }
        for (key, place) in [(PICTURE, picture), (TITLE, p.title), (DETAIL, p.detail)] {
            self.card.part(key, place, ctx);
        }
        self.places = p;

        let usable = self.usable();
        self.controls.start();
        if self.day.len() > 1 {
            let at = self.look.unwrap_or_else(|| self.latest());
            let said = format!("{}, {}", self.time(), self.describe());
            let said = crate::untrusted::display_text(&said).into_owned();
            let deed = Deed::Turn([at as f64, 0., (self.day.len() - 1) as f64, 1.], said);
            self.controls
                .add(DAY, p.chart, &self.words.day, deed, usable);
        }
    }

    fn paint_scene(&self, c: &mut Canvas<'_>, r: Rect, t: &Theme) {
        let state = self.card.state();
        let (at, now) = self.seen_now();
        let clock = if t.motion.reduced {
            at as f32
        } else {
            self.clock.value()
        };
        let small = self.card.size() == GlanceSize::Small;
        let scene = Scene::new(r, small, now.battery.is_some(), now.grid.is_some());
        let u = scene.unit;
        let sky = Air::new(self.daylight, clock, state, t);
        sky.paint(c, r, scene.ground, u, t);
        let known = state.has_value();
        let flows = if known { now.flows() } else { [0.; 3] };
        let soil = sky.lawn;
        c.fill_rect(
            Rect::new(r.x, scene.ground, r.width, r.bottom() - scene.ground),
            soil,
        );
        if let (Some(_), Some(pole)) = (now.grid, scene.pole) {
            scene.paint_pole(c, r, pole, sky.solid(0.62, t));
        }
        scene.paint_tree(c, r, &sky, t);
        scene.paint_house(c, &sky, now.solar.map(|kw| kw >= LEAST && known), t);
        // The cables in the ground and on the wall.
        let colors = [0, 1, 2].map(|i| self.color(i, t));
        for (i, path) in scene.cables(r).into_iter().enumerate() {
            let there = [
                now.solar.is_some(),
                now.battery.is_some(),
                now.grid.is_some(),
            ][i];
            if !there {
                continue;
            }
            let on = flows[i].abs() >= LEAST;
            let quiet = soil.mix(sky.solid(1., t), 0.3);
            let cable = if on { quiet.mix(colors[i], 0.4) } else { quiet };
            for pair in path.windows(2) {
                c.draw_line(pair[0], pair[1], u * 0.028, cable);
            }
            if on {
                let light = colors[i].mix(paper(t), 0.25);
                let mut path = path;
                // Every path begins at the meter. Power that comes in runs the other way.
                if flows[i] > 0. {
                    path.reverse();
                }
                run_along(c, &path, self.run[i] * u, u, [cable, light]);
            }
        }
        // The meter, where all of them meet.
        let hub = scene.hub;
        c.fill_circle(hub, u * 0.05, sky.solid(0.75, t));
        c.fill_circle(hub, u * 0.032, sky.solid(0.05, t));
        if let Some((level, _)) = now.battery {
            let level = if t.motion.reduced {
                level as f32
            } else {
                self.level.value()
            };
            let level = if known { level } else { 0. };
            scene.paint_battery(c, &sky, level / 100., colors[1], t);
        }
    }

    fn paint_values(&self, c: &mut Canvas<'_>, t: &Theme, seen: f32) {
        let r = self.places.values;
        if r.is_empty() {
            return;
        }
        let (p, a, s) = (&t.palette, t.type_scale, t.spacing);
        let there: Vec<_> = [SUN, HOUSE, BATTERY, GRID]
            .into_iter()
            .filter_map(|i| Some((i, self.row(i)?)))
            .collect();
        let ink = self.card.state().ink(t).with_alpha(seen);
        let muted = p.muted.with_alpha(seen);
        let wide = self.card.size() == GlanceSize::Large;
        // In Medium the first line has the house already.
        let there: Vec<_> = there
            .into_iter()
            .filter(|(i, _)| wide || *i != HOUSE)
            .collect();
        let count = there.len().max(1) as f32;
        for (n, (i, (value, word))) in there.iter().enumerate() {
            let icon = s.s4;
            let sign = |c: &mut Canvas<'_>, at: Rect| {
                let tone = |i| self.card.state().tint(data_color(t, i), t).with_alpha(seen);
                let line = t.input_border_width();
                match *i {
                    SUN => draw_icon(
                        c,
                        at,
                        IconName::Sun,
                        line,
                        self.color(0, t).with_alpha(seen),
                    ),
                    HOUSE => draw_icon(c, at, IconName::Home, line, ink),
                    BATTERY => draw_sign(c, at, Sign::Battery, line, tone(5)),
                    _ => draw_sign(c, at, Sign::Bolt, line, tone(0)),
                }
            };
            if wide {
                let step = r.width / count;
                let cell = Rect::new(r.x + step * n as f32, r.y, step - s.s1, r.height);
                let high = font::line_height(a.copy_lg);
                let y = cell.y + (high - icon) * 0.5;
                sign(c, Rect::new(cell.x, y, icon, icon));
                let x = icon + s.s1_5;
                let first = Rect::new(cell.x + x, cell.y, cell.width - x, high);
                text(c, first, value, (a.copy, FontWeight::SemiBold), ink, 0.);
                let second = Rect::new(cell.x, first.bottom(), cell.width, r.height - high);
                text(c, second, word, (a.meta, FontWeight::Regular), muted, 0.);
            } else {
                let high = r.height / count;
                let line = Rect::new(r.x, r.y + high * n as f32, r.width, high);
                let y = line.center().y - icon * 0.5;
                sign(c, Rect::new(line.x, y, icon, icon));
                let x = icon + s.s1_5;
                let rest = Rect::new(line.x + x, line.y, line.width - x, high);
                let width = font::measure_text(value, a.label, FontWeight::SemiBold).width;
                let left = Rect::new(rest.x, rest.y, rest.width - width - s.s1_5, high);
                text(c, left, word, (a.label, FontWeight::Regular), muted, 0.);
                text(c, rest, value, (a.label, FontWeight::SemiBold), ink, 1.);
            }
        }
    }

    /// The day: what the sun gave as a hill, and what the house used as a line over it.
    fn paint_day(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>, seen: f32) {
        let r = self.places.chart;
        if r.is_empty() || seen <= 0.01 {
            return;
        }
        let t = ctx.theme;
        let (p, s) = (&t.palette, t.spacing);
        let known = self.card.state().has_value();
        let base = r.bottom() - s.s0_5;
        let top = r.y + s.s1_5;
        let most = self
            .day
            .iter()
            .flat_map(|(_, e)| [e.house, e.solar.unwrap_or(0.)])
            .fold(0.5, f64::max);
        let x = |minute: f32| r.x + minute / 1440. * r.width;
        let y = |kw: f64| base - (kw / most) as f32 * (base - top);
        let value = |minute: f32, of: &dyn Fn(&EnergyReading) -> f64| {
            let after = self.day.partition_point(|(m, _)| (*m as f32) < minute);
            let (Some(a), Some(b)) = (
                self.day.get(after.saturating_sub(1)),
                self.day.get(after.min(self.day.len() - 1)),
            ) else {
                return 0.;
            };
            let span = b.0 as f32 - a.0 as f32;
            let k = if span > 0. {
                f64::from(((minute - a.0 as f32) / span).clamp(0., 1.))
            } else {
                0.
            };

            of(&a.1) + (of(&b.1) - of(&a.1)) * k
        };
        let solar = |e: &EnergyReading| e.solar.unwrap_or(0.);
        let house = |e: &EnergyReading| e.house;
        let [from, to] = [self.day[0].0, self.day[self.day.len() - 1].0].map(|m| m as f32);
        let mark = (self.seen_now().0 as f32).clamp(from, to);
        let split = (self.minute as f32).clamp(from, to);
        let amber = self.color(0, t);
        c.fill_rounded_rect(
            Rect::new(r.x, base, r.width, s.s0_5 * 0.5),
            CornerRadii::ZERO,
            p.border_subtle.with_alpha(seen),
        );
        if known {
            for ([from, to], strength) in [([from, split], 0.85), ([split, to], 0.3)] {
                let steps = ((to - from) / 1440. * r.width / 1.5).ceil() as usize;
                if steps == 0 {
                    continue;
                }
                let minute = |i: usize| from + (to - from) * i as f32 / steps as f32;
                let hill: Vec<Point> = (0..=steps)
                    .map(|i| Point::new(x(minute(i)), y(value(minute(i), &solar))))
                    .collect();
                let color = p.surface.mix(amber, strength).with_alpha(seen);
                let mut hill = hill;
                hill.extend([Point::new(x(to), base), Point::new(x(from), base)]);
                c.fill_polygon(&hill, color);
                let ink = p
                    .surface
                    .mix(p.text, if strength > 0.5 { 0.8 } else { 0.35 });
                // In one piece, so that it stays even.
                let half = t.input_border_width() * 0.5;
                let edge = |i: usize, off: f32| {
                    Point::new(x(minute(i)), y(value(minute(i), &house)) + off)
                };
                let mut line: Vec<Point> = (0..=steps).map(|i| edge(i, -half)).collect();
                line.extend((0..=steps).rev().map(|i| edge(i, half)));
                c.fill_polygon(&line, ink.with_alpha(seen));
            }
            // The moment that is shown.
            let at = Point::new(x(mark), y(value(mark, &solar)));
            let look = self.controls.look(self.id, DAY, ctx);
            let rail = Rect::new(at.x - 0.75, r.y, 1.5, base - r.y);
            c.fill_rounded_rect(rail, CornerRadii::ZERO, p.text.with_alpha(seen));
            let knob = s.s1_5 * if look.press { 1.15 } else { 1. };
            if look.hover || look.focus {
                c.fill_circle(at, knob + s.s1_5, amber.with_alpha(0.3 * seen));
            }
            c.fill_circle(at, knob + s.s0_5, p.surface.with_alpha(seen));
            c.fill_circle(at, knob, amber.with_alpha(seen));
            if look.focus {
                let radii = CornerRadii::all(t.radii.sm);
                c.draw_focus_ring(r, radii, t.focus_width, t.focus_offset, p.focus);
            }
        }
        let hours = self.places.hours;
        let locale = crate::locale::current();
        for hour in [0_u8, 6, 12, 18] {
            let words = locale.hour(hour);
            let place = Rect::new(
                x(f32::from(hour) * 60.),
                hours.y,
                hours.width * 0.25,
                hours.height,
            );
            let font = (t.type_scale.meta, FontWeight::Regular);
            text(c, place, &words, font, p.muted.with_alpha(seen), 0.);
        }
    }
}

/// The light of the hour and the colors of what stands in it.
struct Air {
    /// 1 by day and 0 at night.
    day: f32,
    /// Close to sunrise and sunset.
    glow: f32,
    /// Height of the sun or the moon from 0 to 1, and how far it is on its way.
    height: f32,
    way: f32,
    top: Color,
    foot: Color,
    sun: Color,
    warm: Color,
    blue: Color,
    lawn: Color,
    leaf: Color,
}
impl Air {
    fn new([rise, set]: [u32; 2], minute: f32, state: &GlanceState, t: &Theme) -> Self {
        let (rise, set) = (rise as f32, set as f32);
        let up = (rise..=set).contains(&minute);
        let way = if up {
            (minute - rise) / (set - rise)
        } else {
            (minute - set).rem_euclid(1440.) / (1440. - set + rise)
        };
        let height = (way * PI).sin().max(0.);
        let day = if up {
            0.5 + 0.5 * smooth(height * 3.)
        } else {
            0.5 - 0.5 * smooth(height * 3.)
        };
        let glow = 1. - smooth(height * 2.6);
        let p = &t.palette;
        let dark = t.mode == ThemeMode::Dark;
        let blue = cool(t, 0.3);
        let (noon, night) = if dark {
            (
                p.surface.mix(blue, 0.36),
                p.neutral_scale.step(1).mix(blue, 0.1),
            )
        } else {
            (
                p.surface.mix(blue, 0.3),
                p.neutral_scale.step(12).mix(blue, 0.26),
            )
        };
        let noon_foot = noon.mix(p.surface, if dark { 0.55 } else { 0.8 });
        let night_foot = night.mix(blue, 0.16);
        let warm_light = warm(t, 0.3);
        let grass = data_color(t, 5);
        let meadow = p.surface.mix(grass, if dark { 0.24 } else { 0.3 });
        let top = night.mix(noon, day);
        let foot = night_foot.mix(noon_foot, day).mix(warm_light, glow * 0.5);
        let calm = |c: Color| state.tint(c, t);
        Self {
            day,
            glow,
            height,
            way,
            top: calm(top),
            foot: calm(foot),
            sun: calm(warm(t, 0.02).mix(warm_light, glow * 0.6)),
            warm: calm(warm(t, 0.1)),
            blue: calm(cool(t, 0.1)),
            leaf: calm(night.mix(grass, 0.3).mix(grass, day)),
            lawn: calm(night.mix(grass, 0.16).mix(meadow, day)),
        }
    }
    fn is_up(&self) -> bool {
        self.day >= 0.5
    }
    /// The color of a thing: at 0 the brightest of the scene, at 1 the darkest.
    fn solid(&self, k: f32, t: &Theme) -> Color {
        let n = &t.palette.neutral_scale;
        let (bright, deep) = match t.mode {
            ThemeMode::Dark => (n.step(11), n.step(2)),
            ThemeMode::Light => (n.step(1), n.step(12)),
        };
        // What is bright by day still stands out from the night, but takes its color.
        let dim = (1. - self.day) * 0.62;
        bright.mix(deep, k * 0.8).mix(self.top, dim)
    }
    fn paint(&self, c: &mut Canvas<'_>, r: Rect, ground: f32, u: f32, t: &Theme) {
        const ROWS: u32 = 48;
        let mut rgba = Vec::with_capacity(ROWS as usize * 8);
        for y in 0..ROWS {
            let k = (y as f32 + 0.5) / ROWS as f32;
            let color = self.top.mix(self.foot, k * k);
            for _ in 0..2 {
                rgba.extend([color.r, color.g, color.b, 255]);
            }
        }
        let sky = Rect::new(r.x, r.y, r.width, ground - r.y);
        c.fill_rect(sky, self.foot);
        if let Some(image) = ImageData::new(2, ROWS, rgba) {
            c.draw_image(&image, sky, sky, CornerRadii::ZERO, 1.);
        }
        let from = u * 0.2;
        let at = Point::new(
            r.x + from + (r.width - from * 2.) * self.way,
            ground - self.height.powf(0.55) * (ground - r.y - u * 0.17),
        );
        if self.is_up() {
            let reach = u * (0.55 + self.glow * 0.25);
            let dark = t.mode == ThemeMode::Dark;
            let pale = self.sun.mix(paper(t), if dark { 0.1 } else { 0.55 });
            light(c, sky, 0., at, Point::new(reach, reach), pale, 0.8);
            c.fill_circle(at, u * 0.09, self.sun.mix(paper(t), 0.12));
        } else {
            let pale = t.palette.neutral_scale.step(match t.mode {
                ThemeMode::Dark => 11,
                ThemeMode::Light => 2,
            });
            let clear = 1. - self.day * 2.;
            for (x, y, size) in STARS {
                let star = Point::new(r.x + r.width * x, r.y + (ground - r.y) * y);
                c.fill_circle(star, u * size, pale.with_alpha(0.75 * clear));
            }
            let reach = u * 0.3;
            light(c, sky, 0., at, Point::new(reach, reach), pale, 0.22);
            // A crescent: the outer arc and the inner one back.
            let (o, radius) = (at, u * 0.075);
            let arc = |i: usize| -PI * 0.5 + PI * i as f32 / 20.;
            let mut moon: Vec<Point> = (0..=20)
                .map(|i| Point::new(o.x + arc(i).cos() * radius, o.y + arc(i).sin() * radius))
                .collect();
            moon.extend((0..=20).rev().map(|i| {
                Point::new(
                    o.x - radius * 0.1 + arc(i).cos() * radius * 0.5,
                    o.y + arc(i).sin() * radius,
                )
            }));
            c.fill_polygon(&moon, pale);
        }
    }
}
const STARS: [(f32, f32, f32); 9] = [
    (0.08, 0.3, 0.008),
    (0.19, 0.12, 0.011),
    (0.31, 0.38, 0.007),
    (0.44, 0.1, 0.008),
    (0.58, 0.2, 0.007),
    (0.69, 0.08, 0.011),
    (0.8, 0.33, 0.008),
    (0.9, 0.15, 0.007),
    (0.96, 0.42, 0.009),
];

/// Where the things stand. All lengths come from one unit.
struct Scene {
    unit: f32,
    ground: f32,
    /// Left foot of the house.
    x: f32,
    hub: Point,
    battery: Rect,
    /// Not in Small, where the cable leaves through the ground.
    pole: Option<f32>,
}
const GABLE: f32 = 0.36;
const LONG: f32 = 0.64;
const WALL: f32 = 0.27;
const RISE: f32 = 0.24;
impl Scene {
    fn new(r: Rect, small: bool, battery: bool, grid: bool) -> Self {
        let house = GABLE + LONG;
        let with = |on: bool, width: f32| if on { width } else { 0. };
        let wide = house + with(battery, 0.27) + with(grid && !small, 0.36);
        // Room above the roof, for the sun to cross.
        let unit = (r.height * 0.8).min(r.width / (wide + 0.2));
        let ground = r.bottom() - unit * 0.23;
        let x = r.x + (r.width - wide * unit) * 0.5;
        let end = x + house * unit;
        let (w, h) = (unit * 0.15, unit * 0.33);
        Self {
            unit,
            ground,
            x,
            hub: Point::new(x + (GABLE + LONG * 0.86) * unit, ground - unit * 0.12),
            battery: Rect::new(end + unit * 0.11, ground - h, w, h),
            pole: (!small).then(|| end + unit * (with(battery, 0.27) + 0.24)),
        }
    }
    /// From the meter to the panels, the battery and the grid.
    fn cables(&self, r: Rect) -> [Vec<Point>; 3] {
        let (u, hub) = (self.unit, self.hub);
        let deep = |k: f32| self.ground + u * k;
        let battery = self.battery.center().x;
        let mut grid = vec![hub, Point::new(hub.x, deep(0.15))];
        if let Some(pole) = self.pole {
            let arm = self.ground - u * 0.66;
            grid.extend([Point::new(pole, deep(0.15)), Point::new(pole, arm)]);
            let from = Point::new(pole, arm);
            grid.extend((1..=8).map(|i| self.wire(from, r.right() + u * 0.1, i as f32 / 8.)));
        } else {
            grid.push(Point::new(r.right() + u * 0.1, deep(0.15)));
        }
        [
            vec![
                hub,
                Point::new(hub.x, self.ground - u * (WALL + RISE * 0.42)),
            ],
            vec![
                hub,
                Point::new(hub.x, deep(0.07)),
                Point::new(battery, deep(0.07)),
                Point::new(battery, self.ground - u * 0.03),
            ],
            grid,
        ]
    }
    /// A wire that hangs from the pole to the next one, outside of the picture.
    fn wire(&self, from: Point, end: f32, k: f32) -> Point {
        let sag = self.unit * 0.1 * (1. - (1. - k) * (1. - k));
        Point::new(from.x + (end - from.x) * k, from.y + sag)
    }
    fn paint_pole(&self, c: &mut Canvas<'_>, r: Rect, x: f32, color: Color) {
        let u = self.unit;
        let line = u * 0.024;
        let top = self.ground - u * 0.72;
        c.draw_line(
            Point::new(x, self.ground),
            Point::new(x, top),
            line * 1.3,
            color,
        );
        for (y, half) in [(0.66, 0.13), (0.56, 0.1)] {
            let y = self.ground - u * y;
            c.draw_line(
                Point::new(x - u * half, y),
                Point::new(x + u * half, y),
                line,
                color,
            );
            for side in [-half, half] {
                let from = Point::new(x + u * side, y);
                let mut last = from;
                for i in 1..=8 {
                    let next = self.wire(from, r.right() + u * 0.1, i as f32 / 8.);
                    c.draw_line(last, next, line * 0.35, color);
                    last = next;
                }
            }
        }
    }
    fn paint_tree(&self, c: &mut Canvas<'_>, r: Rect, sky: &Air, t: &Theme) {
        let u = self.unit;
        let x = self.x - u * 0.24;
        if x < r.x + u * 0.1 {
            return;
        }
        let at = |dx: f32, y: f32| Point::new(x + u * dx, self.ground - u * y);
        let leaf = sky.lawn.mix(sky.leaf, 0.42);
        let trunk = sky.solid(0.75, t);
        for (dx, y, radius) in [(0., 0.3, 0.13), (-0.07, 0.22, 0.09), (0.08, 0.21, 0.08)] {
            c.fill_circle(at(dx, y), u * radius, leaf);
        }
        c.draw_line(at(0., 0.), at(0., 0.24), u * 0.022, trunk);
        c.draw_line(at(0., 0.13), at(0.045, 0.2), u * 0.014, trunk);
    }
    fn paint_house(&self, c: &mut Canvas<'_>, sky: &Air, panels: Option<bool>, t: &Theme) {
        let u = self.unit;
        let at = |x: f32, y: f32| Point::new(self.x + u * x, self.ground - u * y);
        let end = GABLE + LONG;
        let top = WALL + RISE;
        let mid = GABLE * 0.5;
        let front = sky.solid(0.02, t);
        let side = sky.solid(0.16, t);
        c.fill_polygon(
            &[at(GABLE, 0.), at(end, 0.), at(end, WALL), at(GABLE, WALL)],
            side,
        );
        c.fill_polygon(
            &[
                at(0., 0.),
                at(GABLE, 0.),
                at(GABLE, WALL),
                at(mid, top),
                at(0., WALL),
            ],
            front,
        );
        // The roof hangs over a little on every side.
        let over = 0.03;
        let roof = sky.solid(0.8, t);
        let slope = |along: f32, down: f32| {
            let x = mid + (GABLE - mid) * down;
            at(x + LONG * along, top - RISE * down)
        };
        let low = 1. + over * 3.;
        c.fill_polygon(
            &[
                slope(-0.03, 0.),
                slope(1.03, 0.),
                slope(1.03, low),
                slope(-0.03, low),
            ],
            roof,
        );
        let edge = u * 0.03;
        let left = at(-over, WALL - over * RISE / mid);
        c.draw_line(at(mid, top), left, edge, roof);
        c.draw_line(slope(-0.03, 0.), slope(-0.03, low), edge, roof);
        if let Some(on) = panels {
            let glass = sky.solid(1., t).mix(sky.blue, 0.5);
            let glass = if on { glass.mix(sky.warm, 0.06) } else { glass };
            let shine = glass.mix(paper(t), if on { 0.26 } else { 0.1 });
            const COLUMNS: usize = 5;
            for column in 0..COLUMNS {
                for row in 0..2 {
                    let step = 0.9 / COLUMNS as f32;
                    let x = 0.05 + step * column as f32;
                    let y = 0.12 + 0.4 * row as f32;
                    let (w, h) = (step * 0.9, 0.36);
                    // Light lies across all of them in one diagonal.
                    let near = 1. - ((column as f32 + row as f32 * 0.8) * 0.36 - 0.75).abs();
                    let color = glass.mix(shine, near.clamp(0., 1.));
                    c.fill_polygon(
                        &[
                            slope(x, y),
                            slope(x + w, y),
                            slope(x + w, y + h),
                            slope(x, y + h),
                        ],
                        color,
                    );
                }
            }
        }
        // Windows shine when it is dark outside.
        let night = 1. - sky.day;
        let pane = sky.solid(0.55, t).mix(sky.top, 0.55);
        let lamp = sky.warm.mix(paper(t), 0.45);
        let pane = pane.mix(lamp, 0.1 + 0.9 * smooth(night * 1.6));
        let window = |c: &mut Canvas<'_>, x: f32, y: f32, w: f32, h: f32| {
            let a = at(x, y + h);
            let r = Rect::new(a.x, a.y, w * u, h * u);
            c.fill_rounded_rect(r, CornerRadii::all(u * 0.008), pane);
        };
        window(c, mid - 0.045, WALL + 0.03, 0.09, 0.09);
        window(c, 0.05, 0.1, 0.1, 0.11);
        window(c, GABLE + 0.08, 0.1, 0.14, 0.11);
        window(c, GABLE + 0.27, 0.1, 0.14, 0.11);
        let door = at(GABLE - 0.14, 0.2);
        let door = Rect::new(door.x, door.y, u * 0.09, u * 0.2);
        c.fill_rounded_rect(door, CornerRadii::ZERO, sky.solid(0.6, t));
    }
    fn paint_battery(&self, c: &mut Canvas<'_>, sky: &Air, level: f32, color: Color, t: &Theme) {
        let (r, u) = (self.battery, self.unit);
        let round = CornerRadii::all(u * 0.03);
        c.fill_rounded_rect(r, round, sky.solid(0.02, t));
        let gap = u * 0.026;
        let well = r.inset(Insets::all(gap));
        let inside = round.inner(gap);
        c.fill_rounded_rect(well, inside, sky.solid(0.75, t));
        let high = well.height * level.clamp(0., 1.);
        if high > 0.5 {
            let fill = Rect::new(well.x, well.bottom() - high, well.width, high);
            c.fill_rounded_rect(fill, inside, color);
        }
    }
}
/// Drops of light with a tail along a path. The tail says where they come from, also when they
/// stand still.
fn run_along(c: &mut Canvas<'_>, path: &[Point], run: f32, u: f32, [from, to]: [Color; 2]) {
    let length = |pair: &[Point]| (pair[1].x - pair[0].x).hypot(pair[1].y - pair[0].y);
    let whole: f32 = path.windows(2).map(length).sum();
    let at = |mut far: f32| {
        for pair in path.windows(2) {
            let long = length(pair);
            if far <= long && long > 0. {
                let k = far / long;
                return Point::new(
                    pair[0].x + (pair[1].x - pair[0].x) * k,
                    pair[0].y + (pair[1].y - pair[0].y) * k,
                );
            }
            far -= long;
        }
        path[path.len() - 1]
    };
    let gap = u * RUN;
    let tail = u * 0.22;
    let mut head = run.rem_euclid(gap) + gap * 0.5 - gap;
    while head < whole + tail {
        const PARTS: usize = 12;
        let mut last = None;
        for i in 0..=PARTS {
            let k = i as f32 / PARTS as f32;
            let far = head - tail * (1. - k);
            if !(0. ..=whole).contains(&far) {
                last = None;
                continue;
            }
            let next = at(far);
            if let Some(before) = last {
                c.draw_line(before, next, u * 0.034, from.mix(to, k * k));
            }
            last = Some(next);
        }
        if (0. ..=whole).contains(&head) {
            c.fill_circle(at(head), u * 0.026, to);
        }
        head += gap;
    }
}
fn smooth(t: f32) -> f32 {
    let t = t.clamp(0., 1.);
    t * t * (3. - 2. * t)
}

impl Widget for HomeEnergy {
    fn id(&self) -> WidgetId {
        self.id
    }
    fn measure(&self, c: Constraints, _: &UiContext<'_>) -> Size {
        self.card.measure(c)
    }
    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        if !std::mem::replace(&mut self.shown, true) {
            let (clock, level) = self.aims();
            self.clock.snap_to(clock);
            self.level.snap_to(level);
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
        let used = self.row(HOUSE).map_or_else(String::new, |(value, _)| value);
        let (first, second) = match size {
            GlanceSize::Large => {
                let own = self.seen_now().1.own();
                let own =
                    own.map_or_else(String::new, |v| format!("  ·  {v:.0}% {}", self.words.own));
                (self.name.clone(), format!("{}{own}", self.from()))
            }
            _ => (used, self.from().to_owned()),
        };
        let small = size == GlanceSize::Small;
        let font = if small { a.copy_lg } else { a.heading };
        let ink = if size == GlanceSize::Large {
            p.text
        } else {
            self.card.state().ink(t)
        };
        text(c, title, &first, (font, FontWeight::SemiBold), ink, 0.);
        let font = if small { a.meta } else { a.copy };
        self.card.paint_detail(c, detail, &second, font, p.muted, t);
        if !self.places.time.is_empty() {
            // Another hour than now is said clearly.
            let (weight, ink) = if self.look.is_some() {
                (FontWeight::SemiBold, p.text)
            } else {
                (FontWeight::Regular, p.muted)
            };
            let font = (a.copy, weight);
            text(
                c,
                self.places.time,
                &self.time(),
                font,
                ink.with_alpha(seen),
                1.,
            );
        }
        self.paint_values(c, t, seen);
        self.paint_day(c, ctx, seen);
    }
    fn wants_tick(&self) -> bool {
        let (clock, level) = self.aims();
        self.card.is_moving()
            || self.clock.value() != clock
            || self.level.value() != level
            || (self.lively && self.is_running())
    }
    fn tick_interval_ms(&self) -> Option<f32> {
        let (clock, level) = self.aims();
        let calm =
            !self.card.is_moving() && self.clock.value() == clock && self.level.value() == level;
        (calm && self.is_running()).then_some(FRAME)
    }
    fn handle_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        let (mut response, act) = self.controls.event(self.id, e, ctx);
        if let Some(act) = act {
            self.act(act);
        }
        let leaves = matches!(e, Event::FocusLost)
            || matches!(e, Event::KeyDown { key: Key::Escape, .. } if ctx.is_focused(self.id));
        if leaves && self.look.take().is_some() {
            response = response.merge(EventResponse::HANDLED_REPAINT);
        }
        let motion = &ctx.theme.motion;
        self.lively = !motion.reduced;
        if let Event::Tick { dt_ms } = e {
            response.needs_repaint |= self.card.advance(*dt_ms, motion);
            if self.lively && self.is_running() {
                self.waited += dt_ms.max(0.);
                // Slow light needs no more than this many pictures.
                if self.waited >= FRAME - 1. {
                    let seconds = (std::mem::take(&mut self.waited) / 1000.).min(0.1);
                    let flows = self.seen_now().1.flows();
                    for (run, kw) in self.run.iter_mut().zip(flows) {
                        let speed = 0.16 + 0.3 * (kw.abs() as f32 / 5.).min(1.).sqrt();
                        *run = (*run + speed * seconds).rem_euclid(RUN);
                    }
                    response.needs_repaint = true;
                }
            }
        }
        let (clock, level) = self.aims();
        response = response
            .merge(tick(&mut self.clock, clock, e, ctx.theme))
            .merge(tick(&mut self.level, level, e, ctx.theme));
        response.request_tick |= self.wants_tick();
        response
    }
    card_access!();
}
/// Milliseconds between two pictures while only the light runs.
const FRAME: f32 = 40.;
/// From one drop of light to the next, in units of the scene.
const RUN: f32 = 0.45;
