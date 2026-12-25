//! Turns pictures the player of macOS and iOS does not take into ones it does: they are decoded,
//! by the system or by the caller, and coded again as H.264, or as HEVC when they have more than
//! 8 bits or are too large for it. The encoder of the graphics processor does it where there is one.
use std::collections::VecDeque;
use std::ffi::c_void;
use std::ptr::{self, null_mut};
use std::sync::{Mutex, PoisonError};

type Ref = *mut c_void;

/// A picture as three planes: brightness, then blue and red with half the size each way.
pub(crate) struct Raw<'a> {
    pub size: (usize, usize),
    /// Each with the length of its rows.
    pub planes: [(&'a [u8], usize); 3],
}
/// What came out.
pub(crate) struct Coded {
    pub data: Vec<u8>,
    pub time: i64,
    /// It needs no other picture.
    pub alone: bool,
}
/// How what comes out is described: its name, its size, and the name and content of the box with
/// what a decoder needs.
pub(crate) struct Entry {
    pub name: [u8; 4],
    pub size: (u32, u32),
    pub config: ([u8; 4], Vec<u8>),
}
/// What the file says about the pictures.
#[derive(Clone, Copy)]
pub(crate) struct About {
    /// Ticks per second of the times.
    pub scale: u32,
    /// Primaries, transfer and matrix as numbers of ITU-T H.273.
    pub color: Option<[u8; 3]>,
    pub full: bool,
}

const AVC: u32 = u32::from_be_bytes(*b"avc1");
const HEVC: u32 = u32::from_be_bytes(*b"hvc1");
const AV1: u32 = u32::from_be_bytes(*b"av01");
/// The widest and highest picture every H.264 encoder and decoder of Apple takes.
const WIDEST: (usize, usize) = (4096, 2304);
/// Pictures that may be on their way at once.
const WAITING: usize = 24;

#[repr(C)]
#[derive(Clone, Copy)]
struct Time {
    value: i64,
    scale: i32,
    flags: u32,
    epoch: i64,
}
impl Time {
    const NONE: Self = Self {
        value: 0,
        scale: 0,
        flags: 0,
        epoch: 0,
    };
}
#[repr(C)]
struct Timing {
    lasts: Time,
    shown: Time,
    decoded: Time,
}
type Encoded = unsafe extern "C" fn(Ref, Ref, i32, u32, Ref);
type Decoded = unsafe extern "C" fn(Ref, Ref, i32, u32, Ref, Time, Time);
#[repr(C)]
struct OnDecoded {
    call: Decoded,
    with: Ref,
}

#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    static kCFBooleanTrue: Ref;
    static kCFBooleanFalse: Ref;
    static kCFTypeDictionaryKeyCallBacks: u8;
    static kCFTypeDictionaryValueCallBacks: u8;
    fn CFRelease(v: Ref);
    fn CFStringCreateWithBytes(a: Ref, b: *const u8, n: isize, code: u32, external: u8) -> Ref;
    fn CFDataCreate(a: Ref, b: *const u8, n: std::ffi::c_long) -> Ref;
    fn CFDataGetLength(v: Ref) -> isize;
    fn CFDataGetBytePtr(v: Ref) -> *const u8;
    fn CFNumberCreate(a: Ref, kind: isize, value: *const c_void) -> Ref;
    fn CFDictionaryCreate(
        a: Ref,
        keys: *const Ref,
        values: *const Ref,
        n: isize,
        on_key: *mut c_void,
        on_value: *mut c_void,
    ) -> Ref;
    fn CFDictionaryGetValue(d: Ref, key: Ref) -> Ref;
    fn CFArrayGetCount(v: Ref) -> isize;
    fn CFArrayGetValueAtIndex(v: Ref, i: isize) -> Ref;
}
#[link(name = "CoreVideo", kind = "framework")]
unsafe extern "C" {
    static kCVPixelBufferIOSurfacePropertiesKey: Ref;
    static kCVPixelBufferPixelFormatTypeKey: Ref;
    fn CVPixelBufferCreate(
        a: Ref,
        width: usize,
        height: usize,
        format: u32,
        attributes: Ref,
        out: *mut Ref,
    ) -> i32;
    fn CVPixelBufferLockBaseAddress(v: Ref, flags: u64) -> i32;
    fn CVPixelBufferUnlockBaseAddress(v: Ref, flags: u64) -> i32;
    fn CVPixelBufferGetBaseAddressOfPlane(v: Ref, plane: usize) -> *mut u8;
    fn CVPixelBufferGetBytesPerRowOfPlane(v: Ref, plane: usize) -> usize;
    fn CVPixelBufferGetWidth(v: Ref) -> usize;
    fn CVPixelBufferGetHeight(v: Ref) -> usize;
    fn CVPixelBufferRetain(v: Ref) -> Ref;
    fn CVColorPrimariesGetStringForIntegerCodePoint(v: i32) -> Ref;
    fn CVTransferFunctionGetStringForIntegerCodePoint(v: i32) -> Ref;
    fn CVYCbCrMatrixGetStringForIntegerCodePoint(v: i32) -> Ref;
}
#[link(name = "CoreMedia", kind = "framework")]
unsafe extern "C" {
    static kCMFormatDescriptionExtension_SampleDescriptionExtensionAtoms: Ref;
    static kCMSampleAttachmentKey_NotSync: Ref;
    fn CMVideoFormatDescriptionCreate(
        a: Ref,
        codec: u32,
        width: i32,
        height: i32,
        more: Ref,
        out: *mut Ref,
    ) -> i32;
    fn CMFormatDescriptionGetExtension(v: Ref, key: Ref) -> Ref;
    fn CMBlockBufferCreateWithMemoryBlock(
        a: Ref,
        memory: *mut c_void,
        length: usize,
        of_memory: Ref,
        source: Ref,
        from: usize,
        size: usize,
        flags: u32,
        out: *mut Ref,
    ) -> i32;
    fn CMBlockBufferGetDataLength(v: Ref) -> usize;
    fn CMBlockBufferReplaceDataBytes(from: *const u8, v: Ref, at: usize, n: usize) -> i32;
    fn CMBlockBufferCopyDataBytes(v: Ref, from: usize, n: usize, to: *mut u8) -> i32;
    fn CMSampleBufferCreateReady(
        a: Ref,
        data: Ref,
        format: Ref,
        samples: isize,
        timings: isize,
        timing: *const Timing,
        sizes: isize,
        size: *const usize,
        out: *mut Ref,
    ) -> i32;
    fn CMSampleBufferGetDataBuffer(v: Ref) -> Ref;
    fn CMSampleBufferGetFormatDescription(v: Ref) -> Ref;
    fn CMSampleBufferGetSampleAttachmentsArray(v: Ref, make: u8) -> Ref;
}
#[link(name = "VideoToolbox", kind = "framework")]
unsafe extern "C" {
    static kVTCompressionPropertyKey_AllowFrameReordering: Ref;
    static kVTCompressionPropertyKey_AverageBitRate: Ref;
    static kVTCompressionPropertyKey_ColorPrimaries: Ref;
    static kVTCompressionPropertyKey_MaxKeyFrameIntervalDuration: Ref;
    static kVTCompressionPropertyKey_ProfileLevel: Ref;
    static kVTCompressionPropertyKey_Quality: Ref;
    static kVTCompressionPropertyKey_RealTime: Ref;
    static kVTCompressionPropertyKey_TransferFunction: Ref;
    static kVTCompressionPropertyKey_YCbCrMatrix: Ref;
    static kVTProfileLevel_H264_High_AutoLevel: Ref;
    static kVTProfileLevel_HEVC_Main_AutoLevel: Ref;
    static kVTProfileLevel_HEVC_Main10_AutoLevel: Ref;
    fn VTSessionSetProperty(session: Ref, key: Ref, value: Ref) -> i32;
    fn VTCompressionSessionCreate(
        a: Ref,
        width: i32,
        height: i32,
        codec: u32,
        encoder: Ref,
        pictures: Ref,
        a2: Ref,
        call: Encoded,
        with: Ref,
        out: *mut Ref,
    ) -> i32;
    fn VTCompressionSessionEncodeFrame(
        session: Ref,
        picture: Ref,
        at: Time,
        lasts: Time,
        properties: Ref,
        with: Ref,
        flags: *mut u32,
    ) -> i32;
    fn VTCompressionSessionCompleteFrames(session: Ref, until: Time) -> i32;
    fn VTCompressionSessionInvalidate(session: Ref);
    fn VTDecompressionSessionCreate(
        a: Ref,
        format: Ref,
        decoder: Ref,
        pictures: Ref,
        call: *const OnDecoded,
        out: *mut Ref,
    ) -> i32;
    fn VTDecompressionSessionDecodeFrame(
        session: Ref,
        sample: Ref,
        flags: u32,
        with: Ref,
        info: *mut u32,
    ) -> i32;
    fn VTDecompressionSessionWaitForAsynchronousFrames(session: Ref) -> i32;
    fn VTDecompressionSessionInvalidate(session: Ref);
}

