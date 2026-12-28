//! Speech Dispatcher, the voice of Linux desktops, through its library when that is installed. The
//! library starts the service when it does not run yet. It tells when a sentence begins and ends,
//! but not which word it is at.
use super::{Engine, Part, Reports, Voice};
use crate::platform::synth::dl::dynamic_api;
use std::collections::HashSet;
use std::ffi::{CStr, CString, c_char, c_int, c_void};
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::Duration;

type Heard = extern "C" fn(usize, usize, c_int);

/// The public beginning of `SPDConnection`.
#[repr(C)]
struct Connection {
    begin: Option<Heard>,
    end: Option<Heard>,
    cancel: Option<Heard>,
}
#[repr(C)]
struct SpdVoice {
    name: *const c_char,
    language: *const c_char,
    variant: *const c_char,
}

dynamic_api! {
    struct Api in [c"libspeechd.so.2"] {
        spd_open2: fn(*const c_char, *const c_char, *const c_char, c_int, *const c_void, c_int, *mut *mut c_char) -> *mut Connection;
        spd_close: fn(*mut Connection);
        spd_set_notification_on: fn(*mut Connection, c_int) -> c_int;
        spd_list_synthesis_voices: fn(*mut Connection) -> *mut *mut SpdVoice;
        free_spd_voices: fn(*mut *mut SpdVoice);
        spd_set_synthesis_voice: fn(*mut Connection, *const c_char) -> c_int;
        spd_set_voice_rate: fn(*mut Connection, c_int) -> c_int;
        spd_say: fn(*mut Connection, c_int, *const c_char) -> c_int;
        spd_cancel: fn(*mut Connection) -> c_int;
    }
}

/// `SPD_MODE_THREADED`, in which the library tells how it goes.
const THREADED: c_int = 1;
/// `SPD_BEGIN | SPD_END | SPD_CANCEL`.
const NOTICES: c_int = 1 | 2 | 8;
/// `SPD_TEXT`: a screen reader speaks first.
const TEXT: c_int = 3;
/// `SPD_EVENT_BEGIN`, `SPD_EVENT_END`.
const BEGIN: c_int = 0;
const END: c_int = 1;

enum Order {
    Say(Part),
    Stop,
    /// The service says something about a message.
    Heard {
        message: usize,
        kind: c_int,
    },
    /// Close, and tell when it is quiet.
    Quit(Sender<()>),
}

/// The threads of all speakers. The library hands its notices to a function without any word of
/// whose they are, but the service never gives a number to two messages.
static THREADS: Mutex<Vec<(u64, Sender<Order>)>> = Mutex::new(Vec::new());

fn threads() -> MutexGuard<'static, Vec<(u64, Sender<Order>)>> {
    THREADS.lock().unwrap_or_else(PoisonError::into_inner)
}

extern "C" fn heard(message: usize, _: usize, kind: c_int) {
    for (_, thread) in threads().iter() {
        let _ = thread.send(Order::Heard { message, kind });
    }
}

/// An open connection, used by the thread that opened it.
struct Service {
    api: Api,
    connection: *mut Connection,
    /// The voice that was set, as setting it again costs time. The service has no way back to its
    /// usual voice but a new connection.
    voice: Option<String>,
}

impl Service {
    fn open() -> Result<Self, String> {
        let api = Api::load().map_err(|_| {
            "Install Speech Dispatcher and one of its voices to hear text read aloud.".to_owned()
        })?;
        let connection = Self::connect(&api)?;
        Ok(Self {
            api,
            connection,
            voice: None,
        })
    }
    fn connect(api: &Api) -> Result<*mut Connection, String> {
        let mut error = null_mut();
        // SAFETY: names that end with a zero, the usual address, and a place for an error, whose
        // text is left to the library. The callbacks are set before any notice is asked for.
        unsafe {
            let name = c"rusty-gui".as_ptr();
            let made = (api.spd_open2)(name, null(), null(), THREADED, null(), 1, &mut error);
            if made.is_null() {
                let why = text(error).unwrap_or_default();
                return Err(format!("Speech Dispatcher does not answer. {why}"));
            }
            (*made).begin = Some(heard);
            (*made).end = Some(heard);
            (*made).cancel = Some(heard);
            (api.spd_set_notification_on)(made, NOTICES);
            Ok(made)
        }
    }
    fn reopen(&mut self) -> Result<(), String> {
        let made = Self::connect(&self.api)?;
        // SAFETY: the old connection is live and is not used again.
        unsafe { (self.api.spd_close)(std::mem::replace(&mut self.connection, made)) };
        self.voice = None;
        Ok(())
    }
    fn voices(&self) -> Vec<Voice> {
        // SAFETY: a list that ends with null, of voices whose strings end with a zero, or null.
        unsafe {
            let list = (self.api.spd_list_synthesis_voices)(self.connection);
            if list.is_null() {
                return Vec::new();
            }
            let all = (0..).map(|i| *list.add(i)).take_while(|v| !v.is_null());
            let voices = all.filter_map(|v| {
                let name = text((*v).name)?;
                Some(Voice {
                    id: name.clone(),
                    name,
                    language: text((*v).language).unwrap_or_default(),
                })
            });
            let mut voices: Vec<Voice> = voices.collect();
            (self.api.free_spd_voices)(list);
            without_variants(&mut voices);
            voices
        }
    }
    /// The number of the message.
    fn say(&mut self, part: &Part) -> Result<usize, String> {
        let gone = || "Speech Dispatcher does not take the text.".to_owned();
        if part.voice.is_none() && self.voice.is_some() {
            self.reopen()?;
        }
        let words = CString::new(part.text.as_str()).map_err(|_| gone())?;
        for again in [true, false] {
            // SAFETY: a live connection, and strings that end with a zero.
            let message = unsafe {
                if let Some(voice) = part
                    .voice
                    .as_ref()
                    .filter(|v| self.voice.as_ref() != Some(v))
                {
                    let name = CString::new(voice.as_str()).map_err(|_| gone())?;
                    (self.api.spd_set_synthesis_voice)(self.connection, name.as_ptr());
                    self.voice = Some(voice.clone());
                }
                (self.api.spd_set_voice_rate)(self.connection, system_rate(part.rate));
                (self.api.spd_say)(self.connection, TEXT, words.as_ptr())
            };
            if let Ok(message) = usize::try_from(message) {
                return Ok(message);
            }
            // The service ends by itself when nobody spoke for a while.
            if again {
                self.reopen()?;
            }
        }
        Err(gone())
    }
}

