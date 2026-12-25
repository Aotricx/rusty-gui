//! PostScript outlines inside OpenType files: the `CFF ` and `CFF2` tables.
//!
//! Most system fonts for Chinese, Japanese and Korean keep their glyphs this way, in `.otf` files
//! and in `.ttc` collections. A glyph is a small program that draws lines and cubic curves.
//! Everything a file claims is checked, programs run within a budget, and one that makes no
//! sense draws nothing. Hints are skipped.
use crate::variation::{Variation, u16_at, u32_at};
use std::ops::Range;

/// Operators and numbers one glyph may use, calls included.
const MAX_STEPS: usize = 1 << 17;
/// Nested calls, as the format allows.
const MAX_DEPTH: usize = 10;
/// Numbers waiting for an operator, as `CFF2` allows.
const MAX_STACK: usize = 513;
/// Lines and curves of one glyph.
const MAX_PATH: usize = 1 << 15;
/// Font dictionaries, as their one-byte or two-byte selector allows in practice.
const MAX_DICTS: usize = 4096;

/// One part of an outline in font units, with `y` pointing up.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum Step {
    /// Begins a contour. The one before is closed.
    Move(f32, f32),
    Line(f32, f32),
    /// A cubic curve: two control points and the end.
    Curve([f32; 6]),
}

/// A list of byte ranges.
#[derive(Clone, Copy, Default)]
struct Index {
    count: usize,
    size: usize,
    offsets: usize,
}
impl Index {
    /// The list at `at`, and where the table goes on behind it.
    fn read(data: &[u8], at: usize, wide: bool) -> Option<(Self, usize)> {
        let (count, head) = if wide {
            (u32_at(data, at)? as usize, at.checked_add(4)?)
        } else {
            (usize::from(u16_at(data, at)?), at.checked_add(2)?)
        };
        if count == 0 {
            return Some((Self::default(), head));
        }
        let size = usize::from(*data.get(head)?);
        if !(1..=4).contains(&size) || count > 1 << 24 {
            return None;
        }
        let list = Self {
            count,
            size,
            offsets: head + 1,
        };
        let end = list.offset(data, count)?;
        Some((list, end))
    }
    /// Where item `n` begins in the file.
    fn offset(&self, data: &[u8], n: usize) -> Option<usize> {
        let at = self.offsets.checked_add(n.checked_mul(self.size)?)?;
        let value = data
            .get(at..at + self.size)?
            .iter()
            .fold(0usize, |v, b| v << 8 | usize::from(*b));
        // Offsets count from the byte before the items.
        (self.offsets + (self.count + 1) * self.size - 1).checked_add(value)
    }
    fn get<'a>(&self, data: &'a [u8], n: usize) -> Option<&'a [u8]> {
        if n >= self.count {
            return None;
        }
        data.get(self.offset(data, n)?..self.offset(data, n + 1)?)
    }
}

/// The operators of a dictionary, each with the numbers before it.
fn dictionary(data: &[u8], mut each: impl FnMut(u16, &[f64])) -> Option<()> {
    let mut numbers = Vec::new();
    let mut at = 0;
    while let Some(&byte) = data.get(at) {
        at += 1;
        let number = match byte {
            0..=27 => {
                let mut operator = u16::from(byte);
                if byte == 12 {
                    operator = 0x0c00 | u16::from(*data.get(at)?);
                    at += 1;
                }
                each(operator, &numbers);
                // The values of `blend` belong to the operator after it.
                if byte != 23 {
                    numbers.clear();
                }
                continue;
            }
            28 => {
                at += 2;
                f64::from(u16_at(data, at - 2)? as i16)
            }
            29 => {
                at += 4;
                f64::from(u32_at(data, at - 4)? as i32)
            }
            30 => {
                let mut text = String::new();
                loop {
                    let pair = *data.get(at)?;
                    at += 1;
                    for half in [pair >> 4, pair & 15] {
                        match half {
                            0..=9 => text.push(char::from(b'0' + half)),
                            10 => text.push('.'),
                            11 => text.push('e'),
                            12 => text.push_str("e-"),
                            14 => text.push('-'),
                            _ => {}
                        }
                    }
                    if pair & 15 == 15 || pair >> 4 == 15 {
                        break text.parse().unwrap_or(0.);
                    }
                }
            }
            32..=246 => f64::from(byte) - 139.,
            247..=250 => {
                at += 1;
                (f64::from(byte) - 247.) * 256. + f64::from(*data.get(at - 1)?) + 108.
            }
            251..=254 => {
                at += 1;
                -(f64::from(byte) - 251.) * 256. - f64::from(*data.get(at - 1)?) - 108.
            }
            _ => return None,
        };
        if numbers.len() >= MAX_STACK {
            return None;
        }
        numbers.push(number);
    }
    Some(())
}

