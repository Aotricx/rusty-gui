//! Seeded hand-drawn geometry: the rough.js 4.6 sketch algorithm.
//!
//! Excalidraw draws every shape with rough.js and stores one `seed` per element. This
//! module reproduces rough.js operation for operation, so an element with a given seed and
//! options yields the same strokes here as in Excalidraw: the same Park-Miller random
//! stream ([`Rng`]), the same order of draws, bowed double lines, overlapping curves for
//! ellipses, and hachure, cross-hatch, zigzag and solid fills. Coordinates are those the
//! caller passes in (Excalidraw uses the element's own space, with its origin at `(0, 0)`).

use std::f64::consts::{PI, TAU};

/// Deepest subdivision of one Bezier segment.
const MAX_BEZIER_DEPTH: u32 = 16;
/// Most scan lines one hatch fill walks; a taller shape gets a wider gap.
const MAX_SCAN_LINES: f64 = 10_000.;
/// Most hatch segments one fill emits.
const MAX_HATCH_SEGMENTS: usize = 20_000;
/// Most steps around one ellipse.
const MAX_ELLIPSE_STEPS: f64 = 2_000.;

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
    pub fn next_f64(&mut self) -> f64 {
        self.0 = self.0.wrapping_mul(48271);
        f64::from(self.0 & 0x7fff_ffff) / 2_147_483_648.0
    }
}

/// One drawing operation of a sketch.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Op {
    /// Starts a new stroke.
    Move(P),
    /// Straight segment from the current point.
    Line(P),
    /// Cubic Bezier from the current point.
    Curve(P, P, P),
}

/// How a set of operations is painted.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SetKind {
    /// Stroked with the outline width.
    Path,
    /// Filled with the fill color.
    FillPath,
    /// Stroked with the fill color and the fill weight (hatch lines).
    FillSketch,
}

/// Operations that are painted together.
#[derive(Clone, Debug, PartialEq)]
pub struct OpSet {
    /// How to paint it.
    pub kind: SetKind,
    /// The strokes.
    pub ops: Vec<Op>,
}

/// Which pattern fills a closed shape.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FillKind {
    /// Parallel hatch lines.
    Hachure,
    /// Hatch lines in two directions.
    CrossHatch,
    /// Zigzag lines.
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

/// Generator settings (rough.js option names in snake case).
#[derive(Clone, Debug)]
pub struct Options {
    /// Start of the random stream.
    pub seed: u32,
    /// 0 straight, 1 artist, 2 cartoonist.
    pub roughness: f64,
    /// How much lines bow between their ends.
    pub bowing: f64,
    /// Largest endpoint displacement.
    pub max_randomness_offset: f64,
    /// Bias of curves through points (0 is Catmull-Rom).
    pub curve_tightness: f64,
    /// 1 follows an ellipse exactly.
    pub curve_fitting: f64,
    /// Base number of points around an ellipse.
    pub curve_step_count: f64,
    /// Pattern of the fill.
    pub fill_style: FillKind,
    /// Whether the shape has a fill at all.
    pub fill: bool,
    /// Outline width (used when the fill gap is unset).
    pub stroke_width: f64,
    /// Hatch angle in degrees.
    pub hachure_angle: f64,
    /// Distance between hatch lines; negative means four stroke widths.
    pub hachure_gap: f64,
    /// Draw each outline line once instead of twice.
    pub disable_multi_stroke: bool,
    /// Draw each fill line once instead of twice.
    pub disable_multi_stroke_fill: bool,
    /// Keep the endpoints of lines exactly where they are.
    pub preserve_vertices: bool,
    /// Extra roughness of solid fills of curves and paths.
    pub fill_shape_roughness_gain: f64,
}
impl Default for Options {
    fn default() -> Self {
        Self {
            seed: 0,
            roughness: 1.,
            bowing: 1.,
            max_randomness_offset: 2.,
            curve_tightness: 0.,
            curve_fitting: 0.95,
            curve_step_count: 9.,
            fill_style: FillKind::Hachure,
            fill: false,
            stroke_width: 1.,
            hachure_angle: -41.,
            hachure_gap: -1.,
            disable_multi_stroke: false,
            disable_multi_stroke_fill: false,
            preserve_vertices: false,
            fill_shape_roughness_gain: 0.8,
        }
    }
}

/// JavaScript's `Math.round`: halves go toward positive infinity.
fn js_round(x: f64) -> f64 {
    (x + 0.5).floor()
}

fn rotate_about(p: P, c: P, degrees: f64) -> P {
    let a = PI / 180. * degrees;
    let (s, k) = a.sin_cos();
    (
        (p.0 - c.0) * k - (p.1 - c.1) * s + c.0,
        (p.0 - c.0) * s + (p.1 - c.1) * k + c.1,
    )
}

