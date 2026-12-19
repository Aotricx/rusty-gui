//! macOS capture: an `AudioQueue` input queue and AVFoundation's authorization status.
//!
//! The queue's callback runs on an audio thread owned by the system; it hands each filled
//! buffer to the sink and enqueues it again, so nothing here polls.

use super::{MicConfig, MicError, MicPermission, MicSource, PcmSink};
use std::ffi::{CString, c_char, c_void};
use std::ptr;
use std::slice;
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

type Id = *mut c_void;
type Sel = *mut c_void;

#[link(name = "objc")]
unsafe extern "C" {
    fn objc_getClass(name: *const c_char) -> Id;
    fn sel_registerName(name: *const c_char) -> Sel;
    fn objc_msgSend();
    static _NSConcreteStackBlock: [*const c_void; 32];
}
#[link(name = "Foundation", kind = "framework")]
unsafe extern "C" {}
#[link(name = "AVFoundation", kind = "framework")]
unsafe extern "C" {}

#[repr(C)]
struct StreamDescription {
    sample_rate: f64,
    format_id: u32,
    format_flags: u32,
    bytes_per_packet: u32,
    frames_per_packet: u32,
    bytes_per_frame: u32,
    channels: u32,
    bits_per_channel: u32,
    reserved: u32,
}

#[repr(C)]
struct QueueBuffer {
    capacity: u32,
    data: *mut c_void,
    byte_size: u32,
    user_data: *mut c_void,
    descriptions_capacity: u32,
    descriptions: *mut c_void,
    description_count: u32,
}

#[repr(C)]
struct PropertyAddress {
    selector: u32,
    scope: u32,
    element: u32,
}

type InputCallback =
    extern "C" fn(*mut c_void, *mut c_void, *mut QueueBuffer, *const c_void, u32, *const c_void);

#[link(name = "AudioToolbox", kind = "framework")]
unsafe extern "C" {
    fn AudioQueueNewInput(
        format: *const StreamDescription,
        callback: InputCallback,
        user: *mut c_void,
        run_loop: *mut c_void,
        mode: *mut c_void,
        flags: u32,
        queue: *mut *mut c_void,
    ) -> i32;
    fn AudioQueueAllocateBuffer(queue: *mut c_void, bytes: u32, out: *mut *mut QueueBuffer) -> i32;
    fn AudioQueueEnqueueBuffer(
        queue: *mut c_void,
        buffer: *mut QueueBuffer,
        packets: u32,
        descriptions: *const c_void,
    ) -> i32;
    fn AudioQueueStart(queue: *mut c_void, start: *const c_void) -> i32;
    fn AudioQueueStop(queue: *mut c_void, immediate: bool) -> i32;
    fn AudioQueueDispose(queue: *mut c_void, immediate: bool) -> i32;
}

#[link(name = "CoreAudio", kind = "framework")]
unsafe extern "C" {
    fn AudioObjectGetPropertyData(
        object: u32,
        address: *const PropertyAddress,
        qualifier_size: u32,
        qualifier: *const c_void,
        size: *mut u32,
        data: *mut c_void,
    ) -> i32;
}

fn sel(name: &str) -> Sel {
    match CString::new(name) {
        Ok(c) => unsafe { sel_registerName(c.as_ptr()) },
        Err(_) => ptr::null_mut(),
    }
}

fn class(name: &str) -> Id {
    match CString::new(name) {
        Ok(c) => unsafe { objc_getClass(c.as_ptr()) },
        Err(_) => ptr::null_mut(),
    }
}

fn nsstring(text: &str) -> Id {
    let Ok(c) = CString::new(text) else {
        return ptr::null_mut();
    };
    // objc_msgSend with this exact signature is how `stringWithUTF8String:` is called.
    let f: unsafe extern "C" fn(Id, Sel, *const c_char) -> Id =
        unsafe { std::mem::transmute(objc_msgSend as *const c_void) };
    unsafe { f(class("NSString"), sel("stringWithUTF8String:"), c.as_ptr()) }
}

