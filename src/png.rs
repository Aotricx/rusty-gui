//! Zero-dependency pure-Rust PNG encoder for headless widget snapshots and visual verification.

use std::fs;
use std::io;
use std::path::Path;

use crate::paint::Pixmap;

/// Encodes an RGBA8 buffer into valid PNG bytes. Only what repeats the pixel beside it or above it
/// is packed, which takes most of a drawn window away and is no slower than writing all of it.
#[must_use]
pub fn encode_png(width: u32, height: u32, rgba: &[u8]) -> Vec<u8> {
    let quick = encode_with(width, height, rgba, UP, repeats);
    // Noise has no repeats, and is shorter as it is.
    if quick.len() > rgba.len() + rgba.len() / 1024 + 128 {
        return encode_with(width, height, rgba, NONE, stored);
    }
    quick
}

/// Like [`encode_png`], but looks for everything that repeats: a smaller file that takes longer to
/// write. For images a person keeps, not for every frame.
pub(crate) fn encode_png_compressed(width: u32, height: u32, rgba: &[u8]) -> Vec<u8> {
    encode_with(width, height, rgba, NONE, crate::crypto::zlib_encode)
}

/// The filters of PNG used here: the bytes as they are, or less those of the row above.
const NONE: u8 = 0;
const UP: u8 = 2;

/// The bits of the fixed code of DEFLATE for one byte, first bit lowest, and how many they are.
const LITERALS: [(u16, u8); 256] = {
    let mut table = [(0, 0); 256];
    let mut i = 0;
    while i < 256 {
        table[i] = if i < 144 {
            ((0x30 + i as u16).reverse_bits() >> 8, 8)
        } else {
            ((0x190 + i as u16 - 144).reverse_bits() >> 7, 9)
        };
        i += 1;
    }
    table
};

/// Collects bits, lowest first.
struct Bits {
    out: Vec<u8>,
    held: u64,
    count: u32,
}
impl Bits {
    fn put(&mut self, bits: u64, count: u32) {
        self.held |= bits << self.count;
        self.count += count;
        if self.count >= 32 {
            self.out
                .extend_from_slice(&(self.held as u32).to_le_bytes());
            self.held >>= 32;
            self.count -= 32;
        }
    }

    fn byte(&mut self, byte: u8) {
        let (bits, count) = LITERALS[usize::from(byte)];
        self.put(u64::from(bits), u32::from(count));
    }

    /// Repeats the pixel before this place for `len` bytes, 3 to 258 of them.
    fn repeat(&mut self, len: usize) {
        let (symbol, extra, count) = match len {
            258 => (285, 0, 0),
            3..=10 => (254 + len, 0, 0),
            _ => {
                // Four symbols share a number of extra bits, from 11 on.
                let past = len - 3;
                let count = past.ilog2() - 2;
                (
                    257 + 4 * count as usize + (past >> count),
                    past & ((1 << count) - 1),
                    count,
                )
            }
        };
        if symbol < 280 {
            self.put(u64::from((symbol as u16 - 256).reverse_bits() >> 9), 7);
        } else {
            let code = 0xc0 + symbol as u16 - 280;
            self.put(u64::from(code.reverse_bits() >> 8), 8);
        }
        self.put(extra as u64, count);
        // Distance 4 is symbol 3 of five bits: 00011, highest bit first.
        self.put(0b11000, 5);
    }
}

/// How many bytes from `at` on equal the byte four places before them.
fn repeated(raw: &[u8], at: usize) -> usize {
    let (now, before) = (&raw[at..], &raw[at - 4..]);
    let mut len = 0;
    for (a, b) in now.chunks_exact(8).zip(before.chunks_exact(8)) {
        let differ = a
            .iter()
            .zip(b)
            .fold(0, |all, (a, b)| all << 8 | u64::from(a ^ b));
        if differ != 0 {
            return len + (differ.leading_zeros() / 8) as usize;
        }
        len += 8;
    }
    len + now[len..]
        .iter()
        .zip(&before[len..])
        .take_while(|(a, b)| a == b)
        .count()
}

/// Packs `raw` into a zlib stream that knows one kind of repeat: the pixel before.
fn repeats(raw: &[u8]) -> Vec<u8> {
    let mut bits = Bits {
        out: Vec::with_capacity(raw.len() / 16 + 64),
        held: 0,
        count: 0,
    };
    bits.out.extend_from_slice(&[0x78, 0x01]);
    // The only block, with the fixed code.
    bits.put(0b011, 3);
    let mut at = 0;
    while at < raw.len() {
        let mut run = if at < 4 { 0 } else { repeated(raw, at) };
        if run < 4 {
            // The byte that ended the run differs, so the search can go on behind it.
            for &byte in &raw[at..(at + run + 1).min(raw.len())] {
                bits.byte(byte);
            }
            at += run + 1;
            continue;
        }
        at += run;
        while run >= 258 {
            bits.repeat(258);
            run -= 258;
        }
        if run >= 3 {
            bits.repeat(run);
        } else {
            for &byte in &raw[at - run..at] {
                bits.byte(byte);
            }
        }
    }
    // The end of the block, and zeros up to a whole byte.
    bits.put(0, 7);
    let left = bits.held.to_le_bytes();
    bits.out
        .extend_from_slice(&left[..bits.count.div_ceil(8) as usize]);
    bits.out.extend_from_slice(&adler32(raw).to_be_bytes());
    bits.out
}

