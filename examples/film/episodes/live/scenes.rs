//! Where every card is in each scene, and what the camera does.
use super::{FLIP, Finger, Look, Role, Scene, body, cast, plan::*};
use crate::kit::{
    card::Tile,
    lens::{Camera, Pose},
    motion::*,
    stage::{Flood, Light, Stage},
};
use rusty_gui::prelude::*;
use std::f32::consts::{PI, TAU};

const NIGHT_WALL: [f32; 3] = [0.0032, 0.0032, 0.0045];
const DAY_WALL: [f32; 3] = [0.78, 0.80, 0.82];

pub fn all(look: Look) -> Vec<Scene> {
    vec![
        burst(look),
        tunnel(look),
        sizes(look),
        round(look),
        hand(look),
        lamp(look),
        heart(look),
        making(look),
        wall(look),
    ]
}
fn scene(from: f32, to: f32, roles: Vec<Role>, draw: super::Draw) -> Scene {
    Scene {
        born: from,
        from,
        to,
        roles,
        fingers: Vec::new(),
        places: Vec::new(),
        lit: Vec::new(),
        draw,
        ready: false,
        grows: false,
    }
}
/// The names of the set without some, in an order that mixes the subjects.
fn others(without: &[&str]) -> Vec<&'static str> {
    (0..42)
        .map(|i| cast::ALL[(i * 11 + 3) % 42])
        .filter(|n| !without.contains(n))
        .collect()
}
/// 1 on every beat, and gone before the next one. It rises for a moment before it, because a jump
/// would be seen twice while the shutter is open.
fn kick(t: f32) -> f32 {
    pulse(t, 0.13)
}
fn pulse(t: f32, long: f32) -> f32 {
    let since = t.rem_euclid(BEAT);
    glide(1. - (BEAT - since) / 0.05).max(hit(since, long))
}
fn glow(hex: &str) -> [f32; 3] {
    let c = Color::from_hex(hex).unwrap_or(Color::WHITE).to_linear_rgb();
    [c[0], c[1], c[2]]
}
fn night(s: &mut Stage, color: &str, at: (f32, f32), power: f32) {
    s.wall = NIGHT_WALL;
    s.gives = 0.15;
    s.corners = 0.25;
    s.bloom = 0.045;
    s.lights.push(Light {
        x: at.0,
        y: at.1,
        color: glow(color),
        power,
        reach: 700.,
    });
}
fn day(s: &mut Stage) {
    s.wall = DAY_WALL;
    s.gives = 0.05;
    s.corners = 0.06;
    s.bloom = 0.;
}
/// New light that spreads over the room from a point of the picture.
fn spread(s: &mut Stage, since: f32, from: (f32, f32), light: bool) {
    s.flood = Some(Flood {
        x: from.0,
        y: from.1,
        far: 3000. * since.max(0.).powf(1.3),
        wall: if light { DAY_WALL } else { NIGHT_WALL },
        gives: 0.05,
    });
    let k = span(since, 0., 0.45);
    let k = if light { k } else { 1. - k };
    s.corners = mix(0.25, 0.06, k);
    s.bloom = mix(0.045, 0., k);
}

/// Shows cards from the farthest to the nearest.
fn show_all(c: &mut Scene, s: &mut Stage, poses: Vec<(usize, Box<dyn Fn(f32) -> Pose>)>) {
    let mut poses = poses;
    let t = s.now;
    poses.sort_by(|a, b| b.1(t).z.total_cmp(&a.1(t).z));
    for (i, pose) in poses {
        let role = &mut c.roles[i];
        let turned = role.turned();
        let lit = c.lit.get(i).copied().unwrap_or(0.5);
        s.show(&mut role.actor, lit, move |t| {
            let mut p = pose(t);
            p.turn += turned(t);
            p
        });
    }
}

// ---------------------------------------------------------------- A finger, a drum, a wall

