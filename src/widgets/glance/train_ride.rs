//! A ride on a train: the land or the tunnel goes by, stops come and go, and yours comes nearer.
use super::home_parts::{
    Act, BUTTON, Controls, Deed, PICTURE, Story, Told, Wants, along, card_access, card_methods,
    smooth, text, tick, well,
};
use super::live_parts::{
    Beat, Field, Tones, button_room, choice_height, eases, fault_mark, is_small, live_card,
    paint_news, story_button,
};
use super::time_parts::{chance, fade};
use super::{GlanceCard, GlanceSize, GlanceState};
use crate::{AccessAction, font, prelude::*};

const LINE: usize = 10;
/// From one stop to the next, in steps of the picture.
const APART: f32 = 420.;
/// How fast the world goes by, in steps of the picture each second.
const SPEED: f32 = 74.;

/// What goes by outside of a [`TrainRide`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum RideKind {
    /// Hills, trees and the sky.
    #[default]
    Land,
    /// A tunnel with its lamps, and stations with tiles.
    Tunnel,
}

/// A stop of a [`TrainRide`].
#[derive(Clone, Debug, Default, PartialEq)]
pub struct RideStop {
    name: String,
    minute: Option<u16>,
    note: String,
}
impl RideStop {
    /// A stop by its name.
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            ..Self::default()
        }
    }
    /// When the train is there, in minutes of the day.
    #[must_use]
    pub fn with_minute(mut self, minute: u16) -> Self {
        self.minute = Some(minute % 1440);
        self
    }
    /// What matters there: "Change to line 2".
    #[must_use]
    pub fn with_note(mut self, note: impl Into<String>) -> Self {
        self.note = note.into();
        self
    }
}

/// What the train does.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum RideStage {
    /// It is between two stops.
    #[default]
    Riding,
    /// It stands at a stop with open doors.
    Standing,
    /// It waits where it should not, in your words: "Signal ahead is red".
    Held(String),
}

/// The words of a [`TrainRide`].
#[derive(Clone, Debug)]
pub struct RideWords {
    /// While it rides, stands, and when it is time to get off.
    pub stages: [String; 3],
    /// Name of the line where the stop to get off is chosen.
    pub line: String,
    /// Names of the bell: to be woken before the stop, and not to be.
    pub bell: [String; 2],
    /// Below the facts: when the train arrives, the stops that are left and how late it is.
    pub facts: [String; 3],
    /// Above "Delay" while the train is not late.
    pub on_time: String,
    /// The stops that are left: "3 stops".
    pub stops: fn(usize) -> String,
    /// The minutes that are left: "18 min".
    pub time: fn(u32) -> String,
}
impl Default for RideWords {
    fn default() -> Self {
        Self {
            stages: ["Next stop", "Now at", "Get off"].map(Into::into),
            line: "Where to get off".into(),
            bell: ["Wake me one stop before", "Do not wake me"].map(Into::into),
            facts: ["Arrival", "To go", "Delay"].map(Into::into),
            on_time: "On time".into(),
            stops: |n| match n {
                0 => "This stop".into(),
                1 => "1 stop".into(),
                n => format!("{n} stops"),
            },
            time: |minutes| {
                super::time_parts::length(std::time::Duration::from_secs(u64::from(minutes) * 60))
            },
        }
    }
}

