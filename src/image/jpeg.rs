//! Baseline and progressive JPEG (SOF0, SOF1, SOF2; 8-bit, Huffman) decoding to RGBA.
//!
//! Grayscale and YCbCr images with any sampling factors, restart intervals, interleaved
//! and non-interleaved scans, spectral selection and successive approximation are
//! supported, and so are four inks. Arithmetic-coded, lossless and hierarchical streams report
//! [`ImageError::Unsupported`].
use super::{ImageData, ImageError::*, Result, buffer, check_size, length};

const ZIGZAG: [usize; 64] = [
    0, 1, 8, 16, 9, 2, 3, 10, 17, 24, 32, 25, 18, 11, 4, 5, 12, 19, 26, 33, 40, 48, 41, 34, 27, 20,
    13, 6, 7, 14, 21, 28, 35, 42, 49, 56, 57, 50, 43, 36, 29, 22, 15, 23, 30, 37, 44, 51, 58, 59,
    52, 45, 38, 31, 39, 46, 53, 60, 61, 54, 47, 55, 62, 63,
];

/// Largest frame decoded: the coefficient grids, planes and RGBA output all scale with it.
const MAX_PIXELS: usize = 50_000_000;
/// Most scans in one file (encoders write about ten).
const MAX_SCANS: usize = 100;
/// Most blocks visited over all scans together.
const MAX_BLOCK_VISITS: usize = 1 << 26;
/// Zero bytes a scan may read past its data before it counts as truncated.
const MAX_PADDING: u32 = 4;

#[derive(Clone)]
struct Huffman {
    /// Smallest code of each length (1..=16) and the index of its first symbol.
    min_code: [i32; 17],
    max_code: [i32; 17],
    first: [usize; 17],
    symbols: Vec<u8>,
}
impl Huffman {
    fn new(counts: &[u8], symbols: &[u8]) -> Result<Self> {
        let total: usize = counts.iter().map(|&c| c as usize).sum();
        if total > 256 || total != symbols.len() {
            return Err(Invalid);
        }
        let mut table = Self {
            min_code: [0; 17],
            max_code: [-1; 17],
            first: [0; 17],
            symbols: symbols.to_vec(),
        };
        let (mut code, mut index) = (0i32, 0usize);
        for len in 1..=16 {
            let count = counts[len - 1] as i32;
            table.first[len] = index;
            table.min_code[len] = code;
            if count > 0 {
                table.max_code[len] = code + count - 1;
            }
            code += count;
            index += count as usize;
            if code > 1 << len {
                return Err(Invalid);
            }
            code <<= 1;
        }
        Ok(table)
    }
}

struct Bits<'a> {
    data: &'a [u8],
    pos: usize,
    acc: u32,
    count: u32,
    marker: bool,
    /// Zero bytes supplied since the scan's data ran out.
    padded: u32,
}
impl<'a> Bits<'a> {
    fn bit(&mut self) -> Result<i32> {
        if self.count == 0 {
            let byte = if self.marker {
                self.padded += 1;
                if self.padded > MAX_PADDING {
                    return Err(Invalid);
                }
                0
            } else {
                match self.data.get(self.pos) {
                    None => return Err(Invalid),
                    Some(0xff) => match self.data.get(self.pos + 1) {
                        Some(0) => {
                            self.pos += 2;
                            0xff
                        }
                        _ => {
                            self.marker = true;
                            0
                        }
                    },
                    Some(&b) => {
                        self.pos += 1;
                        b
                    }
                }
            };
            self.acc = byte as u32;
            self.count = 8;
        }
        self.count -= 1;
        Ok(((self.acc >> self.count) & 1) as i32)
    }
    fn receive(&mut self, n: u32) -> Result<i32> {
        let mut v = 0;
        for _ in 0..n {
            v = (v << 1) | self.bit()?;
        }
        Ok(v)
    }
    /// Reads `n` bits and sign-extends them per the JPEG EXTEND procedure.
    fn extend(&mut self, n: u32) -> Result<i32> {
        if n == 0 {
            return Ok(0);
        }
        if n > 16 {
            return Err(Invalid);
        }
        let v = self.receive(n)?;
        Ok(if v < 1 << (n - 1) {
            v - (1 << n) + 1
        } else {
            v
        })
    }
    fn decode(&mut self, table: &Huffman) -> Result<u8> {
        let mut code = 0i32;
        for len in 1..=16 {
            code = (code << 1) | self.bit()?;
            if table.max_code[len] >= 0
                && code <= table.max_code[len]
                && code >= table.min_code[len]
            {
                let i = table.first[len] + (code - table.min_code[len]) as usize;
                return table.symbols.get(i).copied().ok_or(Invalid);
            }
        }
        Err(Invalid)
    }
    /// Discards partial bits and consumes an RSTn marker.
    fn restart(&mut self) -> Result<()> {
        self.count = 0;
        self.marker = false;
        self.padded = 0;
        // Skip fill bytes up to the marker.
        while self.data.get(self.pos) == Some(&0xff) && self.data.get(self.pos + 1) == Some(&0xff) {
            self.pos += 1;
        }
        match (self.data.get(self.pos), self.data.get(self.pos + 1)) {
            (Some(0xff), Some(0xd0..=0xd7)) => {
                self.pos += 2;
                Ok(())
            }
            _ => Err(Invalid),
        }
    }
}