/// An object of the system that is given back when this goes.
struct Own(Ref);
impl Own {
    fn new(v: Ref) -> Option<Self> {
        // Not `then_some`: that would make one of nothing, and give nothing back.
        if v.is_null() { None } else { Some(Self(v)) }
    }
}
impl Drop for Own {
    fn drop(&mut self) {
        // SAFETY: made by a function that hands over what it made, and given back only here.
        unsafe { CFRelease(self.0) }
    }
}
// SAFETY: only used for pixel buffers between the threads of the decoder and of the caller. The
// counting of these objects is safe from any thread.
unsafe impl Send for Own {}

fn text(v: &str) -> Option<Own> {
    // SAFETY: the bytes are read during the call; the number names UTF-8.
    Own::new(unsafe {
        CFStringCreateWithBytes(null_mut(), v.as_ptr(), v.len() as isize, 0x0800_0100, 0)
    })
}
fn number(v: f64) -> Option<Own> {
    // SAFETY: 13 is the kind of a `f64`, which is read during the call.
    Own::new(unsafe { CFNumberCreate(null_mut(), 13, (&raw const v).cast()) })
}
fn table(rows: &[(Ref, Ref)]) -> Option<Own> {
    let (keys, values): (Vec<Ref>, Vec<Ref>) = rows.iter().copied().unzip();
    // SAFETY: both lists have as many live objects as it is told, and the table keeps its own hold
    // of them.
    Own::new(unsafe {
        CFDictionaryCreate(
            null_mut(),
            keys.as_ptr(),
            values.as_ptr(),
            rows.len() as isize,
            (&raw const kCFTypeDictionaryKeyCallBacks).cast_mut().cast(),
            (&raw const kCFTypeDictionaryValueCallBacks)
                .cast_mut()
                .cast(),
        )
    })
}