fn dist_sq(a: P, b: P) -> f64 {
    (a.0 - b.0).powi(2) + (a.1 - b.1).powi(2)
}

fn lerp(a: P, b: P, t: f64) -> P {
    (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t)
}

/// The generator: options plus its random stream. One value draws one shape.
pub struct Rough {
    rng: Rng,
    o: Options,
}

impl Rough {
    /// Creates a generator whose output depends only on `options` (including its seed).
    pub fn new(options: Options) -> Self {
        Self {
            rng: Rng::new(options.seed),
            o: options,
        }
    }

    fn offset(&mut self, min: f64, max: f64, gain: f64) -> f64 {
        self.o.roughness * gain * (self.rng.next_f64() * (max - min) + min)
    }
    fn jitter(&mut self, x: f64, gain: f64) -> f64 {
        self.offset(-x, x, gain)
    }

    fn line_ops(&mut self, a: P, b: P, mv: bool, overlay: bool) -> Vec<Op> {
        let len_sq = dist_sq(a, b);
        let len = len_sq.sqrt();
        let gain = if len < 200. {
            1.
        } else if len > 500. {
            0.4
        } else {
            -0.0016668 * len + 1.233334
        };
        let mut offset = self.o.max_randomness_offset;
        if offset * offset * 100. > len_sq {
            offset = len / 10.;
        }
        let half = offset / 2.;
        let diverge = 0.2 + 0.2 * self.rng.next_f64();
        let bow = self.o.bowing * self.o.max_randomness_offset;
        let mid_x = self.jitter(bow * (b.1 - a.1) / 200., gain);
        let mid_y = self.jitter(bow * (a.0 - b.0) / 200., gain);
        let keep = self.o.preserve_vertices;
        let spread = if overlay { half } else { offset };
        let mut ops = Vec::with_capacity(2);
        if mv {
            let (dx, dy) = if keep {
                (0., 0.)
            } else {
                (self.jitter(spread, gain), self.jitter(spread, gain))
            };
            ops.push(Op::Move((a.0 + dx, a.1 + dy)));
        }
        let c1x = mid_x + a.0 + (b.0 - a.0) * diverge + self.jitter(spread, gain);
        let c1y = mid_y + a.1 + (b.1 - a.1) * diverge + self.jitter(spread, gain);
        let c2x = mid_x + a.0 + 2. * (b.0 - a.0) * diverge + self.jitter(spread, gain);
        let c2y = mid_y + a.1 + 2. * (b.1 - a.1) * diverge + self.jitter(spread, gain);
        let (ex, ey) = if keep {
            (0., 0.)
        } else {
            (self.jitter(spread, gain), self.jitter(spread, gain))
        };
        ops.push(Op::Curve((c1x, c1y), (c2x, c2y), (b.0 + ex, b.1 + ey)));
        ops
    }

    /// A segment drawn twice (once when multi-stroke is off), like a pen going over it.
    fn double_line(&mut self, a: P, b: P, filling: bool) -> Vec<Op> {
        let single = if filling {
            self.o.disable_multi_stroke_fill
        } else {
            self.o.disable_multi_stroke
        };
        let mut ops = self.line_ops(a, b, true, false);
        if !single {
            ops.extend(self.line_ops(a, b, true, true));
        }
        ops
    }

    fn linear_ops(&mut self, pts: &[P], close: bool) -> Vec<Op> {
        let n = pts.len();
        if n > 2 {
            let mut ops = Vec::new();
            for i in 0..n - 1 {
                ops.extend(self.double_line(pts[i], pts[i + 1], false));
            }
            if close {
                ops.extend(self.double_line(pts[n - 1], pts[0], false));
            }
            ops
        } else if n == 2 {
            self.double_line(pts[0], pts[1], false)
        } else {
            Vec::new()
        }
    }

    /// Catmull-Rom spline through `pts` (rough.js `_curve`).
    fn spline(&self, pts: &[P]) -> Vec<Op> {
        let n = pts.len();
        let mut ops = Vec::new();
        if n > 3 {
            let t = 1. - self.o.curve_tightness;
            ops.push(Op::Move(pts[1]));
            let mut i = 1;
            while i + 2 < n {
                let s = pts[i];
                let c1 = (
                    s.0 + (t * pts[i + 1].0 - t * pts[i - 1].0) / 6.,
                    s.1 + (t * pts[i + 1].1 - t * pts[i - 1].1) / 6.,
                );
                let c2 = (
                    pts[i + 1].0 + (t * pts[i].0 - t * pts[i + 2].0) / 6.,
                    pts[i + 1].1 + (t * pts[i].1 - t * pts[i + 2].1) / 6.,
                );
                ops.push(Op::Curve(c1, c2, pts[i + 1]));
                i += 1;
            }
        } else if n == 3 {
            ops.push(Op::Move(pts[1]));
            ops.push(Op::Curve(pts[1], pts[2], pts[2]));
        } else if n == 2 {
            // rough.js sketches a two point curve as a plain double line.
            return Vec::new();
        }
        ops
    }

