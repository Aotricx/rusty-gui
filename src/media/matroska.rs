//! Matroska and WebM. The file is read as one flat row of elements: a recording that was never
//! finished does not know how long its parts are.
use super::codec::{Color, Pictures, Sounds, Vorbis, aac_config};
use super::mux::{Mux, NO_LANGUAGE, Picture, Sound};
use super::source::Source;
use super::{MediaError, avi};

const SEGMENT: u32 = 0x1853_8067;
const INFO: u32 = 0x1549_a966;
const CLUSTER: u32 = 0x1f43_b675;
const GROUP: u32 = 0xa0;
const TRACKS: u32 = 0x1654_ae6b;
/// The largest list of tracks. Fonts and covers stand elsewhere.
const MOST: u64 = 64 << 20;

/// A number with its length in its first bits. The bits stay for the name of an element.
fn number(first: u8, mut more: impl FnMut() -> Option<u8>, name: bool) -> Option<(u64, u32)> {
    let length = first.leading_zeros() + 1;
    if length > 8 {
        return None;
    }
    let first = u64::from(first);
    let mut v = if name {
        first
    } else {
        first & (0xff >> length)
    };
    for _ in 1..length {
        v = v << 8 | u64::from(more()?);
    }
    Some((v, length))
}
fn from_slice(bytes: &mut &[u8], name: bool) -> Option<(u64, u32)> {
    let mut next = || {
        let (first, rest) = bytes.split_first()?;
        *bytes = rest;
        Some(*first)
    };
    let first = next()?;
    number(first, next, name)
}
/// Name and size of the next element. An unknown size has none.
fn element(source: &mut Source<'_>) -> Result<(u32, Option<u64>), MediaError> {
    let mut read = |name| {
        let [first] = source.array::<1>()?;
        let mut failed = None;
        let mut next = || match source.array::<1>() {
            Ok([b]) => Some(b),
            Err(e) => {
                failed = Some(e);
                None
            }
        };
        let got = number(first, &mut next, name);
        got.ok_or_else(|| failed.unwrap_or(MediaError::Damaged))
    };
    let (id, length) = read(true)?;
    if length > 4 {
        return Err(MediaError::Damaged);
    }
    let (size, length) = read(false)?;
    let unknown = size == (1 << (7 * length)) - 1;
    Ok((id as u32, (!unknown).then_some(size)))
}
/// The elements in `bytes`, as far as they are whole.
fn elements(mut bytes: &[u8]) -> impl Iterator<Item = (u32, &[u8])> {
    std::iter::from_fn(move || {
        let (id, length) = from_slice(&mut bytes, true)?;
        let (size, _) = from_slice(&mut bytes, false)?;
        let body = bytes.get(..usize::try_from(size).ok()?)?;
        bytes = &bytes[body.len()..];
        (length <= 4).then_some((id as u32, body))
    })
}
fn int(bytes: &[u8]) -> u64 {
    bytes.iter().take(8).fold(0, |v, b| v << 8 | u64::from(*b))
}
fn float(bytes: &[u8]) -> f64 {
    match bytes {
        [a, b, c, d] => f32::from_be_bytes([*a, *b, *c, *d]).into(),
        [a, b, c, d, e, f, g, h] => f64::from_be_bytes([*a, *b, *c, *d, *e, *f, *g, *h]),
        _ => 0.,
    }
}

