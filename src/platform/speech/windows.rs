//! SAPI, the voices of every Windows since 7, on a thread of its own that sleeps until the voice or
//! the speaker has something for it. The voices a person adds in the settings of Windows are in a
//! second list ("OneCore"), which SAPI speaks as well.

// SAFETY, for each `unsafe` block here without a reason of its own: a Win32 function is called with
// the signature of its header, with live handles and variables. An interface is live until its `Com`
// is dropped, and each slot number and signature is that of the interface in `sapi.h`. Texts end
// with a zero.

use super::{Engine, Part, Reports, Voice};
use crate::input::utf16_to_utf8;
use crate::platform::pictures::com::{Com, Guid, Hresult, Scope, create};
use crate::platform::win32::wide;
use std::ffi::c_void;
use std::ptr::{null, null_mut};
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, Sender, TryRecvError};

const CLSID_VOICE: Guid = Guid(
    0x9674_9377,
    0x3391,
    0x11d2,
    [0x9e, 0xe3, 0x00, 0xc0, 0x4f, 0x79, 0x73, 0x96],
);
const IID_VOICE: Guid = Guid(
    0x6c44_df74,
    0x72b9,
    0x4992,
    [0xa1, 0xec, 0xef, 0x99, 0x6e, 0x04, 0x22, 0xd4],
);
const CLSID_CATEGORY: Guid = Guid(
    0xa910_187f,
    0x0c7a,
    0x45ac,
    [0x92, 0xcc, 0x59, 0xed, 0xaf, 0xb7, 0x7b, 0x53],
);
const IID_CATEGORY: Guid = Guid(
    0x2d3d_3845,
    0x39af,
    0x4850,
    [0xbb, 0xf9, 0x40, 0xb4, 0x97, 0x80, 0x01, 0x1d],
);
const CLSID_STREAM: Guid = Guid(
    0x715d_9c59,
    0x4442,
    0x11d2,
    [0x96, 0x05, 0x00, 0xc0, 0x4f, 0x8e, 0xe6, 0x28],
);
const IID_STREAM: Guid = Guid(
    0x12e3_cca9,
    0x7518,
    0x44c5,
    [0xa5, 0xe7, 0xba, 0x5a, 0x79, 0xcb, 0x92, 0x9e],
);
/// `SPDFID_WaveFormatEx`.
const WAVE: Guid = Guid(
    0xc31a_dbae,
    0x527f,
    0x4ff5,
    [0xa2, 0x30, 0xf6, 0x2b, 0xb6, 0x1f, 0xf7, 0x0c],
);
/// Those of the settings first: they are newer and cover more languages.
const LISTS: [&str; 2] = [
    "HKEY_LOCAL_MACHINE\\SOFTWARE\\Microsoft\\Speech_OneCore\\Voices",
    "HKEY_LOCAL_MACHINE\\SOFTWARE\\Microsoft\\Speech\\Voices",
];

/// `SPF_ASYNC`, `SPF_PURGEBEFORESPEAK` and `SPF_IS_NOT_XML`: a text could name a sound to play.
const ASYNC: u32 = 1;
const PURGE: u32 = 2;
const PLAIN: u32 = 16;
/// `SPEI_START_INPUT_STREAM`, `SPEI_END_INPUT_STREAM` and `SPEI_WORD_BOUNDARY`.
const START: u16 = 1;
const END: u16 = 2;
const WORD: u16 = 5;
/// `SPFEI` of these three, with the two bits it always sets.
const INTEREST: u64 = 1 << START | 1 << END | 1 << WORD | 1 << 30 | 1 << 33;
const S_OK: Hresult = 0;
const INFINITE: u32 = u32::MAX;

type Handle = *mut c_void;
type This = *mut c_void;

#[link(name = "kernel32")]
unsafe extern "system" {
    fn CreateEventW(attrs: *const c_void, manual: i32, initial: i32, name: *const u16) -> Handle;
    fn SetEvent(event: Handle) -> i32;
    fn CloseHandle(handle: Handle) -> i32;
    fn WaitForMultipleObjects(count: u32, handles: *const Handle, all: i32, millis: u32) -> u32;
    fn LCIDToLocaleName(id: u32, name: *mut u16, length: i32, flags: u32) -> i32;
}
#[link(name = "ole32")]
unsafe extern "system" {
    fn CoTaskMemFree(memory: *mut c_void);
    fn CreateStreamOnHGlobal(memory: *mut c_void, delete: i32, out: *mut *mut c_void) -> Hresult;
}

