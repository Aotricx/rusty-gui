//! `AVSpeechSynthesizer`. It is asked on a queue of its own, as the first question about voices
//! takes a tenth of a second. It answers its delegate on the main thread, which has to run a loop.
use super::super::macos::{Id, Sel, cls, msg_id, msg_usize, msg_void, msg_void_id, nsstring, sel};
use super::super::macos::{class_addMethod, objc_msgSend};
use super::super::macos_input::string;
use super::{Engine, Part, Reports, Voice};
use crate::input::utf16_to_utf8;
use std::collections::HashMap;
use std::ffi::{CString, c_char, c_void};
use std::ptr::null_mut;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, LazyLock, Mutex, MutexGuard, OnceLock, PoisonError};

#[repr(C)]
#[derive(Clone, Copy)]
struct NsRange {
    location: usize,
    length: usize,
}

#[link(name = "objc", kind = "dylib")]
unsafe extern "C" {
    fn objc_autoreleasePoolPush() -> *mut c_void;
    fn objc_autoreleasePoolPop(pool: *mut c_void);
    fn objc_allocateClassPair(superclass: Id, name: *const c_char, extra: usize) -> Id;
    fn objc_registerClassPair(class: Id);
    static _NSConcreteGlobalBlock: [*const c_void; 32];
}
#[link(name = "AVFoundation", kind = "framework")]
unsafe extern "C" {}
unsafe extern "C" {
    fn dispatch_queue_create(label: *const c_char, attributes: Id) -> Id;
    fn dispatch_release(object: Id);
    fn dispatch_async_f(queue: Id, context: Id, work: extern "C" fn(Id));
}

/// What the synthesizer is saying, by the address of its utterance. The entry holds one reference to
/// the utterance, so no other object can get that address meanwhile.
struct Saying {
    engine: u64,
    part: u64,
    text: String,
    reports: Reports,
}
static SAYING: LazyLock<Mutex<HashMap<usize, Saying>>> = LazyLock::new(Mutex::default);

fn saying() -> MutexGuard<'static, HashMap<usize, Saying>> {
    SAYING.lock().unwrap_or_else(PoisonError::into_inner)
}

fn pooled<R>(work: impl FnOnce() -> R) -> R {
    // SAFETY: the pool is taken down on the thread and in the call it was made in.
    unsafe {
        let pool = objc_autoreleasePoolPush();
        let result = work();
        objc_autoreleasePoolPop(pool);
        result
    }
}

/// The end of an utterance, which gives back the reference of its entry.
fn over(utterance: Id, tell: impl FnOnce(&Saying)) {
    let entry = saying().remove(&(utterance as usize));
    if let Some(entry) = entry {
        tell(&entry);
        // SAFETY: the entry was removed once and held one reference.
        unsafe { msg_void(utterance, sel("release")) };
    }
}

extern "C" fn did_start(_: Id, _: Sel, _: Id, utterance: Id) {
    let known = saying()
        .get(&(utterance as usize))
        .map(|s| (s.reports.clone(), s.part));
    if let Some((reports, part)) = known {
        reports.started(part);
    }
}
extern "C" fn will_speak(_: Id, _: Sel, _: Id, units: NsRange, utterance: Id) {
    let known = saying().get(&(utterance as usize)).and_then(|s| {
        let end = units.location.checked_add(units.length)?;
        let range = utf16_to_utf8(&s.text, units.location..end)?;
        Some((s.reports.clone(), s.part, range))
    });
    if let Some((reports, part, range)) = known {
        reports.reached(part, range);
    }
}
extern "C" fn did_finish(_: Id, _: Sel, _: Id, utterance: Id) {
    over(utterance, |s| s.reports.finished(s.part));
}
extern "C" fn did_cancel(_: Id, _: Sel, _: Id, utterance: Id) {
    over(utterance, |s| s.reports.stopped(s.part));
}

