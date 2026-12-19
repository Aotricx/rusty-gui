//! Seeded hand-drawn geometry in the style of rough.js, written from the published
//! algorithm: every line is drawn twice with bowing and endpoint jitter, ellipses are
//! overlapping Catmull-Rom curves, and fills are hachure, cross-hatch, zigzag or solid.
//!
//! All randomness comes from [`Rng`], a Park-Miller generator seeded from the element's
//! `seed`, so one element always produces identical geometry.

use super::scene::{Element, ElementKind};
use crate::Point;
use crate::graphics::{Path, PathBuilder, Polyline};
use std::f64::consts::{PI, TAU};

/// A point in scene units.
pub type P = (f64, f64);

/// Deterministic generator (`seed = 48271 * seed mod 2^32`, as in rough.js).
#[derive(Clone, Debug)]
pub struct Rng(i32);
impl Rng {
    /// Starts a stream; a zero seed would stay zero, so it becomes 1.
    pub fn new(seed: u32) -> Self {
        Self(if seed == 0 { 1 } else { seed as i32 })
    }
    /// Next value in `[0, 1)`.
    pub fn next(&mut self) -> f64 {
        self.0 = self.0.wrapping_mul(48271);
        f64::from(self.0 & 0x7fff_ffff) / 2_147_483_648.0
    }
}

/// One drawing operation of a sketch.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Op {
    /// Starts a new stroke.
    Move(P),
    /// Cubic Bezier from the current point.
    Curve(P, P, P),
}

/// Which pattern fills a closed shape.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FillKind {
    /// Parallel hatch lines.
    Hachure,
    /// Hatch lines in two directions.
    CrossHatch,
    /// Back-and-forth zigzag lines.
    Zigzag,
    /// Flat color.
    Solid,
}
impl FillKind {
    /// Parses Excalidraw's `fillStyle`.
    pub fn parse(s: &str) -> Self {
        match s {
            "cross-hatch" => Self::CrossHatch,
            "solid" => Self::Solid,
            "zigzag" => Self::Zigzag,
            _ => Self::Hachure,
        }
    }
}

/// Generator settings.
#[derive(Clone, Debug)]
pub struct RoughOptions {
    /// 0 straight, 1 artist, 2 cartoonist.
    pub roughness: f64,
    /// How much lines bow between their ends.
    pub bowing: f64,
    /// Largest endpoint displacement.
    pub max_randomness_offset: f64,
    /// Base number of points around an ellipse.
    pub curve_step_count: f64,
    /// 1 follows the ellipse exactly.
    pub curve_fitting: f64,
    /// Hatch angle in degrees.
    pub hachure_angle: f64,
    /// Distance between hatch lines.
    pub hachure_gap: f64,
    /// Draw each line once instead of twice.
    pub disable_multi_stroke: bool,
}
impl RoughOptions {
    /// Excalidraw's mapping from an element's style to generator options.
    pub fn for_element(e: &Element) -> Self {
        Self {
            roughness: e.roughness.clamp(0., 3.),
            bowing: 1.,
            max_randomness_offset: 2.,
            curve_step_count: 9.,
            curve_fitting: 0.95,
            hachure_angle: -41.,
            hachure_gap: (e.stroke_width * 4.).max(1.),
            disable_multi_stroke: e.stroke_style != "solid",
        }
    }
}

/// The generator: options plus its random stream.
pub struct Rough {
    rng: Rng,
    o: RoughOptions,
}

impl Rough {
    /// Creates a generator whose output depends only on `seed` and `options`.
    pub fn new(seed: u32, options: RoughOptions) -> Self {
        Self {
            rng: Rng::new(seed),
            o: options,
        }
    }

    fn offset(&mut self, min: f64, max: f64, gain: f64) -> f64 {
        self.o.roughness * gain * (self.rng.next() * (max - min) + min)
    }
    fn jitter(&mut self, x: f64, gain: f64) -> f64 {
        self.offset(-x, x, gain)
    }

