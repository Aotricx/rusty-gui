//! A film from recordings of any app, described by a plan in JSON.
//!
//! `scripts/film/README.md` explains the plan. The recordings are folders of PNG pictures. They are
//! shown in a window that a camera moves over, with real motion blur, never larger than recorded.
use crate::{
    kit::{
        lens::Pose,
        lettering::Words,
        motion::*,
        picture::{Level, Picture},
        sound::*,
        stage::{Format, Light, Stage, Subject},
    },
    make::{Ears, Episode, Fault, Film, Score},
};
use rusty_gui::{
    Pixmap, Rect,
    image::decode_png,
    ipc::{JsonValue, parse_json},
    prelude::{Color, FontWeight},
};
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
    sync::OnceLock,
};

/// The pictures of one recording.
#[derive(Debug, Clone, Default)]
struct Take {
    pictures: Vec<PathBuf>,
    fps: f32,
    size: (f32, f32),
}
/// Where the camera is over a recording: second of the shot, middle, and the width it sees.
type Key = [f32; 4];
#[derive(Debug, Clone, Default)]
struct Shot {
    at: f32,
    long: f32,
    say: String,
    take: Option<usize>,
    from: f32,
    speed: f32,
    camera: Vec<Key>,
    /// Second of the shot, and the place in the recording.
    clicks: Vec<[f32; 3]>,
    title: String,
    text: String,
    link: String,
}
#[derive(Debug, Default)]
struct Plan {
    seconds: f32,
    light: bool,
    colors: [Color; 2],
    takes: Vec<Take>,
    shots: Vec<Shot>,
}
static PLAN: OnceLock<Plan> = OnceLock::new();
fn plan() -> &'static Plan {
    PLAN.get_or_init(Plan::default)
}

fn word(v: &JsonValue, key: &str) -> String {
    v.get(key)
        .and_then(JsonValue::as_str)
        .unwrap_or_default()
        .to_owned()
}
fn number(v: &JsonValue, key: &str, other: f32) -> f32 {
    v.get(key)
        .and_then(JsonValue::as_f64)
        .map_or(other, |n| n as f32)
}
/// Rows of `N` numbers.
fn rows<const N: usize>(v: &JsonValue, key: &str) -> Result<Vec<[f32; N]>, Fault> {
    let mut out = Vec::new();
    for row in v.get(key).and_then(JsonValue::as_array).unwrap_or_default() {
        let all = row.as_array().unwrap_or_default();
        let numbers: Vec<f32> = all
            .iter()
            .filter_map(|n| n.as_f64())
            .map(|n| n as f32)
            .collect();
        let row = numbers
            .try_into()
            .map_err(|_| format!("Every row of \"{key}\" has {N} numbers"))?;
        out.push(row);
    }
    Ok(out)
}
fn load(path: &Path) -> Result<Plan, Fault> {
    let v = parse_json(&fs::read_to_string(path)?)?;
    let beside = path.parent().unwrap_or(Path::new("."));
    let color = |key: &str, other: &str| {
        let hex = word(&v, key);
        Color::from_hex(if hex.is_empty() { other } else { &hex })
            .ok_or(format!("\"{key}\" is no color"))
    };
    let mut out = Plan {
        light: v.get("light").and_then(JsonValue::as_bool).unwrap_or(false),
        colors: [color("accent", "#2bb3a8")?, color("second", "#3b82f6")?],
        ..Plan::default()
    };
    let mut names: Vec<String> = Vec::new();
    let beat = 60. / number(&v, "bpm", 120.);
    for s in v
        .get("shots")
        .and_then(JsonValue::as_array)
        .ok_or("The plan has no \"shots\"")?
    {
        let name = word(s, "take");
        let take = if name.is_empty() {
            None
        } else if let Some(i) = names.iter().position(|n| *n == name) {
            Some(i)
        } else {
            let mut pictures: Vec<PathBuf> = fs::read_dir(beside.join(&name))
                .map_err(|e| format!("{name}: {e}"))?
                .filter_map(|e| Some(e.ok()?.path()))
                .filter(|p| p.extension().is_some_and(|e| e == "png"))
                .collect();
            pictures.sort();
            let first = pictures
                .first()
                .ok_or(format!("{name} has no PNG pictures"))?;
            let map = decode_png(&fs::read(first)?)?;
            let size = (map.width() as f32, map.height() as f32);
            out.takes.push(Take {
                pictures,
                fps: number(s, "fps", 60.),
                size,
            });
            names.push(name);
            Some(names.len() - 1)
        };
        let size = take.map_or((0., 0.), |i| out.takes[i].size);
        let mut camera = rows(s, "camera")?;
        if camera.is_empty() {
            camera.push([0., size.0 * 0.5, size.1 * 0.5, size.0]);
        }
        // The same recording goes on: the camera flies there from where it was.
        if let Some(last) = out
            .shots
            .last()
            .filter(|l: &&Shot| take.is_some() && l.take == take)
        {
            let k = last.camera[last.camera.len() - 1];
            let first: Key = camera[0];
            camera[0][0] = first[0].max(0.6);
            if camera.len() > 1 && camera[1][0] <= camera[0][0] {
                camera.remove(0);
            }
            camera.insert(0, [0., k[1], k[2], k[3]]);
        }
        let long = number(s, "beats", 4.) * beat;
        out.shots.push(Shot {
            at: out.seconds,
            long,
            say: word(s, "say"),
            take,
            from: number(s, "from", 0.),
            speed: number(s, "speed", 1.),
            camera,
            clicks: rows(s, "clicks")?,
            title: word(s, "title"),
            text: word(s, "text"),
            link: word(s, "link"),
        });
        out.seconds += long;
    }
    Ok(out)
}

