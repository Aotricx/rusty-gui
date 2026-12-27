//! Five short films, drawn here, so that the examples need no files: a boat at dusk, a train over
//! a bridge, balloons in the morning, northern lights over a cabin, and a town at night.
use rusty_gui::{color::Oklch, prelude::*, scene::ImageData};
use std::{cell::RefCell, collections::HashMap, sync::Arc};

/// How large a picture is: 16 by 9.
pub const WIDE: f32 = 480.;
const HIGH: f32 = 270.;

/// Lightness, strength and hue.
fn ink(l: f32, c: f32, h: f32) -> Color {
    Color::from_oklch(Oklch::new(l, c, h))
}
fn at(x: f32, y: f32) -> Point {
    Point::new(x, y)
}
/// A number from 0 to 1 that looks like chance and is the same each time.
fn chance(n: usize) -> f32 {
    let v = (n as u32).wrapping_mul(2_654_435_761) ^ 0x9e37_79b9;
    let v = (v ^ (v >> 15)).wrapping_mul(0x85eb_ca6b);
    ((v ^ (v >> 13)) % 10_000) as f32 / 10_000.
}
fn sky(c: &mut Canvas<'_>, marks: &[(f32, Color)]) {
    for y in 0..HIGH as i32 {
        let k = y as f32 / HIGH;
        let i = marks.iter().rposition(|m| m.0 <= k).unwrap_or(0);
        let (a, b) = (marks[i], marks[(i + 1).min(marks.len() - 1)]);
        let k = (k - a.0) / (b.0 - a.0).max(1e-3);
        // Down to the end, so that no line shows between two rows at any scale.
        let y = y as f32;
        c.fill_rect(
            Rect::new(0., y, WIDE, HIGH - y),
            a.1.mix(b.1, k.clamp(0., 1.)),
        );
    }
}
/// A light that gets weaker outwards.
fn glow(c: &mut Canvas<'_>, o: Point, far: f32, color: Color, strong: f32) {
    for i in 0..14 {
        let k = 1. - i as f32 / 14.;
        c.fill_circle(o, far * k * k, color.with_alpha(strong / 9.));
    }
}
fn hills(c: &mut Canvas<'_>, base: f32, high: f32, seed: f32, color: Color) {
    let mut line = vec![at(-4., HIGH)];
    for i in 0..=122 {
        let x = i as f32 * 4. - 4.;
        let y = ((x + seed * 90.) * 0.012).sin() * high
            + ((x + seed * 50.) * 0.031).sin() * high * 0.34
            + ((x + seed * 20.) * 0.071).sin() * high * 0.12;
        line.push(at(x, base - y));
    }
    line.push(at(WIDE + 4., HIGH));
    c.fill_polygon(&line, color);
}
fn peaks(c: &mut Canvas<'_>, base: f32, high: f32, seed: usize, (color, snow): (Color, Color)) {
    let mut x = -60.;
    for i in 0..9 {
        let h = high * (0.55 + 0.45 * chance(seed + i));
        let w = h * 1.35;
        let top = at(x + w, base - h);
        c.fill_polygon(&[at(x, base + 2.), top, at(x + w * 2., base + 2.)], color);
        let k = 0.3;
        let left = at(top.x - w * k, top.y + h * k);
        let right = at(top.x + w * k, top.y + h * k);
        let zag = [
            top,
            right,
            at(top.x + w * k * 0.35, right.y - h * 0.06),
            at(top.x + w * k * 0.05, right.y + h * 0.05),
            at(top.x - w * k * 0.4, left.y - h * 0.05),
            left,
        ];
        c.fill_polygon(&zag, snow);
        x += w * 0.95;
    }
}
fn pine(c: &mut Canvas<'_>, x: f32, floor: f32, high: f32, color: Color) {
    for i in 0..4 {
        let k = i as f32 / 4.;
        let w = high * (0.13 + 0.17 * k);
        let (a, b) = (
            floor - high * (1. - k * 0.75),
            floor - high * (0.62 - k * 0.62),
        );
        c.fill_polygon(&[at(x, a), at(x + w, b), at(x - w, b)], color);
    }
}

