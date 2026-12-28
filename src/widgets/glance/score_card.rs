//! A match on a board whose leaves turn over when somebody scores.
use super::home_parts::{
    Act, Controls, DETAIL, PICTURE, TITLE, card_access, card_methods, light, paper, smooth, text,
    warm, well,
};
use super::time_parts::length;
use super::{GlanceCard, GlanceSize, GlanceState};
use crate::{AccessAction, LivePoliteness, font, prelude::*, theme_presets::data_color};
use std::time::Duration;

/// How far a match on a [`ScoreCard`] is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum MatchPhase {
    /// It begins in this time. The board counts down, and there is no score yet.
    Before(Duration),
    /// It is played.
    #[default]
    Live,
    /// It pauses and goes on.
    Break,
    /// It is over.
    Finished,
}

/// Something that happened in a match.
#[derive(Clone, Debug, PartialEq)]
pub struct MatchMoment {
    side: usize,
    at: f32,
    time: String,
    what: String,
}
impl MatchMoment {
    /// For the first side (0) or the second (1), at a part of the match from 0 to 1, with its
    /// time and what it was: `MatchMoment::new(0, 0.25, "23'", "Ines Moreau")`.
    pub fn new(side: usize, at: f32, time: impl Into<String>, what: impl Into<String>) -> Self {
        Self {
            side: side.min(1),
            at: if at.is_finite() { at.clamp(0., 1.) } else { 0. },
            time: time.into(),
            what: what.into(),
        }
    }
}

/// The words of a [`ScoreCard`].
#[derive(Clone, Debug)]
pub struct ScoreWords {
    /// While it is played.
    pub live: String,
    /// The time until it begins: "In 1 h 24 min".
    pub begins: fn(Duration) -> String,
    /// Below the leaves before the match: days, hours and minutes.
    pub units: [String; 3],
}
impl Default for ScoreWords {
    fn default() -> Self {
        Self {
            live: "Live".into(),
            begins: |d| format!("In {}", length(d)),
            units: ["days", "h", "min"].map(Into::into),
        }
    }
}

/// Moments that have a row in the large layout.
const ROWS: usize = 3;

/// One match: before it begins, while it is played, in a break and when it is over.
///
/// The score comes from you as a [`MatchScore`]. A leaf of the board turns over when it changes,
/// and a screen reader says the new score once.
#[derive(Debug)]
pub struct ScoreCard {
    id: WidgetId,
    news: WidgetId,
    card: GlanceCard,
    score: MatchScore,
    /// The score before the last change, as long as the leaves turn.
    before: [String; 2],
    phase: MatchPhase,
    progress: f32,
    colors: Option<[Color; 2]>,
    moments: Vec<MatchMoment>,
    words: ScoreWords,
    controls: Controls,
    turns: [Animated<f32>; 2],
    rows: Rect,
    line: Rect,
}
impl ScoreCard {
    /// The two sides with their points, and the stage in your words.
    pub fn new(score: MatchScore) -> Self {
        let done = Animated::new(1., Pace::Slow, Easing::EaseInOutCubic);
        let mut me = Self {
            id: WidgetId::next(),
            news: WidgetId::next(),
            card: GlanceCard::new(),
            score,
            before: Default::default(),
            phase: MatchPhase::Live,
            progress: 0.,
            colors: None,
            moments: Vec::new(),
            words: ScoreWords::default(),
            controls: Controls::default(),
            turns: [done; 2],
            rows: Rect::ZERO,
            line: Rect::ZERO,
        };
        me.before = me.leaves();
        me
    }
    /// How far the match is.
    #[must_use]
    pub fn with_phase(mut self, phase: MatchPhase) -> Self {
        self.phase = phase;
        self.before = self.leaves();
        self
    }
    /// The part of the match that is played, from 0 to 1.
    #[must_use]
    pub fn with_progress(mut self, part: f32) -> Self {
        self.set_progress(part);
        self
    }
    /// The colors of the two sides.
    #[must_use]
    pub fn with_colors(mut self, first: Color, second: Color) -> Self {
        self.colors = Some([first, second]);
        self
    }
    /// What happened, in order.
    #[must_use]
    pub fn with_moments(mut self, moments: impl IntoIterator<Item = MatchMoment>) -> Self {
        self.moments = moments.into_iter().collect();
        self
    }
    /// Your own words.
    #[must_use]
    pub fn with_words(mut self, words: ScoreWords) -> Self {
        self.words = words;
        self
    }
    /// The score changed, or its stage. The leaves of what is new turn over.
    pub fn set_score(&mut self, score: MatchScore) {
        let old = self.leaves();
        self.score = score;
        self.turn_from(old);
    }
    /// The match begins, pauses or is over.
    pub fn set_phase(&mut self, phase: MatchPhase) {
        let old = self.leaves();
        self.phase = phase;
        self.turn_from(old);
    }
    /// The part of the match that is played, from 0 to 1.
    pub fn set_progress(&mut self, part: f32) {
        self.progress = if part.is_finite() {
            part.clamp(0., 1.)
        } else {
            0.
        };
    }
    /// Something happened.
    pub fn add_moment(&mut self, moment: MatchMoment) {
        self.moments.push(moment);
    }
    card_methods!();

