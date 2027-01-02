//! JPEG 2000 pictures, which archives use for scans. Follows ITU-T T.800.
use super::jbig2::{Decoder, Known};

const MAX_PIXELS: usize = 1 << 27;
/// Blocks of coefficients in one picture.
const MAX_BLOCKS: usize = 1 << 21;

pub(super) struct Picture {
    pub width: usize,
    pub height: usize,
    /// Values of each pixel, all of them with 8 bits.
    pub count: usize,
    pub data: Vec<u8>,
    /// What the file itself says about its colors: 16 is RGB, 17 gray, 18 light and color, 12 inks.
    pub space: Option<u32>,
    /// Which of the values says how much a pixel covers.
    pub alpha: Option<usize>,
}

fn word(data: &[u8], at: usize, bytes: usize) -> Option<u32> {
    let part = data.get(at..at.checked_add(bytes)?)?;
    Some(part.iter().fold(0, |v, b| v << 8 | u32::from(*b)))
}

pub(super) fn decode(data: &[u8], file: &super::file::File) -> Option<Picture> {
    let (mut space, mut alpha) = (None, None);
    let mut palette: Option<Vec<Vec<u8>>> = None;
    let mut map: Vec<(usize, Option<usize>)> = Vec::new();
    let mut code = data;
    if data.get(4..8) == Some(b"jP  ") {
        let mut boxes = vec![(0, data.len())];
        code = &[];
        while let Some((mut at, end)) = boxes.pop() {
            while at + 8 <= end {
                if !file.budget.spend(16) {
                    return None;
                }
                let mut len = word(data, at, 4)? as usize;
                let mut head = 8;
                if len == 1 {
                    len = word(data, at + 12, 4)? as usize;
                    head = 16;
                }
                let stop = if len == 0 {
                    end
                } else {
                    at.checked_add(len)?.min(end)
                };
                let from = (at + head).min(stop);
                let body = &data[from..stop];
                match &data[at + 4..at + 8] {
                    b"jp2h" => boxes.push((from, stop)),
                    b"jp2c" if code.is_empty() => code = body,
                    b"colr" if space.is_none() && body.first() == Some(&1) => {
                        space = word(body, 3, 4);
                    }
                    b"cdef" => {
                        for n in 0..word(body, 0, 2)? as usize {
                            if word(body, 4 + n * 6, 2)? == 1 {
                                alpha = Some(word(body, 2 + n * 6, 2)? as usize);
                            }
                        }
                    }
                    b"pclr" => {
                        let (rows, columns) = (word(body, 0, 2)? as usize, word(body, 2, 1)?);
                        let columns = columns as usize;
                        if !file.budget.spend(rows * (columns + 24)) {
                            return None;
                        }
                        // Wider colors than 8 bits do not occur in a palette of a page.
                        let table = body.get(3 + columns..)?;
                        let row = |n: usize| table.get(n * columns..(n + 1) * columns);
                        palette = (0..rows).map(|n| row(n).map(<[u8]>::to_vec)).collect();
                    }
                    b"cmap" => {
                        if !file.budget.spend(body.len().saturating_mul(6)) {
                            return None;
                        }
                        for c in body.chunks_exact(4) {
                            let from = usize::from(c[0]) << 8 | usize::from(c[1]);
                            map.push((from, (c[2] == 1).then_some(c[3].into())));
                        }
                    }
                    _ => {}
                }
                if stop <= at {
                    break;
                }
                at = stop;
            }
        }
    }
    let stream = Stream::read(code, file)?;
    let bits = stream.components.first()?.bits.min(8);
    let mut out = stream.picture()?;
    if let Some(palette) = palette {
        if map.is_empty() {
            map = (0..palette.first()?.len()).map(|n| (0, Some(n))).collect();
        }
        let length = out.width.checked_mul(out.height)?.saturating_mul(map.len());
        if !file.budget.spend(length) {
            return None;
        }
        let mut data = Vec::with_capacity(length);
        for pixel in out.data.chunks_exact(out.count) {
            for (from, column) in &map {
                let v = *pixel.get(*from)?;
                data.push(match column {
                    None => v,
                    Some(column) => {
                        // The numbers were made as wide as colors. Here they count rows.
                        let most = (1u32 << bits) - 1;
                        let row = (u32::from(v) * most + 127) / 255;
                        let row = palette.get(row as usize).or(palette.last())?;
                        *row.get(*column)?
                    }
                });
            }
        }
        (out.data, out.count) = (data, map.len());
    }
    (out.space, out.alpha) = (space, alpha.filter(|a| *a < out.count));
    if space == Some(18) && out.count >= 3 {
        for p in out.data.chunks_exact_mut(out.count) {
            let [y, b, r] = [p[0], p[1], p[2]].map(f32::from);
            let (b, r) = (b - 128., r - 128.);
            let rgb = [
                y + 1.402 * r,
                y - 0.344_136 * b - 0.714_136 * r,
                y + 1.772 * b,
            ];
            for (to, v) in p.iter_mut().zip(rgb) {
                *to = v.round().clamp(0., 255.) as u8;
            }
        }
        out.space = Some(16);
    }
    Some(out)
}

