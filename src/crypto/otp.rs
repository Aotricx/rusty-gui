//! One-time passwords: HOTP (RFC 4226) and TOTP (RFC 6238), plus the base32 secrets and
//! `otpauth://` URIs authenticator apps exchange.

use super::CryptoError;
use super::sha1::hmac_sha1;
use super::zeroize;

const ALPHABET: &[u8; 32] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZ234567";

/// Decodes an RFC 4648 base32 secret. Spaces, dashes, `=` padding and lowercase are
/// accepted, as authenticator apps display secrets in groups.
///
/// # Errors
/// [`CryptoError::InvalidEncoding`] for an empty secret or a character outside the alphabet.
pub fn base32_decode(text: &str) -> Result<Vec<u8>, CryptoError> {
    let mut out = Vec::new();
    let (mut buffer, mut bits, mut any) = (0u32, 0u32, false);
    for ch in text.chars() {
        if ch.is_whitespace() || ch == '-' || ch == '=' {
            continue;
        }
        let upper = ch.to_ascii_uppercase();
        let value = ALPHABET
            .iter()
            .position(|&a| a as char == upper)
            .ok_or(CryptoError::InvalidEncoding)?;
        any = true;
        buffer = (buffer << 5) | value as u32;
        bits += 5;
        if bits >= 8 {
            bits -= 8;
            out.push((buffer >> bits) as u8);
            buffer &= (1 << bits) - 1;
        }
    }
    if !any {
        return Err(CryptoError::InvalidEncoding);
    }
    Ok(out)
}

/// Encodes bytes as unpadded upper-case RFC 4648 base32.
pub fn base32_encode(data: &[u8]) -> String {
    let mut out = String::new();
    let (mut buffer, mut bits) = (0u32, 0u32);
    for &byte in data {
        buffer = (buffer << 8) | u32::from(byte);
        bits += 8;
        while bits >= 5 {
            bits -= 5;
            out.push(ALPHABET[((buffer >> bits) & 31) as usize] as char);
        }
        buffer &= (1 << bits) - 1;
    }
    if bits > 0 {
        out.push(ALPHABET[((buffer << (5 - bits)) & 31) as usize] as char);
    }
    out
}

/// RFC 4226 HOTP with HMAC-SHA1: `digits` (1 to 9) decimal digits for `counter`.
///
/// # Errors
/// [`CryptoError::InvalidLength`] when `digits` is outside `1..=9`.
pub fn hotp(key: &[u8], counter: u64, digits: u32) -> Result<String, CryptoError> {
    if !(1..=9).contains(&digits) {
        return Err(CryptoError::InvalidLength);
    }
    let mut mac = hmac_sha1(key, &counter.to_be_bytes());
    let offset = (mac[19] & 0x0f) as usize;
    let word = u32::from_be_bytes([
        mac[offset] & 0x7f,
        mac[offset + 1],
        mac[offset + 2],
        mac[offset + 3],
    ]);
    zeroize(&mut mac);
    let code = word % 10u32.pow(digits);
    Ok(format!("{code:0width$}", width = digits as usize))
}

/// RFC 6238 TOTP with HMAC-SHA1 at `unix_seconds`, for a time step of `step_seconds`.
///
/// # Errors
/// [`CryptoError::InvalidLength`] when `digits` is outside `1..=9` or `step_seconds` is zero.
pub fn totp(
    key: &[u8],
    unix_seconds: u64,
    step_seconds: u64,
    digits: u32,
) -> Result<String, CryptoError> {
    if step_seconds == 0 {
        return Err(CryptoError::InvalidLength);
    }
    hotp(key, unix_seconds / step_seconds, digits)
}

/// A parsed authenticator secret: HMAC-SHA1 key, step and digit count.
#[derive(Clone, PartialEq, Eq)]
pub struct TotpSecret {
    key: Vec<u8>,
    /// Time step in seconds (default 30).
    pub step_seconds: u64,
    /// Code length (default 6).
    pub digits: u32,
}

impl std::fmt::Debug for TotpSecret {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TotpSecret")
            .field("step_seconds", &self.step_seconds)
            .field("digits", &self.digits)
            .finish_non_exhaustive()
    }
}

impl Drop for TotpSecret {
    fn drop(&mut self) {
        zeroize(&mut self.key);
    }
}

impl TotpSecret {
    /// Parses a base32 secret or an `otpauth://totp/...?secret=...` URI (the `period`
    /// and `digits` parameters are honoured; other algorithms than SHA1 are refused).
    ///
    /// # Errors
    /// [`CryptoError::InvalidEncoding`] for anything else.
    pub fn parse(input: &str) -> Result<Self, CryptoError> {
        let input = input.trim();
        let (mut step_seconds, mut digits) = (30u64, 6u32);
        let secret = if let Some(rest) = input.strip_prefix("otpauth://") {
            let (kind, tail) = rest.split_once('/').ok_or(CryptoError::InvalidEncoding)?;
            if !kind.eq_ignore_ascii_case("totp") {
                return Err(CryptoError::InvalidEncoding);
            }
            let query = tail.split_once('?').ok_or(CryptoError::InvalidEncoding)?.1;
            let mut secret = None;
            for pair in query.split('&') {
                let (name, value) = pair.split_once('=').unwrap_or((pair, ""));
                match name {
                    "secret" => secret = Some(value),
                    "period" => {
                        step_seconds = value.parse().map_err(|_| CryptoError::InvalidEncoding)?;
                    }
                    "digits" => {
                        digits = value.parse().map_err(|_| CryptoError::InvalidEncoding)?;
                    }
                    "algorithm" if !value.eq_ignore_ascii_case("SHA1") => {
                        return Err(CryptoError::InvalidEncoding);
                    }
                    _ => {}
                }
            }
            secret.ok_or(CryptoError::InvalidEncoding)?
        } else {
            input
        };
        if step_seconds == 0 || !(1..=9).contains(&digits) {
            return Err(CryptoError::InvalidEncoding);
        }
        Ok(Self {
            key: base32_decode(secret)?,
            step_seconds,
            digits,
        })
    }

    /// The code valid at `unix_seconds`.
    pub fn code_at(&self, unix_seconds: u64) -> String {
        // Parameters were validated by `parse`, so this cannot fail; an empty string is
        // the (unreachable) fallback rather than a panic.
        totp(&self.key, unix_seconds, self.step_seconds, self.digits).unwrap_or_default()
    }
}
