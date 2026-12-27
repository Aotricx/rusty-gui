//! "One day." Eight glance cards tell it from the alarm to the countdown. Each rises from its
//! place on a board, grows from small to large in its own way, does its work and goes home. At
//! the end the camera sees the whole board.
mod cast;
mod plan;
mod score;

use crate::{
    kit::{
        actor::Actor,
        lens::{Camera, FAR, Pose},
        lettering::Words,
        motion::*,
        picture::Picture,
        stage::{Flood, Format, Light, Stage, Subject},
    },
    make::{Ears, Episode, Film},
};
use cast::{AROUND, Cast, SLOW};
use plan::*;
use rusty_gui::{Pixmap, prelude::*};

const SNOW: Color = Color::rgb(243, 248, 250);
const INK: Color = Color::rgb(22, 28, 34);
/// How far a card comes toward the camera.
const LIFT: f32 = -400.;

pub fn episodes() -> [Episode; 1] {
    [Episode {
        name: "glance",
        seconds: LONG,
        score: score::score,
        film: |format| Box::new(Day::new(format)),
        said: || {
            (SAID.iter())
                .map(|s| (s.at, s.to, s.lines.join(" ")))
                .collect()
        },
        cuts: &[],
    }]
}

/// Where the camera is: its middle, and how near.
#[derive(Debug, Clone, Copy)]
struct Eye {
    x: f32,
    y: f32,
    zoom: f32,
}
impl Eye {
    /// The pose for something that is to stand at `x` and `y` of the picture, in front.
    fn front(self, x: f32, y: f32, size: f32) -> Pose {
        // What is lifted is nearer the more the camera is zoomed in.
        let k = (FAR + LIFT * self.zoom) / FAR / self.zoom;
        Pose::at(self.x + x * k, self.y + y * k, size * k).deep(LIFT)
    }
}

/// How the picture is laid out in a format: the middle of the card, and how large it is there
/// while it is small, medium and large: its width in thousandths.
#[derive(Debug, Clone, Copy)]
struct Look {
    card: (f32, f32),
    sizes: [f32; 3],
    /// Left edge or middle of the words, and how large they are.
    words: (f32, f32),
    wide: bool,
    /// Where the board stands in the end, and how near the camera is.
    board: (f32, f32),
}
fn look(f: Format) -> Look {
    if f.wide() {
        Look {
            card: (400., 0.),
            sizes: [500., 780., 780.],
            words: (-790., 0.),
            wide: true,
            board: (45., 1.04),
        }
    } else {
        Look {
            card: (0., 128.),
            sizes: [650., 890., 790.],
            words: (0., -310.),
            wide: false,
            board: (62., 1.07),
        }
    }
}

struct Day {
    look: Look,
    /// The middle of every place on the board: the eight, then the others.
    homes: [(f32, f32); 8],
    corners: Vec<(f32, f32)>,
    cast: Cast,
    themes: [Theme; 2],
    worn: Vec<Option<bool>>,
}

impl Day {
    fn new(format: Format) -> Self {
        let plan = if format.wide() { &WIDE } else { &TALL };
        let (w, h) = (
            plan.columns as f32 * 180. - 20.,
            plan.rows as f32 * 190. - 20.,
        );
        let middle = |home: &Home| {
            let (bw, bh) = body(home.2);
            (
                home.0 as f32 * 180. + bw * 0.5 - w * 0.5,
                home.1 as f32 * 190. + bh * 0.5 - h * 0.5,
            )
        };
        let themes = [Theme::default_dark(), Theme::default_light()];
        Self {
            look: look(format),
            homes: plan.day.each_ref().map(middle),
            corners: plan.others.iter().map(|o| middle(&o.1)).collect(),
            worn: vec![None; 8 + plan.others.len()],
            cast: Cast::new(plan, &themes[0]),
            themes,
        }
    }
    /// Which light is at a place of the room.
    fn is_light(&self, x: f32, y: f32, t: f32) -> bool {
        let m = MOODS.iter().rposition(|m| m.at <= t).unwrap_or(0);
        let from = self.homes[MOODS[m].from];
        let far = (x - from.0).hypot(y - from.1);
        let since = t - MOODS[m].at;
        if since >= OVER || far < spread(since) + 60. {
            MOODS[m].light
        } else {
            MOODS[m.saturating_sub(1)].light
        }
    }
    /// Where a card is on its way between the board and the front, from 0 to 1.
    fn near(i: usize, t: f32) -> f32 {
        let up = if i == ALARM {
            1.
        } else {
            glide(span(t, AT[i] - 0.4, AT[i] + 0.4))
        };
        up * (1. - glide(span(t, goes(i), goes(i) + 0.8)))
    }
}