/// A ride on a train with its stops, and how long it is until yours.
///
/// Your app says where the train is with [`set_at`](Self::set_at), from the timetable or from a
/// position. In the large layout a person chooses the stop where they get off, and a bell for the
/// stop before it.
///
/// ```
/// use rusty_gui::{RideStop, TrainRide};
/// let mut ride = TrainRide::new(
///     "Line 4",
///     [
///         RideStop::new("Harbor").with_minute(842),
///         RideStop::new("Old Mill").with_minute(849).with_note("Change to line 2"),
///         RideStop::new("Fern Bay").with_minute(861),
///     ],
/// )
/// .with_exit(2)
/// .with_now(845);
///
/// ride.set_at(0.6);
/// assert_eq!(ride.stops_left(), 2);
/// if ride.take_wake() {
///     println!("ring");
/// }
/// ```
#[derive(Debug)]
pub struct TrainRide {
    id: WidgetId,
    card: GlanceCard,
    controls: Controls,
    beat: Beat,
    /// Where the train is among the stops, how fast the world goes by, and the stop to get off.
    ease: [Animated<f32>; Self::EASES],
    name: String,
    kind: RideKind,
    color: usize,
    stops: Vec<RideStop>,
    at: f32,
    now: Option<u16>,
    delay: Option<i16>,
    stage: RideStage,
    exit: usize,
    bell: bool,
    rung: bool,
    wake: bool,
    held: Option<usize>,
    change: Option<usize>,
    words: RideWords,
    places: Story,
}
impl TrainRide {
    const EASES: usize = 3;
    /// The name of the line and its stops, in the order of the ride. The last one is where a
    /// person gets off, until they choose another.
    pub fn new(name: impl Into<String>, stops: impl IntoIterator<Item = RideStop>) -> Self {
        let stops: Vec<_> = stops.into_iter().collect();
        Self {
            id: WidgetId::next(),
            card: GlanceCard::new(),
            controls: Controls::default(),
            beat: Beat::default(),
            ease: eases(),
            name: name.into(),
            kind: RideKind::default(),
            color: 0,
            exit: stops.len().saturating_sub(1),
            stops,
            at: 0.,
            now: None,
            delay: None,
            stage: RideStage::default(),
            bell: false,
            rung: false,
            wake: false,
            held: None,
            change: None,
            words: RideWords::default(),
            places: Story::default(),
        }
    }
    /// What goes by outside.
    #[must_use]
    pub fn with_kind(mut self, kind: RideKind) -> Self {
        self.kind = kind;
        self
    }
    /// The color of the line, by its number in
    /// [`data_color`](crate::theme_presets::data_color).
    #[must_use]
    pub fn with_color(mut self, index: usize) -> Self {
        self.color = index;
        self
    }
    /// Where the train is: 0 is the first stop, 1.5 is half way from the second to the third.
    #[must_use]
    pub fn with_at(mut self, at: f32) -> Self {
        self.set_at(at);
        self
    }
    /// The minute of the day. With it the card says how long it still takes.
    #[must_use]
    pub fn with_now(mut self, minute: u16) -> Self {
        self.now = Some(minute % 1440);
        self
    }
    /// How many minutes the train is behind the times of its stops.
    #[must_use]
    pub fn with_delay(mut self, minutes: i16) -> Self {
        self.set_delay(Some(minutes));
        self
    }
    /// What the train does.
    #[must_use]
    pub fn with_stage(mut self, stage: RideStage) -> Self {
        self.stage = stage;
        self
    }
    /// The stop where a person gets off, by its number.
    #[must_use]
    pub fn with_exit(mut self, stop: usize) -> Self {
        self.set_exit(stop);
        self
    }
    /// Whether the card rings one stop before.
    #[must_use]
    pub fn with_bell(mut self, on: bool) -> Self {
        self.bell = on;
        self
    }
    /// Your own words.
    #[must_use]
    pub fn with_words(mut self, words: RideWords) -> Self {
        self.words = words;
        self
    }
    /// Where the train is among the stops.
    pub fn set_at(&mut self, at: f32) {
        let last = self.stops.len().saturating_sub(1) as f32;
        self.at = if at.is_finite() {
            at.clamp(0., last)
        } else {
            0.
        };
        self.ring();
    }
    /// The minute of the day.
    pub fn set_now(&mut self, minute: u16) {
        self.now = Some(minute % 1440);
    }
    /// How many minutes it is late, or `None` when nobody knows.
    pub fn set_delay(&mut self, minutes: Option<i16>) {
        self.delay = minutes;
    }
    /// Says what the train does.
    pub fn set_stage(&mut self, stage: RideStage) {
        self.stage = stage;
        self.ring();
    }
    /// The stop where a person gets off.
    pub fn set_exit(&mut self, stop: usize) {
        self.exit = stop.min(self.stops.len().saturating_sub(1));
        self.rung = false;
    }
    /// The number of the stop where a person gets off.
    #[must_use]
    pub fn exit(&self) -> usize {
        self.exit
    }
    /// The stops from here to the one where a person gets off.
    #[must_use]
    pub fn stops_left(&self) -> usize {
        self.exit.saturating_sub(self.passed())
    }
    /// The stop that a person chose to get off since the last call.
    pub fn take_exit(&mut self) -> Option<usize> {
        self.change.take()
    }
    /// Whether it is time to wake somebody: the bell is on, and the next stop is theirs. Once.
    pub fn take_wake(&mut self) -> bool {
        std::mem::take(&mut self.wake)
    }
    card_methods!();

