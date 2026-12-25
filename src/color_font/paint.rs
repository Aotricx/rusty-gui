//! Emoji drawn from colored outlines (`COLR` with the colors of `CPAL`), as Fedora's emoji font
//! holds them. Version 0 stacks filled glyphs. Version 1 is a graph of fills, gradients,
//! transforms and blends. Variations of the font are left at their default.

use super::{Emoji, far, u8_at, u16_at, u32_at};
use crate::cff::Step;
use crate::scene::ImageData;
use crate::ttf::{TrueTypeFont, coverage_of};
use std::rc::Rc;

/// How deep the graph of one glyph may be.
const MAX_DEPTH: u8 = 32;
/// How many nodes of the graph one glyph may draw.
const MAX_NODES: u32 = 4096;
/// The color a font asks for as the color of the text. A picture is kept for all of them.
const TEXT: [f32; 4] = [0.5, 0.5, 0.5, 1.];

/// Maps `(x, y)` to `(a x + c y + e, b x + d y + f)`.
type Affine = [f32; 6];

/// Red, green, blue and alpha up to 1, with the alpha worked into the colors.
type Ink = [f32; 4];

/// A font with colored outlines.
pub(super) struct Outlined {
    pub(super) font: TrueTypeFont,
    colr: usize,
    /// The colors of the first palette.
    colors: Vec<[f32; 4]>,
}

/// How a gradient goes on outside its colors.
#[derive(Clone, Copy)]
enum Extend {
    Pad,
    Repeat,
    Reflect,
}

/// The colors along a gradient.
struct Line {
    extend: Extend,
    stops: Vec<(f32, Ink)>,
}

/// What fills an area, in font units.
enum Fill {
    Solid(Ink),
    Linear {
        from: (f32, f32),
        along: (f32, f32),
        line: Line,
    },
    Radial {
        from: (f32, f32, f32),
        to: (f32, f32, f32),
        line: Line,
    },
    Sweep {
        center: (f32, f32),
        /// Degrees, against the clock from the right.
        angles: (f32, f32),
        line: Line,
    },
}

/// The picture being drawn: where its first pixel is, and its size.
#[derive(Clone, Copy)]
struct Frame {
    left: i32,
    top: i32,
    width: usize,
    height: usize,
}

/// A walk through the graph of one glyph.
struct Walk<'a> {
    font: &'a Outlined,
    frame: Frame,
    nodes: u32,
}

/// Where a node is drawn: its transform to pixels, and the area it is held in.
#[derive(Clone)]
struct Place {
    to_pixels: Affine,
    area: Option<Rc<Vec<u8>>>,
    depth: u8,
}

fn i16_at(d: &[u8], o: usize) -> Option<f32> {
    u16_at(d, o).map(|v| f32::from(v as i16))
}
/// A number from -2 to 2 in 16 bits.
fn part_at(d: &[u8], o: usize) -> Option<f32> {
    i16_at(d, o).map(|v| v / 16384.)
}
/// A number with 16 bits before and after the point.
fn fixed_at(d: &[u8], o: usize) -> Option<f32> {
    u32_at(d, o).map(|v| v as i32 as f32 / 65536.)
}
/// A 24-bit offset from `base`.
fn child(d: &[u8], base: usize, o: usize) -> Option<usize> {
    let at = usize::from(u8_at(d, o)?) << 16 | usize::from(u16_at(d, o + 1)?);
    (at > 0).then_some(base.checked_add(at)?)
}