#[derive(Clone, Default)]
struct Component {
    id: u8,
    h: usize,
    v: usize,
    quant: usize,
    /// Dequantization table captured when the component is first scanned.
    table: Option<[u16; 64]>,
    /// Blocks per row and column of the padded MCU grid.
    blocks_w: usize,
    blocks_h: usize,
    /// Blocks per row and column that cover the image (non-interleaved scans).
    cover_w: usize,
    cover_h: usize,
    /// Quantized coefficients, 64 per block in natural order.
    coef: Vec<i16>,
}

/// One scan's component selectors and spectral parameters.
struct Scan {
    /// Frame component index, DC table and AC table of each scanned component.
    parts: Vec<(usize, usize, usize)>,
    ss: usize,
    se: usize,
    ah: u32,
    al: u32,
}

impl Scan {
    /// Blocks this scan walks.
    fn blocks(&self, comps: &[Component]) -> usize {
        match self.parts.as_slice() {
            [(ci, _, _)] => comps[*ci].cover_w * comps[*ci].cover_h,
            parts => parts
                .iter()
                .map(|&(ci, _, _)| comps[ci].blocks_w * comps[ci].blocks_h)
                .sum(),
        }
    }
}

/// Entropy-decoder state across the blocks of one scan.
struct Decoder<'a> {
    bits: Bits<'a>,
    eobrun: u32,
    progressive: bool,
}
impl Decoder<'_> {
    fn block(
        &mut self,
        scan: &Scan,
        coef: &mut [i16],
        dct: Option<&Huffman>,
        act: Option<&Huffman>,
        pred: &mut i32,
    ) -> Result<()> {
        if !self.progressive {
            let (dct, act) = (dct.ok_or(Invalid)?, act.ok_or(Invalid)?);
            let t = self.bits.decode(dct)? as u32;
            if t > 11 {
                return Err(Invalid);
            }
            *pred = pred.wrapping_add(self.bits.extend(t)?);
            coef[0] = *pred as i16;
            let mut k = 1;
            while k < 64 {
                let rs = self.bits.decode(act)?;
                let (run, size) = ((rs >> 4) as usize, (rs & 15) as u32);
                if size == 0 {
                    if run == 15 {
                        k += 16;
                        continue;
                    }
                    break;
                }
                k += run;
                if k > 63 {
                    return Err(Invalid);
                }
                coef[ZIGZAG[k]] = self.bits.extend(size)? as i16;
                k += 1;
            }
            return Ok(());
        }
        if scan.ss == 0 {
            if scan.ah == 0 {
                let dct = dct.ok_or(Invalid)?;
                let t = self.bits.decode(dct)? as u32;
                if t > 15 {
                    return Err(Invalid);
                }
                *pred = pred.wrapping_add(self.bits.extend(t)?);
                coef[0] = (*pred << scan.al) as i16;
            } else if self.bits.bit()? == 1 {
                coef[0] |= 1 << scan.al;
            }
            return Ok(());
        }
        let act = act.ok_or(Invalid)?;
        if scan.ah == 0 {
            self.ac_first(scan, coef, act)
        } else {
            self.ac_refine(scan, coef, act)
        }
    }

    fn ac_first(&mut self, scan: &Scan, coef: &mut [i16], act: &Huffman) -> Result<()> {
        if self.eobrun > 0 {
            self.eobrun -= 1;
            return Ok(());
        }
        let mut k = scan.ss;
        while k <= scan.se {
            let rs = self.bits.decode(act)?;
            let (run, size) = ((rs >> 4) as usize, (rs & 15) as u32);
            if size != 0 {
                k += run;
                if k > scan.se {
                    return Err(Invalid);
                }
                coef[ZIGZAG[k]] = (self.bits.extend(size)? << scan.al) as i16;
                k += 1;
            } else if run == 15 {
                k += 16;
            } else {
                self.eobrun = (1 << run) - 1;
                if run > 0 {
                    self.eobrun += self.bits.receive(run as u32)? as u32;
                }
                break;
            }
        }
        Ok(())
    }

    /// Corrects one already-nonzero coefficient with the next refinement bit.
    fn refine_nonzero(&mut self, value: &mut i16, p1: i16) -> Result<()> {
        if self.bits.bit()? == 1 && *value & p1 == 0 {
            *value = if *value >= 0 {
                value.wrapping_add(p1)
            } else {
                value.wrapping_sub(p1)
            };
        }
        Ok(())
    }

    fn ac_refine(&mut self, scan: &Scan, coef: &mut [i16], act: &Huffman) -> Result<()> {
        let p1 = 1i16 << scan.al;
        let mut k = scan.ss;
        if self.eobrun == 0 {
            while k <= scan.se {
                let rs = self.bits.decode(act)?;
                let (mut run, size) = ((rs >> 4) as i32, rs & 15);
                let mut value = 0i16;
                if size == 0 {
                    if run < 15 {
                        self.eobrun = 1 << run;
                        if run > 0 {
                            self.eobrun += self.bits.receive(run as u32)? as u32;
                        }
                        break;
                    }
                } else if size == 1 {
                    value = if self.bits.bit()? == 1 { p1 } else { -p1 };
                } else {
                    return Err(Invalid);
                }
                while k <= scan.se {
                    let z = ZIGZAG[k];
                    if coef[z] != 0 {
                        self.refine_nonzero(&mut coef[z], p1)?;
                    } else {
                        run -= 1;
                        if run < 0 {
                            break;
                        }
                    }
                    k += 1;
                }
                if value != 0 && k <= scan.se {
                    coef[ZIGZAG[k]] = value;
                }
                k += 1;
            }
        }
        if self.eobrun > 0 {
            while k <= scan.se {
                let z = ZIGZAG[k];
                if coef[z] != 0 {
                    self.refine_nonzero(&mut coef[z], p1)?;
                }
                k += 1;
            }
            self.eobrun -= 1;
        }
        Ok(())
    }
}

