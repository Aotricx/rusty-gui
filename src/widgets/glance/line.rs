//! Lines with round corners that know how far along them a place is, and calm motion for them.
use crate::prelude::*;

pub(in crate::widgets) fn add(a: Point, b: Point) -> Point {
    Point::new(a.x + b.x, a.y + b.y)
}
pub(in crate::widgets) fn sub(a: Point, b: Point) -> Point {
    Point::new(a.x - b.x, a.y - b.y)
}
pub(in crate::widgets) fn times(a: Point, k: f32) -> Point {
    Point::new(a.x * k, a.y * k)
}
pub(in crate::widgets) fn length(a: Point) -> f32 {
    a.x.hypot(a.y)
}
/// `a` with length one, or up when it has none.
pub(in crate::widgets) fn unit(a: Point) -> Point {
    let n = length(a);
    if n > 1e-6 {
        times(a, 1. / n)
    } else {
        Point::new(0., -1.)
    }
}
/// Turns `a` clockwise on the screen.
pub(in crate::widgets) fn rotated(a: Point, radians: f32) -> Point {
    let (sin, cos) = radians.sin_cos();
    Point::new(a.x * cos - a.y * sin, a.x * sin + a.y * cos)
}
/// A direction on a clock face: 0 is up, a quarter turn is right.
pub(in crate::widgets) fn toward(radians: f32) -> Point {
    let (sin, cos) = radians.sin_cos();
    Point::new(sin, -cos)
}

/// An open line. Every point carries its distance from the start.
#[derive(Clone, Debug, Default)]
pub(in crate::widgets) struct Line {
    pub points: Vec<Point>,
    pub at: Vec<f32>,
}
impl Line {
    /// Points that are not finite or repeat the one before are left out.
    pub fn new(points: impl IntoIterator<Item = Point>) -> Self {
        let mut line = Self::default();
        let mut far = 0.;
        for p in points {
            if !(p.x.is_finite() && p.y.is_finite()) {
                continue;
            }
            if let Some(&last) = line.points.last() {
                let step = length(sub(p, last));
                if step <= 1e-4 {
                    continue;
                }
                far += step;
            }
            line.points.push(p);
            line.at.push(far);
        }
        line
    }
    pub fn length(&self) -> f32 {
        self.at.last().copied().unwrap_or(0.)
    }
    pub fn is_empty(&self) -> bool {
        self.points.len() < 2
    }
    /// The same line with its corners cut round. The distances stay those of the original, so a
    /// place on one is the same place on the other.
    pub fn rounded(&self, radius: f32) -> Self {
        let n = self.points.len();
        if n < 3 || radius <= 0. {
            return self.clone();
        }
        let mut out = Self {
            points: vec![self.points[0]],
            at: vec![0.],
        };
        for i in 1..n - 1 {
            let (a, b, c) = (self.points[i - 1], self.points[i], self.points[i + 1]);
            let (back, on) = (unit(sub(a, b)), unit(sub(c, b)));
            let straight = back.x * on.x + back.y * on.y;
            let room = (self.at[i] - self.at[i - 1]).min(self.at[i + 1] - self.at[i]) * 0.5;
            // How far before the corner a circle of this radius leaves the line.
            let half = ((1. + straight) * 0.5).max(0.).sqrt();
            let sine = ((1. - straight) * 0.5).max(0.).sqrt();
            let cut = (radius * half / sine.max(1e-3)).min(room);
            if cut < 1e-3 {
                out.points.push(b);
                out.at.push(self.at[i]);
                continue;
            }
            let (from, to) = (add(b, times(back, cut)), add(b, times(on, cut)));
            let radius = cut * sine / half.max(1e-3);
            let middle = add(b, times(unit(add(back, on)), cut / half.max(1e-3)));
            let start = sub(from, middle);
            let end = sub(to, middle);
            let sweep =
                (start.x * end.y - start.y * end.x).atan2(start.x * end.x + start.y * end.y);
            let steps = (sweep.abs() * 8.).ceil().max(2.) as usize;
            for j in 0..=steps {
                let t = j as f32 / steps as f32;
                let spoke = times(unit(rotated(start, sweep * t)), radius);
                out.points.push(add(middle, spoke));
                out.at.push(self.at[i] + cut * (2. * t - 1.));
            }
        }
        out.points.push(self.points[n - 1]);
        out.at.push(self.length());
        out
    }
    fn segment(&self, far: f32) -> usize {
        let next = self.at.partition_point(|&a| a <= far);
        next.clamp(1, self.points.len().max(2) - 1) - 1
    }
    /// The place at a distance from the start, and the direction there.
    pub fn place(&self, far: f32) -> (Point, Point) {
        if self.is_empty() {
            return (
                self.points.first().copied().unwrap_or(Point::ZERO),
                Point::new(0., -1.),
            );
        }
        let i = self.segment(far);
        let (a, b) = (self.points[i], self.points[i + 1]);
        let step = (self.at[i + 1] - self.at[i]).max(1e-6);
        let t = ((far - self.at[i]) / step).clamp(0., 1.);
        (add(a, times(sub(b, a), t)), unit(sub(b, a)))
    }
    /// The points between two distances, with both ends.
    pub fn between(&self, from: f32, to: f32) -> Vec<Point> {
        let (from, to) = (from.max(0.), to.min(self.length()));
        if self.is_empty() || to <= from {
            return Vec::new();
        }
        let mut out = vec![self.place(from).0];
        let inner = self.points.iter().zip(&self.at);
        out.extend(inner.filter(|&(_, &a)| a > from && a < to).map(|(&p, _)| p));
        out.push(self.place(to).0);
        out
    }
}