/// `inner` first, then `outer`.
fn join(outer: Affine, inner: Affine) -> Affine {
    let [a, b, c, d, e, f] = outer;
    let [ia, ib, ic, id, ie, jf] = inner;
    [
        a * ia + c * ib,
        b * ia + d * ib,
        a * ic + c * id,
        b * ic + d * id,
        a * ie + c * jf + e,
        b * ie + d * jf + f,
    ]
}
fn apply(m: Affine, (x, y): (f32, f32)) -> (f32, f32) {
    (m[0] * x + m[2] * y + m[4], m[1] * x + m[3] * y + m[5])
}
fn undo(m: Affine) -> Option<Affine> {
    let det = m[0] * m[3] - m[1] * m[2];
    if !det.is_finite() || det.abs() < 1e-12 {
        return None;
    }
    let [a, b, c, d] = [m[3] / det, -m[1] / det, -m[2] / det, m[0] / det];
    Some([a, b, c, d, -(a * m[4] + c * m[5]), -(b * m[4] + d * m[5])])
}

impl Outlined {
    pub(super) fn read(data: Vec<u8>) -> Option<Self> {
        let font = TrueTypeFont::from_bytes(data, 0)?;
        let (d, colr) = font.table_at(b"COLR")?;
        let (_, cpal) = font.table_at(b"CPAL")?;
        let first = usize::from(u16_at(d, cpal + 12)?);
        let records = far(d, cpal, cpal + 8)?;
        let colors = (0..usize::from(u16_at(d, cpal + 2)?))
            .map_while(|i| d.get(records + (first + i) * 4..)?.first_chunk::<4>())
            .map(|[b, g, r, a]| [*r, *g, *b, *a].map(|v| f32::from(v) / 255.))
            .collect();
        Some(Self { colr, colors, font })
    }

    pub(super) fn data(&self) -> &[u8] {
        self.font.table_at(b"COLR").map_or(&[], |(data, _)| data)
    }

    /// The start of the graph of `glyph`.
    fn graph(&self, glyph: u16) -> Option<usize> {
        let d = self.data();
        if u16_at(d, self.colr)? == 0 {
            return None;
        }
        let list = far(d, self.colr, self.colr + 14).filter(|at| *at != self.colr)?;
        let id = |i: usize| u16_at(d, list + 4 + i * 6);
        let i = search(u32_at(d, list)? as usize, |i| Some(id(i)?.cmp(&glyph)))?;
        far(d, list, list + 4 + i * 6 + 2)
    }

    /// The first filled glyph of `glyph` in the older table and how many there are.
    fn stack(&self, glyph: u16) -> Option<(usize, usize)> {
        let d = self.data();
        let list = far(d, self.colr, self.colr + 4).filter(|at| *at != self.colr)?;
        let count = usize::from(u16_at(d, self.colr + 2)?);
        let i = search(count, |i| Some(u16_at(d, list + i * 6)?.cmp(&glyph)))?;
        let first = usize::from(u16_at(d, list + i * 6 + 2)?);
        let layers = far(d, self.colr, self.colr + 8)?;
        Some((
            layers + first * 4,
            usize::from(u16_at(d, list + i * 6 + 4)?),
        ))
    }

    pub(super) fn has(&self, glyph: u16) -> bool {
        self.graph(glyph).is_some() || self.stack(glyph).is_some()
    }

    /// The box around a glyph in font units: left, bottom, right and top.
    fn bounds(&self, glyph: u16) -> [f32; 4] {
        let em = self.font.units_per_em();
        self.clip(glyph)
            .unwrap_or([-0.25 * em, -0.5 * em, 1.5 * em, 1.25 * em])
    }

    fn clip(&self, glyph: u16) -> Option<[f32; 4]> {
        let d = self.data();
        if u16_at(d, self.colr)? == 0 {
            return None;
        }
        let list = far(d, self.colr, self.colr + 22).filter(|at| *at != self.colr)?;
        let i = search(u32_at(d, list + 1)? as usize, |i| {
            let at = list + 5 + i * 7;
            Some(if u16_at(d, at + 2)? < glyph {
                std::cmp::Ordering::Less
            } else if u16_at(d, at)? > glyph {
                std::cmp::Ordering::Greater
            } else {
                std::cmp::Ordering::Equal
            })
        })?;
        let at = child(d, list, list + 5 + i * 7 + 4)?;
        let side = |n: usize| i16_at(d, at + 1 + n * 2);
        Some([side(0)?, side(1)?, side(2)?, side(3)?])
    }

