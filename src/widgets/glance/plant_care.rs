//! House plants on a window sill: they hang their leaves when they are thirsty.
use super::home_parts::{
    Act, BUTTON, Controls, Deed, PICTURE, Sign, Story, Told, Wants, card_access, card_methods,
    draw_sign, sign_disc, smooth, tick,
};
use super::live_parts::{
    Beat, Field, Tones, bend, button_room, eases, is_small, live_card, part, pressed,
};
use super::time_parts::{chance, fade};
use super::{GlanceCard, GlanceSize, GlanceState};
use crate::{AccessAction, prelude::*};
use std::f32::consts::{FRAC_PI_2, PI};

/// What a [`HousePlant`] looks like.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PlantKind {
    /// Large leaves on long stems.
    #[default]
    Leafy,
    /// Many fine fronds.
    Fern,
    /// Tall blades.
    Blades,
    /// A cactus with a blossom.
    Cactus,
    /// Flowers on thin stems.
    Flower,
}
impl PlantKind {
    /// How far its leaves come to each side, also when they hang, and how high it is.
    fn reach(self) -> [f32; 2] {
        match self {
            Self::Leafy => [35., 95.],
            Self::Flower => [33., 88.],
            _ => [31., 84.],
        }
    }
}

/// A plant and how moist its soil is.
#[derive(Clone, Debug, PartialEq)]
pub struct HousePlant {
    name: String,
    kind: PlantKind,
    moisture: Option<f32>,
    range: [f32; 2],
    next: String,
    light: String,
    poured: bool,
}
impl HousePlant {
    /// Its name, its look and the moisture of its soil in percent, or `None` without a reading.
    pub fn new(name: impl Into<String>, kind: PlantKind, moisture: impl Into<Option<f32>>) -> Self {
        let mut plant = Self {
            name: name.into(),
            kind,
            moisture: None,
            range: match kind {
                PlantKind::Cactus => [8., 40.],
                PlantKind::Blades => [15., 55.],
                _ => [28., 75.],
            },
            next: String::new(),
            light: String::new(),
            poured: false,
        };
        plant.set_moisture(moisture.into());
        plant
    }
    /// It wants water below the first percentage, and above the second it stands too wet.
    #[must_use]
    pub fn with_range(mut self, dry: f32, wet: f32) -> Self {
        let (dry, wet) = (part(dry / 100.) * 100., part(wet / 100.) * 100.);
        self.range = [dry.min(wet), dry.max(wet)];
        self
    }
    /// When it wants water again, in your words: "in 3 days".
    #[must_use]
    pub fn with_next(mut self, words: impl Into<String>) -> Self {
        self.next = words.into();
        self
    }
    /// The light where it stands, in your words: "Bright".
    #[must_use]
    pub fn with_light(mut self, words: impl Into<String>) -> Self {
        self.light = words.into();
        self
    }
    fn set_moisture(&mut self, percent: Option<f32>) {
        self.moisture = percent.filter(|p| p.is_finite()).map(|p| p.clamp(0., 100.));
        self.poured = false;
    }
    fn is_thirsty(&self) -> bool {
        !self.poured && self.moisture.is_some_and(|m| m < self.range[0])
    }
    fn is_wet(&self) -> bool {
        !self.poured && self.moisture.is_some_and(|m| m > self.range[1])
    }
    /// The moisture that is drawn. After it was watered the picture shows a plant that is well.
    fn wet(&self) -> f32 {
        if self.poured {
            (self.range[0] + self.range[1]) * 0.5
        } else {
            self.moisture.unwrap_or(self.range[0] + 6.)
        }
    }
    /// How far the leaves hang, from 0 to 1.
    fn droop(&self) -> f32 {
        let [dry, _] = self.range;
        part((dry + 4. - self.wet()) / dry.max(8.))
    }
}

/// The words of a [`PlantCare`].
#[derive(Clone, Debug)]
pub struct PlantWords {
    /// It is thirsty, all is well, it stands too wet, and somebody watered it just now.
    pub moods: [String; 4],
    /// The name of the button.
    pub water: String,
    /// Below the facts: moisture, light, and when it wants water again.
    pub facts: [String; 3],
    /// How many of several want water: "2 are thirsty".
    pub thirsty: fn(usize) -> String,
}
impl Default for PlantWords {
    fn default() -> Self {
        Self {
            moods: ["Thirsty", "All is well", "Too wet", "Watered"].map(Into::into),
            water: "Water it".into(),
            facts: ["Moisture", "Light", "Next water"].map(Into::into),
            thirsty: |n| {
                if n == 1 {
                    "1 is thirsty".into()
                } else {
                    format!("{n} are thirsty")
                }
            },
        }
    }
}