/// `[AVCaptureDevice authorizationStatusForMediaType:AVMediaTypeAudio]`.
pub(super) fn permission() -> MicPermission {
    let f: unsafe extern "C" fn(Id, Sel, Id) -> isize =
        unsafe { std::mem::transmute(objc_msgSend as *const c_void) };
    let status = unsafe {
        f(
            class("AVCaptureDevice"),
            sel("authorizationStatusForMediaType:"),
            nsstring("soun"),
        )
    };
    match status {
        3 => MicPermission::Granted,
        2 => MicPermission::Denied,
        1 => MicPermission::Restricted,
        _ => MicPermission::NotDetermined,
    }
}

/// Whether the main bundle declares why it records (without it the system kills the asker).
fn has_usage_description() -> bool {
    let bundle = unsafe {
        let f: unsafe extern "C" fn(Id, Sel) -> Id =
            std::mem::transmute(objc_msgSend as *const c_void);
        f(class("NSBundle"), sel("mainBundle"))
    };
    if bundle.is_null() {
        return false;
    }
    let f: unsafe extern "C" fn(Id, Sel, Id) -> Id =
        unsafe { std::mem::transmute(objc_msgSend as *const c_void) };
    !unsafe {
        f(
            bundle,
            sel("objectForInfoDictionaryKey:"),
            nsstring("NSMicrophoneUsageDescription"),
        )
    }
    .is_null()
}

type Answer = Arc<(Mutex<bool>, Condvar)>;

#[repr(C)]
struct BlockDescriptor {
    reserved: usize,
    size: usize,
}
static DESCRIPTOR: BlockDescriptor = BlockDescriptor {
    reserved: 0,
    size: std::mem::size_of::<AnswerBlock>(),
};

/// An Objective-C block `void (^)(BOOL granted)` holding one reference to the answer.
#[repr(C)]
struct AnswerBlock {
    isa: *const c_void,
    flags: i32,
    reserved: i32,
    invoke: extern "C" fn(*mut AnswerBlock, u8),
    descriptor: *const BlockDescriptor,
    answer: *const (Mutex<bool>, Condvar),
}

extern "C" fn answered(block: *mut AnswerBlock, _granted: u8) {
    // The system copied the block; its `answer` holds the reference leaked by `request`.
    let answer: Answer = unsafe { Arc::from_raw((*block).answer) };
    if let Ok(mut done) = answer.0.lock() {
        *done = true;
    }
    answer.1.notify_all();
}

pub(super) fn request(timeout: Duration) -> Result<MicPermission, MicError> {
    let current = permission();
    if current != MicPermission::NotDetermined {
        return Ok(current);
    }
    if !has_usage_description() {
        return Err(MicError::Unsupported(
            "the app bundle has no NSMicrophoneUsageDescription, so macOS cannot ask".into(),
        ));
    }
    let answer: Answer = Arc::new((Mutex::new(false), Condvar::new()));
    let mut block = AnswerBlock {
        isa: ptr::addr_of!(_NSConcreteStackBlock).cast(),
        flags: 0,
        reserved: 0,
        invoke: answered,
        descriptor: &DESCRIPTOR,
        answer: Arc::into_raw(answer.clone()),
    };
    let f: unsafe extern "C" fn(Id, Sel, Id, *mut AnswerBlock) =
        unsafe { std::mem::transmute(objc_msgSend as *const c_void) };
    unsafe {
        f(
            class("AVCaptureDevice"),
            sel("requestAccessForMediaType:completionHandler:"),
            nsstring("soun"),
            &mut block,
        );
    }
    let (lock, cvar) = &*answer;
    if let Ok(done) = lock.lock() {
        let _ = cvar.wait_timeout_while(done, timeout, |done| !*done);
    }
    Ok(permission())
}

/// Whether the system has a default input device.
fn has_input_device() -> bool {
    // kAudioObjectSystemObject, 'dIn ' (default input device), 'glob', main element.
    let address = PropertyAddress {
        selector: 0x6449_6E20,
        scope: 0x676C_6F62,
        element: 0,
    };
    let mut device: u32 = 0;
    let mut size = std::mem::size_of::<u32>() as u32;
    let status = unsafe {
        AudioObjectGetPropertyData(
            1,
            &address,
            0,
            ptr::null(),
            &mut size,
            ptr::addr_of_mut!(device).cast(),
        )
    };
    status == 0 && device != 0
}