/// Reads the plan named by `--plan`.
pub fn episode(path: &str) -> Result<Episode, Fault> {
    let plan = load(Path::new(path)).map_err(|e| format!("{path}: {e}"))?;
    let seconds = plan.seconds;
    let _ = PLAN.set(plan);
    Ok(Episode {
        name: "takes",
        seconds,
        score,
        film,
        said,
        cuts: &[],
    })
}
fn said() -> Vec<(f32, f32, String)> {
    (plan().shots.iter())
        .filter(|s| !s.say.is_empty() || !s.title.is_empty())
        .map(|s| {
            (
                s.at,
                s.at + s.long - 0.05,
                if s.say.is_empty() {
                    s.title.clone()
                } else {
                    s.say.clone()
                },
            )
        })
        .collect()
}

/// The part of a recording that is seen now, in a window with round corners.
struct Window<'a> {
    source: &'a Picture,
    size: (f32, f32),
    /// Middle and width of what is seen, at moments while the shutter is open.
    seen: Vec<[f32; 3]>,
    /// Where it was just clicked, and how long ago.
    rings: Vec<(f32, f32, f32)>,
    color: [f32; 3],
}
const ROUND: f32 = 26.;
const EDGE: f32 = 4.;
impl Subject for Window<'_> {
    fn plane(&self) -> (f32, f32) {
        (self.size.0 + 2. * EDGE, self.size.1 + 2. * EDGE)
    }
    fn paint(&mut self, view: Rect, scale: f32) -> Picture {
        let long = |v: f32| (v * scale).ceil().max(1.) as usize;
        let mut level = Level::new(long(view.width), long(view.height));
        let (w, h) = self.size;
        let share = 1. / self.seen.len() as f32;
        for y in 0..level.h {
            for x in 0..level.w {
                let (px, py) = (
                    view.x + (x as f32 + 0.5) / scale - EDGE,
                    view.y + (y as f32 + 0.5) / scale - EDGE,
                );
                let (qx, qy) = (
                    (px - w * 0.5).abs() - w * 0.5 + ROUND,
                    (py - h * 0.5).abs() - h * 0.5 + ROUND,
                );
                let out = qx.max(0.).hypot(qy.max(0.)) + qx.max(qy).min(0.) - ROUND;
                let inside = unit(0.5 - out * scale);
                if inside <= 0. {
                    continue;
                }
                // A thin bright rim, so that a dark app does not sink into a dark room.
                let rim = unit(1. - (out + 1.2).abs() / 1.2) * 0.16;
                let mut c = [0.; 4];
                for [mx, my, wide] in &self.seen {
                    let k = wide / w;
                    let p = self.source.sample(
                        mx + (px - w * 0.5) * k,
                        my + (py - h * 0.5) * k,
                        k / scale,
                    );
                    (0..4).for_each(|i| c[i] += p[i] * share);
                }
                if let Some([mx, my, wide]) = self.seen.first() {
                    let k = wide / w;
                    for (cx, cy, since) in &self.rings {
                        let far =
                            ((cx - mx) / k + w * 0.5 - px).hypot((cy - my) / k + h * 0.5 - py);
                        let r = 14. + 46. * arrive(since / 0.45);
                        let ring = unit(1. - (far - r).abs() / 3.) * (1. - unit(since / 0.45));
                        (0..3).for_each(|i| c[i] += (self.color[i] * 1.6 - c[i]) * ring);
                    }
                }
                level.px[y * level.w + x] = c.map(|v| mix(v, 1., rim) * inside);
            }
        }
        Picture {
            view,
            scale,
            levels: vec![level],
        }
    }
    fn edge(&self) -> Option<(Rect, f32)> {
        Some((Rect::new(EDGE, EDGE, self.size.0, self.size.1), ROUND))
    }
}