/// What a decoder or encoder hands over from a thread of its own.
struct Desk<T> {
    ready: Mutex<VecDeque<T>>,
    /// How the samples are described, once the first is there.
    config: Mutex<Option<Vec<u8>>>,
}
impl<T> Desk<T> {
    fn new() -> Box<Self> {
        Box::new(Self {
            ready: Mutex::new(VecDeque::new()),
            config: Mutex::new(None),
        })
    }
    fn put(&self, v: T) {
        let mut ready = self.ready.lock().unwrap_or_else(PoisonError::into_inner);
        ready.push_back(v);
    }
    fn take(&self) -> VecDeque<T> {
        std::mem::take(&mut *self.ready.lock().unwrap_or_else(PoisonError::into_inner))
    }
}

struct Encoder {
    session: Own,
    codec: u32,
    size: (u32, u32),
    /// Lives as long as the session, which writes to it.
    desk: Box<Desk<Option<Coded>>>,
    last: Option<i64>,
    sent: usize,
    got: usize,
}
unsafe extern "C" fn encoded(with: Ref, time: Ref, status: i32, _: u32, sample: Ref) {
    // SAFETY: `with` is the desk of the encoder, which waits for this thread before it goes. The
    // sample is alive during the call, and the sizes are the ones it tells.
    unsafe {
        let desk = &*with.cast::<Desk<Option<Coded>>>();
        if status != 0 || sample.is_null() {
            return desk.put(None);
        }
        let from = CMSampleBufferGetDataBuffer(sample);
        if from.is_null() {
            return desk.put(None);
        }
        let mut data = vec![0; CMBlockBufferGetDataLength(from)];
        if CMBlockBufferCopyDataBytes(from, 0, data.len(), data.as_mut_ptr()) != 0 {
            return desk.put(None);
        }
        let marks = CMSampleBufferGetSampleAttachmentsArray(sample, 0);
        let alone = marks.is_null() || CFArrayGetCount(marks) == 0 || {
            let marks = CFArrayGetValueAtIndex(marks, 0);
            CFDictionaryGetValue(marks, kCMSampleAttachmentKey_NotSync) != kCFBooleanTrue
        };
        let mut config = desk.config.lock().unwrap_or_else(PoisonError::into_inner);
        if config.is_none() {
            *config = described(CMSampleBufferGetFormatDescription(sample));
        }
        drop(config);
        desk.put(Some(Coded {
            data,
            time: time as i64,
            alone,
        }));
    }
}
/// The `avcC` or `hvcC` of what was coded.
fn described(format: Ref) -> Option<Vec<u8>> {
    let names = [text("avcC")?, text("hvcC")?];
    // SAFETY: the description is alive during the call, and what it holds with it.
    unsafe {
        let key = kCMFormatDescriptionExtension_SampleDescriptionExtensionAtoms;
        let atoms = CMFormatDescriptionGetExtension(format, key);
        if atoms.is_null() {
            return None;
        }
        let found = names
            .iter()
            .map(|name| CFDictionaryGetValue(atoms, name.0))
            .find(|v| !v.is_null())?;
        let len = usize::try_from(CFDataGetLength(found)).ok()?;
        Some(std::slice::from_raw_parts(CFDataGetBytePtr(found), len).to_vec())
    }
}
impl Encoder {
    fn new((width, height): (usize, usize), deep: bool, about: About) -> Option<Self> {
        let large = width > WIDEST.0 || height > WIDEST.1;
        let codec = if deep || large { HEVC } else { AVC };
        // Colors have half the size, so every encoder wants even numbers.
        let even = |v: usize| i32::try_from(v.next_multiple_of(2)).ok();
        let (width, height) = (even(width)?, even(height)?);
        let desk = Desk::new();
        let mut session = null_mut();
        // SAFETY: the desk outlives the session, see `Drop`. A session that was made is ours.
        let session = unsafe {
            VTCompressionSessionCreate(
                null_mut(),
                width,
                height,
                codec,
                null_mut(),
                null_mut(),
                null_mut(),
                encoded,
                ptr::from_ref(&*desk).cast_mut().cast(),
                &raw mut session,
            );
            Own::new(session)?
        };
        let set = |key: Ref, value: Ref| {
            // SAFETY: the session, the key and the value are alive.
            !value.is_null() && unsafe { VTSessionSetProperty(session.0, key, value) } == 0
        };
        // SAFETY: constants of the system, and functions that give one or nothing for any number.
        unsafe {
            let profile = match (codec, deep) {
                (AVC, _) => kVTProfileLevel_H264_High_AutoLevel,
                (_, false) => kVTProfileLevel_HEVC_Main_AutoLevel,
                (_, true) => kVTProfileLevel_HEVC_Main10_AutoLevel,
            };
            set(kVTCompressionPropertyKey_ProfileLevel, profile);
            set(kVTCompressionPropertyKey_RealTime, kCFBooleanFalse);
            // So they come out in the order they went in.
            let ordered = kVTCompressionPropertyKey_AllowFrameReordering;
            if !set(ordered, kCFBooleanFalse) {
                return None;
            }
            // How far the player has to go back for a place in the film.
            let apart = number(2.)?;
            set(
                kVTCompressionPropertyKey_MaxKeyFrameIntervalDuration,
                apart.0,
            );
            // Close to what goes in. Older encoders only take a rate.
            if !set(kVTCompressionPropertyKey_Quality, number(0.72)?.0) {
                let rate = number(f64::from(width) * f64::from(height) * 6.)?;
                set(kVTCompressionPropertyKey_AverageBitRate, rate.0);
            }
            if let Some(color) = about.color {
                let [primaries, transfer, matrix] = color.map(i32::from);
                for (key, value) in [
                    (
                        kVTCompressionPropertyKey_ColorPrimaries,
                        CVColorPrimariesGetStringForIntegerCodePoint(primaries),
                    ),
                    (
                        kVTCompressionPropertyKey_TransferFunction,
                        CVTransferFunctionGetStringForIntegerCodePoint(transfer),
                    ),
                    (
                        kVTCompressionPropertyKey_YCbCrMatrix,
                        CVYCbCrMatrixGetStringForIntegerCodePoint(matrix),
                    ),
                ] {
                    set(key, value);
                }
            }
        }
        Some(Self {
            session,
            codec,
            size: (width.unsigned_abs(), height.unsigned_abs()),
            desk,
            last: None,
            sent: 0,
            got: 0,
        })
    }
    fn put(&mut self, picture: &Own, time: i64, scale: u32) -> bool {
        // The encoder wants every picture to be later than the one before.
        let at = self.last.map_or(time, |last| time.max(last + 1));
        self.last = Some(at);
        let at = Time {
            value: at,
            scale: i32::try_from(scale.max(1)).unwrap_or(i32::MAX),
            flags: 1,
            epoch: 0,
        };
        // SAFETY: the session and the picture are alive; it keeps its own hold of the picture. The
        // time travels in the place of a pointer that nobody follows.
        let put = unsafe {
            VTCompressionSessionEncodeFrame(
                self.session.0,
                picture.0,
                at,
                Time::NONE,
                null_mut(),
                ptr::without_provenance_mut(time as usize),
                null_mut(),
            )
        } == 0;
        self.sent += usize::from(put);
        put
    }
    fn wait(&self) -> bool {
        // SAFETY: the session is alive. No time means all of them.
        unsafe { VTCompressionSessionCompleteFrames(self.session.0, Time::NONE) == 0 }
    }
}
impl Drop for Encoder {
    fn drop(&mut self) {
        self.wait();
        // SAFETY: after this no thread of the session comes to the desk any more.
        unsafe { VTCompressionSessionInvalidate(self.session.0) }
    }
}