/// Exact separable floating-point inverse DCT of one dequantized block.
fn idct(block: &[f32; 64], out: &mut [u8; 64]) {
    use std::sync::OnceLock;
    static COS: OnceLock<[[f32; 8]; 8]> = OnceLock::new();
    let cos = COS.get_or_init(|| {
        let mut t = [[0f32; 8]; 8];
        for (x, row) in t.iter_mut().enumerate() {
            for (u, v) in row.iter_mut().enumerate() {
                let c = if u == 0 {
                    std::f32::consts::FRAC_1_SQRT_2
                } else {
                    1.
                };
                *v = 0.5 * c * ((2 * x + 1) as f32 * u as f32 * std::f32::consts::PI / 16.).cos();
            }
        }
        t
    });
    // Most blocks of a photo hold a few values near the start. The rest adds nothing.
    let (mut rows, mut columns) = (0, 0);
    for (i, v) in block.iter().enumerate() {
        if *v != 0. {
            rows = i / 8 + 1;
            columns = columns.max(i % 8 + 1);
        }
    }
    let pixel = |s: f32| (s + 128.).round().clamp(0., 255.) as u8;
    if rows <= 1 && columns <= 1 {
        out.fill(pixel(cos[0][0] * (cos[0][0] * block[0])));
        return;
    }
    let mut tmp = [0f32; 64];
    for y in 0..rows {
        let values = &block[y * 8..y * 8 + columns];
        for x in 0..8 {
            let mut s = 0.;
            for (c, v) in cos[x].iter().zip(values) {
                s += c * v;
            }
            tmp[y * 8 + x] = s;
        }
    }
    for x in 0..8 {
        for y in 0..8 {
            let mut s = 0.;
            for v in 0..rows {
                s += cos[y][v] * tmp[v * 8 + x];
            }
            out[y * 8 + x] = pixel(s);
        }
    }
}