/// How the film begins, and where it ends: near the drum card, with the others around it.
fn home(look: &Look, drum: (f32, f32)) -> Camera {
    let zoom = if look.wide { 1.7 } else { 1.72 };
    let (x, y) = if look.wide { (380., 10.) } else { (0., 170.) };
    Camera {
        x: drum.0 - x / zoom,
        y: drum.1 - y / zoom,
        zoom,
        tip: 5.,
        turn: -7.,
        roll: -2.5,
        ..Camera::default()
    }
}
/// From one camera to another.
fn between(a: Camera, b: Camera, k: f32) -> Camera {
    Camera {
        x: mix(a.x, b.x, k),
        y: mix(a.y, b.y, k),
        zoom: mix(a.zoom, b.zoom, k),
        tip: mix(a.tip, b.tip, k),
        turn: mix(a.turn, b.turn, k),
        roll: mix(a.roll, b.roll, k),
        open: mix(a.open, b.open, k),
        focus: mix(a.focus, b.focus, k),
    }
}
/// How high a wave from the drum has lifted a card that is `far` from it, from 0 to 1.
fn waves(t: f32, far: f32, hits: &[(f32, f32)]) -> f32 {
    hits.iter()
        .map(|(beat, strong)| {
            let since = t - at(*beat) - far / 2300.;
            if (0.0..0.36).contains(&since) {
                strong * (since / 0.36 * PI).sin()
            } else {
                0.
            }
        })
        .sum()
}
const HITS: [(f32, f32); 10] = [
    (-0.18, 0.9),
    (1., 0.6),
    (2., 0.8),
    (2.5, 0.35),
    (3., 0.6),
    (3.5, 0.45),
    (4., 1.3),
    (5., 0.5),
    (6., 0.6),
    (7., 0.5),
];
fn burst(look: Look) -> Scene {
    let places = board(&look);
    let mut roles = wall_roles("print", &places);
    roles[1] = Role::new("drums-hand", GlanceSize::Large);
    let drum = places[1].1;
    for (role, (_, p)) in roles.iter_mut().zip(&places) {
        let far = (p.0 - drum.0).hypot(p.1 - drum.1);
        role.flip(at(PLAY) + far / 1500., true);
    }
    let mut c = scene(BURST, TUNNEL, roles, |c, s, look| {
        let t = s.now;
        let drum = c.places[1];
        night(s, "#ff5d8f", drum, 0.5 + 0.5 * kick(t));
        s.lights.push(Light {
            x: drum.0 - 420.,
            y: drum.1 + 300.,
            color: glow("#4a7dff"),
            power: 0.4,
            reach: 500.,
        });
        if t > at(PLAY) {
            spread(s, t - at(PLAY), (0., look.ry * 0.25), true);
        }
        s.camera = Box::new(move |t| {
            let b = t / BEAT;
            let near = home(&look, drum);
            // A little back with every hit, and off over the wall when the loop begins.
            let mut far = near;
            far.zoom = if look.wide { 1.15 } else { 1.18 };
            far.x = drum.0 - (drum.0 - near.x) * near.zoom / far.zoom * 0.8;
            far.y = drum.1 - (drum.1 - near.y) * near.zoom / far.zoom;
            (far.turn, far.tip, far.roll) = (9., 2., 3.);
            let mut over = far;
            over.zoom = 1.5;
            (over.x, over.y) = (-drum.0 * 0.9, -drum.1 * 0.7);
            (over.turn, over.tip, over.roll) = (-24., 30., -11.);
            let steps = [1., 2., 3.].map(|n| spring(t - at(n), 1.8, 0.75) / 3.);
            let mut eye = between(near, far, steps.iter().sum());
            eye = between(eye, over, glide(span(b, PLAY + 0.1, TUNNEL - 0.4)));
            eye.zoom *= 1. + 0.035 * kick(t) + 1.5 * leave(span(b, TUNNEL - 1.1, TUNNEL));
            eye
        });
        c.lit = (c.places.iter())
            .map(|p| {
                let far = (p.0 - drum.0).hypot(p.1 - drum.1);
                if far < 1. {
                    0.12
                } else {
                    0.5 + 4.5 * waves(t, far, &HITS)
                }
            })
            .collect();
        let mut poses: Vec<(usize, Box<dyn Fn(f32) -> Pose>)> = Vec::new();
        for (i, p) in c.places.iter().copied().enumerate() {
            let (dx, dy) = (p.0 - drum.0, p.1 - drum.1);
            let far = dx.hypot(dy);
            poses.push((
                i,
                Box::new(move |t| {
                    if i == 1 {
                        return Pose::at(p.0, p.1, 1. + 0.03 * kick(t)).deep(-30.);
                    }
                    let up = waves(t, far, &HITS);
                    let away = 1. + 0.05 * up;
                    Pose::at(drum.0 + dx * away, drum.1 + dy * away, 1.)
                        .deep(-300. * up)
                        .leaning(-dy / far * 16. * up, dx / far * 16. * up, 0.)
                }),
            ));
        }
        show_all(c, s, poses);
        c.fingers[0].show(s, &c.roles[1], move |t| {
            Pose::at(drum.0, drum.1, 1. + 0.03 * kick(t)).deep(-30.)
        });
    });
    c.places = places.iter().map(|p| p.1).collect();
    // Where the pads and the button of the large card are.
    let pad = |i: usize| (50. + 80. * (i % 4) as f32, PAD_ROWS[i / 4]);
    let mut keys: Vec<(f32, f32, f32)> = (STRIKES.iter())
        .map(|(b, i)| (at(*b), pad(*i).0, pad(*i).1))
        .collect();
    let go = PLAY_BUTTON;
    keys.push((at(PLAY), go.0, go.1));
    keys.push((at(PLAY + 0.4), go.0, go.1));
    let mut down: Vec<_> = (STRIKES.iter())
        .map(|(b, _)| (at(*b), at(b + 0.22)))
        .collect();
    down.push((at(PLAY), at(PLAY + 0.25)));
    c.fingers.push(Finger {
        role: 1,
        keys,
        down,
    });
    c
}
const PAD_ROWS: [f32; 2] = [52., 156.];
const PLAY_BUTTON: (f32, f32) = (308., 316.);