    fn turn_from(&mut self, old: [String; 2]) {
        for (i, new) in self.leaves().into_iter().enumerate() {
            if new != old[i] {
                self.before[i].clone_from(&old[i]);
                self.turns[i].snap_to(0.);
            }
        }
    }
    /// The time until the match in two numbers, each with its unit. It is no score, and nothing
    /// on the board may look like one.
    fn time_left(&self) -> Option<[(u64, &str); 2]> {
        let MatchPhase::Before(left) = self.phase else {
            return None;
        };
        let [days, hours, minutes] = &self.words.units;
        let all = left.as_secs().div_ceil(60);
        if all >= 48 * 60 {
            Some([(all / 1440, days), (all / 60 % 24, hours)])
        } else {
            Some([(all / 60, hours), (all % 60, minutes)])
        }
    }
    /// What stands on the two leaves.
    fn leaves(&self) -> [String; 2] {
        if !self.card.state().has_value() {
            return ["–", "–"].map(Into::into);
        }
        match self.time_left() {
            Some(time) => time.map(|(number, _)| number.to_string()),
            None => self.score.totals().map(|n| n.to_string()),
        }
    }
    fn names(&self) -> [&str; 2] {
        [&self.score.sides[0].0, &self.score.sides[1].0]
    }
    fn leader(&self) -> Option<usize> {
        let [a, b] = self.score.totals();
        if matches!(self.phase, MatchPhase::Before(_)) || a == b {
            None
        } else {
            Some(usize::from(b > a))
        }
    }
    /// The stage, such as "2nd half", with the time that is left in it or until it begins.
    fn stage(&self) -> String {
        let stage = &self.score.stage;
        let time = match (self.phase, self.score.remaining) {
            (MatchPhase::Before(left), _) => {
                let left = super::time_parts::minutes_left(left);
                let begins = (self.words.begins)(left);
                if self.card.size() == GlanceSize::Small {
                    return begins;
                }
                begins
            }
            (MatchPhase::Live, Some(left)) => crate::widgets::voice::clock(left),
            _ => return stage.clone(),
        };
        match stage.as_str() {
            "" => time,
            stage => format!("{stage} · {time}"),
        }
    }
    fn score_words(&self) -> String {
        let [a, b] = self.names();
        match self.phase {
            _ if !self.card.state().has_value() => format!("{a} – {b}"),
            MatchPhase::Before(_) => format!("{a} – {b}"),
            _ => {
                let [x, y] = self.score.totals();
                format!("{a} {x}, {b} {y}")
            }
        }
    }
    fn summary(&self) -> String {
        let mut parts = vec![self.score_words()];
        if self.card.state().has_value() {
            parts.push(self.stage());
        }
        if self.phase == MatchPhase::Live && self.card.state().is_live() {
            parts.push(self.words.live.clone());
        }
        for m in &self.moments {
            parts.push(format!("{} {} {}", m.time, self.names()[m.side], m.what));
        }
        parts.extend(self.card.state().words().map(Into::into));
        parts.retain(|p| !p.is_empty());
        crate::untrusted::display_text(&parts.join(", ")).into_owned()
    }
    fn act(&mut self, _: Act) {}