    /// The number of the last stop that was reached.
    fn passed(&self) -> usize {
        (self.at + 0.001) as usize
    }
    /// The stop that comes, or where the train stands.
    fn next(&self) -> usize {
        let last = self.stops.len().saturating_sub(1);
        match self.stage {
            RideStage::Standing => (self.at + 0.5) as usize,
            _ => self.passed() + 1,
        }
        .min(last)
    }
    fn ring(&mut self) {
        let due = self.bell && !self.stops.is_empty() && self.stops_left() <= 1;
        if due && !self.rung {
            self.wake = true;
        }
        self.rung |= due;
    }
    fn is_there(&self) -> bool {
        !self.stops.is_empty() && self.at + 0.02 >= self.exit as f32
    }
    fn known(&self) -> bool {
        self.card.state().has_value() && !self.stops.is_empty()
    }
    fn rides(&self) -> bool {
        self.known() && self.stage == RideStage::Riding && !self.is_there()
    }
    fn aims(&self) -> [f32; Self::EASES] {
        let exit = self.held.unwrap_or(self.exit);
        [self.at, f32::from(self.rides()), exit as f32]
    }
    fn runs(&self) -> Option<f32> {
        let lives = self.beat.lively && self.card.state().is_live();
        (lives && self.rides()).then_some(33.)
    }
    fn pass(&mut self, seconds: f32) {
        self.beat.clock += seconds.min(0.1);
    }
    fn choose(&mut self, stop: usize) {
        let stop = stop.clamp(self.first(), self.stops.len().saturating_sub(1));
        if stop != self.exit {
            self.set_exit(stop);
            self.change = Some(stop);
            self.ring();
        }
    }
    /// The first stop where one can still get off.
    fn first(&self) -> usize {
        let last = self.stops.len().saturating_sub(1);
        ((self.at - 0.02).ceil().max(0.) as usize).min(last)
    }
    fn act(&mut self, act: Act) {
        let at = self.held.unwrap_or(self.exit);
        let last = self.stops.len().saturating_sub(1);
        match act {
            Act::Press(_) => {
                self.bell = !self.bell;
                self.rung = false;
                self.wake = false;
                self.ring();
            }
            Act::Drag(_, pos) => {
                let k = along(self.controls.rect(LINE), pos.x) as f32;
                let stop = (k * last as f32).round() as usize;
                self.held = Some(stop.max(self.first()));
            }
            Act::Drop(_) => {
                if let Some(stop) = self.held.take() {
                    self.choose(stop);
                }
            }
            Act::Undo(_) => self.held = None,
            Act::Step(_, by) => self.choose((at as f64 + by).max(0.) as usize),
            Act::End(_, end) => self.choose(if end { last } else { 0 }),
            Act::Set(_, value) => self.choose(value.max(0.).round() as usize),
        }
    }
    /// The minutes until a stop.
    fn left(&self, stop: usize) -> Option<u32> {
        let there = i32::from(self.stops.get(stop)?.minute?) + i32::from(self.delay.unwrap_or(0));
        let gone = (there - i32::from(self.now?)).rem_euclid(1440);
        // A little late already, but not a day early.
        Some(if gone > 1200 { 0 } else { gone as u32 })
    }
    fn arrival(&self, stop: usize) -> Option<String> {
        let minute = i32::from(self.stops.get(stop)?.minute?) + i32::from(self.delay.unwrap_or(0));
        let minute = minute.rem_euclid(1440) as u16;
        Some(crate::locale::current().minutes(minute))
    }
    fn stop_name(&self, stop: usize) -> &str {
        self.stops.get(stop).map_or("", |s| s.name.as_str())
    }
    fn value(&self) -> String {
        let shown = self.held.unwrap_or(self.exit);
        match () {
            () if !self.known() => "–".into(),
            () if self.is_there() && self.held.is_none() => self.words.stages[2].clone(),
            () => match self.left(shown) {
                Some(minutes) => (self.words.time)(minutes),
                None => (self.words.stops)(shown.saturating_sub(self.passed())),
            },
        }
    }
    /// Where the train is now.
    fn status(&self) -> String {
        let [next, stands, off] = &self.words.stages;
        match &self.stage {
            RideStage::Held(words) => words.clone(),
            _ if !self.known() => String::new(),
            _ if self.is_there() => format!("{off}: {}", self.stop_name(self.exit)),
            RideStage::Standing => format!("{stands} {}", self.stop_name(self.next())),
            RideStage::Riding => format!("{next} {}", self.stop_name(self.next())),
        }
    }
    fn aloud(&self) -> String {
        if self.is_there() || self.stage != RideStage::Riding {
            self.status()
        } else {
            let note = self.stops.get(self.next()).map_or("", |s| s.note.as_str());
            super::spoken([self.status().as_str(), note])
        }
    }
    fn summary(&self) -> String {
        if !self.known() {
            return self.name.clone();
        }
        let left = (self.words.stops)(self.stops_left());
        super::spoken([
            self.name.as_str(),
            self.stop_name(self.exit),
            &self.value(),
            &left,
            &self.status(),
        ])
    }

