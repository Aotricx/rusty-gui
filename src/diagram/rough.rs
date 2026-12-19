//! Hand-drawn strokes after the sketchy algorithm Excalidraw uses: a seeded random walk
//! that doubles every line with a small, repeatable wobble.
use std::f64::consts::PI;

/// A path segment in scene units.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Seg {
    /// Starts a contour.
    Move(f64, f64),
    /// Straight line.
    Line(f64, f64),
    /// Cubic curve: two control points and the end.
    Cubic(f64, f64, f64, f64, f64, f64),
}

/// Park-Miller generator of the sketchy algorithm. The same seed always gives the same drawing.
pub struct Rng(i32);

impl Rng {
    /// Starts the sequence for `seed` (0 is treated as 1).
    pub fn new(seed: i64) -> Self {
        let s = seed as i32;
        Self(if s == 0 { 1 } else { s })
    }
    /// Next value in `[0, 1)`.
    pub fn next(&mut self) -> f64 {
        self.0 = self.0.wrapping_mul(48271);
        f64::from(self.0 & 0x7fff_ffff) / 2_147_483_648.0
    }
}

/// How rough a drawing is.
#[derive(Clone, Copy, Debug)]
pub struct Opts {
    /// 0 for clean lines; Excalidraw offers 0, 1 and 2.
    pub roughness: f64,
    /// Largest wobble in scene units.
    pub max_offset: f64,
    /// Sideways bow of long lines.
    pub bowing: f64,
    /// Draw each line once instead of twice.
    pub single: bool,
    /// Keep corners exact.
    pub preserve_vertices: bool,
    /// Hatch spacing.
    pub hachure_gap: f64,
    /// Hatch angle in degrees.
    pub hachure_angle: f64,
}

impl Opts {
    /// Excalidraw's options for an element's stroke width, roughness and dash style.
    pub fn new(roughness: f64, stroke_width: f64, single: bool) -> Self {
        Self { roughness, max_offset: 2., bowing: 1., single, preserve_vertices: false, hachure_gap: (stroke_width * 4.).max(4.), hachure_angle: -41. }
    }
}

fn offset(min: f64, max: f64, o: &Opts, rng: &mut Rng, gain: f64) -> f64 {
    o.roughness * gain * (rng.next() * (max - min) + min)
}
fn offset_opt(x: f64, o: &Opts, rng: &mut Rng, gain: f64) -> f64 {
    offset(-x, x, o, rng, gain)
}

fn one_line(x1: f64, y1: f64, x2: f64, y2: f64, o: &Opts, rng: &mut Rng, mv: bool, overlay: bool, out: &mut Vec<Seg>) {
    let len_sq = (x1 - x2).powi(2) + (y1 - y2).powi(2);
    let len = len_sq.sqrt();
    let gain = if len < 200. { 1. } else if len > 500. { 0.4 } else { -0.001_666_8 * len + 1.233_334 };
    let mut off = o.max_offset;
    if off * off * 100. > len_sq {
        off = len / 10.;
    }
    let half = off / 2.;
    let diverge = 0.2 + rng.next() * 0.2;
    let mut mid_x = o.bowing * o.max_offset * (y2 - y1) / 200.;
    let mut mid_y = o.bowing * o.max_offset * (x1 - x2) / 200.;
    mid_x = offset_opt(mid_x, o, rng, gain);
    mid_y = offset_opt(mid_y, o, rng, gain);
    let pv = o.preserve_vertices;
    let jit = |amount: f64, rng: &mut Rng| offset_opt(amount, o, rng, gain);
    if mv {
        let amount = if overlay { half } else { off };
        let (dx, dy) = if pv { (0., 0.) } else { (jit(amount, rng), jit(amount, rng)) };
        out.push(Seg::Move(x1 + dx, y1 + dy));
    }
    let amount = if overlay { half } else { off };
    let c1 = (mid_x + x1 + (x2 - x1) * diverge + jit(amount, rng), mid_y + y1 + (y2 - y1) * diverge + jit(amount, rng));
    let c2 = (mid_x + x1 + 2. * (x2 - x1) * diverge + jit(amount, rng), mid_y + y1 + 2. * (y2 - y1) * diverge + jit(amount, rng));
    let end = if pv { (x2, y2) } else { (x2 + jit(amount, rng), y2 + jit(amount, rng)) };
    out.push(Seg::Cubic(c1.0, c1.1, c2.0, c2.1, end.0, end.1));
}

