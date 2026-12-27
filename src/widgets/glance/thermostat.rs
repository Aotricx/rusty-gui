//! A thermostat: a dome to turn, warm or cool light, and the plan of the day.
use super::home_parts::{
    Act, Controls, Deed, Look, Sign, band, blended_band, cool, draw_sign, light, on_ring,
    round_button, text, tick, warm, well,
};
use super::{GlanceCard, GlanceSize, GlanceState};
use crate::{AccessAction, font, prelude::*, widgets::draw_icon};
use std::f32::consts::TAU;

/// What a person asks of the heating.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ClimateMode {
    /// Warms up to the target.
    Heat,
    /// Cools down to the target.
    Cool,
    /// Warms or cools as needed.
    Auto,
    /// Does nothing.
    Off,
}
impl ClimateMode {
    const ALL: [Self; 4] = [Self::Heat, Self::Cool, Self::Auto, Self::Off];
}

/// What the heating does right now, as the device reports it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum ClimateActivity {
    /// The target is reached.
    #[default]
    Idle,
    /// Warm air or water is flowing.
    Heating,
    /// Cool air is flowing.
    Cooling,
}

/// A part of the day with its own target. It lasts until the next one begins.
#[derive(Clone, Debug, PartialEq)]
pub struct ClimatePeriod {
    /// When it begins, in minutes after midnight.
    pub from: u16,
    /// The target, on the scale of the thermostat.
    pub target: f64,
    /// Its name, such as "Night".
    pub name: String,
}
impl ClimatePeriod {
    /// A period that begins at `from` minutes after midnight.
    pub fn new(from: u16, target: f64, name: impl Into<String>) -> Self {
        Self {
            from: from % 1440,
            target,
            name: name.into(),
        }
    }
}

/// What a person changed on a [`Thermostat`]. The card shows the wish at once; the app sends it
/// to the device.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ThermostatChange {
    /// The new target.
    Target(f64),
    /// The new mode.
    Mode(ClimateMode),
    /// Whether the fan runs all the time.
    Fan(bool),
}

/// The words on a [`Thermostat`], for another language or another tone.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ThermostatWords {
    /// The three activities and "Off".
    pub idle: String,
    /// While it warms.
    pub heating: String,
    /// While it cools.
    pub cooling: String,
    /// While it is switched off.
    pub off: String,
    /// The modes in the order heat, cool, auto, off.
    pub modes: [String; 4],
    /// Stands before the measured temperature.
    pub now: String,
    /// Stands above the next change of the plan.
    pub next: String,
    /// Stands between a period and its end.
    pub until: String,
    /// Stands before the humidity.
    pub humidity: String,
    /// The fan runs all the time, and only when needed.
    pub fan: [String; 2],
    /// Name of the dome for a screen reader.
    pub target: String,
    /// Names of the two round buttons.
    pub steps: [String; 2],
}
impl Default for ThermostatWords {
    fn default() -> Self {
        Self {
            idle: "Idle".into(),
            heating: "Heating".into(),
            cooling: "Cooling".into(),
            off: "Off".into(),
            modes: ["Heat", "Cool", "Auto", "Off"].map(Into::into),
            now: "Now".into(),
            next: "Next".into(),
            until: "until".into(),
            humidity: "Humidity".into(),
            fan: ["Fan on", "Fan auto"].map(Into::into),
            target: "Target temperature".into(),
            steps: ["Cooler", "Warmer"].map(Into::into),
        }
    }
}

const DOME: usize = 0;
const NUMBER: usize = 1;
const LESS: usize = 2;
const MORE: usize = 3;
const TITLE: usize = 4;
const RIBBON: usize = 5;
const FAN: usize = 6;
const MODES: usize = 10;

/// Half of the dome, in turns from its top.
const REACH: f32 = 0.28;

