//! Turns an episode into pictures, sound and a film file.
use crate::{
    episodes,
    kit::{
        sound::{RATE, Track},
        stage::{Format, Stage},
    },
};
use rusty_gui::{Pixmap, media::Spectrum, png};
use std::{
    collections::BTreeMap,
    env, fs,
    io::Write,
    process::{Command, Stdio},
    sync::{
        Arc, Condvar, Mutex,
        atomic::{AtomicUsize, Ordering},
    },
    thread,
};

pub type Fault = Box<dyn std::error::Error>;
/// Actors always move this often a second, so that a film is the same at any frame rate.
const STEPS: f32 = 60.;

/// The sound of a film: what is heard, and the parts pictures follow.
pub struct Score {
    pub mix: Track,
    /// Each part alone, by name, in one channel.
    pub parts: BTreeMap<&'static str, Vec<f32>>,
}
/// What a moment sounds like.
pub struct Ears<'a> {
    score: &'a Score,
    heard: BTreeMap<&'static str, Spectrum>,
}
impl Ears<'_> {
    pub fn part(&self, name: &str) -> &Spectrum {
        // A part that does not exist is a mistake in the episode, seen at the first frame.
        &self.heard[name]
    }
    fn listen(&mut self, step: usize) {
        let at = |s: usize| (s as f32 / STEPS * RATE as f32) as usize;
        for (name, heard) in &mut self.heard {
            let all = &self.score.parts[name];
            let (from, to) = (at(step).min(all.len()), at(step + 1).min(all.len()));
            if from < to {
                heard.push(&all[from..to]);
            }
        }
    }
}
/// A film: a cast of widgets, moved forward one frame at a time and laid into a stage.
pub trait Film {
    /// Moves everything `dt` seconds on, to `t`. Called for every step of the film.
    fn act(&mut self, t: f32, dt: f32, ears: &Ears<'_>);
    fn frame(&mut self, stage: &mut Stage);
}
/// How an episode is found and made.
pub struct Episode {
    pub name: &'static str,
    pub seconds: f32,
    pub score: fn() -> Score,
    pub film: fn(Format) -> Box<dyn Film>,
    /// Text that is said, for a file of captions: from, to, words.
    pub said: fn() -> Vec<(f32, f32, String)>,
    /// Parts of the film in rising order, from and to, for a shorter cut of it. Empty is all.
    pub cuts: &'static [(f32, f32)],
}
impl Episode {
    /// The parts that are shown, for `--from` and `--to` too.
    fn parts(&self, from: f32, to: f32) -> Vec<(f32, f32)> {
        let whole = [(0., self.seconds)];
        let all = if self.cuts.is_empty() {
            &whole
        } else {
            self.cuts
        };
        (all.iter())
            .map(|(a, b)| (a.max(from), b.min(to)))
            .filter(|(a, b)| a < b)
            .collect()
    }
}

fn value(name: &str) -> Option<String> {
    let mut args = env::args().skip_while(|a| a != name);
    args.next();
    args.next()
}
fn number(name: &str, other: f32) -> Result<f32, Fault> {
    value(name).map_or(Ok(other), |v| {
        v.parse()
            .map_err(|_| format!("{name} takes a number, not {v}").into())
    })
}
fn format() -> Result<Format, Fault> {
    let look = value("--look").unwrap_or_else(|| "16x9".into());
    let (w, h) = match look.as_str() {
        "16x9" => (1920, 1080),
        "1x1" => (1080, 1080),
        "4x5" => (1080, 1350),
        "9x16" => (1080, 1920),
        _ => return Err(format!("--look is 16x9, 4x5, 1x1 or 9x16, not {look}").into()),
    };
    let part = number("--size", 1.)?;
    let long = |v: usize| ((v as f32 * part / 2.).round() as usize * 2).max(64);
    Ok(Format {
        w: long(w),
        h: long(h),
        fps: number("--fps", 60.)?,
        fine: if env::args().any(|a| a == "--rough") {
            1.
        } else {
            1.7
        },
        shutter: number("--shutter", 0.5)?,
    })
}

/// Frames in order, whoever finishes first.
struct Shelf {
    done: Mutex<(BTreeMap<usize, Vec<u8>>, usize)>,
    room: Condvar,
}

/// Makes the frames named in `wanted` (in rising order) on every processor and hands them on.
fn frames(
    episode: &Episode,
    format: Format,
    score: &Score,
    wanted: &[usize],
    mut take: impl FnMut(usize, Vec<u8>) -> Result<(), Fault>,
) -> Result<(), Fault> {
    let cores = thread::available_parallelism().map_or(4, usize::from);
    let threads = (number("--threads", cores.min(24) as f32)? as usize).clamp(1, 64);
    let next = AtomicUsize::new(0);
    let shelf = Arc::new(Shelf {
        done: Mutex::new((BTreeMap::new(), 0)),
        room: Condvar::new(),
    });
    thread::scope(|scope| {
        for _ in 0..threads.min(wanted.len()) {
            let shelf = Arc::clone(&shelf);
            let next = &next;
            scope.spawn(move || {
                // Every worker plays the whole film and paints its own share of it.
                let mut film = (episode.film)(format);
                let heard = (score.parts.keys())
                    .map(|k| (*k, Spectrum::new(RATE)))
                    .collect();
                let mut ears = Ears { score, heard };
                let mut played = 0;
                loop {
                    let index = next.fetch_add(1, Ordering::Relaxed);
                    let Some(frame) = wanted.get(index) else {
                        return;
                    };
                    let now = *frame as f32 / format.fps;
                    while played <= (now * STEPS + 0.01) as usize {
                        ears.listen(played);
                        film.act(played as f32 / STEPS, 1. / STEPS, &ears);
                        played += 1;
                    }
                    let mut stage = Stage::new(format, now);
                    film.frame(&mut stage);
                    let picture = stage.render();
                    let mut done = shelf.done.lock().unwrap_or_else(|e| e.into_inner());
                    // Nobody runs far ahead of the slowest, or memory fills with frames.
                    while index > done.1 + threads * 3 {
                        done = shelf.room.wait(done).unwrap_or_else(|e| e.into_inner());
                    }
                    done.0.insert(index, picture);
                    shelf.room.notify_all();
                }
            });
        }
        let mut result = Ok(());
        for (index, frame) in wanted.iter().enumerate() {
            let picture = {
                let mut done = shelf.done.lock().unwrap_or_else(|e| e.into_inner());
                loop {
                    if let Some(p) = done.0.remove(&index) {
                        done.1 = index + 1;
                        shelf.room.notify_all();
                        break p;
                    }
                    done = shelf.room.wait(done).unwrap_or_else(|e| e.into_inner());
                }
            };
            if result.is_ok() {
                result = take(*frame, picture);
            }
            if index % 120 == 119 {
                eprintln!("{} of {} frames", index + 1, wanted.len());
            }
        }
        result
    })
}
fn pixmap(w: usize, h: usize, rgb: &[u8]) -> Pixmap {
    let mut map = Pixmap::with_physical_size(w as u32, h as u32, 1.);
    for (to, from) in map.data.chunks_exact_mut(4).zip(rgb.chunks_exact(3)) {
        to[..3].copy_from_slice(from);
        to[3] = 255;
    }
    map
}
/// Small pictures side by side, to judge a cut at a glance.
fn sheet(pictures: &[Pixmap], columns: usize) -> Pixmap {
    let (w, h) = (pictures[0].width as usize, pictures[0].height as usize);
    let gap = 6;
    let rows = pictures.len().div_ceil(columns);
    let mut out = Pixmap::with_physical_size(
        (columns * (w + gap) - gap) as u32,
        (rows * (h + gap) - gap) as u32,
        1.,
    );
    out.data.iter_mut().for_each(|v| *v = 90);
    for (i, p) in pictures.iter().enumerate() {
        let (x, y) = (i % columns * (w + gap), i / columns * (h + gap));
        for row in 0..h {
            let to = ((y + row) * out.width as usize + x) * 4;
            out.data[to..to + w * 4].copy_from_slice(&p.data[row * w * 4..(row + 1) * w * 4]);
        }
    }
    out.data.chunks_exact_mut(4).for_each(|p| p[3] = 255);
    out
}
/// What is said, at the times of a shorter cut.
fn told(episode: &Episode) -> Vec<(f32, f32, String)> {
    let mut out = Vec::new();
    let mut at = 0.;
    for (from, to) in episode.parts(0., episode.seconds) {
        for (a, b, text) in (episode.said)() {
            // Only what is heard from its beginning.
            if a >= from - 0.01 && a < to - 0.2 {
                out.push((at + a - from, at + b.min(to) - from, text));
            }
        }
        at += to - from;
    }
    out
}
fn srt(said: &[(f32, f32, String)]) -> String {
    let clock = |s: f32| {
        let ms = (s * 1000.) as u64;
        let (h, m, s) = (ms / 3_600_000, ms / 60_000 % 60, ms / 1000 % 60);
        format!("{h:02}:{m:02}:{s:02},{:03}", ms % 1000)
    };
    (said.iter().enumerate())
        .map(|(i, (from, to, text))| {
            format!("{}\n{} --> {}\n{text}\n\n", i + 1, clock(*from), clock(*to))
        })
        .collect()
}

/// A picture that moves without a player, for a README.
fn small_loop(
    episode: &Episode,
    format: Format,
    score: &Score,
    wanted: &[usize],
    out: &str,
) -> Result<(), Fault> {
    let mut command = Command::new("ffmpeg");
    (command.args(["-v", "error", "-y", "-f", "rawvideo", "-pix_fmt", "rgb24"]))
        .args(["-s", &format!("{}x{}", format.w, format.h)])
        .args(["-r", &format.fps.to_string(), "-i", "-"]);
    if out.ends_with(".gif") {
        command.args(["-vf", "split[a][b];[a]palettegen=stats_mode=diff[p];[b][p]paletteuse=dither=bayer:bayer_scale=4"]);
    } else {
        let quality = value("--quality").unwrap_or_else(|| "70".into());
        command.args([
            "-c:v",
            "libwebp_anim",
            "-quality",
            &quality,
            "-compression_level",
            "6",
        ]);
    }
    let mut ffmpeg = (command
        .args(["-loop", "0", out])
        .stdin(Stdio::piped())
        .spawn())
    .map_err(|e| format!("ffmpeg does not start: {e}"))?;
    let mut pipe = ffmpeg.stdin.take().ok_or("ffmpeg takes no pictures")?;
    frames(episode, format, score, wanted, |_, p| {
        Ok(pipe.write_all(&p)?)
    })?;
    drop(pipe);
    if !ffmpeg.wait()?.success() {
        return Err("ffmpeg could not write the loop".into());
    }
    println!("{out}: {} frames", wanted.len());
    Ok(())
}

pub fn run() -> Result<(), Fault> {
    let all = episodes::all()?;
    let name = env::args().nth(1).unwrap_or_default();
    let Some(episode) = all.iter().find(|e| e.name == name) else {
        let names: Vec<_> = all.iter().map(|e| e.name).collect();
        return Err(format!("Name a film: {}", names.join(", ")).into());
    };
    let out = value("--out").ok_or("Say where to with --out FILE")?;
    if let Some(parent) = std::path::Path::new(&out).parent() {
        fs::create_dir_all(parent)?;
    }
    if out.ends_with(".srt") {
        fs::write(&out, srt(&told(episode)))?;
        return Ok(());
    }
    let score = (episode.score)();
    if out.ends_with(".wav") {
        fs::write(
            &out,
            score.mix.cut(&episode.parts(0., episode.seconds)).wav(),
        )?;
        for (name, part) in &score.parts {
            let one = Track {
                left: part.clone(),
                right: part.clone(),
            };
            if env::args().any(|a| a == "--parts") {
                fs::write(out.replace(".wav", &format!("-{name}.wav")), one.wav())?;
            }
        }
        println!("{out}: {:.1} LUFS", score.mix.loudness());
        return Ok(());
    }
    let format = format()?;
    if episode.name == "takes" {
        episodes::takes::warnings(format)
            .iter()
            .for_each(|w| eprintln!("{w}"));
    }
    let last = (episode.seconds * format.fps).round() as usize;
    if let Some(at) = value("--still") {
        let at: Vec<f32> = at.split(',').filter_map(|v| v.parse().ok()).collect();
        let mut wanted: Vec<usize> = (at.iter())
            .map(|t| ((t * format.fps).round() as usize).min(last - 1))
            .collect();
        wanted.sort_unstable();
        wanted.dedup();
        let mut pictures = Vec::new();
        frames(episode, format, &score, &wanted, |_, p| {
            pictures.push(pixmap(format.w, format.h, &p));
            Ok(())
        })?;
        let columns = number("--columns", 6.)? as usize;
        let map = if pictures.len() == 1 {
            pictures.remove(0)
        } else {
            sheet(&pictures, columns.min(pictures.len()))
        };
        png::write_png(&out, &map)?;
        println!("{out}");
        return Ok(());
    }
    if let Some(every) = value("--strip") {
        let every: f32 = every.parse()?;
        let from = number("--from", 0.)?;
        let to = number("--to", episode.seconds)?;
        let count = ((to - from) / every).ceil() as usize;
        let wanted: Vec<usize> = (0..count)
            .map(|i| (((from + i as f32 * every) * format.fps).round() as usize).min(last - 1))
            .collect();
        let mut pictures = Vec::new();
        frames(episode, format, &score, &wanted, |_, p| {
            pictures.push(pixmap(format.w, format.h, &p));
            Ok(())
        })?;
        png::write_png(&out, &sheet(&pictures, number("--columns", 8.)? as usize))?;
        println!("{out}");
        return Ok(());
    }
    let parts = episode.parts(number("--from", 0.)?, number("--to", episode.seconds)?);
    let at = |t: f32| (t * format.fps).round() as usize;
    let wanted: Vec<usize> = parts
        .iter()
        .flat_map(|(a, b)| at(*a)..at(*b).min(last))
        .collect();
    if out.ends_with(".gif") || out.ends_with(".webp") {
        return small_loop(episode, format, &score, &wanted, &out);
    }
    let wav = format!("{out}.wav");
    fs::write(&wav, score.mix.cut(&parts).wav())?;
    let mut ffmpeg = Command::new("ffmpeg")
        .args(["-v", "error", "-y", "-f", "rawvideo", "-pix_fmt", "rgb24"])
        .args(["-s", &format!("{}x{}", format.w, format.h)])
        .args(["-r", &format.fps.to_string(), "-i", "-"])
        .args(["-i", &wav])
        .args(["-map", "0:v", "-map", "1:a", "-shortest"])
        .args([
            "-vf",
            "scale=out_color_matrix=bt709:out_range=tv,format=yuv420p",
        ])
        .args(["-c:v", "libx264", "-profile:v", "high", "-preset"])
        .arg(value("--preset").unwrap_or_else(|| "slow".into()))
        .args(["-crf", &value("--crf").unwrap_or_else(|| "17".into())])
        .args([
            "-x264-params",
            "open-gop=0:keyint=120:aq-mode=3:aq-strength=1.0",
        ])
        .args(["-color_primaries", "bt709", "-color_trc", "bt709"])
        .args(["-colorspace", "bt709", "-color_range", "tv"])
        .args(["-c:a", "aac", "-b:a", "192k", "-movflags", "+faststart"])
        .arg(&out)
        .stdin(Stdio::piped())
        .spawn()
        .map_err(|e| format!("ffmpeg does not start: {e}"))?;
    let mut pipe = ffmpeg.stdin.take().ok_or("ffmpeg takes no pictures")?;
    frames(episode, format, &score, &wanted, |_, p| {
        Ok(pipe.write_all(&p)?)
    })?;
    drop(pipe);
    let ended = ffmpeg.wait()?;
    fs::remove_file(&wav)?;
    if !ended.success() {
        return Err("ffmpeg could not write the film".into());
    }
    println!(
        "{out}: {} frames, {:.1} LUFS",
        wanted.len(),
        score.mix.loudness()
    );
    Ok(())
}