/// The plants of a home, and which one wants water.
///
/// The thirstiest one is on the card until a person chooses another. A press on the drop says
/// that it was watered: tell your app or the pump, and set the moisture when the sensor reports.
///
/// ```
/// use rusty_gui::{HousePlant, PlantCare, PlantKind};
/// let mut plants = PlantCare::new([
///     HousePlant::new("Monstera", PlantKind::Leafy, 52.).with_next("in 4 days"),
///     HousePlant::new("Fern", PlantKind::Fern, 16.),
/// ]);
/// assert_eq!(plants.shown(), Some(1));
/// if let Some(index) = plants.take_watered() {
///     println!("write down that plant {index} got water");
/// }
/// plants.set_moisture(1, Some(61.));
/// ```
#[derive(Debug)]
pub struct PlantCare {
    id: WidgetId,
    card: GlanceCard,
    controls: Controls,
    beat: Beat,
    /// The moisture and the hanging leaves of each plant that has room.
    ease: [Animated<f32>; Self::EASES],
    plants: Vec<HousePlant>,
    chosen: Option<usize>,
    words: PlantWords,
    watered: Option<usize>,
    /// The plant that gets water and the seconds since then.
    pour: Option<(usize, f32)>,
    places: Story,
}
/// Where the plants begin among the controls.
const PLANT: usize = 10;
/// Plants that have room on the sill.
const MOST: usize = 4;
/// Seconds the water falls.
const POUR: f32 = 1.7;

impl PlantCare {
    const EASES: usize = MOST * 2;
    /// The plants, from left to right. The sill has room for four, and the thirstiest are on it.
    pub fn new(plants: impl IntoIterator<Item = HousePlant>) -> Self {
        Self {
            id: WidgetId::next(),
            card: GlanceCard::new(),
            controls: Controls::default(),
            beat: Beat::default(),
            ease: eases(),
            plants: plants.into_iter().collect(),
            chosen: None,
            words: PlantWords::default(),
            watered: None,
            pour: None,
            places: Story::default(),
        }
    }
    /// Your own words.
    #[must_use]
    pub fn with_words(mut self, words: PlantWords) -> Self {
        self.words = words;
        self
    }
    /// The sensor of a plant reports, in percent.
    pub fn set_moisture(&mut self, index: usize, percent: Option<f32>) {
        if let Some(plant) = self.plants.get_mut(index) {
            plant.set_moisture(percent);
        }
    }
    /// When a plant wants water again, in your words.
    pub fn set_next(&mut self, index: usize, words: impl Into<String>) {
        if let Some(plant) = self.plants.get_mut(index) {
            plant.next = words.into();
        }
    }
    /// The plant that is on the card: the thirstiest one, or the one a person chose.
    #[must_use]
    pub fn shown(&self) -> Option<usize> {
        self.chosen.or_else(|| self.sill().first().copied())
    }
    /// The plant a person watered since the last call.
    pub fn take_watered(&mut self) -> Option<usize> {
        self.watered.take()
    }
    card_methods!();

