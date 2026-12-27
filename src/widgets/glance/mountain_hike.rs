//! A walk in the mountains: the ridge is the way, and a person can look ahead along it.
use super::home_parts::{
    Act, Controls, Deed, PICTURE, Story, Told, Wants, card_access, card_methods, smooth, tick,
    word_button,
};
use super::live_parts::{
    Beat, Field, Tones, eases, is_small, live_card, paint_news, part, title_button,
};
use super::time_parts::{chance, fade, length};
use super::{GlanceCard, GlanceSize, GlanceState};
use crate::widgets::fields::{Trace, Way, draw_way};
use crate::{AccessAction, prelude::*};
use std::time::Duration;

const LOOK: usize = 10;
const BACK: usize = 11;
/// So many parts has the ridge of the picture.
const PARTS: usize = 96;

/// What stands at a stop of a [`MountainHike`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum HikeKind {
    /// The top.
    #[default]
    Summit,
    /// A house with a roof and food.
    Hut,
    /// A place for the tent.
    Camp,
    /// A spring or a lake.
    Water,
}

/// A place on the way of a [`MountainHike`].
#[derive(Clone, Debug, PartialEq)]
pub struct HikeStop {
    kind: HikeKind,
    name: String,
    at: f32,
}
impl HikeStop {
    /// What it is, its name, and how many kilometers it is from the start.
    pub fn new(kind: HikeKind, name: impl Into<String>, kilometers: f32) -> Self {
        Self {
            kind,
            name: name.into(),
            at: if kilometers.is_finite() {
                kilometers.max(0.)
            } else {
                0.
            },
        }
    }
}

/// The words of a [`MountainHike`].
#[derive(Clone, Debug)]
pub struct HikeWords {
    /// Below the facts: the meters that go up, the distance that is left, the height, and the
    /// distance to a place that was passed.
    pub facts: [String; 4],
    /// The place on the way that a person looks at.
    pub look: String,
    /// The button that leads back to where the person is.
    pub back: String,
    /// When the way is done.
    pub done: String,
    /// Before the name of the next stop: "Next:".
    pub next: String,
    /// A distance from kilometers.
    pub distance: fn(f32) -> String,
    /// A height from meters.
    pub height: fn(f32) -> String,
}
impl Default for HikeWords {
    fn default() -> Self {
        Self {
            facts: ["To climb", "To go", "Height", "Behind you"].map(Into::into),
            look: "Look along the way".into(),
            back: "Back".into(),
            done: "You are there".into(),
            next: "Next:".into(),
            distance: |km| {
                if km < 1. {
                    format!("{:.0} m", (km * 100.).round() * 10.)
                } else {
                    format!("{km:.1} km")
                }
            },
            height: |m| format!("{m:.0} m"),
        }
    }
}