/// What the list says of one track.
struct Track {
    number: u64,
    kind: u64,
    codec: String,
    private: Vec<u8>,
    language: [u8; 3],
    preferred: bool,
    delay: u64,
    lasts: u64,
    /// Bytes that were taken off every packet.
    prefix: Vec<u8>,
    /// ProRes pictures come without their size and mark.
    framed: bool,
    /// Packets are packed or encrypted in a way nobody uses for pictures and sound.
    closed: bool,
    size: (u32, u32),
    shown: (u32, u32),
    ratio: bool,
    roll: f64,
    color: Option<Color>,
    rate: f64,
    channels: u16,
    bits: u16,
    stream: usize,
}
impl Track {
    fn read(bytes: &[u8]) -> Self {
        let mut t = Self {
            number: 0,
            kind: 0,
            codec: String::new(),
            private: Vec::new(),
            language: *b"eng",
            preferred: true,
            delay: 0,
            lasts: 0,
            prefix: Vec::new(),
            framed: false,
            closed: false,
            size: (0, 0),
            shown: (0, 0),
            ratio: false,
            roll: 0.,
            color: None,
            rate: 8000.,
            channels: 1,
            bits: 0,
            stream: usize::MAX,
        };
        let small = |body: &[u8]| u32::try_from(int(body)).unwrap_or(0);
        for (id, body) in elements(bytes) {
            match id {
                0xd7 => t.number = int(body),
                0x83 => t.kind = int(body),
                0x86 => {
                    let text = String::from_utf8_lossy(body);
                    t.codec = text.trim_end_matches('\0').to_owned();
                    t.framed = t.codec == "V_PRORES";
                }
                0x63a2 => t.private = body.to_vec(),
                0x22_b59c => {
                    if let [a @ b'a'..=b'z', b @ b'a'..=b'z', c @ b'a'..=b'z', ..] = *body {
                        t.language = [a, b, c];
                    } else {
                        t.language = NO_LANGUAGE;
                    }
                }
                0x88 => t.preferred = int(body) != 0,
                0x56aa => t.delay = int(body),
                0x23_e383 => t.lasts = int(body),
                0x6d80 => t.encodings(body),
                0xe0 => {
                    for (id, body) in elements(body) {
                        match id {
                            0xb0 => t.size.0 = small(body),
                            0xba => t.size.1 = small(body),
                            0x54b0 => t.shown.0 = small(body),
                            0x54ba => t.shown.1 = small(body),
                            0x54b2 => t.ratio = int(body) != 0,
                            0x55b0 => t.color = colors(body),
                            0x7670 => {
                                let roll = elements(body).find(|v| v.0 == 0x7675);
                                t.roll = roll.map_or(0., |v| float(v.1));
                            }
                            _ => {}
                        }
                    }
                }
                0xe1 => {
                    for (id, body) in elements(body) {
                        match id {
                            0xb5 => t.rate = float(body),
                            0x9f => t.channels = u16::try_from(int(body)).unwrap_or(0),
                            0x6264 => t.bits = u16::try_from(int(body)).unwrap_or(0),
                            _ => {}
                        }
                    }
                }
                _ => {}
            }
        }
        t
    }
    fn encodings(&mut self, bytes: &[u8]) {
        for (_, encoding) in elements(bytes).filter(|v| v.0 == 0x6240) {
            // Header stripping is the only one in use for pictures and sound.
            let mut kind = 0;
            let mut settings: &[u8] = &[];
            for (id, body) in elements(encoding) {
                match id {
                    0x5033 if int(body) != 0 => self.closed = true,
                    0x5034 => {
                        for (id, body) in elements(body) {
                            match id {
                                0x4254 => kind = int(body),
                                0x4255 => settings = body,
                                _ => {}
                            }
                        }
                    }
                    _ => {}
                }
            }
            if kind == 3 {
                self.prefix.splice(0..0, settings.iter().copied());
            } else {
                self.closed = true;
            }
        }
    }
    fn look(&self, codec: Pictures, scale: u32, unordered: bool) -> Picture {
        let shown = match self.shown {
            (0, _) | (_, 0) => self.size,
            (w, h) if self.ratio => {
                let width = u64::from(self.size.1) * u64::from(w) / u64::from(h);
                (u32::try_from(width).unwrap_or(self.size.0), self.size.1)
            }
            shown => shown,
        };
        // Written against the clock.
        let turn = (-self.roll / 90.).round().rem_euclid(4.) as u8;
        Picture {
            codec,
            size: self.size,
            shown,
            turn,
            scale,
            color: self.color,
            language: self.language,
            unordered,
        }
    }
    fn sound(&self, codec: Sounds) -> Sound {
        Sound {
            codec,
            rate: self.rate.clamp(1., 1e7) as u32,
            channels: self.channels,
            delay: self.delay,
            language: self.language,
        }
    }
    /// Gives the track to the mux, now that the scale of time is known.
    fn open(&mut self, mux: &mut Mux<'_>, scale: u32) {
        let picture = self.kind == 1;
        if self.closed {
            self.stream = mux.none(picture, "encrypted tracks");
            return;
        }
        let private = || self.private.clone();
        let id = self.codec.as_str();
        let pictures = match id {
            "V_MPEG4/ISO/AVC" if self.private.len() > 6 => Some(Pictures::Avc(private())),
            "V_MPEG4/ISO/AVC" => Some(Pictures::AnnexB(super::annexb::Reader::new(&[]))),
            "V_MPEGH/ISO/HEVC" if self.private.len() > 22 => Some(Pictures::Hevc(private())),
            "V_VP8" => Some(Pictures::Vp8),
            "V_VP9" => Some(Pictures::Vp9),
            "V_AV1" if self.private.len() >= 4 => Some(Pictures::Av1(private())),
            "V_MPEG4/ISO/SP" | "V_MPEG4/ISO/ASP" | "V_MPEG4/ISO/AP" => {
                Some(Pictures::Mpeg4(private()))
            }
            "V_MPEG1" => Some(Pictures::Plain(*b"mp1v")),
            "V_MPEG2" => Some(Pictures::Plain(*b"mp2v")),
            "V_MJPEG" => Some(Pictures::Plain(*b"jpeg")),
            "V_PRORES" => self
                .private
                .first_chunk::<4>()
                .map(|name| Pictures::Plain(*name)),
            "V_MS/VFW/FOURCC" => match avi::pictures(&self.private) {
                Ok((codec, _)) => Some(codec),
                Err(name) => {
                    self.stream = mux.none(true, &name);
                    return;
                }
            },
            _ => None,
        };
        if let Some(codec) = pictures {
            self.stream = mux.pictures(self.look(codec, scale, false));
        } else {
            let sounds = match id {
                _ if id.starts_with("A_AAC") => Some(Sounds::Aac(if self.private.len() >= 2 {
                    private()
                } else {
                    let kind = if id.ends_with("/MAIN") { 1 } else { 2 };
                    aac_config(kind, self.rate.clamp(1., 1e6) as u32, self.channels)
                })),
                "A_OPUS" if self.private.len() >= 19 => Some(Sounds::Opus(private())),
                "A_VORBIS" => {
                    Vorbis::new(&self.private).map(|state| Sounds::Vorbis(private(), state))
                }
                // The first block of a FLAC file, after its mark and its own header.
                "A_FLAC" => self
                    .private
                    .get(8..42)
                    .map(|info| Sounds::Flac(info.to_vec())),
                "A_ALAC" if self.private.len() >= 24 => Some(Sounds::Alac(private())),
                "A_MPEG/L3" | "A_MPEG/L2" | "A_MPEG/L1" => Some(Sounds::Mpeg),
                "A_PCM/INT/LIT" | "A_PCM/INT/BIG" | "A_PCM/FLOAT/IEEE" => Some(Sounds::Pcm {
                    bits: self.bits,
                    float: id.ends_with("IEEE"),
                    big: id.ends_with("BIG"),
                }),
                "A_MS/ACM" => match avi::sounds(&self.private) {
                    Ok(wave) => Some(wave.codec),
                    Err(name) => {
                        self.stream = mux.none(false, &name);
                        return;
                    }
                },
                _ if id.starts_with("A_AC3") || id.starts_with("A_EAC3") => Some(Sounds::Ac3),
                _ => None,
            };
            // The decoder of the system ends at 24 bits.
            let deep = |info: &[u8]| {
                info.get(12..14)
                    .is_some_and(|b| (b[0] & 1) << 4 | b[1] >> 4 > 23)
            };
            if matches!(&sounds, Some(Sounds::Flac(info)) if deep(info)) {
                self.stream = mux.none(false, "FLAC with 32 bits");
                return;
            }
            self.stream = match sounds {
                Some(codec) => mux.sounds(self.sound(codec)),
                None => mux.none(picture, &name(id)),
            };
        }
        if self.preferred {
            mux.prefer(self.stream);
        }
    }
}
/// What a person calls the codec.
fn name(id: &str) -> String {
    let known = [
        ("V_THEORA", "Theora"),
        ("V_REAL", "RealVideo"),
        ("V_FFV1", "FFV1"),
        ("V_MPEG4/MS", "DivX 3"),
        ("A_DTS", "DTS"),
        ("A_TRUEHD", "TrueHD"),
        ("A_MLP", "MLP"),
        ("A_WAVPACK", "WavPack"),
        ("A_TTA", "True Audio"),
        ("A_REAL", "RealAudio"),
    ];
    let found = known.iter().find(|(start, _)| id.starts_with(start));
    match found {
        Some((_, name)) => (*name).to_owned(),
        None => super::avi::printable(id.trim_start_matches(['V', 'A', '_']).as_bytes()),
    }
}
fn colors(bytes: &[u8]) -> Option<Color> {
    let mut c = Color {
        primaries: 2,
        transfer: 2,
        matrix: 2,
        full: false,
    };
    for (id, body) in elements(bytes) {
        let v = u8::try_from(int(body)).unwrap_or(2);
        match id {
            0x55b1 => c.matrix = v,
            0x55b9 => c.full = v == 2,
            0x55ba => c.transfer = v,
            0x55bb => c.primaries = v,
            _ => {}
        }
    }
    let known = [c.primaries, c.transfer, c.matrix].iter().any(|v| *v != 2);
    known.then_some(c)
}

