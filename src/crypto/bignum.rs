//! Fixed-width 256-bit modular arithmetic in Montgomery form.
//!
//! All operations take a fixed number of steps regardless of operand values: carries and
//! borrows are propagated through masks, conditional subtraction is a masked select, and
//! exponentiation (used for inversion) walks every exponent bit with a masked multiply.
//! Moduli must be odd. Values handed to [`Mont`] methods must be reduced (`< modulus`).

use std::hint::black_box;

/// Four little-endian 64-bit limbs.
pub(crate) type U256 = [u64; 4];

pub(crate) const ZERO: U256 = [0; 4];

/// `0` or `u64::MAX` from a 0/1 flag; the barrier discourages branch conversion.
#[inline]
pub(crate) fn mask(flag: u64) -> u64 {
    black_box(0u64.wrapping_sub(flag & 1))
}

#[inline]
fn adc(a: u64, b: u64, carry: u64) -> (u64, u64) {
    let t = u128::from(a) + u128::from(b) + u128::from(carry);
    (t as u64, (t >> 64) as u64)
}

#[inline]
fn sbb(a: u64, b: u64, borrow: u64) -> (u64, u64) {
    let t = u128::from(a)
        .wrapping_sub(u128::from(b))
        .wrapping_sub(u128::from(borrow));
    (t as u64, ((t >> 64) as u64) & 1)
}

pub(crate) fn add_carry(a: &U256, b: &U256) -> (U256, u64) {
    let mut r = ZERO;
    let mut c = 0;
    for i in 0..4 {
        (r[i], c) = adc(a[i], b[i], c);
    }
    (r, c)
}

pub(crate) fn sub_borrow(a: &U256, b: &U256) -> (U256, u64) {
    let mut r = ZERO;
    let mut bw = 0;
    for i in 0..4 {
        (r[i], bw) = sbb(a[i], b[i], bw);
    }
    (r, bw)
}

/// Returns `a` when `m == u64::MAX`, else `b`.
pub(crate) fn select(m: u64, a: &U256, b: &U256) -> U256 {
    let mut r = ZERO;
    for i in 0..4 {
        r[i] = (a[i] & m) | (b[i] & !m);
    }
    r
}

/// `1` when `a == 0`.
pub(crate) fn is_zero(a: &U256) -> u64 {
    let any = a[0] | a[1] | a[2] | a[3];
    black_box(((any | any.wrapping_neg()) >> 63) ^ 1)
}

/// `1` when `a == b`.
pub(crate) fn eq(a: &U256, b: &U256) -> u64 {
    let mut d = 0;
    for i in 0..4 {
        d |= a[i] ^ b[i];
    }
    black_box(((d | d.wrapping_neg()) >> 63) ^ 1)
}

/// `1` when `a < b`.
pub(crate) fn lt(a: &U256, b: &U256) -> u64 {
    sub_borrow(a, b).1
}

pub(crate) fn from_be(bytes: &[u8; 32]) -> U256 {
    let mut r = ZERO;
    for i in 0..4 {
        let mut w = [0u8; 8];
        w.copy_from_slice(&bytes[24 - 8 * i..32 - 8 * i]);
        r[i] = u64::from_be_bytes(w);
    }
    r
}

pub(crate) fn to_be(a: &U256) -> [u8; 32] {
    let mut out = [0u8; 32];
    for i in 0..4 {
        out[24 - 8 * i..32 - 8 * i].copy_from_slice(&a[i].to_be_bytes());
    }
    out
}

pub(crate) fn from_le(bytes: &[u8; 32]) -> U256 {
    let mut r = ZERO;
    for i in 0..4 {
        let mut w = [0u8; 8];
        w.copy_from_slice(&bytes[8 * i..8 * i + 8]);
        r[i] = u64::from_le_bytes(w);
    }
    r
}

pub(crate) fn to_le(a: &U256) -> [u8; 32] {
    let mut out = [0u8; 32];
    for i in 0..4 {
        out[8 * i..8 * i + 8].copy_from_slice(&a[i].to_le_bytes());
    }
    out
}

/// Parses a 64-digit big-endian hex constant. Only used for compile-time-known strings.
pub(crate) fn from_hex(s: &str) -> U256 {
    let mut bytes = [0u8; 32];
    for (i, b) in bytes.iter_mut().enumerate() {
        *b = u8::from_str_radix(s.get(2 * i..2 * i + 2).unwrap_or("00"), 16).unwrap_or(0);
    }
    from_be(&bytes)
}

/// Montgomery arithmetic context for an odd 256-bit modulus.
pub(crate) struct Mont {
    pub(crate) m: U256,
    n0: u64,
    r1: U256,
    r2: U256,
}