/// A walk in the mountains with its real heights, the huts and the summit, and how long it is
/// still. In the large layout a person drags along the ridge to look at what comes.
///
/// The time comes from the distance and the climb by the usual rule for hikers. Correct it with
/// [`with_pace`](Self::with_pace) once your app knows how fast the person is.
///
/// ```
/// use rusty_gui::{HikeKind, HikeStop, MountainHike};
/// let mut hike = MountainHike::new(
///     "Eagle ridge",
///     [(0., 1120.), (3.2, 1640.), (6.8, 2310.), (9.5, 1480.)],
/// )
/// .with_stops([HikeStop::new(HikeKind::Summit, "Eagle peak", 6.8)])
/// .with_snow(2100.);
///
/// hike.set_walked(3.2);
/// assert_eq!(hike.height().round(), 1640.);
/// assert_eq!(hike.climb_left().round(), 670.);
/// assert!(hike.time_left().as_secs() > 2 * 3600);
/// ```
#[derive(Debug)]
pub struct MountainHike {
    id: WidgetId,
    card: GlanceCard,
    controls: Controls,
    beat: Beat,
    /// The part of the way that is walked, that a person looks at, and how much they look.
    ease: [Animated<f32>; Self::EASES],
    name: String,
    /// Kilometers from the start and meters above the sea.
    heights: Vec<[f32; 2]>,
    stops: Vec<HikeStop>,
    walked: f32,
    walking: bool,
    snow: Option<f32>,
    trees: Option<f32>,
    pace: f32,
    warning: String,
    /// The part of the way that a person looks at.
    looked: Option<f32>,
    trace: Trace,
    words: HikeWords,
    places: Story,
}
impl MountainHike {
    const EASES: usize = 3;
    /// A name, and the heights along the way: kilometers from the start and meters above the sea.
    pub fn new(name: impl Into<String>, heights: impl IntoIterator<Item = (f32, f32)>) -> Self {
        let mut all: Vec<[f32; 2]> = Vec::new();
        for (km, m) in heights {
            let on = km.is_finite() && m.is_finite() && all.last().is_none_or(|l| km > l[0]);
            if on {
                all.push([km, m]);
            }
        }
        Self {
            id: WidgetId::next(),
            card: GlanceCard::new(),
            controls: Controls::default(),
            beat: Beat::default(),
            ease: eases(),
            name: name.into(),
            heights: all,
            stops: Vec::new(),
            walked: 0.,
            walking: true,
            snow: None,
            trees: None,
            pace: 1.,
            warning: String::new(),
            looked: None,
            trace: Trace::default(),
            words: HikeWords::default(),
            places: Story::default(),
        }
    }
    /// Huts, springs and the summit.
    #[must_use]
    pub fn with_stops(mut self, stops: impl IntoIterator<Item = HikeStop>) -> Self {
        self.stops = stops.into_iter().collect();
        self.stops.sort_by(|a, b| a.at.total_cmp(&b.at));
        self
    }
    /// The kilometers that are walked.
    #[must_use]
    pub fn with_walked(mut self, kilometers: f32) -> Self {
        self.set_walked(kilometers);
        self
    }
    /// Whether the person walks at the moment, or rests.
    #[must_use]
    pub fn with_walking(mut self, on: bool) -> Self {
        self.walking = on;
        self
    }
    /// From which height on there is snow, in meters.
    #[must_use]
    pub fn with_snow(mut self, meters: f32) -> Self {
        self.snow = meters.is_finite().then_some(meters);
        self
    }
    /// Up to which height trees grow, in meters. Otherwise they stand in the lower half.
    #[must_use]
    pub fn with_trees(mut self, meters: f32) -> Self {
        self.trees = meters.is_finite().then_some(meters);
        self
    }
    /// How fast this person is: 1 is usual, 1.2 a fifth faster.
    #[must_use]
    pub fn with_pace(mut self, pace: f32) -> Self {
        self.pace = if pace.is_finite() {
            pace.clamp(0.2, 5.)
        } else {
            1.
        };
        self
    }
    /// What to beware of, in your words: "Storm from 3 PM". A dark cloud comes up with it.
    #[must_use]
    pub fn with_warning(mut self, words: impl Into<String>) -> Self {
        self.set_warning(words);
        self
    }
    /// Your own words.
    #[must_use]
    pub fn with_words(mut self, words: HikeWords) -> Self {
        self.words = words;
        self
    }
    /// The kilometers that are walked.
    pub fn set_walked(&mut self, kilometers: f32) {
        self.walked = if kilometers.is_finite() {
            kilometers.max(0.)
        } else {
            0.
        };
    }
    /// Whether the person walks at the moment, or rests.
    pub fn set_walking(&mut self, on: bool) {
        self.walking = on;
    }
    /// What to beware of. Nothing takes the warning away.
    pub fn set_warning(&mut self, words: impl Into<String>) {
        self.warning = words.into();
    }
    /// The height where the person is, in meters.
    #[must_use]
    pub fn height(&self) -> f32 {
        self.height_at(self.walk())
    }
    /// The kilometers that are left.
    #[must_use]
    pub fn distance_left(&self) -> f32 {
        self.long() * (1. - self.walk())
    }
    /// The meters that still go up.
    #[must_use]
    pub fn climb_left(&self) -> f32 {
        self.climb(self.walk(), 1.)[0]
    }
    /// How long the rest of the way takes.
    #[must_use]
    pub fn time_left(&self) -> Duration {
        self.time(self.walk(), 1.)
    }
    /// The kilometer that a person looks at while they go along the ridge.
    #[must_use]
    pub fn looked_at(&self) -> Option<f32> {
        self.looked.map(|k| self.km(k))
    }
    /// Looks at a kilometer of the way, as a person does, or back at where they are.
    pub fn set_looked_at(&mut self, kilometers: Option<f32>) {
        self.looked = kilometers
            .filter(|km| km.is_finite())
            .map(|km| self.part_of(km));
    }
    card_methods!();