/// A whole, positive number of a dictionary.
fn whole(value: Option<&f64>) -> Option<usize> {
    value
        .filter(|v| (0. ..4e9).contains(*v))
        .map(|v| *v as usize)
}

/// What the glyphs of one font dictionary share.
#[derive(Clone, Copy, Default)]
struct Shared {
    calls: Index,
    /// The set of regions their `blend` operators begin with.
    set: usize,
}

/// The outlines of one face.
#[derive(Clone)]
pub(crate) struct Outlines {
    glyphs: Index,
    calls: Index,
    shared: Vec<Shared>,
    /// Where the table that picks a dictionary for each glyph is, when there are several.
    select: Option<usize>,
    /// Where the differences of a variable font are.
    store: Option<usize>,
    second: bool,
}
impl Outlines {
    /// Reads the table at `table` of the font file `data`.
    pub fn new(data: &[u8], table: usize) -> Option<Self> {
        let second = match data.get(table)? {
            1 => false,
            2 => true,
            _ => return None,
        };
        let mut at = table + usize::from(*data.get(table + 2)?);
        let top: &[u8];
        if second {
            let size = usize::from(u16_at(data, table + 3)?);
            top = data.get(at..at + size)?;
            at += size;
        } else {
            let (_, after) = Index::read(data, at, false)?;
            let (tops, after) = Index::read(data, after, false)?;
            top = tops.get(data, 0)?;
            (_, at) = Index::read(data, after, false)?;
        }
        let (calls, _) = Index::read(data, at, second)?;
        let (mut glyphs, mut dicts, mut select, mut store) = (None, None, None, None);
        let mut own = None;
        dictionary(top, |operator, v| match operator {
            17 => glyphs = whole(v.last()),
            18 => own = whole(v.first()).zip(whole(v.get(1))),
            24 => store = whole(v.last()),
            0x0c24 => dicts = whole(v.last()),
            0x0c25 => select = whole(v.last()),
            _ => {}
        })?;
        let (glyphs, _) = Index::read(data, table.checked_add(glyphs?)?, second)?;
        let shared = |place: Option<(usize, usize)>| -> Option<Shared> {
            let Some((size, place)) = place else {
                return Some(Shared::default());
            };
            let start = table.checked_add(place)?;
            let (mut local, mut set) = (None, 0);
            dictionary(
                data.get(start..start.checked_add(size)?)?,
                |operator, v| match operator {
                    19 => local = whole(v.last()),
                    22 => set = whole(v.last()).unwrap_or(0),
                    _ => {}
                },
            )?;
            let calls = match local {
                Some(at) => Index::read(data, start.checked_add(at)?, second)?.0,
                None => Index::default(),
            };
            Some(Shared { calls, set })
        };
        let shared = match dicts {
            Some(at) => {
                let (list, _) = Index::read(data, table.checked_add(at)?, second)?;
                (0..list.count.min(MAX_DICTS))
                    .map(|n| {
                        let mut own = None;
                        dictionary(list.get(data, n)?, |operator, v| {
                            if operator == 18 {
                                own = whole(v.first()).zip(whole(v.get(1)));
                            }
                        })?;
                        shared(own)
                    })
                    .collect::<Option<Vec<_>>>()?
            }
            None => vec![shared(own)?],
        };
        Some(Self {
            glyphs,
            calls,
            shared,
            select: select.and_then(|at| table.checked_add(at)),
            // The store has its own length in front.
            store: store.and_then(|at| table.checked_add(at)?.checked_add(2)),
            second,
        })
    }