    fn arrange(&mut self, r: Rect, ctx: &UiContext<'_>) {
        let wants = Wants {
            bar: choice_height(ctx),
            beside: Some(0.),
            small_button: false,
        };
        self.places = Story::arrange(&mut self.card, r, ctx, wants);
        self.controls.start();
        let on = self.usable() && !self.stops.is_empty() && !self.is_there();
        let bar = self.places.bar;
        if !bar.is_empty() && self.first() + 1 < self.stops.len() {
            let last = self.stops.len() - 1;
            let shown = self.held.unwrap_or(self.exit);
            let range = [shown, self.first(), last, 1].map(|n| n as f64);
            let said = super::spoken([
                self.stop_name(shown),
                &self.arrival(shown).unwrap_or_default(),
                self.stops.get(shown).map_or("", |s| s.note.as_str()),
            ]);
            let deed = Deed::Turn(range, said);
            self.controls.add(LINE, bar, &self.words.line, deed, on);
        }
        let place = button_room(&self.places, ctx);
        let name = &self.words.bell[0];
        self.controls
            .add(BUTTON, place, name, Deed::Toggle(self.bell), on);
    }
    fn paint_parts(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>, seen: f32) {
        let t = ctx.theme;
        let picture = self.card.drawn(PICTURE);
        self.card
            .paint_picture(c, picture, None, t, |c, r| self.paint_scene(c, r, t));
        let known = self.known();
        let shown = self.held.unwrap_or(self.exit);
        let left = (self.words.stops)(shown.saturating_sub(self.passed()));
        let held = matches!(self.stage, RideStage::Held(_));
        let mut told = Told {
            name: if known {
                self.stop_name(shown).into()
            } else {
                self.name.clone()
            },
            value: self.value(),
            short: match () {
                () if held => self.status(),
                () if known => self.stop_name(self.exit).into(),
                () => self.name.clone(),
            },
            more: if held {
                String::new()
            } else if self.is_there() {
                self.arrival(self.exit).unwrap_or_default()
            } else {
                left.clone()
            },
            detail: match () {
                () if !known => String::new(),
                () if self.held.is_some() => self.stops[shown].note.clone(),
                () => format!("{}  ·  {}", self.name, self.status()),
            },
        };
        let news = match &self.stage {
            RideStage::Held(words) if known => words.as_str(),
            _ => "",
        };
        paint_news(c, &self.card, &self.places, (&mut told, news), t, seen);
        let mut facts = Vec::new();
        if known {
            let [arrival, to_go, delay] = &self.words.facts;
            if let Some(time) = self.arrival(shown) {
                facts.push((time, arrival.as_str()));
            }
            facts.push((left, to_go.as_str()));
            if let Some(minutes) = self.delay {
                let late = match minutes {
                    0 => self.words.on_time.clone(),
                    _ => format!("{minutes:+} min"),
                };
                facts.push((late, delay.as_str()));
            }
        }
        self.places.paint_facts(c, &self.card, &facts, t, seen);
        let tone = self.bell.then(|| self.tone(&Tones::new(t, &self.card)));
        let own = (&self.card, &self.controls, self.id);
        story_button(c, own, IconName::Bell, tone, ctx);
        self.paint_line(c, ctx, seen);
    }
    fn tone(&self, ink: &Tones<'_>) -> Color {
        ink.of(self.color, [0.62, 0.7], 0.15)
    }
    /// The line with its stops, the train on it and the place to get off.
    fn paint_line(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>, seen: f32) {
        let r = self.places.bar;
        if r.is_empty() || self.stops.len() < 2 {
            return;
        }
        let t = ctx.theme;
        let (p, s) = (&t.palette, t.spacing);
        let ink = Tones::new(t, &self.card);
        let tone = self.tone(&ink).with_alpha(seen);
        let [at, _, exit] = self.now();
        let last = (self.stops.len() - 1) as f32;
        let half = r.height * 0.5;
        let y = r.center().y;
        let x = |k: f32| r.x + half + (r.width - half * 2.) * (k / last).clamp(0., 1.);
        let bar = |from: f32, to: f32, high: f32| Rect::new(from, y - high * 0.5, to - from, high);
        let round = CornerRadii::all(s.s1);
        let quiet = well(t).mix(p.muted, 0.25).with_alpha(seen);
        c.fill_rounded_rect(bar(x(0.) - s.s1, x(last) + s.s1, s.s1), round, quiet);
        let known = self.known();
        if known {
            c.fill_rounded_rect(bar(x(at), x(exit), s.s1_5), round, tone);
        }
        let shown = self.held.unwrap_or(self.exit);
        // On a long line only some of the stops have room for a dot.
        let step = (x(1.) - x(0.)).max(0.1);
        let every = (s.s3 / step).ceil().max(1.) as usize;
        for i in 0..self.stops.len() {
            if i % every != 0 && !self.has_note(i) && i as f32 != last {
                continue;
            }
            let o = Point::new(x(i as f32), y);
            let ahead = known && i as f32 >= at - 0.02 && i <= shown;
            let radius = if self.has_note(i) { s.s1_5 } else { s.s1 };
            let edge = if ahead {
                tone
            } else {
                p.muted.with_alpha(seen)
            };
            c.fill_circle(o, radius, edge);
            c.fill_circle(o, radius - s.s0_5, p.surface.with_alpha(seen));
        }
        if !known {
            return;
        }
        // Where the person gets off.
        let look = self.controls.look(self.id, LINE, ctx);
        let o = Point::new(x(exit), y);
        let radius = s.s2 + if look.press { 1. } else { 0. };
        let knob = Rect::new(o.x - radius, o.y - radius, radius * 2., radius * 2.);
        let corner = CornerRadii::all(radius);
        c.draw_elevation_shadow(knob, corner, 1, t.mode);
        c.fill_rounded_rect(knob, corner, tone);
        c.fill_circle(o, radius * 0.45, super::home_parts::ink_on(tone, t));
        if look.hover {
            c.stroke_rounded_rect(knob, corner, t.border_width(), p.text);
        }
        if look.focus {
            let round = CornerRadii::all(half);
            c.draw_focus_ring(r, round, t.focus_width, 0., p.focus);
        }
        // The train.
        let o = Point::new(x(at), y);
        let wide = s.s4;
        let body = Rect::new(o.x - wide * 0.5, o.y - s.s1, wide, s.s2);
        c.fill_rounded_rect(
            body.inflate(1.5),
            CornerRadii::all(s.s1 + 1.5),
            p.surface.with_alpha(seen),
        );
        let ground = p.text.with_alpha(seen);
        c.fill_rounded_rect(body, CornerRadii::all(s.s1), ground);
    }
    fn has_note(&self, stop: usize) -> bool {
        self.stops.get(stop).is_some_and(|s| !s.note.is_empty())
    }

