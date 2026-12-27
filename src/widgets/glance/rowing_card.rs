//! Rowing, seen from the shore: the rower keeps the rate of the person, stroke by stroke.
use super::home_parts::{
    Act, BUTTON, Controls, Deed, PICTURE, Story, Told, Wants, card_access, card_methods, smooth,
    tick,
};
use super::live_parts::{
    Beat, Field, Tones, button_room, choice_height, eases, is_small, live_card, paint_hill,
    pressed, story_button,
};
use super::time_parts::{chance, fade};
use super::{GlanceCard, GlanceSize, GlanceState};
use crate::{AccessAction, prelude::*};
use std::time::Duration;

/// The part of a stroke in which the blade is in the water.
const PULL: f32 = 0.38;

/// The words of a [`RowingCard`].
#[derive(Clone, Debug)]
pub struct RowingWords {
    /// What the card is called.
    pub name: String,
    /// What the pace is measured by: "per 500 m".
    pub pace: String,
    /// Below the facts: the pace, the strokes in a minute, the power and the time.
    pub facts: [String; 4],
    /// The curve of the last stroke.
    pub curve: String,
    /// While the person rests, and when the goal is reached.
    pub stages: [String; 2],
    /// The names of the button: to pause and to go on.
    pub pause: [String; 2],
    /// A distance from meters.
    pub distance: fn(f32) -> String,
    /// How far of how much, from two distances.
    pub of: fn(&str, &str) -> String,
}
impl Default for RowingWords {
    fn default() -> Self {
        Self {
            name: "Rowing".into(),
            pace: "per 500 m".into(),
            facts: ["Pace", "Strokes", "Power", "Time"].map(Into::into),
            curve: "Last stroke".into(),
            stages: ["Paused", "Goal reached"].map(Into::into),
            pause: ["Pause", "Go on"].map(Into::into),
            distance: |m| format!("{m:.0} m"),
            of: |done, goal| format!("{done} of {goal}"),
        }
    }
}

