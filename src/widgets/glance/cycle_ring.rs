//! A cycle as a ring of days, with today, what is expected, and what a person noted.
use super::daily_parts::{around, label, turn_of};
use super::home_parts::{
    Act, Controls, Deed, PICTURE, Story, Told, Wants, card_access, card_methods, on_ring, tick,
};
use super::live_parts::{
    Beat, Tones, choice_height, choice_place, choices, eases, is_small, live_card, paint_news,
};
use super::{GlanceCard, GlanceSize, GlanceState};
use crate::{AccessAction, prelude::*, theme_presets::data_color};
use std::ops::RangeInclusive;

/// Some days of a [`CycleRing`] that belong together.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CyclePhase {
    /// What it is called: "Period".
    pub name: String,
    /// The first and the last day, counted from 1.
    pub days: RangeInclusive<u8>,
    /// The number of its color among the data colors of the theme.
    pub color: usize,
    /// Whether it is only expected. Its days are drawn hollow.
    pub expected: bool,
}
impl CyclePhase {
    /// A name, its days and the number of its data color.
    pub fn new(name: impl Into<String>, days: RangeInclusive<u8>, color: usize) -> Self {
        Self {
            name: name.into(),
            days,
            color,
            expected: false,
        }
    }
    /// The app expects it, and does not know it.
    #[must_use]
    pub fn expected(mut self) -> Self {
        self.expected = true;
        self
    }
}

/// The words of a [`CycleRing`].
#[derive(Clone, Debug)]
pub struct CycleWords {
    /// A day of the cycle: "Day 12".
    pub day: fn(u8) -> String,
    /// How many days until the next cycle.
    pub next: fn(u8) -> String,
    /// Below the day that is shown when it is not today: how many days from today.
    pub away: fn(i16) -> String,
    /// For today.
    pub today: String,
    /// Behind the name of a phase that is only expected.
    pub expected: String,
    /// What the ring is for a screen reader.
    pub ring: String,
}
impl Default for CycleWords {
    fn default() -> Self {
        Self {
            day: |n| format!("Day {n}"),
            next: |n| match n {
                0 => "Next one today".into(),
                1 => "Next one tomorrow".into(),
                n => format!("Next in {n} days"),
            },
            away: |n| match n {
                -1 => "Yesterday".into(),
                1 => "Tomorrow".into(),
                n if n < 0 => format!("{} days ago", -n),
                n => format!("In {n} days"),
            },
            today: "Today".into(),
            expected: "expected".into(),
            ring: "Day".into(),
        }
    }
}

/// The days of a cycle as beads on a ring. A finger goes round to look at a day, and up to four
/// notes can be switched on for it.
///
/// The app supplies the phases and what it expects. The card draws them and predicts nothing.
///
/// ```
/// use rusty_gui::{CyclePhase, CycleRing};
/// let mut ring = CycleRing::new("Cycle", 28, 12)
///     .with_phases([CyclePhase::new("Period", 1..=5, 7)])
///     .with_notes(["Cramps", "Headache"]);
/// for (day, note, on) in ring.take_changes() {
///     println!("day {day}: note {note} is {on}");
/// }
/// ```
#[derive(Debug)]
pub struct CycleRing {
    id: WidgetId,
    card: GlanceCard,
    controls: Controls,
    beat: Beat,
    /// The day that is shown.
    ease: [Animated<f32>; Self::EASES],
    name: String,
    length: u8,
    today: u8,
    shown: u8,
    before: Option<u8>,
    phases: Vec<CyclePhase>,
    notes: Vec<String>,
    /// One bit for each note, for each day.
    noted: Vec<u8>,
    changes: Vec<(u8, usize, bool)>,
    words: CycleWords,
    places: Story,
}
const RING: usize = 10;
const NOTES: usize = 20;
/// Notes that have room below the ring.
const MOST: usize = 4;