/// A line drawn twice with different wobble.
pub fn line(x1: f64, y1: f64, x2: f64, y2: f64, o: &Opts, rng: &mut Rng) -> Vec<Seg> {
    let mut out = Vec::new();
    one_line(x1, y1, x2, y2, o, rng, true, false, &mut out);
    if !o.single {
        one_line(x1, y1, x2, y2, o, rng, true, true, &mut out);
    }
    out
}

/// A connected sequence of lines, optionally closed.
pub fn linear_path(points: &[(f64, f64)], close: bool, o: &Opts, rng: &mut Rng) -> Vec<Seg> {
    let mut out = Vec::new();
    if points.len() > 2 {
        for w in points.windows(2) {
            out.extend(line(w[0].0, w[0].1, w[1].0, w[1].1, o, rng));
        }
        if close {
            let (a, b) = (points[points.len() - 1], points[0]);
            out.extend(line(a.0, a.1, b.0, b.1, o, rng));
        }
    } else if points.len() == 2 {
        out.extend(line(points[0].0, points[0].1, points[1].0, points[1].1, o, rng));
    }
    out
}

/// A smooth curve through `points` (Catmull-Rom with the sketchy algorithm's conventions).
pub fn curve(points: &[(f64, f64)], o: &Opts, rng: &mut Rng) -> Vec<Seg> {
    let n = points.len();
    let mut out = Vec::new();
    if n > 3 {
        out.push(Seg::Move(points[1].0, points[1].1));
        for i in 1..n - 2 {
            let (p0, p1, p2, p3) = (points[i - 1], points[i], points[i + 1], points[i + 2]);
            out.push(Seg::Cubic(
                p1.0 + (p2.0 - p0.0) / 6.,
                p1.1 + (p2.1 - p0.1) / 6.,
                p2.0 + (p1.0 - p3.0) / 6.,
                p2.1 + (p1.1 - p3.1) / 6.,
                p2.0,
                p2.1,
            ));
        }
    } else if n == 3 {
        out.push(Seg::Move(points[1].0, points[1].1));
        out.push(Seg::Cubic(points[1].0, points[1].1, points[2].0, points[2].1, points[2].0, points[2].1));
    } else if n == 2 {
        out.extend(line(points[0].0, points[0].1, points[1].0, points[1].1, o, rng));
    }
    out
}

fn ellipse_points(inc: f64, cx: f64, cy: f64, rx: f64, ry: f64, off: f64, overlap: f64, o: &Opts, rng: &mut Rng) -> Vec<(f64, f64)> {
    let mut all = Vec::new();
    if o.roughness == 0. {
        let inc = inc / 4.;
        all.push((cx + rx * (-inc).cos(), cy + ry * (-inc).sin()));
        let mut a = 0.;
        while a <= PI * 2. {
            all.push((cx + rx * a.cos(), cy + ry * a.sin()));
            a += inc;
        }
        all.push((cx + rx, cy));
        all.push((cx + rx * inc.cos(), cy + ry * inc.sin()));
        return all;
    }
    let rad = offset_opt(0.5, o, rng, 1.) - PI / 2.;
    let j = |rng: &mut Rng| offset_opt(off, o, rng, 1.);
    all.push((j(rng) + cx + 0.9 * rx * (rad - inc).cos(), j(rng) + cy + 0.9 * ry * (rad - inc).sin()));
    let end = PI * 2. + rad - 0.01;
    let mut a = rad;
    while a < end {
        all.push((j(rng) + cx + rx * a.cos(), j(rng) + cy + ry * a.sin()));
        a += inc;
    }
    all.push((j(rng) + cx + rx * (rad + PI * 2. + overlap * 0.5).cos(), j(rng) + cy + ry * (rad + PI * 2. + overlap * 0.5).sin()));
    all.push((j(rng) + cx + 0.98 * rx * (rad + overlap).cos(), j(rng) + cy + 0.98 * ry * (rad + overlap).sin()));
    all.push((j(rng) + cx + 0.9 * rx * (rad + overlap * 0.5).cos(), j(rng) + cy + 0.9 * ry * (rad + overlap * 0.5).sin()));
    all
}

