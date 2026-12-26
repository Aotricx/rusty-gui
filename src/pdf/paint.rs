//! The surface a page is painted on: layers, what cuts off, and mixing colors.
use crate::Point;
use crate::cff::Step;
use crate::graphics::{FillRule, LineCap, LineJoin, Polyline, Stroke, contour_rows, pen_contours};
use std::sync::Arc;

/// Parts of a pixel an edge may be off.
const TOLERANCE: f32 = 0.1;
/// Dashes of one line. More of them are finer than a pixel or a trick.
const MAX_DASHES: usize = 100_000;

/// `[a, b, c, d, e, f]` maps `(x, y)` to `(ax + cy + e, bx + dy + f)`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Matrix(pub [f64; 6]);
impl Matrix {
    pub const SAME: Self = Self([1., 0., 0., 1., 0., 0.]);
    /// This one first, then `next`.
    pub fn then(self, next: Self) -> Self {
        let ([a, b, c, d, e, f], [u, v, w, x, y, z]) = (self.0, next.0);
        Self([
            a * u + b * w,
            a * v + b * x,
            c * u + d * w,
            c * v + d * x,
            e * u + f * w + y,
            e * v + f * x + z,
        ])
    }
    pub fn apply(self, x: f64, y: f64) -> (f64, f64) {
        let [a, b, c, d, e, f] = self.0;
        (a * x + c * y + e, b * x + d * y + f)
    }
    pub fn back(self) -> Option<Self> {
        let [a, b, c, d, e, f] = self.0;
        let det = a * d - b * c;
        (det != 0. && det.is_finite())
            .then(|| Self([d, -b, -c, a, c * f - d * e, b * e - a * f].map(|x| x / det)))
    }
    /// How many times larger something gets in its longest direction.
    pub fn stretch(self) -> f64 {
        let [a, b, c, d, ..] = self.0;
        ((a + d).hypot(b - c) + (a - d).hypot(b + c)) * 0.5
    }
    pub fn of(numbers: &[f64]) -> Self {
        numbers.try_into().map_or(Self::SAME, Self)
    }
    /// The box around a box.
    pub fn bounds(self, [x0, y0, x1, y1]: [f64; 4]) -> [f64; 4] {
        let corners = [(x0, y0), (x1, y0), (x1, y1), (x0, y1)].map(|(x, y)| self.apply(x, y));
        let mut out = [f64::MAX, f64::MAX, f64::MIN, f64::MIN];
        for (x, y) in corners {
            out = [out[0].min(x), out[1].min(y), out[2].max(x), out[3].max(y)];
        }
        out
    }
}

/// Whole pixels, the ends not included.
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub(super) struct Area {
    pub x0: i32,
    pub y0: i32,
    pub x1: i32,
    pub y1: i32,
}
impl Area {
    pub fn around([x0, y0, x1, y1]: [f64; 4]) -> Self {
        Self {
            x0: x0.floor() as i32,
            y0: y0.floor() as i32,
            x1: x1.ceil() as i32,
            y1: y1.ceil() as i32,
        }
    }
    pub fn cut(self, o: Self) -> Self {
        let (x0, y0) = (self.x0.max(o.x0), self.y0.max(o.y0));
        Self {
            x0,
            y0,
            x1: self.x1.min(o.x1).max(x0),
            y1: self.y1.min(o.y1).max(y0),
        }
    }
    pub fn width(self) -> usize {
        self.x1.saturating_sub(self.x0).max(0) as usize
    }
    pub fn height(self) -> usize {
        self.y1.saturating_sub(self.y0).max(0) as usize
    }
    pub fn is_empty(self) -> bool {
        self.width() == 0 || self.height() == 0
    }
    pub fn at(self, x: i32, y: i32) -> Option<usize> {
        ((self.x0..self.x1).contains(&x) && (self.y0..self.y1).contains(&y))
            .then(|| (y - self.y0) as usize * self.width() + (x - self.x0) as usize)
    }
}

