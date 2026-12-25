//! "Hi. I'm a widget." The orb introduces itself and its nineteen friends.
//!
//! The friends are met in groups. What one of them does starts the next, and every chapter has a
//! color: each time the whole room, with everybody in it, takes on another built-in theme.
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
const SNOW: Color = Color::rgb(243, 250, 250);
const INK: Color = Color::rgb(22, 30, 34);
/// How large the orb is while it is a finger.
const FINGER: f32 = 40.;

/// Where one friend is while it is met, and in the picture of everybody.
#[derive(Debug, Clone, Copy)]
struct Spot {
    near: Pose,
    home: Pose,
    /// Its size at `near`.
    w: f32,
    h: f32,
    enters: f32,
}
/// Where the orb is and how large.
#[derive(Debug, Clone, Copy)]
struct Stop {
    /// When it sets out, and when it is there.
    go: f32,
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
        Hero {
            x: -430.,
            y: 0.,
            r: 275.,
            text: (-20., 0.),
            size: 1.32,
            left: true,
            wave: (330., 215., 1.7),
        }
    } else if f.tall() {
        let (_, hh) = f.room();
        Hero {
            x: 0.,
            y: -0.27 * hh,
            r: 285.,
            text: (0., 0.46 * hh),
            size: 1.42,
            left: false,
            wave: (0., 0.79 * hh, 1.15),
        }
    } else {
        Hero {
            x: 0.,
            y: -125.,
            r: 235.,
            text: (0., 270.),
            size: 1.36,
            left: false,
            wave: (0., 416., 0.8),
        }
    }
}

/// The middle of the picture of everybody: the orb, and what it says.
fn center(f: Format) -> (Stop, (f32, f32), f32) {
    let stop = |x, y, r| Stop {
        go: 0.,
        at: 0.,
        x,
        y,
        r,
    };
    if f.wide() {
        (stop(0., -70., 135.), (0., 165.), 400.)
    } else {
        if f.tall() {
            (stop(0., -110., 118.), (0., 82.), 318.)
        } else {
            (stop(0., -92., 98.), (0., 88.), 470.)
        }
    }
}
/// Everybody at once: columns around the orb. The tallest choose first, each where there is the
/// most room, and what is left becomes even gaps.
fn columns(f: Format, bodies: &[(f32, f32)]) -> Vec<Pose> {
    const GAP: f32 = 18.;
    let (hw, hh) = f.room();
    let (c, said, wide) = center(f);
    let (count, pair) = if f.wide() {
        (5, false)
    } else if f.tall() {
        (3, true)
    } else {
        (4, false)
    };
    // Room for the camera, which comes closer all the time.
    let edge = 38.;
    let w = (hw * 2. - 2. * edge - GAP * (count - 1) as f32) / count as f32;
    // Free from the top of the orb to the bottom of what it says.
    let high = bodies[18].1 * wide / bodies[18].0;
    let (top, bottom) = (c.y - c.r * 1.30, said.1 + high * 0.5 + GAP);
    let mut slots: Vec<(f32, f32, f32, Vec<usize>)> = Vec::new();
    for i in 0..count {
        let x = -hw + edge + w * 0.5 + i as f32 * (w + GAP);
        if x.abs() - w * 0.5 < wide * 0.5 - 1. {
            slots.push((x, -hh + edge, top, Vec::new()));
            slots.push((x, bottom, hh - edge, Vec::new()));
        } else {
            slots.push((x, -hh + edge, hh - edge, Vec::new()));
        }
    }
    let tall = |i: usize| match i {
        0 => bodies[0].1 * w * 0.62 / bodies[0].0,
        2 if pair => {
            let (a, b) = (bodies[2], bodies[3]);
            (w - GAP) / (a.0 / a.1 + b.0 / b.1)
        }
        _ => bodies[i].1 * w / bodies[i].0,
    };
    let mut order: Vec<usize> = (0..18).filter(|i| !(pair && *i == 3)).collect();
    order.sort_by(|a, b| tall(*b).total_cmp(&tall(*a)));
    let left = |s: &(f32, f32, f32, Vec<usize>)| {
        s.2 - s.1 - s.3.iter().map(|i| tall(*i) + GAP).sum::<f32>()
    };
    for i in order {
        if let Some(s) = slots.iter_mut().max_by(|a, b| left(a).total_cmp(&left(b))) {
            s.3.push(i);
        }
    }
    let mut out = vec![Pose::at(said.0, said.1, wide / bodies[18].0); 19];
    for (n, s) in slots.iter_mut().enumerate() {
        let used: f32 = s.3.iter().map(|i| tall(*i)).sum();
        let many = s.3.len();
        let fit = ((s.2 - s.1 - GAP * many.saturating_sub(1) as f32) / used).min(1.);
        let gap = ((s.2 - s.1 - used * fit) / many.saturating_sub(1).max(1) as f32).min(64.);
        // The large ones are not all in one row.
        s.3.rotate_left((n * 2) % many.max(1));
        // What does not fill its column stays close to the orb.
        let free = s.2 - s.1 - used * fit - gap * many.saturating_sub(1) as f32;
        let mut y = s.1
            + if s.2 < 0. {
                free
            } else if s.1 > -hh * 0.5 {
                0.
            } else {
                free * 0.5
            };
        for i in &s.3 {
            let high = tall(*i) * fit;
            let at = |x: f32, i: usize| Pose::at(x, y + high * 0.5, high / bodies[i].1);
            if pair && *i == 2 {
                let (a, b) = (
                    high * bodies[2].0 / bodies[2].1,
                    high * bodies[3].0 / bodies[3].1,
                );
                out[2] = at(s.0 - (b + GAP) * 0.5, 2);
                out[3] = at(s.0 + (a + GAP) * 0.5, 3);
            } else {
                out[*i] = at(s.0, *i);
            }
            y += high + gap;
        }
    }
    out
}
/// Where the frame stands for each chapter: a path that turns every time.
fn stand(f: Format, chapter: usize) -> (f32, f32) {
    let (hw, hh) = f.room();
    // It ends beside the place where it began.
    let at = [
        (1., 0.),
        (1., 1.),
        (2., 1.),
        (2., 2.),
        (1., 2.),
        (0., 2.),
        (-1., 2.),
        (-1., 1.),
        (0., 1.),
    ][chapter];
    (at.0 * hw * 2.5, at.1 * hh * 2.4)
}
/// Rows of widgets as large as the frame allows, all with letters of the same size.
fn stack(f: Format, chapter: usize, bodies: &[(f32, f32)]) -> Vec<(usize, Pose)> {
    const NAME: f32 = 98.;
    let (hw, hh) = f.room();
    let c = &CHAPTERS[chapter];
    let rows = if f.wide() { c.wide } else { c.tall };
    // The dial opens beyond its card, and stars are no letters: they may be larger.
    let grown = |i: usize| if i == 8 { 1.65 } else { 1. };
    let body = |i: usize| match i {
        12 => (262., 262.),
        8 => (bodies[8].0 * grown(8), bodies[8].1 * grown(8)),
        _ => bodies[i],
    };
    let (gap, room_x) = (44., hw * 2. - if f.wide() { 220. } else { 84. });
    let room_y = hh * 2. - if f.tall() { 150. } else { 90. } - NAME * rows.len() as f32;
    let high = |r: &[usize]| r.iter().map(|i| body(*i).1).fold(0., f32::max);
    let wide = |r: &[usize]| r.iter().map(|i| body(*i).0).sum::<f32>();
    let k = (rows.iter())
        .map(|r| (room_x - gap * (r.len() - 1) as f32) / wide(r))
        .fold(room_y / rows.iter().map(|r| high(r)).sum::<f32>(), f32::min)
        .min(3.4);
    let at = stand(f, chapter);
    let all: f32 = rows.iter().map(|r| high(r) * k + NAME).sum();
    let mut y = at.1 - all * 0.5;
    let mut out = Vec::new();
    for row in rows {
        let mut x = at.0 - (wide(row) * k + gap * (row.len() - 1) as f32) * 0.5;
        for i in *row {
            let w = body(*i).0 * k;
            out.push((
                *i,
                Pose::at(x + w * 0.5, y + high(row) * k * 0.5, k * grown(*i)),
            ));
            x += w + gap;
        }
        y += high(row) * k + NAME;
    }
    out
}

