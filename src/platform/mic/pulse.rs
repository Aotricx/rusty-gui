//! PulseAudio "simple" API, loaded at run time from `libpulse-simple`.

use super::MicConfig;
use super::MicError;
use super::blocking::Reader;
use std::ffi::{c_char, c_int, c_void};
use std::ptr;

#[link(name = "dl")]
unsafe extern "C" {
    fn dlopen(name: *const c_char, flags: c_int) -> *mut c_void;
    fn dlsym(handle: *mut c_void, symbol: *const c_char) -> *mut c_void;
    fn dlclose(handle: *mut c_void) -> c_int;
}

/// A shared library opened with `dlopen`, closed on drop.
pub(super) struct Library(*mut c_void);

impl Library {
    /// Opens the first of `names` that loads.
    pub(super) fn open(names: &[&std::ffi::CStr]) -> Option<Self> {
        names
            .iter()
            .map(|name| unsafe { dlopen(name.as_ptr(), 2) }) // RTLD_NOW
            .find(|handle| !handle.is_null())
            .map(Self)
    }

    /// Looks up a function; `symbol` must be NUL-terminated.
    pub(super) fn symbol(&self, symbol: &'static str) -> Result<*mut c_void, MicError> {
        let found = unsafe { dlsym(self.0, symbol.as_ptr().cast()) };
        if found.is_null() {
            Err(MicError::Unsupported(format!(
                "audio library lacks {}",
                symbol.trim_end_matches('\0')
            )))
        } else {
            Ok(found)
        }
    }
}

impl Drop for Library {
    fn drop(&mut self) {
        unsafe {
            dlclose(self.0);
        }
    }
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
        let new: New = unsafe { std::mem::transmute(library.symbol("pa_simple_new\0")?) };
        let read: Read = unsafe { std::mem::transmute(library.symbol("pa_simple_read\0")?) };
        let free: Free = unsafe { std::mem::transmute(library.symbol("pa_simple_free\0")?) };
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
        let mut error: c_int = 0;
        let stream = unsafe {
            new(
                ptr::null(),
                c"rusty-gui".as_ptr(),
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
