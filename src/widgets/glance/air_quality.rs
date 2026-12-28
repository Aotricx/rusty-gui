//! The air as a view over hills: clear air shows the last mountain, bad air swallows it.
use super::home_parts::{
    Act, Controls, Deed, Sign, card_access, card_methods, cool, draw_sign, grade, kept, light,
    paper, sign_disc, smooth, text, tick, warm, well, word_button, word_width,
};
use super::{GlanceCard, GlanceSize, GlanceState};
use crate::{AccessAction, font, prelude::*, scene::ImageData};
use std::f32::consts::TAU;

/// One step of the scale your app uses, such as "Good" up to 50.
#[derive(Clone, Debug, PartialEq)]
pub struct AirBand {
    /// Its name.
    pub name: String,
    /// The highest value that still belongs to it.
    pub up_to: f64,
}
impl AirBand {
    /// A step of the scale.
    pub fn new(name: impl Into<String>, up_to: f64) -> Self {
        Self {
            name: name.into(),
            up_to,
        }
    }
}

/// One thing that is measured in the air.
#[derive(Clone, Debug, PartialEq)]
pub struct AirPart {
    /// Its name, such as "Fine dust".
    pub name: String,
    /// The value in the words of the app, such as "8 µg/m³".
    pub value: String,
    /// How far it is on the way from clean at 0 to the worst of your scale at 1.
    pub level: f32,
}
impl AirPart {
    /// A measured part of the air.
    pub fn new(name: impl Into<String>, value: impl Into<String>, level: f32) -> Self {
        Self {
            name: name.into(),
            value: value.into(),
            level: if level.is_finite() {
                level.clamp(0., 1.)
            } else {
                0.
            },
        }
    }
}

/// The words on an [`AirQuality`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AirWords {
    /// Name of the button for the device that cleans the air.
    pub purifier: String,
    /// On that button in Large, while the device is off and on.
    pub states: [String; 2],
}
impl Default for AirWords {
    fn default() -> Self {
        Self {
            purifier: "Air purifier".into(),
            states: ["Purifier off", "Purifier on"].map(Into::into),
        }
    }
}

const PICTURE: usize = 0;
const NUMBER: usize = 1;
const TITLE: usize = 2;
const FAN: usize = 3;
const SCALE: usize = 4;

