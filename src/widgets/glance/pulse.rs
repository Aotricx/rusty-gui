//! Beats in time, the heart that shows them and the line they draw.
use super::reading::{smooth, stroked};
use crate::{Canvas, Color, Point, Rect};
use std::collections::VecDeque;

/// How far the picture runs behind the newest beat, so that the next one is known before the line
/// gets there and nothing appears behind its head.
const BEHIND: f64 = 1200.;
/// Beats kept: more than the widest line shows at the fastest pulse.
const KEPT: usize = 64;
/// Longer than this without a beat is a gap in the readings and not a slow heart.
const GAP: f64 = 2600.;

/// Width of the columns in which the line fades.
const COLUMN: f32 = 4.;

/// Beats on a time line of their own. The app reports how long after the one before each beat
/// came, late and in groups as sensors do. The picture walks along at an even pace.
#[derive(Debug, Default)]
pub(super) struct Beats {
    at: VecDeque<f64>,
    /// When the picture is.
    head: f64,
    /// Since the newest beat was reported.
    since: f64,
}
impl Beats {
    pub(super) fn push(&mut self, interval: f32) {
        if !(interval.is_finite() && interval > 0.) {
            return;
        }
        let first = self.at.is_empty();
        let at = self.at.back().map_or(0., |last| last + f64::from(interval));
        self.at.push_back(at);
        if self.at.len() > KEPT {
            self.at.pop_front();
        }
        self.since = 0.;
        if first || at - self.head > BEHIND * 5. {
            self.head = at;
        }
    }
    /// Shows everything reported so far, with the newest beat just drawn.
    pub(super) fn catch_up(&mut self) {
        if let Some(last) = self.at.back() {
            self.head = last + 300.;
        }
    }
    pub(super) fn clear(&mut self) {
        *self = Self::default();
    }
    pub(super) fn is_empty(&self) -> bool {
        self.at.is_empty()
    }
    pub(super) fn advance(&mut self, dt: f32) {
        let (Some(last), dt) = (self.at.back(), f64::from(dt.max(0.))) else {
            return;
        };
        self.since += dt;
        // Faster or slower by a little until the distance is right. Nobody sees the difference.
        let behind = last + self.since - self.head;
        self.head += dt * (1. + (behind - BEHIND) / 4000.).clamp(0.6, 1.3);
    }
    /// Milliseconds since the beat the picture passed last.
    pub(super) fn since_beat(&self) -> Option<f32> {
        let passed = self.at.iter().rev().find(|at| **at <= self.head)?;
        Some((self.head - passed) as f32)
    }
    /// Whether the next beat is overdue.
    pub(super) fn is_silent(&self) -> bool {
        self.at
            .back()
            .is_none_or(|a| self.head - a > self.usual() * 1.3)
    }
    /// The time between the last two beats.
    fn usual(&self) -> f64 {
        let mut last = self.at.iter().rev();
        match (last.next(), last.next()) {
            (Some(b), Some(a)) => (b - a).clamp(300., GAP),
            _ => 900.,
        }
    }
    /// The height of the line `ago` milliseconds before its head, with 1 for the tip of a beat.
    /// `None` where no beat is near: there the readings are missing.
    fn height(&self, ago: f64) -> Option<f32> {
        let at = self.head - ago;
        let next = self.at.partition_point(|beat| *beat <= at);
        let (before, after) = (next.checked_sub(1).map(|i| self.at[i]), self.at.get(next));
        let near = match (before, after) {
            (Some(a), Some(b)) => b - a <= GAP,
            // The newest one so far. Once the next is overdue, the rest it left goes as well, so
            // that a sensor that fell silent never looks like a heart that did.
            (Some(a), None) => {
                let usual = self.usual();
                self.head - a <= usual * 1.3 || at - a <= usual * 0.55
            }
            (None, _) => false,
        };
        if !near {
            return None;
        }
        let mut y = 0.;
        for i in next.saturating_sub(2)..(next + 2).min(self.at.len()) {
            let beat = self.at[i];
            let room = i.checked_sub(1).map_or(900., |j| beat - self.at[j]);
            y += mark((at - beat) as f32, room.min(1000.) as f32);
        }
        Some(y)
    }
}

/// The mark one beat leaves, a sign for "beat" and not a measurement of the heart: a small rise,
/// the tip, the dip and a soft wave after it, `ms` from the tip, `room` after the beat before.
fn mark(ms: f32, room: f32) -> f32 {
    let bump = |at: f32, wide: f32, high: f32| high * (-((ms - at) / wide).powi(2)).exp();
    bump(-0.19 * room, 34., 0.09)
        + bump(-34., 15., -0.1)
        + bump(0., 20., 1.)
        + bump(40., 18., -0.3)
        + bump(0.28 * room, 62., 0.2)
}