    fn spline_or_line(&mut self, pts: &[P]) -> Vec<Op> {
        if pts.len() == 2 {
            self.double_line(pts[0], pts[1], false)
        } else {
            self.spline(pts)
        }
    }

    fn curve_pass(&mut self, pts: &[P], amount: f64) -> Vec<Op> {
        let mut out = Vec::with_capacity(pts.len() + 2);
        let jittered =
            |g: &mut Self, p: P| (p.0 + g.jitter(amount, 1.), p.1 + g.jitter(amount, 1.));
        out.push(jittered(self, pts[0]));
        out.push(jittered(self, pts[0]));
        for i in 1..pts.len() {
            out.push(jittered(self, pts[i]));
            if i == pts.len() - 1 {
                out.push(jittered(self, pts[i]));
            }
        }
        self.spline_or_line(&out)
    }

    fn curve_ops(&mut self, pts: &[P]) -> Vec<Op> {
        if pts.is_empty() {
            return Vec::new();
        }
        let r = self.o.roughness;
        let mut ops = self.curve_pass(pts, 1. * (1. + 0.2 * r));
        if !self.o.disable_multi_stroke {
            let next = Rng::new(self.o.seed.wrapping_add(1));
            let saved = std::mem::replace(&mut self.rng, next);
            ops.extend(self.curve_pass(pts, 1.5 * (1. + 0.22 * r)));
            self.rng = saved;
        }
        ops
    }

    /// Points of one pass around an ellipse and the points that estimate its outline.
    #[allow(clippy::too_many_arguments)]
    fn ellipse_points(
        &mut self,
        inc: f64,
        c: P,
        rx: f64,
        ry: f64,
        offset: f64,
        overlap: f64,
    ) -> (Vec<P>, Vec<P>) {
        let mut all = Vec::new();
        let mut core = Vec::new();
        if self.o.roughness == 0. {
            let inc = inc / 4.;
            all.push((c.0 + rx * (-inc).cos(), c.1 + ry * (-inc).sin()));
            let mut a = 0.;
            while a <= TAU {
                let p = (c.0 + rx * a.cos(), c.1 + ry * a.sin());
                core.push(p);
                all.push(p);
                a += inc;
            }
            all.push((c.0 + rx, c.1));
            all.push((c.0 + rx * inc.cos(), c.1 + ry * inc.sin()));
            return (all, core);
        }
        let l = self.jitter(0.5, 1.) - PI / 2.;
        let at = |g: &mut Self, f: f64, ang: f64| {
            let jx = g.jitter(offset, 1.);
            let jy = g.jitter(offset, 1.);
            (jx + c.0 + f * rx * ang.cos(), jy + c.1 + f * ry * ang.sin())
        };
        all.push(at(self, 0.9, l - inc));
        let end = TAU + l - 0.01;
        let mut a = l;
        while a < end {
            let p = at(self, 1., a);
            core.push(p);
            all.push(p);
            a += inc;
        }
        all.push(at(self, 1., l + TAU + 0.5 * overlap));
        all.push(at(self, 0.98, l + overlap));
        all.push(at(self, 0.9, l + 0.5 * overlap));
        (all, core)
    }

    /// Step and radii of an ellipse, jittered once per shape (rough.js `generateEllipseParams`).
    fn ellipse_params(&mut self, w: f64, h: f64) -> (f64, f64, f64) {
        let psq = (TAU * (((w / 2.).powi(2) + (h / 2.).powi(2)) / 2.).sqrt()).sqrt();
        let steps = self
            .o
            .curve_step_count
            .max(self.o.curve_step_count / 200f64.sqrt() * psq)
            .ceil()
            .min(MAX_ELLIPSE_STEPS);
        let mut rx = (w / 2.).abs();
        let mut ry = (h / 2.).abs();
        let fit = 1. - self.o.curve_fitting;
        rx += self.jitter(rx * fit, 1.);
        ry += self.jitter(ry * fit, 1.);
        (TAU / steps, rx, ry)
    }

    /// Outline operations and the outline estimate for an ellipse (rough.js `ellipseWithParams`).
    fn ellipse_ops(&mut self, c: P, (inc, rx, ry): (f64, f64, f64)) -> (Vec<Op>, Vec<P>) {
        let hi = self.offset(0.4, 1., 1.);
        let overlap = inc * self.offset(0.1, hi, 1.);
        let (all, core) = self.ellipse_points(inc, c, rx, ry, 1., overlap);
        let mut ops = self.spline_or_line(&all);
        if !self.o.disable_multi_stroke && self.o.roughness != 0. {
            let (all2, _) = self.ellipse_points(inc, c, rx, ry, 1.5, 0.);
            ops.extend(self.spline_or_line(&all2));
        }
        (ops, core)
    }

