//! NIST P-256 (secp256r1): ECDSA with SHA-256 (RFC 6979 deterministic nonces, IEEE P1363
//! `r || s` signatures), ECDH, and the key encodings the web-secure protocol uses (SPKI
//! DER, raw SEC1 uncompressed points, JWK).
//!
//! # Constant time
//! Secret scalars are only used in [`Curve::mul`], a fixed 4-bit-window double-and-add
//! that always performs 256 doublings and 64 additions, selects table entries with a
//! full masked scan, and uses the *complete* Renes–Costello–Batina projective formulas
//! (no special cases for doubling, the identity or inverses). Field and scalar inversion
//! is exponentiation by the public exponent `m - 2` over all 256 bits. Nonce rejection
//! in RFC 6979 and `r == 0 || s == 0` retries branch on events of probability about
//! `2^-32` and `2^-256` whose outcome is independent of the key. Verification and
//! public-key validation handle public data only.
//!
//! Public keys are validated on import (coordinates `< p`, on the curve; the identity
//! cannot be encoded). The cofactor is 1, so on-curve implies a point of prime order.

use super::bignum::{self as bn, Mont, U256};
use super::hash::{hmac_sha256_parts, sha256};
use super::{CryptoError, SecureRandom, base64url_decode, base64url_encode, zeroize};
use crate::ipc::{JsonValue, parse_json};
use std::sync::OnceLock;

const SPKI_PREFIX: [u8; 26] = [
    0x30, 0x59, 0x30, 0x13, 0x06, 0x07, 0x2a, 0x86, 0x48, 0xce, 0x3d, 0x02, 0x01, 0x06, 0x08, 0x2a,
    0x86, 0x48, 0xce, 0x3d, 0x03, 0x01, 0x07, 0x03, 0x42, 0x00,
];

#[derive(Clone, Copy)]
struct Point {
    x: U256,
    y: U256,
    z: U256,
}

struct Curve {
    fp: Mont,
    fnn: Mont,
    b: U256,
    g: Point,
}

fn curve() -> &'static Curve {
    static CURVE: OnceLock<Curve> = OnceLock::new();
    CURVE.get_or_init(|| {
        let fp = Mont::new(bn::from_hex(
            "ffffffff00000001000000000000000000000000ffffffffffffffffffffffff",
        ));
        let fnn = Mont::new(bn::from_hex(
            "ffffffff00000000ffffffffffffffffbce6faada7179e84f3b9cac2fc632551",
        ));
        let b = fp.to_mont(&bn::from_hex(
            "5ac635d8aa3a93e7b3ebbd55769886bc651d06b0cc53b0f63bce3c3e27d2604b",
        ));
        let gx = fp.to_mont(&bn::from_hex(
            "6b17d1f2e12c4247f8bce6e563a440f277037d812deb33a0f4a13945d898c296",
        ));
        let gy = fp.to_mont(&bn::from_hex(
            "4fe342e2fe1a7f9b8ee7eb4a7c0f9e162bce33576b315ececbb6406837bf51f5",
        ));
        let g = Point {
            x: gx,
            y: gy,
            z: fp.one(),
        };
        Curve { fp, fnn, b, g }
    })
}

impl Curve {
    fn identity(&self) -> Point {
        Point {
            x: bn::ZERO,
            y: self.fp.one(),
            z: bn::ZERO,
        }
    }

    /// Returns the Montgomery-form point for validated affine bytes, or `None` if the
    /// coordinates are out of range or the point is not on the curve.
    fn decode(&self, x: &[u8; 32], y: &[u8; 32]) -> Option<Point> {
        let (xi, yi) = (bn::from_be(x), bn::from_be(y));
        if bn::lt(&xi, &self.fp.m) == 0 || bn::lt(&yi, &self.fp.m) == 0 {
            return None;
        }
        let f = &self.fp;
        let (xm, ym) = (f.to_mont(&xi), f.to_mont(&yi));
        let x2 = f.sqr(&xm);
        let x3 = f.mul(&x2, &xm);
        let three_x = f.add(&f.add(&xm, &xm), &xm);
        let rhs = f.add(&f.sub(&x3, &three_x), &self.b);
        if bn::eq(&f.sqr(&ym), &rhs) == 1 {
            Some(Point {
                x: xm,
                y: ym,
                z: f.one(),
            })
        } else {
            None
        }
    }