struct Takes {
    format: Format,
    loud: f32,
    /// The pictures used last, ready to be sampled.
    kept: Vec<((usize, usize), Picture)>,
}
impl Takes {
    /// Room for the window: middle, width and height.
    fn stand(&self, talks: bool) -> (f32, f32, f32, f32) {
        let (hw, hh) = self.format.room();
        let top = if talks { 250. } else { 50. };
        if self.format.wide() && talks {
            // The words are at the left, and the window takes the rest.
            (hw * 0.32, 0., hw * 1.24, hh * 2. - 120.)
        } else {
            (0., top * 0.5, hw * 2. - 80., hh * 2. - top - 60.)
        }
    }
    fn window(&self, shot: &Shot, take: &Take) -> (f32, f32, f32, f32) {
        let (x, y, w, h) = self.stand(!shot.say.is_empty());
        // Never more than was recorded: the window becomes lower instead.
        let same = plan().shots.iter().filter(|o| o.take == shot.take);
        let widest = same
            .flat_map(|o| &o.camera)
            .map(|k| k[3])
            .fold(1., f32::max);
        (x, y, w, h.min(w * take.size.1 / widest))
    }
    fn picture(&mut self, take: usize, index: usize, soft: f32) -> Option<usize> {
        if let Some(i) = self.kept.iter().position(|k| k.0 == (take, index)) {
            return Some(i);
        }
        let path = plan().takes[take].pictures.get(index)?;
        let map = decode_png(&fs::read(path).ok()?).ok()?;
        let mut pixels = Pixmap::with_physical_size(map.width(), map.height(), 1.);
        pixels.data.copy_from_slice(map.rgba());
        let view = Rect::new(0., 0., map.width() as f32, map.height() as f32);
        let mut p = Picture::new(&pixels, view);
        p.soften(soft);
        if self.kept.len() > 2 {
            self.kept.remove(0);
        }
        self.kept.push(((take, index), p));
        Some(self.kept.len() - 1)
    }
}
/// The camera of a shot at second `t` of it, kept inside the recording.
fn eye(shot: &Shot, take: &Take, high: f32, t: f32) -> [f32; 3] {
    let mut now = [shot.camera[0][1], shot.camera[0][2], shot.camera[0][3]];
    for pair in shot.camera.windows(2) {
        let k = glide(span(t, pair[0][0], pair[1][0]));
        if t >= pair[0][0] {
            now = [1, 2, 3].map(|i| mix(pair[0][i], pair[1][i], k));
        }
    }
    let (w, h) = (now[2], now[2] * high);
    let hold = |v: f32, half: f32, all: f32| {
        if half * 2. >= all {
            all * 0.5
        } else {
            v.clamp(half, all - half)
        }
    };
    [
        hold(now[0], w * 0.5, take.size.0),
        hold(now[1], h * 0.5, take.size.1),
        w,
    ]
}
/// Breaks a text into lines no wider than `wide` at `size`.
fn lines(text: &str, wide: f32, size: f32) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for word in text.split_whitespace() {
        let more = out.last().map(|l| format!("{l} {word}"));
        match more.filter(|l| Words::new(l, Color::WHITE).width() * size <= wide) {
            Some(line) => {
                out.pop();
                out.push(line);
            }
            None => out.push(word.into()),
        }
    }
    out
}