/// A rowing workout on a machine or on the water: pace, rate and power, and the force of the
/// last stroke.
///
/// The rower on the card pulls as often as the person does. Nothing moves while they rest.
///
/// ```
/// use rusty_gui::RowingCard;
/// use std::time::Duration;
/// let mut row = RowingCard::new()
///     .with_goal(5000.)
///     .with_distance(2140.)
///     .with_pace(Duration::from_secs(124))
///     .with_rate(26.);
/// // After every stroke the machine sends how hard it was pulled.
/// row.set_stroke([0.1, 0.7, 1., 0.9, 0.5, 0.1]);
/// row.set_power(Some(184.));
/// assert_eq!(row.done(), Some(0.428));
/// if let Some(paused) = row.take_paused() {
///     println!("{}", if paused { "rest" } else { "row" });
/// }
/// ```
#[derive(Debug)]
pub struct RowingCard {
    id: WidgetId,
    card: GlanceCard,
    controls: Controls,
    beat: Beat,
    /// How much of the goal is done, and whether the boat glides.
    ease: [Animated<f32>; Self::EASES],
    distance: f32,
    goal: Option<f32>,
    pace: Option<Duration>,
    time: Option<Duration>,
    rate: f32,
    power: Option<f32>,
    stroke: Vec<f32>,
    paused: bool,
    change: Option<bool>,
    words: RowingWords,
    places: Story,
}
impl Default for RowingCard {
    fn default() -> Self {
        Self::new()
    }
}
impl RowingCard {
    const EASES: usize = 2;
    /// A workout that has just begun.
    #[must_use]
    pub fn new() -> Self {
        Self {
            id: WidgetId::next(),
            card: GlanceCard::new(),
            controls: Controls::default(),
            beat: Beat::default(),
            ease: eases(),
            distance: 0.,
            goal: None,
            pace: None,
            time: None,
            rate: 0.,
            power: None,
            stroke: Vec::new(),
            paused: false,
            change: None,
            words: RowingWords::default(),
            places: Story::default(),
        }
    }
    /// The meters to row.
    #[must_use]
    pub fn with_goal(mut self, meters: f32) -> Self {
        self.goal = (meters.is_finite() && meters > 0.).then_some(meters);
        self
    }
    /// The meters that are rowed.
    #[must_use]
    pub fn with_distance(mut self, meters: f32) -> Self {
        self.set_distance(meters);
        self
    }
    /// The time that 500 meters take at this speed.
    #[must_use]
    pub fn with_pace(mut self, time: Duration) -> Self {
        self.set_pace(Some(time));
        self
    }
    /// The time since the start.
    #[must_use]
    pub fn with_time(mut self, time: Duration) -> Self {
        self.set_time(time);
        self
    }
    /// Strokes in a minute.
    #[must_use]
    pub fn with_rate(mut self, strokes: f32) -> Self {
        self.set_rate(strokes);
        self
    }
    /// The power in watts.
    #[must_use]
    pub fn with_power(mut self, watts: f32) -> Self {
        self.set_power(Some(watts));
        self
    }
    /// The force during the last stroke, from its beginning to its end, in any unit.
    #[must_use]
    pub fn with_stroke(mut self, force: impl IntoIterator<Item = f32>) -> Self {
        self.set_stroke(force);
        self
    }
    /// Whether the person rests.
    #[must_use]
    pub fn with_paused(mut self, on: bool) -> Self {
        self.paused = on;
        self
    }
    /// Your own words.
    #[must_use]
    pub fn with_words(mut self, words: RowingWords) -> Self {
        self.words = words;
        self
    }
    /// The meters that are rowed.
    pub fn set_distance(&mut self, meters: f32) {
        self.distance = if meters.is_finite() {
            meters.max(0.)
        } else {
            0.
        };
    }
    /// The time that 500 meters take at this speed, or `None` before the first stroke.
    pub fn set_pace(&mut self, time: Option<Duration>) {
        self.pace = time;
    }
    /// The time since the start.
    pub fn set_time(&mut self, time: Duration) {
        self.time = Some(time);
    }
    /// Strokes in a minute.
    pub fn set_rate(&mut self, strokes: f32) {
        self.rate = if strokes.is_finite() {
            strokes.clamp(0., 80.)
        } else {
            0.
        };
    }
    /// The power in watts.
    pub fn set_power(&mut self, watts: Option<f32>) {
        self.power = watts.filter(|w| w.is_finite());
    }
    /// The force during the last stroke.
    pub fn set_stroke(&mut self, force: impl IntoIterator<Item = f32>) {
        let force = force
            .into_iter()
            .map(|f| if f.is_finite() { f.max(0.) } else { 0. });
        self.stroke = force.collect();
    }
    /// Whether the person rests.
    pub fn set_paused(&mut self, on: bool) {
        self.paused = on;
    }
    /// How much of the goal is done, from 0 to 1.
    #[must_use]
    pub fn done(&self) -> Option<f32> {
        self.goal.map(|goal| (self.distance / goal).min(1.))
    }
    /// Whether a person paused since the last call, or went on.
    pub fn take_paused(&mut self) -> Option<bool> {
        self.change.take()
    }
    card_methods!();

    fn known(&self) -> bool {
        self.card.state().has_value()
    }
    fn is_there(&self) -> bool {
        self.done().is_some_and(|k| k >= 1.)
    }
    fn rows(&self) -> bool {
        self.known() && !self.paused && self.rate > 0. && !self.is_there()
    }
    fn aims(&self) -> [f32; Self::EASES] {
        [self.done().unwrap_or(0.), f32::from(self.rows())]
    }
    fn runs(&self) -> Option<f32> {
        let lives = self.beat.lively && self.card.state().is_live();
        (lives && self.rows()).then_some(33.)
    }
    /// The clock counts strokes, so that a new rate goes on from where the oars are.
    fn pass(&mut self, seconds: f32) {
        self.beat.clock += seconds.min(0.1) * self.rate / 60.;
    }
    fn act(&mut self, act: Act) {
        if pressed(act) == Some(BUTTON) {
            self.paused = !self.paused;
            self.change = Some(self.paused);
        }
    }
    fn clock(time: Duration) -> String {
        let s = time.as_secs();
        if s < 3600 {
            format!("{}:{:02}", s / 60, s % 60)
        } else {
            format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
        }
    }
    fn way(&self) -> String {
        let done = (self.words.distance)(self.distance);
        match self.goal {
            Some(goal) => (self.words.of)(&done, &(self.words.distance)(goal)),
            None => done,
        }
    }
    fn status(&self) -> String {
        match () {
            () if !self.known() => String::new(),
            () if self.is_there() => self.words.stages[1].clone(),
            () if self.paused => self.words.stages[0].clone(),
            () => self.way(),
        }
    }
    fn aloud(&self) -> String {
        if self.is_there() || self.paused {
            self.status()
        } else {
            String::new()
        }
    }
    fn summary(&self) -> String {
        if !self.known() {
            return self.words.name.clone();
        }
        let pace = self
            .pace
            .map(|p| format!("{} {}", Self::clock(p), self.words.pace))
            .unwrap_or_default();
        super::spoken([self.words.name.as_str(), &self.way(), &pace, &self.status()])
    }