    /// Straight hatch lines clipped to `polys` (the `hachure-fill` scan converter).
    fn hachure_lines(&mut self, polys: &[Vec<P>], angle: f64) -> Vec<[P; 2]> {
        let angle = angle + 90.;
        let mut gap = self.o.hachure_gap;
        if gap < 0. {
            gap = 4. * self.o.stroke_width;
        }
        gap = gap.max(0.1);
        let mut skip = 1.;
        if self.o.roughness >= 1. && self.rng.next_f64() > 0.7 {
            skip = gap;
        }
        scan_lines(polys, gap, angle, skip)
    }

    fn render_lines(&mut self, lines: &[[P; 2]]) -> Vec<Op> {
        let mut ops = Vec::new();
        for l in lines {
            ops.extend(self.double_line(l[0], l[1], true));
        }
        ops
    }

    /// Fill operations of `polys` for the options' fill pattern; solid fills are separate.
    fn pattern_fill(&mut self, polys: &[Vec<P>]) -> OpSet {
        let angle = self.o.hachure_angle;
        let ops = match self.o.fill_style {
            FillKind::Zigzag => {
                let mut gap = self.o.hachure_gap;
                if gap < 0. {
                    gap = 4. * self.o.stroke_width;
                }
                gap = gap.max(0.1);
                let saved = self.o.hachure_gap;
                self.o.hachure_gap = gap;
                let lines = self.hachure_lines(polys, angle);
                self.o.hachure_gap = saved;
                let rad = PI / 180. * angle;
                let (dx, dy) = (0.5 * gap * rad.cos(), 0.5 * gap * rad.sin());
                let mut split = Vec::new();
                for [a, b] in lines {
                    if dist_sq(a, b) > 0. {
                        split.push([(a.0 - dx, a.1 + dy), b]);
                        split.push([(a.0 + dx, a.1 - dy), b]);
                    }
                }
                self.render_lines(&split)
            }
            FillKind::CrossHatch => {
                let first = self.hachure_lines(polys, angle);
                let mut ops = self.render_lines(&first);
                let second = self.hachure_lines(polys, angle + 90.);
                ops.extend(self.render_lines(&second));
                ops
            }
            _ => {
                let lines = self.hachure_lines(polys, angle);
                self.render_lines(&lines)
            }
        };
        OpSet {
            kind: SetKind::FillSketch,
            ops,
        }
    }

    /// Flat fill: the polygon with every vertex displaced a little.
    fn solid_fill(&mut self, polys: &[Vec<P>]) -> OpSet {
        let t = self.o.max_randomness_offset;
        let mut ops = Vec::new();
        for poly in polys {
            if poly.len() > 2 {
                let jx = self.jitter(t, 1.);
                let jy = self.jitter(t, 1.);
                ops.push(Op::Move((poly[0].0 + jx, poly[0].1 + jy)));
                for p in &poly[1..] {
                    let jx = self.jitter(t, 1.);
                    let jy = self.jitter(t, 1.);
                    ops.push(Op::Line((p.0 + jx, p.1 + jy)));
                }
            }
        }
        OpSet {
            kind: SetKind::FillPath,
            ops,
        }
    }

    fn fill_set(&mut self, polys: &[Vec<P>]) -> OpSet {
        if self.o.fill_style == FillKind::Solid {
            self.solid_fill(polys)
        } else {
            self.pattern_fill(polys)
        }
    }

    /// A straight line.
    pub fn line(&mut self, a: P, b: P) -> Vec<OpSet> {
        vec![OpSet {
            kind: SetKind::Path,
            ops: self.double_line(a, b, false),
        }]
    }

    /// Connected segments.
    pub fn linear_path(&mut self, pts: &[P]) -> Vec<OpSet> {
        vec![OpSet {
            kind: SetKind::Path,
            ops: self.linear_ops(pts, false),
        }]
    }

    /// A closed polygon, filled when the options ask for it.
    pub fn polygon(&mut self, pts: &[P]) -> Vec<OpSet> {
        let stroke = OpSet {
            kind: SetKind::Path,
            ops: self.linear_ops(pts, true),
        };
        let mut sets = Vec::new();
        if self.o.fill {
            sets.push(self.fill_set(&[pts.to_vec()]));
        }
        sets.push(stroke);
        sets
    }

    /// A rectangle with sharp corners.
    pub fn rectangle(&mut self, x: f64, y: f64, w: f64, h: f64) -> Vec<OpSet> {
        self.polygon(&[(x, y), (x + w, y), (x + w, y + h), (x, y + h)])
    }