/// How much of each pixel may be painted.
#[derive(Clone)]
pub(super) struct Clip {
    pub area: Area,
    mask: Option<Arc<Vec<u8>>>,
}
impl Clip {
    pub fn new(area: Area) -> Self {
        Self { area, mask: None }
    }
    /// Only what the contours cover, too.
    pub fn within(&self, contours: &[Vec<Point>], rule: FillRule) -> Self {
        let area = self.area.cut(bounds(contours));
        // Most clips are upright boxes, and a hundredth of a pixel is nobody's edge.
        if let Some(whole) = upright(contours) {
            let area = self.area.cut(whole);
            if self.mask.is_none() || area.is_empty() {
                return Self { area, mask: None };
            }
        }
        if area.is_empty() {
            return Self { area, mask: None };
        }
        let mut mask = vec![0u8; area.width() * area.height()];
        let size = (area.width() as u32, area.height() as u32);
        contour_rows(&moved(contours, area), size, rule, |y, x, row| {
            let at = y as usize * area.width() + x as usize;
            for (to, much) in mask[at..at + row.len()].iter_mut().zip(row) {
                *to = (much.min(1.) * 255. + 0.5) as u8;
            }
        });
        if let Some(old) = &self.mask {
            for (n, v) in mask.iter_mut().enumerate() {
                let x = area.x0 + (n % area.width()) as i32;
                let y = area.y0 + (n / area.width()) as i32;
                let had = self.area.at(x, y).map_or(0, |at| old[at]);
                *v = times(*v, had);
            }
        }
        Self {
            area,
            mask: Some(Arc::new(mask)),
        }
    }
    fn at(&self, x: i32, y: i32) -> u8 {
        match (self.area.at(x, y), &self.mask) {
            (Some(at), Some(mask)) => mask[at],
            (Some(_), None) => 255,
            (None, _) => 0,
        }
    }
}

/// A mask that a group of drawings makes.
pub(super) struct Soft {
    pub area: Area,
    pub data: Vec<u8>,
    pub outside: u8,
}
impl Soft {
    fn at(&self, x: i32, y: i32) -> u8 {
        self.area.at(x, y).map_or(self.outside, |at| self.data[at])
    }
}

fn times(a: u8, b: u8) -> u8 {
    ((u32::from(a) * u32::from(b) + 127) / 255) as u8
}

/// The whole pixels of a box whose sides stand upright and on them.
fn upright(contours: &[Vec<Point>]) -> Option<Area> {
    let [one] = contours else { return None };
    let mut points = one.clone();
    points.dedup();
    if points.len() > 1 && points.first() == points.last() {
        points.pop();
    }
    let [a, b, c, d] = points[..] else {
        return None;
    };
    let same = |a: f32, b: f32| (a - b).abs() < 0.01;
    let turned = same(a.x, b.x) && same(b.y, c.y) && same(c.x, d.x) && same(d.y, a.y);
    let straight = same(a.y, b.y) && same(b.x, c.x) && same(c.y, d.y) && same(d.x, a.x);
    let on = |v: f32| (v - v.round()).abs() < 0.02;
    ((turned || straight) && [a, c].iter().all(|p| on(p.x) && on(p.y))).then(|| Area {
        x0: a.x.min(c.x).round() as i32,
        y0: a.y.min(c.y).round() as i32,
        x1: a.x.max(c.x).round() as i32,
        y1: a.y.max(c.y).round() as i32,
    })
}
pub(super) fn bounds(contours: &[Vec<Point>]) -> Area {
    let mut out = [f64::MAX, f64::MAX, f64::MIN, f64::MIN];
    for p in contours.iter().flatten() {
        let (x, y) = (f64::from(p.x), f64::from(p.y));
        out = [out[0].min(x), out[1].min(y), out[2].max(x), out[3].max(y)];
    }
    if out[0] > out[2] {
        return Area::default();
    }
    Area::around(out)
}
fn moved(contours: &[Vec<Point>], area: Area) -> Vec<Vec<Point>> {
    let (x, y) = (area.x0 as f32, area.y0 as f32);
    let one = |c: &Vec<Point>| c.iter().map(|p| Point::new(p.x - x, p.y - y)).collect();
    contours.iter().map(one).collect()
}

