//! AES-GCM (NIST SP 800-38D) with a 96-bit nonce and a 128-bit tag. Keys have 256 bits; the
//! 128-bit form exists for formats that prescribe it, such as Web Push (RFC 8188).
//!
//! Constant time: AES per [`super::aes`], GHASH as a masked shift-and-xor 128-bit
//! carry-less multiply (no tables), tag comparison via [`constant_time_eq`]. The tag is
//! checked **before** any plaintext is produced. Callers must never reuse a (key, nonce)
//! pair; the web-secure record layer derives nonces from a strict counter.
//!
//! Limits: plaintext up to `2^32 - 2` blocks is rejected with
//! [`CryptoError::InvalidLength`] (the 32-bit counter would wrap).

use super::{CryptoError, aes::Aes, constant_time_eq};

/// Nonce length in bytes (only 96-bit nonces are supported).
pub const GCM_NONCE_LEN: usize = 12;
/// Authentication tag length in bytes.
pub const GCM_TAG_LEN: usize = 16;

const MAX_BYTES: u64 = (1u64 << 32) * 16 - 64;

fn gf_mul(x: u128, y: u128) -> u128 {
    let mut z = 0u128;
    let mut v = y;
    for i in 0..128 {
        let bit = (x >> (127 - i)) & 1;
        z ^= v & 0u128.wrapping_sub(bit);
        let lsb = v & 1;
        v = (v >> 1) ^ ((0xe1u128 << 120) & 0u128.wrapping_sub(lsb));
    }
    z
}

struct Ghash {
    h: u128,
    y: u128,
}

impl Ghash {
    fn new(h: u128) -> Self {
        Self { h, y: 0 }
    }

    fn update_padded(&mut self, data: &[u8]) {
        for chunk in data.chunks(16) {
            let mut block = [0u8; 16];
            block[..chunk.len()].copy_from_slice(chunk);
            self.y = gf_mul(self.y ^ u128::from_be_bytes(block), self.h);
        }
    }

    fn finish(mut self, aad_len: usize, ct_len: usize) -> u128 {
        let lens = ((aad_len as u128 * 8) << 64) | (ct_len as u128 * 8);
        self.y = gf_mul(self.y ^ lens, self.h);
        self.y
    }
}

/// An AES-256-GCM key with its precomputed schedule and hash subkey. Reuse one value for
/// many records under the same key.
pub struct Aes256Gcm {
    aes: Aes,
    h: u128,
}

impl Aes256Gcm {
    fn wipe_hash_key(&mut self) {
        // SAFETY: a valid, aligned, exclusive reference; the volatile store is not elided.
        unsafe { std::ptr::write_volatile(&mut self.h, 0) };
        std::sync::atomic::compiler_fence(std::sync::atomic::Ordering::SeqCst);
    }
}

/// The AES schedule wipes itself; the hash subkey is wiped here.
impl Drop for Aes256Gcm {
    fn drop(&mut self) {
        self.wipe_hash_key();
    }
}

impl Aes256Gcm {
    /// Expands a 32-byte key.
    pub fn new(key: &[u8; 32]) -> Self {
        Self::with(Aes::new(key))
    }

    fn with(aes: Aes) -> Self {
        let mut zero = [0u8; 16];
        aes.encrypt_block(&mut zero);
        Self {
            aes,
            h: u128::from_be_bytes(zero),
        }
    }

    fn ctr_xor(&self, nonce: &[u8; 12], data: &mut [u8]) {
        let mut counter = 2u32;
        for chunk in data.chunks_mut(16) {
            let mut block = [0u8; 16];
            block[..12].copy_from_slice(nonce);
            block[12..].copy_from_slice(&counter.to_be_bytes());
            self.aes.encrypt_block(&mut block);
            for (d, k) in chunk.iter_mut().zip(block) {
                *d ^= k;
            }
            counter = counter.wrapping_add(1);
        }
    }

    fn tag(&self, nonce: &[u8; 12], aad: &[u8], ciphertext: &[u8]) -> [u8; 16] {
        let mut g = Ghash::new(self.h);
        g.update_padded(aad);
        g.update_padded(ciphertext);
        let s = g.finish(aad.len(), ciphertext.len());
        let mut j0 = [0u8; 16];
        j0[..12].copy_from_slice(nonce);
        j0[15] = 1;
        self.aes.encrypt_block(&mut j0);
        (s ^ u128::from_be_bytes(j0)).to_be_bytes()
    }

