//! Playing sound and video, on a computer and in a browser: [`Player`]. A view of it is
//! [`MediaPlayer`](crate::widgets::MediaPlayer).
//!
//! # Files the player of macOS does not take
//!
//! The player of macOS (AVFoundation) knows more codecs than files. A Matroska film with H.264
//! and AAC is refused only because of the file around them. [`rewrap`] moves the coded pictures
//! and sound, unchanged, into a QuickTime file, which takes about as long as copying it. Ask
//! [`plan`] first. What macOS 27 plays, tried with a file of each kind:
//!
//! | File | As it is | After [`rewrap`] | Not at all |
//! |---|---|---|---|
//! | MP4, M4V, MOV, 3GP | H.264, HEVC (`hvc1`), AV1 ¹, MPEG-4 ², H.263, MJPEG, ProRes, VP9 ³; AAC, ALAC, Opus, FLAC, AC-3, E-AC-3 | HEVC marked `hev1`, MP3 sound, AV1 ¹, VP8 ⁴ | DTS |
//! | MKV, WebM, MKA | | H.264, HEVC, VP9 ³, AV1 ¹, VP8 ⁴, MPEG-4 ², MPEG-1 and 2, MJPEG, ProRes; AAC, Opus, Vorbis, FLAC, ALAC, MP3, AC-3, E-AC-3, PCM | Theora, Windows Media; DTS, TrueHD, WavPack |
//! | AVI | MJPEG | H.264, MPEG-4 ², VP8 ⁴; MP3, AC-3, AAC, PCM | DivX 3, Windows Media, Cinepak, Indeo; DTS, ADPCM |
//! | FLV | | H.264, HEVC, AV1 ¹, VP9 ³, VP8 ⁴; AAC, MP3 | Sorenson H.263, VP6; Speex, Nellymoser |
//! | TS, MPG, VOB | H.264, MPEG-1 and 2; AAC, MP2, AC-3 | | |
//! | MP3, M4A, AAC, WAV, AIFF, CAF, AU, FLAC, OGG, OPUS, AC3, EAC3 | all common ones | | Theora in Ogg |
//! | WMV, WMA, ASF, RM, WV, APE | | | everything |
//!
//! 1. The player wants a processor that decodes AV1: M3, A17 Pro or later. macOS has a decoder
//!    that needs none and that its player leaves alone. [`rewrap`] uses it and codes the pictures
//!    again as H.264, or as HEVC when they have more than 8 bits. Where the system refuses that
//!    decoder, such as on an older iPhone, AV1 stays undecodable.
//! 2. MPEG-4 without B-frames. Most films made with DivX or Xvid have them, and the decoder of
//!    the system fails there.
//! 3. VP9 is decoded once a program asked for it, which [`Decoders::of_this_computer`] does.
//! 4. VP8 is what older WebM files and many recordings of browsers have. This module brings a
//!    decoder and codes the pictures again as H.264. Like 1, that takes a tenth of the length of a
//!    film in 720p, where the others take as long as a copy: see [`rewrap_telling`].
//!
//! Everything here reads outside files: sizes are checked against the file before they are used,
//! memory grows with the number of pictures and not with what the file claims, and nothing is
//! fetched, run or opened. Reading and writing block, so call it from a worker thread.
//!
//! ```no_run
//! use rusty_gui::media::{self, Decoders, Plan};
//! use std::fs::File;
//!
//! # fn main() -> Result<(), media::MediaError> {
//! let can = Decoders::of_this_computer();
//! let mut film = File::open("film.mkv")?;
//! match media::plan(&mut film, can)? {
//!     Plan::AsIs => println!("play film.mkv"),
//!     Plan::Rewrap => {
//!         let done = media::rewrap(&mut film, &mut File::create("film.mov")?, can, &|| false)?;
//!         println!("play film.mov");
//!         for codec in done.left_out {
//!             println!("without its {codec} track");
//!         }
//!     }
//! }
//! # Ok(())
//! # }
//! ```
mod annexb;
mod avi;
mod bits;
mod captions;
mod codec;
mod flv;
mod matroska;
mod mov;
mod mp4;
mod mux;
mod player;
mod recode;
mod source;
mod spectrum;
mod unpack;
mod vp8;

pub use captions::Captions;
pub(crate) use player::Source as PlayerSource;
pub use player::{Playback, Player, PlayerCommand, PlayerStage, PlayerStatus};
pub use spectrum::{Spectrum, peaks};

