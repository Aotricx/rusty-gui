//! PulseAudio "simple" API, loaded at run time from `libpulse-simple`.

// SAFETY, for each `unsafe` block here without a reason of its own: a function of `libpulse-simple`
// is called with the signature of its header and the open stream, which one thread uses and frees
// once; buffers are passed with their own length in bytes.

use super::MicConfig;
use super::MicError;
use super::blocking::Reader;
use crate::platform::{identity::app_identity, synth::dl::Library};
use std::ffi::{CStr, CString, c_char, c_int, c_void};
use std::ptr;

/// Looks up `name`, whose C signature is `T`.
pub(super) fn symbol<T: Copy>(library: &Library, name: &CStr) -> Result<T, MicError> {
    library.symbol(name).ok_or_else(|| {
        MicError::Unsupported(format!("audio library lacks {}", name.to_string_lossy()))
    })
}

#[repr(C)]
struct SampleSpec {
    format: c_int,
    rate: u32,
    channels: u8,
}

#[repr(C)]
struct BufferAttr {
    max_length: u32,
    target_length: u32,
    prebuffer: u32,
    min_request: u32,
    fragment_size: u32,
}

type New = unsafe extern "C" fn(
    *const c_char,
    *const c_char,
    c_int,
    *const c_char,
    *const c_char,
    *const SampleSpec,
    *const c_void,
    *const BufferAttr,
    *mut c_int,
) -> *mut c_void;
type Read = unsafe extern "C" fn(*mut c_void, *mut c_void, usize, *mut c_int) -> c_int;
type Free = unsafe extern "C" fn(*mut c_void);

/// A recording stream on the default source.
pub(super) struct PulseReader {
    stream: *mut c_void,
    read: Read,
    free: Free,
    _library: Library,
}

impl PulseReader {
    /// Connects to the sound server and starts recording 16-bit mono at the config's rate.
    pub(super) fn open(config: MicConfig) -> Result<Self, MicError> {
        let library = Library::open(&[c"libpulse-simple.so.0", c"libpulse-simple.so"])
            .ok_or_else(|| MicError::Unsupported("libpulse-simple is not installed".into()))?;
        // The signatures are those of pulse/simple.h.
        let new: New = symbol(&library, c"pa_simple_new")?;
        let read: Read = symbol(&library, c"pa_simple_read")?;
        let free: Free = symbol(&library, c"pa_simple_free")?;
        let spec = SampleSpec {
            format: 3, // PA_SAMPLE_S16LE
            rate: config.sample_rate,
            channels: 1,
        };
        let attr = BufferAttr {
            max_length: u32::MAX,
            target_length: u32::MAX,
            prebuffer: u32::MAX,
            min_request: u32::MAX,
            fragment_size: (config.chunk_frames() * 2) as u32,
        };
        // Volume controls and microphone signs show this name.
        let name = CString::new(app_identity().id.as_str()).unwrap_or_default();
        let mut error: c_int = 0;
        let stream = unsafe {
            new(
                ptr::null(),
                name.as_ptr(),
                2, // PA_STREAM_RECORD
                ptr::null(),
                c"microphone".as_ptr(),
                &spec,
                ptr::null(),
                &attr,
                &mut error,
            )
        };
        if stream.is_null() {
            return Err(match error {
                1 => MicError::Denied,                // PA_ERR_ACCESS
                5 | 6 | 7 | 15 => MicError::NotFound, // no entity, refused, no server
                code => MicError::Failed(format!("pa_simple_new error {code}")),
            });
        }
        Ok(Self {
            stream,
            read,
            free,
            _library: library,
        })
    }
}

impl Reader for PulseReader {
    fn read(&mut self, out: &mut [i16]) -> Result<(), MicError> {
        let mut error: c_int = 0;
        let status = unsafe {
            (self.read)(
                self.stream,
                out.as_mut_ptr().cast(),
                out.len() * 2,
                &mut error,
            )
        };
        if status < 0 {
            Err(MicError::Failed(format!("pa_simple_read error {error}")))
        } else {
            Ok(())
        }
    }
}

impl Drop for PulseReader {
    fn drop(&mut self) {
        unsafe { (self.free)(self.stream) }
    }
}
