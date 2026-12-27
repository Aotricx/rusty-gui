//! "Live." All 42 glance cards at once and in turn: a finger strikes a drum card, and the loop it
//! starts drives everything after it. No scene stands still, and no card is in one scene twice.
mod cast;
mod plan;
mod scenes;
mod score;

use crate::{
    kit::{
        card::{AROUND, Any, INK, SNOW, Tip},
        lens::Pose,
        lettering::Words,
        motion::*,
        picture::{Level, Picture},
        stage::{Format, Stage, Subject},
    },
    make::{Ears, Episode, Film},
};
use cast::{Drive, Now};
use plan::*;
use rusty_gui::prelude::*;

pub fn episodes() -> [Episode; 1] {
    [Episode {
        name: "live",
        seconds: at(LONG),
        score: score::score,
        film: |format| Box::new(Live::new(format)),
        said: || {
            (SAID.iter())
                .map(|s| (at(s.from), at(s.to.min(LONG)), s.lines.join(" ")))
                .collect()
        },
        cuts: &[],
    }]
}

/// How the picture is laid out in a format.
#[derive(Debug, Clone, Copy)]
struct Look {
    /// Half of the picture.
    rx: f32,
    ry: f32,
    wide: bool,
    /// The middle of the card in front, and how large one of its pixels is.
    hero: (f32, f32),
    size: f32,
}
impl Look {
    fn new(f: Format) -> Self {
        let (rx, ry) = f.room();
        let wide = f.wide();
        Self {
            rx,
            ry,
            wide,
            hero: if wide { (360., 0.) } else { (0., 135.) },
            size: if wide { 2.45 } else { 2.35 },
        }
    }
}

/// How long a card needs to turn over, in seconds.
const FLIP: f32 = 0.34;
/// Seconds a card plays before it is seen.
const BEFORE: f32 = 1.2;

/// A card in a scene.
struct Role {
    actor: Any,
    app: Drive,
    /// When it turns over, and whether it is light then.
    flips: Vec<(f32, bool)>,
    light: Option<bool>,
    size: GlanceSize,
}
impl Role {
    fn new(name: &str, size: GlanceSize) -> Self {
        let (widget, app) = cast::card(name);
        let (w, h) = body(size);
        Self {
            actor: Any::with_room(widget, &Theme::default_dark(), w, h, AROUND),
            app,
            flips: vec![(-99., false)],
            light: None,
            size,
        }
    }
    fn light(mut self) -> Self {
        self.flips = vec![(-99., true)];
        self
    }
    fn flip(&mut self, at: f32, light: bool) {
        self.flips.push((at, light));
    }
    /// How far it is turned at `t`, in degrees.
    fn turned(&self) -> impl Fn(f32) -> f32 + 'static {
        let flips = self.flips.clone();
        move |t| {
            let Some((at, _)) = flips.iter().rev().find(|f| f.0 <= t) else {
                return 0.;
            };
            let k = glide(span(t, *at, at + FLIP));
            if k < 0.5 { k * 180. } else { (k - 1.) * 180. }
        }
    }
    fn grow(&mut self, size: GlanceSize) {
        if self.size != size {
            self.size = size;
            let (w, h) = body(size);
            self.actor.host.width = (w + 2. * AROUND) as u32;
            self.actor.host.height = (h + 2. * AROUND) as u32;
        }
    }
    fn act(&mut self, now: Now, themes: &[Theme; 2]) {
        let flip = self.flips.iter().rev().find(|f| f.0 + FLIP * 0.5 <= now.t);
        let light = flip.is_some_and(|f| f.1);
        if self.light != Some(light) {
            self.light = Some(light);
            self.actor.host.theme = themes[usize::from(light)].clone();
        }
        (self.app)(now);
        self.actor.tick(now.dt);
    }
}
/// How wide and high a card is.
fn body(size: GlanceSize) -> (f32, f32) {
    match size {
        GlanceSize::Small => (160., 170.),
        GlanceSize::Medium => (340., 170.),
        GlanceSize::Large => (340., 360.),
    }
}