/// The outline of a pen of `width` drawn along `points`, round at both ends if `round`.
pub(in crate::widgets) fn ribbon(points: &[Point], width: f32, round: bool) -> Vec<Point> {
    let n = points.len();
    if n < 2 {
        return Vec::new();
    }
    let half = width * 0.5;
    let side = |d: Point| Point::new(-d.y, d.x);
    let direction = |i: usize| unit(sub(points[i + 1], points[i]));
    let mut left = Vec::with_capacity(n * 2 + 20);
    let mut right = Vec::with_capacity(n);
    for (i, &p) in points.iter().enumerate() {
        let before = if i > 0 {
            direction(i - 1)
        } else {
            direction(0)
        };
        let after = if i + 1 < n { direction(i) } else { before };
        let (a, b) = (side(before), side(after));
        let middle = unit(add(a, b));
        let cos = middle.x * a.x + middle.y * a.y;
        let off = times(middle, half / cos.max(0.5));
        left.push(add(p, off));
        right.push(sub(p, off));
    }
    let cap = |out: &mut Vec<Point>, center: Point, from: Point| {
        if round {
            for i in 1..10 {
                let turn = -std::f32::consts::PI * i as f32 / 10.;
                out.push(add(center, rotated(from, turn)));
            }
        }
    };
    let last = side(direction(n - 2));
    cap(&mut left, points[n - 1], times(last, half));
    left.extend(right.into_iter().rev());
    let first = side(direction(0));
    cap(&mut left, points[0], times(first, -half));
    left
}

/// Draws a pen along a line. A long line is drawn only where it comes near `view`.
pub(in crate::widgets) fn stroke(
    c: &mut Canvas<'_>,
    points: &[Point],
    (width, round): (f32, bool),
    color: Color,
    view: Rect,
) {
    let near = view.inflate(width + 2.);
    let touches = |a: Point, b: Point| {
        a.x.max(b.x) >= near.x
            && a.x.min(b.x) <= near.right()
            && a.y.max(b.y) >= near.y
            && a.y.min(b.y) <= near.bottom()
    };
    let mut start = 0;
    while start + 1 < points.len() {
        if !touches(points[start], points[start + 1]) {
            start += 1;
            continue;
        }
        let mut end = start + 1;
        while end + 1 < points.len() && touches(points[end], points[end + 1]) {
            end += 1;
        }
        c.fill_polygon(&ribbon(&points[start..=end], width, round), color);
        start = end;
    }
}

/// Dots or dashes along a line.
pub(in crate::widgets) fn dashes(
    c: &mut Canvas<'_>,
    line: &Line,
    (width, dash, gap): (f32, f32, f32),
    color: Color,
) {
    let mut far = 0.;
    while far < line.length() && dash + gap > 0.5 {
        let part = line.between(far, far + dash);
        c.fill_polygon(&ribbon(&part, width, true), color);
        far += dash + gap;
    }
}

/// The corners of a shape cut round, for shapes whose corners do not come close to each other.
pub(in crate::widgets) fn soft_shape(corners: &[Point], radius: f32) -> Vec<Point> {
    let n = corners.len();
    let mut out = Vec::with_capacity(n * 6);
    for i in 0..n {
        let (a, b, d) = (corners[(i + n - 1) % n], corners[i], corners[(i + 1) % n]);
        let (back, on) = (sub(a, b), sub(d, b));
        let cut = radius.min(length(back) * 0.45).min(length(on) * 0.45);
        let (from, to) = (add(b, times(unit(back), cut)), add(b, times(unit(on), cut)));
        for j in 0..=6 {
            let t = j as f32 / 6.;
            let p = add(
                times(from, (1. - t) * (1. - t)),
                times(b, 2. * t * (1. - t)),
            );
            out.push(add(p, times(to, t * t)));
        }
    }
    out
}

/// A value that travels evenly from one reading to the next, so that something that moves in the
/// world does not jump on the screen.
#[derive(Clone, Copy, Debug, Default)]
pub(in crate::widgets) struct Glide {
    from: f32,
    to: f32,
    elapsed: f32,
    lasts: f32,
}
impl Glide {
    pub fn at(value: f32) -> Self {
        Self {
            from: value,
            to: value,
            elapsed: 0.,
            lasts: 0.,
        }
    }
    pub fn value(&self) -> f32 {
        if self.elapsed >= self.lasts {
            return self.to;
        }
        self.from + (self.to - self.from) * self.elapsed / self.lasts
    }
    pub fn target(&self) -> f32 {
        self.to
    }
    pub fn is_moving(&self) -> bool {
        self.elapsed < self.lasts && self.from != self.to
    }
    pub fn go(&mut self, to: f32, lasts: f32) {
        *self = Self {
            from: self.value(),
            to,
            elapsed: 0.,
            lasts,
        };
    }
    pub fn advance(&mut self, dt: f32, motion: &Motion) {
        self.elapsed += dt.max(0.);
        if motion.reduced {
            self.elapsed = self.lasts;
        }
    }
}