    /// An ellipse centered on `(cx, cy)`.
    pub fn ellipse(&mut self, cx: f64, cy: f64, w: f64, h: f64) -> Vec<OpSet> {
        let params = self.ellipse_params(w, h);
        let (ops, estimate) = self.ellipse_ops((cx, cy), params);
        let mut sets = Vec::new();
        if self.o.fill {
            if self.o.fill_style == FillKind::Solid {
                let (again, _) = self.ellipse_ops((cx, cy), params);
                sets.push(OpSet {
                    kind: SetKind::FillPath,
                    ops: again,
                });
            } else {
                sets.push(self.pattern_fill(&[estimate]));
            }
        }
        sets.push(OpSet {
            kind: SetKind::Path,
            ops,
        });
        sets
    }

    /// A smooth curve through `pts`, filled when the options ask for it.
    pub fn curve(&mut self, pts: &[P]) -> Vec<OpSet> {
        let stroke = OpSet {
            kind: SetKind::Path,
            ops: self.curve_ops(pts),
        };
        let mut sets = Vec::new();
        if self.o.fill && pts.len() >= 3 {
            if self.o.fill_style == FillKind::Solid {
                let saved = self.o.clone();
                self.o.disable_multi_stroke = true;
                self.o.roughness = if saved.roughness != 0. {
                    saved.roughness + saved.fill_shape_roughness_gain
                } else {
                    0.
                };
                let ops = self.curve_ops(pts);
                self.o = saved;
                sets.push(OpSet {
                    kind: SetKind::FillPath,
                    ops: merged(ops),
                });
            } else {
                let bez = curve_to_bezier(pts, 0.);
                let flat = points_on_bezier(&bez, 10., Some((1. + self.o.roughness) / 2.));
                sets.push(self.pattern_fill(&[flat]));
            }
        }
        sets.push(stroke);
        sets
    }

    /// Bowed or exact bezier from `start` (rough.js `_bezierTo`).
    fn bezier_to(&mut self, c1: P, c2: P, end: P, start: P) -> Vec<Op> {
        let base = if self.o.max_randomness_offset != 0. {
            self.o.max_randomness_offset
        } else {
            1.
        };
        let amounts = [base, base + 0.3];
        let passes = if self.o.disable_multi_stroke { 1 } else { 2 };
        let keep = self.o.preserve_vertices;
        let mut ops = Vec::new();
        for (f, &amount) in amounts.iter().enumerate().take(passes) {
            if f == 0 {
                ops.push(Op::Move(start));
            } else {
                let (jx, jy) = if keep {
                    (0., 0.)
                } else {
                    (self.jitter(amounts[0], 1.), self.jitter(amounts[0], 1.))
                };
                ops.push(Op::Move((start.0 + jx, start.1 + jy)));
            }
            let end_p = if keep {
                end
            } else {
                (
                    end.0 + self.jitter(amount, 1.),
                    end.1 + self.jitter(amount, 1.),
                )
            };
            let a = (
                c1.0 + self.jitter(amount, 1.),
                c1.1 + self.jitter(amount, 1.),
            );
            let b = (
                c2.0 + self.jitter(amount, 1.),
                c2.1 + self.jitter(amount, 1.),
            );
            ops.push(Op::Curve(a, b, end_p));
        }
        ops
    }

    fn path_ops(&mut self, cmds: &[Cmd]) -> Vec<Op> {
        let mut ops = Vec::new();
        let mut cur = (0., 0.);
        let mut first = (0., 0.);
        for c in cmds {
            match *c {
                Cmd::Move(p) => {
                    cur = p;
                    first = p;
                }
                Cmd::Line(p) => {
                    ops.extend(self.double_line(cur, p, false));
                    cur = p;
                }
                Cmd::Curve(a, b, e) => {
                    ops.extend(self.bezier_to(a, b, e, cur));
                    cur = e;
                }
                Cmd::Close => {
                    ops.extend(self.double_line(cur, first, false));
                    cur = first;
                }
            }
        }
        ops
    }

    /// An SVG path made of `M`, `L`, `C`, `Q` and `Z` commands, sketched and filled.
    pub fn path(&mut self, d: &str) -> Vec<OpSet> {
        let cmds = parse_path(d);
        if cmds.is_empty() {
            return Vec::new();
        }
        let polys = points_on_path(&cmds, 1., (1. + self.o.roughness) / 2.);
        let stroke = OpSet {
            kind: SetKind::Path,
            ops: self.path_ops(&cmds),
        };
        let mut sets = Vec::new();
        if self.o.fill {
            if self.o.fill_style == FillKind::Solid {
                if polys.len() == 1 {
                    let saved = self.o.clone();
                    self.o.disable_multi_stroke = true;
                    self.o.roughness = if saved.roughness != 0. {
                        saved.roughness + saved.fill_shape_roughness_gain
                    } else {
                        0.
                    };
                    let ops = self.path_ops(&cmds);
                    self.o = saved;
                    sets.push(OpSet {
                        kind: SetKind::FillPath,
                        ops: merged(ops),
                    });
                } else {
                    sets.push(self.solid_fill(&polys));
                }
            } else {
                sets.push(self.pattern_fill(&polys));
            }
        }
        sets.push(stroke);
        sets
    }
}