/// The straight pieces of a path after `map`, fine enough for `scale` pixels to a unit.
pub(super) fn flatten(steps: &[Step], map: Matrix, scale: f32) -> Vec<Polyline> {
    let to = |x: f32, y: f32| {
        let (x, y) = map.apply(x.into(), y.into());
        // Far outside is far enough, and keeps the arithmetic finite.
        Point::new(x.clamp(-1e7, 1e7) as f32, y.clamp(-1e7, 1e7) as f32)
    };
    let mut out: Vec<Polyline> = Vec::new();
    let mut points: Vec<Point> = Vec::new();
    let mut end = |points: &mut Vec<Point>, closed: bool| {
        if !points.is_empty() {
            out.push(Polyline {
                points: std::mem::take(points),
                closed,
            });
        }
    };
    for step in steps {
        match *step {
            Step::Move(x, _) if x.is_nan() => {
                // Closed. The next piece begins where this one did.
                let first = points.first().copied();
                end(&mut points, true);
                points.extend(first);
            }
            Step::Move(x, y) => {
                if points.len() > 1 {
                    end(&mut points, false);
                }
                points.clear();
                points.push(to(x, y));
            }
            Step::Line(x, y) => points.push(to(x, y)),
            Step::Curve([ax, ay, bx, by, x, y]) => {
                let (a, b, last) = (to(ax, ay), to(bx, by), to(x, y));
                let from = points.last().copied().unwrap_or(a);
                let bend = |p: f32, a: f32, b: f32, e: f32| {
                    (p - 2. * a + b).abs().max((a - 2. * b + e).abs())
                };
                let far = bend(from.x, a.x, b.x, last.x).hypot(bend(from.y, a.y, b.y, last.y));
                let parts = (far * scale * 0.75 / TOLERANCE)
                    .sqrt()
                    .ceil()
                    .clamp(1., 200.);
                for n in 1..parts as usize {
                    let t = n as f32 / parts;
                    let u = 1. - t;
                    let mix = |p: f32, a: f32, b: f32, e: f32| {
                        u * u * u * p + 3. * u * u * t * a + 3. * u * t * t * b + t * t * t * e
                    };
                    points.push(Point::new(
                        mix(from.x, a.x, b.x, last.x),
                        mix(from.y, a.y, b.y, last.y),
                    ));
                }
                points.push(last);
            }
        }
    }
    if points.len() > 1 {
        end(&mut points, false);
    }
    out
}
/// Ends a contour where it began.
pub(super) const CLOSE: Step = Step::Move(f32::NAN, 0.);

pub(super) fn filled(steps: &[Step], map: Matrix) -> Vec<Vec<Point>> {
    let lines = flatten(steps, map, 1.);
    lines.into_iter().map(|l| l.points).collect()
}

#[derive(Clone, Debug)]
pub(super) struct Pen {
    pub width: f64,
    pub cap: LineCap,
    pub join: LineJoin,
    pub miter: f64,
    pub dash: Vec<f64>,
    pub phase: f64,
}

/// What a pen covers, in pixels.
pub(super) fn stroked(steps: &[Step], map: Matrix, pen: &Pen) -> Vec<Vec<Point>> {
    let scale = map.stretch();
    if !(scale.is_finite() && scale > 0.) {
        return Vec::new();
    }
    // A thinner line would only be fainter, and a width of nothing means the thinnest.
    let width = pen.width.abs().max(1. / scale) as f32;
    let mut lines = flatten(steps, Matrix::SAME, scale as f32);
    if pen.dash.iter().any(|d| *d > 0.) {
        lines = dashed(lines, &pen.dash, pen.phase);
    }
    let style = Stroke {
        width,
        color: crate::Color::BLACK,
        join: pen.join,
        cap: pen.cap,
    };
    let miter = (pen.miter as f32).max(1.);
    let mut out = pen_contours(lines, style, miter, TOLERANCE / scale as f32);
    for p in out.iter_mut().flatten() {
        let (x, y) = map.apply(p.x.into(), p.y.into());
        *p = Point::new(x as f32, y as f32);
    }
    out
}

fn apart(a: Point, b: Point) -> f32 {
    (a.x - b.x).hypot(a.y - b.y)
}