fn segment<'a>(bytes: &'a [u8], pos: &mut usize) -> Result<&'a [u8]> {
    let len = u16::from_be_bytes([
        *bytes.get(*pos).ok_or(Invalid)?,
        *bytes.get(*pos + 1).ok_or(Invalid)?,
    ]) as usize;
    if len < 2 {
        return Err(Invalid);
    }
    let body = bytes.get(*pos + 2..*pos + len).ok_or(Invalid)?;
    *pos += len;
    Ok(body)
}

/// How the camera was held, from 1 (upright) to 8, as its note in the file says.
fn held(bytes: &[u8]) -> u16 {
    let note = |s: &[u8]| {
        let tiff = s.strip_prefix(b"Exif\0\0")?;
        let big = tiff.starts_with(b"MM");
        let number = |at: usize, size: usize| {
            let part = tiff.get(at..at.checked_add(size)?)?;
            let add = |n: usize, b: &u8| n << 8 | usize::from(*b);
            Some(if big {
                part.iter().fold(0, add)
            } else {
                part.iter().rev().fold(0, add)
            })
        };
        let list = number(4, 4)?;
        (0..number(list, 2)?)
            .map_while(|i| list.checked_add(2 + i * 12))
            .find(|&at| number(at, 2) == Some(0x112))
            .and_then(|at| number(at + 8, 2))
    };
    let mut pos = 2;
    // The notes stand before the first scan.
    while let Some(&[0xff, marker]) = bytes.get(pos..pos + 2) {
        pos += 2;
        if marker == 0xff {
            pos -= 1;
            continue;
        }
        let Ok(body) = segment(bytes, &mut pos) else {
            break;
        };
        match (marker, note(body)) {
            (0xda, _) => break,
            (0xe1, Some(value @ 1..=8)) => return value as u16,
            _ => (),
        }
    }
    1
}

/// Decodes a baseline or progressive JPEG into opaque RGBA pixels, turned the way the camera was
/// held.
pub fn decode_jpeg(bytes: &[u8]) -> Result<ImageData> {
    let samples = decode_samples(bytes, None, |_| true)?;
    let (w, h) = (samples.width, samples.height);
    let size = length(w as u32, h as u32)?;
    let mut rgba = buffer(size)?;
    crate::paint::fill_zero(&mut rgba, size);
    let pixels = samples.data.chunks_exact(samples.count);
    if pixels.len() != size / 4 {
        return Err(Invalid);
    }
    let color = |p: &[u8]| {
        let rgb = match *p {
            [v] => [v; 3],
            [r, g, b] => [r, g, b],
            [c, m, y, k] => [c, m, y].map(|v| {
                // Adobe's programs write how much of each ink is left out.
                let left = |v: u8| u32::from(if samples.inverted { v } else { 255 - v });
                (left(v) * left(k) / 255) as u8
            }),
            _ => return Err(Invalid),
        };
        Ok([rgb[0], rgb[1], rgb[2], 255])
    };
    let held = held(bytes);
    if held == 1 {
        for (to, p) in rgba.chunks_exact_mut(4).zip(pixels) {
            to.copy_from_slice(&color(p)?);
        }
    } else {
        for (i, p) in pixels.enumerate() {
            let (x, y) = (i % w, i / w);
            let (left, up) = (w - 1 - x, h - 1 - y);
            let at = match held {
                2 => y * w + left,
                3 => up * w + left,
                4 => up * w + x,
                5 => x * h + y,
                6 => x * h + up,
                7 => left * h + up,
                _ => left * h + y,
            } * 4;
            rgba[at..at + 4].copy_from_slice(&color(p)?);
        }
    }
    let (w, h) = if held < 5 { (w, h) } else { (h, w) };
    ImageData::new(w as u32, h as u32, rgba).ok_or(Invalid)
}

