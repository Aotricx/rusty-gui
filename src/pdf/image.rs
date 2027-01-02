//! Pictures on a page.
use super::color::Space;
use super::file::File;
use super::filter::{Coded, undo};
use super::function::{Bits, numbers};
use super::object::{Dict, Object, Stream};
use super::paint::Matrix;
use super::{fax, jbig2, jpx};
use crate::image::decode_samples;
use std::sync::Arc;

/// Pixels of one picture.
const MAX_PIXELS: usize = 1 << 28;

pub(super) struct Picture {
    pub width: usize,
    pub height: usize,
    pub pixels: Pixels,
    pub mask: Option<Mask>,
    /// Whether the file asks for soft pixels when it is shown large.
    pub smooth: bool,
}
pub(super) enum Pixels {
    /// How much of the current color each pixel takes.
    Stencil(Vec<u8>),
    Gray(Vec<u8>),
    Rgb(Vec<u8>),
}
/// How much each part of a picture covers. It has a size of its own.
pub(super) struct Mask {
    pub width: usize,
    pub height: usize,
    pub data: Vec<u8>,
}

/// The values of a picture before their colors are known.
struct Raw {
    width: usize,
    height: usize,
    bits: u32,
    data: Vec<u8>,
    space: Option<Space>,
    alpha: Option<Vec<u8>>,
}

/// An entry that pictures inside a page write short.
fn entry(file: &File, dict: &Dict, long: &str, short: &str) -> Object {
    let v = file.entry(dict, long);
    if v.is_null() {
        file.entry(dict, short)
    } else {
        v
    }
}

impl Picture {
    pub fn read(file: &File, stream: &Stream, resources: Option<&Dict>) -> Option<Self> {
        Self::one(file, stream, resources, true)
    }
    /// A mask has no mask of its own.
    fn one(file: &File, stream: &Stream, resources: Option<&Dict>, masked: bool) -> Option<Self> {
        let dict = &stream.dict;
        let get = |long: &str, short: &str| entry(file, dict, long, short);
        let stencil = matches!(get("ImageMask", "IM"), Object::Bool(true));
        let smooth = matches!(get("Interpolate", "I"), Object::Bool(true));
        let raw = Raw::read(file, stream, resources, stencil)?;
        let (width, height) = (raw.width, raw.height);
        let turned = numbers(file, dict, "Decode");
        let decode = if turned.is_empty() {
            numbers(file, dict, "D")
        } else {
            turned
        };
        if stencil {
            // A bit that is not set takes the color, unless the file says it the other way.
            let paints = u8::from(decode.first().is_some_and(|v| *v >= 0.5));
            let row = width.div_ceil(8);
            let mut data = Vec::with_capacity(width * height);
            for y in 0..height {
                for x in 0..width {
                    let byte = raw.data.get(y * row + x / 8).copied();
                    let bit = byte.map_or(1 - paints, |b| b >> (7 - x % 8) & 1);
                    data.push(if bit == paints { 255 } else { 0 });
                }
            }
            return Some(Self {
                width,
                height,
                pixels: Pixels::Stencil(data),
                mask: None,
                smooth,
            });
        }
        let named = get("ColorSpace", "CS");
        let space = Space::read(file, &named, resources).or(raw.space.clone())?;
        let count = space.count();
        if count == 0 {
            return None;
        }
        let ranges = space.ranges(raw.bits);
        let most = f64::from(((1u64 << raw.bits) - 1) as u32);
        // The lowest value and how much one step adds.
        let steps: Vec<(f64, f64)> = ranges
            .iter()
            .enumerate()
            .map(|(n, [low, high])| {
                let (low, high) = match decode.get(n * 2..n * 2 + 2) {
                    Some([low, high]) => (*low, *high),
                    _ => (*low, *high),
                };
                (low, (high - low) / most)
            })
            .collect();
        let mask = masked
            .then(|| Self::mask(file, dict, &raw, count))
            .flatten();
        let straight = steps
            .iter()
            .all(|(low, step)| *low == 0. && *step == 1. / most);
        let total = width * height;
        let plain = matches!(space, Space::Gray | Space::Rgb);
        let pixels = if raw.bits == 8 && straight && plain {
            let mut data = raw.data;
            data.resize(total * count, 0);
            if count == 1 {
                Pixels::Gray(data)
            } else {
                Pixels::Rgb(data)
            }
        } else {
            colors(&raw, &space, &steps)
        };
        let own = raw.alpha.map(|data| Mask {
            width,
            height,
            data,
        });
        Some(Self {
            width,
            height,
            pixels,
            mask: mask.or(own),
            smooth,
        })
    }