/// How far a new light has come.
fn spread(since: f32) -> f32 {
    950. * (since.max(0.) / 0.4).powf(1.4)
}
/// Where the camera looks.
fn eye(homes: &[(f32, f32); 8], look: &Look, t: f32) -> Eye {
    let mut e = Eye {
        x: homes[0].0,
        y: homes[0].1,
        zoom: 1.3,
    };
    for (i, home) in homes.iter().enumerate().skip(1) {
        let k = glide(span(t, AT[i] - 0.45, AT[i] + 0.45));
        e.x = mix(e.x, home.0, k);
        e.y = mix(e.y, home.1, k);
        // On its way it sees a little more of the board.
        e.zoom -= 0.35 * (k * std::f32::consts::PI).sin();
    }
    let k = glide(span(t, BOARD - 0.3, BOARD + 1.3));
    e.x = mix(e.x, 0., k);
    e.y = mix(e.y, look.board.0, k);
    let closer = 0.035 * span(t, BOARD + 1.3, LONG);
    e.zoom = mix(e.zoom, look.board.1 * (1. + closer), k);
    e
}
/// The part of a card that is seen while it grows, in its own pixels: it opens from its corner.
fn open(i: usize, t: f32, full: (f32, f32)) -> (f32, f32) {
    let small = body(GlanceSize::Small);
    let (m, l) = grows(i);
    let grown = |at: f32| 1. - (1. - unit((t - at + 1. / 60.) / SLOW)).powi(3);
    // By the size it has, and not by the time: the shutter is open a little around it.
    if t < m - 0.1 || t >= goes(i) - 0.1 || full.0 <= small.0 {
        full
    } else if full.1 <= small.1 {
        (mix(small.0, full.0, grown(m)), full.1)
    } else {
        (full.0, mix(small.1, full.1, grown(l)))
    }
}

impl Film for Day {
    fn act(&mut self, t: f32, dt: f32, _: &Ears<'_>) {
        let e = eye(&self.homes, &self.look, t);
        for i in 0..self.worn.len() {
            let home = *(self.homes.iter().chain(&self.corners))
                .nth(i)
                .unwrap_or(&(0., 0.));
            // In front of everybody it is where the camera is.
            let at = if i < 8 && Self::near(i, t) > 0.5 {
                let p = e.front(self.look.card.0, self.look.card.1, 1.);
                (p.x, p.y)
            } else {
                home
            };
            let light = self.is_light(at.0, at.1, t);
            if self.worn[i] != Some(light) {
                self.worn[i] = Some(light);
                self.cast.actor(i).host.theme = self.themes[usize::from(light)].clone();
            }
        }
        self.cast.act(t, dt);
    }