#[derive(Clone, Default)]
struct Coding {
    /// Halvings of the size.
    levels: usize,
    block: (u32, u32),
    style: u32,
    /// Whether every value comes back exactly.
    exact: bool,
    precincts: Vec<(u32, u32)>,
}
#[derive(Clone, Default)]
struct Steps {
    kind: u32,
    guard: u32,
    /// Exponent and fraction for each band.
    sizes: Vec<(u32, u32)>,
}
#[derive(Clone)]
struct Component {
    bits: u32,
    signed: bool,
    dx: u32,
    dy: u32,
    coding: Coding,
    steps: Steps,
    /// Planes by which an important region was moved up.
    shift: u32,
}
#[derive(Clone, Copy, Default)]
struct Order {
    kind: u32,
    layers: u32,
    mix: bool,
    marks: (bool, bool),
}

#[derive(Default)]
struct Stream {
    size: [u32; 4],
    tile: [u32; 4],
    components: Vec<Component>,
    order: Order,
    tiles: Vec<Tile>,
}
#[derive(Default)]
struct Tile {
    number: u32,
    components: Vec<Component>,
    order: Order,
    changes: Vec<[u32; 6]>,
    data: Vec<u8>,
}

struct Block {
    x: usize,
    y: usize,
    width: usize,
    height: usize,
    included: bool,
    planes: u32,
    size: u32,
    passes: u32,
    /// Passes and bytes of each piece that the coder ended.
    pieces: Vec<(u32, Vec<u8>)>,
}
struct Precinct {
    wide: usize,
    first: Tree,
    zeros: Tree,
    blocks: Vec<Block>,
}
struct Band {
    /// 0 low, 1 across, 2 down, 3 both.
    kind: usize,
    rect: [u32; 4],
    precincts: Vec<Precinct>,
    planes: u32,
    step: f32,
}
struct Level {
    rect: [u32; 4],
    bands: Vec<Band>,
    /// Where each precinct begins on the whole picture.
    places: Vec<(u32, u32)>,
}

impl Stream {
    fn read(data: &[u8], file: &super::file::File) -> Option<Self> {
        (word(data, 0, 2)? == 0xff4f).then_some(())?;
        let mut out = Self::default();
        let mut at = 2;
        // The tile whose header is being read, and where its data end.
        let mut now: Option<(usize, usize)> = None;
        while let Some(mark) = word(data, at, 2) {
            at += 2;
            if mark == 0xffd9 {
                break;
            }
            if mark == 0xff93 {
                let (tile, end) = now.take()?;
                let end = if end == 0 {
                    data.len()
                } else {
                    end.min(data.len())
                };
                out.tiles[tile].data.extend_from_slice(data.get(at..end)?);
                at = end;
                continue;
            }
            let Some(len) = word(data, at, 2).map(|v| v as usize) else {
                break;
            };
            let body = data.get(at + 2..at + len.max(2))?;
            let narrow = out.components.len() < 257;
            let which = if narrow { 1 } else { 2 };
            // Marks count for one tile when they stand in its header.
            let (components, order) = match now {
                Some((tile, _)) => {
                    let tile = &mut out.tiles[tile];
                    (&mut tile.components, &mut tile.order)
                }
                None => (&mut out.components, &mut out.order),
            };
            match mark {
                0xff51 => {
                    let w = |n: usize| word(body, 2 + n * 4, 4);
                    out.size = [w(2)?, w(3)?, w(0)?, w(1)?];
                    let (tw, th) = (w(4)?, w(5)?);
                    out.tile = [w(6)?, w(7)?, tw, th];
                    let [x0, y0, x1, y1] = out.size;
                    let count = word(body, 34, 2)? as usize;
                    let pixels =
                        (x1.checked_sub(x0)? as usize).checked_mul(y1.checked_sub(y0)? as usize)?;
                    if !file
                        .budget
                        .spend(pixels.saturating_mul(count).saturating_mul(8))
                    {
                        return None;
                    }
                    let fine = pixels > 0
                        && pixels.checked_mul(count)? <= MAX_PIXELS
                        && (1..=64).contains(&count)
                        && tw > 0
                        && th > 0
                        && out.tile[0] <= x0
                        && out.tile[1] <= y0;
                    fine.then_some(())?;
                    for c in body.get(36..36 + count * 3)?.chunks_exact(3) {
                        out.components.push(Component {
                            // The format ends at 38.
                            bits: Some(u32::from(c[0] & 127) + 1).filter(|n| *n <= 38)?,
                            signed: c[0] & 128 != 0,
                            dx: u32::from(c[1]).max(1),
                            dy: u32::from(c[2]).max(1),
                            coding: Coding::default(),
                            steps: Steps::default(),
                            shift: 0,
                        });
                    }
                }
                0xff52 => {
                    let style = word(body, 0, 1)?;
                    *order = Order {
                        kind: word(body, 1, 1)?,
                        layers: word(body, 2, 2)?,
                        mix: word(body, 4, 1)? != 0,
                        marks: (style & 2 != 0, style & 4 != 0),
                    };
                    let coding = Coding::read(body.get(5..)?, style & 1 != 0)?;
                    for c in components.iter_mut() {
                        c.coding = coding.clone();
                    }
                }
                0xff53 => {
                    let c = components.get_mut(word(body, 0, which)? as usize)?;
                    let own = word(body, which, 1)? & 1 != 0;
                    c.coding = Coding::read(body.get(which + 1..)?, own)?;
                }
                0xff5c => {
                    let steps = Steps::read(body)?;
                    for c in components.iter_mut() {
                        c.steps = steps.clone();
                    }
                }
                0xff5d => {
                    let c = components.get_mut(word(body, 0, which)? as usize)?;
                    c.steps = Steps::read(body.get(which..)?)?;
                }
                0xff5e => {
                    let c = components.get_mut(word(body, 0, which)? as usize)?;
                    c.shift = word(body, which + 1, 1)?;
                }
                0xff5f => {
                    let one = 5 + which * 2;
                    let read = |c: &[u8]| {
                        Some([
                            word(c, 0, 1)?,
                            word(c, 1, which)?,
                            word(c, 1 + which, 2)?,
                            word(c, 3 + which, 1)?,
                            word(c, 4 + which, which)?,
                            word(c, 4 + which * 2, 1)?,
                        ])
                    };
                    let list = body.chunks_exact(one).map(read);
                    let list = list.collect::<Option<Vec<_>>>()?;
                    if let Some((tile, _)) = now {
                        out.tiles[tile].changes.extend(list);
                    }
                }
                0xff60 | 0xff61 => return None,
                0xff90 => {
                    let (number, size) = (word(body, 0, 2)?, word(body, 2, 4)? as usize);
                    let known = out.tiles.iter().position(|t| t.number == number);
                    let tile = match known {
                        Some(tile) => tile,
                        None => {
                            (out.tiles.len() < 1 << 16).then_some(())?;
                            out.tiles.push(Tile {
                                number,
                                components: out.components.clone(),
                                order: out.order,
                                ..Tile::default()
                            });
                            out.tiles.len() - 1
                        }
                    };
                    let end = if size == 0 { 0 } else { at - 2 + size };
                    now = Some((tile, end));
                }
                _ => {}
            }
            at += len.max(2);
        }
        (!out.tiles.is_empty()).then_some(out)
    }

