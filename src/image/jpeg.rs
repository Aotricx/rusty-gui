//! Baseline sequential JPEG (SOF0/SOF1, 8-bit, Huffman) decoding to RGBA.
//!
//! Grayscale and YCbCr images with any sampling factors, restart intervals and
//! interleaved scans are supported. Progressive, arithmetic-coded, lossless and
//! four-component streams report [`ImageError::Unsupported`].
use super::{ImageData, ImageError::*, Result, buffer, check_size, length};

const ZIGZAG: [usize; 64] = [
    0, 1, 8, 16, 9, 2, 3, 10, 17, 24, 32, 25, 18, 11, 4, 5, 12, 19, 26, 33, 40, 48, 41, 34, 27, 20,
    13, 6, 7, 14, 21, 28, 35, 42, 49, 56, 57, 50, 43, 36, 29, 22, 15, 23, 30, 37, 44, 51, 58, 59,
    52, 45, 38, 31, 39, 46, 53, 60, 61, 54, 47, 55, 62, 63,
];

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
}
impl<'a> Bits<'a> {
    fn bit(&mut self) -> Result<i32> {
        if self.count == 0 {
            let byte = if self.marker {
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
    dc: usize,
    ac: usize,
    /// Decoded samples for the padded MCU grid.
    plane: Vec<u8>,
    stride: usize,
    rows: usize,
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
    let mut tmp = [0f32; 64];
    for y in 0..8 {
        for x in 0..8 {
            let mut s = 0.;
            for u in 0..8 {
                s += cos[x][u] * block[y * 8 + u];
            }
            tmp[y * 8 + x] = s;
        }
    }
    for x in 0..8 {
        for y in 0..8 {
            let mut s = 0.;
            for v in 0..8 {
                s += cos[y][v] * tmp[v * 8 + x];
            }
            out[y * 8 + x] = (s + 128.).round().clamp(0., 255.) as u8;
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

/// Decodes a baseline JPEG into opaque RGBA pixels.
pub fn decode_jpeg(bytes: &[u8]) -> Result<ImageData> {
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
    let mut adobe_transform: Option<u8> = None;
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
            0xc0 | 0xc1 => {
                let s = segment(bytes, &mut pos)?;
                if s.len() < 6 || s[0] != 8 {
                    return Err(Unsupported);
                }
                height = u16::from_be_bytes([s[1], s[2]]) as usize;
                width = u16::from_be_bytes([s[3], s[4]]) as usize;
                let n = s[5] as usize;
                if n != 1 && n != 3 {
                    return Err(Unsupported);
                }
                if s.len() != 6 + 3 * n || !comps.is_empty() {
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
            }
            0xc2 | 0xc3 | 0xc5..=0xc7 | 0xc9..=0xcb | 0xcd..=0xcf => return Err(Unsupported),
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
                    for k in 0..64 {
                        let v = if precision == 0 {
                            *s.get(i).ok_or(Invalid)? as u16
                        } else {
                            u16::from_be_bytes([
                                *s.get(i).ok_or(Invalid)?,
                                *s.get(i + 1).ok_or(Invalid)?,
                            ])
                        };
                        i += 1 + precision as usize;
                        quant[id][ZIGZAG[k]] = v;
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
                if comps.is_empty() || width == 0 || height == 0 {
                    return Err(Invalid);
                }
                let s = segment(bytes, &mut pos)?;
                if s.is_empty() || s[0] as usize != comps.len() || s.len() != 4 + 2 * comps.len() {
                    // Non-interleaved scans are not baseline-sequential single scan.
                    return Err(Unsupported);
                }
                for (i, sel) in s[1..1 + 2 * comps.len()].chunks(2).enumerate() {
                    let at = comps.iter().position(|c| c.id == sel[0]).ok_or(Invalid)?;
                    if at != i || sel[1] >> 4 > 3 || sel[1] & 15 > 3 {
                        return Err(Invalid);
                    }
                    comps[i].dc = (sel[1] >> 4) as usize;
                    comps[i].ac = (sel[1] & 15) as usize;
                }
                length(width as u32, height as u32)?;
                decode_scan(
                    bytes, pos, &mut comps, width, height, restart, &quant, &dc, &ac,
                )?;
                scanned = true;
                break;
            }
            _ => {
                segment(bytes, &mut pos)?;
            }
        }
    }
    if !scanned {
        return Err(Invalid);
    }
    let mut rgba = buffer(length(width as u32, height as u32)?)?;
    let hmax = comps.iter().map(|c| c.h).max().unwrap_or(1);
    let vmax = comps.iter().map(|c| c.v).max().unwrap_or(1);
    let sample = |c: &Component, x: usize, y: usize| -> f32 {
        c.plane[(y * c.v / vmax) * c.stride + x * c.h / hmax] as f32
    };
    let ycc = comps.len() == 3 && adobe_transform != Some(0);
    for y in 0..height {
        for x in 0..width {
            let (r, g, b) = if comps.len() == 1 {
                let v = sample(&comps[0], x, y);
                (v, v, v)
            } else if ycc {
                let (yy, cb, cr) = (
                    sample(&comps[0], x, y),
                    sample(&comps[1], x, y) - 128.,
                    sample(&comps[2], x, y) - 128.,
                );
                (
                    yy + 1.402 * cr,
                    yy - 0.344_136 * cb - 0.714_136 * cr,
                    yy + 1.772 * cb,
                )
            } else {
                (
                    sample(&comps[0], x, y),
                    sample(&comps[1], x, y),
                    sample(&comps[2], x, y),
                )
            };
            rgba.extend_from_slice(&[
                r.round().clamp(0., 255.) as u8,
                g.round().clamp(0., 255.) as u8,
                b.round().clamp(0., 255.) as u8,
                255,
            ]);
        }
    }
    ImageData::new(width as u32, height as u32, rgba).ok_or(Invalid)
}

#[allow(clippy::too_many_arguments)]
fn decode_scan(
    bytes: &[u8],
    pos: usize,
    comps: &mut [Component],
    width: usize,
    height: usize,
    restart: usize,
    quant: &[[u16; 64]; 4],
    dc: &[Option<Huffman>; 4],
    ac: &[Option<Huffman>; 4],
) -> Result<()> {
    let hmax = comps.iter().map(|c| c.h).max().unwrap_or(1);
    let vmax = comps.iter().map(|c| c.v).max().unwrap_or(1);
    // A single-component scan is not interleaved: its MCU is one block.
    let single = comps.len() == 1;
    let (mcu_w, mcu_h) = if single { (8, 8) } else { (8 * hmax, 8 * vmax) };
    let (mcus_x, mcus_y) = if single {
        (width.div_ceil(8), height.div_ceil(8))
    } else {
        (width.div_ceil(mcu_w), height.div_ceil(mcu_h))
    };
    for c in comps.iter_mut() {
        let (bx, by) = if single {
            (mcus_x, mcus_y)
        } else {
            (mcus_x * c.h, mcus_y * c.v)
        };
        c.stride = bx * 8;
        c.rows = by * 8;
        let len = c.stride.checked_mul(c.rows).ok_or(TooLarge)?;
        if len > super::MAX_IMAGE_BYTES {
            return Err(TooLarge);
        }
        c.plane = vec![0; len];
    }
    let mut bits = Bits {
        data: bytes,
        pos,
        acc: 0,
        count: 0,
        marker: false,
    };
    let mut pred = vec![0i32; comps.len()];
    let mut block = [0f32; 64];
    let mut out = [0u8; 64];
    let mut countdown = restart;
    for my in 0..mcus_y {
        for mx in 0..mcus_x {
            if restart > 0 && countdown == 0 {
                bits.restart()?;
                pred.iter_mut().for_each(|p| *p = 0);
                countdown = restart;
            }
            for (ci, c) in comps.iter_mut().enumerate() {
                let (dct, act) = (
                    dc[c.dc].as_ref().ok_or(Invalid)?,
                    ac[c.ac].as_ref().ok_or(Invalid)?,
                );
                let q = &quant[c.quant];
                let (bh, bv) = if single { (1, 1) } else { (c.h, c.v) };
                for by in 0..bv {
                    for bxi in 0..bh {
                        block.fill(0.);
                        let t = bits.decode(dct)? as u32;
                        pred[ci] += bits.extend(t)?;
                        block[0] = (pred[ci] * q[0] as i32) as f32;
                        let mut k = 1;
                        while k < 64 {
                            let rs = bits.decode(act)?;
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
                            let z = ZIGZAG[k];
                            block[z] = (bits.extend(size)? * q[z] as i32) as f32;
                            k += 1;
                        }
                        idct(&block, &mut out);
                        let (x0, y0) = ((mx * bh + bxi) * 8, (my * bv + by) * 8);
                        for row in 0..8 {
                            let at = (y0 + row) * c.stride + x0;
                            c.plane[at..at + 8].copy_from_slice(&out[row * 8..row * 8 + 8]);
                        }
                    }
                }
            }
            countdown = countdown.saturating_sub(1);
        }
    }
    Ok(())
}
