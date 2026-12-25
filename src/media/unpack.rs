//! Takes MP4 files apart whose pictures have to be coded again. Their sound goes on as it is,
//! with the description it has. Also those in fragments, as browsers and downloaders write them.
use super::MediaError;
use super::codec::Pictures;
use super::mux::{Mux, NO_LANGUAGE, Picture};
use super::source::Source;
use std::collections::HashMap;

/// The most samples of one file, as for the new one.
const MOST: usize = 1 << 24;

/// The boxes in `bytes`, as far as they are whole.
fn boxes(mut bytes: &[u8]) -> impl Iterator<Item = (&[u8; 4], &[u8])> {
    std::iter::from_fn(move || {
        let (size, name) = (n32(bytes, 0)? as usize, bytes.get(4..8)?.try_into().ok()?);
        let (size, head) = match size {
            0 => (bytes.len(), 8),
            1 => (usize::try_from(n64(bytes, 8)?).ok()?, 16),
            size => (size, 8),
        };
        let body = bytes.get(head..size)?;
        bytes = &bytes[size..];
        Some((name, body))
    })
}
fn inside<'a>(mut from: &'a [u8], path: &[&[u8; 4]]) -> Option<&'a [u8]> {
    for name in path {
        from = boxes(from).find(|b| b.0 == *name)?.1;
    }
    Some(from)
}
fn n32(b: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_be_bytes(b.get(at..at + 4)?.try_into().ok()?))
}
fn n64(b: &[u8], at: usize) -> Option<u64> {
    Some(u64::from_be_bytes(b.get(at..at + 8)?.try_into().ok()?))
}
/// The rows of a table: a version, how many there are, and then `N` numbers each.
fn rows<const N: usize>(table: &[u8]) -> impl Iterator<Item = [u32; N]> {
    let count = n32(table, 4).unwrap_or(0) as usize;
    let rows = table.get(8..).unwrap_or_default().chunks_exact(4 * N);
    rows.take(count)
        .map(|row| std::array::from_fn(|i| n32(row, i * 4).unwrap_or(0)))
}

/// One packet, or a run of plain sound.
struct Sample {
    at: u64,
    size: u32,
    /// In ticks: when it is decoded, how much later it is shown, and how long it lasts.
    time: i64,
    later: i32,
    lasts: u32,
}
struct Track {
    id: u32,
    stream: usize,
    picture: bool,
    samples: Vec<Sample>,
    /// Ticks between its times and those of the film.
    shift: i64,
    /// The end of the last sample.
    end: i64,
    /// Length and size of a sample in a fragment that does not say.
    usual: [u32; 2],
}

/// How far the film waits for the track, and where in the track it starts, both in its ticks.
fn edit(trak: &[u8], scale: u32, movie: u32) -> (i64, i64) {
    let Some(list) = inside(trak, &[b"edts", b"elst"]) else {
        return (0, 0);
    };
    let (long, mut wait) = (list.first() == Some(&1), 0);
    for i in 0..n32(list, 4).unwrap_or(0).min(8) as usize {
        let row = if long {
            n64(list, 8 + i * 20).zip(n64(list, 16 + i * 20).map(|v| v as i64))
        } else {
            let of = |at| n32(list, at);
            of(8 + i * 12)
                .map(u64::from)
                .zip(of(12 + i * 12).map(|v| i64::from(v as i32)))
        };
        match row {
            Some((lasts, -1)) => {
                let ticks = u128::from(lasts) * u128::from(scale) / u128::from(movie.max(1));
                wait += i64::try_from(ticks).unwrap_or(0).min(1 << 40);
            }
            Some((_, from)) => return (wait, from.clamp(0, 1 << 40)),
            None => break,
        }
    }
    (wait, 0)
}

