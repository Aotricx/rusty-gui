//! Plays with AVFoundation. The film runs by itself, and the picture that is due is taken for each
//! frame of the screen.

// SAFETY, for each `unsafe` block here without a reason of its own: `objc_msgSend` is cast to the
// signature the framework declares for the selector; a receiver is nil, which answers zero, or an
// object that AppKit, an autorelease pool or an owner here keeps alive for the call; pointers
// passed in outlive the call. All of it runs on the main thread.

use super::{fit, picture_of};
use crate::{
    image::ImageData,
    media::{Playback, PlayerCommand, PlayerSource as Source, PlayerStage, PlayerStatus},
    platform::{
        macos::{Id, Sel, cls, msg_id, msg_usize, msg_void, msg_void_id, nsstring, sel},
        macos_native::string,
    },
};
use std::{ffi::c_void, ptr::null_mut, sync::Arc, time::Duration};

#[link(name = "objc")]
unsafe extern "C" {
    fn objc_msgSend();
    #[cfg(target_arch = "x86_64")]
    fn objc_msgSend_stret();
    fn objc_autoreleasePoolPush() -> *mut c_void;
    fn objc_autoreleasePoolPop(pool: *mut c_void);
}
#[link(name = "AVFoundation", kind = "framework")]
unsafe extern "C" {
    static AVMediaTypeVideo: Id;
}
#[link(name = "QuartzCore", kind = "framework")]
unsafe extern "C" {
    fn CACurrentMediaTime() -> f64;
}
#[link(name = "CoreVideo", kind = "framework")]
unsafe extern "C" {
    static kCVPixelBufferPixelFormatTypeKey: Id;
    static kCVPixelBufferWidthKey: Id;
    static kCVPixelBufferHeightKey: Id;
    fn CVPixelBufferLockBaseAddress(buffer: Id, flags: u64) -> i32;
    fn CVPixelBufferUnlockBaseAddress(buffer: Id, flags: u64) -> i32;
    fn CVPixelBufferGetBaseAddress(buffer: Id) -> *const u8;
    fn CVPixelBufferGetBytesPerRow(buffer: Id) -> usize;
    fn CVPixelBufferGetWidth(buffer: Id) -> usize;
    fn CVPixelBufferGetHeight(buffer: Id) -> usize;
    fn CVPixelBufferRelease(buffer: Id);
}
const BGRA: u32 = u32::from_be_bytes(*b"BGRA");
const READ_ONLY: u64 = 1;

/// `CMTime`.
#[repr(C)]
#[derive(Clone, Copy)]
struct Time {
    value: i64,
    scale: i32,
    /// 1 when the rest counts.
    flags: u32,
    epoch: i64,
}
impl Time {
    const ZERO: Self = Self::new(0);
    const fn new(nanos: i64) -> Self {
        Self {
            value: nanos,
            scale: 1_000_000_000,
            flags: 1,
            epoch: 0,
        }
    }
    fn of(time: Duration) -> Self {
        Self::new(i64::try_from(time.as_nanos()).unwrap_or(i64::MAX))
    }
    /// `None` when it is not known or without end.
    fn get(self) -> Option<Duration> {
        let plain = self.flags & 0b11101 == 1 && self.scale > 0 && self.value >= 0;
        plain.then(|| Duration::from_secs_f64(self.value as f64 / f64::from(self.scale)))
    }
}
/// `CGSize`, which comes back in registers on both processors.
#[repr(C)]
#[derive(Clone, Copy)]
struct Size {
    w: f64,
    h: f64,
}

/// `CGAffineTransform`. The last two numbers only move the picture.
#[repr(C)]
struct Transform([f64; 6]);

