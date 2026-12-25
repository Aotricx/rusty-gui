//! WASAPI shared-mode capture through raw COM vtables.
//!
//! The audio engine converts to 16-bit mono at the requested rate
//! (`AUTOCONVERTPCM | SRC_DEFAULT_QUALITY`) and signals an event whenever a packet is ready,
//! so the capture thread sleeps in `WaitForMultipleObjects` between packets and a second
//! event wakes it to stop.

// SAFETY, for each `unsafe` block here without a reason of its own: a Win32 function is called with
// the signature of its header; handles are live or null, which it refuses with an error; out
// pointers and structures are live variables with their size set, and buffers are passed with their
// own length. An interface is live until its `Com` is dropped, and each slot number and signature
// is that of the interface's header.

use super::{MicConfig, MicError, MicSource, PcmSink};
use std::ffi::c_void;
use std::ptr;
use std::sync::Arc;
use std::sync::mpsc;
use std::thread::JoinHandle;

type Hresult = i32;
type Handle = *mut c_void;

#[repr(C)]
struct Guid(u32, u16, u16, [u8; 8]);

const CLSID_MM_DEVICE_ENUMERATOR: Guid = Guid(
    0xBCDE0395,
    0xE52F,
    0x467C,
    [0x8E, 0x3D, 0xC4, 0x57, 0x92, 0x91, 0x69, 0x2E],
);
const IID_IMM_DEVICE_ENUMERATOR: Guid = Guid(
    0xA95664D2,
    0x9614,
    0x4F35,
    [0xA7, 0x46, 0xDE, 0x8D, 0xB6, 0x36, 0x17, 0xE6],
);
const IID_IAUDIO_CLIENT: Guid = Guid(
    0x1CB9AD4C,
    0xDBFA,
    0x4C32,
    [0xB1, 0x78, 0xC2, 0xF5, 0x68, 0xA7, 0x03, 0xB2],
);
const IID_IAUDIO_CAPTURE_CLIENT: Guid = Guid(
    0xC8ADBD64,
    0xE71E,
    0x48A0,
    [0xA4, 0xDE, 0x18, 0x5C, 0x39, 0x5C, 0xD3, 0x17],
);

#[repr(C, packed(1))]
struct WaveFormat {
    tag: u16,
    channels: u16,
    samples_per_sec: u32,
    avg_bytes_per_sec: u32,
    block_align: u16,
    bits_per_sample: u16,
    extra_size: u16,
}

#[link(name = "ole32")]
unsafe extern "system" {
    fn CoInitializeEx(reserved: *const c_void, flags: u32) -> Hresult;
    fn CoUninitialize();
    fn CoCreateInstance(
        class: *const Guid,
        outer: *mut c_void,
        context: u32,
        iid: *const Guid,
        out: *mut *mut c_void,
    ) -> Hresult;
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn CreateEventW(attrs: *const c_void, manual: i32, initial: i32, name: *const u16) -> Handle;
    fn SetEvent(event: Handle) -> i32;
    fn CloseHandle(handle: Handle) -> i32;
    fn WaitForMultipleObjects(count: u32, handles: *const Handle, all: i32, millis: u32) -> u32;
}

const E_ACCESSDENIED: u32 = 0x8007_0005;
const E_NOTFOUND: u32 = 0x8007_0490;
const AUDCLNT_E_DEVICE_IN_USE: u32 = 0x8889_000A;
const AUDCLNT_STREAMFLAGS_EVENTCALLBACK: u32 = 0x0004_0000;
const AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM: u32 = 0x8000_0000;
const AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY: u32 = 0x0800_0000;
const AUDCLNT_BUFFERFLAGS_SILENT: u32 = 2;
const INFINITE: u32 = u32::MAX;
const CLSCTX_ALL: u32 = 23;
const E_CAPTURE: u32 = 1;
const E_CONSOLE: u32 = 0;
const WAIT_OBJECT_0: u32 = 0;

fn error_for(what: &str, hr: Hresult) -> MicError {
    match hr as u32 {
        E_ACCESSDENIED => MicError::Denied,
        E_NOTFOUND => MicError::NotFound,
        AUDCLNT_E_DEVICE_IN_USE => MicError::Busy,
        code => MicError::Failed(format!("{what} returned 0x{code:08X}")),
    }
}

/// A COM interface pointer released on drop.
struct Com(*mut c_void);

impl Com {
    /// Calls vtable slot `index` (counting `QueryInterface`, `AddRef`, `Release` as 0 to 2).
    ///
    /// # Safety
    /// `F` must be the exact `extern "system"` signature of that slot, taking the interface
    /// pointer first.
    unsafe fn method<F: Copy>(&self, index: usize) -> F {
        let vtable = unsafe { *self.0.cast::<*const *const c_void>() };
        // SAFETY: the caller gives the signature of this slot; a live interface starts with its
        // table.
        unsafe { std::mem::transmute_copy::<*const c_void, F>(&*vtable.add(index)) }
    }
}