// ---------------------------------------------------------------- A flight between walls of cards

/// Which cards of the small wall are around the one in the middle.
fn around(look: &Look) -> Vec<(f32, f32)> {
    let (nx, ny) = if look.wide {
        (3, 1)
    } else if look.ry > 700. {
        (1, 3)
    } else {
        (1, 2)
    };
    let mut places = vec![(0., 0.)];
    for y in -ny..=ny {
        for x in -nx..=nx {
            if (x, y) != (0, 0) {
                places.push((x as f32, y as f32));
            }
        }
    }
    places
}
/// The names of that wall, and of everybody else.
fn halves(look: &Look) -> (Vec<&'static str>, Vec<&'static str>) {
    let mut names = others(&["espresso"]);
    names.reverse();
    let rest = names.split_off(around(look).len() - 1);
    names.insert(0, "espresso");
    (names, rest)
}
fn tunnel(look: Look) -> Scene {
    let (ahead, beside) = halves(&look);
    let count = ahead.len();
    let mut roles: Vec<Role> = (ahead.iter())
        .map(|n| Role::new(n, GlanceSize::Small))
        .collect();
    roles.extend(beside.iter().map(|n| Role::new(n, GlanceSize::Medium)));
    for (n, role) in roles.iter_mut().enumerate() {
        // The new light comes from the far end.
        let late = if n < count {
            0.02 * n as f32
        } else {
            0.45 - 0.014 * (n - count) as f32
        };
        role.flip(at(TUNNEL + 4.) + late, true);
    }
    let mut c = scene(TUNNEL, SIZES, roles, |c, s, look| {
        let t = s.now;
        night(s, "#4a7dff", (0., 0.), 0.5 + 0.5 * kick(t));
        s.lights.push(Light {
            x: 300.,
            y: 300.,
            color: glow("#d65be0"),
            power: 0.5,
            reach: 500.,
        });
        spread(s, t - at(TUNNEL + 4.), (0., 0.), true);
        let sway = look.wide;
        s.camera = Box::new(move |t| {
            let k = span(t / BEAT, TUNNEL, SIZES);
            let calm = 1. - glide(span(k, 0.6, 1.));
            Camera {
                x: 70. * (k * TAU * 1.2).sin() * calm,
                y: 50. * (k * TAU).sin() * calm,
                roll: mix(
                    (if sway { 9. } else { 14. }) * (k * TAU).sin() * calm,
                    -2.5,
                    glide(span(k, 0.6, 1.)),
                ),
                turn: 5. * (k * TAU).cos() * calm,
                zoom: 1. + 0.035 * kick(t),
                ..Camera::default()
            }
        });
        let count = c.places.len();
        // Two rows, with the middle free for the words.
        let rows = 2;
        let side = if look.wide { 640. } else { 415. };
        let high = match look {
            l if l.wide => 560.,
            l if l.ry > 700. => 900.,
            _ => 780.,
        };
        // How far the wall at the end is: the last cards of the tunnel pass just before it comes.
        const FAR: f32 = 4300.;
        let gone = |t: f32| {
            let k = span(t / BEAT, TUNNEL, SIZES);
            FAR * mix(k, arrive(k), 0.35)
        };
        let beside = c.roles.len() - count;
        let apart = 3650. / (beside as f32 / (rows * 2) as f32);
        let mut poses: Vec<(usize, Box<dyn Fn(f32) -> Pose>)> = Vec::new();
        for i in 0..beside {
            let ring = (i / (rows * 2)) as f32;
            let row = (i / 2 % rows) as f32 - (rows - 1) as f32 * 0.5;
            let left = i % 2 == 0;
            // Bricks: every second row starts later, and one side after the other.
            let half = 0.5 * ((i / 2 % rows) % 2) as f32 + if left { 0. } else { 0.25 };
            let z0 = -900. + (ring + half) * apart;
            poses.push((
                count + i,
                Box::new(move |t| {
                    let z = z0 - gone(t);
                    let sign = if left { -1. } else { 1. };
                    let seen = unit((z + 2230.) / 60.) * unit((5600. - z) / 1500.);
                    Pose::at(sign * side, row * high, 1.95)
                        .deep(z)
                        .leaning(0., -44. * sign, 0.)
                        .seen(seen)
                }),
            ));
        }
        let from = look.hero;
        let small = scale(&look, 0.);
        for (i, place) in c.places.iter().copied().enumerate() {
            poses.push((
                i,
                Box::new(move |t| {
                    let z = FAR - gone(t);
                    let k = 1. - glide(span(z, 0., 2000.));
                    Pose::at(
                        from.0 * k + place.0 * 180. * small,
                        from.1 * k + place.1 * 190. * small,
                        small,
                    )
                    .deep(z)
                }),
            ));
        }
        show_all(c, s, poses);
    });
    c.places = around(&look);
    c
}

// ---------------------------------------------------------------- Small, medium, large

