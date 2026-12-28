//! A workout in progress, as a track around the time.
use super::home_parts::{Act, Controls, Deed, card_access, card_methods, round_button, text};
use super::{GlanceCard, GlanceSize, GlanceState, draw_icon, glance_color, reading};
use crate::widgets::data_viz::Fill;
use crate::{AccessAction, font, prelude::*, untrusted::display_text};
use std::f32::consts::{PI, TAU};

const TRACK: usize = 0;
const TIME: usize = 1;
const DETAIL: usize = 2;
const PAUSE: usize = 3;
const END: usize = 4;
const SPLITS: usize = 5;
/// The green of a field.
const COLOR: usize = 5;

/// One reading of a workout, written by the app: `Distance`, `5.24`, `km`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkoutMeasure {
    /// What it is.
    pub name: String,
    /// The number, in the app's format.
    pub value: String,
    /// Its unit. May be empty.
    pub unit: String,
}
impl WorkoutMeasure {
    /// A reading with its name and unit.
    #[must_use]
    pub fn new(name: impl Into<String>, value: impl Into<String>, unit: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            value: value.into(),
            unit: unit.into(),
        }
    }
    fn written(&self) -> String {
        format!("{} {}", self.value, self.unit).trim_end().into()
    }
}

/// A part of the workout that is over, such as a kilometer or a round.
#[derive(Clone, Debug, PartialEq)]
pub struct WorkoutSplit {
    /// Below its bar: "3".
    pub label: String,
    /// How high its bar is among the others. More is better, so give the speed and write the pace.
    pub value: f64,
    /// The value in the app's words: "4:52".
    pub text: String,
}
impl WorkoutSplit {
    /// A part with the height of its bar and what it says.
    #[must_use]
    pub fn new(label: impl Into<String>, value: f64, text: impl Into<String>) -> Self {
        Self {
            label: label.into(),
            value,
            text: text.into(),
        }
    }
}

/// What a person asked of a [`WorkoutCard`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum WorkoutAction {
    /// Take a break. The card shows it at once.
    Pause,
    /// Go on after a break. The card shows it at once.
    Resume,
    /// Finish the workout. The card goes on until the app acts.
    End,
}

/// The words of [`WorkoutCard`], in English until the app sets others.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkoutWords {
    /// On the button that takes a break.
    pub pause: String,
    /// On the same button during a break.
    pub resume: String,
    /// On the button that finishes.
    pub end: String,
    /// Said during a break.
    pub paused: String,
    /// Spoken name of the bars.
    pub splits: String,
    /// Beside the value of the highest bar.
    pub best: String,
    /// Said without a reading.
    pub no_reading: String,
}
impl Default for WorkoutWords {
    fn default() -> Self {
        Self {
            pause: "Pause".into(),
            resume: "Resume".into(),
            end: "End".into(),
            paused: "Paused".into(),
            splits: "Splits".into(),
            best: "Fastest".into(),
            no_reading: "No reading".into(),
        }
    }
}