/// `SPEVENT`.
#[repr(C)]
struct Notice {
    kind: u16,
    _parameter: u16,
    stream: u32,
    _offset: u64,
    w: usize,
    l: isize,
}

/// The beginning of `SPVOICESTATUS`, with room for the rest.
#[repr(C)]
#[derive(Default)]
struct Status {
    _current: u32,
    _last: u32,
    result: Hresult,
    _rest: [u32; 16],
}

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

/// An event that wakes the thread for the orders of the speaker.
struct Wake(Handle);
// SAFETY: an event may be set, waited for and closed from any thread.
unsafe impl Send for Wake {}
// SAFETY: as above.
unsafe impl Sync for Wake {}
impl Drop for Wake {
    fn drop(&mut self) {
        unsafe { CloseHandle(self.0) };
    }
}

/// What went wrong. The number is for a person who asks for help with it.
fn fault(what: &str, answer: Hresult) -> String {
    // `SPERR_NOT_FOUND`, seen on a computer without any device for sound.
    if answer as u32 == 0x8004_503a {
        return "This computer has no loudspeaker or headphones.".into();
    }
    format!("{what} (0x{:08X}).", answer as u32)
}

/// Calls a method that gives a string, which is freed.
fn string(ask: impl FnOnce(*mut *mut u16) -> Hresult) -> Option<String> {
    let mut text = null_mut();
    let answer = ask(&raw mut text);
    if text.is_null() {
        return None;
    }
    // SAFETY: the string ends with a zero and is ours to free.
    let own = unsafe {
        let length = (0..).take_while(|at| *text.add(*at) != 0).count();
        let own = String::from_utf16_lossy(std::slice::from_raw_parts(text, length));
        CoTaskMemFree(text.cast());
        own
    };
    (answer >= 0).then_some(own)
}

/// `ISpDataKey::GetStringValue`. Without a name it is the value of the key itself.
fn value(key: &Com, name: Option<&str>) -> Option<String> {
    type Get = unsafe extern "system" fn(This, *const u16, *mut *mut u16) -> Hresult;
    let name = name.map(wide);
    let get: Get = unsafe { key.method(6) };
    let name = name.as_ref().map_or(null(), |n| n.as_ptr());
    string(|out| unsafe { get(key.0, name, out) })
}

/// `409;9` is `en-US`.
fn language(ids: &str) -> Option<String> {
    let id = u32::from_str_radix(ids.split(';').next()?.trim(), 16).ok()?;
    let mut buffer = [0_u16; 85];
    let length = unsafe { LCIDToLocaleName(id, buffer.as_mut_ptr(), buffer.len() as i32, 0) };
    let length = usize::try_from(length).ok()?.checked_sub(1)?;
    Some(String::from_utf16_lossy(buffer.get(..length)?)).filter(|l| !l.is_empty())
}

/// The voices of one list, each with the object SAPI knows it by.
fn list(name: &str) -> Vec<(Voice, Com)> {
    type SetId = unsafe extern "system" fn(This, *const u16, i32) -> Hresult;
    type Tokens = unsafe extern "system" fn(This, *const u16, *const u16, *mut This) -> Hresult;
    type Next = unsafe extern "system" fn(This, u32, *mut This, *mut u32) -> Hresult;
    type Id = unsafe extern "system" fn(This, *mut *mut u16) -> Hresult;
    type Open = unsafe extern "system" fn(This, *const u16, *mut This) -> Hresult;
    let mut found = Vec::new();
    unsafe {
        let Ok(category) = create(&CLSID_CATEGORY, &IID_CATEGORY) else {
            return found;
        };
        let set: SetId = category.method(15);
        if set(category.0, wide(name).as_ptr(), 0) < 0 {
            return found;
        }
        let tokens: Tokens = category.method(18);
        let Ok(tokens) = Com::new(|out| tokens(category.0, null(), null(), out)) else {
            return found;
        };
        let next: Next = tokens.method(3);
        // At the end the answer is `S_FALSE`, and nothing is written.
        while let Ok(token) = Com::new(|out| next(tokens.0, 1, out, null_mut())) {
            let id: Id = token.method(16);
            let Some(id) = string(|out| id(token.0, out)) else {
                continue;
            };
            let open: Open = token.method(9);
            let key = wide("Attributes");
            let attributes = Com::new(|out| open(token.0, key.as_ptr(), out)).ok();
            let of = |name| attributes.as_ref().and_then(|a| value(a, Some(name)));
            let voice = Voice {
                name: of("Name")
                    .or_else(|| value(&token, None))
                    .unwrap_or_else(|| id.clone()),
                language: of("Language")
                    .and_then(|l| language(&l))
                    .unwrap_or_default(),
                id,
            };
            found.push((voice, token));
        }
    }
    found
}