/// Drops every `Move` but the first, joining the pieces into one outline to fill.
fn merged(ops: Vec<Op>) -> Vec<Op> {
    ops.into_iter()
        .enumerate()
        .filter(|(i, op)| *i == 0 || !matches!(op, Op::Move(_)))
        .map(|(_, op)| op)
        .collect()
}

struct Edge {
    ymin: f64,
    ymax: f64,
    x: f64,
    islope: f64,
}

/// Horizontal scan lines through the rotated polygons, rounded to whole pixels and
/// rotated back; `skip` is the scan step and `gap` the spacing when the step is one.
fn scan_lines(polys: &[Vec<P>], gap: f64, angle: f64, skip: f64) -> Vec<[P; 2]> {
    let origin = (0., 0.);
    let rotated: Vec<Vec<P>> = polys
        .iter()
        .map(|p| {
            if angle != 0. {
                p.iter().map(|&q| rotate_about(q, origin, angle)).collect()
            } else {
                p.clone()
            }
        })
        .collect();
    let mut closed: Vec<Vec<P>> = Vec::new();
    for poly in &rotated {
        let mut t = poly.clone();
        if let (Some(&f), Some(&l)) = (t.first(), t.last()) {
            if f != l {
                t.push(f);
            }
        }
        if t.len() > 2 {
            closed.push(t);
        }
    }
    let mut edges = Vec::new();
    for t in &closed {
        for w in t.windows(2) {
            let (s, n) = (w[0], w[1]);
            // A NaN edge would never become active, and the scan would never end.
            let finite = [s.0, s.1, n.0, n.1].iter().all(|v| v.is_finite());
            if finite && s.1 != n.1 {
                let ymin = s.1.min(n.1);
                edges.push(Edge {
                    ymin,
                    ymax: s.1.max(n.1),
                    x: if ymin == s.1 { s.0 } else { n.0 },
                    islope: (n.0 - s.0) / (n.1 - s.1),
                });
            }
        }
    }
    let mut out: Vec<[P; 2]> = Vec::new();
    if edges.is_empty() {
        return out;
    }
    edges.sort_by(|a, b| {
        a.ymin
            .total_cmp(&b.ymin)
            .then(a.x.total_cmp(&b.x))
            .then(a.ymax.total_cmp(&b.ymax))
    });
    let mut pending: std::collections::VecDeque<Edge> = edges.into();
    let mut active: Vec<Edge> = Vec::new();
    let mut y = pending[0].ymin;
    let height = pending.iter().fold(y, |m, e| m.max(e.ymax)) - y;
    if !height.is_finite() {
        return out;
    }
    let (mut gap, mut skip) = (gap, skip);
    if height / gap > MAX_SCAN_LINES || height / skip > 10. * MAX_SCAN_LINES {
        gap = gap.max(height / MAX_SCAN_LINES);
        skip = gap;
    }
    let mut count = 0f64;
    while (!active.is_empty() || !pending.is_empty()) && out.len() < MAX_HATCH_SEGMENTS {
        while pending.front().is_some_and(|e| e.ymin <= y) {
            if let Some(e) = pending.pop_front() {
                active.push(e);
            }
        }
        active.retain(|e| e.ymax > y);
        active.sort_by(|a, b| a.x.total_cmp(&b.x));
        if (skip != 1. || count % gap == 0.) && active.len() > 1 {
            let mut t = 0;
            while t + 1 < active.len() {
                out.push([(js_round(active[t].x), y), (js_round(active[t + 1].x), y)]);
                t += 2;
            }
        }
        y += skip;
        for e in &mut active {
            e.x += skip * e.islope;
        }
        count += 1.;
    }
    if angle != 0. {
        for l in &mut out {
            l[0] = rotate_about(l[0], origin, -angle);
            l[1] = rotate_about(l[1], origin, -angle);
        }
    }
    out
}