    fn frame(&mut self, s: &mut Stage) {
        let t = s.now;
        let look = self.look;
        let homes = self.homes;
        let e = eye(&homes, &look, t);
        let away = 1. - glide(span(t, BOARD - 0.3, BOARD + 0.9));
        s.camera = Box::new(move |t| {
            let e = eye(&homes, &look, t);
            Camera {
                x: e.x,
                y: e.y,
                zoom: e.zoom,
                open: 105. * away,
                focus: LIFT * away * e.zoom,
                ..Camera::default()
            }
        });

        // The room, and light that spreads over it.
        let wall = |light: bool| -> ([f32; 3], f32) {
            if light {
                ([0.78, 0.80, 0.82], 0.06)
            } else {
                ([0.0030, 0.0032, 0.0042], 0.13)
            }
        };
        let m = MOODS.iter().rposition(|m| m.at <= t).unwrap_or(0);
        let since = t - MOODS[m].at;
        let was = if since < OVER { m.saturating_sub(1) } else { m };
        (s.wall, s.gives) = wall(MOODS[was].light);
        if since < OVER {
            let from = if t < BOARD {
                look.card
            } else {
                let from = homes[MOODS[m].from];
                ((from.0 - e.x) * e.zoom, (from.1 - e.y) * e.zoom)
            };
            let (wall, gives) = wall(MOODS[m].light);
            s.flood = Some(Flood {
                x: from.0,
                y: from.1,
                far: spread(since) * e.zoom,
                wall,
                gives,
            });
        }
        let day = |light: bool| if light { 1. } else { 0. };
        let k = mix(
            day(MOODS[was].light),
            day(MOODS[m].light),
            span(since, 0., 0.5),
        );
        s.corners = mix(0.28, 0.06, k);
        s.bloom = mix(0.045, 0., k);

        // Every chapter has the light of its card.
        let mut color = [0.; 3];
        for i in 0..8 {
            let c = cast::glow(i).to_linear_rgb();
            let k = Self::near(i, t) + if i == SUMMER { 1. - away } else { 0. };
            (0..3).for_each(|n| color[n] += c[n] * k);
        }
        let at = e.front(look.card.0 * away, look.card.1 * away, 1.);
        let beat = if (AT[RUN]..goes(RUN)).contains(&t) {
            hit((t / HEART).fract() * HEART, 0.16)
        } else {
            0.
        };
        s.lights.push(Light {
            x: at.x,
            y: at.y,
            color,
            power: mix(0.34 + 0.22 * beat, 0.12, k),
            reach: 620.,
        });

        // The board, and in front of it who is on.
        for n in 0..self.corners.len() {
            let up = spring(t - joins(n), 2., 0.72);
            if up > 0. {
                let at = self.corners[n];
                let pose = Pose::at(at.0, at.1, 0.4 + 0.6 * up).seen(unit((t - joins(n)) * 8.));
                s.show(self.cast.actor(8 + n), 0.5, move |_| pose);
            }
        }
        let mut order: Vec<usize> = (0..8).collect();
        // Who comes is in front of who leaves.
        order.sort_by_key(|i| Self::near(*i, t) > 0.);
        for i in order {
            let enters = AT[i] - 0.6;
            if t < enters {
                continue;
            }
            let full = self.cast.size(i);
            // What is only on the board steps back while somebody else is on.
            let near = Self::near(i, t);
            let near = if t < AT[i] + 0.4 { near * 5. } else { near };
            let rest = mix(0.24, 1., (1. - away).max(near).min(1.));
            let seen = rest * unit((t - enters) * 6.).max(if i == ALARM { 1. } else { 0. });
            let pose = move |t: f32| at_front(&homes, &look, i, t, full).seen(seen);
            let mut tile = Tile {
                frame: open(i, t, full),
                actor: self.cast.actor(i),
            };
            s.show(&mut tile, 0.5, pose);
        }
        for touch in &TOUCHES {
            self.finger(s, touch);
        }
        self.words(s, e);
    }
}
/// Where one of the eight is at `t`, on the board or in front of it.
fn at_front(homes: &[(f32, f32); 8], look: &Look, i: usize, t: f32, full: (f32, f32)) -> Pose {
    let e = eye(homes, look, t);
    let k = Day::near(i, t);
    let (m, l) = grows(i);
    let [a, b, c] = look.sizes;
    let (w, h) = open(i, t, full);
    // Its width on the picture changes smoothly, whatever layout it has.
    let on = |x: f32| arrive(span(t, x, x + 0.5));
    let size = mix(mix(a, b, on(m)), c, on(l)) / w.min(340.);
    let front = e.front(look.card.0, look.card.1, size);
    let home = homes[i];
    let size = mix(1., front.size, k);
    // It breathes a little, as somebody holds it.
    let sway = k * 1.6;
    Pose::at(
        mix(home.0, front.x, k) + (full.0 - w) * 0.5 * size,
        mix(home.1, front.y, k) + (full.1 - h) * 0.5 * size,
        size,
    )
    .deep(LIFT * k)
    .leaning(
        sway * (t * 0.9).sin() * 0.7,
        sway * (t * 0.7 + 1.).cos() * -1.6,
        0.,
    )
}

/// A card while it grows: what it has below its edge already is not seen yet.
struct Tile<'a> {
    actor: &'a mut Any,
    frame: (f32, f32),
}
impl Subject for Tile<'_> {
    fn plane(&self) -> (f32, f32) {
        self.actor.plane()
    }
    fn paint(&mut self, view: Rect, scale: f32) -> Picture {
        let plane = self.actor.plane();
        let full = (plane.0 - 2. * AROUND, plane.1 - 2. * AROUND);
        if full.0 - self.frame.0 < 0.5 && full.1 - self.frame.1 < 0.5 {
            return self.actor.paint(view, scale);
        }
        let host = &mut self.actor.host;
        host.scale_factor = scale;
        host.layout();
        let long = |v: f32| (v * scale).ceil().max(1.) as u32;
        let mut map = Pixmap::with_physical_size(long(view.width), long(view.height), scale);
        map.scale_factor = scale;
        let ctx = host.context();
        let mut c = map.canvas_at(Point::new(view.x, view.y));
        let card = Rect::new(AROUND, AROUND, self.frame.0, self.frame.1);
        let theme = ctx.theme;
        let round = CornerRadii::all(theme.radii.xxl);
        if theme.mode == ThemeMode::Light {
            c.draw_elevation_shadow(card, round, 1, theme.mode);
        }
        c.fill_rounded_rect(card, round, theme.palette.surface);
        let edge = theme.palette.border_subtle;
        c.stroke_rounded_rect(card, round, theme.border_width(), edge);
        // Rows on their way can start beside the card. The edges that move keep the room that a
        // corner of what is in it needs.
        let inner = Rect::new(card.x, card.y, card.width - 8., card.height - 8.);
        c.push_clip(inner);
        host.widget.paint(&mut c, &ctx);
        c.pop_clip();
        drop(c);
        Picture::new(&map, view)
    }
}