/// AV1, which the system can decode without help of the processor, although its player does not.
struct Decoder {
    session: Own,
    format: Own,
    desk: Box<Desk<(Own, i64)>>,
}
unsafe extern "C" fn decoded(
    with: Ref,
    time: Ref,
    status: i32,
    _: u32,
    picture: Ref,
    _: Time,
    _: Time,
) {
    if status == 0 && !picture.is_null() {
        // SAFETY: `with` is the desk of the decoder, which waits for this thread before it goes.
        // The picture is alive during the call and kept from here on.
        unsafe {
            let desk = &*with.cast::<Desk<(Own, i64)>>();
            if let Some(picture) = Own::new(CVPixelBufferRetain(picture)) {
                desk.put((picture, time as i64));
            }
        }
    }
}
impl Decoder {
    /// `config` is the `av1C` of the file.
    fn new(config: &[u8], (width, height): (u32, u32), full: bool) -> Option<Self> {
        let deep = deep(config);
        // SAFETY: every object is alive where it is used, and what is made is ours. The desk
        // outlives the session, see `Drop`.
        unsafe {
            let bytes = CFDataCreate(
                null_mut(),
                config.as_ptr(),
                config.len() as std::ffi::c_long,
            );
            let atoms = table(&[(text("av1C")?.0, Own::new(bytes)?.0)])?;
            let key = kCMFormatDescriptionExtension_SampleDescriptionExtensionAtoms;
            let more = table(&[(key, atoms.0)])?;
            let mut format = null_mut();
            CMVideoFormatDescriptionCreate(
                null_mut(),
                AV1,
                i32::try_from(width).ok()?,
                i32::try_from(height).ok()?,
                more.0,
                &raw mut format,
            );
            let format = Own::new(format)?;
            // The name is not in the headers. Where the system has no such decoder, or takes it
            // away one day, there is no session, and the person is told.
            let decoder = table(&[(text("RequireSWAV1")?.0, kCFBooleanTrue)])?;
            let kind = f64::from(kind(deep, full));
            let surface = table(&[])?;
            let pictures = table(&[
                (kCVPixelBufferPixelFormatTypeKey, number(kind)?.0),
                (kCVPixelBufferIOSurfacePropertiesKey, surface.0),
            ])?;
            let desk = Desk::new();
            let call = OnDecoded {
                call: decoded,
                with: ptr::from_ref(&*desk).cast_mut().cast(),
            };
            let mut session = null_mut();
            VTDecompressionSessionCreate(
                null_mut(),
                format.0,
                decoder.0,
                pictures.0,
                &raw const call,
                &raw mut session,
            );
            Some(Self {
                session: Own::new(session)?,
                format,
                desk,
            })
        }
    }
    fn put(&self, data: &[u8], time: i64) -> bool {
        // SAFETY: the bytes are copied, so nothing of them is used after the call. What is made is
        // ours, and the session keeps its own hold of it.
        unsafe {
            let mut bytes = null_mut();
            // No memory given: the block makes its own.
            CMBlockBufferCreateWithMemoryBlock(
                null_mut(),
                null_mut(),
                data.len(),
                null_mut(),
                null_mut(),
                0,
                data.len(),
                1,
                &raw mut bytes,
            );
            let Some(bytes) = Own::new(bytes) else {
                return false;
            };
            if CMBlockBufferReplaceDataBytes(data.as_ptr(), bytes.0, 0, data.len()) != 0 {
                return false;
            }
            let timing = Timing {
                lasts: Time::NONE,
                shown: Time::NONE,
                decoded: Time::NONE,
            };
            let (mut sample, size) = (null_mut(), data.len());
            CMSampleBufferCreateReady(
                null_mut(),
                bytes.0,
                self.format.0,
                1,
                1,
                &raw const timing,
                1,
                &raw const size,
                &raw mut sample,
            );
            let Some(sample) = Own::new(sample) else {
                return false;
            };
            // 1: on threads of its own.
            VTDecompressionSessionDecodeFrame(
                self.session.0,
                sample.0,
                1,
                ptr::without_provenance_mut(time as usize),
                null_mut(),
            ) == 0
        }
    }
    fn wait(&self) {
        // SAFETY: the session is alive.
        unsafe { VTDecompressionSessionWaitForAsynchronousFrames(self.session.0) };
    }
}
impl Drop for Decoder {
    fn drop(&mut self) {
        self.wait();
        // SAFETY: after this no thread of the session comes to the desk any more.
        unsafe { VTDecompressionSessionInvalidate(self.session.0) }
    }
}
/// Whether AV1 has more than 8 bits, as its `av1C` says.
fn deep(config: &[u8]) -> bool {
    config.get(2).is_some_and(|v| v & 0x40 != 0)
}
/// The name of a layout: brightness, and then both colors in pairs.
fn kind(deep: bool, full: bool) -> u32 {
    u32::from_be_bytes(*match (deep, full) {
        (false, false) => b"420v",
        (false, true) => b"420f",
        (true, false) => b"x420",
        (true, true) => b"xf20",
    })
}

