//! "Hi. I'm a widget." The orb introduces itself and its nineteen friends.
//!
//! All of them float in one large room around it. The orb flies from one to the next and presses
//! them, the camera follows, and at the end it steps back.
mod cast;
mod plan;
mod score;

use crate::{
    kit::{
        actor::Actor,
        lens::{Camera, Pose},
        lettering::Words,
        motion::*,
        stage::{Flood, Format, Light, Stage},
    },
    make::{Ears, Episode, Film, Score},
};
use cast::{Cast, NAMES};
use plan::*;
use rusty_gui::{LiveCaptions, Toast, media, prelude::*};
use std::{rc::Rc, sync::OnceLock, time::Duration};

/// The radius of the ball in the plane of its widget.
const BALL: f32 = 106.;

/// Where one friend is in the room.
#[derive(Debug, Clone, Copy)]
struct Spot {
    pose: Pose,
    /// Its size in the room.
    w: f32,
    h: f32,
    /// The zoom at which it fills the frame.
    near: f32,
}
/// Where the orb is and how large.
#[derive(Debug, Clone, Copy)]
struct Stop {
    at: f32,
    x: f32,
    y: f32,
    r: f32,
}
/// Where the camera looks from then on.
#[derive(Debug, Clone, Copy)]
struct View {
    at: f32,
    x: f32,
    y: f32,
    zoom: f32,
    tip: f32,
    turn: f32,
    roll: f32,
    pace: f32,
}

/// How the opening is laid out in this format.
#[derive(Debug, Clone, Copy)]
struct Hero {
    x: f32,
    y: f32,
    r: f32,
    text: (f32, f32),
    size: f32,
    /// Whether lines begin at `text` instead of being centered on it.
    left: bool,
    wave: (f32, f32, f32),
}
fn hero(f: Format) -> Hero {
    if f.wide() {
        Hero { x: -430., y: 0., r: 275., text: (-20., 0.), size: 1.32, left: true, wave: (380., 190., 1.7) }
    } else if f.tall() {
        let (_, hh) = f.room();
        Hero { x: 0., y: -0.24 * hh, r: 300., text: (0., 0.55 * hh), size: 1.42, left: false, wave: (0., 0.82 * hh, 1.9) }
    } else {
        Hero { x: 0., y: -125., r: 235., text: (0., 295.), size: 1.36, left: false, wave: (0., 425., 1.6) }
    }
}

struct Friends {
    format: Format,
    cast: Cast,
    orb: Actor<Orb>,
    spots: Rc<Vec<Spot>>,
    route: Rc<Vec<Stop>>,
    views: Rc<Vec<View>>,
    light: bool,
    /// The card that is carried, before it is.
    cards: Point,
    /// How loud it is, a little slower than the ear.
    loud: f32,
}

/// Finds a place for everybody: a spiral, then everyone steps back until nobody touches.
fn arrange(sizes: &[(f32, f32)], format: Format) -> Vec<(f32, f32)> {
    let (hw, hh) = format.room();
    let (ax, ay) = ((hw / hh).sqrt(), (hh / hw).sqrt());
    let mut turn = -1.9_f32;
    let mut out: Vec<(f32, f32)> = (0..sizes.len())
        .map(|i| {
            let r = 560. + 62. * i as f32;
            let at = (r * turn.cos() * ax, r * turn.sin() * ay);
            turn += 560. / r;
            at
        })
        .collect();
    // The last one speaks for all of them, right below the orb.
    if let Some(last) = out.last_mut() {
        *last = (0., 470.);
    }
    let fixed = out.len() - 1;
    for _ in 0..900 {
        for i in 0..out.len() {
            if i != fixed {
                out[i] = (out[i].0 * 0.997, out[i].1 * 0.997);
            }
            for j in 0..i {
                let need = |f: fn(&(f32, f32)) -> f32| (f(&sizes[i]) + f(&sizes[j])) * 0.5 + 56.;
                let (dx, dy) = (out[i].0 - out[j].0, out[i].1 - out[j].1);
                let (ox, oy) = (need(|s| s.0) - dx.abs(), need(|s| s.1) - dy.abs());
                if ox > 0. && oy > 0. {
                    let (mx, my) = if ox < oy {
                        (ox * 0.5 * dx.signum(), 0.)
                    } else {
                        (0., oy * 0.5 * dy.signum())
                    };
                    let (a, b) = (
                        if i == fixed { 0. } else if j == fixed { 2. } else { 1. },
                        if j == fixed { 0. } else if i == fixed { 2. } else { 1. },
                    );
                    out[i] = (out[i].0 + mx * a, out[i].1 + my * a);
                    out[j] = (out[j].0 - mx * b, out[j].1 - my * b);
                }
            }
            // Room for the orb in the middle.
            let (w, h) = (sizes[i].0 * 0.5 + 330., sizes[i].1 * 0.5 + 330.);
            let (x, y) = out[i];
            if i != fixed && x.abs() < w && y.abs() < h {
                if w - x.abs() < h - y.abs() {
                    out[i].0 = w * x.signum();
                } else {
                    out[i].1 = h * y.signum();
                }
            }
        }
    }
    out
}

