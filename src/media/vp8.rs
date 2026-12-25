//! Decodes VP8, the video of older WebM files and of what browsers record. No player of macOS
//! knows it. Written after RFC 6386.
//!
//! The bytes are untrusted: a file that contradicts itself gives a wrong picture or none, and the
//! memory it takes follows from the size of its pictures.
mod coder;
mod guess;
mod modes;
mod residue;
mod smooth;
mod tables;

use coder::Bools;
use modes::{Around, Move, Odds, Rules, SMALL, SPLIT, STILL, Square};
use smooth::Limits;
use std::rc::Rc;

/// The most pixels of a picture. 8K has half as many.
const MOST: usize = 1 << 26;

/// Brightness or one of the colors, in whole squares.
#[derive(Clone, Default)]
pub(crate) struct Plane {
    pub data: Vec<u8>,
    pub stride: usize,
}
impl Plane {
    fn new(width: usize, height: usize) -> Self {
        Self {
            data: vec![0; width * height],
            stride: width,
        }
    }
}

/// A picture: brightness, then blue and red with half the size each way.
#[derive(Clone, Default)]
pub(crate) struct Picture {
    pub size: (usize, usize),
    pub planes: [Plane; 3],
}

/// What each of up to four parts of a picture has of its own.
#[derive(Default)]
struct Segments {
    on: bool,
    /// The numbers stand for themselves and are not added to those of the picture.
    whole: bool,
    quality: [i32; 4],
    smooth: [i32; 4],
}

/// How far the numbers of a square are apart: for brightness, its firsts, and colors.
type Steps = [[i32; 2]; 3];

pub(crate) struct Decoder {
    size: (usize, usize),
    /// In squares of 16 pixels.
    squares: (usize, usize),
    /// With a row above and a column to the left that are always empty.
    map: Vec<Square>,
    odds: Odds,
    segments: Segments,
    /// How much smoother squares get by where they come from, and by their way.
    by_source: [i32; 4],
    by_way: [i32; 4],
    mirrored: [bool; 4],
    /// The picture before, the golden one and the alternate one.
    old: [Rc<Picture>; 3],
}

/// Numbers that say where the last square had something: four each for brightness above or to the
/// left, two for each color, one for the firsts.
type Filled = [u8; 9];

impl Decoder {
    pub fn new() -> Self {
        Self {
            size: (0, 0),
            squares: (0, 0),
            map: Vec::new(),
            odds: Odds::START,
            segments: Segments::default(),
            by_source: [0; 4],
            by_way: [0; 4],
            mirrored: [false; 4],
            old: Default::default(),
        }
    }

