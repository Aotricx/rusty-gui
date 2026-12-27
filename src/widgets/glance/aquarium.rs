//! An aquarium behind its glass: the fish that live in it, and how the water is.
use super::home_parts::{
    Act, BUTTON, Controls, Deed, PICTURE, Story, Told, Wants, card_access, card_methods, shape,
    sign_disc, tick,
};
use super::live_parts::{
    Beat, Field, Tones, button_room, eases, fault_mark, is_small, live_card, paint_news, pressed,
};
use super::time_parts::{chance, fade};
use super::{GlanceCard, GlanceSize, GlanceState};
use crate::{AccessAction, prelude::*};
use std::f32::consts::TAU;

const LAMP: usize = 10;
/// How long the food sinks, in seconds.
const MEAL: f32 = 9.;

/// A kind of fish in an [`Aquarium`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum FishKind {
    /// Orange with white bands.
    #[default]
    Banded,
    /// Tall, with long fins.
    Angel,
    /// Small, with a stripe that shines. They swim together.
    Tetra,
    /// Round and flat, with waves on its side.
    Disc,
}

/// Something that is measured in the water, with the range that is good.
#[derive(Clone, Debug, PartialEq)]
pub struct WaterValue {
    name: String,
    value: f32,
    good: [f32; 2],
    digits: usize,
}
impl WaterValue {
    /// Its name, the reading, and the least and the most that is good for the fish.
    pub fn new(name: impl Into<String>, value: f32, good: [f32; 2]) -> Self {
        Self {
            name: name.into(),
            value,
            good,
            digits: 1,
        }
    }
    /// How many digits it has behind the dot. One unless you say so.
    #[must_use]
    pub fn with_digits(mut self, digits: usize) -> Self {
        self.digits = digits.min(4);
        self
    }
    /// -1 when it is too low, 1 when it is too high, 0 when it is good.
    fn off(&self) -> i8 {
        match self.value {
            v if v < self.good[0] => -1,
            v if v > self.good[1] => 1,
            _ => 0,
        }
    }
}

/// The words of an [`Aquarium`].
#[derive(Clone, Debug)]
pub struct AquariumWords {
    /// While everything is good.
    pub well: String,
    /// After the name of a reading: "is too low" and "is too high".
    pub off: [String; 2],
    /// What the temperature is called below its number, and in a sentence.
    pub temperature: [String; 2],
    /// A temperature from degrees Celsius.
    pub degrees: fn(f32) -> String,
    /// The button that gives food, and what is said when it did.
    pub feed: [String; 2],
    /// The button for the lamp.
    pub lamp: String,
}
impl Default for AquariumWords {
    fn default() -> Self {
        Self {
            well: "All is well".into(),
            off: ["is too low", "is too high"].map(Into::into),
            temperature: ["Water", "Temperature"].map(Into::into),
            degrees: |c| {
                if crate::locale::current().uses_fahrenheit() {
                    format!("{:.0} °F", c * 1.8 + 32.)
                } else {
                    format!("{c:.1} °C")
                }
            },
            feed: ["Feed the fish", "Fed just now"].map(Into::into),
            lamp: "Lamp".into(),
        }
    }
}