    fn arrange(&mut self, r: Rect, ctx: &UiContext<'_>) {
        let has_curve = self.stroke.len() > 1;
        let wants = Wants {
            bar: if has_curve { choice_height(ctx) } else { 0. },
            beside: Some(0.),
            small_button: false,
        };
        self.places = Story::arrange(&mut self.card, r, ctx, wants);
        self.controls.start();
        let on = self.usable() && !self.is_there();
        let place = button_room(&self.places, ctx);
        let name = &self.words.pause[usize::from(self.paused)];
        self.controls.add(BUTTON, place, name, Deed::Press, on);
    }
    fn paint_parts(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>, seen: f32) {
        let t = ctx.theme;
        let picture = self.card.drawn(PICTURE);
        self.card
            .paint_picture(c, picture, None, t, |c, r| self.paint_scene(c, r, t));
        let known = self.known();
        let rests = known && (self.paused || self.is_there());
        let large = self.card.size() == GlanceSize::Large;
        let pace = self.pace.map_or("–".into(), Self::clock);
        let told = Told {
            name: if large {
                self.words.name.clone()
            } else {
                self.words.pace.clone()
            },
            value: if known { pace.clone() } else { "–".into() },
            short: match () {
                () if !known => self.words.name.clone(),
                () if rests => self.status(),
                () => (self.words.distance)(self.distance),
            },
            more: if rests {
                self.status()
            } else {
                (self.words.distance)(self.distance)
            },
            detail: match () {
                () if !known => String::new(),
                () if rests => format!("{}  ·  {}", self.status(), self.way()),
                () => self.way(),
            },
        };
        self.places.paint(c, &self.card, &told, t, seen);
        let mut facts = Vec::new();
        if known {
            let [per, rate, power, time] = &self.words.facts;
            facts.push((pace, per.as_str()));
            facts.push((format!("{:.0}", self.rate), rate.as_str()));
            if let Some(watts) = self.power {
                facts.push((format!("{watts:.0} W"), power.as_str()));
            }
            if let Some(gone) = self.time {
                facts.push((Self::clock(gone), time.as_str()));
            }
        }
        self.places.paint_facts(c, &self.card, &facts, t, seen);
        let own = (&self.card, &self.controls, self.id);
        let icon = if self.paused || self.is_there() {
            IconName::Play
        } else {
            IconName::Pause
        };
        story_button(c, own, icon, None, ctx);
        self.paint_curve(c, t, seen);
    }
    /// The force of the last stroke as a hill, with its peak.
    fn paint_curve(&self, c: &mut Canvas<'_>, t: &Theme, seen: f32) {
        if self.known() {
            let tone = Tones::new(t, &self.card).of(1, [0.66, 0.74], 0.16);
            let most = self.stroke.iter().fold(0_f32, |a, b| a.max(*b));
            let words = &self.words.curve;
            paint_hill(
                c,
                self.places.bar,
                words,
                (&self.stroke, most),
                tone,
                t,
                seen,
            );
        }
    }

