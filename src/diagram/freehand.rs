//! Pressure-sensitive freehand outlines, as Excalidraw draws `freedraw` elements.
//!
//! The algorithm is the one the perfect-freehand library publishes: input points are
//! smoothed and resampled, a radius follows pressure (real or simulated from speed), and the
//! stroke becomes a closed outline of left and right offsets joined by round caps.

use super::rough::{Op, P};
use std::f64::consts::PI;

/// One input sample: a position and an optional pressure in `0..=1`.
#[derive(Clone, Copy, Debug)]
pub struct Sample {
    /// Position.
    pub point: P,
    /// Pressure, when the device reports it.
    pub pressure: Option<f64>,
}

/// Outline settings (Excalidraw fixes everything but `size`, `simulate_pressure` and `last`).
#[derive(Clone, Copy, Debug)]
pub struct Options {
    /// Nominal width of the stroke.
    pub size: f64,
    /// How much pressure changes the width.
    pub thinning: f64,
    /// How much the outline is smoothed.
    pub smoothing: f64,
    /// How much the input is streamlined.
    pub streamline: f64,
    /// Derive pressure from speed instead of reading it.
    pub simulate_pressure: bool,
    /// The last point is final, so no smoothing is applied to it.
    pub last: bool,
}

impl Options {
    /// The settings Excalidraw uses for a freedraw element of this stroke width.
    pub fn excalidraw(stroke_width: f64, simulate_pressure: bool, last: bool) -> Self {
        Self {
            size: stroke_width * 4.25,
            thinning: 0.6,
            smoothing: 0.5,
            streamline: 0.5,
            simulate_pressure,
            last,
        }
    }
}

struct StrokePoint {
    point: P,
    pressure: f64,
    vector: P,
    distance: f64,
    running_length: f64,
}

const RATE_OF_PRESSURE_CHANGE: f64 = 0.275;
const FIXED_PI: f64 = PI + 1e-4;

/// Excalidraw's easing: `sin(t * pi / 2)`.
fn easing(t: f64) -> f64 {
    (t * PI / 2.).sin()
}

fn sub(a: P, b: P) -> P {
    (a.0 - b.0, a.1 - b.1)
}
fn add(a: P, b: P) -> P {
    (a.0 + b.0, a.1 + b.1)
}
fn mul(a: P, k: f64) -> P {
    (a.0 * k, a.1 * k)
}
fn perp(a: P) -> P {
    (a.1, -a.0)
}
fn dot(a: P, b: P) -> f64 {
    a.0 * b.0 + a.1 * b.1
}
fn unit(a: P) -> P {
    let l = a.0.hypot(a.1);
    (a.0 / l, a.1 / l)
}
fn lerp(a: P, b: P, t: f64) -> P {
    add(a, mul(sub(b, a), t))
}
fn dist_sq(a: P, b: P) -> f64 {
    let d = sub(a, b);
    d.0 * d.0 + d.1 * d.1
}
fn rotate(p: P, c: P, a: f64) -> P {
    let (s, k) = a.sin_cos();
    let (x, y) = sub(p, c);
    (x * k - y * s + c.0, x * s + y * k + c.1)
}

/// Resamples the input into points with distances, vectors and pressures.
fn stroke_points(input: &[Sample], o: &Options) -> Vec<StrokePoint> {
    if input.is_empty() {
        return Vec::new();
    }
    let t = 0.15 + (1. - o.streamline) * 0.85;
    let mut pts: Vec<Sample> = input.to_vec();
    if pts.len() == 2 {
        let last = pts[1];
        pts.truncate(1);
        for k in 1..5 {
            pts.push(Sample {
                point: lerp(pts[0].point, last.point, f64::from(k) / 4.),
                pressure: None,
            });
        }
    }
    if pts.len() == 1 {
        let first = pts[0];
        pts.push(Sample {
            point: add(first.point, (1., 1.)),
            pressure: first.pressure,
        });
    }
    let mut out = vec![StrokePoint {
        point: pts[0].point,
        pressure: pts[0].pressure.unwrap_or(0.25),
        vector: (1., 1.),
        distance: 0.,
        running_length: 0.,
    }];
    let mut reached = false;
    let mut length = 0.;
    let last_index = pts.len() - 1;
    for (i, s) in pts.iter().enumerate().skip(1) {
        let prev = &out[out.len() - 1];
        let p = if o.last && i == last_index {
            s.point
        } else {
            lerp(prev.point, s.point, t)
        };
        if prev.point == p {
            continue;
        }
        let d = (p.0 - prev.point.0).hypot(p.1 - prev.point.1);
        length += d;
        if i < last_index && !reached {
            if length < o.size {
                continue;
            }
            reached = true;
        }
        let vector = unit(sub(prev.point, p));
        out.push(StrokePoint {
            point: p,
            pressure: s.pressure.unwrap_or(0.5),
            vector,
            distance: d,
            running_length: length,
        });
    }
    let second = out.get(1).map_or((0., 0.), |p| p.vector);
    out[0].vector = second;
    out
}

fn radius_for(size: f64, thinning: f64, pressure: f64) -> f64 {
    size * easing(0.5 - thinning * (0.5 - pressure))
}

