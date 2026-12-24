//! AVI. Read as a flat row of chunks too, so a recording without its index and end plays.
use super::MediaError;
use super::annexb;
use super::codec::{Pictures, Sounds, ac3, mpeg};
use super::mux::{Mux, NO_LANGUAGE, Picture, Sound};
use super::source::Source;

fn le16(b: &[u8], at: usize) -> u16 {
    b.get(at..at + 2)
        .map_or(0, |v| u16::from_le_bytes([v[0], v[1]]))
}
fn le32(b: &[u8], at: usize) -> u32 {
    b.get(at..at + 4)
        .map_or(0, |v| u32::from_le_bytes([v[0], v[1], v[2], v[3]]))
}
/// A name out of a file, safe to show.
pub(super) fn printable(name: &[u8]) -> String {
    let name: String = name
        .iter()
        .take(24)
        .filter(|b| b.is_ascii_graphic())
        .map(|b| char::from(*b))
        .collect();
    if name.is_empty() {
        "an unknown codec".into()
    } else {
        name
    }
}

/// Codec and size of a `BITMAPINFOHEADER`, or the name of a codec without a decoder.
pub(super) fn pictures(info: &[u8]) -> Result<(Pictures, (u32, u32)), String> {
    // A height below zero only says that the lines come from the top.
    let size = (le32(info, 4), (le32(info, 8) as i32).unsigned_abs());
    let four = info.get(16..20).unwrap_or_default();
    let extra = info.get(40..).unwrap_or_default();
    let upper = four.to_ascii_uppercase();
    let codec = match &upper[..] {
        b"H264" | b"X264" | b"AVC1" | b"DAVC" | b"VSSH" => {
            Pictures::AnnexB(annexb::Reader::new(extra))
        }
        b"XVID" | b"DIVX" | b"DX50" | b"FMP4" | b"MP4V" | b"3IV2" | b"M4S2" | b"MP4S" => {
            Pictures::Mpeg4(Vec::new())
        }
        b"MJPG" | b"JPEG" => Pictures::Plain(*b"jpeg"),
        b"DIV3" | b"DIV4" | b"DIV5" | b"MP43" | b"MP42" | b"MP41" | b"MPG4" | b"COL1" => {
            return Err("DivX 3".into());
        }
        b"WMV1" | b"WMV2" | b"WMV3" | b"WVC1" => return Err("Windows Media Video".into()),
        b"CVID" => return Err("Cinepak".into()),
        b"IV31" | b"IV32" | b"IV41" | b"IV50" => return Err("Indeo".into()),
        b"VP80" => return Err("VP8".into()),
        b"VP60" | b"VP61" | b"VP62" | b"VP6F" => return Err("VP6".into()),
        _ => return Err(printable(four)),
    };
    Ok((codec, size))
}
/// A `WAVEFORMATEX`, understood.
pub(super) struct Wave {
    pub codec: Sounds,
    rate: u32,
    channels: u16,
}
pub(super) fn sounds(info: &[u8]) -> Result<Wave, String> {
    let (channels, rate, bits) = (le16(info, 2), le32(info, 4), le16(info, 14));
    let tag = match le16(info, 0) {
        0xfffe => le16(info, 24),
        tag => tag,
    };
    let codec = match tag {
        1 | 3 => Sounds::Pcm {
            bits,
            float: tag == 3,
            big: false,
        },
        0x50 | 0x55 => Sounds::Mpeg,
        0x2000 => Sounds::Ac3,
        0xff if info.len() >= 20 => Sounds::Aac(info[18..].to_vec()),
        0x2001 => return Err("DTS".into()),
        2 | 0x11 => return Err("ADPCM".into()),
        6 | 7 => return Err("G.711".into()),
        0x160..=0x163 => return Err("Windows Media Audio".into()),
        tag => return Err(format!("sound of kind {tag:#x}")),
    };
    Ok(Wave {
        codec,
        rate,
        channels,
    })
}

/// Finds whole packets in sound that is cut anywhere.
#[derive(Default)]
struct Cutter {
    rest: Vec<u8>,
}
impl Cutter {
    /// The next whole packet. At the end of the file `last` lets the last one out.
    fn next(&mut self, at: &mut usize, last: bool) -> Option<std::ops::Range<usize>> {
        let size = |b: &[u8]| mpeg(b).map(|f| f.size).or_else(|| ac3(b).map(|f| f.size));
        loop {
            let rest = &self.rest[*at..];
            if rest.len() < 8 {
                return None;
            }
            match size(rest).filter(|v| *v > 0) {
                Some(size) if last && rest.len() < size => return None,
                // Wait until the next one is there too.
                Some(size) if !last && rest.len() < size + 8 => return None,
                Some(whole) if last && rest.len() < whole + 8 || size(&rest[whole..]).is_some() => {
                    let from = *at;
                    *at += whole;
                    return Some(from..*at);
                }
                _ => *at += 1,
            }
        }
    }
}

struct Stream {
    to: usize,
    picture: bool,
    /// Ticks of a picture.
    step: u32,
    count: i64,
    cutter: Option<Cutter>,
    /// Where the first sound belongs.
    start: Option<i64>,
}