/// A thermostat in three sizes: a dome to turn, the target in the middle, and light that is warm
/// while it heats and cool while it cools.
///
/// All temperatures are on the scale the app uses. Small has the target and two buttons, Medium
/// adds the next change of the plan, and Large the mode, the fan and the whole day.
///
/// ```
/// use rusty_gui::{ClimateActivity, Thermostat, ThermostatChange};
/// let mut hall = Thermostat::new("Hall", 21.5)
///     .with_now(19.)
///     .with_activity(ClimateActivity::Heating);
/// hall.set_target(22.);
/// assert_eq!(hall.target(), 22.);
/// assert_eq!(hall.take_change(), None::<ThermostatChange>);
/// ```
#[derive(Debug)]
pub struct Thermostat {
    id: WidgetId,
    card: GlanceCard,
    controls: Controls,
    name: String,
    target: f64,
    now: Option<f64>,
    range: [f64; 3],
    unit: String,
    mode: ClimateMode,
    activity: ClimateActivity,
    humidity: Option<u8>,
    fan: Option<bool>,
    plan: Vec<ClimatePeriod>,
    minute: u16,
    words: ThermostatWords,
    change: Option<ThermostatChange>,
    /// The target the app gave, before the range cut it off.
    given: f64,
    /// The target before the drag that is going on.
    before: Option<f64>,
    knob: Animated<f32>,
    glow: Animated<f32>,
    shown: bool,
    places: Places,
}
impl Thermostat {
    /// A thermostat called `name`, set to `target`. The scale goes from 10 to 30 in halves.
    pub fn new(name: impl Into<String>, target: f64) -> Self {
        let still = |v| Animated::new(v, Pace::Slow, Easing::EaseOutCubic);
        let mut new = Self {
            id: WidgetId::next(),
            card: GlanceCard::new(),
            controls: Controls::default(),
            name: name.into(),
            target,
            now: None,
            range: [10., 30., 0.5],
            unit: "°".into(),
            mode: ClimateMode::Heat,
            activity: ClimateActivity::Idle,
            humidity: None,
            fan: None,
            plan: Vec::new(),
            minute: 0,
            words: ThermostatWords::default(),
            change: None,
            given: target,
            before: None,
            knob: still(0.),
            glow: still(0.),
            shown: false,
            places: Places::default(),
        };
        new.target = new.fit(target);
        new
    }
    /// The measured temperature. Without one the card says that there is no reading.
    #[must_use]
    pub fn with_now(mut self, now: f64) -> Self {
        self.set_now(Some(now));
        self
    }
    /// The lowest and the highest target, and the step between two.
    #[must_use]
    pub fn with_range(mut self, min: f64, max: f64, step: f64) -> Self {
        if min.is_finite() && max.is_finite() && max > min && step.is_finite() && step > 0. {
            self.range = [min, max, step.min(max - min)];
        }
        self.target = self.fit(self.given);
        self
    }
    /// What stands behind every temperature, "°" unless you say otherwise.
    #[must_use]
    pub fn with_unit(mut self, unit: impl Into<String>) -> Self {
        self.unit = unit.into();
        self
    }
    /// The chosen mode.
    #[must_use]
    pub fn with_mode(mut self, mode: ClimateMode) -> Self {
        self.mode = mode;
        self
    }
    /// What the device does.
    #[must_use]
    pub fn with_activity(mut self, activity: ClimateActivity) -> Self {
        self.activity = activity;
        self
    }
    /// The humidity of the room in percent.
    #[must_use]
    pub fn with_humidity(mut self, percent: u8) -> Self {
        self.humidity = Some(percent.min(100));
        self
    }
    /// Whether the fan runs all the time. Without this there is no button for it.
    #[must_use]
    pub fn with_fan(mut self, on: bool) -> Self {
        self.fan = Some(on);
        self
    }
    /// The plan of the day and the minute after midnight it is now.
    #[must_use]
    pub fn with_plan(
        mut self,
        periods: impl IntoIterator<Item = ClimatePeriod>,
        minute: u16,
    ) -> Self {
        self.plan = periods
            .into_iter()
            .filter(|p| p.target.is_finite())
            .collect();
        self.plan.sort_by_key(|p| p.from);
        self.minute = minute % 1440;
        self
    }
    /// Other words.
    #[must_use]
    pub fn with_words(mut self, words: ThermostatWords) -> Self {
        self.words = words;
        self
    }
    /// One layout for good. Otherwise the rectangle decides.
    #[must_use]
    pub fn with_size(mut self, size: GlanceSize) -> Self {
        self.set_size(Some(size));
        self
    }
    /// How far the readings can be trusted.
    #[must_use]
    pub fn with_state(mut self, state: GlanceState) -> Self {
        self.set_state(state);
        self
    }
    /// Chooses the layout, or lets the rectangle decide.
    pub fn set_size(&mut self, size: Option<GlanceSize>) {
        self.card.set_size(size);
    }
    /// Says how far the readings can be trusted. Nobody can turn a dome that is not connected.
    pub fn set_state(&mut self, state: GlanceState) {
        self.card.set_state(state);
    }
    /// A new measurement.
    pub fn set_now(&mut self, now: Option<f64>) {
        self.now = now.filter(|v| v.is_finite());
    }
    /// A new target, for example from the device. A drag that is going on wins.
    pub fn set_target(&mut self, target: f64) {
        if self.before.is_none() {
            self.target = self.fit(target);
        }
    }
    /// The mode the device reports.
    pub fn set_mode(&mut self, mode: ClimateMode) {
        self.mode = mode;
    }
    /// What the device does now.
    pub fn set_activity(&mut self, activity: ClimateActivity) {
        self.activity = activity;
    }
    /// The minute after midnight, which moves the mark in the plan.
    pub fn set_minute(&mut self, minute: u16) {
        self.minute = minute % 1440;
    }
    /// The target, also in the middle of a drag.
    #[must_use]
    pub fn target(&self) -> f64 {
        self.target
    }
    /// The mode.
    #[must_use]
    pub fn mode(&self) -> ClimateMode {
        self.mode
    }
    /// The last change a person made. A drag counts when it ends.
    pub fn take_change(&mut self) -> Option<ThermostatChange> {
        self.change.take()
    }