use mux::Mux;
use source::Source;
use std::io::{self, Read, Seek, SeekFrom, Write};

/// What can be read from any place, such as a [`std::fs::File`] or a [`std::io::Cursor`].
trait Input: Read + Seek {}
impl<T: Read + Seek> Input for T {}
/// What can be written at any place.
trait Output: Write + Seek {}
impl<T: Write + Seek> Output for T {}

/// The decoders that not every computer has.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[non_exhaustive]
pub struct Decoders {
    /// VP9, the video of most WebM files.
    pub vp9: bool,
    /// AV1, the video of newer ones, as the player takes it.
    pub av1: bool,
    /// AV1 for [`rewrap`] only, which codes its pictures again: a Mac without a processor for it
    /// still has a decoder that its player does not use.
    pub av1_recoded: bool,
    /// VP8, the video of older WebM files and of many browser recordings. No player of Apple has
    /// a decoder, so [`rewrap`] brings its own and codes the pictures again.
    pub vp8: bool,
}
impl Decoders {
    /// All of them.
    pub const ALL: Self = Self {
        vp9: true,
        av1: true,
        av1_recoded: true,
        vp8: true,
    };
    /// What this computer has. On macOS this also lets the players of this program use them, so
    /// call it before opening a file. Elsewhere there is no system player to ask, and the answer
    /// is none.
    #[must_use]
    pub fn of_this_computer() -> Self {
        #[cfg(any(target_os = "macos", target_os = "ios"))]
        return crate::platform::decoders::decoders();
        #[cfg(not(any(target_os = "macos", target_os = "ios")))]
        Self::default()
    }
}

/// What to do with a file before the player of macOS gets it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Plan {
    /// Hand it over. It is a file the player reads itself, or none this module knows.
    AsIs,
    /// The file needs [`rewrap`] first.
    Rewrap,
}

/// Why a file cannot be played. The texts are meant for the person.
#[derive(Debug)]
#[non_exhaustive]
pub enum MediaError {
    /// No decoder for the pictures, or for any sound of a file without pictures. Names the
    /// codecs, such as `VP8`.
    Undecodable(Vec<String>),
    /// Not a file [`rewrap`] takes.
    Unknown,
    /// The file breaks off or contradicts itself before anything could be played.
    Damaged,
    /// The caller asked to stop.
    Stopped,
    /// Reading or writing failed.
    Io(io::Error),
}
impl std::fmt::Display for MediaError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Undecodable(names) => write!(
                f,
                "this {} has no decoder for {}",
                if cfg!(any(target_os = "ios", target_os = "android")) {
                    "device"
                } else {
                    "computer"
                },
                names.join(" and ")
            ),
            Self::Unknown => f.write_str("this is not a video or sound file that can be converted"),
            Self::Damaged => f.write_str("the file is damaged"),
            Self::Stopped => f.write_str("stopped"),
            Self::Io(e) => write!(f, "the file could not be read or written: {e}"),
        }
    }
}
impl std::error::Error for MediaError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io(e) => Some(e),
            _ => None,
        }
    }
}
impl From<io::Error> for MediaError {
    fn from(e: io::Error) -> Self {
        Self::Io(e)
    }
}

/// What [`rewrap`] wrote.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct Rewrapped {
    /// The codecs of sound and further pictures that this computer cannot decode, such as `DTS`.
    /// The rest of the file plays without them, so tell the person.
    pub left_out: Vec<String>,
    /// Whether the new file has sound.
    pub sound: bool,
    /// Whether the new file has pictures.
    pub pictures: bool,
}

/// The file formats by their first bytes.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Format {
    Matroska,
    Avi,
    Flv,
    Mp4,
    /// The player has no use for it, and neither has anything in it.
    Hopeless(&'static str),
    Other,
}