impl Friends {
    fn new(format: Format) -> Self {
        let samples = PEAKS.get().cloned().unwrap_or_default();
        let words = LiveCaptions::new(score::words());
        let mut cast = Cast::new(samples, LONG, words);
        let (hw, hh) = format.room();
        let bodies: Vec<_> = cast.all().iter().map(|a| a.body()).collect();
        // Everybody is about equally large in the room, whatever they are in pixels.
        let sizes: Vec<(f32, f32, f32)> = (bodies.iter())
            .map(|(w, h)| {
                let k = (165_000. / (w * h)).sqrt().min(560. / w).min(430. / h);
                (w * k, h * k, k)
            })
            .collect();
        let flat: Vec<_> = sizes.iter().map(|s| (s.0, s.1 + 60.)).collect();
        let places = arrange(&flat, format);
        let spots: Vec<Spot> = (sizes.iter().zip(&places).enumerate())
            .map(|(i, ((w, h, k), (x, y)))| {
                let lean = |a: usize| ((i * a) % 7) as f32 / 6. * 2. - 1.;
                let wide = if format.wide() { 0.62 } else { 0.86 };
                let near = (hw * 2. * wide / w).min(hh * 2. * 0.62 / (h + 40.));
                Spot {
                    pose: Pose::at(*x, y - 30., *k).leaning(lean(3) * 3., lean(5) * 4., 0.),
                    w: *w,
                    h: *h,
                    near,
                }
            })
            .collect();
        let me = hero(format);
        let mut film = Self {
            format,
            orb: cast::orb(OrbState::Speaking, &cast::theme(false)),
            route: Rc::new(Vec::new()),
            views: Rc::new(Vec::new()),
            spots: Rc::new(spots),
            cards: cast.board.part("KanbanCard", 2),
            cast,
            light: false,
            loud: 0.,
        };
        film.route = Rc::new(film.fly(me));
        film.views = Rc::new(film.look(me));
        film
    }
    /// The place in the room of a point of friend `i`.
    fn on(&self, i: usize, plane: (f32, f32), p: Point) -> (f32, f32) {
        let at = self.spots[i].pose.place((plane.0 * 0.5, plane.1 * 0.5), (p.x, p.y));
        (at[0], at[1])
    }
    /// What the orb touches, and when: friend, second, point of its widget.
    fn touches(&mut self) -> Vec<(usize, f32, Point)> {
        let c = &mut self.cast;
        let mut out = vec![
            (2, 11.9, c.record.place(0.5, 0.31)),
            (3, 13.4, c.gauge.place(0.93, 0.86)),
            (4, 14.5, c.track.part("Play", 0)),
            (5, 16.0, c.compare.place(0.012, 0.5)),
            (5, 16.95, c.compare.place(0.988, 0.5)),
            (6, 17.7, c.code.place(0.09, 0.5)),
            (6, 18.4, c.code.place(0.95, 0.5)),
            (7, 18.8, c.tags.place(0.62, 0.5)),
            (7, TAG_IN, c.tags.place(0.8, 0.5)),
        ];
        for (i, t) in STARS.iter().enumerate() {
            out.push((8, *t, c.stars.place(0.1 + 0.2 * i as f32, 0.5)));
        }
        let (a, b) = (c.range.part("RangeSliderHandle", 0), c.range.part("RangeSliderHandle", 1));
        let long = (b.x - a.x) / 420.;
        out.push((9, 21.25, a));
        out.push((9, 21.5, Point::new(a.x + 80. * long, a.y)));
        out.push((9, 21.62, b));
        out.push((9, 21.87, Point::new(b.x - 130. * long, b.y)));
        for (i, t) in STEPS.iter().enumerate() {
            out.push((10, *t, c.steps.place(0.09 + 0.273 * i as f32, 0.28)));
        }
        out.push((11, 23.35, c.dates.place(0.79, 0.36)));
        out.push((11, 24.1, c.dates.place(0.36, 0.62)));
        out.push((12, 24.85, c.dial.place(0.5, 0.5)));
        out.push((12, 25.35, c.dial.place(0.5, 0.5 - 0.86)));
        out.push((13, 26.2, c.year.place(0.2, 0.4)));
        out.push((13, 26.9, c.year.place(0.9, 0.5)));
        out.push((14, 27.3, c.glow.place(0.04, 0.02)));
        out.push((14, 27.85, c.glow.place(0.96, 0.02)));
        let card = c.board.part("KanbanCard", 2);
        out.push((15, 28.35, card));
        out.push((15, 28.95, Point::new(card.x + 181., card.y + 40.)));
        out.push((16, 29.7, c.toasts.place(0.92, 0.25)));
        out.push((16, 30.3, c.toasts.place(0.92, 0.6)));
        out.push((17, 30.75, c.tour.place(0.86, 0.55)));
        out.push((17, 31.5, c.tour.place(0.86, 0.75)));
        out
    }
    fn fly(&mut self, me: Hero) -> Vec<Stop> {
        let mut out = vec![
            Stop { at: 0., x: me.x, y: me.y, r: me.r },
            Stop { at: NUMBER - 0.45, x: me.x, y: me.y, r: me.r },
        ];
        let (up, r) = if self.format.wide() { ((-330., -230.), 90.) } else { ((-250., -300.), 90.) };
        out.push(Stop { at: NUMBER, x: up.0, y: up.1, r });
        out.push(Stop { at: FRIENDS - 0.25, x: up.0 + 20., y: up.1 - 10., r });
        let planes: Vec<_> = self.cast.all().iter().map(|a| a.plane()).collect();
        for (i, at, p) in self.touches() {
            let (x, y) = self.on(i, planes[i], p);
            let r = 40. / self.spots[i].near;
            // Beside what it touches, like a finger that does not hide it.
            out.push(Stop { at, x: x + r * 0.95, y: y + r * 0.95, r });
        }
        out.push(Stop { at: ALL + 0.1, x: 0., y: 0., r: 215. });
        out.push(Stop { at: END, x: 0., y: 0., r: 215. });
        out.push(Stop { at: END + 0.7, x: me.x, y: me.y, r: me.r });
        out
    }
    fn look(&self, me: Hero) -> Vec<View> {
        let still = View { at: 0., x: 0., y: 0., zoom: 1., tip: 0., turn: 0., roll: 0., pace: 0.9 };
        let _ = me;
        let mut out = vec![
            still,
            View { at: LISTEN - 0.05, zoom: 1.03, turn: -5., ..still },
            View { at: THINK - 0.05, zoom: 1.07, turn: 5., roll: 0.6, ..still },
            View { at: SPEAK - 0.05, zoom: 1.12, turn: 0., roll: -0.6, ..still },
            View { at: BROUGHT - 0.1, zoom: 1., ..still },
        ];
        for (i, at) in MEET {
            let s = &self.spots[i];
            let side = if i % 2 == 0 { 1. } else { -1. };
            out.push(View {
                at: at - 0.17,
                x: s.pose.x,
                y: s.pose.y + s.h * 0.5 * 0.14,
                zoom: s.near,
                tip: side * 1.5,
                turn: -side * 5.,
                roll: 0.,
                pace: 1.15,
            });
        }
        let (hw, hh) = self.format.room();
        let last = &self.spots[18];
        out.push(View {
            at: ALL - 0.2,
            x: 0.,
            y: (last.pose.y + last.h * 0.5 - 260.) * 0.5,
            zoom: (hw * 1.5 / last.w).min(hh * 2. * 0.8 / (last.pose.y + last.h * 0.5 + 260.)),
            pace: 1.,
            ..still
        });
        let far = |f: fn(&Spot) -> f32| self.spots.iter().map(f).fold(0., f32::max);
        let wide = far(|s| s.pose.x.abs() + s.w * 0.5) + 40.;
        let high = far(|s| s.pose.y.abs() + s.h * 0.5) + 60.;
        out.push(View {
            at: ALL + 1.2,
            zoom: (hw / wide).min(hh / high),
            tip: 0.,
            pace: 0.42,
            ..still
        });
        out.push(View { at: END - 0.1, pace: 0.7, ..still });
        out
    }
}