/// The quality of the air in three sizes.
///
/// The scale belongs to your app: its numbers, its steps and their names. The first step is drawn
/// in green and the last one in red, and every step has its name beside the color.
///
/// Small says the number and the step. Medium adds the scale. Large adds what is in the air. With
/// [`Self::with_purifier`] both have a button for the device that cleans it.
///
/// ```
/// use rusty_gui::{AirBand, AirPart, AirQuality};
/// let air = AirQuality::new("Bedroom", 42.)
///     .with_scale([
///         AirBand::new("Good", 50.),
///         AirBand::new("Fair", 100.),
///         AirBand::new("Poor", 200.),
///     ])
///     .with_parts([AirPart::new("Fine dust", "8 µg/m³", 0.2)])
///     .with_purifier(false);
/// assert_eq!(air.band(), Some("Good"));
/// ```
#[derive(Debug)]
pub struct AirQuality {
    id: WidgetId,
    card: GlanceCard,
    controls: Controls,
    name: String,
    value: f64,
    scale: Vec<AirBand>,
    parts: Vec<AirPart>,
    advice: Option<String>,
    purifier: Option<bool>,
    words: AirWords,
    change: Option<bool>,
    haze: Animated<f32>,
    drift: f32,
    waited: f32,
    lively: bool,
    shown: bool,
    places: Places,
}
#[derive(Clone, Copy, Debug, Default)]
struct Places {
    word: Rect,
    title: Rect,
    scale: Rect,
    parts: Rect,
}
impl AirQuality {
    /// The air of a place, with its value on the scale of your app.
    pub fn new(name: impl Into<String>, value: f64) -> Self {
        Self {
            id: WidgetId::next(),
            card: GlanceCard::new(),
            controls: Controls::default(),
            name: name.into(),
            value: sound(value),
            scale: Vec::new(),
            parts: Vec::new(),
            advice: None,
            purifier: None,
            words: AirWords::default(),
            change: None,
            haze: Animated::new(0., Pace::Slow, Easing::EaseOutCubic),
            drift: 0.,
            waited: 0.,
            lively: true,
            shown: false,
            places: Places::default(),
        }
    }
    /// The steps of the scale, from the best to the worst.
    #[must_use]
    pub fn with_scale(mut self, scale: impl IntoIterator<Item = AirBand>) -> Self {
        self.scale = scale.into_iter().filter(|b| b.up_to.is_finite()).collect();
        self.scale.sort_by(|a, b| a.up_to.total_cmp(&b.up_to));
        self
    }
    /// What is in the air, for Large, which has room for four.
    #[must_use]
    pub fn with_parts(mut self, parts: impl IntoIterator<Item = AirPart>) -> Self {
        self.set_parts(parts);
        self
    }
    /// One line of advice, for Large.
    #[must_use]
    pub fn with_advice(mut self, advice: impl Into<String>) -> Self {
        self.set_advice(Some(advice.into()));
        self
    }
    /// Adds the button for a device that cleans the air.
    #[must_use]
    pub fn with_purifier(mut self, on: bool) -> Self {
        self.purifier = Some(on);
        self
    }
    /// Other words.
    #[must_use]
    pub fn with_words(mut self, words: AirWords) -> Self {
        self.words = words;
        self
    }
    /// The value on the scale.
    #[must_use]
    pub fn value(&self) -> f64 {
        self.value
    }
    /// The name of the step the value is in.
    #[must_use]
    pub fn band(&self) -> Option<&str> {
        self.scale.get(self.step()).map(|b| b.name.as_str())
    }
    /// A new measurement.
    pub fn set_value(&mut self, value: f64) {
        self.value = sound(value);
    }
    /// Replaces what is in the air.
    pub fn set_parts(&mut self, parts: impl IntoIterator<Item = AirPart>) {
        self.parts = parts.into_iter().collect();
    }
    /// Replaces the advice.
    pub fn set_advice(&mut self, advice: Option<String>) {
        self.advice = advice;
    }
    /// Says whether the device runs.
    pub fn set_purifier(&mut self, on: bool) {
        self.purifier = Some(on);
    }
    /// Whether a person switched the device on or off since the last call.
    pub fn take_purifier_change(&mut self) -> Option<bool> {
        self.change.take()
    }
    card_methods!();

    fn step(&self) -> usize {
        let last = self.scale.len().saturating_sub(1);
        self.scale
            .iter()
            .position(|b| self.value <= b.up_to)
            .unwrap_or(last)
    }
    /// How far along the scale, where every step is as long as any other.
    fn along(&self) -> f32 {
        if self.scale.is_empty() {
            return 0.;
        }
        let i = self.step();
        let from = if i == 0 { 0. } else { self.scale[i - 1].up_to };
        let part = (self.value - from) / (self.scale[i].up_to - from).max(1e-9);
        ((i as f64 + part.clamp(0., 1.)) / self.scale.len() as f64) as f32
    }
    /// How bad step `i` is, from 0 for the first to 1 for the last.
    fn badness(&self, i: usize) -> f32 {
        i as f32 / self.scale.len().saturating_sub(1).max(1) as f32
    }
    fn haze(&self) -> f32 {
        if self.card.state().has_value() {
            self.along()
        } else {
            0.5
        }
    }
    fn is_running(&self) -> bool {
        self.card.state().is_live() && motes(self.haze.value()) > 0
    }
    fn act(&mut self, act: Act) {
        if let (Act::Press(_), Some(on)) = (act, self.purifier) {
            self.purifier = Some(!on);
            self.change = Some(!on);
        }
    }
    fn say(&self) -> String {
        if self.card.state().has_value() {
            format!("{:.0}", self.value)
        } else {
            "–".into()
        }
    }
    /// Everything on the card in one sentence.
    fn summary(&self) -> String {
        let mut out = self.name.clone();
        if self.card.state().has_value() {
            out += &format!(", {}", self.say());
            for more in [self.band(), self.advice.as_deref()].into_iter().flatten() {
                out += &format!(", {more}");
            }
            for part in &self.parts {
                out += &format!(", {} {}", part.name, part.value);
            }
        }
        if let Some(words) = self.card.state().words() {
            out += &format!(", {words}");
        }
        crate::untrusted::display_text(&out).into_owned()
    }
    fn tone(&self, k: f32, t: &Theme) -> Color {
        self.card.state().tint(grade(t, k), t)
    }