    fn fit(&self, v: f64) -> f64 {
        let [min, max, step] = self.range;
        if !v.is_finite() {
            return min;
        }
        (min + ((v - min) / step).round() * step).clamp(min, max)
    }
    /// Where a temperature is on the scale, from 0 to 1.
    fn part(&self, v: f64) -> f32 {
        let [min, max, _] = self.range;
        ((v - min) / (max - min)).clamp(0., 1.) as f32
    }
    fn say(&self, v: f64) -> String {
        let decimals = usize::from(self.range[2].fract() != 0.);
        format!("{v:.decimals$}{}", self.unit).replace('-', "\u{2212}")
    }
    fn doing(&self) -> ClimateActivity {
        if self.mode == ClimateMode::Off || !self.card.state().is_live() {
            ClimateActivity::Idle
        } else {
            self.activity
        }
    }
    fn warmth(&self) -> f32 {
        f32::from(self.doing() != ClimateActivity::Idle)
    }
    fn word(&self) -> &str {
        match (self.mode, self.activity) {
            (ClimateMode::Off, _) => &self.words.off,
            (_, ClimateActivity::Idle) => &self.words.idle,
            (_, ClimateActivity::Heating) => &self.words.heating,
            (_, ClimateActivity::Cooling) => &self.words.cooling,
        }
    }
    /// Whether the scale is that of cooling: from the top down.
    fn cools(&self) -> bool {
        match self.activity {
            ClimateActivity::Cooling => true,
            ClimateActivity::Heating => false,
            ClimateActivity::Idle => self.mode == ClimateMode::Cool,
        }
    }
    /// The color of a temperature: amber to red when it heats, sea to blue when it cools.
    fn tone(&self, part: f32, t: &Theme) -> Color {
        let color = if self.cools() {
            cool(t, part)
        } else {
            warm(t, part)
        };
        self.card.state().tint(color, t)
    }
    fn next(&self) -> Option<&ClimatePeriod> {
        (self.plan.iter())
            .find(|p| p.from > self.minute)
            .or_else(|| self.plan.first())
            .filter(|_| self.plan.len() > 1)
    }
    fn period(&self) -> Option<&ClimatePeriod> {
        (self.plan.iter().rev())
            .find(|p| p.from <= self.minute)
            .or_else(|| self.plan.last())
    }
    fn usable(&self) -> bool {
        matches!(self.card.state(), GlanceState::Live | GlanceState::Stale(_))
    }
    /// The center of the dome, the radius of its band and how wide that is.
    fn dome(r: Rect, t: &Theme) -> (Point, f32, f32) {
        let width = (r.width * 0.075).max(t.spacing.s2);
        (r.center(), r.width * 0.5, width)
    }
    fn turn(part: f32) -> f32 {
        (part * 2. - 1.) * REACH
    }
    /// The temperature the pointer is at. Below the dome it is one of the two ends.
    fn aim(&self, pos: Point) -> f64 {
        let o = self.places.dome.center();
        let turn = (pos.x - o.x).atan2(o.y - pos.y) / TAU;
        let part = (turn.clamp(-REACH, REACH) / REACH + 1.) * 0.5;
        let [min, max, _] = self.range;
        self.fit(min + f64::from(part) * (max - min))
    }
    fn step(&mut self, steps: f64) {
        self.want(self.target + steps * self.range[2]);
    }
    /// A person asks for `target`.
    fn want(&mut self, target: f64) {
        let target = self.fit(target);
        if target != self.target {
            self.target = target;
            self.change = Some(ThermostatChange::Target(target));
        }
    }
    fn act(&mut self, act: Act) {
        match act {
            Act::Press(LESS) => self.step(-1.),
            Act::Press(MORE) => self.step(1.),
            Act::Press(FAN) => {
                let on = !self.fan.unwrap_or_default();
                self.fan = Some(on);
                self.change = Some(ThermostatChange::Fan(on));
            }
            Act::Press(key) => {
                let mode = key.checked_sub(MODES).and_then(|i| ClimateMode::ALL.get(i));
                if let Some(mode) = mode.filter(|m| **m != self.mode) {
                    self.mode = *mode;
                    self.change = Some(ThermostatChange::Mode(*mode));
                }
            }
            Act::Drag(_, pos) => {
                self.before.get_or_insert(self.target);
                self.target = self.aim(pos);
                self.knob.snap_to(self.part(self.target));
            }
            Act::Drop(_) => {
                if self.before.take().is_some_and(|old| old != self.target) {
                    self.change = Some(ThermostatChange::Target(self.target));
                }
            }
            Act::Undo(_) => {
                if let Some(old) = self.before.take() {
                    self.target = old;
                }
            }
            Act::Step(_, steps) => self.step(steps),
            Act::End(_, most) => self.want(self.range[usize::from(most)]),
            Act::Set(_, v) => self.want(v),
        }
    }
    /// The number in the middle: the target, or what is measured while nothing is wanted.
    fn main(&self) -> String {
        if !self.card.state().has_value() {
            return "–".into();
        }
        if self.mode == ClimateMode::Off {
            return self.now.map_or_else(|| "–".into(), |v| self.say(v));
        }
        self.say(self.target)
    }
    fn measured(&self) -> Option<String> {
        let now = self.now.filter(|_| self.card.state().has_value())?;
        Some(format!("{} {}", self.words.now, self.say(now)))
    }
    fn detail(&self) -> String {
        let mut out = self.word().to_owned();
        if let Some(percent) = self.humidity {
            out += &format!("  ·  {} {percent}%", self.words.humidity);
        }
        out
    }
    /// Everything on the card in one sentence.
    fn summary(&self) -> String {
        let mut out = format!("{}, {}", self.name, self.word());
        if self.mode != ClimateMode::Off && self.card.state().has_value() {
            out += &format!(", {} {}", self.words.target, self.say(self.target));
        }
        if let Some(now) = self.measured() {
            out += &format!(", {now}");
        }
        if let Some(percent) = self.humidity {
            out += &format!(", {} {percent}%", self.words.humidity);
        }
        if let Some(p) = self.next() {
            let time = crate::locale::current().minutes(p.from);
            out += &format!(
                ", {} {time} {} {}",
                self.words.next,
                p.name,
                self.say(p.target)
            );
        }
        if let Some(words) = self.card.state().words() {
            out += &format!(", {words}");
        }
        crate::untrusted::display_text(&out).into_owned()
    }

