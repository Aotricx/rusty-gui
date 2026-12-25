//! What the samples of each codec are called in a QuickTime file, and how long they last.
use super::bits::Bits;
use super::mov::atom;

/// What the file says about colors, as numbers of ITU-T H.273.
#[derive(Clone, Copy, Default)]
pub(super) struct Color {
    pub primaries: u8,
    pub transfer: u8,
    pub matrix: u8,
    pub full: bool,
}

/// Video.
pub(super) enum Pictures {
    /// With its `avcC`.
    Avc(Vec<u8>),
    /// Between start codes, as AVI has it.
    AnnexB(super::annexb::Reader),
    /// With its `hvcC`.
    Hevc(Vec<u8>),
    Vp8,
    Vp9,
    /// With its `av1C`.
    Av1(Vec<u8>),
    /// With its headers, unless they stand before the first picture.
    Mpeg4(Vec<u8>),
    /// Needs nothing but its name.
    Plain([u8; 4]),
}

impl Pictures {
    /// What a person calls those that not every computer plays.
    pub fn name(&self) -> &'static str {
        match self {
            Self::Vp8 => "VP8",
            Self::Vp9 => "VP9",
            Self::Av1(_) => "AV1",
            _ => "these pictures",
        }
    }
}

/// Sound.
pub(super) enum Sounds {
    /// With its `AudioSpecificConfig`.
    Aac(Vec<u8>),
    /// With its `OpusHead`.
    Opus(Vec<u8>),
    /// With its three headers.
    Vorbis(Vec<u8>, Vorbis),
    /// With its `STREAMINFO`.
    Flac(Vec<u8>),
    /// With its cookie.
    Alac(Vec<u8>),
    /// MP3 and its elder brothers.
    Mpeg,
    Ac3,
    Pcm {
        bits: u16,
        float: bool,
        big: bool,
    },
}

/// The start of what describes a picture.
pub(super) fn picture(
    name: &[u8; 4],
    (width, height): (u32, u32),
    (shown_w, shown_h): (u32, u32),
    color: Option<Color>,
    more: &[&[u8]],
) -> Vec<u8> {
    let mut head = vec![0; 78];
    head[7] = 1;
    head[24..26].copy_from_slice(&(width.min(0xffff) as u16).to_be_bytes());
    head[26..28].copy_from_slice(&(height.min(0xffff) as u16).to_be_bytes());
    head[29] = 72;
    head[33] = 72;
    head[41] = 1;
    head[75] = 24;
    head[76..78].copy_from_slice(&[0xff, 0xff]);
    let mut rest = more.concat();
    if let Some(c) = color {
        let of = |v: u8| u16::from(v).to_be_bytes();
        let parts = [of(c.primaries), of(c.transfer), of(c.matrix)].concat();
        rest.extend(atom(b"colr", &[b"nclx", &parts, &[u8::from(c.full) << 7]]));
    }
    // Pixels that are not square.
    let (across, down) = (
        u64::from(shown_w) * u64::from(height),
        u64::from(shown_h) * u64::from(width),
    );
    if across != down && across > 0 && down > 0 {
        let (mut a, mut b) = (across, down);
        while b > 0 {
            (a, b) = (b, a % b);
        }
        let (across, down) = (across / a, down / a);
        if let (Ok(x), Ok(y)) = (u32::try_from(across), u32::try_from(down)) {
            rest.extend(atom(b"pasp", &[&x.to_be_bytes(), &y.to_be_bytes()]));
        }
    }
    atom(name, &[&head, &rest])
}

/// The start of what describes sound.
fn sound(name: &[u8; 4], channels: u16, rate: u32, more: &[&[u8]]) -> Vec<u8> {
    let mut head = vec![0; 28];
    head[7] = 1;
    head[16..18].copy_from_slice(&channels.to_be_bytes());
    head[19] = 16;
    head[24..26].copy_from_slice(&u16::try_from(rate).unwrap_or(0).to_be_bytes());
    // QuickTime's own codecs have a second version, for packets of any size.
    if name == b"vorb" || name[0] == b'.' {
        head[9] = 1;
        head[20..22].copy_from_slice(&[0xff, 0xfe]);
        head.extend([0; 16]);
    }
    atom(name, &[&head, &more.concat()])
}