    fn picture(self) -> Option<Picture> {
        let [x0, y0, x1, y1] = self.size;
        let (width, height) = ((x1 - x0) as usize, (y1 - y0) as usize);
        let count = self.components.len();
        let mut data = vec![0u8; width * height * count];
        for tile in &self.tiles {
            let across = (x1 - self.tile[0]).div_ceil(self.tile[2]);
            let (p, q) = (tile.number % across, tile.number / across);
            let at = |first: u32, n: u32, size: u32| {
                u32::try_from(u64::from(first) + u64::from(n) * u64::from(size)).unwrap_or(u32::MAX)
            };
            let [tx, ty, tw, th] = self.tile;
            let rect = [
                at(tx, p, tw).max(x0),
                at(ty, q, th).max(y0),
                at(tx, p + 1, tw).min(x1),
                at(ty, q + 1, th).min(y1),
            ];
            if rect[0] >= rect[2] || rect[1] >= rect[3] {
                continue;
            }
            let planes = tile.decode(rect)?;
            for (n, ((c, plane), own)) in tile
                .components
                .iter()
                .zip(&planes)
                .zip(&self.components)
                .enumerate()
            {
                let (px0, py0) = (rect[0].div_ceil(c.dx), rect[1].div_ceil(c.dy));
                let wide = (rect[2].div_ceil(c.dx) - px0) as usize;
                if wide == 0 || plane.is_empty() {
                    continue;
                }
                let half = if own.signed {
                    0.
                } else {
                    (1u64 << (own.bits - 1)) as f32
                };
                let scale = 255. / ((1u64 << own.bits) - 1) as f32;
                for y in rect[1]..rect[3] {
                    let row = ((y / c.dy).max(py0) - py0) as usize * wide;
                    let row = row.min(plane.len() - wide);
                    let to = (y - y0) as usize * width;
                    for x in rect[0]..rect[2] {
                        let v = plane[row + (((x / c.dx).max(px0) - px0) as usize).min(wide - 1)];
                        let v = ((v + half) * scale + 0.5).clamp(0., 255.) as u8;
                        data[(to + (x - x0) as usize) * count + n] = v;
                    }
                }
            }
        }
        Some(Picture {
            width,
            height,
            count,
            data,
            space: None,
            alpha: None,
        })
    }
}

impl Coding {
    fn read(body: &[u8], own: bool) -> Option<Self> {
        let levels = word(body, 0, 1)? as usize;
        let block = (word(body, 1, 1)? + 2, word(body, 2, 1)? + 2);
        if levels > 32 || block.0 > 10 || block.1 > 10 || block.0 + block.1 > 12 {
            return None;
        }
        let precincts = (0..=levels)
            .map(|n| {
                if own {
                    let v = word(body, 5 + n, 1)?;
                    Some((v & 15, v >> 4))
                } else {
                    Some((15, 15))
                }
            })
            .collect::<Option<_>>()?;
        Some(Self {
            levels,
            block,
            style: word(body, 3, 1)?,
            exact: word(body, 4, 1)? == 1,
            precincts,
        })
    }
}
impl Steps {
    fn read(body: &[u8]) -> Option<Self> {
        let v = word(body, 0, 1)?;
        let kind = v & 31;
        let sizes = if kind == 0 {
            body[1..].iter().map(|b| (u32::from(b >> 3), 0)).collect()
        } else {
            let pair = |c: &[u8]| {
                let v = u32::from(c[0]) << 8 | u32::from(c[1]);
                (v >> 11, v & 0x7ff)
            };
            body[1..].chunks_exact(2).map(pair).collect()
        };
        Some(Self {
            kind,
            guard: v >> 5,
            sizes,
        })
    }
}