const SLOW: f32 = 0.22;
pub fn grown(t: f32) -> GlanceSize {
    if t < at(GROWS[1]) - 1e-3 {
        GlanceSize::Small
    } else if t < at(GROWS[2]) - 1e-3 {
        GlanceSize::Medium
    } else {
        GlanceSize::Large
    }
}
/// How far all cards are on their way to medium, and to large.
fn growing(t: f32) -> (f32, f32) {
    let go = |b: f32| {
        let x = t - at(b) + 1. / 60.;
        if x < 0. {
            0.
        } else {
            1. - (1. - unit(x / SLOW)).powi(3)
        }
    };
    (go(GROWS[1]), go(GROWS[2]))
}
fn scale(look: &Look, t: f32) -> f32 {
    let [a, b, c] = if look.wide {
        [1.7, 1.95, 2.4]
    } else {
        [1.84, 1.95, 2.35]
    };
    let (m, l) = growing(t);
    mix(mix(a, b, m), c, l)
}
fn sizes(look: Look) -> Scene {
    let places = around(&look);
    let roles = (halves(&look).0.iter())
        .map(|n| Role::new(n, GlanceSize::Small).light())
        .collect();
    let mut c = scene(SIZES, ROUND, roles, |c, s, look| {
        let t = s.now;
        day(s);
        let (hx, hy) = look.hero;
        s.camera = Box::new(move |t| {
            let b = t / BEAT;
            let dive = leave(span(b, ROUND - 1.5, ROUND));
            Camera {
                x: hx * dive,
                y: (hy - 190.) * dive,
                zoom: 1. + 0.035 * kick(t) + 0.02 * (b - SIZES) + 1.7 * dive,
                roll: [-2.5, 2.5, -1.5, 4.][((b - SIZES).max(0.) / 2.) as usize % 4] * (1. - dive),
                ..Camera::default()
            }
        });
        let around = c.places.clone();
        for i in (0..c.roles.len()).rev() {
            let place = around[i];
            let (m, l) = growing(t);
            let full = body(c.roles[i].size);
            let frame = (mix(160., 340., m), mix(170., 360., l));
            let frame = (frame.0.min(full.0), frame.1.min(full.1));
            let mut tile = Tile {
                actor: &mut c.roles[i].actor,
                frame,
            };
            s.show(&mut tile, 0.4, move |t| {
                let (m, l) = growing(t);
                let size = scale(&look, t);
                let (pw, ph) = (mix(180., 360., m), mix(190., 380., l));
                Pose::at(
                    hx + place.0 * pw * size + (full.0 - frame.0) * 0.5 * size,
                    hy + place.1 * ph * size + (full.1 - frame.1) * 0.5 * size,
                    size,
                )
            });
        }
    });
    c.places = places;
    c.born = TUNNEL;
    c.grows = true;
    c
}

// ---------------------------------------------------------------- Round and round

fn round(look: Look) -> Scene {
    let names = [
        "track",
        "flight",
        "way",
        "speed",
        "parcel",
        "compass-round",
        "boat-round",
        "weather",
        "bus",
        "energy",
        "meeting",
    ];
    let mut roles: Vec<Role> = names.map(|n| Role::new(n, GlanceSize::Large)).into();
    if look.ry > 700. {
        // A tall picture has room for a second ring below, which turns the other way.
        let more = [
            "heart", "music", "timers", "plants", "car", "washer", "vacuum", "sky", "score",
        ];
        roles.extend(more.map(|n| Role::new(n, GlanceSize::Medium)));
    }
    scene(ROUND, HAND, roles, |c, s, look| {
        let t = s.now;
        night(s, "#24b7a6", look.hero, 0.4 + 0.25 * kick(t));
        s.camera = Box::new(|t| {
            let b = t / BEAT;
            let heel = spring(t - at(ROUND + 6.), 1.1, 0.5) * 9.;
            Camera {
                zoom: 1. + 0.03 * kick(t) + 0.04 * unit((b - ROUND) / 8.),
                roll: 5. * ((b - ROUND) * PI / 4.).sin() * (1. - unit(b - ROUND - 5.)) - heel
                    + 5. * ((b - ROUND - 6.).max(0.) * PI).sin(),
                tip: -4.,
                y: 10.,
                open: 26.,
                ..Camera::default()
            }
        });
        let far = if look.wide { 1250. } else { 1080. };
        let hy = if look.wide { 95. } else { look.hero.1 };
        let size = if look.wide { 2.1 } else { 2.3 };
        let mut poses: Vec<(usize, Box<dyn Fn(f32) -> Pose>)> = Vec::new();
        for i in 0..c.roles.len() {
            poses.push((
                i,
                Box::new(move |t| {
                    let (turn, hy) = if i < 11 {
                        (i as f32 * 34. - cast::heading(t), hy)
                    } else {
                        ((i - 11) as f32 * -34. + cast::heading(t), hy + 650.)
                    };
                    let a = turn.to_radians();
                    Pose::at(far * a.sin(), hy, size)
                        .deep(far * (1. - a.cos()))
                        .leaning(0., turn, 0.)
                        .seen(unit((84. - turn.abs()) / 14.))
                }),
            ));
        }
        show_all(c, s, poses);
    })
}

