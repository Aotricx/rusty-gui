//! AES block encryption (FIPS 197) with keys of 256 and 128 bits, encrypt direction only (GCM
//! needs nothing else).
//!
//! Two interchangeable engines are selected once per key:
//!
//! * **Hardware**: AES-NI on x86_64 and the Armv8 crypto extension on aarch64, chosen by
//!   runtime feature detection. Constant time by design of the instructions.
//! * **Portable**: a bitsliced implementation. The S-box is computed algebraically
//!   (inversion in GF(2^8) as `x^254`, then the affine map) on 16 bytes in parallel
//!   using only AND/XOR/shift on bit planes, so there are no S-box tables and no
//!   secret-dependent branches or indices. It is slower (a few MB/s) but constant time.
//!
//! The key schedule always uses the portable S-box, since it runs once per key.

pub(crate) struct Aes {
    /// Eleven for a key of 128 bits. The rest stays empty and unused.
    round_keys: [[u8; 16]; 15],
    /// 14 or 10.
    rounds: usize,
    hardware: bool,
}

type Planes = [u16; 8];

fn to_planes(bytes: &[u8; 16]) -> Planes {
    let mut p = [0u16; 8];
    for (j, &b) in bytes.iter().enumerate() {
        for (i, plane) in p.iter_mut().enumerate() {
            *plane |= u16::from((b >> i) & 1) << j;
        }
    }
    p
}

fn from_planes(p: &Planes) -> [u8; 16] {
    let mut out = [0u8; 16];
    for (j, byte) in out.iter_mut().enumerate() {
        for (i, plane) in p.iter().enumerate() {
            *byte |= (((plane >> j) & 1) as u8) << i;
        }
    }
    out
}

/// Multiplication in GF(2^8) modulo x^8 + x^4 + x^3 + x + 1, on bit planes.
fn gmul(a: &Planes, b: &Planes) -> Planes {
    let mut r = [0u16; 8];
    let mut a = *a;
    for bit in b {
        for k in 0..8 {
            r[k] ^= a[k] & bit;
        }
        let c = a[7];
        a = [c, a[0] ^ c, a[1], a[2] ^ c, a[3] ^ c, a[4], a[5], a[6]];
    }
    r
}

fn sbox_planes(x: &Planes) -> Planes {
    // x^254 via x^3, x^7, x^63, x^127 (4 multiplications).
    let x2 = gmul(x, x);
    let x3 = gmul(&x2, x);
    let x6 = gmul(&x3, &x3);
    let x7 = gmul(&x6, x);
    let x14 = gmul(&x7, &x7);
    let x28 = gmul(&x14, &x14);
    let x56 = gmul(&x28, &x28);
    let x63 = gmul(&x56, &x7);
    let x126 = gmul(&x63, &x63);
    let x127 = gmul(&x126, x);
    let inv = gmul(&x127, &x127);
    let mut out = [0u16; 8];
    for i in 0..8 {
        out[i] = inv[i] ^ inv[(i + 4) % 8] ^ inv[(i + 5) % 8] ^ inv[(i + 6) % 8] ^ inv[(i + 7) % 8];
    }
    for i in [0usize, 1, 5, 6] {
        out[i] ^= 0xffff;
    }
    out
}

/// SubBytes on 16 bytes at once, in constant time.
fn sub_bytes(state: &mut [u8; 16]) {
    *state = from_planes(&sbox_planes(&to_planes(state)));
}

fn xtime(b: u8) -> u8 {
    (b << 1) ^ (0x1b & 0u8.wrapping_sub(b >> 7))
}

fn shift_rows(s: &mut [u8; 16]) {
    let t = *s;
    for c in 0..4 {
        for r in 0..4 {
            s[4 * c + r] = t[4 * ((c + r) % 4) + r];
        }
    }
}

fn mix_columns(s: &mut [u8; 16]) {
    for col in s.chunks_exact_mut(4) {
        let [a0, a1, a2, a3] = [col[0], col[1], col[2], col[3]];
        let all = a0 ^ a1 ^ a2 ^ a3;
        col[0] = a0 ^ all ^ xtime(a0 ^ a1);
        col[1] = a1 ^ all ^ xtime(a1 ^ a2);
        col[2] = a2 ^ all ^ xtime(a2 ^ a3);
        col[3] = a3 ^ all ^ xtime(a3 ^ a0);
    }
}

fn xor16(a: &mut [u8; 16], b: &[u8; 16]) {
    for (x, y) in a.iter_mut().zip(b) {
        *x ^= y;
    }
}