/// Both lists. "Microsoft Zira Desktop" of the old one is "Microsoft Zira" of the new one.
fn voices() -> Vec<(Voice, Com)> {
    let mut found: Vec<(Voice, Com)> = Vec::new();
    for name in LISTS {
        for (voice, token) in list(name) {
            let plain = voice.name.trim_end_matches(" Desktop");
            if !found.iter().any(|(v, _)| v.name == plain) {
                found.push((voice, token));
            }
        }
    }
    found
}

/// `ISpVoice` and what it is saying.
struct Talker {
    voice: Com,
    tokens: Vec<(Voice, Com)>,
    /// The voice that was set last.
    set: Option<String>,
    now: Option<Now>,
    reports: Reports,
}
struct Now {
    stream: u32,
    part: u64,
    text: String,
}

impl Talker {
    fn speak(&self, text: *const u16, flags: u32, stream: *mut u32) -> Hresult {
        type Speak = unsafe extern "system" fn(This, *const u16, u32, *mut u32) -> Hresult;
        unsafe {
            let speak: Speak = self.voice.method(20);
            speak(self.voice.0, text, flags, stream)
        }
    }

    fn say(&mut self, part: Part) {
        type SetVoice = unsafe extern "system" fn(This, This) -> Hresult;
        type SetRate = unsafe extern "system" fn(This, i32) -> Hresult;
        if self.set != part.voice {
            let token = self
                .tokens
                .iter()
                .find(|(v, _)| Some(&v.id) == part.voice.as_ref());
            let answer = unsafe {
                let set: SetVoice = self.voice.method(18);
                // Nothing stands for the voice the person chose.
                set(self.voice.0, token.map_or(null_mut(), |(_, token)| token.0))
            };
            if answer < 0 {
                let why = format!("Windows cannot use this voice (0x{:08X}).", answer as u32);
                return self.reports.failed(part.number, why);
            }
            self.set = part.voice;
        }
        let words = wide(&part.text);
        let mut stream = 0;
        let answer = unsafe {
            let rate: SetRate = self.voice.method(28);
            rate(self.voice.0, system_rate(part.rate));
            self.speak(words.as_ptr(), ASYNC | PLAIN, &mut stream)
        };
        if answer < 0 {
            let why = fault("Windows cannot speak", answer);
            return self.reports.failed(part.number, why);
        }
        self.now = Some(Now {
            stream,
            part: part.number,
            text: part.text,
        });
    }

    fn stop(&mut self) {
        self.now = None;
        self.speak(null(), ASYNC | PURGE, null_mut());
    }

    /// Passes on what the voice has told since the last time.
    fn listen(&mut self) {
        type Events = unsafe extern "system" fn(This, u32, *mut Notice, *mut u32) -> Hresult;
        type GetStatus = unsafe extern "system" fn(This, *mut Status, *mut *mut u16) -> Hresult;
        loop {
            let mut notice = Notice {
                kind: 0,
                _parameter: 0,
                stream: 0,
                _offset: 0,
                w: 0,
                l: 0,
            };
            let answer = unsafe {
                let events: Events = self.voice.method(11);
                events(self.voice.0, 1, &mut notice, null_mut())
            };
            if answer != S_OK {
                return;
            }
            let Some(now) = self.now.as_ref().filter(|n| n.stream == notice.stream) else {
                continue;
            };
            match notice.kind {
                START => self.reports.started(now.part),
                WORD => {
                    let start = usize::try_from(notice.l).unwrap_or(usize::MAX);
                    let units = start..start.saturating_add(notice.w);
                    if let Some(range) = utf16_to_utf8(&now.text, units) {
                        self.reports.reached(now.part, range);
                    }
                }
                END => {
                    let part = now.part;
                    let mut status = Status::default();
                    unsafe {
                        let get: GetStatus = self.voice.method(22);
                        get(self.voice.0, &mut status, null_mut());
                    }
                    self.now = None;
                    if status.result < 0 {
                        let why = fault("Windows stopped speaking", status.result);
                        self.reports.failed(part, why);
                    } else {
                        self.reports.finished(part);
                    }
                }
                _ => {}
            }
        }
    }
}