    /// The plants with a place on the sill, the thirstiest first.
    fn sill(&self) -> Vec<usize> {
        let need = |i: &usize| {
            let plant = &self.plants[*i];
            let least = plant.range[0].max(1.);
            // One that was just watered keeps its place until the sensor reports.
            plant.moisture.map_or(9e3, |m| m / least)
        };
        let mut all: Vec<_> = (0..self.plants.len()).collect();
        all.sort_by(|a, b| need(a).total_cmp(&need(b)));
        all.truncate(MOST);
        all
    }
    /// The plants of the picture from left to right.
    fn row(&self) -> Vec<usize> {
        let mut row = self.sill();
        if is_small(&self.card) {
            row = self.shown().into_iter().collect();
        } else if self.card.size() == GlanceSize::Medium {
            let shown = self.shown();
            row.retain(|i| Some(*i) != shown);
            row.truncate(1);
            row.extend(shown);
        }
        row.sort_unstable();
        row
    }
    fn known(&self) -> bool {
        self.card.state().has_value()
    }
    fn aims(&self) -> [f32; Self::EASES] {
        let mut out = [0.; Self::EASES];
        for (n, i) in self.sill().into_iter().enumerate() {
            // Each plant keeps its place in this list, whatever its thirst is.
            let slot = i.min(self.plants.len()) % MOST;
            let slot = if self.plants.len() > MOST { n } else { slot };
            let plant = &self.plants[i];
            out[slot * 2] = plant.wet() / 100.;
            out[slot * 2 + 1] = plant.droop();
        }
        out
    }
    fn slot(&self, i: usize) -> usize {
        if self.plants.len() > MOST {
            self.sill().iter().position(|x| *x == i).unwrap_or(0)
        } else {
            i
        }
    }
    fn runs(&self) -> Option<f32> {
        (self.beat.lively && self.pour.is_some()).then_some(33.)
    }
    fn pass(&mut self, seconds: f32) {
        if let Some((_, gone)) = &mut self.pour {
            *gone += seconds.min(0.1);
            if *gone >= POUR {
                self.pour = None;
            }
        }
    }
    fn act(&mut self, act: Act) {
        match pressed(act) {
            Some(BUTTON) => {
                if let Some(i) = self.shown() {
                    self.chosen = Some(i);
                    self.plants[i].poured = true;
                    self.watered = Some(i);
                    self.pour = self.beat.lively.then_some((i, 0.));
                }
            }
            Some(key) => self.chosen = Some(key - PLANT),
            None => {}
        }
    }
    fn mood(&self, i: usize) -> &str {
        let [thirsty, well, wet, watered] = &self.words.moods;
        let plant = &self.plants[i];
        if plant.poured {
            watered
        } else if plant.moisture.is_none() {
            ""
        } else if plant.is_thirsty() {
            thirsty
        } else if plant.is_wet() {
            wet
        } else {
            well
        }
    }
    fn moist(&self, i: usize) -> String {
        match self.plants[i].moisture.filter(|_| self.known()) {
            Some(m) => format!("{m:.0} %"),
            None => "–".into(),
        }
    }
    fn say(&self, i: usize) -> String {
        let plant = &self.plants[i];
        let moist = format!("{} {}", self.words.facts[0], self.moist(i));
        let known = self.known() && plant.moisture.is_some();
        let some = |s: &str| if known { s.to_owned() } else { String::new() };
        super::spoken([plant.name.as_str(), &some(self.mood(i)), &some(&moist)])
    }
    fn aloud(&self) -> String {
        String::new()
    }
    fn summary(&self) -> String {
        let said: Vec<_> = (0..self.plants.len()).map(|i| self.say(i)).collect();
        super::spoken(said.iter().map(String::as_str))
    }
    /// Where each plant of the picture stands.
    fn stands(&self, r: Rect) -> Vec<(usize, Rect)> {
        let row = self.row();
        let wide = r.width / row.len().max(1) as f32;
        let place = |n: usize| Rect::new(r.x + wide * n as f32, r.y, wide, r.height);
        row.into_iter()
            .enumerate()
            .map(|(n, i)| (i, place(n)))
            .collect()
    }

    fn arrange(&mut self, r: Rect, ctx: &UiContext<'_>) {
        let wants = Wants {
            bar: 0.,
            beside: Some(0.),
            small_button: false,
        };
        self.places = Story::arrange(&mut self.card, r, ctx, wants);
        self.controls.start();
        let usable = self.usable();
        let picture = self.places.place(PICTURE);
        let stands = self.stands(picture);
        if self.card.size() == GlanceSize::Large && stands.len() > 1 {
            for (i, place) in stands {
                let deed = Deed::Pick(self.shown() == Some(i));
                let place = place.inset(Insets::all(ctx.theme.spacing.s1));
                self.controls
                    .add(PLANT + i, place, self.say(i), deed, usable);
            }
        }
        let can = usable && self.shown().is_some_and(|i| !self.plants[i].poured);
        let place = button_room(&self.places, ctx);
        self.controls
            .add(BUTTON, place, &self.words.water, Deed::Press, can);
    }
    fn paint_parts(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>, seen: f32) {
        let t = ctx.theme;
        let picture = self.card.drawn(PICTURE);
        self.card
            .paint_picture(c, picture, None, t, |c, r| self.paint_scene(c, r, ctx));
        let Some(i) = self.shown() else {
            return;
        };
        let plant = &self.plants[i];
        let known = self.known();
        let mood = if known { self.mood(i) } else { "" };
        let count = self.plants.iter().filter(|p| p.is_thirsty()).count();
        let next = if known { plant.next.as_str() } else { "" };
        let told = Told {
            name: plant.name.clone(),
            value: match (known, plant.poured || plant.is_thirsty()) {
                (true, true) => mood.into(),
                _ => self.moist(i),
            },
            short: plant.name.clone(),
            more: match () {
                () if !plant.is_thirsty() && !next.is_empty() => {
                    format!("{} {next}", self.words.facts[2])
                }
                () if count > 1 => (self.words.thirsty)(count),
                () if plant.is_thirsty() => format!("{} {}", self.words.facts[0], self.moist(i)),
                () => mood.into(),
            },
            detail: mood.into(),
        };
        self.places.paint(c, &self.card, &told, t, seen);
        let mut facts = vec![(self.moist(i), self.words.facts[0].as_str())];
        for (value, word) in [(&plant.light, 1), (&plant.next, 2)] {
            if !value.is_empty() && known {
                facts.push((value.clone(), self.words.facts[word].as_str()));
            }
        }
        self.places.paint_facts(c, &self.card, &facts, t, seen);
        if self.controls.has(BUTTON) {
            let can = self.controls.enabled(BUTTON);
            let look = self.controls.look(self.id, BUTTON, ctx);
            let ink = Tones::new(t, &self.card);
            let tone = (can && plant.is_thirsty()).then(|| ink.of(0, [0.62, 0.7], 0.15));
            let place = self.card.drawn(BUTTON);
            sign_disc(c, place, look, tone, can, t, |c, r, ink| {
                draw_sign(c, r, Sign::Drop, t.input_border_width(), ink);
            });
        }
    }