    fn line(&mut self, a: P, b: P, mv: bool, overlay: bool) -> Vec<Op> {
        let (dx, dy) = (a.0 - b.0, a.1 - b.1);
        let len_sq = dx * dx + dy * dy;
        let len = len_sq.sqrt();
        let gain = if len < 200. {
            1.
        } else if len > 500. {
            0.4
        } else {
            -0.0016668 * len + 1.233334
        };
        let mut off = self.o.max_randomness_offset;
        if off * off * 100. > len_sq {
            off = len / 10.;
        }
        let half = off / 2.;
        let diverge = 0.2 + self.rng.next() * 0.2;
        let bow = self.o.bowing * self.o.max_randomness_offset;
        let mid_x = self.jitter(bow * (b.1 - a.1) / 200., gain);
        let mid_y = self.jitter(bow * (a.0 - b.0) / 200., gain);
        let spread = if overlay { half } else { off };
        let mut ops = Vec::with_capacity(2);
        if mv {
            let s = if overlay { half } else { off };
            ops.push(Op::Move((
                a.0 + self.jitter(s, gain),
                a.1 + self.jitter(s, gain),
            )));
        }
        let c1 = (
            mid_x + a.0 + (b.0 - a.0) * diverge + self.jitter(half, gain),
            mid_y + a.1 + (b.1 - a.1) * diverge + self.jitter(half, gain),
        );
        let c2 = (
            mid_x + a.0 + 2. * (b.0 - a.0) * diverge + self.jitter(half, gain),
            mid_y + a.1 + 2. * (b.1 - a.1) * diverge + self.jitter(half, gain),
        );
        let end = (
            b.0 + self.jitter(spread, gain),
            b.1 + self.jitter(spread, gain),
        );
        ops.push(Op::Curve(c1, c2, end));
        ops
    }

    /// A segment drawn twice, like a pen going over the same line.
    pub fn double_line(&mut self, a: P, b: P) -> Vec<Op> {
        let mut ops = self.line(a, b, true, false);
        if !self.o.disable_multi_stroke {
            ops.extend(self.line(a, b, true, true));
        }
        ops
    }

    /// Connected segments, optionally closed.
    pub fn linear_path(&mut self, pts: &[P], close: bool) -> Vec<Op> {
        let mut ops = Vec::new();
        match pts.len() {
            0 => {}
            1 => ops.extend(self.double_line(pts[0], pts[0])),
            n => {
                for i in 0..n - 1 {
                    ops.extend(self.double_line(pts[i], pts[i + 1]));
                }
                if close {
                    ops.extend(self.double_line(pts[n - 1], pts[0]));
                }
            }
        }
        ops
    }

    fn catmull(&self, pts: &[P]) -> Vec<Op> {
        let n = pts.len();
        let mut ops = Vec::new();
        if n > 3 {
            ops.push(Op::Move(pts[1]));
            for i in 1..n - 2 {
                let b1 = (
                    pts[i].0 + (pts[i + 1].0 - pts[i - 1].0) / 6.,
                    pts[i].1 + (pts[i + 1].1 - pts[i - 1].1) / 6.,
                );
                let b2 = (
                    pts[i + 1].0 + (pts[i].0 - pts[i + 2].0) / 6.,
                    pts[i + 1].1 + (pts[i].1 - pts[i + 2].1) / 6.,
                );
                ops.push(Op::Curve(b1, b2, pts[i + 1]));
            }
        } else if n == 3 {
            ops.push(Op::Move(pts[1]));
            ops.push(Op::Curve(pts[1], pts[2], pts[2]));
        } else if n == 2 {
            ops.push(Op::Move(pts[0]));
            ops.push(Op::Curve(pts[0], pts[1], pts[1]));
        }
        ops
    }

    fn curve_pass(&mut self, pts: &[P], amount: f64) -> Vec<Op> {
        if pts.len() < 2 {
            return Vec::new();
        }
        let mut ps = Vec::with_capacity(pts.len() + 2);
        for (i, p) in pts.iter().enumerate() {
            ps.push((p.0 + self.jitter(amount, 1.), p.1 + self.jitter(amount, 1.)));
            if i == 0 || i == pts.len() - 1 {
                ps.push((p.0 + self.jitter(amount, 1.), p.1 + self.jitter(amount, 1.)));
            }
        }
        self.catmull(&ps)
    }

    /// A smooth curve through the points (two passes unless multi-stroke is off).
    pub fn curve(&mut self, pts: &[P]) -> Vec<Op> {
        let r = self.o.roughness;
        let mut ops = self.curve_pass(pts, 1. * (1. + r * 0.2));
        if !self.o.disable_multi_stroke {
            ops.extend(self.curve_pass(pts, 1.5 * (1. + r * 0.22)));
        }
        ops
    }

