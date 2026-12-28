//! The night a person plans: when to go to bed and when to get up, pulled on a dial of 24 hours.
use super::daily_parts::{DAY, around, knob, label, minutes, span, time, turn_of};
use super::home_parts::{
    Act, Controls, Deed, PICTURE, Story, Told, Wants, band, card_access, card_methods, on_ring,
    tick,
};
use super::live_parts::{Beat, Field, Tones, eases, is_small, live_card};
use super::time_parts::{chance, fade};
use super::{GlanceCard, GlanceSize, GlanceState};
use crate::{AccessAction, prelude::*};

/// The words of a [`BedtimeDial`].
#[derive(Clone, Debug)]
pub struct BedtimeWords {
    /// What the two ends are called, such as "In bed" and "Up".
    pub ends: [String; 2],
    /// What a person moves when they take the whole night.
    pub night: String,
    /// Below the difference to the goal.
    pub goal: String,
    /// When the night is as long as the goal.
    pub reached: String,
    /// How long until bedtime: "Bed in 2 h".
    pub ahead: fn(u32) -> String,
    /// A length in minutes: "8 h 15 min".
    pub length: fn(u32) -> String,
}
impl Default for BedtimeWords {
    fn default() -> Self {
        Self {
            ends: ["In bed", "Up"].map(Into::into),
            night: "Whole night".into(),
            goal: "Goal".into(),
            reached: "Reached".into(),
            ahead: |m| format!("Bed in {}", minutes(m)),
            length: minutes,
        }
    }
}

/// The night somebody plans, on a dial of 24 hours with midnight at the top. In the large size
/// both ends can be pulled, and the band between them moves the whole night.
///
/// ```
/// use rusty_gui::BedtimeDial;
/// // From 22:45 to 7:00.
/// let mut plan = BedtimeDial::new("Weekdays", 22 * 60 + 45, 7 * 60).with_goal(8 * 60);
/// assert_eq!(plan.length(), 8 * 60 + 15);
/// if let Some([bed, up]) = plan.take_change() {
///     println!("set the alarm to minute {up}, and wind down before {bed}");
/// }
/// ```
#[derive(Debug)]
pub struct BedtimeDial {
    id: WidgetId,
    card: GlanceCard,
    controls: Controls,
    beat: Beat,
    /// How much the held part stands out.
    ease: [Animated<f32>; Self::EASES],
    name: String,
    night: [u16; 2],
    goal: Option<u16>,
    now: Option<u16>,
    words: BedtimeWords,
    /// The night before a hand took it, and the minute it was taken at.
    before: Option<([u16; 2], u16)>,
    change: Option<[u16; 2]>,
    places: Story,
}
const BED: usize = 10;
const UP: usize = 11;
const NIGHT: usize = 12;
/// A hand moves in steps of so many minutes.
const STEP: u16 = 5;
/// The shortest and the longest night: a finger finds both ends beside each other.
const ENDS: [u16; 2] = [3 * 60, 21 * 60];

impl BedtimeDial {
    const EASES: usize = 1;
    /// A night between two minutes of the day, from 3 to 21 hours long.
    pub fn new(name: impl Into<String>, bed: u16, up: u16) -> Self {
        let mut dial = Self {
            id: WidgetId::next(),
            card: GlanceCard::new(),
            controls: Controls::default(),
            beat: Beat::default(),
            ease: eases(),
            name: name.into(),
            night: [0; 2],
            goal: None,
            now: None,
            words: BedtimeWords::default(),
            before: None,
            change: None,
            places: Story::default(),
        };
        dial.set_night(bed, up);
        dial
    }
    /// How many minutes of sleep it shall be.
    #[must_use]
    pub fn with_goal(mut self, minutes: u16) -> Self {
        self.goal = Some(minutes.clamp(1, DAY - 1));
        self
    }
    /// The time of the day, for a mark on the dial and the time that is left.
    #[must_use]
    pub fn with_now(mut self, minute: u16) -> Self {
        self.set_now(Some(minute));
        self
    }
    /// Other words.
    #[must_use]
    pub fn with_words(mut self, words: BedtimeWords) -> Self {
        self.words = words;
        self
    }
    /// The time of the day, or `None` for a plan without a clock.
    pub fn set_now(&mut self, minute: Option<u16>) {
        self.now = minute.map(|m| m % DAY);
    }
    /// Sets the night, unless a hand is moving it.
    pub fn set_night(&mut self, bed: u16, up: u16) {
        if self.before.is_none() {
            let (bed, up) = (bed % DAY, up % DAY);
            let long = span(bed, up).clamp(ENDS[0], ENDS[1]);
            self.night = [bed, (bed + long) % DAY];
        }
    }
    /// When to go to bed and when to get up, in minutes of the day.
    #[must_use]
    pub fn night(&self) -> [u16; 2] {
        self.night
    }
    /// How long the night is, in minutes.
    #[must_use]
    pub fn length(&self) -> u16 {
        span(self.night[0], self.night[1])
    }
    /// The night a person chose since the last call.
    pub fn take_change(&mut self) -> Option<[u16; 2]> {
        self.change.take()
    }
    card_methods!();

