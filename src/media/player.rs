//! Playing sound and video. See [`Player`].
use super::MediaError;
use crate::{
    files::{FileError, PickedFile, SaveFile},
    image::ImageData,
};
use std::{
    future::Future,
    pin::Pin,
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU8, Ordering},
    },
    task::{Context, Poll, Waker},
    time::Duration,
};

/// What a player does right now.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum PlayerStage {
    /// It is not known yet what is in the file.
    #[default]
    Opening,
    /// Ready, and not running.
    Paused,
    /// Running.
    Playing,
    /// At the end. [`PlayerCommand::Play`] starts from the beginning.
    Ended,
    /// It cannot be played. The text is meant for the person.
    Failed(String),
}

/// Everything a view shows about a player, except the picture.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct PlayerStatus {
    /// What it does.
    pub stage: PlayerStage,
    /// The next picture or sound is not there yet: it loads, or it was just moved.
    pub waiting: bool,
    /// How far it is.
    pub at: Duration,
    /// How long it takes. `None` while that is unknown, and for a broadcast.
    pub length: Option<Duration>,
    /// Width and height of the pictures as they are meant to be seen. `None` for sound alone.
    pub size: Option<(u32, u32)>,
    /// The file has pictures and certainly no sound. Only Windows tells.
    pub silent: bool,
    /// While it opens: percent of a film whose pictures are coded again first, because the system
    /// has no decoder for them. See [`media`](crate::media).
    pub converted: Option<u8>,
}

/// What a person can do with a player.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum PlayerCommand {
    /// Start, or go on. A browser allows sound only after a press or a key, so pass it on while the
    /// event is handled.
    Play,
    /// Stop where it is.
    Pause,
    /// Go to this time.
    Seek(Duration),
    /// How loud, from 0 to 1.
    Volume(f32),
    /// How fast, 1 being normal. Voices keep their pitch.
    Rate(f32),
    /// How many pixels of the screen the picture gets. Larger pictures are made smaller before they
    /// come here.
    Shown(u32, u32),
}

/// Something that plays: [`Player`], or one of your own for a stream or another decoder.
/// [`MediaPlayer`](crate::widgets::MediaPlayer) controls either.
pub trait Playback {
    /// Does what a person asked for. It may take effect a little later.
    fn command(&mut self, command: PlayerCommand);
    /// What it does now. Called for every frame of the screen while it plays, so it must not block.
    fn status(&mut self) -> PlayerStatus;
    /// The picture to show now, the same one again while it has not changed.
    fn picture(&mut self) -> Option<Arc<ImageData>>;
    /// What it is called, for whatever shows it outside the window: the lock screen of a phone, or the
    /// controls of headphones and a car.
    fn titled(&mut self, title: &str) {
        let _ = title;
    }
}

/// What a player opens.
#[derive(Debug, Clone)]
pub(crate) enum Source {
    File(PickedFile),
    Address(String),
}

/// What was asked for before the file was ready.
#[derive(Debug, Default)]
struct Wishes {
    play: bool,
    seek: Option<Duration>,
    volume: Option<f32>,
    rate: Option<f32>,
    shown: Option<(u32, u32)>,
    title: Option<String>,
}
impl Wishes {
    fn keep(&mut self, command: PlayerCommand) {
        match command {
            PlayerCommand::Play => self.play = true,
            PlayerCommand::Pause => self.play = false,
            PlayerCommand::Seek(to) => self.seek = Some(to),
            PlayerCommand::Volume(v) => self.volume = Some(v),
            PlayerCommand::Rate(v) => self.rate = Some(v),
            PlayerCommand::Shown(w, h) => self.shown = Some((w, h)),
        }
    }
    fn tell(&self, player: &mut dyn Playback) {
        let all = [
            self.shown.map(|(w, h)| PlayerCommand::Shown(w, h)),
            self.volume.map(PlayerCommand::Volume),
            self.rate.map(PlayerCommand::Rate),
            self.seek.map(PlayerCommand::Seek),
            self.play.then_some(PlayerCommand::Play),
        ];
        if let Some(title) = &self.title {
            player.titled(title);
        }
        for command in all.into_iter().flatten() {
            player.command(command);
        }
    }
}