/// One block, which has one or more packets of a track.
#[derive(Default)]
struct Block {
    data: Vec<u8>,
    key: bool,
    lasts: Option<u64>,
}

pub(super) fn read(source: &mut Source<'_>, mux: &mut Mux<'_>) -> Result<(), MediaError> {
    let mut film = Film {
        unit: 1_000_000,
        cluster: 0,
        tracks: Vec::new(),
        waiting: None,
        whole: Vec::new(),
    };
    let read = film.elements(source, mux);
    // The last one still waited for what follows it.
    film.settle(mux)?;
    read
}
struct Film {
    /// Nanoseconds of a tick.
    unit: u64,
    cluster: i64,
    tracks: Vec<Track>,
    waiting: Option<Block>,
    whole: Vec<u8>,
}
impl Film {
    fn elements(&mut self, source: &mut Source<'_>, mux: &mut Mux<'_>) -> Result<(), MediaError> {
        while source.left() > 0 {
            source.go_on()?;
            let (id, size) = element(source)?;
            if matches!(id, SEGMENT | INFO | CLUSTER | GROUP) {
                if id == CLUSTER || id == GROUP {
                    self.settle(mux)?;
                }
                continue;
            }
            let size = size.ok_or(MediaError::Damaged)?;
            let mut small = |most: u64| {
                if size > most {
                    return Err(MediaError::Damaged);
                }
                source.bytes(size)
            };
            match id {
                0x2a_d7b1 => self.unit = int(&small(8)?).clamp(1, 1_000_000_000),
                0xe7 => self.cluster = i64::try_from(int(&small(8)?)).unwrap_or(0),
                TRACKS if self.tracks.is_empty() => {
                    let list = small(MOST)?;
                    let tracks = elements(&list).filter(|v| v.0 == 0xae);
                    self.tracks = tracks.map(|v| Track::read(v.1)).collect();
                    self.tracks.retain(|t| matches!(t.kind, 1 | 2));
                    // No film has so many, and each packet looks for its own.
                    self.tracks.truncate(1000);
                    // Whole ticks where they fit a second.
                    for track in &mut self.tracks {
                        track.open(mux, scale(self.unit));
                    }
                }
                0xa3 => {
                    self.settle(mux)?;
                    let mut data = std::mem::take(&mut self.whole);
                    source.read(size, &mut data)?;
                    let block = Block {
                        key: false,
                        lasts: None,
                        data,
                    };
                    self.put(&block, true, mux)?;
                    self.whole = block.data;
                }
                0xa1 => {
                    self.settle(mux)?;
                    self.waiting = Some(Block {
                        data: source.bytes(size)?,
                        key: true,
                        lasts: None,
                    });
                }
                0x9b => {
                    let lasts = int(&small(8)?);
                    if let Some(block) = &mut self.waiting {
                        block.lasts = Some(lasts);
                    }
                }
                // It needs another picture.
                0xfb => {
                    small(8)?;
                    if let Some(block) = &mut self.waiting {
                        block.key = false;
                    }
                }
                _ => source.skip(size)?,
            }
        }
        Ok(())
    }
    fn settle(&mut self, mux: &mut Mux<'_>) -> Result<(), MediaError> {
        match self.waiting.take() {
            Some(block) => self.put(&block, false, mux),
            None => Ok(()),
        }
    }
    fn put(&self, block: &Block, simple: bool, mux: &mut Mux<'_>) -> Result<(), MediaError> {
        let mut rest = &block.data[..];
        let Some((number, _)) = from_slice(&mut rest, false) else {
            return Ok(());
        };
        let Some(([a, b, flags], rest)) = rest.split_first_chunk::<3>() else {
            return Ok(());
        };
        let Some(track) = self.tracks.iter().find(|t| t.number == number) else {
            return Ok(());
        };
        let key = if simple { flags & 0x80 != 0 } else { block.key };
        let time = self
            .cluster
            .saturating_add(i16::from_be_bytes([*a, *b]).into());
        let ns = i128::from(time) * i128::from(self.unit);
        let ns = i64::try_from(ns).unwrap_or(0);
        let scale = scale(self.unit);
        let ticks = |ns: i64| (i128::from(ns) * i128::from(scale) / 1_000_000_000) as i64;
        let mut whole = Vec::new();
        let mut at = Some(ns);
        for part in unlace(rest, flags >> 1 & 3) {
            let data = if track.prefix.is_empty() && !track.framed || part.is_empty() {
                part
            } else {
                whole.clear();
                if track.framed {
                    whole.extend((part.len() as u32 + 8).to_be_bytes());
                    whole.extend(b"icpf");
                }
                whole.extend(&track.prefix);
                whole.extend(part);
                &whole
            };
            if track.kind == 1 {
                let lasts = match block.lasts {
                    Some(v) => v.saturating_mul(self.unit),
                    None => track.lasts,
                };
                let lasts = u32::try_from(ticks(i64::try_from(lasts).unwrap_or(0))).ok();
                mux.picture(track.stream, data, ticks(ns), Some(key), lasts)?;
            } else {
                mux.sound(track.stream, data, at.take())?;
            }
        }
        Ok(())
    }
}
/// Ticks per second for tracks of pictures.
fn scale(unit: u64) -> u32 {
    match 1_000_000_000 / unit {
        v if 1_000_000_000 % unit == 0 && (600..=1_000_000).contains(&v) => v as u32,
        _ => 1_000_000,
    }
}
/// The packets of a block.
fn unlace(mut data: &[u8], kind: u8) -> Vec<&[u8]> {
    if kind == 0 {
        return vec![data];
    }
    let Some((&count, rest)) = data.split_first() else {
        return vec![];
    };
    data = rest;
    let count = usize::from(count) + 1;
    let mut sizes = Vec::new();
    match kind {
        2 => sizes = vec![data.len() / count; count - 1],
        1 => {
            for _ in 1..count {
                let mut size = 0;
                loop {
                    let Some((&v, rest)) = data.split_first() else {
                        return vec![];
                    };
                    data = rest;
                    size += usize::from(v);
                    if v != 255 {
                        break;
                    }
                }
                sizes.push(size);
            }
        }
        _ => {
            let mut size = 0i64;
            for i in 1..count {
                let Some((v, length)) = from_slice(&mut data, false) else {
                    return vec![];
                };
                // The later ones are differences.
                let v = v as i64;
                size += if i == 1 {
                    v
                } else {
                    v - ((1 << (7 * length - 1)) - 1)
                };
                sizes.push(usize::try_from(size).unwrap_or(usize::MAX));
            }
        }
    }
    let mut out = Vec::new();
    for size in sizes {
        let Some((part, rest)) = data.split_at_checked(size) else {
            return out;
        };
        out.push(part);
        data = rest;
    }
    out.push(data);
    out
}