    fn known(&self) -> bool {
        self.card.state().has_value()
    }
    fn aims(&self) -> [f32; Self::EASES] {
        [f32::from(self.before.is_some())]
    }
    fn runs(&self) -> Option<f32> {
        None
    }
    fn pass(&mut self, _: f32) {}
    fn aloud(&self) -> String {
        String::new()
    }
    /// The night with one part of it moved by so many minutes.
    fn moved(&self, [bed, up]: [u16; 2], key: usize, by: i32) -> [u16; 2] {
        let day = i32::from(DAY);
        let to = |m: u16, by: i32| (i32::from(m) + by).rem_euclid(day) as u16;
        let long = i32::from(span(bed, up));
        let [least, most] = ENDS.map(i32::from);
        match key {
            BED => [to(bed, long - (long - by).clamp(least, most)), up],
            UP => [bed, to(bed, (long + by).clamp(least, most))],
            _ => [to(bed, by), to(up, by)],
        }
    }
    fn act(&mut self, act: Act) {
        let start = |key: usize, night: [u16; 2]| night[usize::from(key == UP)];
        let next = match act {
            Act::Drag(key, pos) => {
                let turn = turn_of(self.dial().0, pos);
                let minute = (turn * f32::from(DAY)).round() as u16 % DAY;
                let night = self.night;
                let (before, taken) = *self.before.get_or_insert((night, minute));
                // An end comes to the hand, the band moves with it.
                let from = if key == NIGHT {
                    taken
                } else {
                    start(key, before)
                };
                let by = i32::from(span(from, minute));
                let by = if by > i32::from(DAY) / 2 {
                    by - i32::from(DAY)
                } else {
                    by
                };
                let whole = i32::from(start(key, before)) + by;
                let step = i32::from(STEP);
                let whole = (whole + step / 2).div_euclid(step) * step;
                self.night = self.moved(before, key, whole - i32::from(start(key, before)));
                return;
            }
            Act::Drop(_) => {
                if let Some((before, _)) = self.before.take() {
                    self.change = (before != self.night).then_some(self.night).or(self.change);
                }
                return;
            }
            Act::Undo(_) => {
                if let Some((before, _)) = self.before.take() {
                    self.night = before;
                }
                return;
            }
            Act::Step(key, n) => self.moved(self.night, key, n as i32 * i32::from(STEP)),
            Act::Set(key, to) => {
                let to = to.clamp(0., f64::from(DAY - 1)) as i32;
                self.moved(self.night, key, to - i32::from(start(key, self.night)))
            }
            Act::Press(_) | Act::End(..) => return,
        };
        if next != self.night {
            self.night = next;
            self.change = Some(next);
        }
    }
    fn ends(&self) -> String {
        format!("{} – {}", time(self.night[0]), time(self.night[1]))
    }
    /// The minutes until bedtime, during the day.
    fn ahead(&self) -> Option<u32> {
        let left = span(self.now?, self.night[0]);
        (left <= DAY - self.length()).then_some(u32::from(left))
    }
    fn long(&self) -> String {
        (self.words.length)(u32::from(self.length()))
    }
    fn summary(&self) -> String {
        if !self.known() {
            return self.name.clone();
        }
        super::spoken([self.name.as_str(), &self.long(), &self.ends()])
    }