// ---------------------------------------------------------------- One finger, four cards

/// Where the finger goes on each of the four large cards: from, to, and how high.
const SLIDES: [(f32, f32, f32); 4] = [
    (24., 316., 292.),
    (26., 316., 325.),
    (170., 312., 228.),
    (56., 322., 245.),
];
fn hand(look: Look) -> Scene {
    let front = ["weather-hand", "sky-hand", "world-hand", "light-hand"];
    let mut roles: Vec<Role> = front.map(|n| Role::new(n, GlanceSize::Large)).into();
    let behind = [
        "music",
        "plants",
        "vacuum",
        "timers",
        "thermostat",
        "car",
        "washer",
        "lock",
        "alarm",
        "water",
    ];
    roles.extend(behind.map(|n| Role::new(n, GlanceSize::Medium)));
    let mut c = scene(HAND, LAMP, roles, |c, s, look| {
        let t = s.now;
        let b = t / BEAT;
        let color = ["#ffb347", "#7a6bff", "#3d8bff", "#ff9a3d"];
        let i = ((b - HAND + 0.2).max(0.) / 3.) as usize % 4;
        night(s, color[i], look.hero, 0.42 + 0.2 * kick(t));
        s.camera = Box::new(|t| {
            let b = t / BEAT;
            // It leans with the hand.
            let lean = (((b - HAND) * PI / 3.).cos()) * (1. - glide(span(b, LAMP - 0.8, LAMP)));
            Camera {
                zoom: 1. + 0.02 * kick(t),
                turn: 7. * lean,
                roll: 1.6 * lean,
                open: 60.,
                ..Camera::default()
            }
        });
        let mut poses: Vec<(usize, Box<dyn Fn(f32) -> Pose>)> = Vec::new();
        for i in 4..c.roles.len() {
            let n = i - 4;
            let left = n % 2 == 0;
            poses.push((
                i,
                Box::new(move |t| {
                    let high = 5. * 420.;
                    let up = (t - at(HAND)) * if left { 520. } else { -520. };
                    let y = ((n / 2) as f32 * 420. + up).rem_euclid(high) - high * 0.5;
                    let x = if left { -0.62 } else { 0.62 } * look.rx * 1.3;
                    Pose::at(x, y, 2.1)
                        .deep(780.)
                        .seen(0.75 * (1. - span(t, at(LAMP - 1.), at(LAMP - 0.1))))
                }),
            ));
        }
        for i in 0..4 {
            poses.push((i, Box::new(move |t| on_belt(&look, i, t))));
        }
        show_all(c, s, poses);
        for i in 0..4 {
            c.fingers[i].show(s, &c.roles[i], move |t| on_belt(&look, i, t));
        }
    });
    let _ = look;
    for (i, (a, b, y)) in SLIDES.into_iter().enumerate() {
        let from = SWEEPS[i];
        let (press, free) = (at(from + 0.4), at(from + 2.6));
        c.fingers.push(Finger {
            role: i,
            keys: vec![
                (at(from + 0.1), a, y),
                (press, a, y),
                (at(from + 2.3), b, y),
                (free, b, y),
            ],
            down: vec![(press, free)],
        });
    }
    c
}
fn on_belt(look: &Look, i: usize, t: f32) -> Pose {
    let gone: f32 = (SWEEPS[1..].iter())
        .map(|b| spring(t - at(*b) + 0.09, 2.2, 0.75))
        .sum();
    let y = (i as f32 - gone) * (360. * look.size + 70.);
    Pose::at(look.hero.0, look.hero.1 + y, look.size)
}

// ---------------------------------------------------------------- A lamp for the whole wall