/// The one delegate. Synthesizers hold it weakly, so it is made once and never freed.
fn delegate() -> Id {
    static DELEGATE: OnceLock<usize> = OnceLock::new();
    *DELEGATE.get_or_init(|| {
        // The address keeps the name unique when two copies of this library share a process.
        let Ok(name) = CString::new(format!("RustyGuiSpeechDelegate{:p}", &DELEGATE)) else {
            return 0;
        };
        // SAFETY: a new class under a name of its own, given its methods before it is registered.
        // The type strings match the functions: object, selector, synthesizer, then a range of two
        // words where there is one, and the utterance.
        unsafe {
            let class = objc_allocateClassPair(cls("NSObject"), name.as_ptr(), 0);
            if class.is_null() {
                return 0;
            }
            let plain = c"v@:@@";
            for (method, imp, types) in [
                (
                    "speechSynthesizer:didStartSpeechUtterance:",
                    did_start as *const c_void,
                    plain,
                ),
                (
                    "speechSynthesizer:didFinishSpeechUtterance:",
                    did_finish as *const c_void,
                    plain,
                ),
                (
                    "speechSynthesizer:didCancelSpeechUtterance:",
                    did_cancel as *const c_void,
                    plain,
                ),
                (
                    "speechSynthesizer:willSpeakRangeOfSpeechString:utterance:",
                    will_speak as *const c_void,
                    c"v@:@{_NSRange=QQ}@",
                ),
            ] {
                class_addMethod(class, sel(method), imp, types.as_ptr());
            }
            objc_registerClassPair(class);
            msg_id(class, sel("new")) as usize
        }
    }) as Id
}

fn voices() -> Vec<Voice> {
    // SAFETY: an array of `AVSpeechSynthesisVoice`, each with these three strings.
    unsafe {
        let all = msg_id(cls("AVSpeechSynthesisVoice"), sel("speechVoices"));
        if all.is_null() {
            return Vec::new();
        }
        let at: unsafe extern "C" fn(Id, Sel, usize) -> Id =
            std::mem::transmute(objc_msgSend as *const c_void);
        (0..msg_usize(all, sel("count")))
            .map(|i| {
                let voice = at(all, sel("objectAtIndex:"), i);
                Voice {
                    id: string(msg_id(voice, sel("identifier"))),
                    name: string(msg_id(voice, sel("name"))),
                    language: string(msg_id(voice, sel("language"))),
                }
            })
            .collect()
    }
}

/// The rate of an utterance is no factor: 0.5 is the usual speed. These pairs were measured from the
/// length of the sound a voice makes at each rate.
fn system_rate(speed: f32) -> f32 {
    const MEASURED: [(f32, f32); 7] = [
        (0.77, 0.25),
        (0.91, 0.4),
        (1., 0.5),
        (1.29, 0.55),
        (1.59, 0.6),
        (2.1, 0.7),
        (4., 1.),
    ];
    let speed = speed.clamp(MEASURED[0].0, MEASURED[6].0);
    let above = MEASURED.partition_point(|(s, _)| *s < speed).max(1);
    let ((s0, r0), (s1, r1)) = (MEASURED[above - 1], MEASURED[above]);
    r0 + (r1 - r0) * (speed - s0) / (s1 - s0)
}

/// The block that takes the sound nobody hears: `void (^)(AVAudioBuffer *)`.
#[repr(C)]
struct Discard {
    isa: *const c_void,
    flags: i32,
    reserved: i32,
    invoke: extern "C" fn(*const Discard, Id),
    descriptor: &'static [usize; 2],
}
// SAFETY: it never changes.
unsafe impl Sync for Discard {}
extern "C" fn discard(_: *const Discard, _: Id) {}
static DISCARD: Discard = Discard {
    isa: (&raw const _NSConcreteGlobalBlock).cast(),
    // `BLOCK_IS_GLOBAL`: it is neither copied nor freed.
    flags: 1 << 28,
    reserved: 0,
    invoke: discard,
    descriptor: &[0, size_of::<Discard>()],
};

pub(super) struct Apple {
    number: u64,
    queue: Id,
    /// The synthesizer, made and used on the queue.
    synthesizer: Arc<AtomicUsize>,
    reports: Reports,
    unheard: bool,
}
// SAFETY: a dispatch queue may be used from any thread.
unsafe impl Send for Apple {}

impl Apple {
    pub(super) fn new(reports: Reports, unheard: bool) -> Self {
        static NUMBER: AtomicU64 = AtomicU64::new(0);
        let engine = Self {
            number: NUMBER.fetch_add(1, Ordering::Relaxed),
            // SAFETY: a name that ends with a zero, and no attributes, which makes it serial.
            queue: unsafe { dispatch_queue_create(c"rusty-gui.speech".as_ptr(), null_mut()) },
            synthesizer: Arc::default(),
            reports,
            unheard,
        };
        let (reports, synthesizer) = (engine.reports.clone(), engine.synthesizer.clone());
        engine.later(move || {
            let found = voices();
            // SAFETY: a new object, which `Drop` releases, and a delegate that lives for ever.
            unsafe {
                let made = msg_id(cls("AVSpeechSynthesizer"), sel("new"));
                if !made.is_null() {
                    msg_void_id(made, sel("setDelegate:"), delegate());
                }
                synthesizer.store(made as usize, Ordering::Release);
            }
            reports.found(Ok(found));
        });
        engine
    }