    /// Decodes one packet. `None` when it has no picture to show, which is so for one that only
    /// helps later ones and for a damaged one.
    pub fn decode(&mut self, packet: &[u8]) -> Option<Rc<Picture>> {
        let [a, b, c, rest @ ..] = packet else {
            return None;
        };
        let key = a & 1 == 0;
        let version = a >> 1 & 7;
        let shown = a >> 4 & 1 == 1;
        let head = usize::from(*a) >> 5 | usize::from(*b) << 3 | usize::from(*c) << 11;
        let mut rest = rest;
        if key {
            let [0x9d, 0x01, 0x2a, w, wide, h, high, more @ ..] = rest else {
                return None;
            };
            let size = |low: &u8, up: &u8| usize::from(*low) | usize::from(up & 0x3f) << 8;
            self.begin((size(w, wide), size(h, high)))?;
            rest = more;
        }
        if self.map.is_empty() {
            return None;
        }
        let (head, parts) = rest.split_at_checked(head)?;
        let mut bits = Bools::new(head);
        if key {
            // How colors are meant, and whether sums may leave the range. They never may here.
            bits.number(2);
        }
        let renewed = self.segments(&mut bits);
        let quick = bits.flag();
        let level = bits.number(6) as i32;
        let sharp = bits.number(3) as i32;
        let by_kind = bits.flag();
        if by_kind && bits.flag() {
            for v in self.by_source.iter_mut().chain(&mut self.by_way) {
                *v = bits.maybe(6).unwrap_or(*v);
            }
        }
        let count = 1 << bits.number(2);
        let steps = self.steps(&mut bits);
        // Which pictures the new one takes the place of.
        let (mut golden, mut alternate, mut copies) = (true, true, (0, 0));
        if !key {
            golden = bits.flag();
            alternate = bits.flag();
            copies.0 = if golden { 0 } else { bits.number(2) };
            copies.1 = if alternate { 0 } else { bits.number(2) };
            self.mirrored = [false, false, bits.flag(), bits.flag()];
        }
        let keep = (!bits.flag()).then(|| self.odds.clone());
        let last = key || bits.flag();
        let rules = self.rules(&mut bits, key, renewed);

        let mut new = self.empty();
        let mut parts = split(parts, count)?;
        let (cols, rows) = self.squares;
        let mut above = vec![Filled::default(); cols];
        let mut edges = vec![Limits::default(); cols * rows];
        let part = |square: &Square| usize::from(square.segment);
        for row in 0..rows {
            let mut left = Filled::default();
            for col in 0..cols {
                let at = (row + 1) * (cols + 1) + col + 1;
                let (before, own) = self.map.split_at_mut(at);
                let around = Around(
                    &before[at - cols - 1],
                    &before[at - 1],
                    &before[at - cols - 2],
                );
                modes::read(
                    &mut bits,
                    &rules,
                    &self.odds,
                    &around,
                    (col, row),
                    &mut own[0],
                );
                let square = &own[0];
                let mut waves = [[0; 16]; 24];
                let filled = coefficients(
                    &mut parts[row % count],
                    &self.odds.coefficients,
                    square,
                    &steps[part(square)],
                    (&mut above[col], &mut left),
                    &mut waves,
                );
                build(&mut new, &self.old, square, &waves, (col, row), version);
                let fine = filled || matches!(square.luma, SMALL | SPLIT);
                let mut own = level;
                if self.segments.on {
                    let of = self.segments.smooth[part(square)];
                    own = if self.segments.whole { of } else { own + of };
                    own = own.clamp(0, 63);
                }
                if by_kind {
                    own += self.by_source[usize::from(square.from)];
                    own += match square.luma {
                        SMALL => self.by_way[0],
                        STILL => self.by_way[1],
                        SPLIT => self.by_way[3],
                        _ if square.from > 0 => self.by_way[2],
                        _ => 0,
                    };
                    own = own.clamp(0, 63);
                }
                if level > 0 && own > 0 {
                    edges[row * cols + col] = limits(own, sharp, key, fine);
                }
            }
        }
        // Guesses use the pixels before this.
        for row in 0..rows {
            for col in 0..cols {
                let limits = &edges[row * cols + col];
                if limits.outer > 0 {
                    smooth_square(&mut new, limits, (col, row), quick);
                }
            }
        }

        if let Some(odds) = keep {
            self.odds = odds;
        }
        let new = Rc::new(new);
        match copies.1 {
            1 => self.old[2] = self.old[0].clone(),
            2 => self.old[2] = self.old[1].clone(),
            _ => {}
        }
        match copies.0 {
            1 => self.old[1] = self.old[0].clone(),
            2 => self.old[1] = self.old[2].clone(),
            _ => {}
        }
        for (to, on) in self.old.iter_mut().zip([last, golden, alternate]) {
            if on {
                *to = new.clone();
            }
        }
        shown.then_some(new)
    }

    fn empty(&self) -> Picture {
        Picture {
            size: self.size,
            planes: [16, 8, 8].map(|n| Plane::new(self.squares.0 * n, self.squares.1 * n)),
        }
    }

