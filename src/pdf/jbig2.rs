//! Black and white scans whose equal letters are stored once. Follows ITU-T T.88.
use super::fax;
use std::cell::Cell;
use std::collections::HashMap;
use std::sync::{Arc, OnceLock};

/// Pixels of one picture, and letters of one list.
const MAX_PIXELS: usize = 1 << 28;
const MAX_SYMBOLS: usize = 1 << 18;

thread_local! {
    /// Pixels the picture that is being read may still cost. A few bytes can ask for thousands of
    /// parts as large as the page, or for a letter four thousand million times.
    static LEFT: Cell<usize> = const { Cell::new(MAX_PIXELS) };
}
fn spend(pixels: usize) -> Option<()> {
    LEFT.set(LEFT.get().checked_sub(pixels)?);
    Some(())
}

/// Probability, what follows a likely and an unlikely bit, and whether the likely one turns.
const STATES: [(u16, u8, u8, bool); 47] = {
    const T: bool = true;
    const F: bool = false;
    [
        (0x5601, 1, 1, T),
        (0x3401, 2, 6, F),
        (0x1801, 3, 9, F),
        (0x0ac1, 4, 12, F),
        (0x0521, 5, 29, F),
        (0x0221, 38, 33, F),
        (0x5601, 7, 6, T),
        (0x5401, 8, 14, F),
        (0x4801, 9, 14, F),
        (0x3801, 10, 14, F),
        (0x3001, 11, 17, F),
        (0x2401, 12, 18, F),
        (0x1c01, 13, 20, F),
        (0x1601, 29, 21, F),
        (0x5601, 15, 14, T),
        (0x5401, 16, 14, F),
        (0x5101, 17, 15, F),
        (0x4801, 18, 16, F),
        (0x3801, 19, 17, F),
        (0x3401, 20, 18, F),
        (0x3001, 21, 19, F),
        (0x2801, 22, 19, F),
        (0x2401, 23, 20, F),
        (0x2201, 24, 21, F),
        (0x1c01, 25, 22, F),
        (0x1801, 26, 23, F),
        (0x1601, 27, 24, F),
        (0x1401, 28, 25, F),
        (0x1201, 29, 26, F),
        (0x1101, 30, 27, F),
        (0x0ac1, 31, 28, F),
        (0x09c1, 32, 29, F),
        (0x08a1, 33, 30, F),
        (0x0521, 34, 31, F),
        (0x0441, 35, 32, F),
        (0x02a1, 36, 33, F),
        (0x0221, 37, 34, F),
        (0x0141, 38, 35, F),
        (0x0111, 39, 36, F),
        (0x0085, 40, 37, F),
        (0x0049, 41, 38, F),
        (0x0025, 42, 39, F),
        (0x0015, 43, 40, F),
        (0x0009, 44, 41, F),
        (0x0005, 45, 42, F),
        (0x0001, 45, 43, F),
        (0x5601, 46, 46, F),
    ]
};

/// What is known about a bit from those before it: a state, and the likely value.
pub(super) type Known = (u8, u8);

/// The arithmetic decoder of JBIG2 and JPEG 2000.
pub(super) struct Decoder<'a> {
    data: &'a [u8],
    at: usize,
    c: u32,
    a: u32,
    left: u32,
}
impl<'a> Decoder<'a> {
    pub fn new(data: &'a [u8]) -> Self {
        let mut d = Self {
            data,
            at: 0,
            c: 0,
            a: 0x8000,
            left: 0,
        };
        d.c = d.byte(0) << 16;
        d.more();
        d.c <<= 7;
        d.left -= 7;
        d
    }
    fn byte(&self, n: usize) -> u32 {
        u32::from(self.data.get(self.at + n).copied().unwrap_or(0xff))
    }
    fn more(&mut self) {
        if self.byte(0) == 0xff {
            if self.byte(1) > 0x8f {
                self.c += 0xff00;
                self.left = 8;
            } else {
                self.at += 1;
                self.c += self.byte(0) << 9;
                self.left = 7;
            }
        } else {
            self.at += 1;
            self.c += self.byte(0) << 8;
            self.left = 8;
        }
    }
    #[inline]
    pub fn bit(&mut self, known: &mut Known) -> u8 {
        let (q, likely, unlikely, turn) = STATES[usize::from(known.0)];
        let q = u32::from(q);
        self.a -= q;
        let out;
        if self.c >> 16 < q {
            // The lower part, which is the likely one when it is larger.
            if self.a < q {
                out = known.1;
                known.0 = likely;
            } else {
                out = 1 - known.1;
                if turn {
                    known.1 = out;
                }
                known.0 = unlikely;
            }
            self.a = q;
        } else {
            self.c -= q << 16;
            if self.a & 0x8000 != 0 {
                return known.1;
            }
            if self.a < q {
                out = 1 - known.1;
                if turn {
                    known.1 = out;
                }
                known.0 = unlikely;
            } else {
                out = known.1;
                known.0 = likely;
            }
        }
        while self.a & 0x8000 == 0 {
            if self.left == 0 {
                self.more();
            }
            self.a <<= 1;
            self.c <<= 1;
            self.left -= 1;
        }
        out
    }
    /// A number, or `None` for the mark that ends a list.
    fn number(&mut self, known: &mut [Known]) -> Option<i32> {
        let mut before = 1usize;
        let mut take = |count: u32| {
            let mut v = 0u32;
            for _ in 0..count {
                let bit = self.bit(&mut known[before]);
                before = if before < 256 {
                    before << 1 | usize::from(bit)
                } else {
                    (before << 1 | usize::from(bit)) & 511 | 256
                };
                v = v << 1 | u32::from(bit);
            }
            v
        };
        let minus = take(1) == 1;
        let mut v = None;
        for (bits, first) in [(2, 0), (4, 4), (6, 20), (8, 84), (12, 340)] {
            if take(1) == 0 {
                v = Some(take(bits) + first);
                break;
            }
        }
        let v = v.unwrap_or_else(|| take(32).wrapping_add(4436)) as i32;
        match (minus, v) {
            (true, 0) => None,
            (true, v) => Some(v.wrapping_neg()),
            (false, v) => Some(v),
        }
    }
    fn letter(&mut self, known: &mut [Known], bits: u32) -> usize {
        let mut v = 1usize;
        for _ in 0..bits {
            v = v << 1 | usize::from(self.bit(&mut known[v]));
        }
        v - (1 << bits)
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
struct Bitmap {
    width: usize,
    height: usize,
    data: Vec<u8>,
}
impl Bitmap {
    fn new(width: usize, height: usize, fill: u8) -> Option<Self> {
        let size = width.checked_mul(height).filter(|s| *s <= MAX_PIXELS)?;
        spend(size)?;
        Some(Self {
            width,
            height,
            data: vec![fill; size],
        })
    }
    #[inline]
    fn get(&self, x: i32, y: i32) -> u8 {
        if x < 0 || y < 0 || x as usize >= self.width {
            return 0;
        }
        self.data
            .get(y as usize * self.width + x as usize)
            .copied()
            .unwrap_or(0)
    }
    fn part(&self, from: usize, width: usize) -> Option<Self> {
        let mut out = Self::new(width, self.height, 0)?;
        if width > 0 {
            for (to, row) in out
                .data
                .chunks_exact_mut(width)
                .zip(self.data.chunks_exact(self.width))
            {
                to.copy_from_slice(row.get(from..from + width)?);
            }
        }
        Some(out)
    }
    fn put(&mut self, other: &Self, x: i32, y: i32, how: u8) -> Option<()> {
        spend(other.data.len() + 16)?;
        for row in 0..other.height as i32 {
            let to = y.saturating_add(row);
            if to < 0 || to as usize >= self.height {
                continue;
            }
            for column in 0..other.width as i32 {
                let at = x.saturating_add(column);
                if at < 0 || at as usize >= self.width {
                    continue;
                }
                let v = other.data[row as usize * other.width + column as usize];
                let to = &mut self.data[to as usize * self.width + at as usize];
                *to = match how {
                    0 => *to | v,
                    1 => *to & v,
                    2 => *to ^ v,
                    3 => 1 - (*to ^ v),
                    _ => v,
                };
            }
        }
        Some(())
    }
}

struct Reader<'a> {
    data: &'a [u8],
    at: usize,
}
impl<'a> Reader<'a> {
    fn new(data: &'a [u8]) -> Self {
        Self { data, at: 0 }
    }
    fn whole(&mut self, bytes: usize) -> Option<u32> {
        let part = self.data.get(self.at..self.at + bytes)?;
        self.at += bytes;
        Some(part.iter().fold(0, |v, b| v << 8 | u32::from(*b)))
    }
    fn near(&mut self, pairs: usize) -> Option<Vec<(i32, i32)>> {
        let mut one = || Some(i32::from(self.whole(1)? as u8 as i8));
        (0..pairs).map(|_| Some((one()?, one()?))).collect()
    }
    fn rest(&self) -> &'a [u8] {
        self.data.get(self.at..).unwrap_or_default()
    }
}