/// Numbers in a square, each at least as large as the smallest of those it stands for.
struct Tree {
    /// Width, height and nodes of each step: the value so far, and whether it is known.
    levels: Vec<(usize, Vec<(u32, bool)>)>,
}
impl Tree {
    fn new(mut wide: usize, mut high: usize) -> Self {
        let mut levels = Vec::new();
        loop {
            levels.push((wide, vec![(0, false); wide * high]));
            if wide * high <= 1 {
                break;
            }
            (wide, high) = (wide.div_ceil(2), high.div_ceil(2));
        }
        Self { levels }
    }
    /// Reads until the value is known or reaches `most`.
    fn read(&mut self, bits: &mut Bits<'_>, x: usize, y: usize, most: u32) -> Option<u32> {
        let mut low = 0;
        for (n, (wide, nodes)) in self.levels.iter_mut().enumerate().rev() {
            let node = nodes.get_mut((y >> n) * *wide + (x >> n))?;
            node.0 = node.0.max(low);
            while !node.1 && node.0 < most {
                if bits.take(1)? == 1 {
                    node.1 = true;
                } else {
                    node.0 += 1;
                }
            }
            low = node.0;
            if !node.1 {
                return None;
            }
        }
        Some(low)
    }
}

/// Bits after a byte of ones have one less in the next.
struct Bits<'a> {
    data: &'a [u8],
    at: usize,
    left: u32,
    byte: u8,
}
impl<'a> Bits<'a> {
    fn new(data: &'a [u8]) -> Self {
        Self {
            data,
            at: 0,
            left: 0,
            byte: 0,
        }
    }
    fn take(&mut self, count: u32) -> Option<u32> {
        let mut v = 0;
        for _ in 0..count {
            if self.left == 0 {
                let after = self.byte == 0xff;
                self.byte = *self.data.get(self.at)?;
                self.at += 1;
                self.left = if after { 7 } else { 8 };
            }
            self.left -= 1;
            v = v << 1 | u32::from(self.byte >> self.left & 1);
        }
        Some(v)
    }
    fn end(&mut self) -> usize {
        if self.byte == 0xff {
            self.at += 1;
        }
        self.at
    }
}

fn down(v: u32, by: u32) -> u32 {
    if by >= 32 {
        u32::from(v > 0)
    } else {
        v.div_ceil(1 << by)
    }
}

impl Tile {
    fn levels(c: &Component, rect: [u32; 4], blocks: &mut usize) -> Option<Vec<Level>> {
        let own = [
            rect[0].div_ceil(c.dx),
            rect[1].div_ceil(c.dy),
            rect[2].div_ceil(c.dx),
            rect[3].div_ceil(c.dy),
        ];
        let count = c.coding.levels;
        (0..=count)
            .map(|r| {
                let by = (count - r) as u32;
                let level = own.map(|v| down(v, by));
                let (pw, ph) = *c.coding.precincts.get(r)?;
                let empty = level[0] >= level[2] || level[1] >= level[3];
                let (px, py) = (level[0] >> pw, level[1] >> ph);
                let (wide, high) = if empty {
                    (0, 0)
                } else {
                    (down(level[2], pw) - px, down(level[3], ph) - py)
                };
                let places = (0..high)
                    .flat_map(|y| (0..wide).map(move |x| (x, y)))
                    .map(|(x, y)| {
                        let at = |n: u32, size: u32, d: u32, first: u32| {
                            let v = u64::from(n) << (size + by).min(40);
                            (v * u64::from(d)).max(first.into()).min(u32::MAX.into()) as u32
                        };
                        (at(px + x, pw, c.dx, rect[0]), at(py + y, ph, c.dy, rect[1]))
                    })
                    .collect::<Vec<_>>();
                let kinds = if r == 0 { 0..=0 } else { 1..=3 };
                let bands = kinds
                    .map(|kind| {
                        let deep = if r == 0 { by } else { by + 1 };
                        let half = |v: u32, odd: bool| {
                            if deep == 0 {
                                return v;
                            }
                            let off = if odd { 1u64 << (deep - 1).min(40) } else { 0 };
                            let v = u64::from(v).saturating_sub(off);
                            v.div_ceil(1 << deep.min(40)) as u32
                        };
                        let (right, under) = (kind & 1 == 1, kind & 2 == 2);
                        let band = [
                            half(own[0], right),
                            half(own[1], under),
                            half(own[2], right),
                            half(own[3], under),
                        ];
                        // Precincts are given on the level, and half as large in its bands.
                        let off = u32::from(r > 0);
                        let (bw, bh) = (pw.checked_sub(off)?, ph.checked_sub(off)?);
                        let size = (c.coding.block.0.min(bw), c.coding.block.1.min(bh));
                        let precincts = (0..high)
                            .flat_map(|y| (0..wide).map(move |x| (x, y)))
                            .map(|(x, y)| {
                                let cut = |n: u32, by: u32, low: u32, high: u32| {
                                    let at = u64::from(n) << by;
                                    at.clamp(low.into(), high.into()) as u32
                                };
                                let x0 = cut(px + x, bw, band[0], band[2]);
                                let x1 = cut(px + x + 1, bw, band[0], band[2]);
                                let y0 = cut(py + y, bh, band[1], band[3]);
                                let y1 = cut(py + y + 1, bh, band[1], band[3]);
                                if x0 >= x1 || y0 >= y1 {
                                    return Some(Precinct {
                                        wide: 0,
                                        first: Tree::new(0, 0),
                                        zeros: Tree::new(0, 0),
                                        blocks: Vec::new(),
                                    });
                                }
                                let (bx, by) = (x0 >> size.0, y0 >> size.1);
                                let wide = (down(x1, size.0) - bx) as usize;
                                let high = (down(y1, size.1) - by) as usize;
                                *blocks = blocks.checked_add(wide.checked_mul(high)?)?;
                                (*blocks <= MAX_BLOCKS).then_some(())?;
                                let one = |n: usize| {
                                    let (cx, cy) = (bx + (n % wide) as u32, by + (n / wide) as u32);
                                    let left = (cx << size.0).max(x0);
                                    let top = (cy << size.1).max(y0);
                                    Block {
                                        x: (left - band[0]) as usize,
                                        y: (top - band[1]) as usize,
                                        width: (((cx + 1) << size.0).min(x1) - left) as usize,
                                        height: (((cy + 1) << size.1).min(y1) - top) as usize,
                                        included: false,
                                        planes: 0,
                                        size: 3,
                                        passes: 0,
                                        pieces: Vec::new(),
                                    }
                                };
                                Some(Precinct {
                                    wide,
                                    first: Tree::new(wide, high),
                                    zeros: Tree::new(wide, high),
                                    blocks: (0..wide * high).map(one).collect(),
                                })
                            })
                            .collect::<Option<Vec<_>>>()?;
                        let number = if r == 0 { 0 } else { 3 * (r - 1) + kind };
                        let (exponent, part) = if c.steps.kind == 1 {
                            let (e, m) = *c.steps.sizes.first()?;
                            let up = if r == 0 { 0 } else { r as u32 - 1 };
                            (e.saturating_sub(up), m)
                        } else {
                            *c.steps.sizes.get(number)?
                        };
                        let gain = [0, 1, 1, 2][kind];
                        let step = if c.coding.exact {
                            1.
                        } else {
                            let power = (c.bits + gain) as i32 - exponent as i32;
                            2f32.powi(power) * (1. + part as f32 / 2048.)
                        };
                        Some(Band {
                            kind,
                            rect: band,
                            precincts,
                            planes: (c.steps.guard + exponent).saturating_sub(1),
                            step,
                        })
                    })
                    .collect::<Option<Vec<_>>>()?;
                Some(Level {
                    rect: level,
                    bands,
                    places,
                })
            })
            .collect()
    }

