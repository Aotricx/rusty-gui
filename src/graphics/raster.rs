use super::{Fill, FillRule, LineCap, LineJoin, Path, Polyline, Stroke, Transform2D};
use crate::{Color, Pixmap, Point};

/// Fills a path in logical coordinates, implicitly closing open contours.
pub fn fill_path(target: &mut Pixmap, path: &Path, fill: Fill) {
    render(target, path, fill, None, Transform2D::IDENTITY, &[]);
}

/// Strokes a path in logical coordinates, compositing overlaps only once.
pub fn stroke_path(target: &mut Pixmap, path: &Path, stroke: Stroke) {
    render(
        target,
        path,
        Fill::new(stroke.color),
        Some(stroke),
        Transform2D::IDENTITY,
        &[],
    );
}

pub(super) fn render(
    target: &mut Pixmap,
    path: &Path,
    fill: Fill,
    stroke: Option<Stroke>,
    transform: Transform2D,
    clips: &[[Point; 4]],
) {
    if fill.color.a == 0 {
        return;
    }
    let tol = 0.08 / (target.scale_factor * transform.stretch());
    let lines = path.flatten(tol);
    let contours = match stroke {
        Some(s) => expand(lines, s, MITER, tol),
        None => lines.into_iter().map(|l| l.points).collect(),
    };
    scan(target, contours, transform, clips, fill.rule, |_| {
        fill.color
    });
}

/// How far a corner may reach out, in widths of the line.
const MITER: f32 = 4.;

fn offset(p: Point, d: Point, t: f32) -> Point {
    Point::new(p.x + d.x * t, p.y + d.y * t)
}
fn normal(d: Point) -> Point {
    Point::new(-d.y, d.x)
}
fn cross(a: Point, b: Point) -> f32 {
    a.x * b.y - a.y * b.x
}

fn disk(out: &mut Vec<Vec<Point>>, p: Point, r: f32, tol: f32) {
    let angle = (1. - tol / r).clamp(-1., 1.).acos();
    let count = ((std::f32::consts::PI / angle).ceil() as usize)
        .clamp(8, 1024)
        .next_multiple_of(4);
    out.push(
        (0..count)
            .map(|i| {
                let (s, c) = (std::f32::consts::TAU * i as f32 / count as f32).sin_cos();
                Point::new(p.x + r * c, p.y + r * s)
            })
            .collect(),
    );
}

/// The points of an arc strictly between its ends, `steps` pieces turning `angle` from `ray`.
fn between(out: &mut Vec<Point>, center: Point, ray: Point, angle: f32, step: f32) {
    let steps = ((angle.abs() / step).ceil() as usize).clamp(1, 512);
    for i in 1..steps {
        let (s, c) = (angle * i as f32 / steps as f32).sin_cos();
        let d = Point::new(ray.x * c - ray.y * s, ray.x * s + ray.y * c);
        out.push(offset(center, d, 1.));
    }
}

