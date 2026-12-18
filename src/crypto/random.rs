//! Randomness sources.
//!
//! [`OsRandom`] reads the kernel CSPRNG through `/dev/urandom` on Unix (Linux, macOS,
//! BSDs) and `BCryptGenRandom` (system-preferred RNG) on Windows; other targets return
//! [`CryptoError::RandomUnavailable`], and callers there must supply their own
//! [`SecureRandom`]. [`TestRandom`] is a deterministic generator for tests and
//! reproducible fixtures only.

use super::{CryptoError, hash::hmac_sha256_parts};

/// A cryptographically secure byte source.
pub trait SecureRandom {
    /// Fills `buf` entirely with random bytes.
    ///
    /// # Errors
    /// [`CryptoError::RandomUnavailable`] when the source cannot deliver.
    fn fill(&mut self, buf: &mut [u8]) -> Result<(), CryptoError>;

    /// Returns `N` random bytes.
    ///
    /// # Errors
    /// Propagates [`SecureRandom::fill`] failures.
    fn bytes<const N: usize>(&mut self) -> Result<[u8; N], CryptoError>
    where
        Self: Sized,
    {
        let mut out = [0u8; N];
        self.fill(&mut out)?;
        Ok(out)
    }
}

/// Operating-system entropy (see the module docs for the Windows gap).
#[derive(Debug, Default, Clone, Copy)]
pub struct OsRandom;

impl SecureRandom for OsRandom {
    #[cfg(unix)]
    fn fill(&mut self, buf: &mut [u8]) -> Result<(), CryptoError> {
        use std::io::Read;
        let mut file =
            std::fs::File::open("/dev/urandom").map_err(|_| CryptoError::RandomUnavailable)?;
        file.read_exact(buf)
            .map_err(|_| CryptoError::RandomUnavailable)
    }

    #[cfg(windows)]
    fn fill(&mut self, buf: &mut [u8]) -> Result<(), CryptoError> {
        #[link(name = "bcrypt")]
        unsafe extern "system" {
            fn BCryptGenRandom(
                algorithm: *mut std::ffi::c_void,
                buffer: *mut u8,
                count: u32,
                flags: u32,
            ) -> i32;
        }
        // BCRYPT_USE_SYSTEM_PREFERRED_RNG
        const SYSTEM_RNG: u32 = 2;
        for chunk in buf.chunks_mut(u32::MAX as usize) {
            // SAFETY: the pointer and length describe a valid, writable slice.
            let status = unsafe {
                BCryptGenRandom(
                    std::ptr::null_mut(),
                    chunk.as_mut_ptr(),
                    chunk.len() as u32,
                    SYSTEM_RNG,
                )
            };
            if status != 0 {
                return Err(CryptoError::RandomUnavailable);
            }
        }
        Ok(())
    }

    #[cfg(not(any(unix, windows)))]
    fn fill(&mut self, _buf: &mut [u8]) -> Result<(), CryptoError> {
        Err(CryptoError::RandomUnavailable)
    }
}

/// Deterministic HMAC-DRBG-style generator seeded from caller bytes. **Not secure for
/// production**: anyone who knows the seed knows every output. Use it to make tests and
/// fixtures reproducible.
#[derive(Clone)]
pub struct TestRandom {
    key: [u8; 32],
    value: [u8; 32],
}

impl TestRandom {
    /// Creates a generator from an arbitrary seed.
    pub fn new(seed: &[u8]) -> Self {
        let mut key = [0u8; 32];
        let mut value = [1u8; 32];
        key = hmac_sha256_parts(&key, &[&value, &[0], seed]);
        value = hmac_sha256_parts(&key, &[&value]);
        key = hmac_sha256_parts(&key, &[&value, &[1], seed]);
        value = hmac_sha256_parts(&key, &[&value]);
        Self { key, value }
    }
}

impl SecureRandom for TestRandom {
    fn fill(&mut self, buf: &mut [u8]) -> Result<(), CryptoError> {
        for chunk in buf.chunks_mut(32) {
            self.value = hmac_sha256_parts(&self.key, &[&self.value]);
            chunk.copy_from_slice(&self.value[..chunk.len()]);
        }
        self.key = hmac_sha256_parts(&self.key, &[&self.value, &[0]]);
        self.value = hmac_sha256_parts(&self.key, &[&self.value]);
        Ok(())
    }
}