impl Aes {
    pub(crate) fn new(key: &[u8; 32]) -> Self {
        Self::expand(key)
    }

    pub(crate) fn new_128(key: &[u8; 16]) -> Self {
        Self::expand(key)
    }

    fn expand(key: &[u8]) -> Self {
        let long = key.len() / 4;
        let rounds = long + 6;
        let mut words = [[0u8; 4]; 60];
        for (w, part) in words.iter_mut().zip(key.chunks_exact(4)) {
            w.copy_from_slice(part);
        }
        let mut rcon = 1u8;
        for i in long..4 * (rounds + 1) {
            let mut t = words[i - 1];
            if i % long == 0 {
                t = [t[1], t[2], t[3], t[0]];
                let mut lane = [0u8; 16];
                lane[..4].copy_from_slice(&t);
                sub_bytes(&mut lane);
                t.copy_from_slice(&lane[..4]);
                t[0] ^= rcon;
                rcon = xtime(rcon);
            } else if long == 8 && i % 8 == 4 {
                let mut lane = [0u8; 16];
                lane[..4].copy_from_slice(&t);
                sub_bytes(&mut lane);
                t.copy_from_slice(&lane[..4]);
            }
            for j in 0..4 {
                words[i][j] = words[i - long][j] ^ t[j];
            }
        }
        let mut round_keys = [[0u8; 16]; 15];
        for (r, rk) in round_keys.iter_mut().enumerate() {
            for c in 0..4 {
                rk[4 * c..4 * c + 4].copy_from_slice(&words[4 * r + c]);
            }
        }
        for w in words.iter_mut() {
            super::zeroize(w);
        }
        Self {
            round_keys,
            rounds,
            hardware: hardware_available(),
        }
    }

    /// Encrypts one block in place with the best available constant-time engine.
    pub(crate) fn encrypt_block(&self, block: &mut [u8; 16]) {
        if self.hardware && self.encrypt_hardware(block) {
            return;
        }
        self.encrypt_portable(block);
    }

    /// Portable bitsliced engine (always available; used by tests to cross-check hardware).
    pub(crate) fn encrypt_portable(&self, block: &mut [u8; 16]) {
        xor16(block, &self.round_keys[0]);
        for rk in &self.round_keys[1..self.rounds] {
            sub_bytes(block);
            shift_rows(block);
            mix_columns(block);
            xor16(block, rk);
        }
        sub_bytes(block);
        shift_rows(block);
        xor16(block, &self.round_keys[self.rounds]);
    }

    /// Reports whether the hardware engine is in use (for diagnostics and tests).
    pub(crate) fn uses_hardware(&self) -> bool {
        self.hardware
    }

    pub(crate) fn encrypt_hardware(&self, block: &mut [u8; 16]) -> bool {
        #[cfg(target_arch = "x86_64")]
        {
            // SAFETY: `hardware` is only true after `is_x86_feature_detected!("aes")`.
            unsafe { x86::encrypt(&self.round_keys, self.rounds, block) };
            true
        }
        #[cfg(target_arch = "aarch64")]
        {
            // SAFETY: `hardware` is only true after runtime detection of the `aes` feature.
            unsafe { arm::encrypt(&self.round_keys, self.rounds, block) };
            true
        }
        #[cfg(not(any(target_arch = "x86_64", target_arch = "aarch64")))]
        {
            let _ = block;
            false
        }
    }
}

impl Drop for Aes {
    fn drop(&mut self) {
        for rk in self.round_keys.iter_mut() {
            super::zeroize(rk);
        }
    }
}

fn hardware_available() -> bool {
    #[cfg(target_arch = "x86_64")]
    {
        std::arch::is_x86_feature_detected!("aes") && std::arch::is_x86_feature_detected!("sse2")
    }
    #[cfg(target_arch = "aarch64")]
    {
        std::arch::is_aarch64_feature_detected!("aes")
    }
    #[cfg(not(any(target_arch = "x86_64", target_arch = "aarch64")))]
    {
        false
    }
}

#[cfg(target_arch = "x86_64")]
mod x86 {
    use std::arch::x86_64::*;