fn camera(views: &[View], t: f32) -> Camera {
    let first = views[0];
    let mut now = first;
    now.zoom = first.zoom.ln();
    for pair in views.windows(2) {
        let (a, b) = (&pair[0], &pair[1]);
        let k = spring(t - b.at, b.pace, 1.);
        now.x += (b.x - a.x) * k;
        now.y += (b.y - a.y) * k;
        now.zoom += (b.zoom.ln() - a.zoom.ln()) * k;
        now.tip += (b.tip - a.tip) * k;
        now.turn += (b.turn - a.turn) * k;
        now.roll += (b.roll - a.roll) * k;
    }
    // Never quite still: it always comes a little closer.
    let since = views.iter().rev().find(|v| v.at <= t).map_or(0., |v| t - v.at);
    Camera {
        x: now.x,
        y: now.y,
        zoom: now.zoom.exp() * (1. + 0.012 * since.min(4.)),
        tip: now.tip,
        turn: now.turn,
        roll: now.roll,
        open: 14.,
        focus: 0.,
    }
}
/// The orb flies in arcs, and is a little early everywhere.
fn orb_at(route: &[Stop], t: f32) -> Stop {
    let Some(next) = route.iter().position(|k| k.at > t) else {
        return route[route.len() - 1];
    };
    if next == 0 {
        return route[0];
    }
    let (a, b) = (route[next - 1], route[next]);
    let long = b.at - a.at;
    // A long rest first, then a quick flight that ends on time.
    let fly = long.min(0.55);
    let k = glide((t - (b.at - fly)) / fly);
    let far = (b.x - a.x).hypot(b.y - a.y);
    let bow = (k * std::f32::consts::PI).sin() * far * 0.10;
    let (nx, ny) = if far > 1. { ((b.y - a.y) / far, -(b.x - a.x) / far) } else { (0., 0.) };
    Stop {
        at: t,
        x: mix(a.x, b.x, k) + nx * bow,
        y: mix(a.y, b.y, k) + ny * bow,
        r: (mix(a.r.ln(), b.r.ln(), k)).exp(),
    }
}
/// Whether `moment` lies in the step that ends at `t`.
fn now(t: f32, dt: f32, moment: f32) -> bool {
    moment > t - dt * 0.5 && moment <= t + dt * 0.5
}

