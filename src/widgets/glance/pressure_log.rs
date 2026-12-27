//! Readings of the blood pressure as a person writes them down, each from its low to its high value.
use super::daily_parts::{label, sound};
use super::home_parts::{
    Act, BUTTON, Controls, Deed, PICTURE, Story, Told, Wants, card_access, card_methods, tick,
};
use super::live_parts::{
    Beat, Tones, button_room, eases, is_small, live_card, paint_news, story_button,
};
use super::time_parts::fade;
use super::{GlanceCard, GlanceSize, GlanceState};
use crate::{AccessAction, prelude::*};
use std::ops::RangeInclusive;

/// One reading of a [`PressureLog`].
#[derive(Clone, Debug, PartialEq)]
pub struct PressureReading {
    /// The high value, such as 118.
    pub high: f32,
    /// The low value, such as 76.
    pub low: f32,
    /// Beats in a minute, if the device says so.
    pub pulse: Option<f32>,
    /// When it was, in the words of the app: "Today, 7:40".
    pub at: String,
}
impl PressureReading {
    /// A high and a low value, and when it was.
    pub fn new(high: f32, low: f32, at: impl Into<String>) -> Self {
        let (high, low) = (sound(high, 0.), sound(low, 0.));
        Self {
            high: high.max(low),
            low: low.min(high),
            pulse: None,
            at: at.into(),
        }
    }
    /// With the beats in a minute.
    #[must_use]
    pub fn with_pulse(mut self, beats: f32) -> Self {
        self.pulse = beats.is_finite().then_some(beats);
        self
    }
    /// "118/76".
    fn value(&self) -> String {
        format!("{:.0}/{:.0}", self.high, self.low)
    }
}

/// The words of a [`PressureLog`].
#[derive(Clone, Debug)]
pub struct PressureWords {
    /// Below the pulse, the average, and the count of readings within the two ranges.
    pub facts: [String; 3],
    /// What the values are measured in.
    pub unit: String,
    /// The button for a new reading.
    pub add: String,
    /// While there is no reading.
    pub empty: String,
    /// The count of readings within the ranges: "9 of 12".
    pub within: fn(usize, usize) -> String,
}
impl Default for PressureWords {
    fn default() -> Self {
        Self {
            facts: ["Pulse", "Average", "In range"].map(Into::into),
            unit: "mmHg".into(),
            add: "Add a reading".into(),
            empty: "No reading yet".into(),
            within: |n, all| format!("{n} of {all}"),
        }
    }
}

/// Readings of the blood pressure, each one a column from its low to its high value. The shaded
/// ranges are those that the app says; the card draws data and does not judge it.
///
/// ```
/// use rusty_gui::{PressureLog, PressureReading};
/// let mut log = PressureLog::new("Blood pressure", [
///     PressureReading::new(124., 81., "Yesterday, 21:10"),
///     PressureReading::new(118., 76., "Today, 7:40").with_pulse(62.),
/// ])
/// .with_ranges(60.0..=80., 90.0..=120.);
/// assert_eq!(log.shown(), Some(1));
/// if log.take_add() {
///     // Open the form for a new reading.
/// }
/// ```
#[derive(Debug)]
pub struct PressureLog {
    id: WidgetId,
    card: GlanceCard,
    controls: Controls,
    beat: Beat,
    /// The place and the two ends of the reading that is shown.
    ease: [Animated<f32>; Self::EASES],
    name: String,
    readings: Vec<PressureReading>,
    ranges: Option<[[f32; 2]; 2]>,
    shown: usize,
    before: Option<usize>,
    words: PressureWords,
    add: bool,
    places: Story,
}
const CHART: usize = 10;

impl PressureLog {
    const EASES: usize = 1;
    /// A name and the readings, the oldest first.
    pub fn new(
        name: impl Into<String>,
        readings: impl IntoIterator<Item = PressureReading>,
    ) -> Self {
        let mut log = Self {
            id: WidgetId::next(),
            card: GlanceCard::new(),
            controls: Controls::default(),
            beat: Beat::default(),
            ease: eases(),
            name: name.into(),
            readings: Vec::new(),
            ranges: None,
            shown: 0,
            before: None,
            words: PressureWords::default(),
            add: false,
            places: Story::default(),
        };
        log.set_readings(readings);
        log
    }
    /// The ranges that are shaded: one for the low values and one for the high ones. They come
    /// from the app, for example as a doctor wrote them down.
    #[must_use]
    pub fn with_ranges(mut self, low: RangeInclusive<f32>, high: RangeInclusive<f32>) -> Self {
        let ends = |r: RangeInclusive<f32>| [sound(*r.start(), 0.), sound(*r.end(), 0.)];
        self.ranges = Some([ends(low), ends(high)]);
        self
    }
    /// Other words.
    #[must_use]
    pub fn with_words(mut self, words: PressureWords) -> Self {
        self.words = words;
        self
    }
    /// Other readings, the oldest first. The last one is shown.
    pub fn set_readings(&mut self, readings: impl IntoIterator<Item = PressureReading>) {
        self.readings = readings.into_iter().collect();
        self.shown = self.readings.len().saturating_sub(1);
        self.before = None;
    }
    /// The readings, the oldest first.
    #[must_use]
    pub fn readings(&self) -> &[PressureReading] {
        &self.readings
    }
    /// The number of the reading that is shown.
    #[must_use]
    pub fn shown(&self) -> Option<usize> {
        (self.shown < self.readings.len()).then_some(self.shown)
    }
    /// Shows another reading.
    pub fn set_shown(&mut self, i: usize) {
        self.shown = i.min(self.readings.len().saturating_sub(1));
    }
    /// Whether a person asked for a new reading since the last call.
    pub fn take_add(&mut self) -> bool {
        std::mem::take(&mut self.add)
    }
    card_methods!();

