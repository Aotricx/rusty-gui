//! PNG chunk validation, filter reversal, and 8-bit sample expansion.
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

/// Decodes non-interlaced, 8-bit PNG (gray, gray-alpha, RGB, RGBA or indexed),
/// including palette and color-key transparency. Verifies chunk CRCs and Adler-32.
pub fn decode_png(bytes: &[u8]) -> Result<ImageData> {
    check_size(bytes)?;
    let mut chunks = Chunks(bytes.strip_prefix(b"\x89PNG\r\n\x1a\n").ok_or(Invalid)?);
    let (tag, header) = chunks.read()?;
    if tag != b"IHDR" || header.len() != 13 {
        return Err(Invalid);
    }
    let (w, h) = (word(&header[..4])?, word(&header[4..8])?);
    let len = length(w, h)?;
    if header[8] != 8 || header[10..] != [0, 0, 0] {
        return Err(Unsupported);
    }
    let kind = header[9];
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
                match kind {
                    0 if data.len() == 2 && data[0] == 0 => (),
                    2 if data.len() == 6 && data.iter().step_by(2).all(|&b| b == 0) => (),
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
                if !started || !data.is_empty() || !chunks.0.is_empty() {
                    return Err(Invalid);
                }
                break;
            }
            _ if tag[0].is_ascii_uppercase() => return Err(Unsupported),
            _ => (),
        }
    }
    let stride = 1 + w as usize * channels;
    let mut raw = inflate(&compressed, stride * h as usize)?;
    drop(compressed);
    unfilter(&mut raw, stride, channels)?;
    let mut pixels = buffer(len)?;
    for row in raw.chunks_exact(stride) {
        for p in row[1..].chunks_exact(channels) {
            let rgba = match kind {
                0 => [p[0], p[0], p[0], if alpha == [0, p[0]] { 0 } else { 255 }],
                2 => [
                    p[0],
                    p[1],
                    p[2],
                    if alpha == [0, p[0], 0, p[1], 0, p[2]] {
                        0
                    } else {
                        255
                    },
                ],
                3 => {
                    let index = usize::from(p[0]);
                    let rgb = palette.get(index * 3..index * 3 + 3).ok_or(Invalid)?;
                    [
                        rgb[0],
                        rgb[1],
                        rgb[2],
                        alpha.get(index).copied().unwrap_or(255),
                    ]
                }
                4 => [p[0], p[0], p[0], p[1]],
                _ => [p[0], p[1], p[2], p[3]],
            };
            pixels.extend_from_slice(&rgba);
        }
    }
    ImageData::new(w, h, pixels).ok_or(Invalid)
}