fn dashed(lines: Vec<Polyline>, dash: &[f64], phase: f64) -> Vec<Polyline> {
    let dash: Vec<f32> = dash.iter().map(|d| d.max(0.) as f32).collect();
    let whole: f32 = dash.iter().sum();
    let (mut first, mut left) = (0, phase.max(0.) as f32 % (whole * 2.));
    while left >= dash[first % dash.len()] {
        left -= dash[first % dash.len()];
        first += 1;
    }
    let first_left = dash[first % dash.len()] - left;
    let mut out = Vec::new();
    for mut line in lines {
        if line.closed {
            line.points.extend(line.points.first().copied());
        }
        let length: f32 = line.points.windows(2).map(|w| apart(w[0], w[1])).sum();
        // Also when a place is so far away that the length is no number.
        let few = length / whole * dash.len() as f32 <= MAX_DASHES as f32;
        if !few || first_left.is_nan() {
            out.push(line);
            continue;
        }
        let (mut n, mut left) = (first, first_left);
        let mut now: Vec<Point> = line.points.first().copied().into_iter().collect();
        for pair in line.points.windows(2) {
            let (start, to) = (pair[0], pair[1]);
            let whole = apart(start, to);
            // Counted from the start: far from the corner of the page a short dash is less than
            // the smallest step between two numbers, and going from dash to dash stood still.
            let mut done = 0.;
            loop {
                let far = whole - done;
                if far <= left {
                    left -= far;
                    now.push(to);
                    break;
                }
                done += left;
                let t = done / whole;
                let from = Point::new(
                    start.x + (to.x - start.x) * t,
                    start.y + (to.y - start.y) * t,
                );
                now.push(from);
                if n % 2 == 0 {
                    out.push(Polyline {
                        points: std::mem::take(&mut now),
                        closed: false,
                    });
                }
                now.clear();
                now.push(from);
                n += 1;
                left = dash[n % dash.len()];
            }
        }
        if n % 2 == 0 && now.len() > 1 {
            out.push(Polyline {
                points: now,
                closed: false,
            });
        }
    }
    out
}

macro_rules! blends {
    ($($name:ident)*) => {
        #[derive(Clone, Copy, Debug, PartialEq, Default)]
        pub(super) enum Blend { #[default] Normal, $($name),* }
        impl Blend {
            pub fn of(name: &str) -> Option<Self> {
                match name {
                    "Normal" | "Compatible" => Some(Self::Normal),
                    $(stringify!($name) => Some(Self::$name),)*
                    _ => None,
                }
            }
        }
    };
}
blends! {
    Multiply Screen Overlay Darken Lighten ColorDodge ColorBurn HardLight SoftLight Difference
    Exclusion Hue Saturation Color Luminosity
}

fn light(c: [f32; 3]) -> f32 {
    0.3 * c[0] + 0.59 * c[1] + 0.11 * c[2]
}
fn with_light(c: [f32; 3], l: f32) -> [f32; 3] {
    let d = l - light(c);
    let c = c.map(|v| v + d);
    let l = light(c);
    let low = c.iter().copied().fold(f32::MAX, f32::min);
    let high = c.iter().copied().fold(f32::MIN, f32::max);
    c.map(|v| {
        let v = if low < 0. {
            l + (v - l) * l / (l - low)
        } else {
            v
        };
        if high > 1. {
            l + (v - l) * (1. - l) / (high - l)
        } else {
            v
        }
    })
}
fn spread(c: [f32; 3]) -> f32 {
    c.iter().copied().fold(f32::MIN, f32::max) - c.iter().copied().fold(f32::MAX, f32::min)
}
fn with_spread(c: [f32; 3], s: f32) -> [f32; 3] {
    let low = c.iter().copied().fold(f32::MAX, f32::min);
    let wide = spread(c);
    c.map(|v| if wide > 0. { (v - low) * s / wide } else { 0. })
}

impl Blend {
    /// The mixture of what is there and what comes on top.
    fn mix(self, below: [f32; 3], top: [f32; 3]) -> [f32; 3] {
        let hard = |b: f32, s: f32| {
            if s <= 0.5 {
                b * 2. * s
            } else {
                let s = 2. * s - 1.;
                b + s - b * s
            }
        };
        let one = |f: &dyn Fn(f32, f32) -> f32| -> [f32; 3] {
            std::array::from_fn(|n| f(below[n], top[n]))
        };
        match self {
            Self::Normal => top,
            Self::Multiply => one(&|b, s| b * s),
            Self::Screen => one(&|b, s| b + s - b * s),
            Self::Overlay => one(&|b, s| hard(s, b)),
            Self::HardLight => one(&hard),
            Self::Darken => one(&f32::min),
            Self::Lighten => one(&f32::max),
            Self::ColorDodge => one(&|b, s| {
                if b == 0. {
                    0.
                } else if s >= 1. {
                    1.
                } else {
                    (b / (1. - s)).min(1.)
                }
            }),
            Self::ColorBurn => one(&|b, s| {
                if b >= 1. {
                    1.
                } else if s <= 0. {
                    0.
                } else {
                    1. - ((1. - b) / s).min(1.)
                }
            }),
            Self::SoftLight => one(&|b, s| {
                if s <= 0.5 {
                    b - (1. - 2. * s) * b * (1. - b)
                } else {
                    let d = if b <= 0.25 {
                        ((16. * b - 12.) * b + 4.) * b
                    } else {
                        b.sqrt()
                    };
                    b + (2. * s - 1.) * (d - b)
                }
            }),
            Self::Difference => one(&|b, s| (b - s).abs()),
            Self::Exclusion => one(&|b, s| b + s - 2. * b * s),
            Self::Hue => with_light(with_spread(top, spread(below)), light(below)),
            Self::Saturation => with_light(with_spread(below, spread(top)), light(below)),
            Self::Color => with_light(top, light(below)),
            Self::Luminosity => with_light(below, light(top)),
        }
    }
}

/// What a drawing is painted with.
pub(super) enum Source<'a> {
    Plain([u8; 3]),
    /// Red, green, blue and how much, for the pixel at a place.
    Each(&'a dyn Fn(i32, i32) -> [u8; 4]),
}
pub(super) struct Paint<'a> {
    pub source: Source<'a>,
    pub alpha: f64,
    pub blend: Blend,
    pub soft: Option<&'a Soft>,
}