    /// Draws `glyph` at `px` pixels per em.
    pub(super) fn draw(&self, glyph: u16, px: f32) -> Option<Emoji> {
        let scale = px / self.font.units_per_em();
        let [left, bottom, right, top] = self.bounds(glyph).map(|side| side * scale);
        let (left, top) = (left.floor() as i32, top.ceil() as i32);
        let width = usize::try_from(right.ceil() as i32 - left).ok()?;
        let height = usize::try_from(top - bottom.floor() as i32).ok()?;
        if width == 0 || height == 0 || width > 8192 || height > 8192 {
            return None;
        }
        let mut walk = Walk {
            font: self,
            frame: Frame {
                left,
                top,
                width,
                height,
            },
            nodes: MAX_NODES,
        };
        let place = Place {
            to_pixels: [scale, 0., 0., scale, 0., 0.],
            area: None,
            depth: 0,
        };
        let mut out = vec![[0.; 4]; width * height];
        if let Some(graph) = self.graph(glyph) {
            walk.node(graph, &place, &mut out);
        } else {
            walk.stack(glyph, &place, &mut out);
        }
        let pixels = out
            .iter()
            .flat_map(|[r, g, b, a]| {
                let plain = |c: &f32| if *a > 0. { c / a } else { 0. };
                [plain(r), plain(g), plain(b), *a].map(|c| (c * 255.).round() as u8)
            })
            .collect();
        Some(Emoji {
            image: ImageData::new(width as u32, height as u32, pixels)?,
            left,
            top,
            advance: self.font.advance_px(glyph, px),
        })
    }

    fn color(&self, index: u16, alpha: f32) -> Ink {
        let [r, g, b, a] = match index {
            0xffff => TEXT,
            _ => self
                .colors
                .get(usize::from(index))
                .copied()
                .unwrap_or([0.; 4]),
        };
        let a = a * alpha.clamp(0., 1.);
        [r * a, g * a, b * a, a]
    }

    /// The colors of a gradient. Those of a font with variations take more room.
    fn line(&self, at: usize, varied: bool) -> Option<Line> {
        let d = self.data();
        let size = if varied { 10 } else { 6 };
        let mut stops = (0..usize::from(u16_at(d, at + 1)?))
            .map(|i| at + 3 + i * size)
            .map(|at| {
                let color = self.color(u16_at(d, at + 2)?, part_at(d, at + 4)?);
                Some((part_at(d, at)?, color))
            })
            .collect::<Option<Vec<_>>>()?;
        stops.sort_by(|a, b| a.0.total_cmp(&b.0));
        Some(Line {
            extend: match u8_at(d, at)? {
                1 => Extend::Repeat,
                2 => Extend::Reflect,
                _ => Extend::Pad,
            },
            stops,
        })
    }

