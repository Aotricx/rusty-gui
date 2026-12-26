//! Damages valid files and texts, hands them to a reader and holds it to one promise: an error or
//! a result, in bounded time and memory. The same seed gives the same inputs on every machine.
//!
//! A longer search than the normal check does, for example a minute for each reader:
//! `RUSTY_GUI_BROKEN_SECONDS=60 RUSTY_GUI_BROKEN_SEED=7 cargo test --test broken_input`.
//! `RUSTY_GUI_BROKEN_KEEP=<directory>` writes each input there before it is read, which names the
//! one that ended the whole process. `RUSTY_GUI_BROKEN_INPUT=<file>` reads only that one again.

use std::io::Write as _;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::mpsc;
use std::time::{Duration, Instant};

/// Longest an input is read before the search gives up on it, far above what any needs.
const HANG: Duration = Duration::from_secs(120);

/// One reader and what it is tried with.
pub struct Reader<'a> {
    pub name: &'a str,
    /// Valid inputs that the damage starts from.
    pub samples: Vec<Vec<u8>>,
    /// What nests or opens in this format. Each is also tried repeated thousands of times.
    pub openers: &'a [&'a str],
    /// Inputs in the normal check.
    pub rounds: usize,
    /// Most memory one input may take, in MiB.
    pub memory: usize,
    /// Repairs a checksum, so that damage reaches what stands behind it.
    pub mend: fn(&mut [u8]),
    pub read: &'a (dyn Fn(&[u8]) + Sync),
}

/// How much memory the thread holds and held at most, from a test's own allocator.
pub type Meter = fn(reset: bool) -> usize;

pub struct Random(u64);

impl Random {
    pub fn new(seed: u64) -> Self {
        Self(seed)
    }
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }
    /// Below `most`, which is at least one.
    pub fn below(&mut self, most: usize) -> usize {
        (self.next() % most.max(1) as u64) as usize
    }
}

/// A number at one of its limits.
fn limit(r: &mut Random) -> u64 {
    let edge = [
        0,
        1,
        0x7f,
        0x80,
        0xff,
        0x7fff,
        0x8000,
        0xffff,
        1 << 24,
        0x7fff_ffff,
        1 << 31,
    ]
    .into_iter()
    .chain([u64::from(u32::MAX), i64::MAX as u64, 1 << 63, u64::MAX]);
    let edges: Vec<u64> = edge.collect();
    let beside = [0, 0, 1, u64::MAX][r.below(4)];
    edges[r.below(edges.len())].wrapping_add(beside)
}

fn damage(r: &mut Random, samples: &[Vec<u8>]) -> Vec<u8> {
    let mut data = samples[r.below(samples.len())].clone();
    for _ in 0..=r.below(4) {
        let len = data.len();
        if len == 0 {
            break;
        }
        // Lengths and counts mostly stand at the start.
        let at = match r.below(3) {
            0 => r.below(len.min(64)),
            1 => r.below(len.min(1024)),
            _ => r.below(len),
        };
        let most = [4, 40, 400][r.below(3)];
        let some = 1 + r.below(most).min(len - at - 1);
        match r.below(12) {
            0 | 1 => data[at] ^= 1 << r.below(8),
            2 => {
                let any = r.below(256) as u8;
                data[at] = [0, 1, 0x7f, 0x80, 0xff, any][r.below(6)];
            }
            3 | 4 => {
                let wide = [1, 2, 3, 4, 8][r.below(5)];
                let number = limit(r);
                let bytes = if r.below(2) == 0 {
                    number.to_le_bytes()[..wide].to_vec()
                } else {
                    number.to_be_bytes()[8 - wide..].to_vec()
                };
                for (to, from) in data[at..].iter_mut().zip(bytes) {
                    *to = from;
                }
            }
            5 => data.truncate(at),
            6 => drop(data.drain(at..at + some)),
            7 => {
                let part = data[at..at + some].to_vec();
                let times = [1, 2, 30, 1000][r.below(4)].min(60_000 / some + 1);
                data.splice(at..at, part.repeat(times));
            }
            8 => {
                let other = &samples[r.below(samples.len())];
                let from = r.below(other.len());
                let part = other[from..(from + some).min(other.len())].to_vec();
                data.splice(at..at, part);
            }
            // A written number becomes another one.
            9 | 10 => {
                let digits = |b: &u8| b.is_ascii_digit();
                let Some(from) = data[at..].iter().position(digits).map(|n| n + at) else {
                    continue;
                };
                let end = data[from..].iter().position(|b| !digits(b));
                let end = end.map_or(data.len(), |n| n + from);
                let text = match r.below(6) {
                    0 => format!("-{}", limit(r)),
                    1 => "1e999".into(),
                    2 => "-0.0000001".into(),
                    3 => "9".repeat(400),
                    _ => limit(r).to_string(),
                };
                data.splice(from..end, text.into_bytes());
            }
            _ => {
                let odd = [
                    "\0",
                    "\u{feff}",
                    "é",
                    "\u{3000}",
                    "\r",
                    "\u{202e}",
                    "👩‍👩‍👧",
                    "\u{1b}[",
                ];
                data.splice(at..at, odd[r.below(odd.len())].bytes());
            }
        }
    }
    data
}