    /// Runs `work` on the queue, after everything that was given before.
    fn later<F: FnOnce() + Send + 'static>(&self, work: F) {
        extern "C" fn run<F: FnOnce()>(context: Id) {
            // SAFETY: the box from below, and the queue calls this once.
            let work = unsafe { Box::from_raw(context.cast::<F>()) };
            pooled(work);
        }
        // SAFETY: a live queue, and a box that `run` takes back.
        unsafe { dispatch_async_f(self.queue, Box::into_raw(Box::new(work)).cast(), run::<F>) };
    }
}

impl Engine for Apple {
    fn say(&mut self, part: Part) {
        let (engine, unheard) = (self.number, self.unheard);
        let (reports, synthesizer) = (self.reports.clone(), self.synthesizer.clone());
        self.later(move || {
            let synthesizer = synthesizer.load(Ordering::Acquire) as Id;
            // SAFETY: the types are those of the methods. The new utterance belongs to its entry.
            unsafe {
                let new = msg_id(cls("AVSpeechUtterance"), sel("alloc"));
                let with: unsafe extern "C" fn(Id, Sel, Id) -> Id =
                    std::mem::transmute(objc_msgSend as *const c_void);
                let utterance = with(new, sel("initWithString:"), nsstring(&part.text));
                if synthesizer.is_null() || utterance.is_null() {
                    reports.failed(part.number, "The voice of the system did not start.".into());
                    return;
                }
                if let Some(id) = &part.voice {
                    let voice = with(
                        cls("AVSpeechSynthesisVoice"),
                        sel("voiceWithIdentifier:"),
                        nsstring(id),
                    );
                    msg_void_id(utterance, sel("setVoice:"), voice);
                }
                let set: unsafe extern "C" fn(Id, Sel, f32) =
                    std::mem::transmute(objc_msgSend as *const c_void);
                set(utterance, sel("setRate:"), system_rate(part.rate));
                saying().insert(
                    utterance as usize,
                    Saying {
                        engine,
                        part: part.number,
                        text: part.text,
                        reports,
                    },
                );
                if unheard {
                    let write: unsafe extern "C" fn(Id, Sel, Id, *const Discard) =
                        std::mem::transmute(objc_msgSend as *const c_void);
                    let method = sel("writeUtterance:toBufferCallback:");
                    write(synthesizer, method, utterance, &raw const DISCARD);
                } else {
                    msg_void_id(synthesizer, sel("speakUtterance:"), utterance);
                }
            }
        });
    }

    fn stop(&mut self) {
        let (engine, synthesizer) = (self.number, self.synthesizer.clone());
        self.later(move || {
            let ours: Vec<_> = {
                let mut all = saying();
                let ours = all.iter().filter(|(_, s)| s.engine == engine);
                let ours: Vec<_> = ours.map(|(utterance, _)| *utterance).collect();
                ours.iter().for_each(|u| drop(all.remove(u)));
                ours
            };
            let synthesizer = synthesizer.load(Ordering::Acquire) as Id;
            // SAFETY: takes a boundary, of which 0 is "immediately". Each entry held one reference.
            unsafe {
                let stop: unsafe extern "C" fn(Id, Sel, isize) -> bool =
                    std::mem::transmute(objc_msgSend as *const c_void);
                if !synthesizer.is_null() {
                    stop(synthesizer, sel("stopSpeakingAtBoundary:"), 0);
                }
                for utterance in ours {
                    msg_void(utterance as Id, sel("release"));
                }
            }
        });
    }

    fn tells_words(&self) -> bool {
        true
    }
}

impl Drop for Apple {
    fn drop(&mut self) {
        self.stop();
        let synthesizer = self.synthesizer.clone();
        self.later(move || {
            let synthesizer = synthesizer.swap(0, Ordering::AcqRel) as Id;
            if !synthesizer.is_null() {
                // SAFETY: the one reference from `new`.
                unsafe { msg_void(synthesizer, sel("release")) };
            }
        });
        // SAFETY: the reference from `new`. What was given to the queue still runs.
        unsafe { dispatch_release(self.queue) };
    }
}

#[cfg(test)]
mod tests {
    use super::system_rate;

    #[test]
    fn the_usual_speed_is_the_usual_rate_and_faster_is_faster() {
        assert_eq!(system_rate(1.), 0.5);
        assert_eq!(system_rate(0.01), 0.25);
        assert_eq!(system_rate(9.), 1.);
        let rates: Vec<_> = [0.8, 1., 1.25, 1.5, 2., 3.].map(system_rate).into();
        assert!(rates.is_sorted_by(|a, b| a < b), "{rates:?}");
    }
}