/// What MPEG-4 calls a decoder configuration.
pub(super) fn esds(kind: u8, stream: u8, config: &[u8]) -> Vec<u8> {
    let part = |tag: u8, parts: &[&[u8]]| {
        let size: usize = parts.iter().map(|p| p.len()).sum();
        let seven = |shift: u32| (size >> shift & 0x7f) as u8;
        let mut out = vec![
            tag,
            seven(21) | 0x80,
            seven(14) | 0x80,
            seven(7) | 0x80,
            seven(0),
        ];
        out.extend(parts.concat());
        out
    };
    let mut decoder = vec![kind, stream << 2 | 1];
    decoder.extend([0; 11]);
    let config = part(5, &[config]);
    let decoder = part(4, &[&decoder, &config]);
    let all = part(3, &[&[0, 1, 0], &decoder, &part(6, &[&[2]])]);
    atom(b"esds", &[&[0; 4], &all])
}

pub(super) fn config(name: &[u8; 4], bytes: &[u8]) -> Vec<u8> {
    atom(name, &[bytes])
}

/// What a VP9 picture says about itself. `None` when it is not one to start with.
pub(super) fn vp9(packet: &[u8]) -> Option<(u8, u8, u8, bool)> {
    let mut b = Bits::new(packet);
    if b.take(2) != 2 {
        return None;
    }
    let profile = b.take(1) | b.take(1) << 1;
    if profile == 3 {
        b.skip(1);
    }
    let (again, inter) = (b.bit(), b.bit());
    b.skip(2);
    if again || inter || b.take(24) != 0x49_8342 {
        return None;
    }
    let depth = match profile {
        0 | 1 => 8,
        _ if b.bit() => 12,
        _ => 10,
    };
    let rgb = b.take(3) == 7;
    let full = rgb || b.bit();
    let chroma = match (rgb, profile % 2 == 1) {
        (true, _) => 3,
        (_, false) => 1,
        _ => match (b.bit(), b.bit()) {
            (true, true) => 1,
            (true, false) => 2,
            _ => 3,
        },
    };
    (!b.over()).then_some((profile as u8, depth, chroma, full))
}
/// The `vpcC` box for it.
pub(super) fn vpcc(
    (profile, depth, chroma, full): (u8, u8, u8, bool),
    (width, height): (u32, u32),
    color: Option<Color>,
) -> Vec<u8> {
    let level = [
        (36_864, 10),
        (73_728, 11),
        (122_880, 20),
        (245_760, 21),
        (552_960, 30),
        (983_040, 31),
        (2_228_224, 40),
        (8_912_896, 50),
    ]
    .iter()
    .find(|(most, _)| u64::from(width) * u64::from(height) <= *most)
    .map_or(60, |(_, level)| *level);
    let c = color.unwrap_or(Color {
        primaries: 2,
        transfer: 2,
        matrix: 2,
        full,
    });
    let bits = depth << 4 | chroma << 1 | u8::from(full);
    let parts = [
        1,
        0,
        0,
        0,
        profile,
        level,
        bits,
        c.primaries,
        c.transfer,
        c.matrix,
        0,
        0,
    ];
    atom(b"vpcC", &[&parts])
}

/// The headers before the first picture of MPEG-4 video, the kind of that picture, which is 0 when
/// it stands alone, and whether any picture of the packet needs more than the simple profile.
pub(super) fn mpeg4(packet: &[u8]) -> (&[u8], Option<u8>, bool) {
    let (mut headers, mut first, mut more) = (packet.len(), None, false);
    for (i, code) in packet.windows(5).enumerate() {
        match code {
            [0, 0, 1, 0xb3, _] => headers = headers.min(i),
            [0, 0, 1, 0xb6, kind] => {
                headers = headers.min(i);
                first = first.or(Some(kind >> 6));
                more |= kind >> 6 > 1;
            }
            _ => {}
        }
    }
    (&packet[..headers], first, more)
}

