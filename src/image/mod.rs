//! Bounded decoders for portable pixmaps, Windows bitmaps, GIF, non-interlaced PNG,
//! and baseline and progressive JPEG.
//! Input and RGBA output are each limited to [`MAX_IMAGE_BYTES`].
mod gif;
mod inflate;
mod jpeg;
mod png;

pub use crate::scene::{ImageData, MAX_IMAGE_BYTES};
use ImageError::*;
pub use gif::{GifDecoder, GifFrame, decode_gif};
pub(crate) use inflate::inflate_open;
pub use jpeg::decode_jpeg;
pub(crate) use jpeg::decode_samples;
pub use png::decode_png;

/// Reason an image could not be decoded.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ImageError {
    /// Missing bytes, inconsistent metadata, or corrupt pixel data.
    Invalid,
    /// Unrecognized format or unsupported encoding feature.
    Unsupported,
    /// Dimensions, allocation, or stream exceeds a safety limit.
    TooLarge,
}
impl std::fmt::Display for ImageError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Invalid => "invalid image",
            Unsupported => "unsupported image format",
            TooLarge => "image exceeds safety limits",
        })
    }
}
impl std::error::Error for ImageError {}
type Result<T> = std::result::Result<T, ImageError>;

fn check_size(bytes: &[u8]) -> Result<()> {
    if bytes.len() > MAX_IMAGE_BYTES {
        Err(TooLarge)
    } else {
        Ok(())
    }
}
fn length(w: u32, h: u32) -> Result<usize> {
    if w == 0 || h == 0 {
        return Err(Invalid);
    }
    ImageData::byte_len(w, h).ok_or(TooLarge)
}
fn buffer(len: usize) -> Result<Vec<u8>> {
    let mut pixels = Vec::new();
    pixels.try_reserve_exact(len).map_err(|_| TooLarge)?;
    Ok(pixels)
}
/// Detects the image format from the file signature. For GIFs this decodes only the first frame.
pub fn decode(bytes: &[u8]) -> Result<ImageData> {
    match bytes {
        [b'P', b'3' | b'6', ..] => decode_ppm(bytes),
        [b'G', b'I', b'F', ..] => {
            let mut decoder = decode_gif(bytes)?;
            let frame = decoder.next_frame()?.ok_or(Invalid)?;
            decoder.has_next_frame()?;
            drop(decoder);
            Ok(std::sync::Arc::unwrap_or_clone(frame.image))
        }
        [b'B', b'M', ..] => decode_bmp(bytes),
        [137, b'P', b'N', b'G', ..] => decode_png(bytes),
        [0xff, 0xd8, 0xff, ..] => decode_jpeg(bytes),
        _ => Err(Unsupported),
    }
}

struct Ppm<'a>(&'a [u8]);
impl Ppm<'_> {
    fn whitespace(&mut self) {
        loop {
            self.0 = self.0.trim_ascii_start();
            if !self.0.starts_with(b"#") {
                break;
            }
            let end = self
                .0
                .iter()
                .position(|&b| b == b'\n' || b == b'\r')
                .unwrap_or(self.0.len());
            self.0 = &self.0[end..];
        }
    }
    fn number(&mut self) -> Result<u32> {
        self.whitespace();
        let end = self.0.iter().take_while(|v| v.is_ascii_digit()).count();
        let (digits, rest) = self.0.split_at(end);
        self.0 = rest;
        std::str::from_utf8(digits)
            .map_err(|_| Invalid)?
            .parse()
            .map_err(|_| Invalid)
    }
}
/// Decodes a single P3 or P6 image, including big-endian 16-bit P6 samples.
pub fn decode_ppm(bytes: &[u8]) -> Result<ImageData> {
    check_size(bytes)?;
    let binary = match bytes.get(..2) {
        Some(b"P3") => false,
        Some(b"P6") => true,
        _ => return Err(Unsupported),
    };
    if !bytes.get(2).is_some_and(u8::is_ascii_whitespace) {
        return Err(Invalid);
    }
    let mut src = Ppm(&bytes[2..]);
    let (w, h, max) = (src.number()?, src.number()?, src.number()?);
    if !(1..=65535).contains(&max) {
        return Err(Invalid);
    }
    let len = length(w, h)?;
    let step = if max > 255 { 2 } else { 1 };
    let samples = len / 4 * 3;
    if binary {
        // Exactly one delimiter. The first pixel can itself be whitespace or '#'.
        let (sep, rest) = src.0.split_first().ok_or(Invalid)?;
        if !sep.is_ascii_whitespace() {
            return Err(Invalid);
        }
        src.0 = if *sep == b'\r' && rest.len() == samples * step + 1 {
            rest.strip_prefix(b"\n").ok_or(Invalid)?
        } else {
            rest
        };
        if src.0.len() != samples * step {
            return Err(Invalid);
        }
    } else if src.0.len() < samples * 2 {
        return Err(Invalid);
    }
    let mut pixels = buffer(len)?;
    for _ in 0..len / 4 {
        for _ in 0..3 {
            let v = if binary {
                let (bytes, rest) = src.0.split_at(step);
                src.0 = rest;
                if step == 1 {
                    u32::from(bytes[0])
                } else {
                    u32::from(u16::from_be_bytes([bytes[0], bytes[1]]))
                }
            } else {
                src.number()?
            };
            if v > max {
                return Err(Invalid);
            }
            pixels.push(((v * 255 + max / 2) / max) as u8);
        }
        pixels.push(255);
    }
    src.whitespace();
    if !src.0.is_empty() {
        return Err(Invalid);
    }
    ImageData::new(w, h, pixels).ok_or(Invalid)
}