/// Pixels whose colors are already times their opacity.
pub(super) struct Layer {
    pub area: Area,
    pub data: Vec<[u8; 4]>,
    /// Whether what lies below shows through when colors are mixed.
    open: bool,
}

pub(super) struct Surface {
    pub layers: Vec<Layer>,
}
impl Surface {
    pub fn new(area: Area, paper: [u8; 4]) -> Self {
        Self {
            layers: vec![Layer {
                area,
                data: vec![paper; area.width() * area.height()],
                open: false,
            }],
        }
    }
    pub fn begin(&mut self, area: Area, open: bool) {
        self.layers.push(Layer {
            area,
            data: vec![[0; 4]; area.width() * area.height()],
            open,
        });
    }
    /// The last layer, taken off.
    pub fn end(&mut self) -> Option<Layer> {
        (self.layers.len() > 1).then(|| self.layers.pop())?
    }
    /// The color under a pixel, all layers together.
    fn below(&self, x: i32, y: i32) -> [f32; 4] {
        let mut out = [0f32; 4];
        for layer in self.layers.iter().rev() {
            if let Some(at) = layer.area.at(x, y) {
                let left = 1. - out[3];
                for (o, v) in out.iter_mut().zip(layer.data[at]) {
                    *o += f32::from(v) / 255. * left;
                }
            }
            if !layer.open || out[3] >= 0.999 {
                break;
            }
        }
        out
    }
    fn put(&mut self, x: i32, y: i32, color: [u8; 3], alpha: u8, blend: Blend) {
        if alpha == 0 {
            return;
        }
        let mut color = color;
        if blend != Blend::Normal {
            let b = self.below(x, y);
            if b[3] > 0. {
                let under = [b[0], b[1], b[2]].map(|v| (v / b[3]).min(1.));
                let top = color.map(|v| f32::from(v) / 255.);
                let mixed = blend.mix(under, top);
                color = std::array::from_fn(|n| {
                    ((top[n] + (mixed[n] - top[n]) * b[3]).clamp(0., 1.) * 255. + 0.5) as u8
                });
            }
        }
        let Some(layer) = self.layers.last_mut() else {
            return;
        };
        let Some(at) = layer.area.at(x, y) else {
            return;
        };
        let to = &mut layer.data[at];
        if alpha == 255 {
            *to = [color[0], color[1], color[2], 255];
            return;
        }
        let left = 255 - alpha;
        for (n, v) in to.iter_mut().enumerate() {
            let own = if n < 3 { times(color[n], alpha) } else { alpha };
            *v = own.saturating_add(times(*v, left));
        }
    }

