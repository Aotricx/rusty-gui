//! Pictures of places and things, drawn here, so that the examples need no files.
use rusty_gui::{color::Oklch, prelude::*, scene::ImageData};
use std::{collections::HashMap, sync::Arc};

/// Lightness, strength and hue.
fn ink(l: f32, c: f32, h: f32) -> Color {
    Color::from_oklch(Oklch::new(l, c, h))
}
fn at(x: f32, y: f32) -> Point {
    Point::new(x, y)
}
/// A picture of 480 by 360, with a sky or a wall from one color to another.
fn sheet(from: Color, to: Color, draw: impl FnOnce(&mut Canvas<'_>)) -> Arc<ImageData> {
    let mut pix = Pixmap::new(480, 360, 1.5);
    let mut c = pix.canvas();
    for y in 0..360 {
        let k = y as f32;
        c.fill_rect(Rect::new(0., k, 480., 2.), from.mix(to, k / 359.));
    }
    draw(&mut c);
    let empty = || ImageData::from_solid(1, 1, from);
    Arc::new(ImageData::new(pix.width, pix.height, pix.data).unwrap_or_else(empty))
}
fn hill(c: &mut Canvas<'_>, base: f32, high: f32, seed: f32, color: Color) {
    let mut line = vec![at(0., 360.)];
    for i in 0..=120 {
        let x = i as f32 * 4.;
        let y = (x * 0.011 + seed).sin() * high + (x * 0.027 + seed * 2.3).sin() * high * 0.35;
        line.push(at(x, base - y));
    }
    line.push(at(480., 360.));
    c.fill_polygon(&line, color);
}
fn window(c: &mut Canvas<'_>, r: Rect, glass: Color, frame: Color) {
    c.fill_rounded_rect(r.inflate(2.), CornerRadii::all(2.), frame);
    c.fill_rect(r, glass);
    let o = r.center();
    c.fill_rect(Rect::new(o.x - 0.8, r.y, 1.6, r.height), frame);
    c.fill_rect(Rect::new(r.x, o.y - 0.8, r.width, 1.6), frame);
}
fn water(c: &mut Canvas<'_>, from: f32, deep: Color, light: Color) {
    for y in from as i32..360 {
        let k = (y as f32 - from) / (360. - from);
        c.fill_rect(Rect::new(0., y as f32, 480., 2.), light.mix(deep, k));
    }
    for i in 0..150 {
        let x = ((i * 197 + i * i * 13) % 480) as f32;
        let y = from + 4. + ((i * 41 + i * i * 7) % (356 - from as i32)) as f32;
        let long = 6. + (i * 17 % 30) as f32;
        let a = 0.12 + 0.2 * ((i % 5) as f32 / 5.);
        c.draw_line(at(x, y), at(x + long, y), 1.2, light.with_alpha(a));
    }
}
/// Houses with gables beside each other on a quay, and their colors in the water.
fn pier() -> Arc<ImageData> {
    let sky = [ink(0.72, 0.09, 262.), ink(0.9, 0.08, 62.)];
    sheet(sky[0], sky[1], |c| {
        c.fill_circle(at(388., 118.), 26., ink(0.96, 0.08, 88.));
        hill(c, 214., 16., 0.4, ink(0.62, 0.05, 274.));
        let sea = [ink(0.38, 0.07, 256.), ink(0.76, 0.08, 58.)];
        water(c, 236., sea[0], sea[1]);
        let (white, warm) = (ink(0.97, 0.01, 90.), ink(0.9, 0.12, 84.));
        let houses = [
            (28., 74., 118., ink(0.62, 0.13, 32.)),
            (106., 62., 142., ink(0.8, 0.1, 84.)),
            (172., 82., 108., ink(0.56, 0.08, 238.)),
            (258., 66., 134., ink(0.72, 0.09, 150.)),
            (328., 78., 112., ink(0.66, 0.12, 48.)),
        ];
        for (i, (x, w, h, wall)) in houses.into_iter().enumerate() {
            let (top, floor) = (236. - h, 236.);
            // The house once more, upside down in the water.
            for k in 0..26 {
                let y = floor + 4. + k as f32 * 3.4;
                let sway = (k as f32 * 1.7 + i as f32).sin() * 3.;
                let a = 0.5 * (1. - k as f32 / 26.);
                c.fill_rect(Rect::new(x + sway + 2., y, w - 4., 2.4), wall.with_alpha(a));
            }
            c.fill_rect(Rect::new(x, top, w, h), wall);
            c.fill_rect(
                Rect::new(x + w * 0.7, top, w * 0.3, h),
                wall.mix(ink(0.2, 0.03, 260.), 0.14),
            );
            let roof = ink(0.36, 0.04, 28. + i as f32 * 30.);
            let peak = at(x + w * 0.5, top - 34.);
            c.fill_polygon(&[at(x - 5., top), peak, at(x + w + 5., top)], roof);
            let rows = (h / 38.) as i32;
            for row in 0..rows {
                for column in 0..3 {
                    let gap = w / 3.;
                    let r = Rect::new(
                        x + gap * column as f32 + gap * 0.24,
                        top + 12. + row as f32 * 36.,
                        gap * 0.52,
                        20.,
                    );
                    let lit = (row * 2 + column + i as i32) % 3 == 0;
                    let glass = if lit { warm } else { ink(0.42, 0.04, 250.) };
                    window(c, r, glass, white);
                }
            }
            window(c, Rect::new(peak.x - 5., top - 16., 10., 10.), warm, white);
        }
        c.fill_rect(Rect::new(0., 233., 480., 7.), ink(0.45, 0.02, 60.));
        for i in 0..13 {
            let x = 10. + i as f32 * 39.;
            c.fill_rect(Rect::new(x, 238., 5., 20.), ink(0.3, 0.03, 50.));
        }
        // A small boat at the quay.
        let hull = ink(0.95, 0.02, 80.);
        c.fill_polygon(
            &[
                at(196., 276.),
                at(302., 276.),
                at(286., 298.),
                at(210., 298.),
            ],
            hull,
        );
        c.fill_polygon(
            &[
                at(200., 288.),
                at(296., 288.),
                at(286., 298.),
                at(210., 298.),
            ],
            ink(0.52, 0.15, 28.),
        );
        c.draw_line(at(246., 276.), at(246., 206.), 2.4, ink(0.4, 0.04, 60.));
        c.fill_polygon(&[at(250., 210.), at(250., 268.), at(288., 268.)], white);
    })
}
/// A windmill above fields.
fn mill() -> Arc<ImageData> {
    sheet(ink(0.78, 0.1, 238.), ink(0.95, 0.04, 200.), |c| {
        for (x, y, k) in [(90., 70., 1.), (330., 48., 0.7), (410., 104., 0.9)] {
            for (dx, dy, r) in [
                (0., 0., 20.),
                (24., -8., 26.),
                (52., 0., 19.),
                (26., 6., 24.),
            ] {
                let cloud = Color::WHITE.with_alpha(0.85);
                c.fill_circle(at(x + dx * k, y + dy * k), r * k, cloud);
            }
        }
        hill(c, 250., 20., 2.2, ink(0.74, 0.09, 140.));
        hill(c, 284., 18., 0.2, ink(0.68, 0.13, 134.));
        let wall = ink(0.94, 0.02, 85.);
        c.fill_polygon(
            &[
                at(206., 268.),
                at(222., 150.),
                at(262., 150.),
                at(280., 268.),
            ],
            wall,
        );
        c.fill_polygon(
            &[
                at(246., 268.),
                at(246., 150.),
                at(262., 150.),
                at(280., 268.),
            ],
            ink(0.84, 0.03, 80.),
        );
        c.fill_polygon(
            &[at(214., 152.), at(242., 118.), at(270., 152.)],
            ink(0.5, 0.12, 34.),
        );
        window(
            c,
            Rect::new(234., 176., 14., 16.),
            ink(0.45, 0.05, 240.),
            Color::WHITE,
        );
        window(
            c,
            Rect::new(233., 212., 16., 18.),
            ink(0.45, 0.05, 240.),
            Color::WHITE,
        );
        c.fill_rounded_rect(
            Rect::new(233., 244., 18., 26.),
            CornerRadii::all(3.),
            ink(0.42, 0.08, 40.),
        );
        let (o, beam) = (at(242., 146.), ink(0.42, 0.05, 48.));
        for i in 0..4 {
            let way = 0.5 + i as f32 * std::f32::consts::FRAC_PI_2;
            let (s, k) = way.sin_cos();
            let to = |far: f32, side: f32| at(o.x + k * far - s * side, o.y + s * far + k * side);
            c.fill_polygon(
                &[to(18., 0.), to(92., 0.), to(92., 19.), to(18., 15.)],
                ink(0.98, 0.01, 90.).with_alpha(0.94),
            );
            for n in 0..6 {
                let far = 24. + n as f32 * 13.;
                c.draw_line(to(far, 0.), to(far, 17.), 1.2, beam);
            }
            c.draw_line(o, to(94., 0.), 3.4, beam);
        }
        c.fill_circle(o, 6., beam);
        for row in 0..9 {
            let y = 292. + row as f32 * (6. + row as f32 * 0.8);
            for i in 0..60 {
                let x = i as f32 * 9. - (row * 37 % 50) as f32 * 0.4 + (i * 13 % 7) as f32;
                let hue = [18., 88., 330., 52.][(row as usize / 2 + i / 9) % 4];
                let r = 1.8 + row as f32 * 0.36;
                c.fill_circle(at(x, y), r, ink(0.74, 0.17, hue));
            }
        }
    })
}
/// A brick store on a quay, with a market below striped roofs and a light at the end of the pier.
fn quay() -> Arc<ImageData> {
    sheet(ink(0.8, 0.09, 226.), ink(0.95, 0.04, 190.), |c| {
        hill(c, 216., 10., 1.6, ink(0.76, 0.06, 214.));
        water(c, 262., ink(0.5, 0.09, 226.), ink(0.82, 0.07, 208.));
        let (white, brick) = (ink(0.97, 0.01, 90.), ink(0.57, 0.12, 34.));
        // The light, far out.
        let stone = ink(0.72, 0.02, 90.);
        c.fill_polygon(
            &[
                at(372., 268.),
                at(392., 252.),
                at(468., 252.),
                at(480., 268.),
            ],
            stone,
        );
        for i in 0..5 {
            let (y, k) = (232. - i as f32 * 20., i as f32 * 1.6);
            let color = if i % 2 == 0 { white } else { brick };
            c.fill_polygon(
                &[
                    at(414. + k, y),
                    at(446. - k, y),
                    at(447. - k, y + 21.),
                    at(413. + k, y + 21.),
                ],
                color,
            );
        }
        c.fill_rect(Rect::new(418., 146., 24., 5.), ink(0.32, 0.03, 250.));
        c.fill_rect(Rect::new(422., 130., 16., 16.), ink(0.93, 0.12, 92.));
        c.fill_polygon(&[at(417., 130.), at(430., 118.), at(443., 130.)], brick);
        // The store, seen a little from the side.
        c.fill_rect(Rect::new(40., 92., 250., 170.), brick);
        c.fill_rect(Rect::new(290., 92., 46., 170.), ink(0.45, 0.1, 32.));
        for row in 0..20 {
            for i in 0..11 {
                let x = 42. + i as f32 * 23. + (row % 2) as f32 * 11.;
                let y = 97. + row as f32 * 8.;
                if (row * 7 + i * 5) % 4 == 0 {
                    let long = 12_f32.min(290. - x);
                    c.fill_rect(Rect::new(x, y, long, 3.), ink(0.64, 0.12, 40.));
                }
            }
        }
        let roof = ink(0.35, 0.03, 250.);
        c.fill_polygon(
            &[at(32., 94.), at(62., 48.), at(306., 48.), at(296., 94.)],
            roof,
        );
        c.fill_polygon(
            &[at(306., 48.), at(344., 94.), at(296., 94.)],
            ink(0.28, 0.03, 250.),
        );
        for i in 0..3 {
            let x = 84. + i as f32 * 72.;
            c.fill_polygon(
                &[at(x - 5., 72.), at(x + 14., 54.), at(x + 33., 72.)],
                white,
            );
            window(
                c,
                Rect::new(x + 5., 66., 18., 18.),
                ink(0.88, 0.11, 86.),
                white,
            );
        }
        for i in 0..5 {
            for row in 0..2 {
                let (x, y) = (56. + i as f32 * 47., 108. + row as f32 * 44.);
                let glass = if (i + row) % 3 == 1 {
                    ink(0.9, 0.11, 86.)
                } else {
                    ink(0.46, 0.05, 236.)
                };
                window(c, Rect::new(x, y, 26., 28.), glass, white);
            }
        }
        c.fill_rect(Rect::new(0., 256., 356., 104.), ink(0.79, 0.03, 80.));
        c.fill_polygon(
            &[at(356., 256.), at(400., 360.), at(356., 360.)],
            ink(0.79, 0.03, 80.),
        );
        c.draw_line(at(356., 256.), at(400., 360.), 4., ink(0.6, 0.03, 70.));
        // The market.
        for (i, hue) in [28., 236., 150.].into_iter().enumerate() {
            let x = 34. + i as f32 * 104.;
            let cloth = ink(0.62, 0.13, hue);
            c.draw_line(at(x + 5., 222.), at(x + 5., 318.), 3., ink(0.45, 0.04, 60.));
            c.draw_line(
                at(x + 87., 222.),
                at(x + 87., 318.),
                3.,
                ink(0.45, 0.04, 60.),
            );
            c.fill_rect(Rect::new(x + 4., 280., 84., 38.), ink(0.62, 0.07, 62.));
            c.fill_rect(Rect::new(x, 276., 92., 7.), ink(0.74, 0.07, 68.));
            for n in 0..9 {
                let tone = [
                    ink(0.8, 0.1, 232.),
                    ink(0.78, 0.15, 60.),
                    ink(0.72, 0.15, 134.),
                ];
                let o = at(x + 10. + n as f32 * 9., 271.);
                c.fill_circle(o, 5.5, tone[(n / 3 + i) % 3]);
            }
            for n in 0..8 {
                let (a, b) = (x + 8. + n as f32 * 9.5, x - 4. + n as f32 * 12.5);
                let tone = if n % 2 == 0 { cloth } else { white };
                c.fill_polygon(
                    &[
                        at(a, 206.),
                        at(a + 9.5, 206.),
                        at(b + 12.5, 236.),
                        at(b, 236.),
                    ],
                    tone,
                );
                c.fill_circle(at(b + 6.25, 236.), 6.2, tone);
            }
        }
    })
}
/// A narrow lane in the evening, with a clock tower at its end and lamps on the walls.
fn lane() -> Arc<ImageData> {
    sheet(ink(0.44, 0.1, 282.), ink(0.84, 0.1, 40.), |c| {
        for i in 0..26 {
            let (x, y) = ((i * 83 % 480) as f32, (i * 47 % 120) as f32);
            c.fill_circle(at(x, y), 0.9, Color::WHITE.with_alpha(0.7));
        }
        let (stone, warm) = (ink(0.5, 0.05, 300.), ink(0.9, 0.13, 82.));
        c.fill_rect(Rect::new(212., 96., 56., 180.), stone);
        c.fill_rect(Rect::new(250., 96., 18., 180.), ink(0.42, 0.05, 296.));
        c.fill_rect(Rect::new(207., 90., 66., 8.), ink(0.38, 0.05, 296.));
        c.fill_polygon(
            &[at(208., 90.), at(240., 26.), at(272., 90.)],
            ink(0.36, 0.07, 200.),
        );
        c.fill_circle(at(240., 128.), 19., ink(0.34, 0.05, 296.));
        c.fill_circle(at(240., 128.), 16., ink(0.95, 0.05, 88.));
        c.draw_line(at(240., 128.), at(240., 117.), 2.2, ink(0.3, 0.05, 296.));
        c.draw_line(at(240., 128.), at(248., 132.), 2.2, ink(0.3, 0.05, 296.));
        c.fill_rect(Rect::new(0., 270., 480., 90.), ink(0.46, 0.04, 290.));
        c.fill_polygon(
            &[
                at(206., 268.),
                at(274., 268.),
                at(400., 360.),
                at(80., 360.),
            ],
            ink(0.62, 0.05, 40.),
        );
        for row in 0..8 {
            let y = 274. + (row * row) as f32 * 1.6;
            let half = 38. + (y - 268.) * 1.3;
            c.draw_line(
                at(240. - half, y),
                at(240. + half, y),
                1.2,
                ink(0.5, 0.05, 30.).with_alpha(0.7),
            );
        }
        // Houses on both sides, the nearer ones larger.
        let walls = [
            ink(0.86, 0.06, 78.),
            ink(0.66, 0.11, 34.),
            ink(0.74, 0.07, 172.),
        ];
        for side in [-1., 1.] {
            for (i, wall) in walls.into_iter().enumerate().rev() {
                let near = 236. - i as f32 * 74.;
                let far = near - 70.;
                let x = |k: f32| 240. + side * (near + (far - near) * k);
                let top = |k: f32| 44. + (i as f32 + k) * 38.;
                let foot = |k: f32| 372. - (i as f32 + k) * 34.;
                let part = |k: f32, v: f32| at(x(k), top(k) + (foot(k) - top(k)) * v);
                let tone = if side < 0. {
                    wall
                } else {
                    wall.mix(ink(0.3, 0.08, 290.), 0.22)
                };
                let quad = |c: &mut Canvas<'_>, a: (f32, f32), b: (f32, f32), color: Color| {
                    let all = [
                        part(a.0, a.1),
                        part(b.0, a.1),
                        part(b.0, b.1),
                        part(a.0, b.1),
                    ];
                    c.fill_polygon(&all, color);
                };
                let roof = ink(0.38, 0.06, 20.);
                quad(c, (-0.04, -0.09), (1.04, 0.01), roof);
                quad(c, (0., 0.), (1., 1.), tone);
                let beam = ink(0.34, 0.05, 45.);
                if i != 1 {
                    for v in [0., 0.34, 0.64] {
                        quad(c, (0., v), (1., v + 0.025), beam);
                    }
                    for k in [0., 0.47, 0.94] {
                        quad(c, (k, 0.), (k + 0.06, 0.66), beam);
                    }
                }
                for (n, v) in [0.11, 0.43].into_iter().enumerate() {
                    for k in [0.14, 0.6] {
                        let lit = (n + i + usize::from(k > 0.5)) % 2 == 0;
                        let glass = if lit { warm } else { ink(0.4, 0.05, 270.) };
                        quad(
                            c,
                            (k - 0.03, v - 0.015),
                            (k + 0.29, v + 0.165),
                            ink(0.95, 0.02, 85.),
                        );
                        quad(c, (k, v), (k + 0.26, v + 0.15), glass);
                        quad(c, (k + 0.12, v), (k + 0.14, v + 0.15), ink(0.95, 0.02, 85.));
                    }
                }
                quad(
                    c,
                    (0.34, 0.73),
                    (0.68, 1.),
                    ink(0.4, 0.09, 200. + i as f32 * 80.),
                );
                if i < 2 {
                    let o = part(0.96, 0.66);
                    let r = 9. - i as f32 * 2.5;
                    for k in 0..7 {
                        let glow = warm.with_alpha(0.06);
                        c.fill_circle(o, r + 5. + k as f32 * 5., glow);
                    }
                    c.fill_circle(o, r * 0.7, ink(0.97, 0.08, 90.));
                }
            }
        }
    })
}
/// A room under the roof, with a bed below a large window.
fn loft() -> Arc<ImageData> {
    sheet(ink(0.93, 0.025, 80.), ink(0.86, 0.04, 70.), |c| {
        let floor = ink(0.68, 0.07, 62.);
        c.fill_rect(Rect::new(0., 262., 480., 98.), floor);
        for i in 0..7 {
            let y = 262. + (i * i) as f32 * 2.6;
            c.draw_line(
                at(0., y),
                at(480., y),
                1.,
                ink(0.56, 0.07, 56.).with_alpha(0.6),
            );
        }
        let sky = ink(0.82, 0.07, 236.);
        let frame = ink(0.38, 0.03, 50.);
        c.fill_rect(Rect::new(116., 38., 236., 144.), frame);
        for i in 0..3 {
            let x = 121. + i as f32 * 77.;
            let r = Rect::new(x, 43., 72., 134.);
            c.push_clip(r);
            c.fill_rect(r, sky);
            c.fill_circle(at(306., 74.), 15., ink(0.96, 0.09, 92.));
            hill(c, 142., 12., 1.2, ink(0.72, 0.09, 160.));
            hill(c, 160., 9., 3.4, ink(0.6, 0.1, 150.));
            c.pop_clip();
        }
        // Light on the floor.
        c.fill_polygon(
            &[
                at(150., 292.),
                at(346., 292.),
                at(404., 352.),
                at(178., 352.),
            ],
            ink(0.94, 0.07, 88.).with_alpha(0.32),
        );
        let wood = ink(0.5, 0.08, 52.);
        c.fill_rounded_rect(Rect::new(96., 196., 16., 104.), CornerRadii::all(5.), wood);
        c.fill_rounded_rect(Rect::new(372., 222., 12., 78.), CornerRadii::all(5.), wood);
        c.fill_rounded_rect(
            Rect::new(104., 236., 274., 44.),
            CornerRadii::all(12.),
            Color::WHITE,
        );
        c.fill_rounded_rect(
            Rect::new(196., 226., 182., 56.),
            CornerRadii::all(14.),
            ink(0.62, 0.1, 218.),
        );
        for i in 0..5 {
            let x = 224. + i as f32 * 32.;
            c.draw_line(at(x, 228.), at(x - 4., 280.), 1.4, ink(0.72, 0.08, 218.));
        }
        for (x, hue) in [(118., 80.), (152., 36.)] {
            let tone = ink(0.93, 0.05, hue);
            c.fill_rounded_rect(Rect::new(x, 208., 46., 34.), CornerRadii::all(11.), tone);
        }
        // A lamp and a plant.
        c.draw_line(at(420., 292.), at(420., 178.), 3., frame);
        c.fill_circle(at(420., 176.), 46., ink(0.96, 0.1, 88.).with_alpha(0.3));
        c.fill_polygon(
            &[
                at(404., 154.),
                at(436., 154.),
                at(446., 186.),
                at(394., 186.),
            ],
            ink(0.95, 0.07, 86.),
        );
        c.fill_rounded_rect(Rect::new(404., 290., 32., 6.), CornerRadii::all(3.), frame);
        c.fill_polygon(
            &[at(36., 268.), at(76., 268.), at(70., 312.), at(42., 312.)],
            ink(0.64, 0.12, 40.),
        );
        for i in 0..9 {
            let way = -1.57 + (i as f32 - 4.) * 0.3;
            let far = 74. - (i as f32 - 4.).abs() * 7.;
            let to = at(56. + way.cos() * far, 268. + way.sin() * far);
            let side = at(-way.sin() * 8., way.cos() * 8.);
            let mid = at((56. + to.x) * 0.5, (268. + to.y) * 0.5);
            let leaf = [
                at(56., 268.),
                at(mid.x + side.x, mid.y + side.y),
                to,
                at(mid.x - side.x, mid.y - side.y),
            ];
            c.fill_polygon(&leaf, ink(0.52 + 0.03 * (i % 3) as f32, 0.12, 146.));
        }
    })
}
/// A cabin between firs, with the light on.
fn cabin() -> Arc<ImageData> {
    sheet(ink(0.3, 0.08, 274.), ink(0.62, 0.11, 300.), |c| {
        for i in 0..70 {
            let x = ((i * 197 + i * i * 13) % 480) as f32;
            let y = ((i * 71 + i * i * 5) % 170) as f32;
            c.fill_circle(
                at(x, y),
                0.7 + (i % 3) as f32 * 0.4,
                Color::WHITE.with_alpha(0.8),
            );
        }
        let snow = ink(0.93, 0.03, 260.);
        for (x, top, wide, tone) in [
            (120., 92., 190., ink(0.46, 0.07, 280.)),
            (330., 74., 230., ink(0.4, 0.07, 278.)),
        ] {
            c.fill_polygon(&[at(x - wide, 268.), at(x, top), at(x + wide, 268.)], tone);
            c.fill_polygon(
                &[
                    at(x - 38., top + 36.),
                    at(x, top),
                    at(x + 38., top + 32.),
                    at(x + 14., top + 27.),
                    at(x, top + 42.),
                    at(x - 16., top + 28.),
                ],
                snow,
            );
        }
        hill(c, 262., 9., 0.8, ink(0.84, 0.04, 268.));
        let fir = |c: &mut Canvas<'_>, x: f32, y: f32, k: f32| {
            for i in 0..4 {
                let (w, top) = ((13. + i as f32 * 8.) * k, y - (112. - i as f32 * 25.) * k);
                let low = top + 42. * k;
                let tone = ink(0.32 + i as f32 * 0.02, 0.06, 176.);
                c.fill_polygon(&[at(x - w, low), at(x, top), at(x + w, low)], tone);
            }
            c.fill_rect(
                Rect::new(x - 3. * k, y - 8. * k, 6. * k, 14. * k),
                ink(0.3, 0.04, 50.),
            );
        };
        for (x, y, k) in [
            (46., 282., 1.1),
            (94., 270., 0.8),
            (398., 276., 1.0),
            (446., 290., 1.25),
        ] {
            fir(c, x, y, k);
        }
        let (log, warm) = (ink(0.46, 0.08, 50.), ink(0.9, 0.14, 80.));
        for i in 0..14 {
            c.fill_circle(at(236., 262.), 60. + i as f32 * 7., warm.with_alpha(0.022));
        }
        c.fill_rect(Rect::new(160., 218., 152., 76.), log);
        for i in 0..7 {
            let y = 222. + i as f32 * 11.;
            c.draw_line(at(160., y), at(312., y), 1.6, ink(0.36, 0.06, 46.));
        }
        c.fill_polygon(
            &[at(140., 222.), at(236., 154.), at(332., 222.)],
            ink(0.32, 0.03, 280.),
        );
        c.fill_polygon(
            &[
                at(140., 215.),
                at(236., 146.),
                at(332., 215.),
                at(236., 164.),
            ],
            snow,
        );
        c.fill_rect(Rect::new(276., 150., 16., 34.), ink(0.42, 0.04, 40.));
        window(
            c,
            Rect::new(178., 238., 34., 28.),
            warm,
            ink(0.7, 0.07, 60.),
        );
        window(
            c,
            Rect::new(262., 238., 34., 28.),
            warm,
            ink(0.7, 0.07, 60.),
        );
        c.fill_rounded_rect(
            Rect::new(224., 238., 26., 56.),
            CornerRadii::all(3.),
            ink(0.36, 0.09, 30.),
        );
        hill(c, 300., 6., 2.8, snow);
        c.fill_polygon(
            &[
                at(218., 298.),
                at(256., 298.),
                at(300., 360.),
                at(170., 360.),
            ],
            warm.with_alpha(0.28),
        );
    })
}
fn shade(c: &mut Canvas<'_>, x: f32, y: f32, wide: f32) {
    for i in 0..10 {
        let k = 1. - i as f32 / 10.;
        let (w, h) = (wide * (0.6 + 0.4 * k), 8. + 10. * k);
        let r = Rect::new(x - w * 0.5, y - h * 0.5, w, h);
        c.fill_rounded_rect(
            r,
            CornerRadii::all(h * 0.5),
            ink(0.3, 0.03, 60.).with_alpha(0.035),
        );
    }
}
/// A tent for two on a plain ground. The hue is that of its cloth.
fn tent(hue: f32) -> Arc<ImageData> {
    sheet(
        ink(0.95, 0.018, hue + 40.),
        ink(0.88, 0.03, hue + 40.),
        |c| {
            shade(c, 240., 292., 360.);
            let cloth = |l: f32| ink(l, 0.1, hue);
            c.fill_polygon(&[at(74., 288.), at(196., 92.), at(300., 288.)], cloth(0.66));
            c.fill_polygon(
                &[
                    at(196., 92.),
                    at(318., 116.),
                    at(412., 280.),
                    at(300., 288.),
                ],
                cloth(0.52),
            );
            c.fill_polygon(
                &[at(150., 288.), at(196., 128.), at(240., 288.)],
                ink(0.3, 0.05, hue),
            );
            c.fill_polygon(
                &[at(196., 128.), at(240., 288.), at(262., 288.)],
                cloth(0.78),
            );
            for (a, b) in [
                (at(196., 92.), at(74., 288.)),
                (at(196., 92.), at(300., 288.)),
                (at(318., 116.), at(412., 280.)),
            ] {
                c.draw_line(a, b, 3., ink(0.92, 0.03, 80.));
            }
            for (a, b) in [
                (at(196., 92.), at(34., 262.)),
                (at(318., 116.), at(450., 250.)),
            ] {
                c.draw_line(a, b, 1.4, ink(0.45, 0.03, 70.));
            }
        },
    )
}
/// A lantern that is on.
fn lantern(hue: f32) -> Arc<ImageData> {
    sheet(
        ink(0.93, 0.02, hue + 30.),
        ink(0.86, 0.035, hue + 30.),
        |c| {
            shade(c, 240., 314., 190.);
            let metal = |l: f32| ink(l, 0.09, hue);
            for i in 0..8 {
                let glow = ink(0.95, 0.12, 86.).with_alpha(0.07);
                c.fill_circle(at(240., 196.), 60. + i as f32 * 15., glow);
            }
            c.stroke_rounded_rect(
                Rect::new(192., 44., 96., 90.),
                CornerRadii::all(48.),
                5.,
                metal(0.42),
            );
            c.fill_polygon(
                &[at(184., 128.), at(210., 98.), at(270., 98.), at(296., 128.)],
                metal(0.55),
            );
            let glass = Rect::new(190., 128., 100., 142.);
            c.fill_rounded_rect(glass, CornerRadii::all(14.), ink(0.97, 0.07, 92.));
            c.fill_circle(at(240., 204.), 25., ink(0.93, 0.15, 82.));
            c.fill_circle(at(240., 204.), 12., Color::WHITE);
            for x in [190., 236., 284.] {
                c.fill_rect(Rect::new(x, 128., 7., 142.), metal(0.48));
            }
            c.fill_rounded_rect(
                Rect::new(174., 264., 132., 46.),
                CornerRadii::all(10.),
                metal(0.55),
            );
            c.fill_rounded_rect(
                Rect::new(174., 264., 40., 46.),
                CornerRadii::all(10.),
                metal(0.63),
            );
            c.fill_circle(at(240., 287.), 9., ink(0.9, 0.03, hue));
        },
    )
}
/// A mug of enamel with a rim.
fn mug(hue: f32) -> Arc<ImageData> {
    sheet(
        ink(0.95, 0.02, hue + 50.),
        ink(0.88, 0.035, hue + 50.),
        |c| {
            shade(c, 232., 298., 230.);
            let body = |l: f32| ink(l, 0.1, hue);
            let ring = CornerRadii::all(34.);
            c.stroke_rounded_rect(Rect::new(292., 146., 86., 100.), ring, 19., body(0.5));
            c.fill_rounded_rect(
                Rect::new(138., 104., 190., 194.),
                CornerRadii::all(24.),
                body(0.62),
            );
            c.fill_rounded_rect(
                Rect::new(138., 104., 58., 194.),
                CornerRadii::all(24.),
                body(0.69),
            );
            c.fill_rounded_rect(
                Rect::new(132., 96., 202., 17.),
                CornerRadii::all(8.),
                ink(0.32, 0.03, hue),
            );
            for (x, y, r) in [
                (230., 170., 2.4),
                (266., 216., 1.8),
                (210., 244., 2.),
                (292., 158., 1.6),
            ] {
                c.fill_circle(at(x, y), r, ink(0.94, 0.02, hue));
            }
            hillock(c, body(0.44));
        },
    )
}
fn hillock(c: &mut Canvas<'_>, tone: Color) {
    c.fill_polygon(
        &[
            at(178., 252.),
            at(216., 190.),
            at(238., 222.),
            at(254., 204.),
            at(288., 252.),
        ],
        tone,
    );
}
/// A cover of a record.
fn cover(kind: usize) -> Arc<ImageData> {
    let hue = [250., 24., 150., 320., 78.][kind % 5];
    sheet(
        ink(0.32, 0.1, hue),
        ink(0.72, 0.13, hue + 50.),
        |c| match kind % 5 {
            0 => {
                c.fill_circle(at(240., 150.), 82., ink(0.9, 0.09, 70.));
                for i in 0..12 {
                    let y = 160. + i as f32 * 17.;
                    let tone = ink(0.36 + i as f32 * 0.012, 0.1, 250.);
                    c.fill_rect(Rect::new(0., y, 480., 6. + i as f32), tone);
                }
            }
            1 => {
                for i in 0..9 {
                    let r = 190. - i as f32 * 21.;
                    let tone = ink(0.42 + i as f32 * 0.05, 0.15, 20. + i as f32 * 9.);
                    c.fill_circle(at(240., 180.), r, tone);
                }
            }
            2 => {
                for i in 0..7 {
                    let k = i as f32;
                    hill(
                        c,
                        120. + k * 38.,
                        26.,
                        k * 1.7,
                        ink(0.78 - k * 0.075, 0.1, 176. - k * 6.),
                    );
                }
            }
            3 => {
                for i in 0..14 {
                    let (x, k) = (74. + i as f32 * 26., i as f32);
                    let high = 60. + ((k * 1.3).sin().abs()) * 200.;
                    let r = Rect::new(x, 180. - high * 0.5, 13., high);
                    c.fill_rounded_rect(r, CornerRadii::all(6.5), ink(0.86, 0.11, 330. - k * 7.));
                }
            }
            _ => {
                for i in 0..36 {
                    let (x, y) = ((i % 6) as f32 * 62. + 86., (i / 6) as f32 * 54. + 46.);
                    let r = 9. + ((i * 7 % 11) as f32) * 1.6;
                    c.fill_circle(at(x, y), r, ink(0.92, 0.09, 60. + (i * 23 % 60) as f32));
                }
            }
        },
    )
}

thread_local! {
    static MADE: std::cell::RefCell<HashMap<&'static str, Arc<ImageData>>> = Default::default();
}
/// A picture by its name. Each one is drawn once.
pub fn picture(name: &'static str) -> Arc<ImageData> {
    MADE.with_borrow_mut(|made| {
        let draw = || match name {
            "pier" => pier(),
            "mill" => mill(),
            "quay" => quay(),
            "lane" => lane(),
            "loft" => loft(),
            "cabin" => cabin(),
            "tent" => tent(150.),
            "tent-clay" => tent(40.),
            "tent-sand" => tent(84.),
            "lantern" => lantern(40.),
            "mug" => mug(236.),
            "tide" => cover(0),
            "ember" => cover(1),
            "ridge" => cover(2),
            "pulse" => cover(3),
            _ => cover(4),
        };
        made.entry(name).or_insert_with(draw).clone()
    })
}