/// Whether the player of the system reads the file itself: motion JPEG with plain sound.
pub(super) fn plays(source: &mut Source<'_>) -> bool {
    let mut kinds = Vec::new();
    let mut header = Vec::new();
    while let Ok((name, size)) = chunk(source) {
        match &name {
            b"RIFF" | b"LIST" => {
                if source.array::<4>().ok().as_ref() == Some(b"movi") {
                    break;
                }
            }
            b"strh" | b"strf" if size <= 1 << 16 => {
                let Ok(body) = source.bytes(size) else { break };
                if name == *b"strh" {
                    header = body;
                } else if header.starts_with(b"vids") {
                    kinds.push(matches!(pictures(&body), Ok((Pictures::Plain(_), _))));
                } else if header.starts_with(b"auds") {
                    kinds.push(le16(&body, 0) == 1);
                }
                if source.skip(size & 1).is_err() {
                    break;
                }
            }
            _ => {
                if source.skip(size + (size & 1)).is_err() {
                    break;
                }
            }
        }
    }
    !kinds.is_empty() && kinds.iter().all(|v| *v)
}
fn chunk(source: &mut Source<'_>) -> Result<([u8; 4], u64), MediaError> {
    let head = source.array::<8>()?;
    let [a, b, c, d, ..] = head;
    Ok(([a, b, c, d], le32(&head, 4).into()))
}

pub(super) fn read(source: &mut Source<'_>, mux: &mut Mux<'_>) -> Result<(), MediaError> {
    let mut streams: Vec<Stream> = Vec::new();
    let mut header = Vec::new();
    let mut data = Vec::new();
    let mut packets = || -> Result<(), MediaError> {
        while source.left() >= 8 {
            source.go_on()?;
            let (name, size) = chunk(source)?;
            let after = source.at() + size + (size & 1);
            match &name {
                // What is in them follows, whatever they say of their size.
                b"RIFF" | b"LIST" => {
                    let kind = source.array::<4>()?;
                    if matches!(&kind, b"INFO" | b"odml" | b"ncdt") {
                        source.go_to(after)?;
                    }
                    continue;
                }
                b"strh" => source.read(size.min(1 << 10), &mut header)?,
                // Two digits name them.
                b"strf" if streams.len() < 100 => {
                    source.read(size.min(1 << 20), &mut data)?;
                    streams.push(open(&header, &data, mux));
                }
                [a @ b'0'..=b'9', b @ b'0'..=b'9', kind @ ..] if kind != b"pc" => {
                    let index = usize::from(a - b'0') * 10 + usize::from(b - b'0');
                    if let Some(stream) = streams.get_mut(index) {
                        source.read(size, &mut data)?;
                        put(stream, &data, mux)?;
                    }
                }
                _ => {}
            }
            source.go_to(after)?;
        }
        Ok(())
    };
    let read = packets();
    for stream in &mut streams {
        if let Some(mut cutter) = stream.cutter.take() {
            let mut at = 0;
            while let Some(packet) = cutter.next(&mut at, true) {
                mux.sound(stream.to, &cutter.rest[packet], None)?;
            }
        }
    }
    read
}
fn open(header: &[u8], info: &[u8], mux: &mut Mux<'_>) -> Stream {
    let (step, rate) = match (le32(header, 20), le32(header, 24)) {
        (0, _) | (_, 0) => (1, 25),
        // A scale beyond what sound needs only makes numbers large.
        (step, rate) if rate > 1_000_000 => {
            let rate = f64::from(rate) / f64::from(step);
            (1000, ((rate * 1000.) as u32).clamp(1000, 1_000_000))
        }
        (step, rate) => (step.min(rate.saturating_mul(3600)), rate),
    };
    let mut stream = Stream {
        to: usize::MAX,
        picture: false,
        step,
        count: le32(header, 28).min(1 << 20).into(),
        cutter: None,
        start: None,
    };
    if header.starts_with(b"vids") {
        stream.picture = true;
        stream.to = match pictures(info) {
            Ok((codec, size)) => mux.pictures(Picture {
                codec,
                size,
                shown: size,
                turn: 0,
                scale: rate,
                color: None,
                language: NO_LANGUAGE,
                unordered: true,
            }),
            Err(name) => mux.none(true, &name),
        };
    } else if header.starts_with(b"auds") {
        let ns = stream.count * 1_000_000_000 / i64::from(rate) * i64::from(step.min(1 << 10));
        stream.start = Some(ns.clamp(0, 1 << 42));
        stream.to = match sounds(info) {
            Ok(wave) => {
                if matches!(wave.codec, Sounds::Mpeg | Sounds::Ac3) {
                    stream.cutter = Some(Cutter::default());
                }
                mux.sounds(Sound {
                    codec: wave.codec,
                    rate: wave.rate,
                    channels: wave.channels,
                    delay: 0,
                    language: NO_LANGUAGE,
                })
            }
            Err(name) => mux.none(false, &name),
        };
    }
    stream
}
fn put(stream: &mut Stream, data: &[u8], mux: &mut Mux<'_>) -> Result<(), MediaError> {
    if stream.to == usize::MAX {
        return Ok(());
    }
    if stream.picture {
        // An empty one shows the last picture again.
        let time = stream.count * i64::from(stream.step);
        stream.count += 1;
        return mux.picture(stream.to, data, time, None, Some(stream.step));
    }
    let Some(cutter) = &mut stream.cutter else {
        return mux.sound(stream.to, data, stream.start.take());
    };
    cutter.rest.extend(data);
    let mut at = 0;
    while let Some(packet) = cutter.next(&mut at, false) {
        mux.sound(stream.to, &cutter.rest[packet], stream.start.take())?;
    }
    cutter.rest.drain(..at);
    Ok(())
}