    /// Starts anew with a picture that needs no other.
    fn begin(&mut self, size: (usize, usize)) -> Option<()> {
        if size.0 == 0 || size.1 == 0 || size.0 * size.1 > MOST {
            return None;
        }
        if size != self.size {
            self.size = size;
            self.squares = (size.0.div_ceil(16), size.1.div_ceil(16));
            self.map = vec![Square::default(); (self.squares.0 + 1) * (self.squares.1 + 1)];
            // Whatever comes next finds pictures of the right size.
            let empty = Rc::new(self.empty());
            self.old = [empty.clone(), empty.clone(), empty];
        }
        self.odds = Odds::START;
        self.segments = Segments::default();
        (self.by_source, self.by_way) = ([0; 4], [0; 4]);
        self.mirrored = [false; 4];
        Some(())
    }

    /// The parts of the picture. Gives the odds when each square says anew which it is in.
    fn segments(&mut self, bits: &mut Bools<'_>) -> Option<[u8; 3]> {
        self.segments.on = bits.flag();
        if !self.segments.on {
            return None;
        }
        let map = bits.flag();
        if bits.flag() {
            self.segments.whole = bits.flag();
            self.segments.quality = std::array::from_fn(|_| bits.maybe(7).unwrap_or(0));
            self.segments.smooth = std::array::from_fn(|_| bits.maybe(6).unwrap_or(0));
        }
        map.then(|| {
            std::array::from_fn(|_| {
                if bits.flag() {
                    bits.number(8) as u8
                } else {
                    255
                }
            })
        })
    }

    fn steps(&self, bits: &mut Bools<'_>) -> [Steps; 4] {
        let base = bits.number(7) as i32;
        let [first, firsts_dc, firsts_ac, color_dc, color_ac]: [i32; 5] =
            std::array::from_fn(|_| bits.maybe(4).unwrap_or(0));
        std::array::from_fn(|i| {
            let own = self.segments.quality[i];
            let q = match (self.segments.on, self.segments.whole) {
                (true, true) => own,
                (true, false) => base + own,
                _ => base,
            };
            let of = |table: &[i32; 128], more: i32| {
                table[(q.clamp(0, 127) + more).clamp(0, 127) as usize]
            };
            [
                [of(&tables::DC, first), of(&tables::AC, 0)],
                [
                    of(&tables::DC, firsts_dc) * 2,
                    (of(&tables::AC, firsts_ac) * 155 / 100).max(8),
                ],
                [
                    of(&tables::DC, color_dc).min(132),
                    of(&tables::AC, color_ac),
                ],
            ]
        })
    }

    /// The rest of the head: new odds, and how squares are told.
    fn rules(&mut self, bits: &mut Bools<'_>, key: bool, segments: Option<[u8; 3]>) -> Rules {
        let new = self.odds.coefficients.as_flattened_mut().as_flattened_mut();
        let stay = tables::STAYS.as_flattened().as_flattened();
        for (odds, stay) in new.as_flattened_mut().iter_mut().zip(stay.as_flattened()) {
            if bits.get(*stay) {
                *odds = bits.number(8) as u8;
            }
        }
        let mut rules = Rules {
            key,
            segments,
            size: self.squares,
            mirrored: self.mirrored,
            bare: bits.flag().then(|| bits.number(8) as u8),
            ..Rules::default()
        };
        if key {
            return rules;
        }
        rules.inter = bits.number(8) as u8;
        rules.last = bits.number(8) as u8;
        rules.golden = bits.number(8) as u8;
        if bits.flag() {
            self.odds.luma = std::array::from_fn(|_| bits.number(8) as u8);
        }
        if bits.flag() {
            self.odds.chroma = std::array::from_fn(|_| bits.number(8) as u8);
        }
        let stay = tables::MOVES_STAY.as_flattened();
        for (odds, stay) in self.odds.moves.as_flattened_mut().iter_mut().zip(stay) {
            if bits.get(*stay) {
                *odds = (bits.number(7) as u8 * 2).max(1);
            }
        }
        rules
    }
}