/// An ellipse centred at `(cx, cy)`; returns the strokes and the outline polygon used for filling.
pub fn ellipse(cx: f64, cy: f64, width: f64, height: f64, o: &Opts, rng: &mut Rng) -> (Vec<Seg>, Vec<(f64, f64)>) {
    let step = 9.;
    let psq = (PI * 2. * (((width / 2.).powi(2) + (height / 2.).powi(2)) / 2.).sqrt()).sqrt();
    let count = (step_max(step, (step / 200f64.sqrt()) * psq)).ceil();
    let inc = PI * 2. / count;
    let fit = 1. - 0.95;
    let mut rx = (width / 2.).abs();
    let mut ry = (height / 2.).abs();
    rx += offset_opt(rx * fit, o, rng, 1.);
    ry += offset_opt(ry * fit, o, rng, 1.);
    let overlap = inc * offset(0.1, offset(0.4, 1., o, rng, 1.), o, rng, 1.);
    let first = ellipse_points(inc, cx, cy, rx, ry, 1., overlap, o, rng);
    let mut out = curve(&first, o, rng);
    if !o.single && o.roughness != 0. {
        let second = ellipse_points(inc, cx, cy, rx, ry, 1.5, 0., o, rng);
        out.extend(curve(&second, o, rng));
    }
    (out, first)
}

fn step_max(a: f64, b: f64) -> f64 {
    a.max(b)
}

/// One cubic drawn twice with wobble, as the algorithm renders SVG curves.
fn bezier_to(from: (f64, f64), c1: (f64, f64), c2: (f64, f64), to: (f64, f64), o: &Opts, rng: &mut Rng, out: &mut Vec<Seg>) {
    let ros = [o.max_offset, o.max_offset + 0.2];
    let passes = if o.single { 1 } else { 2 };
    for (i, ro) in ros.iter().take(passes).enumerate() {
        if i == 0 {
            out.push(Seg::Move(from.0, from.1));
        } else {
            out.push(Seg::Move(from.0 + offset_opt(ros[0], o, rng, 1.), from.1 + offset_opt(ros[0], o, rng, 1.)));
        }
        let j = |rng: &mut Rng| offset_opt(*ro, o, rng, 1.);
        let end = if o.preserve_vertices { to } else { (to.0 + j(rng), to.1 + j(rng)) };
        out.push(Seg::Cubic(c1.0 + j(rng), c1.1 + j(rng), c2.0 + j(rng), c2.1 + j(rng), end.0, end.1));
    }
}

/// A smooth stroke through `points`, drawn twice, the way Excalidraw draws rounded lines.
pub fn curve_through(points: &[(f64, f64)], o: &Opts, rng: &mut Rng) -> Vec<Seg> {
    let pass = |offset: f64, rng: &mut Rng| {
        let mut ps = Vec::with_capacity(points.len() + 2);
        let first = points[0];
        ps.push((first.0 + offset_opt(offset, o, rng, 1.), first.1 + offset_opt(offset, o, rng, 1.)));
        for (i, p) in points.iter().enumerate() {
            ps.push((p.0 + offset_opt(offset, o, rng, 1.), p.1 + offset_opt(offset, o, rng, 1.)));
            if i == points.len() - 1 {
                ps.push((p.0 + offset_opt(offset, o, rng, 1.), p.1 + offset_opt(offset, o, rng, 1.)));
            }
        }
        curve(&ps, o, rng)
    };
    if points.len() < 2 {
        return Vec::new();
    }
    let mut out = pass(1. * (1. + o.roughness * 0.2), rng);
    if !o.single {
        out.extend(pass(1.5 * (1. + 0.22 * o.roughness), rng));
    }
    out
}