/// A workout in three sizes: the time inside a track that fills on the way to the goal, the same
/// with a button for a break, or with every reading, the parts that are over and an end as well.
///
/// The app tells the time every second with [`Self::set_elapsed`]. The card has no clock of its
/// own, so that it never runs on when the workout does not.
///
/// ```
/// use rusty_gui::{WorkoutCard, WorkoutMeasure};
/// let run = WorkoutCard::new("Evening run", 1476)
///     .with_measures([WorkoutMeasure::new("Distance", "5.24", "km")])
///     .with_goal("of 8 km", 5.24 / 8.);
/// assert!(!run.is_paused());
/// ```
pub struct WorkoutCard {
    id: WidgetId,
    card: GlanceCard,
    words: WorkoutWords,
    name: String,
    elapsed: u32,
    measures: Vec<WorkoutMeasure>,
    splits: Vec<WorkoutSplit>,
    goal: Option<String>,
    fill: Fill,
    paused: bool,
    controls: Controls,
    at: Option<usize>,
    action: Option<WorkoutAction>,
}
impl WorkoutCard {
    card_methods!();
    /// A workout with its name, `elapsed` seconds after it began.
    #[must_use]
    pub fn new(name: impl Into<String>, elapsed: u32) -> Self {
        Self {
            id: WidgetId::next(),
            card: GlanceCard::new(),
            words: WorkoutWords::default(),
            name: name.into(),
            elapsed,
            measures: Vec::new(),
            splits: Vec::new(),
            goal: None,
            fill: Fill::new(0.),
            paused: false,
            controls: Controls::default(),
            at: None,
            action: None,
        }
    }
    /// Up to four readings. The first one stands below the time in every size.
    #[must_use]
    pub fn with_measures(mut self, measures: impl IntoIterator<Item = WorkoutMeasure>) -> Self {
        self.set_measures(measures);
        self
    }
    /// What to reach, in words that go on from the first reading, and how much of it is done,
    /// from 0 to 1. Without a goal the track stays empty.
    #[must_use]
    pub fn with_goal(mut self, goal: impl Into<String>, done: f32) -> Self {
        self.goal = Some(goal.into());
        self.fill = Fill::new(part(done));
        self
    }
    /// The parts that are over, the first one first. Large shows the last ten.
    #[must_use]
    pub fn with_splits(mut self, splits: impl IntoIterator<Item = WorkoutSplit>) -> Self {
        self.splits = splits.into_iter().collect();
        self
    }
    /// Shows a break.
    #[must_use]
    pub fn with_paused(mut self, paused: bool) -> Self {
        self.paused = paused;
        self
    }
    /// Other words than the English ones.
    #[must_use]
    pub fn with_words(mut self, words: WorkoutWords) -> Self {
        self.words = words;
        self
    }
    /// The time since the workout began, in seconds and without the breaks.
    pub fn set_elapsed(&mut self, seconds: u32) {
        self.elapsed = seconds;
    }
    /// The newest readings, in the same order.
    pub fn set_measures(&mut self, measures: impl IntoIterator<Item = WorkoutMeasure>) {
        self.measures = measures.into_iter().take(4).collect();
    }
    /// How much of the goal is done, from 0 to 1. The runner glides there.
    pub fn set_done(&mut self, done: f32) {
        self.fill.target = part(done);
    }
    /// Adds a part that is over.
    pub fn push_split(&mut self, split: WorkoutSplit) {
        self.splits.push(split);
    }
    /// Shows a break, or goes on.
    pub fn set_paused(&mut self, paused: bool) {
        self.paused = paused;
    }
    /// Whether the card shows a break.
    #[must_use]
    pub fn is_paused(&self) -> bool {
        self.paused
    }
    /// What a person asked for since the last call.
    pub fn take_action(&mut self) -> Option<WorkoutAction> {
        self.action.take()
    }

