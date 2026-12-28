//! A sailing boat seen from above: the wind around it, and the water it goes through.
use super::home_parts::{
    Act, BUTTON, Controls, Deed, PICTURE, Story, Told, Wants, card_access, card_methods, run_along,
    text, tick,
};
use super::live_parts::{
    Beat, Field, Tones, bend, button_room, eases, fault_mark, is_small, live_card, part, pressed,
    story_button,
};
use super::time_parts::{chance, fade};
use super::{GlanceCard, GlanceSize, GlanceState};
use crate::{AccessAction, font, prelude::*};
use std::f32::consts::{PI, TAU};

/// How a boat on a [`SailingCard`] moves.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SailStage {
    /// The sails are up.
    #[default]
    Sailing,
    /// The engine runs and the sails are down.
    Motoring,
    /// It lies at anchor.
    Anchored,
}

/// The words of a [`SailingCard`].
#[derive(Clone, Debug)]
pub struct SailWords {
    /// From the wind ahead to the wind from behind.
    pub points: [String; 5],
    /// With the engine, at anchor, and in shallow water.
    pub stages: [String; 3],
    /// The name of the button that keeps this place.
    pub mark: String,
    /// Below the facts: the wind, the heading, the depth and the way to the next place.
    pub facts: [String; 4],
    /// A speed in knots: "6.2 kn".
    pub speed: fn(f32) -> String,
    /// The speed of the wind: "14 kn".
    pub wind: fn(f32) -> String,
    /// A depth in meters: "8.4 m".
    pub depth: fn(f32) -> String,
}
impl Default for SailWords {
    fn default() -> Self {
        Self {
            points: [
                "Into the wind",
                "Close-hauled",
                "Beam reach",
                "Broad reach",
                "Running",
            ]
            .map(Into::into),
            stages: ["Under engine", "At anchor", "Shallow water"].map(Into::into),
            mark: "Mark this place".into(),
            facts: ["Wind", "Heading", "Depth", "To go"].map(Into::into),
            speed: |kn| format!("{kn:.1} kn"),
            wind: |kn| format!("{kn:.0} kn"),
            depth: |m| format!("{m:.1} m"),
        }
    }
}