    fn start(&self) -> f32 {
        self.heights.first().map_or(0., |h| h[0])
    }
    fn long(&self) -> f32 {
        self.heights
            .last()
            .map_or(0., |h| h[0] - self.start())
            .max(0.001)
    }
    fn km(&self, k: f32) -> f32 {
        self.start() + self.long() * k
    }
    fn part_of(&self, km: f32) -> f32 {
        part((km - self.start()) / self.long())
    }
    fn walk(&self) -> f32 {
        self.part_of(self.walked)
    }
    fn height_at(&self, k: f32) -> f32 {
        let km = self.km(k);
        let after = self.heights.iter().position(|h| h[0] >= km);
        match after {
            Some(0) => self.heights[0][1],
            Some(i) => {
                let (a, b) = (self.heights[i - 1], self.heights[i]);
                a[1] + (b[1] - a[1]) * (km - a[0]) / (b[0] - a[0])
            }
            None => self.heights.last().map_or(0., |h| h[1]),
        }
    }
    /// The meters up and down between two places.
    fn climb(&self, from: f32, to: f32) -> [f32; 2] {
        let (a, b) = (self.km(from), self.km(to));
        let inside = self.heights.iter().filter(|h| h[0] > a && h[0] < b);
        let mut last = self.height_at(from);
        let mut sum = [0.; 2];
        for m in inside.map(|h| h[1]).chain([self.height_at(to)]) {
            sum[usize::from(m < last)] += (m - last).abs();
            last = m;
        }
        sum
    }
    /// Four kilometers, 300 meters up or 500 down take an hour each. The shorter of the two
    /// counts half.
    fn time(&self, from: f32, to: f32) -> Duration {
        let [up, down] = self.climb(from, to);
        let flat = self.long() * (to - from).max(0.) / 4.;
        let steep = up / 300. + down / 500.;
        let hours = flat.max(steep) + flat.min(steep) * 0.5;
        // To five minutes. More would be a promise.
        let minutes = (hours / self.pace * 12.).ceil() * 5.;
        Duration::from_secs(minutes as u64 * 60)
    }
    fn known(&self) -> bool {
        self.card.state().has_value() && self.heights.len() > 1
    }
    fn is_there(&self) -> bool {
        self.walk() >= 0.999
    }
    fn next_stop(&self, k: f32) -> Option<&HikeStop> {
        self.stops.iter().find(|s| self.part_of(s.at) > k + 0.005)
    }
    /// The stop that a person looks at.
    fn near(&self, k: f32) -> Option<&HikeStop> {
        let away = |s: &&HikeStop| (self.part_of(s.at) - k).abs();
        let stop = self.stops.iter().min_by(|a, b| away(a).total_cmp(&away(b)));
        stop.filter(|s| away(s) < 0.02)
    }
    fn aims(&self) -> [f32; Self::EASES] {
        let walk = self.walk();
        let look = f32::from(self.looked.is_some());
        [walk, self.looked.unwrap_or(walk), look]
    }
    fn runs(&self) -> Option<f32> {
        let lives = self.beat.lively && self.card.state().is_live() && self.known();
        (lives && self.walking && !self.is_there()).then_some(33.)
    }
    fn pass(&mut self, seconds: f32) {
        self.beat.clock += seconds.min(0.1);
    }
    fn act(&mut self, act: Act) {
        let walk = self.walk();
        let at = self.looked.unwrap_or(walk);
        let step = 0.5 / self.long();
        self.looked = match act {
            Act::Drag(_, pos) => {
                let way = self.way(self.places.place(PICTURE));
                Some(self.trace.go(&way, pos, at, f32::INFINITY))
            }
            Act::Drop(_) => self.looked,
            Act::Undo(_) | Act::Press(_) => None,
            Act::Step(_, by) => Some(part(at + by as f32 * step)),
            Act::End(_, last) => Some(f32::from(last)),
            Act::Set(_, km) => Some(self.part_of(km as f32)),
        };
        if !matches!(act, Act::Drag(..)) {
            self.trace.end();
            // Back at the person it goes on with them.
            if self.looked.is_some_and(|k| (k - walk).abs() < 0.006) {
                self.looked = None;
            }
        }
    }
    fn time_words(&self, from: f32, to: f32) -> String {
        length(self.time(from, to))
    }
    fn aloud(&self) -> String {
        match () {
            () if !self.warning.is_empty() => self.warning.clone(),
            () if self.known() && self.is_there() => self.words.done.clone(),
            () => String::new(),
        }
    }
    fn summary(&self) -> String {
        if !self.known() {
            return self.name.clone();
        }
        let walk = self.walk();
        let next = self
            .next_stop(walk)
            .map(|s| format!("{} {}", self.words.next, s.name));
        let left = if self.is_there() {
            self.words.done.clone()
        } else {
            format!(
                "{} {}, {}",
                self.words.facts[1],
                (self.words.distance)(self.distance_left()),
                self.time_words(walk, 1.)
            )
        };
        super::spoken([
            self.name.as_str(),
            &left,
            &(self.words.height)(self.height()),
            next.as_deref().unwrap_or_default(),
            &self.warning,
        ])
    }