/// Reads one track and gives it to `mux`. The number is the one of its name in the file.
fn track(trak: &[u8], movie: u32, mux: &mut Mux<'_>) -> Option<Track> {
    let head = inside(trak, &[b"tkhd"])?;
    let long = usize::from(head.first() == Some(&1));
    let id = n32(head, [12, 20][long])?;
    let media = inside(trak, &[b"mdia"])?;
    let kind = inside(media, &[b"hdlr"])?.get(8..12)?;
    let about = inside(media, &[b"mdhd"])?;
    let long = usize::from(about.first() == Some(&1));
    let scale = n32(about, [12, 20][long])?.max(1);
    let letters = n32(about, [20, 32][long])? >> 16;
    let mut language = [10, 5, 0].map(|by| (letters >> by & 31) as u8 + 0x60);
    if !language.iter().all(u8::is_ascii_lowercase) {
        language = NO_LANGUAGE;
    }
    let tables = inside(media, &[b"minf", b"stbl"])?;
    let list = inside(tables, &[b"stsd"])?.get(8..)?;
    let entry = list.get(..n32(list, 0)? as usize)?;
    let name: [u8; 4] = entry.get(4..8)?.try_into().ok()?;
    let (wait, from) = edit(trak, scale, movie);
    let sizes = inside(tables, &[b"stsz"]).unwrap_or_default();
    let fixed = n32(sizes, 4).filter(|v| *v > 0);
    let picture = kind == b"vide";
    let stream = if picture {
        let part = |name| inside(entry.get(86..)?, &[name]);
        let codec = match &name {
            b"vp08" => Pictures::Vp8,
            b"av01" => Pictures::Av1(part(b"av1C")?.to_vec()),
            _ => return None,
        };
        let half = |at| {
            Some(u32::from(u16::from_be_bytes(
                entry.get(at..at + 2)?.try_into().ok()?,
            )))
        };
        let size = (half(32)?, half(34)?);
        let pixel = part(b"pasp").and_then(|p| Some((n32(p, 0)?, n32(p, 4)?)));
        let shown = match pixel {
            Some((x, y)) if x > 0 && y > 0 => {
                let wide = u64::from(size.0) * u64::from(x) / u64::from(y);
                (u32::try_from(wide).unwrap_or(size.0), size.1)
            }
            _ => size,
        };
        // The first two numbers of what turns the picture.
        let turn = match (
            n32(head, head.len() - 44)?,
            n32(head, head.len() - 40)? as i32,
        ) {
            (0, v) if v > 0 => 1,
            (0, v) if v < 0 => 3,
            (v, _) if (v as i32) < 0 => 2,
            _ => 0,
        };
        let color = part(b"colr").filter(|c| c.starts_with(b"nclx") && c.len() > 10);
        mux.pictures(Picture {
            codec,
            size,
            shown,
            turn,
            scale,
            color: color.map(|c| super::codec::Color {
                primaries: c[5],
                transfer: c[7],
                matrix: c[9],
                full: c[10] >> 7 == 1,
            }),
            language,
            unordered: false,
        })
    } else if kind == b"soun" {
        let mut entry = entry.to_vec();
        let named: &[u8; 4] = match &name {
            b"mp4a" if super::mp4::is_mp3(&entry) => b".mp3",
            b"mp4a" | b".mp3" | b"Opus" | b"fLaC" | b"alac" | b"ac-3" | b"ec-3" | b"lpcm"
            | b"sowt" | b"twos" | b"ulaw" | b"alaw" => &name,
            b"dtsc" | b"dtsh" | b"dtsl" | b"dtse" => {
                mux.none(false, "DTS");
                return None;
            }
            other => {
                mux.none(false, &super::avi::printable(other));
                return None;
            }
        };
        entry[4..8].copy_from_slice(named);
        let roll = match named {
            b"mp4a" => -1,
            b"Opus" => -4,
            _ => 0,
        };
        let lead = u32::try_from(from).unwrap_or(0);
        mux.described(entry, scale, fixed, (lead, roll), language)
    } else {
        return None;
    };
    let mut track = Track {
        id,
        stream,
        picture,
        samples: Vec::new(),
        shift: if picture { wait - from } else { wait },
        end: 0,
        usual: [0; 2],
    };
    track.tables(tables, sizes, fixed);
    Some(track)
}
impl Track {
    /// The samples the tables list, which are none when all are in fragments.
    fn tables(&mut self, tables: &[u8], sizes: &[u8], fixed: Option<u32>) {
        let table = |name| inside(tables, &[name]).unwrap_or_default();
        let count = n32(sizes, 8).unwrap_or(0) as usize;
        let mut sizes = sizes.get(12..).unwrap_or_default().chunks_exact(4);
        let mut lengths = rows::<2>(table(b"stts"));
        let mut length = (0, 0);
        let mut laters = rows::<2>(table(b"ctts"));
        let mut later = (0, 0);
        let mut left = count;
        let mut groups = rows::<3>(table(b"stsc")).peekable();
        let mut group = 0;
        let small = rows::<1>(table(b"stco")).map(|[at]| u64::from(at));
        let large = rows::<2>(table(b"co64")).map(|[a, b]| u64::from(a) << 32 | u64::from(b));
        // The next of a table that says how many samples have the same number.
        let next = |now: &mut (u32, u32), rows: &mut dyn Iterator<Item = [u32; 2]>| {
            while now.0 == 0 {
                let Some([n, value]) = rows.next() else {
                    return now.1;
                };
                *now = (n, value);
            }
            now.0 -= 1;
            now.1
        };
        for (chunk, mut at) in small.chain(large).enumerate() {
            while let Some([_, n, _]) = groups.next_if(|g| g[0] as usize <= chunk + 1) {
                group = n as usize;
            }
            let here = group.min(left);
            if here == 0 || self.samples.len() >= MOST {
                break;
            }
            left -= here;
            // Plain sound has a sample for every tick, so a run of them counts as one.
            if let (Some(size), false) = (fixed, self.picture) {
                let lasts = next(&mut length, &mut lengths).max(1);
                let Some(all) = u32::try_from(here).ok().and_then(|n| n.checked_mul(size)) else {
                    break;
                };
                self.push(at, all, 0, lasts, here as i64);
                continue;
            }
            for _ in 0..here {
                let own = || sizes.next().and_then(|v| n32(v, 0));
                let Some(size) = fixed.or_else(own) else {
                    return;
                };
                let lasts = next(&mut length, &mut lengths);
                let later = next(&mut later, &mut laters);
                self.push(at, size, later as i32, lasts, 1);
                at = at.saturating_add(size.into());
            }
        }
    }
    fn push(&mut self, at: u64, size: u32, later: i32, lasts: u32, times: i64) {
        self.samples.push(Sample {
            at,
            size,
            time: self.end,
            later,
            lasts,
        });
        let after = i64::from(lasts).saturating_mul(times);
        self.end = self.end.saturating_add(after);
    }
    /// The samples of one `traf`. `start` is where its `moof` stands.
    fn fragment(&mut self, traf: &[u8], start: u64) -> Option<()> {
        let head = inside(traf, &[b"tfhd"])?;
        let flags = n32(head, 0)?;
        let mut at = 8;
        let mut field = |flag: u32, size: usize| {
            let here = at;
            if flags & flag != 0 {
                at += size;
            }
            (flags & flag != 0).then_some(here)
        };
        let base = field(1, 8).and_then(|at| n64(head, at)).unwrap_or(start);
        field(2, 4);
        let lasts = field(8, 4).and_then(|at| n32(head, at));
        let size = field(16, 4).and_then(|at| n32(head, at));
        let (lasts, size) = (
            lasts.unwrap_or(self.usual[0]),
            size.unwrap_or(self.usual[1]),
        );
        if let Some(time) = inside(traf, &[b"tfdt"]) {
            self.end = match time.first() {
                Some(1) => n64(time, 4)? as i64,
                _ => n32(time, 4)?.into(),
            };
        }
        let mut place = base;
        for (_, run) in boxes(traf).filter(|b| b.0 == b"trun") {
            let flags = n32(run, 0)?;
            let count = n32(run, 4)? as usize;
            let mut rest = run.get(8..)?;
            let mut take = |on: u32| {
                if flags & on == 0 {
                    return None;
                }
                let v = n32(rest, 0)?;
                rest = &rest[4..];
                Some(v)
            };
            if let Some(by) = take(1) {
                place = base.saturating_add_signed((by as i32).into());
            }
            take(4);
            // Without a number of its own a sample still takes a byte of the file.
            for _ in 0..count.min(MOST - self.samples.len().min(MOST)) {
                let own = [take(0x100), take(0x200), take(0x400), take(0x800)];
                let size = own[1].unwrap_or(size);
                if flags & 0x200 != 0 && own[1].is_none() || size == 0 {
                    break;
                }
                let later = own[3].unwrap_or(0) as i32;
                self.push(place, size, later, own[0].unwrap_or(lasts), 1);
                place = place.saturating_add(size.into());
            }
        }
        Some(())
    }
}