/// A closed polygon with its corners rounded by `radius` (clamped to half of each edge).
pub fn rounded_polygon(points: &[(f64, f64)], radius: f64, o: &Opts, rng: &mut Rng) -> (Vec<Seg>, Vec<(f64, f64)>) {
    let n = points.len();
    let mut out = Vec::new();
    let mut outline = Vec::new();
    // For every corner: where the incoming edge ends and the outgoing edge starts.
    let mut corners = Vec::with_capacity(n);
    for i in 0..n {
        let (p, a, b) = (points[i], points[(i + n - 1) % n], points[(i + 1) % n]);
        let (da, db) = (dist(p, a), dist(p, b));
        let r = radius.min(da / 2.).min(db / 2.);
        let toward = |q: (f64, f64), d: f64| if d == 0. { p } else { (p.0 + (q.0 - p.0) * r / d, p.1 + (q.1 - p.1) * r / d) };
        corners.push((toward(a, da), p, toward(b, db)));
    }
    for i in 0..n {
        let (_, p, exit) = corners[i];
        let (enter_next, p_next, _) = corners[(i + 1) % n];
        let (enter, _, _) = corners[i];
        // Corner curve from `enter` to `exit`, as a quadratic through the vertex.
        let q = |a: (f64, f64), c: (f64, f64), b: (f64, f64)| ((a.0 + 2. * (c.0 - a.0) / 3., a.1 + 2. * (c.1 - a.1) / 3.), (b.0 + 2. * (c.0 - b.0) / 3., b.1 + 2. * (c.1 - b.1) / 3.));
        if radius > 0. {
            let (c1, c2) = q(enter, p, exit);
            bezier_to(enter, c1, c2, exit, o, rng, &mut out);
            outline.extend([enter, exit]);
        } else {
            outline.push(p);
        }
        let _ = p_next;
        out.extend(line(exit.0, exit.1, enter_next.0, enter_next.1, o, rng));
    }
    (out, outline)
}

fn dist(a: (f64, f64), b: (f64, f64)) -> f64 {
    ((a.0 - b.0).powi(2) + (a.1 - b.1).powi(2)).sqrt()
}

/// Opaque fill: the outline traced with the algorithm's wobble.
pub fn solid_fill(points: &[(f64, f64)], o: &Opts, rng: &mut Rng) -> Vec<Seg> {
    let mut out = Vec::new();
    let ro = o.max_offset;
    for (i, p) in points.iter().enumerate() {
        let q = (p.0 + offset_opt(ro, o, rng, 1.), p.1 + offset_opt(ro, o, rng, 1.));
        out.push(if i == 0 { Seg::Move(q.0, q.1) } else { Seg::Line(q.0, q.1) });
    }
    out
}

fn rotate(points: &mut [(f64, f64)], degrees: f64) {
    let r = degrees.to_radians();
    let (c, s) = (r.cos(), r.sin());
    for p in points {
        *p = (p.0 * c - p.1 * s, p.0 * s + p.1 * c);
    }
}

/// Parallel hatch lines across a polygon at `angle` degrees, `gap` apart.
pub fn hachure_lines(polygon: &[(f64, f64)], gap: f64, angle: f64) -> Vec<((f64, f64), (f64, f64))> {
    let turn = (angle + 90.).round();
    let mut pts = polygon.to_vec();
    if pts.first() != pts.last() {
        if let Some(f) = pts.first().copied() {
            pts.push(f);
        }
    }
    rotate(&mut pts, turn);
    struct Edge {
        ymin: f64,
        ymax: f64,
        x: f64,
        islope: f64,
    }
    let mut edges: Vec<Edge> = pts
        .windows(2)
        .filter(|w| w[0].1 != w[1].1)
        .map(|w| {
            let (p1, p2) = (w[0], w[1]);
            let ymin = p1.1.min(p2.1);
            Edge { ymin, ymax: p1.1.max(p2.1), x: if ymin == p1.1 { p1.0 } else { p2.0 }, islope: (p2.0 - p1.0) / (p2.1 - p1.1) }
        })
        .collect();
    edges.sort_by(|a, b| a.ymin.total_cmp(&b.ymin).then(a.x.total_cmp(&b.x)).then(a.ymax.total_cmp(&b.ymax)));
    let gap = gap.max(0.1);
    let mut lines = Vec::new();
    let Some(first) = edges.first() else { return lines };
    let mut y = first.ymin;
    let mut active: Vec<Edge> = Vec::new();
    let mut guard = 0;
    while (!active.is_empty() || !edges.is_empty()) && guard < 20_000 {
        guard += 1;
        let take = edges.iter().take_while(|e| e.ymin <= y).count();
        active.extend(edges.drain(..take));
        active.retain(|e| e.ymax > y);
        active.sort_by(|a, b| a.x.total_cmp(&b.x));
        if active.len() > 1 {
            for pair in active.chunks(2) {
                if let [a, b] = pair {
                    lines.push(((a.x.round(), y), (b.x.round(), y)));
                }
            }
        }
        y += gap;
        for e in &mut active {
            e.x += gap * e.islope;
        }
    }
    let back = -turn;
    lines
        .into_iter()
        .map(|(a, b)| {
            let mut p = [a, b];
            rotate(&mut p, back);
            (p[0], p[1])
        })
        .collect()
}