    /// The solid color or gradient at `at`.
    fn fill(&self, at: usize) -> Option<Fill> {
        let d = self.data();
        let kind = u8_at(d, at)?;
        let n = |i: usize| i16_at(d, at + 4 + i * 2);
        let line = || self.line(child(d, at, at + 1)?, kind % 2 == 1);
        Some(match kind {
            2 | 3 => Fill::Solid(self.color(u16_at(d, at + 1)?, part_at(d, at + 3)?)),
            4 | 5 => {
                let (from, to, turn) = ((n(0)?, n(1)?), (n(2)?, n(3)?), (n(4)?, n(5)?));
                // The colors run square to the line from the first point to the third.
                let across = (turn.1 - from.1, from.0 - turn.0);
                let length = across.0 * across.0 + across.1 * across.1;
                let reach = (to.0 - from.0) * across.0 + (to.1 - from.1) * across.1;
                let part = if length > 0. {
                    reach / length
                } else {
                    return None;
                };
                Fill::Linear {
                    from,
                    along: (across.0 * part, across.1 * part),
                    line: line()?,
                }
            }
            6 | 7 => {
                let radius = |i: usize| u16_at(d, at + 4 + i * 2).map(f32::from);
                Fill::Radial {
                    from: (n(0)?, n(1)?, radius(2)?),
                    to: (n(3)?, n(4)?, radius(5)?),
                    line: line()?,
                }
            }
            8 | 9 => {
                let angle = |i: usize| Some((part_at(d, at + 4 + i * 2)? + 1.) * 180.);
                Fill::Sweep {
                    center: (n(0)?, n(1)?),
                    angles: (angle(2)?, angle(3)?),
                    line: line()?,
                }
            }
            _ => return None,
        })
    }

    /// The transform of node `at` of this kind.
    fn transform(&self, at: usize, kind: u8) -> Option<Affine> {
        let d = self.data();
        let part = |i: usize| part_at(d, at + 4 + i * 2);
        let unit = |i: usize| i16_at(d, at + 4 + i * 2);
        let turn = |i: usize| part(i).map(|half| half * std::f32::consts::PI);
        // The numbers before the point it goes around, and the transform itself.
        let (numbers, plain) = match kind {
            12 | 13 => {
                let at = child(d, at, at + 4)?;
                let n = |i: usize| fixed_at(d, at + i * 4);
                return Some([n(0)?, n(1)?, n(2)?, n(3)?, n(4)?, n(5)?]);
            }
            14 | 15 => return Some([1., 0., 0., 1., unit(0)?, unit(1)?]),
            16..=19 => (2, [part(0)?, 0., 0., part(1)?, 0., 0.]),
            20..=23 => (1, [part(0)?, 0., 0., part(0)?, 0., 0.]),
            24..=27 => {
                let (sin, cos) = turn(0)?.sin_cos();
                (1, [cos, sin, -sin, cos, 0., 0.])
            }
            28..=31 => (2, [1., turn(1)?.tan(), -turn(0)?.tan(), 1., 0., 0.]),
            _ => return None,
        };
        // Each kind comes plain, with variations, around a point, and with both.
        if kind % 4 < 2 {
            return Some(plain);
        }
        let (x, y) = (unit(numbers)?, unit(numbers + 1)?);
        let around = join(plain, [1., 0., 0., 1., -x, -y]);
        Some(join([1., 0., 0., 1., x, y], around))
    }
}

/// The place of the record that is `Equal` in a sorted table.
fn search(count: usize, order: impl Fn(usize) -> Option<std::cmp::Ordering>) -> Option<usize> {
    let (mut low, mut high) = (0, count);
    while low < high {
        let middle = low + (high - low) / 2;
        match order(middle)? {
            std::cmp::Ordering::Less => low = middle + 1,
            std::cmp::Ordering::Greater => high = middle,
            std::cmp::Ordering::Equal => return Some(middle),
        }
    }
    None
}

impl Line {
    fn at(&self, t: f32) -> Ink {
        let (Some(first), Some(last)) = (self.stops.first(), self.stops.last()) else {
            return [0.; 4];
        };
        let length = last.0 - first.0;
        let t = match self.extend {
            Extend::Repeat if length > 0. => first.0 + (t - first.0).rem_euclid(length),
            Extend::Reflect if length > 0. => {
                let t = (t - first.0).rem_euclid(2. * length);
                first.0 + t.min(2. * length - t)
            }
            _ => t,
        };
        let next = self.stops.partition_point(|(at, _)| *at <= t);
        let (Some(a), Some(b)) = (
            next.checked_sub(1).and_then(|i| self.stops.get(i)),
            self.stops.get(next),
        ) else {
            return if next == 0 { first.1 } else { last.1 };
        };
        let part = (t - a.0) / (b.0 - a.0);
        std::array::from_fn(|i| a.1[i] + (b.1[i] - a.1[i]) * part)
    }
}