/// Bezier control points through `pts` as a Catmull-Rom spline (rough.js `curveToBezier`).
fn curve_to_bezier(pts: &[P], tightness: f64) -> Vec<P> {
    let n = pts.len();
    if n == 3 {
        return vec![pts[0], pts[1], pts[2], pts[2]];
    }
    let mut s = vec![pts[0], pts[0]];
    for (i, &p) in pts.iter().enumerate().skip(1) {
        s.push(p);
        if i == n - 1 {
            s.push(p);
        }
    }
    let o = 1. - tightness;
    let mut out = vec![s[0]];
    let mut t = 1;
    while t + 2 < s.len() {
        let e = s[t];
        out.push((
            e.0 + (o * s[t + 1].0 - o * s[t - 1].0) / 6.,
            e.1 + (o * s[t + 1].1 - o * s[t - 1].1) / 6.,
        ));
        out.push((
            s[t + 1].0 + (o * s[t].0 - o * s[t + 2].0) / 6.,
            s[t + 1].1 + (o * s[t].1 - o * s[t + 2].1) / 6.,
        ));
        out.push(s[t + 1]);
        t += 1;
    }
    out
}

fn flatten_bezier(t: &[P], tolerance: f64, depth: u32, out: &mut Vec<P>) {
    let (s, n, a, o) = (t[0], t[1], t[2], t[3]);
    let mut h = (3. * n.0 - 2. * s.0 - o.0).powi(2);
    let mut r = (3. * n.1 - 2. * s.1 - o.1).powi(2);
    let i = (3. * a.0 - 2. * o.0 - s.0).powi(2);
    let c = (3. * a.1 - 2. * o.1 - s.1).powi(2);
    h = h.max(i);
    r = r.max(c);
    let spread = h + r;
    // Huge or non-finite coordinates never flatten: stop, and keep NaN out of the outline.
    let bounded = |p: &P| p.0.is_finite() && p.1.is_finite();
    if !spread.is_finite() || !t.iter().all(bounded) {
        return;
    }
    if spread < tolerance || depth == 0 {
        match out.last() {
            Some(&last) => {
                if dist_sq(last, s).sqrt() > 1. {
                    out.push(s);
                }
            }
            None => out.push(s),
        }
        out.push(o);
    } else {
        let c1 = lerp(s, n, 0.5);
        let l = lerp(n, a, 0.5);
        let u = lerp(a, o, 0.5);
        let p = lerp(c1, l, 0.5);
        let f = lerp(l, u, 0.5);
        let d = lerp(p, f, 0.5);
        flatten_bezier(&[s, c1, p, d], tolerance, depth - 1, out);
        flatten_bezier(&[d, f, u, o], tolerance, depth - 1, out);
    }
}

fn segment_dist_sq(p: P, a: P, b: P) -> f64 {
    let n = dist_sq(a, b);
    if n == 0. {
        return dist_sq(p, a);
    }
    let t = (((p.0 - a.0) * (b.0 - a.0) + (p.1 - a.1) * (b.1 - a.1)) / n).clamp(0., 1.);
    dist_sq(p, lerp(a, b, t))
}

/// Ramer-Douglas-Peucker simplification (the `points-on-curve` `simplify` semantics).
/// Uses an explicit stack: a zigzag splits once per point, too deep to recurse.
pub(super) fn simplify(t: &[P], epsilon: f64) -> Vec<P> {
    let mut out = Vec::new();
    if t.len() < 2 {
        return out;
    }
    let mut ranges = vec![(0, t.len())];
    while let Some((from, to)) = ranges.pop() {
        let (h, r) = (t[from], t[to - 1]);
        let (mut worst, mut at) = (0., 1);
        for (k, &p) in t.iter().enumerate().take(to - 1).skip(from + 1) {
            let d = segment_dist_sq(p, h, r);
            if d > worst {
                worst = d;
                at = k;
            }
        }
        if worst.sqrt() > epsilon {
            // Pushed second half first, so the first half is emitted first.
            ranges.push((at, to));
            ranges.push((from, at + 1));
        } else {
            if out.is_empty() {
                out.push(h);
            }
            out.push(r);
        }
    }
    out
}

/// Samples chained cubic beziers (`3k + 1` control points) into a polyline.
fn points_on_bezier(pts: &[P], distance: f64, simplification: Option<f64>) -> Vec<P> {
    let mut out = Vec::new();
    let segments = (pts.len().saturating_sub(1)) / 3;
    for k in 0..segments {
        flatten_bezier(&pts[3 * k..3 * k + 4], distance, MAX_BEZIER_DEPTH, &mut out);
    }
    match simplification {
        Some(e) if e > 0. => simplify(&out, e),
        _ => out,
    }
}

/// One absolute path command.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Cmd {
    Move(P),
    Line(P),
    Curve(P, P, P),
    Close,
}