    fn paint_scene(&self, c: &mut Canvas<'_>, r: Rect, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        let ink = Tones::new(t, &self.card);
        let now = self.now();
        // Morning behind the window, or an evening with the lamp on.
        let sky = [
            (
                0.,
                ink.of(0, [0.86, 0.19], if ink.dark { 0.05 } else { 0.06 }),
            ),
            (0.6, ink.of(2, [0.94, 0.26], 0.035)),
            (1., ink.of(1, [0.95, 0.32], 0.04)),
        ];
        fade(c, r, 0., &sky);
        let mut f = Field::new(c, r, 100.);
        let half = r.width / f.scale * 0.5;
        let sun = ink.of(3, [0.94, 0.8], if ink.dark { 0.06 } else { 0.1 });
        let from = (half * 0.55, 20.);
        f.light(from, [70., 60.], sun, if ink.dark { 0.4 } else { 0.95 });
        // Trees far outside, without a sharp edge.
        for i in 0..9 {
            let x = -half + (i as f32 + 0.5) * half * 2. / 9.;
            let size = 12. + 12. * chance(i, 3);
            let green = ink.of(5, [0.84, 0.25], 0.05);
            f.dot(x, 84. - size * 0.2, size, green);
        }
        // The frame of the window.
        let frame = ink.of(1, [0.985, 0.38], 0.012);
        let dim = frame.mix(ink.night(), 0.14);
        for x in [-0.34, 0.34] {
            f.rect([half * x - 1.3, 0., 2.6, 88.], 0., frame);
            f.rect([half * x + 0.7, 0., 0.6, 88.], 0., dim);
        }
        f.rect([-half, 0., half * 2., 2.4], 0., frame);
        // Light comes in at an angle.
        let ray = ink.white().with_alpha(if ink.dark { 0.03 } else { 0.2 });
        for x in [-0.5, 0.1] {
            let x = half * x;
            f.poly(
                &[(x + 34., 0.), (x + 56., 0.), (x + 14., 88.), (x - 8., 88.)],
                ray,
            );
        }
        // The sill.
        let board = f.area(-half, 88., half * 2., 12.);
        let wood = [
            (0., ink.of(1, [0.9, 0.44], 0.035)),
            (0.22, ink.of(1, [0.86, 0.38], 0.04)),
            (0.24, ink.of(1, [0.78, 0.3], 0.045)),
            (1., ink.of(1, [0.74, 0.25], 0.045)),
        ];
        fade(f.c, board, 0., &wood);
        let shown = self.shown();
        let stands = self.stands(r);
        let large = self.card.size() == GlanceSize::Large;
        for (i, place) in &stands {
            let slot = self.slot(*i);
            let x = (place.center().x - f.o.x) / f.scale;
            let main = shown == Some(*i);
            let size = match self.card.size() {
                GlanceSize::Medium if !main => 0.78,
                GlanceSize::Large => (place.width / f.scale / 53.).min(1.),
                GlanceSize::Medium => 1.,
                GlanceSize::Small => 1.06,
            };
            // No leaf leaves the picture.
            let [wide, high] = self.plants[*i].kind.reach();
            let size = size
                .min((place.width / f.scale * 0.5 - 1.5) / wide)
                .min((Pot::FOOT - 2.) / high);
            let look = self.controls.look(self.id, PLANT + i, ctx);
            if large && stands.len() > 1 && main {
                let wide = (place.width / f.scale - 10.).min(40.);
                let mark = t.palette.accent;
                let y = 96.2;
                f.rect([x - wide * 0.5, y, wide, 1.7], 1., mark);
            }
            let pour = self.pour.filter(|p| p.0 == *i).map(|p| p.1 / POUR);
            let plant = Pot {
                x,
                size,
                wet: now[slot * 2],
                dry: self.plants[*i].range[0] / 100.,
                known: self.plants[*i].moisture.is_some(),
                droop: smooth(now[slot * 2 + 1]),
                seed: *i as u32,
                pour,
            };
            plant.paint(&mut f, self.plants[*i].kind, &ink);
            if look.focus {
                let place = place.inset(Insets::all(t.spacing.s1_5));
                let round = CornerRadii::all(t.radii.md);
                let focus = t.palette.focus;
                f.c.draw_focus_ring(place, round, t.focus_width, 0., focus);
            }
        }
    }
}