    fn time(&self) -> String {
        if !self.card.state().has_value() {
            return "\u{2013}".into();
        }
        let (h, m, s) = (
            self.elapsed / 3600,
            self.elapsed / 60 % 60,
            self.elapsed % 60,
        );
        if h > 0 {
            format!("{h}:{m:02}:{s:02}")
        } else {
            format!("{m}:{s:02}")
        }
    }
    /// The first reading and the goal: "5.24 km of 8 km".
    fn way(&self) -> String {
        if !self.card.state().has_value() {
            return self.name.clone();
        }
        let first = self.measures.first().map(WorkoutMeasure::written);
        let goal = self.goal.as_deref().unwrap_or_default();
        match first {
            Some(first) if self.card.size() == GlanceSize::Small => first,
            Some(first) => format!("{first} {goal}").trim_end().into(),
            None if goal.is_empty() => self.name.clone(),
            None => goal.into(),
        }
    }
    fn description(&self) -> String {
        let mut parts = Vec::new();
        parts.extend(self.card.state().words().map(str::to_owned));
        if self.paused {
            parts.push(self.words.paused.clone());
        }
        if self.card.state().has_value() {
            parts.push(self.time());
            let goal = self.goal.as_deref().unwrap_or_default();
            for (i, m) in self.measures.iter().enumerate() {
                let goal = if i == 0 { goal } else { "" };
                let text = format!("{} {} {goal}", m.name, m.written());
                parts.push(text.trim_end().into());
            }
        } else {
            parts.push(self.words.no_reading.clone());
        }
        display_text(&parts.join(", ")).into_owned()
    }
    fn color(&self, t: &Theme) -> Color {
        let color = self.card.state().tint(glance_color(t, COLOR), t);
        if self.paused {
            color.mix(t.palette.muted, 0.6)
        } else {
            color
        }
    }
    fn act(&mut self, act: Act) {
        let last = self.shown_splits().len().saturating_sub(1);
        match act {
            Act::Press(PAUSE) => {
                self.paused = !self.paused;
                self.action = Some(if self.paused {
                    WorkoutAction::Pause
                } else {
                    WorkoutAction::Resume
                });
            }
            Act::Press(END) => self.action = Some(WorkoutAction::End),
            Act::Drag(SPLITS, at) => self.at = self.split_at(at),
            Act::Step(SPLITS, by) => {
                let next = self.at.unwrap_or(last) as f64 + if self.at.is_some() { by } else { 0. };
                self.at = Some(next.clamp(0., last as f64) as usize);
            }
            Act::End(SPLITS, most) => self.at = Some(if most { last } else { 0 }),
            Act::Set(SPLITS, to) => self.at = Some(to.clamp(0., last as f64) as usize),
            _ => {}
        }
    }
    fn shown_splits(&self) -> &[WorkoutSplit] {
        &self.splits[self.splits.len().saturating_sub(10)..]
    }
    /// The highest of the bars.
    fn best(&self) -> Option<usize> {
        let splits = self.shown_splits();
        let most = splits.iter().map(|s| s.value).fold(f64::MIN, f64::max);
        splits.iter().position(|s| s.value >= most)
    }
    fn split_at(&self, at: Point) -> Option<usize> {
        let (r, count) = (self.controls.rect(SPLITS), self.shown_splits().len());
        if count == 0 || r.is_empty() {
            return None;
        }
        let nearest = |x: f32| {
            let far = |i: &usize| (bars(r, count, *i).center().x - x).abs();
            (0..count).min_by(|a, b| far(a).total_cmp(&far(b)))
        };
        nearest(at.x)
    }

    /// Paints the track into `r`, what is done of it, and the runner.
    fn paint_track(&self, c: &mut Canvas<'_>, r: Rect, t: &Theme) {
        let paper = t.palette.surface;
        let wide = self.pen(t);
        let line = r.inset(Insets::all(wide * 0.5));
        let color = self.color(t);
        let known = self.card.state().has_value();
        let soft = if t.mode == ThemeMode::Dark {
            0.24
        } else {
            0.16
        };
        let way = Way::new(line, self.corner(r, t) - wide * 0.5);
        if !known {
            let count = (way.length / t.spacing.s2).floor().max(8.);
            for i in 0..count as usize {
                let ink = t.palette.border_strong;
                c.fill_circle(way.at(i as f32 / count), wide * 0.14, ink);
            }
            return;
        }
        let track = way.points(0., 1.);
        reading::outline(c, &track[..track.len() - 1], wide, paper.mix(color, soft));
        let Some(done) = self.goal.as_ref().map(|_| self.fill.value(t)) else {
            return;
        };
        if done > 0. {
            reading::line(c, &way.points(0., done), wide, color);
        }
        let head = way.at(done);
        if done >= 1. {
            let side = wide * 1.9;
            c.fill_circle(head, side * 0.72, color);
            let r = Rect::new(head.x - side * 0.5, head.y - side * 0.5, side, side);
            draw_icon(c, r, IconName::Check, t.input_border_width(), paper);
            return;
        }
        // The runner: a light around a clear point, or an empty ring during a break.
        if !self.paused && self.card.state().is_live() {
            for (reach, strength) in [(1.5, 0.12), (1.15, 0.16)] {
                c.fill_circle(head, wide * reach, color.with_alpha(strength));
            }
        }
        c.fill_circle(head, wide * 0.82, color);
        c.fill_circle(head, wide * if self.paused { 0.5 } else { 0.4 }, paper);
    }
    fn pen(&self, t: &Theme) -> f32 {
        match self.card.size() {
            GlanceSize::Small => t.spacing.s2,
            _ => t.spacing.s2 + t.spacing.s0_5,
        }
    }
    fn corner(&self, r: Rect, t: &Theme) -> f32 {
        let most = r.width.min(r.height) * 0.5;
        match self.card.size() {
            GlanceSize::Small => (t.spacing.s8 * 1.25).min(most),
            _ => most,
        }
    }
    /// The track, and the room for words inside of it.
    fn inside(&self, t: &Theme) -> (Rect, Rect) {
        let s = t.spacing;
        let b = self.card.bounds();
        let edge = s.s3;
        let high = match self.card.size() {
            GlanceSize::Large => GlanceSize::Medium.ideal_size().height - edge - s.s1,
            _ => b.height - edge * 2.,
        };
        let track = Rect::new(b.x + edge, b.y + edge, b.width - edge * 2., high);
        let side = self.pen(t)
            + match self.card.size() {
                GlanceSize::Small => s.s2,
                _ if b.width < 320. => s.s4,
                _ => s.s6,
            };
        let room = Rect::new(
            track.x + side,
            track.y,
            track.width - side * 2.,
            track.height,
        );
        (track, room)
    }