    /// Which dictionary a glyph belongs to.
    fn dict(&self, data: &[u8], glyph: u16) -> Option<usize> {
        let Some(at) = self.select else {
            return Some(0);
        };
        match data.get(at)? {
            0 => data
                .get(at + 1 + usize::from(glyph))
                .map(|v| usize::from(*v)),
            3 => {
                let count = usize::from(u16_at(data, at + 1)?);
                let first = |n: usize| u16_at(data, at + 3 + n * 3);
                let n = last_before(count, |n| Some(first(n)? <= glyph))?;
                data.get(at + 5 + n * 3).map(|v| usize::from(*v))
            }
            4 => {
                let count = u32_at(data, at + 1)? as usize;
                let first = |n: usize| u32_at(data, at + 5 + n * 6);
                let n = last_before(count, |n| Some(first(n)? <= u32::from(glyph)))?;
                u16_at(data, at + 9 + n * 6).map(usize::from)
            }
            _ => None,
        }
    }

    /// Whether a glyph has a program that is more than an end.
    pub fn has(&self, data: &[u8], glyph: u16) -> bool {
        self.glyphs
            .get(data, usize::from(glyph))
            .is_some_and(|program| program.len() > 1)
            && !self.draw(data, glyph, None).is_empty()
    }

    /// The outline of a glyph, or nothing when it has none or its program is broken.
    pub fn draw(&self, data: &[u8], glyph: u16, design: Option<&Variation>) -> Vec<Step> {
        self.run(data, glyph, design)
            .map_or(vec![], |(path, _)| path)
    }
    /// The outline, and what old fonts say instead of one for a letter with an accent: how far
    /// the accent moves, and both as characters of the standard encoding.
    pub fn draw_parts(&self, data: &[u8], glyph: u16) -> (Vec<Step>, Option<[f32; 4]>) {
        self.run(data, glyph, None).unwrap_or_default()
    }
    fn run(
        &self,
        data: &[u8],
        glyph: u16,
        design: Option<&Variation>,
    ) -> Option<(Vec<Step>, Option<[f32; 4]>)> {
        let program = self.glyphs.get(data, usize::from(glyph))?;
        let shared = *self.shared.get(self.dict(data, glyph)?)?;
        let mut pen = Pen {
            data,
            font: self,
            local: shared.calls,
            design,
            set: shared.set,
            much: None,
            stack: Vec::with_capacity(48),
            path: Vec::new(),
            at: (0., 0.),
            stems: 0,
            // The first operator may have the width in front. CFF2 keeps widths elsewhere.
            width: !self.second,
            steps: 0,
            accent: None,
        };
        pen.call(program, 0)?;
        Some((pen.path, pen.accent))
    }
}

