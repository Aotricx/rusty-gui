//! X25519 Diffie-Hellman (RFC 7748) with PKCS#8 / SPKI DER encodings, as the vault's
//! device-to-device key wrap uses. The Montgomery ladder is constant time: fixed 255
//! iterations, masked conditional swaps, inversion by a fixed exponent.

use super::bignum::{self as bn, Mont};
use super::{CryptoError, SecureRandom, zeroize};
use std::sync::OnceLock;

const SPKI_PREFIX: [u8; 12] = [
    0x30, 0x2a, 0x30, 0x05, 0x06, 0x03, 0x2b, 0x65, 0x6e, 0x03, 0x21, 0x00,
];
const PKCS8_PREFIX: [u8; 16] = [
    0x30, 0x2e, 0x02, 0x01, 0x00, 0x30, 0x05, 0x06, 0x03, 0x2b, 0x65, 0x6e, 0x04, 0x22, 0x04, 0x20,
];

fn field() -> &'static Mont {
    static F: OnceLock<Mont> = OnceLock::new();
    F.get_or_init(|| {
        Mont::new(bn::from_hex(
            "7fffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffed",
        ))
    })
}

fn ladder(scalar: &[u8; 32], u: &[u8; 32]) -> [u8; 32] {
    let f = field();
    let mut k = *scalar;
    k[0] &= 248;
    k[31] &= 127;
    k[31] |= 64;
    let mut ub = *u;
    ub[31] &= 127;
    let x1 = f.to_mont(&f.reduce_once(&bn::from_le(&ub)));
    let a24 = f.to_mont(&[121665, 0, 0, 0]);
    let (mut x2, mut z2) = (f.one(), bn::ZERO);
    let (mut x3, mut z3) = (x1, f.one());
    let mut swap = 0u64;
    for t in (0..255).rev() {
        let bit = u64::from((k[t / 8] >> (t % 8)) & 1);
        let m = bn::mask(swap ^ bit);
        let (nx2, nx3) = (bn::select(m, &x3, &x2), bn::select(m, &x2, &x3));
        let (nz2, nz3) = (bn::select(m, &z3, &z2), bn::select(m, &z2, &z3));
        (x2, x3, z2, z3) = (nx2, nx3, nz2, nz3);
        swap = bit;
        let a = f.add(&x2, &z2);
        let aa = f.sqr(&a);
        let b = f.sub(&x2, &z2);
        let bb = f.sqr(&b);
        let e = f.sub(&aa, &bb);
        let c = f.add(&x3, &z3);
        let d = f.sub(&x3, &z3);
        let da = f.mul(&d, &a);
        let cb = f.mul(&c, &b);
        x3 = f.sqr(&f.add(&da, &cb));
        z3 = f.mul(&x1, &f.sqr(&f.sub(&da, &cb)));
        x2 = f.mul(&aa, &bb);
        z2 = f.mul(&e, &f.add(&aa, &f.mul(&a24, &e)));
    }
    let m = bn::mask(swap);
    let (fx2, fz2) = (bn::select(m, &x3, &x2), bn::select(m, &z3, &z2));
    let out = f.mul(&fx2, &f.inv(&fz2));
    bn::to_le(&f.leave_mont(&out))
}

/// An X25519 public key (32 bytes, little-endian u-coordinate).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct X25519PublicKey([u8; 32]);

impl X25519PublicKey {
    /// Wraps raw bytes.
    pub fn from_bytes(bytes: [u8; 32]) -> Self {
        Self(bytes)
    }

    /// The raw 32 bytes.
    pub fn to_bytes(&self) -> [u8; 32] {
        self.0
    }

    /// Parses a 44-byte DER SubjectPublicKeyInfo.
    ///
    /// # Errors
    /// [`CryptoError::InvalidEncoding`] when it is not an X25519 SPKI.
    pub fn from_spki_der(der: &[u8]) -> Result<Self, CryptoError> {
        let key: &[u8; 32] = der
            .strip_prefix(&SPKI_PREFIX)
            .and_then(|k| k.try_into().ok())
            .ok_or(CryptoError::InvalidEncoding)?;
        Ok(Self(*key))
    }

    /// The 44-byte DER SubjectPublicKeyInfo.
    pub fn to_spki_der(&self) -> Vec<u8> {
        let mut out = SPKI_PREFIX.to_vec();
        out.extend_from_slice(&self.0);
        out
    }
}

/// An X25519 private key. Zeroed on drop (best effort).
pub struct X25519SecretKey([u8; 32]);

impl Drop for X25519SecretKey {
    fn drop(&mut self) {
        zeroize(&mut self.0);
    }
}

impl X25519SecretKey {
    /// Generates a key from `rng`.
    ///
    /// # Errors
    /// Whatever the random source reports.
    pub fn generate(rng: &mut impl SecureRandom) -> Result<Self, CryptoError> {
        Ok(Self(rng.bytes::<32>()?))
    }

    /// Wraps raw scalar bytes (clamped on use).
    pub fn from_bytes(bytes: [u8; 32]) -> Self {
        Self(bytes)
    }

    /// Parses a 48-byte DER PKCS#8 `PrivateKeyInfo`.
    ///
    /// # Errors
    /// [`CryptoError::InvalidEncoding`] when it is not an X25519 key.
    pub fn from_pkcs8_der(der: &[u8]) -> Result<Self, CryptoError> {
        let key: &[u8; 32] = der
            .strip_prefix(&PKCS8_PREFIX)
            .and_then(|k| k.try_into().ok())
            .ok_or(CryptoError::InvalidEncoding)?;
        Ok(Self(*key))
    }

    /// The 48-byte DER PKCS#8 encoding. The returned buffer holds secret material.
    pub fn to_pkcs8_der(&self) -> Vec<u8> {
        let mut out = PKCS8_PREFIX.to_vec();
        out.extend_from_slice(&self.0);
        out
    }

    /// The matching public key.
    pub fn public_key(&self) -> X25519PublicKey {
        let mut base = [0u8; 32];
        base[0] = 9;
        X25519PublicKey(ladder(&self.0, &base))
    }

    /// The shared secret with `peer`.
    ///
    /// # Errors
    /// [`CryptoError::InvalidPoint`] when the result is all zero (a low-order peer key).
    pub fn diffie_hellman(&self, peer: &X25519PublicKey) -> Result<[u8; 32], CryptoError> {
        let shared = ladder(&self.0, &peer.0);
        if super::constant_time_eq(&shared, &[0u8; 32]) {
            return Err(CryptoError::InvalidPoint);
        }
        Ok(shared)
    }
}