/// Channels and samples per second of an `AudioSpecificConfig`.
fn aac(config: &[u8]) -> Option<(u16, u32)> {
    let mut b = Bits::new(config);
    if b.take(5) == 31 {
        b.skip(6);
    }
    let rate = match b.take(4) {
        15 => b.take(24),
        i => *RATES.get(i as usize)?,
    };
    let channels = b.take(4) as u16;
    (!b.over() && rate > 0).then_some((if channels == 7 { 8 } else { channels }, rate))
}
const RATES: [u32; 13] = [
    96_000, 88_200, 64_000, 48_000, 44_100, 32_000, 24_000, 22_050, 16_000, 12_000, 11_025, 8_000,
    7_350,
];
/// The configuration of a file that has only the numbers.
pub(super) fn aac_config(kind: u8, rate: u32, channels: u16) -> Vec<u8> {
    let near = |v: &(usize, &u32)| v.1.abs_diff(rate);
    let index = RATES.iter().enumerate().min_by_key(near).map_or(4, |v| v.0) as u16;
    let bits = u16::from(kind) << 11 | index << 7 | channels.min(7) << 3;
    bits.to_be_bytes().to_vec()
}

/// The first four bytes of an MP3 frame, understood.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Mpeg {
    pub layer: u8,
    pub rate: u32,
    pub channels: u16,
    pub samples: u32,
    pub size: usize,
}
pub(super) fn mpeg(b: &[u8]) -> Option<Mpeg> {
    let [0xff, b1, b2, b3, ..] = *b else {
        return None;
    };
    let (version, layer) = (b1 >> 3 & 3, 4 - (b1 >> 1 & 3));
    let (rate, step) = (usize::from(b2 >> 4), usize::from(b2 >> 2 & 3));
    if b1 & 0xe0 != 0xe0 || version == 1 || layer == 4 || step == 3 || rate == 0 || rate == 15 {
        return None;
    }
    const KBPS: [[u32; 14]; 5] = [
        [
            32, 64, 96, 128, 160, 192, 224, 256, 288, 320, 352, 384, 416, 448,
        ],
        [
            32, 48, 56, 64, 80, 96, 112, 128, 160, 192, 224, 256, 320, 384,
        ],
        [
            32, 40, 48, 56, 64, 80, 96, 112, 128, 160, 192, 224, 256, 320,
        ],
        [
            32, 48, 56, 64, 80, 96, 112, 128, 144, 160, 176, 192, 224, 256,
        ],
        [8, 16, 24, 32, 40, 48, 56, 64, 80, 96, 112, 128, 144, 160],
    ];
    let first = version == 3;
    let row = match (first, layer) {
        (true, l) => usize::from(l) - 1,
        (false, 1) => 3,
        _ => 4,
    };
    let bits = KBPS[row][rate - 1] * 1000;
    let hz = [44_100, 48_000, 32_000][step] / [4, 1, 2, 1][usize::from(version)];
    let pad = u32::from(b2 >> 1 & 1);
    let (samples, size) = match layer {
        1 => (384, (12 * bits / hz + pad) * 4),
        3 if !first => (576, 72 * bits / hz + pad),
        _ => (1152, 144 * bits / hz + pad),
    };
    Some(Mpeg {
        layer,
        rate: hz,
        channels: if b3 >> 6 == 3 { 1 } else { 2 },
        samples,
        size: size as usize,
    })
}