/// A plant in its glass pot.
struct Pot {
    x: f32,
    size: f32,
    wet: f32,
    dry: f32,
    /// Whether its soil has a sensor.
    known: bool,
    droop: f32,
    seed: u32,
    pour: Option<f32>,
}
impl Pot {
    /// The edge of the soil.
    const RIM: f32 = 62.;
    const FOOT: f32 = 89.5;
    /// A place on the plant, from the middle of the soil, in its own size.
    fn at(&self, x: f32, y: f32) -> (f32, f32) {
        let foot = Self::FOOT;
        (self.x + x * self.size, foot + (y - foot) * self.size)
    }
    fn paint(&self, f: &mut Field<'_, '_>, kind: PlantKind, ink: &Tones<'_>) {
        let s = self.size;
        f.light(
            (self.x, Self::FOOT + 0.6),
            [22. * s, 4. * s],
            ink.night(),
            0.5,
        );
        match kind {
            PlantKind::Leafy => self.leafy(f, ink),
            PlantKind::Fern => self.fern(f, ink),
            PlantKind::Blades => self.blades(f, ink),
            PlantKind::Cactus => self.cactus(f, ink),
            PlantKind::Flower => self.flower(f, ink),
        }
        // Glass with the soil in it: dark as far as it is wet.
        let (rim, foot) = (Self::RIM, Self::FOOT);
        let side = |y: f32| 13.6 - (y - rim) / (foot - rim) * 2.6;
        let band = |from: f32, to: f32, less: f32| {
            [
                self.at(-side(from) + less, from),
                self.at(side(from) - less, from),
                self.at(side(to) - less, to),
                self.at(-side(to) + less, to),
            ]
        };
        let glass = ink.white();
        f.poly(
            &band(rim - 3., foot, 0.),
            glass.with_alpha(if ink.dark { 0.2 } else { 0.6 }),
        );
        let (top, low) = (rim + 1.2, foot - 2.2);
        let level = low - (low - top) * self.wet.clamp(0., 1.);
        let earth = ink.of(1, [0.6, 0.46], 0.05);
        let moist = ink.of(1, [0.34, 0.25], 0.045);
        f.poly(&band(top, low, 1.4), earth);
        if self.known {
            f.poly(&band(level, low, 1.4), moist);
            let shine = ink.of(0, [0.66, 0.6], 0.1);
            let [a, b, ..] = band(level, low, 1.4);
            f.line(a, b, 0.9 * s, shine);
        }
        for i in 0..14 {
            let k = |of| chance(self.seed * 31 + i, of);
            let y = top + 1.6 + (low - top - 2.6) * k(1);
            let x = (side(y) - 3.) * (k(2) * 2. - 1.);
            let base = if y > level && self.known {
                moist
            } else {
                earth
            };
            let (x, y) = self.at(x, y);
            f.dot(x, y, (0.4 + 0.5 * k(3)) * s, base.mix(glass, 0.24));
        }
        // Below this mark it is thirsty.
        if self.known {
            let y = low - (low - top) * self.dry;
            let (x, y) = self.at(side(y) - 1.4, y);
            f.line((x - 3.4 * s, y), (x, y), 0.8 * s, glass.with_alpha(0.85));
        }
        let edge = glass.with_alpha(if ink.dark { 0.5 } else { 1. });
        let [a, b, c, d] = band(rim - 3., foot, 0.);
        for (a, b) in [(a, b), (b, c), (a, d)] {
            f.line(a, b, 0.8 * s, edge);
        }
        let (x, y) = self.at(-9.8, rim + 1.);
        let glint = glass.with_alpha(if ink.dark { 0.16 } else { 0.36 });
        f.rect([x, y, 2.4 * s, 19. * s], 1.2 * s, glint);
        if let Some(k) = self.pour {
            self.rain(f, k, ink);
        }
    }
    /// Drops that fall on it.
    fn rain(&self, f: &mut Field<'_, '_>, k: f32, ink: &Tones<'_>) {
        let water = ink.of(0, [0.62, 0.74], 0.14);
        for i in 0..22 {
            let start = chance(i, 7) * 0.72;
            let fall = (k - start) / 0.28;
            if !(0. ..1.).contains(&fall) {
                continue;
            }
            let x = (chance(i, 8) * 2. - 1.) * 11.;
            let y = -4. + fall * fall * (Self::RIM + 2.);
            let (x, y) = self.at(x, y);
            let color = water.with_alpha(0.9 - 0.3 * fall);
            f.stamp(DROP, (x, y), [0., (1.5 + chance(i, 9)) * self.size], color);
        }
    }
    /// The color of a leaf. A thirsty one is yellow.
    fn green(&self, ink: &Tones<'_>, light: f32) -> Color {
        let fresh = ink.of(5, [0.52 + light * 0.2, 0.44 + light * 0.22], 0.12);
        let dull = ink.of(3, [0.62 + light * 0.16, 0.5 + light * 0.16], 0.09);
        fresh.mix(dull, self.droop * 0.7)
    }
    fn stem(
        &self,
        f: &mut Field<'_, '_>,
        [from, over, to]: [(f32, f32); 3],
        [low, high]: [f32; 2],
        color: Color,
    ) {
        let line: Vec<_> = (0..=14)
            .map(|i| {
                let p = bend(from, over, to, i as f32 / 14.);
                self.at(p.0, p.1)
            })
            .collect();
        f.ribbon(&line, [low * self.size, high * self.size], color);
    }
    fn leafy(&self, f: &mut Field<'_, '_>, ink: &Tones<'_>) {
        let d = self.droop;
        // Where a leaf begins, how it lies and how large it is, the ones behind first.
        let leaves = [
            (-7., 20., -2.5, 13., 0.),
            (8., 17., -0.75, 13.5, 0.05),
            (-17., 33., -2.85, 13., 0.3),
            (18., 32., -0.35, 13.5, 0.35),
            (0.5, 12., -1.62, 13.5, 0.55),
            (-10., 44., -3.0, 11., 0.8),
            (11., 45., -0.12, 11., 0.9),
        ];
        for (n, (x, y, angle, size, light)) in leaves.into_iter().enumerate() {
            let side = if x < 0. { -1. } else { 1. };
            let hang = d * (0.75 + 0.25 * chance(n as u32, 4));
            let (tx, ty) = (
                x * (1. + 0.35 * hang) + side * 2. * hang,
                y + (58. - y) * 0.5 * hang,
            );
            let down = if side < 0. { -PI * 1.5 } else { FRAC_PI_2 };
            let angle = angle + (down - angle) * hang * 0.72;
            let green = self.green(ink, light);
            let over = (x * 0.25, ty - 4. - 6. * hang);
            let stem = green.mix(ink.night(), 0.18);
            self.stem(f, [(x * 0.12, 64.), over, (tx, ty)], [1.6, 1.], stem);
            let at = self.at(tx, ty);
            let size = size * self.size * (1. - 0.12 * hang);
            f.stamp(LEAF, at, [angle, size], green);
            f.stamp(LEAF_HALF, at, [angle, size], green.mix(ink.night(), 0.12));
            let tip = (
                at.0 + angle.cos() * size * 1.1,
                at.1 + angle.sin() * size * 1.1,
            );
            f.line(at, tip, 0.7 * self.size, green.mix(ink.white(), 0.36));
        }
    }
    fn fern(&self, f: &mut Field<'_, '_>, ink: &Tones<'_>) {
        let d = self.droop;
        for n in 0..11 {
            let k = n as f32 / 10. * 2. - 1.;
            // The ones in the middle stand in front.
            let order = [0, 10, 1, 9, 2, 8, 3, 7, 4, 6, 5][n];
            let lean = order as f32 / 5. - 1.;
            let high = 42. * (1. - 0.35 * lean.abs()) * (1. - 0.3 * d);
            let far = lean * (24. + 4. * d);
            let end = (far, 62. - high * 0.55 + (14. + 22. * d) * lean.abs());
            let over = (far * 0.45, 60. - high * 1.15 * (1. - 0.3 * d));
            let green = self.green(ink, 0.9 - k.abs() * 0.3 - lean.abs() * 0.4);
            self.stem(f, [(lean * 3., 64.), over, end], [1.1, 0.5], green);
            for i in 2..15 {
                let k = i as f32 / 15.;
                let (p, q) = (
                    bend((lean * 3., 64.), over, end, k),
                    bend((lean * 3., 64.), over, end, k + 0.04),
                );
                let along = (q.1 - p.1).atan2(q.0 - p.0);
                let long = 7.4 * (k * PI).sin().powf(0.7) * self.size * (1. - 0.25 * d);
                let at = self.at(p.0, p.1);
                for side in [-1.05, 1.05] {
                    let color = green.mix(ink.night(), if side > 0. { 0.1 } else { 0. });
                    f.stamp(NEEDLE, at, [along + side, long], color);
                }
            }
        }
    }
    fn blades(&self, f: &mut Field<'_, '_>, ink: &Tones<'_>) {
        let d = self.droop;
        let blades = [
            (-8., -15., 26., 0.1),
            (8., 15., 22., 0.2),
            (-4., -6., 10., 0.45),
            (4.5, 7., 14., 0.6),
            (0., 1., 25., 0.9),
            (-7., -11., 40., 0.8),
            (7.5, 11.5, 41., 1.),
        ];
        for (from, to, top, light) in blades {
            let side = if to < 0. { -1. } else { 1. };
            let end = (to + side * 12. * d, top + (60. - top) * 0.42 * d);
            let over = (
                from + (to - from) * 0.3 - side * 2. * d,
                (62. + top) * 0.5 - 8. * d,
            );
            let green = self.green(ink, light * 0.7);
            let pale = ink.of(3, [0.84, 0.72], 0.1);
            self.stem(f, [(from, 64.), over, end], [6.4, 0.6], pale);
            self.stem(
                f,
                [(from, 64.), over, (end.0, end.1 + 1.6)],
                [4.6, 0.3],
                green,
            );
            for i in 1..7 {
                let k = i as f32 / 7.5;
                let p = bend((from, 64.), over, end, k);
                let half = 2. * (1. - k);
                let stripe = green.mix(ink.night(), 0.22);
                let (a, b) = (
                    self.at(p.0 - half, p.1 + 0.6),
                    self.at(p.0 + half, p.1 - 0.6),
                );
                f.line(a, b, 1.1 * self.size, stripe);
            }
        }
    }
    fn cactus(&self, f: &mut Field<'_, '_>, ink: &Tones<'_>) {
        let thin = 1. - 0.24 * self.droop;
        let green = self.green(ink, 0.45);
        let dark = green.mix(ink.night(), 0.2);
        let pale = green.mix(ink.white(), 0.3);
        let arm = |f: &mut Field<'_, '_>, points: &[(f32, f32)], wide: f32| {
            let line: Vec<_> = points.iter().map(|p| self.at(p.0, p.1)).collect();
            let wide = wide * thin * self.size;
            f.ribbon(&line, [wide, wide], green);
            for end in [line[0], line[line.len() - 1]] {
                f.dot(end.0, end.1, wide * 0.5, green);
            }
        };
        let low = 7. * self.droop;
        arm(
            f,
            &[(-6., 47.), (-13., 46.), (-16., 42.), (-16.5, 33. + low)],
            7.,
        );
        arm(
            f,
            &[(6., 41.), (12., 40.), (15., 36.), (15.5, 26. + low)],
            6.4,
        );
        arm(f, &[(0., 64.), (0., 45.), (0., 21. + low * 0.4)], 16.);
        for (x, color) in [(-4.6, pale), (-1.6, dark), (1.6, pale), (4.8, dark)] {
            let x = x * thin;
            let (a, b) = (
                self.at(x, 62.),
                self.at(x * 0.86, 20. + low * 0.4 + x.abs() * 0.5),
            );
            f.line(a, b, 0.7 * self.size, color.with_alpha(0.7));
        }
        for i in 0..16 {
            let y = 24. + low + (i / 4) as f32 * 9.5;
            let x = [-6.4, -3., 0.2, 3.4][i % 4] * thin + 0.6;
            let at = self.at(x, y + (i % 2) as f32 * 4.);
            let spine = ink.white().with_alpha(0.85);
            f.line(
                at,
                (at.0 - 1. * self.size, at.1 - 1.4 * self.size),
                0.4,
                spine,
            );
            f.line(
                at,
                (at.0 + 1. * self.size, at.1 - 1.4 * self.size),
                0.4,
                spine,
            );
        }
        let blossom = ink.of(4, [0.7, 0.74], 0.17);
        for i in 0..5 {
            let angle = -PI * (0.1 + 0.2 * i as f32);
            let at = self.at(0., 14.4 + low * 0.4);
            f.stamp(
                PETAL,
                at,
                [angle, 6.4 * self.size * (1. - 0.4 * self.droop)],
                blossom,
            );
        }
        let (x, y) = self.at(0., 13.4 + low * 0.4);
        f.dot(x, y, 1.5 * self.size, ink.of(3, [0.82, 0.84], 0.14));
    }
    fn flower(&self, f: &mut Field<'_, '_>, ink: &Tones<'_>) {
        let d = self.droop;
        for (x, light) in [(-19., 0.2), (20., 0.3), (-11., 0.6), (12., 0.7)] {
            let end = (x * (1. + 0.15 * d), 44. + 12. * d);
            let green = self.green(ink, light);
            self.stem(
                f,
                [(x * 0.1, 64.), (x * 0.4, 42. + 8. * d), end],
                [5., 0.4],
                green,
            );
        }
        let heads = [(-10., 27., 0), (11., 23., 1), (0., 13., 0)];
        for (n, (x, y, hue)) in heads.into_iter().enumerate() {
            let side = if x < 0. { -1. } else { 1. };
            let end = (x + side * 11. * d, y + 24. * d);
            let over = (x * 0.3, y + 6. - 10. * d);
            let green = self.green(ink, 0.3);
            self.stem(f, [(x * 0.08, 64.), over, end], [1.3, 1.], green);
            let at = self.at(end.0, end.1);
            let color = if hue == 0 {
                ink.of(4, [0.68, 0.72], 0.17)
            } else {
                ink.of(6, [0.66, 0.7], 0.15)
            };
            let color = color.mix(ink.of(1, [0.6, 0.5], 0.06), 0.45 * d);
            let size = (9.6 - n as f32 * 0.2) * self.size * (1. - 0.2 * d);
            let turn = side * d * 1.9;
            for ring in 0..2 {
                for i in 0..8 {
                    let angle = turn + (i as f32 + ring as f32 * 0.5) * PI / 4.;
                    let size = size * (1. - 0.24 * ring as f32);
                    let color = color.mix(ink.white(), 0.24 * ring as f32);
                    f.stamp(PETAL, at, [angle, size], color);
                }
            }
            f.dot(at.0, at.1, 2.6 * self.size, ink.of(3, [0.8, 0.82], 0.15));
            f.dot(at.0, at.1, 1.4 * self.size, ink.of(1, [0.62, 0.6], 0.13));
        }
    }
}
const LEAF: &str = "M0 0C-.28 -.3 -.05 -.72 .34 -.66L.42 -.3L.5 -.64C.7 -.6 .82 -.5 .9 -.4L.78 -.14L1 -.3C1.12 -.18 1.2 -.08 1.28 0C1.2 .08 1.12 .18 1 .3L.78 .14L.9 .4C.82 .5 .7 .6 .5 .64L.42 .3L.34 .66C-.05 .72 -.28 .3 0 0Z";
const LEAF_HALF: &str = "M0 0H1.28C1.2 .08 1.12 .18 1 .3L.78 .14L.9 .4C.82 .5 .7 .6 .5 .64L.42 .3L.34 .66C-.05 .72 -.28 .3 0 0Z";
const NEEDLE: &str = "M0 0C.2 -.2 .7 -.2 1 0C.7 .14 .2 .14 0 0Z";
const PETAL: &str = "M0 0C.3 -.34 .84 -.36 1 0C.84 .36 .3 .34 0 0Z";
const DROP: &str = "M0 -1.5C.5 -.6 .8 -.2 .8 .3A.8 .8 0 0 1 -.8 .3C-.8 -.2 -.5 -.6 0 -1.5Z";
live_card!(PlantCare);
