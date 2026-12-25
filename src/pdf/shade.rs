//! Colors that change from one place to the next.
use super::color::Space;
use super::file::File;
use super::function::{Bits, Function, numbers, pairs};
use super::object::{Dict, Object};
use super::paint::{Area, Matrix};

/// Corners, and squares of a curved piece in each direction.
const MAX_CORNERS: usize = 1 << 20;
const PARTS: usize = 10;

pub(super) struct Shade {
    /// From pixels to the space the shading is described in.
    back: Matrix,
    kind: Kind,
    background: Option<[u8; 3]>,
    limits: Option<[f64; 4]>,
}
enum Kind {
    Field {
        back: Matrix,
        domain: [f64; 4],
        color: Color,
    },
    /// Along a line.
    Line {
        ends: [f64; 4],
        extend: (bool, bool),
        colors: Vec<[u8; 3]>,
    },
    /// From one circle to another.
    Rings {
        ends: [f64; 6],
        extend: (bool, bool),
        colors: Vec<[u8; 3]>,
    },
    /// Painted before, a pixel for each one of the page.
    Mesh { area: Area, data: Vec<[u8; 4]> },
}
struct Color {
    space: Space,
    function: Option<Function>,
}
impl Color {
    fn of(&self, v: &[f64]) -> [u8; 3] {
        match &self.function {
            Some(f) => self.space.rgb(&f.run(v)),
            None => self.space.rgb(v),
        }
    }
}

impl Shade {
    /// `map` leads from the space of the shading to pixels, of which only `area` will be asked for.
    pub fn read(
        file: &File,
        object: &Object,
        resources: Option<&Dict>,
        map: Matrix,
        area: Area,
        pattern: bool,
    ) -> Option<Self> {
        let object = file.get(object);
        let dict = object.dict()?;
        let space = Space::read(file, dict.raw("ColorSpace"), resources)?;
        let background = numbers(file, dict, "Background");
        // Only a pattern has a color around it.
        let background = (pattern && !background.is_empty()).then(|| space.rgb(&background));
        let function = Function::read(file, dict.raw("Function"));
        let color = Color { space, function };
        let list = |key: &str| numbers(file, dict, key);
        let extend = file.entry(dict, "Extend");
        let extend = extend.list().map_or((false, false), |l| {
            let yes = |n: usize| {
                l.get(n)
                    .is_some_and(|v| matches!(file.get(v), Object::Bool(true)))
            };
            (yes(0), yes(1))
        });
        let colors = || -> Vec<[u8; 3]> {
            let domain = list("Domain");
            let (a, b) = match domain[..] {
                [a, b] => (a, b),
                _ => (0., 1.),
            };
            (0..=255)
                .map(|n| color.of(&[a + (b - a) * f64::from(n) / 255.]))
                .collect()
        };
        let kind = match file.entry(dict, "ShadingType").int()? {
            1 => Kind::Field {
                back: Matrix::of(&list("Matrix")).back()?,
                domain: list("Domain").try_into().unwrap_or([0., 1., 0., 1.]),
                color,
            },
            2 => Kind::Line {
                ends: list("Coords").try_into().ok()?,
                extend,
                colors: colors(),
            },
            3 => Kind::Rings {
                ends: list("Coords").try_into().ok()?,
                extend,
                colors: colors(),
            },
            kind @ 4..=7 => {
                let data = file.data_of(object.stream()?);
                mesh(file, dict, kind, &data, &color, map, area)?
            }
            _ => return None,
        };
        Some(Self {
            back: map.back()?,
            kind,
            background,
            limits: list("BBox").try_into().ok(),
        })
    }

    pub fn at(&self, px: i32, py: i32) -> [u8; 4] {
        let (x, y) = self.back.apply(f64::from(px) + 0.5, f64::from(py) + 0.5);
        if let Some([a, b, c, d]) = self.limits {
            if x < a.min(c) || x > a.max(c) || y < b.min(d) || y > b.max(d) {
                return [0; 4];
            }
        }
        let full = |c: [u8; 3]| [c[0], c[1], c[2], 255];
        let along = |t: f64, extend: (bool, bool), colors: &[[u8; 3]]| {
            let gone = (t < 0. && !extend.0) || (t > 1. && !extend.1) || t.is_nan();
            (!gone).then(|| full(colors[(t.clamp(0., 1.) * 255. + 0.5) as usize]))
        };
        let color = match &self.kind {
            Kind::Field {
                back,
                domain: [x0, x1, y0, y1],
                color,
            } => {
                let (u, v) = back.apply(x, y);
                let inside = (*x0..=*x1).contains(&u) && (*y0..=*y1).contains(&v);
                inside.then(|| full(color.of(&[u, v])))
            }
            Kind::Line {
                ends: [x0, y0, x1, y1],
                extend,
                colors,
            } => {
                let (dx, dy) = (x1 - x0, y1 - y0);
                let t = ((x - x0) * dx + (y - y0) * dy) / (dx * dx + dy * dy);
                along(t, *extend, colors)
            }
            Kind::Rings {
                ends: [x0, y0, r0, x1, y1, r1],
                extend,
                colors,
            } => {
                // The largest circle through this place whose radius is not below zero.
                let (dx, dy, dr) = (x1 - x0, y1 - y0, r1 - r0);
                let (px, py) = (x - x0, y - y0);
                let a = dx * dx + dy * dy - dr * dr;
                let b = px * dx + py * dy + r0 * dr;
                let c = px * px + py * py - r0 * r0;
                let try_one = |t: f64| {
                    if r0 + t * dr < 0. {
                        return None;
                    }
                    along(t, *extend, colors)
                };
                if a.abs() < 1e-9 {
                    try_one(c / (2. * b))
                } else {
                    let root = b * b - a * c;
                    if root < 0. {
                        None
                    } else {
                        let root = root.sqrt();
                        let (s, t) = ((b + root) / a, (b - root) / a);
                        try_one(s.max(t)).or_else(|| try_one(s.min(t)))
                    }
                }
            }
            Kind::Mesh { area, data } => area.at(px, py).map(|at| data[at]).filter(|c| c[3] > 0),
        };
        color.or(self.background.map(full)).unwrap_or([0; 4])
    }
}