// The outline runs along one side and back along the other. Its winding equals that of one
// clockwise rectangle for each segment and one wedge outside each corner: the edges they
// share cancel. What a round pen covers is nearest to a segment, a corner or an end, so it
// lies in one of them, tight bends and segments that double back included.
fn expand(lines: Vec<Polyline>, style: Stroke, miter: f32, tol: f32) -> Vec<Vec<Point>> {
    use std::f32::consts::{FRAC_PI_4, PI};
    let mut out = Vec::new();
    let r = style.width * 0.5;
    if r <= 0. || !r.is_finite() {
        return out;
    }
    // The widest turn whose chord stays within the tolerance, and no coarser than an octagon.
    let step = (2. * (1. - tol / r).clamp(0., 1.).acos()).clamp(1e-3, FRAC_PI_4);
    // The way back along each outline, kept between contours.
    let mut back = Vec::new();
    for Polyline { mut points, closed } in lines {
        let has_segment = points.len() > 1;
        points.dedup();
        if !closed && has_segment && points.len() == 1 {
            let p = points[0];
            match style.cap {
                LineCap::Butt => {}
                LineCap::Round => disk(&mut out, p, r, tol),
                LineCap::Square => out.push(vec![
                    Point::new(p.x - r, p.y - r),
                    Point::new(p.x + r, p.y - r),
                    Point::new(p.x + r, p.y + r),
                    Point::new(p.x - r, p.y + r),
                ]),
            }
        }
        if closed && points.first() == points.last() {
            points.pop();
        }
        let n = points.len();
        if n < 2 {
            continue;
        }
        // A single straight line with flat ends is its four corners, in the order the outline
        // below would give them. Hatching and tick marks are thousands of these.
        if !closed && n == 2 && style.cap != LineCap::Round {
            let (mut a, mut b) = (points[0], points[1]);
            let (x, y) = (b.x - a.x, b.y - a.y);
            let len = x.hypot(y);
            let d = Point::new(x / len, y / len);
            if style.cap == LineCap::Square {
                (a, b) = (offset(a, d, -r), offset(b, d, r));
            }
            let side = normal(d);
            out.push(vec![
                offset(a, side, -r),
                offset(b, side, -r),
                offset(b, side, r),
                offset(a, side, r),
            ]);
            continue;
        }
        let count = if closed { n } else { n - 1 };
        let direction = |i: usize| {
            let a = points[i];
            let b = points[(i + 1) % n];
            let (x, y) = (b.x - a.x, b.y - a.y);
            let len = x.hypot(y);
            (Point::new(x / len, y / len), len)
        };
        // Offsets against the normal and along it.
        let both = if closed { n + 8 } else { 2 * n + 8 };
        back.reserve(n + 8);
        let mut sides = [Vec::with_capacity(both), std::mem::take(&mut back)];
        let push = |sides: &mut [Vec<Point>; 2], p: Point, normal: Point| {
            sides[0].push(offset(p, normal, -r));
            sides[1].push(offset(p, normal, r));
        };
        for i in 0..count {
            let (d, len) = direction(i);
            let side = normal(d);
            let mut a = points[i];
            let mut b = points[(i + 1) % n];
            if !closed && i == 0 {
                match style.cap {
                    LineCap::Round => {
                        let ray = Point::new(side.x * r, side.y * r);
                        between(&mut sides[0], a, ray, PI, step);
                    }
                    LineCap::Square => a = offset(a, d, -r),
                    LineCap::Butt => {}
                }
                push(&mut sides, a, side);
            }
            if !closed && i + 1 == count {
                if style.cap == LineCap::Square {
                    b = offset(b, d, r);
                }
                push(&mut sides, b, side);
                if style.cap == LineCap::Round {
                    let ray = Point::new(-side.x * r, -side.y * r);
                    between(&mut sides[0], b, ray, PI, step);
                }
                continue;
            }
            let (next, next_len) = direction((i + 1) % count);
            let other = normal(next);
            let along = d.x * next.x + d.y * next.y;
            let angle = cross(d, next).atan2(along);
            // Half of what the inner side of a segment loses to a turn at both of its ends. In a
            // bend tighter than the pen the sides would run backwards and cancel the fill.
            let lost = 2. * r * (cross(d, next) / (1. + along)).abs();
            if angle.abs() <= step.min(0.5) && lost <= len.min(next_len) {
                // Part of a curve: one point at half the turn is as near as the flattening.
                let m = Point::new(side.x + other.x, side.y + other.y);
                let len = m.x.hypot(m.y);
                push(&mut sides, b, Point::new(m.x / len, m.y / len));
                continue;
            }
            push(&mut sides, b, side);
            let (outer, sign) = if angle > 0. { (0, -r) } else { (1, r) };
            match style.join {
                LineJoin::Round => {
                    let ray = Point::new(side.x * sign, side.y * sign);
                    between(&mut sides[outer], b, ray, angle, step);
                }
                // Squared miter ratio = 2 / (1 + cos(turn)).
                LineJoin::Miter if 1. + along >= 2. / (miter * miter) => sides[outer].push(offset(
                    b,
                    Point::new(side.x + other.x, side.y + other.y),
                    sign / (1. + along),
                )),
                LineJoin::Miter | LineJoin::Bevel => {}
            }
            sides[1 - outer].push(b);
            push(&mut sides, b, other);
        }
        let [mut contour, mut returning] = sides;
        returning.reverse();
        if closed {
            out.push(returning);
        } else {
            contour.append(&mut returning);
            back = returning;
        }
        out.push(contour);
    }
    out
}