/// The tip of a finger: a disc that the picture shows through.
struct Tip {
    down: f32,
    light: bool,
}
impl Subject for Tip {
    fn plane(&self) -> (f32, f32) {
        (100., 100.)
    }
    fn paint(&mut self, view: Rect, scale: f32) -> Picture {
        let long = |v: f32| (v * scale).ceil().max(1.) as u32;
        let mut map = Pixmap::with_physical_size(long(view.width), long(view.height), scale);
        map.scale_factor = scale;
        let mut c = map.canvas_at(Point::new(view.x, view.y));
        let o = Point::new(50., 50.);
        let r = mix(40., 32., self.down);
        let (fill, rim) = if self.light { (INK, SNOW) } else { (SNOW, INK) };
        c.fill_circle(o, r + 2., rim.with_alpha(0.35));
        c.fill_circle(o, r, fill.with_alpha(mix(0.5, 0.8, self.down)));
        drop(c);
        Picture::new(&map, view)
    }
}

impl Day {
    fn finger(&mut self, s: &mut Stage, touch: &Touch) {
        let t = s.now;
        let (come, leave) = (touch.press - 0.6, touch.free + 0.1);
        if !(come..leave + 0.35).contains(&t) {
            return;
        }
        let full = self.cast.size(touch.card);
        let pose = at_front(&self.homes, &self.look, touch.card, t, full);
        let to = cast::place(touch, t);
        // It comes from below, on the side of the hand.
        let far = 1. - arrive(span(t, come, touch.press - 0.05)) + 0.7 * leave_k(t, leave);
        let at = (AROUND + to.0 + 70. * far, AROUND + to.1 + 110. * far);
        let middle = (full.0 * 0.5 + AROUND, full.1 * 0.5 + AROUND);
        let p = pose.place(middle, at);
        let down = unit((t - touch.press + 0.05) * 14.) * (1. - unit((t - touch.free) * 10.));
        let seen = unit((t - come) * 6.) * (1. - leave_k(t, leave));
        let light = self.worn[touch.card] == Some(true);
        let size = 0.62 * pose.size * 0.42;
        s.show(&mut Tip { down, light }, 0., move |_| {
            Pose::at(p[0], p[1], size).deep(p[2] - 6.).seen(seen)
        });
    }