/// A wall without holes: the large cards where they are asked for, medium ones between them, and
/// small ones in the rest.
fn pack(cols: usize, rows: usize, large: &[(usize, usize)]) -> Vec<(GlanceSize, (f32, f32))> {
    let mut taken = vec![false; cols * rows];
    let mut out = Vec::new();
    let (w, h) = (cols as f32 * 180. - 20., rows as f32 * 190. - 20.);
    let place = |x: usize, y: usize, size| {
        let (bw, bh) = body(size);
        let at = (
            x as f32 * 180. + bw * 0.5 - w * 0.5,
            y as f32 * 190. + bh * 0.5 - h * 0.5,
        );
        (size, at)
    };
    for (x, y) in large {
        for (i, j) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
            taken[(y + j) * cols + x + i] = true;
        }
        out.push(place(*x, *y, GlanceSize::Large));
    }
    // As many medium ones as it takes to have a place for every card.
    let mut left = (cols * rows).saturating_sub(42 + 3 * large.len());
    for n in 0..cols * rows * 4 {
        let i = (n * 17 + 5) % (cols * rows);
        let (x, y) = (i % cols, i / cols);
        if left > 0
            && x + 1 < cols
            && !taken[i]
            && !taken[i + 1]
            && (x + y) % 2 == n / (cols * rows) % 2
        {
            taken[i] = true;
            taken[i + 1] = true;
            left -= 1;
            out.push(place(x, y, GlanceSize::Medium));
        }
    }
    for i in 0..cols * rows {
        if !taken[i] {
            out.push(place(i % cols, i / cols, GlanceSize::Small));
        }
    }
    out
}
/// The wall of a format: columns, rows, and where the large cards are. The first is the hero.
fn board(look: &Look) -> Vec<(GlanceSize, (f32, f32))> {
    if look.wide {
        pack(12, 6, &[(5, 1), (8, 3), (0, 0), (10, 0), (1, 4), (5, 4)])
    } else if look.ry > 700. {
        pack(6, 11, &[(2, 4), (3, 8), (0, 0), (4, 1), (0, 7)])
    } else {
        pack(7, 9, &[(2, 3), (4, 6), (5, 0), (0, 6)])
    }
}
/// Who is on the wall: the hero, who is good at being large, who is good at being medium, others.
fn wall_roles(hero: &str, places: &[(GlanceSize, (f32, f32))]) -> Vec<Role> {
    let mut order: Vec<&str> = vec![
        hero,
        "drums",
        "boat",
        "sky",
        "espresso",
        "weather",
        "vacuum",
        "plants",
        "music",
        "timers",
        "energy",
        "way",
        "world",
        "flight",
        "heart",
        "car",
        "intervals",
        "sleep",
        "track",
        "bus",
        "steps",
        "light",
        "print",
    ];
    let own = hero.split('-').next().unwrap_or(hero);
    order.retain(|n| *n == hero || *n != own);
    for name in others(&[own]) {
        if !order.contains(&name) {
            order.push(name);
        }
    }
    (order.iter().zip(places))
        .map(|(n, p)| Role::new(n, p.0))
        .collect()
}
fn lamp(look: Look) -> Scene {
    let places = board(&look);
    let mut roles = wall_roles("light-wall", &places);
    let hero = places[0].1;
    for (role, (_, p)) in roles.iter_mut().zip(&places) {
        let far = (p.0 - hero.0).hypot(p.1 - hero.1);
        role.flip(at(DAY) + far / 1500., true);
        role.flip(at(NIGHT) + 0.1 + far / 1500., false);
    }
    let mut c = scene(LAMP, HEART, roles, |c, s, look| {
        let t = s.now;
        let b = t / BEAT;
        let hero = c.places[0];
        night(s, "#ff9a3d", hero, 0.36);
        let eye = move |t: f32| {
            let b = t / BEAT;
            let k = arrive(span(b, LAMP, LAMP + 1.8));
            let near = if look.wide { 1.12 } else { 1.3 };
            let zoom =
                mix(look.size, near, k) * (1. + 0.02 * kick(t)) - 0.02 * (b - LAMP - 1.8).max(0.);
            let closer = leave(span(b, HEART - 1., HEART));
            Camera {
                x: hero.0 - look.hero.0 * (1. - k) / zoom + 30. * k * ((b - LAMP) * 0.7).sin(),
                y: hero.1 - look.hero.1 * (1. - k * 0.6) / zoom,
                zoom: zoom * (1. + 1.4 * closer),
                turn: -13. * k * ((b - LAMP) * PI / 5.).sin(),
                tip: 9. * k * ((b - LAMP) * PI / 4.).cos(),
                roll: 3.5 * k * ((b - LAMP) * PI / 4.).sin(),
                ..Camera::default()
            }
        };
        s.camera = Box::new(eye);
        let from = (0., look.hero.1 * 0.6);
        if b < NIGHT {
            spread(s, t - at(DAY), from, true);
        } else {
            day(s);
            spread(s, t - at(NIGHT) - 0.1, from, false);
            if t - at(NIGHT) > 0.8 {
                s.flood = None;
                night(s, "#4a7dff", hero, 0.);
            }
        }
        let mut poses: Vec<(usize, Box<dyn Fn(f32) -> Pose>)> = Vec::new();
        for (i, p) in c.places.iter().copied().enumerate() {
            let far = (p.0 - hero.0).hypot(p.1 - hero.1);
            poses.push((
                i,
                Box::new(move |t| {
                    // A push goes through the wall with the light.
                    let push = |b: f32| {
                        let since = t - at(b) - far / 1500.;
                        if (0.0..0.4).contains(&since) {
                            (since / 0.4 * PI).sin()
                        } else {
                            0.
                        }
                    };
                    let up = push(DAY) + push(NIGHT + 0.2);
                    Pose::at(p.0, p.1, 1.).deep(-190. * up)
                }),
            ));
        }
        show_all(c, s, poses);
        c.fingers[0].show(s, &c.roles[0], move |_| Pose::at(hero.0, hero.1, 1.));
    });
    c.places = places.iter().map(|p| p.1).collect();
    let (x, y) = LAMP_SWITCH;
    c.fingers.push(Finger {
        role: 0,
        keys: vec![
            (at(NIGHT - 1.4), x + 50., y + 130.),
            (at(NIGHT - 0.1), x, y),
            (at(NIGHT + 0.5), x, y),
            (at(NIGHT + 1.4), x + 50., y + 130.),
        ],
        down: vec![(at(NIGHT), at(NIGHT + 0.3))],
    });
    c
}
const LAMP_SWITCH: (f32, f32) = (307., 191.);