/// The last picture: the orb makes room for the name.
fn last(f: Format) -> Hero {
    let me = hero(f);
    if f.wide() {
        me
    } else if f.tall() {
        Hero {
            y: -0.34 * f.room().1,
            r: 210.,
            text: (0., me.text.1 - 50.),
            ..me
        }
    } else {
        Hero {
            y: -205.,
            r: 185.,
            text: (0., 175.),
            ..me
        }
    }
}

/// How far a new color has come `t` seconds after it began.
fn spread(m: &Mood, t: f32) -> f32 {
    760. * (t.max(0.) / 0.25).powf(1.25) * m.fast
}

struct Friends {
    format: Format,
    cast: Cast,
    orb: Actor<Orb>,
    spots: Rc<Vec<Spot>>,
    route: Rc<Vec<Stop>>,
    views: Rc<Vec<View>>,
    themes: Vec<Theme>,
    /// Which mood everybody wears, and the orb.
    worn: [usize; 19],
    /// The two colors of the orb now.
    tint: [Color; 2],
    /// The card that is carried, before it is.
    card: Point,
    /// How loud everything is, and the orb, a little slower than the ear.
    all: f32,
    loud: f32,
}

impl Friends {
    fn new(format: Format) -> Self {
        let samples = PEAKS.get().cloned().unwrap_or_default();
        let mut cast = Cast::new(
            samples,
            LONG,
            LiveCaptions::new(score::words()),
            !format.wide(),
        );
        let bodies: Vec<_> = cast.all().iter().map(|a| a.body()).collect();
        let homes = columns(format, &bodies);
        let me = hero(format);
        let mut spots: Vec<Spot> = (bodies.iter().enumerate())
            .map(|(i, (w, h))| {
                let home = homes[i];
                Spot {
                    near: home,
                    home,
                    w: *w,
                    h: *h,
                    enters: 0.,
                }
            })
            .collect();
        for (c, chapter) in CHAPTERS.iter().enumerate() {
            for (n, (i, near)) in stack(format, c, &bodies).into_iter().enumerate() {
                spots[i].near = near;
                spots[i].enters = chapter.at - 0.26 + 0.07 * n as f32;
            }
        }
        // The track is what was recorded, so it comes when that ends.
        spots[4].enters = RECORD.1 + 0.02;
        spots[16].enters = CARRY.1 + 0.02;
        let (hw, hh) = format.room();
        let k = (hw * 1.72 / bodies[18].0).min(2.4);
        spots[18].near = Pose::at(0., if format.tall() { hh * 0.42 } else { hh * 0.56 }, k);
        spots[18].enters = ALL - 0.1;
        for (s, (w, h)) in spots.iter_mut().zip(&bodies) {
            (s.w, s.h) = (w * s.near.size, h * s.near.size);
        }
        let lagoon = cast::tint("lagoon");
        let mut film = Self {
            format,
            orb: cast::orb(&cast::theme("lagoon", false)),
            route: Rc::new(Vec::new()),
            views: Rc::new(Vec::new()),
            spots: Rc::new(spots),
            themes: MOODS
                .iter()
                .map(|m| cast::theme(m.theme, m.light))
                .collect(),
            worn: [usize::MAX; 19],
            tint: [lagoon.0, lagoon.1],
            card: {
                let p = cast.board.part("KanbanCard", 0);
                Point::new(p.x + 66., p.y + 14.)
            },
            cast,
            all: 0.,
            loud: 0.85,
        };
        // It is in the middle of a word when the film begins: the first frame is the cover.
        for i in 0..70 {
            film.orb.get().set_tint(OrbTint::Blend(lagoon.0, lagoon.1));
            film.orb
                .get()
                .set_level(0.72 + 0.25 * (i as f32 * 0.31).sin());
            film.orb.tick(1. / 60.);
        }
        film.route = Rc::new(film.fly(me));
        film.views = Rc::new(film.look());
        film
    }
    /// The place in the room of a point of friend `i`.
    fn on(&self, i: usize, plane: (f32, f32), p: Point) -> (f32, f32) {
        let at = self.spots[i]
            .near
            .place((plane.0 * 0.5, plane.1 * 0.5), (p.x, p.y));
        (at[0], at[1])
    }
    /// What the orb touches: friend, when it sets out, when it is there, and the point.
    fn touches(&mut self) -> Vec<(usize, f32, f32, Point)> {
        let c = &mut self.cast;
        let first = |i: usize| CHAPTERS[chapter(i).unwrap_or(0)].at - 0.34;
        let mut out = vec![
            (5, first(5), WIPE.0, c.compare.place(0.012, 0.5)),
            (5, WIPE.0 + 0.03, WIPE.1, c.compare.place(0.988, 0.5)),
            (12, first(12), DIAL.0, c.dial.place(0.5, 0.5)),
            (
                12,
                DIAL.0 + 0.2,
                DIAL.1 - 0.12,
                c.dial.place(0.5, 0.5 - 1.32),
            ),
            (2, first(2), RECORD.0, c.record.place(0.5, 0.31)),
            (4, RECORD.1 + 0.08, PLAY, c.track.part("Play", 0)),
            (6, first(6), DIGITS[0] - 0.05, c.code.place(0.12, 0.95)),
            (6, DIGITS[0], DIGITS[3], c.code.place(0.88, 0.95)),
            (7, first(7), letter(0) - 0.06, c.tags.place(0.7, 0.5)),
            (7, letter(3), TAG_IN, c.tags.place(0.92, 0.5)),
        ];
        for (i, t) in STARS.iter().enumerate() {
            let go = if i == 0 {
                TAG_IN + 0.02
            } else {
                STARS[i - 1] + 0.02
            };
            out.push((8, go, *t, c.stars.place(0.1 + 0.2 * i as f32, 0.8)));
        }
        // A little above, so that the prices can be read.
        let mut over = |price: f32| {
            let p = c.range_at(price);
            Point::new(p.x, p.y - 36.)
        };
        out.push((9, STARS[4] + 0.01, RANGE.0, over(460.)));
        out.push((9, RANGE.0 + 0.01, RANGE.1, over(330.)));
        out.push((15, first(15), CARRY.0, self.card));
        out.push((
            15,
            CARRY.0 + 0.04,
            CARRY.1 - 0.02,
            Point::new(self.card.x + 222., self.card.y + 58.),
        ));
        out.push((16, CARRY.1 + 0.03, TOASTS[1], c.toasts.place(0.86, 0.80)));
        out.push((11, first(11), DAYS.0, c.dates.place(0.36, 0.47)));
        out.push((11, DAYS.0 + 0.05, DAYS.1, c.dates.place(0.79, 0.62)));
        out.push((13, first(13), 21.9, c.year.place(0.35, 0.4)));
        out.push((13, 21.9, 22.4, c.year.place(0.86, 0.5)));
        out.push((17, first(17), TOUR[0], c.tour.place(0.95, 0.80)));
        out.push((17, TOUR[0] + 0.1, TOUR[1], c.tour.place(0.95, 0.80)));
        out
    }
    fn fly(&mut self, me: Hero) -> Vec<Stop> {
        let me = |go: f32, at: f32| Stop {
            go,
            at,
            x: me.x,
            y: me.y,
            r: me.r,
        };
        let mut out = vec![me(0., 0.), me(0., NUMBER - 0.45)];
        let (x, y) = if self.format.wide() {
            (-400., -230.)
        } else {
            (-265., -300.)
        };
        out.push(Stop {
            go: NUMBER - 0.45,
            at: NUMBER,
            x,
            y,
            r: 92.,
        });
        let planes: Vec<_> = self.cast.all().iter().map(|a| a.plane()).collect();
        for (i, go, at, p) in self.touches() {
            let (x, y) = self.on(i, planes[i], p);
            // Beside what it touches, like a finger that does not hide it.
            let r = FINGER;
            out.push(Stop {
                go,
                at,
                x: x + r * 0.85,
                y: y + r * 0.95,
                r,
            });
        }
        // The tour is told where its button is only when it runs.
        let big = hero(self.format);
        let (c, ..) = center(self.format);
        let end = last(self.format);
        out.push(Stop {
            go: ALL - 0.3,
            at: ALL + 0.2,
            x: 0.,
            y: if self.format.wide() { -110. } else { big.y },
            r: big.r * 0.86,
        });
        out.push(Stop {
            go: PULSES[0] - 1.0,
            at: PULSES[0] - 0.1,
            ..c
        });
        out.push(Stop {
            go: END - 0.05,
            at: END + 0.45,
            x: end.x,
            y: end.y,
            r: end.r,
        });
        out.push(me(LONG - 0.42, LONG - 0.01));
        out
    }
    fn look(&self) -> Vec<View> {
        let still = View {
            at: 0.,
            x: 0.,
            y: 0.,
            zoom: 1.,
            tip: 0.,
            turn: 0.,
            roll: 0.,
            pace: 1.,
        };
        let mut out = vec![
            still,
            View {
                at: LISTEN - 0.05,
                zoom: 1.03,
                turn: -5.,
                ..still
            },
            View {
                at: THINK - 0.05,
                zoom: 1.06,
                turn: 5.,
                roll: 0.6,
                ..still
            },
            View {
                at: SPEAK - 0.05,
                zoom: 1.10,
                roll: -0.6,
                ..still
            },
            View {
                at: BROUGHT - 0.1,
                ..still
            },
        ];
        // From one group to the next it is quick, and it is there before anything happens.
        for (i, c) in CHAPTERS.iter().enumerate() {
            let (x, y) = stand(self.format, i);
            let side = if i % 2 == 0 { 1. } else { -1. };
            let there = View {
                at: c.at - 0.36,
                x,
                y,
                tip: side,
                turn: -side * 3.5,
                pace: 2.4,
                ..still
            };
            // Closer to what matters, then back to see what it did.
            let near = |friend: usize, zoom: f32, at: f32| {
                let p = self.spots[friend].near;
                View {
                    at,
                    x: mix(x, p.x, 0.8),
                    y: mix(y, p.y, 0.8),
                    zoom,
                    pace: 1.5,
                    ..there
                }
            };
            match i {
                2 => {
                    out.push(View {
                        pace: 2.4,
                        ..near(2, 1.5, there.at)
                    });
                    out.push(View {
                        at: RECORD.0 + 0.12,
                        pace: 1.5,
                        ..there
                    });
                }
                4 if !self.format.wide() => {
                    out.push(View {
                        pace: 2.4,
                        ..near(7, 1.06, there.at)
                    });
                    out.push(near(8, 1.06, STARS[0] - 0.25));
                    out.push(View {
                        at: RANGE.0 - 0.3,
                        pace: 1.8,
                        ..there
                    });
                }
                5 => {
                    let zoom = if self.format.wide() { 1.35 } else { 1.0 };
                    out.push(View {
                        pace: 2.4,
                        ..near(15, zoom, there.at)
                    });
                    out.push(View {
                        at: CARRY.1 - 0.12,
                        pace: 1.5,
                        ..there
                    });
                }
                _ => out.push(there),
            }
        }
        out.push(View {
            at: ALL - 0.34,
            pace: 2.0,
            ..still
        });
        out.push(View {
            at: PULSES[0] - 0.8,
            tip: 3.,
            turn: -5.,
            pace: 0.6,
            ..still
        });
        out.push(View {
            at: PULSES[2],
            tip: -1.,
            turn: 5.,
            pace: 0.6,
            ..still
        });
        out.push(View {
            at: END - 0.1,
            pace: 1.0,
            ..still
        });
        out
    }
    /// Where a mood begins in the room.
    fn source(&self, m: &Mood) -> (f32, f32) {
        m.from.map_or_else(
            || (center(self.format).0.x, center(self.format).0.y),
            |(i, side)| {
                (
                    self.spots[i].near.x + self.spots[i].w * side,
                    self.spots[i].near.y,
                )
            },
        )
    }
    /// The mood at a place in the room.
    fn mood(&self, x: f32, y: f32, t: f32) -> usize {
        let m = MOODS.iter().rposition(|m| m.at <= t).unwrap_or(0);
        let from = self.source(&MOODS[m]);
        let far = (x - from.0).hypot(y - from.1);
        if t - MOODS[m].at >= MOODS[m].over || far < spread(&MOODS[m], t - MOODS[m].at) + 60. {
            m
        } else {
            m.saturating_sub(1)
        }
    }
    /// Where friend `i` stands at `t`.
    fn pose(&self, i: usize, t: f32) -> Pose {
        let spot = &self.spots[i];
        let (home, mut p) = (spot.home, spot.near);
        // They wake up as the camera comes.
        let up = spring(t - spot.enters, 2.2, 0.74);
        p.size *= 0.82 + 0.18 * up;
        p.seen = unit(up * 2.5);
        if i == 0 {
            let (x, y, k) = if self.format.wide() {
                (-330., 20., 4.9)
            } else {
                (0., -70., 5.6)
            };
            let up = spring(t - NUMBER + 0.05, 2.0, 0.72);
            p = Pose::at(x, y + 120. * (1. - up), k * (0.7 + 0.3 * up))
                .seen(unit((t - NUMBER + 0.05) * 9.));
        }

        // Then all of them come to one picture, from every side.
        let (c, ..) = center(self.format);
        let far = home.x.hypot(home.y - c.y);
        let on = PULSES[0] - 1.05 + 0.03 * ((i * 5) % 19) as f32;
        if t < on && i != 18 {
            if self.passed(i, t) {
                p.seen = 0.;
            }
            return p;
        }
        if i == 18 {
            let k = glide(span(t, PULSES[0] - 1.0, PULSES[0] - 0.1));
            p = Pose::at(
                mix(p.x, home.x, k),
                mix(p.y, home.y, k),
                mix(p.size.ln(), home.size.ln(), k).exp(),
            )
            .seen(p.seen);
        } else {
            let k = spring(t - on, 1.25, 0.82);
            let away = 1. + 1.5 * (1. - k);
            p = Pose::at(
                home.x * away,
                c.y + (home.y - c.y) * away,
                home.size * (1.5 - 0.5 * k),
            );
            p.seen = unit((t - on) * 5.);
            // Every beat goes through them as a wave from the orb.
            for m in MOODS.iter().filter(|m| m.from.is_none() && m.at > 0.) {
                let there = 0.25 * (far / (760. * m.fast)).powf(1. / 1.25);
                let hit = span(t, m.at + there - 0.05, m.at + there) * hit(t - m.at - there, 0.16);
                p.size *= 1. + 0.13 * hit;
            }
        }
        // And the orb takes them all in.
        let late = far / 9_000.;
        let k = span(t, END - 0.12 + late, END + 0.24 + late).powi(2);
        p.x = mix(p.x, c.x, k);
        p.y = mix(p.y, c.y, k);
        p.size *= 1. - 0.92 * k;
        p.seen *= 1. - span(k, 0.6, 1.);
        p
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
    let since = views
        .iter()
        .rev()
        .find(|v| v.at <= t)
        .map_or(0., |v| t - v.at);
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
/// Words that spring up one by one, and leave together.
fn say(
    s: &mut Stage,
    text: &str,
    at: &[f32],
    place: (f32, f32),
    size: f32,
    left: bool,
    until: f32,
) {
    let t = s.now;
    if t < at.first().copied().unwrap_or(0.) - 0.05 || t > until + 0.02 {
        return;
    }
    let line = Words::new(text, SNOW);
    let shift = if left { line.width() * 0.5 * size } else { 0. };
    for (i, (mut word, x)) in line.split(true).into_iter().enumerate() {
        let on = at.get(i).copied().unwrap_or(0.);
        s.show(&mut word, 0., move |t| {
            let up = if on <= 0. {
                1.
            } else {
                spring(t - on + 0.04, 2.3, 0.8)
            };
            let off = leave(span(t, until - 0.17, until));
            Pose::at(
                place.0 + shift + x * size,
                place.1 + (1. - up) * 70. - off * 90.,
                size * (0.86 + 0.14 * up),
            )
            .seen(unit(up * 1.6) * (1. - off))
        });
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
    // A rest first, then a quick flight that ends on time.
    let fly = (b.at - b.go).min(long).max(0.01);
    let k = glide((t - (b.at - fly)) / fly);
    let far = (b.x - a.x).hypot(b.y - a.y);
    let bow = (k * std::f32::consts::PI).sin() * far * 0.10;
    let (nx, ny) = if far > 1. {
        ((b.y - a.y) / far, -(b.x - a.x) / far)
    } else {
        (0., 0.)
    };
    Stop {
        go: t,
        at: t,
        x: mix(a.x, b.x, k) + nx * bow,
        y: mix(a.y, b.y, k) + ny * bow,
        r: (mix(a.r.ln(), b.r.ln(), k)).exp(),
    }
}
/// Whether `moment` lies in the step that ends at `t`.
fn now(t: f32, dt: f32, moment: f32) -> bool {
    // Rounded the same way for every step, so a moment belongs to exactly one.
    (moment / dt).round() == (t / dt).round()
}

impl Film for Friends {
    fn act(&mut self, t: f32, dt: f32, ears: &Ears<'_>) {
        let state = match t {
            _ if t < LISTEN => OrbState::Speaking,
            _ if t < THINK => OrbState::Listening,
            _ if t < SPEAK - 0.1 => OrbState::Thinking,
            _ => OrbState::Speaking,
        };
        let all = ears.part("all");
        let to = all.level();
        self.all += (to - self.all) * if to > self.all { 0.35 } else { 0.10 };
        let hears = if (FRIENDS..ALL).contains(&t)
            || (LISTEN..THINK).contains(&t)
            || (PULSES[0] - 0.2..END).contains(&t)
        {
            ears.part("music")
        } else {
            ears.part("voice")
        };
        let to = hears.level();
        self.loud += (to - self.loud) * if to > self.loud { 0.5 } else { 0.12 };
        // Red is for recording, and for nothing else. The orb itself takes a moment to change its
        // color, so it is told a little early.
        let o = orb_at(&self.route, t);
        let red = (RECORD.0..RECORD.1).contains(&t);
        let (a, b) = cast::tint(if red {
            "record"
        } else {
            MOODS[self.mood(o.x, o.y, t + 0.14)].theme
        });
        let quick = 1. - (-dt / 0.07).exp();
        self.tint = [self.tint[0].mix(a, quick), self.tint[1].mix(b, quick)];
        self.orb
            .get()
            .set_tint(OrbTint::Blend(self.tint[0], self.tint[1]));
        self.orb.get().set_state(state);
        self.orb.get().hear(hears);
        self.orb.tick(dt);

        for i in 0..19 {
            let p = self.pose(i, t);
            let m = self.mood(p.x, p.y, t);
            if m != self.worn[i] {
                self.worn[i] = m;
                let mut theme = self.themes[m].clone();
                // Two of them say long things below a grid that does not grow.
                if matches!(i, 11 | 13) {
                    let t = &mut theme.type_scale;
                    (t.meta, t.label, t.copy) = (12., 12., 14.);
                }
                self.cast.all()[i].wear(&theme);
            }
        }
        let c = &mut self.cast;
        if now(t, dt, NUMBER) {
            c.number.get().set_value(19.);
        }
        // It hears nothing until somebody records.
        if (LISTEN - 0.2..THINK + 0.3).contains(&t) || t >= RECORD.0 {
            c.wave.get().hear(all);
        } else if now(t, dt, 12.) {
            *c.wave.get() = cast::wave();
        }
        for at in [RECORD.0, RECORD.1] {
            let on = c.record.place(0.5, 0.31);
            if now(t, dt, at) {
                c.record.click(on);
            }
        }
        c.record.get().set_level(all.level());
        c.gauge.get().set_value(f64::from(if t >= RECORD.0 {
            ((self.all - 0.66) / 0.34 * 100.).clamp(4., 100.)
        } else {
            0.
        }));
        if now(t, dt, PLAY) {
            let on = c.track.part("Play", 0);
            c.track.click(on);
        }
        c.track
            .get()
            .set_position(Duration::from_secs_f32(t.min(LONG)));
        // The handle is held and carried across, as a finger does it.
        let across = |k: f32| 0.012 + 0.976 * k;
        if now(t, dt, WIPE.0) {
            let p = c.compare.place(across(0.), 0.5);
            c.compare.press(p);
        } else if t > WIPE.0 && t < WIPE.1 {
            let p = c
                .compare
                .place(across(glide((t - WIPE.0) / (WIPE.1 - WIPE.0))), 0.5);
            c.compare.point(p);
        } else if now(t, dt, WIPE.1) {
            let p = c.compare.place(1., 0.5);
            c.compare.release(p);
        }
        if now(t, dt, DIAL.0) {
            let pos = c.dial.place(0.5, 0.5);
            c.dial.host.dispatch(&Event::ContextMenu { pos });
        } else if t > DIAL.0 + 0.1 && t < DIAL.1 - 0.05 {
            let k = glide(span(t, DIAL.0 + 0.2, DIAL.1 - 0.15));
            let p = c.dial.place(0.5, 0.5 - 1.05 * k);
            c.dial.point(p);
        } else if now(t, dt, DIAL.1) {
            let p = c.dial.place(0.5, 0.5 - 1.05);
            c.dial.click(p);
            if c.dial.get().take_action().as_deref() == Some("iris") {
                *c.dial.get().child_mut() = Card::new().with_title("Theme").with_subtitle("Iris");
            }
        }
        if now(t, dt, DIGITS[0] - 0.1) {
            let p = c.code.place(0.12, 0.5);
            c.code.click(p);
        }
        for (at, digit) in DIGITS.iter().zip(["2", "0", "2", "7"]) {
            if now(t, dt, *at) {
                c.code.write(digit);
            }
        }
        // The last digit is what the next step waits for.
        if now(t, dt, DIGITS[3] + 0.03) && c.code.get().take_completed().is_some() {
            c.steps.get().advance();
        }
        if now(t, dt, letter(0) - 0.05) {
            let p = c.tags.place(0.7, 0.5);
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
        if (RANGE.0 - dt * 0.4..RANGE.1 + dt * 0.6).contains(&t) {
            if now(t, dt, RANGE.0) {
                let p = c.range_at(460.);
                c.range.press(p);
            } else {
                let p = c.range_at(mix(460., 330., glide(span(t, RANGE.0, RANGE.1))));
                if now(t, dt, RANGE.1) {
                    c.range.release(p)
                } else {
                    c.range.point(p)
                }
            }
        }
        if (CARRY.0 - dt..CARRY.1 + dt).contains(&t) {
            let k = glide(span(t, CARRY.0 + 0.04, CARRY.1 - 0.02));
            let p = Point::new(self.card.x + 222. * k, self.card.y + 58. * k);
            if now(t, dt, CARRY.0) {
                c.board.press(p);
            } else if now(t, dt, CARRY.1) {
                c.board.release(p);
            } else if t > CARRY.0 && t < CARRY.1 {
                c.board.point(p);
            }
        }
        // A card that is done is good news.
        for (i, at) in TOASTS.iter().enumerate() {
            if now(t, dt, *at) {
                let toast = [
                    Toast::new("Voice is in tune").with_tone(Tone::Success),
                    Toast::new("Picture is ready").with_tone(Tone::Info),
                    Toast::new("Everyone is here").with_tone(Tone::Success),
                ][i]
                    .clone();
                c.toasts.get().push(toast.with_lifetime(None));
            }
        }
        // A finger on them, and they spread.
        if (TOASTS[0] + 0.1..20.6).contains(&t) {
            let p = c.toasts.place(0.5, 0.86);
            c.toasts.point(p);
        }
        for (at, x, y) in [(DAYS.0, 0.36, 0.47), (DAYS.1, 0.79, 0.62)] {
            if now(t, dt, at) {
                let p = c.dates.place(x, y);
                c.dates.click(p);
            }
        }
        if t > DAYS.0 + 0.05 && t < DAYS.1 - 0.02 {
            let k = glide(span(t, DAYS.0 + 0.05, DAYS.1));
            let p = c.dates.place(mix(0.36, 0.79, k), mix(0.47, 0.62, k));
            c.dates.point(p);
        }
        if (21.8..22.5).contains(&t) {
            let k = glide(span(t, 21.9, 22.4));
            let p = c.year.place(mix(0.35, 0.86, k), mix(0.4, 0.5, k));
            c.year.point(p);
        }
        if now(t, dt, 22.5) {
            c.tour.get().start();
        }
        for (at, label) in TOUR.iter().zip(["Next", "Done"]) {
            if now(t, dt, *at) {
                let p = c.tour.part(label, 0);
                c.tour.click(p);
            }
        }
        // Behind the camera everybody gets ready for the picture.
        if now(t, dt, ALL + 0.2) {
            c.compare.get().set_position(0.35);
            c.tour.get().start();
            let steps = Stepper::new(["Name", "Code", "Team"].map(Step::new)).with_current(1);
            *c.steps.get() = steps;
        }
        if PULSES.contains(&t) || PULSES.iter().any(|p| now(t, dt, *p)) {
            c.steps.get().advance();
        }
        c.captions.get().set_time(Duration::from_secs_f32(t));
        for i in 0..19 {
            // Whoever has not been met yet waits.
            if t >= self.spots[i].enters - 0.2 || i < 2 {
                self.cast.all()[i].go_on(dt);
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

        // The room, and a new color that spreads over it.
        let wall = |m: &Mood| -> ([f32; 3], f32) {
            let c = cast::tint(m.theme).0.to_linear_rgb();
            if m.light {
                (std::array::from_fn(|i| 0.76 + 0.07 * c[i]), 0.10)
            } else {
                (std::array::from_fn(|i| 0.0022 + 0.0035 * c[i]), 0.055)
            }
        };
        let i = MOODS.iter().rposition(|m| m.at <= t).unwrap_or(0);
        let m = &MOODS[i];
        let since = t - m.at;
        let was = if since < m.over {
            &MOODS[i.saturating_sub(1)]
        } else {
            m
        };
        (s.wall, s.gives) = wall(was);
        if since < m.over {
            let from = self.source(m);
            let (wall, gives) = wall(m);
            s.flood = Some(Flood {
                x: (from.0 - eye.x) * eye.zoom,
                y: (from.1 - eye.y) * eye.zoom,
                far: spread(m, since) * eye.zoom,
                wall,
                gives,
            });
        }
        let day = |m: &Mood| if m.light { 1. } else { 0. };
        let k = mix(day(was), day(m), span(since, 0., 0.45));
        s.corners = mix(0.28, 0.08, k);
        s.bloom = mix(0.045, 0., k);

        // The orb lights the room as loudly as it speaks.
        let o = orb_at(&route, t);
        let light = self.tint[0].mix(self.tint[1], 0.25).to_linear_rgb();
        let beat = MOODS
            .iter()
            .filter(|m| m.from.is_none())
            .map(|m| hit(t - m.at, 0.2))
            .fold(0., f32::max);
        s.lights.push(Light {
            x: o.x,
            y: o.y,
            color: light,
            power: 0.40 + 1.0 * self.loud + 0.9 * beat,
            reach: (o.r * 1.9).max(230. / eye.zoom.max(0.3)),
        });

        for i in 0..19 {
            let spot = self.spots[i];
            let mut pose = self.pose(i, t);
            if i == 1 && t < NUMBER {
                let up = spring(t - LISTEN - 0.1, 1.8, 0.8);
                let away = leave(span(t, THINK - 0.2, THINK));
                pose = Pose::at(
                    me.wave.0,
                    me.wave.1 + 160. * (1. - up) + 200. * away,
                    me.wave.2,
                )
                .seen(unit((t - LISTEN - 0.1) * 7.) * (1. - away));
            } else if t < if i == 0 { NUMBER - 0.05 } else { spot.enters } {
                continue;
            }
            if pose.seen <= 0.01 {
                continue;
            }
            let on = if i == 12 {
                unit((t - DIAL.0 + 0.1) * 10.) * unit((DIAL.1 - t) * 8. + 1.)
            } else {
                0.
            };
            let (px, py) = (pose.x, pose.y);
            s.show(self.cast.all()[i].seen(), 1., move |_| pose);
            if i == 0 || i == 18 || t > ALL + 0.2 || t < 8. {
                continue;
            }
            let mut name = Words::new(NAMES[i], SNOW).mono();
            let size = 0.62_f32.min((spot.w + 20.) / name.width());
            let half = if i == 12 {
                mix(spot.h * 0.5, 131. * spot.near.size, on)
            } else {
                spot.h * 0.5
            };
            let y = py + half + 46.;
            if MOODS[self.mood(px, y, t)].light {
                name.color = INK;
            }
            let seen = pose.seen;
            s.show(&mut name, 0., move |_| Pose {
                y,
                size,
                seen,
                ..pose
            });
        }

        // The orb is in front of everybody.
        let press = (cues().iter())
            .filter(|c| matches!(c.what, Sound::Press | Sound::Note | Sound::Drop))
            .map(|c| hit(t - c.at + 0.03, 0.12))
            .fold(0., f32::max);
        let small = unit((160. - o.r) / 60.);
        s.show(&mut self.orb, 0., move |t| {
            let o = orb_at(&route, t);
            Pose::at(
                o.x,
                o.y,
                o.r / BALL * (1. - 0.16 * press * small + 0.10 * beat),
            )
        });
        self.letters(s, me);
    }
}
impl Friends {
    /// Whether the camera has left this friend behind.
    fn passed(&self, i: usize, t: f32) -> bool {
        let next = chapter(i)
            .map_or(Some(&CHAPTERS[0]), |c| CHAPTERS.get(c + 1))
            .map_or(ALL, |c| c.at);
        t > next + 0.4
    }
    fn letters(&mut self, s: &mut Stage, me: Hero) {
        let t = s.now;
        let lines = score::lines();
        let times = |i: usize| -> Vec<f32> {
            let (at, words) = &lines[i];
            words
                .iter()
                .map(|w| at + w.1.first().map_or(0., |p| p.0))
                .collect()
        };
        let high = me.size * 100. * 1.08;
        if me.left {
            say(
                s,
                "Hi.",
                &[0.],
                (me.text.0, me.text.1 - high * 0.5),
                me.size,
                true,
                CODE,
            );
            say(
                s,
                "I\u{2019}m a widget.",
                &times(1),
                (me.text.0, me.text.1 + high * 0.5),
                me.size,
                true,
                CODE,
            );
        } else {
            say(s, "Hi.", &[0.], me.text, me.size * 1.25, false, HOOK - 0.03);
            say(
                s,
                "I\u{2019}m a widget.",
                &times(1),
                me.text,
                me.size,
                false,
                CODE,
            );
        }
        let up = me.text;
        say(
            s,
            "I listen.",
            &times(2),
            up,
            me.size * 1.12,
            me.left,
            THINK - 0.04,
        );
        say(
            s,
            "I think.",
            &times(3),
            up,
            me.size * 1.12,
            me.left,
            SPEAK - 0.04,
        );
        say(
            s,
            "I speak.",
            &times(4),
            up,
            me.size * 1.12,
            me.left,
            BROUGHT - 0.04,
        );
        say(
            s,
            "And I brought",
            &times(5),
            up,
            me.size,
            me.left,
            NUMBER - 0.06,
        );
        let friends = times(6).get(1).copied().unwrap_or(NUMBER);
        let at = if me.left {
            (-20., 20.)
        } else {
            (0., me.text.1 * 0.86)
        };
        say(
            s,
            "friends.",
            &[friends],
            at,
            me.size * 1.3,
            me.left,
            FRIENDS - 0.10,
        );

        // The line of code it is made with.
        if t > CODE && t < LISTEN {
            let line = Words::new(LINE, Color::WHITE).mono();
            let size = if me.left { 0.70 } else { 0.76 };
            let shift = if me.left {
                line.width() * 0.5 * size
            } else {
                0.
            };
            let kinds = |i: usize| match i {
                0..=2 => Color::rgb(168, 146, 255),
                9..=11 => Color::rgb(64, 226, 206),
                14..=16 => Color::rgb(255, 210, 122),
                7 | 12 | 13 | 17..=19 => Color::rgb(150, 168, 172),
                _ => SNOW,
            };
            let ends: Vec<usize> = LINE
                .char_indices()
                .filter(|c| c.1 != ' ')
                .map(|c| c.0)
                .collect();
            for ((mut one, x), i) in line.split(false).into_iter().zip(ends) {
                let on = typed(i);
                if t < on {
                    continue;
                }
                one.color = kinds(i);
                s.show(&mut one, 0., move |t| {
                    let up = spring(t - on + 0.02, 3.2, 0.8);
                    let off = leave(span(t, LISTEN - 0.24, LISTEN - 0.05));
                    Pose::at(
                        me.text.0 + shift + x * size,
                        me.text.1 - off * 90.,
                        size * (0.7 + 0.3 * up),
                    )
                    .seen(unit(up * 2.) * (1. - off))
                });
            }
        }
        // The name, and where to find it.
        let out = 1. - leave(span(t, LONG - 0.4, LONG - 0.2));
        if t > END + 0.1 {
            let on = END + 0.18;
            let me = last(self.format);
            let (x, y) = me.text;
            let left = me.left;
            let room = if left {
                self.format.room().0 - x - 60.
            } else {
                900.
            };
            let mut put = |text: &str, mono: bool, size: f32, dy: f32, late: f32, color: Color| {
                let mut w = Words::new(text, color).weight(if mono {
                    FontWeight::SemiBold
                } else {
                    FontWeight::Bold
                });
                if mono {
                    w = w.mono();
                }
                let size = size.min(room / w.width());
                let shift = if left { w.width() * 0.5 * size } else { 0. };
                s.show(&mut w, 0., move |t| {
                    let up = spring(t - on - late, 2.0, 0.85);
                    Pose::at(x + shift, y + dy + 60. * (1. - up), size).seen(unit(up * 1.4) * out)
                });
            };
            put("rusty-gui", false, me.size * 1.25, -52., 0., SNOW);
            put(
                "Native UI in Rust. Zero dependencies.",
                false,
                0.50,
                82.,
                0.12,
                Color::rgb(206, 222, 224),
            );
            put(
                "github.com/Aotricx/rusty-gui",
                true,
                0.54,
                172.,
                0.24,
                Color::rgb(64, 226, 206),
            );
        }
    }
}

/// The waveform of the film itself, for the widget that plays it.
static PEAKS: OnceLock<Vec<f32>> = OnceLock::new();
fn sound() -> Score {
    let score = score::score();
    PEAKS.get_or_init(|| media::peaks(&score.mix.middle(), 120));
    score
}

fn film(format: Format) -> Box<dyn Film> {
    let _ = rusty_gui::font::set_family(rusty_gui::font::FontRole::Mono, Some("Adwaita Mono"));
    Box::new(Friends::new(format))
}
/// The whole film, a teaser, and a loop for the README. All of them begin and end on a beat.
pub fn episodes() -> [Episode; 3] {
    let one = |name, cuts| Episode {
        name,
        seconds: LONG,
        score: sound,
        film,
        said: score::said,
        cuts,
    };
    [
        one("friends", &[]),
        one(
            "friends-teaser",
            &[(0., 2.), (7.5, 12.), (18.5, 20.), (25., LONG)],
        ),
        one("friends-loop", &[(FRIENDS, 12.), (25., END)]),
    ]
}