/// A film on its way into a file the system reads.
#[derive(Debug, Default)]
struct Work {
    /// Nobody waits for it any more.
    stop: AtomicBool,
    /// Percent.
    done: AtomicU8,
}

type Preparing = Pin<Box<dyn Future<Output = Result<Source, String>>>>;
enum State {
    Preparing(Preparing),
    Open(Box<dyn Playback>),
    Failed(String),
}

/// Plays a file or an address with the decoders of the system, or of the browser.
///
/// | | Plays with | Files |
/// |---|---|---|
/// | macOS | AVFoundation | see [`media`](crate::media); others are rewrapped into a temporary copy first |
/// | Linux | GStreamer 1, when it is installed | those of its installed plug-ins |
/// | Windows | Media Foundation | MP4, MP3, WAV and those of installed extensions |
/// | iPhone, iPad | AVFoundation | MP4, MOV, MP3, AAC, WAV and what else the system plays |
/// | Android | its `MediaPlayer` | MP4, WebM, Matroska, MP3, AAC, Ogg, WAV and what else the device plays |
/// | Browser | its `<video>` | those of the browser |
///
/// The bytes of a film stay where they are: the system reads what it needs, also from a [`PickedFile`]
/// of a page. In a browser and on a phone its pictures never pass through the program either. A phone
/// pauses a film when the application leaves the screen and goes on with a sound, with its controls on
/// the lock screen. A call or another player pauses either. On a phone the
/// [host](crate::platform::portable) does this, so an application with a host of its own registers it
/// with [`set_media`](crate::platform::portable::set_media).
///
/// Nothing calls back. A view asks [`status`](Playback::status) for each frame while it plays.
/// Dropping the player ends it.
pub struct Player {
    state: State,
    wishes: Wishes,
    work: Arc<Work>,
}
impl std::fmt::Debug for Player {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Player").finish_non_exhaustive()
    }
}
impl Player {
    /// Opens a file. It starts paused.
    #[must_use]
    pub fn open(file: &PickedFile) -> Self {
        let work = Arc::<Work>::default();
        let ready = prepare(file.clone(), work.clone());
        Self {
            state: State::Preparing(Box::pin(ready)),
            wishes: Wishes::default(),
            work,
        }
    }
    /// Opens an `http` or `https` address. The system or the browser fetches it, so whoever runs that
    /// site learns that somebody watches: ask before opening an address out of a message.
    #[must_use]
    pub fn open_address(address: &str) -> Self {
        let mut player = Self {
            state: State::Failed("This address cannot be played.".into()),
            wishes: Wishes::default(),
            work: Arc::default(),
        };
        // A page may name a file of its own site.
        let own = cfg!(target_arch = "wasm32") && !address.contains(':');
        if own || crate::untrusted::is_safe_web_link(address) {
            player.start(&Source::Address(address.to_owned()));
        }
        player
    }
    fn start(&mut self, source: &Source) {
        self.state = match crate::platform::player::open(source) {
            Ok(mut player) => {
                self.wishes.tell(player.as_mut());
                State::Open(player)
            }
            Err(why) => State::Failed(why),
        };
    }
    fn go_on(&mut self) {
        if let State::Preparing(work) = &mut self.state {
            match work.as_mut().poll(&mut Context::from_waker(Waker::noop())) {
                Poll::Pending => {}
                Poll::Ready(Ok(source)) => self.start(&source),
                Poll::Ready(Err(why)) => self.state = State::Failed(why),
            }
        }
    }
}
impl Drop for Player {
    fn drop(&mut self) {
        self.work.stop.store(true, Ordering::Relaxed);
    }
}
impl Playback for Player {
    fn command(&mut self, command: PlayerCommand) {
        let command = match command {
            PlayerCommand::Volume(v) if v.is_finite() => PlayerCommand::Volume(v.clamp(0., 1.)),
            PlayerCommand::Rate(v) if v.is_finite() => PlayerCommand::Rate(v.clamp(0.25, 4.)),
            PlayerCommand::Volume(_) | PlayerCommand::Rate(_) => return,
            command => command,
        };
        self.go_on();
        match &mut self.state {
            State::Preparing(_) => self.wishes.keep(command),
            State::Open(player) => player.command(command),
            State::Failed(_) => {}
        }
    }
    fn status(&mut self) -> PlayerStatus {
        self.go_on();
        match &mut self.state {
            State::Preparing(_) => {
                let percent = self.work.done.load(Ordering::Relaxed);
                PlayerStatus {
                    converted: (percent > 0).then_some(percent),
                    ..PlayerStatus::default()
                }
            }
            State::Open(player) => player.status(),
            State::Failed(why) => PlayerStatus {
                stage: PlayerStage::Failed(why.clone()),
                ..PlayerStatus::default()
            },
        }
    }
    fn picture(&mut self) -> Option<Arc<ImageData>> {
        match &mut self.state {
            State::Open(player) => player.picture(),
            _ => None,
        }
    }
    fn titled(&mut self, title: &str) {
        self.wishes.title = Some(title.to_owned());
        if let State::Open(player) = &mut self.state {
            player.titled(title);
        }
    }
}

