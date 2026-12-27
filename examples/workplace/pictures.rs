//! The pictures of the app, drawn here, so no file has to come along.
use rusty_gui::{Pixmap, prelude::*, scene::ImageData};
use std::sync::Arc;

const SIZE: (f32, f32) = (640., 400.);

/// The picture `Stored::Picture(which)` means: the ship model, room 3 at night, the tides of
/// room 7, the ship at dawn, and two whales that children painted.
pub fn picture(which: usize) -> Arc<ImageData> {
    let mut pixmap = Pixmap::new(SIZE.0 as u32, SIZE.1 as u32, 2.);
    let c = &mut pixmap.canvas();
    match which {
        0 => {
            sky(
                c,
                Color::rgb(236, 230, 218),
                Color::rgb(214, 203, 184),
                SIZE.1,
            );
            let shelf = Rect::new(0., 318., SIZE.0, 82.);
            c.fill_rect(shelf, Color::rgb(126, 88, 58));
            c.fill_rect(Rect::new(0., 318., SIZE.0, 5.), Color::rgb(156, 113, 78));
            ship(
                c,
                318.,
                1.5,
                Color::rgb(92, 58, 38),
                Color::rgb(250, 246, 236),
            );
        }
        1 => {
            sky(c, Color::rgb(12, 20, 44), Color::rgb(38, 58, 98), 270.);
            c.fill_circle(Point::new(500., 84.), 30., Color::rgb(244, 238, 214));
            for i in 0..26_u32 {
                let at = Point::new((i * 97 % 640) as f32, (i * 53 % 170) as f32 + 8.);
                c.fill_circle(at, 1.2, Color::rgb(206, 214, 236));
            }
            for (i, high) in [74., 112., 92., 138., 84., 104., 66.].iter().enumerate() {
                let x = i as f32 * 92.;
                c.fill_rect(
                    Rect::new(x, 270. - high, 86., *high),
                    Color::rgb(20, 28, 50),
                );
                for (row, col) in [(0, 0), (0, 2), (1, 1), (2, 0), (2, 2)] {
                    let y = 284. - high + row as f32 * 26.;
                    if y < 254. && (i + row + col) % 3 != 0 {
                        let window = Rect::new(x + 12. + col as f32 * 24., y, 10., 13.);
                        c.fill_rect(window, Color::rgb(250, 204, 112));
                    }
                }
            }
            waves(c, 270., Color::rgb(18, 34, 66), Color::rgb(66, 92, 138));
        }
        2 => {
            sky(
                c,
                Color::rgb(196, 222, 232),
                Color::rgb(238, 240, 226),
                230.,
            );
            waves(c, 230., Color::rgb(70, 134, 150), Color::rgb(168, 208, 210));
            for i in 0..5 {
                let x = 90. + i as f32 * 112.;
                let post = Rect::new(x, 130., 24., 230.);
                c.fill_rect(post, Color::rgb(108, 82, 64));
                // The dark part shows how high the water was in the morning.
                c.fill_rect(Rect::new(x, 218., 24., 142.), Color::rgb(66, 56, 50));
                c.fill_rect(Rect::new(x, 214., 24., 5.), Color::rgb(232, 236, 220));
            }
        }
        4 => {
            c.fill_rect(Rect::new(0., 0., SIZE.0, SIZE.1), Color::rgb(250, 246, 234));
            whale(c, Point::new(300., 220.), 1.4, Color::rgb(66, 118, 190));
            waves(c, 330., Color::rgb(178, 214, 234), Color::rgb(92, 152, 200));
            c.fill_circle(Point::new(560., 74.), 38., Color::rgb(250, 200, 70));
        }
        5 => {
            c.fill_rect(Rect::new(0., 0., SIZE.0, SIZE.1), Color::rgb(226, 240, 240));
            whale(c, Point::new(250., 160.), 1.2, Color::rgb(96, 84, 150));
            whale(c, Point::new(450., 290.), 0.6, Color::rgb(214, 108, 96));
            for (x, y, r) in [
                (90., 70., 9.),
                (118., 44., 6.),
                (560., 180., 8.),
                (580., 150., 5.),
            ] {
                c.fill_circle(Point::new(x, y), r, Color::rgb(140, 190, 204));
            }
        }
        _ => {
            sky(c, Color::rgb(92, 82, 134), Color::rgb(250, 178, 128), 290.);
            c.fill_circle(Point::new(196., 276.), 46., Color::rgb(255, 226, 164));
            ship(
                c,
                296.,
                1.,
                Color::rgb(50, 36, 56),
                Color::rgb(252, 222, 196),
            );
            waves(c, 290., Color::rgb(84, 66, 108), Color::rgb(226, 152, 134));
        }
    }
    let (w, h) = (pixmap.width, pixmap.height);
    let image = ImageData::new(w, h, pixmap.data);
    Arc::new(image.unwrap_or_else(|| ImageData::from_solid(1, 1, Color::rgb(128, 128, 128))))
}