/// An aquarium with its fish, the temperature and the values of the water.
///
/// The fish come up when they are fed and rest when the lamp is off. A person feeds them and
/// switches the lamp on the card; your app hears it with [`take_feed`](Self::take_feed) and
/// [`take_lamp`](Self::take_lamp).
///
/// ```
/// use rusty_gui::{Aquarium, FishKind, WaterValue};
/// let mut tank = Aquarium::new("Living room", [(FishKind::Angel, 2), (FishKind::Tetra, 7)])
///     .with_temperature(25.4, [23., 27.])
///     .with_values([WaterValue::new("pH", 7.1, [6.5, 7.5])]);
/// assert!(tank.is_well());
/// tank.set_temperature(28.2);
/// assert!(!tank.is_well());
/// if tank.take_feed() {
///     println!("open the feeder");
/// }
/// ```
#[derive(Debug)]
pub struct Aquarium {
    id: WidgetId,
    card: GlanceCard,
    controls: Controls,
    beat: Beat,
    /// The light, and how near the fish are to the food.
    ease: [Animated<f32>; Self::EASES],
    name: String,
    fish: Vec<(FishKind, usize)>,
    temperature: Option<WaterValue>,
    values: Vec<WaterValue>,
    lamp: bool,
    /// Seconds until the food is eaten.
    meal: f32,
    fed: bool,
    feed: bool,
    change: Option<bool>,
    words: AquariumWords,
    places: Story,
}
impl Aquarium {
    const EASES: usize = 2;
    /// What it is called, and how many fish of each kind live in it.
    pub fn new(name: impl Into<String>, fish: impl IntoIterator<Item = (FishKind, usize)>) -> Self {
        Self {
            id: WidgetId::next(),
            card: GlanceCard::new(),
            controls: Controls::default(),
            beat: Beat::default(),
            ease: eases(),
            name: name.into(),
            fish: fish.into_iter().collect(),
            temperature: None,
            values: Vec::new(),
            lamp: true,
            meal: 0.,
            fed: false,
            feed: false,
            change: None,
            words: AquariumWords::default(),
            places: Story::default(),
        }
    }
    /// The temperature in degrees Celsius, and the least and the most that is good.
    #[must_use]
    pub fn with_temperature(mut self, celsius: f32, good: [f32; 2]) -> Self {
        self.temperature = Some(WaterValue::new("", celsius, good));
        self
    }
    /// What else is measured. The large layout has room for three.
    #[must_use]
    pub fn with_values(mut self, values: impl IntoIterator<Item = WaterValue>) -> Self {
        self.set_values(values);
        self
    }
    /// Whether the lamp is on.
    #[must_use]
    pub fn with_lamp(mut self, on: bool) -> Self {
        self.lamp = on;
        self
    }
    /// Your own words.
    #[must_use]
    pub fn with_words(mut self, words: AquariumWords) -> Self {
        self.words = words;
        self
    }
    /// The temperature in degrees Celsius.
    pub fn set_temperature(&mut self, celsius: f32) {
        if let Some(value) = &mut self.temperature {
            value.value = celsius;
        }
    }
    /// What else is measured.
    pub fn set_values(&mut self, values: impl IntoIterator<Item = WaterValue>) {
        self.values = values.into_iter().collect();
    }
    /// Switches the lamp.
    pub fn set_lamp(&mut self, on: bool) {
        self.lamp = on;
    }
    /// Shows that food falls, for example because the feeder opened by itself.
    pub fn feed(&mut self) {
        self.meal = MEAL;
        self.fed = true;
    }
    /// Whether every reading is in its range.
    #[must_use]
    pub fn is_well(&self) -> bool {
        self.worst().is_none()
    }
    /// Whether a person asked for food since the last call.
    pub fn take_feed(&mut self) -> bool {
        std::mem::take(&mut self.feed)
    }
    /// Whether a person switched the lamp since the last call, and to what.
    pub fn take_lamp(&mut self) -> Option<bool> {
        self.change.take()
    }
    card_methods!();