    fn arrange(&mut self, r: Rect, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        let (s, a) = (t.spacing, t.type_scale);
        let size = self.card.begin(r, ctx);
        let inner = self.card.content(t);
        let large = size == GlanceSize::Large;
        let mut p = Places::default();
        // Small is a tile, and the right part of Medium is the same tile.
        let tile = if size == GlanceSize::Medium {
            Rect::new(r.right() - r.height, r.y, r.height, r.height)
        } else {
            r
        };
        let button = if large {
            t.control_heights.lg
        } else {
            t.control_heights.md
        };
        let (o, radius, number);
        if large {
            radius = 94.;
            number = a.display * 2.;
            o = Point::new(r.center().x, r.y + s.s8 + s.s0_5 + radius);
            let y = o.y + radius * 0.19 - button * 0.5;
            p.less = Rect::new(inner.x, y, button, button);
            p.more = Rect::new(inner.right() - button, y, button, button);
        } else {
            radius = ((tile.width.min(tile.height) - s.s3 * 2.) * 0.5 - s.s3).max(1.);
            number = a.display * 1.25;
            o = Point::new(tile.center().x, tile.y + s.s5 + radius);
            let y = tile.bottom() - s.s3 - button;
            p.less = Rect::new(tile.x + s.s3, y, button, button);
            p.more = Rect::new(tile.right() - s.s3 - button, y, button, button);
            let left = p.less.right() + s.s0_5;
            p.word = Rect::new(left, y, p.more.x - s.s0_5 - left, button);
        }
        p.dome = Rect::new(o.x - radius, o.y - radius, radius * 2., radius * 2.);
        let wide = radius * 1.7;
        let line = font::line_height(number);
        p.number = Rect::new(o.x - wide * 0.5, o.y - line * 0.82, wide, line);
        let copy = if large { a.copy } else { a.meta };
        p.below = Rect::new(
            o.x - radius * 0.8,
            p.number.bottom() - s.s0_5,
            radius * 1.6,
            font::line_height(copy),
        );
        let first = font::line_height(a.heading);
        let second = font::line_height(a.copy);
        match size {
            GlanceSize::Small => p.title = p.below,
            GlanceSize::Medium => {
                let left = Rect::new(inner.x, inner.y, tile.x - inner.x, inner.height);
                let y = left.bottom() - first - second - s.s0_5;
                p.title = Rect::new(left.x, y, left.width, first);
                p.detail = Rect::new(left.x, y + first + s.s0_5, left.width, second);
                if !self.plan.is_empty() {
                    p.next = Rect::new(left.x, left.y, left.width, s.s8 + s.s1);
                    p.ribbon = Rect::new(left.x, p.next.bottom() + s.s1_5, left.width, s.s4);
                }
            }
            GlanceSize::Large => {
                let h = ctx.control_height();
                p.modes = Rect::new(inner.x, inner.bottom() - h, inner.width, h);
                let label = font::line_height(a.meta);
                let mut y = p.modes.y - s.s3;
                if !self.plan.is_empty() {
                    y -= label;
                    p.hours = Rect::new(inner.x, y, inner.width, label);
                    y -= s.s1_5 + s.s6;
                    p.ribbon = Rect::new(inner.x, y, inner.width, s.s6);
                    y -= s.s3;
                }
                let title = y - first - second - s.s0_5;
                let mut width = inner.width;
                if self.fan.is_some() {
                    let words = self.words.fan.iter();
                    let widest = words
                        .map(|w| font::measure_text(w, a.copy, FontWeight::Medium).width)
                        .fold(0., f32::max);
                    let w = widest.ceil() + s.s3 * 2. + s.s4 + s.s1_5;
                    let y = title + (first + second + s.s0_5 - h) * 0.5;
                    p.fan = Rect::new(inner.right() - w, y, w, h);
                    width -= w + s.s3;
                }
                p.title = Rect::new(inner.x, title, width, first);
                p.detail = Rect::new(inner.x, title + first + s.s0_5, width, second);
            }
        }
        for (key, place) in [
            (DOME, p.dome),
            (NUMBER, p.number),
            (LESS, p.less),
            (MORE, p.more),
        ] {
            self.card.part(key, place, ctx);
        }
        for (key, place) in [(TITLE, p.title), (RIBBON, p.ribbon)] {
            if !place.is_empty() {
                self.card.part(key, place, ctx);
            }
        }
        self.places = p;
        self.place_controls(ctx);
    }
    fn place_controls(&mut self, ctx: &UiContext<'_>) {
        let p = self.places;
        let usable = self.usable();
        let turns = usable && self.mode != ClimateMode::Off;
        let [min, max, step] = self.range;
        self.controls.start();
        let (o, radius, width) = Self::dome(p.dome, ctx.theme);
        let grip = ctx.control_height().max(width) * 0.5;
        // Down to where the round buttons begin, and not over them.
        let area = Rect::new(
            o.x - radius - grip,
            o.y - radius - grip,
            (radius + grip) * 2.,
            (o.y + radius * 0.19 + width) - (o.y - radius - grip),
        );
        // A finger gets more room than the disc shows.
        let more_room = ((ctx.control_height() - p.less.height) * 0.5).max(0.);
        let [below, above] = [p.less, p.more].map(|r| r.inflate(more_room));
        // In Large the round buttons stand beside the feet of the dome.
        let mut area = area;
        if below.y < area.bottom() {
            let (left, right) = (area.x.max(below.right()), area.right().min(above.x));
            area = Rect::new(left, area.y, right - left, area.height);
        }
        let area = area.intersection(&self.card.bounds()).unwrap_or(area);
        let value = Deed::Turn([self.target, min, max, step], self.say(self.target));
        let c = &mut self.controls;
        c.add(DOME, area, &self.words.target, value, turns);
        c.ring(o, radius - grip, radius + grip);
        let [less, more] = &self.words.steps;
        c.add(LESS, below, less, Deed::Press, turns && self.target > min);
        c.add(MORE, above, more, Deed::Press, turns && self.target < max);
        if let Some(on) = self.fan {
            let word = &self.words.fan[usize::from(!on)];
            c.add(FAN, p.fan, word, Deed::Toggle(on), usable);
        }
        if !p.modes.is_empty() {
            for (i, mode) in ClimateMode::ALL.into_iter().enumerate() {
                let deed = Deed::Pick(mode == self.mode);
                let name = &self.words.modes[i];
                c.add(MODES + i, segment(p.modes, i), name, deed, usable);
            }
        }
    }