impl Mont {
    pub(crate) fn new(m: U256) -> Self {
        // n0 = -m^-1 mod 2^64 by Newton iteration.
        let mut inv = 1u64;
        for _ in 0..6 {
            inv = inv.wrapping_mul(2u64.wrapping_sub(m[0].wrapping_mul(inv)));
        }
        let mut ctx = Self {
            m,
            n0: inv.wrapping_neg(),
            r1: ZERO,
            r2: ZERO,
        };
        // R mod m and R^2 mod m by repeated modular doubling of 1.
        let mut x = [1, 0, 0, 0];
        for _ in 0..256 {
            x = ctx.add(&x, &x);
        }
        ctx.r1 = x;
        for _ in 0..256 {
            x = ctx.add(&x, &x);
        }
        ctx.r2 = x;
        ctx
    }

    /// The Montgomery representation of 1.
    pub(crate) fn one(&self) -> U256 {
        self.r1
    }

    pub(crate) fn add(&self, a: &U256, b: &U256) -> U256 {
        let (s, c) = add_carry(a, b);
        let (t, bw) = sub_borrow(&s, &self.m);
        // Use the reduced value when the sum overflowed or the subtraction did not borrow.
        let use_t = mask(c | (bw ^ 1));
        select(use_t, &t, &s)
    }

    pub(crate) fn sub(&self, a: &U256, b: &U256) -> U256 {
        let (d, bw) = sub_borrow(a, b);
        let (t, _) = add_carry(&d, &self.m);
        select(mask(bw), &t, &d)
    }

    pub(crate) fn neg(&self, a: &U256) -> U256 {
        self.sub(&ZERO, a)
    }

    /// Montgomery product `a * b / R mod m`.
    pub(crate) fn mul(&self, a: &U256, b: &U256) -> U256 {
        let mut t = [0u64; 6];
        for &bi in b.iter() {
            let mut carry = 0u64;
            for j in 0..4 {
                let v = u128::from(t[j]) + u128::from(a[j]) * u128::from(bi) + u128::from(carry);
                t[j] = v as u64;
                carry = (v >> 64) as u64;
            }
            let v = u128::from(t[4]) + u128::from(carry);
            t[4] = v as u64;
            t[5] = (v >> 64) as u64;
            let q = t[0].wrapping_mul(self.n0);
            let v = u128::from(t[0]) + u128::from(q) * u128::from(self.m[0]);
            let mut carry = (v >> 64) as u64;
            for j in 1..4 {
                let v =
                    u128::from(t[j]) + u128::from(q) * u128::from(self.m[j]) + u128::from(carry);
                t[j - 1] = v as u64;
                carry = (v >> 64) as u64;
            }
            let v = u128::from(t[4]) + u128::from(carry);
            t[3] = v as u64;
            t[4] = t[5] + (v >> 64) as u64;
        }
        let r = [t[0], t[1], t[2], t[3]];
        let (s, bw) = sub_borrow(&r, &self.m);
        let use_s = mask(t[4] | (bw ^ 1));
        select(use_s, &s, &r)
    }

    pub(crate) fn sqr(&self, a: &U256) -> U256 {
        self.mul(a, a)
    }

    pub(crate) fn to_mont(&self, a: &U256) -> U256 {
        self.mul(a, &self.r2)
    }

    pub(crate) fn leave_mont(&self, a: &U256) -> U256 {
        self.mul(a, &[1, 0, 0, 0])
    }

    /// `a * b mod m` for plain (non-Montgomery) inputs and output.
    pub(crate) fn mul_plain(&self, a: &U256, b: &U256) -> U256 {
        self.mul(a, &self.to_mont(b))
    }

    /// `base^exp` for a Montgomery `base` and a public-length exponent; visits all 256 bits.
    pub(crate) fn pow(&self, base: &U256, exp: &U256) -> U256 {
        let mut acc = self.r1;
        for i in (0..256).rev() {
            acc = self.sqr(&acc);
            let bit = (exp[i / 64] >> (i % 64)) & 1;
            let prod = self.mul(&acc, base);
            acc = select(mask(bit), &prod, &acc);
        }
        acc
    }

    /// Inverse of a Montgomery value by Fermat's little theorem (modulus must be prime).
    /// Maps zero to zero.
    pub(crate) fn inv(&self, a: &U256) -> U256 {
        let two = [2, 0, 0, 0];
        let (e, _) = sub_borrow(&self.m, &two);
        self.pow(a, &e)
    }

    /// Reduces an arbitrary-length big-endian byte string modulo `m` (bit-serial; for
    /// hashes and wide scalars, which are not secret in the uses here or are processed
    /// in fixed time per length).
    pub(crate) fn reduce_be(&self, bytes: &[u8]) -> U256 {
        let mut acc = ZERO;
        for &byte in bytes {
            for bit in (0..8).rev() {
                acc = self.add(&acc, &acc);
                let with = self.add(&acc, &[1, 0, 0, 0]);
                acc = select(mask(u64::from((byte >> bit) & 1)), &with, &acc);
            }
        }
        acc
    }

    /// Reduces a value known to be `< 2 * m` with a single masked subtraction.
    pub(crate) fn reduce_once(&self, a: &U256) -> U256 {
        let (s, bw) = sub_borrow(a, &self.m);
        select(mask(bw ^ 1), &s, a)
    }
}