    /// Component, level, precinct and layer of each packet, in the order of the file.
    fn packets(&self, all: &[Vec<Level>]) -> Vec<[usize; 4]> {
        let whole = [0, 0, self.order.layers, 33, 1 << 14, self.order.kind];
        let changes = if self.changes.is_empty() {
            vec![whole]
        } else {
            self.changes.clone()
        };
        let mut out = Vec::new();
        let mut seen = std::collections::HashSet::new();
        for [r0, c0, l1, r1, c1, kind] in changes {
            let mut list: Vec<([u32; 5], [usize; 4])> = Vec::new();
            for (c, levels) in all.iter().enumerate() {
                if !(c0..c1.max(1)).contains(&(c as u32)) {
                    continue;
                }
                for (r, level) in levels.iter().enumerate() {
                    if !(r0..r1).contains(&(r as u32)) {
                        continue;
                    }
                    for (p, (x, y)) in level.places.iter().enumerate() {
                        for l in 0..l1.min(self.order.layers) {
                            let (c32, r32, p32) = (c as u32, r as u32, p as u32);
                            let key = match kind {
                                0 => [l, r32, c32, p32, 0],
                                1 => [r32, l, c32, p32, 0],
                                2 => [r32, *y, *x, c32, p32],
                                3 => [*y, *x, c32, r32, p32],
                                _ => [c32, *y, *x, r32, p32],
                            };
                            list.push((key, [c, r, p, l as usize]));
                        }
                    }
                }
            }
            // Layers follow each other where nothing else tells packets apart.
            list.sort_by_key(|(key, packet)| (*key, packet[3]));
            out.extend(list.into_iter().map(|p| p.1).filter(|p| seen.insert(*p)));
        }
        out
    }

    fn decode(&self, rect: [u32; 4]) -> Option<Vec<Vec<f32>>> {
        let mut blocks = 0;
        let mut all = self
            .components
            .iter()
            .map(|c| Self::levels(c, rect, &mut blocks))
            .collect::<Option<Vec<_>>>()?;
        let mut at = 0;
        for [c, r, p, l] in self.packets(&all) {
            let style = self.components[c].coding.style;
            // What is missing at the end only makes the picture less sharp.
            let Some(next) = self.packet(at, &mut all[c][r], p, l as u32, style) else {
                break;
            };
            at = next;
        }
        let mut planes: Vec<Vec<f32>> = self
            .components
            .iter()
            .zip(&all)
            .map(|(c, levels)| {
                let mut low: Vec<f32> = Vec::new();
                for level in levels {
                    let bands: Vec<Vec<f32>> = level.bands.iter().map(|b| band(c, b)).collect();
                    low = match bands.as_slice() {
                        [one] => one.clone(),
                        [a, b, d] => join(&low, a, b, d, level.rect, c.coding.exact),
                        _ => return Vec::new(),
                    };
                }
                low
            })
            .collect();
        if self.order.mix && planes.len() >= 3 {
            let exact = self.components[0].coding.exact;
            let [y, b, r, ..] = planes.as_mut_slice() else {
                return Some(planes);
            };
            for ((y, b), r) in y.iter_mut().zip(b).zip(r) {
                let (u, v, w) = (*y, *b, *r);
                if exact {
                    let green = u - ((v + w) / 4.).floor();
                    (*y, *b, *r) = (w + green, green, v + green);
                } else {
                    *y = u + 1.402 * w;
                    *b = u - 0.344_13 * v - 0.714_14 * w;
                    *r = u + 1.772 * v;
                }
            }
        }
        Some(planes)
    }