/// Decodes uncompressed 24-bit BGR and 32-bit BGRA or RGBA Windows bitmaps.
/// Positive heights are bottom-up. A fourth byte is treated as straight alpha.
pub fn decode_bmp(bytes: &[u8]) -> Result<ImageData> {
    check_size(bytes)?;
    if !bytes.starts_with(b"BM") {
        return Err(Unsupported);
    }
    if bytes.len() < 54 {
        return Err(Invalid);
    }
    let word = |i: usize| u32::from_le_bytes([bytes[i], bytes[i + 1], bytes[i + 2], bytes[i + 3]]);
    let size = word(2) as usize;
    let offset = word(10) as usize;
    let header = word(14) as usize;
    if !matches!(header, 40 | 52 | 56 | 108 | 124) {
        return Err(Unsupported);
    }
    if offset < 14 + header || size > bytes.len() || word(26) & 0xffff != 1 {
        return Err(Invalid);
    }
    let w = word(18);
    let signed = word(22) as i32;
    let h = signed.unsigned_abs();
    let len = length(w, h)?;
    let bpp = match word(26) >> 16 {
        24 => 3,
        32 => 4,
        _ => return Err(Unsupported),
    };
    // BI_RGB uses BGR(A). BI_BITFIELDS and BI_ALPHABITFIELDS describe
    // channel order via masks after the 40-byte base header.
    let (red, blue, alpha) = match word(30) {
        0 => (2, 0, bpp == 4),
        compression @ (3 | 6) if bpp == 4 => {
            if offset < 66 || offset > size {
                return Err(Invalid);
            }
            let (r, b) = match [word(54), word(58), word(62)] {
                [0xff, 0xff00, 0xff0000] => (0, 2),
                [0xff0000, 0xff00, 0xff] => (2, 0),
                _ => return Err(Unsupported),
            };
            let a = if header >= 56 || (header == 40 && offset >= 70) {
                word(66)
            } else {
                0
            };
            if a != 0xff000000 && (a != 0 || compression == 6) {
                return Err(Unsupported);
            }
            (r, b, a != 0)
        }
        _ => return Err(Unsupported),
    };
    let stride = (w as usize * bpp).next_multiple_of(4);
    let total = stride * h as usize;
    if offset.checked_add(total).ok_or(TooLarge)? > size
        || (word(34) != 0 && word(34) as usize != total)
    {
        return Err(Invalid);
    }
    let mut pixels = buffer(len)?;
    for y in 0..h as usize {
        let row = if signed < 0 { y } else { h as usize - y - 1 };
        let start = offset + row * stride;
        for p in bytes[start..start + w as usize * bpp].chunks_exact(bpp) {
            pixels.extend_from_slice(&[p[red], p[1], p[blue], if alpha { p[3] } else { 255 }]);
        }
    }
    ImageData::new(w, h, pixels).ok_or(Invalid)
}
