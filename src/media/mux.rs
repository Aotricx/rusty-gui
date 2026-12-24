//! Takes the tracks and packets of any file and gives them to the writer, with what the codec
//! needs along the way.
use super::codec::{self, Color, Pictures, Sounds};
use super::mov::{Look, Writer};
use super::{Decoders, MediaError, Output, Rewrapped};

/// A track of pictures as its file describes it.
pub(super) struct Picture {
    pub codec: Pictures,
    pub size: (u32, u32),
    /// The size to show, which differs when pixels are not square.
    pub shown: (u32, u32),
    /// Quarter turns clockwise.
    pub turn: u8,
    /// Ticks per second of the times.
    pub scale: u32,
    pub color: Option<Color>,
    pub language: [u8; 3],
    /// The times are those of decoding, and the pictures know their order.
    pub unordered: bool,
}
/// A track of sound.
pub(super) struct Sound {
    pub codec: Sounds,
    pub rate: u32,
    pub channels: u16,
    /// Nanoseconds at the start that are only for the decoder.
    pub delay: u64,
    pub language: [u8; 3],
}
pub(super) const NO_LANGUAGE: [u8; 3] = *b"und";

enum Codec {
    Pictures(Picture),
    Sounds(Sounds, u16, u32),
}
struct Stream {
    picture: bool,
    codec: Option<Codec>,
    track: usize,
    ready: bool,
    preferred: bool,
    /// Why it is left out.
    name: Option<String>,
    /// Pictures since the last that stands alone: which sample, its place, its time.
    group: Vec<(usize, i64, i64)>,
}