/// What went wrong with one input, in a form that is the same for a smaller one.
fn fault(reader: &Reader<'_>, meter: Option<Meter>, slow: Duration, data: &[u8]) -> Option<String> {
    let before = meter.map(|m| m(true));
    let started = processor_time();
    let read = catch_unwind(AssertUnwindSafe(|| (reader.read)(data)));
    let took = processor_time() - started;
    if let Err(why) = read {
        let why = why.downcast_ref::<String>().cloned();
        return Some(format!("panic {}", why.unwrap_or_default()));
    }
    if let (Some(meter), Some(before)) = (meter, before) {
        let held = meter(false).saturating_sub(before) >> 20;
        if held > reader.memory {
            return Some(format!("memory: {held} MiB"));
        }
    }
    (took > slow).then(|| format!("time: {took:?}"))
}

/// The same input with everything left out that the fault does not need.
fn smallest(data: Vec<u8>, still: impl Fn(&[u8]) -> bool) -> Vec<u8> {
    let (mut data, started) = (data, Instant::now());
    let mut step = data.len().div_ceil(2);
    while step > 0 && started.elapsed() < Duration::from_secs(30) {
        let mut at = 0;
        while at < data.len() && started.elapsed() < Duration::from_secs(30) {
            let mut less = data.clone();
            less.drain(at..(at + step).min(data.len()));
            if still(&less) {
                data = less;
            } else {
                at += step;
            }
        }
        step /= 2;
    }
    data
}