    fn known(&self) -> bool {
        self.card.state().has_value()
    }
    /// What is wrong: its name, and whether it is too high.
    fn worst(&self) -> Option<(&str, bool)> {
        let warm = self
            .temperature
            .iter()
            .map(|v| (self.words.temperature[1].as_str(), v));
        let all = warm.chain(self.values.iter().map(|v| (v.name.as_str(), v)));
        let mut bad = all.filter(|(_, v)| v.off() != 0);
        bad.next().map(|(name, v)| (name, v.off() > 0))
    }
    fn eats(&self) -> bool {
        self.meal > 0. && self.beat.lively
    }
    fn aims(&self) -> [f32; Self::EASES] {
        let on = self.lamp && self.known();
        [f32::from(on), f32::from(self.eats())]
    }
    /// At night the fish rest, and the picture does too.
    fn runs(&self) -> Option<f32> {
        let lives = self.beat.lively && self.card.state().is_live();
        if lives && (self.lamp || self.eats()) {
            return Some(33.);
        }
        // Without motion only the time of the meal goes by.
        self.fed.then_some(1000.)
    }
    fn pass(&mut self, seconds: f32) {
        if self.beat.lively {
            self.beat.clock += seconds.min(0.1);
        }
        self.meal = (self.meal - seconds).max(0.);
        self.fed &= self.meal > 0.;
    }
    fn act(&mut self, act: Act) {
        match pressed(act) {
            Some(BUTTON) => {
                self.feed();
                self.feed = true;
            }
            Some(LAMP) => {
                self.lamp = !self.lamp;
                self.change = Some(self.lamp);
            }
            _ => {}
        }
    }
    fn status(&self) -> String {
        match self.worst() {
            _ if !self.known() => String::new(),
            Some((name, high)) => format!("{name} {}", self.words.off[usize::from(high)]),
            None if self.fed => self.words.feed[1].clone(),
            None => self.words.well.clone(),
        }
    }
    fn warmth(&self) -> Option<String> {
        let value = self.temperature.as_ref()?.value;
        Some((self.words.degrees)(value))
    }
    fn aloud(&self) -> String {
        if self.is_well() && !self.fed {
            String::new()
        } else {
            self.status()
        }
    }
    fn summary(&self) -> String {
        if !self.known() {
            return self.name.clone();
        }
        let warmth = self.warmth().unwrap_or_default();
        super::spoken([self.name.as_str(), &warmth, &self.status()])
    }