    fn arrange(&mut self, r: Rect, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        let (s, a) = (t.spacing, t.type_scale);
        let size = self.card.begin(r, ctx);
        let margin = GlanceCard::margin(t);
        let (area, inner) = (r.inset(Insets::all(margin)), self.card.content(t));
        let disc = t.control_heights.md;
        let small = size == GlanceSize::Small;
        let first = font::line_height(if small { a.copy_lg } else { a.display });
        let second = font::line_height(if small { a.meta } else { a.copy });
        let words = first + s.s0_5 + second;
        let size_is_large = size == GlanceSize::Large;
        let mut p = Places::default();
        let (picture, y, wide);
        let mut fan = Rect::ZERO;
        match size {
            GlanceSize::Small => {
                y = inner.bottom() - words;
                wide = inner.width;
                picture = Rect::new(area.x, area.y, area.width, y - s.s2 - area.y);
            }
            GlanceSize::Medium => {
                let left = (area.width * 0.48).round();
                picture = Rect::new(area.x + left, area.y, area.width - left, area.height);
                y = inner.y;
                wide = picture.x - s.s4 - inner.x;
                let high = s.s1_5;
                p.scale = Rect::new(inner.x, inner.bottom() - high - s.s1, wide, high);
                let gap = s.s2;
                fan = Rect::new(picture.right() - gap - disc, area.y + gap, disc, disc);
            }
            GlanceSize::Large => {
                let mut bottom = inner.bottom();
                let rows = self.parts.len().min(4).div_ceil(2);
                if rows > 0 {
                    let row = font::line_height(a.copy) + s.s1 + s.s1;
                    let high = row * rows as f32 + s.s3 * (rows - 1) as f32;
                    p.parts = Rect::new(inner.x, bottom - high, inner.width, high);
                    bottom = p.parts.y - s.s4 - s.s0_5;
                }
                if !self.scale.is_empty() {
                    p.scale = Rect::new(inner.x, bottom - s.s1_5, inner.width, s.s1_5);
                    bottom = p.scale.y - s.s4;
                }
                y = bottom - words;
                wide = inner.width;
                picture = Rect::new(area.x, area.y, area.width, y - s.s3 - area.y);
                // As wide as its longer word, so that it stays when it is pressed.
                let long = self.words.states.iter().map(|w| word_width(true, w, t));
                let long = long.fold(0., f32::max);
                let high = t.control_heights.md;
                let place = y + (first - high) * 0.5;
                fan = Rect::new(inner.right() - long, place, long, high);
            }
        }
        if self.purifier.is_none() {
            fan = Rect::ZERO;
        }
        let number = Rect::new(inner.x, y, wide, first);
        p.title = Rect::new(inner.x, y + first + s.s0_5, wide, second);
        // The step stands beside the number, and on its line.
        let size = if small { a.copy_lg } else { a.display };
        let taken = font::measure_text(&self.say(), size, FontWeight::SemiBold).width + s.s2;
        let drop = if small { 0. } else { s.s0_5 * 1.5 };
        let button = if size_is_large && self.purifier.is_some() {
            fan.width + s.s2
        } else {
            0.
        };
        let left = (wide - taken - button).max(0.);
        p.word = Rect::new(number.x + taken, number.y + drop, left, number.height);
        for (key, place) in [(PICTURE, picture), (NUMBER, number), (TITLE, p.title)] {
            self.card.part(key, place, ctx);
        }
        if !fan.is_empty() {
            self.card.part(FAN, fan, ctx);
        }
        if !p.scale.is_empty() {
            self.card.part(SCALE, p.scale, ctx);
        }
        self.places = p;
        let usable = self.usable();
        self.controls.start();
        let room = ((ctx.control_height() - disc) * 0.5).max(0.);
        if let Some(on) = self.purifier {
            let place = if fan.is_empty() {
                fan
            } else {
                fan.inflate(room)
            };
            let name = &self.words.purifier;
            self.controls
                .add(FAN, place, name, Deed::Toggle(on), usable);
        }
    }