    fn words(&self, s: &mut Stage, e: Eye) {
        let t = s.now;
        let look = self.look;
        // Which light is behind a place of the picture. The edge of new light is soft, so what is
        // to be read there waits until most of it has come.
        let lit = |x: f32, y: f32| {
            let m = MOODS.iter().rposition(|m| m.at <= t).unwrap_or(0);
            let since = t - MOODS[m].at;
            let from = if t < BOARD {
                look.card
            } else {
                let from = self.homes[MOODS[m].from];
                ((from.0 - e.x) * e.zoom, (from.1 - e.y) * e.zoom)
            };
            let far = (x - from.0).hypot(y - from.1);
            let come = since >= OVER || spread(since) * e.zoom > far + 40.;
            MOODS[if come { m } else { m.saturating_sub(1) }].light
        };
        for (n, said) in SAID.iter().enumerate() {
            if !(said.at - 0.05..said.to + 0.25).contains(&t) {
                continue;
            }
            // The same hour stays while the words change.
            let same = |o: Option<&Say>| o.is_some_and(|o| o.clock == said.clock);
            let before = same(n.checked_sub(1).and_then(|n| SAID.get(n)));
            let after = same(SAID.get(n + 1));
            let (lines, size, top) = set(said, &look);
            let high = size * 108.;
            // The hour goes along when the next words are higher or lower.
            let hour = |said: &Say| {
                let (_, size, top) = set(said, &look);
                top - size * 54. - 40.
            };
            let mut y = hour(said);
            if before {
                let on = glide(span(t, said.at - 0.05, said.at + 0.25));
                y = mix(hour(&SAID[n - 1]), y, on);
            }
            let accent = cast::ink(n, lit(look.words.0, y));
            let clock = Words::new(said.clock, accent).weight(FontWeight::Medium);
            if !(after && t >= SAID[n + 1].at - 0.05) {
                let from = if before { -9. } else { said.at };
                let to = if after { 99. } else { said.to };
                let row = Row {
                    at: (look.words.0, y),
                    size: 0.5,
                    left: look.wide,
                    time: (from, to),
                };
                line(s, e, clock, row, None);
            }
            let mut word = 0;
            for (i, l) in lines.iter().enumerate() {
                let words = Words::new(l, SNOW);
                let y = top + high * i as f32;
                let at = said.at + 0.07 * word as f32;
                let row = Row {
                    at: (look.words.0, y),
                    size,
                    left: look.wide,
                    time: (at, said.to),
                };
                line(s, e, words, row, Some(&lit));
                word += l.split(' ').count();
            }
        }
        // Whose board it is.
        if t > NAME - 0.1 {
            let (y, size) = if look.wide { (426., 0.9) } else { (512., 0.93) };
            let address = Words::new("aotricx.dev/rusty-gui", SNOW);
            line(s, e, address, Row::middle(y, size, (NAME, 99.)), Some(&lit));
        }
        if (BOARD + 0.4..NAME + 0.2).contains(&t) {
            let y = if look.wide { 426. } else { 512. };
            let words = Words::new("Your day, at a glance.", SNOW);
            let size = if look.wide { 0.98 } else { 0.86 };
            let row = Row::middle(y, size, (BOARD + 0.5, NAME - 0.3));
            line(s, e, words, row, Some(&lit));
        }
    }
}
fn leave_k(t: f32, from: f32) -> f32 {
    glide(span(t, from, from + 0.35))
}
/// The lines of what is said, how large they are, and where the middle of the first one is.
fn set(said: &Say, look: &Look) -> (Vec<String>, f32, f32) {
    let lines = lines(said, look.wide);
    let widest = lines.iter().map(|l| Words::new(l, SNOW).width());
    let widest = widest.fold(1., f32::max);
    let (most, large) = if look.wide { (670., 1.5) } else { (900., 1.25) };
    let size = (most / widest).min(large);
    let high = size * 108.;
    let more = high * (lines.len() - 1) as f32;
    let top = if look.wide {
        look.words.1 - more * 0.5 + 26.
    } else {
        look.words.1 - more - high * 0.5
    };
    (lines, size, top)
}
/// The lines of what is said: as planned in a wide picture, one or two in a tall one.
fn lines(said: &Say, wide: bool) -> Vec<String> {
    if wide {
        return said.lines.iter().map(ToString::to_string).collect();
    }
    let all = said.lines.join(" ");
    if all.chars().count() < 23 {
        return vec![all];
    }
    // Where both halves are most alike.
    let half = all.len() / 2;
    let spaces = all.match_indices(' ').map(|(i, _)| i);
    let at = spaces.min_by_key(|i| i.abs_diff(half)).unwrap_or(half);
    vec![all[..at].into(), all[at + 1..].into()]
}
/// Where a line stands: its left end or its middle, how large it is, when it comes and leaves.
#[derive(Debug, Clone, Copy)]
struct Row {
    at: (f32, f32),
    size: f32,
    left: bool,
    time: (f32, f32),
}
impl Row {
    fn middle(y: f32, size: f32, time: (f32, f32)) -> Self {
        Self {
            at: (0., y),
            size,
            left: false,
            time,
        }
    }
}
/// One line, word by word: it rises into its place, and leaves upward. With `light` every word
/// can be read on the light at its place.
fn line(s: &mut Stage, e: Eye, words: Words, row: Row, light: Option<&dyn Fn(f32, f32) -> bool>) {
    let ((x, y), size, (from, to)) = (row.at, row.size, row.time);
    let t = s.now;
    let shift = if row.left {
        words.width() * 0.5 * size
    } else {
        0.
    };
    for (n, (mut word, at)) in words.split(true).into_iter().enumerate() {
        let from = from + 0.07 * n as f32;
        let up = spring(t - from, 1.9, 0.86);
        let gone = leave(span(t, to - 0.02, to + 0.2));
        let seen = unit((t - from) * 9.) * (1. - gone);
        if seen <= 0. {
            continue;
        }
        if let Some(light) = light {
            let there = light(x + shift + at * size, y);
            word.color = if there { INK } else { SNOW };
        }
        let y = y + 46. * size * (1. - up) - 30. * gone;
        let pose = e.front(x + shift + at * size, y, size).seen(seen);
        s.show(&mut word, 0., move |_| pose);
    }
}
/// An actor with any card in it.
type Any = Actor<Box<dyn Widget>>;