    fn paint_scene(&self, c: &mut Canvas<'_>, r: Rect, t: &Theme) {
        let ink = Tones::new(t, &self.card);
        // Before the first stroke the rower is in the middle of one, which reads best.
        let clock = self.beat.clock + 0.16;
        let sky = [
            (0., ink.of(0, [0.78, 0.2], 0.075)),
            (0.3, ink.of(6, [0.86, 0.3], 0.055)),
            (0.56, ink.of(1, [0.9, 0.5], 0.085)),
            (0.58, ink.of(1, [0.84, 0.42], 0.075)),
            (0.72, ink.of(0, [0.72, 0.29], 0.055)),
            (1., ink.of(0, [0.56, 0.18], 0.06)),
        ];
        fade(c, r, 0., &sky);
        let mut f = Field::new(c, r, 100.);
        let half = r.width / f.scale * 0.5;
        // How far the boat has come: it slows down between the strokes.
        let phase = clock.fract();
        let surge = 0.12 * (phase * std::f32::consts::TAU).sin();
        let gone = (clock - surge) * 46.;
        shore(&mut f, half, gone, &ink);
        water(&mut f, half, gone, &ink);
        if !self.known() {
            return;
        }
        let small = is_small(&self.card);
        let size = if small { 1.12 } else { 1. };
        self.boat(&mut f, half, (clock, size), &ink);
        // The course at the lower edge.
        let done = self.now()[0];
        if self.goal.is_some() && !small {
            let (from, wide) = (-half + 7., half * 2. - 14.);
            let white = ink.white();
            f.rect([from, 93., wide, 1.8], 0.9, white.with_alpha(0.35));
            f.rect([from, 93., (wide * done).max(1.8), 1.8], 0.9, white);
            f.dot(from + wide * done, 93.9, 2.2, white);
        }
    }
    fn boat(&self, f: &mut Field<'_, '_>, half: f32, (clock, size): (f32, f32), ink: &Tones<'_>) {
        let pose = Pose::at(clock.fract());
        // Puddles stay where the blades left the water.
        for n in 0..5 {
            let ago = clock.fract() - PULL + n as f32;
            if ago < 0. {
                continue;
            }
            let x = pose_end() * size - ago * 46.;
            let fades = (1. - ago / 4.).max(0.);
            let wide = 4. + 5. * ago;
            let ring = ink.white().with_alpha(0.55 * fades);
            for (y, k) in [(82., 1.), (66.5, 0.6)] {
                let [w, h] = [wide * k, wide * 0.24 * k];
                let oval: Vec<_> = (0..=20)
                    .map(|i| {
                        let turn = i as f32 / 20. * std::f32::consts::TAU;
                        (x + w * turn.cos(), y + h * turn.sin())
                    })
                    .collect();
                if x > -half - 12. {
                    f.ribbon(&oval, [0.5, 0.5], ring);
                }
            }
        }
        let bob = 0.35 * (clock * std::f32::consts::TAU).cos();
        let o = |x: f32, y: f32| (x * size, 71. + (y - 71. + bob) * size);
        let skin = ink.of(1, [0.72, 0.62], 0.075);
        let shirt = ink.of(7, [0.62, 0.6], 0.18);
        let shorts = ink.of(0, [0.3, 0.2], 0.05);
        let hull = ink.of(3, [0.96, 0.88], 0.02);
        let shaft = ink.of(0, [0.24, 0.16], 0.02);
        // The oar on the far side.
        let (pin, hand) = ((-1., 56.5), pose.hand);
        let sweep = (pin.0 - hand.0) * 2.5;
        let far = (pin.0 + sweep * 0.8, if pose.wet { 66.5 } else { 62.4 });
        let blade = ink.of(1, [0.74, 0.7], 0.17);
        f.line(o(hand.0, hand.1), o(far.0, far.1), 0.7 * size, shaft);
        paddle(f, o(far.0, far.1), sweep, pose.wet, size * 0.75, blade);
        // The hull with its mirror image.
        let mut shell = |path: &str, color: Color| {
            f.stamp(path, (0., 71. + bob * size), [0., size], color);
        };
        shell(
            "M-74 2.2C-40 5.6 40 5.6 76 1.6C40 9-40 9-74 2.2Z",
            ink.night().with_alpha(0.22),
        );
        shell(
            "M-76-3.4C-50-4.8-28-5.4-20-5.4H16C30-5.4 56-4.4 80-2.6C50 1.8 24 3.4 0 3.4C-26 3.4-54 1-76-3.4Z",
            hull,
        );
        shell(
            "M-76-3.4C-54 1-26 3.4 0 3.4C24 3.4 50 1.8 80-2.6C50 .2 24 1.4 0 1.4C-26 1.4-54-.6-76-3.4Z",
            ink.of(0, [0.8, 0.64], 0.02),
        );
        shell(
            "M-62-2.6C-40-.8-16 .1 0 .1C20 .1 44-.6 66-2.3L66-1.5C44 .3 20 1.1 0 1.1C-16 1.1-40 .2-62-1.8Z",
            shirt,
        );
        f.poly(
            &[o(-20., 65.8), o(16., 65.8), o(14., 63.8), o(-18., 63.8)],
            shorts,
        );
        // The rower: far limbs, body, near limbs.
        let limb = |f: &mut Field<'_, '_>, points: [(f32, f32); 3], [a, b]: [f32; 2], color| {
            let [p, q, r] = points.map(|p| o(p.0, p.1));
            f.ribbon(&[p, q], [a * size, b * size], color);
            f.ribbon(&[q, r], [b * size, b * 0.8 * size], color);
            f.dot(q.0, q.1, b * 0.5 * size, color);
        };
        let dim = |color: Color| color.mix(ink.night(), 0.25);
        let Pose {
            hip,
            shoulder,
            head,
            ..
        } = pose;
        limb(f, [hip, pose.knee, pose.foot], [4.6, 3.4], dim(skin));
        f.line(
            o(hip.0 - 3.4, 63.4),
            o(hip.0 + 3.4, 63.4),
            1.4 * size,
            shaft,
        );
        let chest = [
            hip,
            (
                hip.0 * 0.5 + shoulder.0 * 0.5 + 0.7,
                hip.1 * 0.5 + shoulder.1 * 0.5,
            ),
            shoulder,
        ]
        .map(|p| o(p.0, p.1));
        f.ribbon(&chest, [5.2 * size, 6.6 * size], shirt);
        f.dot(chest[2].0, chest[2].1, 3.2 * size, shirt);
        f.dot(chest[0].0, chest[0].1, 2.9 * size, shorts);
        let neck = o((shoulder.0 + head.0) * 0.5, (shoulder.1 + head.1) * 0.5);
        f.line(chest[2], neck, 2.4 * size, skin);
        let (hx, hy) = o(head.0, head.1);
        f.dot(hx, hy, 3.3 * size, skin);
        let hair = ink.of(1, [0.34, 0.24], 0.045);
        f.stamp(
            "M-2.4-2.6C-1-4.2 2.2-4.2 3.4-1.8C4.2 .2 3.4 2.4 2 3C2.6 1 1.2-.6-.4-.9C-1.8-1.1-3-1.4-2.4-2.6Z",
            (hx, hy),
            [0., size],
            hair,
        );
        // The near leg with its shorts, the arm, and the oar towards us.
        limb(f, [hip, pose.knee, pose.foot], [5., 3.6], skin);
        let thigh = (
            hip.0 + (pose.knee.0 - hip.0) * 0.55,
            hip.1 + (pose.knee.1 - hip.1) * 0.55,
        );
        f.ribbon(
            &[o(hip.0, hip.1), o(thigh.0, thigh.1)],
            [5.6 * size, 4.9 * size],
            shorts,
        );
        let shoe = o(pose.foot.0 - 0.6, pose.foot.1 - 1.6);
        f.line(
            shoe,
            o(pose.foot.0 + 0.8, pose.foot.1 + 1.6),
            2.2 * size,
            shaft,
        );
        let near = (pin.0 + sweep, if pose.wet { 82. } else { 74.5 });
        f.line(
            o(-6., 65.),
            o(pin.0, pin.1 + 1.6),
            0.8 * size,
            ink.steel(0.4),
        );
        f.line(
            o(4., 65.),
            o(pin.0, pin.1 + 1.6),
            0.8 * size,
            ink.steel(0.4),
        );
        f.line(o(hand.0, hand.1), o(near.0, near.1), 1. * size, shaft);
        let (x, y) = o(pin.0, pin.1 + (near.1 - pin.1) * 0.06);
        f.dot(x, y, 1.1 * size, ink.steel(0.8));
        paddle(f, o(near.0, near.1), sweep, pose.wet, size, blade);
        let upper = [shoulder, pose.elbow, hand];
        limb(f, upper, [3.3, 2.7], skin);
        let sleeve = (
            shoulder.0 + (pose.elbow.0 - shoulder.0) * 0.45,
            shoulder.1 + (pose.elbow.1 - shoulder.1) * 0.45,
        );
        f.line(
            o(shoulder.0, shoulder.1),
            o(sleeve.0, sleeve.1),
            3.9 * size,
            shirt,
        );
        let (x, y) = o(hand.0, hand.1);
        f.dot(x, y, 1.6 * size, skin);
        // The blade throws up a little water.
        if pose.wet {
            let k = pose.pull;
            for i in 0..5_u32 {
                let up = (k * std::f32::consts::PI).sin() * (2. + 3. * chance(i, 3));
                let (x, y) = o(near.0 + 3. - 2.2 * i as f32, 80. - up);
                f.dot(x, y, 0.5 + 0.4 * chance(i, 4), ink.white().with_alpha(0.8));
            }
        }
    }
}