/// The parts with the numbers of the squares, each for every `count`th row.
fn split(data: &[u8], count: usize) -> Option<Vec<Bools<'_>>> {
    let (sizes, mut rest) = data.split_at_checked(3 * (count - 1))?;
    let mut parts = Vec::with_capacity(count);
    for size in sizes.chunks_exact(3) {
        let size = usize::from(size[0]) | usize::from(size[1]) << 8 | usize::from(size[2]) << 16;
        let (part, more) = rest.split_at(size.min(rest.len()));
        parts.push(Bools::new(part));
        rest = more;
    }
    parts.push(Bools::new(rest));
    Some(parts)
}

/// Reads what is added to a square, and says whether that is anything.
fn coefficients(
    bits: &mut Bools<'_>,
    odds: &tables::Coefficients,
    square: &Square,
    steps: &Steps,
    (above, left): (&mut Filled, &mut Filled),
    out: &mut [[i16; 16]; 24],
) -> bool {
    let whole = !matches!(square.luma, SMALL | SPLIT);
    if square.bare {
        // The firsts of a square without any of its own stay as they were.
        let to = if whole { 9 } else { 8 };
        above[..to].fill(0);
        left[..to].fill(0);
        return false;
    }
    let mut any = false;
    let mut read = |kind: usize, first, steps, a: &mut u8, l: &mut u8, out: &mut [i16; 16]| {
        let end = residue::read(bits, &odds[kind], usize::from(*a + *l), first, steps, out);
        let filled = end > first;
        (*a, *l) = (filled.into(), filled.into());
        any |= filled;
    };
    let mut firsts = None;
    if whole {
        let mut own = [0; 16];
        read(1, 0, steps[1], &mut above[8], &mut left[8], &mut own);
        firsts = Some(residue::firsts(&own));
    }
    let (kind, first) = if whole { (0, 1) } else { (3, 0) };
    for (i, out) in out[..16].iter_mut().enumerate() {
        read(
            kind,
            first,
            steps[0],
            &mut above[i % 4],
            &mut left[i / 4],
            out,
        );
        if let Some(firsts) = &firsts {
            out[0] = firsts[i];
        }
    }
    for (i, out) in out[16..].iter_mut().enumerate() {
        let color = 4 + i / 4 * 2;
        let (a, l) = (&mut above[color + i % 2], &mut left[color + i % 4 / 2]);
        read(2, 0, steps[2], a, l, out);
    }
    any
}