    fn paint_words(&self, c: &mut Canvas<'_>, t: &Theme) {
        let (p, a) = (&t.palette, t.type_scale);
        let small = self.card.size() == GlanceSize::Small;
        let live = !self.paused && self.card.state().is_live();
        let r = self.card.drawn(TIME);
        let side = if small { 0.5 } else { 0. };
        let bold = FontWeight::SemiBold;
        let time = self.time();
        let mut size = r.height / 1.12;
        let wide = font::measure_text(&time, size, bold).width;
        // A little less than the room, as widths are rounded up when it is drawn.
        size *= ((r.width - 2.) / wide.max(1.)).min(1.);
        let ink = if live { p.text } else { p.muted };
        text(c, t, r, &time, (size, bold), ink, side);
        let size = if small { a.meta } else { a.copy };
        let line = font::line_height(a.meta);
        let above = Rect::new(r.x, r.y - line - t.spacing.s0_5, r.width, line);
        let (name, tone) = (self.name.as_str(), self.name_ink(t));
        text(c, t, above, name, (a.meta, FontWeight::Medium), tone, side);
        let row = self.card.drawn(DETAIL);
        if !self.card.state().is_live() {
            let words = self.card.state().words().unwrap_or_default();
            let wide = font::measure_text(words, size, FontWeight::Regular).width;
            let wide = (wide + size + t.spacing.s1).min(row.width);
            let left = row.x + (row.width - wide) * side;
            let row = Rect::new(left, row.y, wide + 1., row.height);
            self.card.paint_detail(c, row, "", size, p.muted, t);
            return;
        }
        let words = if self.paused {
            self.words.paused.clone()
        } else {
            self.way()
        };
        text(
            c,
            t,
            row,
            &words,
            (size, FontWeight::Regular),
            p.muted,
            side,
        );
    }
    /// The name in the color of the track, dark enough to read.
    fn name_ink(&self, t: &Theme) -> Color {
        let p = &t.palette;
        let mut ink = self.color(t);
        for _ in 0..8 {
            if ink.contrast_ratio(p.surface) >= 4.5 {
                break;
            }
            ink = ink.mix(p.text, 0.15);
        }
        ink
    }

    /// The readings that have no place inside the track.
    fn paint_measures(&self, c: &mut Canvas<'_>, r: Rect, shown: f32, t: &Theme) {
        let (p, a) = (&t.palette, t.type_scale);
        let show = |ink: Color| p.surface.mix(ink, shown);
        let rest = self.measures.get(1..).unwrap_or_default();
        let wide = r.width / rest.len().max(1) as f32;
        let (small, large) = (font::line_height(a.meta), font::line_height(a.heading));
        for (i, m) in rest.iter().enumerate() {
            let r = Rect::new(r.x + wide * i as f32, r.y, wide - t.spacing.s2, r.height);
            let name = Rect::new(r.x, r.y, r.width, small);
            text(
                c,
                t,
                name,
                &m.name,
                (a.meta, FontWeight::Regular),
                show(p.muted),
                0.,
            );
            let row = Rect::new(r.x, r.y + small, r.width, large);
            let known = self.card.state().has_value();
            let value = if known { m.value.as_str() } else { "\u{2013}" };
            let bold = (a.heading, FontWeight::SemiBold);
            text(c, t, row, value, bold, show(self.card.state().ink(t)), 0.);
            let left = row.x + font::measure_text(value, bold.0, bold.1).width + t.spacing.s1;
            // Both stand on the same line of writing.
            let y = row.y + (large - small) * 0.5 + (a.heading - a.meta) * 0.36;
            let unit = Rect::new(left, y, row.right() - left, small);
            if known {
                text(
                    c,
                    t,
                    unit,
                    &m.unit,
                    (a.meta, FontWeight::Regular),
                    show(p.muted),
                    0.,
                );
            }
        }
    }