#[derive(Clone, Copy)]
struct Edge {
    top: f64,
    bottom: f64,
    x: f64,
    slope: f64,
    delta: i32,
    clip: bool,
}
impl Edge {
    fn at(self, y: f64) -> f64 {
        self.x + (y - self.top) * self.slope
    }
}

fn edges(out: &mut Vec<Edge>, points: &[Point], map: Transform2D, clip: bool) {
    if points.len() < 3 {
        return;
    }
    let mut a = map.transform_point(points[points.len() - 1]);
    for p in points {
        let b = map.transform_point(*p);
        if a.y != b.y && [a.x, a.y, b.x, b.y].iter().all(|x| x.is_finite()) {
            let (u, v, delta) = if a.y < b.y { (a, b, 1) } else { (b, a, -1) };
            let (top, bottom) = (f64::from(u.y), f64::from(v.y));
            out.push(Edge {
                top,
                bottom,
                x: u.x.into(),
                slope: (f64::from(v.x) - f64::from(u.x)) / (bottom - top),
                delta,
                clip,
            });
        }
        a = b;
    }
}

// Integral of clamp(x(t), 0, 1) for a linear edge over a unit time interval.
// The sloped region contributes a trapezoid and the saturated region a rectangle.
fn integral(a: f64, b: f64) -> f64 {
    let (lo, hi) = (a.min(b), a.max(b));
    if hi <= 0. {
        return 0.;
    }
    if lo >= 1. {
        return 1.;
    }
    if lo >= 0. && hi <= 1. {
        return (lo + hi) * 0.5;
    }
    let (l, h) = (lo.max(0.), hi.min(1.));
    ((h - l) * (l + h) * 0.5 + (hi - 1.).max(0.)) / (hi - lo)
}

// Adds the part of a slab that its two edges cross. `left` and `right` say where each edge
// stands at the top and bottom of the slab; `first` is the column of the first pixel.
#[inline(always)]
fn crossed(pixels: &mut [f64], first: usize, height: f64, left: (f64, f64), right: (f64, f64)) {
    for (i, pixel) in pixels.iter_mut().enumerate() {
        let x = (first + i) as f64;
        *pixel += height * (integral(right.0 - x, right.1 - x) - integral(left.0 - x, left.1 - x));
    }
}

// Pixels between both edges take the whole slab, so in a wide span only the ends need the
// integral. Kept out of line: every row of a thin line goes past it.
#[inline(never)]
fn wide(pixels: &mut [f64], first: usize, height: f64, left: (f64, f64), right: (f64, f64)) {
    let stop = first + pixels.len();
    let solid = (left.0.max(left.1).ceil() as usize).clamp(first, stop);
    let after = (right.0.min(right.1).floor().max(0.) as usize).clamp(solid, stop);
    let (ramp, rest) = pixels.split_at_mut(solid - first);
    let (inner, fall) = rest.split_at_mut(after - solid);
    crossed(ramp, first, height, left, right);
    for pixel in inner {
        *pixel += height;
    }
    crossed(fall, after, height, left, right);
}

// Adds the slab between two edges to the row's coverage and returns the columns it wrote.
// This runs for every row of every shape, and most spans of a thin line are a few pixels
// wide, so it has to stay small enough to be built into the scan, with no test in its loop.
#[inline]
fn span(row: &mut [f64], left: Edge, right: Edge, y: f64, end: f64) -> (usize, usize) {
    let l = (left.at(y), left.at(end));
    let r = (right.at(y), right.at(end));
    let start = l.0.min(l.1).floor() as usize;
    let stop = (r.0.max(r.1).ceil() as usize).min(row.len());
    let pixels = row.get_mut(start..stop).unwrap_or_default();
    // Finding the solid middle costs about as much as working out a few pixels.
    if pixels.len() > 8 {
        wide(pixels, start, end - y, l, r);
    } else {
        crossed(pixels, start, end - y, l, r);
    }
    (start, stop)
}

/// Most edges or slabs one scanline resolves exactly. Past it the work grows with the cube of
/// the edge count, so the row is sampled on fixed sub-scanlines instead.
const MAX_SLABS: usize = 256;
const SUB_SCANLINES: u32 = 16;

