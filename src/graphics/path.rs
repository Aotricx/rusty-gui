use crate::{Color, Point, Rect};
use std::{
    f32::consts::{FRAC_PI_2, TAU},
    sync::Arc,
};

/// A single verb in a path, with absolute coordinates.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PathCommand {
    /// Starts a contour.
    MoveTo(Point),
    /// Draws a straight segment.
    LineTo(Point),
    /// Quadratic control and end point.
    QuadTo(Point, Point),
    /// Two cubic controls and end point.
    CubicTo(Point, Point, Point),
    /// Joins the contour back to its start.
    Close,
}

/// Immutable, cheaply shared sequence of path commands.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Path(Arc<[PathCommand]>);

/// One flattened contour. The closing edge is implicit.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Polyline {
    /// Vertices in path order.
    pub points: Vec<Point>,
    /// Whether to stroke a final edge back to the first vertex.
    pub closed: bool,
}

impl Path {
    /// Returns the original commands without flattening.
    pub fn commands(&self) -> &[PathCommand] {
        &self.0
    }
    /// Adaptively subdivides curves to a chord error in path units.
    /// Subdivision stops at depth 16 even for pathological inputs, and after about a million
    /// splits per path the remaining curves become their chords.
    pub fn flatten(&self, tolerance: f32) -> Vec<Polyline> {
        let tol = tolerance.max(f32::EPSILON);
        let mut out = Vec::new();
        let mut line = Polyline::default();
        let mut current = Point::ZERO;
        let mut splits = MAX_SPLITS;
        for &cmd in self.commands() {
            use PathCommand::*;
            if line.points.is_empty() && !matches!(cmd, MoveTo(_) | Close) {
                line.points.push(current);
            }
            match cmd {
                MoveTo(p) => {
                    if !line.points.is_empty() {
                        out.push(std::mem::take(&mut line));
                    }
                    line.points.push(p);
                    current = p;
                }
                Close => {
                    if let Some(&start) = line.points.first() {
                        current = start;
                        line.closed = true;
                        out.push(std::mem::take(&mut line));
                    }
                }
                LineTo(p) => {
                    line.points.push(p);
                    current = p;
                }
                QuadTo(b, p) => {
                    // Degree elevation preserves the quadratic exactly.
                    cubic(
                        &mut line.points,
                        [current, mix(current, b, 2. / 3.), mix(p, b, 2. / 3.), p],
                        tol,
                        0,
                        &mut splits,
                    );
                    current = p;
                }
                CubicTo(b, c, p) => {
                    cubic(&mut line.points, [current, b, c, p], tol, 0, &mut splits);
                    current = p;
                }
            }
        }
        if !line.points.is_empty() {
            out.push(line);
        }
        out
    }
}

fn mix(a: Point, b: Point, t: f32) -> Point {
    Point::new(a.x + (b.x - a.x) * t, a.y + (b.y - a.y) * t)
}

/// Curve splits one flattened path may spend: each adds at most one point.
const MAX_SPLITS: usize = 1 << 20;

fn cubic(out: &mut Vec<Point>, [a, b, c, d]: [Point; 4], tol: f32, depth: u8, splits: &mut usize) {
    // Bound the entire control hull against the finite chord, including backtracking.
    let (x, y) = (d.x - a.x, d.y - a.y);
    let len = x * x + y * y;
    let near = |p: Point| {
        let t = if len > 0. {
            (((p.x - a.x) * x + (p.y - a.y) * y) / len).clamp(0., 1.)
        } else {
            0.
        };
        let q = mix(a, d, t);
        (p.x - q.x).hypot(p.y - q.y) <= tol
    };
    if depth >= 16
        || *splits == 0
        || !len.is_finite()
        || ![b, c].iter().all(|p| p.x.is_finite() && p.y.is_finite())
        || (near(b) && near(c))
    {
        out.push(d);
        return;
    }
    *splits -= 1;
    let ab = mix(a, b, 0.5);
    let bc = mix(b, c, 0.5);
    let cd = mix(c, d, 0.5);
    let left = mix(ab, bc, 0.5);
    let right = mix(bc, cd, 0.5);
    let mid = mix(left, right, 0.5);
    cubic(out, [a, ab, left, mid], tol, depth + 1, splits);
    cubic(out, [mid, right, cd, d], tol, depth + 1, splits);
}