    fn paint_dome(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        let p = &t.palette;
        let (o, r, width) = Self::dome(self.card.drawn(DOME), t);
        let off = self.mode == ClimateMode::Off || !self.card.state().has_value();
        let track = p
            .neutral_scale
            .step(if t.mode == ThemeMode::Dark { 5 } else { 4 });
        band(c, o, r, width, [-REACH, REACH], track);
        let target = if t.motion.reduced {
            self.part(self.target)
        } else {
            self.knob.value()
        };
        let now = self.now.map(|v| self.part(v));
        if !off {
            let pale = |part: f32| self.tone(part, t).mix(p.surface, 0.68);
            // What is done is pale, what is still to do is strong, as on a route.
            let done = match (now, self.doing()) {
                (Some(now), ClimateActivity::Heating) => now.min(target),
                (Some(now), ClimateActivity::Cooling) => now.max(target),
                _ => target,
            };
            let (from, to) = if self.cools() { (done, 1.) } else { (0., done) };
            // Where the two meet both end flat, below the notch.
            let open = (done - target).abs() > f32::EPSILON;
            let along = |a: f32, b: f32| move |k: f32| a + (b - a) * k;
            let part = along(from, to);
            let ends = [Self::turn(from), Self::turn(to)];
            let round = if self.cools() {
                [!open, true]
            } else {
                [true, !open]
            };
            blended_band(c, o, r, width, ends, round, |k| pale(part(k)));
            let (from, to) = (done.min(target), done.max(target));
            if to > from {
                let part = along(from, to);
                let ends = [Self::turn(from), Self::turn(to)];
                blended_band(c, o, r, width, ends, [false; 2], |k| self.tone(part(k), t));
            }
        }
        // Where the room is: a notch in the band.
        if let Some(now) = now.filter(|_| self.card.state().has_value()) {
            let turn = Self::turn(now);
            let (a, b) = (r - width * 0.5, r + width * 0.5);
            let ends = [on_ring(o, a, turn), on_ring(o, b, turn)];
            c.draw_line(ends[0], ends[1], t.spacing.s1_5, p.surface);
            let reach = t.spacing.s0_5;
            c.draw_line(
                on_ring(o, a + reach, turn),
                on_ring(o, b - reach, turn),
                t.focus_width,
                p.text,
            );
        }
        if off {
            return;
        }
        let at = on_ring(o, r, Self::turn(target));
        let tone = self.tone(target, t);
        let look = self.controls.look(self.id, DOME, ctx);
        let halo = if look.press { 1.7 } else { 1.45 };
        c.fill_circle(at, width * halo, tone.with_alpha(0.2));
        c.fill_circle(at, width * 0.92, p.surface);
        c.fill_circle(at, width * 0.66, tone);
        if look.focus {
            let side = width * 1.84;
            let knob = Rect::new(at.x - side * 0.5, at.y - side * 0.5, side, side);
            let round = CornerRadii::all(side * 0.5);
            c.draw_focus_ring(knob, round, t.focus_width, t.focus_offset, p.focus);
            c.mark_focus(self.controls.rect(DOME));
        }
    }
    fn paint_plan(&self, c: &mut Canvas<'_>, t: &Theme, seen: f32) {
        let r = self.card.drawn(RIBBON);
        if self.places.ribbon.is_empty() || self.plan.is_empty() {
            return;
        }
        let (p, s) = (&t.palette, t.spacing);
        let x = |minute: u16| r.x + r.width * f32::from(minute) / 1440.;
        let gap = s.s0_5 * 0.5;
        let last = self.plan.len() - 1;
        // The night before midnight goes on after it.
        let mut spans = vec![(0, self.plan[0].from, last)];
        for (i, period) in self.plan.iter().enumerate() {
            let end = self.plan.get(i + 1).map_or(1440, |n| n.from);
            spans.push((period.from, end, i));
        }
        let targets = || self.plan.iter().map(|p| self.part(p.target));
        let (low, high) = (targets().fold(1., f32::min), targets().fold(0., f32::max));
        for (from, to, i) in spans.into_iter().filter(|(a, b, _)| a < b) {
            let here = (from..to).contains(&self.minute);
            let part = self.part(self.plan[i].target);
            let tone = self.tone(part, t);
            let ink = if here {
                tone
            } else {
                tone.mix(p.surface, 0.62)
            };
            // The warmer, the higher.
            let rise = if high > low {
                (part - low) / (high - low)
            } else {
                1.
            };
            let height = r.height * (0.34 + 0.66 * rise);
            let end = |on: bool| if on { gap } else { 0. };
            let (a, b) = (x(from) + end(from > 0), x(to) - end(to < 1440));
            let place = Rect::new(a, r.bottom() - height, (b - a).max(0.), height);
            c.fill_rounded_rect(place, CornerRadii::all(t.radii.xs * 0.75), ink);
        }
        let at = x(self.minute).clamp(r.x + s.s0_5, r.right() - s.s0_5);
        let mark = Rect::new(at - 1., r.y - s.s0_5, s.s0_5, r.height + s.s1);
        let around = mark.inflate(s.s0_5 * 0.75);
        c.fill_rounded_rect(around, CornerRadii::all(s.s1), p.surface);
        c.fill_rounded_rect(mark, CornerRadii::all(s.s0_5), p.text);
        let row = self.places.hours;
        let (Some(here), false) = (self.period(), row.is_empty()) else {
            return;
        };
        let font = (t.type_scale.meta, FontWeight::Regular);
        let ink = p.muted.with_alpha(seen);
        if let Some(next) = self.next() {
            let time = crate::locale::current().minutes(next.from);
            let left = format!("{} {} {time}", here.name, self.words.until);
            let right = format!("{} {}", next.name, self.say(next.target));
            let width = font::measure_text(&right, font.0, font.1).width.ceil() + 1.;
            let mut place = row;
            place.width -= width + s.s2;
            text(c, place, &left, font, p.text.with_alpha(seen), 0.);
            text(c, row, &right, font, ink, 1.);
        } else {
            text(c, row, &here.name, font, ink, 0.);
        }
    }
    fn paint_modes(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>, seen: f32) {
        let t = ctx.theme;
        let (p, r) = (&t.palette, self.places.modes);
        let round = CornerRadii::all(t.radii.control().min(r.height * 0.5));
        c.fill_rounded_rect(r, round, well(t).with_alpha(seen));
        for (i, mode) in ClimateMode::ALL.into_iter().enumerate() {
            let place = segment(r, i);
            let thumb = place.inset(Insets::all(t.spacing.s0_5));
            let inner = round.inner(t.spacing.s0_5);
            let look = self.controls.look(self.id, MODES + i, ctx);
            let on = mode == self.mode;
            if on {
                c.draw_elevation_shadow(thumb, inner, 1, t.mode);
                c.fill_rounded_rect(thumb, inner, p.surface_control.with_alpha(seen));
            } else if look.hover {
                c.fill_rounded_rect(thumb, inner, if look.press { p.press } else { p.hover });
            }
            if look.focus {
                c.draw_focus_ring(thumb, inner, t.focus_width, 0., p.focus);
                c.mark_focus(place);
            }
            let ink = if on && self.usable() { p.text } else { p.muted };
            let font = (t.type_scale.copy, FontWeight::Medium);
            let ink = ink.with_alpha(seen);
            text(c, thumb, &self.words.modes[i], font, ink, 0.5);
        }
    }
    fn paint_fan(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>, on: bool, seen: f32) {
        let t = ctx.theme;
        let (p, s, r) = (&t.palette, t.spacing, self.places.fan);
        let look = self.controls.look(self.id, FAN, ctx);
        let round = CornerRadii::all(t.radii.control().min(r.height * 0.5));
        let fill = match look {
            Look { press: true, .. } => p.press,
            Look { hover: true, .. } => p.hover,
            _ if on => p.selected,
            _ => well(t),
        };
        c.fill_rounded_rect(r, round, fill.with_alpha(seen));
        if look.focus {
            c.draw_focus_ring(r, round, t.focus_width, t.focus_offset, p.focus);
        }
        let ink = match (self.usable(), on) {
            (false, _) => p.muted,
            (_, true) => p.accent_ink,
            _ => p.text,
        };
        let ink = ink.with_alpha(seen);
        let word = &self.words.fan[usize::from(!on)];
        let font = (t.type_scale.copy, FontWeight::Medium);
        let width = font::measure_text(word, font.0, font.1).width.ceil() + 1.;
        let left = r.center().x - (s.s4 + s.s1_5 + width) * 0.5;
        let sign = Rect::new(left, r.center().y - s.s2, s.s4, s.s4);
        draw_sign(c, sign, Sign::Fan, t.input_border_width(), ink);
        let place = Rect::new(sign.right() + s.s1_5, r.y, width, r.height);
        text(c, place, word, font, ink, 0.);
    }
}