/// The values of a picture as they are: gray, red green and blue, or four inks.
pub(crate) struct Samples {
    pub width: usize,
    pub height: usize,
    /// Values of each pixel.
    pub count: usize,
    /// Whether the program that wrote it is one that turns inks round.
    pub inverted: bool,
    pub data: Vec<u8>,
}

/// `transform` says whether the values are light and color, for files that do not say so.
pub(crate) fn decode_samples(
    bytes: &[u8],
    transform: Option<bool>,
    spend: impl Fn(usize) -> bool,
) -> Result<Samples> {
    check_size(bytes)?;
    if !bytes.starts_with(&[0xff, 0xd8]) {
        return Err(Invalid);
    }
    let mut pos = 2;
    let mut quant = [[0u16; 64]; 4];
    let mut dc: [Option<Huffman>; 4] = Default::default();
    let mut ac: [Option<Huffman>; 4] = Default::default();
    let mut comps: Vec<Component> = Vec::new();
    let (mut width, mut height) = (0usize, 0usize);
    let mut restart = 0usize;
    let mut progressive = false;
    let mut adobe_transform: Option<u8> = None;
    let (mut scans, mut visits) = (0usize, 0usize);
    let mut scanned = false;
    loop {
        // Find the next marker.
        while bytes.get(pos).ok_or(Invalid)? != &0xff {
            pos += 1;
        }
        while bytes.get(pos) == Some(&0xff) {
            pos += 1;
        }
        let marker = *bytes.get(pos).ok_or(Invalid)?;
        pos += 1;
        match marker {
            0xd9 => break,
            0x01 | 0xd0..=0xd7 | 0 => continue,
            0xc0..=0xc2 => {
                let s = segment(bytes, &mut pos)?;
                if s.len() < 6 || s[0] != 8 {
                    return Err(Unsupported);
                }
                progressive = marker == 0xc2;
                height = u16::from_be_bytes([s[1], s[2]]) as usize;
                width = u16::from_be_bytes([s[3], s[4]]) as usize;
                let n = s[5] as usize;
                if n != 1 && n != 3 && n != 4 {
                    return Err(Unsupported);
                }
                if s.len() != 6 + 3 * n || !comps.is_empty() || width == 0 || height == 0 {
                    return Err(Invalid);
                }
                for c in s[6..].chunks(3) {
                    let (h, v) = ((c[1] >> 4) as usize, (c[1] & 15) as usize);
                    if !(1..=4).contains(&h) || !(1..=4).contains(&v) || c[2] > 3 {
                        return Err(Invalid);
                    }
                    comps.push(Component {
                        id: c[0],
                        h,
                        v,
                        quant: c[2] as usize,
                        ..Default::default()
                    });
                }
                if !spend(width.saturating_mul(height).saturating_mul(n))
                    || width.saturating_mul(height) > MAX_PIXELS
                {
                    return Err(TooLarge);
                }
                allocate(&mut comps, width, height, bytes.len() - pos)?;
            }
            0xc3 | 0xc5..=0xc7 | 0xc9..=0xcb | 0xcd..=0xcf => return Err(Unsupported),
            0xc4 => {
                let s = segment(bytes, &mut pos)?;
                let mut i = 0;
                while i < s.len() {
                    let (class, id) = (s[i] >> 4, (s[i] & 15) as usize);
                    let counts = s.get(i + 1..i + 17).ok_or(Invalid)?;
                    let total: usize = counts.iter().map(|&c| c as usize).sum();
                    let symbols = s.get(i + 17..i + 17 + total).ok_or(Invalid)?;
                    if id > 3 || class > 1 {
                        return Err(Invalid);
                    }
                    let table = Some(Huffman::new(counts, symbols)?);
                    if class == 0 {
                        dc[id] = table
                    } else {
                        ac[id] = table
                    }
                    i += 17 + total;
                }
            }
            0xdb => {
                let s = segment(bytes, &mut pos)?;
                let mut i = 0;
                while i < s.len() {
                    let (precision, id) = (s[i] >> 4, (s[i] & 15) as usize);
                    if id > 3 || precision > 1 {
                        return Err(Invalid);
                    }
                    i += 1;
                    for &z in &ZIGZAG {
                        let v = if precision == 0 {
                            *s.get(i).ok_or(Invalid)? as u16
                        } else {
                            u16::from_be_bytes([
                                *s.get(i).ok_or(Invalid)?,
                                *s.get(i + 1).ok_or(Invalid)?,
                            ])
                        };
                        i += 1 + precision as usize;
                        quant[id][z] = v;
                    }
                }
            }
            0xdd => {
                let s = segment(bytes, &mut pos)?;
                if s.len() != 2 {
                    return Err(Invalid);
                }
                restart = u16::from_be_bytes([s[0], s[1]]) as usize;
            }
            0xee => {
                let s = segment(bytes, &mut pos)?;
                if s.len() >= 12 && s.starts_with(b"Adobe") {
                    adobe_transform = Some(s[11]);
                }
            }
            0xda => {
                if comps.is_empty() {
                    return Err(Invalid);
                }
                let s = segment(bytes, &mut pos)?;
                let scan = parse_scan(s, &comps, progressive)?;
                scans += 1;
                visits = visits.saturating_add(scan.blocks(&comps));
                if scans > MAX_SCANS || visits > MAX_BLOCK_VISITS {
                    return Err(TooLarge);
                }
                for &(ci, _, _) in &scan.parts {
                    if comps[ci].table.is_none() {
                        comps[ci].table = Some(quant[comps[ci].quant]);
                    }
                }
                pos = decode_scan(
                    bytes,
                    pos,
                    &mut comps,
                    &scan,
                    restart,
                    progressive,
                    &dc,
                    &ac,
                )?;
                scanned = true;
            }
            _ => {
                segment(bytes, &mut pos)?;
            }
        }
    }
    if !scanned {
        return Err(Invalid);
    }
    let planes = comps.iter().map(reconstruct).collect::<Result<Vec<_>>>()?;
    let count = comps.len();
    let mut data = buffer(width * height * count)?;
    let hmax = comps.iter().map(|c| c.h).max().unwrap_or(1);
    let vmax = comps.iter().map(|c| c.v).max().unwrap_or(1);
    let letters = comps.iter().map(|c| c.id).eq(*b"RGB");
    let mixed = match (adobe_transform, count) {
        (Some(kind), _) => kind != 0,
        (None, 3) => transform.unwrap_or(!letters),
        (None, _) => transform.unwrap_or(false),
    };
    // A row of each component, as wide as the picture.
    let mut lines = vec![vec![0u8; width]; count];
    for y in 0..height {
        for ((c, plane), line) in comps.iter().zip(&planes).zip(&mut lines) {
            let row = &plane[(y * c.v / vmax) * c.blocks_w * 8..];
            if c.h == hmax {
                line.copy_from_slice(&row[..width]);
            } else if c.h * 2 == hmax {
                for (two, v) in line.chunks_mut(2).zip(row) {
                    two.fill(*v);
                }
            } else {
                for (x, to) in line.iter_mut().enumerate() {
                    *to = row[x * c.h / hmax];
                }
            }
        }
        if let (true, [first, second, third, ink @ ..]) = (mixed, &mut lines[..]) {
            // Inks are what the light lacks.
            let flip = if ink.is_empty() { 0 } else { 255 };
            for ((a, b), c) in first.iter_mut().zip(second).zip(third) {
                [*a, *b, *c] = rgb([*a, *b, *c]).map(|v| v ^ flip);
            }
        }
        let start = data.len();
        crate::paint::fill_zero(&mut data, start + width * count);
        let out = &mut data[start..];
        match &lines[..] {
            [only] => out.copy_from_slice(only),
            [r, g, b] => {
                for (((to, r), g), b) in out.chunks_exact_mut(3).zip(r).zip(g).zip(b) {
                    to.copy_from_slice(&[*r, *g, *b]);
                }
            }
            _ => {
                for (x, to) in out.chunks_exact_mut(count).enumerate() {
                    for (to, line) in to.iter_mut().zip(&lines) {
                        *to = line[x];
                    }
                }
            }
        }
    }
    Ok(Samples {
        width,
        height,
        count,
        inverted: adobe_transform.is_some(),
        data,
    })
}