fn boat(c: &mut Canvas<'_>, t: f32) {
    let sea = 172.;
    sky(
        c,
        &[
            (0., ink(0.42, 0.1, 282.)),
            (0.35, ink(0.64, 0.14, 330.)),
            (0.55, ink(0.79, 0.14, 48.)),
            (0.66, ink(0.9, 0.11, 78.)),
        ],
    );
    let sun = at(300., 126. + t * 5.);
    glow(c, sun, 130., ink(0.93, 0.1, 80.), 0.7);
    c.fill_circle(sun, 23., ink(0.97, 0.08, 88.));
    for i in 0..7 {
        let y = 36. + i as f32 * 14.;
        let x = (chance(i + 3) * 520. + t * (3. + i as f32)) % 560. - 60.;
        let long = 60. + chance(i + 40) * 90.;
        let r = Rect::new(x, y, long, 4. + chance(i) * 5.);
        c.fill_rounded_rect(
            r,
            CornerRadii::all(4.),
            ink(0.8, 0.12, 30.).with_alpha(0.35),
        );
    }
    hills(c, sea, 13., 2.4, ink(0.5, 0.09, 310.));
    for y in sea as i32..HIGH as i32 {
        let k = (y as f32 - sea) / (HIGH - sea);
        let color = ink(0.8, 0.12, 50.).mix(ink(0.32, 0.08, 280.), k.powf(0.6));
        c.fill_rect(Rect::new(0., y as f32, WIDE, 1.), color);
    }
    // The way of the sun on the water.
    for i in 0..46 {
        let k = i as f32 / 46.;
        let y = sea + 2. + k * (HIGH - sea);
        let sway = (i as f32 * 1.9 + t * 2.4).sin() * (4. + k * 16.);
        let w = 26. + k * 34. * chance(i + 9);
        let r = Rect::new(sun.x + sway - w * 0.5, y, w, 1.4 + k * 1.2);
        c.fill_rounded_rect(
            r,
            CornerRadii::all(1.),
            ink(0.95, 0.1, 84.).with_alpha(0.75 - k * 0.45),
        );
    }
    let x = 96. + t * 13.;
    let y = sea + 26. + (t * 1.7).sin() * 1.6;
    let lean = (t * 1.3).sin() * 2.;
    let dark = ink(0.24, 0.05, 290.);
    for i in 0..8 {
        let k = i as f32;
        let r = Rect::new(
            x - 26. + (k + t * 2.).sin() * 4.,
            y + 13. + k * 4.,
            56. - k * 5.,
            2.,
        );
        c.fill_rect(r, dark.with_alpha(0.34 - k * 0.04));
    }
    let hull = [
        at(x - 32., y),
        at(x + 36., y),
        at(x + 23., y + 12.),
        at(x - 24., y + 12.),
    ];
    c.fill_polygon(&hull, dark);
    c.fill_rect(Rect::new(x - 30., y + 1.5, 62., 1.6), ink(0.86, 0.1, 60.));
    let top = at(x + lean + 2., y - 74.);
    c.draw_line(at(x + 2., y), top, 2., dark);
    let main = [
        at(x + 5., y - 5.),
        at(top.x + 1., top.y + 3.),
        at(x + 35. + lean * 0.5, y - 9.),
    ];
    c.fill_polygon(&main, ink(0.96, 0.03, 70.));
    let fore = [
        at(x - 1., y - 6.),
        at(top.x - 1., top.y + 9.),
        at(x - 29. + lean * 0.4, y - 5.),
    ];
    c.fill_polygon(&fore, ink(0.76, 0.15, 36.));
    for i in 0..4 {
        let x = 200. + i as f32 * 19. + t * 8.;
        let y = 62. + chance(i) * 22.;
        let flap = (t * 7. + i as f32).sin() * 3.;
        let wing = [at(x - 6., y - flap), at(x, y), at(x + 6., y - flap)];
        c.draw_line(wing[0], wing[1], 1.3, dark);
        c.draw_line(wing[1], wing[2], 1.3, dark);
    }
}
fn train(c: &mut Canvas<'_>, t: f32) {
    sky(
        c,
        &[
            (0., ink(0.7, 0.09, 236.)),
            (0.45, ink(0.87, 0.05, 215.)),
            (0.7, ink(0.95, 0.04, 96.)),
        ],
    );
    let mist = ink(0.93, 0.02, 215.);
    peaks(
        c,
        170.,
        112.,
        4,
        (ink(0.72, 0.05, 250.), ink(0.97, 0.01, 230.)),
    );
    c.fill_rect(Rect::new(0., 138., WIDE, 34.), mist.with_alpha(0.35));
    peaks(
        c,
        186.,
        74.,
        21,
        (ink(0.58, 0.06, 236.), ink(0.92, 0.02, 230.)),
    );
    hills(c, 176., 14., 1.2 + t * 0.012, ink(0.6, 0.09, 158.));
    for i in 0..26 {
        let x = i as f32 * 20. - 6. - t * 1.5;
        pine(
            c,
            x,
            192. + chance(i) * 8.,
            20. + chance(i + 7) * 13.,
            ink(0.46, 0.08, 164.),
        );
    }
    let stone = ink(0.83, 0.03, 78.);
    let (road, low) = (150., 238.);
    c.fill_rect(Rect::new(0., road, WIDE, low - road + 32.), stone);
    let valley = ink(0.52, 0.1, 152.);
    for i in 0..8 {
        let x = i as f32 * 64. - 18.;
        let r = Rect::new(x + 9., road + 18., 46., HIGH);
        let mut round = CornerRadii::ZERO;
        (round.top_left, round.top_right) = (23., 23.);
        c.fill_rounded_rect(r, round, valley);
        let far = Rect::new(x + 9., road + 18., 46., 34.);
        c.fill_rounded_rect(far, round, ink(0.66, 0.07, 180.));
        c.draw_line(
            at(x + 55., road + 44.),
            at(x + 55., HIGH),
            2.,
            ink(0.72, 0.04, 70.),
        );
    }
    c.fill_rect(Rect::new(0., road - 5., WIDE, 7.), ink(0.72, 0.04, 70.));
    c.fill_rect(Rect::new(0., road + 2., WIDE, 2.), ink(0.6, 0.04, 66.));
    let head = -30. + t * 62.;
    let red = ink(0.56, 0.19, 27.);
    for i in 0..5 {
        let x = head - 104. * i as f32;
        let r = Rect::new(x - 100., road - 34., 100., 26.);
        let mut round = CornerRadii::all(4.);
        if i == 0 {
            (round.top_right, round.bottom_right) = (16., 6.);
        }
        c.fill_rounded_rect(r, round, red);
        c.fill_rect(
            Rect::new(r.x + 2., r.y + 17., 96., 3.),
            ink(0.95, 0.03, 84.),
        );
        for k in 0..5 {
            let pane = Rect::new(r.x + 9. + k as f32 * 17., r.y + 6., 12., 8.);
            c.fill_rounded_rect(pane, CornerRadii::all(2.), ink(0.3, 0.04, 246.));
            let shine = Rect::new(pane.x + 1., pane.y + 1., 5., 3.);
            c.fill_rect(shine, ink(0.86, 0.06, 220.).with_alpha(0.7));
        }
        for x in [r.x + 18., r.x + 30., r.x + 72., r.x + 84.] {
            c.fill_circle(at(x, road - 7.), 4., ink(0.24, 0.02, 260.));
        }
    }
    let steam = ink(0.99, 0.01, 90.);
    for i in 0..9 {
        let k = i as f32;
        let o = at(
            head - 30. - k * 17.,
            road - 46. - k * 4. - (t * 3. + k).sin() * 2.,
        );
        c.fill_circle(o, (6. + k * 2.2).min(3. + (9. - k) * 5.), steam);
    }
}
fn balloons(c: &mut Canvas<'_>, t: f32) {
    sky(
        c,
        &[
            (0., ink(0.72, 0.1, 228.)),
            (0.6, ink(0.93, 0.05, 196.)),
            (0.8, ink(0.97, 0.05, 92.)),
        ],
    );
    glow(c, at(86., 184.), 120., ink(0.98, 0.08, 92.), 0.6);
    hills(c, 206., 17., 0.7, ink(0.74, 0.07, 200.));
    hills(c, 222., 14., 3.1, ink(0.66, 0.1, 160.));
    hills(c, 244., 11., 5.2, ink(0.56, 0.12, 146.));
    for i in 0..9 {
        let x = 20. + i as f32 * 56.;
        let y = 246. + chance(i + 2) * 12.;
        c.fill_circle(at(x, y), 7. + chance(i) * 5., ink(0.46, 0.1, 150.));
    }
    let all = [
        (
            330.,
            128.,
            1.,
            [ink(0.64, 0.2, 28.), ink(0.95, 0.05, 92.)],
            7.,
        ),
        (
            168.,
            92.,
            0.62,
            [ink(0.8, 0.15, 84.), ink(0.62, 0.17, 300.)],
            5.,
        ),
        (
            420.,
            66.,
            0.42,
            [ink(0.6, 0.13, 236.), ink(0.93, 0.04, 100.)],
            4.,
        ),
    ];
    for (n, (x, y, k, [a, b], up)) in all.into_iter().enumerate() {
        let x = x - t * 3.4 * k + (t * 0.9 + n as f32).sin() * 3.;
        let y = y - t * up;
        let r = 46. * k;
        // Its gores are thin ellipses beside each other.
        let shape = |w: f32| -> Vec<Point> {
            let mut line = Vec::new();
            for i in 0..=30 {
                let v = i as f32 / 30.;
                let round = if v < 0.62 {
                    (v / 0.62 * std::f32::consts::FRAC_PI_2).sin()
                } else {
                    1. - ((v - 0.62) / 0.38).powf(1.5) * 0.76
                };
                line.push(at(x + round * w, y - r + v * r * 2.45));
            }
            line
        };
        for i in 0..8 {
            let turn = |i: f32| -(i / 8. * std::f32::consts::PI).cos() * r;
            let (left, right) = (shape(turn(i as f32)), shape(turn(i as f32 + 1.)));
            let area: Vec<_> = left.into_iter().chain(right.into_iter().rev()).collect();
            let color = if i % 2 == 0 { a } else { b };
            let dark = 0.24 * (i as f32 / 7.);
            c.fill_polygon(&area, color.mix(ink(0.3, 0.06, 280.), dark));
        }
        let floor = y + r * 1.45;
        let line = ink(0.4, 0.05, 60.);
        for d in [-0.2, 0.2] {
            c.draw_line(
                at(x + d * r, floor),
                at(x + d * r * 0.8, floor + 15. * k),
                1.,
                line,
            );
        }
        let basket = Rect::new(x - 7. * k, floor + 15. * k, 14. * k, 10. * k);
        c.fill_rounded_rect(basket, CornerRadii::all(2. * k), ink(0.52, 0.09, 58.));
        let fire = 0.5 + 0.5 * (t * 5. + n as f32 * 2.).sin();
        c.fill_circle(at(x, floor + 5. * k), 3.4 * k * fire, ink(0.9, 0.15, 80.));
    }
}
fn lights(c: &mut Canvas<'_>, t: f32) {
    sky(
        c,
        &[
            (0., ink(0.17, 0.05, 280.)),
            (0.5, ink(0.27, 0.07, 256.)),
            (0.78, ink(0.4, 0.08, 220.)),
        ],
    );
    for i in 0..110 {
        let o = at(chance(i) * WIDE, chance(i + 500) * 170.);
        let blink = 0.45 + 0.5 * (t * 2. + i as f32).sin().abs();
        c.fill_circle(
            o,
            0.5 + chance(i + 90) * 0.9,
            Color::WHITE.with_alpha(blink),
        );
    }
    for (n, (hue, base, tall)) in [(164., 126., 74.), (150., 104., 60.), (310., 92., 44.)]
        .into_iter()
        .enumerate()
    {
        let n = n as f32;
        for i in 0..160 {
            let x = i as f32 * 3.;
            let wave =
                (x * 0.013 + t * 0.5 + n * 1.7).sin() * 24. + (x * 0.034 - t * 0.7 + n).sin() * 9.;
            let y = base + wave;
            let k = 0.45 + 0.55 * (x * 0.05 + t * 0.9 + n * 2.).sin().abs();
            for j in 0..12 {
                let up = j as f32 / 12.;
                let a = 0.13 * k * (1. - up) * (1. - up);
                let r = Rect::new(x, y - tall * (up + 1. / 12.) * k, 3., tall * k / 12. + 0.6);
                c.fill_rect(r, ink(0.86, 0.2, hue).with_alpha(a * 2.2));
            }
        }
    }
    peaks(
        c,
        208.,
        60.,
        33,
        (ink(0.33, 0.05, 250.), ink(0.62, 0.06, 200.)),
    );
    hills(c, 216., 7., 1.9, ink(0.7, 0.05, 220.));
    hills(c, 236., 6., 4.4, ink(0.84, 0.03, 222.));
    for i in 0..13 {
        let x = [
            8., 30., 52., 74., 98., 372., 392., 414., 436., 456., 474., 122., 350.,
        ][i];
        pine(
            c,
            x,
            236. + chance(i) * 12.,
            46. + chance(i + 3) * 30.,
            ink(0.2, 0.04, 210.),
        );
    }
    let (x, y) = (232., 236.);
    glow(c, at(x + 22., y - 10.), 64., ink(0.85, 0.13, 76.), 0.5);
    c.fill_rect(Rect::new(x - 22., y - 24., 74., 28.), ink(0.3, 0.05, 50.));
    for i in 0..4 {
        let y = y - 18. + i as f32 * 6.;
        c.draw_line(at(x - 22., y), at(x + 52., y), 1., ink(0.22, 0.04, 50.));
    }
    let roof = [
        at(x - 32., y - 22.),
        at(x + 15., y - 52.),
        at(x + 62., y - 22.),
    ];
    c.fill_polygon(&roof, ink(0.9, 0.02, 220.));
    for x in [x - 12., x + 26.] {
        c.fill_rect(Rect::new(x, y - 17., 15., 12.), ink(0.88, 0.15, 80.));
        c.fill_rect(Rect::new(x + 7., y - 17., 1.4, 12.), ink(0.3, 0.05, 50.));
    }
    for i in 0..6 {
        let k = (t * 0.22 + i as f32 / 6.) % 1.;
        let o = at(x + 40. + (k * 7. + t * 0.3).sin() * 7., y - 52. - k * 52.);
        c.fill_circle(
            o,
            3. + k * 8.,
            ink(0.8, 0.02, 230.).with_alpha(0.3 * (1. - k)),
        );
    }
}
fn town(c: &mut Canvas<'_>, t: f32) {
    sky(
        c,
        &[
            (0., ink(0.2, 0.08, 290.)),
            (0.45, ink(0.36, 0.13, 318.)),
            (0.68, ink(0.62, 0.16, 16.)),
        ],
    );
    let floor = 196.;
    glow(c, at(118., 62.), 60., ink(0.95, 0.04, 90.), 0.5);
    c.fill_circle(at(118., 62.), 15., ink(0.97, 0.03, 92.));
    let mut n = 0;
    for (depth, color) in [
        ink(0.42, 0.11, 326.),
        ink(0.27, 0.08, 300.),
        ink(0.17, 0.05, 284.),
    ]
    .into_iter()
    .enumerate()
    {
        let d = depth as f32;
        let mut x = -12. - d * 9. - t * d * 1.6;
        while x < WIDE {
            let w = 26. + chance(n + 60) * 22. + d * 4.;
            let h = 128. - d * 26. + chance(n) * (44. - d * 4.) - (x - 260.).abs() * 0.12;
            let r = Rect::new(x, floor - h, w, h);
            c.fill_rect(r, color);
            if n % 3 == 0 {
                c.fill_rect(Rect::new(x + w * 0.45, r.y - 14., 2., 14.), color);
                if (t * 1.2 + n as f32).sin() > 0. {
                    c.fill_circle(at(x + w * 0.45 + 1., r.y - 15.), 1.8, ink(0.66, 0.22, 26.));
                }
            }
            if depth > 0 {
                let (cols, rows) = ((w / 7.) as usize, (h / 9.) as usize);
                for i in 0..cols * rows {
                    let on = chance(n * 131 + i) + (t * 0.05 + chance(i + n) * 6.).sin() * 0.12;
                    if on > 0.56 {
                        let o = at(
                            x + 4. + (i % cols) as f32 * 7.,
                            r.y + 6. + (i / cols) as f32 * 9.,
                        );
                        let hue = [82., 70., 210.][n % 3];
                        let pane = Rect::new(o.x, o.y, 3.2, 4.4);
                        c.fill_rect(pane, ink(0.87, 0.12, hue).with_alpha(0.55 + d * 0.2));
                    }
                }
            }
            x += w + 2.;
            n += 1;
        }
    }
    for y in floor as i32..HIGH as i32 {
        let k = (y as f32 - floor) / (HIGH - floor);
        let color = ink(0.36, 0.11, 330.).mix(ink(0.13, 0.05, 288.), k.powf(0.6));
        c.fill_rect(Rect::new(0., y as f32, WIDE, 1.), color);
    }
    for i in 0..150 {
        let o = at(chance(i + 11) * WIDE, floor + 3. + chance(i + 77) * 68.);
        let w = 5. + chance(i + 5) * 20.;
        let x = o.x + (t * 1.6 + i as f32).sin() * 4.;
        let color = ink(0.86, 0.13, [82., 30., 330., 210.][i % 4]);
        let a = 0.1 + 0.34 * chance(i + 300);
        c.fill_rounded_rect(
            Rect::new(x, o.y, w, 1.6),
            CornerRadii::all(1.),
            color.with_alpha(a),
        );
    }
}
const FILMS: [fn(&mut Canvas<'_>, f32); 5] = [boat, train, balloons, lights, town];
/// How long each film is, in seconds.
pub const LONG: f32 = 12.;
/// How many pictures a second has. Film looks right with half of what a screen shows.
const RATE: f32 = 12.;

/// A picture of a film at a second, as wide as asked for. The last ones are kept.
pub fn picture(film: usize, second: f32, scale: f32) -> Arc<ImageData> {
    type Kept = HashMap<(usize, u32, u32), Arc<ImageData>>;
    thread_local!(static KEPT: RefCell<Kept> = RefCell::default());
    let step = (second.clamp(0., LONG) * RATE).round() as u32;
    let key = (film % FILMS.len(), step, (scale * 100.) as u32);
    if let Some(one) = KEPT.with_borrow(|k| k.get(&key).cloned()) {
        return one;
    }
    let mut pix = Pixmap::new(WIDE as u32, HIGH as u32, scale);
    let mut c = pix.canvas();
    FILMS[key.0](&mut c, step as f32 / RATE);
    let empty = || ImageData::from_solid(1, 1, Color::BLACK);
    let one = ImageData::new(pix.width, pix.height, pix.data).unwrap_or_else(empty);
    let one = Arc::new(one);
    KEPT.with_borrow_mut(|k| {
        // Enough for the timeline and to go a little back and forth, also in a browser on a phone.
        if k.values().map(|one| one.rgba().len()).sum::<usize>() > 40 << 20 {
            k.clear();
        }
        k.insert(key, one.clone());
    });
    one
}
/// Small pictures of a film for its clip on a timeline.
pub fn strip(film: usize) -> Vec<Arc<ImageData>> {
    let at = |i: usize| picture(film, i as f32 * LONG / 8., 0.35);
    (0..8).map(at).collect()
}
/// How loud a tune is, from what it would sound like.
pub fn loud(seed: usize, seconds: f32) -> Vec<f32> {
    let count = (seconds * 24.) as usize;
    let one = |i: usize| {
        let s = i as f32 / 24.;
        let beat = 1. - (s * 2.).fract();
        let part = 0.55 + 0.45 * (s * 0.35 + seed as f32).sin();
        let v = beat.powi(3) * 0.6 + chance(i + seed * 997) * 0.4;
        (v * part * (s * 1.5).min(1.) * ((seconds - s) * 1.2).min(1.)).clamp(0.03, 1.)
    };
    (0..count).map(one).collect()
}
