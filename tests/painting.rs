//! A painting that is looked at and then shown: the same pixels both times.
use rusty_gui::offscreen::Painting;
use rusty_gui::paint::Pixmap;
use rusty_gui::{Canvas, Color, FontWeight, Point, Rect, Size};

const SIZE: Size = Size {
    width: 60.0,
    height: 40.0,
};

fn scene(c: &mut Canvas<'_>) {
    c.fill_circle(Point::new(20.0, 20.0), 9.3, Color::rgba(200, 90, 20, 180));
    c.fill_rect(Rect::new(3.3, 4.0, 1.0, 30.0), Color::WHITE);
    let at = Point::new(12.0, 8.0);
    c.draw_text("Look", at, 15.0, FontWeight::Regular, Color::WHITE);
}

fn painted(scale: f32, draw: impl FnOnce(&mut Canvas<'_>)) -> Painting {
    let mut painting = Painting::new(SIZE, scale).unwrap();
    painting.start(Color::BLACK);
    painting.paint(draw);
    painting
}

#[test]
fn what_was_looked_at_is_shown_pixel_for_pixel() {
    for scale in [1.0, 1.5, 2.0, 3.0] {
        let mut direct = Pixmap::new(60, 40, scale);
        direct.canvas().clear(Color::BLACK);
        scene(&mut direct.canvas());
        let mut painting = painted(scale, scene);
        let before = painting.light(3.7);
        let mut shown = Pixmap::new(60, 40, scale);
        shown.canvas().draw_painting(&painting, Point::ZERO);
        assert!(shown.data == direct.data, "{scale}");
        assert_eq!(painting.light(3.7), before, "after it was shown");
        // A place between two pixels does not blur it.
        let mut between = Pixmap::new(60, 40, scale);
        let at = Point::new(0.2 / scale, -0.3 / scale);
        between.canvas().draw_painting(&painting, at);
        assert!(between.data == direct.data, "{scale} between pixels");
        // It can be painted on, and what was drawn from it does not change.
        painting.paint(|c| c.fill_rect(Rect::new(0.0, 0.0, 60.0, 40.0), Color::WHITE));
        assert_ne!(painting.light(3.7), before);
        shown.canvas().draw_painting(&painting, Point::ZERO);
        assert!(shown.data.iter().all(|v| *v == 255));
    }
}

#[test]
fn many_parts_are_one_picture() {
    let whole = painted(2.0, |c| {
        scene(c);
        scene(c);
    });
    let mut parts = painted(2.0, scene);
    assert!(parts.light(4.0).is_some());
    parts.paint(scene);
    assert_eq!(whole.light(1.0), parts.light(1.0));
}

#[test]
fn light_is_mixed_and_not_the_numbers_of_colors() {
    // Lines of one pixel of the screen: half of the light, whatever the size of a part is.
    for scale in [1.0, 2.0, 3.0] {
        for part in [4.0, 3.7, 3.45] {
            let lines = painted(scale, |c| {
                for i in 0..90 {
                    let x = i as f32 * 2.0 / scale;
                    c.fill_rect(Rect::new(x, 0.0, 1.0 / scale, 40.0), Color::WHITE);
                }
            });
            let light = lines.light(part).unwrap();
            assert_eq!(light.wide, (60.0 / part).ceil() as u32);
            assert_eq!(light.high, (40.0 / part).ceil() as u32);
            assert_eq!(light.data.len(), (light.wide * light.high * 4) as usize);
            // A part with an odd number of pixels has one line more of one kind.
            let off = 127.5 / (part * scale).floor() + 1.0;
            for v in light.data.chunks_exact(4).take(light.wide as usize - 1) {
                assert!(
                    (f32::from(v[0]) - 127.5).abs() <= off,
                    "{v:?} {scale} {part}"
                );
                assert_eq!(v[3], 255);
            }
        }
    }
    // A color alone, against the curve of a screen.
    for v in [0u8, 1, 12, 60, 128, 200, 243, 255] {
        let flat = painted(1.0, |c| c.clear(Color::rgb(v, 0, v)));
        let s = f32::from(v) / 255.0;
        let exact = if s <= 0.04045 {
            s / 12.92
        } else {
            ((s + 0.055) / 1.055).powf(2.4)
        };
        let light = flat.light(4.0).unwrap().data;
        assert!((f32::from(light[0]) / 255.0 - exact).abs() < 0.01, "{v}");
        assert_eq!((light[0], light[1]), (light[2], 0));
    }
}

#[test]
fn a_painting_has_a_size_and_a_solid_background() {
    let none = |w, h| Painting::new(Size::new(w, h), 2.0).is_none();
    assert!(none(0.0, 9.0) && none(9.0, -1.0) && none(f32::NAN, 9.0) && none(1e6, 9.0));
    let mut painting = Painting::new(SIZE, 2.0).unwrap();
    assert_eq!((painting.size(), painting.scale_factor()), (SIZE, 2.0));
    painting.start(Color::rgba(255, 255, 255, 10));
    let light = painting.light(4.0).unwrap();
    assert!(light.data.iter().all(|v| *v == 255));
    for part in [0.0, 0.2, f32::NAN, f32::INFINITY] {
        assert!(painting.light(part).is_none());
    }
    // One part may be larger than the picture.
    let one = painting.light(500.0).unwrap();
    assert_eq!((one.wide, one.high), (1, 1));
}