    /// The middle of the dial and how far it reaches.
    fn dial(&self) -> (Point, f32) {
        let r = self.places.place(PICTURE);
        (r.center(), r.width.min(r.height) * 0.5)
    }
    /// How wide the ring of hours is.
    fn wide(reach: f32) -> f32 {
        (reach * 0.3).round()
    }
    fn arrange(&mut self, r: Rect, ctx: &UiContext<'_>) {
        self.places = Story::timed(&mut self.card, r, ctx, Wants::default(), true);
        self.controls.start();
        if self.card.size() != GlanceSize::Large {
            return;
        }
        let (o, reach) = self.dial();
        let wide = Self::wide(reach);
        let far = reach - wide * 0.5;
        let usable = self.usable();
        let ends = self.words.ends.clone();
        // The enlarged hit area can reach above the card at midnight.
        let target = |at| {
            around(at, ctx.control_height().max(wide))
                .intersection(&r)
                .unwrap_or_default()
        };
        for (key, minute, name) in [
            (BED, self.night[0], &ends[0]),
            (UP, self.night[1], &ends[1]),
        ] {
            let at = on_ring(o, far, f32::from(minute) / f32::from(DAY));
            let value = [f64::from(minute), 0., f64::from(DAY - 1), f64::from(STEP)];
            let room = target(at);
            self.controls
                .add(key, room, name, Deed::Turn(value, time(minute)), usable);
            self.controls.exact(around(at, wide));
        }
        // The band between them lets go of the middle of the dial.
        let bed = f64::from(self.night[0]);
        let value = [bed, 0., f64::from(DAY - 1), f64::from(STEP)];
        let name = &self.words.night;
        let deed = Deed::Turn(value, self.ends());
        let long = f32::from(self.length()) / f32::from(DAY);
        let middle = f32::from(self.night[0]) / f32::from(DAY) + long * 0.5;
        let (at, side) = (on_ring(o, far, middle), ctx.control_height().max(wide));
        // A short night has no room for a third thing to take hold of.
        let apart = |minute: u16| {
            let end = on_ring(o, far, f32::from(minute) / f32::from(DAY));
            (at.x - end.x).abs().max((at.y - end.y).abs()) > side
        };
        if self.night.into_iter().all(apart) {
            self.controls.add(NIGHT, target(at), name, deed, usable);
        }
    }
    fn paint_parts(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>, seen: f32) {
        let t = ctx.theme;
        let picture = self.card.drawn(PICTURE);
        self.paint_dial(c, picture, ctx, seen);
        let long = if self.known() {
            self.long()
        } else {
            "–".into()
        };
        let ahead = self.ahead().map(|m| (self.words.ahead)(m));
        let mut told = Told {
            name: self.name.clone(),
            value: long,
            short: self.ends(),
            more: String::new(),
            detail: ahead.unwrap_or_else(|| self.ends()),
        };
        if self.card.size() == GlanceSize::Medium && self.known() {
            let end = |i: usize| {
                let when = time(self.night[i]);
                let width = self.places.more.width;
                super::home_parts::timed_line(
                    &self.words.ends[i],
                    &when,
                    crate::TypeScale::default().meta,
                    width,
                    |n| format!("{n} {when}"),
                )
            };
            (told.name, told.more) = (end(0), end(1));
        }
        self.places.paint(c, &self.card, &told, t, seen);
        let mut facts = Vec::new();
        if self.known() {
            let [bed, up] = &self.words.ends;
            facts.push((time(self.night[0]), bed.as_str()));
            facts.push((time(self.night[1]), up.as_str()));
            if let Some(goal) = self.goal {
                let (goal, long) = (i32::from(goal), i32::from(self.length()));
                let words = match long - goal {
                    0 => self.words.reached.clone(),
                    more if more > 0 => format!("+{}", (self.words.length)(more as u32)),
                    less => format!("−{}", (self.words.length)(less.unsigned_abs())),
                };
                facts.push((words, self.words.goal.as_str()));
            }
        }
        self.places.paint_facts(c, &self.card, &facts, t, seen);
    }