    /// Affine coordinates as big-endian bytes, or `None` for the identity.
    fn to_affine(&self, p: &Point) -> Option<([u8; 32], [u8; 32])> {
        if bn::is_zero(&p.z) == 1 {
            return None;
        }
        let f = &self.fp;
        let zi = f.inv(&p.z);
        let x = f.leave_mont(&f.mul(&p.x, &zi));
        let y = f.leave_mont(&f.mul(&p.y, &zi));
        Some((bn::to_be(&x), bn::to_be(&y)))
    }

    /// Complete addition (Renes–Costello–Batina 2016, Algorithm 4, `a = -3`).
    fn add(&self, p: &Point, q: &Point) -> Point {
        let f = &self.fp;
        let (x1, y1, z1, x2, y2, z2) = (&p.x, &p.y, &p.z, &q.x, &q.y, &q.z);
        let mut t0 = f.mul(x1, x2);
        let mut t1 = f.mul(y1, y2);
        let mut t2 = f.mul(z1, z2);
        let mut t3 = f.add(x1, y1);
        let mut t4 = f.add(x2, y2);
        t3 = f.mul(&t3, &t4);
        t4 = f.add(&t0, &t1);
        t3 = f.sub(&t3, &t4);
        t4 = f.add(y1, z1);
        let mut x3 = f.add(y2, z2);
        t4 = f.mul(&t4, &x3);
        x3 = f.add(&t1, &t2);
        t4 = f.sub(&t4, &x3);
        x3 = f.add(x1, z1);
        let mut y3 = f.add(x2, z2);
        x3 = f.mul(&x3, &y3);
        y3 = f.add(&t0, &t2);
        y3 = f.sub(&x3, &y3);
        let mut z3 = f.mul(&self.b, &t2);
        x3 = f.sub(&y3, &z3);
        z3 = f.add(&x3, &x3);
        x3 = f.add(&x3, &z3);
        z3 = f.sub(&t1, &x3);
        x3 = f.add(&t1, &x3);
        y3 = f.mul(&self.b, &y3);
        t1 = f.add(&t2, &t2);
        t2 = f.add(&t1, &t2);
        y3 = f.sub(&y3, &t2);
        y3 = f.sub(&y3, &t0);
        t1 = f.add(&y3, &y3);
        y3 = f.add(&t1, &y3);
        t1 = f.add(&t0, &t0);
        t0 = f.add(&t1, &t0);
        t0 = f.sub(&t0, &t2);
        t1 = f.mul(&t4, &y3);
        t2 = f.mul(&t0, &y3);
        y3 = f.mul(&x3, &z3);
        y3 = f.add(&y3, &t2);
        x3 = f.mul(&t3, &x3);
        x3 = f.sub(&x3, &t1);
        z3 = f.mul(&t4, &z3);
        t1 = f.mul(&t3, &t0);
        z3 = f.add(&z3, &t1);
        Point {
            x: x3,
            y: y3,
            z: z3,
        }
    }