/// `objc_msgSend` as a function of the given type.
macro_rules! message {
    ($t:ty) => {{
        let entry = objc_msgSend as *const c_void;
        std::mem::transmute::<*const c_void, $t>(entry)
    }};
}
/// The same for an answer that does not fit into registers.
macro_rules! large_message {
    ($t:ty) => {{
        #[cfg(target_arch = "x86_64")]
        let entry = objc_msgSend_stret as *const c_void;
        #[cfg(not(target_arch = "x86_64"))]
        let entry = objc_msgSend as *const c_void;
        std::mem::transmute::<*const c_void, $t>(entry)
    }};
}
/// Asks for a time. The receiver has a method of this name without arguments.
unsafe fn time(of: Id, name: &str) -> Time {
    unsafe { large_message!(unsafe extern "C" fn(Id, Sel) -> Time)(of, sel(name)) }
}
unsafe fn set_float(of: Id, name: &str, value: f32) {
    unsafe { message!(unsafe extern "C" fn(Id, Sel, f32))(of, sel(name), value) }
}
unsafe fn with(of: Id, name: &str, a: Id) -> Id {
    unsafe { message!(unsafe extern "C" fn(Id, Sel, Id) -> Id)(of, sel(name), a) }
}
unsafe fn with_two(of: Id, name: &str, a: Id, b: Id) -> Id {
    unsafe { message!(unsafe extern "C" fn(Id, Sel, Id, Id) -> Id)(of, sel(name), a, b) }
}
unsafe fn number(value: u32) -> Id {
    let make = unsafe { message!(unsafe extern "C" fn(Id, Sel, u32) -> Id) };
    unsafe { make(cls("NSNumber"), sel("numberWithUnsignedInt:"), value) }
}

/// Gives back what the system made for a while inside a function.
struct Pool(*mut c_void);
impl Pool {
    fn new() -> Self {
        // SAFETY: balanced on drop, on the same thread and in order.
        Self(unsafe { objc_autoreleasePoolPush() })
    }
}
impl Drop for Pool {
    fn drop(&mut self) {
        unsafe { objc_autoreleasePoolPop(self.0) }
    }
}
/// An object that is released on drop.
struct Kept(Id);
impl Kept {
    /// # Safety
    /// `object` is live, or null.
    unsafe fn new(object: Id) -> Option<Self> {
        if object.is_null() {
            return None;
        }
        Some(Self(unsafe { msg_id(object, sel("retain")) }))
    }
}
impl Drop for Kept {
    fn drop(&mut self) {
        unsafe { msg_void(self.0, sel("release")) }
    }
}

pub(super) struct Film {
    player: Kept,
    item: Kept,
    /// Hands out pictures of the size that is shown.
    output: Option<Kept>,
    /// Keeps the file.
    _source: Source,
    ready: bool,
    playing: bool,
    ended: bool,
    rate: f32,
    size: Option<(u32, u32)>,
    shown: (u32, u32),
    asked: (u32, u32),
    /// A picture of another time or size is on its way, and how many frames it may still take. The
    /// system sends none when it is the same one.
    moving: u16,
    seek: Option<Duration>,
    picture: Option<Arc<ImageData>>,
}
const PATIENCE: u16 = 90;