/// Codes of different lengths, for files that do without the arithmetic.
#[derive(Clone, Debug)]
struct Codes(Vec<Code>);
#[derive(Clone, Debug)]
struct Code {
    len: u32,
    code: u32,
    kind: Kind,
    first: i32,
    bits: u32,
}
#[derive(Clone, Copy, Debug, PartialEq)]
enum Kind {
    Up,
    Down,
    End,
}
impl Codes {
    fn new(mut all: Vec<Code>) -> Self {
        let mut code = 0;
        let longest = all.iter().map(|c| c.len).max().unwrap_or(0);
        for len in 1..=longest {
            code <<= 1;
            for c in all.iter_mut().filter(|c| c.len == len) {
                c.code = code;
                code += 1;
            }
        }
        all.retain(|c| c.len > 0);
        all.sort_by_key(|c| c.len);
        Self(all)
    }
    /// First value, length of the code, and bits behind it. The last ones are the numbers below,
    /// those above, and the end mark, which have a length of 0 when they are missing.
    fn ready(lines: &[(i32, u32, u32)], down: (i32, u32), up: (i32, u32), end: u32) -> Self {
        let code = |first, len, bits, kind| Code {
            len,
            code: 0,
            kind,
            first,
            bits,
        };
        let mut all: Vec<Code> = lines
            .iter()
            .map(|l| code(l.0, l.1, l.2, Kind::Up))
            .collect();
        all.push(code(down.0, down.1, 32, Kind::Down));
        all.push(code(up.0, up.1, 32, Kind::Up));
        all.push(code(0, end, 0, Kind::End));
        Self::new(all)
    }
    fn own(data: &[u8]) -> Option<Self> {
        let mut r = Reader::new(data);
        let flags = r.whole(1)?;
        let (low, high) = (r.whole(4)? as i32, r.whole(4)? as i32);
        let (lens, sizes) = ((flags >> 1 & 7) + 1, (flags >> 4 & 7) + 1);
        let mut bits = Bits {
            data: r.rest(),
            at: 0,
        };
        let mut lines = Vec::new();
        let mut now = low;
        while now < high && lines.len() < 1 << 16 {
            let (len, size) = (bits.take(lens)?, bits.take(sizes)?);
            lines.push((now, len, size));
            now = now.checked_add(1i32.checked_shl(size)?)?;
        }
        let down = (low.wrapping_sub(1), bits.take(lens)?);
        let up = (high, bits.take(lens)?);
        let end = if flags & 1 != 0 { bits.take(lens)? } else { 0 };
        Some(Self::ready(&lines, down, up, end))
    }
}