    fn reading(&self) -> Option<&PressureReading> {
        self.readings
            .get(self.shown)
            .filter(|_| self.card.state().has_value())
    }
    fn aims(&self) -> [f32; Self::EASES] {
        [self.shown as f32]
    }
    fn runs(&self) -> Option<f32> {
        None
    }
    fn pass(&mut self, _: f32) {}
    fn aloud(&self) -> String {
        String::new()
    }
    fn act(&mut self, act: Act) {
        let last = self.readings.len().saturating_sub(1);
        match act {
            Act::Press(BUTTON) => self.add = true,
            Act::Drag(CHART, pos) => {
                self.before.get_or_insert(self.shown);
                let (first, step) = self.columns();
                let r = self.plot();
                let i = ((pos.x - r.x) / step).floor().max(0.) as usize;
                self.shown = (first + i).min(last);
            }
            Act::Drop(_) => self.before = None,
            Act::Undo(_) => self.shown = self.before.take().unwrap_or(self.shown).min(last),
            Act::Step(_, n) => {
                self.shown = (self.shown as i32 + n as i32).clamp(0, last as i32) as usize;
            }
            Act::End(_, most) => self.shown = if most { last } else { 0 },
            Act::Set(_, to) => self.set_shown((to - 1.).max(0.).round() as usize),
            _ => {}
        }
    }
    /// How many readings lie in both ranges.
    fn within(&self) -> Option<usize> {
        let [low, high] = self.ranges?;
        let inside = |v: f32, [a, b]: [f32; 2]| v >= a && v <= b;
        let fits = |r: &&PressureReading| inside(r.low, low) && inside(r.high, high);
        Some(self.readings.iter().filter(fits).count())
    }
    fn average(&self) -> Option<String> {
        let count = self.readings.len() as f32;
        let sum = |of: fn(&PressureReading) -> f32| self.readings.iter().map(of).sum::<f32>();
        let mean = PressureReading::new(sum(|r| r.high) / count, sum(|r| r.low) / count, "");
        (count > 0.).then(|| mean.value())
    }
    fn summary(&self) -> String {
        match self.reading() {
            Some(r) => {
                let value = format!("{} {}", r.value(), self.words.unit);
                super::spoken([self.name.as_str(), &value, &r.at])
            }
            None => super::spoken([self.name.as_str(), &self.words.empty]),
        }
    }

    /// Where the columns stand.
    fn plot(&self) -> Rect {
        let r = self.places.place(PICTURE);
        let left = match self.card.size() {
            GlanceSize::Small => 0.,
            GlanceSize::Medium => 26.,
            GlanceSize::Large => 32.,
        };
        Rect::new(r.x + left, r.y, r.width - left, r.height)
    }
    /// The first reading that has room, and how wide a column is.
    fn columns(&self) -> (usize, f32) {
        let least = match self.card.size() {
            GlanceSize::Small => 24.,
            _ => 22.,
        };
        let wide = self.plot().width;
        let room = ((wide / least).floor() as usize).max(1);
        let count = self.readings.len().clamp(1, room);
        // The one that is shown stays in sight.
        let first = (self.readings.len().saturating_sub(count)).min(self.shown);
        (first, wide / count.max(5) as f32)
    }
    fn arrange(&mut self, r: Rect, ctx: &UiContext<'_>) {
        let wants = Wants {
            beside: Some(0.),
            ..Wants::default()
        };
        self.places = Story::arrange(&mut self.card, r, ctx, wants);
        self.controls.start();
        let usable = self.usable();
        let room = button_room(&self.places, ctx);
        self.controls
            .add(BUTTON, room, &self.words.add, Deed::Press, usable);
        if self.card.size() == GlanceSize::Small {
            return;
        }
        if let Some(reading) = self.reading() {
            let (at, all) = (self.shown as f64 + 1., self.readings.len() as f64);
            let words = format!("{}, {}", reading.value(), reading.at);
            let deed = Deed::Turn([at, 1., all, 1.], words);
            let (name, place) = (&self.name, self.plot());
            if all > 1. {
                self.controls.add(CHART, place, name, deed, true);
            }
        }
    }
    fn paint_parts(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>, seen: f32) {
        let t = ctx.theme;
        self.paint_chart(c, self.card.drawn(PICTURE), ctx, seen);
        let reading = self.reading();
        let at = reading.map_or(self.words.empty.as_str(), |r| r.at.as_str());
        let value = reading.map_or("–".into(), PressureReading::value);
        let mut told = Told {
            name: self.name.clone(),
            value: value.clone(),
            short: at.into(),
            more: String::new(),
            detail: match reading {
                Some(_) => format!("{value} {}  ·  {at}", self.words.unit),
                None => at.into(),
            },
        };
        paint_news(c, &self.card, &self.places, (&mut told, at), t, seen);
        let parts = (&self.card, &self.controls, self.id);
        story_button(c, parts, IconName::Plus, None, ctx);
        let mut facts = Vec::new();
        if let (Some(r), Some(mean)) = (reading, self.average()) {
            let [pulse, average, within] = &self.words.facts;
            if let Some(beats) = r.pulse {
                facts.push((format!("{beats:.0}"), pulse.as_str()));
            }
            facts.push((mean, average.as_str()));
            if let Some(n) = self.within() {
                let words = (self.words.within)(n, self.readings.len());
                facts.push((words, within.as_str()));
            }
        }
        self.places.paint_facts(c, &self.card, &facts, t, seen);
    }