    /// Complete doubling (Renes–Costello–Batina 2016, Algorithm 6, `a = -3`).
    fn double(&self, p: &Point) -> Point {
        let f = &self.fp;
        let (x, y, z) = (&p.x, &p.y, &p.z);
        let mut t0 = f.sqr(x);
        let t1 = f.sqr(y);
        let mut t2 = f.sqr(z);
        let mut t3 = f.mul(x, y);
        t3 = f.add(&t3, &t3);
        let mut z3 = f.mul(x, z);
        z3 = f.add(&z3, &z3);
        let mut y3 = f.mul(&self.b, &t2);
        y3 = f.sub(&y3, &z3);
        let mut x3 = f.add(&y3, &y3);
        y3 = f.add(&x3, &y3);
        x3 = f.sub(&t1, &y3);
        y3 = f.add(&t1, &y3);
        y3 = f.mul(&x3, &y3);
        x3 = f.mul(&x3, &t3);
        t3 = f.add(&t2, &t2);
        t2 = f.add(&t2, &t3);
        z3 = f.mul(&self.b, &z3);
        z3 = f.sub(&z3, &t2);
        z3 = f.sub(&z3, &t0);
        t3 = f.add(&z3, &z3);
        z3 = f.add(&z3, &t3);
        t3 = f.add(&t0, &t0);
        t0 = f.add(&t3, &t0);
        t0 = f.sub(&t0, &t2);
        t0 = f.mul(&t0, &z3);
        y3 = f.add(&y3, &t0);
        t0 = f.mul(y, z);
        t0 = f.add(&t0, &t0);
        z3 = f.mul(&t0, &z3);
        x3 = f.sub(&x3, &z3);
        z3 = f.mul(&t0, &t1);
        z3 = f.add(&z3, &z3);
        z3 = f.add(&z3, &z3);
        Point {
            x: x3,
            y: y3,
            z: z3,
        }
    }

    /// `k * p` in constant time (fixed 4-bit windows, masked table scan).
    fn mul(&self, p: &Point, k: &U256) -> Point {
        let mut table = [self.identity(); 16];
        table[1] = *p;
        for i in 2..16 {
            table[i] = if i % 2 == 0 {
                self.double(&table[i / 2])
            } else {
                self.add(&table[i - 1], p)
            };
        }
        let mut acc = self.identity();
        for w in (0..64).rev() {
            for _ in 0..4 {
                acc = self.double(&acc);
            }
            let nibble = ((k[w / 16] >> ((w % 16) * 4)) & 15) as usize;
            let mut sel = self.identity();
            for (i, entry) in table.iter().enumerate() {
                let m = bn::mask(((i ^ nibble).wrapping_sub(1) >> (usize::BITS - 1)) as u64);
                sel.x = bn::select(m, &entry.x, &sel.x);
                sel.y = bn::select(m, &entry.y, &sel.y);
                sel.z = bn::select(m, &entry.z, &sel.z);
            }
            acc = self.add(&acc, &sel);
        }
        acc
    }
}

/// A validated P-256 public key (never the identity).
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct P256PublicKey {
    x: [u8; 32],
    y: [u8; 32],
}

fn jwk_field(value: &JsonValue, name: &str) -> Result<[u8; 32], CryptoError> {
    let text = value
        .get(name)
        .and_then(JsonValue::as_str)
        .ok_or(CryptoError::InvalidEncoding)?;
    let bytes = base64url_decode(text)?;
    bytes
        .as_slice()
        .try_into()
        .map_err(|_| CryptoError::InvalidLength)
}

fn jwk_check_header(value: &JsonValue) -> Result<(), CryptoError> {
    let kty = value.get("kty").and_then(JsonValue::as_str);
    let crv = value.get("crv").and_then(JsonValue::as_str);
    if kty == Some("EC") && crv == Some("P-256") {
        Ok(())
    } else {
        Err(CryptoError::InvalidEncoding)
    }
}

impl P256PublicKey {
    /// Parses and validates a 65-byte SEC1 uncompressed point (`04 || x || y`), the
    /// "raw" key format used for ephemeral ECDH keys.
    ///
    /// # Errors
    /// [`CryptoError::InvalidLength`] or [`CryptoError::InvalidPoint`].
    pub fn from_sec1_uncompressed(bytes: &[u8]) -> Result<Self, CryptoError> {
        if bytes.len() != 65 {
            return Err(CryptoError::InvalidLength);
        }
        if bytes[0] != 4 {
            return Err(CryptoError::InvalidPoint);
        }
        let mut x = [0u8; 32];
        let mut y = [0u8; 32];
        x.copy_from_slice(&bytes[1..33]);
        y.copy_from_slice(&bytes[33..65]);
        curve().decode(&x, &y).ok_or(CryptoError::InvalidPoint)?;
        Ok(Self { x, y })
    }