    fn arrange(&mut self, r: Rect, ctx: &UiContext<'_>) {
        let disc = ctx.theme.control_heights.md;
        let wants = Wants {
            bar: 0.,
            beside: Some(disc),
            small_button: false,
        };
        self.places = Story::arrange(&mut self.card, r, ctx, wants);
        self.controls.start();
        let on = self.usable();
        let lamp = self.places.beside;
        if !lamp.is_empty() {
            let more = ((ctx.control_height() - disc) * 0.5).max(0.);
            let deed = Deed::Toggle(self.lamp);
            self.controls
                .add(LAMP, lamp.inflate(more), &self.words.lamp, deed, on);
        }
        let place = button_room(&self.places, ctx);
        let feed = &self.words.feed[0];
        self.controls
            .add(BUTTON, place, feed, Deed::Press, on && !self.fed);
    }
    fn paint_parts(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>, seen: f32) {
        let t = ctx.theme;
        let picture = self.card.drawn(PICTURE);
        self.card
            .paint_picture(c, picture, None, t, |c, r| self.paint_scene(c, r, t));
        let known = self.known();
        let status = self.status();
        let mut told = Told {
            name: self.name.clone(),
            value: self.warmth().filter(|_| known).unwrap_or("–".into()),
            short: if known {
                status.clone()
            } else {
                self.name.clone()
            },
            more: String::new(),
            detail: status.clone(),
        };
        let news = (&mut told, status.as_str());
        paint_news(c, &self.card, &self.places, news, t, seen);
        let mut facts = Vec::new();
        if known {
            if let Some(warmth) = self.warmth() {
                facts.push((warmth, self.words.temperature[0].as_str()));
            }
            let room = if facts.is_empty() { 4 } else { 3 };
            for v in self.values.iter().take(room) {
                facts.push((format!("{:.*}", v.digits, v.value), v.name.as_str()));
            }
        }
        self.places.paint_facts(c, &self.card, &facts, t, seen);
        self.paint_buttons(c, ctx, seen);
    }
    fn paint_buttons(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>, seen: f32) {
        let t = ctx.theme;
        let width = t.input_border_width();
        let ink = Tones::new(t, &self.card);
        let lines = |c: &mut Canvas<'_>, r: Rect, path: &str, color: Color| {
            let scale = r.width / 24.;
            let at = |x: f32, y: f32| Point::new(r.x + x * scale, r.y + y * scale);
            for part in shape(path, at, scale) {
                for pair in part.windows(2) {
                    c.draw_line(pair[0], pair[1], width, color);
                }
            }
        };
        if self.controls.has(BUTTON) {
            let look = self.controls.look(self.id, BUTTON, ctx);
            let place = self.card.drawn(BUTTON);
            let on = self.controls.enabled(BUTTON);
            sign_disc(c, place, look, None, on, t, |c, r, color| {
                lines(
                    c,
                    r,
                    "M21.5 12C18.6 7.4 13 6 7.8 10.6L3 7.2C4.2 10.4 4.2 13.6 3 16.8L7.8 13.4C13 18 18.6 16.6 21.5 12M17.2 11.4L17.6 11.4",
                    color,
                );
            });
        }
        if self.controls.has(LAMP) {
            let look = self.controls.look(self.id, LAMP, ctx);
            let on = self.controls.enabled(LAMP);
            let tone = (self.lamp && on).then(|| ink.of(3, [0.84, 0.82], 0.15).with_alpha(seen));
            sign_disc(c, self.places.beside, look, tone, on, t, |c, r, color| {
                lines(
                    c,
                    r,
                    "M9.2 17C9.2 14.6 6 13 6 9.2C6 5.8 8.7 3.4 12 3.4C15.3 3.4 18 5.8 18 9.2C18 13 14.8 14.6 14.8 17M9.2 17H14.8M10 20.4H14",
                    color.with_alpha(seen),
                );
            });
        }
    }

    fn paint_scene(&self, c: &mut Canvas<'_>, r: Rect, t: &Theme) {
        let ink = Tones::new(t, &self.card);
        let [lamp, meal] = self.now();
        let clock = self.beat.clock;
        // The water has its own light, whatever the mode of the app is.
        let water = |[night, day]: [f32; 2], chroma: f32| {
            let deep = ink.of(2, [night + 0.05, night], chroma * 0.7);
            let clear = ink.of(2, [day, day - 0.1], chroma);
            deep.mix(clear, lamp)
        };
        let ground = [
            (0., water([0.26, 0.86], 0.075)),
            (0.35, water([0.21, 0.76], 0.095)),
            (1., water([0.14, 0.5], 0.085)),
        ];
        fade(c, r, 0., &ground);
        let mut f = Field::new(c, r, 100.);
        let half = r.width / f.scale * 0.5;
        // Rays from the lamp.
        for i in 0..5_u32 {
            let sway = (clock * 0.32 + i as f32 * 1.7).sin();
            let x = -half * 0.8 + half * 0.42 * i as f32 + sway * 3.;
            let wide = 6. + 5. * chance(i, 1);
            let slant = 10. + 3. * sway;
            let ray = ink.white().with_alpha((0.1 + 0.03 * sway) * lamp);
            f.poly(
                &[
                    (x, 0.),
                    (x + wide, 0.),
                    (x + wide * 2.1 + slant, 92.),
                    (x + slant, 92.),
                ],
                ray,
            );
        }
        let shade = |color: Color| color.mix(water([0.17, 0.5], 0.08), 0.66 * (1. - lamp));
        self.garden(&mut f, half, [clock, lamp], &shade, &ink);
        if self.known() {
            self.swim(&mut f, half, [clock, meal], &shade, &ink);
        }
        // Bubbles from the stone at the left.
        for i in 0..11_u32 {
            let k = (chance(i, 5) + clock * (0.12 + 0.05 * chance(i, 6))) % 1.;
            let x = -half * 0.74 + (k * 9. + i as f32).sin() * (1. + 2.4 * k) + 3. * chance(i, 7);
            let size = 0.5 + 0.8 * chance(i, 8) + 0.5 * k;
            let y = 84. - 78. * k;
            let color = ink.white().with_alpha(0.2 + 0.35 * lamp);
            f.dot(x, y, size, color.with_alpha(0.16 + 0.24 * lamp));
            f.dot(x - size * 0.3, y - size * 0.3, size * 0.35, color);
        }
        // Food that sinks.
        if self.eats() {
            let gone = MEAL - self.meal;
            for i in 0..16_u32 {
                let start = 1.6 * chance(i, 20);
                let y = 5. + (gone - start).max(0.) * (5.5 + 2.5 * chance(i, 21));
                let eaten = 26. + 22. * chance(i, 22);
                if gone < start || y > eaten {
                    continue;
                }
                let x = -14. + 28. * chance(i, 23) + (gone * 2. + i as f32).sin();
                let flake = ink.of([1, 7, 3][i as usize % 3], [0.62, 0.66], 0.15);
                f.rect([x, y, 1.5, 0.9], 0.4, flake);
            }
        }
        // The surface.
        let line: Vec<_> = (0..=24)
            .map(|i| {
                let k = i as f32 / 24.;
                let y = 4.2 + 0.5 * (k * 14. + clock * 1.4).sin();
                (-half + half * 2. * k, y)
            })
            .collect();
        let mut above = line.clone();
        above.extend([(half, -1.), (-half, -1.)]);
        f.poly(&above, shade(ink.of(2, [0.95, 0.72], 0.025)));
        f.ribbon(&line, [0.7, 0.7], ink.white().with_alpha(0.35 + 0.5 * lamp));
        if self.known() && !self.is_well() {
            let o = f.at(half - 17., 21.);
            fault_mark(f.c, o, (16. * f.scale).max(24.), t);
        }
    }
    /// Sand, stones and plants that sway.
    fn garden(
        &self,
        f: &mut Field<'_, '_>,
        half: f32,
        [clock, lamp]: [f32; 2],
        shade: &dyn Fn(Color) -> Color,
        ink: &Tones<'_>,
    ) {
        let blade = |f: &mut Field<'_, '_>, x: f32, high: f32, n: u32, color: Color| {
            const PARTS: usize = 9;
            let points: Vec<_> = (0..=PARTS)
                .map(|i| {
                    let k = i as f32 / PARTS as f32;
                    let sway = (clock * 0.8 + k * 2.4 + n as f32 * 0.9).sin() * 3.4 * k * k;
                    let lean = (chance(n, 11) - 0.5) * 12. * k * k;
                    (x + sway + lean, 91. - high * k)
                })
                .collect();
            f.ribbon(&points, [2.6, 0.5], color);
        };
        // Far away in the haze.
        let haze = shade(ink.of(2, [0.62, 0.52], 0.08));
        for i in 0..14_u32 {
            let x = -half + half * 2. * (i as f32 + chance(i, 30)) / 14.;
            blade(f, x, 26. + 30. * chance(i, 31), i, haze.with_alpha(0.55));
        }
        let sand = shade(ink.of(3, [0.87, 0.74], 0.055));
        let back: Vec<_> = (0..=20)
            .map(|i| {
                let k = i as f32 / 20.;
                (-half + half * 2. * k, 86.5 + 2.4 * (k * 7. + 1.).sin())
            })
            .chain([(half, 101.), (-half, 101.)])
            .collect();
        f.poly(&back, sand.mix(haze, 0.28));
        // Two groups of plants, one on each side.
        for (n, (from, wide, high)) in [
            (-half * 0.98, half * 0.36, 44.),
            (half * 0.52, half * 0.5, 60.),
        ]
        .into_iter()
        .enumerate()
        {
            for i in 0..11_u32 {
                let id = i + n as u32 * 20;
                let x = from + wide * (i as f32 + chance(id, 32)) / 11.;
                let green = ink.of(
                    if i % 4 == 3 { 2 } else { 5 },
                    [0.5 + 0.16 * chance(id, 33), 0.44 + 0.16 * chance(id, 33)],
                    0.12,
                );
                blade(
                    f,
                    x,
                    high * (0.45 + 0.55 * chance(id, 34)),
                    id,
                    shade(green),
                );
            }
        }
        // A stone arch, a round stone, and small red plants.
        let stone = shade(ink.of(0, [0.62, 0.46], 0.02));
        let dark = shade(ink.of(0, [0.46, 0.33], 0.025));
        let x = -half * 0.12;
        f.stamp(
            "M-22 4C-23-8-17-19-6-21C6-23 17-17 20-7C21-3 21 1 21 4H12C12-3 9-9 2-10C-6-11-11-5-11 4Z",
            (x, 88.),
            [0., 1.],
            stone,
        );
        f.stamp(
            "M21 4C21 1 21-3 20-7C17-17 6-23-6-21C4-18 13-12 14-3L14 4ZM-11 4C-11-5-6-11 2-10C-3-8-7-3-7 4Z",
            (x, 88.),
            [0., 1.],
            dark,
        );
        f.stamp(
            "M-9 3C-10-3-5-8 1-7C7-7 10-2 9 3Z",
            (half * 0.4, 90.),
            [0., 1.],
            stone,
        );
        f.stamp(
            "M9 3C10-2 7-7 1-7C5-4 5 0 4 3Z",
            (half * 0.4, 90.),
            [0., 1.],
            dark,
        );
        for i in 0..7_u32 {
            let red = shade(ink.of(7, [0.58, 0.52], 0.13));
            let from = x + 25. + 1.5 * i as f32;
            blade(f, from, 9. + 8. * chance(i, 37), i + 60, red);
        }
        let front: Vec<_> = (0..=20)
            .map(|i| {
                let k = i as f32 / 20.;
                (-half + half * 2. * k, 91. + 1.6 * (k * 5. + 3.).sin())
            })
            .chain([(half, 101.), (-half, 101.)])
            .collect();
        f.poly(&front, sand);
        for i in 0..36_u32 {
            let (x, y) = (chance(i, 40) * 2. - 1., 94. + 6. * chance(i, 41));
            let grain = if i % 2 == 0 {
                sand.mix(ink.night(), 0.22)
            } else {
                sand.mix(ink.white(), 0.45 * lamp)
            };
            f.dot(x * half, y, 0.5 + 0.4 * chance(i, 42), grain);
        }
    }
    /// Every fish goes its own way. A school goes the same way, a little apart.
    fn swim(
        &self,
        f: &mut Field<'_, '_>,
        half: f32,
        [clock, meal]: [f32; 2],
        shade: &dyn Fn(Color) -> Color,
        ink: &Tones<'_>,
    ) {
        let small = is_small(&self.card);
        let all: usize = self.fish.iter().map(|f| f.1).sum();
        // In a small picture some of them are behind the stones.
        let most = if small { 8 } else { 24 };
        let share = (most as f32 / all.max(1) as f32).min(1.);
        let mut id = 0_u32;
        for (kind, count) in &self.fish {
            let count = ((*count as f32 * share).ceil() as usize).min(most);
            let size = match kind {
                FishKind::Banded => 0.95,
                FishKind::Angel => 1.15,
                FishKind::Tetra => 0.5,
                FishKind::Disc => 1.05,
            } * if small { 1.2 } else { 1. };
            let school = *kind == FishKind::Tetra;
            for n in 0..count as u32 {
                id += 1;
                let own = if school { 900 } else { id };
                let luck = |of: u32| chance(own, of);
                let speed = 0.14 + 0.1 * luck(50);
                let lag = if school { 0.22 * chance(id, 51) } else { 0. };
                let turn = clock * speed * (1. + 1.4 * meal) + luck(52) * TAU + lag;
                let reach = half * (0.52 + 0.28 * luck(53));
                let middle = half * 0.2 * (luck(54) - 0.5);
                let beside = if school {
                    (13. * (chance(n, 55) - 0.5), 17. * (chance(n, 56) - 0.5))
                } else {
                    (0., 0.)
                };
                let x = middle + turn.sin() * reach + beside.0;
                let level = 20. + 46. * ((own * 7 % 11) as f32 / 10.);
                let y = level + 4. * (clock * 0.5 + luck(57) * TAU).sin() + beside.1;
                // To the food: from both sides, below the surface.
                let side = if id % 2 == 0 { 1. } else { -1. };
                let there = (
                    side * (7. + 13. * chance(id, 58)) + 2. * (clock * 2.4 + id as f32).sin(),
                    17. + 24. * chance(id, 59),
                );
                let k = meal * 0.92;
                let (x, y) = (x + (there.0 - x) * k, y + (there.1 - y) * k);
                // It is seen from the front for a moment when it turns around.
                let way = turn.cos() + (-side * 2. - turn.cos()) * k;
                let flip = (way * 3.4).clamp(-1., 1.);
                let flip = if flip.abs() < 0.28 {
                    0.28 * if flip < 0. { -1. } else { 1. }
                } else {
                    flip
                };
                let tilt = -0.32 * k;
                let beat = (clock * (5. + 3. * meal) + id as f32 * 1.3).sin();
                fish(f, *kind, ((x, y), [flip, tilt, size, beat]), shade, ink);
            }
        }
    }
}

