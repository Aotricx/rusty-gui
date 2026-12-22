//! Zero-dependency pure-Rust PNG encoder for headless widget snapshots and visual verification.

use std::fs;
use std::io;
use std::path::Path;

use crate::paint::Pixmap;

/// Encodes an RGBA8 buffer into valid PNG bytes using stored DEFLATE blocks, IEEE CRC32, and Adler-32.
#[must_use]
pub fn encode_png(width: u32, height: u32, rgba: &[u8]) -> Vec<u8> {
    encode_with(width, height, rgba, stored)
}

/// Like [`encode_png`], but compressed: a much smaller file that takes longer to write. For images
/// a person keeps, not for every frame.
pub(crate) fn encode_png_compressed(width: u32, height: u32, rgba: &[u8]) -> Vec<u8> {
    encode_with(width, height, rgba, crate::crypto::zlib_encode)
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

fn encode_with(width: u32, height: u32, rgba: &[u8], pack: fn(&[u8]) -> Vec<u8>) -> Vec<u8> {
    let Some(len) = crate::scene::ImageData::byte_len(width, height) else {
        return Vec::new();
    };
    if len == 0 {
        return Vec::new();
    }
    let mut out = Vec::with_capacity(len + 128);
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

    // Raw scanlines prefixed with filter byte 0 (None).
    let row_bytes = (width as usize) * 4;
    let mut raw = Vec::with_capacity((row_bytes + 1) * (height as usize));
    for y in 0..(height as usize) {
        raw.push(0);
        let start = y * row_bytes;
        let end = (start + row_bytes).min(rgba.len());
        if start < rgba.len() {
            raw.extend_from_slice(&rgba[start..end]);
            let missing = row_bytes.saturating_sub(end - start);
            raw.resize(raw.len() + missing, 0);
        } else {
            raw.resize(raw.len() + row_bytes, 0);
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
    fn an_image_too_large_to_encode_is_an_error_not_an_empty_file() {
        let rgba = [0; 4];
        let err = try_encode_png(9_000, 9_000, &rgba).map_err(|e| e.kind());
        assert_eq!(err, Err(io::ErrorKind::InvalidInput));
        assert!(try_encode_png(0, 1, &[]).is_err());
        assert!(try_encode_png(1, 1, &rgba).is_ok_and(|png| !png.is_empty()));
    }
}