    /// The ridge in steps of the picture, `half` wide to each side.
    fn ridge(&self, half: f32) -> Vec<(f32, f32)> {
        let mut line: Vec<f32> = (0..=PARTS)
            .map(|i| self.level(self.height_at(i as f32 / PARTS as f32)))
            .collect();
        // Heights that were measured at a few places only have corners a mountain has not.
        for _ in 0..2 {
            for i in 1..PARTS {
                line[i] = (line[i - 1] + line[i] * 2. + line[i + 1]) * 0.25;
            }
        }
        let wide = half * 0.86;
        let x = |i: usize| -wide + wide * 2. * i as f32 / PARTS as f32;
        line.iter().enumerate().map(|(i, y)| (x(i), *y)).collect()
    }
    /// How high something is in the picture.
    fn level(&self, meters: f32) -> f32 {
        let all = || self.heights.iter().map(|h| h[1]);
        let (low, high) = (
            all().fold(f32::INFINITY, f32::min),
            all().fold(f32::NEG_INFINITY, f32::max),
        );
        // A walk in the plain does not become a mountain.
        let range = (high - low).max(500.);
        74. - 45. * (meters - low) / range
    }
    /// The same line where it is on the screen.
    fn way(&self, r: Rect) -> Way {
        if r.is_empty() {
            return Way::default();
        }
        let scale = r.height / 100.;
        let line = self.ridge(r.width * 0.5 / scale);
        // The parts of the way are as wide as each other, whatever climbs: so `k` is the distance.
        Way::level(
            line.into_iter()
                .map(|(x, y)| Point::new(r.center().x + x * scale, r.y + y * scale)),
        )
    }

    fn arrange(&mut self, r: Rect, ctx: &UiContext<'_>) {
        let wants = Wants::default();
        self.places = Story::arrange(&mut self.card, r, ctx, wants);
        self.controls.start();
        if self.card.size() != GlanceSize::Large || !self.known() {
            return;
        }
        let k = self.looked.unwrap_or(self.walk());
        let picture = self.places.place(PICTURE);
        let o = self.way(picture).at(k);
        // Only the thumb takes hold, so that a finger on the picture still moves the page.
        let grip = ctx.control_height().max(ctx.theme.spacing.s8) * 0.5;
        // At the edge it moves inwards, so that it keeps its size.
        let within = |at: f32, low: f32, high: f32| (at - grip).min(high - grip * 2.).max(low);
        let place = Rect::new(
            within(o.x, picture.x, picture.right()),
            within(o.y, picture.y, picture.bottom()),
            grip * 2.,
            grip * 2.,
        );
        let range = [self.km(k), self.km(0.), self.km(1.), 0.5].map(f64::from);
        let said = super::spoken([
            self.near(k).map_or("", |s| s.name.as_str()),
            &(self.words.distance)(self.km(k)),
            &(self.words.height)(self.height_at(k)),
        ]);
        let deed = Deed::Turn(range, said);
        self.controls.add(LOOK, place, &self.words.look, deed, true);
        if self.looked.is_some() {
            let place = title_button(&self.places, &self.words.back, ctx.theme);
            let more = ((ctx.control_height() - place.height) * 0.5).max(0.);
            let place = place.inflate(more);
            self.controls
                .add(BACK, place, &self.words.back, Deed::Press, true);
        }
    }
    fn paint_parts(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>, seen: f32) {
        let t = ctx.theme;
        let picture = self.card.drawn(PICTURE);
        self.card.paint_picture(c, picture, None, t, |c, r| {
            self.paint_scene(c, r, ctx, seen)
        });
        let known = self.known();
        let (walk, there) = (self.walk(), known && self.is_there());
        let next = self.next_stop(walk);
        let news = match (next, there) {
            _ if !known => String::new(),
            _ if !self.warning.is_empty() => self.warning.clone(),
            (_, true) => self.words.done.clone(),
            (Some(stop), _) => format!(
                "{} {}  ·  {}",
                self.words.next,
                stop.name,
                self.time_words(walk, self.part_of(stop.at))
            ),
            (None, _) => self.time_words(walk, 1.),
        };
        let left = (self.words.distance)(self.distance_left());
        let mut told = Told {
            name: self.name.clone(),
            value: match () {
                () if !known => "–".into(),
                () if there => (self.words.distance)(self.long()),
                () => self.time_words(walk, 1.),
            },
            short: match () {
                () if !known => self.name.clone(),
                () if there => self.words.done.clone(),
                () if !self.warning.is_empty() => self.warning.clone(),
                () => left.clone(),
            },
            more: match () {
                () if there => self.words.done.clone(),
                () if !self.warning.is_empty() => String::new(),
                () => left,
            },
            detail: news,
        };
        let [climb, go, height, behind] = &self.words.facts;
        let to = self.looked.unwrap_or(1.);
        let mut facts = Vec::new();
        if known {
            let away = (self.words.distance)(self.long() * (to - walk).abs());
            let level = (self.words.height)(self.height_at(self.looked.unwrap_or(walk)));
            if to < walk {
                facts.push((away, behind.as_str()));
            } else {
                let up = (self.words.height)(self.climb(walk, to)[0]);
                facts.push((up, climb.as_str()));
                facts.push((away, go.as_str()));
            }
            facts.push((level, height.as_str()));
        }
        if let Some(k) = self
            .looked
            .filter(|_| self.card.size() == GlanceSize::Large)
        {
            let place = (self.words.distance)(self.km(k));
            let stop = self.near(k);
            told.name = stop.map_or_else(|| place.clone(), |s| s.name.clone());
            let time = (k > walk).then(|| self.time_words(walk, k));
            let place = stop.map(|_| place);
            let said: Vec<_> = time.into_iter().chain(place).collect();
            told.detail = said.join("  ·  ");
        }
        let news = (&mut told, self.warning.as_str());
        paint_news(c, &self.card, &self.places, news, t, seen);
        self.places.paint_facts(c, &self.card, &facts, t, seen);
        if self.controls.has(BACK) {
            let look = self.controls.look(self.id, BACK, ctx);
            let place = title_button(&self.places, &self.words.back, t);
            let words = (None, self.words.back.as_str());
            word_button(c, place, words, (look, None), true, t, seen);
        }
    }