/// Puts the file where the system can read it.
async fn prepare(file: PickedFile, work: Arc<Work>) -> Result<Source, String> {
    let said = |e: FileError| e.to_string();
    let file = if file.is_where_players_read() {
        file
    } else {
        let copy = SaveFile::temporary(file.name(), file.size()).await;
        let copy = copy.map_err(said)?;
        let mut at = 0;
        while at < file.size() {
            let part = file.read(at, 1 << 20).await.map_err(said)?;
            let len = part.len() as u64;
            copy.write(at, part).await.map_err(said)?;
            at += len;
        }
        copy.keep(file.media_type()).await.map_err(said)?
    };
    fitting(file, work).await.map(Source::File)
}

/// The file itself, or a copy the player of Apple's systems takes.
#[cfg(any(target_os = "macos", target_os = "ios"))]
async fn fitting(file: PickedFile, told: Arc<Work>) -> Result<PickedFile, String> {
    use super::{Decoders, Plan, plan, rewrap_telling};
    let work = file.clone();
    let copy = crate::files::in_temporary_file("mov", move |out| {
        let Some(path) = work.path() else {
            return Ok(false);
        };
        let can = Decoders::of_this_computer();
        let mut film = std::fs::File::open(path)?;
        let made = plan(&mut film, can).and_then(|what| {
            if what == Plan::AsIs {
                return Ok(false);
            }
            let tell = |done: f32| {
                told.done.store((done * 99.) as u8, Ordering::Relaxed);
                !told.stop.load(Ordering::Relaxed)
            };
            rewrap_telling(&mut film, out, can, &tell).map(|_| true)
        });
        made.map_err(|why| match why {
            MediaError::Stopped => FileError::Stopped,
            why => FileError::Failed(sentence(&why.to_string())),
        })
    });
    match copy.await {
        Ok(copy) => Ok(copy.unwrap_or(file)),
        Err(why) => Err(why.to_string()),
    }
}
#[cfg(not(any(target_os = "macos", target_os = "ios")))]
#[allow(clippy::unused_async)]
async fn fitting(file: PickedFile, _: Arc<Work>) -> Result<PickedFile, String> {
    let _: Option<MediaError> = None;
    Ok(file)
}

/// A text for a person, from one that is part of a sentence.
#[cfg(any(target_os = "macos", target_os = "ios"))]
fn sentence(text: &str) -> String {
    let mut all = text.chars();
    let first = all.next().map(char::to_uppercase);
    first
        .into_iter()
        .flatten()
        .chain(all)
        .chain(['.'])
        .collect()
}