    fn paint_scene(&self, c: &mut Canvas<'_>, r: Rect, t: &Theme) {
        let ink = Tones::new(t, &self.card);
        let [at, speed, _] = self.now();
        let small = is_small(&self.card);
        // Without motion the world still differs from place to place.
        let gone = self.beat.clock * SPEED + self.at.floor() * 57.;
        let half = r.width / r.height * 50.;
        // In front of the middle there is room to see what comes.
        let nose = half * if small { 0.62 } else { 0.42 };
        let stop = (at + 0.5) as usize;
        let platform = (stop as f32 - at) * APART;
        let near = self.known() && platform.abs() < half * 2. + 90.;
        match self.kind {
            RideKind::Land => land(c, r, gone, &ink),
            RideKind::Tunnel => {
                tunnel(c, r, gone, near.then_some(platform), self.tone(&ink), &ink);
            }
        }
        let mut f = Field::new(c, r, 100.);
        if near {
            let name = self.stop_name(stop);
            self.paint_stop(&mut f, (platform, half), name, &ink, t);
        }
        track(&mut f, (gone, half), &ink);
        let sway = (self.beat.clock * 5.2).sin() * 0.25 * speed;
        let lit = self.kind == RideKind::Tunnel || ink.dark;
        let doors = matches!(self.stage, RideStage::Standing) || self.is_there();
        train(
            &mut f,
            [nose, sway, gone],
            (self.tone(&ink), lit, doors && self.known()),
            &ink,
        );
        if let RideStage::Held(_) = self.stage {
            let o = f.at(half - 20., 28.);
            fault_mark(f.c, o, (16. * f.scale).max(24.), t);
        }
    }
    /// The platform behind the train, with its name and people who wait.
    fn paint_stop(
        &self,
        f: &mut Field<'_, '_>,
        (x, half): (f32, f32),
        name: &str,
        ink: &Tones<'_>,
        t: &Theme,
    ) {
        const WIDE: f32 = 88.;
        let stone = ink.of(0, [0.86, 0.42], 0.012);
        let edge = ink.of(0, [0.7, 0.3], 0.014);
        f.rect([x - WIDE, 68., WIDE * 2., 14.], 0., edge);
        f.rect([x - WIDE, 66., WIDE * 2., 5.], 0.6, stone);
        f.rect(
            [x - WIDE, 66., WIDE * 2., 1.1],
            0.4,
            ink.of(3, [0.84, 0.76], 0.13),
        );
        // A roof on thin posts.
        let steel = ink.steel(0.34);
        if self.kind == RideKind::Land {
            for i in 0..5 {
                let post = x - 66. + 33. * i as f32;
                f.rect([post - 0.8, 27., 1.6, 40.], 0., steel);
                f.line((post - 6., 27.), (post, 34.), 0.9, steel);
                f.line((post + 6., 27.), (post, 34.), 0.9, steel);
            }
            f.poly(
                &[
                    (x - 80., 27.),
                    (x + 80., 27.),
                    (x + 74., 21.5),
                    (x - 74., 21.5),
                ],
                self.tone(ink).mix(ink.night(), 0.25),
            );
            f.rect([x - 80., 26.4, 160., 1.6], 0.6, ink.white());
        }
        // People, each a little different.
        for i in 0..7_u32 {
            let place = x - 70. + 22. * i as f32 + 9. * chance(i, 3);
            if place.abs() > half + 6. {
                continue;
            }
            let tall = 13. + 3. * chance(i, 4);
            let coat = ink.of([0, 4, 5, 6, 1, 2, 7][i as usize], [0.56, 0.5], 0.08);
            let skin = ink.of(1, [0.78, 0.66], 0.05);
            let foot = 67.;
            f.rect(
                [place - 1.5, foot - tall * 0.44, 1.2, tall * 0.44],
                0.3,
                ink.night(),
            );
            f.rect(
                [place + 0.3, foot - tall * 0.44, 1.2, tall * 0.44],
                0.3,
                ink.night(),
            );
            f.rect(
                [place - 2.2, foot - tall * 0.84, 4.4, tall * 0.5],
                1.5,
                coat,
            );
            f.dot(place, foot - tall * 0.95, 1.7, skin);
        }
        // The name of the stop, as large as words may be small.
        let size = t.type_scale.label;
        let wide = font::measure_text(name, size, FontWeight::SemiBold)
            .width
            .ceil();
        let high = font::line_height(size) + 2.;
        let o = f.at(x, 45.6);
        let place = Rect::new(
            o.x - wide * 0.5 - t.spacing.s2,
            o.y - high,
            wide + t.spacing.s4,
            high,
        );
        let board = ink.of(self.color, [0.36, 0.32], 0.09);
        f.c.fill_rounded_rect(place, CornerRadii::all(t.radii.sm), board);
        let white = ink.white();
        text(
            f.c,
            t,
            place,
            name,
            (size, FontWeight::SemiBold),
            white,
            0.5,
        );
    }
}