    /// Parses a DER SubjectPublicKeyInfo for an `id-ecPublicKey` / `prime256v1` key with an
    /// uncompressed point (exactly 91 bytes).
    ///
    /// # Errors
    /// [`CryptoError::InvalidEncoding`] for anything but that exact structure, or the
    /// point errors of [`P256PublicKey::from_sec1_uncompressed`].
    pub fn from_spki(spki: &[u8]) -> Result<Self, CryptoError> {
        if spki.len() != 91 || spki[..26] != SPKI_PREFIX {
            return Err(CryptoError::InvalidEncoding);
        }
        Self::from_sec1_uncompressed(&spki[26..])
    }

    /// Builds a key from a JWK JSON document (`kty` `EC`, `crv` `P-256`, `x`, `y`;
    /// other members such as `d`, `ext` or `key_ops` are ignored).
    ///
    /// # Errors
    /// [`CryptoError::InvalidEncoding`], [`CryptoError::InvalidLength`] or
    /// [`CryptoError::InvalidPoint`].
    pub fn from_jwk(json: &str) -> Result<Self, CryptoError> {
        let value = parse_json(json).map_err(|_| CryptoError::InvalidEncoding)?;
        Self::from_jwk_value(&value)
    }

    fn from_jwk_value(value: &JsonValue) -> Result<Self, CryptoError> {
        jwk_check_header(value)?;
        let (x, y) = (jwk_field(value, "x")?, jwk_field(value, "y")?);
        curve().decode(&x, &y).ok_or(CryptoError::InvalidPoint)?;
        Ok(Self { x, y })
    }

    /// The 65-byte SEC1 uncompressed point.
    pub fn to_sec1_uncompressed(&self) -> [u8; 65] {
        let mut out = [0u8; 65];
        out[0] = 4;
        out[1..33].copy_from_slice(&self.x);
        out[33..].copy_from_slice(&self.y);
        out
    }

    /// The 91-byte DER SubjectPublicKeyInfo.
    pub fn to_spki(&self) -> [u8; 91] {
        let mut out = [0u8; 91];
        out[..26].copy_from_slice(&SPKI_PREFIX);
        out[26..].copy_from_slice(&self.to_sec1_uncompressed());
        out
    }

    /// Public JWK JSON: `{"kty":"EC","crv":"P-256","x":...,"y":...}`.
    pub fn to_jwk(&self) -> String {
        format!(
            "{{\"kty\":\"EC\",\"crv\":\"P-256\",\"x\":\"{}\",\"y\":\"{}\"}}",
            base64url_encode(&self.x),
            base64url_encode(&self.y)
        )
    }

    /// The protocol key id: base64url of SHA-256 of the SPKI, cut to 22 characters.
    pub fn key_id(&self) -> String {
        key_id_of_spki(&self.to_spki())
    }

    /// Verifies an ECDSA/SHA-256 signature in IEEE P1363 form (64 bytes, `r || s`).
    /// Returns `false` for any malformed signature, including `r` or `s` equal to 0 or
    /// at least the group order.
    pub fn verify(&self, message: &[u8], signature: &[u8]) -> bool {
        self.verify_prehashed(&sha256(message), signature)
    }

