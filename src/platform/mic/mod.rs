//! Microphone capture: a stream of 16-bit mono PCM chunks at a chosen sample rate, with a
//! level meter and an OS permission request. Built for dictation.
//!
//! [`Microphone::open`] starts capturing and delivers [`MicEvent`]s to a thread-safe sink
//! from a capture thread (or the OS audio callback thread). Every [`MicChunk`] holds exactly
//! `chunk_ms` of audio and the eased, speech-shaped [`Meter`] level at its end. Dropping the
//! microphone, or calling [`Microphone::stop`], releases the device. Nothing polls: each
//! backend blocks on, or is called back by, the audio system.
//!
//! | Platform | Backend | Permission |
//! |---|---|---|
//! | macOS | `AudioQueue` input (the queue converts to the requested rate) | `AVCaptureDevice` authorization (TCC) |
//! | Linux | PulseAudio simple API, else ALSA, both loaded at run time | none |
//! | Windows | WASAPI shared-mode capture, event driven, with automatic format conversion | the OS refuses with access denied |
//!
//! macOS only shows its permission prompt to an app bundle whose `Info.plist` has
//! `NSMicrophoneUsageDescription`; [`request_microphone_permission`] returns
//! [`MicError::Unsupported`] instead of letting the system terminate a process without it.

use std::fmt;
use std::sync::{Arc, Mutex};
use std::time::Duration;

#[cfg(all(unix, not(target_os = "macos")))]
mod alsa;
mod blocking;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(all(unix, not(target_os = "macos")))]
mod pulse;
#[cfg(windows)]
mod windows;

/// Whether the system lets this process record audio.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MicPermission {
    /// Recording is allowed.
    Granted,
    /// The person (or an administrator) refused it.
    Denied,
    /// The system has not asked yet; the first capture or request asks.
    NotDetermined,
    /// A policy such as parental controls forbids it.
    Restricted,
}

/// Why a microphone could not be opened or stopped delivering audio.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MicError {
    /// The system refused access to the microphone.
    Denied,
    /// There is no input device (or no sound server to ask).
    NotFound,
    /// Another program holds the device exclusively.
    Busy,
    /// This build or system has no way to capture audio.
    Unsupported(String),
    /// The [`MicConfig`] is out of range.
    InvalidConfig(String),
    /// The audio system reported an error.
    Failed(String),
}

impl fmt::Display for MicError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Denied => f.write_str("microphone access was denied"),
            Self::NotFound => f.write_str("no microphone was found"),
            Self::Busy => f.write_str("the microphone is in use by another program"),
            Self::Unsupported(why) => write!(f, "microphone capture is unsupported: {why}"),
            Self::InvalidConfig(why) => write!(f, "invalid microphone configuration: {why}"),
            Self::Failed(why) => write!(f, "microphone capture failed: {why}"),
        }
    }
}

impl std::error::Error for MicError {}

/// What to capture.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MicConfig {
    /// Samples per second, 8000 to 96000.
    pub sample_rate: u32,
    /// Length of each delivered chunk in milliseconds, 10 to 1000.
    pub chunk_ms: u32,
}

impl MicConfig {
    /// Checks the ranges documented on the fields.
    pub fn validate(&self) -> Result<(), MicError> {
        if !(8_000..=96_000).contains(&self.sample_rate) {
            return Err(MicError::InvalidConfig(format!(
                "sample rate {} is outside 8000..=96000",
                self.sample_rate
            )));
        }
        if !(10..=1_000).contains(&self.chunk_ms) {
            return Err(MicError::InvalidConfig(format!(
                "chunk length {} ms is outside 10..=1000",
                self.chunk_ms
            )));
        }
        Ok(())
    }

    /// Samples in one chunk.
    #[must_use]
    pub fn chunk_frames(&self) -> usize {
        (u64::from(self.sample_rate) * u64::from(self.chunk_ms) / 1000).max(1) as usize
    }
}

/// `chunk_ms` of mono audio and the meter level at its end.
#[derive(Debug, Clone, PartialEq)]
pub struct MicChunk {
    /// Signed 16-bit mono samples.
    pub samples: Vec<i16>,
    /// Eased level from 0 to 1 (see [`Meter`]).
    pub level: f32,
}