    /// Straight edges with rounded corners: edges are sketched lines, corners short curves.
    pub fn rounded_polygon(&mut self, pts: &[P], radius: f64) -> Vec<Op> {
        let n = pts.len();
        if radius <= 0.5 || n < 3 {
            return self.linear_path(pts, true);
        }
        let mut entry = Vec::with_capacity(n);
        let mut exit = Vec::with_capacity(n);
        for i in 0..n {
            let (p, prev, next) = (pts[i], pts[(i + n - 1) % n], pts[(i + 1) % n]);
            let toward = |q: P| {
                let (dx, dy) = (q.0 - p.0, q.1 - p.1);
                let l = (dx * dx + dy * dy).sqrt().max(1e-9);
                let r = radius.min(l / 2.);
                (p.0 + dx / l * r, p.1 + dy / l * r)
            };
            entry.push(toward(prev));
            exit.push(toward(next));
        }
        let mut ops = Vec::new();
        for i in 0..n {
            ops.extend(self.double_line(exit[i], entry[(i + 1) % n]));
            let j = (i + 1) % n;
            let (c, a, b) = (pts[j], entry[j], exit[j]);
            for pass in 0..if self.o.disable_multi_stroke { 1 } else { 2 } {
                let g = 1. + pass as f64 * 0.5;
                let s = |m: &mut Self| m.jitter(0.6 * g, 1.);
                let start = (a.0 + s(self), a.1 + s(self));
                let end = (b.0 + s(self), b.1 + s(self));
                let c1 = (a.0 + (c.0 - a.0) * 0.6, a.1 + (c.1 - a.1) * 0.6);
                let c2 = (b.0 + (c.0 - b.0) * 0.6, b.1 + (c.1 - b.1) * 0.6);
                ops.push(Op::Move(start));
                ops.push(Op::Curve(c1, c2, end));
            }
        }
        ops
    }

    fn ellipse_points(
        &mut self,
        inc: f64,
        c: P,
        rx: f64,
        ry: f64,
        offset: f64,
        overlap: f64,
    ) -> Vec<P> {
        let rad = self.jitter(0.5, 1.) - PI / 2.;
        let mut pts = Vec::new();
        let (j1, j2) = (self.jitter(offset, 1.), self.jitter(offset, 1.));
        pts.push((
            j1 + c.0 + 0.9 * rx * (rad - inc).cos(),
            j2 + c.1 + 0.9 * ry * (rad - inc).sin(),
        ));
        let end = TAU + rad - 0.01;
        let mut a = rad;
        while a < end {
            let (j1, j2) = (self.jitter(offset, 1.), self.jitter(offset, 1.));
            pts.push((j1 + c.0 + rx * a.cos(), j2 + c.1 + ry * a.sin()));
            a += inc;
        }
        let tail = TAU + rad;
        for (k, f) in [(0.5, 1.0), (1.0, 0.98), (0.5, 0.9)] {
            let ang = tail + overlap * k;
            let (j1, j2) = (self.jitter(offset, 1.), self.jitter(offset, 1.));
            pts.push((j1 + c.0 + f * rx * ang.cos(), j2 + c.1 + f * ry * ang.sin()));
        }
        pts
    }

    /// An ellipse in the box `(x, y, w, h)` drawn as two overlapping loops.
    pub fn ellipse(&mut self, x: f64, y: f64, w: f64, h: f64) -> Vec<Op> {
        let (cx, cy) = (x + w / 2., y + h / 2.);
        let mut rx = (w / 2.).abs();
        let mut ry = (h / 2.).abs();
        let psq = (TAU * ((rx * rx + ry * ry) / 2.).sqrt()).sqrt();
        let steps = self
            .o
            .curve_step_count
            .max(self.o.curve_step_count / 200f64.sqrt() * psq);
        let inc = TAU / steps;
        let fit = 1. - self.o.curve_fitting;
        rx += self.jitter(rx * fit, 1.);
        ry += self.jitter(ry * fit, 1.);
        let hi = self.offset(0.4, 1., 1.);
        let overlap = inc * self.offset(0.1, hi, 1.);
        let p1 = self.ellipse_points(inc, (cx, cy), rx, ry, 1., overlap);
        let mut ops = self.catmull(&p1);
        if !self.o.disable_multi_stroke {
            let p2 = self.ellipse_points(inc, (cx, cy), rx, ry, 1.5, 0.);
            ops.extend(self.catmull(&p2));
        }
        ops
    }