/// How much larger the heart is `ms` after a beat: up at once, then calmly back.
pub(super) fn swell(ms: f32) -> f32 {
    let part = if ms < 110. {
        ms / 110.
    } else {
        1. - ((ms - 110.) / 420.).min(1.)
    };
    smooth(part)
}

/// The outline of a heart as wide as `width` around `center`.
pub(super) fn heart(center: Point, width: f32) -> Vec<Point> {
    const HALF: [[(f32, f32); 4]; 3] = [
        [(0.05, 0.415), (0.27, 0.25), (0.5, 0.08), (0.5, -0.15)],
        [(0.5, -0.31), (0.385, -0.42), (0.25, -0.42), (0.25, -0.42)],
        [(0.25, -0.42), (0.14, -0.42), (0.05, -0.37), (0., -0.29)],
    ];
    let mut half = Vec::with_capacity(48);
    for (i, [a, b, c, d]) in HALF.into_iter().enumerate() {
        // The lobe is written with its last two points in one place, which would be a corner.
        let (a, b, c, d) = if i == 1 {
            ((0.5, -0.15), a, (0.39, -0.42), d)
        } else {
            (a, b, c, d)
        };
        for step in 0..=14 {
            let t = step as f32 / 14.;
            let u = 1. - t;
            let of = |a: f32, b: f32, c: f32, d: f32| {
                u * u * u * a + 3. * u * u * t * b + 3. * u * t * t * c + t * t * t * d
            };
            half.push((of(a.0, b.0, c.0, d.0), of(a.1, b.1, c.1, d.1)));
        }
    }
    let point = |x: f32, y: f32| Point::new(center.x + x * width, center.y + y * width);
    let mut all: Vec<_> = half.iter().map(|(x, y)| point(*x, *y)).collect();
    all.extend(half.iter().rev().map(|(x, y)| point(-x, *y)));
    // The tip is round, on a circle between both sides.
    for i in 0..=6 {
        let turn = 0.86 * (1. - i as f32 / 3.);
        all.push(point(-turn.sin() * 0.066, 0.372 + turn.cos() * 0.066));
    }
    all
}

/// The part of an area from `left` to `right`.
fn between(area: &[Point], left: f32, right: f32) -> Vec<Point> {
    let cut = |area: &[Point], x: f32, side: f32| {
        let mut part = Vec::new();
        let Some(mut a) = area.last().copied() else {
            return part;
        };
        for &b in area {
            let (from, to) = ((a.x - x) * side, (b.x - x) * side);
            if (from < 0.) != (to < 0.) {
                part.push(Point::new(x, a.y + (b.y - a.y) * from / (from - to)));
            }
            if to >= 0. {
                part.push(b);
            }
            a = b;
        }
        part
    };
    cut(&cut(area, left, 1.), right, -1.)
}