/// A finger on one card: where it is at which second, and when it is down.
struct Finger {
    role: usize,
    keys: Vec<(f32, f32, f32)>,
    down: Vec<(f32, f32)>,
}
impl Finger {
    fn place(&self, t: f32) -> (f32, f32) {
        let i = self.keys.iter().rposition(|k| k.0 <= t).unwrap_or(0);
        let a = self.keys[i];
        let b = self.keys.get(i + 1).copied().unwrap_or(a);
        let k = glide(span(t, a.0, b.0.max(a.0 + 0.01)));
        (mix(a.1, b.1, k), mix(a.2, b.2, k))
    }
    fn act(&self, actor: &mut Any, t: f32, dt: f32) {
        let now = |at: f32| t >= at - 1e-4 && t - dt < at - 1e-4;
        let (x, y) = self.place(t);
        let pos = Point::new(AROUND + x, AROUND + y);
        for (from, to) in &self.down {
            if now(*from) {
                actor.host.layout();
                actor.press(pos);
            } else if now(*to) {
                actor.release(pos);
                actor.point(Point::new(-50., -50.));
            } else if t > *from && t < *to {
                actor.point(pos);
            }
        }
    }
    /// Lays the finger over its card, which stands at `pose`.
    fn show(&self, s: &mut Stage, role: &Role, pose: impl Fn(f32) -> Pose + 'static) {
        let t = s.now;
        let (first, last) = (self.keys[0].0, self.keys[self.keys.len() - 1].0);
        let seen = unit((t - first) * 9. + 1.) * unit((last - t) * 7. + 1.);
        if !(first - 0.12..last + 0.15).contains(&t) {
            return;
        }
        let down = (self.down.iter())
            .map(|(a, b)| unit((t - a + 0.05) * 16.) * (1. - unit((t - b) * 9.)))
            .fold(0., f32::max);
        let (w, h) = body(role.size);
        let middle = (w * 0.5, h * 0.5);
        let place = self.place(t);
        let light = role.light == Some(true);
        s.show(&mut Tip { down, light }, 0., move |t| {
            let pose = pose(t);
            let p = pose.place(middle, place);
            let up = 26. * (1. - down);
            Pose::at(p[0], p[1] + up, pose.size * mix(0.36, 0.29, down))
                .deep(p[2] - 8.)
                .seen(seen)
        });
    }
}

type Draw = fn(&mut Scene, &mut Stage, Look);
/// A part of the film with its own cards.
struct Scene {
    from: f32,
    to: f32,
    roles: Vec<Role>,
    fingers: Vec<Finger>,
    /// Where each card belongs, for scenes that have places.
    places: Vec<(f32, f32)>,
    draw: Draw,
    ready: bool,
    grows: bool,
}
impl Scene {
    fn act(&mut self, t: f32, dt: f32, themes: &[Theme; 2]) {
        let start = at(self.from);
        if t < start - 1.5 * dt || t > at(self.to) + dt {
            return;
        }
        if !self.ready {
            self.ready = true;
            let steps = (BEFORE / dt) as usize;
            for i in 0..steps {
                self.step(t - dt * (steps - i) as f32, dt, themes);
            }
        }
        self.step(t, dt, themes);
        for finger in &self.fingers {
            finger.act(&mut self.roles[finger.role].actor, t, dt);
        }
    }
    fn step(&mut self, t: f32, dt: f32, themes: &[Theme; 2]) {
        let count = |t: f32, part: f32| (t / BEAT * part + 1e-3).floor() as i32;
        let new = |part: f32| {
            let n = count(t, part);
            (n > count(t - dt, part)).then_some(n)
        };
        let now = Now {
            t,
            dt,
            own: t - at(self.from) + BEFORE,
            beat: new(1.),
            half: new(2.),
        };
        for role in &mut self.roles {
            if self.grows {
                role.grow(scenes::grown(t));
            }
            role.act(now, themes);
        }
    }
}

struct Live {
    look: Look,
    scenes: Vec<Scene>,
    themes: [Theme; 2],
}
impl Live {
    fn new(format: Format) -> Self {
        let look = Look::new(format);
        Self {
            look,
            scenes: scenes::all(look),
            themes: [Theme::default_dark(), Theme::default_light()],
        }
    }
}
impl Film for Live {
    fn act(&mut self, t: f32, dt: f32, _: &Ears<'_>) {
        for scene in &mut self.scenes {
            scene.act(t, dt, &self.themes);
        }
    }
    fn frame(&mut self, s: &mut Stage) {
        let beat = s.now / BEAT + 1e-3;
        let look = self.look;
        if let Some(scene) = (self.scenes.iter_mut()).find(|c| (c.from..c.to).contains(&beat)) {
            (scene.draw)(scene, s, look);
        }
        words(s, look);
    }
}

/// A soft dark or bright place that keeps words readable on whatever is behind them.
struct Veil {
    w: f32,
    h: f32,
    color: [f32; 3],
    /// How far the full strength reaches, from 0 to 1.
    full: f32,
}
impl Subject for Veil {
    fn plane(&self) -> (f32, f32) {
        (self.w, self.h)
    }
    fn paint(&mut self, view: Rect, _: f32) -> Picture {
        let scale = 96. / self.w.max(self.h);
        let long = |v: f32| (v * scale).ceil() as usize + 1;
        let mut level = Level::new(long(view.width), long(view.height));
        let soft = |v: f32, long: f32| {
            let far = (v / long * 2. - 1.).abs();
            let k = 1. - span(far, self.full, 1.);
            k * k * (3. - 2. * k)
        };
        for y in 0..level.h {
            for x in 0..level.w {
                let place = |i: usize, from: f32| from + (i as f32 + 0.5) / scale;
                let a = soft(place(x, view.x), self.w) * soft(place(y, view.y), self.h);
                let [r, g, b] = self.color;
                level.px[y * level.w + x] = [r * a, g * a, b * a, a];
            }
        }
        Picture {
            view,
            scale,
            levels: vec![level],
        }
    }
}