/// Wraps `raw` in a zlib stream with stored DEFLATE blocks.
fn stored(raw: &[u8]) -> Vec<u8> {
    let mut zlib = Vec::with_capacity(raw.len() + (raw.len() / 65535 + 1) * 5 + 6);
    zlib.push(0x78); // CMF: 32K window, deflate
    zlib.push(0x01); // FLG: no preset dict, FCHECK valid for 0x7801 % 31 == 0

    let mut offset = 0usize;
    while offset < raw.len() {
        let chunk_len = (raw.len() - offset).min(65535);
        let is_final = offset + chunk_len == raw.len();
        zlib.push(if is_final { 0x01 } else { 0x00 });
        let len = chunk_len as u16;
        let nlen = !len;
        zlib.extend_from_slice(&len.to_le_bytes());
        zlib.extend_from_slice(&nlen.to_le_bytes());
        zlib.extend_from_slice(&raw[offset..offset + chunk_len]);
        offset += chunk_len;
    }
    if raw.is_empty() {
        zlib.extend_from_slice(&[0x01, 0x00, 0x00, 0xFF, 0xFF]);
    }
    let adler = adler32(raw);
    zlib.extend_from_slice(&adler.to_be_bytes());
    zlib
}

fn encode_with(
    width: u32,
    height: u32,
    rgba: &[u8],
    filter: u8,
    pack: fn(&[u8]) -> Vec<u8>,
) -> Vec<u8> {
    let Some(len) = crate::scene::ImageData::byte_len(width, height) else {
        return Vec::new();
    };
    if len == 0 {
        return Vec::new();
    }
    let mut out = Vec::new();
    // PNG signature.
    out.extend_from_slice(&[137, 80, 78, 71, 13, 10, 26, 10]);

    // IHDR chunk: 8-bit truecolor with alpha (color type 6).
    let mut ihdr = [0u8; 13];
    ihdr[0..4].copy_from_slice(&width.to_be_bytes());
    ihdr[4..8].copy_from_slice(&height.to_be_bytes());
    ihdr[8] = 8; // bit depth
    ihdr[9] = 6; // RGBA
    ihdr[10] = 0; // deflate
    ihdr[11] = 0; // standard filter
    ihdr[12] = 0; // no interlace
    write_chunk(&mut out, b"IHDR", &ihdr);

    // Raw scanlines, each behind the number of its filter.
    let row_bytes = (width as usize) * 4;
    let mut raw = Vec::with_capacity((row_bytes + 1) * (height as usize));
    for y in 0..(height as usize) {
        raw.push(filter);
        let from = raw.len();
        let start = y * row_bytes;
        let end = (start + row_bytes).min(rgba.len());
        if start < rgba.len() {
            raw.extend_from_slice(&rgba[start..end]);
            let missing = row_bytes.saturating_sub(end - start);
            raw.resize(raw.len() + missing, 0);
        } else {
            raw.resize(raw.len() + row_bytes, 0);
        }
        if filter == UP && y > 0 {
            // A row the caller left out counts as zeros.
            let above = rgba.get(start - row_bytes..).unwrap_or_default();
            for (byte, above) in raw[from..].iter_mut().zip(above) {
                *byte = byte.wrapping_sub(*above);
            }
        }
    }

    write_chunk(&mut out, b"IDAT", &pack(&raw));
    write_chunk(&mut out, b"IEND", &[]);
    out
}

/// Like [`encode_png`], but an image that cannot be encoded is an error rather than an empty
/// vector.
///
/// # Errors
/// [`io::ErrorKind::InvalidInput`] when either side is zero or over 32768, or the pixels would
/// exceed [`MAX_IMAGE_BYTES`](crate::scene::MAX_IMAGE_BYTES).
pub fn try_encode_png(width: u32, height: u32, rgba: &[u8]) -> io::Result<Vec<u8>> {
    let bytes = encode_png(width, height, rgba);
    if bytes.is_empty() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "image is empty or too large to encode",
        ));
    }
    Ok(bytes)
}

/// Encodes tightly packed RGBA8 bytes, returning an empty vector on invalid input.
#[must_use]
pub fn encode_rgba(width: u32, height: u32, rgba: &[u8]) -> Vec<u8> {
    if crate::scene::ImageData::byte_len(width, height) != Some(rgba.len()) {
        return Vec::new();
    }
    encode_png(width, height, rgba)
}

