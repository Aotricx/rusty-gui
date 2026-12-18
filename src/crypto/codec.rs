//! Base64url (RFC 4648 §5, unpadded) and hex codecs.
//!
//! The base64url routines map characters with arithmetic masks instead of lookup tables
//! so they are safe for secret key material (JWK `d`). Decoding is strict: no padding,
//! no whitespace, no characters outside the URL-safe alphabet, no length that is 1 mod 4
//! and no non-zero trailing bits (so each value has exactly one encoding).

use super::CryptoError;

fn enc6(src: i32) -> u8 {
    let mut diff = 0x41i32;
    diff += ((25 - src) >> 8) & 6;
    diff -= ((51 - src) >> 8) & 75;
    diff -= ((61 - src) >> 8) & 13;
    diff += ((62 - src) >> 8) & 49;
    (src + diff) as u8
}

fn in_range(c: i32, lo: i32, hi: i32) -> i32 {
    ((lo - 1 - c) & (c - hi - 1)) >> 8
}

fn eq_mask(c: i32, k: i32) -> i32 {
    ((c ^ k) - 1) >> 8
}

/// Returns `(value, valid_mask)` where `valid_mask` is `-1` for a valid character.
fn dec6(c: u8) -> (i32, i32) {
    let c = c as i32;
    let upper = in_range(c, 65, 90);
    let lower = in_range(c, 97, 122);
    let digit = in_range(c, 48, 57);
    let dash = eq_mask(c, 45);
    let under = eq_mask(c, 95);
    let value =
        (upper & (c - 65)) | (lower & (c - 71)) | (digit & (c + 4)) | (dash & 62) | (under & 63);
    (value, upper | lower | digit | dash | under)
}

/// Encodes bytes as unpadded base64url.
pub fn base64url_encode(data: &[u8]) -> String {
    let mut out = Vec::with_capacity(data.len().div_ceil(3) * 4);
    for chunk in data.chunks(3) {
        let n = (u32::from(chunk[0]) << 16)
            | (u32::from(*chunk.get(1).unwrap_or(&0)) << 8)
            | u32::from(*chunk.get(2).unwrap_or(&0));
        let chars = chunk.len() + 1;
        for i in 0..chars {
            out.push(enc6(((n >> (18 - 6 * i)) & 63) as i32));
        }
    }
    String::from_utf8(out).unwrap_or_default()
}

/// Decodes strict unpadded base64url.
///
/// # Errors
/// [`CryptoError::InvalidEncoding`] for any deviation from the canonical form.
pub fn base64url_decode(text: &str) -> Result<Vec<u8>, CryptoError> {
    let bytes = text.as_bytes();
    if bytes.len() % 4 == 1 {
        return Err(CryptoError::InvalidEncoding);
    }
    let mut out = Vec::with_capacity(bytes.len() / 4 * 3 + 2);
    let mut valid = -1i32;
    let mut acc = 0u32;
    let mut nbits = 0u32;
    for &c in bytes {
        let (v, ok) = dec6(c);
        valid &= ok;
        acc = (acc << 6) | (v as u32 & 63);
        nbits += 6;
        if nbits >= 8 {
            nbits -= 8;
            out.push((acc >> nbits) as u8);
            acc &= (1 << nbits) - 1;
        }
    }
    if std::hint::black_box(valid) != -1 || acc != 0 {
        out.fill(0);
        return Err(CryptoError::InvalidEncoding);
    }
    Ok(out)
}

/// Encodes bytes as lowercase hex. Not constant time; for public data and diagnostics.
pub fn hex_encode(data: &[u8]) -> String {
    const DIGITS: &[u8; 16] = b"0123456789abcdef";
    let mut s = String::with_capacity(data.len() * 2);
    for b in data {
        s.push(DIGITS[usize::from(b >> 4)] as char);
        s.push(DIGITS[usize::from(b & 15)] as char);
    }
    s
}

/// Decodes hex (either case). Not constant time.
///
/// # Errors
/// [`CryptoError::InvalidEncoding`] for odd length or a non-hex character.
pub fn hex_decode(text: &str) -> Result<Vec<u8>, CryptoError> {
    let b = text.as_bytes();
    if b.len() % 2 != 0 {
        return Err(CryptoError::InvalidEncoding);
    }
    let nib = |c: u8| match c {
        b'0'..=b'9' => Ok(c - b'0'),
        b'a'..=b'f' => Ok(c - b'a' + 10),
        b'A'..=b'F' => Ok(c - b'A' + 10),
        _ => Err(CryptoError::InvalidEncoding),
    };
    b.chunks_exact(2)
        .map(|p| Ok(nib(p[0])? << 4 | nib(p[1])?))
        .collect()
}