    /// Encrypts `plaintext`, returning `ciphertext || tag`.
    ///
    /// # Errors
    /// [`CryptoError::InvalidLength`] when the message or AAD is beyond the GCM limit.
    pub fn seal(
        &self,
        nonce: &[u8; GCM_NONCE_LEN],
        aad: &[u8],
        plaintext: &[u8],
    ) -> Result<Vec<u8>, CryptoError> {
        if plaintext.len() as u64 > MAX_BYTES || aad.len() as u64 > MAX_BYTES {
            return Err(CryptoError::InvalidLength);
        }
        let mut out = Vec::with_capacity(plaintext.len() + GCM_TAG_LEN);
        out.extend_from_slice(plaintext);
        self.ctr_xor(nonce, &mut out);
        let tag = self.tag(nonce, aad, &out);
        out.extend_from_slice(&tag);
        Ok(out)
    }

    /// Verifies and decrypts `ciphertext || tag`.
    ///
    /// # Errors
    /// [`CryptoError::InvalidLength`] if shorter than a tag (or beyond limits),
    /// [`CryptoError::AuthenticationFailed`] if the tag does not verify; no plaintext is
    /// computed in that case.
    pub fn open(
        &self,
        nonce: &[u8; GCM_NONCE_LEN],
        aad: &[u8],
        sealed: &[u8],
    ) -> Result<Vec<u8>, CryptoError> {
        if sealed.len() < GCM_TAG_LEN
            || sealed.len() as u64 > MAX_BYTES
            || aad.len() as u64 > MAX_BYTES
        {
            return Err(CryptoError::InvalidLength);
        }
        let (ct, tag) = sealed.split_at(sealed.len() - GCM_TAG_LEN);
        let expected = self.tag(nonce, aad, ct);
        if !constant_time_eq(&expected, tag) {
            return Err(CryptoError::AuthenticationFailed);
        }
        let mut out = ct.to_vec();
        self.ctr_xor(nonce, &mut out);
        Ok(out)
    }

    /// Whether the hardware AES engine is active for this key.
    pub fn uses_hardware_aes(&self) -> bool {
        self.aes.uses_hardware()
    }
}

/// One-shot AES-256-GCM encryption: returns `ciphertext || 16-byte tag`.
///
/// # Errors
/// See [`Aes256Gcm::seal`].
pub fn aes256_gcm_seal(
    key: &[u8; 32],
    nonce: &[u8; GCM_NONCE_LEN],
    aad: &[u8],
    plaintext: &[u8],
) -> Result<Vec<u8>, CryptoError> {
    Aes256Gcm::new(key).seal(nonce, aad, plaintext)
}

/// One-shot AES-256-GCM decryption of `ciphertext || tag`.
///
/// # Errors
/// See [`Aes256Gcm::open`].
pub fn aes256_gcm_open(
    key: &[u8; 32],
    nonce: &[u8; GCM_NONCE_LEN],
    aad: &[u8],
    sealed: &[u8],
) -> Result<Vec<u8>, CryptoError> {
    Aes256Gcm::new(key).open(nonce, aad, sealed)
}

/// One-shot AES-128-GCM encryption: returns `ciphertext || 16-byte tag`. Choose
/// [`aes256_gcm_seal`] unless a format asks for this one.
///
/// # Errors
/// See [`Aes256Gcm::seal`].
pub fn aes128_gcm_seal(
    key: &[u8; 16],
    nonce: &[u8; GCM_NONCE_LEN],
    aad: &[u8],
    plaintext: &[u8],
) -> Result<Vec<u8>, CryptoError> {
    Aes256Gcm::with(Aes::new_128(key)).seal(nonce, aad, plaintext)
}

/// One-shot AES-128-GCM decryption of `ciphertext || tag`.
///
/// # Errors
/// See [`Aes256Gcm::open`].
pub fn aes128_gcm_open(
    key: &[u8; 16],
    nonce: &[u8; GCM_NONCE_LEN],
    aad: &[u8],
    sealed: &[u8],
) -> Result<Vec<u8>, CryptoError> {
    Aes256Gcm::with(Aes::new_128(key)).open(nonce, aad, sealed)
}

#[cfg(test)]
mod hash_key_tests {
    use super::*;

    #[test]
    fn the_hash_subkey_is_wiped() {
        let mut key = Aes256Gcm::new(&[7; 32]);
        assert_ne!(key.h, 0);
        key.wipe_hash_key();
        assert_eq!(key.h, 0);
    }
}