pub(super) struct Mux<'a> {
    out: Writer<'a>,
    can: Decoders,
    streams: Vec<Stream>,
    buffer: Vec<u8>,
}
/// Nanoseconds in ticks.
fn ticks(ns: i64, scale: u32) -> i64 {
    (i128::from(ns) * i128::from(scale) / 1_000_000_000) as i64
}
impl<'a> Mux<'a> {
    pub fn new(out: &'a mut dyn Output, can: Decoders) -> Result<Self, MediaError> {
        Ok(Self {
            out: Writer::new(out)?,
            can,
            streams: Vec::new(),
            buffer: Vec::new(),
        })
    }
    fn add(
        &mut self,
        picture: bool,
        codec: Option<Codec>,
        track: usize,
        name: Option<String>,
    ) -> usize {
        self.streams.push(Stream {
            picture,
            codec,
            track,
            ready: false,
            preferred: false,
            name,
            group: Vec::new(),
        });
        self.streams.len() - 1
    }
    /// A track that is there and cannot be decoded.
    pub fn none(&mut self, picture: bool, name: &str) -> usize {
        self.add(picture, None, usize::MAX, Some(name.into()))
    }
    pub fn pictures(&mut self, p: Picture) -> usize {
        match p.codec {
            Pictures::Vp9 if !self.can.vp9 => return self.none(true, "VP9"),
            Pictures::Av1(_) if !self.can.av1 => return self.none(true, "AV1"),
            _ => {}
        }
        let track = self.out.track(Look {
            picture: true,
            scale: p.scale,
            size: p.shown,
            turn: p.turn,
            language: p.language,
            lead: 0,
            roll: 0,
        });
        self.add(true, Some(Codec::Pictures(p)), track, None)
    }
    pub fn sounds(&mut self, s: Sound) -> usize {
        let scale = s.codec.rate(s.rate);
        // The system leaves out the first packet of Vorbis by itself.
        let delay = match s.codec {
            Sounds::Vorbis(..) => 0,
            _ => s.delay.min(1_000_000_000) as i64,
        };
        let track = self.out.track(Look {
            picture: false,
            scale,
            size: (0, 0),
            turn: 0,
            language: s.language,
            lead: ticks(delay, scale) as u32,
            roll: s.codec.roll(),
        });
        self.add(
            false,
            Some(Codec::Sounds(s.codec, s.channels, scale)),
            track,
            None,
        )
    }
    /// This one plays first, if it can.
    pub fn prefer(&mut self, stream: usize) {
        self.streams[stream].preferred = true;
    }
    /// Leaves out a track after all.
    fn drop(&mut self, stream: usize, name: &str) -> Result<(), MediaError> {
        let s = &mut self.streams[stream];
        s.codec = None;
        s.ready = false;
        s.name = Some(name.into());
        // Without its only pictures a film is no film, so there is no need to read on.
        if s.picture && !self.streams.iter().any(|s| s.picture && s.codec.is_some()) {
            return Err(self.undecodable());
        }
        Ok(())
    }
    /// A picture at `time`, in the ticks of its track. A file that does not say which pictures
    /// stand alone passes no `key`.
    pub fn picture(
        &mut self,
        stream: usize,
        data: &[u8],
        time: i64,
        key: Option<bool>,
        lasts: Option<u32>,
    ) -> Result<(), MediaError> {
        let s = &mut self.streams[stream];
        let Some(Codec::Pictures(p)) = &mut s.codec else {
            return Ok(());
        };
        if data.is_empty() {
            return Ok(());
        }
        let mut alone = key;
        if let Pictures::Mpeg4(_) = p.codec {
            let (_, kind, between) = codec::mpeg4(data);
            if between {
                return self.drop(stream, "MPEG-4 with B-frames (DivX, Xvid)");
            }
            alone = alone.or(Some(kind == Some(0)));
        }
        if !s.ready {
            let made = match &mut p.codec {
                Pictures::Avc(c) => Some((*b"avc1", codec::config(b"avcC", c))),
                Pictures::Hevc(c) => Some((*b"hvc1", codec::config(b"hvcC", c))),
                Pictures::Av1(c) => Some((*b"av01", codec::config(b"av1C", c))),
                Pictures::AnnexB(reader) => reader.config(data).map(|c| (*b"avc1", c)),
                Pictures::Vp9 => {
                    codec::vp9(data).map(|v| (*b"vp09", codec::vpcc(v, p.size, p.color)))
                }
                Pictures::Mpeg4(c) => {
                    let own = if c.is_empty() {
                        codec::mpeg4(data).0
                    } else {
                        c
                    };
                    (!own.is_empty()).then(|| (*b"mp4v", codec::esds(0x20, 4, own)))
                }
                Pictures::Plain(name) => Some((*name, vec![])),
            };
            // A stream that was joined in the middle starts with the first whole picture.
            let Some((name, config)) = made else {
                return Ok(());
            };
            let entry = codec::picture(&name, p.size, p.shown, p.color, &[&config]);
            self.out.describe(s.track, entry, None);
            s.ready = true;
        }
        let mut place = None;
        let data = if let Pictures::AnnexB(reader) = &mut p.codec {
            let (whole, own) = reader.place(data);
            alone = alone.or(Some(whole));
            place = own;
            reader.convert(data, &mut self.buffer);
            &self.buffer
        } else {
            data
        };
        let alone = alone.unwrap_or(true);
        if p.unordered && alone {
            arrange(&mut self.out, s);
        }
        let sample = self.out.picture(s.track, data, time, alone, lasts)?;
        let s = &mut self.streams[stream];
        if let (
            Some(Codec::Pictures(Picture {
                unordered: true, ..
            })),
            Some(place),
        ) = (&s.codec, place)
        {
            s.group.push((sample, place, time));
        }
        Ok(())
    }
    /// Sound that belongs at `at` nanoseconds, or after the last.
    pub fn sound(&mut self, stream: usize, data: &[u8], at: Option<i64>) -> Result<(), MediaError> {
        let s = &mut self.streams[stream];
        let Some(Codec::Sounds(codec, channels, rate)) = &mut s.codec else {
            return Ok(());
        };
        if data.is_empty() {
            return Ok(());
        }
        if !s.ready {
            let Some((entry, fixed)) = codec.entry(data, *channels, *rate) else {
                return Ok(());
            };
            self.out.describe(s.track, entry, fixed);
            s.ready = true;
        }
        let ticks_of = codec.ticks(data, *channels);
        self.out
            .sound(s.track, data, ticks_of, at.map(|at| ticks(at, *rate)))
    }
    fn undecodable(&self) -> MediaError {
        let pictures = self.streams.iter().any(|s| s.picture);
        let mut names: Vec<String> = Vec::new();
        for s in self.streams.iter().filter(|s| s.picture == pictures) {
            names.extend(s.name.clone().filter(|n| !names.contains(n)));
        }
        if names.is_empty() {
            MediaError::Damaged
        } else {
            MediaError::Undecodable(names)
        }
    }
    pub fn finish(mut self) -> Result<Rewrapped, MediaError> {
        for s in &mut self.streams {
            arrange(&mut self.out, s);
        }
        let first = |picture: bool| {
            let mut of = self
                .streams
                .iter()
                .filter(|s| s.ready && s.picture == picture);
            let first = of.clone().next();
            of.find(|s| s.preferred).or(first).map(|s| s.track)
        };
        let (pictures, sound) = (first(true), first(false));
        // An empty track of pictures, without a name, does not make a sound file a film.
        let film = self.streams.iter().any(|s| s.picture && s.name.is_some());
        if pictures.is_none() && (film || sound.is_none()) {
            return Err(self.undecodable());
        }
        let mut left_out: Vec<String> = Vec::new();
        for s in &self.streams {
            left_out.extend(s.name.clone().filter(|n| !left_out.contains(n)));
        }
        let on: Vec<usize> = pictures.into_iter().chain(sound).collect();
        self.out.finish(&on)?;
        Ok(Rewrapped {
            left_out,
            sound: sound.is_some(),
            pictures: pictures.is_some(),
        })
    }
}

/// Gives the pictures of a group the times they are shown at: the first in their own order gets
/// the first time.
fn arrange(out: &mut Writer<'_>, s: &mut Stream) {
    let times: Vec<i64> = s.group.iter().map(|v| v.2).collect();
    s.group.sort_by_key(|v| v.1);
    for ((sample, ..), time) in s.group.drain(..).zip(times) {
        out.show_at(s.track, sample, time);
    }
}