/// Colors and widths of the line the beats draw.
pub(super) struct Trace {
    pub ink: Color,
    /// The edge around the line, which keeps its strokes apart.
    pub paper: Color,
    /// Where readings are missing.
    pub gap: Color,
    pub width: f32,
    /// Milliseconds from one side to the other.
    pub span: f32,
    /// The part of the way from the old side on which the line comes out of the paper.
    pub solid: f32,
}
impl Trace {
    fn shown(&self, r: Rect, x: f32) -> f32 {
        smooth((x - r.x) / (r.width * self.solid).max(1.))
    }
    /// Draws the last `span` milliseconds in `r`, newest at the right, and returns the head.
    pub(super) fn paint(&self, c: &mut Canvas<'_>, r: Rect, beats: &Beats) -> Point {
        let base = r.y + r.height * 0.74;
        let high = r.height * 0.66;
        let per = self.span / r.width.max(1.);
        // Close together around each beat, so that every one looks the same wherever it is.
        let mut from: Vec<f32> = (0..=(r.width / 2.) as usize)
            .map(|i| i as f32 * 2.)
            .collect();
        for beat in &beats.at {
            let x = (beats.head - beat) as f32 / per;
            from.extend((-20..=20).map(|i| x + i as f32 * 5. / per));
        }
        from.retain(|x| (0. ..=r.width).contains(x));
        from.sort_by(f32::total_cmp);
        let mut runs = vec![Vec::new()];
        let mut dots = Vec::new();
        for x in from {
            let at = |y: f32| Point::new(r.right() - x, base - y * high);
            match (beats.height(f64::from(x * per)), runs.last_mut()) {
                (Some(y), Some(run)) => run.push(at(y)),
                (None, Some(run)) => {
                    if !run.is_empty() {
                        runs.push(Vec::new());
                    }
                    if dots
                        .last()
                        .is_none_or(|d: &Point| d.x - at(0.).x >= self.width * 3.)
                    {
                        dots.push(at(0.));
                    }
                }
                (_, None) => {}
            }
        }
        // A continuous trace has the same round stroke through every column.
        // Send its centerline with the color steps instead of clipping the
        // outline twice per column. A gap keeps its individual dots below.
        let columns = (r.width / COLUMN).ceil() as usize;
        if c.browser_draws() && runs.len() == 1 && runs[0].len() >= 2 && dots.is_empty() {
            let bounds = Rect::new(r.x, r.y, r.width + self.width * 1.4, r.height);
            let edge = std::iter::once((r.x, bounds.right(), self.paper));
            c.bands(bounds, &runs[0], self.width * 2.8, edge);
            let colors = (0..columns).map(|i| {
                let left = r.x + COLUMN * i as f32;
                let shown = self.shown(r, left + COLUMN * 0.5);
                let right = if i + 1 == columns {
                    bounds.right()
                } else {
                    left + COLUMN
                };
                (left, right, self.paper.mix(self.ink, shown))
            });
            c.bands(bounds, &runs[0], self.width, colors);
            return Point::new(r.right(), base - beats.height(0.).unwrap_or(0.) * high);
        }
        // The line fades by its own color, one narrow column after another. Whole pixels meet
        // without a seam. It is stroked once: a piece of it with few edges is quick to fill.
        let pen = |width: f32| -> Vec<_> {
            let areas = runs.iter().flat_map(|run| stroked(run, width));
            areas.collect()
        };
        let (edge, middle) = (pen(self.width * 2.8), pen(self.width));
        for i in 0..columns {
            let left = r.x + COLUMN * i as f32;
            // The round end of the line reaches out of the last one.
            let wide = if left + COLUMN < r.right() {
                COLUMN
            } else {
                r.right() - left + self.width * 1.4
            };
            let shown = self.shown(r, left + COLUMN * 0.5);
            let (ink, gap) = (
                self.paper.mix(self.ink, shown),
                self.paper.mix(self.gap, shown),
            );
            c.push_clip(Rect::new(left, r.y, wide, r.height));
            for (areas, ink) in [(&edge, self.paper), (&middle, ink)] {
                for area in areas {
                    // A little more than the column, whose edges are cut by the clip.
                    let part = between(area, left - 1., left + wide + 1.);
                    if part.len() > 2 {
                        c.fill_polygon(&part, ink);
                    }
                }
            }
            for dot in dots.iter().filter(|d| (left..left + wide).contains(&d.x)) {
                c.fill_circle(*dot, self.width * 0.5, gap);
            }
            c.pop_clip();
        }
        let now = beats.height(0.).unwrap_or(0.);
        Point::new(r.right(), base - now * high)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_line_shows_a_tip_for_each_reported_beat_and_a_gap_where_none_came() {
        let mut beats = Beats::default();
        for interval in [800., 800., 900., 850.] {
            beats.push(interval);
        }
        beats.catch_up();
        for ago in [300., 1150., 2050., 2850.] {
            assert!(beats.height(ago).is_some_and(|y| y > 0.9), "beat {ago} ago");
        }
        assert!(beats.height(700.).is_some_and(|y| y < 0.3));
        assert_eq!(beats.height(4000.), None);
        assert_eq!(beats.since_beat(), Some(300.));
        // Nothing more arrives: the line ends instead of going on flat.
        for _ in 0..300 {
            beats.advance(16.);
        }
        assert!(beats.is_silent());
        let (last, now) = (beats.at[3], beats.head);
        assert_eq!(beats.height(0.), None);
        assert_eq!(beats.height(now - last - 600.), None);
    }

    #[test]
    fn late_and_early_reports_do_not_make_the_line_jump() {
        let mut beats = Beats::default();
        beats.push(1000.);
        let mut last = beats.head;
        for frame in 1..1200 {
            // A second of beats arrives at once, a little late or early.
            if frame % 125 == 0 {
                beats.push(980.);
                beats.push(1020.);
            }
            beats.advance(16.);
            let step = beats.head - last;
            assert!((9.0..=21.0).contains(&step), "{step} ms in frame {frame}");
            last = beats.head;
        }
    }
}