    fn paint_view(&self, c: &mut Canvas<'_>, r: Rect, t: &Theme) {
        let n = &t.palette.neutral_scale;
        let dark = t.mode == ThemeMode::Dark;
        let state = self.card.state();
        let haze = if t.motion.reduced {
            self.haze()
        } else {
            self.haze.value()
        };
        // Clear air is blue. What is in bad air has a color of its own.
        let clear = t
            .palette
            .surface
            .mix(cool(t, 0.35), if dark { 0.4 } else { 0.34 });
        let thick = {
            // A dull ochre, as dust and smoke are, and not the red of an evening.
            let base = if dark { n.step(5) } else { n.step(6) };
            base.mix(warm(t, haze * 0.45), if dark { 0.2 } else { 0.3 })
        };
        let much = smooth((haze - 0.12) / 0.75);
        let top = clear.mix(thick, much * 0.85);
        let horizon = clear
            .mix(paper(t), if dark { 0.1 } else { 0.55 })
            .mix(thick, much);
        let calm = |c: Color| state.tint(c, t);
        const ROWS: u32 = 48;
        let key = [calm(top), calm(horizon)].map(|c| [c.r, c.g, c.b]);
        let image = kept(("haze", key), || {
            let mut rgba = Vec::with_capacity(ROWS as usize * 8);
            for y in 0..ROWS {
                let color = calm(top.mix(horizon, (y as f32 + 0.5) / ROWS as f32));
                for _ in 0..2 {
                    rgba.extend([color.r, color.g, color.b, 255]);
                }
            }
            ImageData::new(2, ROWS, rgba)
        });
        c.fill_rect(r, calm(horizon));
        if let Some(image) = image {
            c.draw_shared_image(&image, r, r, CornerRadii::ZERO, 1.);
        }
        let u = r.height.min(r.width * 0.62);
        // The sun, a pale disc in thick air.
        let sun = Point::new(r.x + r.width * 0.3, r.y + r.height * 0.27);
        let shine = grade(t, 0.48).mix(paper(t), 0.35).mix(thick, much * 0.55);
        let reach = Point::new(u * 0.5, u * 0.5);
        light(c, r, 0., sun, reach, calm(shine), 0.7 - much * 0.3);
        c.fill_circle(sun, u * 0.075, calm(shine.mix(paper(t), 0.2)));
        // Four rows of hills. The air between them and the eye takes their color.
        let green = grade(t, 0.).mix(cool(t, 0.6), 0.25);
        let deep = if dark {
            n.step(2).mix(green, 0.42)
        } else {
            n.step(12).mix(green, 0.72)
        };
        let far = deep.mix(cool(t, 0.2), 0.42);
        for (i, (base, high, waves)) in HILLS.into_iter().enumerate() {
            let away = 1. - i as f32 / (HILLS.len() - 1) as f32;
            let own = deep.mix(far, away);
            // A little air is always there, and gives depth.
            let lost = 1. - (-(0.18 + 3.6 * much) * (away + 0.06 * much) * 1.35).exp();
            let color = calm(own.mix(horizon, lost.min(0.97)));
            // A narrow picture shows less of the hills, and not steeper ones.
            let span = (r.width / r.height * 0.5).clamp(0.5, 1.);
            let line = |x: f32| {
                let x = x * span;
                let sum: f32 = waves
                    .iter()
                    .map(|(turns, start, share)| (TAU * (x * turns + start)).sin() * share)
                    .sum();
                r.bottom() - r.height * (base + high * sum)
            };
            let steps = (r.width / 2.5).ceil().max(2.) as usize;
            let mut hill: Vec<Point> = (0..=steps)
                .map(|i| {
                    let x = i as f32 / steps as f32;
                    Point::new(r.x + r.width * x, line(x))
                })
                .collect();
            hill.extend([
                Point::new(r.right(), r.bottom()),
                Point::new(r.x, r.bottom()),
            ]);
            c.fill_polygon(&hill, color);
            if i == HILLS.len() - 1 {
                // Trees on the nearest one, for the scale.
                let ink = calm(own.mix(if dark { n.step(1) } else { n.step(12) }, 0.35));
                for (x, high) in TREES {
                    let foot = Point::new(r.x + r.width * x, line(x) + u * 0.01);
                    fir(c, foot, u * high, ink);
                }
            }
        }
        // What floats in it.
        let ink = if dark { paper(t) } else { n.step(12) };
        let color = calm(warm(t, haze * 0.5).mix(ink, 0.45));
        for i in 0..motes(haze) {
            // Always the same places, without a pattern.
            let chance = |salt: f32| fract(((i as f32 + 1.) * salt).sin() * 4375.85);
            let (a, b) = (chance(12.99), chance(78.23));
            let slow = 0.4 + chance(39.43) * 0.6;
            let x = fract(a + self.drift * slow);
            let y = 0.04 + b * 0.86 + (TAU * (self.drift * 2. * slow + a)).sin() * 0.018;
            let size = u * (0.004 + 0.009 * chance(26.65).powi(2));
            // They come and go at the edges without a jump.
            let edge = (x.min(1. - x) * 12.).min(1.);
            let at = Point::new(r.x + r.width * x, r.y + r.height * y);
            c.fill_circle(at, size, color.with_alpha(edge * (0.15 + 0.45 * slow)));
        }
    }