impl Film for Takes {
    fn act(&mut self, _: f32, _: f32, ears: &Ears<'_>) {
        let to = ears.part("all").level();
        self.loud += (to - self.loud) * if to > self.loud { 0.4 } else { 0.08 };
    }
    fn frame(&mut self, s: &mut Stage) {
        let plan = plan();
        let t = s.now;
        let tint = plan.colors.map(Color::to_linear_rgb);
        let ink = if plan.light {
            Color::rgb(24, 28, 34)
        } else {
            Color::rgb(244, 248, 250)
        };
        (s.wall, s.gives) = if plan.light {
            (std::array::from_fn(|i| 0.78 + 0.05 * tint[0][i]), 0.10)
        } else {
            (std::array::from_fn(|i| 0.004 + 0.012 * tint[0][i]), 0.13)
        };
        if plan.light {
            (s.bloom, s.corners) = (0., 0.08);
        }
        let (hw, hh) = self.format.room();
        // Two slow lights behind everything breathe with the sound.
        for (i, color) in tint.into_iter().enumerate() {
            let a = t * 0.35 + i as f32 * std::f32::consts::PI;
            let power = 0.35 + 0.55 * self.loud;
            s.lights.push(Light {
                x: a.cos() * hw * 0.8,
                y: a.sin() * hh * 0.7,
                color,
                power,
                reach: 300.,
            });
        }
        for (i, shot) in plan.shots.iter().enumerate() {
            let end = shot.at + shot.long;
            let same =
                |o: Option<&Shot>| o.is_some_and(|o| o.take.is_some() && o.take == shot.take);
            // The same recording goes on in the same window. Another one pushes it out.
            let (before, after) = (
                same(i.checked_sub(1).and_then(|i| plan.shots.get(i))),
                same(plan.shots.get(i + 1)),
            );
            if t < shot.at - 0.2 || t > end + 0.35 {
                continue;
            }
            if let Some(n) = shot.take {
                let since = t - shot.at;
                if (!before || since >= 0.) && (!after || t < end) {
                    self.show(s, shot, n, before, after);
                }
            }
            self.write(s, shot, ink);
        }
    }
}
impl Takes {
    fn show(&mut self, s: &mut Stage, shot: &Shot, n: usize, before: bool, after: bool) {
        let (t, take) = (s.now, &plan().takes[n]);
        let (x, y, w, h) = self.window(shot, take);
        let since = (t - shot.at).max(0.);
        let end = shot.at + shot.long;
        let index = ((shot.from + since * shot.speed) * take.fps) as usize;
        let index = index.min(take.pictures.len() - 1);
        let open = self.format.shutter / self.format.fps;
        let at = |t: f32| eye(shot, take, h / w, t);
        let (a, b) = (at(since - open * 0.5), at(since + open * 0.5));
        let pixel = self.format.w.min(self.format.h) as f32 / 1000.;
        let moved =
            ((a[0] - b[0]).hypot(a[1] - b[1]) + (a[2] - b[2]).abs() * 0.5) * w / a[2] * pixel;
        let moments = ((moved * 0.7) as usize).clamp(1, 16);
        let seen: Vec<_> = (0..moments)
            .map(|m| at(since + open * ((m as f32 + 0.5) / moments as f32 - 0.5)))
            .collect();
        let widest = shot.camera.iter().map(|k| k[3]).fold(1., f32::max);
        let Some(i) = self.picture(n, index, widest / w / pixel) else {
            return;
        };
        let light = plan().colors[0].to_linear_rgb();
        let mut rings = Vec::new();
        for [at, cx, cy] in &shot.clicks {
            let ago = since - at;
            if (0. ..0.45).contains(&ago) {
                rings.push((*cx, *cy, ago));
            }
            let [mx, my, wide] = seen[0];
            let place = (x + (cx - mx) * w / wide, y + (cy - my) * w / wide);
            s.lights.push(Light {
                x: place.0,
                y: place.1,
                color: light,
                power: 1.3 * hit(ago, 0.25),
                reach: 170.,
            });
        }
        let mut window = Window {
            source: &self.kept[i].1,
            size: (w, h),
            seen,
            rings,
            color: light,
        };
        let far = self.format.room().0 * 2.3;
        let from = shot.at;
        s.show(&mut window, 0.5, move |t| {
            let come = if before {
                1.
            } else {
                spring(t - from + 0.2, 1.7, 0.9)
            };
            let go = if after {
                0.
            } else {
                leave(span(t, end - 0.2, end + 0.15))
            };
            Pose::at(x + far * (1. - come) - far * go, y, 1.).leaning(
                1.,
                -3. + 6. * (1. - come) + 6. * go,
                0.,
            )
        });
    }
    /// The words of a shot, or the last card.
    fn write(&self, s: &mut Stage, shot: &Shot, ink: Color) {
        let (hw, hh) = self.format.room();
        let end = shot.at + shot.long;
        let wide = self.format.wide();
        let mut put =
            |line: &str, x: f32, y: f32, size: f32, late: f32, kind: (bool, bool), color: Color| {
                let (left, mono) = kind;
                let mut all = Words::new(line, color).weight(FontWeight::SemiBold);
                if mono {
                    all = all.mono();
                }
                let shift = if left { all.width() * 0.5 * size } else { 0. };
                for (i, (mut word, dx)) in all.split(true).into_iter().enumerate() {
                    // The first frame is the cover: everything is there already.
                    let on = if shot.at <= 0. {
                        0.
                    } else {
                        shot.at + late + i as f32 * 0.07
                    };
                    s.show(&mut word, 0., move |t| {
                        let up = if on <= 0.02 {
                            1.
                        } else {
                            spring(t - on, 2.2, 0.85)
                        };
                        let off = leave(span(t, end - 0.18, end - 0.02));
                        Pose::at(x + shift + dx * size, y + 60. * (1. - up) - 70. * off, size)
                            .seen(unit(up * 1.6) * (1. - off))
                    });
                }
            };
        let accent = plan().colors[0];
        if !shot.title.is_empty() {
            let fit = |text: &str, mono: bool, size: f32| {
                let w = Words::new(text, ink);
                size.min(hw * 1.8 / if mono { w.mono() } else { w }.width())
            };
            put(
                &shot.title,
                0.,
                -70.,
                fit(&shot.title, false, 1.9),
                0.,
                (false, false),
                ink,
            );
            put(
                &shot.text,
                0.,
                90.,
                fit(&shot.text, false, 0.56),
                0.12,
                (false, false),
                ink,
            );
            put(
                &shot.link,
                0.,
                185.,
                fit(&shot.link, true, 0.52),
                0.24,
                (false, true),
                accent,
            );
        } else if !shot.say.is_empty() {
            let alone = shot.take.is_none();
            let room = if alone {
                hw * 1.8
            } else if wide {
                hw * 0.60
            } else {
                hw * 1.84
            };
            let mut size = if alone {
                1.5
            } else if wide {
                0.95
            } else {
                0.92
            };
            let mut all = lines(&shot.say, room, size);
            while all.len() > if wide || alone { 4 } else { 2 } && size > 0.4 {
                size *= 0.94;
                all = lines(&shot.say, room, size);
            }
            let step = 112. * size;
            let left = wide && !alone;
            let x = if left { -hw + 70. } else { 0. };
            let mid = if left || alone { 0. } else { -hh + 145. };
            for (i, line) in all.iter().enumerate() {
                let y = mid + (i as f32 - (all.len() as f32 - 1.) * 0.5) * step;
                put(line, x, y, size, 0.05 + i as f32 * 0.12, (left, false), ink);
            }
        }
    }
}