/// Mutable path recorder. Methods chain and build drains the recorder.
#[derive(Default, Clone, Debug)]
pub struct PathBuilder(Vec<PathCommand>);
impl PathBuilder {
    /// Creates an empty path recorder.
    pub fn new() -> Self {
        Self::default()
    }
    /// Starts a new contour.
    pub fn move_to(&mut self, p: Point) -> &mut Self {
        self.0.push(PathCommand::MoveTo(p));
        self
    }
    /// Appends a line.
    pub fn line_to(&mut self, p: Point) -> &mut Self {
        self.0.push(PathCommand::LineTo(p));
        self
    }
    /// Appends a quadratic Bézier.
    pub fn quad_to(&mut self, b: Point, p: Point) -> &mut Self {
        self.0.push(PathCommand::QuadTo(b, p));
        self
    }
    /// Appends a cubic Bézier.
    pub fn cubic_to(&mut self, b: Point, c: Point, p: Point) -> &mut Self {
        self.0.push(PathCommand::CubicTo(b, c, p));
        self
    }
    /// Adds a clockwise rectangle.
    pub fn rect(&mut self, r: Rect) -> &mut Self {
        self.move_to(Point::new(r.x, r.y))
            .line_to(Point::new(r.right(), r.y))
            .line_to(Point::new(r.right(), r.bottom()))
            .line_to(Point::new(r.x, r.bottom()))
            .close()
    }
    /// Adds a clockwise rectangle with a uniform corner radius.
    pub fn rounded_rect(&mut self, r: Rect, radius: f32) -> &mut Self {
        let k = radius.min(r.width.min(r.height) * 0.5);
        if k <= 0. {
            return self.rect(r);
        }
        let (x, y, u, v) = (r.x, r.y, r.right(), r.bottom());
        let h = k * (1. - 4. / 3. * (std::f32::consts::FRAC_PI_8).tan());
        self.move_to(Point::new(x + k, y))
            .line_to(Point::new(u - k, y))
            .cubic_to(
                Point::new(u - h, y),
                Point::new(u, y + h),
                Point::new(u, y + k),
            )
            .line_to(Point::new(u, v - k))
            .cubic_to(
                Point::new(u, v - h),
                Point::new(u - h, v),
                Point::new(u - k, v),
            )
            .line_to(Point::new(x + k, v))
            .cubic_to(
                Point::new(x + h, v),
                Point::new(x, v - h),
                Point::new(x, v - k),
            )
            .line_to(Point::new(x, y + k))
            .cubic_to(
                Point::new(x, y + h),
                Point::new(x + h, y),
                Point::new(x + k, y),
            )
            .close()
    }
    /// Adds a closed clockwise circle.
    pub fn circle(&mut self, center: Point, radius: f32) -> &mut Self {
        if radius > 0. {
            self.arc(center, radius, 0., TAU).close();
        }
        self
    }
    /// Starts a new contour at the start angle and sweeps by a signed angle
    /// in radians (clockwise positive, limited to one revolution).
    pub fn arc(&mut self, center: Point, r: f32, start: f32, sweep: f32) -> &mut Self {
        if r <= 0. || !r.is_finite() || !start.is_finite() || !sweep.is_finite() || sweep == 0. {
            return self;
        }
        let sweep = sweep.clamp(-TAU, TAU);
        let n = (sweep.abs() / FRAC_PI_2).ceil().max(1.) as usize;
        let step = sweep / n as f32;
        let k = 4. / 3. * (step / 4.).tan();
        let at = |a: f32, t: f32| {
            let (s, c) = a.sin_cos();
            Point::new(center.x + r * (c - t * s), center.y + r * (s + t * c))
        };
        self.move_to(at(start, 0.));
        for i in 0..n {
            let a = start + i as f32 * step;
            let b = if i + 1 == n && sweep.abs() == TAU {
                start
            } else {
                a + step
            };
            self.cubic_to(at(a, k), at(b, -k), at(b, 0.));
        }
        self
    }
    /// Closes the current contour.
    pub fn close(&mut self) -> &mut Self {
        self.0.push(PathCommand::Close);
        self
    }
    /// Returns the completed path and resets the builder.
    pub fn build(&mut self) -> Path {
        Path(std::mem::take(&mut self.0).into())
    }
}

/// Determines which spans of a compound path are inside.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FillRule {
    /// Signed winding must be nonzero.
    NonZero,
    /// An odd crossing count is inside.
    EvenOdd,
}
/// Solid path paint.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Fill {
    /// Source color.
    pub color: Color,
    /// Interior selection rule.
    pub rule: FillRule,
}
impl Fill {
    /// Creates a nonzero winding fill.
    pub fn new(color: Color) -> Self {
        Self {
            color,
            rule: FillRule::NonZero,
        }
    }
}
/// Treatment of a stroked corner.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LineJoin {
    /// Intersect offsets, beveling beyond four half-widths.
    Miter,
    /// Circular outer arc.
    Round,
    /// Straight chord across the outer corner.
    Bevel,
}
/// Treatment of an open stroke endpoint.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LineCap {
    /// End at the endpoint.
    Butt,
    /// Extend by a semicircle.
    Round,
    /// Extend by half the stroke width.
    Square,
}
/// Solid stroke style in path coordinates.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Stroke {
    /// Full width before transforms.
    pub width: f32,
    /// Stroke color.
    pub color: Color,
    /// Corner treatment.
    pub join: LineJoin,
    /// Endpoint treatment.
    pub cap: LineCap,
}
impl Stroke {
    /// Creates a mitered, butt-capped stroke.
    pub fn new(width: f32, color: Color) -> Self {
        Self {
            width,
            color,
            join: LineJoin::Miter,
            cap: LineCap::Butt,
        }
    }
}