/// The closed outline around a stroke through `input`, as points to join.
pub fn outline(input: &[Sample], o: &Options) -> Vec<P> {
    let pts = stroke_points(input, o);
    let n = pts.len();
    if n == 0 || o.size <= 0. {
        return Vec::new();
    }
    let total = pts[n - 1].running_length;
    let min_dist = (o.size * o.smoothing).powi(2);
    let (mut left, mut right): (Vec<P>, Vec<P>) = (Vec::new(), Vec::new());
    let mut prev_pressure = pts.iter().take(10).fold(pts[0].pressure, |acc, p| {
        let mut pressure = p.pressure;
        if o.simulate_pressure {
            let sp = (p.distance / o.size).min(1.);
            let rp = (1. - sp).min(1.);
            pressure = (acc + (rp - acc) * (sp * RATE_OF_PRESSURE_CHANGE)).min(1.);
        }
        (acc + pressure) / 2.
    });
    let mut radius = radius_for(o.size, o.thinning, pts[n - 1].pressure);
    let mut first_radius: Option<f64> = None;
    let mut prev_vector = pts[0].vector;
    let mut pl = pts[0].point;
    let mut pr = pl;
    let mut short_turn = false;
    for i in 0..n {
        let (mut pressure, point, vector, distance, running) = (
            pts[i].pressure,
            pts[i].point,
            pts[i].vector,
            pts[i].distance,
            pts[i].running_length,
        );
        if i < n - 1 && total - running < 3. {
            continue;
        }
        if o.thinning != 0. {
            if o.simulate_pressure {
                let sp = (distance / o.size).min(1.);
                let rp = (1. - sp).min(1.);
                pressure =
                    (prev_pressure + (rp - prev_pressure) * (sp * RATE_OF_PRESSURE_CHANGE)).min(1.);
            }
            radius = radius_for(o.size, o.thinning, pressure);
        } else {
            radius = o.size / 2.;
        }
        if first_radius.is_none() {
            first_radius = Some(radius);
        }
        radius = radius.max(0.01);
        let next_vector = if i < n - 1 { pts[i + 1].vector } else { vector };
        let next_dpr = if i < n - 1 {
            dot(vector, next_vector)
        } else {
            1.
        };
        let prev_dpr = dot(vector, prev_vector);
        let point_sharp = prev_dpr < 0. && !short_turn;
        let next_sharp = next_dpr < 0.;
        if point_sharp || next_sharp {
            let offset = mul(perp(prev_vector), radius);
            let step = 1. / 13.;
            let mut t = 0.;
            let (mut tl, mut tr) = (point, point);
            while t <= 1. {
                tl = rotate(sub(point, offset), point, FIXED_PI * t);
                left.push(tl);
                tr = rotate(add(point, offset), point, FIXED_PI * -t);
                right.push(tr);
                t += step;
            }
            pl = tl;
            pr = tr;
            if next_sharp {
                short_turn = true;
            }
            continue;
        }
        short_turn = false;
        if i == n - 1 {
            let offset = mul(perp(vector), radius);
            left.push(sub(point, offset));
            right.push(add(point, offset));
            continue;
        }
        let offset = mul(perp(lerp(next_vector, vector, next_dpr)), radius);
        let tl = sub(point, offset);
        if i <= 1 || dist_sq(pl, tl) > min_dist {
            left.push(tl);
            pl = tl;
        }
        let tr = add(point, offset);
        if i <= 1 || dist_sq(pr, tr) > min_dist {
            right.push(tr);
            pr = tr;
        }
        prev_pressure = pressure;
        prev_vector = vector;
    }
    let first_point = pts[0].point;
    let last_point = if n > 1 {
        pts[n - 1].point
    } else {
        add(pts[0].point, (1., 1.))
    };
    let mut start_cap = Vec::new();
    let mut end_cap = Vec::new();
    if n == 1 {
        // A lone point is a dot.
        let start = add(
            first_point,
            mul(
                unit(perp(sub(first_point, last_point))),
                -first_radius.unwrap_or(radius),
            ),
        );
        let mut dots = Vec::new();
        let step = 1. / 13.;
        let mut t = step;
        while t <= 1. {
            dots.push(rotate(start, first_point, FIXED_PI * 2. * t));
            t += step;
        }
        return dots;
    } else {
        let step = 1. / 13.;
        let mut t = step;
        while t <= 1. {
            if let Some(&r0) = right.first() {
                start_cap.push(rotate(r0, first_point, FIXED_PI * t));
            }
            t += step;
        }
        let direction = perp(mul(pts[n - 1].vector, -1.));
        let start = add(last_point, mul(direction, radius));
        let step = 1. / 29.;
        let mut t = step;
        while t < 1. {
            end_cap.push(rotate(start, last_point, FIXED_PI * 3. * t));
            t += step;
        }
    }
    right.reverse();
    let mut out = left;
    out.extend(end_cap);
    out.extend(right);
    out.extend(start_cap);
    out
}

/// The filled outline path of a stroke: quadratic segments through the midpoints of the
/// outline points, closed back to the start.
pub fn outline_ops(points: &[P]) -> Vec<Op> {
    let Some(&first) = points.first() else {
        return Vec::new();
    };
    let med = |a: P, b: P| ((a.0 + b.0) / 2., (a.1 + b.1) / 2.);
    let quad = |from: P, ctrl: P, to: P| {
        Op::Curve(
            (
                from.0 + 2. * (ctrl.0 - from.0) / 3.,
                from.1 + 2. * (ctrl.1 - from.1) / 3.,
            ),
            (
                to.0 + 2. * (ctrl.0 - to.0) / 3.,
                to.1 + 2. * (ctrl.1 - to.1) / 3.,
            ),
            to,
        )
    };
    let mut ops = vec![Op::Move(first)];
    let mut cur = first;
    let last = points.len() - 1;
    for (i, &p) in points.iter().enumerate() {
        let next = if i == last { first } else { points[i + 1] };
        let end = med(p, next);
        ops.push(quad(cur, p, end));
        cur = end;
    }
    ops.push(Op::Line(first));
    ops
}