/// Sizes every component's coefficient grid from the frame header. `remaining` is the number of
/// bytes after that header: every block of a real image needs at least one bit of them.
fn allocate(comps: &mut [Component], width: usize, height: usize, remaining: usize) -> Result<()> {
    let hmax = comps.iter().map(|c| c.h).max().unwrap_or(1);
    let vmax = comps.iter().map(|c| c.v).max().unwrap_or(1);
    let (mcus_x, mcus_y) = (width.div_ceil(8 * hmax), height.div_ceil(8 * vmax));
    let mut covered = 0usize;
    for c in comps.iter_mut() {
        c.blocks_w = mcus_x * c.h;
        c.blocks_h = mcus_y * c.v;
        c.cover_w = (width * c.h).div_ceil(hmax).div_ceil(8);
        c.cover_h = (height * c.v).div_ceil(vmax).div_ceil(8);
        covered = covered.saturating_add(c.cover_w.saturating_mul(c.cover_h));
    }
    if covered > remaining.saturating_mul(8) {
        return Err(Invalid);
    }
    let mut total = 0usize;
    for c in comps.iter_mut() {
        let len = c
            .blocks_w
            .checked_mul(c.blocks_h)
            .and_then(|n| n.checked_mul(64))
            .ok_or(TooLarge)?;
        total = total.checked_add(len).ok_or(TooLarge)?;
        if total > super::MAX_IMAGE_BYTES / 2 {
            return Err(TooLarge);
        }
        let mut coef = Vec::new();
        coef.try_reserve_exact(len).map_err(|_| TooLarge)?;
        coef.resize(len, 0);
        c.coef = coef;
    }
    Ok(())
}