    fn arrange(&mut self, r: Rect, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        let (s, a) = (t.spacing, t.type_scale);
        let size = self.card.begin(r, ctx);
        let (area, inner) = (
            r.inset(Insets::all(GlanceCard::margin(t))),
            self.card.content(t),
        );
        let copy = font::line_height(a.copy);
        self.rows = Rect::ZERO;
        self.line = Rect::ZERO;
        let (picture, title, detail);
        match size {
            GlanceSize::Small => {
                let second = font::line_height(a.meta);
                let first = font::line_height(a.copy);
                let y = inner.bottom() - first - s.s0_5 - second;
                picture = Rect::new(area.x, area.y, area.width, y - s.s2 - area.y);
                title = Rect::new(inner.x, y, inner.width, first);
                detail = Rect::new(inner.x, title.bottom() + s.s0_5, inner.width, second);
            }
            GlanceSize::Medium => {
                picture = area;
                title = Rect::new(area.x, area.y, area.width, area.height - copy - s.s2);
                detail = Rect::new(area.x, area.bottom() - s.s2 - copy, area.width, copy);
            }
            GlanceSize::Large => {
                let mut bottom = inner.bottom();
                let rows = self.moments.len().min(ROWS) as f32;
                if rows > 0. {
                    let high = rows * (copy + s.s1);
                    self.rows = Rect::new(inner.x, bottom - high, inner.width, high);
                    bottom = self.rows.y - s.s3;
                }
                if !matches!(self.phase, MatchPhase::Before(_)) {
                    let high = s.s5;
                    self.line = Rect::new(inner.x, bottom - high, inner.width, high);
                    bottom = self.line.y - s.s2;
                }
                let y = bottom - copy;
                detail = Rect::new(inner.x, y, inner.width, copy);
                picture = Rect::new(area.x, area.y, area.width, y - s.s2 - area.y);
                title = Rect::new(picture.x, picture.y + s.s3, picture.width, copy);
            }
        }
        for (key, place) in [(PICTURE, picture), (TITLE, title), (DETAIL, detail)] {
            self.card.part(key, place, ctx);
        }
        self.controls.start();
    }

