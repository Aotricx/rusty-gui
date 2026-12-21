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
        Some(s) => expand(lines, s, tol),
        None => lines.into_iter().map(|l| l.points).collect(),
    };
    scan(target, contours, transform, clips, fill.rule, |_| {
        fill.color
    });
}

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

// All parts wind clockwise. Their nonzero union includes the interior of
// tight bends even when offsets intersect or a segment doubles back.
fn expand(lines: Vec<Polyline>, style: Stroke, tol: f32) -> Vec<Vec<Point>> {
    let mut out = Vec::new();
    let r = style.width * 0.5;
    if r <= 0. || !r.is_finite() {
        return out;
    }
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
        let count = if closed { n } else { n - 1 };
        let direction = |i: usize| {
            let a = points[i];
            let b = points[(i + 1) % n];
            let (x, y) = (b.x - a.x, b.y - a.y);
            let len = x.hypot(y);
            Point::new(x / len, y / len)
        };
        for i in 0..count {
            let d = direction(i);
            let side = normal(d);
            let mut a = points[i];
            let mut b = points[(i + 1) % n];
            if !closed {
                for (p, end, sign) in [(&mut a, i == 0, -1.), (&mut b, i + 1 == count, 1.)] {
                    if end {
                        match style.cap {
                            LineCap::Round => disk(&mut out, *p, r, tol),
                            LineCap::Square => *p = offset(*p, d, sign * r),
                            LineCap::Butt => {}
                        }
                    }
                }
            }
            out.push(vec![
                offset(a, side, -r),
                offset(b, side, -r),
                offset(b, side, r),
                offset(a, side, r),
            ]);
            if !closed && i + 1 == count {
                continue;
            }
            let next = direction((i + 1) % count);
            if style.join == LineJoin::Round {
                disk(&mut out, b, r, tol);
                continue;
            }
            let turn = cross(d, next);
            if turn == 0. {
                continue;
            }
            let sign = -turn.signum();
            let other = normal(next);
            let mut wedge = vec![b, offset(b, side, sign * r)];
            if style.join == LineJoin::Miter {
                let denom = 1. + d.x * next.x + d.y * next.y;
                // Squared miter ratio = 2 / (1 + cos(turn)).
                if denom >= 2. / 16. {
                    wedge.push(offset(
                        b,
                        Point::new(side.x + other.x, side.y + other.y),
                        sign * r / denom,
                    ));
                }
            }
            wedge.push(offset(b, other, sign * r));
            if turn < 0. {
                wedge.reverse();
            }
            out.push(wedge);
        }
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

fn span(row: &mut [f64], left: Edge, right: Edge, y: f64, end: f64) {
    let (l0, l1) = (left.at(y), left.at(end));
    let (r0, r1) = (right.at(y), right.at(end));
    let start = l0.min(l1).floor() as usize;
    let stop = (r0.max(r1).ceil() as usize).min(row.len());
    for (i, pixel) in row.iter_mut().enumerate().take(stop).skip(start) {
        let x = i as f64;
        *pixel += (end - y) * (integral(r0 - x, r1 - x) - integral(l0 - x, l1 - x));
    }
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
    all.sort_unstable_by(|a, b| a.top.total_cmp(&b.top));
    let mut row = vec![0.; target.width as usize];
    let mut active = Vec::<Edge>::new();
    let mut sorted = Vec::new();
    let mut ys = Vec::new();
    let mut remaining = &all[..];
    for py in all[0].top.floor() as u32..target.height {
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
                } && clip_depth.unsigned_abs() as usize == clips.len();
                if inside {
                    left.get_or_insert(e);
                } else if let Some(l) = left.take() {
                    start = start.min(l.at(top).min(l.at(bottom)).floor() as usize);
                    stop = stop.max(e.at(top).max(e.at(bottom)).ceil() as usize);
                    if sampled {
                        // Edges cross inside a sub-scanline, and a shallow one extended to
                        // the slab's ends would leave its own segment: hold both upright.
                        let upright = |edge: Edge| Edge {
                            x: edge.at(mid),
                            slope: 0.,
                            ..edge
                        };
                        span(&mut row, upright(l), upright(e), top, bottom);
                    } else {
                        span(&mut row, l, e, top, bottom);
                    }
                }
            }
        }
        for (x, area) in row.iter_mut().enumerate().take(stop).skip(start) {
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
