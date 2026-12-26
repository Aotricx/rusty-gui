//! PNG chunk validation, filter reversal, interlacing and expansion of every sample size to 8 bits.
use super::{ImageData, ImageError::*, Result, buffer, check_size, inflate::inflate, length};

fn word(bytes: &[u8]) -> Result<u32> {
    Ok(u32::from_be_bytes(bytes.try_into().map_err(|_| Invalid)?))
}
struct Chunks<'a>(&'a [u8]);
impl<'a> Chunks<'a> {
    fn read(&mut self) -> Result<(&'a [u8], &'a [u8])> {
        let len = word(self.0.get(..4).ok_or(Invalid)?)? as usize;
        let chunk = self
            .0
            .get(..len.checked_add(12).ok_or(TooLarge)?)
            .ok_or(Invalid)?;
        let tag = &chunk[4..8];
        if !tag.iter().all(u8::is_ascii_alphabetic)
            || !tag[2].is_ascii_uppercase()
            || crate::png::crc32(&chunk[4..8 + len]) != word(&chunk[8 + len..])?
        {
            return Err(Invalid);
        }
        self.0 = &self.0[chunk.len()..];
        Ok((tag, &chunk[8..8 + len]))
    }
}
fn paeth(a: u8, b: u8, c: u8) -> u8 {
    let p = i16::from(a) + i16::from(b) - i16::from(c);
    let [da, db, dc] = [a, b, c].map(|v| (p - i16::from(v)).abs());
    if da <= db && da <= dc {
        a
    } else if db <= dc {
        b
    } else {
        c
    }
}
fn unfilter(bytes: &mut [u8], stride: usize, channels: usize) -> Result<()> {
    for start in (0..bytes.len()).step_by(stride) {
        let filter = bytes[start];
        for i in start + 1..start + stride {
            let left = i > start + channels;
            let a = if left { bytes[i - channels] } else { 0 };
            let b = if start > 0 { bytes[i - stride] } else { 0 };
            let c = if left && start > 0 {
                bytes[i - stride - channels]
            } else {
                0
            };
            let predictor = match filter {
                0 => 0,
                1 => a,
                2 => b,
                3 => ((u16::from(a) + u16::from(b)) / 2) as u8,
                4 => paeth(a, b, c),
                _ => return Err(Invalid),
            };
            bytes[i] = bytes[i].wrapping_add(predictor);
        }
    }
    Ok(())
}

/// The first column, first row, column step and row step of each interlacing pass.
const ADAM7: [[u32; 4]; 7] = [
    [0, 0, 8, 8],
    [4, 0, 8, 8],
    [0, 4, 4, 8],
    [2, 0, 4, 4],
    [0, 2, 2, 4],
    [1, 0, 2, 2],
    [0, 1, 1, 2],
];

/// Sample `i` of a row without its filter byte, as it was stored.
fn sample(row: &[u8], i: usize, depth: u8) -> u16 {
    match depth {
        8 => row[i].into(),
        16 => u16::from_be_bytes([row[2 * i], row[2 * i + 1]]),
        _ => {
            let depth = usize::from(depth);
            let shift = 8 - depth - i * depth % 8;
            u16::from(row[i * depth / 8] >> shift) & ((1 << depth) - 1)
        }
    }
}

/// A sample of `depth` bits spread over 8, to the nearest value.
fn to_8_bits(v: u16, depth: u8) -> u8 {
    if depth == 8 {
        return v as u8;
    }
    let max = (1u32 << depth) - 1;
    ((u32::from(v) * 255 + max / 2) / max) as u8
}