pub(super) fn read(source: &mut Source<'_>, mux: &mut Mux<'_>) -> Result<(), MediaError> {
    let mut tracks: Vec<Track> = Vec::new();
    // The head may stand at the end, and fragments anywhere.
    while source.left() >= 8 {
        source.go_on()?;
        let at = source.at();
        let [a, b, c, d, name @ ..] = source.array::<8>()?;
        let mut size = u64::from(u32::from_be_bytes([a, b, c, d]));
        let mut head = 8;
        if size == 1 && source.left() >= 8 {
            (size, head) = (u64::from_be_bytes(source.array::<8>()?), 16);
        }
        if size == 0 {
            size = source.left() + head;
        }
        let body = size.saturating_sub(head).min(source.left());
        match &name {
            b"moov" if tracks.is_empty() => {
                let moov = source.bytes(body)?;
                let movie = inside(&moov, &[b"mvhd"]).unwrap_or_default();
                let long = usize::from(movie.first() == Some(&1));
                let movie = n32(movie, [12, 20][long]).unwrap_or(0);
                let own = boxes(&moov).filter(|b| b.0 == b"trak");
                tracks = own.filter_map(|b| track(b.1, movie, mux)).collect();
                let usual = inside(&moov, &[b"mvex"]).unwrap_or_default();
                let usual: HashMap<u32, [u32; 2]> = boxes(usual)
                    .filter(|b| b.0 == b"trex")
                    .filter_map(|(_, b)| Some((n32(b, 4)?, [n32(b, 12)?, n32(b, 16)?])))
                    .collect();
                for t in &mut tracks {
                    t.usual = usual.get(&t.id).copied().unwrap_or_default();
                }
            }
            b"moof" => {
                let moof = source.bytes(body)?;
                for (_, traf) in boxes(&moof).filter(|b| b.0 == b"traf") {
                    let id = inside(traf, &[b"tfhd"]).and_then(|h| n32(h, 4));
                    if let Some(t) = tracks.iter_mut().find(|t| Some(t.id) == id) {
                        t.fragment(traf, at);
                    }
                }
            }
            _ => {}
        }
        if source.go_to(at.saturating_add(size.max(8))).is_err() {
            break;
        }
    }
    // Every track in its own order, and what lies first in the file first.
    let mut next = vec![0; tracks.len()];
    let mut data = Vec::new();
    loop {
        let ahead = |i: &usize| tracks[*i].samples.get(next[*i]).map(|s| s.at);
        let first = (0..tracks.len()).filter(|i| ahead(i).is_some());
        let Some(i) = first.min_by_key(ahead) else {
            return Ok(());
        };
        let (track, sample) = (&tracks[i], &tracks[i].samples[next[i]]);
        next[i] += 1;
        source.go_on()?;
        source.go_to(sample.at)?;
        source.read(sample.size.into(), &mut data)?;
        let time = sample.time.saturating_add(track.shift);
        if track.picture {
            let time = time.saturating_add(sample.later.into());
            mux.picture(track.stream, &data, time, None, Some(sample.lasts))?;
        } else {
            mux.packet(track.stream, &data, sample.lasts, time)?;
        }
    }
}