fn parse_scan(s: &[u8], comps: &[Component], progressive: bool) -> Result<Scan> {
    let n = *s.first().ok_or(Invalid)? as usize;
    if n == 0 || n > comps.len() || s.len() != 4 + 2 * n {
        return Err(Invalid);
    }
    let mut parts = Vec::new();
    for sel in s[1..1 + 2 * n].chunks(2) {
        let ci = comps.iter().position(|c| c.id == sel[0]).ok_or(Invalid)?;
        if sel[1] >> 4 > 3
            || sel[1] & 15 > 3
            || parts.iter().any(|p: &(usize, usize, usize)| p.0 == ci)
        {
            return Err(Invalid);
        }
        parts.push((ci, (sel[1] >> 4) as usize, (sel[1] & 15) as usize));
    }
    let tail = &s[1 + 2 * n..];
    let (ss, se, ah, al) = (
        tail[0] as usize,
        tail[1] as usize,
        (tail[2] >> 4) as u32,
        (tail[2] & 15) as u32,
    );
    if progressive {
        let valid = if ss == 0 {
            se == 0
        } else {
            n == 1 && ss <= se && se <= 63
        };
        if !valid || al > 13 || (ah != 0 && ah != al + 1) {
            return Err(Invalid);
        }
    } else if ss != 0 || se != 63 || ah != 0 || al != 0 {
        return Err(Invalid);
    }
    Ok(Scan {
        parts,
        ss,
        se,
        ah,
        al,
    })
}

/// Decodes one scan's entropy-coded data into the coefficient grids and returns where it ends.
#[allow(clippy::too_many_arguments)]
fn decode_scan(
    bytes: &[u8],
    pos: usize,
    comps: &mut [Component],
    scan: &Scan,
    restart: usize,
    progressive: bool,
    dc: &[Option<Huffman>; 4],
    ac: &[Option<Huffman>; 4],
) -> Result<usize> {
    let mut dec = Decoder {
        bits: Bits {
            data: bytes,
            pos,
            acc: 0,
            count: 0,
            marker: false,
            padded: 0,
        },
        eobrun: 0,
        progressive,
    };
    let single = scan.parts.len() == 1;
    let (units_x, units_y) = if single {
        let c = &comps[scan.parts[0].0];
        (c.cover_w, c.cover_h)
    } else {
        let c = &comps[scan.parts[0].0];
        (c.blocks_w / c.h, c.blocks_h / c.v)
    };
    let mut pred = vec![0i32; scan.parts.len()];
    let mut countdown = restart;
    for uy in 0..units_y {
        for ux in 0..units_x {
            if restart > 0 && countdown == 0 {
                dec.bits.restart()?;
                dec.eobrun = 0;
                pred.iter_mut().for_each(|p| *p = 0);
                countdown = restart;
            }
            for (pi, &(ci, dci, aci)) in scan.parts.iter().enumerate() {
                let c = &mut comps[ci];
                let (bh, bv) = if single { (1, 1) } else { (c.h, c.v) };
                for by in 0..bv {
                    for bx in 0..bh {
                        let (x, y) = (ux * bh + bx, uy * bv + by);
                        let at = (y * c.blocks_w + x) * 64;
                        let block = c.coef.get_mut(at..at + 64).ok_or(Invalid)?;
                        dec.block(
                            scan,
                            block,
                            dc[dci].as_ref(),
                            ac[aci].as_ref(),
                            &mut pred[pi],
                        )?;
                    }
                }
            }
            countdown = countdown.saturating_sub(1);
        }
    }
    Ok(dec.bits.pos)
}