    /// The colors of the sides, light enough or dark enough to be seen.
    fn colors(&self, t: &Theme) -> [Color; 2] {
        let dark = t.mode == ThemeMode::Dark;
        let own = self
            .colors
            .unwrap_or_else(|| [data_color(t, 0), data_color(t, 7)]);
        own.map(|color| {
            let mut color = color.to_oklch();
            color.l = if dark {
                color.l.clamp(0.58, 0.8)
            } else {
                color.l.clamp(0.5, 0.72)
            };
            self.card.state().tint(Color::from_oklch(color), t)
        })
    }
    fn paint_scene(&self, c: &mut Canvas<'_>, r: Rect, t: &Theme) {
        let state = self.card.state();
        let dark = t.mode == ThemeMode::Dark;
        let n = &t.palette.neutral_scale;
        let colors = self.colors(t);
        let leader = self.leader();
        let over = self.phase == MatchPhase::Finished;
        let ground = if dark { n.step(1) } else { n.step(3) };
        c.fill_rect(r, ground);
        // Each side lights its half. At the end only the one that won does.
        for (side, color) in colors.into_iter().enumerate() {
            let x = if side == 0 {
                r.x + r.width * 0.1
            } else {
                r.right() - r.width * 0.1
            };
            let at = Point::new(x, r.center().y);
            let wins = match (over, leader) {
                (true, Some(won)) if won != side => 0.12,
                (true, Some(_)) => 1.,
                _ => 0.75,
            };
            let reach = Point::new(r.width * 0.5, r.height * 1.05);
            let strength = wins * if dark { 0.62 } else { 0.6 };
            light(c, r, 0., at, reach, color, strength);
        }
        if self.phase == MatchPhase::Live && state.is_live() {
            // The lamps are on while it is played.
            let lamp = state.tint(warm(t, 0.), t).mix(paper(t), 0.6);
            for x in [0.2, 0.5, 0.8] {
                let at = Point::new(r.x + r.width * x, r.y);
                let reach = Point::new(r.width * 0.2, r.height * 0.5);
                light(c, r, 0., at, reach, lamp, if dark { 0.3 } else { 0.7 });
            }
        }
        let leaves = self.leaves();
        let time = self.time_left();
        let places = self.places(r, t);
        let high = places[0].height;
        for side in 0..2 {
            let lost = over && leader.is_some_and(|won| won != side);
            self.paint_leaf(
                c,
                places[side],
                side,
                // The color of a side is under its score, and not under a time.
                (&leaves[side], time.is_none().then_some(colors[side]), lost),
                t,
            );
        }
        if let Some(time) = time {
            // A time has its units, and no dots as between two scores.
            if state.has_value() {
                let font = (self.unit_size(t), FontWeight::SemiBold);
                for (leaf, (_, unit)) in places.into_iter().zip(time) {
                    let y = leaf.bottom() + high * 0.035 + t.spacing.s0_5;
                    let row = Rect::new(leaf.x, y, leaf.width, font::line_height(font.0));
                    text(c, t, row, unit, font, state.ink(t), 0.5);
                }
            }
            return;
        }
        let middle = places[0].center().y;
        // The two dots between them.
        let dot = high * 0.032;
        let ink = if dark { n.step(9) } else { n.step(10) };
        for y in [-0.12, 0.12] {
            c.fill_circle(
                Point::new(r.center().x, middle + high * y),
                dot.max(1.5),
                ink,
            );
        }
    }
    fn unit_size(&self, t: &Theme) -> f32 {
        match self.card.size() {
            GlanceSize::Large => t.type_scale.copy_lg,
            _ => t.type_scale.copy,
        }
    }
    /// Where the two leaves are on a picture.
    fn places(&self, r: Rect, t: &Theme) -> [Rect; 2] {
        let (mut high, middle) = match self.card.size() {
            GlanceSize::Small => (r.height * 0.7, 0.5),
            GlanceSize::Medium => (r.height * 0.56, 0.42),
            GlanceSize::Large => ((r.height * 0.6).min(r.width * 0.42), 0.57),
        };
        // The units stand below the leaves and take their room from them.
        let below = if self.time_left().is_some() {
            font::line_height(self.unit_size(t)) + t.spacing.s0_5
        } else {
            0.
        };
        if self.card.size() != GlanceSize::Large {
            high -= below;
        }
        let digits = self.leaves().iter().map(|s| s.chars().count()).max();
        let digits = digits.unwrap_or(1).clamp(1, 3) as f32;
        let mut wide = (high * (0.44 + 0.34 * digits)).min(r.width * 0.36);
        if self.card.size() == GlanceSize::Medium {
            // The names stand beside them and come first.
            let bold = FontWeight::SemiBold;
            let name = |name: &str| font::measure_text(name, t.type_scale.copy, bold).width;
            let names = self.names().map(name);
            let names = names[0].max(names[1]).min(r.width * 0.27);
            let room = r.width * 0.5 - names - high * 0.1 - t.spacing.s6;
            wide = wide.min(room.max(r.width * 0.12));
        }
        // Two digits need the width, and the leaves keep their shape.
        let high = high.min(wide * 1.35);
        let gap = high * 0.2;
        let y = r.y + r.height * middle - (high + below) * 0.5;
        let o = r.center().x;
        [o - gap * 0.5 - wide, o + gap * 0.5].map(|x| Rect::new(x, y, wide, high))
    }
    /// One leaf of the board, which is folded in the middle.
    fn paint_leaf(
        &self,
        c: &mut Canvas<'_>,
        r: Rect,
        side: usize,
        (new, color, lost): (&str, Option<Color>, bool),
        t: &Theme,
    ) {
        let n = &t.palette.neutral_scale;
        let dark = t.mode == ThemeMode::Dark;
        let shade = n.step(if dark { 1 } else { 12 });
        // The board is dark by day and by night, like those in a hall.
        let board = if dark { n.step(4) } else { n.step(12) };
        let round = CornerRadii::all(r.height * 0.13);
        let below = Rect::new(r.x, r.y + r.height * 0.035, r.width, r.height);
        c.fill_rounded_rect(below, round, shade.with_alpha(if dark { 0.6 } else { 0.3 }));
        let ink = if dark { n.step(12) } else { n.step(1) };
        let ink = if lost || !self.card.state().is_live() {
            ink.mix(board, 0.45)
        } else {
            ink
        };
        let stripe = if color.is_some() { r.height * 0.06 } else { 0. };
        let draw = |c: &mut Canvas<'_>, part: Rect, words: &str, light: f32| {
            c.push_clip(part);
            c.fill_rounded_rect(r, round, board.mix(ink, light));
            let size = r.height * 0.74;
            let bold = FontWeight::SemiBold;
            // Both leaves write in the size that the longer number has room for.
            let longest = self.leaves().into_iter().chain(self.before.clone());
            let longest = longest.map(|x| font::measure_text(&x, size, bold).width);
            let wide = longest.fold(1., f32::max);
            let size = size * (r.width * 0.84 / wide).min(1.);
            let wide = font::measure_text(words, size, FontWeight::SemiBold)
                .width
                .ceil();
            let high = font::line_height(size);
            let place = Rect::new(
                r.center().x - wide * 0.5,
                r.center().y - stripe * 0.3 - high * 0.5,
                wide + 2.,
                high,
            );
            text(c, t, place, words, (size, FontWeight::SemiBold), ink, 0.);
            // The color of the side along the foot.
            if let Some(color) = color {
                c.push_clip(Rect::new(r.x, r.bottom() - stripe, r.width, stripe));
                c.fill_rounded_rect(r, round, if lost { color.mix(board, 0.55) } else { color });
                c.pop_clip();
            }
            c.pop_clip();
        };
        let half = r.height * 0.5;
        let upper = Rect::new(r.x, r.y, r.width, half);
        let lower = Rect::new(r.x, r.y + half, r.width, half);
        let k = self.turns[side].value();
        let old = &self.before[side];
        if k >= 1. {
            draw(c, upper, new, 0.05);
            draw(c, lower, new, 0.);
        } else {
            // The new number is behind the falling leaf, and the old one still below it.
            draw(c, upper, new, 0.05);
            draw(c, lower, old, 0.);
            if k < 0.5 {
                let left = half * (1. - smooth(k * 2.));
                let falls = Rect::new(r.x, r.y + half - left, r.width, left);
                draw(c, falls, old, 0.05 + 0.1 * k);
            } else {
                let down = half * smooth(k * 2. - 1.);
                let falls = Rect::new(r.x, r.y + half, r.width, down);
                draw(c, falls, new, 0.1 * (1. - k));
            }
        }
        // The fold and its hinges.
        let fold = (r.height * 0.018).max(1.);
        let y = r.center().y - fold * 0.5;
        c.fill_rect(Rect::new(r.x, y, r.width, fold), shade.with_alpha(0.75));
        let pin = r.height * 0.11;
        for x in [r.x - pin * 0.15, r.right() - pin * 0.35] {
            let hinge = Rect::new(x, r.center().y - pin * 0.5, pin * 0.5, pin);
            c.fill_rounded_rect(
                hinge,
                CornerRadii::all(pin * 0.2),
                n.step(if dark { 7 } else { 9 }),
            );
        }
    }

    fn paint_words(&self, c: &mut Canvas<'_>, r: Rect, t: &Theme, seen: f32) {
        let (p, a, s) = (&t.palette, t.type_scale, t.spacing);
        let (title, detail) = (self.card.drawn(TITLE), self.card.drawn(DETAIL));
        let bold = FontWeight::SemiBold;
        let leader = self.leader();
        let name = |c: &mut Canvas<'_>, place: Rect, side: usize, size: f32, at: f32| {
            let weight = if leader == Some(side) {
                bold
            } else {
                FontWeight::Medium
            };
            text(c, t, place, self.names()[side], (size, weight), p.text, at);
        };
        let stage = self.stage();
        let leaves = self.places(r, t);
        match self.card.size() {
            GlanceSize::Small => {
                let half = title.width * 0.5 - s.s1;
                for (side, x) in [(0, title.x), (1, title.right() - half)] {
                    let place = Rect::new(x, title.y, half, title.height);
                    name(c, place, side, a.copy, side as f32);
                }
                self.paint_stage(c, detail, &stage, (a.meta, p.muted), 0., t);
            }
            GlanceSize::Medium => {
                // Each name stands beside its leaf.
                for (side, leaf) in leaves.into_iter().enumerate() {
                    let edge = [r.x + s.s2, r.right() - s.s2][side];
                    let (from, to) = match side {
                        0 => (edge, leaf.x - s.s3),
                        _ => (leaf.right() + s.s3, edge),
                    };
                    let place = Rect::new(from, leaf.y, (to - from).max(0.), leaf.height);
                    let wide = font::measure_text(self.names()[side], a.copy_lg, bold).width;
                    let size = if wide > place.width {
                        a.copy
                    } else {
                        a.copy_lg
                    };
                    name(c, place, side, size, 0.5);
                }
                self.paint_stage(c, detail, &stage, (a.copy, p.text), 0.5, t);
            }
            GlanceSize::Large => {
                // Each name stands over its leaf.
                for (side, leaf) in leaves.into_iter().enumerate() {
                    let o = leaf.center().x;
                    let half = (o - r.x).min(r.right() - o).min((r.center().x - o).abs()) - s.s1;
                    let place = Rect::new(o - half, title.y, half * 2., title.height);
                    name(c, place, side, a.copy_lg, 0.5);
                }
                self.paint_stage(c, detail, &stage, (a.copy, p.text), 0., t);
                self.paint_line(c, t, seen);
                self.paint_rows(c, t, seen);
            }
        }
    }
    /// The stage, with a lit lamp in front of it while the match is played.
    fn paint_stage(
        &self,
        c: &mut Canvas<'_>,
        row: Rect,
        words: &str,
        (size, ink): (f32, Color),
        side: f32,
        t: &Theme,
    ) {
        let state = self.card.state();
        let medium = FontWeight::Medium;
        if !state.is_live() {
            let words = state.words().unwrap_or_default();
            let wide = font::measure_text(words, size, FontWeight::Regular)
                .width
                .ceil();
            let whole = (wide + size + t.spacing.s1 + 1.).min(row.width);
            let x = row.x + (row.width - whole) * side;
            self.card
                .paint_detail(c, Rect::new(x, row.y, whole, row.height), "", size, ink, t);
            return;
        }
        if self.phase != MatchPhase::Live {
            text(c, t, row, words, (size, medium), ink, side);
            return;
        }
        let dot = size * 0.26;
        let words = if words.is_empty() {
            &self.words.live
        } else {
            words
        };
        let wide = font::measure_text(words, size, medium).width.ceil() + 1.;
        let before = dot * 2. + t.spacing.s1_5;
        let whole = (wide + before).min(row.width);
        let x = row.x + (row.width - whole) * side;
        c.fill_circle(Point::new(x + dot, row.center().y), dot, data_color(t, 7));
        let place = Rect::new(x + before, row.y, whole - before, row.height);
        text(c, t, place, words, (size, medium), ink, 0.);
    }
    /// The way of the match, with what happened on the side it belongs to.
    fn paint_line(&self, c: &mut Canvas<'_>, t: &Theme, seen: f32) {
        let r = self.line;
        let colors = self.colors(t);
        let high = t.spacing.s1;
        let bar = Rect::new(r.x, r.center().y - high * 0.5, r.width, high);
        let round = CornerRadii::all(high * 0.5);
        c.fill_rounded_rect(bar, round, well(t).with_alpha(seen));
        if !self.card.state().has_value() || matches!(self.phase, MatchPhase::Before(_)) {
            return;
        }
        let part = if self.phase == MatchPhase::Finished {
            1.
        } else {
            self.progress
        };
        let gone = Rect::new(bar.x, bar.y, bar.width * part, high);
        let ink = t.palette.muted.with_alpha(0.55 * seen);
        c.fill_rounded_rect(gone, round, ink);
        let radius = t.spacing.s1_5 * 0.75;
        for m in &self.moments {
            // The first side stands above the line, the second below it.
            let up = if m.side == 0 { -1. } else { 1. };
            let x = (bar.x + bar.width * m.at).clamp(bar.x + radius, bar.right() - radius);
            let at = Point::new(x, bar.center().y + up * (high * 0.5 + radius + 1.));
            c.fill_circle(at, radius, colors[m.side].with_alpha(seen));
        }
    }
    /// The last moments, the newest first.
    fn paint_rows(&self, c: &mut Canvas<'_>, t: &Theme, seen: f32) {
        let rows = self.moments.len().min(ROWS);
        if rows == 0 || !self.card.state().has_value() {
            return;
        }
        let (p, a, s) = (&t.palette, t.type_scale, t.spacing);
        let colors = self.colors(t);
        let high = self.rows.height / rows as f32;
        let regular = (a.copy, FontWeight::Regular);
        let measure = |x: &str| font::measure_text(x, a.copy, regular.1).width.ceil() + 1.;
        let last: Vec<_> = self.moments.iter().rev().take(rows).collect();
        let wide = last.iter().map(|m| measure(&m.time)).fold(0., f32::max);
        for (i, m) in last.into_iter().enumerate() {
            let row = Rect::new(
                self.rows.x,
                self.rows.y + high * i as f32,
                self.rows.width,
                high,
            );
            let time = Rect { width: wide, ..row };
            text(c, t, time, &m.time, regular, p.muted.with_alpha(seen), 0.);
            let x = row.x + wide + s.s2;
            let mark = Rect::new(x, row.center().y - high * 0.26, s.s1, high * 0.52);
            let color = colors[m.side].with_alpha(seen);
            c.fill_rounded_rect(mark, CornerRadii::all(s.s0_5), color);
            let x = mark.right() + s.s2;
            let side = self.names()[m.side];
            let after = measure(side).min(row.width * 0.35);
            let what = Rect::new(x, row.y, (row.right() - after - s.s2 - x).max(0.), high);
            text(c, t, what, &m.what, regular, p.text.with_alpha(seen), 0.);
            let side_row = Rect::new(row.right() - after, row.y, after, high);
            text(c, t, side_row, side, regular, p.muted.with_alpha(seen), 1.);
        }
    }
}