    /// Verifies a signature over an already computed 32-byte SHA-256 digest.
    pub fn verify_prehashed(&self, digest: &[u8; 32], signature: &[u8]) -> bool {
        let c = curve();
        let n = &c.fnn;
        let Ok(sig) = <&[u8; 64]>::try_from(signature) else {
            return false;
        };
        let (mut rb, mut sb) = ([0u8; 32], [0u8; 32]);
        rb.copy_from_slice(&sig[..32]);
        sb.copy_from_slice(&sig[32..]);
        let (r, s) = (bn::from_be(&rb), bn::from_be(&sb));
        if bn::is_zero(&r) == 1
            || bn::is_zero(&s) == 1
            || bn::lt(&r, &n.m) == 0
            || bn::lt(&s, &n.m) == 0
        {
            return false;
        }
        let Some(q) = c.decode(&self.x, &self.y) else {
            return false;
        };
        let e = n.reduce_once(&bn::from_be(digest));
        let w = n.inv(&n.to_mont(&s));
        let u1 = n.mul(&e, &w);
        let u2 = n.mul(&r, &w);
        let sum = c.add(&c.mul(&c.g, &u1), &c.mul(&q, &u2));
        match c.to_affine(&sum) {
            Some((x, _)) => {
                let xr = n.reduce_once(&bn::from_be(&x));
                bn::eq(&xr, &r) == 1
            }
            None => false,
        }
    }
}

/// The protocol key id of a DER SPKI: `base64url(SHA-256(spki))[..22]`.
pub fn key_id_of_spki(spki: &[u8]) -> String {
    let mut id = base64url_encode(&sha256(spki));
    id.truncate(22);
    id
}

/// A P-256 private key (a scalar in `1..n`). Zeroed on drop; `Debug` never prints it.
pub struct P256SecretKey {
    d: [u8; 32],
}

impl std::fmt::Debug for P256SecretKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("P256SecretKey(..)")
    }
}

impl Clone for P256SecretKey {
    fn clone(&self) -> Self {
        Self { d: self.d }
    }
}

impl Drop for P256SecretKey {
    fn drop(&mut self) {
        zeroize(&mut self.d);
    }
}

/// RFC 6979 §3.2 HMAC-DRBG nonce generator for SHA-256 and a 256-bit group order.
struct Rfc6979 {
    k: [u8; 32],
    v: [u8; 32],
    started: bool,
}

impl Rfc6979 {
    fn new(secret: &[u8; 32], h1_octets: &[u8; 32]) -> Self {
        let mut k = [0u8; 32];
        let mut v = [1u8; 32];
        k = hmac_sha256_parts(&k, &[&v, &[0], secret, h1_octets]);
        v = hmac_sha256_parts(&k, &[&v]);
        k = hmac_sha256_parts(&k, &[&v, &[1], secret, h1_octets]);
        v = hmac_sha256_parts(&k, &[&v]);
        Self {
            k,
            v,
            started: false,
        }
    }

    fn next(&mut self) -> [u8; 32] {
        if self.started {
            self.k = hmac_sha256_parts(&self.k, &[&self.v, &[0]]);
            self.v = hmac_sha256_parts(&self.k, &[&self.v]);
        }
        self.started = true;
        self.v = hmac_sha256_parts(&self.k, &[&self.v]);
        self.v
    }
}

impl Drop for Rfc6979 {
    fn drop(&mut self) {
        zeroize(&mut self.k);
        zeroize(&mut self.v);
    }
}

impl P256SecretKey {
    /// Wraps a big-endian scalar, which must be in `1..n`.
    ///
    /// # Errors
    /// [`CryptoError::InvalidScalar`] for zero or values at least the group order.
    pub fn from_bytes(d: &[u8; 32]) -> Result<Self, CryptoError> {
        let v = bn::from_be(d);
        if bn::is_zero(&v) == 1 || bn::lt(&v, &curve().fnn.m) == 0 {
            return Err(CryptoError::InvalidScalar);
        }
        Ok(Self { d: *d })
    }

    /// Generates a key by rejection sampling 32 random bytes.
    ///
    /// # Errors
    /// Propagates the random source's error.
    pub fn generate(rng: &mut impl SecureRandom) -> Result<Self, CryptoError> {
        loop {
            let mut d = [0u8; 32];
            rng.fill(&mut d)?;
            let key = Self::from_bytes(&d);
            zeroize(&mut d);
            if let Ok(key) = key {
                return Ok(key);
            }
        }
    }