impl Film for Friends {
    fn act(&mut self, t: f32, dt: f32, ears: &Ears<'_>) {
        let state = match t {
            _ if t < LISTEN => OrbState::Speaking,
            _ if t < THINK => OrbState::Listening,
            _ if t < SPEAK - 0.1 => OrbState::Thinking,
            _ => OrbState::Speaking,
        };
        let voice = ears.part("voice");
        let all = ears.part("all");
        let hears = if (FRIENDS..ALL - 0.1).contains(&t) || (LISTEN..THINK).contains(&t) {
            ears.part("music")
        } else {
            voice
        };
        let to = hears.level();
        self.loud += (to - self.loud) * if to > self.loud { 0.5 } else { 0.12 };
        self.orb.get().set_state(state);
        self.orb.get().hear(hears);
        self.orb.tick(dt);

        let light = (LIGHT..DARK).contains(&t);
        if light != self.light {
            self.light = light;
            let theme = cast::theme(light);
            for a in self.cast.all() {
                a.wear(&theme);
            }
        }
        let c = &mut self.cast;
        if now(t, dt, NUMBER) {
            c.number.get().set_value(19.);
        }
        if t >= LISTEN - 0.2 {
            c.wave.get().hear(all);
        }
        let on = c.record.place(0.5, 0.31);
        if now(t, dt, 11.9) {
            c.record.click(on);
        }
        c.record.get().set_level(all.level());
        c.gauge.get().set_value(f64::from(if t > 13.05 { self.loud * 100. } else { 0. }));
        let on = c.track.part("Play", 0);
        if now(t, dt, 14.5) {
            c.track.click(on);
        }
        c.track.get().set_position(Duration::from_secs_f32(t.min(LONG)));
        // The handle is held and carried across, as a finger does it.
        let across = |k: f32| 0.012 + 0.976 * k;
        if now(t, dt, 16.) {
            let p = c.compare.place(across(0.), 0.5);
            c.compare.press(p);
        } else if t > 16. && t < 17. {
            let p = c.compare.place(across(glide((t - 16.05) / 0.9)), 0.5);
            c.compare.point(p);
        } else if now(t, dt, 17.) {
            let p = c.compare.place(1., 0.5);
            c.compare.release(p);
        }
        if now(t, dt, 17.6) {
            let p = c.code.place(0.09, 0.5);
            c.code.click(p);
        }
        for (at, digit) in DIGITS.iter().zip(["2", "4", "6", "8", "1", "0"]) {
            if now(t, dt, *at) {
                c.code.write(digit);
            }
        }
        if now(t, dt, 18.72) {
            let p = c.tags.place(0.62, 0.5);
            c.tags.click(p);
        }
        for (i, ch) in TAG.chars().enumerate() {
            if now(t, dt, letter(i)) {
                c.tags.write(&ch.to_string());
            }
        }
        if now(t, dt, TAG_IN) {
            c.tags.host.dispatch(&Event::KeyDown {
                key: Key::Enter,
                modifiers: Modifiers::default(),
                keypad: false,
            });
        }
        for (i, at) in STARS.iter().enumerate() {
            if now(t, dt, *at) {
                let p = c.stars.place(0.1 + 0.2 * i as f32, 0.5);
                c.stars.click(p);
            }
        }
        for (from, long, nth, by) in [(21.25, 0.25, 0, 80.), (21.62, 0.25, 1, -130.)] {
            let track = |c: &mut Cast, k: f32| {
                let p = c.range.place(0.5, 0.5);
                let one = (c.range.place(1., 0.).x - c.range.place(0., 0.).x - 20.) / 500.;
                let from = if nth == 0 { 40. } else { 460. };
                let x = c.range.place(0., 0.).x + 10. + (from + by * k) * one;
                Point::new(x, c.range.part("RangeSliderHandle", nth).y.max(p.y * 0.1))
            };
            if now(t, dt, from) {
                let p = track(c, 0.);
                c.range.press(p);
            } else if t > from && t < from + long {
                let p = track(c, glide((t - from) / long));
                c.range.point(p);
            } else if now(t, dt, from + long) {
                let p = track(c, 1.);
                c.range.release(p);
            }
        }
        if STEPS.iter().any(|s| now(t, dt, *s)) {
            c.steps.get().advance();
        }
        for (at, x, y) in [(23.35, 0.79, 0.36), (24.1, 0.36, 0.62)] {
            if now(t, dt, at) {
                let p = c.dates.place(x, y);
                c.dates.click(p);
            }
        }
        if t > 23.4 && t < 24.08 {
            let k = glide((t - 23.55) / 0.5);
            let p = c.dates.place(mix(0.79, 0.36, k), mix(0.36, 0.62, k));
            c.dates.point(p);
        }
        if now(t, dt, 24.85) {
            let pos = c.dial.place(0.5, 0.5);
            c.dial.host.dispatch(&Event::ContextMenu { pos });
        } else if t > 24.95 && t < 25.45 {
            let p = c.dial.place(0.5, 0.5 - 0.86 * glide((t - 25.) / 0.3));
            c.dial.point(p);
        } else if now(t, dt, DARK - 0.02) {
            let p = c.dial.place(0.5, 0.5 - 0.86);
            c.dial.click(p);
            let said = c.dial.get().take_action();
            if said.as_deref() == Some("dark") {
                *c.dial.get().child_mut() =
                    Card::new().with_title("Appearance").with_subtitle("Dark");
            }
        }
        if (26.1..27.).contains(&t) {
            let k = glide((t - 26.2) / 0.7);
            let p = c.year.place(mix(0.2, 0.9, k), mix(0.4, 0.5, k));
            c.year.point(p);
        }
        if now(t, dt, 27.05) {
            c.glow.get().set_active(true);
        }
        if (28.3..29.05).contains(&t) {
            let k = glide((t - 28.4) / 0.55);
            let base = self.cards;
            let p = Point::new(base.x + 181. * k, base.y + 40. * k);
            if now(t, dt, 28.35) {
                c.board.press(p);
            } else if now(t, dt, 29.) {
                c.board.release(p);
            } else if t > 28.35 && t < 29. {
                c.board.point(p);
            }
        }
        for (i, at) in TOASTS.iter().enumerate() {
            if now(t, dt, *at) {
                let toast = [
                    Toast::new("Voice is in tune").with_tone(Tone::Success),
                    Toast::new("Picture is ready").with_tone(Tone::Info),
                    Toast::new("Everyone is here").with_tone(Tone::Success).with_action("Look"),
                ][i]
                    .clone();
                c.toasts.get().push(toast.with_lifetime(None));
            }
        }
        if now(t, dt, 30.6) {
            c.tour.get().start();
        }
        if TOUR.iter().any(|s| now(t, dt, *s)) {
            let p = c.tour.part("Next", 0);
            c.tour.click(p);
        }
        c.captions.get().set_time(Duration::from_secs_f32(t));
        for (i, a) in self.cast.all().into_iter().enumerate() {
            // Whoever has not been met yet waits.
            let from = MEET.iter().find(|m| m.0 == i).map_or(0., |m| m.1 - 0.4);
            if t >= from || t >= ALL - 0.5 {
                a.go_on(dt);
            }
        }
    }

