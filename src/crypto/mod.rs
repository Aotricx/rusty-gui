//! Dependency-free cryptographic primitives for secure web and link protocols.
//!
//! Everything here is written in safe-by-construction Rust on `std` alone (the only
//! `unsafe` is the optional hardware AES and SHA-256 paths, gated by runtime feature detection).
//!
//! | Area | Items |
//! |---|---|
//! | Hashing | [`sha256`], [`sha512`], [`Sha256`], [`Sha512`] |
//! | Legacy MAC (OTP only) | [`sha1`], [`Sha1`], [`hmac_sha1`], [`hotp`], [`totp`], [`TotpSecret`], [`base32_decode`] |
//! | Key agreement | [`X25519SecretKey`], [`X25519PublicKey`] (RFC 7748, SPKI/PKCS#8 DER) |
//! | MAC / KDF | [`hmac_sha256`], [`hkdf_extract`], [`hkdf_expand`], [`hkdf_sha256`] |
//! | AEAD | [`Aes256Gcm`], [`aes256_gcm_seal`], [`aes256_gcm_open`], [`aes128_gcm_seal`], [`aes128_gcm_open`] |
//! | Curves | [`P256SecretKey`], [`P256PublicKey`] (ECDSA, ECDH, SPKI/raw/JWK), [`Ed25519PublicKey`] |
//! | Randomness | [`SecureRandom`], [`OsRandom`], [`TestRandom`] |
//! | Codecs | [`base64url_encode`], [`base64url_decode`], [`hex_encode`], [`hex_decode`] |
//! | Compression | [`inflate`], [`deflate`], [`gzip_decode`], [`gzip_encode`], [`zlib_decode`] |
//!
//! # Constant-time posture
//!
//! Operations that touch secret material (AES, GHASH, HMAC keys, the P-256 scalar
//! multiplications, ECDSA signing, ECDH, base64url of secret keys, tag comparison) are
//! written without secret-dependent branches or secret-dependent memory indexing. Table
//! lookups are full-table masked scans, field arithmetic is fixed-width Montgomery
//! arithmetic with masked selects, and the P-256 point formulas are the complete
//! (exception-free) Renes–Costello–Batina formulas. Rust and LLVM give no formal
//! guarantee that masks are never turned into branches, so [`std::hint::black_box`] is
//! used on mask construction as a best-effort barrier; treat these as "constant-time by
//! construction, unaudited at the instruction level".
//!
//! Variable-time paths exist only where all inputs are public: signature verification
//! of Ed25519, input validation, DEFLATE, and hex.
//!
//! Secret key types zero their memory on drop with volatile writes (best effort; moves
//! and copies made by the compiler cannot be tracked).

mod aes;
mod bignum;
mod codec;
mod deflate;
mod ed25519;
mod gcm;
mod hash;
mod otp;
mod p256;
mod random;
mod sha1;
mod x25519;

pub use codec::{base64url_decode, base64url_encode, hex_decode, hex_encode};
pub use deflate::{
    adler32, crc32, deflate, gzip_decode, gzip_encode, inflate, zlib_decode, zlib_encode,
};
pub use ed25519::Ed25519PublicKey;
pub use gcm::{
    Aes256Gcm, GCM_NONCE_LEN, GCM_TAG_LEN, aes128_gcm_open, aes128_gcm_seal, aes256_gcm_open,
    aes256_gcm_seal,
};
pub use hash::{
    Sha256, Sha512, hkdf_expand, hkdf_extract, hkdf_sha256, hmac_sha256, sha256, sha512,
};
pub use otp::{TotpSecret, base32_decode, base32_encode, hotp, totp};
pub use p256::{P256PublicKey, P256SecretKey, key_id_of_spki};
pub use random::{OsRandom, SecureRandom, TestRandom};
pub use sha1::{Sha1, hmac_sha1, sha1};
pub use x25519::{X25519PublicKey, X25519SecretKey};

use std::fmt;

/// Failure of a cryptographic or codec operation. Variants carry no secret data.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CryptoError {
    /// An input had the wrong length.
    InvalidLength,
    /// Bytes or text were not a valid encoding (base64url, hex, SPKI, JWK, DER).
    InvalidEncoding,
    /// A public point was not on the curve, was the identity, or was out of range.
    InvalidPoint,
    /// A scalar was zero or not below the group order.
    InvalidScalar,
    /// An AEAD tag did not verify. No plaintext is released.
    AuthenticationFailed,
    /// The operating system entropy source is missing or failed.
    RandomUnavailable,
    /// A compressed stream was malformed.
    InvalidCompressedData(&'static str),
    /// Decompressed output would exceed the caller's limit.
    OutputLimit,
    /// The requested operation needs a platform feature that is not available.
    Unsupported,
}

impl fmt::Display for CryptoError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidLength => f.write_str("invalid input length"),
            Self::InvalidEncoding => f.write_str("invalid encoding"),
            Self::InvalidPoint => f.write_str("invalid curve point"),
            Self::InvalidScalar => f.write_str("invalid scalar"),
            Self::AuthenticationFailed => f.write_str("authentication failed"),
            Self::RandomUnavailable => f.write_str("secure random source unavailable"),
            Self::InvalidCompressedData(why) => write!(f, "invalid compressed data: {why}"),
            Self::OutputLimit => f.write_str("decompressed output exceeds the limit"),
            Self::Unsupported => f.write_str("unsupported on this platform"),
        }
    }
}

impl std::error::Error for CryptoError {}

/// Compares two byte strings without an early exit. Returns `false` immediately only when
/// the lengths differ (lengths are public).
pub fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (x, y) in a.iter().zip(b) {
        diff |= x ^ y;
    }
    std::hint::black_box(diff) == 0
}

/// Overwrites `bytes` with zeros using volatile writes so the stores are not elided.
pub(crate) fn zeroize(bytes: &mut [u8]) {
    for b in bytes.iter_mut() {
        // SAFETY: `b` is a valid, aligned, exclusive reference to a `u8`.
        unsafe { std::ptr::write_volatile(b, 0) };
    }
    std::sync::atomic::compiler_fence(std::sync::atomic::Ordering::SeqCst);
}