/// The instruments of a sailing boat in one picture: speed, wind, heading and depth.
///
/// ```
/// use rusty_gui::SailingCard;
/// let mut boat = SailingCard::new("Blue Heron", 6.2)
///     .with_wind(48., 14.)
///     .with_heading(215.)
///     .with_depth(8.4, 3.);
/// boat.set_depth(2.6);
/// assert!(boat.is_shallow());
/// if boat.take_marked() {
///     println!("keep the position");
/// }
/// ```
#[derive(Debug)]
pub struct SailingCard {
    id: WidgetId,
    card: GlanceCard,
    controls: Controls,
    beat: Beat,
    /// The wind and the heading in degrees, the depth, and how far the sails are up.
    ease: [Animated<f32>; Self::EASES],
    name: String,
    stage: SailStage,
    speed: f32,
    /// Where it comes from, clockwise from the bow, and its speed.
    wind: Option<[f32; 2]>,
    heading: Option<f32>,
    depth: Option<f32>,
    least: f32,
    goal: String,
    words: SailWords,
    marked: bool,
    /// How far behind the boat the marked place is.
    buoy: Option<f32>,
    places: Story,
}
impl SailingCard {
    const EASES: usize = 4;
    /// The name of the boat and its speed in knots.
    pub fn new(name: impl Into<String>, speed: f32) -> Self {
        let mut card = Self {
            id: WidgetId::next(),
            card: GlanceCard::new(),
            controls: Controls::default(),
            beat: Beat::default(),
            ease: eases(),
            name: name.into(),
            stage: SailStage::default(),
            speed: 0.,
            wind: None,
            heading: None,
            depth: None,
            least: 0.,
            goal: String::new(),
            words: SailWords::default(),
            marked: false,
            buoy: None,
            places: Story::default(),
        };
        card.set_speed(speed);
        card
    }
    /// Where the wind comes from in degrees, clockwise from the bow, and its speed in knots.
    #[must_use]
    pub fn with_wind(mut self, angle: f32, speed: f32) -> Self {
        self.set_wind(angle, speed);
        self
    }
    /// The heading in degrees, 0 for north.
    #[must_use]
    pub fn with_heading(mut self, degrees: f32) -> Self {
        self.set_heading(degrees);
        self
    }
    /// The depth in meters, and the depth from which on it is too shallow.
    #[must_use]
    pub fn with_depth(mut self, meters: f32, least: f32) -> Self {
        self.least = if least.is_finite() { least.max(0.) } else { 0. };
        self.set_depth(meters);
        self
    }
    /// How far the next place is, in your words: "3.2 nm".
    #[must_use]
    pub fn with_goal(mut self, words: impl Into<String>) -> Self {
        self.goal = words.into();
        self
    }
    /// Whether it sails, goes under engine or lies at anchor.
    #[must_use]
    pub fn with_stage(mut self, stage: SailStage) -> Self {
        self.stage = stage;
        self
    }
    /// Your own words and units.
    #[must_use]
    pub fn with_words(mut self, words: SailWords) -> Self {
        self.words = words;
        self
    }
    /// The speed in knots.
    pub fn set_speed(&mut self, knots: f32) {
        self.speed = if knots.is_finite() { knots.max(0.) } else { 0. };
    }
    /// Where the wind comes from in degrees, clockwise from the bow, and its speed in knots.
    pub fn set_wind(&mut self, angle: f32, speed: f32) {
        if angle.is_finite() && speed.is_finite() {
            // It turns the short way.
            let before = self.wind.map_or(0., |w| w[0]);
            self.wind = Some([near(before, angle), speed.max(0.)]);
        }
    }
    /// The heading in degrees, 0 for north.
    pub fn set_heading(&mut self, degrees: f32) {
        if degrees.is_finite() {
            let before = self.heading.unwrap_or(0.);
            self.heading = Some(near(before, degrees));
        }
    }
    /// The depth in meters.
    pub fn set_depth(&mut self, meters: f32) {
        self.depth = meters.is_finite().then_some(meters.max(0.));
    }
    /// How far the next place is, in your words.
    pub fn set_goal(&mut self, words: impl Into<String>) {
        self.goal = words.into();
    }
    /// Whether it sails, goes under engine or lies at anchor.
    pub fn set_stage(&mut self, stage: SailStage) {
        self.stage = stage;
    }
    /// Whether the water is less deep than it has to be.
    #[must_use]
    pub fn is_shallow(&self) -> bool {
        self.depth.is_some_and(|d| d < self.least)
    }
    /// Whether a person marked this place since the last call, for a catch or somebody in the
    /// water.
    pub fn take_marked(&mut self) -> bool {
        std::mem::take(&mut self.marked)
    }
    card_methods!();