    /// Fill strokes for a polygon.
    pub fn hatch(&mut self, poly: &[P], kind: FillKind) -> Vec<Op> {
        let gap = self.o.hachure_gap.max(0.1);
        let angle = self.o.hachure_angle;
        let mut lines = hatch_lines(poly, gap, angle);
        if kind == FillKind::CrossHatch {
            lines.extend(hatch_lines(poly, gap, angle + 90.));
        }
        let mut ops = Vec::new();
        if kind == FillKind::Zigzag {
            let mut prev: Option<P> = None;
            for (i, (a, b)) in lines.iter().enumerate() {
                let (s, e) = if i % 2 == 0 { (*a, *b) } else { (*b, *a) };
                if let Some(p) = prev {
                    ops.extend(self.line(p, s, true, false));
                }
                ops.extend(self.line(s, e, true, false));
                prev = Some(e);
            }
        } else {
            for (a, b) in lines {
                ops.extend(self.double_line(a, b));
            }
        }
        ops
    }

    /// A closed, slightly irregular outline for flat fills.
    pub fn solid_polygon(&mut self, poly: &[P]) -> Vec<Op> {
        let m = self.o.max_randomness_offset * 0.5;
        let pts: Vec<P> = poly
            .iter()
            .map(|p| (p.0 + self.jitter(m, 1.), p.1 + self.jitter(m, 1.)))
            .collect();
        polygon_ops(&pts)
    }
}

/// Straight closed polygon as ops (used by flat fills and arrowheads).
pub fn polygon_ops(pts: &[P]) -> Vec<Op> {
    let mut ops = Vec::new();
    if let Some(&first) = pts.first() {
        ops.push(Op::Move(first));
        for &p in &pts[1..] {
            ops.push(Op::Curve(p, p, p));
        }
        ops.push(Op::Curve(first, first, first));
    }
    ops
}

fn rotate(p: P, a: f64) -> P {
    let (s, c) = a.sin_cos();
    (p.0 * c - p.1 * s, p.0 * s + p.1 * c)
}

/// Parallel segments at `angle` degrees, `gap` apart, clipped to the polygon.
pub fn hatch_lines(poly: &[P], gap: f64, angle: f64) -> Vec<(P, P)> {
    let a = angle.to_radians();
    let rot: Vec<P> = poly.iter().map(|&p| rotate(p, -a)).collect();
    if rot.len() < 3 {
        return Vec::new();
    }
    let (mut lo, mut hi) = (f64::MAX, f64::MIN);
    for p in &rot {
        lo = lo.min(p.1);
        hi = hi.max(p.1);
    }
    let mut out = Vec::new();
    let mut y = lo + gap / 2.;
    while y < hi {
        let mut xs = Vec::new();
        for i in 0..rot.len() {
            let (p, q) = (rot[i], rot[(i + 1) % rot.len()]);
            let (a0, a1) = if p.1 <= q.1 { (p, q) } else { (q, p) };
            if y >= a0.1 && y < a1.1 && a1.1 > a0.1 {
                xs.push(a0.0 + (y - a0.1) / (a1.1 - a0.1) * (a1.0 - a0.0));
            }
        }
        xs.sort_by(|a, b| a.total_cmp(b));
        for pair in xs.chunks_exact(2) {
            out.push((rotate((pair[0], y), a), rotate((pair[1], y), a)));
        }
        y += gap;
    }
    out
}

/// Converts operations to a vector path.
pub fn ops_to_path(ops: &[Op]) -> Path {
    let pt = |p: P| Point::new(p.0 as f32, p.1 as f32);
    let mut b = PathBuilder::new();
    for op in ops {
        match *op {
            Op::Move(p) => {
                b.move_to(pt(p));
            }
            Op::Curve(a, c, d) => {
                b.cubic_to(pt(a), pt(c), pt(d));
            }
        }
    }
    b.build()
}