fn sample(y: f64, ys: &mut Vec<f64>) {
    ys.clear();
    ys.extend((0..=SUB_SCANLINES).map(|i| y + f64::from(i) / f64::from(SUB_SCANLINES)));
}

// Split at every order change. Bounding the horizontal extent avoids
// comparing disjoint edges even on densely populated scanlines.
// Returns whether the row is too dense for that and `ys` holds sub-scanlines.
fn cuts(active: &mut [Edge], y: f64, ys: &mut Vec<f64>) -> bool {
    if active.len() > MAX_SLABS {
        sample(y, ys);
        return true;
    }
    let range = |e: Edge| {
        let a = e.at(y.max(e.top));
        let b = e.at((y + 1.).min(e.bottom));
        (a.min(b), a.max(b))
    };
    active.sort_unstable_by(|a, b| range(*a).0.total_cmp(&range(*b).0));
    ys.clear();
    ys.extend([y, y + 1.]);
    for (i, &a) in active.iter().enumerate() {
        if a.top > y {
            ys.push(a.top);
        }
        if a.bottom < y + 1. {
            ys.push(a.bottom);
        }
        let max = range(a).1;
        for &b in &active[i + 1..] {
            if range(b).0 > max {
                break;
            }
            let top = a.top.max(b.top).max(y);
            let bottom = a.bottom.min(b.bottom).min(y + 1.);
            if top < bottom && a.slope != b.slope {
                let hit = top + (b.at(top) - a.at(top)) / (a.slope - b.slope);
                if hit > top && hit < bottom {
                    ys.push(hit);
                }
            }
        }
    }
    ys.sort_unstable_by(f64::total_cmp);
    ys.dedup();
    let dense = ys.len() > MAX_SLABS + 1;
    if dense {
        sample(y, ys);
    }
    dense
}

pub(super) fn scan(
    target: &mut Pixmap,
    contours: Vec<Vec<Point>>,
    map: Transform2D,
    clips: &[[Point; 4]],
    rule: FillRule,
    color: impl Fn(Point) -> Color,
) {
    let s = target.scale_factor;
    let device = Transform2D::scale(s, s);
    let mut all = Vec::new();
    for contour in contours {
        edges(&mut all, &contour, map.then(device), false);
    }
    if all.is_empty() {
        return;
    }
    // Clip rectangles are normalized to the same winding by Frame.
    for clip in clips {
        edges(&mut all, clip, device, true);
    }
    let (width, height) = (target.width, target.height);
    rows(all, width, height, rule, clips.len(), |py, row, span| {
        for x in span {
            let Some(area) = row.get_mut(x) else { break };
            let coverage = std::mem::take(area);
            if coverage <= 0. {
                continue;
            }
            let p = Point::new((x as f32 + 0.5) / s, (py as f32 + 0.5) / s);
            let src = color(p).with_alpha(coverage as f32);
            if src.a == 0 {
                continue;
            }
            let c = if src.a == 255 {
                src
            } else {
                src.blend_over(target.pixel(x as u32, py))
            };
            let index = (py as usize * target.width as usize + x) * 4;
            target.data[index..index + 4].copy_from_slice(&[c.r, c.g, c.b, c.a]);
        }
    });
}

/// The pixels of a surface of `width` by `height` that a filled area covers, as runs of a row with
/// the same coverage: `each(y, from, to, coverage)`. The corners are in physical pixels.
pub(crate) fn polygon_runs(
    corners: &[Point],
    (width, height): (u32, u32),
    mut each: impl FnMut(u32, u32, u32, f32),
) {
    let mut all = Vec::new();
    edges(&mut all, corners, Transform2D::IDENTITY, false);
    rows(all, width, height, FillRule::NonZero, 0, |py, row, span| {
        let mut run = (span.start, 0.);
        let mut last = 0.;
        for x in span.clone() {
            let Some(area) = row.get_mut(x) else { break };
            let area = std::mem::take(area);
            // Most pixels are inside, where one is as the other.
            if area == last {
                continue;
            }
            last = area;
            // Sums of slabs differ in their last bits inside an area.
            let coverage = ((area * 255.).round() / 255.) as f32;
            if coverage != run.1 {
                if run.1 > 0. {
                    each(py, run.0 as u32, x as u32, run.1);
                }
                run = (x, coverage);
            }
        }
        let end = span.end.min(row.len());
        if run.1 > 0. && end > run.0 {
            each(py, run.0 as u32, end as u32, run.1);
        }
    });
}