    fn known(&self) -> bool {
        self.card.state().has_value()
    }
    fn aims(&self) -> [f32; Self::EASES] {
        let angle = self.wind.map_or(0., |w| w[0]);
        let up = self.stage == SailStage::Sailing;
        [
            angle,
            self.heading.unwrap_or(0.),
            self.shoal(),
            f32::from(up),
        ]
    }
    /// How light the water is, from 0 where it is deep to 1 where one sees the ground.
    fn shoal(&self) -> f32 {
        let Some(depth) = self.depth.filter(|_| self.known()) else {
            return 0.2;
        };
        let least = self.least.max(1.);
        part(1.25 - depth / (least * 4.))
    }
    fn goes(&self) -> bool {
        self.stage != SailStage::Anchored && self.speed > 0.05
    }
    fn runs(&self) -> Option<f32> {
        let lives = self.beat.lively && self.card.state().is_live();
        let blows = self.wind.is_some_and(|w| w[1] > 0.5) && self.stage == SailStage::Sailing;
        (lives && (self.goes() || blows)).then_some(40.)
    }
    fn pass(&mut self, seconds: f32) {
        let s = seconds.min(0.1);
        self.beat.clock += s;
        if self.goes() {
            let far = self.buoy.map(|b| b + s * (2. + self.speed));
            self.buoy = far.filter(|b| *b < 90.);
        }
    }
    fn act(&mut self, act: Act) {
        if pressed(act) == Some(BUTTON) {
            self.marked = true;
            self.buoy = Some(0.);
        }
    }
    /// How it stands to the wind.
    fn point(&self) -> &str {
        let [engine, anchor, _] = &self.words.stages;
        match self.stage {
            SailStage::Motoring => engine,
            SailStage::Anchored => anchor,
            SailStage::Sailing => {
                let Some([angle, _]) = self.wind else {
                    return "";
                };
                let from = near(0., angle).abs();
                let i = [30., 62., 112., 155.]
                    .iter()
                    .filter(|a| from >= **a)
                    .count();
                &self.words.points[i]
            }
        }
    }
    fn status(&self) -> &str {
        if self.is_shallow() {
            &self.words.stages[2]
        } else {
            self.point()
        }
    }
    fn course(&self) -> Option<String> {
        let turn = self.heading?.rem_euclid(360.).round() as u32 % 360;
        Some(format!("{turn:03}°"))
    }
    fn aloud(&self) -> String {
        if self.is_shallow() {
            let depth = self.depth.map(self.words.depth).unwrap_or_default();
            super::spoken([self.status(), &depth])
        } else {
            String::new()
        }
    }
    fn summary(&self) -> String {
        if !self.known() {
            return self.name.clone();
        }
        let [wind, heading, depth, goal] = &self.words.facts;
        let fact = |word: &str, value: Option<String>| {
            value
                .filter(|v| !v.is_empty())
                .map(|v| format!("{word} {v}"))
                .unwrap_or_default()
        };
        super::spoken([
            self.name.as_str(),
            &(self.words.speed)(self.speed),
            self.status(),
            &fact(wind, self.wind.map(|w| (self.words.wind)(w[1]))),
            &fact(heading, self.course()),
            &fact(depth, self.depth.map(self.words.depth)),
            &fact(goal, Some(self.goal.clone())),
        ])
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
        let place = button_room(&self.places, ctx);
        self.controls
            .add(BUTTON, place, &self.words.mark, Deed::Press, usable);
    }
    fn paint_parts(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>, seen: f32) {
        let t = ctx.theme;
        let picture = self.card.drawn(PICTURE);
        self.card
            .paint_picture(c, picture, None, t, |c, r| self.paint_sea(c, r, t, seen));
        let known = self.known();
        // At anchor it is the water under the boat that counts.
        let still = self.depth.filter(|_| self.stage == SailStage::Anchored);
        let speed = match still {
            Some(depth) => (self.words.depth)(depth),
            None => (self.words.speed)(self.speed),
        };
        let wind = self.wind.map(|w| (self.words.wind)(w[1]));
        let [wind_word, heading, depth, goal] = &self.words.facts;
        let status = if known { self.status() } else { "" };
        let told = Told {
            name: self.name.clone(),
            value: if known { speed.clone() } else { "–".into() },
            short: status.into(),
            more: match &wind {
                Some(wind) if !self.is_shallow() => format!("{wind_word} {wind}"),
                _ => status.into(),
            },
            detail: format!("{speed}  ·  {status}"),
        };
        let mut told = told;
        if self.card.size() == GlanceSize::Medium && known && !self.is_shallow() {
            told.name = status.into();
        }
        self.places.paint(c, &self.card, &told, t, seen);
        let mut facts = Vec::new();
        if known {
            facts.extend(wind.map(|w| (w, wind_word.as_str())));
            facts.extend(self.course().map(|w| (w, heading.as_str())));
            facts.extend(self.depth.map(|d| ((self.words.depth)(d), depth.as_str())));
            if !self.goal.is_empty() {
                facts.push((self.goal.clone(), goal.as_str()));
            }
        }
        self.places.paint_facts(c, &self.card, &facts, t, seen);
        let own = (&self.card, &self.controls, self.id);
        story_button(c, own, IconName::Pin, None, ctx);
    }