// ---------------------------------------------------------------- Around a heart

fn heart(_: Look) -> Scene {
    let mut roles = vec![Role::new("heart", GlanceSize::Medium)];
    let names = [
        "intervals",
        "rings",
        "breath",
        "workout",
        "water",
        "steps",
        "warmth",
        "sleep",
        "doses",
        "air",
    ];
    roles.extend(names.map(|n| Role::new(n, GlanceSize::Small)));
    scene(HEART, PRINT, roles, |c, s, look| {
        let t = s.now;
        night(s, "#ff3f6b", look.hero, 0.22 + 0.75 * kick(t));
        s.camera = Box::new(|t| {
            let b = t / BEAT - HEART;
            Camera {
                zoom: 1. + 0.05 * kick(t) + 0.02 * b,
                turn: 10. * (b * PI / 4.).sin(),
                tip: 8. * (b * PI / 4.).cos(),
                open: 16.,
                ..Camera::default()
            }
        });
        let (hx, hy) = look.hero;
        let count = c.roles.len() - 1;
        let (rx, ry) = if look.wide {
            (430., 345.)
        } else {
            (398., (look.ry - 265.).min(440.))
        };
        let mut poses: Vec<(usize, Box<dyn Fn(f32) -> Pose>)> = vec![(
            0,
            Box::new(move |t| {
                let size = if look.wide { 1.55 } else { 1.6 };
                Pose::at(hx, hy, size * (1. + 0.05 * kick(t))).deep(-120.)
            }),
        )];
        for i in 1..=count {
            poses.push((
                i,
                Box::new(move |t| {
                    let b = t / BEAT - HEART;
                    // A step with every beat, and a breath out.
                    let step = b.floor() + spring((b - b.floor()) * BEAT, 1.7, 0.7);
                    let a = (i as f32 + step * 0.5) / count as f32 * TAU;
                    let come = spring(t - at(HEART) - i as f32 * 0.02 + 0.3, 2., 0.7);
                    let out = (1. + 0.055 * kick(t)) * mix(1.9, 1., come);
                    let deep = 260. - 200. * a.sin();
                    Pose::at(hx + rx * a.cos() * out, hy + ry * a.sin() * out, 1.5)
                        .deep(deep)
                        .leaning(0., 24. * a.cos(), 0.)
                }),
            ));
        }
        show_all(c, s, poses);
    })
}

// ---------------------------------------------------------------- A vase, and all that fills up

fn making(_: Look) -> Scene {
    let mut roles = vec![Role::new("print-last", GlanceSize::Large)];
    let names = [
        "timers",
        "car",
        "water",
        "countdown",
        "washer",
        "ticker",
        "vacuum",
        "batteries",
        "steps",
        "score",
        "budget",
        "plants",
    ];
    roles.extend(names.map(|n| Role::new(n, GlanceSize::Medium)));
    scene(PRINT, WALL, roles, |c, s, look| {
        let t = s.now;
        let k = span(t / BEAT, PRINT, WALL);
        night(s, "#ff7a2e", look.hero, 0.3 + 0.5 * k * k + 0.2 * kick(t));
        let (hx, hy) = look.hero;
        s.camera = Box::new(move |t| {
            let k = span(t / BEAT, PRINT, WALL);
            let near = 0.42 * k.powi(3);
            Camera {
                x: hx * near,
                y: hy * near,
                zoom: 1. + near + 0.02 * kick(t),
                turn: mix(16., -12., glide(k)),
                tip: mix(-6., 6., k),
                roll: mix(-3., 3., k),
                open: 14.,
                ..Camera::default()
            }
        });
        let gone = |t: f32| {
            let x = t - at(PRINT);
            260. * x + 130. * x * x
        };
        let mut poses: Vec<(usize, Box<dyn Fn(f32) -> Pose>)> = vec![(
            0,
            Box::new(move |t| Pose::at(hx, hy, look.size * (1. + 0.015 * kick(t))).deep(-160.)),
        )];
        for i in 1..c.roles.len() {
            let n = i - 1;
            let left = n % 2 == 0;
            poses.push((
                i,
                Box::new(move |t| {
                    let apart = 400.;
                    let high = 6. * apart;
                    let way = if left { -gone(t) } else { gone(t) };
                    let y = ((n / 2) as f32 * apart + way).rem_euclid(high) - high * 0.5;
                    let side = if left { -1. } else { 1. };
                    Pose::at(
                        hx + side * if look.wide { 640. } else { 400. },
                        hy + y,
                        1.95,
                    )
                    .deep(230.)
                    .leaning(0., 22. * side, 0.)
                }),
            ));
        }
        show_all(c, s, poses);
    })
}

// ---------------------------------------------------------------- Everybody