/// Splits stroked polylines into dashes of `on`/`off` length.
pub fn dash(polylines: &[Polyline], on: f32, off: f32) -> Vec<Polyline> {
    let mut out = Vec::new();
    for line in polylines {
        let mut pts = line.points.clone();
        if line.closed {
            if let Some(&f) = pts.first() {
                pts.push(f);
            }
        }
        let (mut drawing, mut left) = (true, on);
        let mut cur: Vec<Point> = Vec::new();
        for w in pts.windows(2) {
            let (a, b) = (w[0], w[1]);
            let len = ((b.x - a.x).powi(2) + (b.y - a.y).powi(2)).sqrt();
            if len <= 0. {
                continue;
            }
            let mut t = 0.;
            if drawing && cur.is_empty() {
                cur.push(a);
            }
            while len - t > left {
                t += left;
                let p = Point::new(a.x + (b.x - a.x) * t / len, a.y + (b.y - a.y) * t / len);
                if drawing {
                    cur.push(p);
                    out.push(Polyline {
                        points: std::mem::take(&mut cur),
                        closed: false,
                    });
                } else {
                    cur.push(p);
                }
                drawing = !drawing;
                left = if drawing { on } else { off };
            }
            left -= len - t;
            if drawing {
                cur.push(b);
            }
        }
        if cur.len() > 1 {
            out.push(Polyline {
                points: cur,
                closed: false,
            });
        }
    }
    out
}

/// Corner radius Excalidraw uses for a roundness setting.
pub fn corner_radius(e: &Element) -> f64 {
    let Some(r) = &e.roundness else { return 0. };
    let min = e.width.abs().min(e.height.abs());
    if r.kind == 3 {
        let fixed = r.value.unwrap_or(32.);
        if min <= fixed / 0.25 {
            min * 0.25
        } else {
            fixed
        }
    } else {
        r.value.unwrap_or(min * 0.25)
    }
    .min(min / 2.)
}

/// Samples a polygon with rounded corners (quadratic arcs) for filling.
pub fn round_points(pts: &[P], radius: f64) -> Vec<P> {
    let n = pts.len();
    if radius <= 0.5 || n < 3 {
        return pts.to_vec();
    }
    let mut out = Vec::new();
    for i in 0..n {
        let (p, prev, next) = (pts[i], pts[(i + n - 1) % n], pts[(i + 1) % n]);
        let toward = |q: P| {
            let (dx, dy) = (q.0 - p.0, q.1 - p.1);
            let l = (dx * dx + dy * dy).sqrt().max(1e-9);
            let r = radius.min(l / 2.);
            (p.0 + dx / l * r, p.1 + dy / l * r)
        };
        let (a, b) = (toward(prev), toward(next));
        for k in 0..=6 {
            let t = f64::from(k) / 6.;
            let (u, v) = (1. - t, t);
            out.push((
                u * u * a.0 + 2. * u * v * p.0 + v * v * b.0,
                u * u * a.1 + 2. * u * v * p.1 + v * v * b.1,
            ));
        }
    }
    out
}

/// Generated geometry of one element.
#[derive(Clone, Debug, Default)]
pub struct Sketch {
    /// Outline strokes.
    pub outline: Vec<Op>,
    /// Fill strokes or polygon.
    pub fill: Option<(FillKind, Vec<Op>)>,
    /// Arrowhead geometry: `(ops, filled)`.
    pub heads: Vec<(Vec<Op>, bool)>,
}

fn box_polygon(e: &Element) -> Vec<P> {
    let (x, y, w, h) = (e.x, e.y, e.width, e.height);
    match e.kind {
        ElementKind::Diamond => vec![
            (x + w / 2., y),
            (x + w, y + h / 2.),
            (x + w / 2., y + h),
            (x, y + h / 2.),
        ],
        _ => vec![(x, y), (x + w, y), (x + w, y + h), (x, y + h)],
    }
}

/// Absolute points of a linear element.
pub fn absolute_points(e: &Element) -> Vec<P> {
    e.points
        .iter()
        .map(|&(px, py)| (e.x + px, e.y + py))
        .collect()
}

fn ellipse_polygon(e: &Element) -> Vec<P> {
    let (cx, cy) = e.center();
    (0..48)
        .map(|i| {
            let a = TAU * i as f64 / 48.;
            (cx + e.width / 2. * a.cos(), cy + e.height / 2. * a.sin())
        })
        .collect()
}