/// Hills in the distance go slowly, trees faster and what is near the fastest.
fn land(c: &mut Canvas<'_>, r: Rect, gone: f32, ink: &Tones<'_>) {
    let sky = [
        (0., ink.of(0, [0.8, 0.2], 0.075)),
        (0.45, ink.of(0, [0.9, 0.31], 0.05)),
        (0.72, ink.of(1, [0.93, 0.48], 0.055)),
        (1., ink.of(1, [0.9, 0.4], 0.06)),
    ];
    fade(c, r, 0., &sky);
    let mut f = Field::new(c, r, 100.);
    let half = r.width / f.scale * 0.5;
    let sun = ink.of(3, [0.95, 0.88], if ink.dark { 0.05 } else { 0.1 });
    f.light(
        (-half * 0.4, 42.),
        [44., 36.],
        sun,
        if ink.dark { 0.35 } else { 0.9 },
    );
    f.dot(-half * 0.4, 42., 6., sun);
    let ridge =
        |f: &mut Field<'_, '_>, [base, high, wide, slow]: [f32; 4], n: u32, color: Color| {
            let shift = gone * slow;
            let first = ((shift - half) / wide).floor() as i32 - 1;
            let count = (half * 2. / wide) as i32 + 4;
            let top = |i: i32| base - high * (0.35 + 0.65 * chance((i + 4096) as u32, n));
            let mut points = vec![(-half - 2., 84.)];
            const PARTS: i32 = 6;
            for i in first..first + count {
                for part in 0..PARTS {
                    let k = part as f32 / PARTS as f32;
                    let y = top(i) + (top(i + 1) - top(i)) * smooth(k);
                    points.push(((i as f32 + k) * wide - shift, y));
                }
            }
            points.push((half + 60., 84.));
            f.poly(&points, color);
        };
    ridge(
        &mut f,
        [60., 26., 46., 0.05],
        1,
        ink.of(0, [0.78, 0.36], 0.05),
    );
    ridge(
        &mut f,
        [66., 17., 38., 0.12],
        2,
        ink.of(2, [0.7, 0.32], 0.05),
    );
    ridge(
        &mut f,
        [74., 14., 52., 0.26],
        3,
        ink.of(5, [0.66, 0.31], 0.075),
    );
    // Trees and houses on the last hill.
    let each = 23.;
    let shift = gone * 0.5;
    let first = ((shift - half) / each).floor() as i32 - 1;
    for i in first..first + (half * 2. / each) as i32 + 3 {
        let n = (i + 4096) as u32;
        let x = (i as f32 + 0.7 * chance(n, 5)) * each - shift;
        let size = 7. + 5. * chance(n, 6);
        if n % 7 == 3 {
            let wall = ink.of(3, [0.94, 0.62], 0.03);
            f.rect([x - 5., 66., 10., 9.], 0., wall);
            let roof = ink.of(7, [0.6, 0.42], 0.11);
            f.poly(&[(x - 6.4, 66.4), (x, 60.), (x + 6.4, 66.4)], roof);
            let light = ink.of(3, [0.7, 0.86], if ink.dark { 0.13 } else { 0.03 });
            f.rect([x - 3., 68.6, 2.2, 2.6], 0., light);
            f.rect([x + 0.8, 68.6, 2.2, 2.6], 0., light);
        } else {
            let green = ink
                .of(5, [0.52, 0.27], 0.09)
                .mix(ink.night(), 0.1 * chance(n, 7));
            f.rect(
                [x - 0.7, 74. - size * 0.7, 1.4, size],
                0.,
                ink.of(1, [0.42, 0.24], 0.04),
            );
            if n % 3 == 0 {
                let top = 74. - size * 2.2;
                for part in 0..3 {
                    let k = part as f32;
                    let (y, w) = (top + size * 0.5 * k, size * (0.36 + 0.14 * k));
                    f.poly(
                        &[(x - w, y + size * 0.75), (x, y), (x + w, y + size * 0.75)],
                        green,
                    );
                }
            } else {
                let y = 74. - size * 1.1;
                f.dot(x, y, size * 0.62, green);
                f.dot(x - size * 0.42, y + size * 0.3, size * 0.46, green);
                f.dot(x + size * 0.44, y + size * 0.26, size * 0.48, green);
                let light = green.mix(ink.of(3, [0.9, 0.6], 0.1), 0.22);
                f.dot(x - size * 0.16, y - size * 0.16, size * 0.3, light);
            }
        }
    }
    f.rect(
        [-half, 74., half * 2., 26.],
        0.,
        ink.of(5, [0.62, 0.25], 0.07),
    );
}