    fn paint_scene(&self, c: &mut Canvas<'_>, r: Rect, ctx: &UiContext<'_>, seen: f32) {
        let t = ctx.theme;
        let ink = Tones::new(t, &self.card);
        let storm = !self.warning.is_empty() && self.known();
        let gray = |color: Color| {
            if storm {
                color.mix(ink.steel(0.35), 0.45)
            } else {
                color
            }
        };
        let sky = [
            (0., gray(ink.of(0, [0.74, 0.18], 0.085))),
            (0.5, gray(ink.of(0, [0.9, 0.3], 0.045))),
            (1., gray(ink.of(1, [0.94, 0.42], 0.035))),
        ];
        fade(c, r, 0., &sky);
        let mut f = Field::new(c, r, 100.);
        let half = r.width / f.scale * 0.5;
        heaven(&mut f, half, self.beat.clock, storm, &ink);
        ranges(&mut f, half, &ink);
        if self.heights.len() < 2 {
            return;
        }
        let ridge = self.ridge(half);
        self.mountain(&mut f, &ridge, half, &ink);
        if !self.known() {
            return;
        }
        // The way itself, as wide as it can be seen in every size.
        let way = self.way(r);
        let [walk, look, looks] = self.now();
        let (thin, thick) = (t.spacing.s0_5, t.spacing.s1);
        let tone = ink.of(7, [0.64, 0.68], 0.19);
        let edge = ink.night().with_alpha(0.5);
        draw_way(f.c, &way.between(0., 1.), thick, edge);
        draw_way(f.c, &way.between(walk, 1.), thin, ink.white());
        draw_way(f.c, &way.between(0., walk), thick, tone);
        let up = |k: f32| {
            let i = (k * PARTS as f32).round() as usize;
            ridge[i.min(PARTS)]
        };
        let small = is_small(&self.card);
        for stop in &self.stops {
            let (x, y) = up(self.part_of(stop.at));
            place(&mut f, (x, y), stop.kind, small, &ink);
        }
        let at = up(walk);
        let steps = if self.is_there() || !self.walking {
            None
        } else {
            Some(self.beat.clock)
        };
        walker(&mut f, at, steps, if small { 1.25 } else { 1. }, &ink);
        // What a person takes hold of.
        if !self.controls.has(LOOK) {
            return;
        }
        let o = way.at(look);
        let state = self.controls.look(self.id, LOOK, ctx);
        let radius = t.spacing.s2 + if state.press { 1. } else { 0. };
        if looks > 0.01 {
            let line = Rect::new(o.x - 0.75, r.y, 1.5, o.y - r.y);
            f.c.fill_rect(line, ink.white().with_alpha(0.6 * looks * seen));
        }
        let round = CornerRadii::all(radius);
        let knob = Rect::new(o.x - radius, o.y - radius, radius * 2., radius * 2.);
        f.c.draw_elevation_shadow(knob, round, 1, t.mode);
        f.c.fill_rounded_rect(knob, round, ink.white().with_alpha(seen));
        f.c.fill_circle(o, radius * 0.5, tone.with_alpha(seen));
        if state.hover {
            f.c.stroke_rounded_rect(knob, round, t.border_width(), ink.night());
        }
        if state.focus {
            let (width, gap) = (t.focus_width, t.focus_offset);
            f.c.draw_focus_ring(knob, round, width, gap, t.palette.focus);
        }
    }
    /// Rock with snow above and trees below.
    fn mountain(&self, f: &mut Field<'_, '_>, ridge: &[(f32, f32)], half: f32, ink: &Tones<'_>) {
        let (Some(first), Some(last)) = (ridge.first(), ridge.last()) else {
            return;
        };
        let mut line = vec![(-half - 1., first.1 + 5.)];
        line.extend(ridge);
        line.push((half + 1., last.1 + 5.));
        let body = |f: &mut Field<'_, '_>, top: &dyn Fn(usize, f32) -> f32, color: Color| {
            let mut all: Vec<_> = line
                .iter()
                .enumerate()
                .map(|(i, p)| (p.0, top(i, p.1).max(p.1)))
                .collect();
            all.extend([(half + 1., 101.), (-half - 1., 101.)]);
            f.poly(&all, color);
        };
        let rock = ink.of(0, [0.72, 0.42], 0.025);
        body(f, &|_, y| y, rock);
        // The side away from the sun, from each top down to the next dip.
        let shade = ink.of(0, [0.58, 0.31], 0.035);
        let end = line.len() - 1;
        let mut tops = Vec::new();
        for i in 2..end - 1 {
            let near = line[i.saturating_sub(7)..=(i + 7).min(end)].iter();
            let is_top = near.clone().all(|p| p.1 >= line[i].1)
                && near.map(|p| p.1).fold(0., f32::max) - line[i].1 > 2.5;
            if is_top && tops.last().is_none_or(|l| i - l > 6) {
                tops.push(i);
            }
        }
        for &top in &tops {
            let mut low = top + 1;
            while low < end && line[low + 1].1 >= line[low].1 {
                low += 1;
            }
            let mut side: Vec<_> = line[top..=low].to_vec();
            let (x, y) = line[top];
            let deep = (line[low].1 - y).max(12.) + 24.;
            side.push((line[low].0, y + deep));
            for n in (1..9).rev() {
                let k = n as f32 / 9.;
                let turn = if n % 2 == 0 { -1. } else { 1. };
                let away = 3. + 2.5 * chance(n, top as u32);
                side.push((x + turn * away * k.sqrt() + 7. * k, y + deep * k));
            }
            f.poly(&side, shade);
        }
        // Snow ends in tongues.
        if let Some(snow) = self.snow {
            let from = self.level(snow);
            let white = ink.of(0, [0.985, 0.88], 0.008);
            let blue = ink.of(0, [0.88, 0.68], 0.035);
            let lit = |i: usize| {
                let top = tops.iter().rev().find(|t| **t <= i);
                top.is_none_or(|t| (*t..i).any(|n| line[n + 1].1 < line[n].1 - 0.05))
            };
            for i in 0..end {
                let (a, b) = (line[i], line[i + 1]);
                let edge = |i: usize| {
                    let tongue = 5. * chance(i as u32 / 2, 31) + if i % 4 < 2 { 0. } else { 3. };
                    from + tongue - 2.
                };
                let (low_a, low_b) = (edge(i).max(a.1), edge(i + 1).max(b.1));
                if low_a <= a.1 && low_b <= b.1 {
                    continue;
                }
                let color = if lit(i) { white } else { blue };
                // A little wider, so that no line stays between two pieces.
                let x = b.0 + 0.2;
                f.poly(&[a, (x, b.1), (x, low_b), (a.0, low_a)], color);
            }
        }
        // Meadows and woods.
        let from = self.trees.map_or(56., |m| self.level(m));
        let wave = |i: usize| (i as f32 * 0.42).sin() * 2.4 + (i as f32 * 0.17).cos() * 2.;
        let meadow = ink.of(5, [0.74, 0.34], 0.075);
        body(f, &|i, _| from + wave(i), meadow);
        body(
            f,
            &|i, _| from + 14. + wave(i + 9),
            ink.of(5, [0.67, 0.29], 0.08),
        );
        let count = (half * 2. / 4.6) as u32;
        for row in 0..5_u32 {
            for n in 0..count {
                let luck = chance(n, 40 + row);
                let x = -half + (n as f32 + luck) * 4.6;
                let i = line.partition_point(|p| p.0 < x).min(end);
                let base = line[i].1.max(from) + 7. + 8.5 * row as f32 + 3. * luck;
                // Clearings.
                let open = chance(n / 4, 50 + row) > 0.66;
                if open || base > 104. {
                    continue;
                }
                let k = row as f32 / 4.;
                let green = ink
                    .of(5, [0.56, 0.27], 0.08)
                    .mix(ink.night(), 0.08 + 0.3 * k * luck);
                let (wide, high) = (1.5 + 0.9 * k, 5.6 + 3.4 * k);
                let top = base - high * (0.85 + 0.3 * luck);
                f.poly(&[(x - wide, base), (x, top), (x + wide, base)], green);
                f.poly(
                    &[
                        (x - wide * 0.8, base - high * 0.34),
                        (x, top),
                        (x + wide * 0.8, base - high * 0.34),
                    ],
                    green.mix(meadow, 0.18),
                );
            }
        }
    }
}