/// What a [`Microphone`] reports to its sink.
#[derive(Debug, Clone, PartialEq)]
pub enum MicEvent {
    /// The next chunk of audio.
    Chunk(MicChunk),
    /// Capture ended because the device failed or went away; no more events follow.
    Failed(MicError),
}

/// A thread-safe callback receiving microphone events. It runs on the capture thread, so
/// keep it quick (post to a window with a [`WindowHandle`](crate::platform::WindowHandle)).
pub type MicSink = Arc<dyn Fn(MicEvent) + Send + Sync>;

/// Level meter for a speech microphone: RMS reshaped so speech fills the bar, rising
/// instantly and falling by a quarter of the gap per chunk.
#[derive(Debug, Clone, Default)]
pub struct Meter {
    eased: f32,
}

impl Meter {
    /// A silent meter.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Root-mean-square of `samples`, normalised to 0..1 (0 for no samples).
    #[must_use]
    pub fn rms(samples: &[i16]) -> f32 {
        if samples.is_empty() {
            return 0.0;
        }
        let sum: f64 = samples
            .iter()
            .map(|&s| {
                let v = f64::from(s) / 32768.0;
                v * v
            })
            .sum();
        (sum / samples.len() as f64).sqrt() as f32
    }

    /// Maps an RMS (about 0 to 0.5 for speech) to 0..1 with a gentle curve.
    #[must_use]
    pub fn shape(rms: f32) -> f32 {
        (rms.max(0.0) * 3.2).powf(0.7).min(1.0)
    }

    /// Feeds one chunk and returns the eased level.
    pub fn push(&mut self, samples: &[i16]) -> f32 {
        let target = Self::shape(Self::rms(samples));
        self.eased = if target > self.eased {
            target
        } else {
            self.eased + (target - self.eased) * 0.25
        };
        self.eased
    }

    /// The level after the last chunk.
    #[must_use]
    pub fn level(&self) -> f32 {
        self.eased
    }
}

/// Receives raw PCM from a [`MicSource`], in any block size.
pub trait PcmSink: Send + Sync {
    /// Mono 16-bit samples, in capture order.
    fn pcm(&self, samples: &[i16]);
    /// The source died; no more audio follows.
    fn failed(&self, error: MicError);
}

/// Something that produces PCM at the configured rate: the system backends, or a fake.
pub trait MicSource: Send {
    /// Starts delivering to `sink` and returns once capture is running or has failed.
    fn start(&mut self, sink: Arc<dyn PcmSink>) -> Result<(), MicError>;
    /// Stops delivering and releases the device. Safe to call twice.
    fn stop(&mut self);
}

/// Regroups arbitrary PCM blocks into exact chunks and meters them.
struct Chunker {
    frames: usize,
    pending: Vec<i16>,
    meter: Meter,
}

impl Chunker {
    fn push(&mut self, samples: &[i16]) -> Vec<MicChunk> {
        self.pending.extend_from_slice(samples);
        let mut out = Vec::new();
        while self.pending.len() >= self.frames {
            let rest = self.pending.split_off(self.frames);
            let samples = std::mem::replace(&mut self.pending, rest);
            let level = self.meter.push(&samples);
            out.push(MicChunk { samples, level });
        }
        out
    }
}

struct Pipeline {
    chunker: Mutex<Chunker>,
    sink: MicSink,
}

impl PcmSink for Pipeline {
    fn pcm(&self, samples: &[i16]) {
        let chunks = match self.chunker.lock() {
            Ok(mut chunker) => chunker.push(samples),
            Err(_) => return,
        };
        for chunk in chunks {
            (self.sink)(MicEvent::Chunk(chunk));
        }
    }

    fn failed(&self, error: MicError) {
        (self.sink)(MicEvent::Failed(error));
    }
}

/// A running capture. Dropping it stops the device.
pub struct Microphone {
    source: Box<dyn MicSource>,
    running: bool,
}

impl Microphone {
    /// Opens the system microphone and starts delivering chunks to `sink`.
    ///
    /// On macOS an already denied or restricted permission fails with
    /// [`MicError::Denied`]; an undetermined one lets the system ask.
    pub fn open(config: MicConfig, sink: MicSink) -> Result<Self, MicError> {
        config.validate()?;
        Self::with_source(config, system_source(config)?, sink)
    }