    fn paint_splits(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>, shown: f32) {
        let t = ctx.theme;
        let (s, p, size) = (t.spacing, &t.palette, t.type_scale.meta);
        let (r, splits) = (self.controls.rect(SPLITS), self.shown_splits());
        if r.is_empty() || splits.is_empty() {
            return;
        }
        let show = |ink: Color| p.surface.mix(ink, shown);
        let line = font::line_height(size);
        let color = self.color(t);
        let least = splits.iter().map(|s| s.value).fold(f64::MAX, f64::min);
        let most = splits.iter().map(|s| s.value).fold(f64::MIN, f64::max);
        let best = self.best();
        let marked = self.at.or(best);
        let plot = Rect::new(
            r.x,
            r.y + line + s.s0_5,
            r.width,
            r.height - line * 2. - s.s1_5,
        );
        let step = r.width / splits.len() as f32;
        for (i, split) in splits.iter().enumerate() {
            let part = if most > least {
                ((split.value - least) / (most - least)) as f32
            } else {
                1.
            };
            let high = plot.height * (0.4 + 0.6 * part);
            let column = bars(r, splits.len(), i);
            let (middle, wide) = (column.center().x, column.width);
            let bar = Rect::new(column.x, plot.bottom() - high, wide, high);
            let on = marked == Some(i);
            let ink = if on {
                color
            } else {
                p.surface.mix(color, 0.38)
            };
            let corners = CornerRadii::all(t.radii.sm.min(wide * 0.5));
            c.fill_rounded_rect(bar, corners, show(ink));
            let row = Rect::new(middle - step * 0.5, r.bottom() - line, step, line);
            let ink = if on { p.text } else { p.muted };
            let font = (size, FontWeight::Regular);
            text(c, t, row, &split.label, font, show(ink), 0.5);
            if on {
                // The word says that higher is better, as a bar alone does not.
                let (normal, bold) = (FontWeight::Regular, FontWeight::SemiBold);
                let word = if best == Some(i) {
                    &self.words.best
                } else {
                    ""
                };
                let mut before = font::measure_text(word, size, normal).width;
                if before > 0. {
                    before += s.s1;
                }
                let wide = before + font::measure_text(&split.text, size, bold).width + 1.;
                let left = (middle - wide * 0.5).clamp(r.x, (r.right() - wide).max(r.x));
                let mut row = Rect::new(left, bar.y - line - s.s0_5, wide, line);
                text(c, t, row, word, (size, normal), show(p.muted), 0.);
                (row.x, row.width) = (left + before, wide - before);
                text(c, t, row, &split.text, (size, bold), show(p.text), 0.);
            }
        }
        if self.controls.look(self.id, SPLITS, ctx).focus {
            let corners = CornerRadii::all(t.radii.sm);
            c.draw_focus_ring(r, corners, t.focus_width, t.focus_offset, p.focus);
        }
    }

