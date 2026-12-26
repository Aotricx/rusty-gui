//! `NSSpellChecker`. AppKit wants its calls on the main thread, where they only hand the text over:
//! the checking itself runs elsewhere, and the thread of [`crate::spelling`] waits for it.
use super::super::macos::{
    Id, MacWindowExecutor, Sel, cls, msg_id, msg_usize, nsstring, objc_msgSend, sel,
};
use super::super::macos_input::string;
use crate::input::{utf8_to_utf16, utf16_to_utf8};
use crate::spelling::Checker;
use std::{
    ffi::{c_int, c_void},
    ops::Range,
    sync::mpsc,
};

#[repr(C)]
#[derive(Clone, Copy)]
struct NsRange {
    location: usize,
    length: usize,
}

/// `NSTextCheckingTypeOrthography`, which finds out the language of every part.
const ORTHOGRAPHY: u64 = 1;
/// `NSTextCheckingTypeSpelling`.
const SPELLING: u64 = 1 << 1;

#[link(name = "objc", kind = "dylib")]
unsafe extern "C" {
    fn objc_autoreleasePoolPush() -> *mut c_void;
    fn objc_autoreleasePoolPop(pool: *mut c_void);
}
unsafe extern "C" {
    static _NSConcreteStackBlock: [*const c_void; 0];
    fn pthread_main_np() -> c_int;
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

/// Runs `work` on the main thread and waits for it. Without a loop of windows, as in a test, there is
/// nobody to run it there.
fn on_main<R: Send + 'static>(work: impl FnOnce() -> R + Send + 'static) -> Option<R> {
    // SAFETY: only asks which thread this is.
    if !crate::spelling::has_window() || unsafe { pthread_main_np() } != 0 {
        return Some(pooled(work));
    }
    let (send, receive) = mpsc::channel();
    MacWindowExecutor::defer(move |_| {
        let _ = send.send(pooled(work));
    });
    receive.recv().ok()
}

#[repr(C)]
struct Descriptor {
    reserved: usize,
    size: usize,
}
static DESCRIPTOR: Descriptor = Descriptor {
    reserved: 0,
    size: size_of::<Checked>(),
};
type Found = Vec<Range<usize>>;

/// The block that takes the results: `void (^)(NSInteger, NSArray *, NSOrthography *, NSInteger)`.
#[repr(C)]
struct Checked {
    isa: *const c_void,
    flags: i32,
    reserved: i32,
    invoke: unsafe extern "C" fn(*mut Checked, isize, Id, Id, isize),
    descriptor: *const Descriptor,
    send: *mut mpsc::Sender<Found>,
}

unsafe extern "C" fn checked(block: *mut Checked, _: isize, results: Id, _: Id, _: isize) {
    // SAFETY: AppKit runs the block of a request once, so the box made for it is taken back once.
    let send = unsafe { Box::from_raw((*block).send) };
    // SAFETY: `results` is an array of `NSTextCheckingResult`, which have these two properties.
    let found = pooled(|| unsafe {
        let at: unsafe extern "C" fn(Id, Sel, usize) -> Id =
            std::mem::transmute(objc_msgSend as *const c_void);
        let range: unsafe extern "C" fn(Id, Sel) -> NsRange =
            std::mem::transmute(objc_msgSend as *const c_void);
        let count = if results.is_null() {
            0
        } else {
            msg_usize(results, sel("count"))
        };
        (0..count)
            .map(|i| at(results, sel("objectAtIndex:"), i))
            .filter(|result| msg_usize(*result, sel("resultType")) as u64 == SPELLING)
            .map(|result| range(result, sel("range")))
            .map(|r| r.location..r.location + r.length)
            .collect()
    });
    let _ = send.send(found);
}

struct System {
    /// Keeps the ignored words of this program apart from those of others.
    tag: isize,
}

pub(super) fn system() -> Option<Box<dyn Checker>> {
    // SAFETY: the class has these methods since macOS 10.0.
    let tag = on_main(|| unsafe {
        let tag = msg_usize(cls("NSSpellChecker"), sel("uniqueSpellDocumentTag"));
        (!shared().is_null()).then_some(tag as isize)
    });
    Some(Box::new(System { tag: tag?? }))
}

/// # Safety
/// Call it where AppKit may be called, inside an autorelease pool.
unsafe fn shared() -> Id {
    // SAFETY: as the caller promises.
    unsafe { msg_id(cls("NSSpellChecker"), sel("sharedSpellChecker")) }
}

