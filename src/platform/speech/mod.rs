//! Reads text aloud with the voices of the system, for a "Read aloud" button.
//!
//! [`Speaker::new`] returns at once and looks for voices elsewhere, since that can take a second.
//! [`SpeechEvent`]s say how it goes and wake the window through a
//! [`window_sink`](super::events::window_sink), so nothing asks again and again:
//!
//! ```no_run
//! use rusty_gui::platform::{WindowHandle, events::{ServiceEvent, window_sink}, speech::{Speaker, SpeechEvent, spoken_text}};
//!
//! let handle = WindowHandle::new();
//! let speaker = Speaker::new(window_sink(&handle));
//! let words = spoken_text("**Low tide** is at noon. See [the table](https://example.com).");
//! let speech = speaker.speak(&words, None, 1.);
//! # let event = rusty_gui::Event::Wake;
//! // In `handle_event` of a widget:
//! match SpeechEvent::from_event(&event) {
//!     Some(SpeechEvent::Range { speech: s, range }) if s == speech => println!("{}", &words[range]),
//!     Some(SpeechEvent::Finished { .. } | SpeechEvent::Stopped { .. }) => println!("quiet again"),
//!     _ => {}
//! }
//! speaker.stop();
//! ```
//!
//! | Platform | Voices | What [`SpeechEvent::Range`] names |
//! |---|---|---|
//! | macOS | `AVSpeechSynthesizer` | each word |
//! | Windows | SAPI, also the voices added in the settings of Windows | each word |
//! | Linux | Speech Dispatcher, when it is installed | each sentence |
//! | Elsewhere | none | |
//!
//! The voices are those of the computer. This module sends no text anywhere, but a person can
//! install a voice that does. On macOS events arrive while the program runs its windows.
//!
//! A long text is handed over sentence by sentence, so [`Speaker::stop`] acts at once.
//! [`Speaker::fake`] is for tests and makes no sound.

use super::events::{EventSink, ServiceEvent, json_parse, json_string};
use crate::ipc::json::JsonValue;
use std::collections::VecDeque;
use std::fmt;
use std::ops::Range;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};

mod fake;
#[cfg(all(
    unix,
    not(any(target_os = "macos", target_os = "ios", target_os = "android"))
))]
mod linux;
#[cfg(target_os = "macos")]
mod macos;
mod text;
#[cfg(windows)]
mod windows;

pub use fake::{FakeVoice, Said};
pub use text::spoken_text;

/// A voice of the system.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Voice {
    /// What [`Speaker::speak`] takes. It stays the same between starts, so it can be saved.
    pub id: String,
    /// The name for a list.
    pub name: String,
    /// The language as a tag such as `en-US`, empty when the system does not say.
    pub language: String,
}

/// Whether there is a voice.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Readiness {
    /// The system is still being asked. What is said meanwhile begins afterwards.
    Looking,
    /// There is at least one voice.
    Ready,
    /// There is none, and why.
    NoVoice(String),
}

/// What a [`Speaker`] reports. Every speech ends with exactly one of `Finished`, `Stopped` and
/// `Failed`, unless the speaker is dropped first.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SpeechEvent {
    /// Voices were found: [`Speaker::voices`] has them.
    Ready,
    /// This computer has no voice.
    NoVoice {
        /// Why, in English.
        reason: String,
    },
    /// The voice begins.
    Started {
        /// The number from [`Speaker::speak`].
        speech: u64,
    },
    /// The voice reached a word, or a sentence where the system does not tell the words.
    Range {
        /// The number from [`Speaker::speak`].
        speech: u64,
        /// The bytes of the given text, on boundaries of characters.
        range: Range<usize>,
    },
    /// The whole text was read.
    Finished {
        /// The number from [`Speaker::speak`].
        speech: u64,
    },
    /// [`Speaker::stop`], a newer speech or the system ended it.
    Stopped {
        /// The number from [`Speaker::speak`].
        speech: u64,
    },
    /// The voice could not go on.
    Failed {
        /// The number from [`Speaker::speak`].
        speech: u64,
        /// Why, in English.
        reason: String,
    },
}

impl ServiceEvent for SpeechEvent {
    const TAG: u64 = 0x5247_0005;

    fn encode(&self) -> String {
        let (kind, speech, more) = match self {
            Self::Ready => ("ready", None, vec![]),
            Self::NoVoice { reason } => ("none", None, vec![("reason", text_value(reason))]),
            Self::Started { speech } => ("started", Some(speech), vec![]),
            Self::Range { speech, range } => (
                "range",
                Some(speech),
                vec![
                    ("start", JsonValue::Number(range.start as f64)),
                    ("end", JsonValue::Number(range.end as f64)),
                ],
            ),
            Self::Finished { speech } => ("finished", Some(speech), vec![]),
            Self::Stopped { speech } => ("stopped", Some(speech), vec![]),
            Self::Failed { speech, reason } => {
                ("failed", Some(speech), vec![("reason", text_value(reason))])
            }
        };
        let mut fields = vec![("kind".to_owned(), text_value(kind))];
        fields.extend(speech.map(|s| ("speech".to_owned(), JsonValue::Number(*s as f64))));
        fields.extend(more.into_iter().map(|(name, v)| (name.to_owned(), v)));
        json_string(&JsonValue::Object(fields))
    }