    /// Starts `source` (a fake in tests, or a custom device) behind the same chunking and
    /// metering as [`Microphone::open`].
    pub fn with_source(
        config: MicConfig,
        mut source: Box<dyn MicSource>,
        sink: MicSink,
    ) -> Result<Self, MicError> {
        config.validate()?;
        let pipeline = Arc::new(Pipeline {
            chunker: Mutex::new(Chunker {
                frames: config.chunk_frames(),
                pending: Vec::new(),
                meter: Meter::new(),
            }),
            sink,
        });
        source.start(pipeline)?;
        Ok(Self {
            source,
            running: true,
        })
    }

    /// Stops capture and releases the device. Safe to call twice.
    pub fn stop(&mut self) {
        if self.running {
            self.running = false;
            self.source.stop();
        }
    }
}

impl Drop for Microphone {
    fn drop(&mut self) {
        self.stop();
    }
}

impl fmt::Debug for Microphone {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Microphone")
            .field("running", &self.running)
            .finish()
    }
}

/// The current permission, without asking. Linux and Windows have no per-app switch to
/// read, so they report [`MicPermission::Granted`] (Windows can still refuse on open).
#[must_use]
pub fn microphone_permission() -> MicPermission {
    #[cfg(target_os = "macos")]
    {
        macos::permission()
    }
    #[cfg(not(target_os = "macos"))]
    {
        MicPermission::Granted
    }
}

/// Asks the system for microphone access and waits up to `timeout` for the answer, returning
/// the permission afterwards (still [`MicPermission::NotDetermined`] when the person has not
/// answered in time). Returns at once when the state is already decided.
///
/// On macOS this fails with [`MicError::Unsupported`] when the process is not an app bundle
/// with `NSMicrophoneUsageDescription`, because the system terminates such a process that
/// asks. Call it off the UI thread.
pub fn request_microphone_permission(timeout: Duration) -> Result<MicPermission, MicError> {
    #[cfg(target_os = "macos")]
    {
        macos::request(timeout)
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = timeout;
        Ok(MicPermission::Granted)
    }
}

#[allow(unused_variables)]
fn system_source(config: MicConfig) -> Result<Box<dyn MicSource>, MicError> {
    #[cfg(target_os = "macos")]
    {
        Ok(Box::new(macos::QueueSource::new(config)?))
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        Ok(Box::new(linux_source(config)))
    }
    #[cfg(windows)]
    {
        Ok(Box::new(windows::WasapiSource::new(config)))
    }
    #[cfg(not(any(unix, windows)))]
    {
        Err(MicError::Unsupported(
            "no audio backend for this platform".into(),
        ))
    }
}

/// PulseAudio when a server answers, otherwise ALSA.
#[cfg(all(unix, not(target_os = "macos")))]
fn linux_source(config: MicConfig) -> impl MicSource {
    struct Linux {
        config: MicConfig,
        running: Option<blocking::ReaderThread>,
    }
    impl MicSource for Linux {
        fn start(&mut self, sink: Arc<dyn PcmSink>) -> Result<(), MicError> {
            let config = self.config;
            let first = blocking::ReaderThread::spawn(
                move || pulse::PulseReader::open(config),
                config.chunk_frames(),
                sink.clone(),
            );
            let thread = match first {
                Ok(thread) => thread,
                Err(first @ (MicError::NotFound | MicError::Unsupported(_))) => {
                    let fallback = blocking::ReaderThread::spawn(
                        move || alsa::AlsaReader::open(config),
                        config.chunk_frames(),
                        sink,
                    );
                    match fallback {
                        Ok(thread) => thread,
                        // A reachable sound server with no microphone says it best.
                        Err(_) if first == MicError::NotFound => return Err(first),
                        Err(second) => return Err(second),
                    }
                }
                Err(other) => return Err(other),
            };
            self.running = Some(thread);
            Ok(())
        }
        fn stop(&mut self) {
            if let Some(mut thread) = self.running.take() {
                thread.stop();
            }
        }
    }
    Linux {
        config,
        running: None,
    }
}