impl Widget for ScoreCard {
    fn id(&self) -> WidgetId {
        self.id
    }
    fn measure(&self, c: Constraints, _: &UiContext<'_>) -> Size {
        self.card.measure(c)
    }
    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        self.arrange(r, ctx);
        let p = &ctx.theme.palette;
        let name = self.summary();
        // A new score is said once. The clock is not.
        let mut children = Vec::new();
        let counts = !matches!(self.phase, MatchPhase::Before(_));
        if counts && self.card.state().is_live() {
            let news = crate::untrusted::display_text(&self.score_words()).into_owned();
            children.push(
                LayoutNode::new(self.news, &news, WidgetRole::Text, self.card.drawn(TITLE))
                    .with_semantics(
                        Semantics::new(AccessRole::Status)
                            .named(&news)
                            .live(LivePoliteness::Polite),
                    ),
            );
        }
        LayoutNode::new(self.id, &name, WidgetRole::Surface, r)
            .with_semantics(Semantics::new(AccessRole::Group).named(&name))
            .with_contrast(p.muted, p.surface, false)
            .with_children(children)
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        self.card.paint_card(c, t);
        c.push_clip(self.card.open_area(c.current_clip(), t));
        let picture = self.card.drawn(PICTURE);
        self.card
            .paint_picture(c, picture, None, t, |c, r| self.paint_scene(c, r, t));
        self.paint_words(c, picture, t, self.seen(t));
        c.pop_clip();
    }
    fn wants_tick(&self) -> bool {
        self.moves() || self.counts_down()
    }
    fn tick_interval_ms(&self) -> Option<f32> {
        let left = match self.phase {
            MatchPhase::Before(left) => left,
            _ => Duration::ZERO,
        };
        (!self.moves()).then(|| super::time_parts::next_minute(left))
    }
    fn handle_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        let mut response = EventResponse::IGNORED;
        if let Event::Tick { dt_ms } = e {
            let motion = &ctx.theme.motion;
            response.needs_repaint |= self.card.advance(*dt_ms, motion);
            for turn in &mut self.turns {
                if turn.value() < 1. {
                    turn.set_target(1., motion);
                    turn.advance(*dt_ms, motion);
                    response.needs_repaint = true;
                }
            }
            if let (true, MatchPhase::Before(left)) = (self.counts_down(), self.phase) {
                let dt = Duration::from_secs_f64(f64::from(dt_ms.max(0.)) / 1000.);
                let old = self.leaves();
                self.phase = MatchPhase::Before(left.saturating_sub(dt));
                if old != self.leaves() {
                    self.turn_from(old);
                    response.needs_repaint = true;
                }
            }
        }
        response.request_tick |= self.wants_tick();
        response
    }
    card_access!();
}
impl ScoreCard {
    fn moves(&self) -> bool {
        self.card.is_moving() || self.turns.iter().any(|t| t.value() < 1.)
    }
    fn counts_down(&self) -> bool {
        let waits = matches!(self.phase, MatchPhase::Before(left) if !left.is_zero());
        waits && self.card.state().is_live()
    }
}