    /// Another picture that says how much this one covers, or colors that do not count.
    fn mask(file: &File, dict: &Dict, raw: &Raw, count: usize) -> Option<Mask> {
        if let Object::Stream(soft) = file.entry(dict, "SMask") {
            let picture = Self::one(file, &soft, None, false)?;
            let Pixels::Gray(data) = picture.pixels else {
                return None;
            };
            return Some(Mask {
                width: picture.width,
                height: picture.height,
                data,
            });
        }
        match file.entry(dict, "Mask") {
            Object::Stream(mask) => {
                let picture = Self::one(file, &mask, None, false)?;
                let Pixels::Stencil(data) = picture.pixels else {
                    return None;
                };
                Some(Mask {
                    width: picture.width,
                    height: picture.height,
                    data,
                })
            }
            Object::List(list) => {
                let range: Vec<i64> = list.iter().filter_map(|v| file.get(v).int()).collect();
                if range.len() < count * 2 {
                    return None;
                }
                let mut data = Vec::with_capacity(raw.width * raw.height);
                let mut bits = Bits::new(&raw.data);
                for _ in 0..raw.height {
                    for _ in 0..raw.width {
                        let mut gone = true;
                        for r in range.chunks_exact(2).take(count) {
                            gone &= (r[0]..=r[1]).contains(&bits.take(raw.bits).into());
                        }
                        data.push(if gone { 0 } else { 255 });
                    }
                    bits.align();
                }
                Some(Mask {
                    width: raw.width,
                    height: raw.height,
                    data,
                })
            }
            _ => None,
        }
    }
}