    fn packet(
        &self,
        at: usize,
        level: &mut Level,
        p: usize,
        layer: u32,
        style: u32,
    ) -> Option<usize> {
        let mut at = at;
        if self.order.marks.0 && word(&self.data, at, 2) == Some(0xff91) {
            at += 6;
        }
        let mut bits = Bits::new(self.data.get(at..).filter(|d| !d.is_empty())?);
        // Band, block, piece and length of what follows.
        let mut coming: Vec<(usize, usize, usize, usize)> = Vec::new();
        if bits.take(1)? == 1 {
            for (b, band) in level.bands.iter_mut().enumerate() {
                let precinct = band.precincts.get_mut(p)?;
                for n in 0..precinct.blocks.len() {
                    let (x, y) = (n % precinct.wide, n / precinct.wide);
                    let block = &mut precinct.blocks[n];
                    if block.included {
                        if bits.take(1)? == 0 {
                            continue;
                        }
                    } else {
                        if precinct.first.read(&mut bits, x, y, layer + 1).is_none() {
                            // Not yet, unless the data ended.
                            if bits.at >= bits.data.len() && bits.left == 0 {
                                return None;
                            }
                            continue;
                        }
                        block.included = true;
                        block.planes = precinct.zeros.read(&mut bits, x, y, 64)?;
                    }
                    let mut passes = 1;
                    if bits.take(1)? == 1 {
                        passes = 2;
                        if bits.take(1)? == 1 {
                            passes = 3 + bits.take(2)?;
                            if passes == 6 {
                                passes = 6 + bits.take(5)?;
                                if passes == 37 {
                                    passes = 37 + bits.take(7)?;
                                }
                            }
                        }
                    }
                    while bits.take(1)? == 1 {
                        block.size += 1;
                    }
                    // One length for each piece the coder ended.
                    let mut left = passes;
                    while left > 0 {
                        let now = block.passes;
                        let until = piece_end(now, style).saturating_sub(now);
                        let some = left.min(until.max(1));
                        let count = block.size + some.ilog2();
                        (count <= 32).then_some(())?;
                        let len = bits.take(count)? as usize;
                        // It goes on in the last piece unless that one is over.
                        let fresh = now == 0 || piece_end(now - 1, style) == now;
                        if fresh {
                            block.pieces.push((0, Vec::new()));
                        }
                        if let Some(piece) = block.pieces.last_mut() {
                            piece.0 += some;
                        }
                        coming.push((b, n, block.pieces.len() - 1, len));
                        block.passes += some;
                        left -= some;
                    }
                }
            }
        }
        at += bits.end();
        if self.order.marks.1 && word(&self.data, at, 2) == Some(0xff92) {
            at += 2;
        }
        for (b, n, piece, len) in coming {
            let part = self.data.get(at..).unwrap_or_default();
            let part = &part[..len.min(part.len())];
            let block = &mut level.bands[b].precincts[p].blocks[n];
            block.pieces[piece].1.extend_from_slice(part);
            at += len;
        }
        Some(at)
    }
}

/// The pass after the last one of the piece that `pass` is in.
fn piece_end(pass: u32, style: u32) -> u32 {
    if style & 4 != 0 {
        return pass + 1;
    }
    if style & 1 != 0 {
        // From the fifth plane on, two passes are plain bits and the third is not.
        return match pass {
            0..=9 => 10,
            n if (n - 10) % 3 == 2 => n + 1,
            n => n + 2 - (n - 10) % 3,
        };
    }
    u32::MAX
}

fn band(c: &Component, band: &Band) -> Vec<f32> {
    let wide = (band.rect[2].saturating_sub(band.rect[0])) as usize;
    let high = (band.rect[3].saturating_sub(band.rect[1])) as usize;
    let mut out = vec![0f32; wide * high];
    for block in band.precincts.iter().flat_map(|p| &p.blocks) {
        if block.passes == 0 {
            continue;
        }
        let total = band.planes + c.shift;
        let values = coefficients(block, total, band.kind, c.coding.style);
        let low = 1u32.checked_shl(c.shift).unwrap_or(u32::MAX);
        for y in 0..block.height {
            let to = (block.y + y) * wide + block.x;
            let from = y * block.width;
            for (to, (value, minus, half)) in out[to..to + block.width]
                .iter_mut()
                .zip(&values[from..from + block.width])
            {
                let (mut v, mut half) = (*value, *half);
                if c.shift > 0 && v >= low {
                    v >>= c.shift;
                    half /= low as f32;
                }
                let much = if v == 0 {
                    0.
                } else if c.coding.exact && half < 1. {
                    v as f32
                } else {
                    (v as f32 + half) * band.step
                };
                *to = if *minus { -much } else { much };
            }
        }
    }
    out
}