const BUFFERS: usize = 3;

struct Running {
    queue: *mut c_void,
    context: *mut Arc<dyn PcmSink>,
}
// The queue is only touched from `start` and `stop`, which take `&mut self`.
unsafe impl Send for Running {}

/// An `AudioQueue` recording 16-bit mono PCM at the requested rate.
pub(super) struct QueueSource {
    config: MicConfig,
    running: Option<Running>,
}

impl QueueSource {
    pub(super) fn new(config: MicConfig) -> Result<Self, MicError> {
        match permission() {
            MicPermission::Denied | MicPermission::Restricted => return Err(MicError::Denied),
            _ => {}
        }
        if !has_input_device() {
            return Err(MicError::NotFound);
        }
        Ok(Self {
            config,
            running: None,
        })
    }
}

extern "C" fn input_ready(
    user: *mut c_void,
    queue: *mut c_void,
    buffer: *mut QueueBuffer,
    _time: *const c_void,
    _packets: u32,
    _descriptions: *const c_void,
) {
    // `user` is the boxed sink owned by `Running`, alive until the queue is disposed.
    let sink = unsafe { &*user.cast::<Arc<dyn PcmSink>>() };
    let (data, bytes) = unsafe { ((*buffer).data, (*buffer).byte_size as usize) };
    if !data.is_null() {
        let samples = unsafe { slice::from_raw_parts(data.cast::<i16>(), bytes / 2) };
        sink.pcm(samples);
    }
    unsafe {
        AudioQueueEnqueueBuffer(queue, buffer, 0, ptr::null());
    }
}

fn failed(what: &str, status: i32) -> MicError {
    MicError::Failed(format!("{what} returned {status}"))
}

impl MicSource for QueueSource {
    fn start(&mut self, sink: Arc<dyn PcmSink>) -> Result<(), MicError> {
        if self.running.is_some() {
            return Ok(());
        }
        let format = StreamDescription {
            sample_rate: f64::from(self.config.sample_rate),
            format_id: 0x6C70_636D, // 'lpcm'
            format_flags: 4 | 8,    // signed integer, packed
            bytes_per_packet: 2,
            frames_per_packet: 1,
            bytes_per_frame: 2,
            channels: 1,
            bits_per_channel: 16,
            reserved: 0,
        };
        let context = Box::into_raw(Box::new(sink));
        let mut queue: *mut c_void = ptr::null_mut();
        let status = unsafe {
            AudioQueueNewInput(
                &format,
                input_ready,
                context.cast(),
                ptr::null_mut(),
                ptr::null_mut(),
                0,
                &mut queue,
            )
        };
        let release = |queue: *mut c_void, error: MicError| {
            unsafe {
                if !queue.is_null() {
                    AudioQueueDispose(queue, true);
                }
                drop(Box::from_raw(context));
            }
            Err(error)
        };
        if status != 0 {
            return release(ptr::null_mut(), failed("AudioQueueNewInput", status));
        }
        let bytes = (self.config.chunk_frames() * 2) as u32;
        for _ in 0..BUFFERS {
            let mut buffer: *mut QueueBuffer = ptr::null_mut();
            let status = unsafe { AudioQueueAllocateBuffer(queue, bytes, &mut buffer) };
            if status != 0 {
                return release(queue, failed("AudioQueueAllocateBuffer", status));
            }
            let status = unsafe { AudioQueueEnqueueBuffer(queue, buffer, 0, ptr::null()) };
            if status != 0 {
                return release(queue, failed("AudioQueueEnqueueBuffer", status));
            }
        }
        let status = unsafe { AudioQueueStart(queue, ptr::null()) };
        if status != 0 {
            return release(queue, failed("AudioQueueStart", status));
        }
        self.running = Some(Running { queue, context });
        Ok(())
    }

    fn stop(&mut self) {
        if let Some(running) = self.running.take() {
            unsafe {
                // Immediate stop returns only after the last callback has finished.
                AudioQueueStop(running.queue, true);
                AudioQueueDispose(running.queue, true);
                drop(Box::from_raw(running.context));
            }
        }
    }
}

impl Drop for QueueSource {
    fn drop(&mut self) {
        self.stop();
    }
}