/// How much of the way is left after `dt` for something that follows its target softly.
pub(in crate::widgets) fn lag(dt: f32, motion: &Motion) -> f32 {
    if motion.reduced {
        0.
    } else {
        (-dt.max(0.) / (motion.normal_ms * 0.6).max(1.)).exp()
    }
}
/// The shortest way from one direction to another.
pub(in crate::widgets) fn turn_between(from: f32, to: f32) -> f32 {
    use std::f32::consts::{PI, TAU};
    (to - from + PI).rem_euclid(TAU) - PI
}

/// Points of a circle's edge between two directions of a clock face, clockwise.
pub(in crate::widgets) fn arc(center: Point, radius: f32, from: f32, to: f32) -> Vec<Point> {
    let steps = ((to - from).abs() * radius * 0.25).clamp(6., 160.) as usize;
    (0..=steps)
        .map(|i| {
            let angle = from + (to - from) * i as f32 / steps as f32;
            add(center, times(toward(angle), radius))
        })
        .collect()
}

/// A smooth line through all of `points`, which go from left to right. It never swings past them.
pub(in crate::widgets) fn smooth(points: &[Point]) -> Vec<Point> {
    let n = points.len();
    if n < 3 {
        return points.to_vec();
    }
    let slope = |i: usize| {
        let d = sub(points[i + 1], points[i]);
        d.y / d.x.max(1e-4)
    };
    let tangent = |i: usize| {
        if i == 0 || i + 1 == n {
            return 0.;
        }
        let (a, b) = (slope(i - 1), slope(i));
        if a * b <= 0. {
            0.
        } else {
            2. * a * b / (a + b)
        }
    };
    let mut out = vec![points[0]];
    for i in 0..n - 1 {
        let (a, b) = (points[i], points[i + 1]);
        let wide = b.x - a.x;
        let (m, k) = (tangent(i) * wide, tangent(i + 1) * wide);
        let steps = (wide / 2.).clamp(1., 12.) as usize;
        for j in 1..=steps {
            let t = j as f32 / steps as f32;
            let (t2, t3) = (t * t, t * t * t);
            let y = (2. * t3 - 3. * t2 + 1.) * a.y
                + (t3 - 2. * t2 + t) * m
                + (3. * t2 - 2. * t3) * b.y
                + (t3 - t2) * k;
            out.push(Point::new(a.x + wide * t, y));
        }
    }
    out
}

/// Paints the area under `line` down to `floor`, stronger at the line than at the floor.
pub(in crate::widgets) fn area(c: &mut Canvas<'_>, line: &[Point], floor: f32, color: Color) {
    let (Some(first), Some(last)) = (line.first(), line.last()) else {
        return;
    };
    let mut shape = line.to_vec();
    shape.push(Point::new(last.x, floor));
    shape.push(Point::new(first.x, floor));
    let top = line.iter().fold(floor, |y, p| y.min(p.y));
    // Strips end on whole device pixels, or each border would be painted twice.
    let scale = c.scale_factor().max(1.);
    let snap = |y: f32| (y * scale).round() / scale;
    let steps = ((floor - top) / 2.).clamp(1., 64.) as usize;
    let at = |i: usize| snap(top + (floor - top) * i as f32 / steps as f32);
    let left = first.x.floor();
    let wide = last.x.ceil() - left;
    let ink = |i: usize| {
        let t = 1. - (i as f32 + 0.5) / steps as f32;
        color.with_opacity(0.03 + 0.27 * t)
    };
    // A chart has one outline. Send it once with its pixel-snapped bands.
    if c.browser_draws() && steps > 1 {
        let bounds = Rect::new(left, at(0), wide, at(steps) - at(0));
        let mut bytes = Vec::with_capacity(shape.len() * 8 + steps * 12);
        for point in &shape {
            bytes.extend(point.x.to_le_bytes());
            bytes.extend(point.y.to_le_bytes());
        }
        for i in 0..steps {
            let color = ink(i);
            bytes.extend(at(i).to_le_bytes());
            bytes.extend(at(i + 1).to_le_bytes());
            bytes.extend([color.b, color.g, color.r, color.a]);
        }
        c.drawing(
            crate::platform::portable::drawing::Drawing::Bands(shape.len() as u32, bytes),
            bounds,
            1.,
        );
        return;
    }
    for i in 0..steps {
        let (y, end) = (at(i), at(i + 1));
        c.push_clip(Rect::new(left, y, wide, end - y));
        c.fill_polygon(&shape, ink(i));
        c.pop_clip();
    }
}