/// Hatched fill strokes for a polygon in the given style (`hachure`, `cross-hatch`, `zigzag`).
pub fn hatch_fill(polygon: &[(f64, f64)], style: &str, o: &Opts, rng: &mut Rng) -> Vec<Seg> {
    let mut out = Vec::new();
    let pass = |angle: f64, gap: f64, rng: &mut Rng, out: &mut Vec<Seg>| {
        for (a, b) in hachure_lines(polygon, gap, angle) {
            out.extend(line(a.0, a.1, b.0, b.1, o, rng));
        }
    };
    match style {
        "cross-hatch" => {
            pass(o.hachure_angle, o.hachure_gap, rng, &mut out);
            pass(o.hachure_angle + 90., o.hachure_gap, rng, &mut out);
        }
        "zigzag" => {
            let gap = o.hachure_gap;
            let lines = hachure_lines(polygon, gap * 2., o.hachure_angle);
            for (a, b) in lines {
                let len = dist(a, b);
                let count = (len / (2. * gap)).floor().max(1.);
                let (dx, dy) = ((b.0 - a.0) / count, (b.1 - a.1) / count);
                let (nx, ny) = (-dy, dx);
                let norm = (nx * nx + ny * ny).sqrt().max(1e-9);
                let (nx, ny) = (nx / norm * gap, ny / norm * gap);
                let mut pts = vec![a];
                for i in 0..count as usize {
                    let base = (a.0 + dx * i as f64, a.1 + dy * i as f64);
                    pts.push((base.0 + dx * 0.5 + nx, base.1 + dy * 0.5 + ny));
                    pts.push((base.0 + dx, base.1 + dy));
                }
                out.extend(linear_path(&pts, false, o, rng));
            }
        }
        _ => pass(o.hachure_angle, o.hachure_gap, rng, &mut out),
    }
    out
}

/// Flattens segments to polylines for hit testing and dashing.
pub fn flatten(segs: &[Seg]) -> Vec<Vec<(f64, f64)>> {
    let mut out: Vec<Vec<(f64, f64)>> = Vec::new();
    let mut cur: Vec<(f64, f64)> = Vec::new();
    let mut at = (0., 0.);
    for s in segs {
        match *s {
            Seg::Move(x, y) => {
                if cur.len() > 1 {
                    out.push(std::mem::take(&mut cur));
                }
                cur = vec![(x, y)];
                at = (x, y);
            }
            Seg::Line(x, y) => {
                cur.push((x, y));
                at = (x, y);
            }
            Seg::Cubic(a, b, c, d, x, y) => {
                for i in 1..=12 {
                    let t = f64::from(i) / 12.;
                    let u = 1. - t;
                    cur.push((
                        u * u * u * at.0 + 3. * u * u * t * a + 3. * u * t * t * c + t * t * t * x,
                        u * u * u * at.1 + 3. * u * u * t * b + 3. * u * t * t * d + t * t * t * y,
                    ));
                }
                at = (x, y);
            }
        }
    }
    if cur.len() > 1 {
        out.push(cur);
    }
    out
}

/// Splits polylines into dashes: `on` units drawn, `off` units skipped.
pub fn dash(lines: &[Vec<(f64, f64)>], on: f64, off: f64) -> Vec<Seg> {
    let mut out = Vec::new();
    for l in lines {
        let (mut drawing, mut left) = (true, on);
        let mut start = true;
        for w in l.windows(2) {
            let (mut a, b) = (w[0], w[1]);
            let mut seg = dist(a, b);
            while seg > 1e-9 {
                let step = seg.min(left);
                let t = step / seg;
                let m = (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t);
                if drawing {
                    if start {
                        out.push(Seg::Move(a.0, a.1));
                    }
                    out.push(Seg::Line(m.0, m.1));
                    start = false;
                }
                left -= step;
                seg -= step;
                a = m;
                if left <= 1e-9 {
                    drawing = !drawing;
                    left = if drawing { on } else { off };
                    start = true;
                }
            }
        }
    }
    out
}