impl Drop for Com {
    fn drop(&mut self) {
        if !self.0.is_null() {
            let release: unsafe extern "system" fn(*mut c_void) -> u32 = unsafe { self.method(2) };
            unsafe { release(self.0) };
        }
    }
}

struct Event(Handle);
// SAFETY: event handles may be signalled, waited on and closed from any thread.
unsafe impl Send for Event {}
// SAFETY: as above.
unsafe impl Sync for Event {}
impl Drop for Event {
    fn drop(&mut self) {
        unsafe { CloseHandle(self.0) };
    }
}

fn event() -> Result<Event, MicError> {
    let handle = unsafe { CreateEventW(ptr::null(), 0, 0, ptr::null()) };
    if handle.is_null() {
        Err(MicError::Failed("CreateEventW failed".into()))
    } else {
        Ok(Event(handle))
    }
}

/// Capture through the default communications-free console microphone.
pub(super) struct WasapiSource {
    config: MicConfig,
    running: Option<(Arc<Event>, JoinHandle<()>)>,
}

impl WasapiSource {
    pub(super) fn new(config: MicConfig) -> Self {
        Self {
            config,
            running: None,
        }
    }
}

impl MicSource for WasapiSource {
    fn start(&mut self, sink: Arc<dyn PcmSink>) -> Result<(), MicError> {
        if self.running.is_some() {
            return Ok(());
        }
        let stop = Arc::new(event()?);
        let wake = stop.clone();
        let config = self.config;
        let (ready, opened) = mpsc::channel();
        let thread = std::thread::Builder::new()
            .name("rusty-gui-mic".into())
            .spawn(move || capture(config, &wake, &ready, sink.as_ref()))
            .map_err(|e| MicError::Failed(e.to_string()))?;
        match opened.recv() {
            Ok(Ok(())) => {
                self.running = Some((stop, thread));
                Ok(())
            }
            Ok(Err(error)) => {
                let _ = thread.join();
                Err(error)
            }
            Err(_) => Err(MicError::Failed("capture thread ended early".into())),
        }
    }

    fn stop(&mut self) {
        if let Some((stop, thread)) = self.running.take() {
            unsafe { SetEvent(stop.0) };
            let _ = thread.join();
        }
    }
}

impl Drop for WasapiSource {
    fn drop(&mut self) {
        self.stop();
    }
}

struct ComScope;
impl Drop for ComScope {
    fn drop(&mut self) {
        unsafe { CoUninitialize() };
    }
}

fn capture(
    config: MicConfig,
    stop: &Event,
    ready: &mpsc::Sender<Result<(), MicError>>,
    sink: &dyn PcmSink,
) {
    match open(config) {
        Ok((_scope, client, reader, packet)) => {
            let _ = ready.send(Ok(()));
            let start: unsafe extern "system" fn(*mut c_void) -> Hresult =
                unsafe { client.method(10) };
            let halt: unsafe extern "system" fn(*mut c_void) -> Hresult =
                unsafe { client.method(11) };
            let hr = unsafe { start(client.0) };
            if hr < 0 {
                sink.failed(error_for("IAudioClient::Start", hr));
                return;
            }
            let handles = [packet.0, stop.0];
            loop {
                let woke = unsafe { WaitForMultipleObjects(2, handles.as_ptr(), 0, INFINITE) };
                if woke != WAIT_OBJECT_0 {
                    break;
                }
                if let Err(error) = drain(&reader, sink) {
                    sink.failed(error);
                    break;
                }
            }
            unsafe { halt(client.0) };
        }
        Err(error) => {
            let _ = ready.send(Err(error));
        }
    }
}