struct Coefficients {
    /// With a border of one around it.
    wide: usize,
    /// 1 known not to be zero, 2 below zero, 4 made finer once, 8 seen in this plane.
    flags: Vec<u8>,
    values: Vec<u32>,
    kind: usize,
    /// Whether the rows below a strip do not count.
    above: bool,
}
impl Coefficients {
    fn near(&self, at: usize, last: bool) -> (u32, u32, u32) {
        let f = |at: usize| u32::from(self.flags[at] & 1);
        let w = self.wide;
        let under = |at: usize| if last && self.above { 0 } else { f(at) };
        (
            f(at - 1) + f(at + 1),
            f(at - w) + under(at + w),
            f(at - w - 1) + f(at - w + 1) + under(at + w - 1) + under(at + w + 1),
        )
    }
    fn zero(&self, at: usize, last: bool) -> usize {
        let (h, v, d) = self.near(at, last);
        let (h, v) = if self.kind == 1 { (v, h) } else { (h, v) };
        if self.kind == 3 {
            return match (d, h + v) {
                (3.., _) => 8,
                (2, 1..) => 7,
                (2, 0) => 6,
                (1, 2..) => 5,
                (1, 1) => 4,
                (1, 0) => 3,
                (_, n) => n.min(2) as usize,
            };
        }
        match (h, v, d) {
            (2.., ..) => 8,
            (1, 1.., _) => 7,
            (1, 0, 1..) => 6,
            (1, 0, 0) => 5,
            (0, 2.., _) => 4,
            (0, 1, _) => 3,
            (0, 0, d) => d.min(2) as usize,
        }
    }
    fn sign(&self, at: usize, last: bool) -> (usize, u8) {
        let f = |at: usize| match self.flags[at] & 3 {
            1 => 1i32,
            3 => -1,
            _ => 0,
        };
        let under = if last && self.above {
            0
        } else {
            f(at + self.wide)
        };
        let h = (f(at - 1) + f(at + 1)).signum();
        let v = (f(at - self.wide) + under).signum();
        let turn = u8::from(h < 0 || (h == 0 && v < 0));
        let (h, v) = if turn == 1 { (-h, -v) } else { (h, v) };
        let context = match (h, v) {
            (1, 1) => 13,
            (1, 0) => 12,
            (1, _) => 11,
            (_, 1) => 10,
            _ => 9,
        };
        (context, turn)
    }
}

enum Coder<'a> {
    Known(Decoder<'a>),
    Plain(Bits<'a>),
}

/// The value of each coefficient, whether it is below zero, and half of what is not known.
fn coefficients(block: &Block, planes: u32, kind: usize, style: u32) -> Vec<(u32, bool, f32)> {
    let (w, h) = (block.width, block.height);
    let wide = w + 2;
    let mut c = Coefficients {
        wide,
        flags: vec![0; wide * (h + 2)],
        values: vec![0; w * h],
        kind,
        above: style & 8 != 0,
    };
    let fresh = || {
        let mut known = [(0u8, 0u8); 19];
        (known[0], known[17], known[18]) = ((4, 0), (3, 0), (46, 0));
        known
    };
    let mut known: [Known; 19] = fresh();
    let mut plane = planes as i32 - 1 - block.planes as i32;
    let mut lowest = plane;
    let mut pass = 0u32;
    // The first plane has only the last of its three passes.
    let mut step = 2;
    'all: for (passes, data) in &block.pieces {
        let raw = style & 1 != 0 && pass >= 10 && (pass - 10) % 3 != 2;
        let mut coder = if raw {
            Coder::Plain(Bits::new(data))
        } else {
            Coder::Known(Decoder::new(data))
        };
        for _ in 0..*passes {
            if !(0..31).contains(&plane) {
                break 'all;
            }
            lowest = plane;
            let one = 1u32 << plane;
            for top in (0..h).step_by(4) {
                let end = (top + 4).min(h);
                for x in 0..w {
                    let mut y = top;
                    if step == 2 && end - top == 4 {
                        // Four with nothing around them are probably still nothing.
                        let quiet = (top..end).all(|y| {
                            let at = (y + 1) * wide + x + 1;
                            c.flags[at] & 9 == 0 && c.zero(at, y + 1 == end) == 0
                        });
                        if let (true, Coder::Known(d)) = (quiet, &mut coder) {
                            if d.bit(&mut known[17]) == 0 {
                                continue;
                            }
                            let n = d.bit(&mut known[18]) << 1 | d.bit(&mut known[18]);
                            y = top + usize::from(n);
                            let at = (y + 1) * wide + x + 1;
                            let (context, turn) = c.sign(at, y + 1 == end);
                            let minus = d.bit(&mut known[context]) ^ turn;
                            c.flags[at] |= 1 | minus << 1;
                            c.values[y * w + x] = one;
                            y += 1;
                        }
                    }
                    for y in y..end {
                        let at = (y + 1) * wide + x + 1;
                        let last = y + 1 == top + 4;
                        let flags = c.flags[at];
                        if step == 1 {
                            if flags & 9 == 1 {
                                let bit = match &mut coder {
                                    Coder::Plain(bits) => bits.take(1).unwrap_or(0) as u8,
                                    Coder::Known(d) => {
                                        let context = if flags & 4 != 0 {
                                            16
                                        } else if c.near(at, last) == (0, 0, 0) {
                                            14
                                        } else {
                                            15
                                        };
                                        d.bit(&mut known[context])
                                    }
                                };
                                if bit == 1 {
                                    c.values[y * w + x] |= one;
                                }
                                c.flags[at] |= 4;
                            }
                            continue;
                        }
                        if flags & 1 != 0 || (step == 2 && flags & 8 != 0) {
                            continue;
                        }
                        let context = c.zero(at, last);
                        if step == 0 {
                            if context == 0 {
                                continue;
                            }
                            c.flags[at] |= 8;
                        }
                        let (new, minus) = match &mut coder {
                            Coder::Plain(bits) => {
                                let new = bits.take(1).unwrap_or(0) as u8;
                                (
                                    new,
                                    if new == 1 {
                                        bits.take(1).unwrap_or(0) as u8
                                    } else {
                                        0
                                    },
                                )
                            }
                            Coder::Known(d) => {
                                let new = d.bit(&mut known[context]);
                                let mut minus = 0;
                                if new == 1 {
                                    let (context, turn) = c.sign(at, last);
                                    minus = d.bit(&mut known[context]) ^ turn;
                                }
                                (new, minus)
                            }
                        };
                        if new == 1 {
                            c.flags[at] |= 1 | minus << 1;
                            c.values[y * w + x] = one;
                        }
                    }
                }
            }
            if step == 2 {
                if let (true, Coder::Known(d)) = (style & 32 != 0, &mut coder) {
                    for _ in 0..4 {
                        d.bit(&mut known[18]);
                    }
                }
                c.flags.iter_mut().for_each(|f| *f &= !8);
                plane -= 1;
                step = 0;
            } else {
                step += 1;
            }
            if style & 2 != 0 {
                known = fresh();
            }
            pass += 1;
        }
    }
    let half = if lowest > 0 {
        (1u32 << lowest) as f32 * 0.5
    } else {
        0.5
    };
    (0..w * h)
        .map(|n| {
            let at = (n / w + 1) * wide + n % w + 1;
            (c.values[n], c.flags[at] & 2 != 0, half)
        })
        .collect()
}