    /// The steps of the scale side by side, with a knob where the air is.
    fn paint_scale(&self, c: &mut Canvas<'_>, t: &Theme, seen: f32) {
        let count = self.scale.len();
        if self.places.scale.is_empty() || count == 0 {
            return;
        }
        let r = self.card.drawn(SCALE);
        let (p, s) = (&t.palette, t.spacing);
        let known = self.card.state().has_value();
        let gap = s.s0_5;
        let wide = (r.width + gap) / count as f32;
        let round = CornerRadii::all(r.height * 0.5);
        for i in 0..count {
            let part = Rect::new(r.x + wide * i as f32, r.y, wide - gap, r.height);
            let here = known && i == self.step();
            let tone = self.tone(self.badness(i), t);
            let color = p.surface.mix(tone, if here { 1. } else { 0.36 });
            c.fill_rounded_rect(part, round, color.with_alpha(seen));
        }
        if !known {
            return;
        }
        let along = if t.motion.reduced {
            self.along()
        } else {
            self.haze.value()
        };
        let knob = s.s1_5 + s.s0_5 * 0.5;
        let x = (r.x + r.width * along).clamp(r.x + knob, r.right() - knob);
        let at = Point::new(x, r.center().y);
        let tone = self.tone(self.badness(self.step()), t);
        c.fill_circle(at, knob + s.s0_5, p.surface.with_alpha(seen));
        c.fill_circle(at, knob, tone.with_alpha(seen));
    }
    /// In Medium: the part of the air that is worst, above the scale.
    fn paint_worst(&self, c: &mut Canvas<'_>, t: &Theme, seen: f32) {
        let worst = self.parts.iter().max_by(|a, b| a.level.total_cmp(&b.level));
        let known = self.card.state().has_value() && self.card.size() == GlanceSize::Medium;
        let Some(part) = worst.filter(|_| known) else {
            return;
        };
        let (r, a, s) = (self.places.scale, t.type_scale, t.spacing);
        let high = font::line_height(a.label);
        let row = Rect::new(r.x, r.y - s.s2 - s.s0_5 - high, r.width, high);
        let taken = font::measure_text(&part.value, a.label, FontWeight::SemiBold).width;
        let left = Rect::new(row.x, row.y, (row.width - taken - s.s2).max(0.), high);
        let muted = t.palette.muted.with_alpha(seen);
        let ink = self.card.state().ink(t).with_alpha(seen);
        text(
            c,
            t,
            left,
            &part.name,
            (a.label, FontWeight::Regular),
            muted,
            0.,
        );
        text(
            c,
            t,
            row,
            &part.value,
            (a.label, FontWeight::SemiBold),
            ink,
            1.,
        );
    }
    fn paint_parts(&self, c: &mut Canvas<'_>, t: &Theme, seen: f32) {
        let r = self.places.parts;
        if r.is_empty() {
            return;
        }
        let (p, a, s) = (&t.palette, t.type_scale, t.spacing);
        let known = self.card.state().has_value();
        let ink = self.card.state().ink(t).with_alpha(seen);
        let muted = p.muted.with_alpha(seen);
        let line = font::line_height(a.copy);
        let gap = s.s5;
        let wide = (r.width - gap) * 0.5;
        for (i, part) in self.parts.iter().take(4).enumerate() {
            let x = r.x + (wide + gap) * (i % 2) as f32;
            let y = r.y + (line + s.s1 * 2. + s.s3) * (i / 2) as f32;
            let row = Rect::new(x, y, wide, line);
            let value = if known { part.value.as_str() } else { "–" };
            let taken = font::measure_text(value, a.label, FontWeight::SemiBold).width;
            let left = Rect::new(x, y, (wide - taken - s.s2).max(0.), line);
            text(
                c,
                t,
                left,
                &part.name,
                (a.label, FontWeight::Regular),
                muted,
                0.,
            );
            text(c, t, row, value, (a.label, FontWeight::SemiBold), ink, 1.);
            let bar = Rect::new(x, y + line + s.s1, wide, s.s1);
            let round = CornerRadii::all(bar.height * 0.5);
            c.fill_rounded_rect(bar, round, well(t).with_alpha(seen));
            if known {
                let long = (bar.width * part.level).max(bar.height);
                let fill = Rect::new(bar.x, bar.y, long, bar.height);
                c.fill_rounded_rect(fill, round, self.tone(part.level, t).with_alpha(seen));
            }
        }
    }
}
/// Rows of hills from the last to the nearest: where they stand, how high they are, and waves as
/// turns over the width, start and share.
type Hill = (f32, f32, [(f32, f32, f32); 3]);
const HILLS: [Hill; 4] = [
    (
        0.5,
        0.17,
        [(1.1, 0.42, 0.7), (2.7, 0.1, 0.3), (6.3, 0.6, 0.08)],
    ),
    (
        0.36,
        0.11,
        [(1.4, 0.95, 0.7), (3.1, 0.35, 0.3), (7.9, 0.2, 0.06)],
    ),
    (
        0.25,
        0.08,
        [(1.2, 0.3, 0.8), (2.9, 0.8, 0.25), (0., 0., 0.)],
    ),
    (
        0.12,
        0.07,
        [(0.9, 0.62, 0.9), (2.3, 0.2, 0.2), (0., 0., 0.)],
    ),
];
/// Place and height of the trees.
const TREES: [(f32, f32); 7] = [
    (0.07, 0.17),
    (0.13, 0.22),
    (0.185, 0.15),
    (0.68, 0.13),
    (0.83, 0.2),
    (0.89, 0.26),
    (0.95, 0.17),
];
fn fir(c: &mut Canvas<'_>, foot: Point, high: f32, color: Color) {
    let at = |x: f32, y: f32| Point::new(foot.x + x * high, foot.y - y * high);
    let trunk = Rect::new(
        foot.x - high * 0.03,
        foot.y - high * 0.16,
        high * 0.06,
        high * 0.16,
    );
    c.fill_rect(trunk, color);
    for (low, top, half) in [(0.12, 0.56, 0.23), (0.34, 0.78, 0.18), (0.56, 1., 0.125)] {
        c.fill_polygon(&[at(-half, low), at(0., top), at(half, low)], color);
    }
}
/// How many specks float in air this bad. None in good air.
fn motes(haze: f32) -> usize {
    (((haze - 0.3) / 0.7).max(0.) * 110.).round() as usize
}
fn fract(v: f32) -> f32 {
    v.rem_euclid(1.)
}
fn sound(v: f64) -> f64 {
    if v.is_finite() { v.max(0.) } else { 0. }
}
/// Milliseconds between two pictures while only the specks float.
const FRAME: f32 = 50.;