    pub fn fill(
        &mut self,
        contours: &[Vec<Point>],
        rule: FillRule,
        clip: &Clip,
        paint: &Paint<'_>,
    ) {
        let Some(layer) = self.layers.last() else {
            return;
        };
        let area = layer.area.cut(clip.area).cut(bounds(contours));
        if area.is_empty() || paint.alpha <= 0. {
            return;
        }
        let much = paint.alpha.min(1.) * 255.;
        let size = (area.width() as u32, area.height() as u32);
        contour_rows(&moved(contours, area), size, rule, |y, x, row| {
            let y = area.y0 + y as i32;
            for (n, covered) in row.iter().enumerate() {
                let alpha = (covered.min(1.) * much + 0.5) as u8;
                if alpha > 0 {
                    self.spot(area.x0 + x as i32 + n as i32, y, alpha, clip, paint);
                }
            }
        });
    }
    /// Paints every pixel of an area.
    pub fn cover(&mut self, area: Area, clip: &Clip, paint: &Paint<'_>) {
        let Some(layer) = self.layers.last() else {
            return;
        };
        let area = layer.area.cut(clip.area).cut(area);
        let alpha = (paint.alpha.clamp(0., 1.) * 255. + 0.5) as u8;
        for y in area.y0..area.y1 {
            for x in area.x0..area.x1 {
                self.spot(x, y, alpha, clip, paint);
            }
        }
    }
    #[inline]
    fn spot(&mut self, x: i32, y: i32, mut alpha: u8, clip: &Clip, paint: &Paint<'_>) {
        if clip.mask.is_some() {
            alpha = times(alpha, clip.at(x, y));
        }
        if let Some(soft) = paint.soft {
            alpha = times(alpha, soft.at(x, y));
        }
        if alpha == 0 {
            return;
        }
        let color = match &paint.source {
            Source::Plain(color) => *color,
            Source::Each(f) => {
                let [r, g, b, a] = f(x, y);
                alpha = times(alpha, a);
                [r, g, b]
            }
        };
        self.put(x, y, color, alpha, paint.blend);
    }
    /// Puts a finished layer onto the one below.
    pub fn merge(
        &mut self,
        layer: &Layer,
        clip: &Clip,
        alpha: f64,
        blend: Blend,
        soft: Option<&Soft>,
    ) {
        let read = |x: i32, y: i32| layer.at(x, y);
        let paint = Paint {
            source: Source::Each(&read),
            alpha,
            blend,
            soft,
        };
        self.cover(layer.area, clip, &paint);
    }
}
impl Layer {
    /// The color of a pixel and how much it covers.
    pub fn at(&self, x: i32, y: i32) -> [u8; 4] {
        let [r, g, b, a] = self.area.at(x, y).map_or([0; 4], |at| self.data[at]);
        match a {
            0 => [0; 4],
            255 => [r, g, b, 255],
            a => {
                let whole =
                    |v: u8| ((u32::from(v) * 255 + u32::from(a) / 2) / u32::from(a)).min(255);
                [whole(r) as u8, whole(g) as u8, whole(b) as u8, a]
            }
        }
    }
    /// The mask this layer makes: how much it covers, or how light it is on a color.
    pub fn soft(self, light_on: Option<[u8; 3]>, curve: impl Fn(u8) -> u8) -> Soft {
        let weigh = |c: [u32; 3]| ((c[0] * 77 + c[1] * 151 + c[2] * 28 + 128) >> 8) as u8;
        let value = |[r, g, b, a]: [u8; 4]| match light_on {
            None => a,
            Some(on) => {
                let left = 255 - a;
                let add = |v: u8, on: u8| u32::from(v.saturating_add(times(on, left)));
                weigh([add(r, on[0]), add(g, on[1]), add(b, on[2])])
            }
        };
        Soft {
            area: self.area,
            outside: curve(value([0; 4])),
            data: self.data.iter().map(|p| curve(value(*p))).collect(),
        }
    }
}