/// One fish that looks to the right, 20 steps long, with its middle at zero.
fn fish(
    f: &mut Field<'_, '_>,
    kind: FishKind,
    ((x, y), [flip, tilt, size, beat]): ((f32, f32), [f32; 4]),
    shade: &dyn Fn(Color) -> Color,
    ink: &Tones<'_>,
) {
    let (sin, cos) = tilt.sin_cos();
    let mut part = |path: &str, wag: f32, color: Color| {
        let scale = f.scale * size;
        let to = |px: f32, py: f32| {
            // The tail beats: behind the body it gets shorter and longer.
            let px = if px < -6. { -6. + (px + 6.) * wag } else { px };
            let (dx, dy) = (px * cos - py * sin, px * sin + py * cos);
            f.at(x + dx * flip * size, y + dy * size)
        };
        for points in shape(path, to, scale) {
            f.c.fill_polygon(&points, shade(color));
        }
    };
    let wag = 0.84 + 0.2 * beat;
    let white = ink.of(0, [0.97, 0.95], 0.01);
    let dark = ink.of(0, [0.22, 0.2], 0.03);
    match kind {
        FishKind::Banded => {
            let body = ink.of(1, [0.72, 0.72], 0.18);
            let fin = ink.of(1, [0.64, 0.63], 0.17);
            part(
                "M-7 0C-10-5-13-5.4-14.4-4.6C-13.6-1.6-13.6 1.6-14.4 4.6C-13 5.4-10 5-7 0Z",
                wag,
                fin,
            );
            part(
                "M-5-4C-4-8 0-8.4 2-7.4C4-7.6 5.4-6.4 5.6-4ZM-4 4C-4 7-1 8 1.6 7C2.4 6 2.4 5 2 4Z",
                1.,
                fin,
            );
            part(
                "M-8.6 0C-6-5 0-6.6 5-5C8-4 10-1.8 10.4 0C10 2 8 4 5 5C0 6.6-6 5-8.6 0Z",
                1.,
                body,
            );
            part(
                "M3.2-5.5C5.2-2 5.2 2 3.2 5.5L6.2 4.6C7.6 1.6 7.6-1.6 6.2-4.6ZM-3-5.4C-1-3 .8-2 .8 0C.8 2-1 3-3 5.4L.4 5.9C2.6 3 2.8 1.4 2.8 0C2.8-1.4 2.6-3 .4-5.9ZM-7.4-1.7C-6.8-.6-6.8 .6-7.4 1.7L-5.6 3.3C-4.8 1.2-4.8-1.2-5.6-3.3Z",
                1.,
                white,
            );
            part(
                "M1.2 .8C2.8 .2 4.6 1 4.8 2.4C3.4 3.8 1.8 3.4 1.2 .8Z",
                1.,
                fin,
            );
            part("M8-2A1 1 0 1 1 8 0A1 1 0 1 1 8-2Z", 1., dark);
        }
        FishKind::Angel => {
            let body = ink.of(3, [0.92, 0.86], 0.045);
            let fin = ink.of(3, [0.84, 0.76], 0.075);
            let band = ink.of(0, [0.36, 0.28], 0.03);
            part(
                "M-6 0C-8-3-11-5-13.4-5C-12.4-1.6-12.4 1.6-13.4 5C-11 5-8 3-6 0Z",
                wag,
                fin,
            );
            part(
                "M2-6C-2-9-4-14-9-17.5C-7-12-7-8-5-3ZM2 6C-2 9-4 14-9 17.5C-7 12-7 8-5 3Z",
                1.,
                fin,
            );
            part("M4 5C3 9 1 13-1.4 16C1 12 1.4 8 2 5Z", 1., fin);
            part(
                "M-7 0C-5-5 0-8.4 3.4-7.4C6.4-6.4 8.8-2.4 9.6 0C8.8 2.4 6.4 6.4 3.4 7.4C0 8.4-5 5-7 0Z",
                1.,
                body,
            );
            part(
                "M5.2-6C6.4-2 6.4 2 5.2 6L6.6 4.9C7.6 1.6 7.6-1.6 6.6-4.9ZM-.6-7.2C1-3 1 3-.6 7.2L1.8 7.6C3.6 3 3.6-3 1.8-7.6ZM-5.8-2C-5.2-.6-5.2 .6-5.8 2L-4.4 3.6C-3.6 1-3.6-1-4.4-3.6Z",
                1.,
                band,
            );
            part("M7.6-1.8A.9 .9 0 1 1 7.6 0A.9 .9 0 1 1 7.6-1.8Z", 1., dark);
        }
        FishKind::Tetra => {
            let body = ink.of(0, [0.56, 0.5], 0.04);
            part(
                "M-7 0C-9-3-12-4.6-13.6-4.4C-12.6-1.4-12.6 1.4-13.6 4.4C-12 4.6-9 3-7 0Z",
                wag,
                ink.of(7, [0.72, 0.66], 0.1),
            );
            part("M-1-3.4C-1-6 0-7 1.6-7C2-5.6 2.6-4.4 3-3.4Z", 1., body);
            part(
                "M-8 0C-5-3.6 1-4.6 5-3.6C8-2.8 9.8-1.2 10.2 0C9.8 1.2 8 2.8 5 3.6C1 4.6-5 3.6-8 0Z",
                1.,
                body,
            );
            part(
                "M-7.6 .6C-4 .4 0 .4 2 .6C1 3-1 4-2 4C-5 3.4-7 1.8-7.6 .6Z",
                1.,
                ink.of(7, [0.6, 0.62], 0.21),
            );
            part(
                "M-7.4-.6C-3-2.8 4-3 9.4-1.2C5-.6-2-.4-7.4 .6Z",
                1.,
                ink.of(2, [0.84, 0.88], 0.14),
            );
            part(
                "M7.4-1.8A1.1 1.1 0 1 1 7.4 .4A1.1 1.1 0 1 1 7.4-1.8Z",
                1.,
                dark,
            );
        }
        FishKind::Disc => {
            let body = ink.of(2, [0.68, 0.68], 0.12);
            let fin = ink.of(0, [0.5, 0.5], 0.13);
            part(
                "M-6 0C-9-3.4-11-4.4-13-4.2C-12.2-1.4-12.2 1.4-13 4.2C-11 4.4-9 3.4-6 0Z",
                wag,
                fin,
            );
            part(
                "M-7.4-1C-6-9.6 1-11.4 6-8C2-8.6-3-7-5 0C-3 7 2 8.6 6 8C1 11.4-6 9.6-7.4 1Z",
                1.,
                fin,
            );
            part(
                "M-7 0C-6.4-6-1.4-8.6 2.4-8C6.6-7.4 9.4-3.4 10 0C9.4 3.4 6.6 7.4 2.4 8C-1.4 8.6-6.4 6-7 0Z",
                1.,
                body,
            );
            let wave = ink.of(1, [0.76, 0.76], 0.15);
            part(
                "M-6.4-2.4C-3-4 0-2 3-3.4C4.4-4 5.4-4.6 6.4-4.4C4-2 1-1.4-1.6-1.8C-3.6-2-5-1.8-6.6-1.4ZM-6.8 1C-4 0-1 1.6 2 .6C3.6 0 4.6-.4 6-.2C4 2 1 2.4-1.6 2C-3.6 1.8-5 2-6.6 2.2ZM-5.4 4.2C-3 3.4-.6 5 2 4.2C3.4 3.8 4.4 3.4 5.6 3.6C3.6 5.4 1 5.8-1.2 5.4C-2.8 5.2-3.8 5.2-4.8 5.2Z",
                1.,
                wave,
            );
            part("M7.2-2A1 1 0 1 1 7.2 0A1 1 0 1 1 7.2-2Z", 1., dark);
        }
    }
}
live_card!(Aquarium);