fn wall(look: Look) -> Scene {
    let places = board(&look);
    let mut roles = wall_roles("print-done", &places);
    let hero = places[0].1;
    roles[1] = Role::new("drums-wall", GlanceSize::Large);
    for (role, (_, p)) in roles.iter_mut().zip(&places) {
        let far = (p.0 - hero.0).hypot(p.1 - hero.1);
        role.flip(at(WAVES[0]) + far / 1600., true);
        role.flip(at(WAVES[1]) + far / 1600., false);
        // On the last hit everybody turns once more, from the drum on.
        let far = (p.0 - places[1].1.0).hypot(p.1 - places[1].1.1);
        role.flip(at(LAST) + far / 2600., false);
    }
    let mut c = scene(WALL, LONG + 1., roles, |c, s, look| {
        let t = s.now;
        let b = t / BEAT;
        let hero = c.places[0];
        let drum = c.places[1];
        let (from, light) = if b < WAVES[1] {
            (WAVES[0], true)
        } else {
            (WAVES[1], false)
        };
        if light {
            night(s, "#ff7a2e", hero, 0.42);
        } else {
            day(s);
        }
        spread(s, t - at(from), (0., 0.), light);
        if !light && t - at(from) > 0.8 {
            s.flood = None;
            let k = glide(span(b, LAST, LONG));
            night(s, "#5b6cff", hero, (0.3 + 0.25 * kick(t)) * (1. - k));
            s.lights.push(Light {
                x: drum.0,
                y: drum.1,
                color: glow("#ff5d8f"),
                power: k,
                reach: 700.,
            });
        }
        let fit = {
            let (w, h) = if look.wide {
                (12., 6.)
            } else if look.ry > 700. {
                (6., 11.)
            } else {
                (7., 9.)
            };
            (2. * look.rx / (w * 180. + 16.)).min(2. * look.ry / (h * 190. + 16.))
        };
        let (hx, hy) = look.hero;
        s.camera = Box::new(move |t| {
            let b = t / BEAT;
            let k = spring(t - at(WALL), 0.62, 0.86);
            let mut all = Camera {
                x: 0.,
                y: 0.,
                zoom: fit * (1. + 0.05 * (b - WALL) / 12.),
                turn: 11. * ((b - WALL) * PI / 6.).sin(),
                tip: 7. * ((b - WALL) * PI / 5.).cos(),
                roll: -3. * ((b - WALL) * PI / 8.).sin(),
                ..Camera::default()
            };
            // Beside or below the name.
            let aside = glide(span(b, END - 0.6, END + 1.));
            all.x -= aside * if look.wide { 330. } else { 0. };
            all.y -= aside * if look.wide { 0. } else { 130. };
            let zoom = look.size * 1.42 * 1.06;
            let near = Camera {
                x: hero.0 - hx * 0.58 / zoom,
                y: hero.1 - hy * 0.58 / zoom,
                zoom,
                turn: -12.,
                tip: 6.,
                roll: 3.,
                ..Camera::default()
            };
            let mut eye = between(near, all, k);
            eye = between(
                eye,
                home(&look, drum),
                glide(span(b, LAST - 0.6, LONG - 0.05)),
            );
            eye.zoom *= 1. + 0.02 * kick(t);
            eye
        });
        c.lit = (0..c.roles.len())
            .map(|i| if i == 1 { 0.12 } else { 0.5 })
            .collect();
        let mut poses: Vec<(usize, Box<dyn Fn(f32) -> Pose>)> = Vec::new();
        for (i, p) in c.places.iter().copied().enumerate() {
            let (dx, dy) = (p.0 - hero.0, p.1 - hero.1);
            let far = dx.hypot(dy);
            poses.push((
                i,
                Box::new(move |t| {
                    let k = if i == 0 {
                        1.
                    } else {
                        spring(t - at(WALL) - far / 6500., 1.25, 0.66)
                    };
                    let up = pulse(t - far / 2000., 0.12) * unit(t - at(WALL) - 0.8);
                    let fly = (k.min(1.) * PI).sin();
                    let from = (p.0 - drum.0).hypot(p.1 - drum.1);
                    let since = (t - at(LAST) - from / 2600.) / FLIP;
                    let turn = (unit(since) * PI).sin();
                    Pose::at(hero.0 + dx * k, hero.1 + dy * k, 1.)
                        .deep(-60. * up - 420. * fly - 260. * turn)
                        .leaning(-dy * 0.06 * fly, dx * 0.06 * fly, dx * 0.03 * fly)
                }),
            ));
        }
        show_all(c, s, poses);
        c.fingers[0].show(s, &c.roles[1], move |_| Pose::at(drum.0, drum.1, 1.));
    });
    // For the next round a finger is already on its way to the first pad.
    c.fingers.push(Finger {
        role: 1,
        keys: vec![
            (at(LONG - 1.2), 190., 330.),
            (at(LONG), 50., PAD_ROWS[0]),
            (at(LONG + 1.), 50., PAD_ROWS[0]),
        ],
        down: Vec::new(),
    });
    c.places = places.iter().map(|p| p.1).collect();
    c
}