impl Widget for AirQuality {
    fn id(&self) -> WidgetId {
        self.id
    }
    fn measure(&self, c: Constraints, _: &UiContext<'_>) -> Size {
        self.card.measure(c)
    }
    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        if !std::mem::replace(&mut self.shown, true) {
            self.haze.snap_to(self.haze());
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
        let small = size == GlanceSize::Small;
        let seen = self.seen(t);
        self.card.paint_card(c, t);
        c.push_clip(self.card.open_area(c.current_clip(), t));
        let picture = self.card.drawn(PICTURE);
        self.card
            .paint_picture(c, picture, None, t, |c, r| self.paint_view(c, r, t));
        let number = self.card.drawn(NUMBER);
        let title = self.card.drawn(TITLE);
        let ink = self.card.state().ink(t);
        let font = if small { a.copy_lg } else { a.display };
        text(
            c,
            t,
            number,
            &self.say(),
            (font, FontWeight::SemiBold),
            ink,
            0.,
        );
        if let Some(word) = self.band().filter(|_| self.card.state().has_value()) {
            // Moves with the number.
            let (dx, dy) = (
                number.x - self.places.title.x,
                title.y - self.places.title.y,
            );
            let w = self.places.word;
            let place = Rect::new(w.x + dx, w.y + dy, w.width, w.height);
            text(c, t, place, word, (a.copy_lg, FontWeight::Medium), ink, 0.);
        }
        let mut detail = self.name.clone();
        if let Some(advice) = self.advice.as_ref().filter(|_| size == GlanceSize::Large) {
            detail += &format!("  ·  {advice}");
        }
        let font = if small { a.meta } else { a.copy };
        self.card.paint_detail(c, title, &detail, font, p.muted, t);
        self.paint_scale(c, t, seen);
        self.paint_worst(c, t, seen);
        self.paint_parts(c, t, seen);
        if let (Some(on), true) = (self.purifier, !small) {
            let look = self.controls.look(self.id, FAN, ctx);
            let tone = (on && self.usable()).then(|| self.tone(self.badness(self.step()), t));
            let r = self.card.drawn(FAN);
            if size == GlanceSize::Large {
                let soft = tone.map(|tone| p.surface.mix(tone, 0.3));
                let told = (Some(Sign::Fan), self.words.states[usize::from(on)].as_str());
                word_button(c, r, told, (look, soft), self.usable(), t, seen);
            } else {
                sign_disc(c, r, look, tone, self.usable(), t, |c, r, ink| {
                    draw_sign(c, r, Sign::Fan, t.input_border_width(), ink);
                });
            }
        }
        c.pop_clip();
    }
    fn wants_tick(&self) -> bool {
        self.card.is_moving()
            || self.haze.value() != self.haze()
            || (self.lively && self.is_running())
    }
    fn tick_interval_ms(&self) -> Option<f32> {
        let calm = !self.card.is_moving() && self.haze.value() == self.haze();
        (calm && self.is_running()).then_some(FRAME)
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
                    self.drift += seconds * 0.02;
                    response.needs_repaint = true;
                }
            }
        }
        let haze = self.haze();
        response = response.merge(tick(&mut self.haze, haze, e, ctx.theme));
        response.request_tick |= self.wants_tick();
        response
    }
    card_access!();
}