    fn paint_chart(&self, c: &mut Canvas<'_>, r: Rect, ctx: &UiContext<'_>, seen: f32) {
        let t = ctx.theme;
        let (p, s) = (&t.palette, t.spacing);
        let ink = Tones::new(t, &self.card);
        let small = is_small(&self.card);
        let plot = Rect::new(
            r.right() - self.plot().width,
            r.y,
            self.plot().width,
            r.height,
        );
        // A scale that holds all readings and both ranges, with air for the two numbers.
        let (mut low, mut high) = (70_f32, 120_f32);
        let ranges = self.ranges.unwrap_or_default();
        for v in ranges.iter().flatten().copied().filter(|v| *v > 0.) {
            (low, high) = (low.min(v), high.max(v));
        }
        for one in &self.readings {
            (low, high) = (low.min(one.low), high.max(one.high));
        }
        let air = if small { s.s2 } else { s.s6 };
        let y = |v: f32| {
            let k = (high - v) / (high - low).max(1.);
            r.y + air + (r.height - air * 2.) * k
        };
        let tones = [ink.of(0, [0.56, 0.68], 0.16), ink.of(7, [0.62, 0.7], 0.18)];
        if self.ranges.is_some() {
            for (range, tone) in ranges.iter().zip(tones) {
                let (top, bottom) = (y(range[1]), y(range[0]));
                let place = Rect::new(plot.x, top, plot.width, (bottom - top).max(2.));
                let round = CornerRadii::all(t.radii.control().min(place.height * 0.5));
                c.fill_rounded_rect(place, round, tone.with_alpha(0.13));
                if !small {
                    let font = (t.type_scale.meta, FontWeight::Regular);
                    let x = (r.x + plot.x) * 0.5 - s.s0_5;
                    for v in range {
                        let at = Point::new(x, y(*v));
                        label(c, at, &format!("{v:.0}"), font, p.muted.with_alpha(seen));
                    }
                }
            }
        }
        if !self.card.state().has_value() {
            return;
        }
        let (first, step) = self.columns();
        let step = step * plot.width / self.plot().width.max(1.);
        let wide = (step * 0.46).clamp(5., 16.);
        let near = self.now()[0];
        for (i, one) in self.readings.iter().enumerate().skip(first) {
            let x = plot.x + (i - first) as f32 * step + step * 0.5;
            let close = (1. - (i as f32 - near).abs()).clamp(0., 1.);
            let side = wide * (1. + 0.4 * close);
            let (top, bottom) = (y(one.high) - side * 0.5, y(one.low) + side * 0.5);
            let place = Rect::new(x - side * 0.5, top, side, bottom - top);
            let show = 0.36 + 0.64 * close;
            let [low, high] = tones.map(|c| p.surface.mix(c, show));
            fade(c, place, side * 0.5, &[(0., high), (1., low)]);
            // The two values themselves, as points in their column.
            for v in [one.high, one.low] {
                let dot = side * 0.24;
                c.fill_circle(Point::new(x, y(v)), dot, p.surface.with_alpha(show));
            }
            if close > 0. && !small {
                let font = (t.type_scale.label, FontWeight::SemiBold);
                let tone = self.card.state().ink(t).with_alpha(close * seen);
                let gap = s.s2 + s.s0_5;
                let x = x.min(r.right() - s.s3);
                label(
                    c,
                    Point::new(x, top - gap),
                    &format!("{:.0}", one.high),
                    font,
                    tone,
                );
                label(
                    c,
                    Point::new(x, bottom + gap),
                    &format!("{:.0}", one.low),
                    font,
                    tone,
                );
            }
        }
        if self.controls.look(self.id, CHART, ctx).focus {
            let round = CornerRadii::all(t.radii.control());
            let place = plot.inset(Insets::all(t.focus_width));
            c.draw_focus_ring(place, round, t.focus_width, 0., p.focus);
        }
    }
}
live_card!(PressureLog);