/// The sun or stars, and clouds that go by.
fn heaven(f: &mut Field<'_, '_>, half: f32, clock: f32, storm: bool, ink: &Tones<'_>) {
    if ink.dark {
        for i in 0..46_u32 {
            let (x, y) = (chance(i, 1) * 2. - 1., chance(i, 2));
            let star = ink.white().with_alpha(0.25 + 0.6 * chance(i, 3));
            f.dot(x * half, y * 46., 0.25 + 0.3 * chance(i, 4), star);
        }
    }
    let sun = ink.of(3, [0.96, 0.93], if ink.dark { 0.03 } else { 0.1 });
    let o = (-half * 0.62, 17.);
    f.light(o, [44., 34.], sun, if ink.dark { 0.3 } else { 0.85 });
    if !storm {
        f.dot(o.0, o.1, 5., sun);
        if ink.dark {
            f.dot(o.0 + 2.4, o.1 - 1.2, 4.3, ink.of(0, [0.2, 0.22], 0.06));
        }
    }
    let mut cloud = |x: f32, y: f32, size: f32, color: Color| {
        for (dx, dy, r) in [
            (-9., 1., 4.),
            (-3.6, -1.6, 5.6),
            (3., -0.6, 5.),
            (9., 1.4, 3.6),
        ] {
            f.dot(x + dx * size, y + dy * size, r * size, color);
        }
        let [w, h] = [22. * size, 5. * size];
        f.rect([x - w * 0.5, y + 0.4 * size, w, h], 9., color);
    };
    if storm {
        let (dark, darker) = (ink.steel(0.3), ink.steel(0.05));
        cloud(half * 0.18, 9., 1.3, dark);
        cloud(half * 0.82, 10., 1.7, dark);
        cloud(half * 0.55, 13., 1.5, darker);
        let rain = ink.of(0, [0.6, 0.6], 0.05).with_alpha(0.7);
        for i in 0..16_u32 {
            let x = half * 0.32 + half * 0.6 * chance(i, 8);
            let y = 22. + (chance(i, 9) * 22. + clock * 26.) % 22.;
            f.line((x, y), (x - 1.4, y + 4.4), 0.5, rain);
        }
        let bolt = ink.of(3, [0.86, 0.88], 0.15);
        f.stamp(
            "M1 0L-4 8H-.6L-2.6 15L5 5.6H1.2L4 0Z",
            (half * 0.62, 20.),
            [0., 1.],
            bolt,
        );
    } else {
        let white = ink.white().with_alpha(if ink.dark { 0.12 } else { 0.85 });
        let wide = half * 2. + 50.;
        for (x, y, size, speed) in [(0.52, 13., 0.8, 1.1), (0.86, 23., 0.55, 0.7)] {
            let x = (x * wide + clock * speed) % wide - wide * 0.5;
            cloud(x, y, size, white);
        }
    }
}
/// Mountains far away, paler with every row.
fn ranges(f: &mut Field<'_, '_>, half: f32, ink: &Tones<'_>) {
    for (row, (base, high, each)) in [(50., 24., 27.), (60., 22., 21.)].into_iter().enumerate() {
        let color = ink.of(0, [[0.84, 0.31], [0.79, 0.35]][row], 0.04);
        let count = (half * 2. / each) as u32 + 3;
        let mut points = vec![(-half - 1., 90.)];
        for i in 0..count {
            for n in 0..8 {
                let k = n as f32 / 8.;
                let top = |i: u32| base - high * (0.25 + 0.75 * chance(i, 60 + row as u32));
                let dip = 7. * (k * std::f32::consts::PI).sin();
                let y = top(i) + (top(i + 1) - top(i)) * smooth(k) + dip;
                points.push((-half - each * 0.4 + (i as f32 + k) * each, y));
            }
        }
        points.push((half + 40., 90.));
        f.poly(&points, color);
    }
}
/// What stands at a stop.
fn place(f: &mut Field<'_, '_>, (x, y): (f32, f32), kind: HikeKind, small: bool, ink: &Tones<'_>) {
    let size = if small { 1.35 } else { 1.1 };
    let mut shape = |path: &str, color: Color| f.stamp(path, (x, y), [0., size], color);
    let dark = ink.of(1, [0.36, 0.22], 0.04);
    let light = ink.of(3, [0.8, 0.86], 0.13);
    match kind {
        HikeKind::Summit => {
            shape(
                "M-.5 0V-13H.5V0Z",
                ink.steel(if ink.dark { 0.8 } else { 0.1 }),
            );
            shape(
                "M.5-13C3-14.4 5-11.6 8.4-13V-7.6C5-6.2 3-9 .5-7.6Z",
                ink.of(7, [0.62, 0.66], 0.19),
            );
        }
        HikeKind::Hut => {
            shape("M-5.4 .8V-5H5.4V.8Z", ink.of(1, [0.62, 0.5], 0.08));
            shape("M-7-4.4L-1.6-9.4H1.6L7-4.4Z", dark);
            shape("M2.6-11V-7H4.6V-11Z", dark);
            shape("M-3.8-3.6H-.8V-1.2H-3.8ZM1.4-3.8H4V.8H1.4Z", light);
        }
        HikeKind::Camp => {
            shape("M-7 .6L-.6-8.4H.6L7 .6Z", ink.of(1, [0.72, 0.68], 0.16));
            shape("M-2.4 .6L0-6L2.4 .6Z", dark);
        }
        HikeKind::Water => {
            shape(
                "M-7 .4C-7-1.2 7-1.2 7 .4C7 2.6-7 2.6-7 .4Z",
                ink.of(0, [0.66, 0.62], 0.13),
            );
            shape("M-4 .3H1V.9H-4ZM0 1.2H4V1.7H0Z", ink.white());
        }
    }
}
/// A person with a pack and two sticks. `steps` is the time they walk by.
fn walker(
    f: &mut Field<'_, '_>,
    (x, y): (f32, f32),
    steps: Option<f32>,
    size: f32,
    ink: &Tones<'_>,
) {
    let turn = steps.map_or(0., |clock| (clock * 4.6).sin());
    let lift = turn.abs() * 0.4;
    let at = |dx: f32, dy: f32| (x + dx * size, y - 1.4 + (dy + lift) * size);
    let coat = ink.of(1, [0.64, 0.7], 0.17);
    let dark = ink.of(0, [0.28, 0.16], 0.03);
    let skin = ink.of(1, [0.8, 0.76], 0.06);
    // A pale edge, so that the person is seen in front of rock and wood.
    let glow = ink.white().with_alpha(0.55);
    f.light(at(0., -7.), [11. * size, 12. * size], glow, 0.8);
    let foot = 2.6 * turn;
    f.line(at(0., -5.4), at(foot, -lift), 1.5 * size, dark);
    f.line(at(0., -5.4), at(-foot - 0.3, -lift), 1.5 * size, dark);
    let hand = at(2.6 - turn, -7.);
    f.line(hand, at(3.4 + foot, -lift), 0.5 * size, dark);
    let (bx, by) = at(-3.2, -11.);
    f.rect(
        [bx, by, 2.6 * size, 5. * size],
        1.2,
        ink.of(5, [0.5, 0.56], 0.11),
    );
    let (bx, by) = at(-1.4, -11.2);
    f.rect([bx, by, 2.9 * size, 6.2 * size], 1.4, coat);
    f.line(at(0.3, -10.), hand, 1.1 * size, coat.mix(dark, 0.2));
    let (hx, hy) = at(0.4, -12.8);
    f.dot(hx, hy, 1.7 * size, skin);
    let (hx, hy) = at(-1.4, -14.8);
    f.rect(
        [hx, hy, 3.5 * size, 1.7 * size],
        0.9,
        ink.of(7, [0.62, 0.66], 0.19),
    );
}
live_card!(MountainHike);