impl CycleRing {
    const EASES: usize = 1;
    /// A name, how many days the cycle has, and which day is today, counted from 1.
    pub fn new(name: impl Into<String>, length: u8, today: u8) -> Self {
        let length = length.clamp(2, 60);
        let today = today.clamp(1, length);
        Self {
            id: WidgetId::next(),
            card: GlanceCard::new(),
            controls: Controls::default(),
            beat: Beat::default(),
            ease: eases(),
            name: name.into(),
            length,
            today,
            shown: today,
            before: None,
            phases: Vec::new(),
            notes: Vec::new(),
            noted: vec![0; usize::from(length)],
            changes: Vec::new(),
            words: CycleWords::default(),
            places: Story::default(),
        }
    }
    /// Days that belong together. Where two overlap, the first one is drawn.
    #[must_use]
    pub fn with_phases(mut self, phases: impl IntoIterator<Item = CyclePhase>) -> Self {
        self.phases = phases.into_iter().collect();
        self
    }
    /// What can be noted for a day. Four have room.
    #[must_use]
    pub fn with_notes<S: Into<String>>(mut self, notes: impl IntoIterator<Item = S>) -> Self {
        self.notes = notes.into_iter().take(MOST).map(Into::into).collect();
        self
    }
    /// Other words.
    #[must_use]
    pub fn with_words(mut self, words: CycleWords) -> Self {
        self.words = words;
        self
    }
    /// Says that a note is on for a day.
    pub fn set_note(&mut self, day: u8, note: usize, on: bool) {
        let at = usize::from(day).checked_sub(1);
        if let Some(bits) = at
            .and_then(|i| self.noted.get_mut(i))
            .filter(|_| note < MOST)
        {
            *bits = *bits & !(1 << note) | u8::from(on) << note;
        }
    }
    /// Whether a note is on for a day.
    #[must_use]
    pub fn note(&self, day: u8, note: usize) -> bool {
        let at = usize::from(day).checked_sub(1);
        let bits = at.and_then(|i| self.noted.get(i));
        note < MOST && bits.is_some_and(|b| b & (1 << note) != 0)
    }
    /// Another day is today. It is shown too.
    pub fn set_today(&mut self, day: u8) {
        self.today = day.clamp(1, self.length);
        self.shown = self.today;
    }
    /// The day that is shown.
    #[must_use]
    pub fn shown(&self) -> u8 {
        self.shown
    }
    /// Shows a day.
    pub fn set_shown(&mut self, day: u8) {
        self.shown = day.clamp(1, self.length);
    }
    /// What a person noted since the last call: the day, the number of the note, on or off.
    pub fn take_changes(&mut self) -> Vec<(u8, usize, bool)> {
        std::mem::take(&mut self.changes)
    }
    card_methods!();

    fn known(&self) -> bool {
        self.card.state().has_value()
    }
    fn aims(&self) -> [f32; Self::EASES] {
        [f32::from(self.shown)]
    }
    fn runs(&self) -> Option<f32> {
        None
    }
    fn pass(&mut self, _: f32) {}
    fn aloud(&self) -> String {
        String::new()
    }
    fn act(&mut self, act: Act) {
        match act {
            Act::Press(key) if key >= NOTES => {
                let (day, note) = (self.shown, key - NOTES);
                let on = !self.note(day, note);
                self.set_note(day, note, on);
                self.changes.push((day, note, on));
            }
            Act::Drag(RING, pos) => {
                self.before.get_or_insert(self.shown);
                let turn = turn_of(self.ring().0, pos);
                let day = (turn * f32::from(self.length)).floor() as u8 + 1;
                self.set_shown(day);
            }
            Act::Drop(_) => self.before = None,
            Act::Undo(_) => self.shown = self.before.take().unwrap_or(self.shown),
            Act::Step(_, n) => {
                let days = i32::from(self.length);
                let next = (i32::from(self.shown) - 1 + n as i32).rem_euclid(days);
                self.shown = next as u8 + 1;
            }
            Act::End(_, most) => self.shown = if most { self.length } else { 1 },
            Act::Set(_, to) => self.set_shown(to.clamp(1., 60.) as u8),
            _ => {}
        }
    }
    fn phase(&self, day: u8) -> Option<&CyclePhase> {
        self.phases.iter().find(|p| p.days.contains(&day))
    }
    /// The phase of a day in words, and that it is only expected.
    fn phase_words(&self, day: u8) -> Option<String> {
        let phase = self.phase(day)?;
        Some(match phase.expected {
            true => format!("{}, {}", phase.name, self.words.expected),
            false => phase.name.clone(),
        })
    }
    fn next(&self) -> String {
        (self.words.next)(self.length + 1 - self.today)
    }
    /// Today, or how far the day that is shown is from it.
    fn when(&self) -> String {
        match i16::from(self.shown) - i16::from(self.today) {
            0 => self.words.today.clone(),
            days => (self.words.away)(days),
        }
    }
    fn summary(&self) -> String {
        if !self.known() {
            return self.name.clone();
        }
        let phase = self.phase_words(self.today).unwrap_or_default();
        let day = (self.words.day)(self.today);
        super::spoken([self.name.as_str(), &day, &phase, &self.next()])
    }