    fn paint_button(&self, c: &mut Canvas<'_>, key: usize, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        let mut r = self.controls.rect(key);
        if r.is_empty() {
            return;
        }
        let pause = self.card.drawn(PAUSE);
        // The end stays beside the other button while that one is on its way.
        r.x = pause.x - (self.controls.rect(PAUSE).x - r.x);
        r.y = pause.y;
        let look = self.controls.look(self.id, key, ctx);
        let on = self.controls.enabled(key);
        round_button(c, r, look, on, t, |c, r, ink| {
            if key == END {
                let r = r.inset(Insets::all(r.width * 0.14));
                c.fill_rounded_rect(r, CornerRadii::all(t.radii.xs), ink);
            } else if self.paused {
                let (left, middle) = (r.x + r.width * 0.2, r.center().y);
                let half = r.height * 0.44;
                let points = [
                    Point::new(left, middle - half),
                    Point::new(left + half * 1.6, middle),
                    Point::new(left, middle + half),
                ];
                c.fill_polygon(&points, ink);
            } else {
                let (wide, high) = (r.width * 0.24, r.height * 0.76);
                for x in [r.x + r.width * 0.16, r.right() - r.width * 0.16 - wide] {
                    let bar = Rect::new(x, r.center().y - high * 0.5, wide, high);
                    c.fill_rounded_rect(bar, CornerRadii::all(wide * 0.3), ink);
                }
            }
        });
    }
}

/// The column of bar `i` of `count` in `r`. The first and the last stand at its ends.
fn bars(r: Rect, count: usize, i: usize) -> Rect {
    let wide = (r.width / count.max(1) as f32 - 4.).clamp(4., 24.);
    let free = (r.width - wide) / count.saturating_sub(1).max(1) as f32;
    Rect::new(r.x + free * i as f32, r.y, wide, r.height)
}

fn part(done: f32) -> f32 {
    if done.is_finite() {
        done.clamp(0., 1.)
    } else {
        0.
    }
}

/// The way around a rectangle with round corners, clockwise from the middle of its top.
struct Way {
    r: Rect,
    corner: f32,
    length: f32,
}
impl Way {
    fn new(r: Rect, corner: f32) -> Self {
        let corner = corner.clamp(0., r.width.min(r.height) * 0.5);
        let straight = (r.width + r.height - corner * 4.) * 2.;
        Self {
            r,
            corner,
            length: straight + TAU * corner,
        }
    }
    fn at(&self, part: f32) -> Point {
        let (r, k) = (self.r, self.corner);
        let (across, down, bend) = (r.width - k * 2., r.height - k * 2., PI * 0.5 * k);
        let mut left = (part.clamp(0., 1.) * self.length + across * 0.5) % self.length;
        // Each side with the corner that follows it: where it begins, its direction, its center.
        let sides = [
            (Point::new(r.x + k, r.y), (1., 0.), across),
            (Point::new(r.right(), r.y + k), (0., 1.), down),
            (Point::new(r.right() - k, r.bottom()), (-1., 0.), across),
            (Point::new(r.x, r.bottom() - k), (0., -1.), down),
        ];
        for (from, (dx, dy), long) in sides {
            if left <= long {
                return Point::new(from.x + dx * left, from.y + dy * left);
            }
            left -= long;
            if left <= bend && k > 0. {
                let (sin, cos) = (left / k).sin_cos();
                let end = Point::new(from.x + dx * long, from.y + dy * long);
                let center = Point::new(end.x - dy * k, end.y + dx * k);
                return Point::new(
                    center.x + dy * k * cos + dx * k * sin,
                    center.y - dx * k * cos + dy * k * sin,
                );
            }
            left -= bend;
        }
        Point::new(r.center().x, r.y)
    }
    fn points(&self, from: f32, to: f32) -> Vec<Point> {
        let steps = ((to - from) * self.length / 2.).ceil().max(2.) as usize;
        let at = |i: usize| self.at(from + (to - from) * i as f32 / steps as f32);
        (0..=steps).map(at).collect()
    }
}