/// Generates the sketch of a shape, line or arrow. Text, images and freedraw have none.
pub fn sketch_element(e: &Element) -> Sketch {
    let mut r = Rough::new(e.seed, RoughOptions::for_element(e));
    let mut s = Sketch::default();
    let filled = e.background_color != "transparent" && !e.background_color.is_empty();
    let kind = FillKind::parse(&e.fill_style);
    let fill_with = |r: &mut Rough, poly: &[P]| {
        if kind == FillKind::Solid {
            (kind, r.solid_polygon(poly))
        } else {
            (kind, r.hatch(poly, kind))
        }
    };
    match &e.kind {
        ElementKind::Rectangle | ElementKind::Diamond => {
            let poly = box_polygon(e);
            let radius = corner_radius(e);
            let radius = if e.kind == ElementKind::Diamond {
                radius * 0.8
            } else {
                radius
            };
            if filled {
                s.fill = Some(fill_with(&mut r, &round_points(&poly, radius)));
            }
            s.outline = r.rounded_polygon(&poly, radius);
        }
        ElementKind::Ellipse => {
            if filled {
                s.fill = Some(fill_with(&mut r, &ellipse_polygon(e)));
            }
            s.outline = r.ellipse(e.x, e.y, e.width, e.height);
        }
        ElementKind::Line | ElementKind::Arrow => {
            let pts = absolute_points(e);
            let closed = pts.len() > 2 && {
                let (a, b) = (pts[0], pts[pts.len() - 1]);
                (a.0 - b.0).hypot(a.1 - b.1) < 8.
            };
            if filled && closed && e.kind == ElementKind::Line {
                s.fill = Some(fill_with(&mut r, &pts));
            }
            s.outline = if e.roundness.is_some() && pts.len() > 2 {
                r.curve(&pts)
            } else {
                r.linear_path(&pts, false)
            };
            if e.kind == ElementKind::Arrow && pts.len() >= 2 {
                let n = pts.len();
                if let Some(h) = &e.end_arrowhead {
                    arrowhead(&mut r, &mut s, h, pts[n - 1], pts[n - 2], e.stroke_width);
                }
                if let Some(h) = &e.start_arrowhead {
                    arrowhead(&mut r, &mut s, h, pts[0], pts[1], e.stroke_width);
                }
            }
        }
        ElementKind::Frame | ElementKind::Other(_) => {
            s.outline = r.linear_path(&box_polygon(e), true);
        }
        ElementKind::Freedraw | ElementKind::Text | ElementKind::Image => {}
    }
    s
}

fn arrowhead(r: &mut Rough, s: &mut Sketch, kind: &str, tip: P, from: P, stroke: f64) {
    let (dx, dy) = (from.0 - tip.0, from.1 - tip.1);
    let len = dx.hypot(dy);
    if len < 1e-6 {
        return;
    }
    let (ux, uy) = (dx / len, dy / len);
    let base = match kind {
        "arrow" => 25.,
        "diamond" | "diamond_outline" => 12.,
        _ => 15.,
    } * (1. + (stroke - 2.).max(0.) * 0.08);
    let size = base.min(len / 2.);
    let at = |dist: f64, side: f64| (tip.0 + ux * dist - uy * side, tip.1 + uy * dist + ux * side);
    match kind {
        "bar" => {
            let (a, b) = (at(0., size / 2.), at(0., -size / 2.));
            s.heads.push((r.double_line(a, b), false));
        }
        "dot" | "circle" | "circle_outline" => {
            let c = at(size / 2., 0.);
            let d = size;
            let ops = r.ellipse(c.0 - d / 2., c.1 - d / 2., d, d);
            s.heads.push((ops, kind != "circle_outline"));
        }
        "triangle" | "triangle_outline" => {
            let poly = [tip, at(size, size * 0.4), at(size, -size * 0.4)];
            s.heads
                .push((r.linear_path(&poly, true), kind == "triangle"));
        }
        "diamond" | "diamond_outline" => {
            let poly = [
                tip,
                at(size / 2., size / 2.),
                at(size, 0.),
                at(size / 2., -size / 2.),
            ];
            s.heads
                .push((r.linear_path(&poly, true), kind == "diamond"));
        }
        _ => {
            let (a, b) = (at(size, size * 0.36), at(size, -size * 0.36));
            let mut ops = r.double_line(tip, a);
            ops.extend(r.double_line(tip, b));
            s.heads.push((ops, false));
        }
    }
}