#[derive(Clone)]
struct Corner {
    x: f64,
    y: f64,
    color: Vec<f64>,
}

fn mesh(
    file: &File,
    dict: &Dict,
    kind: i64,
    data: &[u8],
    color: &Color,
    map: Matrix,
    area: Area,
) -> Option<Kind> {
    let bits_of = |key: &str| file.entry(dict, key).int().unwrap_or(0).clamp(0, 32) as u32;
    let (place, part, flag) = (
        bits_of("BitsPerCoordinate"),
        bits_of("BitsPerComponent"),
        bits_of("BitsPerFlag"),
    );
    let decode = pairs(file, dict, "Decode");
    let count = if color.function.is_some() {
        1
    } else {
        color.space.count()
    };
    if place == 0 || part == 0 || decode.len() < 2 + count {
        return None;
    }
    let mut out = Kind::Mesh {
        area,
        data: vec![[0; 4]; area.width() * area.height()],
    };
    let Kind::Mesh { data: pixels, .. } = &mut out else {
        return None;
    };
    let mut bits = Bits::new(data);
    let read = |bits: &mut Bits<'_>, width: u32, [low, high]: [f64; 2]| {
        let most = ((1u64 << width) - 1) as f64;
        low + f64::from(bits.take(width)) / most * (high - low)
    };
    let point = |bits: &mut Bits<'_>| {
        let x = read(bits, place, decode[0]);
        map.apply(x, read(bits, place, decode[1]))
    };
    let shade = |bits: &mut Bits<'_>| -> Vec<f64> {
        (0..count)
            .map(|n| read(bits, part, decode[2 + n]))
            .collect()
    };
    let mut triangle = |c: [&Corner; 3]| fill(c, color, area, pixels);
    match kind {
        4 => {
            let mut last: Vec<Corner> = Vec::new();
            let mut total = 0;
            while !bits.is_done() && total < MAX_CORNERS {
                total += 1;
                let how = bits.take(flag) & 3;
                let (x, y) = point(&mut bits);
                let color = shade(&mut bits);
                bits.align();
                let corner = Corner { x, y, color };
                if last.len() >= 3 {
                    match how {
                        0 => last.clear(),
                        1 => drop(last.remove(0)),
                        _ => drop(last.remove(1)),
                    }
                }
                last.push(corner);
                if let [a, b, c] = last.as_slice() {
                    triangle([a, b, c]);
                }
            }
        }
        5 => {
            let row = file.entry(dict, "VerticesPerRow").int()?;
            let row = usize::try_from(row)
                .ok()
                .filter(|r| (2..65536).contains(r))?;
            let mut above: Vec<Corner> = Vec::new();
            let mut now: Vec<Corner> = Vec::new();
            let mut total = 0;
            while !bits.is_done() && total < MAX_CORNERS {
                total += 1;
                let (x, y) = point(&mut bits);
                let color = shade(&mut bits);
                bits.align();
                now.push(Corner { x, y, color });
                if now.len() == row {
                    for (up, down) in above.windows(2).zip(now.windows(2)) {
                        triangle([&up[0], &up[1], &down[0]]);
                        triangle([&up[1], &down[0], &down[1]]);
                    }
                    above = std::mem::take(&mut now);
                }
            }
        }
        _ => {
            // Twelve points around, and four inside for the last kind.
            let inner = if kind == 7 { 4 } else { 0 };
            let mut p = [(0., 0.); 16];
            let mut c: [Vec<f64>; 4] = Default::default();
            let mut total = 0;
            while !bits.is_done() && total < MAX_CORNERS / 64 {
                total += 1;
                let how = bits.take(flag) as usize & 3;
                let known = if how == 0 { 0 } else { 4 };
                if how > 0 {
                    // One side of the piece before is the first side of this one.
                    let from = how * 3;
                    let old = p;
                    for n in 0..4 {
                        p[n] = old[(from + n) % 12];
                    }
                    c = [
                        c[how].clone(),
                        c[(how + 1) % 4].clone(),
                        Vec::new(),
                        Vec::new(),
                    ];
                }
                for to in &mut p[known..12 + inner] {
                    *to = point(&mut bits);
                }
                for to in &mut c[known / 2..] {
                    *to = shade(&mut bits);
                }
                bits.align();
                if inner == 0 {
                    curved(&mut p);
                }
                let grid = square(&p, &c);
                for y in 0..PARTS {
                    for x in 0..PARTS {
                        let at = |x: usize, y: usize| &grid[y * (PARTS + 1) + x];
                        triangle([at(x, y), at(x + 1, y), at(x, y + 1)]);
                        triangle([at(x + 1, y), at(x, y + 1), at(x + 1, y + 1)]);
                    }
                }
            }
        }
    }
    Some(out)
}

