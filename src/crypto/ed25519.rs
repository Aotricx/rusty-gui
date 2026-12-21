//! Ed25519 signature **verification** (RFC 8032 §5.1.7).
//!
//! The web-secure hosted-pairing proof only needs verification, so signing is not
//! provided. Verification handles public data (key, message, signature), so this module
//! is deliberately variable-time (simple double-and-add over extended twisted-Edwards
//! coordinates). It is *cofactorless* and *strict*: `S` must be below the group order,
//! the public key and `R` must be canonical encodings (`y < p`), and a key whose `x`
//! recovery fails is rejected, as is a public key of small order (one for which a single
//! signature verifies many messages).
//!
//! Accepted key encodings: the raw 32 bytes or the 44-byte DER SubjectPublicKeyInfo
//! (`302a300506032b6570032100 || key`), matching the hosted `proofKeys` format.

use super::CryptoError;
use super::bignum::{self as bn, Mont, U256};
use super::hash::Sha512;
use std::sync::OnceLock;

const SPKI_PREFIX: [u8; 12] = [
    0x30, 0x2a, 0x30, 0x05, 0x06, 0x03, 0x2b, 0x65, 0x70, 0x03, 0x21, 0x00,
];

#[derive(Clone, Copy)]
struct Point {
    x: U256,
    y: U256,
    z: U256,
    t: U256,
}

struct Ctx {
    fp: Mont,
    order: Mont,
    d: U256,
    d2: U256,
    sqrt_m1: U256,
    base: Point,
}

fn ctx() -> &'static Ctx {
    static CTX: OnceLock<Ctx> = OnceLock::new();
    CTX.get_or_init(|| {
        let fp = Mont::new(bn::from_hex(
            "7fffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffed",
        ));
        let order = Mont::new(bn::from_hex(
            "1000000000000000000000000000000014def9dea2f79cd65812631a5cf5d3ed",
        ));
        let m = |v: u64| fp.to_mont(&[v, 0, 0, 0]);
        let d = fp.neg(&fp.mul(&m(121665), &fp.inv(&m(121666))));
        let d2 = fp.add(&d, &d);
        let sqrt_m1 = fp.pow(
            &m(2),
            &[
                0xffff_ffff_ffff_fffb,
                u64::MAX,
                u64::MAX,
                0x1fff_ffff_ffff_ffff,
            ],
        );
        let mut c = Ctx {
            fp,
            order,
            d,
            d2,
            sqrt_m1,
            base: Point {
                x: bn::ZERO,
                y: bn::ZERO,
                z: bn::ZERO,
                t: bn::ZERO,
            },
        };
        let mut enc = [0x66u8; 32];
        enc[0] = 0x58;
        // The canonical encoding of the base point (y = 4/5, even x) always decodes.
        if let Some(b) = c.decode(&enc) {
            c.base = b;
        }
        c
    })
}

impl Ctx {
    fn identity(&self) -> Point {
        Point {
            x: bn::ZERO,
            y: self.fp.one(),
            z: self.fp.one(),
            t: bn::ZERO,
        }
    }

    fn decode(&self, enc: &[u8; 32]) -> Option<Point> {
        let f = &self.fp;
        let sign = u64::from(enc[31] >> 7);
        let mut yb = *enc;
        yb[31] &= 0x7f;
        let yi = bn::from_le(&yb);
        if bn::lt(&yi, &f.m) == 0 {
            return None;
        }
        let y = f.to_mont(&yi);
        let one = f.one();
        let y2 = f.sqr(&y);
        let u = f.sub(&y2, &one);
        let v = f.add(&f.mul(&self.d, &y2), &one);
        let v3 = f.mul(&f.sqr(&v), &v);
        let v7 = f.mul(&f.sqr(&v3), &v);
        let uv7 = f.mul(&u, &v7);
        let e = [
            0xffff_ffff_ffff_fffd,
            u64::MAX,
            u64::MAX,
            0x0fff_ffff_ffff_ffff,
        ];
        let mut x = f.mul(&f.mul(&u, &v3), &f.pow(&uv7, &e));
        let vx2 = f.mul(&v, &f.sqr(&x));
        if bn::eq(&vx2, &u) == 0 {
            if bn::eq(&vx2, &f.neg(&u)) == 1 {
                x = f.mul(&x, &self.sqrt_m1);
            } else {
                return None;
            }
        }
        let plain = f.leave_mont(&x);
        let x_is_zero = bn::is_zero(&plain) == 1;
        if x_is_zero && sign == 1 {
            return None;
        }
        if (plain[0] & 1) != sign {
            x = f.neg(&x);
        }
        Some(Point {
            x,
            y,
            z: one,
            t: f.mul(&x, &y),
        })
    }