/// The start of an AC-3 or E-AC-3 frame, understood.
#[derive(Clone, Copy)]
pub(super) struct Ac3 {
    /// E-AC-3.
    pub enhanced: bool,
    pub rate: u32,
    pub channels: u16,
    pub samples: u32,
    pub size: usize,
    /// The numbers its box repeats.
    fields: [u32; 6],
    dependent: bool,
}
pub(super) fn ac3(frame: &[u8]) -> Option<Ac3> {
    let mut b = Bits::new(frame);
    if b.take(16) != 0x0b77 {
        return None;
    }
    let id = u32::from(*frame.get(5)? >> 3);
    const HZ: [u32; 3] = [48_000, 44_100, 32_000];
    const FULL: [u16; 8] = [2, 1, 2, 3, 3, 4, 4, 5];
    if id <= 10 {
        b.skip(16);
        let (rate, code) = (b.take(2), b.take(6));
        b.skip(5);
        let (mode, layout) = (b.take(3), b.take(3));
        if layout & 1 == 1 && layout != 1 {
            b.skip(2);
        }
        if layout & 4 == 4 {
            b.skip(2);
        }
        if layout == 2 {
            b.skip(2);
        }
        let low = b.take(1);
        const KBPS: [u32; 19] = [
            32, 40, 48, 56, 64, 80, 96, 112, 128, 160, 192, 224, 256, 320, 384, 448, 512, 576, 640,
        ];
        let (hz, bits) = (*HZ.get(rate as usize)?, *KBPS.get(code as usize / 2)?);
        // Words of two bytes in 1536 samples.
        let words = bits * 96_000 / hz + u32::from(rate == 1) * (code & 1);
        return Some(Ac3 {
            enhanced: false,
            rate: hz,
            channels: FULL[layout as usize] + low as u16,
            samples: 1536,
            size: words as usize * 2,
            fields: [rate, id, mode, layout, low, code / 2],
            dependent: false,
        });
    }
    if id > 16 {
        return None;
    }
    let kind = b.take(2);
    b.skip(3);
    let size = (b.take(11) as usize + 1) * 2;
    let rate = b.take(2);
    let (hz, blocks) = if rate == 3 {
        (HZ.get(b.take(2) as usize)? / 2, 6)
    } else {
        (HZ[rate as usize], [1, 2, 3, 6][b.take(2) as usize])
    };
    let (layout, low) = (b.take(3), b.take(1));
    Some(Ac3 {
        enhanced: true,
        rate: hz,
        channels: FULL[layout as usize] + low as u16,
        samples: blocks * 256,
        size,
        fields: [rate, id, 0, layout, low, 0],
        dependent: kind == 1,
    })
}

/// How long the packets of a Vorbis stream last.
pub(super) struct Vorbis {
    short: u32,
    long: u32,
    /// Whether each mode has long blocks.
    modes: Vec<bool>,
    before: u32,
}
impl Vorbis {
    /// Reads the three headers, laced as in Matroska.
    pub fn new(headers: &[u8]) -> Option<Self> {
        let (&count, mut rest) = headers.split_first()?;
        if count != 2 {
            return None;
        }
        let mut sizes = [0; 2];
        for size in &mut sizes {
            loop {
                let (&v, more) = rest.split_first()?;
                rest = more;
                *size += usize::from(v);
                if v != 255 {
                    break;
                }
            }
        }
        let id = rest.get(..sizes[0])?;
        let setup = rest.get(sizes[0].checked_add(sizes[1])?..)?;
        let blocks = *id.get(28)?;
        let (short, long) = (1 << (blocks & 15), 1 << (blocks >> 4));
        // The modes stand at the very end, so the header is read backwards.
        let back: Vec<u8> = setup.iter().rev().copied().collect();
        let mut b = Bits::new(&back);
        while !b.bit() {
            if b.left() < 97 {
                return None;
            }
        }
        let start = b.at();
        let (mut seen, mut count) = (0, 0);
        while b.left() >= 97 && seen < 64 {
            if b.take(8) > 63 || b.take(16) != 0 || b.take(16) != 0 {
                break;
            }
            b.skip(1);
            seen += 1;
            let here = b.at();
            if b.take(6) + 1 == seen {
                count = seen;
            }
            b.go_to(here);
        }
        b.go_to(start);
        let mut modes: Vec<bool> = (0..count)
            .map(|_| {
                b.skip(40);
                b.bit()
            })
            .collect();
        modes.reverse();
        (!modes.is_empty()).then_some(Self {
            short,
            long,
            modes,
            before: 0,
        })
    }
    fn samples(&mut self, packet: &[u8]) -> u32 {
        let first = packet.first().copied().unwrap_or(1);
        if first & 1 == 1 {
            return 0;
        }
        let bits = usize::BITS - (self.modes.len() - 1).leading_zeros();
        let mode = usize::from(first >> 1) & ((1 << bits) - 1);
        let long = self.modes.get(mode).copied().unwrap_or(false);
        let now = if long { self.long } else { self.short };
        // The first packet only fills the overlap, and counts as if there was one before.
        let before = std::mem::replace(&mut self.before, now);
        (if before == 0 { now } else { before } + now) / 4
    }
}