/// The rows of a surface of `width` by `height` that contours in physical pixels cover: the first
/// column that has something, and how much of each pixel from there is covered.
pub(crate) fn contour_rows(
    contours: &[Vec<Point>],
    (width, height): (u32, u32),
    rule: FillRule,
    mut each: impl FnMut(u32, u32, &[f64]),
) {
    let mut all = Vec::new();
    for contour in contours {
        edges(&mut all, contour, Transform2D::IDENTITY, false);
    }
    all.retain(|e| e.bottom > 0. && e.top < f64::from(height));
    rows(all, width, height, rule, 0, |y, row, span| {
        if let Some(part) = row.get_mut(span.clone()) {
            each(y, span.start as u32, part);
            part.fill(0.);
        }
    });
}

/// The contours that a pen drawing along `lines` covers. A corner sharper than `miter` times the
/// width is cut off.
pub(crate) fn pen_contours(
    lines: Vec<Polyline>,
    pen: Stroke,
    miter: f32,
    tolerance: f32,
) -> Vec<Vec<Point>> {
    expand(lines, pen, miter, tolerance)
}

/// Sweeps the edges and gives each row that something covers, with the part of it that may have
/// coverage. `each` leaves that part of the row at zero.
fn rows(
    mut all: Vec<Edge>,
    width: u32,
    height: u32,
    rule: FillRule,
    clips: usize,
    mut each: impl FnMut(u32, &mut [f64], std::ops::Range<usize>),
) {
    all.sort_unstable_by(|a, b| a.top.total_cmp(&b.top));
    let Some(first) = all.first() else {
        return;
    };
    let first = first.top.floor() as u32;
    // Coverage is gathered only as far as the shape reaches: clearing the whole width of a
    // window for every tick mark would cost more than drawing it.
    let reach = all
        .iter()
        .filter(|e| !e.clip)
        .fold(0f64, |m, e| m.max(e.at(e.top)).max(e.at(e.bottom)));
    // The cast holds an enormous reach at the largest number, so the addition must too.
    let reach = (reach.ceil() as usize).saturating_add(1);
    let mut row = vec![0.; reach.min(width as usize)];
    let mut active = Vec::<Edge>::new();
    let mut sorted = Vec::new();
    let mut ys = Vec::new();
    let mut remaining = &all[..];
    for py in first..height {
        let y = f64::from(py);
        active.retain(|e| e.bottom > y);
        while let Some((&e, rest)) = remaining.split_first() {
            if e.top >= y + 1. {
                break;
            }
            if e.bottom > y {
                active.push(e);
            }
            remaining = rest;
        }
        if active.is_empty() {
            if remaining.is_empty() {
                break;
            }
            continue;
        }
        let sampled = cuts(&mut active, y, &mut ys);
        // Each slab has a fixed ordering, hence is a union of trapezoids.
        let mut start = row.len();
        let mut stop = 0;
        for pair in ys.windows(2) {
            let (top, bottom) = (pair[0], pair[1]);
            let mid = (top + bottom) * 0.5;
            sorted.clear();
            sorted.extend(
                active
                    .iter()
                    .copied()
                    .filter(|e| e.top <= mid && mid < e.bottom),
            );
            sorted.sort_unstable_by(|a, b| a.at(mid).total_cmp(&b.at(mid)));
            let (mut winding, mut clip_depth) = (0i32, 0i32);
            let mut left = None;
            for &e in &sorted {
                if e.clip {
                    clip_depth += e.delta;
                } else {
                    winding += e.delta;
                }
                let inside = match rule {
                    FillRule::NonZero => winding != 0,
                    FillRule::EvenOdd => winding & 1 != 0,
                } && clip_depth.unsigned_abs() as usize == clips;
                if inside {
                    left.get_or_insert(e);
                } else if let Some(l) = left.take() {
                    let (from, to) = if sampled {
                        // Edges cross inside a sub-scanline, and a shallow one extended to
                        // the slab's ends would leave its own segment: hold both upright.
                        let upright = |edge: Edge| Edge {
                            x: edge.at(mid),
                            slope: 0.,
                            ..edge
                        };
                        span(&mut row, upright(l), upright(e), top, bottom)
                    } else {
                        span(&mut row, l, e, top, bottom)
                    };
                    start = start.min(from);
                    stop = stop.max(to);
                }
            }
        }
        if start < stop {
            each(py, &mut row, start..stop.min(width as usize));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_scanline_of_crossing_chords_is_sampled_not_split_at_every_crossing() {
        let mut all = Vec::new();
        for i in 0..2_000 {
            let x = i as f32;
            let chord = [
                Point::new(x, -1.),
                Point::new(2_000. - x, 2.),
                Point::new(2_001. - x, 2.),
            ];
            edges(&mut all, &chord, Transform2D::IDENTITY, false);
        }
        let mut ys = Vec::new();
        assert!(cuts(&mut all, 0., &mut ys));
        assert_eq!(ys.len(), SUB_SCANLINES as usize + 1);

        // Below the limit every crossing still gets its own slab.
        assert!(!cuts(&mut all[..16], 0., &mut ys));
        assert!(ys.len() > 2);
    }

    #[test]
    fn round_joints_cover_what_a_disk_at_every_point_would() {
        let mut path = super::super::PathBuilder::new();
        // A loop tighter than the pen, a sharp corner and a line that doubles back.
        path.move_to(Point::new(14., 40.))
            .cubic_to(
                Point::new(20., 8.),
                Point::new(26., 8.),
                Point::new(22., 40.),
            )
            .line_to(Point::new(50., 14.))
            .line_to(Point::new(44., 46.))
            .line_to(Point::new(44., 30.));
        let path = path.build();
        let stroke = Stroke {
            width: 9.,
            color: Color::WHITE,
            join: LineJoin::Round,
            cap: LineCap::Round,
        };
        let mut wedges = Pixmap::new(64, 60, 1.);
        stroke_path(&mut wedges, &path, stroke);

        let mut disks = Pixmap::new(64, 60, 1.);
        let tol = 0.01;
        let lines = path.flatten(tol);
        let mut contours = expand(
            lines.clone(),
            Stroke {
                join: LineJoin::Bevel,
                ..stroke
            },
            MITER,
            tol,
        );
        for p in lines.iter().flat_map(|l| &l.points) {
            disk(&mut contours, *p, 4.5, tol);
        }
        scan(
            &mut disks,
            contours,
            Transform2D::IDENTITY,
            &[],
            FillRule::NonZero,
            |_| Color::WHITE,
        );
        for y in 0..60 {
            for x in 0..64 {
                let (a, b) = (wedges.pixel(x, y).a, disks.pixel(x, y).a);
                assert!(a.abs_diff(b) <= 40, "{x},{y}: {a} instead of {b}");
            }
        }
    }

    #[test]
    fn a_pen_wider_than_the_bend_leaves_no_hole() {
        let stroke = |path: &Path, width, join, cap| {
            let mut target = Pixmap::new(64, 64, 2.);
            let color = Color::WHITE;
            stroke_path(
                &mut target,
                path,
                Stroke {
                    width,
                    color,
                    join,
                    cap,
                },
            );
            target
        };
        let at = |radius: f32, t: f32| Point::new(32. + radius * t.cos(), 32. + radius * t.sin());
        for join in [LineJoin::Round, LineJoin::Miter, LineJoin::Bevel] {
            for cap in [LineCap::Butt, LineCap::Round, LineCap::Square] {
                // Circles from curves and from many points, all smaller than the pen's radius.
                for (radius, width) in [(2., 6.), (2., 16.), (6., 14.)] {
                    let circle = super::super::PathBuilder::new()
                        .circle(Point::new(32., 32.), radius)
                        .build();
                    let mut dense = super::super::PathBuilder::new();
                    dense.move_to(at(radius, 0.));
                    for i in 1..300 {
                        dense.line_to(at(radius, std::f32::consts::TAU * i as f32 / 300.));
                    }
                    for path in [circle, dense.close().build()] {
                        let target = stroke(&path, width, join, cap);
                        let solid = radius + width * 0.5 - 1.;
                        for y in 0..128 {
                            for x in 0..128 {
                                let (dx, dy) = (x as f32 / 2. - 32., y as f32 / 2. - 32.);
                                if dx.hypot(dy) < solid {
                                    let a = target.pixel(x, y).a;
                                    assert!(a > 250, "{radius} {width} {join:?} {x},{y}: {a}");
                                }
                            }
                        }
                    }
                }
                // A straight line that ends in a tight turn: the pen sweeps over its center.
                let mut path = super::super::PathBuilder::new();
                path.move_to(Point::new(8., 30.));
                for i in 0..=60 {
                    path.line_to(at(2., (i as f32 / 60. - 1.) * std::f32::consts::FRAC_PI_2));
                }
                let target = stroke(&path.build(), 12., join, cap);
                assert!(target.pixel(60, 66).a > 250, "{join:?} {cap:?}");
            }
        }
    }

    // What `span` leaves out for speed must be what the integral would have said anyway.
    #[test]
    fn a_span_of_any_width_covers_what_the_integral_of_every_pixel_would() {
        let mut seed = 1u64;
        let mut next = move |from: f64, to: f64| {
            seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
            from + (to - from) * ((seed >> 11) as f64 / (1u64 << 53) as f64)
        };
        let edge = |x: f64, slope: f64| Edge {
            top: 0.,
            bottom: 1.,
            x,
            slope,
            delta: 1,
            clip: false,
        };
        for n in 0..20_000 {
            // Narrow and wide spans, upright and slanting edges, partly and wholly outside.
            let widest = [0.5, 3., 6., 40.][n % 4];
            let lean = [0., 0.3, 5., 30.][n / 4 % 4];
            let at = next(-8., 40.);
            let left = edge(at, next(-lean, lean));
            let right = edge(at + next(0., widest), next(-lean, lean));
            let (y, end) = (next(0., 0.5), next(0.5, 1.));
            let mut row = [0.; 32];
            let written = span(&mut row, left, right, y, end);
            let (l0, l1) = (left.at(y), left.at(end));
            let (r0, r1) = (right.at(y), right.at(end));
            let start = l0.min(l1).floor() as usize;
            let stop = r0.max(r1).ceil() as usize;
            // The scan reads back and clears only these columns.
            assert_eq!(written, (start, stop.min(row.len())), "case {n}");
            for (i, got) in row.iter().enumerate() {
                let x = i as f64;
                let want = if i >= start && i < stop {
                    (end - y) * (integral(r0 - x, r1 - x) - integral(l0 - x, l1 - x))
                } else {
                    0.
                };
                assert_eq!(*got, want, "case {n}, pixel {i}");
            }
        }
    }

    #[test]
    fn a_shape_reaching_past_every_number_is_cut_at_the_edge() {
        let mut target = Pixmap::new(8, 4, 1.);
        let far = 1e30;
        let square = vec![
            Point::new(2., 0.),
            Point::new(far, 0.),
            Point::new(far, 4.),
            Point::new(2., 4.),
        ];
        scan(
            &mut target,
            vec![square],
            Transform2D::IDENTITY,
            &[],
            FillRule::NonZero,
            |_| Color::WHITE,
        );
        assert_eq!(target.pixel(7, 2), Color::WHITE);
        assert_eq!(target.pixel(1, 2), Color::TRANSPARENT);
    }

    #[test]
    fn a_dense_row_still_covers_what_it_should() {
        let mut target = Pixmap::new(16, 4, 1.);
        // Two hundred identical squares exceed the exact limit and union to one square.
        let square = vec![
            Point::new(2., 0.),
            Point::new(10., 0.),
            Point::new(10., 4.),
            Point::new(2., 4.),
        ];
        scan(
            &mut target,
            vec![square; 200],
            Transform2D::IDENTITY,
            &[],
            FillRule::NonZero,
            |_| Color::WHITE,
        );
        assert_eq!(target.pixel(5, 2), Color::WHITE);
        assert_eq!(target.pixel(12, 2), Color::TRANSPARENT);
    }
}