type Line = &'static [(i32, u32, u32)];
/// The codes, those for everything below and above, and the one for the end.
type Ready = (Line, (i32, u32), (i32, u32), u32);
const READY: [Ready; 15] = [
    (
        &[(0, 1, 4), (16, 2, 8), (272, 3, 16)],
        (0, 0),
        (65808, 3),
        0,
    ),
    (
        &[(0, 1, 0), (1, 2, 0), (2, 3, 0), (3, 4, 3), (11, 5, 6)],
        (0, 0),
        (75, 6),
        6,
    ),
    (
        &[
            (-256, 8, 8),
            (0, 1, 0),
            (1, 2, 0),
            (2, 3, 0),
            (3, 4, 3),
            (11, 5, 6),
        ],
        (-257, 8),
        (75, 7),
        6,
    ),
    (
        &[(1, 1, 0), (2, 2, 0), (3, 3, 0), (4, 4, 3), (12, 5, 6)],
        (0, 0),
        (76, 5),
        0,
    ),
    (
        &[
            (-255, 7, 8),
            (1, 1, 0),
            (2, 2, 0),
            (3, 3, 0),
            (4, 4, 3),
            (12, 5, 6),
        ],
        (-256, 7),
        (76, 6),
        0,
    ),
    (
        &[
            (-2048, 5, 10),
            (-1024, 4, 9),
            (-512, 4, 8),
            (-256, 4, 7),
            (-128, 5, 6),
            (-64, 5, 5),
            (-32, 4, 5),
            (0, 2, 7),
            (128, 3, 7),
            (256, 3, 8),
            (512, 4, 9),
            (1024, 4, 10),
        ],
        (-2049, 6),
        (2048, 6),
        0,
    ),
    (
        &[
            (-1024, 4, 9),
            (-512, 3, 8),
            (-256, 4, 7),
            (-128, 5, 6),
            (-64, 5, 5),
            (-32, 4, 5),
            (0, 4, 5),
            (32, 5, 5),
            (64, 5, 6),
            (128, 4, 7),
            (256, 3, 8),
            (512, 3, 9),
            (1024, 3, 10),
        ],
        (-1025, 5),
        (2048, 5),
        0,
    ),
    (
        &[
            (-15, 8, 3),
            (-7, 9, 1),
            (-5, 8, 1),
            (-3, 9, 0),
            (-2, 7, 0),
            (-1, 4, 0),
            (0, 2, 1),
            (2, 5, 0),
            (3, 6, 0),
            (4, 3, 4),
            (20, 6, 1),
            (22, 4, 4),
            (38, 4, 5),
            (70, 5, 6),
            (134, 5, 7),
            (262, 6, 7),
            (390, 7, 8),
            (646, 6, 10),
        ],
        (-16, 9),
        (1670, 9),
        2,
    ),
    (
        &[
            (-31, 8, 4),
            (-15, 9, 2),
            (-11, 8, 2),
            (-7, 9, 1),
            (-5, 7, 1),
            (-3, 4, 1),
            (-1, 3, 1),
            (1, 3, 1),
            (3, 5, 1),
            (5, 6, 1),
            (7, 3, 5),
            (39, 6, 2),
            (43, 4, 5),
            (75, 4, 6),
            (139, 5, 7),
            (267, 5, 8),
            (523, 6, 8),
            (779, 7, 9),
            (1291, 6, 11),
        ],
        (-32, 9),
        (3339, 9),
        2,
    ),
    (
        &[
            (-21, 7, 4),
            (-5, 8, 0),
            (-4, 7, 0),
            (-3, 5, 0),
            (-2, 2, 2),
            (2, 5, 0),
            (3, 6, 0),
            (4, 7, 0),
            (5, 8, 0),
            (6, 2, 6),
            (70, 5, 5),
            (102, 6, 5),
            (134, 6, 6),
            (198, 6, 7),
            (326, 6, 8),
            (582, 6, 9),
            (1094, 6, 10),
            (2118, 7, 11),
        ],
        (-22, 8),
        (4166, 8),
        2,
    ),
    (
        &[
            (1, 1, 0),
            (2, 2, 1),
            (4, 4, 0),
            (5, 4, 1),
            (7, 5, 1),
            (9, 5, 2),
            (13, 6, 2),
            (17, 7, 2),
            (21, 7, 3),
            (29, 7, 4),
            (45, 7, 5),
            (77, 7, 6),
        ],
        (0, 0),
        (141, 7),
        0,
    ),
    (
        &[
            (1, 1, 0),
            (2, 2, 0),
            (3, 3, 1),
            (5, 5, 0),
            (6, 5, 1),
            (8, 6, 1),
            (10, 7, 0),
            (11, 7, 1),
            (13, 7, 2),
            (17, 7, 3),
            (25, 7, 4),
            (41, 8, 5),
        ],
        (0, 0),
        (73, 8),
        0,
    ),
    (
        &[
            (1, 1, 0),
            (2, 3, 0),
            (3, 4, 0),
            (4, 5, 0),
            (5, 4, 1),
            (7, 3, 3),
            (15, 6, 1),
            (17, 6, 2),
            (21, 6, 3),
            (29, 6, 4),
            (45, 6, 5),
            (77, 7, 6),
        ],
        (0, 0),
        (141, 7),
        0,
    ),
    (
        &[(-2, 3, 0), (-1, 3, 0), (0, 1, 0), (1, 3, 0), (2, 3, 0)],
        (0, 0),
        (0, 0),
        0,
    ),
    (
        &[
            (-24, 7, 4),
            (-8, 6, 2),
            (-4, 5, 1),
            (-2, 4, 0),
            (-1, 3, 0),
            (0, 1, 0),
            (1, 3, 0),
            (2, 4, 0),
            (3, 5, 1),
            (5, 6, 2),
            (9, 7, 4),
        ],
        (-25, 7),
        (25, 7),
        0,
    ),
];
fn ready(number: usize) -> Arc<Codes> {
    static ALL: OnceLock<Vec<Arc<Codes>>> = OnceLock::new();
    let all = ALL.get_or_init(|| {
        let one = |r: &(Line, (i32, u32), (i32, u32), u32)| Codes::ready(r.0, r.1, r.2, r.3);
        READY.iter().map(|r| Arc::new(one(r))).collect()
    });
    Arc::clone(&all[number - 1])
}

struct Bits<'a> {
    data: &'a [u8],
    at: usize,
}
impl Bits<'_> {
    fn take(&mut self, count: u32) -> Option<u32> {
        let mut v = 0u32;
        for _ in 0..count {
            let byte = self.data.get(self.at / 8)?;
            v = v << 1 | u32::from(byte >> (7 - self.at % 8) & 1);
            self.at += 1;
        }
        Some(v)
    }
    fn align(&mut self) {
        self.at = self.at.next_multiple_of(8);
    }
    /// `Some(None)` is the mark that ends a list.
    fn number(&mut self, codes: &Codes) -> Option<Option<i32>> {
        let (mut v, mut len) = (0, 0);
        for c in &codes.0 {
            while len < c.len {
                v = v << 1 | self.take(1)?;
                len += 1;
            }
            if c.code == v {
                let more = self.take(c.bits)? as i32;
                return Some(match c.kind {
                    Kind::Up => Some(c.first.wrapping_add(more)),
                    Kind::Down => Some(c.first.wrapping_sub(more)),
                    Kind::End => None,
                });
            }
        }
        None
    }
}

/// Everything the arithmetic decoder has learned in one part of the file.
struct Learned {
    pixels: Vec<Known>,
    better: Vec<Known>,
    /// For numbers of 14 kinds.
    numbers: Vec<Known>,
    letters: Vec<Known>,
}
#[derive(Clone, Copy)]
enum Of {
    Dh,
    Dw,
    Ex,
    Ai,
    Dt,
    Fs,
    Ds,
    It,
    Ri,
    Rdw,
    Rdh,
    Rdx,
    Rdy,
}
impl Learned {
    fn new(bits: u32) -> Self {
        Self {
            pixels: vec![(0, 0); 1 << 16],
            better: vec![(0, 0); 1 << 13],
            numbers: vec![(0, 0); 512 * 13],
            letters: vec![(0, 0); 2 << bits],
        }
    }
    fn number(&mut self, d: &mut Decoder<'_>, of: Of) -> Option<i32> {
        let from = of as usize * 512;
        d.number(&mut self.numbers[from..from + 512])
    }
}