impl Fill {
    /// The color at a point in font units.
    fn at(&self, (x, y): (f32, f32)) -> Ink {
        match self {
            Self::Solid(ink) => *ink,
            Self::Linear { from, along, line } => {
                let length = along.0 * along.0 + along.1 * along.1;
                line.at(((x - from.0) * along.0 + (y - from.1) * along.1) / length)
            }
            Self::Radial { from, to, line } => {
                // The largest circle between the two, or beyond them, that goes through the point.
                let (cx, cy, grow) = (to.0 - from.0, to.1 - from.1, to.2 - from.2);
                let (px, py) = (x - from.0, y - from.1);
                let a = cx * cx + cy * cy - grow * grow;
                let b = px * cx + py * cy + from.2 * grow;
                let c = px * px + py * py - from.2 * from.2;
                let both = if a.abs() < 1e-6 {
                    [c / (2. * b); 2]
                } else {
                    let root = (b * b - a * c).sqrt();
                    [(b + root) / a, (b - root) / a]
                };
                both.into_iter()
                    .filter(|t| t.is_finite() && from.2 + t * grow >= 0.)
                    .reduce(f32::max)
                    .map_or([0.; 4], |t| line.at(t))
            }
            Self::Sweep {
                center,
                angles,
                line,
            } => {
                let angle = (y - center.1).atan2(x - center.0).to_degrees();
                line.at((angle.rem_euclid(360.) - angles.0) / (angles.1 - angles.0))
            }
        }
    }
}