/// What a font without an OpenType file around it says about its glyphs.
pub(crate) struct Naming {
    /// Whether glyphs have numbers of a collection instead of names.
    pub numbered: bool,
    /// The name of each glyph as a number, or its number in the collection.
    pub glyphs: Vec<u16>,
    /// The glyph of each character code, when the font has its own encoding.
    pub codes: Option<Vec<(u8, u16)>>,
    /// From font units to parts of the em.
    pub matrix: [f32; 6],
    strings: Index,
}
impl Naming {
    pub fn read(data: &[u8], table: usize) -> Option<Self> {
        let at = table + usize::from(*data.get(table + 2)?);
        let (_, after) = Index::read(data, at, false)?;
        let (tops, after) = Index::read(data, after, false)?;
        let (strings, _) = Index::read(data, after, false)?;
        let (mut numbered, mut set, mut codes, mut glyphs) = (false, 0, 0, None);
        let (mut own, mut part, mut dicts) = (None, None, None);
        dictionary(tops.get(data, 0)?, |operator, v| match operator {
            15 => set = whole(v.last()).unwrap_or(0),
            16 => codes = whole(v.last()).unwrap_or(0),
            17 => glyphs = whole(v.last()),
            0x0c07 => own = <[f64; 6]>::try_from(v).ok(),
            0x0c1e => numbered = true,
            0x0c24 => dicts = whole(v.last()),
            _ => {}
        })?;
        if let Some(at) = dicts {
            let (list, _) = Index::read(data, table.checked_add(at)?, false)?;
            dictionary(list.get(data, 0)?, |operator, v| {
                if operator == 0x0c07 {
                    part = <[f64; 6]>::try_from(v).ok();
                }
            })?;
        }
        let matrix = match (own, part) {
            (Some(a), Some(b)) if b[0] != 0.001 || a[0] == 1. => [
                a[0] * b[0] + a[1] * b[2],
                a[0] * b[1] + a[1] * b[3],
                a[2] * b[0] + a[3] * b[2],
                a[2] * b[1] + a[3] * b[3],
                a[4] * b[0] + a[5] * b[2] + b[4],
                a[4] * b[1] + a[5] * b[3] + b[5],
            ],
            (Some(one), _) | (_, Some(one)) => one,
            _ => [0.001, 0., 0., 0.001, 0., 0.],
        };
        let (list, _) = Index::read(data, table.checked_add(glyphs?)?, false)?;
        let count = list.count.min(1 << 16);
        let glyphs = Self::names(data, table, set, count).unwrap_or_default();
        let codes = (codes > 1)
            .then(|| Self::own_codes(data, table.checked_add(codes)?, &glyphs))
            .flatten();
        Some(Self {
            numbered,
            glyphs,
            codes,
            matrix: matrix.map(|v| v as f32),
            strings,
        })
    }
    fn names(data: &[u8], table: usize, set: usize, count: usize) -> Option<Vec<u16>> {
        // The ready-made sets are for whole fonts, whose glyphs stand in the order of the names.
        if set <= 2 {
            return Some((0..count).map(|n| n as u16).collect());
        }
        let mut at = table.checked_add(set)?;
        let kind = *data.get(at)?;
        at += 1;
        let mut out = vec![0];
        while out.len() < count {
            let first = u16_at(data, at)?;
            at += 2;
            let more = match kind {
                0 => 0,
                1 => {
                    at += 1;
                    u16::from(*data.get(at - 1)?)
                }
                2 => {
                    at += 2;
                    u16_at(data, at - 2)?
                }
                _ => return None,
            };
            out.extend((0..=more).map(|n| first.wrapping_add(n)));
        }
        out.truncate(count);
        Some(out)
    }
    fn own_codes(data: &[u8], at: usize, glyphs: &[u16]) -> Option<Vec<(u8, u16)>> {
        let kind = *data.get(at)?;
        let count = usize::from(*data.get(at + 1)?);
        let mut at = at + 2;
        let mut out = Vec::new();
        match kind & 127 {
            0 => {
                for n in 0..count {
                    out.push((*data.get(at + n)?, n as u16 + 1));
                }
                at += count;
            }
            1 => {
                let mut glyph = 1;
                for n in 0..count {
                    let first = *data.get(at + n * 2)?;
                    for more in 0..=*data.get(at + n * 2 + 1)? {
                        out.push((first.wrapping_add(more), glyph));
                        glyph += 1;
                    }
                }
                at += count * 2;
            }
            _ => return None,
        }
        if kind & 128 != 0 {
            for n in 0..usize::from(*data.get(at)?) {
                let name = u16_at(data, at + 2 + n * 3)?;
                if let Some(glyph) = glyphs.iter().position(|g| *g == name) {
                    out.push((*data.get(at + 1 + n * 3)?, glyph as u16));
                }
            }
        }
        Some(out)
    }
    /// A name that is not one of the standard ones, which are the first 391.
    pub fn own_name(&self, data: &[u8], number: u16) -> Option<String> {
        let own = usize::from(number).checked_sub(391)?;
        let name = self.strings.get(data, own)?;
        Some(name.iter().map(|b| char::from(*b)).collect())
    }
}

/// The number of the standard name of a character code in the standard encoding.
pub(crate) fn standard_name(code: u8) -> u16 {
    let run = |first: u8, name: u16| u16::from(code - first) + name;
    match code {
        32..=126 => run(32, 1),
        161..=175 => run(161, 96),
        177..=180 => run(177, 111),
        182..=189 => run(182, 115),
        191 => 123,
        193..=200 => run(193, 124),
        202..=203 => run(202, 132),
        205..=208 => run(205, 134),
        225 => 138,
        227 => 139,
        232..=235 => run(232, 140),
        241 => 144,
        245 => 145,
        248..=251 => run(248, 146),
        _ => 0,
    }
}