/// Pixels around the next one, which say what it probably is. The first is the lowest bit.
fn neighbors(template: u32, own: &[(i32, i32)]) -> Vec<(i32, i32)> {
    let a = |n: usize| own.get(n).copied().unwrap_or((0, 0));
    match template {
        0 => vec![
            (-1, 0),
            (-2, 0),
            (-3, 0),
            (-4, 0),
            a(0),
            (2, -1),
            (1, -1),
            (0, -1),
            (-1, -1),
            (-2, -1),
            a(1),
            a(2),
            (1, -2),
            (0, -2),
            (-1, -2),
            a(3),
        ],
        1 => vec![
            (-1, 0),
            (-2, 0),
            (-3, 0),
            a(0),
            (2, -1),
            (1, -1),
            (0, -1),
            (-1, -1),
            (-2, -1),
            (2, -2),
            (1, -2),
            (0, -2),
            (-1, -2),
        ],
        2 => vec![
            (-1, 0),
            (-2, 0),
            a(0),
            (1, -1),
            (0, -1),
            (-1, -1),
            (-2, -1),
            (1, -2),
            (0, -2),
            (-1, -2),
        ],
        _ => vec![
            (-1, 0),
            (-2, 0),
            (-3, 0),
            (-4, 0),
            a(0),
            (1, -1),
            (0, -1),
            (-1, -1),
            (-2, -1),
            (-3, -1),
        ],
    }
}

struct Plain<'a> {
    width: usize,
    height: usize,
    template: u32,
    /// Whether a bit says that a line is the one above again.
    same: bool,
    own: &'a [(i32, i32)],
    skip: Option<&'a Bitmap>,
}
fn plain(d: &mut Decoder<'_>, known: &mut [Known], p: &Plain<'_>) -> Option<Bitmap> {
    let mut out = Bitmap::new(p.width, p.height, 0)?;
    let near = neighbors(p.template, p.own);
    let mut same = false;
    for y in 0..p.height {
        if p.same {
            let at = [0x9b25, 0x0795, 0x00e5, 0x0195][p.template.min(3) as usize];
            same ^= d.bit(&mut known[at]) == 1;
            if same {
                if y > 0 {
                    out.data
                        .copy_within((y - 1) * p.width..y * p.width, y * p.width);
                }
                continue;
            }
        }
        for x in 0..p.width {
            let (px, py) = (x as i32, y as i32);
            if p.skip.is_some_and(|s| s.get(px, py) == 1) {
                continue;
            }
            let mut at = 0;
            for (n, (dx, dy)) in near.iter().enumerate() {
                at |= usize::from(out.get(px + dx, py + dy)) << n;
            }
            out.data[y * p.width + x] = d.bit(&mut known[at]);
        }
    }
    Some(out)
}

struct Better<'a> {
    width: usize,
    height: usize,
    template: u32,
    like: &'a Bitmap,
    dx: i32,
    dy: i32,
    same: bool,
    own: &'a [(i32, i32)],
}
/// A picture as the difference to one that is almost the same.
fn better(d: &mut Decoder<'_>, known: &mut [Known], p: &Better<'_>) -> Option<Bitmap> {
    let mut out = Bitmap::new(p.width, p.height, 0)?;
    let a = |n: usize| p.own.get(n).copied().unwrap_or((-1, -1));
    let (here, there): (Vec<_>, Vec<_>) = if p.template == 0 {
        (
            vec![(-1, 0), (1, -1), (0, -1), a(0)],
            vec![
                (1, 1),
                (0, 1),
                (-1, 1),
                (1, 0),
                (0, 0),
                (-1, 0),
                (1, -1),
                (0, -1),
                a(1),
            ],
        )
    } else {
        (
            vec![(-1, 0), (1, -1), (0, -1), (-1, -1)],
            vec![(1, 1), (0, 1), (1, 0), (0, 0), (-1, 0), (0, -1)],
        )
    };
    let mut same = false;
    for y in 0..p.height as i32 {
        if p.same {
            let at = if p.template == 0 { 0x100 } else { 0x80 };
            same ^= d.bit(&mut known[at]) == 1;
        }
        for x in 0..p.width as i32 {
            let like = |dx: i32, dy: i32| p.like.get(x - p.dx + dx, y - p.dy + dy);
            let to = y as usize * p.width + x as usize;
            if same {
                let v = like(0, 0);
                if (-1..=1).all(|dy| (-1..=1).all(|dx| like(dx, dy) == v)) {
                    out.data[to] = v;
                    continue;
                }
            }
            let mut at = 0;
            for (n, (dx, dy)) in here.iter().enumerate() {
                at |= usize::from(out.get(x + dx, y + dy)) << n;
            }
            for (n, (dx, dy)) in there.iter().enumerate() {
                at |= usize::from(like(*dx, *dy)) << (n + 4);
            }
            out.data[to] = d.bit(&mut known[at]);
        }
    }
    Some(out)
}