/// The points of a piece as a square of four by four, from the order in the file.
const SPIRAL: [[usize; 4]; 4] = [[0, 1, 2, 3], [11, 12, 13, 4], [10, 15, 14, 5], [9, 8, 7, 6]];

/// The four inner points that belong to a piece that is given by its sides alone.
fn curved(p: &mut [(f64, f64); 16]) {
    let at = |r: usize, c: usize| p[SPIRAL[r][c]];
    let one = |r: usize, c: usize| {
        // The corner next to it, the one across, and the points on the sides around it.
        let (r0, c0) = (if r == 1 { 0 } else { 3 }, if c == 1 { 0 } else { 3 });
        let (r3, c3) = (3 - r0, 3 - c0);
        let f = |g: fn((f64, f64)) -> f64| {
            let v = |r, c| g(at(r, c));
            (-4. * v(r0, c0) + 6. * (v(r0, c) + v(r, c0)) - 2. * (v(r0, c3) + v(r3, c0))
                + 3. * (v(r3, c) + v(r, c3))
                - v(r3, c3))
                / 9.
        };
        (f(|p| p.0), f(|p| p.1))
    };
    let inner = [one(1, 1), one(1, 2), one(2, 2), one(2, 1)];
    p[12..].copy_from_slice(&inner);
}

fn square(p: &[(f64, f64); 16], c: &[Vec<f64>; 4]) -> Vec<Corner> {
    let weights = |t: f64| {
        let u = 1. - t;
        [u * u * u, 3. * t * u * u, 3. * t * t * u, t * t * t]
    };
    let mut out = Vec::with_capacity((PARTS + 1) * (PARTS + 1));
    for n in 0..=PARTS {
        for m in 0..=PARTS {
            let (s, t) = (n as f64 / PARTS as f64, m as f64 / PARTS as f64);
            let (ws, wt) = (weights(s), weights(t));
            let (mut x, mut y) = (0., 0.);
            for (r, row) in SPIRAL.iter().enumerate() {
                for (column, at) in row.iter().enumerate() {
                    let much = ws[r] * wt[column];
                    x += p[*at].0 * much;
                    y += p[*at].1 * much;
                }
            }
            // The corners of the colors go around: first, end of the first side, across, back.
            let color = (0..c[0].len())
                .map(|k| {
                    let v = |n: usize| c[n].get(k).copied().unwrap_or(0.);
                    (1. - s) * ((1. - t) * v(0) + t * v(1)) + s * ((1. - t) * v(3) + t * v(2))
                })
                .collect();
            out.push(Corner { x, y, color });
        }
    }
    out
}

fn fill([a, b, c]: [&Corner; 3], color: &Color, area: Area, pixels: &mut [[u8; 4]]) {
    let whole = (b.x - a.x) * (c.y - a.y) - (c.x - a.x) * (b.y - a.y);
    if whole == 0. || !whole.is_finite() {
        return;
    }
    let low = |f: fn(&Corner) -> f64| f(a).min(f(b)).min(f(c));
    let high = |f: fn(&Corner) -> f64| f(a).max(f(b)).max(f(c));
    let around = [low(|c| c.x), low(|c| c.y), high(|c| c.x), high(|c| c.y)];
    let part = Area::around(around).cut(area);
    // A little more than nothing closes the gaps between neighbors.
    let edge = -0.5 / whole.abs().sqrt().max(1.);
    for y in part.y0..part.y1 {
        for x in part.x0..part.x1 {
            let (px, py) = (f64::from(x) + 0.5, f64::from(y) + 0.5);
            let v = ((px - a.x) * (c.y - a.y) - (c.x - a.x) * (py - a.y)) / whole;
            let w = ((b.x - a.x) * (py - a.y) - (px - a.x) * (b.y - a.y)) / whole;
            let u = 1. - v - w;
            if u < edge || v < edge || w < edge {
                continue;
            }
            let mix = a.color.iter().zip(&b.color).zip(&c.color);
            let mix: Vec<f64> = mix.map(|((a, b), c)| a * u + b * v + c * w).collect();
            let [r, g, b] = color.of(&mix);
            if let Some(at) = area.at(x, y) {
                pixels[at] = [r, g, b, 255];
            }
        }
    }
}