/// Writes a `Pixmap` directly to disk as a PNG image.
pub fn write_png(path: impl AsRef<Path>, pixmap: &Pixmap) -> io::Result<()> {
    if let Some(parent) = path.as_ref().parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent)?;
        }
    }
    let bytes = encode_rgba(pixmap.width, pixmap.height, &pixmap.data);
    if bytes.is_empty() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "invalid pixmap",
        ));
    }
    fs::write(path, bytes)
}

fn write_chunk(out: &mut Vec<u8>, chunk_type: &[u8; 4], data: &[u8]) {
    out.extend_from_slice(&(data.len() as u32).to_be_bytes());
    out.extend_from_slice(chunk_type);
    out.extend_from_slice(data);
    let crc = crc32(&out[out.len() - data.len() - 4..]);
    out.extend_from_slice(&crc.to_be_bytes());
}

/// Byte-at-a-time remainders of the reflected IEEE polynomial.
const CRC_TABLE: [u32; 256] = {
    let mut table = [0; 256];
    let mut i = 0;
    while i < 256 {
        let mut crc = i as u32;
        let mut bit = 0;
        while bit < 8 {
            crc = if crc & 1 != 0 {
                (crc >> 1) ^ 0xEDB8_8320
            } else {
                crc >> 1
            };
            bit += 1;
        }
        table[i] = crc;
        i += 1;
    }
    table
};

pub(crate) fn crc32(bytes: &[u8]) -> u32 {
    !bytes.iter().fold(0xFFFF_FFFF_u32, |crc, &b| {
        (crc >> 8) ^ CRC_TABLE[usize::from(crc as u8 ^ b)]
    })
}

pub(crate) fn adler32(bytes: &[u8]) -> u32 {
    const MOD: u32 = 65521;
    // The most bytes both sums take before either can overflow 32 bits.
    const RUN: usize = 5552;
    let mut s1 = 1_u32;
    let mut s2 = 0_u32;
    for run in bytes.chunks(RUN) {
        for &b in run {
            s1 += u32::from(b);
            s2 += s1;
        }
        s1 %= MOD;
        s2 %= MOD;
    }
    (s2 << 16) | s1
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn checksums_match_their_published_values() {
        assert_eq!(crc32(b"123456789"), 0xCBF4_3926);
        assert_eq!(crc32(b""), 0);
        assert_eq!(adler32(b"Wikipedia"), 0x11E6_0398);
        // Longer than one unreduced run, at the largest byte value.
        let long = vec![255_u8; 100_000];
        let (mut s1, mut s2) = (1_u64, 0_u64);
        for &b in &long {
            s1 = (s1 + u64::from(b)) % 65521;
            s2 = (s2 + s1) % 65521;
        }
        assert_eq!(u64::from(adler32(&long)), s2 << 16 | s1);
    }

    #[test]
    fn what_repeats_is_packed_and_every_pixel_comes_back() {
        let decode = |png: &[u8]| {
            crate::decode_png(png)
                .map(|image| image.rgba().to_vec())
                .ok()
        };
        // Runs of every length around the limits of the format, between bytes of every size.
        let mut seed = 7_u32;
        let mut noise = || {
            seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12345);
            (seed >> 16) as u8
        };
        for width in (1..70).chain([127, 128, 129, 130, 193, 257, 258]) {
            let mut rgba = Vec::new();
            for run in 0..width as usize * 6 {
                let pixel = [noise(), noise(), noise(), 255];
                rgba.extend(pixel.repeat(1 + run % 67));
            }
            rgba.truncate(width as usize * 6 * 4);
            assert_eq!(
                decode(&encode_png(width, 6, &rgba)),
                Some(rgba),
                "{width} wide"
            );
        }
        // One color with a line of text-like pixels, as most of a window is.
        let (width, height) = (1_440, 900);
        let mut window = [250, 250, 250, 255].repeat(width * height);
        for byte in &mut window[width * 4 * 400..width * 4 * 410] {
            *byte = noise();
        }
        let png = encode_png(width as u32, height as u32, &window);
        assert!(png.len() * 20 < window.len(), "{} bytes", png.len());
        assert_eq!(decode(&png), Some(window));
        // Noise stays as it is, instead of growing.
        let grain: Vec<u8> = (0..64 * 64 * 4).map(|_| noise()).collect();
        let png = encode_png(64, 64, &grain);
        assert!(png.len() < grain.len() + 200, "{} bytes", png.len());
        assert_eq!(decode(&png), Some(grain));
    }

    #[test]
    fn an_image_too_large_to_encode_is_an_error_not_an_empty_file() {
        let rgba = [0; 4];
        let err = try_encode_png(9_000, 9_000, &rgba).map_err(|e| e.kind());
        assert_eq!(err, Err(io::ErrorKind::InvalidInput));
        assert!(try_encode_png(0, 1, &[]).is_err());
        assert!(try_encode_png(1, 1, &rgba).is_ok_and(|png| !png.is_empty()));
    }
}