struct Text<'a> {
    width: usize,
    height: usize,
    count: u32,
    strips: i32,
    corner: u32,
    turned: bool,
    how: u8,
    fill: u8,
    offset: i32,
    refine: bool,
    template: u32,
    own: &'a [(i32, i32)],
    bits: u32,
    symbols: &'a [Arc<Bitmap>],
    codes: Option<TextCodes>,
}
struct TextCodes {
    /// First place, next place, line, then the four of a changed letter and its size.
    all: [Arc<Codes>; 8],
    letters: Codes,
}
enum From<'a, 'b> {
    Learned(&'a mut Decoder<'b>, &'a mut Learned),
    Codes(&'a mut Bits<'b>),
}

fn text(from: &mut From<'_, '_>, p: &Text<'_>) -> Option<Bitmap> {
    let mut out = Bitmap::new(p.width, p.height, p.fill)?;
    let codes = p.codes.as_ref();
    let number = |from: &mut From<'_, '_>, of: Of, code: usize| -> Option<Option<i32>> {
        match from {
            From::Learned(d, l) => Some(l.number(d, of)),
            From::Codes(bits) => bits.number(&codes?.all[code]),
        }
    };
    let mut line = -number(from, Of::Dt, 2)??.checked_mul(p.strips)?;
    let mut first = 0i32;
    let mut done = 0;
    while done < p.count {
        line = line.checked_add(number(from, Of::Dt, 2)??.checked_mul(p.strips)?)?;
        first = first.checked_add(number(from, Of::Fs, 0)??)?;
        let mut at = first;
        let mut start = true;
        loop {
            if !std::mem::take(&mut start) {
                let Some(step) = number(from, Of::Ds, 1)? else {
                    break;
                };
                at = at.checked_add(step)?.checked_add(p.offset)?;
            }
            let fine = match (p.strips, &mut *from) {
                (1, _) => 0,
                (_, From::Learned(d, l)) => l.number(d, Of::It)?,
                (n, From::Codes(bits)) => bits.take(n.trailing_zeros())? as i32,
            };
            let across = line.checked_add(fine)?;
            let id = match &mut *from {
                From::Learned(d, l) => d.letter(&mut l.letters, p.bits),
                From::Codes(bits) => bits.number(&codes?.letters)?? as usize,
            };
            let own = p.symbols.get(id)?;
            let changed = p.refine
                && match &mut *from {
                    From::Learned(d, l) => l.number(d, Of::Ri)? != 0,
                    From::Codes(bits) => bits.take(1)? != 0,
                };
            let symbol = if changed {
                let w = number(from, Of::Rdw, 3)??;
                let h = number(from, Of::Rdh, 4)??;
                let x = number(from, Of::Rdx, 5)??;
                let y = number(from, Of::Rdy, 6)??;
                let part = Better {
                    width: usize::try_from((own.width as i32).checked_add(w)?).ok()?,
                    height: usize::try_from((own.height as i32).checked_add(h)?).ok()?,
                    template: p.template,
                    like: own,
                    dx: (w >> 1).checked_add(x)?,
                    dy: (h >> 1).checked_add(y)?,
                    same: false,
                    own: p.own,
                };
                Arc::new(match &mut *from {
                    From::Learned(d, l) => better(d, &mut l.better, &part)?,
                    From::Codes(bits) => {
                        let size = bits.number(&codes?.all[7])?? as usize;
                        bits.align();
                        let start = bits.at / 8;
                        let data = bits.data.get(start..start.checked_add(size)?)?;
                        bits.at += size * 8;
                        better(&mut Decoder::new(data), &mut vec![(0, 0); 1 << 13], &part)?
                    }
                })
            } else {
                Arc::clone(own)
            };
            let (w, h) = (symbol.width as i32, symbol.height as i32);
            // 0 bottom left, 1 top left, 2 bottom right, 3 top right.
            let right = p.corner >= 2;
            let bottom = p.corner % 2 == 0;
            if !p.turned && right {
                at = at.saturating_add(w - 1);
            } else if p.turned && bottom {
                at = at.saturating_add(h - 1);
            }
            let (x, y) = if p.turned { (across, at) } else { (at, across) };
            let x = if right { x.saturating_sub(w - 1) } else { x };
            let y = if bottom { y.saturating_sub(h - 1) } else { y };
            out.put(&symbol, x, y, p.how)?;
            if !p.turned && !right {
                at = at.saturating_add(w - 1);
            } else if p.turned && !bottom {
                at = at.saturating_add(h - 1);
            }
            done += 1;
            if done > p.count {
                return Some(out);
            }
        }
    }
    Some(out)
}

fn bits_for(count: usize) -> u32 {
    count.max(1).next_power_of_two().trailing_zeros()
}

struct Segment<'a> {
    number: u32,
    kind: u8,
    refers: Vec<u32>,
    data: &'a [u8],
}
fn segments(data: &[u8]) -> Vec<Segment<'_>> {
    let mut r = Reader::new(data);
    let mut out = Vec::new();
    let mut one = || {
        let number = r.whole(4)?;
        let flags = r.whole(1)?;
        let mut count = r.whole(1)? >> 5;
        if count == 7 {
            r.at -= 1;
            count = r.whole(4)? & 0x1fff_ffff;
            r.at += (count as usize + 8) / 8;
        }
        let size = match number {
            0..=256 => 1,
            257..=65536 => 2,
            _ => 4,
        };
        if count as usize > data.len() {
            return None;
        }
        let refers = (0..count).map(|_| r.whole(size)).collect::<Option<_>>()?;
        r.whole(if flags & 64 != 0 { 4 } else { 1 })?;
        let len = r.whole(4)?;
        // Nobody knew how long it would become. It is the last one then.
        let len = if len == u32::MAX {
            r.rest().len()
        } else {
            (len as usize).min(r.rest().len())
        };
        let part = &r.rest()[..len];
        r.at += len;
        Some(Segment {
            number,
            kind: (flags & 63) as u8,
            refers,
            data: part,
        })
    };
    while let Some(segment) = one() {
        out.push(segment);
    }
    out
}

#[derive(Default)]
struct Page {
    out: Bitmap,
    symbols: HashMap<u32, Vec<Arc<Bitmap>>>,
    learned: HashMap<u32, (Vec<Known>, Vec<Known>)>,
    patterns: HashMap<u32, Vec<Bitmap>>,
    codes: HashMap<u32, Arc<Codes>>,
    parts: HashMap<u32, Bitmap>,
}

/// A byte for each pixel, 1 for black.
pub(super) fn decode(shared: &[u8], data: &[u8], width: usize, height: usize) -> Option<Vec<u8>> {
    // A full page is read, mixed and sometimes refined once. Eight times as much is plenty.
    let page = width.saturating_mul(height).saturating_mul(8);
    LEFT.set(page.clamp(1 << 24, 1 << 30));
    let mut page = Page {
        out: Bitmap::new(width, height, 0)?,
        ..Page::default()
    };
    for segment in segments(shared).iter().chain(&segments(data)) {
        // One broken part leaves the others as they are.
        let _ = page.segment(segment);
    }
    Some(page.out.data)
}

struct Region {
    width: usize,
    height: usize,
    x: i32,
    y: i32,
    how: u8,
}
impl Region {
    fn read(r: &mut Reader<'_>) -> Option<Self> {
        Some(Self {
            width: r.whole(4)? as usize,
            height: r.whole(4)? as usize,
            x: r.whole(4)? as i32,
            y: r.whole(4)? as i32,
            how: (r.whole(1)? & 7) as u8,
        })
    }
}

