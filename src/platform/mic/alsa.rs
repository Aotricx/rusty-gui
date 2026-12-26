//! ALSA capture on the `default` PCM, loaded at run time from `libasound`.

// SAFETY, for each `unsafe` block here without a reason of its own: a function of `libasound` is
// called with the signature of its header and the open PCM, which one thread uses and closes once;
// buffers are passed with their own length in frames.

use super::MicConfig;
use super::MicError;
use super::blocking::Reader;
use super::pulse::symbol;
use crate::platform::synth::dl::Library;
use std::ffi::{c_char, c_int, c_long, c_uint, c_void};
use std::ptr;

type Open = unsafe extern "C" fn(*mut *mut c_void, *const c_char, c_int, c_int) -> c_int;
type SetParams =
    unsafe extern "C" fn(*mut c_void, c_int, c_int, c_uint, c_uint, c_int, c_uint) -> c_int;
type ReadI = unsafe extern "C" fn(*mut c_void, *mut c_void, std::ffi::c_ulong) -> c_long;
type Recover = unsafe extern "C" fn(*mut c_void, c_int, c_int) -> c_int;
type Close = unsafe extern "C" fn(*mut c_void) -> c_int;

/// A capture PCM delivering interleaved S16 mono.
pub(super) struct AlsaReader {
    pcm: *mut c_void,
    read: ReadI,
    recover: Recover,
    close: Close,
    _library: Library,
}

impl AlsaReader {
    /// Opens the default capture device at the config's rate.
    pub(super) fn open(config: MicConfig) -> Result<Self, MicError> {
        let library = Library::open(&[c"libasound.so.2", c"libasound.so"])
            .ok_or_else(|| MicError::Unsupported("libasound is not installed".into()))?;
        // The signatures are those of alsa/pcm.h.
        let open: Open = symbol(&library, c"snd_pcm_open")?;
        let set_params: SetParams = symbol(&library, c"snd_pcm_set_params")?;
        let read: ReadI = symbol(&library, c"snd_pcm_readi")?;
        let recover: Recover = symbol(&library, c"snd_pcm_recover")?;
        let close: Close = symbol(&library, c"snd_pcm_close")?;
        let mut pcm: *mut c_void = ptr::null_mut();
        // SND_PCM_STREAM_CAPTURE = 1
        let status = unsafe { open(&mut pcm, c"default".as_ptr(), 1, 0) };
        if status < 0 {
            return Err(match -status {
                13 | 1 => MicError::Denied,   // EACCES, EPERM
                16 => MicError::Busy,         // EBUSY
                2 | 19 => MicError::NotFound, // ENOENT, ENODEV
                code => MicError::Failed(format!("snd_pcm_open error {code}")),
            });
        }
        // S16_LE = 2, RW_INTERLEAVED = 3, one channel, resampling allowed, 4 chunks of latency.
        let latency_us = config.chunk_ms.saturating_mul(4_000);
        let status = unsafe { set_params(pcm, 2, 3, 1, config.sample_rate, 1, latency_us) };
        if status < 0 {
            unsafe { close(pcm) };
            return Err(MicError::Failed(format!(
                "snd_pcm_set_params error {}",
                -status
            )));
        }
        Ok(Self {
            pcm,
            read,
            recover,
            close,
            _library: library,
        })
    }
}

impl Reader for AlsaReader {
    fn read(&mut self, out: &mut [i16]) -> Result<(), MicError> {
        let mut done = 0;
        while done < out.len() {
            let got = unsafe {
                (self.read)(
                    self.pcm,
                    out[done..].as_mut_ptr().cast(),
                    (out.len() - done) as std::ffi::c_ulong,
                )
            };
            if got < 0 {
                // Overruns (-EPIPE) and suspends are recoverable.
                let fixed = unsafe { (self.recover)(self.pcm, got as c_int, 1) };
                if fixed < 0 {
                    return Err(MicError::Failed(format!("snd_pcm_readi error {}", -got)));
                }
            } else {
                done += got as usize;
            }
        }
        Ok(())
    }
}

impl Drop for AlsaReader {
    fn drop(&mut self) {
        unsafe { (self.close)(self.pcm) };
    }
}