/// Guesses a square and adds what the file says.
fn build(
    new: &mut Picture,
    old: &[Rc<Picture>; 3],
    square: &Square,
    waves: &[[i16; 16]; 24],
    (col, row): (usize, usize),
    version: u8,
) {
    let (x, y) = (col * 16, row * 16);
    let [luma, blue, red] = &mut new.planes;
    if square.luma == SMALL {
        // The pixels above and to the right are those of the row before for all four rows.
        let mut beyond = [127; 4];
        if row > 0 {
            let line = &luma.data[(y - 1) * luma.stride..][..luma.stride];
            beyond = match line.get(x + 16..x + 20) {
                Some(v) => [v[0], v[1], v[2], v[3]],
                None => [line[x + 15]; 4],
            };
        }
        for (i, waves) in waves[..16].iter().enumerate() {
            let (x, y) = (x + i % 4 * 4, y + i / 4 * 4);
            let mut near = beyond;
            if i % 4 < 3 && y > 0 {
                near.copy_from_slice(&luma.data[(y - 1) * luma.stride + x + 4..][..4]);
            }
            guess::small(luma, x, y, square.small[i], near);
            residue::add(waves, &mut luma.data, y * luma.stride + x, luma.stride);
        }
    } else if square.from == 0 {
        guess::whole::<16>(luma, x, y, square.luma);
    }
    if square.from == 0 {
        guess::whole::<8>(blue, x / 2, y / 2, square.chroma);
        guess::whole::<8>(red, x / 2, y / 2, square.chroma);
    } else {
        let from = &old[usize::from(square.from) - 1].planes;
        let soft = version != 0;
        // The colors of the last kind move by whole pixels only.
        let color = |x: i32, y: i32| {
            let mask = if version == 3 { !7 } else { !0 };
            Move {
                x: x & mask,
                y: y & mask,
            }
        };
        if square.luma == SPLIT {
            for (i, by) in square.moves.iter().enumerate() {
                let at = (x + i % 4 * 4, y + i / 4 * 4);
                guess::moved::<4>(luma, &from[0], at, *by, soft);
            }
            for i in 0..4 {
                let first = i % 2 * 2 + i / 2 * 8;
                let four = [0, 1, 4, 5].map(|more| square.moves[first + more]);
                let mean = |of: fn(&Move) -> i32| {
                    let sum: i32 = four.iter().map(of).sum();
                    (sum + if sum < 0 { -4 } else { 4 }) / 8
                };
                let by = color(mean(|m| m.x), mean(|m| m.y));
                let at = (x / 2 + i % 2 * 4, y / 2 + i / 2 * 4);
                guess::moved::<4>(blue, &from[1], at, by, soft);
                guess::moved::<4>(red, &from[2], at, by, soft);
            }
        } else {
            let by = square.moves[0];
            guess::moved::<16>(luma, &from[0], (x, y), by, soft);
            let half = |v: i32| (v + if v < 0 { -1 } else { 1 }) / 2;
            let by = color(half(by.x), half(by.y));
            guess::moved::<8>(blue, &from[1], (x / 2, y / 2), by, soft);
            guess::moved::<8>(red, &from[2], (x / 2, y / 2), by, soft);
        }
    }
    if square.luma != SMALL {
        for (i, waves) in waves[..16].iter().enumerate() {
            let at = (y + i / 4 * 4) * luma.stride + x + i % 4 * 4;
            residue::add(waves, &mut luma.data, at, luma.stride);
        }
    }
    for (plane, waves) in [(blue, &waves[16..20]), (red, &waves[20..])] {
        for (i, waves) in waves.iter().enumerate() {
            let at = (y / 2 + i / 2 * 4) * plane.stride + x / 2 + i % 2 * 4;
            residue::add(waves, &mut plane.data, at, plane.stride);
        }
    }
}

fn limits(level: i32, sharp: i32, key: bool, fine: bool) -> Limits {
    let mut inside = level;
    if sharp > 0 {
        inside = (inside >> if sharp > 4 { 2 } else { 1 }).min(9 - sharp);
    }
    let inside = inside.max(1);
    Limits {
        outer: (level + 2) * 2 + inside,
        inner: if fine { level * 2 + inside } else { 0 },
        inside,
        detail: match (key, level) {
            (false, 40..) => 3,
            (false, 20..) | (true, 40..) => 2,
            (_, 15..) => 1,
            _ => 0,
        },
    }
}

fn smooth_square(picture: &mut Picture, limits: &Limits, (col, row): (usize, usize), quick: bool) {
    for (i, plane) in picture.planes.iter_mut().enumerate() {
        let (size, inner) = if i == 0 {
            (16, &[4, 8, 12][..])
        } else {
            (8, &[4][..])
        };
        if quick && i > 0 {
            return;
        }
        let stride = plane.stride;
        let at = row * size * stride + col * size;
        let inner = if limits.inner > 0 { inner } else { &[] };
        // Across, then down.
        for (step, along, start) in [(1, stride, col), (stride, 1, row)] {
            let ways = (step, along);
            if start > 0 {
                if quick {
                    smooth::quick(&mut plane.data, at, ways, limits.outer);
                } else {
                    smooth::edge(&mut plane.data, at, ways, size, limits, true);
                }
            }
            for i in inner {
                let at = at + i * step;
                if quick {
                    smooth::quick(&mut plane.data, at, ways, limits.inner);
                } else {
                    smooth::edge(&mut plane.data, at, ways, size, limits, false);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests;