impl Walk<'_> {
    /// Draws the node at `at` over `out`.
    fn node(&mut self, at: usize, place: &Place, out: &mut [Ink]) -> Option<()> {
        self.nodes = self.nodes.checked_sub(1)?;
        if place.depth >= MAX_DEPTH {
            return None;
        }
        let font = self.font;
        let d = font.data();
        let mut inner = Place {
            depth: place.depth + 1,
            ..place.clone()
        };
        match u8_at(d, at)? {
            1 => {
                let list = far(d, font.colr, font.colr + 18)?;
                let first = u32_at(d, at + 2)? as usize;
                for i in first..first.checked_add(u8_at(d, at + 1)?.into())? {
                    let layer = far(d, list, list.checked_add(4 + i.checked_mul(4)?)?)?;
                    self.node(layer, &inner, out);
                }
            }
            2..=9 => self.pour(&font.fill(at)?, place, out)?,
            10 => {
                inner.area = Some(self.area(u16_at(d, at + 4)?, place));
                self.node(child(d, at, at + 1)?, &inner, out)?;
            }
            11 => {
                let glyph = u16_at(d, at + 1)?;
                match font.graph(glyph) {
                    Some(graph) => self.node(graph, &inner, out)?,
                    None => self.stack(glyph, place, out)?,
                }
            }
            kind @ 12..=31 => {
                inner.to_pixels = join(place.to_pixels, font.transform(at, kind)?);
                self.node(child(d, at, at + 1)?, &inner, out)?;
            }
            32 => {
                let mut below = vec![[0.; 4]; out.len()];
                let mut above = below.clone();
                self.node(child(d, at, at + 5)?, &inner, &mut below);
                self.node(child(d, at, at + 1)?, &inner, &mut above);
                let mode = u8_at(d, at + 4)?;
                for ((out, above), below) in out.iter_mut().zip(above).zip(below) {
                    *out = blend(3, blend(mode, above, below), *out);
                }
            }
            _ => return None,
        }
        Some(())
    }

    /// Draws the filled glyphs of the older table.
    fn stack(&mut self, glyph: u16, place: &Place, out: &mut [Ink]) -> Option<()> {
        let d = self.font.data();
        let (layers, count) = self.font.stack(glyph)?;
        for at in (0..count).map(|i| layers + i * 4) {
            self.nodes = self.nodes.checked_sub(1)?;
            let inner = Place {
                area: Some(self.area(u16_at(d, at)?, place)),
                ..place.clone()
            };
            self.pour(
                &Fill::Solid(self.font.color(u16_at(d, at + 2)?, 1.)),
                &inner,
                out,
            );
        }
        Some(())
    }

    /// Fills the area of `place`.
    fn pour(&self, fill: &Fill, place: &Place, out: &mut [Ink]) -> Option<()> {
        let back = undo(place.to_pixels)?;
        for (i, out) in out.iter_mut().enumerate() {
            let part = place.area.as_ref().map_or(255, |area| area[i]);
            if part == 0 {
                continue;
            }
            let x = (self.frame.left + (i % self.frame.width) as i32) as f32 + 0.5;
            let y = (self.frame.top - (i / self.frame.width) as i32) as f32 - 0.5;
            let ink = fill
                .at(apply(back, (x, y)))
                .map(|c| c * f32::from(part) / 255.);
            *out = blend(3, ink, *out);
        }
        Some(())
    }

    /// How much of each pixel the outline of `glyph` covers inside the area of `place`.
    fn area(&self, glyph: u16, place: &Place) -> Rc<Vec<u8>> {
        let to = |x: f32, y: f32| apply(place.to_pixels, (x, y));
        let outline: Vec<Step> = self
            .font
            .font
            .outline(glyph)
            .into_iter()
            .map(|step| match step {
                Step::Move(x, y) => {
                    let (x, y) = to(x, y);
                    Step::Move(x, y)
                }
                Step::Line(x, y) => {
                    let (x, y) = to(x, y);
                    Step::Line(x, y)
                }
                Step::Curve([ax, ay, bx, by, x, y]) => {
                    let (a, b, end) = (to(ax, ay), to(bx, by), to(x, y));
                    Step::Curve([a.0, a.1, b.0, b.1, end.0, end.1])
                }
            })
            .collect();
        let frame = self.frame;
        let mut covered = coverage_of(
            &outline,
            (frame.left, -frame.top),
            (frame.width, frame.height),
        );
        if let Some(area) = &place.area {
            for (part, outer) in covered.iter_mut().zip(area.iter()) {
                *part = (u16::from(*part) * u16::from(*outer) / 255) as u8;
            }
        }
        Rc::new(covered)
    }
}

/// Mixes two colors as the modes of the table are numbered. The four that take only the hue, the
/// strength or the lightness lay `above` over `below`.
fn blend(mode: u8, above: Ink, below: Ink) -> Ink {
    let (a, b) = (above[3], below[3]);
    // How much of each stays, for the modes that only decide that.
    let parts = match mode {
        0 => Some((0., 0.)),
        1 => Some((1., 0.)),
        2 => Some((0., 1.)),
        4 => Some((1. - b, 1.)),
        5 => Some((b, 0.)),
        6 => Some((0., a)),
        7 => Some((1. - b, 0.)),
        8 => Some((0., 1. - a)),
        9 => Some((b, 1. - a)),
        10 => Some((1. - b, a)),
        11 => Some((1. - b, 1. - a)),
        12 => Some((1., 1.)),
        13..=23 => None,
        _ => Some((1., 1. - a)),
    };
    if let Some((keep, stay)) = parts {
        return std::array::from_fn(|i| (above[i] * keep + below[i] * stay).min(1.));
    }
    let plain = |c: f32, a: f32| if a > 0. { c / a } else { 0. };
    std::array::from_fn(|i| {
        if i == 3 {
            return a + b - a * b;
        }
        let mixed = mix(mode, plain(above[i], a), plain(below[i], b));
        above[i] * (1. - b) + below[i] * (1. - a) + a * b * mixed
    })
}