/// A tunnel with ribs, pipes and lamps, which opens into a tiled station.
fn tunnel(
    c: &mut Canvas<'_>,
    r: Rect,
    gone: f32,
    platform: Option<f32>,
    tone: Color,
    ink: &Tones<'_>,
) {
    let two = |light: f32| [light + 0.1, light];
    let wall = [
        (0., ink.of(0, two(0.13), 0.018)),
        (0.5, ink.of(0, two(0.25), 0.024)),
        (1., ink.of(0, two(0.15), 0.018)),
    ];
    fade(c, r, 0., &wall);
    let mut f = Field::new(c, r, 100.);
    let half = r.width / f.scale * 0.5;
    let each = 34.;
    let first = ((gone - half) / each).floor() as i32 - 1;
    let line = ink.of(0, two(0.12), 0.02);
    let edge = ink.of(0, two(0.33), 0.02);
    for i in first..first + (half * 2. / each) as i32 + 4 {
        let x = i as f32 * each - gone;
        f.rect([x, 0., 5., 82.], 0., line);
        f.rect([x + 5., 0., 0.8, 82.], 0., edge);
        if i % 3 == 0 {
            let lamp = ink.of(3, [0.94, 0.92], 0.08);
            f.light((x + 20., 22.), [40., 30.], lamp, 0.5);
            f.rect([x + 13., 20.5, 14., 3.], 1.5, lamp);
        }
    }
    for (y, wide, shade) in [(33., 1.6, 0.36), (37., 1., 0.3), (40.4, 1., 0.42)] {
        f.rect([-half, y, half * 2., wide], 0., ink.of(1, two(shade), 0.03));
    }
    if let Some(x) = platform {
        const WIDE: f32 = 104.;
        let tiles = ink.of(2, [0.93, 0.74], 0.012);
        let from = (x - WIDE).max(-half);
        let to = (x + WIDE).min(half);
        f.rect([from, 8., to - from, 60.], 0., tiles);
        let joint = tiles.mix(ink.night(), 0.14);
        for i in 0..10 {
            let y = 8. + 6. * i as f32;
            f.line((from, y), (to, y), 0.35, joint);
        }
        let mut at = x - WIDE;
        while at < x + WIDE {
            if at > from {
                f.line((at, 8.), (at, 68.), 0.35, joint);
            }
            at += 12.;
        }
        f.rect([from, 50., to - from, 4.], 0., tone);
        f.rect([from, 0., to - from, 8.], 0., ink.of(0, two(0.3), 0.02));
        let lamp = ink.of(3, [0.99, 0.97], 0.03);
        for i in 0..5 {
            let at = x - 80. + 40. * i as f32;
            f.light((at, 12.), [34., 40.], lamp, 0.45);
            f.rect([at - 10., 7., 20., 2.], 1., lamp);
        }
    }
}

/// Rails on sleepers in front of the train.
fn track(f: &mut Field<'_, '_>, (gone, half): (f32, f32), ink: &Tones<'_>) {
    f.rect(
        [-half, 84., half * 2., 16.],
        0.,
        ink.of(1, [0.56, 0.2], 0.018),
    );
    let each = 9.;
    let first = ((gone - half) / each).floor() as i32 - 1;
    let wood = ink.of(1, [0.42, 0.3], 0.035);
    for i in first..first + (half * 2. / each) as i32 + 3 {
        let x = i as f32 * each - gone;
        f.poly(
            &[(x, 87.4), (x + 4.4, 87.4), (x + 3.4, 92.6), (x - 1.8, 92.6)],
            wood,
        );
    }
    f.rect([-half, 86.6, half * 2., 1.5], 0., ink.steel(0.7));
    f.rect([-half, 91.6, half * 2., 2.], 0., ink.steel(0.9));
    f.rect([-half, 93.6, half * 2., 0.8], 0., ink.steel(0.2));
}