    fn decode(data: &str) -> Option<Self> {
        let v = json_parse(data)?;
        let number = |name: &str| Some(v.get(name)?.as_f64()? as u64);
        let reason = || Some(v.get("reason")?.as_str()?.to_owned());
        let speech = || number("speech");
        Some(match v.get("kind")?.as_str()? {
            "ready" => Self::Ready,
            "none" => Self::NoVoice { reason: reason()? },
            "started" => Self::Started { speech: speech()? },
            "range" => Self::Range {
                speech: speech()?,
                range: number("start")? as usize..number("end")? as usize,
            },
            "finished" => Self::Finished { speech: speech()? },
            "stopped" => Self::Stopped { speech: speech()? },
            "failed" => Self::Failed {
                speech: speech()?,
                reason: reason()?,
            },
            _ => return None,
        })
    }
}

fn text_value(text: &str) -> JsonValue {
    JsonValue::String(text.to_owned())
}

/// One sentence for an [`Engine`].
struct Part {
    number: u64,
    text: String,
    /// An id from the list of the engine, or the voice the person chose in the system.
    voice: Option<String>,
    /// How many times as fast as usual. Above zero.
    rate: f32,
}

/// The voice of a system. It speaks one part at a time and is called under the lock of the
/// speaker, so every call returns at once and none of them reports by itself.
trait Engine: Send {
    fn say(&mut self, part: Part);
    /// Falls silent now. What it was saying may still be reported and is ignored then.
    fn stop(&mut self);
    /// Whether [`Reports::reached`] is called for every word.
    fn tells_words(&self) -> bool;
}

/// How an [`Engine`] answers, from any thread. Reports about a part that is over do nothing.
#[derive(Clone)]
struct Reports(Weak<Shared>);

#[cfg_attr(
    not(any(target_os = "macos", target_os = "linux", windows)),
    allow(dead_code)
)]
impl Reports {
    fn with(&self, act: impl FnOnce(&mut State)) {
        if let Some(shared) = self.0.upgrade() {
            shared.change(act);
        }
    }
    /// The voices, or why there are none. Called once.
    fn found(&self, voices: Result<Vec<Voice>, String>) {
        self.with(|s| s.found(voices));
    }
    fn started(&self, part: u64) {
        self.with(|s| s.started(part));
    }
    /// The voice reached these bytes of the part.
    fn reached(&self, part: u64, range: Range<usize>) {
        self.with(|s| s.reached(part, range));
    }
    fn finished(&self, part: u64) {
        self.with(|s| {
            // A part that is over in no time may be reported by its end alone.
            s.started(part);
            if s.is_current(part) {
                s.next_part();
            }
        });
    }
    /// Something else than the speaker ended it. Windows does not tell.
    #[cfg_attr(windows, allow(dead_code))]
    fn stopped(&self, part: u64) {
        self.with(|s| {
            if s.is_current(part) {
                s.end(|speech| SpeechEvent::Stopped { speech });
            }
        });
    }
    fn failed(&self, part: u64, reason: String) {
        self.with(|s| {
            if s.is_current(part) {
                s.end(|speech| SpeechEvent::Failed { speech, reason });
            }
        });
    }
}

/// A text on its way.
struct Speech {
    number: u64,
    text: String,
    voice: Option<String>,
    rate: f32,
    /// The sentences that are left.
    left: VecDeque<Range<usize>>,
    /// The sentence at the engine.
    now: Option<(u64, Range<usize>)>,
    started: bool,
}

struct State {
    readiness: Readiness,
    voices: Vec<Voice>,
    /// Gone once the speaker is dropped.
    engine: Option<Box<dyn Engine>>,
    speech: Option<Speech>,
    speeches: u64,
    parts: u64,
    events: VecDeque<SpeechEvent>,
    /// Somebody hands the events out, and takes along those that come meanwhile.
    delivering: bool,
    /// The last sentence that was named, where the system does not tell the words.
    named: Option<u64>,
}