    fn frame(&mut self, s: &mut Stage) {
        let t = s.now;
        let me = hero(self.format);
        let views = Rc::clone(&self.views);
        let route = Rc::clone(&self.route);
        let eye = camera(&views, t);
        s.camera = Box::new(move |t| camera(&views, t));

        // The room: dark, and bright in between.
        let paper = [0.80, 0.765, 0.735];
        let ink = [0.0030, 0.0028, 0.0034];
        let spread = |t: f32| 2_600. * glide(t / 0.75);
        s.wall = ink;
        s.gives = 0.05;
        let from = |i: usize, dx: f32| {
            let p = &self.spots[i].pose;
            ((p.x + dx - eye.x) * eye.zoom, (p.y - eye.y) * eye.zoom)
        };
        if (LIGHT - 0.12..DARK).contains(&t) {
            let (x, y) = from(5, self.spots[5].w * 0.5);
            s.flood = Some(Flood { x, y, far: spread(t - LIGHT + 0.12), wall: paper, gives: 0.10 });
        } else if t >= DARK && t < DARK + 1. {
            s.wall = paper;
            s.gives = 0.10;
            let (x, y) = from(12, 0.);
            s.flood = Some(Flood { x, y, far: spread(t - DARK), wall: ink, gives: 0.05 });
        }
        s.corners = if self.light { 0.10 } else { 0.28 };
        s.bloom = if self.light { 0.0 } else { 0.045 };

        // The orb lights the room as loudly as it speaks.
        let o = orb_at(&route, t);
        let tint = cast::color(cast::WARM).to_linear_rgb();
        s.lights.push(Light {
            x: o.x,
            y: o.y,
            color: tint,
            power: 0.35 + 1.0 * self.loud,
            reach: (o.r * 1.9).max(230. / eye.zoom.max(0.3)),
        });

        // Friends, once there is somebody to meet.
        let gone = span(t, END - 0.1, END + 0.45);
        for (i, a) in self.cast.all().into_iter().enumerate() {
            let spot = self.spots[i];
            let mut pose = spot.pose;
            let mut from = FRIENDS - 0.2;
            let mut named = true;
            if i == 0 {
                let (x, y, k) = if self.format.wide() { (-330., 20., 4.9) } else { (0., -60., 5.6) };
                let home = spring(t - FRIENDS + 0.15, 1.0, 1.);
                let up = spring(t - NUMBER + 0.05, 2.0, 0.72);
                pose.x = mix(x, pose.x, home);
                pose.y = mix(y + 120. * (1. - up), pose.y, home);
                pose.size = mix(k * (0.7 + 0.3 * up), pose.size, home);
                pose.tip *= home;
                pose.turn *= home;
                pose.seen = unit((t - NUMBER + 0.05) * 9.);
                from = NUMBER - 0.05;
                named = home > 0.9;
            }
            if i == 1 && t < NUMBER {
                let up = spring(t - LISTEN - 0.1, 1.6, 0.8);
                let away = leave(span(t, THINK - 0.2, THINK + 0.1));
                pose = Pose::at(me.wave.0, me.wave.1 + 160. * (1. - up) + 200. * away, me.wave.2)
                    .leaning(0., 0., 0.)
                    .seen(unit((t - LISTEN - 0.1) * 7.) * (1. - away));
                from = LISTEN + 0.05;
                named = false;
            }
            if t < from || (i == 1 && (THINK + 0.1..FRIENDS - 0.2).contains(&t)) {
                continue;
            }
            pose.seen *= 1. - gone;
            s.show(a, 1., move |_| pose);
            if named {
                let color = if self.light { Color::rgb(40, 26, 20) } else { Color::rgb(250, 240, 236) };
                let mut name = Words::new(NAMES[i], color).mono();
                let size = 0.50 / spot.near;
                let y = pose.y + spot.h * 0.5 + 62. / spot.near;
                let seen = pose.seen;
                s.show(&mut name, 0., move |_| Pose { y, size, seen, ..pose });
            }
        }

        // The orb is in front of everybody.
        let press = (cues().iter())
            .filter(|c| matches!(c.what, Sound::Press | Sound::Note | Sound::Drop))
            .map(|c| hit(t - c.at + 0.03, 0.12))
            .fold(0., f32::max);
        let small = unit((160. - o.r * eye.zoom) / 60.);
        s.show(&mut self.orb, 0., move |t| {
            let o = orb_at(&route, t);
            let dip = 1. - 0.16 * press * small;
            Pose::at(o.x, o.y, o.r / BALL * dip)
        });
        self.letters(s, me);
    }
}
impl Friends {
    /// Words that spring up one by one, and leave together.
    fn say(
        &self,
        s: &mut Stage,
        text: &str,
        at: &[f32],
        place: (f32, f32),
        size: f32,
        left: bool,
        until: f32,
    ) {
        let t = s.now;
        if t < at.first().copied().unwrap_or(0.) - 0.05 || t > until + 0.3 {
            return;
        }
        let line = Words::new(text, Color::rgb(255, 246, 242));
        let shift = if left { line.width() * 0.5 * size } else { 0. };
        for (i, (mut word, x)) in line.split(true).into_iter().enumerate() {
            let on = at.get(i).copied().unwrap_or(0.);
            s.show(&mut word, 0., move |t| {
                let up = if on <= 0. { 1. } else { spring(t - on + 0.04, 2.3, 0.8) };
                let off = leave(span(t, until - 0.05, until + 0.22));
                Pose::at(
                    place.0 + shift + x * size,
                    place.1 + (1. - up) * 70. - off * 120.,
                    size * (0.86 + 0.14 * up),
                )
                .seen(unit(up * 1.6) * (1. - off))
            });
        }
    }
    fn letters(&mut self, s: &mut Stage, me: Hero) {
        let t = s.now;
        let lines = score::lines();
        let times = |i: usize| -> Vec<f32> {
            let (at, words) = &lines[i];
            words.iter().map(|w| at + w.1.first().map_or(0., |p| p.0)).collect()
        };
        let high = me.size * 100. * 1.08;
        if me.left {
            self.say(s, "Hi.", &[0.], (me.text.0, me.text.1 - high * 0.5), me.size, true, CODE);
            self.say(s, "I\u{2019}m a widget.", &times(1), (me.text.0, me.text.1 + high * 0.5), me.size, true, CODE);
        } else {
            self.say(s, "Hi.", &[0.], me.text, me.size * 1.25, false, HOOK - 0.08);
            self.say(s, "I\u{2019}m a widget.", &times(1), me.text, me.size, false, CODE);
        }
        let up = if me.left { (me.text.0, me.text.1 - 40.) } else { me.text };
        self.say(s, "I listen.", &times(2), up, me.size * 1.12, me.left, THINK - 0.1);
        self.say(s, "I think.", &times(3), up, me.size * 1.12, me.left, SPEAK - 0.1);
        self.say(s, "I speak.", &times(4), up, me.size * 1.12, me.left, BROUGHT - 0.12);
        self.say(s, "And I brought", &times(5), up, me.size, me.left, NUMBER - 0.12);
        let friends = times(6).get(1).copied().unwrap_or(NUMBER);
        let at = if me.left { (-20., 20.) } else { (0., me.text.1 * 0.80) };
        self.say(s, "friends.", &[friends], at, me.size * 1.3, me.left, FRIENDS - 0.2);

        // The line of code it is made with.
        if t > CODE && t < LISTEN + 0.3 {
            let mut line = Words::new(LINE, Color::WHITE).mono();
            let size = if me.left { 0.70 } else { 0.74 };
            let shift = if me.left { line.width() * 0.5 * size } else { 0. };
            let kinds = |i: usize| match i {
                0..=2 => Color::rgb(255, 128, 164),
                9..=11 => Color::rgb(255, 146, 96),
                14..=16 => Color::rgb(255, 208, 150),
                7 | 12 | 13 | 17..=19 => Color::rgb(176, 160, 156),
                _ => Color::rgb(255, 246, 242),
            };
            line.color = Color::WHITE;
            let ends: Vec<usize> = LINE.char_indices().filter(|c| c.1 != ' ').map(|c| c.0).collect();
            for ((mut one, x), i) in line.split(false).into_iter().zip(ends) {
                let on = typed(i);
                if t < on {
                    continue;
                }
                one.color = kinds(i);
                s.show(&mut one, 0., move |t| {
                    let up = spring(t - on + 0.02, 3.2, 0.8);
                    let off = leave(span(t, LISTEN - 0.12, LISTEN + 0.12));
                    Pose::at(up_at(me).0 + shift + x * size, up_at(me).1 - off * 120., size * (0.7 + 0.3 * up))
                        .seen(unit(up * 2.) * (1. - off))
                });
            }
        }
        // The name, and where to find it.
        let out = 1. - leave(span(t, LONG - 0.3, LONG - 0.02));
        if t > END + 0.2 {
            let rise = move |t: f32, on: f32| spring(t - on, 1.7, 0.85);
            let on = END + 0.35;
            let (x, y) = me.text;
            let left = me.left;
            let mut put = |text: &str, mono: bool, size: f32, dy: f32, late: f32, color: Color| {
                let mut w = Words::new(text, color);
                if mono {
                    w = w.mono();
                } else {
                    w = w.weight(FontWeight::Bold);
                }
                let shift = if left { w.width() * 0.5 * size } else { 0. };
                s.show(&mut w, 0., move |t| {
                    let up = rise(t, on + late);
                    Pose::at(x + shift, y + dy + 60. * (1. - up), size).seen(unit(up * 1.4) * out)
                });
            };
            let white = Color::rgb(255, 246, 242);
            put("rusty-gui", false, me.size * 1.2, -62., 0., white);
            put("Native UI in Rust. Zero dependencies.", false, 0.47, 38., 0.12, Color::rgb(232, 214, 206));
            put("github.com/Aotricx/rusty-gui", true, 0.47, 118., 0.24, Color::rgb(255, 160, 116));
        }
    }
}
fn up_at(me: Hero) -> (f32, f32) {
    if me.left { (me.text.0, me.text.1) } else { me.text }
}

/// The waveform of the film itself, for the widget that plays it.
static PEAKS: OnceLock<Vec<f32>> = OnceLock::new();
fn sound() -> Score {
    let score = score::score();
    PEAKS.get_or_init(|| media::peaks(&score.mix.middle(), 150));
    score
}

fn film(format: Format) -> Box<dyn Film> {
    let _ = rusty_gui::font::set_family(rusty_gui::font::FontRole::Mono, Some("Adwaita Mono"));
    Box::new(Friends::new(format))
}
pub fn episode() -> Episode {
    Episode { name: "friends", seconds: LONG, score: sound, film, said: score::said }
}
