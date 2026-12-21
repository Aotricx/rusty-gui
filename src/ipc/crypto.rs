//! Wire primitives for the RFC 6455 opening handshake.
use super::IpcError;

/// RFC 3174 SHA-1 digest for protocol compatibility only. Unsuitable for
/// signatures, passwords or other uses requiring collision resistance.
pub fn sha1(input: &[u8]) -> [u8; 20] {
    crate::crypto::sha1(input)
}

const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

/// Encodes bytes using padded, standard-alphabet RFC 4648 Base64.
pub fn base64_encode(input: &[u8]) -> String {
    let mut out = String::with_capacity(input.len().div_ceil(3) * 4);
    for chunk in input.chunks(3) {
        let mut bytes = [0; 4];
        bytes[1..=chunk.len()].copy_from_slice(chunk);
        let bits = u32::from_be_bytes(bytes);
        for i in 0..4 {
            out.push(if i > chunk.len() {
                '='
            } else {
                ALPHABET[((bits >> (18 - 6 * i)) & 63) as usize] as char
            });
        }
    }
    out
}

/// Decodes canonical RFC 4648 Base64, rejecting whitespace and nonzero pad bits.
pub fn base64_decode(input: &str) -> Result<Vec<u8>, IpcError> {
    let bad = || IpcError::Protocol("invalid Base64");
    if input.len() % 4 != 0 {
        return Err(bad());
    }
    let mut out = Vec::with_capacity(input.len() / 4 * 3);
    for (i, chunk) in input.as_bytes().chunks_exact(4).enumerate() {
        let pad = if chunk.ends_with(b"==") {
            2
        } else if chunk.ends_with(b"=") {
            1
        } else {
            0
        };
        if pad != 0 && (i + 1) * 4 != input.len() {
            return Err(bad());
        }
        let mut bits = 0u32;
        for &c in &chunk[..4 - pad] {
            let n = match c {
                b'A'..=b'Z' => c - b'A',
                b'a'..=b'z' => c - b'a' + 26,
                b'0'..=b'9' => c - b'0' + 52,
                b'+' => 62,
                b'/' => 63,
                _ => return Err(bad()),
            };
            bits = (bits << 6) | u32::from(n);
        }
        if bits & ((1 << (pad * 2)) - 1) != 0 {
            return Err(bad());
        }
        out.extend_from_slice(&(bits << (6 * pad)).to_be_bytes()[1..4 - pad]);
    }
    Ok(out)
}