/// Decodes and codes again. Pictures go in and come out in the order they are shown in.
pub(crate) struct Recoder {
    about: About,
    deep: bool,
    // The decoder goes first: its last pictures need no encoder.
    decoder: Option<Decoder>,
    encoder: Option<Encoder>,
    on_the_way: usize,
}
impl Recoder {
    /// For pictures the caller decodes.
    // Elsewhere there is none.
    #[allow(clippy::unnecessary_wraps)]
    pub fn new(about: About) -> Option<Self> {
        Some(Self {
            about,
            deep: false,
            decoder: None,
            encoder: None,
            on_the_way: 0,
        })
    }
    /// For AV1 with this `av1C`, if the system decodes it.
    pub fn av1(config: &[u8], size: (u32, u32), about: About) -> Option<Self> {
        let decoder = Decoder::new(config, size, about.full)?;
        Some(Self {
            deep: deep(config),
            decoder: Some(decoder),
            ..Self::new(about)?
        })
    }
    /// Takes AV1. Answers whether it goes on.
    pub fn decode(&mut self, data: &[u8], time: i64) -> bool {
        let Some(decoder) = &self.decoder else {
            return false;
        };
        // A damaged picture is left out, like one that is lost.
        if decoder.put(data, time) {
            self.on_the_way += 1;
        }
        if self.on_the_way >= WAITING {
            decoder.wait();
            self.on_the_way = 0;
        }
        self.pass_on()
    }
    fn pass_on(&mut self) -> bool {
        let Some(decoder) = &self.decoder else {
            return true;
        };
        let ready = decoder.desk.take();
        ready
            .iter()
            .all(|(picture, time)| self.encode(picture, *time))
    }
    /// Takes a picture.
    pub fn draw(&mut self, raw: &Raw<'_>, time: i64) -> bool {
        match painted(raw, self.about.full) {
            Some(picture) => self.encode(&picture, time),
            None => false,
        }
    }
    fn encode(&mut self, picture: &Own, time: i64) -> bool {
        if self.encoder.is_none() {
            // SAFETY: the picture is alive.
            let size = unsafe {
                (
                    CVPixelBufferGetWidth(picture.0),
                    CVPixelBufferGetHeight(picture.0),
                )
            };
            self.encoder = Encoder::new(size, self.deep, self.about);
        }
        let Some(encoder) = &mut self.encoder else {
            return false;
        };
        encoder.put(picture, time, self.about.scale)
            && (encoder.sent - encoder.got < WAITING || encoder.wait())
    }
    /// Waits for everything that is still on its way.
    pub fn finish(&mut self) {
        if let Some(decoder) = &self.decoder {
            decoder.wait();
        }
        self.pass_on();
        if let Some(encoder) = &self.encoder {
            encoder.wait();
        }
    }
    /// What is done by now.
    pub fn take(&mut self) -> Vec<Coded> {
        let Some(encoder) = &mut self.encoder else {
            return Vec::new();
        };
        let ready = encoder.desk.take();
        encoder.got += ready.len();
        ready.into_iter().flatten().collect()
    }
    /// Known with the first of [`Self::take`].
    pub fn entry(&self) -> Option<Entry> {
        let encoder = self.encoder.as_ref()?;
        let config = encoder.desk.config.lock();
        let config = config.unwrap_or_else(PoisonError::into_inner).clone()?;
        Some(Entry {
            name: encoder.codec.to_be_bytes(),
            size: encoder.size,
            config: (
                if encoder.codec == AVC {
                    *b"avcC"
                } else {
                    *b"hvcC"
                },
                config,
            ),
        })
    }
}