    fn encode(&self, p: &Point) -> [u8; 32] {
        let f = &self.fp;
        let zi = f.inv(&p.z);
        let x = f.leave_mont(&f.mul(&p.x, &zi));
        let y = f.leave_mont(&f.mul(&p.y, &zi));
        let mut out = bn::to_le(&y);
        out[31] |= ((x[0] & 1) as u8) << 7;
        out
    }

    /// Unified addition for `a = -1` (add-2008-hwcd-3).
    fn add(&self, p: &Point, q: &Point) -> Point {
        let f = &self.fp;
        let a = f.mul(&f.sub(&p.y, &p.x), &f.sub(&q.y, &q.x));
        let b = f.mul(&f.add(&p.y, &p.x), &f.add(&q.y, &q.x));
        let c = f.mul(&f.mul(&p.t, &self.d2), &q.t);
        let dd = f.mul(&p.z, &q.z);
        let d = f.add(&dd, &dd);
        let e = f.sub(&b, &a);
        let ff = f.sub(&d, &c);
        let g = f.add(&d, &c);
        let h = f.add(&b, &a);
        Point {
            x: f.mul(&e, &ff),
            y: f.mul(&g, &h),
            t: f.mul(&e, &h),
            z: f.mul(&ff, &g),
        }
    }

    fn neg(&self, p: &Point) -> Point {
        Point {
            x: self.fp.neg(&p.x),
            y: p.y,
            z: p.z,
            t: self.fp.neg(&p.t),
        }
    }

    /// Whether `p` lies in the order-8 subgroup: `[8]p` is the identity.
    fn has_small_order(&self, p: &Point) -> bool {
        let mut q = *p;
        for _ in 0..3 {
            q = self.add(&q, &q);
        }
        self.encode(&q) == self.encode(&self.identity())
    }

    /// Variable-time scalar multiplication (public scalars only).
    fn mul(&self, p: &Point, k: &U256) -> Point {
        let mut acc = self.identity();
        for i in (0..256).rev() {
            acc = self.add(&acc, &acc);
            if (k[i / 64] >> (i % 64)) & 1 == 1 {
                acc = self.add(&acc, p);
            }
        }
        acc
    }
}

/// A decoded Ed25519 public key.
#[derive(Clone, Copy)]
pub struct Ed25519PublicKey {
    bytes: [u8; 32],
    point: Point,
}

impl std::fmt::Debug for Ed25519PublicKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Ed25519PublicKey({})", super::hex_encode(&self.bytes))
    }
}

impl Ed25519PublicKey {
    /// Decodes a raw 32-byte key, or a 44-byte DER SubjectPublicKeyInfo.
    ///
    /// # Errors
    /// [`CryptoError::InvalidLength`] for other lengths, [`CryptoError::InvalidEncoding`]
    /// for a wrong SPKI header, [`CryptoError::InvalidPoint`] for non-canonical or
    /// off-curve encodings and points of small order.
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, CryptoError> {
        let raw: &[u8] = match bytes.len() {
            32 => bytes,
            44 => {
                if bytes[..12] != SPKI_PREFIX {
                    return Err(CryptoError::InvalidEncoding);
                }
                &bytes[12..]
            }
            _ => return Err(CryptoError::InvalidLength),
        };
        let mut enc = [0u8; 32];
        enc.copy_from_slice(raw);
        let c = ctx();
        let point = c.decode(&enc).ok_or(CryptoError::InvalidPoint)?;
        if c.has_small_order(&point) {
            return Err(CryptoError::InvalidPoint);
        }
        Ok(Self { bytes: enc, point })
    }

    /// The raw 32-byte public key.
    pub fn to_bytes(&self) -> [u8; 32] {
        self.bytes
    }

    /// Verifies `signature` (64 bytes, `R || S`) over `message`. Never panics; returns
    /// `false` for any malformed input.
    pub fn verify(&self, message: &[u8], signature: &[u8]) -> bool {
        let Ok(sig) = <&[u8; 64]>::try_from(signature) else {
            return false;
        };
        let c = ctx();
        let mut r_enc = [0u8; 32];
        let mut s_enc = [0u8; 32];
        r_enc.copy_from_slice(&sig[..32]);
        s_enc.copy_from_slice(&sig[32..]);
        let s = bn::from_le(&s_enc);
        if bn::lt(&s, &c.order.m) == 0 {
            return false;
        }
        let mut hasher = Sha512::new();
        hasher.update(&r_enc);
        hasher.update(&self.bytes);
        hasher.update(message);
        let digest = hasher.finalize();
        let mut be = digest;
        be.reverse();
        let k = c.order.reduce_be(&be);
        let lhs = c.mul(&c.base, &s);
        let rhs = c.mul(&c.neg(&self.point), &k);
        let check = c.add(&lhs, &rhs);
        c.encode(&check) == r_enc
    }
}