/// Where everything of the rower is at one moment of the stroke. They look to the left, and the
/// boat goes to the right.
#[derive(Clone, Copy, Debug)]
struct Pose {
    hip: (f32, f32),
    knee: (f32, f32),
    foot: (f32, f32),
    shoulder: (f32, f32),
    elbow: (f32, f32),
    hand: (f32, f32),
    head: (f32, f32),
    /// The blade is in the water, and how far the pull is.
    wet: bool,
    pull: f32,
}
impl Pose {
    /// Legs, back and arms do their work one after the other, and go back the other way round.
    fn at(phase: f32) -> Self {
        let ramp = |k: f32, from: f32, to: f32| smooth(((k - from) / (to - from)).clamp(0., 1.));
        let wet = phase < PULL;
        let (legs, back, arms, pull) = if wet {
            let k = phase / PULL;
            (ramp(k, 0., 0.68), ramp(k, 0.25, 0.85), ramp(k, 0.55, 1.), k)
        } else {
            let k = (phase - PULL) / (1. - PULL);
            let back = |from, to| 1. - ramp(k, from, to);
            (back(0.28, 1.), back(0.1, 0.45), back(0., 0.24), 1.)
        };
        let foot = (-15.5, 60.5);
        let hip = (-3.4 + 9.6 * legs, 60.6);
        let lean = -0.46 + 0.8 * back;
        let shoulder = (hip.0 + 14.5 * lean.sin(), hip.1 - 14.5 * lean.cos());
        let head = (
            shoulder.0 + 6.2 * (lean * 0.55).sin() - 0.9,
            shoulder.1 - 6.2 * (lean * 0.4).cos(),
        );
        // The hands go level, a little lower on their way back.
        let level = if wet { 54.4 } else { 55.8 };
        const ARM: f32 = 7.;
        let drop = level - shoulder.1;
        let long = ((ARM * 2. - 0.3).powi(2) - drop * drop).max(1.).sqrt();
        let hand = (shoulder.0 - long + (long - 3.2) * arms, level);
        Self {
            hip,
            knee: joint(hip, foot, 11.2, -1.),
            foot,
            shoulder,
            elbow: joint(shoulder, hand, ARM, -1.),
            hand,
            head,
            wet,
            pull,
        }
    }
}
/// Where the near blade leaves the water.
fn pose_end() -> f32 {
    -1. + (-1. - Pose::at(PULL * 0.999).hand.0) * 2.5
}
/// The joint between two bones of the same length. `side` says to which side it bends.
fn joint(a: (f32, f32), b: (f32, f32), bone: f32, side: f32) -> (f32, f32) {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let far = dx.hypot(dy).max(0.01);
    let out = (bone * bone - far * far * 0.25).max(0.).sqrt() * side;
    (
        (a.0 + b.0) * 0.5 + dy / far * out,
        (a.1 + b.1) * 0.5 - dx / far * out,
    )
}
/// The blade of an oar: upright in the water, flat above it.
fn paddle(
    f: &mut Field<'_, '_>,
    (x, y): (f32, f32),
    sweep: f32,
    wet: bool,
    size: f32,
    color: Color,
) {
    let to = if sweep < 0. { -1. } else { 1. };
    let high = if wet { 2.6 } else { 0.8 };
    let (a, b) = (-1.5 * size * to, 6.5 * size * to);
    let h = high * size;
    f.poly(
        &[
            (x + a, y - h * 0.4),
            (x + b * 0.4, y - h),
            (x + b, y - h * 0.9),
            (x + b, y + h * 0.9),
            (x + b * 0.4, y + h),
            (x + a, y + h * 0.4),
        ],
        color,
    );
}
/// The sun, hills and the wood along the shore, which go by slowly.
fn shore(f: &mut Field<'_, '_>, half: f32, gone: f32, ink: &Tones<'_>) {
    let sun = ink.of(3, [0.97, 0.88], 0.1);
    let o = (half * 0.46, 45.);
    f.light(o, [58., 40.], sun, if ink.dark { 0.55 } else { 0.9 });
    f.dot(o.0, o.1, 7.5, sun);
    for (row, (base, high, each, slow)) in [(58., 21., 34., 0.03), (58., 12., 22., 0.09)]
        .into_iter()
        .enumerate()
    {
        let color = if row == 0 {
            ink.of(6, [0.72, 0.34], 0.055)
        } else {
            ink.of(0, [0.58, 0.26], 0.06)
        };
        let shift = gone * slow;
        let first = ((shift - half) / each).floor() as i32 - 1;
        let top = |i: i32| base - high * (0.3 + 0.7 * chance((i + 4096) as u32, 70 + row as u32));
        let mut points = vec![(-half - 1., base + 1.)];
        for i in first..first + (half * 2. / each) as i32 + 4 {
            for n in 0..6 {
                let k = n as f32 / 6.;
                let y = top(i) + (top(i + 1) - top(i)) * smooth(k);
                points.push(((i as f32 + k) * each - shift, y));
            }
        }
        points.push((half + 60., base + 1.));
        f.poly(&points, color);
    }
    // Trees at the water.
    let each = 6.5;
    let shift = gone * 0.2;
    let first = ((shift - half) / each).floor() as i32 - 1;
    for i in first..first + (half * 2. / each) as i32 + 3 {
        let n = (i + 4096) as u32;
        if chance(n / 5, 75) > 0.72 {
            continue;
        }
        let x = (i as f32 + 0.6 * chance(n, 76)) * each - shift;
        let size = 2.6 + 2.8 * chance(n, 77);
        let green = ink
            .of(5, [0.44, 0.22], 0.055)
            .mix(ink.night(), 0.1 * chance(n, 78));
        f.dot(x, 58.4 - size * 0.7, size, green);
        f.dot(x + size * 0.7, 58.6 - size * 0.4, size * 0.7, green);
    }
    f.rect(
        [-half, 57.6, half * 2., 1.1],
        0.,
        ink.of(1, [0.5, 0.24], 0.04),
    );
}
/// The way of the sun on the water, and waves that come closer.
fn water(f: &mut Field<'_, '_>, half: f32, gone: f32, ink: &Tones<'_>) {
    let sun = ink.of(3, [0.96, 0.8], 0.1);
    for i in 0..11_u32 {
        let k = i as f32 / 10.;
        let y = 60. + 36. * k * k;
        let wide = 7. + 11. * k + 5. * (gone * 0.11 + i as f32 * 2.1).sin();
        let x = half * 0.46 + 2.4 * (gone * 0.07 + i as f32 * 1.3).sin();
        let high = 0.7 + 1.1 * k;
        f.rect(
            [x - wide * 0.5, y, wide, high],
            1.,
            sun.with_alpha(0.62 - 0.3 * k),
        );
    }
    let foam = ink.white();
    for i in 0..26_u32 {
        let k = chance(i, 80);
        let y = 60. + 38. * k;
        let speed = 0.35 + 0.9 * k;
        let wide = half * 2. + 40.;
        let x = (chance(i, 81) * wide - gone * speed).rem_euclid(wide) - half - 20.;
        let long = 5. + 11. * k;
        f.rect(
            [x, y, long, 0.4 + 0.35 * k],
            0.4,
            foam.with_alpha(0.12 + 0.2 * k),
        );
    }
    // Buoys of the next lane.
    let each = 26.;
    let shift = gone * 0.55;
    let first = ((shift - half) / each).floor() as i32 - 1;
    for i in first..first + (half * 2. / each) as i32 + 3 {
        let x = i as f32 * each - shift;
        f.rect([x - 2., 63.4, 4., 0.7], 0.3, ink.night().with_alpha(0.2));
        f.dot(x, 62.6, 1.1, ink.of(1, [0.72, 0.66], 0.17));
    }
}
live_card!(RowingCard);