/// One color channel of the modes that mix light, `s` above and `b` below.
fn mix(mode: u8, s: f32, b: f32) -> f32 {
    let hard = |s: f32, b: f32| {
        if s <= 0.5 {
            2. * s * b
        } else {
            1. - 2. * (1. - s) * (1. - b)
        }
    };
    match mode {
        13 => s + b - s * b,
        14 => hard(b, s),
        15 => s.min(b),
        16 => s.max(b),
        17 if b <= 0. => 0.,
        17 if s >= 1. => 1.,
        17 => (b / (1. - s)).min(1.),
        18 if b >= 1. => 1.,
        18 if s <= 0. => 0.,
        18 => 1. - ((1. - b) / s).min(1.),
        19 => hard(s, b),
        20 if s <= 0.5 => b - (1. - 2. * s) * b * (1. - b),
        20 => {
            let light = if b <= 0.25 {
                ((16. * b - 12.) * b + 4.) * b
            } else {
                b.sqrt()
            };
            b + (2. * s - 1.) * (light - b)
        }
        21 => (s - b).abs(),
        22 => s + b - 2. * s * b,
        _ => s * b,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ttf::testfont;

    const RED: u16 = 0;
    const BLUE: u16 = 1;
    const ONE: u16 = 16384;

    fn words(values: &[u16]) -> Vec<u8> {
        values.iter().flat_map(|v| v.to_be_bytes()).collect()
    }
    /// A node with a kind of its own, children behind it and numbers after their offsets.
    fn node(kind: u8, children: &[&[u8]], between: &[u8], numbers: &[u16]) -> Vec<u8> {
        let mut out = vec![kind];
        let mut at = 1 + children.len() * 3 + between.len() + numbers.len() * 2;
        for (i, child) in children.iter().enumerate() {
            out.extend(&(at as u32).to_be_bytes()[1..]);
            if i == 0 {
                out.extend(between);
            }
            at += child.len();
        }
        out.extend(words(numbers));
        out.extend(children.concat());
        out
    }
    fn solid(color: u16) -> Vec<u8> {
        node(2, &[], &[], &[color, ONE])
    }
    fn square(fill: &[u8]) -> Vec<u8> {
        node(10, &[fill], &[], &[1])
    }

    /// A font whose glyph 1 is a square of half an em, drawn in color by `graph`.
    fn font(graph: &[u8]) -> Vec<u8> {
        let plain = testfont::build(&['a'], 1000, &[testfont::square()], None);
        let mut colr = words(&[1, 0, 0, 0, 0, 0, 0]);
        // The list of glyphs, no list of layers, and the clips.
        let clips = 34 + 10 + graph.len() as u32;
        for at in [34, 0, clips, 0, 0] {
            colr.extend(u32::to_be_bytes(at));
        }
        colr.extend(words(&[0, 1, 1, 0, 10]));
        colr.extend(graph);
        colr.extend([1, 0, 0, 0, 1, 0, 1, 0, 1, 0, 0, 12, 1]);
        colr.extend(words(&[0, 0, 1000, 500]));
        let mut cpal = words(&[0, 2, 1, 2, 0, 14, 0]);
        cpal.extend([0, 0, 255, 255, 255, 0, 0, 255]);

        let count = usize::from(u16_at(&plain, 4).expect("count"));
        let added = [(*b"COLR", colr), (*b"CPAL", cpal)];
        let mut out = plain[..4].to_vec();
        out.extend(words(&[count as u16 + 2, 0, 0, 0]));
        for entry in plain[12..12 + count * 16].chunks_exact(16) {
            let at = u32_at(entry, 8).expect("offset") + 32;
            out.extend([&entry[..8], &at.to_be_bytes(), &entry[12..]].concat());
        }
        let mut at = plain.len() as u32 + 32;
        for (tag, table) in &added {
            out.extend(tag);
            out.extend([0, at, table.len() as u32].map(u32::to_be_bytes).concat());
            at += table.len() as u32;
        }
        out.extend(&plain[12 + count * 16..]);
        out.extend(added.into_iter().flat_map(|(_, table)| table));
        out
    }

    /// The picture of `graph` ten pixels wide and five high, as a reader of its pixels.
    fn drawn(graph: &[u8]) -> impl Fn(usize, usize) -> [u8; 4] + use<> {
        let font = Outlined::read(font(graph)).expect("font");
        assert!(font.has(1) && !font.has(2));
        let emoji = font.draw(1, 10.).expect("picture");
        assert_eq!((emoji.left, emoji.top, emoji.advance), (0, 5, 6.));
        assert_eq!((emoji.image.width(), emoji.image.height()), (10, 5));
        let pixels = emoji.image.rgba().to_vec();
        move |x, y| {
            *pixels[(y * 10 + x) * 4..]
                .first_chunk()
                .expect("inside the picture")
        }
    }

    #[test]
    fn outlines_are_filled_moved_and_blended() {
        let red = drawn(&square(&solid(RED)));
        assert_eq!(red(2, 2), [255, 0, 0, 255]);
        assert_eq!(red(7, 2)[3], 0);

        let moved = node(14, &[&square(&solid(BLUE))], &[], &[300, 0]);
        // Blue where both are, and blue over red.
        for (mode, at_1, at_4, at_7) in [
            (5, [0; 4], [0, 0, 255, 255], [0; 4]),
            (3, [255, 0, 0, 255], [0, 0, 255, 255], [0, 0, 255, 255]),
        ] {
            let both = drawn(&node(32, &[&moved, &square(&solid(RED))], &[mode], &[]));
            assert_eq!([both(1, 2), both(4, 2), both(7, 2)], [at_1, at_4, at_7]);
        }
    }

    #[test]
    fn gradients_run_from_one_color_to_the_other() {
        let mut line = vec![0, 0, 2];
        line.extend(words(&[0, RED, ONE, ONE, BLUE, ONE]));
        let ends = |fill: Vec<u8>, from: (usize, usize), to: (usize, usize)| {
            let pixel = drawn(&square(&fill));
            let (from, to) = (pixel(from.0, from.1), pixel(to.0, to.1));
            assert!(from[0] > 200 && from[2] < 55, "{from:?}");
            assert!(to[2] > 200 && to[0] < 55, "{to:?}");
        };
        ends(
            node(4, &[&line], &[], &[0, 0, 500, 0, 0, 500]),
            (0, 2),
            (4, 2),
        );
        ends(
            node(6, &[&line], &[], &[0, 0, 0, 0, 0, 500]),
            (0, 4),
            (3, 1),
        );
        // From the right against the clock to the top.
        let half = 0u16.wrapping_sub(ONE / 2);
        let sweep = node(8, &[&line], &[], &[0, 0, 0u16.wrapping_sub(ONE), half]);
        ends(sweep, (4, 4), (0, 0));
    }

    #[test]
    fn a_damaged_outline_font_is_harmless() {
        // A node that is its own child, too.
        let mut endless = square(&solid(RED));
        endless[1..4].copy_from_slice(&[0, 0, 0]);
        let around = node(14, &[&node(11, &[], &[], &[1])], &[], &[1, 1]);
        for graph in [endless, around] {
            let font = Outlined::read(font(&graph)).expect("font");
            let _ = font.draw(1, 10.);
        }
        let whole = font(&node(14, &[&square(&solid(BLUE))], &[], &[300, 0]));
        for cut in (0..whole.len()).step_by(3) {
            let mut wrong = whole.clone();
            wrong[cut] ^= 0xff;
            for data in [whole[..cut].to_vec(), wrong] {
                if let Some(font) = Outlined::read(data) {
                    let _ = font.draw(1, 10.);
                }
            }
        }
    }
}