impl State {
    fn is_current(&self, part: u64) -> bool {
        self.now().is_some_and(|(number, _)| *number == part)
    }
    fn now(&self) -> Option<&(u64, Range<usize>)> {
        self.speech.as_ref()?.now.as_ref()
    }
    /// Ends the speech, if there is one.
    fn end(&mut self, event: impl FnOnce(u64) -> SpeechEvent) {
        if let Some(speech) = self.speech.take() {
            self.events.push_back(event(speech.number));
        }
    }
    fn silence(&mut self) {
        let at_engine = self.now().is_some();
        self.end(|speech| SpeechEvent::Stopped { speech });
        if let Some(engine) = self.engine.as_mut().filter(|_| at_engine) {
            engine.stop();
        }
    }
    fn found(&mut self, voices: Result<Vec<Voice>, String>) {
        let voices = voices.and_then(|v| match v.is_empty() {
            true => Err("No voice is installed on this computer.".to_owned()),
            false => Ok(v),
        });
        match voices {
            Ok(voices) => {
                self.voices = voices;
                self.readiness = Readiness::Ready;
                self.events.push_back(SpeechEvent::Ready);
            }
            Err(reason) => {
                self.readiness = Readiness::NoVoice(reason.clone());
                self.events.push_back(SpeechEvent::NoVoice { reason });
            }
        }
        self.begin();
    }
    /// Begins with the speech that waits, unless voices are still being looked for.
    fn begin(&mut self) {
        match self.readiness.clone() {
            Readiness::Looking => {}
            Readiness::Ready => {
                let known = |id: &String| self.voices.iter().any(|v| v.id == *id);
                if let Some(speech) = &mut self.speech {
                    // A saved voice may have been removed since. Another one is better than none.
                    speech.voice = speech.voice.take().filter(known);
                    self.next_part();
                }
            }
            Readiness::NoVoice(reason) => {
                self.end(|speech| SpeechEvent::Failed { speech, reason });
            }
        }
    }
    fn next_part(&mut self) {
        let (Some(speech), Some(engine)) = (&mut self.speech, &mut self.engine) else {
            return;
        };
        let Some(range) = speech.left.pop_front() else {
            self.end(|speech| SpeechEvent::Finished { speech });
            return;
        };
        self.parts += 1;
        // Languages of C end a text at a zero.
        let text = speech.text[range.clone()].replace('\0', " ");
        speech.now = Some((self.parts, range));
        engine.say(Part {
            number: self.parts,
            text,
            voice: speech.voice.clone(),
            rate: speech.rate,
        });
    }
    fn started(&mut self, part: u64) {
        if !self.is_current(part) {
            return;
        }
        let words = self.engine.as_ref().is_some_and(|e| e.tells_words());
        let Some(speech) = &mut self.speech else {
            return;
        };
        let number = speech.number;
        if !std::mem::replace(&mut speech.started, true) {
            self.events
                .push_back(SpeechEvent::Started { speech: number });
        }
        // The end of a part says once more that it had begun.
        if words || self.named.replace(part) == Some(part) {
            return;
        }
        if let Some((_, range)) = speech.now.clone() {
            self.events.push_back(SpeechEvent::Range {
                speech: number,
                range,
            });
        }
    }
    fn reached(&mut self, part: u64, range: Range<usize>) {
        self.started(part);
        let Some(speech) = self.speech.as_ref() else {
            return;
        };
        let Some((_, whole)) = speech.now.as_ref().filter(|(number, _)| *number == part) else {
            return;
        };
        let range = whole.start + range.start..whole.start + range.end;
        let fits = range.end <= whole.end && !range.is_empty();
        if fits && speech.text.get(range.clone()).is_some() {
            self.events.push_back(SpeechEvent::Range {
                speech: speech.number,
                range,
            });
        }
    }
}

struct Shared {
    state: Mutex<State>,
    sink: EventSink<SpeechEvent>,
}

impl Shared {
    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }
    /// Changes the state, then hands out what happened: in order, and without the lock, so a sink
    /// may use the speaker.
    fn change<R>(&self, act: impl FnOnce(&mut State) -> R) -> R {
        let mut state = self.state();
        let result = act(&mut state);
        if state.delivering {
            return result;
        }
        state.delivering = true;
        while let Some(event) = state.events.pop_front() {
            drop(state);
            (self.sink)(event);
            state = self.state();
        }
        state.delivering = false;
        result
    }
}

/// Reads text aloud, one text at a time. Dropping it stops the voice.
pub struct Speaker {
    shared: Arc<Shared>,
}

impl Speaker {
    /// Looks for the voices of the system and returns at once. `sink` hears
    /// [`SpeechEvent::Ready`] or [`SpeechEvent::NoVoice`] when that is done.
    #[must_use]
    pub fn new(sink: EventSink<SpeechEvent>) -> Self {
        Self::system(sink, false)
    }

    /// The voice of the system as in [`Speaker::new`], but it speaks into memory and nobody hears
    /// it. It is there to test this library on macOS and Windows. Elsewhere there is no voice.
    #[doc(hidden)]
    #[must_use]
    pub fn unheard(sink: EventSink<SpeechEvent>) -> Self {
        Self::system(sink, true)
    }