/// Parses `M`, `L`, `C`, `Q` and `Z` (absolute) commands; quadratics become cubics.
/// Anything else ends the path.
fn parse_path(d: &str) -> Vec<Cmd> {
    let toks: Vec<&str> = d
        .split(|c: char| c.is_whitespace() || c == ',')
        .filter(|s| !s.is_empty())
        .collect();
    let num = |i: &mut usize| -> Option<f64> {
        let v = toks.get(*i)?.parse().ok()?;
        *i += 1;
        Some(v)
    };
    let pt = |i: &mut usize| -> Option<P> {
        let x = num(i)?;
        let y = num(i)?;
        Some((x, y))
    };
    let mut cmds = Vec::new();
    let (mut cur, mut start): (P, P) = ((0., 0.), (0., 0.));
    let mut op = ' ';
    let mut i = 0;
    while i < toks.len() {
        let t = toks[i].as_bytes();
        if t.len() == 1 && t[0].is_ascii_alphabetic() {
            op = t[0] as char;
            i += 1;
            if op == 'Z' {
                cmds.push(Cmd::Close);
                cur = start;
                continue;
            }
        }
        match op {
            'M' => {
                let Some(p) = pt(&mut i) else { break };
                cmds.push(Cmd::Move(p));
                (cur, start) = (p, p);
                op = 'L';
            }
            'L' => {
                let Some(p) = pt(&mut i) else { break };
                cmds.push(Cmd::Line(p));
                cur = p;
            }
            'C' => {
                let (Some(a), Some(b), Some(e)) = (pt(&mut i), pt(&mut i), pt(&mut i)) else {
                    break;
                };
                cmds.push(Cmd::Curve(a, b, e));
                cur = e;
            }
            'Q' => {
                let (Some(q), Some(e)) = (pt(&mut i), pt(&mut i)) else {
                    break;
                };
                let a = (
                    cur.0 + 2. * (q.0 - cur.0) / 3.,
                    cur.1 + 2. * (q.1 - cur.1) / 3.,
                );
                let b = (e.0 + 2. * (q.0 - e.0) / 3., e.1 + 2. * (q.1 - e.1) / 3.);
                cmds.push(Cmd::Curve(a, b, e));
                cur = e;
            }
            _ => break,
        }
    }
    if !matches!(cmds.first(), Some(Cmd::Move(_))) {
        return Vec::new();
    }
    cmds
}

/// The outline polygons of a path (rough.js `pointsOnPath`), simplified by `simplification`.
fn points_on_path(cmds: &[Cmd], distance: f64, simplification: f64) -> Vec<Vec<P>> {
    let mut sets: Vec<Vec<P>> = Vec::new();
    let mut poly: Vec<P> = Vec::new();
    let mut start: P = (0., 0.);
    let mut pending: Vec<P> = Vec::new();
    fn flush(pending: &mut Vec<P>, poly: &mut Vec<P>, distance: f64) {
        if pending.len() >= 4 {
            poly.extend(points_on_bezier(pending, distance, None));
        }
        pending.clear();
    }
    for c in cmds {
        match *c {
            Cmd::Move(p) => {
                flush(&mut pending, &mut poly, distance);
                if !poly.is_empty() {
                    sets.push(std::mem::take(&mut poly));
                }
                start = p;
                poly.push(p);
            }
            Cmd::Line(p) => {
                flush(&mut pending, &mut poly, distance);
                poly.push(p);
            }
            Cmd::Curve(a, b, e) => {
                if pending.is_empty() {
                    pending.push(poly.last().copied().unwrap_or(start));
                }
                pending.extend([a, b, e]);
            }
            Cmd::Close => {
                flush(&mut pending, &mut poly, distance);
                poly.push(start);
            }
        }
    }
    flush(&mut pending, &mut poly, distance);
    if !poly.is_empty() {
        sets.push(poly);
    }
    sets.into_iter()
        .map(|s| simplify(&s, simplification))
        .filter(|s| !s.is_empty())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn simplifying_a_shrinking_zigzag_does_not_recurse_once_per_point() {
        // Each split peels off one point; on a small stack recursion would overflow.
        let zigzag: Vec<P> = (0..4_000)
            .map(|i| {
                let side = if i % 2 == 0 { 1. } else { -1. };
                (f64::from(i), side * f64::from(10_000 - 2 * i))
            })
            .collect();
        let kept = std::thread::Builder::new()
            .stack_size(64 * 1024)
            .spawn(move || simplify(&zigzag, 0.75).len())
            .map(std::thread::JoinHandle::join);
        assert!(matches!(kept, Ok(Ok(n)) if n > 2));
    }

    #[test]
    fn coordinates_that_never_flatten_end_the_subdivision() {
        for bad in [f64::NAN, f64::INFINITY, 1e300] {
            let out = points_on_bezier(&[(0., 0.), (bad, 0.), (0., bad), (1., 1.)], 1., None);
            assert!(out.len() <= 2, "{bad}: {}", out.len());
        }
    }
}