    fn paint_sea(&self, c: &mut Canvas<'_>, r: Rect, t: &Theme, seen: f32) {
        let ink = Tones::new(t, &self.card);
        let [angle, heading, shoal, up] = self.now();
        let small = is_small(&self.card);
        let clock = self.beat.clock;
        let speed = if self.goes() { self.speed } else { 0. };
        let deep = ink.of(0, [0.62, 0.25], 0.1);
        let light = ink.of(2, [0.82, 0.52], 0.09);
        let water = deep.mix(light, shoal);
        fade(
            c,
            r,
            0.,
            &[
                (0., water.mix(ink.white(), 0.1)),
                (1., water.mix(ink.night(), 0.1)),
            ],
        );
        let mut f = Field::new(c, r, 100.);
        let half = r.width / f.scale * 0.5;
        let drift = clock * (2. + speed);
        // The ground shines through where it is shallow.
        let sand = ink.of(3, [0.9, 0.7], 0.08);
        for i in 0..7 {
            let x = (chance(i, 1) * 2. - 1.) * half;
            let y = (chance(i, 2) * 150. + drift).rem_euclid(150.) - 25.;
            let size = 22. + 20. * chance(i, 3);
            let strong = 0.75 * part(shoal * 1.6 - 0.6);
            f.light((x, y), [size, size * 0.6], sand, strong);
        }
        // Waves that go by.
        let crest = ink.white();
        for i in 0..(half * 1.3) as u32 {
            let y = (chance(i, 4) * 116. + drift).rem_euclid(116.) - 8.;
            let x = (chance(i, 5) * 2. - 1.) * half;
            let long = 3. + 6. * chance(i, 6);
            let strong = 0.12 + 0.2 * chance(i, 7);
            let wave: Vec<_> = (0..=8)
                .map(|n| {
                    let k = n as f32 / 8.;
                    (x + (k - 0.5) * long * 2., y - (k * PI).sin() * 1.3)
                })
                .collect();
            f.ribbon(&wave, [0.5, 0.5], crest.with_alpha(strong));
        }
        if !self.known() {
            self.boat(&mut f, [0., 0.], &ink);
            return;
        }
        let shown = self.wind.filter(|w| w[1] > 0.);
        let anchored = self.stage == SailStage::Anchored;
        if anchored {
            // The ring it may swing in, and its chain.
            for i in 0..36 {
                let a = i as f32 / 36. * TAU;
                let b = a + TAU / 80.;
                let at = |a: f32| (a.cos() * 44., 20. + a.sin() * 40.);
                f.line(at(a), at(b), 0.6, crest.with_alpha(0.6));
            }
            for i in 0..7 {
                let y = 21. - i as f32 * 2.2;
                f.dot(0., y, 0.7, ink.steel(0.3));
            }
            f.dot(0., 6.4, 2.2, ink.of(1, [0.72, 0.74], 0.17));
            f.dot(0., 6.4, 1., crest);
        } else if speed > 0. {
            self.wake(&mut f, speed, clock, crest);
        }
        if let Some(far) = self.buoy {
            let y = 72. + far;
            let color = ink.of(1, [0.7, 0.74], 0.18);
            f.light((0., y), [10., 10.], color, 0.6);
            f.dot(0., y, 3., crest);
            f.dot(0., y, 2.3, color);
            f.line((0., y), (0., y - 8.), 0.8, crest);
            f.poly(&[(0., y - 8.4), (6., y - 6.6), (0., y - 4.8)], color);
        }
        // The wind comes in lines from its side.
        if let Some([_, knots]) = shown {
            let from = angle.to_radians();
            let (sin, cos) = from.sin_cos();
            let run = clock * (12. + knots * 1.6);
            let pale = crest.with_alpha(0.);
            for i in 0..5 {
                let side = (i as f32 - 2.) * 22.;
                let at = |far: f32| {
                    let (x, y) = (sin * far + cos * side, 50. - cos * far + sin * side);
                    f.at(x, y)
                };
                let line = [at(half.max(50.) + 26.), at(-half.max(50.) - 26.)];
                let tail = (8. + knots).min(34.) * f.scale;
                let strong = crest.with_alpha(0.5);
                let start = (run + i as f32 * 37.) * f.scale;
                let shape = [74. * f.scale, tail, 1.1 * f.scale];
                run_along(f.c, &line, start, shape, [pale, strong]);
            }
        }
        let sail = if shown.is_some() { up } else { 0. };
        self.boat(&mut f, [near(0., angle), sail], &ink);
        if small {
            return;
        }
        self.dial(&mut f, [angle, heading], seen, &ink);
        if self.is_shallow() {
            let o = f.at(-half + 13., 14.);
            fault_mark(f.c, o, (13. * f.scale).max(20.), t);
        }
    }
    fn wake(&self, f: &mut Field<'_, '_>, speed: f32, clock: f32, crest: Color) {
        let strong = (speed / 7.).clamp(0.25, 1.);
        for side in [-1., 1.] {
            for i in 0..16 {
                let k = i as f32 / 16.;
                let at = |k: f32| {
                    let sway = (k * 26. - clock * 5.).sin() * 0.7;
                    (side * (5. + 22. * k * strong + sway), 70. + 34. * k)
                };
                let ink = crest.with_alpha(0.62 * (1. - k) * strong);
                f.line(at(k), at(k + 1.05 / 16.), 1.5 - 0.8 * k, ink);
            }
        }
        // Foam behind the rudder, and at the bow.
        for i in 0..18 {
            let k = (chance(i, 1) + clock * (0.2 + 0.05 * speed)).fract();
            let x = (chance(i, 2) * 2. - 1.) * (2.5 + 6. * k);
            let ink = crest.with_alpha(0.5 * (1. - k) * strong);
            f.dot(x, 75. + 24. * k, 0.8 + 0.9 * chance(i, 3), ink);
        }
        for side in [-1., 1.] {
            let line = [(side * 0.6, 24.4), (side * 4.6, 31.), (side * 9.4, 42.)];
            f.ribbon(&line, [0.6, 1.7 * strong], crest.with_alpha(0.55 * strong));
        }
    }
    /// The hull with its bow up, and the sails on the side away from the wind.
    fn boat(&self, f: &mut Field<'_, '_>, [angle, up]: [f32; 2], ink: &Tones<'_>) {
        const HULL: &str = "M0 23C5.6 31 8.6 42 8.6 53C8.6 63 7 71 5.4 76.4H-5.4C-7 71 -8.6 63 -8.6 53C-8.6 42 -5.6 31 0 23Z";
        const DECK: &str = "M0 27.4C4.6 34.6 6.9 44 6.9 53.4C6.9 62 5.7 69.6 4.4 74.4H-4.4C-5.7 69.6 -6.9 62 -6.9 53.4C-6.9 44 -4.6 34.6 0 27.4Z";
        f.light((2., 53.), [18., 38.], ink.night(), 0.4);
        f.fill(HULL, ink.white());
        let teak = ink.of(1, [0.78, 0.66], 0.075);
        f.fill(DECK, teak);
        let seam = teak.mix(ink.night(), 0.2);
        for x in [-4.6, -3., -1.5, 0., 1.5, 3., 4.6_f32] {
            let from = 33. + x.abs() * 3.;
            f.line((x, from), (x, 73.4), 0.26, seam);
        }
        // The cabin with its windows, and the cockpit.
        f.rect([-4., 42.6, 8., 14.], 2.6, ink.white());
        f.rect([-2.7, 44.4, 5.4, 4.], 1.4, ink.of(0, [0.44, 0.34], 0.06));
        f.rect([-3.4, 61., 6.8, 10.4], 1.6, teak.mix(ink.night(), 0.36));
        f.dot(0., 68., 2.2, ink.steel(0.92));
        f.dot(0., 68., 1.5, teak.mix(ink.night(), 0.36));
        let mast = (0., 41.);
        // The sail stands less than the wind, on the other side of the boat.
        let lee = if angle < 0. { 1. } else { -1. };
        let open = ((angle.abs() - 22.) * 0.56).clamp(4., 82.).to_radians();
        let boom = 30. - 2. * (1. - up);
        let turn = open * up;
        let end = (lee * turn.sin() * boom, mast.1 + turn.cos() * boom);
        let cloth = ink.white();
        let shade = ink.of(0, [0.82, 0.78], 0.03);
        // Into the wind the sails hang loose.
        let full = part((angle.abs() - 20.) / 30.);
        let belly = |a: (f32, f32), b: (f32, f32), deep: f32| {
            let (dx, dy) = (b.0 - a.0, b.1 - a.1);
            let middle = (a.0 + dx * 0.42, a.1 + dy * 0.42);
            // Away from the wind.
            let long = dx.hypot(dy).max(0.1);
            let (nx, ny) = (dy / long * lee, -dx / long * lee);
            (middle.0 + nx * deep, middle.1 + ny * deep)
        };
        if up > 0.02 {
            let wave = |points: &mut Vec<(f32, f32)>, a, b, deep: f32, back: f32| {
                let over = belly(a, b, deep * up);
                let under = belly(a, b, back * up);
                points.extend((0..=16).map(|i| bend(a, over, b, i as f32 / 16.)));
                points.extend((0..=16).rev().map(|i| bend(a, under, b, i as f32 / 16.)));
            };
            let deep = 3. + 10. * full;
            // The sail at the bow, from the tip to beside the mast.
            let clew = (
                lee * (turn * 0.86 + 0.1).sin() * 17. * up,
                25. + (turn * 0.86 + 0.1).cos() * 21.,
            );
            let mut jib = Vec::new();
            wave(&mut jib, (0., 24.6), clew, deep * 0.72, 0.6);
            f.poly(&jib, shade.with_alpha(0.96));
            let over = belly((0., 24.6), clew, deep * 0.72 * up);
            let edge: Vec<_> = (0..=16)
                .map(|i| bend((0., 24.6), over, clew, i as f32 / 16.))
                .collect();
            f.ribbon(&edge, [0.8, 0.8], cloth);
            let mut main = Vec::new();
            wave(&mut main, mast, end, deep, 0.4);
            f.poly(&main, cloth.with_alpha(0.97));
            for k in [0.3, 0.55, 0.8] {
                let over = belly(mast, end, deep * up);
                let (a, b) = (
                    bend(mast, over, end, k),
                    bend(mast, belly(mast, end, 0.4), end, k),
                );
                f.line(a, b, 0.4, shade.mix(ink.night(), 0.16));
            }
        } else {
            // Rolled up on the boom, under its cover.
            f.line(mast, end, 3., ink.of(0, [0.48, 0.44], 0.1));
        }
        f.line(mast, end, 1.1, ink.steel(0.3));
        f.dot(mast.0, mast.1, 1.5, ink.steel(0.2));
        f.dot(mast.0, mast.1, 0.8, ink.steel(0.9));
    }
    /// Degrees around the boat with the sides, the wind and the north.
    fn dial(&self, f: &mut Field<'_, '_>, [angle, heading]: [f32; 2], seen: f32, ink: &Tones<'_>) {
        let white = ink.white();
        let far = 45.;
        let at = |degrees: f32, far: f32| {
            let (sin, cos) = degrees.to_radians().sin_cos();
            (sin * far, 50. - cos * far)
        };
        let sailing = self.stage == SailStage::Sailing && self.wind.is_some();
        if self.stage == SailStage::Anchored {
            return;
        }
        for i in 0..72 {
            let a = i as f32 * 5. - 180.;
            let long = if i % 6 == 0 { 3.4 } else { 1.7 };
            let color = match a.abs() {
                // Red on the left and green on the right, where one can sail close to the wind.
                n if (30. ..=60.).contains(&n) && sailing => {
                    if a < 0. {
                        ink.of(7, [0.62, 0.7], 0.19)
                    } else {
                        ink.of(5, [0.6, 0.76], 0.17)
                    }
                }
                _ => white.with_alpha(0.75),
            };
            f.line(
                at(a, far),
                at(a, far - long),
                0.7,
                color.with_alpha(0.9 * seen),
            );
        }
        if let Some([_, _]) = self.wind {
            // A wedge that points at the boat from where the wind comes.
            let color = ink.of(3, [0.86, 0.84], 0.15);
            let tip = at(angle, far - 9.);
            let (a, b) = (at(angle - 7., far + 1.5), at(angle + 7., far + 1.5));
            let inner = at(angle, far - 1.6);
            let dark = ink.night().with_alpha(0.3 * seen);
            f.poly(
                &[(tip.0, tip.1 + 0.9), (a.0, a.1 + 0.9), (b.0, b.1 + 0.9)],
                dark,
            );
            f.poly(&[tip, a, inner, b], color.with_alpha(seen));
        }
        let Some(_) = self.heading else {
            return;
        };
        let t = ink.t;
        let size = t.type_scale.meta;
        let names = if self.card.size() == GlanceSize::Large {
            4
        } else {
            1
        };
        for (i, name) in ["N", "E", "S", "W"].into_iter().enumerate().take(names) {
            let bearing = i as f32 * 90. - heading;
            // The wedge of the wind goes first.
            if self.wind.is_some()
                && near(bearing, angle) - bearing < 14.
                && near(bearing, angle) - bearing > -14.
            {
                continue;
            }
            let (x, y) = at(bearing, far - 8.);
            let o = f.at(x, y);
            let high = font::line_height(size);
            let wide = 16.;
            let place = Rect::new(o.x - wide * 0.5, o.y - high * 0.5, wide, high);
            let weight = if i == 0 {
                FontWeight::SemiBold
            } else {
                FontWeight::Medium
            };
            let strong = if i == 0 { 1. } else { 0.8 };
            text(
                f.c,
                t,
                place,
                name,
                (size, weight),
                white.with_alpha(strong * seen),
                0.5,
            );
        }
    }
}
/// The turn `to` in degrees, as near to `from` as it gets.
fn near(from: f32, to: f32) -> f32 {
    from + (to - from + 180.).rem_euclid(360.) - 180.
}
live_card!(SailingCard);