/// Puts four bands together into a picture twice as wide and high.
fn join(
    low: &[f32],
    right: &[f32],
    under: &[f32],
    both: &[f32],
    rect: [u32; 4],
    exact: bool,
) -> Vec<f32> {
    let [x0, y0, x1, y1] = rect;
    let (w, h) = (
        x1.saturating_sub(x0) as usize,
        y1.saturating_sub(y0) as usize,
    );
    let mut out = vec![0f32; w * h];
    if out.is_empty() {
        return out;
    }
    // The even places of the whole picture come from the low bands.
    let left = (x1.div_ceil(2) - x0.div_ceil(2)) as usize;
    let (odd_x, odd_y) = ((x0 % 2) as usize, (y0 % 2) as usize);
    for (y, row) in out.chunks_exact_mut(w).enumerate() {
        let (even, line) = ((y + odd_y) % 2 == 0, (y + odd_y) / 2);
        let line = if even { line - odd_y } else { line };
        let (a, b) = if even { (low, right) } else { (under, both) };
        for (x, v) in row.iter_mut().enumerate() {
            let column = (x + odd_x) / 2;
            *v = if (x + odd_x) % 2 == 0 {
                a.get(line * left + column - odd_x)
            } else {
                b.get(line * (w - left) + column)
            }
            .copied()
            .unwrap_or(0.);
        }
    }
    let mut line = Vec::new();
    for row in out.chunks_exact_mut(w) {
        lift(row, odd_x, exact, &mut line);
    }
    // Several columns at once, which is kinder to the memory.
    let mut column = vec![0f32; h];
    for x in 0..w {
        for (y, v) in column.iter_mut().enumerate() {
            *v = out[y * w + x];
        }
        lift(&mut column, odd_y, exact, &mut line);
        for (y, v) in column.iter().enumerate() {
            out[y * w + x] = *v;
        }
    }
    out
}

/// Undoes the filter of one line. `odd` is 1 when its first value belongs to the high band.
fn lift(v: &mut [f32], odd: usize, exact: bool, line: &mut Vec<f32>) {
    const EDGE: usize = 5;
    let len = v.len();
    if len == 1 {
        if odd == 1 {
            v[0] /= 2.;
        }
        return;
    }
    // Both ends go on as in a mirror.
    let turn = 2 * (len as isize - 1);
    line.clear();
    line.extend((0..len + 2 * EDGE).map(|n| {
        let at = (n as isize - EDGE as isize).rem_euclid(turn);
        v[at.min(turn - at) as usize]
    }));
    // `first` is the first place of the kind that this step changes.
    let mut step = |high: bool, inset: usize, f: &dyn Fn(f32, f32, f32) -> f32| {
        let first = inset + usize::from((inset + EDGE + odd) % 2 != usize::from(high));
        for n in (first..line.len() - inset).step_by(2) {
            line[n] = f(line[n], line[n - 1], line[n + 1]);
        }
    };
    if exact {
        step(false, 1, &|v, a, b| v - ((a + b + 2.) / 4.).floor());
        step(true, 2, &|v, a, b| v + ((a + b) / 2.).floor());
    } else {
        const K: f32 = 1.230_174_1;
        step(false, 1, &|v, _, _| v * K);
        step(true, 1, &|v, _, _| v / K);
        // The ends that were not scaled are never used by what is kept.
        step(false, 2, &|v, a, b| v - 0.443_506_85 * (a + b));
        step(true, 3, &|v, a, b| v - 0.882_911_1 * (a + b));
        step(false, 4, &|v, a, b| v + 0.052_980_12 * (a + b));
        step(true, 5, &|v, a, b| v + 1.586_134_3 * (a + b));
    }
    v.copy_from_slice(&line[EDGE..EDGE + len]);
}