impl Film {
    pub fn open(source: &Source) -> Result<Self, String> {
        let _pool = Pool::new();
        let no = || "macOS cannot open this file.".to_owned();
        // Lets the players of this program decode VP9 and AV1.
        let _ = crate::media::Decoders::of_this_computer();
        // SAFETY: documented methods with arguments of their types. Each object is checked before
        // it is used and kept as long as this value.
        unsafe {
            let url = match source {
                Source::Address(address) => with(cls("NSURL"), "URLWithString:", nsstring(address)),
                Source::File(file) => {
                    let path = file.path().and_then(|path| path.to_str()).ok_or_else(no)?;
                    with(cls("NSURL"), "fileURLWithPath:", nsstring(path))
                }
            };
            if url.is_null() {
                return Err(no());
            }
            let asset = with_two(
                cls("AVURLAsset"),
                "URLAssetWithURL:options:",
                url,
                null_mut(),
            );
            let item = with(cls("AVPlayerItem"), "playerItemWithAsset:", asset);
            let item = Kept::new(item).ok_or_else(no)?;
            let player = with(cls("AVPlayer"), "playerWithPlayerItem:", item.0);
            let player = Kept::new(player).ok_or_else(no)?;
            Ok(Self {
                player,
                item,
                output: None,
                _source: source.clone(),
                ready: false,
                playing: false,
                ended: false,
                rate: 1.,
                size: None,
                shown: (1920, 1920),
                asked: (0, 0),
                moving: 0,
                seek: None,
                picture: None,
            })
        }
    }
    fn at(&self) -> Duration {
        // SAFETY: a live player.
        unsafe { time(self.player.0, "currentTime") }
            .get()
            .unwrap_or_default()
    }
    fn length(&self) -> Option<Duration> {
        // SAFETY: a live item.
        unsafe { time(self.item.0, "duration") }.get()
    }
    fn go_to(&mut self, to: Duration) {
        let to = Time::of(to.min(self.length().unwrap_or(Duration::MAX)));
        // SAFETY: a live player and plain numbers.
        unsafe {
            message!(unsafe extern "C" fn(Id, Sel, Time, Time, Time))(
                self.player.0,
                sel("seekToTime:toleranceBefore:toleranceAfter:"),
                to,
                Time::ZERO,
                Time::ZERO,
            );
        }
        self.ended = false;
        self.expect();
    }
    fn expect(&mut self) {
        self.moving = if self.output.is_some() { PATIENCE } else { 0 };
    }
    fn run(&self) {
        // SAFETY: a live player.
        unsafe { set_float(self.player.0, "setRate:", self.rate) }
    }
    /// Asks for pictures no larger than they are shown.
    fn want_size(&mut self) {
        let Some(size) = self.size else { return };
        let need = fit(size, self.shown);
        // Not again for every pixel while somebody pulls at a window.
        let near = self.asked.0.abs_diff(need.0) < 64 && (self.asked.0 >= need.0 || need != size);
        if self.output.is_some() && near {
            return;
        }
        let _pool = Pool::new();
        // SAFETY: documented methods with arguments of their types on live objects. `alloc` gives a
        // reference, which goes when `Kept` has taken its own.
        unsafe {
            let about = msg_id(cls("NSMutableDictionary"), sel("dictionary"));
            for (key, value) in [
                (kCVPixelBufferPixelFormatTypeKey, BGRA),
                (kCVPixelBufferWidthKey, need.0),
                (kCVPixelBufferHeightKey, need.1),
            ] {
                with_two(about, "setObject:forKey:", number(value), key);
            }
            let empty = msg_id(cls("AVPlayerItemVideoOutput"), sel("alloc"));
            let new = with(empty, "initWithPixelBufferAttributes:", about);
            let Some(output) = Kept::new(new) else { return };
            msg_void(new, sel("release"));
            if let Some(old) = self.output.take() {
                msg_void_id(self.item.0, sel("removeOutput:"), old.0);
            }
            msg_void_id(self.item.0, sel("addOutput:"), output.0);
            self.output = Some(output);
        }
        self.asked = need;
        self.expect();
    }
    /// Looks into the file once it is open.
    fn begin(&mut self) {
        let _pool = Pool::new();
        // SAFETY: documented methods on live objects. The size is a pair of doubles.
        unsafe {
            let size = message!(unsafe extern "C" fn(Id, Sel) -> Size);
            let asset = msg_id(self.item.0, sel("asset"));
            let tracks = with(asset, "tracksWithMediaType:", AVMediaTypeVideo);
            if msg_usize(tracks, sel("count")) > 0 {
                let track = msg_id(tracks, sel("firstObject"));
                let seen = size(self.item.0, sel("presentationSize"));
                let whole = |v: f64| v.abs().round().clamp(0., 65535.) as u32;
                let seen = (whole(seen.w), whole(seen.h));
                if seen.0 > 0 && seen.1 > 0 {
                    self.size = Some(seen);
                    // Films of a phone lie on their side and say how to turn them.
                    let turn = large_message!(unsafe extern "C" fn(Id, Sel) -> Transform);
                    let Transform([a, b, c, d, ..]) = turn(track, sel("preferredTransform"));
                    if [a, b, c, d] != [1., 0., 0., 1.] {
                        let upright = with(
                            cls("AVMutableVideoComposition"),
                            "videoCompositionWithPropertiesOfAsset:",
                            asset,
                        );
                        msg_void_id(self.item.0, sel("setVideoComposition:"), upright);
                    }
                }
            }
        }
        self.ready = true;
        self.want_size();
        if let Some(to) = self.seek.take() {
            self.go_to(to);
        }
        if self.playing {
            self.run();
        }
    }
    fn look(&mut self) {
        let Some(output) = &self.output else { return };
        // SAFETY: documented methods on live objects. The buffer is locked while it is read, its
        // rows are as long as it says, and it is given back once.
        let new = unsafe {
            let due = if self.playing && self.moving == 0 {
                large_message!(unsafe extern "C" fn(Id, Sel, f64) -> Time)(
                    output.0,
                    sel("itemTimeForHostTime:"),
                    CACurrentMediaTime(),
                )
            } else {
                time(self.player.0, "currentTime")
            };
            let has = message!(unsafe extern "C" fn(Id, Sel, Time) -> u8);
            if has(output.0, sel("hasNewPixelBufferForItemTime:"), due) == 0 {
                self.moving = self.moving.saturating_sub(1);
                return;
            }
            let copy = message!(unsafe extern "C" fn(Id, Sel, Time, *mut Time) -> Id);
            let buffer = copy(
                output.0,
                sel("copyPixelBufferForItemTime:itemTimeForDisplay:"),
                due,
                null_mut(),
            );
            if buffer.is_null() {
                return;
            }
            let mut new = None;
            if CVPixelBufferLockBaseAddress(buffer, READ_ONLY) == 0 {
                let base = CVPixelBufferGetBaseAddress(buffer);
                let stride = CVPixelBufferGetBytesPerRow(buffer);
                let (w, h) = (
                    CVPixelBufferGetWidth(buffer),
                    CVPixelBufferGetHeight(buffer),
                );
                if !base.is_null() {
                    let bytes = std::slice::from_raw_parts(base, stride * h);
                    new = picture_of(bytes, stride, (w as u32, h as u32));
                }
                CVPixelBufferUnlockBaseAddress(buffer, READ_ONLY);
            }
            CVPixelBufferRelease(buffer);
            new
        };
        if new.is_some() {
            self.picture = new;
            self.moving = 0;
        }
    }
}
impl Drop for Film {
    fn drop(&mut self) {
        // SAFETY: a live player. Without its item it lets go of the decoder at once.
        unsafe {
            set_float(self.player.0, "setRate:", 0.);
            msg_void_id(
                self.player.0,
                sel("replaceCurrentItemWithPlayerItem:"),
                null_mut(),
            );
        }
    }
}
impl Playback for Film {
    fn command(&mut self, command: PlayerCommand) {
        let _pool = Pool::new();
        match command {
            PlayerCommand::Play => {
                if self.ended {
                    self.go_to(Duration::ZERO);
                }
                self.playing = true;
                if self.ready {
                    self.run();
                }
            }
            PlayerCommand::Pause => {
                self.playing = false;
                // SAFETY: a live player.
                unsafe { set_float(self.player.0, "setRate:", 0.) };
            }
            PlayerCommand::Seek(to) if self.ready => self.go_to(to),
            PlayerCommand::Seek(to) => self.seek = Some(to),
            // SAFETY: a live player.
            PlayerCommand::Volume(v) => unsafe { set_float(self.player.0, "setVolume:", v) },
            PlayerCommand::Rate(v) => {
                self.rate = v;
                if self.playing && self.ready {
                    self.run();
                }
            }
            PlayerCommand::Shown(w, h) => {
                self.shown = (w, h);
                self.want_size();
            }
        }
    }
    fn status(&mut self) -> PlayerStatus {
        let _pool = Pool::new();
        // SAFETY: a live item. 0 is unknown, 1 ready and 2 failed.
        let state = unsafe { msg_usize(self.item.0, sel("status")) };
        if state == 2 {
            // SAFETY: a live item, whose error may be missing.
            let why = unsafe {
                let error = msg_id(self.item.0, sel("error"));
                let reason = string(msg_id(error, sel("localizedFailureReason")));
                reason.or_else(|| string(msg_id(error, sel("localizedDescription"))))
            };
            return PlayerStatus {
                stage: PlayerStage::Failed(
                    why.unwrap_or_else(|| "macOS cannot play this file.".into()),
                ),
                ..PlayerStatus::default()
            };
        }
        if state == 1 && !self.ready {
            self.begin();
        }
        if !self.ready {
            return PlayerStatus::default();
        }
        self.look();
        let (at, length) = (self.at(), self.length());
        // 0 stands, 1 waits for the file and 2 runs.
        // SAFETY: a live player.
        let runs = unsafe { msg_usize(self.player.0, sel("timeControlStatus")) };
        if self.playing && runs == 0 && self.moving == 0 {
            // It stopped by itself: at the end, or because somebody pressed a key for it.
            self.playing = false;
            let near = Duration::from_millis(300);
            self.ended = length.is_some_and(|length| at + near >= length);
        }
        PlayerStatus {
            stage: match (self.playing, self.ended) {
                (true, _) => PlayerStage::Playing,
                (_, true) => PlayerStage::Ended,
                _ => PlayerStage::Paused,
            },
            waiting: self.moving > 0 || (self.playing && runs == 1),
            at: if self.ended { length.unwrap_or(at) } else { at },
            length,
            size: self.size,
            silent: false,
            converted: None,
        }
    }
    fn picture(&mut self) -> Option<Arc<ImageData>> {
        self.picture.clone()
    }
}