    #[target_feature(enable = "aes,sse2")]
    pub(super) unsafe fn encrypt(rks: &[[u8; 16]; 15], rounds: usize, block: &mut [u8; 16]) {
        // SAFETY: all pointers come from valid 16-byte arrays; loads and stores are unaligned.
        unsafe {
            let mut s = _mm_loadu_si128(block.as_ptr().cast());
            s = _mm_xor_si128(s, _mm_loadu_si128(rks[0].as_ptr().cast()));
            for rk in &rks[1..rounds] {
                s = _mm_aesenc_si128(s, _mm_loadu_si128(rk.as_ptr().cast()));
            }
            s = _mm_aesenclast_si128(s, _mm_loadu_si128(rks[rounds].as_ptr().cast()));
            _mm_storeu_si128(block.as_mut_ptr().cast(), s);
        }
    }
}

#[cfg(target_arch = "aarch64")]
mod arm {
    use std::arch::aarch64::*;

    #[target_feature(enable = "aes,neon")]
    pub(super) unsafe fn encrypt(rks: &[[u8; 16]; 15], rounds: usize, block: &mut [u8; 16]) {
        // SAFETY: all pointers come from valid 16-byte arrays.
        unsafe {
            let mut s = vld1q_u8(block.as_ptr());
            for rk in &rks[..rounds - 1] {
                s = vaesmcq_u8(vaeseq_u8(s, vld1q_u8(rk.as_ptr())));
            }
            s = vaeseq_u8(s, vld1q_u8(rks[rounds - 1].as_ptr()));
            s = veorq_u8(s, vld1q_u8(rks[rounds].as_ptr()));
            vst1q_u8(block.as_mut_ptr(), s);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fips197_c3_portable_and_hardware() {
        let key: [u8; 32] = std::array::from_fn(|i| i as u8);
        let pt: [u8; 16] = std::array::from_fn(|i| (i * 0x11) as u8);
        let expected = [
            0x8e, 0xa2, 0xb7, 0xca, 0x51, 0x67, 0x45, 0xbf, 0xea, 0xfc, 0x49, 0x90, 0x4b, 0x49,
            0x60, 0x89,
        ];
        let aes = Aes::new(&key);
        let mut b = pt;
        aes.encrypt_portable(&mut b);
        assert_eq!(b, expected);
        let mut b = pt;
        aes.encrypt_block(&mut b);
        assert_eq!(b, expected);
        if aes.uses_hardware() {
            let mut b = pt;
            assert!(aes.encrypt_hardware(&mut b));
            assert_eq!(b, expected);
        }
    }

    #[test]
    fn fips197_appendix_c1_short_key() {
        let key: [u8; 16] = core::array::from_fn(|i| i as u8);
        let block: [u8; 16] = core::array::from_fn(|i| (i * 0x11) as u8);
        let expected = 0x69c4_e0d8_6a7b_0430_d8cd_b780_70b4_c55a_u128.to_be_bytes();
        let aes = Aes::new_128(&key);
        let mut b = block;
        aes.encrypt_portable(&mut b);
        assert_eq!(b, expected);
        let mut b = block;
        aes.encrypt_block(&mut b);
        assert_eq!(b, expected);
    }

    #[test]
    fn sbox_matches_known_values() {
        let mut s = [0u8; 16];
        for (i, v) in s.iter_mut().enumerate() {
            *v = [
                0x00, 0x01, 0x53, 0xff, 0x63, 0x7c, 0x10, 0x80, 0xaa, 0x55, 0x0f, 0xf0, 2, 3, 4, 5,
            ][i];
        }
        sub_bytes(&mut s);
        assert_eq!(&s[..4], &[0x63, 0x7c, 0xed, 0x16]);
    }

    #[test]
    fn portable_and_hardware_agree_on_random_inputs() {
        let mut rng = super::super::TestRandom::new(b"aes cross-check");
        for _ in 0..64 {
            let Ok(key) = super::super::SecureRandom::bytes::<32>(&mut rng) else {
                return;
            };
            let Ok(block) = super::super::SecureRandom::bytes::<16>(&mut rng) else {
                return;
            };
            let aes = Aes::new(&key);
            let mut portable = block;
            aes.encrypt_portable(&mut portable);
            let mut dispatched = block;
            aes.encrypt_block(&mut dispatched);
            assert_eq!(portable, dispatched);
        }
    }

    #[test]
    fn portable_engine_throughput_report() {
        let aes = Aes::new(&[3; 32]);
        let mut block = [0u8; 16];
        let start = std::time::Instant::now();
        for _ in 0..4096 {
            aes.encrypt_portable(&mut block);
        }
        eprintln!(
            "portable AES: 4096 blocks (64 KiB) in {:?}",
            start.elapsed()
        );
    }
}