    /// The middle of the ring, how far the beads are from it, and the room of one bead.
    fn ring_in(&self, r: Rect) -> (Point, f32, f32) {
        let reach = r.width.min(r.height) * 0.5;
        let days = f32::from(self.length);
        // The beads stand close: as wide as the room between two of them.
        let k = (std::f32::consts::PI / days).sin();
        let bead = (2. * reach * k / (1. + k * 1.3)).min(reach * 0.26);
        (r.center(), reach - bead * 0.65, bead)
    }
    fn ring(&self) -> (Point, f32, f32) {
        self.ring_in(self.places.place(PICTURE))
    }
    fn arrange(&mut self, r: Rect, ctx: &UiContext<'_>) {
        let bar = if self.notes.is_empty() {
            0.
        } else {
            choice_height(ctx)
        };
        let wants = Wants {
            bar,
            ..Wants::default()
        };
        self.places = Story::arrange_with(&mut self.card, r, ctx, wants, bar == 0.);
        self.controls.start();
        if self.card.size() != GlanceSize::Large || !self.known() {
            return;
        }
        let (o, far, bead) = self.ring();
        let value = [self.shown, 1, self.length, 1].map(f64::from);
        let mut words = (self.words.day)(self.shown);
        if let Some(phase) = self.phase_words(self.shown) {
            words = format!("{words}, {phase}");
        }
        let deed = Deed::Turn(value, words);
        let r = self.places.place(PICTURE);
        let side = ((far + bead) * 2.).min(r.width).min(r.height);
        self.controls
            .add(RING, around(o, side), &self.words.ring, deed, true);
        let near = (far - bead.max(ctx.control_height() * 0.6)).max(0.);
        self.controls.ring(o, near, far + bead);
        self.controls.next_row();
        for (i, name) in self.notes.iter().enumerate() {
            let place = choice_place(self.places.bar, self.notes.len(), i, ctx.theme);
            let deed = Deed::Toggle(self.note(self.shown, i));
            let can = self.usable() && self.shown <= self.today;
            self.controls.add(NOTES + i, place, name, deed, can);
        }
    }
    fn paint_parts(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>, seen: f32) {
        let t = ctx.theme;
        self.paint_ring(c, self.card.drawn(PICTURE), ctx, seen);
        let day = (self.words.day)(self.today);
        let phase = self.phase_words(self.today).unwrap_or_default();
        let known = self.known();
        // The small ring has the number of the day in its middle.
        let small = is_small(&self.card) && !phase.is_empty();
        let mut told = Told {
            name: self.name.clone(),
            value: match known {
                false => "–".into(),
                true if small => phase,
                true => day,
            },
            short: self.next(),
            more: String::new(),
            detail: self.next(),
        };
        let news = self.next();
        paint_news(c, &self.card, &self.places, (&mut told, &news), t, seen);
        let facts: Vec<_> = self
            .phases
            .iter()
            .map(|p| {
                (
                    format!("{}–{}", p.days.start(), p.days.end()),
                    p.name.as_str(),
                )
            })
            .collect();
        self.places.paint_facts(c, &self.card, &facts, t, seen);
        if !self.places.bar.is_empty() {
            let notes = self.notes.iter().enumerate().map(|(i, name)| {
                let look = self.controls.look(self.id, NOTES + i, ctx);
                (name.as_str(), self.controls.is_on(NOTES + i), look)
            });
            let can = self.controls.enabled(NOTES);
            choices(c, self.places.bar, notes, (can, seen), t);
        }
    }