impl Page {
    fn segment(&mut self, s: &Segment<'_>) -> Option<()> {
        let mut r = Reader::new(s.data);
        match s.kind {
            0 => self.dictionary(s, &mut r)?,
            16 => self.pattern_list(s, &mut r)?,
            48 => {
                r.at = 16;
                let flags = r.whole(1)?;
                self.out.data.fill((flags >> 2 & 1) as u8);
            }
            53 => {
                self.codes.insert(s.number, Arc::new(Codes::own(s.data)?));
            }
            4 | 6 | 7 | 20 | 22 | 23 | 36 | 38 | 39 | 40 | 42 | 43 => {
                let region = Region::read(&mut r)?;
                let part = match s.kind {
                    4..=7 => self.text_region(s, &mut r, &region)?,
                    20..=23 => self.halftone(s, &mut r, &region)?,
                    36..=39 => {
                        let flags = r.whole(1)?;
                        self.generic(&mut r, &region, flags)?
                    }
                    _ => self.refinement(s, &mut r, &region)?,
                };
                // Those with the lowest number are only there for others.
                if matches!(s.kind, 4 | 20 | 36 | 40) {
                    self.parts.insert(s.number, part);
                } else {
                    self.out.put(&part, region.x, region.y, region.how)?;
                }
            }
            _ => {}
        }
        Some(())
    }
    fn generic(&self, r: &mut Reader<'_>, region: &Region, flags: u32) -> Option<Bitmap> {
        if flags & 1 != 0 {
            return Some(mmr(r.rest(), region.width, region.height)?.0);
        }
        let template = flags >> 1 & 3;
        let own = r.near(if template == 0 { 4 } else { 1 })?;
        let part = Plain {
            width: region.width,
            height: region.height,
            template,
            same: flags & 8 != 0,
            own: &own,
            skip: None,
        };
        plain(
            &mut Decoder::new(r.rest()),
            &mut vec![(0, 0); 1 << 16],
            &part,
        )
    }
    fn refinement(&self, s: &Segment<'_>, r: &mut Reader<'_>, region: &Region) -> Option<Bitmap> {
        let flags = r.whole(1)?;
        let own = r.near(if flags & 1 == 0 { 2 } else { 0 })?;
        let other = s.refers.iter().find_map(|n| self.parts.get(n));
        let (like, dx, dy) = match other {
            Some(like) => (like, 0, 0),
            None => (&self.out, -region.x, -region.y),
        };
        let part = Better {
            width: region.width,
            height: region.height,
            template: flags & 1,
            like,
            dx,
            dy,
            same: flags & 2 != 0,
            own: &own,
        };
        better(
            &mut Decoder::new(r.rest()),
            &mut vec![(0, 0); 1 << 13],
            &part,
        )
    }
    fn letters(&self, s: &Segment<'_>) -> Vec<Arc<Bitmap>> {
        let lists = s.refers.iter().filter_map(|n| self.symbols.get(n));
        lists.flatten().cloned().collect()
    }
    /// The tables a part names: a ready one, or the next of those it brings along.
    fn chosen<'a>(
        &'a self,
        s: &'a Segment<'_>,
    ) -> impl FnMut(u32, &[usize]) -> Option<Arc<Codes>> + 'a {
        let mut own = s.refers.iter().filter_map(|n| self.codes.get(n));
        move |choice, list| match list.get(choice as usize) {
            Some(number) => Some(ready(*number)),
            None => own.next().cloned(),
        }
    }
    fn text_region(&self, s: &Segment<'_>, r: &mut Reader<'_>, region: &Region) -> Option<Bitmap> {
        let flags = r.whole(2)?;
        let coded = flags & 1 != 0;
        let refine = flags & 2 != 0;
        let which = if coded { r.whole(2)? } else { 0 };
        let template = flags >> 15 & 1;
        let own = r.near(if refine && template == 0 { 2 } else { 0 })?;
        let count = r.whole(4)?;
        let symbols = self.letters(s);
        let bits = bits_for(symbols.len());
        let mut coming = Bits {
            data: r.rest(),
            at: 0,
        };
        let codes = if coded {
            let mut choose = self.chosen(s);
            let all = [
                choose(which & 3, &[6, 7])?,
                choose(which >> 2 & 3, &[8, 9, 10])?,
                choose(which >> 4 & 3, &[11, 12, 13])?,
                choose(which >> 6 & 3, &[14, 15])?,
                choose(which >> 8 & 3, &[14, 15])?,
                choose(which >> 10 & 3, &[14, 15])?,
                choose(which >> 12 & 3, &[14, 15])?,
                choose(which >> 14 & 1, &[1])?,
            ];
            Some(TextCodes {
                all,
                letters: letter_codes(&mut coming, symbols.len())?,
            })
        } else {
            None
        };
        let offset = (flags >> 10 & 31) as i32;
        let part = Text {
            width: region.width,
            height: region.height,
            count,
            strips: 1 << (flags >> 2 & 3),
            corner: flags >> 4 & 3,
            turned: flags & 64 != 0,
            how: (flags >> 7 & 3) as u8,
            fill: (flags >> 9 & 1) as u8,
            offset: if offset > 15 { offset - 32 } else { offset },
            refine,
            template,
            own: &own,
            bits,
            symbols: &symbols,
            codes,
        };
        if coded {
            text(&mut From::Codes(&mut coming), &part)
        } else {
            let mut d = Decoder::new(r.rest());
            text(&mut From::Learned(&mut d, &mut Learned::new(bits)), &part)
        }
    }

    fn dictionary(&mut self, s: &Segment<'_>, r: &mut Reader<'_>) -> Option<()> {
        let flags = r.whole(2)?;
        let (coded, refine) = (flags & 1 != 0, flags & 2 != 0);
        let (template, fine) = (flags >> 10 & 3, flags >> 12 & 1);
        let own = r.near(match (coded, template) {
            (true, _) => 0,
            (false, 0) => 4,
            _ => 1,
        })?;
        let own_fine = r.near(if refine && fine == 0 { 2 } else { 0 })?;
        let (shown, fresh) = (r.whole(4)? as usize, r.whole(4)? as usize);
        let mut all = self.letters(s);
        let total = all.len().checked_add(fresh)?;
        if total > MAX_SYMBOLS {
            return None;
        }
        let old = all.len();
        let bits = bits_for(total);
        let mut learned = Learned::new(bits);
        if flags & 256 != 0 {
            let before = s.refers.iter().rev().find_map(|n| self.learned.get(n));
            if let Some((pixels, better)) = before {
                learned.pixels.clone_from(pixels);
                learned.better.clone_from(better);
            }
        }
        let mut choose = self.chosen(s);
        let tables = if coded {
            Some([
                choose(flags >> 2 & 3, &[4, 5])?,
                choose(flags >> 4 & 3, &[2, 3])?,
                choose(flags >> 6 & 1, &[1])?,
                choose(flags >> 7 & 1, &[1])?,
            ])
        } else {
            None
        };
        let mut d = Decoder::new(r.rest());
        let mut coming = Bits {
            data: r.rest(),
            at: 0,
        };
        let number = |d: &mut Decoder<'_>,
                      learned: &mut Learned,
                      coming: &mut Bits<'_>,
                      of: Of,
                      table: usize|
         -> Option<Option<i32>> {
            match &tables {
                Some(tables) => coming.number(&tables[table]),
                None => Some(learned.number(d, of)),
            }
        };
        let mut height = 0i32;
        while all.len() < total {
            height = height.checked_add(number(&mut d, &mut learned, &mut coming, Of::Dh, 0)??)?;
            let high = usize::try_from(height).ok()?;
            let (mut width, mut widths) = (0i32, Vec::new());
            while let Some(step) = number(&mut d, &mut learned, &mut coming, Of::Dw, 1)? {
                if all.len() + widths.len() >= total {
                    return None;
                }
                width = width.checked_add(step)?;
                let wide = usize::try_from(width).ok()?;
                if coded && !refine {
                    widths.push(wide);
                    continue;
                }
                let symbol = if !refine {
                    let part = Plain {
                        width: wide,
                        height: high,
                        template,
                        same: false,
                        own: &own,
                        skip: None,
                    };
                    plain(&mut d, &mut learned.pixels, &part)?
                } else {
                    let count = number(&mut d, &mut learned, &mut coming, Of::Ai, 3)??;
                    let mut part = Text {
                        width: wide,
                        height: high,
                        count: u32::try_from(count).ok()?,
                        strips: 1,
                        corner: 1,
                        turned: false,
                        how: 0,
                        fill: 0,
                        offset: 0,
                        refine: true,
                        template: fine,
                        own: &own_fine,
                        bits,
                        symbols: &all,
                        codes: None,
                    };
                    if count == 1 {
                        // One letter that is almost another needs no place of its own.
                        let (id, x, y) = if coded {
                            let id = coming.take(bits)? as usize;
                            let x = coming.number(&ready(15))??;
                            let y = coming.number(&ready(15))??;
                            (id, x, y)
                        } else {
                            let id = d.letter(&mut learned.letters, bits);
                            let x = learned.number(&mut d, Of::Rdx)?;
                            (id, x, learned.number(&mut d, Of::Rdy)?)
                        };
                        let part = Better {
                            width: wide,
                            height: high,
                            template: fine,
                            like: all.get(id)?,
                            dx: x,
                            dy: y,
                            same: false,
                            own: &own_fine,
                        };
                        if coded {
                            let size = coming.number(&ready(1))?? as usize;
                            coming.align();
                            let start = coming.at / 8;
                            let data = coming.data.get(start..start.checked_add(size)?)?;
                            coming.at += size * 8;
                            better(&mut Decoder::new(data), &mut learned.better, &part)?
                        } else {
                            better(&mut d, &mut learned.better, &part)?
                        }
                    } else if coded {
                        let even = (0..total)
                            .map(|n| Code {
                                len: bits.max(1),
                                code: 0,
                                kind: Kind::Up,
                                first: n as i32,
                                bits: 0,
                            })
                            .collect();
                        part.codes = Some(TextCodes {
                            all: [6, 8, 11, 15, 15, 15, 15, 1].map(ready),
                            letters: Codes::new(even),
                        });
                        text(&mut From::Codes(&mut coming), &part)?
                    } else {
                        text(&mut From::Learned(&mut d, &mut learned), &part)?
                    }
                };
                all.push(Arc::new(symbol));
            }
            if coded && !refine {
                // All letters of one height stand in one picture.
                let size = coming.number(&tables.as_ref()?[2])?? as usize;
                coming.align();
                let start = coming.at / 8;
                let wide: usize = widths.iter().sum();
                let (picture, used) = if size == 0 {
                    let row = wide.div_ceil(8);
                    let data = coming.data.get(start..)?;
                    let mut picture = Bitmap::new(wide, high, 0)?;
                    for y in 0..high {
                        for x in 0..wide {
                            let byte = data.get(y * row + x / 8)?;
                            picture.data[y * wide + x] = byte >> (7 - x % 8) & 1;
                        }
                    }
                    (picture, row * high)
                } else {
                    let data = coming.data.get(start..start.checked_add(size)?)?;
                    (mmr(data, wide, high)?.0, size)
                };
                coming.at += used * 8;
                let mut from = 0;
                for width in widths {
                    all.push(Arc::new(picture.part(from, width)?));
                    from += width;
                }
            }
        }
        // Runs of letters that are for others, and of those that are not, in turn.
        let mut out = Vec::with_capacity(shown.min(total));
        let (mut at, mut show) = (0, false);
        while at < total {
            let run = match &tables {
                Some(_) => coming.number(&ready(1))??,
                None => learned.number(&mut d, Of::Ex)?,
            };
            let end = at.checked_add(usize::try_from(run).ok()?)?.min(total);
            if show {
                out.extend(all[at..end].iter().cloned());
            }
            if run == 0 && at > 0 && out.is_empty() && old == 0 {
                return None;
            }
            (at, show) = (end, !show);
        }
        drop(choose);
        if flags & 512 != 0 {
            self.learned
                .insert(s.number, (learned.pixels, learned.better));
        }
        self.symbols.insert(s.number, out);
        Some(())
    }

    fn pattern_list(&mut self, s: &Segment<'_>, r: &mut Reader<'_>) -> Option<()> {
        let flags = r.whole(1)?;
        let (width, height) = (r.whole(1)? as usize, r.whole(1)? as usize);
        let count = (r.whole(4)? as usize).checked_add(1)?;
        if count > MAX_SYMBOLS || width == 0 {
            return None;
        }
        let all = if flags & 1 != 0 {
            mmr(r.rest(), count * width, height)?.0
        } else {
            let part = Plain {
                width: count * width,
                height,
                template: flags >> 1 & 3,
                same: false,
                own: &[(-(width as i32), 0), (-3, -1), (2, -2), (-2, -2)],
                skip: None,
            };
            plain(
                &mut Decoder::new(r.rest()),
                &mut vec![(0, 0); 1 << 16],
                &part,
            )?
        };
        let list = (0..count)
            .map(|n| all.part(n * width, width))
            .collect::<Option<_>>()?;
        self.patterns.insert(s.number, list);
        Some(())
    }

    fn halftone(&self, s: &Segment<'_>, r: &mut Reader<'_>, region: &Region) -> Option<Bitmap> {
        let flags = r.whole(1)?;
        let (wide, high) = (r.whole(4)? as usize, r.whole(4)? as usize);
        let (left, top) = (r.whole(4)? as i32, r.whole(4)? as i32);
        let (across, down) = (r.whole(2)? as i32, r.whole(2)? as i32);
        let patterns = s.refers.iter().find_map(|n| self.patterns.get(n))?;
        let first = patterns.first()?;
        let mut out = Bitmap::new(region.width, region.height, (flags >> 7 & 1) as u8)?;
        let place = |m: usize, n: usize| {
            let (m, n) = (m as i32, n as i32);
            let x = left
                .wrapping_add(m.wrapping_mul(down))
                .wrapping_add(n.wrapping_mul(across));
            let y = top
                .wrapping_add(m.wrapping_mul(across))
                .wrapping_sub(n.wrapping_mul(down));
            (x >> 8, y >> 8)
        };
        let mut skip = Bitmap::new(wide, high, 0)?;
        if flags & 8 != 0 {
            for m in 0..high {
                for n in 0..wide {
                    let (x, y) = place(m, n);
                    let gone = x + first.width as i32 <= 0
                        || x >= region.width as i32
                        || y + first.height as i32 <= 0
                        || y >= region.height as i32;
                    skip.data[m * wide + n] = u8::from(gone);
                }
            }
        }
        let template = flags >> 1 & 3;
        let own = [
            (if template <= 1 { 3 } else { 2 }, -1),
            (-3, -1),
            (2, -2),
            (-2, -2),
        ];
        let part = Plain {
            width: wide,
            height: high,
            template,
            same: false,
            own: &own,
            skip: (flags & 8 != 0).then_some(&skip),
        };
        let mut known = vec![(0, 0); 1 << 16];
        let mut d = Decoder::new(r.rest());
        let mut rest = r.rest();
        let mut values = vec![0usize; wide * high];
        let mut above: Option<Bitmap> = None;
        // One picture for each bit of the numbers, each as the change to the one before.
        for _ in 0..bits_for(patterns.len()) {
            let mut plane = if flags & 1 != 0 {
                let (plane, used) = mmr(rest, wide, high)?;
                rest = &rest[used..];
                plane
            } else {
                plain(&mut d, &mut known, &part)?
            };
            if let Some(above) = &above {
                plane
                    .data
                    .iter_mut()
                    .zip(&above.data)
                    .for_each(|(a, b)| *a ^= b);
            }
            for (v, b) in values.iter_mut().zip(&plane.data) {
                *v = *v << 1 | usize::from(*b);
            }
            above = Some(plane);
        }
        for m in 0..high {
            for n in 0..wide {
                let (x, y) = place(m, n);
                let pattern = patterns.get(values[m * wide + n]).unwrap_or(first);
                out.put(pattern, x, y, (flags >> 4 & 7) as u8)?;
            }
        }
        Some(out)
    }
}