/// Lets the voice speak into memory.
fn into_memory(voice: &Com) -> Result<(), Hresult> {
    type Base = unsafe extern "system" fn(This, This, *const Guid, *const WaveFormat) -> Hresult;
    type SetOutput = unsafe extern "system" fn(This, This, i32) -> Hresult;
    let format = WaveFormat {
        tag: 1,
        channels: 1,
        samples_per_sec: 22_050,
        avg_bytes_per_sec: 44_100,
        block_align: 2,
        bits_per_sample: 16,
        extra_size: 0,
    };
    unsafe {
        let memory = Com::new(|out| CreateStreamOnHGlobal(null_mut(), 1, out)).map_err(|_| -1)?;
        let stream = create(&CLSID_STREAM, &IID_STREAM).map_err(|_| -1)?;
        let base: Base = stream.method(15);
        let output: SetOutput = voice.method(13);
        match base(stream.0, memory.0, &WAVE, &format) {
            S_OK => match output(voice.0, stream.0, 1) {
                0.. => Ok(()),
                fault => Err(fault),
            },
            fault => Err(fault),
        }
    }
}

/// -10 to 10, where the ends are a third and three times as fast.
fn system_rate(speed: f32) -> i32 {
    (speed.ln() / 3_f32.ln() * 10.).clamp(-10., 10.).round() as i32
}

enum Order {
    Say(Part),
    Stop,
}

fn run(orders: &Receiver<Order>, wake: &Wake, reports: Reports, unheard: bool) {
    type Plain = unsafe extern "system" fn(This) -> Hresult;
    type Interest = unsafe extern "system" fn(This, u64, u64) -> Hresult;
    type Waiter = unsafe extern "system" fn(This) -> Handle;
    let _com = Scope::enter();
    let tokens = voices();
    let voice = match unsafe { create(&CLSID_VOICE, &IID_VOICE) } {
        Ok(voice) => voice,
        Err(_) => return reports.found(Err("Windows has no speech on this computer.".into())),
    };
    if unheard {
        if let Err(answer) = into_memory(&voice) {
            return reports.found(Err(fault("Windows cannot speak into memory", answer)));
        }
    }
    let spoke = unsafe {
        let by_event: Plain = voice.method(7);
        by_event(voice.0);
        let interest: Interest = voice.method(10);
        interest(voice.0, INTEREST, INTEREST);
        let waiter: Waiter = voice.method(9);
        waiter(voice.0)
    };
    reports.found(Ok(tokens.iter().map(|(v, _)| v.clone()).collect()));
    let mut talker = Talker {
        voice,
        tokens,
        set: None,
        now: None,
        reports,
    };
    let handles = [wake.0, spoke];
    loop {
        loop {
            match orders.try_recv() {
                Ok(Order::Say(part)) => talker.say(part),
                Ok(Order::Stop) => talker.stop(),
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => return talker.stop(),
            }
        }
        // SAFETY: both events live as long as this function.
        unsafe { WaitForMultipleObjects(2, handles.as_ptr(), 0, INFINITE) };
        talker.listen();
    }
}

pub(super) struct Sapi {
    /// Gone when the thread shall end.
    orders: Option<Sender<Order>>,
    wake: Arc<Wake>,
}

impl Sapi {
    pub(super) fn new(reports: Reports, unheard: bool) -> Self {
        let (orders, receiver) = mpsc::channel();
        // SAFETY: an event without a name that resets itself.
        let wake = Arc::new(Wake(unsafe { CreateEventW(null(), 0, 0, null()) }));
        let theirs = wake.clone();
        std::thread::spawn(move || run(&receiver, &theirs, reports, unheard));
        Self {
            orders: Some(orders),
            wake,
        }
    }
    fn order(&self, order: Order) {
        if let Some(orders) = &self.orders {
            let _ = orders.send(order);
        }
        unsafe { SetEvent(self.wake.0) };
    }
}

impl Engine for Sapi {
    fn say(&mut self, part: Part) {
        self.order(Order::Say(part));
    }
    fn stop(&mut self) {
        self.order(Order::Stop);
    }
    fn tells_words(&self) -> bool {
        true
    }
}

impl Drop for Sapi {
    fn drop(&mut self) {
        self.orders = None;
        unsafe { SetEvent(self.wake.0) };
    }
}

#[cfg(test)]
mod tests {
    use super::{language, system_rate};

    #[test]
    fn the_usual_speed_is_zero_and_the_ends_are_the_ends() {
        assert_eq!(
            [1., 3., 1. / 3., 9., 0.01].map(system_rate),
            [0, 10, -10, 10, -10]
        );
        assert_eq!(language("409;9").as_deref(), Some("en-US"));
        assert_eq!(language("no"), None);
    }
}