impl Raw {
    fn read(file: &File, stream: &Stream, resources: Option<&Dict>, stencil: bool) -> Option<Self> {
        let dict = &stream.dict;
        let whole = |long: &str, short: &str| {
            let v = entry(file, dict, long, short).int()?;
            usize::try_from(v).ok().filter(|v| *v > 0)
        };
        let size = whole("Width", "W").zip(whole("Height", "H"));
        let fits = |(w, h): (usize, usize)| w.checked_mul(h).is_some_and(|n| n <= MAX_PIXELS);
        if let Some((w, h)) = size {
            // A malformed size cannot describe a picture. Skip it as before.
            if !fits((w, h)) || !file.budget.spend(w.saturating_mul(h).saturating_mul(4)) {
                return None;
            }
        }
        let (mut data, coded) = undo(file, stream);
        if file.budget.exhausted() {
            return None;
        }
        let bits = match whole("BitsPerComponent", "BPC") {
            _ if stencil => 1,
            Some(bits @ (1 | 2 | 4 | 8 | 16)) => bits as u32,
            _ => 8,
        };
        let raw = |size: (usize, usize), bits: u32, data: Vec<u8>, space: Option<Space>| Self {
            width: size.0,
            height: size.1,
            bits,
            data,
            space,
            alpha: None,
        };
        match coded {
            Coded::Plain => {
                let size = size.filter(|s| fits(*s))?;
                // One that has not even a line of its pixels only claims to be large.
                (data.len() >= (size.0 * bits as usize).div_ceil(8)).then_some(())?;
                Some(raw(size, bits, data, None))
            }
            Coded::Jpeg => {
                // Many files leave out the mark at the end, and nothing is lost by a second one.
                data.extend_from_slice(&[0xff, 0xd9]);
                let options = entry(file, dict, "DecodeParms", "DP");
                let mixed = options.dict().map(|d| file.entry(d, "ColorTransform"));
                let mixed = mixed.and_then(|v| v.int()).map(|v| v != 0);
                let samples =
                    decode_samples(&data, mixed, |n| file.budget.spend(n.saturating_mul(4)))
                        .ok()?;
                let size = (samples.width, samples.height);
                let space = match samples.count {
                    1 => Space::Gray,
                    3 => Space::Rgb,
                    _ => Space::Cmyk,
                };
                let named = entry(file, dict, "ColorSpace", "CS");
                let own = Space::read(file, &named, resources);
                // A file that names the wrong colors shows those that are there.
                if own.is_some_and(|s| s.count() != samples.count) {
                    return Some(
                        raw(size, 8, rgb(&samples.data, samples.count), None).also(Space::Rgb),
                    );
                }
                Some(raw(size, 8, samples.data, Some(space)))
            }
            Coded::Jpeg2000 => {
                let picture = jpx::decode(&data, file)?;
                let size = (picture.width, picture.height);
                let count = picture.count;
                let mut alpha = None;
                let mut values = picture.data;
                let mut left = count;
                if let Some(at) = picture.alpha {
                    let own = entry(file, dict, "SMaskInData", "").int().unwrap_or(0) == 1;
                    alpha = own.then(|| values.iter().skip(at).step_by(count).copied().collect());
                    let kept = values.iter().enumerate().filter(|(n, _)| n % count != at);
                    values = kept.map(|(_, v)| *v).collect();
                    left -= 1;
                }
                let space = match (picture.space, left) {
                    (_, 1 | 2) => Space::Gray,
                    (Some(12), 4) => Space::Cmyk,
                    (_, 4) => Space::Cmyk,
                    _ => Space::Rgb,
                };
                let named = entry(file, dict, "ColorSpace", "CS");
                let wanted = Space::read(file, &named, resources).unwrap_or(space.clone());
                let wanted = wanted.count().max(1);
                if left > wanted {
                    let kept = values.iter().enumerate().filter(|(n, _)| n % left < wanted);
                    values = kept.map(|(_, v)| *v).collect();
                }
                // Numbers of a palette were widened to colors. They have to be numbers again.
                if let Some(Space::Indexed { .. }) = Space::read(file, &named, resources) {
                    if bits < 8 {
                        let most = (1u32 << bits) - 1;
                        for v in &mut values {
                            *v = ((u32::from(*v) * most + 127) / 255) as u8;
                        }
                    }
                }
                let mut out = raw(size, 8, values, Some(space));
                out.alpha = alpha;
                Some(out)
            }
            Coded::Fax(options) => {
                let get = |key: &str| file.entry(&options, key);
                let columns = get("Columns").int().unwrap_or(1728).clamp(1, 1 << 16) as usize;
                let rows = get("Rows").int().unwrap_or(0).max(0) as usize;
                let rows = if rows == 0 {
                    size.map_or(0, |s| s.1)
                } else {
                    rows
                };
                let own = fax::Options {
                    kind: get("K").int().unwrap_or(0),
                    columns,
                    rows: rows.min(1 << 17),
                    aligned: matches!(get("EncodedByteAlign"), Object::Bool(true)),
                };
                if !file
                    .budget
                    .spend(columns.saturating_mul(rows.max(1)).saturating_mul(4))
                {
                    return None;
                }
                let (lines, _) = fax::limited_lines(&data, &own, |n| file.budget.spend(n));
                let size = size.unwrap_or((columns, lines.len().max(1)));
                // The lines have a width of their own, which the picture need not repeat.
                (fits(size) && fits((columns, size.1))).then_some(())?;
                if !file.budget.spend(columns.saturating_mul(size.1)) {
                    return None;
                }
                let pixels = fax::pixels(&lines, columns, size.1);
                let black = matches!(get("BlackIs1"), Object::Bool(true));
                Some(raw(size, 1, packed(&pixels, columns, black), None))
            }
            Coded::Jbig2(options) => {
                let shared = file.entry(&options, "JBIG2Globals");
                let shared = shared.stream().map(|s| file.data_of(s));
                let size = size.filter(|s| fits(*s))?;
                let work = (size.0 * size.1).saturating_mul(8).clamp(1 << 24, 1 << 30);
                if !file.budget.spend(work) {
                    return None;
                }
                let pixels = jbig2::decode(&shared.unwrap_or_default(), &data, size.0, size.1)?;
                Some(raw(size, 1, packed(&pixels, size.0, false), None))
            }
        }
    }
    fn also(mut self, space: Space) -> Self {
        self.space = Some(space);
        self
    }
}