/// Red, green and blue from light and the two color differences.
#[inline]
fn rgb([light, blue, red]: [u8; 3]) -> [u8; 3] {
    let (light, blue, red) = (
        f32::from(light),
        f32::from(blue) - 128.,
        f32::from(red) - 128.,
    );
    // To the nearest number. No sum lies so close below a half that this rounds it up.
    let byte = |v: f32| (v + 0.5) as u8;
    [
        byte(light + 1.402 * red),
        byte(light - 0.344_136 * blue - 0.714_136 * red),
        byte(light + 1.772 * blue),
    ]
}

/// Dequantizes and inverse-transforms a component into a plane of `blocks_w * 8` columns.
fn reconstruct(c: &Component) -> Result<Vec<u8>> {
    let table = c.table.ok_or(Invalid)?;
    let stride = c.blocks_w * 8;
    let mut plane = buffer(stride * c.blocks_h * 8)?;
    plane.resize(stride * c.blocks_h * 8, 0);
    let mut block = [0f32; 64];
    let mut out = [0u8; 64];
    for by in 0..c.blocks_h {
        for bx in 0..c.blocks_w {
            let at = (by * c.blocks_w + bx) * 64;
            for (i, v) in block.iter_mut().enumerate() {
                *v = c.coef[at + i] as f32 * table[i] as f32;
            }
            idct(&block, &mut out);
            for row in 0..8 {
                let to = (by * 8 + row) * stride + bx * 8;
                plane[to..to + 8].copy_from_slice(&out[row * 8..row * 8 + 8]);
            }
        }
    }
    Ok(plane)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The transform as its definition reads, without leaving anything out.
    fn plain_idct(block: &[f32; 64]) -> [u8; 64] {
        let cos = |x: usize, u: usize| {
            let c = if u == 0 {
                std::f32::consts::FRAC_1_SQRT_2
            } else {
                1.
            };
            0.5 * c * ((2 * x + 1) as f32 * u as f32 * std::f32::consts::PI / 16.).cos()
        };
        let row = |y: usize, x: usize| (0..8).fold(0., |s, u| s + cos(x, u) * block[y * 8 + u]);
        std::array::from_fn(|i| {
            let s: f32 = (0..8).fold(0., |s, v| s + cos(i / 8, v) * row(v, i % 8));
            (s + 128.).round().clamp(0., 255.) as u8
        })
    }

    #[test]
    fn blocks_with_few_values_decode_like_full_ones() {
        // Where the last value of the block stands: none, the first one, along each edge, inside
        // and at the far corner.
        for last in [
            None,
            Some(0),
            Some(3),
            Some(24),
            Some(18),
            Some(7),
            Some(56),
            Some(63),
        ] {
            for seed in 1..40_i32 {
                let mut block = [0.; 64];
                for (i, v) in block.iter_mut().enumerate() {
                    if last.is_some_and(|l| i % 8 <= l % 8 && i / 8 <= l / 8) {
                        *v = ((i as i32 * 37 + seed * 101) % 211 - 105) as f32;
                    }
                }
                let mut quick = [0; 64];
                idct(&block, &mut quick);
                assert_eq!(quick, plain_idct(&block), "last value at {last:?}");
            }
        }
    }

    #[test]
    fn a_header_alone_reserves_no_coefficients() {
        let mut comps = vec![Component {
            h: 1,
            v: 1,
            ..Default::default()
        }];
        assert_eq!(allocate(&mut comps, 4_000, 4_000, 16), Err(Invalid));
        assert_eq!(comps[0].coef.capacity(), 0);
    }
}