/// Music that follows the plan: every shot turns the harmony, and every click is a note in it.
fn score() -> Score {
    let plan = plan();
    let long = plan.seconds;
    let end = plan.shots.last().map_or(long, |s| s.at);
    let (mut band, mut drums, mut touch) = (Track::new(long), Track::new(long), Track::new(long));
    const CHORDS: [([f32; 4], f32); 4] = [
        ([57., 64., 67., 72.], 33.),
        ([53., 60., 67., 69.], 41.),
        ([60., 64., 67., 74.], 36.),
        ([55., 62., 67., 71.], 43.),
    ];
    let mut beats = Vec::new();
    for (i, shot) in plan.shots.iter().enumerate() {
        let (notes, root) = CHORDS[i % 4];
        let (l, r) = pad(&notes, shot.long + 0.35, 900., 2_000., i as u32 + 5);
        band.put(shot.at, &l, 0.13, -0.8);
        band.put(shot.at, &r, 0.13, 0.8);
        let last = shot.at >= end;
        let steps = (shot.long / 0.25).round() as usize;
        for n in 0..steps {
            let t = shot.at + n as f32 * 0.25;
            if last && n > 0 {
                break;
            }
            match n % 4 {
                0 => {
                    drums.put(t, &kick(0.5), 0.70, 0.);
                    beats.push(t);
                    band.put(
                        t,
                        &bass(root + if n % 8 == 4 { 12. } else { 0. }, 0.38),
                        0.30,
                        0.,
                    );
                }
                2 => drums.put(t, &snap(), 0.36, 0.1),
                _ => {}
            }
            for half in 0..2 {
                let gain = [0.10, 0.16][n % 2] * [1., 0.8][half];
                drums.put(
                    t + half as f32 * 0.125,
                    &hat(0.04, (i * 97 + n * 7 + half) as u32),
                    gain,
                    0.3,
                );
            }
            if [0, 1, 3, 6].contains(&(n % 8)) {
                band.put(
                    t,
                    &pluck(notes[(n * 3 + i) % 4] + 12., 0.24, 0.5),
                    0.09,
                    if n % 2 == 0 { -0.5 } else { 0.5 },
                );
            }
        }
        if i > 0 {
            touch.put(
                shot.at - 0.25,
                &rush(0.5, 500., 2_800., 0.5, i as u32 * 31),
                0.13,
                0.3,
            );
        }
        for (n, [at, ..]) in shot.clicks.iter().enumerate() {
            touch.put(shot.at + at, &tick(notes[n % 4]), 0.42, 0.);
            touch.put(
                shot.at + at,
                &bell(notes[(n + 1) % 4] + 12., 0.6),
                0.16,
                0.2,
            );
        }
        if last {
            for (n, note) in notes.iter().enumerate() {
                touch.put(
                    shot.at + n as f32 * 0.03,
                    &bell(note + 12., 1.6),
                    0.13,
                    -0.6 + 0.4 * n as f32,
                );
            }
        }
    }
    band.duck(&beats, 0.45, 0.3);
    let mut mix = Track::new(long);
    for part in [&band, &drums, &touch] {
        mix.add(part, 1.);
    }
    let mut wet = Track::new(long);
    wet.add(&touch, 0.6);
    wet.add(&band, 0.35);
    mix.add(&wet.room(1.8, 0.42), 0.26);
    mix.each(|_, s| warm(s, 1.15));
    let n = mix.len();
    let fade = 0.3 * RATE as f32;
    mix.each(|i, s| s * ((n - i) as f32 / fade).min(1.));
    mix.master(-14., 0.84);
    let all = mix.middle();
    Score {
        mix,
        parts: BTreeMap::from([("all", all)]),
    }
}
fn film(format: Format) -> Box<dyn Film> {
    Box::new(Takes {
        format,
        loud: 0.,
        kept: Vec::new(),
    })
}

/// Says where a recording would be shown larger than it is, which makes it soft.
pub fn warnings(format: Format) -> Vec<String> {
    let takes = Takes {
        format,
        loud: 0.,
        kept: Vec::new(),
    };
    let pixel = format.w.min(format.h) as f32 / 1000.;
    let mut out = Vec::new();
    for (i, shot) in plan().shots.iter().enumerate() {
        let Some(take) = shot.take.map(|n| &plan().takes[n]) else {
            continue;
        };
        let (_, _, w, _) = takes.window(shot, take);
        let least = shot.camera.iter().map(|k| k[3]).fold(f32::MAX, f32::min);
        let more = w * pixel / least;
        if more > 1.02 {
            out.push(format!("Shot {} enlarges its recording {more:.1} times. Record it at a higher scale, or stay further away.", i + 1));
        }
    }
    out
}
