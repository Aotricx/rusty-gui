//! A voice that nobody hears, for tests.
use super::{Engine, Part, Reports, Speaker, SpeechEvent, Voice};
use crate::platform::events::EventSink;
use std::ops::Range;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

/// A sentence that a [`FakeVoice`] was given.
#[derive(Debug, Clone, PartialEq)]
pub struct Said {
    /// The sentence.
    pub text: String,
    /// The voice that was asked for, if it is one of the list.
    pub voice: Option<String>,
    /// How many times as fast as usual.
    pub rate: f32,
}

#[derive(Default)]
struct Memory {
    said: Vec<Said>,
    now: Option<u64>,
}

/// The other end of [`Speaker::fake`]. It says nothing by itself: a test tells it how far it is.
#[derive(Clone)]
pub struct FakeVoice {
    memory: Arc<Mutex<Memory>>,
    reports: Reports,
}

impl std::fmt::Debug for FakeVoice {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FakeVoice")
            .field("said", &self.said())
            .finish()
    }
}

impl FakeVoice {
    fn memory(&self) -> MutexGuard<'_, Memory> {
        self.memory.lock().unwrap_or_else(PoisonError::into_inner)
    }
    /// Every sentence so far, also one that was stopped.
    #[must_use]
    pub fn said(&self) -> Vec<Said> {
        self.memory().said.clone()
    }
    /// Whether a sentence is being said.
    #[must_use]
    pub fn is_speaking(&self) -> bool {
        self.memory().now.is_some()
    }
    /// Begins the sentence.
    pub fn begin(&self) {
        let now = self.memory().now;
        if let Some(part) = now {
            self.reports.started(part);
        }
    }
    /// Reaches a word, given as bytes of the sentence.
    pub fn reach(&self, word: Range<usize>) {
        let now = self.memory().now;
        if let Some(part) = now {
            self.reports.reached(part, word);
        }
    }
    /// Ends the sentence, and the next one follows.
    pub fn finish(&self) {
        let now = self.memory().now.take();
        if let Some(part) = now {
            self.reports.finished(part);
        }
    }
    /// Breaks off, as when the loudspeaker is gone.
    pub fn fail(&self, reason: &str) {
        let now = self.memory().now.take();
        if let Some(part) = now {
            self.reports.failed(part, reason.to_owned());
        }
    }
}

struct Silent(Arc<Mutex<Memory>>);

impl Engine for Silent {
    fn say(&mut self, part: Part) {
        let mut memory = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        memory.now = Some(part.number);
        memory.said.push(Said {
            text: part.text,
            voice: part.voice,
            rate: part.rate,
        });
    }
    fn stop(&mut self) {
        self.0.lock().unwrap_or_else(PoisonError::into_inner).now = None;
    }
    fn tells_words(&self) -> bool {
        true
    }
}

impl Drop for Silent {
    fn drop(&mut self) {
        self.stop();
    }
}

impl Speaker {
    /// A speaker for tests with these voices, and the voice that a test controls. Without voices it
    /// is a computer that has none. It makes no sound and needs no thread.
    #[must_use]
    pub fn fake(voices: Vec<Voice>, sink: EventSink<SpeechEvent>) -> (Self, FakeVoice) {
        let memory = Arc::new(Mutex::new(Memory::default()));
        let (speaker, reports) = Self::over(sink, |_| Box::new(Silent(memory.clone())));
        reports.found(Ok(voices));
        (speaker, FakeVoice { memory, reports })
    }
}
