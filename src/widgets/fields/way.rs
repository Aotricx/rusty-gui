//! A line that a finger can follow: how long it is, where its parts are, and the place on it that
//! is meant when the pointer is somewhere beside it.
use crate::{Point, Rect};

/// A line through points, measured from its beginning at 0 to its end at 1.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Way {
    points: Vec<Point>,
    /// How far each point is from the beginning.
    far: Vec<f32>,
}
impl Way {
    pub fn new(points: impl IntoIterator<Item = Point>) -> Self {
        let mut way = Self::default();
        for p in points {
            if !(p.x.is_finite() && p.y.is_finite()) {
                continue;
            }
            let far = match (way.points.last(), way.far.last()) {
                (Some(last), Some(far)) => far + (p.x - last.x).hypot(p.y - last.y),
                _ => 0.,
            };
            if way.far.last().is_none_or(|last| far > *last) {
                way.points.push(p);
                way.far.push(far);
            }
        }
        way
    }
    /// The same, measured from left to right and not along the line: half of it is in the middle
    /// between both ends, however it climbs.
    pub fn level(points: impl IntoIterator<Item = Point>) -> Self {
        let mut way = Self::new(points);
        let from = way.points.first().map_or(0., |p| p.x);
        let mut far = f32::NEG_INFINITY;
        for (p, place) in way.points.iter().zip(&mut way.far) {
            far = (p.x - from).max(far + 1e-3);
            *place = far.max(0.);
        }
        way
    }
    /// The first line of an SVG path.
    pub fn svg(path: &str) -> Self {
        let lines = crate::svg::parse_path_data(path).flatten(0.1);
        Self::new(lines.first().map(|l| l.points.clone()).unwrap_or_default())
    }
    pub fn is_empty(&self) -> bool {
        self.points.len() < 2
    }
    pub fn long(&self) -> f32 {
        self.far.last().copied().unwrap_or(0.)
    }
    pub fn bounds(&self) -> Rect {
        let mut all = self.points.iter();
        let Some(first) = all.next() else {
            return Rect::ZERO;
        };
        let (mut a, mut b) = (*first, *first);
        for p in all {
            a = Point::new(a.x.min(p.x), a.y.min(p.y));
            b = Point::new(b.x.max(p.x), b.y.max(p.y));
        }
        Rect::new(a.x, a.y, b.x - a.x, b.y - a.y)
    }
    /// The same line at another place.
    pub fn map(&self, to: impl Fn(Point) -> Point) -> Self {
        Self::new(self.points.iter().map(|p| to(*p)))
    }
    /// The part of the line that `k` lies in, and how far along that part.
    fn part_at(&self, k: f32) -> (usize, f32) {
        let far = k.clamp(0., 1.) * self.long();
        let next = self.far.partition_point(|f| *f <= far);
        let i = next.clamp(1, self.points.len() - 1) - 1;
        let long = self.far[i + 1] - self.far[i];
        (i, ((far - self.far[i]) / long).clamp(0., 1.))
    }
    pub fn at(&self, k: f32) -> Point {
        if self.is_empty() {
            return self.points.first().copied().unwrap_or(Point::ZERO);
        }
        let (i, t) = self.part_at(k);
        let (a, b) = (self.points[i], self.points[i + 1]);
        Point::new(a.x + (b.x - a.x) * t, a.y + (b.y - a.y) * t)
    }
    /// The points from one place to another, with both ends.
    pub fn between(&self, from: f32, to: f32) -> Vec<Point> {
        if self.is_empty() || to <= from {
            return Vec::new();
        }
        let long = self.long();
        let inside = |far: &f32| *far > from * long && *far < to * long;
        let mut line = vec![self.at(from)];
        let middle = self.points.iter().zip(&self.far);
        line.extend(middle.filter(|(_, far)| inside(far)).map(|(p, _)| *p));
        line.push(self.at(to));
        line
    }
    /// The place nearest to `p` between two places, and how far away it is.
    pub fn nearest(&self, p: Point, [from, to]: [f32; 2]) -> (f32, f32) {
        let (long, mut best) = (self.long().max(f32::EPSILON), (from, f32::INFINITY));
        for (pair, far) in self.points.windows(2).zip(self.far.windows(2)) {
            if far[1] < from * long || far[0] > to * long {
                continue;
            }
            let (dx, dy) = (pair[1].x - pair[0].x, pair[1].y - pair[0].y);
            let t = ((p.x - pair[0].x) * dx + (p.y - pair[0].y) * dy) / (dx * dx + dy * dy);
            let k = (far[0] + (far[1] - far[0]) * t.clamp(0., 1.)) / long;
            let k = k.clamp(from, to);
            let at = self.at(k);
            let away = (p.x - at.x).hypot(p.y - at.y);
            if away < best.1 {
                best = (k, away);
            }
        }
        best
    }
    /// Where a pointer has taken what it holds. It was at `k` and moved this many pixels.
    ///
    /// Only the line near the held place counts, so that a pointer that follows a hairpin or a
    /// loop does not fall over to another part that comes close.
    pub fn follow(&self, p: Point, k: f32, moved: f32) -> f32 {
        const LEAST: f32 = 16.;
        let reach = (moved * 1.8).max(LEAST) / self.long().max(1.);
        self.nearest(p, [(k - reach).max(0.), (k + reach).min(1.)])
            .0
    }
}

/// A finger or a pointer that goes along a [`Way`].
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Trace {
    last: Option<Point>,
}
impl Trace {
    /// Takes hold at `p`, or goes on. Gives the place that is meant.
    ///
    /// A press beside the thumb goes to the nearest place. One on the thumb, as far as `grip`
    /// around it, leaves it where it is.
    pub fn go(&mut self, way: &Way, p: Point, k: f32, grip: f32) -> f32 {
        let at = way.at(k);
        let next = match self.last {
            Some(last) => way.follow(p, k, (p.x - last.x).hypot(p.y - last.y)),
            None if (p.x - at.x).hypot(p.y - at.y) <= grip => k,
            None => way.nearest(p, [0., 1.]).0,
        };
        self.last = Some(p);
        next
    }
    pub fn is_on(&self) -> bool {
        self.last.is_some()
    }
    pub fn end(&mut self) {
        self.last = None;
    }
}
