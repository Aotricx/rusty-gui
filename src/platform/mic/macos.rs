//! macOS capture: an `AudioQueue` input queue and AVFoundation's authorization status.
//!
//! The queue's callback runs on an audio thread owned by the system; it hands each filled
//! buffer to the sink and enqueues it again, so nothing here polls.

// SAFETY, for each `unsafe` block here without a reason of its own: a C function of a system
// framework is called with the signature of its header; references are checked for null first and
// released once, when they came from a `Create` or `Copy` function; out pointers and buffers are
// live, with their own length.

use super::{MicConfig, MicError, MicPermission, MicSource, PcmSink};
use std::ffi::{CString, c_char, c_void};
use std::ptr;
use std::slice;
use std::sync::atomic::{AtomicBool, Ordering};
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

type PropertyListener = extern "C" fn(*mut c_void, *mut c_void, u32);

/// `kAudioQueueProperty_IsRunning`.
const IS_RUNNING: u32 = u32::from_be_bytes(*b"aqrn");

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
    fn AudioQueueGetProperty(queue: *mut c_void, id: u32, data: *mut c_void, size: *mut u32)
    -> i32;
    fn AudioQueueAddPropertyListener(
        queue: *mut c_void,
        id: u32,
        listener: PropertyListener,
        user: *mut c_void,
    ) -> i32;
    fn AudioQueueRemovePropertyListener(
        queue: *mut c_void,
        id: u32,
        listener: PropertyListener,
        user: *mut c_void,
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
    // SAFETY: the handler runs once and takes back the reference the block was given.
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
    context: *mut Context,
}
// SAFETY: the queue is only touched from `start` and `stop`, which take `&mut self`.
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

/// What the queue's callbacks share with `stop`.
struct Context {
    sink: Arc<dyn PcmSink>,
    stopping: AtomicBool,
    reported: AtomicBool,
}

impl Context {
    fn new(sink: Arc<dyn PcmSink>) -> Self {
        Self {
            sink,
            stopping: AtomicBool::new(false),
            reported: AtomicBool::new(false),
        }
    }

    /// Tells the sink once that capture died. Errors caused by stopping are not reported.
    fn lost(&self, error: MicError) {
        if !self.stopping.load(Ordering::Acquire) && !self.reported.swap(true, Ordering::AcqRel) {
            self.sink.failed(error);
        }
    }

    /// The result of handing a buffer back to the queue: after a failure no audio follows.
    fn enqueued(&self, status: i32) {
        if status != 0 {
            self.lost(failed("AudioQueueEnqueueBuffer", status));
        }
    }
}

/// The queue stopping on its own means the input device went away.
extern "C" fn running_changed(user: *mut c_void, queue: *mut c_void, id: u32) {
    // SAFETY: `user` is the context owned by `Running`, alive until the listener is removed.
    // SAFETY: the context is freed only after the queue was disposed, which waits for this
    // callback.
    let context = unsafe { &*user.cast::<Context>() };
    let mut running = 1u32;
    let mut size = std::mem::size_of::<u32>() as u32;
    // SAFETY: a `UInt32` property read into a buffer of that size.
    let status = unsafe { AudioQueueGetProperty(queue, id, (&raw mut running).cast(), &mut size) };
    if status == 0 && running == 0 {
        context.lost(MicError::Failed("the audio queue stopped".into()));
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
    // `user` is the context owned by `Running`, alive until the queue is disposed.
    let context = unsafe { &*user.cast::<Context>() };
    let (data, bytes) = unsafe { ((*buffer).data, (*buffer).byte_size as usize) };
    if !data.is_null() {
        // SAFETY: the queue filled `bytes` bytes of its own buffer, which is aligned for samples
        // and is ours until it is enqueued again.
        let samples = unsafe { slice::from_raw_parts(data.cast::<i16>(), bytes / 2) };
        context.sink.pcm(samples);
    }
    let status = unsafe { AudioQueueEnqueueBuffer(queue, buffer, 0, ptr::null()) };
    context.enqueued(status);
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
        let context = Box::into_raw(Box::new(Context::new(sink)));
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
            // SAFETY: disposing at once ends every callback, so nothing uses the box afterwards.
            // Each caller returns with the result, so this runs once.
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
        // Added after the start so that only a later stop is seen. Without it a lost device
        // is still reported when a buffer cannot be enqueued.
        unsafe {
            AudioQueueAddPropertyListener(queue, IS_RUNNING, running_changed, context.cast());
        }
        self.running = Some(Running { queue, context });
        Ok(())
    }

    fn stop(&mut self) {
        if let Some(running) = self.running.take() {
            // SAFETY: `take` lets this run once. The box goes last, when no callback can run any
            // more.
            unsafe {
                (*running.context).stopping.store(true, Ordering::Release);
                AudioQueueRemovePropertyListener(
                    running.queue,
                    IS_RUNNING,
                    running_changed,
                    running.context.cast(),
                );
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

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Default)]
    struct Failures(Mutex<Vec<MicError>>);
    impl PcmSink for Failures {
        fn pcm(&self, _: &[i16]) {}
        fn failed(&self, error: MicError) {
            if let Ok(mut seen) = self.0.lock() {
                seen.push(error);
            }
        }
    }

    #[test]
    fn a_failed_enqueue_is_reported_once_and_not_while_stopping() {
        let sink = Arc::new(Failures::default());
        let context = Context::new(sink.clone());
        context.enqueued(0);
        context.enqueued(-66632);
        context.enqueued(-66632);
        assert_eq!(sink.0.lock().map(|s| s.len()).unwrap_or(0), 1);
        let stopping = Context::new(sink.clone());
        stopping.stopping.store(true, Ordering::Release);
        stopping.enqueued(-66632);
        assert_eq!(sink.0.lock().map(|s| s.len()).unwrap_or(0), 1);
    }
}