/// The last of `count` sorted items for which `holds`.
fn last_before(count: usize, holds: impl Fn(usize) -> Option<bool>) -> Option<usize> {
    let mut range: Range<usize> = 0..count;
    while range.start < range.end {
        let middle = range.start + (range.end - range.start) / 2;
        if holds(middle)? {
            range.start = middle + 1;
        } else {
            range.end = middle;
        }
    }
    range.start.checked_sub(1)
}

/// Whether a program goes on after a part of it.
#[derive(PartialEq)]
enum Flow {
    On,
    Done,
}

struct Pen<'a> {
    data: &'a [u8],
    font: &'a Outlines,
    local: Index,
    design: Option<&'a Variation>,
    set: usize,
    /// How much each region counts in this design, once a `blend` asked.
    much: Option<Vec<f32>>,
    stack: Vec<f32>,
    path: Vec<Step>,
    at: (f32, f32),
    stems: usize,
    width: bool,
    steps: usize,
    accent: Option<[f32; 4]>,
}
impl Pen<'_> {
    /// Drops the width in front of the first operator, which takes `wants` numbers.
    fn settle(&mut self, extra: bool) {
        if std::mem::take(&mut self.width) && extra && !self.stack.is_empty() {
            self.stack.remove(0);
        }
    }
    fn add(&mut self, step: Step) -> Option<()> {
        if self.path.len() >= MAX_PATH {
            return None;
        }
        self.path.push(step);
        Some(())
    }
    fn go(&mut self, dx: f32, dy: f32) -> (f32, f32) {
        self.at = (self.at.0 + dx, self.at.1 + dy);
        self.at
    }
    fn line(&mut self, dx: f32, dy: f32) -> Option<()> {
        let (x, y) = self.go(dx, dy);
        self.add(Step::Line(x, y))
    }
    fn curve(&mut self, d: [f32; 6]) -> Option<()> {
        let a = self.go(d[0], d[1]);
        let b = self.go(d[2], d[3]);
        let c = self.go(d[4], d[5]);
        self.add(Step::Curve([a.0, a.1, b.0, b.1, c.0, c.1]))
    }
    fn start(&mut self, dx: f32, dy: f32) -> Option<()> {
        let (x, y) = self.go(dx, dy);
        self.stack.clear();
        self.add(Step::Move(x, y))
    }
    /// The number on top, as one of the `count` subroutines it names.
    fn chosen(&mut self, count: usize) -> Option<usize> {
        let bias = match count {
            0..=1239 => 107,
            1240..=33899 => 1131,
            _ => 32768,
        };
        usize::try_from(self.stack.pop()? as i64 + bias).ok()
    }

    fn call(&mut self, program: &[u8], depth: usize) -> Option<Flow> {
        if depth > MAX_DEPTH {
            return None;
        }
        let mut at = 0;
        while let Some(&byte) = program.get(at) {
            self.steps += 1;
            if self.steps > MAX_STEPS {
                return None;
            }
            at += 1;
            let number = match byte {
                28 => {
                    at += 2;
                    f32::from(u16_at(program, at - 2)? as i16)
                }
                32..=246 => f32::from(byte) - 139.,
                247..=250 => {
                    at += 1;
                    (f32::from(byte) - 247.) * 256. + f32::from(*program.get(at - 1)?) + 108.
                }
                251..=254 => {
                    at += 1;
                    -(f32::from(byte) - 251.) * 256. - f32::from(*program.get(at - 1)?) - 108.
                }
                255 => {
                    at += 4;
                    u32_at(program, at - 4)? as i32 as f32 / 65536.
                }
                10 | 29 => {
                    let list = if byte == 10 {
                        self.local
                    } else {
                        self.font.calls
                    };
                    let chosen = self.chosen(list.count)?;
                    let data = self.data;
                    if self.call(list.get(data, chosen)?, depth + 1)? == Flow::Done {
                        return Some(Flow::Done);
                    }
                    continue;
                }
                11 if !self.font.second => return Some(Flow::On),
                14 if !self.font.second => {
                    self.accent = self.stack.last_chunk::<4>().copied();
                    return Some(Flow::Done);
                }
                19 | 20 => {
                    // A mask may follow stems whose operator is left out.
                    let odd = self.stack.len() % 2 == 1;
                    self.settle(odd);
                    self.stems += self.stack.len() / 2;
                    self.stack.clear();
                    at += self.stems.div_ceil(8);
                    continue;
                }
                12 => {
                    at += 1;
                    self.escape(*program.get(at - 1)?)?;
                    continue;
                }
                _ => {
                    self.operator(byte)?;
                    continue;
                }
            };
            if self.stack.len() >= MAX_STACK {
                return None;
            }
            self.stack.push(number);
        }
        Some(Flow::On)
    }

    fn operator(&mut self, operator: u8) -> Option<()> {
        match operator {
            // Stems only matter for how many bits a mask has.
            1 | 3 | 18 | 23 => {
                let odd = self.stack.len() % 2 == 1;
                self.settle(odd);
                self.stems += self.stack.len() / 2;
            }
            21 => {
                self.settle(self.stack.len() > 2);
                let (dx, dy) = (*self.stack.first()?, *self.stack.get(1)?);
                return self.start(dx, dy);
            }
            22 | 4 => {
                self.settle(self.stack.len() > 1);
                let d = *self.stack.first()?;
                return if operator == 22 {
                    self.start(d, 0.)
                } else {
                    self.start(0., d)
                };
            }
            15 if self.font.second => {
                self.set = self.stack.pop()?.max(0.) as usize;
                self.much = None;
            }
            // The result of `blend` stays on the stack.
            16 if self.font.second => return self.blend(),
            _ => {
                let v = std::mem::take(&mut self.stack);
                self.lines(operator, &v)?;
                self.stack = v;
            }
        }
        self.stack.clear();
        Some(())
    }

    fn lines(&mut self, operator: u8, v: &[f32]) -> Option<()> {
        let six = |c: &[f32]| [c[0], c[1], c[2], c[3], c[4], c[5]];
        match operator {
            5 => {
                for c in v.chunks_exact(2) {
                    self.line(c[0], c[1])?;
                }
            }
            6 | 7 => {
                for (n, &d) in v.iter().enumerate() {
                    if (n % 2 == 0) == (operator == 6) {
                        self.line(d, 0.)?;
                    } else {
                        self.line(0., d)?;
                    }
                }
            }
            8 => {
                for c in v.chunks_exact(6) {
                    self.curve(six(c))?;
                }
            }
            // Curves, then a line.
            24 => {
                let (curves, line) = v.split_at(v.len().checked_sub(2)?);
                for c in curves.chunks_exact(6) {
                    self.curve(six(c))?;
                }
                self.line(line[0], line[1])?;
            }
            // Lines, then a curve.
            25 => {
                let (lines, curve) = v.split_at(v.len().checked_sub(6)?);
                for c in lines.chunks_exact(2) {
                    self.line(c[0], c[1])?;
                }
                self.curve(six(curve))?;
            }
            // Curves that begin and end upright, or level.
            26 | 27 => {
                let odd = v.len() % 4 == 1;
                let mut side = if odd { v[0] } else { 0. };
                for c in v[usize::from(odd)..].chunks_exact(4) {
                    let side = std::mem::take(&mut side);
                    self.curve(if operator == 26 {
                        [side, c[0], c[1], c[2], 0., c[3]]
                    } else {
                        [c[0], side, c[1], c[2], c[3], 0.]
                    })?;
                }
            }
            // Curves that begin upright and end level, or the other way round, in turn.
            30 | 31 => {
                let mut level = operator == 31;
                let mut rest = v;
                while rest.len() >= 4 {
                    let c = rest;
                    let last = if rest.len() == 5 { c[4] } else { 0. };
                    self.curve(if level {
                        [c[0], 0., c[1], c[2], last, c[3]]
                    } else {
                        [0., c[0], c[1], c[2], c[3], last]
                    })?;
                    level = !level;
                    rest = &rest[4..];
                }
            }
            _ => return None,
        }
        Some(())
    }

    /// Arithmetic, which fonts made from older ones still have. Whether it was some.
    fn count(&mut self, operator: u8) -> Option<bool> {
        let one = *self.stack.last().unwrap_or(&0.);
        let out = match operator {
            9 => one.abs(),
            14 => -one,
            26 => one.max(0.).sqrt(),
            18 => {
                self.stack.pop();
                return Some(true);
            }
            27 => {
                self.stack.push(one);
                return Some(true);
            }
            10 | 11 | 12 | 24 | 28 => {
                self.stack.pop()?;
                let first = *self.stack.last()?;
                match operator {
                    10 => first + one,
                    11 => first - one,
                    12 => first / one,
                    24 => first * one,
                    _ => {
                        *self.stack.last_mut()? = one;
                        self.stack.push(first);
                        return Some(true);
                    }
                }
            }
            _ => return Some(false),
        };
        *self.stack.last_mut()? = out;
        Some(true)
    }

    fn escape(&mut self, operator: u8) -> Option<()> {
        if self.count(operator)? {
            return Some(());
        }
        let v = std::mem::take(&mut self.stack);
        match operator {
            // Two curves that are almost a line.
            35 => {
                let d: &[f32; 12] = v.get(..12)?.try_into().ok()?;
                self.curve([d[0], d[1], d[2], d[3], d[4], d[5]])?;
                self.curve([d[6], d[7], d[8], d[9], d[10], d[11]])?;
            }
            34 => {
                let d: &[f32; 7] = v.get(..7)?.try_into().ok()?;
                self.curve([d[0], 0., d[1], d[2], d[3], 0.])?;
                self.curve([d[4], 0., d[5], -d[2], d[6], 0.])?;
            }
            36 => {
                let d: &[f32; 9] = v.get(..9)?.try_into().ok()?;
                let back = -(d[1] + d[3] + d[7]);
                self.curve([d[0], d[1], d[2], d[3], d[4], 0.])?;
                self.curve([d[5], 0., d[6], d[7], d[8], back])?;
            }
            37 => {
                let d: &[f32; 11] = v.get(..11)?.try_into().ok()?;
                let dx: f32 = d[..10].iter().step_by(2).sum();
                let dy: f32 = d[1..10].iter().step_by(2).sum();
                let (x, y) = if dx.abs() > dy.abs() {
                    (d[10], -dy)
                } else {
                    (-dx, d[10])
                };
                self.curve([d[0], d[1], d[2], d[3], d[4], d[5]])?;
                self.curve([d[6], d[7], d[8], d[9], x, y])?;
            }
            // The rest was dropped from the format, and no font in use has it.
            _ => return None,
        }
        Some(())
    }

    /// Replaces numbers and their differences by the numbers of this design.
    fn blend(&mut self) -> Option<()> {
        let count = self.stack.pop()?.max(0.) as usize;
        if self.much.is_none() {
            let much = match self.design {
                Some(design) => design.shares(self.data, self.font.store?, self.set)?,
                None => vec![0.; Variation::regions(self.data, self.font.store?, self.set)?],
            };
            self.much = Some(much);
        }
        let much = self.much.as_ref()?;
        let first = self.stack.len().checked_sub(count * (much.len() + 1))?;
        for n in 0..count {
            let deltas = first + count + n * much.len();
            let sum: f32 = much
                .iter()
                .zip(&self.stack[deltas..])
                .map(|(m, d)| m * d)
                .sum();
            self.stack[first + n] += sum;
        }
        self.stack.truncate(first + count);
        Some(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ttf::{TrueTypeFont, testfont};

    /// A list with one-byte offsets.
    fn index(items: &[&[u8]]) -> Vec<u8> {
        let mut out = (items.len() as u16).to_be_bytes().to_vec();
        if items.is_empty() {
            return out;
        }
        out.push(1);
        let mut end = 1u8;
        out.push(end);
        for item in items {
            end += item.len() as u8;
            out.push(end);
        }
        items.iter().for_each(|i| out.extend_from_slice(i));
        out
    }

    /// A table with an empty glyph and `program`, which may call `routine` with `-107 callgsubr`.
    fn table(program: &[u8], routine: &[u8]) -> Vec<u8> {
        let glyphs = index(&[&[14], program]);
        let mut out = vec![1, 0, 4, 1];
        out.extend(index(&[b"Test"]));
        // The place of the glyphs is a number of three bytes, so the length is known before.
        let rest = [index(&[]), index(&[routine])].concat();
        let place = out.len() + index(&[&[28, 0, 0, 17]]).len() + rest.len();
        out.extend(index(&[&[28, (place >> 8) as u8, place as u8, 17]]));
        out.extend(rest);
        out.extend(glyphs);
        out
    }

    /// A number between -107 and 107.
    fn n(v: i32) -> u8 {
        (v + 139) as u8
    }

    /// Width 5, two stems and a mask over them, then a square whose first side comes from a
    /// subroutine and whose last corner is a curve.
    fn square() -> Vec<u8> {
        let mut p = vec![n(5), n(1), n(2), n(3), n(4), 18, 20, 0xff];
        p.extend([n(10), n(20), 21, n(-107), 29]);
        p.extend([n(100), 7]);
        p.extend([n(-50), n(0), n(-25), n(0), n(-25), n(-50), 8, 14]);
        table(&p, &[n(100), 6, 11])
    }

    #[test]
    fn a_program_draws_lines_curves_and_calls() {
        let data = square();
        let font = Outlines::new(&data, 0).expect("table");
        assert_eq!(
            font.draw(&data, 1, None),
            [
                Step::Move(10., 20.),
                Step::Line(110., 20.),
                Step::Line(110., 120.),
                Step::Curve([60., 120., 35., 120., 10., 70.]),
            ]
        );
        assert!(font.has(&data, 1));
        assert!(!font.has(&data, 0) && !font.has(&data, 2));
    }

    /// The same through a whole font file, as text is drawn.
    #[test]
    fn a_file_with_postscript_outlines_draws_its_characters() {
        let mut file = testfont::build(&['\u{76f4}'], 100, &[testfont::square()], None);
        let (at, cff) = (file.len() as u32, square());
        for record in file[12..12 + 7 * 16].chunks_exact_mut(16) {
            match &record[..4] {
                b"glyf" => {
                    record[..4].copy_from_slice(b"CFF ");
                    record[8..12].copy_from_slice(&at.to_be_bytes());
                    record[12..].copy_from_slice(&(cff.len() as u32).to_be_bytes());
                }
                b"loca" => record[..4].copy_from_slice(b"none"),
                _ => {}
            }
        }
        file.extend(cff);
        let font = TrueTypeFont::from_bytes(file, 0).expect("font");
        let id = font.drawable('\u{76f4}').expect("glyph");
        let drawn = font.rasterize(id, 100., 0.);
        // 100 pixels to the em: the square stands from 10 to 110 and 20 above the line.
        assert_eq!((drawn.offset_x, drawn.offset_y), (9, -121));
        let at = |x: i32, y: i32| {
            let (x, y) = (x - drawn.offset_x, y - drawn.offset_y);
            drawn.coverage[(y * drawn.width as i32 + x) as usize]
        };
        assert_eq!((at(60, -30), at(12, -118)), (255, 0));
    }

    /// Font files come from outside. A broken one must neither stop the program nor hold it up.
    #[test]
    fn a_broken_table_draws_nothing_and_ends() {
        let whole = square();
        for end in 0..whole.len() {
            if let Some(font) = Outlines::new(&whole[..end], 0) {
                font.draw(&whole[..end], 1, None);
            }
        }
        for at in 0..whole.len() {
            for value in [0, 1, 28, 29, 127, 255] {
                let mut data = whole.clone();
                data[at] = value;
                if let Some(font) = Outlines::new(&data, 0) {
                    (0..3).for_each(|g| drop(font.draw(&data, g, None)));
                }
            }
        }
        // A routine that calls itself.
        let data = table(&[n(-107), 29, 14], &[n(-107), 29, 11]);
        let font = Outlines::new(&data, 0).expect("table");
        assert!(font.draw(&data, 1, None).is_empty());
    }
}