    /// Builds a key from a private JWK (needs `d`, `x`, `y`); checks that `x`, `y` is
    /// the public point of `d`.
    ///
    /// # Errors
    /// Encoding errors, or [`CryptoError::InvalidPoint`] when the public half does not
    /// match the scalar.
    pub fn from_jwk(json: &str) -> Result<Self, CryptoError> {
        let value = parse_json(json).map_err(|_| CryptoError::InvalidEncoding)?;
        jwk_check_header(&value)?;
        let mut d = jwk_field(&value, "d")?;
        let key = Self::from_bytes(&d);
        zeroize(&mut d);
        let key = key?;
        let public = P256PublicKey::from_jwk_value(&value)?;
        if key.public_key() != public {
            return Err(CryptoError::InvalidPoint);
        }
        Ok(key)
    }

    /// Private JWK JSON including `d`. Handle the returned string as a secret.
    pub fn to_jwk(&self) -> String {
        let public = self.public_key();
        format!(
            "{{\"kty\":\"EC\",\"crv\":\"P-256\",\"x\":\"{}\",\"y\":\"{}\",\"d\":\"{}\"}}",
            base64url_encode(&public.x),
            base64url_encode(&public.y),
            base64url_encode(&self.d)
        )
    }

    /// The matching public key.
    pub fn public_key(&self) -> P256PublicKey {
        let c = curve();
        let point = c.mul(&c.g, &bn::from_be(&self.d));
        // The scalar is in 1..n, so the result is never the identity.
        let (x, y) = c.to_affine(&point).unwrap_or(([0; 32], [0; 32]));
        P256PublicKey { x, y }
    }

    /// ECDSA/SHA-256 signature of `message` (RFC 6979 deterministic), 64-byte `r || s`.
    pub fn sign(&self, message: &[u8]) -> [u8; 64] {
        self.sign_prehashed(&sha256(message))
    }

    /// ECDSA signature over a precomputed SHA-256 digest.
    pub fn sign_prehashed(&self, digest: &[u8; 32]) -> [u8; 64] {
        let c = curve();
        let n = &c.fnn;
        let d = bn::from_be(&self.d);
        let e = n.reduce_once(&bn::from_be(digest));
        let mut drbg = Rfc6979::new(&self.d, &bn::to_be(&e));
        loop {
            let mut kb = drbg.next();
            let k = bn::from_be(&kb);
            zeroize(&mut kb);
            if bn::is_zero(&k) == 1 || bn::lt(&k, &n.m) == 0 {
                continue;
            }
            let Some((x, _)) = c.to_affine(&c.mul(&c.g, &k)) else {
                continue;
            };
            let r = n.reduce_once(&bn::from_be(&x));
            if bn::is_zero(&r) == 1 {
                continue;
            }
            let kinv = n.inv(&n.to_mont(&k));
            let sum = n.add(&e, &n.mul_plain(&r, &d));
            let s = n.mul(&sum, &kinv);
            if bn::is_zero(&s) == 1 {
                continue;
            }
            let mut out = [0u8; 64];
            out[..32].copy_from_slice(&bn::to_be(&r));
            out[32..].copy_from_slice(&bn::to_be(&s));
            return out;
        }
    }

    /// ECDH: the 32-byte big-endian x coordinate of `d * peer`.
    ///
    /// The peer key was validated when it was parsed, so no invalid-curve attack is
    /// possible through this API.
    ///
    /// # Errors
    /// [`CryptoError::InvalidPoint`] if the result is the identity (cannot happen for a
    /// validated peer and a scalar in `1..n`).
    pub fn ecdh(&self, peer: &P256PublicKey) -> Result<[u8; 32], CryptoError> {
        let c = curve();
        let q = c
            .decode(&peer.x, &peer.y)
            .ok_or(CryptoError::InvalidPoint)?;
        let shared = c.mul(&q, &bn::from_be(&self.d));
        c.to_affine(&shared)
            .map(|(x, _)| x)
            .ok_or(CryptoError::InvalidPoint)
    }
}