impl Drop for Service {
    fn drop(&mut self) {
        // SAFETY: a live connection that is not used again.
        unsafe { (self.api.spd_close)(self.connection) };
    }
}

fn text(at: *const c_char) -> Option<String> {
    // SAFETY: the library hands out strings that end with a zero, or null.
    (!at.is_null()).then(|| unsafe { CStr::from_ptr(at) }.to_string_lossy().into_owned())
}

/// eSpeak lists every voice again with each of a hundred ways to alter it, as "German+Alicia". Nobody
/// finds a voice among those.
fn without_variants(voices: &mut Vec<Voice>) {
    let names: HashSet<String> = voices.iter().map(|v| v.name.clone()).collect();
    voices.retain(|v| {
        !v.name
            .split_once('+')
            .is_some_and(|(of, _)| names.contains(of))
    });
}

/// -100 to 100, where the usual voices are between two fifths and two and a half times as fast.
fn system_rate(speed: f32) -> c_int {
    (speed.ln() / 2.5_f32.ln() * 100.)
        .clamp(-100., 100.)
        .round() as c_int
}

fn run(orders: &Receiver<Order>, reports: &Reports) {
    let mut service = match Service::open() {
        Ok(service) => service,
        Err(why) => return reports.found(Err(why)),
    };
    reports.found(Ok(service.voices()));
    // The message and the part it says.
    let mut now: Option<(usize, u64)> = None;
    while let Ok(order) = orders.recv() {
        match order {
            Order::Say(part) => match service.say(&part) {
                Ok(message) => now = Some((message, part.number)),
                Err(why) => reports.failed(part.number, why),
            },
            Order::Stop => {
                now = None;
                // SAFETY: a live connection.
                unsafe { (service.api.spd_cancel)(service.connection) };
            }
            Order::Heard { message, kind } => {
                let Some((_, part)) = now.filter(|(ours, _)| *ours == message) else {
                    continue;
                };
                match kind {
                    BEGIN => reports.started(part),
                    END => reports.finished(part),
                    _ => reports.stopped(part),
                }
            }
            Order::Quit(quiet) => {
                drop(service);
                let _ = quiet.send(());
                return;
            }
        }
    }
}

pub(super) struct Dispatcher {
    number: u64,
    orders: Sender<Order>,
}

impl Dispatcher {
    pub(super) fn new(reports: Reports) -> Self {
        static NUMBER: AtomicU64 = AtomicU64::new(0);
        let number = NUMBER.fetch_add(1, Ordering::Relaxed);
        let (orders, receiver) = mpsc::channel();
        threads().push((number, orders.clone()));
        std::thread::spawn(move || run(&receiver, &reports));
        Self { number, orders }
    }
}

impl Engine for Dispatcher {
    fn say(&mut self, part: Part) {
        let _ = self.orders.send(Order::Say(part));
    }
    fn stop(&mut self) {
        let _ = self.orders.send(Order::Stop);
    }
    fn tells_words(&self) -> bool {
        false
    }
}

impl Drop for Dispatcher {
    /// The service would finish its sentence after the program has ended, so this waits a moment
    /// for the word to reach it.
    fn drop(&mut self) {
        threads().retain(|(number, _)| *number != self.number);
        let (quiet, done) = mpsc::channel();
        self.stop();
        if self.orders.send(Order::Quit(quiet)).is_ok() {
            let _ = done.recv_timeout(Duration::from_millis(300));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Voice, system_rate, without_variants};

    #[test]
    fn a_list_has_the_voices_and_not_their_hundred_variants() {
        let voice = |name: &str| Voice {
            id: name.into(),
            name: name.into(),
            language: "de".into(),
        };
        let mut voices: Vec<_> = ["German", "German+Alicia", "Piper+", "German+Boris"]
            .into_iter()
            .map(voice)
            .collect();
        without_variants(&mut voices);
        let names: Vec<_> = voices.iter().map(|v| v.name.as_str()).collect();
        assert_eq!(names, ["German", "Piper+"]);
    }

    #[test]
    fn the_usual_speed_is_zero_and_the_ends_are_the_ends() {
        assert_eq!(
            [1., 2.5, 0.4, 9., 0.01].map(system_rate),
            [0, 100, -100, 100, -100]
        );
    }
}