/// Reads every packet currently queued.
fn drain(reader: &Com, sink: &dyn PcmSink) -> Result<(), MicError> {
    type GetBuffer = unsafe extern "system" fn(
        *mut c_void,
        *mut *mut u8,
        *mut u32,
        *mut u32,
        *mut u64,
        *mut u64,
    ) -> Hresult;
    type Release = unsafe extern "system" fn(*mut c_void, u32) -> Hresult;
    type NextSize = unsafe extern "system" fn(*mut c_void, *mut u32) -> Hresult;
    let get: GetBuffer = unsafe { reader.method(3) };
    let release: Release = unsafe { reader.method(4) };
    let next: NextSize = unsafe { reader.method(5) };
    loop {
        let mut frames = 0u32;
        let hr = unsafe { next(reader.0, &mut frames) };
        if hr < 0 {
            return Err(error_for("GetNextPacketSize", hr));
        }
        if frames == 0 {
            return Ok(());
        }
        let mut data: *mut u8 = ptr::null_mut();
        let mut flags = 0u32;
        let hr = unsafe {
            get(
                reader.0,
                &mut data,
                &mut frames,
                &mut flags,
                ptr::null_mut(),
                ptr::null_mut(),
            )
        };
        if hr < 0 {
            return Err(error_for("GetBuffer", hr));
        }
        if flags & AUDCLNT_BUFFERFLAGS_SILENT != 0 || data.is_null() {
            sink.pcm(&vec![0i16; frames as usize]);
        } else {
            // The engine converted to 16-bit mono, so the buffer is `frames` i16 samples
            // (copied because it may be unaligned).
            // SAFETY: `GetBuffer` gave `frames` samples of two bytes, valid until `ReleaseBuffer`.
            let bytes = unsafe { std::slice::from_raw_parts(data, frames as usize * 2) };
            let samples: Vec<i16> = bytes
                .chunks_exact(2)
                .map(|b| i16::from_le_bytes([b[0], b[1]]))
                .collect();
            sink.pcm(&samples);
        }
        unsafe { release(reader.0, frames) };
    }
}

/// Initialises COM and the capture client for the default microphone.
fn open(config: MicConfig) -> Result<(ComScope, Com, Com, Event), MicError> {
    let hr = unsafe { CoInitializeEx(ptr::null(), 0) };
    if hr < 0 {
        return Err(error_for("CoInitializeEx", hr));
    }
    let scope = ComScope;
    let mut raw: *mut c_void = ptr::null_mut();
    let hr = unsafe {
        CoCreateInstance(
            &CLSID_MM_DEVICE_ENUMERATOR,
            ptr::null_mut(),
            CLSCTX_ALL,
            &IID_IMM_DEVICE_ENUMERATOR,
            &mut raw,
        )
    };
    if hr < 0 {
        return Err(error_for("CoCreateInstance", hr));
    }
    let enumerator = Com(raw);
    let default_endpoint: unsafe extern "system" fn(
        *mut c_void,
        u32,
        u32,
        *mut *mut c_void,
    ) -> Hresult = unsafe { enumerator.method(4) };
    let mut raw: *mut c_void = ptr::null_mut();
    let hr = unsafe { default_endpoint(enumerator.0, E_CAPTURE, E_CONSOLE, &mut raw) };
    if hr < 0 {
        return Err(error_for("GetDefaultAudioEndpoint", hr));
    }
    let device = Com(raw);
    let activate: unsafe extern "system" fn(
        *mut c_void,
        *const Guid,
        u32,
        *mut c_void,
        *mut *mut c_void,
    ) -> Hresult = unsafe { device.method(3) };
    let mut raw: *mut c_void = ptr::null_mut();
    let hr = unsafe {
        activate(
            device.0,
            &IID_IAUDIO_CLIENT,
            CLSCTX_ALL,
            ptr::null_mut(),
            &mut raw,
        )
    };
    if hr < 0 {
        return Err(error_for("IMMDevice::Activate", hr));
    }
    let client = Com(raw);

    let format = WaveFormat {
        tag: 1, // WAVE_FORMAT_PCM
        channels: 1,
        samples_per_sec: config.sample_rate,
        avg_bytes_per_sec: config.sample_rate * 2,
        block_align: 2,
        bits_per_sample: 16,
        extra_size: 0,
    };
    let initialize: unsafe extern "system" fn(
        *mut c_void,
        i32,
        u32,
        i64,
        i64,
        *const WaveFormat,
        *const Guid,
    ) -> Hresult = unsafe { client.method(3) };
    // Shared mode; a buffer of four chunks, in 100 ns units.
    let buffer = i64::from(config.chunk_ms) * 4 * 10_000;
    let hr = unsafe {
        initialize(
            client.0,
            0,
            AUDCLNT_STREAMFLAGS_EVENTCALLBACK
                | AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM
                | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY,
            buffer,
            0,
            &format,
            ptr::null(),
        )
    };
    if hr < 0 {
        return Err(error_for("IAudioClient::Initialize", hr));
    }
    let packet = event()?;
    let set_event: unsafe extern "system" fn(*mut c_void, Handle) -> Hresult =
        unsafe { client.method(13) };
    let hr = unsafe { set_event(client.0, packet.0) };
    if hr < 0 {
        return Err(error_for("SetEventHandle", hr));
    }
    let get_service: unsafe extern "system" fn(
        *mut c_void,
        *const Guid,
        *mut *mut c_void,
    ) -> Hresult = unsafe { client.method(14) };
    let mut raw: *mut c_void = ptr::null_mut();
    let hr = unsafe { get_service(client.0, &IID_IAUDIO_CAPTURE_CLIENT, &mut raw) };
    if hr < 0 {
        return Err(error_for("GetService", hr));
    }
    Ok((scope, client, Com(raw), packet))
}