impl Widget for WorkoutCard {
    fn id(&self) -> WidgetId {
        self.id
    }
    fn wants_tick(&self) -> bool {
        self.card.is_moving() || self.fill.pending()
    }
    fn measure(&self, c: Constraints, _: &UiContext<'_>) -> Size {
        self.card.measure(c)
    }
    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        let t = ctx.theme;
        let (s, a) = (t.spacing, t.type_scale);
        let size = self.card.begin(r, ctx);
        let (small, large) = (size == GlanceSize::Small, size == GlanceSize::Large);
        let (track, mut room) = self.inside(t);
        self.card.part(TRACK, track, ctx);
        let button = t.control_heights.touch;
        let words = self.card.content(t);
        let usable = self.usable();
        self.controls.start();
        let pause = if self.paused {
            self.words.resume.clone()
        } else {
            self.words.pause.clone()
        };
        if !small {
            // A break is one press away. The end shows only during a break, so that nobody
            // finishes by mistake.
            let y = room.center().y - button * 0.5;
            let place = Rect::new(room.right() - button, y, button, button);
            room.width -= button + s.s3;
            self.controls.add(PAUSE, place, pause, Deed::Press, usable);
            self.card.part(PAUSE, place, ctx);
            if self.paused {
                let end = Rect::new(place.x - s.s2 - button, y, button, button);
                room.width -= button + s.s2;
                let words = self.words.end.clone();
                self.controls.add(END, end, words, Deed::Press, usable);
            }
        }
        let high = if small {
            (a.display * 1.24).round()
        } else {
            reading::height(size, t)
        };
        let detail = font::line_height(if small { a.meta } else { a.copy });
        let above = font::line_height(a.meta) + s.s0_5;
        let top = room.center().y - (above + high + detail) * 0.5 + above;
        let time = Rect::new(room.x, top, room.width, high);
        self.card.part(TIME, time, ctx);
        let line = Rect::new(room.x, time.bottom(), room.width, detail);
        self.card.part(DETAIL, line, ctx);
        if large {
            let from = track.bottom() + s.s4 + self.measures_height(t);
            let bars = Rect::new(words.x, from, words.width, words.bottom() - from);
            let shown = self.shown_splits();
            if !shown.is_empty() && self.card.state().has_value() {
                let last = shown.len() - 1;
                let at = self.at.unwrap_or(last).min(last);
                let mut text = format!("{}  {}", shown[at].label, shown[at].text);
                if self.best() == Some(at) {
                    text = format!("{text}, {}", self.words.best);
                }
                let text = display_text(&text).into_owned();
                let deed = Deed::Turn([at as f64, 0., last as f64, 1.], text);
                let name = self.words.splits.clone();
                self.controls.add(SPLITS, bars, name, deed, true);
            }
        }
        let name = display_text(&self.name).into_owned();
        LayoutNode::new(self.id, &name, WidgetRole::Surface, r)
            .with_semantics(
                Semantics::new(AccessRole::Group)
                    .named(&name)
                    .described(self.description()),
            )
            .with_contrast(t.palette.muted, t.palette.surface, true)
            .with_children(self.controls.nodes())
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        let r = self.card.bounds();
        if c.current_clip().intersection(&r).is_none() {
            return;
        }
        self.card.paint_card(c, t);
        c.push_clip(self.card.open_area(r, t));
        self.paint_track(c, self.card.drawn(TRACK), t);
        self.paint_words(c, t);
        let seen = self.seen(t);
        self.paint_button(c, PAUSE, ctx);
        self.paint_button(c, END, ctx);
        if self.card.size() == GlanceSize::Large {
            let late = ((seen - 0.4) / 0.6).max(0.);
            let words = self.card.content(t);
            let top = self.inside(t).0.bottom() + t.spacing.s4;
            let row = Rect::new(words.x, top, words.width, self.measures_height(t));
            self.paint_measures(c, row, late, t);
            self.paint_splits(c, ctx, late);
        }
        c.pop_clip();
    }
    fn handle_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        let (mut response, act) = self.controls.event(self.id, e, ctx);
        if let Some(act) = act {
            self.act(act);
        }
        match e {
            Event::Tick { dt_ms } => {
                response.needs_repaint |= self.card.advance(*dt_ms, &ctx.theme.motion);
                response.request_tick |= self.card.is_moving();
            }
            Event::PointerMove(at) if !ctx.is_focused(self.id) => {
                let inside = self.controls.rect(SPLITS).contains_half_open(*at);
                let next = if inside { self.split_at(*at) } else { None };
                response.needs_repaint |= next != self.at;
                self.at = next;
            }
            Event::FocusLost => self.at = None,
            _ => {}
        }
        response.merge(self.fill.tick(e, ctx))
    }
    card_access!();
}
impl WorkoutCard {
    fn measures_height(&self, t: &Theme) -> f32 {
        if self.measures.len() < 2 {
            return 0.;
        }
        let a = t.type_scale;
        font::line_height(a.meta) + font::line_height(a.heading) + t.spacing.s2
    }
}
