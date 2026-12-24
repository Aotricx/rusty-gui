//! Writes a QuickTime file: the samples first, as they come, and then the tables that find them.
use super::{MediaError, Output};
use std::io::{BufWriter, Seek, SeekFrom, Write};

/// Ticks per second of the whole movie.
const MOVIE: u32 = 1000;
/// The most samples of one file. A day of film at 60 pictures a second has a third of them.
const MOST: usize = 1 << 24;
/// Bytes that lie together before the table gets a new entry.
const CHUNK: u64 = 1 << 20;
const UNTURNED: [i32; 4] = [1, 0, 0, 1];

/// One box: its name and what is in it.
pub(super) fn atom(name: &[u8; 4], parts: &[&[u8]]) -> Vec<u8> {
    let size = 8 + parts.iter().map(|p| p.len()).sum::<usize>();
    let mut out = Vec::with_capacity(size);
    // Every box but the one of the samples is made in memory, far below 4 GiB.
    out.extend((size as u32).to_be_bytes());
    out.extend(name);
    for part in parts {
        out.extend(*part);
    }
    out
}
fn numbers(values: impl IntoIterator<Item = u32>) -> Vec<u8> {
    values.into_iter().flat_map(u32::to_be_bytes).collect()
}

/// Equal neighbors as one entry.
#[derive(Default)]
struct Runs(Vec<(u32, u32)>);
impl Runs {
    fn push(&mut self, count: u32, value: u32) {
        match self.0.last_mut() {
            Some((n, last)) if *last == value && n.checked_add(count).is_some() => *n += count,
            _ => self.0.push((count, value)),
        }
    }
    fn table(&self) -> Vec<u8> {
        let mut out = numbers([0, self.0.len() as u32]);
        out.extend(numbers(self.0.iter().flat_map(|(n, v)| [*n, *v])));
        out
    }
}

/// How a track looks to the player.
pub(super) struct Look {
    pub picture: bool,
    /// Ticks per second.
    pub scale: u32,
    /// The size the pictures are shown in.
    pub size: (u32, u32),
    /// Quarter turns clockwise.
    pub turn: u8,
    /// Three letters, such as `eng`.
    pub language: [u8; 3],
    /// Ticks at the start that are decoded and not played.
    pub lead: u32,
    /// How many packets sooner a decoder has to start, below zero.
    pub roll: i16,
}

struct Track {
    look: Look,
    /// What the samples are, once it is known.
    entry: Vec<u8>,
    sizes: Vec<u32>,
    /// All samples have this size, such as those of plain sound.
    fixed: Option<u32>,
    count: u32,
    /// Pictures: when each is shown. Sound has only how long each lasts.
    times: Vec<i64>,
    last: Option<u32>,
    lengths: Runs,
    total: u64,
    /// Where sound is missing: after how many ticks, and for how many.
    holes: Vec<(u64, u64)>,
    missing: u64,
    start: Option<i64>,
    keys: Vec<u32>,
    chunks: Vec<(u64, u32)>,
    chunk: u64,
}