impl Sounds {
    /// How many packets before a place the decoder has to start, below zero.
    pub fn roll(&self) -> i16 {
        match self {
            Self::Aac(_) => -1,
            // 80 ms, in packets of 20.
            Self::Opus(_) => -4,
            _ => 0,
        }
    }
    /// Ticks per second for the track, given what the file says.
    pub fn rate(&self, said: u32) -> u32 {
        let known = match self {
            Self::Aac(config) => aac(config).map(|v| v.1),
            Self::Opus(_) => Some(48_000),
            Self::Vorbis(headers, _) => headers
                .windows(16)
                .find(|w| w.starts_with(b"\x01vorbis"))
                .map(|w| u32::from_le_bytes([w[12], w[13], w[14], w[15]])),
            Self::Flac(info) => Some(Bits::new(info.get(10..).unwrap_or_default()).take(20)),
            _ => None,
        };
        known.filter(|v| *v > 0).unwrap_or(said).clamp(1, 1 << 24)
    }
    /// The description of the track, for which some look at the first packet, and the size of a
    /// sample when all have the same. `None` when the packet is not what it should be.
    pub fn entry(&self, first: &[u8], channels: u16, rate: u32) -> Option<(Vec<u8>, Option<u32>)> {
        let entry = match self {
            Self::Aac(asc) => {
                let (own, _) = aac(asc)?;
                let channels = if own == 0 { channels } else { own };
                sound(b"mp4a", channels, rate, &[&esds(0x40, 5, asc)])
            }
            Self::Opus(head) => {
                let le = |at: usize| Some([*head.get(at + 1)?, *head.get(at)?]);
                let mut own = vec![0, *head.get(9)?];
                own.extend(le(10)?);
                own.extend(le(14)?);
                own.extend(le(12)?);
                own.extend(le(16)?);
                own.extend(head.get(18..)?);
                let channels = u16::from(*head.get(9)?);
                sound(b"Opus", channels, 48_000, &[&atom(b"dOps", &[&own])])
            }
            Self::Vorbis(headers, _) => {
                sound(b"vorb", channels, rate, &[&atom(b"wave", &[headers])])
            }
            Self::Flac(info) => {
                let mut own = vec![0, 0, 0, 0, 0x80, 0, 0, 34];
                own.extend(info.get(..34)?);
                sound(b"fLaC", channels, rate, &[&atom(b"dfLa", &[&own])])
            }
            Self::Alac(cookie) => sound(
                b"alac",
                channels,
                rate,
                &[&atom(b"alac", &[&[0; 4], cookie])],
            ),
            Self::Mpeg => {
                let frame = mpeg(first)?;
                let name = match frame.layer {
                    1 => b".mp1",
                    2 => b".mp2",
                    _ => b".mp3",
                };
                sound(name, frame.channels, frame.rate, &[])
            }
            Self::Ac3 => {
                let frame = ac3(first)?;
                let [rate, id, mode, layout, low, code] = frame.fields;
                if frame.enhanced {
                    // A second part of the packet has the further channels of 7.1.
                    let more = first
                        .get(frame.size..)
                        .and_then(ac3)
                        .is_some_and(|f| f.dependent);
                    let kbps = (first.len() as u32).saturating_mul(8) / frame.samples.max(1)
                        * (frame.rate / 1000);
                    let head = (kbps.min(0x1fff) << 3) as u16;
                    let mut own = head.to_be_bytes().to_vec();
                    let bits = rate << 14 | id << 9 | mode << 4 | layout << 1 | low;
                    own.extend((bits as u16).to_be_bytes());
                    if more {
                        // One part more, with the back channels.
                        own.extend([1 << 1, 1 << 1]);
                    } else {
                        own.push(0);
                    }
                    let own = atom(b"dec3", &[&own]);
                    sound(b"ec-3", frame.channels, frame.rate, &[&own])
                } else {
                    let bits =
                        rate << 22 | id << 17 | mode << 14 | layout << 11 | low << 10 | code << 5;
                    let own = atom(b"dac3", &[&bits.to_be_bytes()[1..]]);
                    sound(b"ac-3", frame.channels, frame.rate, &[&own])
                }
            }
            Self::Pcm { bits, float, big } => {
                let size = u32::from(*bits / 8) * u32::from(channels);
                if size == 0 {
                    return None;
                }
                let flags = u32::from(*float)
                    | u32::from(*big) << 1
                    | u32::from(!float && *bits > 8) << 2
                    | 8;
                let mut head = vec![0; 8];
                head[7] = 1;
                head.extend([0, 2, 0, 0, 0, 0, 0, 0, 0, 3, 0, 16, 0xff, 0xfe, 0, 0]);
                for v in [0x10000, 72] {
                    head.extend(u32::to_be_bytes(v));
                }
                head.extend(f64::from(rate).to_be_bytes());
                for v in [
                    channels.into(),
                    0x7f00_0000,
                    u32::from(*bits),
                    flags,
                    size,
                    1,
                ] {
                    head.extend(u32::to_be_bytes(v));
                }
                // The order of the speakers in WAV files.
                let layout = match channels {
                    6 => Some(121 << 16 | 6u32),
                    8 => Some(188 << 16 | 8),
                    _ => None,
                };
                let layout = layout.map_or(vec![], |tag| {
                    atom(b"chan", &[&[0; 4], &tag.to_be_bytes(), &[0; 8]])
                });
                return Some((atom(b"lpcm", &[&head, &layout]), Some(size)));
            }
        };
        Some((entry, None))
    }
    /// How many ticks a packet lasts.
    pub fn ticks(&mut self, packet: &[u8], channels: u16) -> u32 {
        match self {
            Self::Aac(config) => {
                // A bit after the channels tells of the rare shorter frames.
                let short = config.len() == 2 && config[0] >> 3 == 2 && config[1] & 4 != 0;
                if short { 960 } else { 1024 }
            }
            Self::Opus(_) => opus(packet),
            Self::Vorbis(_, state) => state.samples(packet),
            Self::Flac(info) => flac(packet).unwrap_or_else(|| {
                u32::from(info.get(2).copied().unwrap_or(16)) << 8
                    | u32::from(info.get(3).copied().unwrap_or(0))
            }),
            Self::Alac(cookie) => cookie.get(..4).map_or(4096, |b| {
                u32::from_be_bytes([b[0], b[1], b[2], b[3]]).min(1 << 16)
            }),
            Self::Mpeg => mpeg(packet).map_or(1152, |f| f.samples),
            Self::Ac3 => {
                // Several short frames can make one packet.
                let (mut at, mut ticks) = (0, 0);
                while let Some(frame) = packet.get(at..).and_then(ac3) {
                    if !frame.dependent {
                        ticks += frame.samples;
                    }
                    at += frame.size.max(1);
                }
                if ticks == 0 { 1536 } else { ticks }
            }
            Self::Pcm { bits, .. } => {
                packet.len() as u32 / (u32::from(*bits / 8) * u32::from(channels)).max(1)
            }
        }
    }
}

fn opus(packet: &[u8]) -> u32 {
    let Some(&toc) = packet.first() else { return 0 };
    let config = u32::from(toc >> 3);
    let one = match config {
        0..12 => [480, 960, 1920, 2880][config as usize % 4],
        12..16 => 480 << (config % 2),
        _ => 120 << (config % 4),
    };
    let frames = match toc & 3 {
        0 => 1,
        1 | 2 => 2,
        _ => u32::from(packet.get(1).copied().unwrap_or(0) & 63),
    };
    (one * frames).min(5760)
}

fn flac(frame: &[u8]) -> Option<u32> {
    let [0xff, 0xf8 | 0xf9, sizes, ..] = *frame else {
        return None;
    };
    // The number of the frame is written like a letter of UTF-8.
    let lead = frame.get(4)?.leading_ones() as usize;
    let after = 4 + lead.max(1);
    Some(match u32::from(sizes >> 4) {
        0 => return None,
        1 => 192,
        n @ 2..6 => 576 << (n - 2),
        6 => u32::from(*frame.get(after)?) + 1,
        7 => (u32::from(*frame.get(after)?) << 8 | u32::from(*frame.get(after + 1)?)) + 1,
        n => 256 << (n - 8),
    })
}