    fn paint_ring(&self, c: &mut Canvas<'_>, r: Rect, ctx: &UiContext<'_>, seen: f32) {
        let t = ctx.theme;
        let (p, s) = (&t.palette, t.spacing);
        let ink = Tones::new(t, &self.card);
        let (small, large) = (is_small(&self.card), self.card.size() == GlanceSize::Large);
        let (o, far, bead) = self.ring_in(r);
        let days = f32::from(self.length);
        let state = self.card.state();
        let near = self.now()[0];
        for day in 1..=self.length {
            let turn = (f32::from(day) - 0.5) / days;
            let at = on_ring(o, far, turn);
            let close = if large {
                (1. - (f32::from(day) - near).abs()).clamp(0., 1.)
            } else {
                f32::from(day == self.today)
            };
            let phase = self.phase(day).filter(|_| self.known());
            let side = bead * (0.38 + if phase.is_some() { 0.06 } else { 0. } + 0.16 * close);
            let tone = match phase {
                Some(phase) => state.tint(data_color(t, phase.color), t),
                None => p.neutral_scale.step(if ink.dark { 7 } else { 6 }),
            };
            let past = day <= self.today;
            if phase.is_some_and(|p| p.expected) {
                // Expected days are hollow.
                c.fill_circle(at, side, tone);
                c.fill_circle(at, side - 1.75, p.surface.mix(tone, 0.14));
            } else {
                let tone = if past || phase.is_some() {
                    tone
                } else {
                    p.surface.mix(tone, 0.6)
                };
                c.fill_circle(at, side, tone);
            }
            if day == self.today && self.known() {
                // Today has a ring of its own around the bead.
                let r = around(at, (side + 2.5) * 2.);
                let color = p.text;
                c.stroke_rounded_rect(r, CornerRadii::all(r.width * 0.5), 1.75, color);
            }
            // A dot inside for a day with notes.
            let notes = self.noted.get(usize::from(day) - 1);
            if notes.is_some_and(|n| *n != 0) && !small {
                let hollow = phase.is_some_and(|p| p.expected);
                let mark = if hollow { p.text } else { p.surface };
                c.fill_circle(at, side * 0.34, mark);
            }
        }
        let free = far - bead;
        let muted = p.muted.with_alpha(seen);
        if large && self.known() {
            let a = t.type_scale;
            let font = (a.display, FontWeight::SemiBold);
            let tone = state.ink(t).with_alpha(seen);
            let day = (self.words.day)(self.shown);
            label(c, Point::new(o.x, o.y - s.s2), &day, font, tone);
            let y = o.y - s.s2 - crate::font::line_height(a.display) * 0.5 - s.s2;
            label(
                c,
                Point::new(o.x, y),
                &self.when(),
                (a.copy, FontWeight::Regular),
                muted,
            );
            if let Some(words) = self.phase_words(self.shown) {
                let y = o.y - s.s2 + crate::font::line_height(a.display) * 0.5 + s.s2;
                let font = (a.copy, FontWeight::Medium);
                let wide = crate::font::measure_text(&words, font.0, font.1).width;
                if wide < free * 1.8 {
                    label(c, Point::new(o.x, y), &words, font, tone);
                }
            }
        } else if self.known() {
            let tone = state.ink(t).with_alpha(seen);
            let phase = self.phase(self.today).map_or("", |p| &p.name);
            let (words, size) = if small {
                (self.today.to_string(), t.type_scale.heading)
            } else {
                (phase.to_owned(), t.type_scale.copy_lg)
            };
            let font = (size, FontWeight::SemiBold);
            if crate::font::measure_text(&words, font.0, font.1).width < free * 1.9 {
                label(c, o, &words, font, tone);
            }
        }
        if self.controls.look(self.id, RING, ctx).focus {
            let at = on_ring(o, far, (f32::from(self.shown) - 0.5) / days);
            let r = around(at, bead * 1.3);
            let round = CornerRadii::all(r.width * 0.5);
            c.draw_focus_ring(r, round, t.focus_width, t.focus_offset, p.focus);
        }
    }
}
live_card!(CycleRing);