fn format(head: &[u8]) -> Format {
    let at = |from: usize, what: &[u8]| head.get(from..from + what.len()) == Some(what);
    if at(0, b"\x1a\x45\xdf\xa3") {
        Format::Matroska
    } else if at(0, b"RIFF") && at(8, b"AVI ") {
        Format::Avi
    } else if at(0, b"FLV") {
        Format::Flv
    } else if [&b"ftyp"[..], b"moov", b"wide", b"free", b"skip"]
        .iter()
        .any(|v| at(4, v))
    {
        Format::Mp4
    } else if at(0, b"\x30\x26\xb2\x75\x8e\x66\xcf\x11") {
        Format::Hopeless("Windows Media")
    } else if at(0, b".RMF") {
        Format::Hopeless("RealMedia")
    } else if at(0, b"wvpk") {
        Format::Hopeless("WavPack")
    } else if at(0, b"MAC ") {
        Format::Hopeless("Monkey's Audio")
    } else if at(0, b"OggS") && at(28, b"\x80theora") {
        Format::Hopeless("Theora")
    } else {
        Format::Other
    }
}

fn head(from: &mut dyn Input) -> io::Result<Vec<u8>> {
    let mut head = Vec::new();
    from.seek(SeekFrom::Start(0))?;
    from.take(64).read_to_end(&mut head)?;
    from.seek(SeekFrom::Start(0))?;
    Ok(head)
}

/// Says what a file needs before it plays. Reads only its headers.
///
/// # Errors
/// [`MediaError::Undecodable`] when nothing in it could be decoded, as far as the headers tell,
/// and [`MediaError::Io`].
pub fn plan(file: &mut (impl Read + Seek), can: Decoders) -> Result<Plan, MediaError> {
    let kind = format(&head(file)?);
    let on = |_| true;
    let mut source = Source::new(file, &on)?;
    match kind {
        Format::Matroska | Format::Flv => Ok(Plan::Rewrap),
        Format::Avi => Ok(if avi::plays(&mut source) {
            Plan::AsIs
        } else {
            Plan::Rewrap
        }),
        Format::Mp4 => Ok(if mp4::needs(&mut source, can)? == mp4::Need::Nothing {
            Plan::AsIs
        } else {
            Plan::Rewrap
        }),
        Format::Hopeless(name) => Err(MediaError::Undecodable(vec![name.into()])),
        Format::Other => Ok(Plan::AsIs),
    }
}

/// Writes the pictures and sound of `file` into `out` as a QuickTime file, `.mov`. Only pictures
/// the player has no decoder for are decoded and coded again, see [`Decoders::vp8`]. `out` has to
/// be empty. `stop` is asked again and again, and ends the work when it answers `true`. After an
/// error, what `out` holds is no file to play.
///
/// A file that breaks off, such as an unfinished download, is written as far as it goes.
///
/// # Errors
/// All of [`MediaError`].
pub fn rewrap(
    file: &mut (impl Read + Seek),
    out: &mut (impl Write + Seek),
    can: Decoders,
    stop: &dyn Fn() -> bool,
) -> Result<Rewrapped, MediaError> {
    rewrap_telling(file, out, can, &|_| !stop())
}

/// [`rewrap`] for a view that shows how far it is, because a long film whose pictures are coded
/// again takes minutes. `tell` hears it, from 0 to 1, for every packet, and answers whether to go
/// on.
///
/// # Errors
/// All of [`MediaError`].
pub fn rewrap_telling(
    file: &mut (impl Read + Seek),
    out: &mut (impl Write + Seek),
    can: Decoders,
    tell: &dyn Fn(f32) -> bool,
) -> Result<Rewrapped, MediaError> {
    let kind = format(&head(file)?);
    let mut source = Source::new(file, tell)?;
    let mut mux = Mux::new(out, can)?;
    let read = match kind {
        Format::Matroska => matroska::read(&mut source, &mut mux),
        Format::Avi => avi::read(&mut source, &mut mux),
        Format::Flv => flv::read(&mut source, &mut mux),
        Format::Mp4 => match mp4::needs(&mut source, can)? {
            mp4::Need::Pictures => {
                source.go_to(0)?;
                unpack::read(&mut source, &mut mux)
            }
            need => {
                let mp4::Need::Names(names) = need else {
                    return Err(MediaError::Unknown);
                };
                drop(mux);
                out.seek(SeekFrom::Start(0))?;
                return mp4::patch(&mut source, out, &names);
            }
        },
        Format::Hopeless(name) => return Err(MediaError::Undecodable(vec![name.into()])),
        Format::Other => return Err(MediaError::Unknown),
    };
    match read {
        // The end of a file that breaks off. What came before it plays.
        Ok(()) | Err(MediaError::Damaged) => mux.finish(),
        Err(e) => Err(e),
    }
}