/// Where everything belongs in the layout in use.
#[derive(Clone, Copy, Debug, Default)]
struct Places {
    dome: Rect,
    number: Rect,
    below: Rect,
    less: Rect,
    more: Rect,
    word: Rect,
    title: Rect,
    detail: Rect,
    next: Rect,
    ribbon: Rect,
    hours: Rect,
    fan: Rect,
    modes: Rect,
}
fn segment(r: Rect, i: usize) -> Rect {
    let x = |i: usize| (r.x + r.width * i as f32 / ClimateMode::ALL.len() as f32).round();
    Rect::new(x(i), r.y, x(i + 1) - x(i), r.height)
}

impl Widget for Thermostat {
    fn id(&self) -> WidgetId {
        self.id
    }
    fn measure(&self, c: Constraints, _: &UiContext<'_>) -> Size {
        self.card.measure(c)
    }
    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        if !std::mem::replace(&mut self.shown, true) {
            // Nothing moves before it was seen.
            self.knob.snap_to(self.part(self.target));
            self.glow.snap_to(self.warmth());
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
        let (p, s, a) = (&t.palette, t.spacing, t.type_scale);
        let size = self.card.size();
        let state = self.card.state();
        let seen = if t.motion.reduced {
            1.
        } else {
            self.card.arrival()
        };
        self.card.paint_card(c, t);
        let (o, r, _) = Self::dome(self.card.drawn(DOME), t);
        let glow = if t.motion.reduced {
            self.warmth()
        } else {
            self.glow.value()
        };
        let strength = if t.mode == ThemeMode::Dark {
            0.34
        } else {
            0.24
        };
        light(
            c,
            self.card.bounds().inset(Insets::all(t.border_width())),
            t.radii.xxl - t.border_width(),
            Point::new(o.x, o.y - r * 0.1),
            Point::new(r * 1.75, r * 1.55),
            self.tone(self.part(self.target), t),
            glow * strength,
        );
        self.paint_dome(c, ctx);
        let number = self.card.drawn(NUMBER);
        // The line height is a fixed part of the size, so the height tells the size.
        let scale = number.height / self.places.number.height.max(1.);
        let full = if size == GlanceSize::Large {
            a.display * 2.
        } else {
            a.display * 1.25
        };
        let main = self.main();
        // The unit hangs outside, so that the digits stand in the middle.
        let hang = if main.ends_with(self.unit.as_str()) {
            font::measure_text(&self.unit, full * scale, FontWeight::SemiBold).width * 0.35
        } else {
            0.
        };
        let place = Rect::new(number.x + hang, number.y, number.width, number.height);
        let font = (full * scale, FontWeight::SemiBold);
        text(c, place, &main, font, state.ink(t), 0.5);
        let steps = [(LESS, IconName::Minus), (MORE, IconName::Plus)];
        for (key, icon) in steps {
            let look = self.controls.look(self.id, key, ctx);
            let on = self.controls.enabled(key);
            round_button(c, self.card.drawn(key), look, on, t, |c, r, ink| {
                draw_icon(c, r, icon, t.focus_width, ink);
            });
        }
        let title = self.card.drawn(TITLE);
        let meta = (a.meta, FontWeight::Medium);
        if size == GlanceSize::Small {
            text(c, title, &self.name, meta, p.muted, 0.5);
        } else {
            let font = (a.heading, FontWeight::SemiBold);
            text(c, title, &self.name, font, p.text, 0.);
            let detail = if size == GlanceSize::Large {
                self.detail()
            } else {
                self.humidity.map_or_else(String::new, |percent| {
                    format!("{} {percent}%", self.words.humidity)
                })
            };
            let ink = p.muted.with_alpha(seen);
            let place = self.places.detail;
            self.card.paint_detail(c, place, &detail, a.copy, ink, t);
            if let Some(now) = self.measured() {
                let font = if size == GlanceSize::Large {
                    (a.copy, FontWeight::Regular)
                } else {
                    (a.meta, FontWeight::Regular)
                };
                text(c, self.places.below, &now, font, ink, 0.5);
            }
        }
        let word = self.places.word;
        if !word.is_empty() {
            match (state.words(), state.icon()) {
                (Some(_), Some(icon)) if size == GlanceSize::Medium => {
                    let side = s.s4;
                    let o = word.center();
                    let place = Rect::new(o.x - side * 0.5, o.y - side * 0.5, side, side);
                    draw_icon(c, place, icon, t.input_border_width(), p.muted);
                }
                (Some(words), _) => text(c, word, words, meta, p.muted, 0.5),
                _ => text(c, word, self.word(), meta, p.text, 0.5),
            }
        }
        self.paint_plan(c, t, seen);
        if let Some(next) = self.next().filter(|_| !self.places.next.is_empty()) {
            let r = self.places.next;
            let time = crate::locale::current().minutes(next.from);
            let line = font::line_height(a.meta);
            let first = Rect::new(r.x, r.y, r.width, line);
            let words = format!("{} {time}", self.words.next);
            let ink = p.muted.with_alpha(seen);
            text(c, first, &words, (a.meta, FontWeight::Regular), ink, 0.);
            let below = Rect::new(r.x, first.bottom(), r.width, r.bottom() - first.bottom());
            let words = format!("{} {}", next.name, self.say(next.target));
            let font = (a.copy, FontWeight::Medium);
            text(c, below, &words, font, p.text.with_alpha(seen), 0.);
        }
        if size == GlanceSize::Large {
            self.paint_modes(c, ctx, seen);
            if let Some(on) = self.fan {
                self.paint_fan(c, ctx, on, seen);
            }
        }
    }
    fn wants_tick(&self) -> bool {
        self.card.is_moving()
            || self.knob.value() != self.part(self.target)
            || self.glow.value() != self.warmth()
    }
    fn handle_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        let (mut response, act) = self.controls.event(self.id, e, ctx);
        if let Some(act) = act {
            self.act(act);
        }
        if let Event::Tick { dt_ms } = e {
            response.needs_repaint |= self.card.advance(*dt_ms, &ctx.theme.motion);
        }
        let (part, warmth) = (self.part(self.target), self.warmth());
        response = response
            .merge(tick(&mut self.knob, part, e, ctx.theme))
            .merge(tick(&mut self.glow, warmth, e, ctx.theme));
        response.request_tick |= self.card.is_moving();
        response
    }
    fn handle_accessibility_action(
        &mut self,
        id: WidgetId,
        action: &AccessAction,
        ctx: &UiContext<'_>,
    ) -> EventResponse {
        let Some(act) = self.controls.access(id, action) else {
            return EventResponse::IGNORED;
        };
        if let Some(act) = act {
            self.act(act);
        }
        let _ = ctx;
        EventResponse {
            request_focus: true,
            request_tick: self.wants_tick(),
            ..EventResponse::HANDLED_REPAINT
        }
    }
}