/// Decodes PNG of every color type (gray, gray-alpha, RGB, RGBA or indexed), sample size and
/// interlacing, including palette and color-key transparency. Samples of 16 bits are rounded to
/// 8. Verifies chunk CRCs and Adler-32.
pub fn decode_png(bytes: &[u8]) -> Result<ImageData> {
    check_size(bytes)?;
    let mut chunks = Chunks(bytes.strip_prefix(b"\x89PNG\r\n\x1a\n").ok_or(Invalid)?);
    let (tag, header) = chunks.read()?;
    if tag != b"IHDR" || header.len() != 13 {
        return Err(Invalid);
    }
    let (w, h) = (word(&header[..4])?, word(&header[4..8])?);
    let len = length(w, h)?;
    let (depth, kind) = (header[8], header[9]);
    let known = match kind {
        0 => matches!(depth, 1 | 2 | 4 | 8 | 16),
        3 => matches!(depth, 1 | 2 | 4 | 8),
        _ => matches!(depth, 8 | 16),
    };
    if !known || header[10..12] != [0, 0] || header[12] > 1 {
        return Err(Unsupported);
    }
    let channels = match kind {
        0 | 3 => 1,
        2 => 3,
        4 => 2,
        6 => 4,
        _ => return Err(Unsupported),
    };
    let mut compressed = Vec::new();
    let (mut started, mut ended) = (false, false);
    let mut palette: &[u8] = &[];
    let mut alpha: &[u8] = &[];
    loop {
        let (tag, data) = chunks.read()?;
        if started && tag != b"IDAT" {
            ended = true;
        }
        match tag {
            b"PLTE" => {
                if started
                    || !palette.is_empty()
                    || !alpha.is_empty()
                    || matches!(kind, 0 | 4)
                    || data.is_empty()
                    || data.len() > 768
                    || data.len() % 3 != 0
                {
                    return Err(Invalid);
                }
                palette = data;
            }
            b"tRNS" => {
                if started || !alpha.is_empty() || data.is_empty() {
                    return Err(Invalid);
                }
                let fits = |s: &[u8]| depth == 16 || u16::from_be_bytes([s[0], s[1]]) >> depth == 0;
                match kind {
                    0 if data.len() == 2 && fits(data) => (),
                    2 if data.len() == 6 && data.chunks_exact(2).all(fits) => (),
                    3 if data.len() <= palette.len() / 3 => (),
                    _ => return Err(Invalid),
                }
                alpha = data;
            }
            b"IDAT" => {
                if ended || (kind == 3 && palette.is_empty()) {
                    return Err(Invalid);
                }
                started = true;
                compressed.try_reserve(data.len()).map_err(|_| TooLarge)?;
                compressed.extend_from_slice(data);
            }
            b"IEND" => {
                // What follows is no part of the picture, such as the rest of a larger file that a
                // screenshot was cut from.
                if !started || !data.is_empty() {
                    return Err(Invalid);
                }
                break;
            }
            _ if tag[0].is_ascii_uppercase() => return Err(Unsupported),
            _ => (),
        }
    }
    let whole = [[0, 0, 1, 1]];
    let passes: &[[u32; 4]] = if header[12] == 1 { &ADAM7 } else { &whole };
    // The size of a pass in pixels, and its bytes in a row with the filter byte.
    let part = |&[x, y, dx, dy]: &[u32; 4]| {
        let size = (
            w.saturating_sub(x).div_ceil(dx),
            h.saturating_sub(y).div_ceil(dy),
        );
        let bits = size.0 as usize * channels * usize::from(depth);
        (size.0 as usize, size.1 as usize, 1 + bits.div_ceil(8))
    };
    let total = passes.iter().map(part).filter(|p| p.0 > 0);
    let mut raw = inflate(
        &compressed,
        total.map(|(_, rows, stride)| stride * rows).sum(),
    )?;
    drop(compressed);
    let key: Vec<u16> = match kind {
        3 => Vec::new(),
        _ => alpha
            .chunks_exact(2)
            .map(|s| u16::from_be_bytes([s[0], s[1]]))
            .collect(),
    };
    let pixel = |row: &[u8], x: usize| -> Result<[u8; 4]> {
        let mut p = [0; 4];
        for (i, p) in p[..channels].iter_mut().enumerate() {
            *p = sample(row, x * channels + i, depth);
        }
        let shown = if !key.is_empty() && key == p[..channels] {
            0
        } else {
            255
        };
        if kind == 3 {
            let index = usize::from(p[0]);
            let rgb = palette.get(index * 3..index * 3 + 3).ok_or(Invalid)?;
            return Ok([
                rgb[0],
                rgb[1],
                rgb[2],
                alpha.get(index).copied().unwrap_or(255),
            ]);
        }
        let [a, b, c, d] = p.map(|v| to_8_bits(v, depth));
        Ok(match kind {
            0 => [a, a, a, shown],
            2 => [a, b, c, shown],
            4 => [a, a, a, b],
            _ => [a, b, c, d],
        })
    };
    let mut pixels = buffer(len)?;
    if passes.len() > 1 {
        pixels.resize(len, 0);
    }
    let mut rest = &mut raw[..];
    for pass in passes {
        let (columns, rows, stride) = part(pass);
        if columns == 0 {
            continue;
        }
        let (bytes, after) = rest.split_at_mut(stride * rows);
        rest = after;
        unfilter(bytes, stride, (channels * usize::from(depth)).div_ceil(8))?;
        for (y, row) in bytes.chunks_exact(stride).enumerate() {
            if passes.len() == 1 {
                for x in 0..columns {
                    pixels.extend_from_slice(&pixel(&row[1..], x)?);
                }
                continue;
            }
            let [x0, y0, dx, dy] = pass.map(|v| v as usize);
            let line = (y0 + y * dy) * w as usize + x0;
            for x in 0..columns {
                let at = (line + x * dx) * 4;
                pixels[at..at + 4].copy_from_slice(&pixel(&row[1..], x)?);
            }
        }
    }
    ImageData::new(w, h, pixels).ok_or(Invalid)
}