    fn over(
        sink: EventSink<SpeechEvent>,
        engine: impl FnOnce(&Reports) -> Box<dyn Engine>,
    ) -> (Self, Reports) {
        let shared = Arc::new(Shared {
            state: Mutex::new(State {
                readiness: Readiness::Looking,
                voices: Vec::new(),
                engine: None,
                speech: None,
                speeches: 0,
                parts: 0,
                events: VecDeque::new(),
                delivering: false,
                named: None,
            }),
            sink,
        });
        let reports = Reports(Arc::downgrade(&shared));
        // The engine may answer before it is in its place, which waits for the lock.
        shared.change(|s| s.engine = Some(engine(&reports)));
        (Self { shared }, reports)
    }

    #[cfg(target_os = "macos")]
    fn system(sink: EventSink<SpeechEvent>, unheard: bool) -> Self {
        Self::over(sink, |r| Box::new(macos::Apple::new(r.clone(), unheard))).0
    }
    #[cfg(windows)]
    fn system(sink: EventSink<SpeechEvent>, unheard: bool) -> Self {
        Self::over(sink, |r| Box::new(windows::Sapi::new(r.clone(), unheard))).0
    }
    #[cfg(all(
        unix,
        not(any(target_os = "macos", target_os = "ios", target_os = "android"))
    ))]
    fn system(sink: EventSink<SpeechEvent>, unheard: bool) -> Self {
        if unheard {
            return Self::without_voice(sink);
        }
        Self::over(sink, |r| Box::new(linux::Dispatcher::new(r.clone()))).0
    }
    #[cfg(not(any(unix, windows)))]
    fn system(sink: EventSink<SpeechEvent>, _: bool) -> Self {
        Self::without_voice(sink)
    }
    #[cfg(any(target_os = "ios", target_os = "android"))]
    fn system(sink: EventSink<SpeechEvent>, _: bool) -> Self {
        Self::without_voice(sink)
    }
    #[cfg(not(any(target_os = "macos", windows)))]
    fn without_voice(sink: EventSink<SpeechEvent>) -> Self {
        struct Nobody;
        impl Engine for Nobody {
            fn say(&mut self, _: Part) {}
            fn stop(&mut self) {}
            fn tells_words(&self) -> bool {
                false
            }
        }
        let (speaker, reports) = Self::over(sink, |_| Box::new(Nobody));
        reports.found(Err("This platform has no voice for programs.".into()));
        speaker
    }

    /// Whether there is a voice. [`SpeechEvent::Ready`] and [`SpeechEvent::NoVoice`] tell when it
    /// is known.
    #[must_use]
    pub fn readiness(&self) -> Readiness {
        self.shared.state().readiness.clone()
    }

    /// The voices of the system in its order, empty while it is still being asked.
    #[must_use]
    pub fn voices(&self) -> Vec<Voice> {
        self.shared.state().voices.clone()
    }

    /// Reads `text` aloud instead of what is being read, and returns the number of this speech for
    /// its [`SpeechEvent`]s. Never waits.
    ///
    /// `voice` is a [`Voice::id`]. With `None`, or when that voice is gone, it is the voice the
    /// person chose in the system. `rate` is how many times as fast as usual: 1 is usual and 2
    /// twice as fast. Each system has a slowest and a fastest speed, about a half and three times.
    ///
    /// The text is read as it is. Give Markdown to [`spoken_text`] first.
    pub fn speak(&self, text: &str, voice: Option<&str>, rate: f32) -> u64 {
        self.shared.change(|s| {
            s.silence();
            s.speeches += 1;
            s.speech = Some(Speech {
                number: s.speeches,
                left: text::sentences(text).into(),
                text: text.to_owned(),
                voice: voice.map(str::to_owned),
                rate: if rate.is_finite() && rate > 0. {
                    rate
                } else {
                    1.
                },
                now: None,
                started: false,
            });
            s.begin();
            s.speeches
        })
    }

    /// Falls silent now. Without a speech it does nothing.
    pub fn stop(&self) {
        self.shared.change(State::silence);
    }

    /// The number of the speech that is being read or about to be.
    #[must_use]
    pub fn speaking(&self) -> Option<u64> {
        self.shared.state().speech.as_ref().map(|s| s.number)
    }
}

impl Drop for Speaker {
    fn drop(&mut self) {
        let engine = {
            let mut state = self.shared.state();
            state.speech = None;
            state.events.clear();
            state.engine.take()
        };
        // Its reports wait for the lock, and it may wait for them.
        if let Some(mut engine) = engine {
            engine.stop();
        }
    }
}

impl fmt::Debug for Speaker {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Speaker")
            .field("readiness", &self.readiness())
            .field("speaking", &self.speaking())
            .finish()
    }
}