impl Checker for System {
    fn misspelled(&mut self, text: &str) -> Vec<Range<usize>> {
        let tag = self.tag;
        // A zero ends the string that is handed over, so it is a space there.
        let own = text.replace('\0', " ");
        let (send, receive) = mpsc::channel();
        on_main(move || {
            let block = Checked {
                isa: std::ptr::addr_of!(_NSConcreteStackBlock).cast(),
                flags: 0,
                reserved: 0,
                invoke: checked,
                descriptor: &DESCRIPTOR,
                send: Box::into_raw(Box::new(send)),
            };
            let length = own.encode_utf16().count();
            // SAFETY: the types are those of the method. AppKit copies the block, which is plain
            // memory, before the call ends.
            unsafe {
                let request: unsafe extern "C" fn(
                    Id,
                    Sel,
                    Id,
                    NsRange,
                    u64,
                    Id,
                    isize,
                    *const Checked,
                ) -> isize = std::mem::transmute(objc_msgSend as *const c_void);
                request(
                    shared(),
                    sel(
                        "requestCheckingOfString:range:types:options:inSpellDocumentWithTag:completionHandler:",
                    ),
                    nsstring(&own),
                    NsRange {
                        location: 0,
                        length,
                    },
                    ORTHOGRAPHY | SPELLING,
                    std::ptr::null_mut(),
                    tag,
                    &block,
                );
            }
        });
        let found = receive.recv().unwrap_or_default();
        found
            .into_iter()
            .filter_map(|units| utf16_to_utf8(text, units))
            .collect()
    }

    fn suggestions(&mut self, text: &str, word: Range<usize>) -> Vec<String> {
        let tag = self.tag;
        let own = text.replace('\0', " ");
        let Some(units) = utf8_to_utf16(text, word) else {
            return Vec::new();
        };
        let found = on_main(move || {
            let range = NsRange {
                location: units.start,
                length: units.len(),
            };
            let all = NsRange {
                location: 0,
                length: own.encode_utf16().count(),
            };
            // SAFETY: the types are those of the methods, and the objects live in the pool.
            unsafe {
                let checker = shared();
                let words = nsstring(&own);
                let check: unsafe extern "C" fn(
                    Id,
                    Sel,
                    Id,
                    NsRange,
                    u64,
                    Id,
                    isize,
                    *mut Id,
                    *mut isize,
                ) -> Id = std::mem::transmute(objc_msgSend as *const c_void);
                let mut languages: Id = std::ptr::null_mut();
                check(
                    checker,
                    sel(
                        "checkString:range:types:options:inSpellDocumentWithTag:orthography:wordCount:",
                    ),
                    words,
                    all,
                    ORTHOGRAPHY,
                    std::ptr::null_mut(),
                    tag,
                    &mut languages,
                    std::ptr::null_mut(),
                );
                let language: unsafe extern "C" fn(Id, Sel, NsRange, Id, Id) -> Id =
                    std::mem::transmute(objc_msgSend as *const c_void);
                let language = language(
                    checker,
                    sel("languageForWordRange:inString:orthography:"),
                    range,
                    words,
                    languages,
                );
                let guess: unsafe extern "C" fn(Id, Sel, NsRange, Id, Id, isize) -> Id =
                    std::mem::transmute(objc_msgSend as *const c_void);
                let guesses = guess(
                    checker,
                    sel("guessesForWordRange:inString:language:inSpellDocumentWithTag:"),
                    range,
                    words,
                    language,
                    tag,
                );
                if guesses.is_null() {
                    return Vec::new();
                }
                let at: unsafe extern "C" fn(Id, Sel, usize) -> Id =
                    std::mem::transmute(objc_msgSend as *const c_void);
                (0..msg_usize(guesses, sel("count")))
                    .map(|i| string(at(guesses, sel("objectAtIndex:"), i)))
                    .collect()
            }
        });
        found.unwrap_or_default()
    }

    fn learn(&mut self, word: &str) {
        let word = word.to_owned();
        // SAFETY: takes one string.
        on_main(move || unsafe {
            let learn: unsafe extern "C" fn(Id, Sel, Id) =
                std::mem::transmute(objc_msgSend as *const c_void);
            learn(shared(), sel("learnWord:"), nsstring(&word));
        });
    }

    fn ignore(&mut self, word: &str) {
        let (word, tag) = (word.to_owned(), self.tag);
        // SAFETY: takes a string and the number of the document.
        on_main(move || unsafe {
            let ignore: unsafe extern "C" fn(Id, Sel, Id, isize) =
                std::mem::transmute(objc_msgSend as *const c_void);
            ignore(
                shared(),
                sel("ignoreWord:inSpellDocumentWithTag:"),
                nsstring(&word),
                tag,
            );
        });
    }
}