/// The train from the side. Its first car ends at `nose`.
fn train(
    f: &mut Field<'_, '_>,
    [nose, sway, gone]: [f32; 3],
    (tone, lit, doors): (Color, bool, bool),
    ink: &Tones<'_>,
) {
    const LONG: f32 = 74.;
    let white = ink.of(0, [0.97, 0.88], 0.008);
    let under = ink.of(0, [0.84, 0.7], 0.012);
    let dark = ink.of(0, [0.3, 0.17], 0.02);
    let glass = if lit {
        ink.of(3, [0.9, 0.88], 0.09)
    } else {
        ink.of(0, [0.5, 0.42], 0.04)
    };
    f.light((nose - 60., 92.), [120., 7.], ink.night(), 0.55);
    for car in 0..4 {
        let right = nose - car as f32 * (LONG + 2.);
        let left = right - LONG;
        let (top, foot) = (47. + sway, 80. + sway);
        // Wheels and what hangs below.
        f.rect([left + 6., foot - 2., LONG - 14., 6.], 1., dark);
        for x in [9., 18., LONG - 24., LONG - 15.] {
            f.dot(left + x, 87., 3.8, ink.steel(0.1));
            f.dot(left + x, 87., 2.5, ink.steel(0.6));
            let turn = gone * 0.27;
            let (sin, cos) = turn.sin_cos();
            let o = (left + x, 87.);
            f.line(
                (o.0 - cos * 2.3, o.1 - sin * 2.3),
                (o.0 + cos * 2.3, o.1 + sin * 2.3),
                0.5,
                ink.steel(0.2),
            );
        }
        if car > 0 {
            f.rect([right - 1., top + 6., 4., 24.], 0., dark);
        }
        // The body: the first car has a nose.
        if car == 0 {
            let path = format!(
                "M{l} {t}H{a}C{b} {t} {c} {m} {n} {k}C{n2} {k2} {n2} {f} {e} {f}H{l}Z",
                l = left,
                t = top,
                a = right - 20.,
                b = right - 10.,
                c = right - 5.,
                m = top + 8.,
                n = right - 0.6,
                k = top + 20.,
                n2 = right + 0.8,
                k2 = top + 26.,
                f = foot,
                e = right - 4.,
            );
            f.fill(&path, white);
            let window = format!(
                "M{a} {y}H{b}C{c} {y} {d} {m} {e} {k}H{a}Z",
                a = right - 19.,
                y = top + 5.,
                b = right - 14.5,
                c = right - 9.5,
                d = right - 6.5,
                m = top + 10.,
                e = right - 3.8,
                k = top + 15.5,
            );
            f.fill(&window, dark);
            f.dot(right - 3.4, top + 24.5, 1.4, ink.of(3, [0.96, 0.97], 0.1));
            if lit {
                let beam = ink.of(3, [0.95, 0.93], 0.09);
                f.light((right + 22., top + 27.), [34., 13.], beam, 0.55);
            }
        } else {
            f.rect([left, top, LONG, foot - top], 3., white);
        }
        let end = if car == 0 { LONG - 6. } else { LONG };
        f.rect([left + 0.6, foot - 6., end - 1., 5.4], 1., under);
        f.rect([left, top + 21., end + 4., 3.2], 0., tone);
        f.rect(
            [left + 2., top + 1.4, end - 18., 0.9],
            0.4,
            ink.white().with_alpha(0.7),
        );
        // Windows with people, and two doors.
        for (n, x) in [3., 24., 34., 44.].into_iter().enumerate() {
            if car == 0 && n == 3 {
                continue;
            }
            let x = left + x;
            f.rect([x, top + 5., 8.4, 11.], 1.3, glass);
            if chance(car * 4 + n as u32, 8) > 0.35 {
                let who = glass.mix(ink.night(), if lit { 0.62 } else { 0.4 });
                f.dot(x + 4.2, top + 10.4, 1.7, who);
                f.rect([x + 1.7, top + 12.6, 5., 3.4], 1.2, who);
            }
        }
        for x in [13., if car == 0 { 44. } else { 60. }] {
            let x = left + x;
            let gap = if doors { 3.6 } else { 0. };
            f.rect(
                [x, top + 4., 9.2, 28.4],
                0.8,
                if doors { glass } else { dark },
            );
            for side in [0., 1.] {
                let leaf = x + 0.4 + side * 4.3 + (side * 2. - 1.) * gap;
                f.rect([leaf, top + 4.4, 4.1, 27.6], 0.6, under);
                f.rect([leaf + 0.8, top + 6.6, 2.5, 9.], 0.7, glass);
                f.rect([leaf, top + 21., 4.1, 3.2], 0., tone);
            }
        }
    }
}
live_card!(TrainRide);