fn mmr(data: &[u8], width: usize, height: usize) -> Option<(Bitmap, usize)> {
    let mut out = Bitmap::new(width, height, 0)?;
    let options = fax::Options {
        kind: -1,
        columns: width,
        rows: height,
        aligned: false,
    };
    let (lines, used) = fax::lines(data, &options);
    out.data = fax::pixels(&lines, width, height);
    Some((out, used))
}

/// The codes of the letters, whose lengths are themselves written in codes.
fn letter_codes(bits: &mut Bits<'_>, count: usize) -> Option<Codes> {
    let code = |n: usize, len: u32| Code {
        len,
        code: 0,
        kind: Kind::Up,
        first: n as i32,
        bits: 0,
    };
    let runs = (0..35)
        .map(|n| Some(code(n, bits.take(4)?)))
        .collect::<Option<Vec<_>>>()?;
    let runs = Codes::new(runs);
    let mut lens: Vec<u32> = Vec::new();
    while lens.len() < count {
        let v = bits.number(&runs)?? as u32;
        let (len, times) = match v {
            0..=31 => (v, 1),
            32 => (*lens.last()?, bits.take(2)? + 3),
            33 => (0, bits.take(3)? + 3),
            _ => (0, bits.take(7)? + 11),
        };
        lens.resize(lens.len() + times as usize, len);
    }
    lens.truncate(count);
    bits.align();
    let all = lens.iter().enumerate().map(|(n, len)| code(n, *len));
    Some(Codes::new(all.collect()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_ready_codes_fill_their_space() {
        for (n, r) in READY.iter().enumerate() {
            let all = ready(n + 1);
            let sum: f64 = all.0.iter().map(|c| 0.5f64.powi(c.len as i32)).sum();
            assert_eq!(sum, 1., "table {}", n + 1);
            // Each range begins where the one before ends.
            for pair in r.0.windows(2) {
                assert_eq!(pair[0].0 + (1 << pair[0].2), pair[1].0, "table {}", n + 1);
            }
        }
    }

    /// Five hundred bytes once kept a page busy for seconds with a part far larger than itself.
    #[test]
    fn a_part_much_larger_than_the_page_is_left_out() {
        let black = |side: u32| {
            let mut data = vec![0, 0, 0, 0, 38, 0, 1, 0, 0, 0, 21];
            for v in [side, side, 0, 0] {
                data.extend(v.to_be_bytes());
            }
            // Eight black pixels in the first line, written as a fax.
            data.extend([0, 1, 0x26, 0xa2, 0xc0]);
            decode(&[], &data, 8, 8).is_some_and(|page| page[..8] == [1; 8])
        };
        assert!(black(8) && black(100));
        assert!(!black(5000));
    }

    /// The test sequence of the standard, H.2.
    #[test]
    fn the_decoder_reads_the_sequence_of_the_standard() {
        let sealed = [
            0x84, 0xc7, 0x3b, 0xfc, 0xe1, 0xa1, 0x43, 0x04, 0x02, 0x20, 0x00, 0x00, 0x41, 0x0d,
            0xbb, 0x86, 0xf4, 0x31, 0x7f, 0xff, 0x88, 0xff, 0x37, 0x47, 0x1a, 0xdb, 0x6a, 0xdf,
            0xff, 0xac,
        ];
        let plain = [
            0x00, 0x02, 0x00, 0x51, 0x00, 0x00, 0x00, 0xc0, 0x03, 0x52, 0x87, 0x2a, 0xaa, 0xaa,
            0xaa, 0xaa, 0x82, 0xc0, 0x20, 0x00, 0xfc, 0xd7, 0x9e, 0xf6, 0xbf, 0x7f, 0xed, 0x90,
            0x4f, 0x46, 0xa3, 0xbf,
        ];
        let mut d = Decoder::new(&sealed);
        let mut known = (0, 0);
        let out: Vec<u8> = (0..32)
            .map(|_| (0..8).fold(0, |v, _| v << 1 | d.bit(&mut known)))
            .collect();
        assert_eq!(out, plain);
    }
}