/// A whale as a child paints it, with its middle at `at`.
fn whale(c: &mut Canvas<'_>, at: Point, scale: f32, color: Color) {
    let to = |x: f32, y: f32| Point::new(at.x + x * scale, at.y + y * scale);
    let mut body = vec![];
    for i in 0..48 {
        let turn = i as f32 / 48. * std::f32::consts::TAU;
        // The back is round, the belly flat, and the end thin.
        let thin = if turn.cos() > 0. {
            1. - 0.55 * turn.cos()
        } else {
            1.
        };
        body.push(to(turn.cos() * 130., turn.sin() * 62. * thin));
    }
    c.fill_polygon(&body, color);
    let tail = [to(112., 6.), to(176., -56.), to(164., -6.), to(184., 34.)];
    c.fill_polygon(&tail, color);
    let fin = [to(-24., 34.), to(26., 40.), to(18., 86.)];
    c.fill_polygon(&fin, color.mix(Color::rgb(0, 0, 0), 0.2));
    c.fill_circle(to(-84., -12.), 8. * scale, Color::rgb(255, 255, 255));
    c.fill_circle(to(-86., -11.), 4. * scale, Color::rgb(24, 28, 40));
    for (x, y) in [(-52., -104.), (-22., -112.), (-36., -126.)] {
        c.draw_line(
            to(-38., -60.),
            to(x, y),
            5. * scale,
            Color::rgb(108, 176, 214),
        );
    }
}
fn sky(c: &mut Canvas<'_>, top: Color, low: Color, to: f32) {
    for y in 0..to as u32 {
        let line = Rect::new(0., y as f32, SIZE.0, 1.);
        c.fill_rect(line, top.mix(low, y as f32 / to));
    }
}
fn waves(c: &mut Canvas<'_>, from: f32, deep: Color, light: Color) {
    c.fill_rect(Rect::new(0., from, SIZE.0, SIZE.1 - from), deep);
    for i in 0..34_u32 {
        let depth = i as f32 / 34.;
        let x = (i * 173 % 640) as f32 - 30.;
        let y = from + 8. + depth * (SIZE.1 - from - 16.);
        let wide = 26. + depth * 64.;
        let line = Rect::new(x, y, wide, 1.5 + depth * 1.5);
        c.fill_rounded_rect(line, CornerRadii::all(1.5), deep.mix(light, 0.7));
    }
}
/// A sailing ship whose keel stands at `ground`.
fn ship(c: &mut Canvas<'_>, ground: f32, scale: f32, wood: Color, sail: Color) {
    let at = |x: f32, y: f32| Point::new(370. + x * scale, ground - y * scale);
    let hull = [at(-120., 46.), at(128., 52.), at(92., 4.), at(-84., 4.)];
    for (x, high) in [(-56., 168.), (6., 196.), (66., 156.)] {
        c.draw_line(at(x, 40.), at(x, high), 4. * scale, wood);
        for (low, top, wide) in [(62., 108., 27.), (114., high - 14., 20.)] {
            let cloth = [
                at(x - wide, low),
                at(x + wide + 6., low),
                at(x + wide * 0.8, top),
                at(x - wide * 0.8, top),
            ];
            c.fill_polygon(&cloth, sail);
        }
    }
    c.draw_line(at(120., 48.), at(172., 82.), 3. * scale, wood);
    c.fill_polygon(&hull, wood);
}