/// Values of any count as red, green and blue.
fn rgb(data: &[u8], count: usize) -> Vec<u8> {
    let one = |p: &[u8]| match *p {
        [r, g, b] => [r, g, b],
        [c, m, y, k] => super::color::cmyk(
            f64::from(c) / 255.,
            f64::from(m) / 255.,
            f64::from(y) / 255.,
            f64::from(k) / 255.,
        ),
        _ => [p.first().copied().unwrap_or(0); 3],
    };
    data.chunks_exact(count).flat_map(one).collect()
}

/// Eight pixels in a byte. `black` says which value stands for black.
fn packed(pixels: &[u8], width: usize, black: bool) -> Vec<u8> {
    let turn = if black { 0 } else { 0xff };
    let mut out = Vec::with_capacity(pixels.len() / 8 + 1);
    for row in pixels.chunks_exact(width) {
        for eight in row.chunks(8) {
            let byte = eight
                .iter()
                .enumerate()
                .fold(0, |v, (n, b)| v | b << (7 - n));
            out.push(byte ^ turn);
        }
    }
    out
}

fn colors(raw: &Raw, space: &Space, steps: &[(f64, f64)]) -> Pixels {
    let count = steps.len();
    let total = raw.width * raw.height;
    let mut bits = Bits::new(&raw.data);
    // With one value for each pixel there are only a few colors.
    if count == 1 && raw.bits <= 8 {
        let table: Vec<[u8; 3]> = (0..1u32 << raw.bits)
            .map(|v| space.rgb(&[steps[0].0 + f64::from(v) * steps[0].1]))
            .collect();
        let gray = table.iter().all(|c| c[0] == c[1] && c[1] == c[2]);
        let mut data = Vec::with_capacity(total * if gray { 1 } else { 3 });
        for _ in 0..raw.height {
            for _ in 0..raw.width {
                let color = &table[bits.take(raw.bits) as usize];
                data.extend_from_slice(if gray { &color[..1] } else { color });
            }
            bits.align();
        }
        return if gray {
            Pixels::Gray(data)
        } else {
            Pixels::Rgb(data)
        };
    }
    let mut data = Vec::with_capacity(total * 3);
    let (mut values, mut before) = (vec![0.; count], vec![u32::MAX; count]);
    let mut now = vec![0; count];
    let mut color = [0; 3];
    for _ in 0..raw.height {
        for _ in 0..raw.width {
            now.iter_mut().for_each(|v| *v = bits.take(raw.bits));
            // Neighbors are often the same.
            if now != before {
                for ((to, v), (low, step)) in values.iter_mut().zip(&now).zip(steps) {
                    *to = low + f64::from(*v) * step;
                }
                color = space.rgb(&values);
                before.copy_from_slice(&now);
            }
            data.extend_from_slice(&color);
        }
        bits.align();
    }
    Pixels::Rgb(data)
}

/// Reads a picture at places of the page.
pub(super) struct Sampler<'a> {
    picture: &'a Picture,
    /// From pixels of the page to parts of the picture, with the top left at 0.
    map: Matrix,
    /// Half of what one pixel of the page takes, in parts of the picture.
    half: (f64, f64),
    pub color: [u8; 3],
}
impl<'a> Sampler<'a> {
    /// `place` maps the unit square, whose bottom is 0, to pixels.
    pub fn new(picture: &'a Picture, place: Matrix, color: [u8; 3]) -> Option<Self> {
        let map = place.back()?.then(Matrix([1., 0., 0., -1., 0., 1.]));
        let [a, b, c, d, ..] = map.0;
        Some(Self {
            picture,
            map,
            half: ((a.abs() + c.abs()) * 0.5, (b.abs() + d.abs()) * 0.5),
            color,
        })
    }
    pub fn at(&self, x: i32, y: i32) -> [u8; 4] {
        let (u, v) = self.map.apply(f64::from(x) + 0.5, f64::from(y) + 0.5);
        let p = self.picture;
        let read = |data: &[u8], size: (usize, usize), count: usize| {
            mean(data, size, count, (u, v), self.half, p.smooth)
        };
        let size = (p.width, p.height);
        let mask = p.mask.as_ref();
        let alpha = mask.map_or(255, |m| read(&m.data, (m.width, m.height), 1)[0]);
        match &p.pixels {
            Pixels::Stencil(data) => {
                let [r, g, b] = self.color;
                [r, g, b, read(data, size, 1)[0]]
            }
            Pixels::Gray(data) => {
                let v = read(data, size, 1)[0];
                [v, v, v, alpha]
            }
            Pixels::Rgb(data) => {
                let [r, g, b] = read(data, size, 3);
                [r, g, b, alpha]
            }
        }
    }
}