    fn paint_dial(&self, c: &mut Canvas<'_>, r: Rect, ctx: &UiContext<'_>, seen: f32) {
        let t = ctx.theme;
        let (p, s) = (&t.palette, t.spacing);
        let ink = Tones::new(t, &self.card);
        let (small, large) = (is_small(&self.card), self.card.size() == GlanceSize::Large);
        let reach = r.width.min(r.height) * 0.5;
        let o = r.center();
        let wide = Self::wide(reach);
        // A ring of sky: night at the top, noon at the bottom.
        let sky = [
            (0., ink.of(6, [0.3, 0.24], 0.09)),
            (0.3, ink.of(6, [0.42, 0.33], 0.1)),
            (0.5, ink.of(4, [0.72, 0.5], 0.09)),
            (0.68, ink.of(3, [0.88, 0.62], 0.08)),
            (1., ink.of(0, [0.84, 0.66], 0.08)),
        ];
        fade(c, around(o, reach * 2.), reach, &sky);
        let far = reach - wide * 0.5;
        let star = ink.white();
        for i in 0..26 {
            let turn = chance(i, 1) * 0.46 - 0.23;
            let near = reach - wide * (0.12 + 0.76 * chance(i, 2));
            let at = on_ring(o, near, turn);
            let size = 0.5 + 0.8 * chance(i, 3);
            c.fill_circle(at, size, star.with_alpha(0.25 + 0.5 * chance(i, 4)));
        }
        let [from, to] =
            [self.night[0], self.night[0] + self.length()].map(|m| f32::from(m) / f32::from(DAY));
        if self.known() {
            let glow = self.now()[0];
            let night = ink.of(6, [0.72, 0.76], 0.13).mix(star, 0.12 + 0.14 * glow);
            band(c, o, far, wide + 3., [from, to], p.surface);
            band(c, o, far, wide - 1., [from, to], night);
            // Fine lines, one for each half hour, between the two ends.
            let line = ink.night().with_alpha(0.28);
            let steps = (to - from) * 48.;
            let first = (from * 48.).ceil() as i32;
            for i in first..=(first + steps as i32) {
                let turn = i as f32 / 48.;
                let gap = wide / (std::f32::consts::TAU * far) * 0.75;
                if turn > from + gap && turn < to - gap {
                    let (a, b) = (wide * 0.16, wide * 0.16);
                    c.draw_line(
                        on_ring(o, far - a, turn),
                        on_ring(o, far + b, turn),
                        1.,
                        line,
                    );
                }
            }
        }
        // The face, with the hours of the day.
        let face = reach - wide;
        c.fill_circle(o, face, p.surface);
        if !small {
            for hour in 0..24 {
                let turn = hour as f32 / 24.;
                let long = if hour % 6 == 0 { s.s1_5 } else { s.s0_5 };
                let (a, b) = (face - s.s1, face - s.s1 - long);
                let tone = if hour % 6 == 0 { p.muted } else { p.border };
                c.draw_line(on_ring(o, a, turn), on_ring(o, b, turn), 1., tone);
            }
        }
        let sizes = self.places.sizes(t);
        if large && face > s.s5 + s.s0_5 + crate::font::line_height(sizes.meta) {
            let font = (sizes.meta, FontWeight::Medium);
            for (turn, hour) in [(0., 0), (0.5, 12)] {
                let at = on_ring(o, face - s.s5 - s.s0_5, turn);
                let hour = crate::locale::current().hour(hour);
                label(c, at, &hour, font, p.muted.with_alpha(seen));
            }
        }
        if let Some(now) = self.now.filter(|_| self.card.state().is_live()) {
            let turn = f32::from(now) / f32::from(DAY);
            let color = ink.of(7, [0.58, 0.7], 0.19);
            c.draw_line(
                on_ring(o, face - s.s2, turn),
                on_ring(o, reach, turn),
                2.,
                color,
            );
            c.fill_circle(on_ring(o, face - s.s2, turn), 3.5, color);
        }
        // What it comes to, or the moon where there is no room for words.
        if large && self.known() {
            let long = self.long();
            let weight = FontWeight::SemiBold;
            let size =
                crate::widgets::reading_size(&long, sizes.heading, weight, 2. * (face - s.s3));
            let tone = self.card.state().ink(t).with_alpha(seen);
            label(c, o, &long, (size, weight), tone);
        } else if !large {
            let mut f = Field::new(c, around(o, face * 2.), 100.);
            let moon = ink.of(3, [0.8, 0.86], 0.11);
            f.fill("M12 26A25 25 0 1 0 25 62A21 21 0 0 1 12 26Z", moon);
        }
        for (i, (key, icon)) in [(BED, IconName::Moon), (UP, IconName::Sun)]
            .into_iter()
            .enumerate()
        {
            if !self.known() {
                continue;
            }
            let at = on_ring(o, far, f32::from(self.night[i]) / f32::from(DAY));
            let look = self.controls.look(self.id, key, ctx);
            let icon = (!small).then_some(icon);
            let side = if small { wide * 0.62 } else { wide - s.s0_5 };
            knob(c, (at, side), look, icon, t);
        }
        if self.controls.look(self.id, NIGHT, ctx).focus {
            let turn = (from + to) * 0.5;
            let r = around(on_ring(o, far, turn), wide);
            let round = CornerRadii::all(wide * 0.5);
            c.draw_focus_ring(r, round, t.focus_width, t.focus_offset, p.focus);
        }
    }
}
live_card!(BedtimeDial);