/// Copies a picture into memory the encoder reads.
fn painted(raw: &Raw<'_>, full: bool) -> Option<Own> {
    let (width, height) = raw.size;
    let (wide, high) = (width.next_multiple_of(2), height.next_multiple_of(2));
    let [(y, y_row), (u, u_row), (v, v_row)] = raw.planes;
    let (half, rows) = (wide / 2, high / 2);
    // SAFETY: the picture is ours alone and locked while it is written. Its planes have at least
    // as many rows, and each row at least as many bytes, as the size it was made with.
    unsafe {
        let surface = table(&[])?;
        let how = table(&[(kCVPixelBufferIOSurfacePropertiesKey, surface.0)])?;
        let mut out = null_mut();
        CVPixelBufferCreate(
            null_mut(),
            wide,
            high,
            kind(false, full),
            how.0,
            &raw mut out,
        );
        let out = Own::new(out)?;
        if CVPixelBufferLockBaseAddress(out.0, 0) != 0 {
            return None;
        }
        let into = |plane: usize| {
            let start = CVPixelBufferGetBaseAddressOfPlane(out.0, plane);
            let stride = CVPixelBufferGetBytesPerRowOfPlane(out.0, plane);
            move |row: usize| {
                (!start.is_null() && stride >= wide)
                    .then(|| std::slice::from_raw_parts_mut(start.add(row * stride), wide))
            }
        };
        let (bright, colors) = (into(0), into(1));
        let paint = || {
            for row in 0..high {
                bright(row)?.copy_from_slice(y.get(row * y_row..)?.get(..wide)?);
            }
            for row in 0..rows {
                let u = u.get(row * u_row..)?.get(..half)?;
                let v = v.get(row * v_row..)?.get(..half)?;
                for (to, (u, v)) in colors(row)?.chunks_exact_mut(2).zip(u.iter().zip(v)) {
                    to.copy_from_slice(&[*u, *v]);
                }
            }
            Some(())
        };
        let painted = paint();
        CVPixelBufferUnlockBaseAddress(out.0, 0);
        painted.map(|()| out)
    }
}