/// Tries `reader` with openers in great number and with damaged samples.
pub fn try_reader(reader: &Reader<'_>, meter: Option<Meter>) {
    let setting = |name: &str| std::env::var(name).ok();
    let number = |name: &str| setting(name).and_then(|v| v.parse::<u64>().ok());
    let seed = number("RUSTY_GUI_BROKEN_SEED").unwrap_or(20_261_225);
    let seconds = number("RUSTY_GUI_BROKEN_SECONDS").map(Duration::from_secs);
    let keep = setting("RUSTY_GUI_BROKEN_KEEP");
    // A search names what is merely slow; the normal check only what nobody would wait for.
    let slow = Duration::from_millis(if seconds.is_some() { 1000 } else { 20_000 });
    println!("{}: seed {seed}", reader.name);

    if let Some(file) = setting("RUSTY_GUI_BROKEN_INPUT") {
        return (reader.read)(&std::fs::read(file).unwrap_or_default());
    }

    // Panics are part of the search, and thousands of messages would hide the one that counts.
    let (tell, told) = mpsc::channel::<()>();
    let name = reader.name.to_owned();
    std::thread::spawn(move || {
        loop {
            match told.recv_timeout(HANG) {
                Ok(()) => {}
                Err(mpsc::RecvTimeoutError::Disconnected) => return,
                Err(mpsc::RecvTimeoutError::Timeout) => {
                    // Not `eprintln!`: a test keeps that to itself, and it would be lost here.
                    let _ = writeln!(
                        std::io::stderr(),
                        "{name}: seed {seed}: one input was read for more than {HANG:?}"
                    );
                    std::process::abort();
                }
            }
        }
    });

    let (mut found, mut tried) = (Vec::<(String, Vec<u8>)>::new(), 0usize);
    let started = Instant::now();
    let mut check = |data: Vec<u8>| {
        let _ = tell.send(());
        if let Some(keep) = &keep {
            let _ = std::fs::write(format!("{keep}/{}", reader.name), &data);
        }
        tried += 1;
        let Some(why) = fault(reader, meter, slow, &data) else {
            return true;
        };
        let kind = why.split([':', ' ']).next().unwrap_or_default().to_owned();
        let same = |other: &str| {
            // Numbers in a message differ from input to input.
            let plain = |s: &str| s.replace(|c: char| c.is_ascii_digit(), "");
            kind == "panic" && plain(other) == plain(&why)
                || kind != "panic" && other.starts_with(&kind)
        };
        if !found.iter().any(|(other, _)| same(other)) {
            let small = smallest(data, |d| {
                let _ = tell.send(());
                fault(reader, meter, slow, d).is_some_and(|w| same(&w))
            });
            found.push((why, small));
        }
        found.len() < 8
    };

    let mut go_on = true;
    for sample in &reader.samples {
        go_on &= check(sample.clone());
    }
    let long = if seconds.is_some() { 200_000 } else { 30_000 };
    for opener in reader.openers {
        for size in [4_000, long] {
            go_on = go_on && check(opener.repeat(size / opener.len().max(1)).into_bytes());
        }
    }
    let mut r = Random::new(seed);
    let mut round = 0;
    while go_on && seconds.map_or(round < reader.rounds, |s| started.elapsed() < s) {
        let mut data = damage(&mut r, &reader.samples);
        if r.below(8) != 0 {
            (reader.mend)(&mut data);
        }
        go_on = check(data);
        round += 1;
    }
    println!("{}: {tried} inputs in {:?}", reader.name, started.elapsed());
    let list: Vec<String> = found
        .iter()
        .map(|(why, data)| {
            let shown = &data[..data.len().min(600)];
            format!(
                "{why}\n  {} bytes: b\"{}\"",
                data.len(),
                shown.escape_ascii()
            )
        })
        .collect();
    assert!(
        list.is_empty(),
        "{}, seed {seed}:\n{}",
        reader.name,
        list.join("\n")
    );
}

/// Time this thread was computing. Other programs on a busy machine do not count.
#[cfg(unix)]
fn processor_time() -> Duration {
    #[repr(C)]
    struct Time {
        seconds: std::ffi::c_long,
        nanos: std::ffi::c_long,
    }
    unsafe extern "C" {
        fn clock_gettime(clock: i32, time: *mut Time) -> i32;
    }
    let clock = if cfg!(target_os = "macos") { 16 } else { 3 };
    let mut time = Time {
        seconds: 0,
        nanos: 0,
    };
    // SAFETY: both systems define this clock for the calling thread and write one `timespec`,
    // which is two C longs on every 64-bit target the tests run on.
    if unsafe { clock_gettime(clock, &raw mut time) } != 0 {
        return Duration::ZERO;
    }
    Duration::new(time.seconds as u64, time.nanos as u32)
}
#[cfg(not(unix))]
fn processor_time() -> Duration {
    use std::sync::OnceLock;
    static START: OnceLock<Instant> = OnceLock::new();
    START.get_or_init(Instant::now).elapsed()
}