/// The mean of what a pixel of the page covers.
fn mean(
    data: &[u8],
    (width, height): (usize, usize),
    count: usize,
    (u, v): (f64, f64),
    half: (f64, f64),
    smooth: bool,
) -> [u8; 3] {
    let (w, h) = (width as f64, height as f64);
    let (x, y) = (u * w, v * h);
    let (mut rx, mut ry) = (half.0 * w, half.1 * h);
    // A picture shown a little larger is soft. One shown much larger keeps its squares, unless
    // the file wants it otherwise.
    if smooth || rx.max(ry) > 0.125 {
        (rx, ry) = (rx.max(0.5), ry.max(0.5));
    }
    let range = |at: f64, r: f64, most: usize| {
        let top = most as f64;
        let from = (at - r).clamp(0., top - 0.001);
        let to = (at + r).clamp(from + 0.001, top);
        (from, to)
    };
    let ((x0, x1), (y0, y1)) = (range(x, rx, width), range(y, ry, height));
    let (cx0, cx1) = (x0 as usize, (x1.ceil() as usize).min(width));
    let (cy0, cy1) = (y0 as usize, (y1.ceil() as usize).min(height));
    let get = |x: usize, y: usize| data.get((y * width + x) * count..).unwrap_or_default();
    let mut out = [0; 3];
    if cx1 - cx0 <= 1 && cy1 - cy0 <= 1 {
        for (o, v) in out.iter_mut().zip(get(cx0, cy0)).take(count) {
            *o = *v;
        }
        return out;
    }
    let mut sum = [0f32; 3];
    let mut all = 0f32;
    let part = |n: usize, from: f64, to: f64| {
        ((n + 1) as f64).min(to) as f32 - (n as f64).max(from) as f32
    };
    for cy in cy0..cy1 {
        let high = part(cy, y0, y1);
        for cx in cx0..cx1 {
            let much = high * part(cx, x0, x1);
            for (s, v) in sum.iter_mut().zip(get(cx, cy)).take(count) {
                *s += f32::from(*v) * much;
            }
            all += much;
        }
    }
    for (o, s) in out.iter_mut().zip(sum) {
        *o = (s / all + 0.5) as u8;
    }
    out
}

/// Pictures that were read, so that turning the page back and zooming do not read them again.
#[derive(Default)]
pub(super) struct Kept {
    all: Vec<(u32, Option<Arc<Picture>>)>,
}
impl Kept {
    /// Bytes kept, whatever is in use beside them.
    const MOST: usize = 96 << 20;
    pub fn get(&mut self, number: u32) -> Option<Option<Arc<Picture>>> {
        let at = self.all.iter().position(|(n, _)| *n == number)?;
        let one = self.all.remove(at);
        self.all.push(one.clone());
        Some(one.1)
    }
    pub fn put(&mut self, number: u32, picture: Option<Arc<Picture>>) {
        self.all.push((number, picture));
        let size = |p: &Picture| {
            let (Pixels::Stencil(d) | Pixels::Gray(d) | Pixels::Rgb(d)) = &p.pixels;
            d.len() + p.mask.as_ref().map_or(0, |m| m.data.len())
        };
        let mut total: usize = self.all.iter().flat_map(|(_, p)| p).map(|p| size(p)).sum();
        while total > Self::MOST && self.all.len() > 1 {
            let (_, old) = self.all.remove(0);
            total -= old.map_or(0, |p| size(&p));
        }
    }
}