pub(super) struct Writer<'a> {
    out: BufWriter<&'a mut dyn Output>,
    at: u64,
    tracks: Vec<Track>,
    last: usize,
    samples: usize,
}
impl<'a> Writer<'a> {
    pub fn new(out: &'a mut dyn Output) -> Result<Self, MediaError> {
        let mut out = BufWriter::with_capacity(1 << 18, out);
        // The name of the format is only known at the end.
        let mut start = atom(b"ftyp", &[&[0; 12]]);
        start.extend(numbers([1]));
        start.extend(b"mdat");
        start.extend([0; 8]);
        out.write_all(&start)?;
        Ok(Self {
            out,
            at: start.len() as u64,
            tracks: Vec::new(),
            last: usize::MAX,
            samples: 0,
        })
    }
    pub fn track(&mut self, look: Look) -> usize {
        self.tracks.push(Track {
            look,
            entry: Vec::new(),
            sizes: Vec::new(),
            fixed: None,
            count: 0,
            times: Vec::new(),
            last: None,
            lengths: Runs::default(),
            total: 0,
            holes: Vec::new(),
            missing: 0,
            start: None,
            keys: Vec::new(),
            chunks: Vec::new(),
            chunk: 0,
        });
        self.tracks.len() - 1
    }
    pub fn describe(&mut self, track: usize, entry: Vec<u8>, fixed: Option<u32>) {
        self.tracks[track].entry = entry;
        self.tracks[track].fixed = fixed;
    }
    fn append(&mut self, track: usize, data: &[u8]) -> Result<(), MediaError> {
        self.samples += 1;
        if self.samples > MOST {
            return Err(MediaError::Damaged);
        }
        let new = std::mem::replace(&mut self.last, track) != track;
        let t = &mut self.tracks[track];
        if new || t.chunk > CHUNK {
            t.chunks.push((self.at, t.count));
            t.chunk = 0;
        }
        t.chunk += data.len() as u64;
        match t.fixed {
            Some(size) => t.count += data.len() as u32 / size.max(1),
            None => {
                t.sizes.push(data.len() as u32);
                t.count += 1;
            }
        }
        self.out.write_all(data)?;
        self.at += data.len() as u64;
        Ok(())
    }
    /// Adds a picture shown at `time`. `lasts` matters for the last one.
    pub fn picture(
        &mut self,
        track: usize,
        data: &[u8],
        time: i64,
        key: bool,
        lasts: Option<u32>,
    ) -> Result<usize, MediaError> {
        self.append(track, data)?;
        let t = &mut self.tracks[track];
        t.times.push(time);
        t.last = lasts;
        if key {
            t.keys.push(t.count);
        }
        Ok(t.times.len() - 1)
    }
    pub fn show_at(&mut self, track: usize, sample: usize, time: i64) {
        self.tracks[track].times[sample] = time;
    }
    /// Adds sound that lasts `ticks`. `at` is where its first belongs in the film.
    pub fn sound(
        &mut self,
        track: usize,
        data: &[u8],
        ticks: u32,
        at: Option<i64>,
    ) -> Result<(), MediaError> {
        let t = &mut self.tracks[track];
        if let Some(at) = at {
            let start = *t.start.get_or_insert(at);
            // Times are rounded to milliseconds, so only a real hole counts.
            let gap = at.saturating_sub(start).saturating_sub(t.played() as i64);
            if gap > i64::from(t.look.scale) / 10 {
                t.holes.push((t.total, gap as u64));
                t.missing = t.missing.saturating_add(gap as u64);
            }
        }
        match t.fixed {
            Some(size) => t.lengths.push(data.len() as u32 / size.max(1), 1),
            None => t.lengths.push(1, ticks),
        }
        t.total += u64::from(ticks);
        self.append(track, data)
    }
    /// Writes the tables. `on` are the tracks that play at first.
    pub fn finish(mut self, on: &[usize]) -> Result<(), MediaError> {
        let end = self.at;
        // Plain sound and Vorbis are only read in a file named QuickTime, and in one named MPEG-4
        // Vorbis makes the reader of macOS wait forever. AAC, Opus and lossless sound need the
        // latter. Only one sound plays, so it decides, and others of the wrong kind stay out.
        let classic = |t: &Track| matches!(t.entry.get(4..8), Some(b"vorb" | b"lpcm"));
        let old = on.iter().any(|i| classic(&self.tracks[*i]));
        let tracks: Vec<Table> = self
            .tracks
            .iter()
            .enumerate()
            .filter(|(i, t)| {
                let same = t.look.picture || on.contains(i) || classic(t) == old && !old;
                t.count > 0 && !t.entry.is_empty() && same
            })
            .map(|(i, t)| t.table(on.contains(&i)))
            .collect();
        // Whatever comes first starts the film.
        let first = tracks.iter().map(|t| t.start_ms).min().unwrap_or(0);
        let mut length = 0;
        let mut moov = Vec::new();
        for (i, table) in tracks.iter().enumerate() {
            let wait = u32::try_from(table.start_ms - first).unwrap_or(u32::MAX);
            length = length.max(wait.saturating_add(table.length_ms));
            moov.extend(table.trak(i as u32 + 1, wait));
        }
        let mut movie = numbers([0, 0, 0, MOVIE, length, 0x10000]);
        movie.extend([1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
        movie.extend(matrix(UNTURNED, (0, 0)));
        movie.extend([0; 24]);
        movie.extend(numbers([tracks.len() as u32 + 1]));
        let movie = atom(b"mvhd", &[&movie]);
        self.out.write_all(&atom(b"moov", &[&movie, &moov]))?;
        self.out.seek(SeekFrom::Start(28))?;
        self.out.write_all(&(end - 20).to_be_bytes())?;
        let brand: &[u8; 4] = if old { b"qt  " } else { b"mp42" };
        for at in [8, 16] {
            self.out.seek(SeekFrom::Start(at))?;
            self.out.write_all(brand)?;
        }
        self.out.flush()?;
        Ok(())
    }
}

fn tick(v: u64) -> u32 {
    u32::try_from(v).unwrap_or(u32::MAX)
}
fn matrix([a, b, c, d]: [i32; 4], (x, y): (u32, u32)) -> Vec<u8> {
    let one = |v: i32| (v << 16) as u32;
    numbers([
        one(a),
        one(b),
        0,
        one(c),
        one(d),
        0,
        x << 16,
        y << 16,
        1 << 30,
    ])
}

/// A finished track.
struct Table<'a> {
    track: &'a Track,
    on: bool,
    lengths: Runs,
    shifts: Option<Runs>,
    total: u64,
    /// Ticks before the first picture that is shown.
    lead: u32,
    start_ms: i64,
    length_ms: u32,
}
impl Track {
    /// Ticks from the first sound to the end of the last, with the holes.
    fn played(&self) -> u64 {
        self.total.saturating_add(self.missing)
    }
    fn table(&self, on: bool) -> Table<'_> {
        let scale = i64::from(self.look.scale.max(1));
        let ms = |ticks: i64| (i128::from(ticks) * i128::from(MOVIE) / i128::from(scale)) as i64;
        let mut table = Table {
            track: self,
            on,
            lengths: Runs(self.lengths.0.clone()),
            shifts: None,
            total: self.total,
            lead: self.look.lead,
            start_ms: ms(self.start.unwrap_or(0)),
            length_ms: 0,
        };
        if self.look.picture {
            table.pictures(self);
        }
        let shown = table.total.saturating_add(self.missing);
        let shown = shown.saturating_sub(table.lead.into());
        table.length_ms = u32::try_from(ms(shown as i64)).unwrap_or(u32::MAX);
        table
    }
}
impl Table<'_> {
    /// Pictures come in the order they are decoded in. The sorted times are when that happens,
    /// and the distance to the own time is noted for each.
    fn pictures(&mut self, track: &Track) {
        let mut sorted = track.times.clone();
        sorted.sort_unstable();
        let Some(&first) = sorted.first() else { return };
        self.start_ms =
            (i128::from(first) * i128::from(MOVIE) / i128::from(track.look.scale.max(1))) as i64;
        for i in 1..sorted.len() {
            sorted[i] = sorted[i].max(sorted[i - 1] + 1);
        }
        let away = |(own, decoded): (&i64, &i64)| decoded - own;
        let pairs = || track.times.iter().zip(&sorted);
        let delay = pairs().map(away).max().unwrap_or(0).max(0);
        self.lengths = Runs::default();
        self.total = 0;
        let mut before = 1;
        for i in 0..sorted.len() {
            let ticks = match sorted.get(i + 1) {
                Some(next) => tick((next - sorted[i]) as u64),
                None => track.last.filter(|v| *v > 0).unwrap_or(before),
            };
            before = ticks;
            self.lengths.push(1, ticks);
            self.total += u64::from(ticks);
        }
        if delay > 0 {
            let mut shifts = Runs::default();
            for pair in pairs() {
                shifts.push(1, tick((delay - away(pair)) as u64));
            }
            self.shifts = Some(shifts);
            self.lead = tick(delay as u64);
            self.total += delay as u64;
        }
    }
    fn trak(&self, id: u32, wait: u32) -> Vec<u8> {
        let (t, look) = (self.track, &self.track.look);
        let (w, h) = (look.size.0.min(0x7fff), look.size.1.min(0x7fff));
        let (turn, corner) = match look.turn % 4 {
            0 => (UNTURNED, (0, 0)),
            1 => ([0, 1, -1, 0], (h, 0)),
            2 => ([-1, 0, 0, -1], (w, h)),
            _ => ([0, -1, 1, 0], (0, w)),
        };
        let length = wait.saturating_add(self.length_ms);
        let mut head = numbers([if self.on { 15 } else { 14 }, 0, 0, id, 0, length, 0, 0]);
        // Of all sounds only one plays at a time.
        let group = if look.picture { [0, 0] } else { [0, 1] };
        let volume = if look.picture { [0, 0] } else { [1, 0] };
        head.extend([&[0, 0][..], &group, &volume, &[0, 0]].concat());
        head.extend(matrix(turn, corner));
        head.extend(numbers([w << 16, h << 16]));
        let mut edits = Vec::new();
        if wait > 0 {
            edits.extend(numbers([wait, u32::MAX, 0x10000]));
        }
        // The player closes a hole in the sound unless it is told to wait there.
        let lead = u64::from(self.lead);
        let ms = |ticks: u64| {
            let ms = u128::from(ticks) * u128::from(MOVIE) / u128::from(look.scale.max(1));
            u32::try_from(ms).unwrap_or(u32::MAX)
        };
        let (mut from, mut missing, mut at) = (lead, 0u64, 0);
        for (hole, ticks) in &t.holes {
            let hole = (*hole).max(lead);
            let stop = ms((hole - lead).saturating_add(missing));
            missing = missing.saturating_add(*ticks);
            let on = ms((hole - lead).saturating_add(missing));
            if stop > at {
                edits.extend(numbers([stop - at, tick(from), 0x10000]));
            }
            edits.extend(numbers([on - stop, u32::MAX, 0x10000]));
            (from, at) = (hole, on);
        }
        edits.extend(numbers([
            self.length_ms.saturating_sub(at),
            tick(from),
            0x10000,
        ]));
        let count = numbers([0, edits.len() as u32 / 12]);
        let edits = atom(b"edts", &[&atom(b"elst", &[&count, &edits])]);

        let language = look
            .language
            .iter()
            .fold(0u16, |v, c| v << 5 | u16::from(c.wrapping_sub(0x60) & 31));
        let mut about = vec![1, 0, 0, 0];
        about.extend([0; 16]);
        about.extend(look.scale.to_be_bytes());
        about.extend(self.total.to_be_bytes());
        about.extend(language.to_be_bytes());
        about.extend([0, 0]);
        let kind = if look.picture { b"vide" } else { b"soun" };
        let handler = atom(b"hdlr", &[&[0; 4], b"mhlr", kind, &[0; 13]]);
        let media = if look.picture {
            atom(b"vmhd", &[&[0, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0, 0]])
        } else {
            atom(b"smhd", &[&[0; 8]])
        };
        let own = atom(b"url ", &[&[0, 0, 0, 1]]);
        let data = atom(b"dinf", &[&atom(b"dref", &[&numbers([0, 1]), &own])]);
        let mut tables = atom(b"stsd", &[&numbers([0, 1]), &t.entry]);
        tables.extend(atom(b"stts", &[&self.lengths.table()]));
        if let Some(shifts) = &self.shifts {
            tables.extend(atom(b"ctts", &[&shifts.table()]));
        }
        if look.picture && t.keys.len() < t.count as usize {
            let count = numbers([0, t.keys.len() as u32]);
            tables.extend(atom(b"stss", &[&count, &numbers(t.keys.iter().copied())]));
        }
        if look.roll != 0 {
            // Where playing starts, the decoder needs the packets before.
            let group = [&[1, 0, 0, 0][..], b"roll", &[0, 0, 0, 2, 0, 0, 0, 1]].concat();
            tables.extend(atom(b"sgpd", &[&group, &look.roll.to_be_bytes()]));
            let all = numbers([1, t.count, 1]);
            tables.extend(atom(b"sbgp", &[&[0; 4], b"roll", &all]));
        }
        tables.extend(t.chunks());
        let tables = atom(b"stbl", &[&tables]);
        let rest = atom(b"minf", &[&media, &data, &tables]);
        let media = atom(b"mdia", &[&atom(b"mdhd", &[&about]), &handler, &rest]);
        atom(b"trak", &[&atom(b"tkhd", &[&head]), &edits, &media])
    }
}
impl Track {
    fn chunks(&self) -> Vec<u8> {
        let mut groups: Vec<(u32, u32)> = Vec::new();
        for (i, (_, from)) in self.chunks.iter().enumerate() {
            let to = self.chunks.get(i + 1).map_or(self.count, |next| next.1);
            if groups.last().is_none_or(|(_, n)| *n != to - from) {
                groups.push((i as u32 + 1, to - from));
            }
        }
        let count = numbers([0, groups.len() as u32]);
        let groups = numbers(groups.iter().flat_map(|(first, n)| [*first, *n, 1]));
        let mut out = atom(b"stsc", &[&count, &groups]);
        let sizes = numbers([0, self.fixed.unwrap_or(0), self.count]);
        out.extend(atom(
            b"stsz",
            &[&sizes, &numbers(self.sizes.iter().copied())],
        ));
        let count = numbers([0, self.chunks.len() as u32]);
        let places: Vec<u8> = self
            .chunks
            .iter()
            .flat_map(|(at, _)| at.to_be_bytes())
            .collect();
        out.extend(atom(b"co64", &[&count, &places]));
        out
    }
}