/// Whether the room is light at a beat.
fn is_day(beat: f32) -> bool {
    [(TUNNEL + 4., ROUND), (DAY, NIGHT), (WAVES[0], WAVES[1])]
        .iter()
        .any(|(a, b)| (a + 0.3..b + 0.3).contains(&beat))
}
/// What is said now, large and only a moment.
fn words(s: &mut Stage, look: Look) {
    let beat = s.now / BEAT;
    for said in &SAID {
        if !(said.from - 0.1..said.to + 0.4).contains(&beat) {
            continue;
        }
        let last = said.from == END;
        let light = is_day(beat);
        let middle = last || (TUNNEL..SIZES).contains(&said.from);
        let top = !middle
            && (!look.wide
                || said.from >= ROUND && said.from < HAND
                || (LAMP..HEART).contains(&said.from));
        let one = !look.wide && !middle && said.lines.join(" ").len() < 15;
        let lines: Vec<String> = if one || top && look.wide {
            vec![said.lines.join(" ")]
        } else {
            said.lines.iter().map(ToString::to_string).collect()
        };
        let color = if light { INK } else { SNOW };
        let width = |l: &String| Words::new(l, color).width();
        let widest = lines.iter().map(width).fold(1., f32::max);
        let (most, large) = match (look.wide, middle || top) {
            (true, true) => (1200., 1.7),
            (true, false) => (640., 2.2),
            (false, _) => (900., 1.9),
        };
        let size = (most / widest).min(large);
        let high = size * 104.;
        let tall = high * lines.len() as f32;
        let y0 = if last {
            -high * 0.55
        } else if middle {
            0.
        } else if top && look.wide {
            -look.ry + 105.
        } else if top && look.ry > 700. {
            -look.ry + 250. + tall * 0.5
        } else if top {
            -look.ry + 42. + tall * 0.5
        } else {
            0.
        };
        let left = !(middle || top);
        let shown = unit((beat - said.from) * 6.) * (1. - unit((beat - said.to) * 4.));
        let wall = if light {
            [0.80, 0.82, 0.84]
        } else {
            [0.003, 0.003, 0.005]
        };
        let strong = if left { 0.55 } else { 0.86 };
        let mut veil = Veil {
            w: widest * size + 420.,
            h: tall + 330.,
            color: wall,
            full: 0.28,
        };
        let vx = if left {
            -look.rx + 70. + widest * size * 0.5
        } else {
            0.
        };
        s.show_fixed(&mut veil, move |_| {
            Pose::at(vx, y0, 1.).seen(strong * shown)
        });
        let mut n = 0;
        for (i, l) in lines.iter().enumerate() {
            let line = Words::new(l, color);
            let shift = if left {
                -look.rx + 70. + line.width() * 0.5 * size
            } else {
                0.
            };
            let y = y0 + high * (i as f32 - (lines.len() - 1) as f32 * 0.5);
            for (mut word, x) in line.split(true) {
                let from = at(said.from) + 0.075 * n as f32;
                n += 1;
                let to = at(said.to);
                s.show_fixed(&mut word, move |t| {
                    let up = spring(t - from, 2.6, 0.62);
                    let gone = leave(span(t, to, to + 0.14));
                    Pose::at(
                        shift + x * size,
                        y + 90. * (1. - up) - 60. * gone,
                        size * mix(1.35, 1., up),
                    )
                    .leaning(0., 0., -5. * (1. - up))
                    .seen(unit((t - from) * 14.) * (1. - gone))
                });
            }
        }
        if last {
            let from = at(END + 1.);
            let address = Words::new(ADDRESS, color);
            let small = (if look.wide { 900. } else { 860. } / address.width()).min(1.);
            let rest =
                Words::new("Pure Rust. No dependencies. Free.", color).weight(FontWeight::Medium);
            let tiny = (if look.wide { 700. } else { 760. } / rest.width()).min(0.5);
            for (mut line, size, y, from) in [
                (address, small, high * 0.62, from),
                (rest, tiny, high * 0.62 + 128., from + BEAT),
            ] {
                s.show_fixed(&mut line, move |t| {
                    let up = spring(t - from, 2., 0.8);
                    Pose::at(0., y + 50. * (1. - up), size).seen(unit((t - from) * 8.))
                });
            }
        }
    }
}
