//! Filled areas as a drawing command, and the small copy of a drawing.
use rusty_gui::offscreen::render_small;
use rusty_gui::paint::{Canvas, Pixmap};
use rusty_gui::renderer::cpu::CpuRenderer;
use rusty_gui::scene::{Primitive, SceneBuilder};
use rusty_gui::{Color, FontWeight, Point, Rect, Size};

const SHAPE: [[f32; 2]; 5] = [
    [10.0, 5.0],
    [40.5, 8.0],
    [30.0, 20.0],
    [44.0, 35.0],
    [6.0, 30.0],
];

fn points(all: &[[f32; 2]]) -> Vec<Point> {
    all.iter().map(|p| Point::new(p[0], p[1])).collect()
}

fn drawn(scale: f32, draw: impl FnOnce(&mut Canvas<'_>)) -> Pixmap {
    let mut pixmap = Pixmap::new(50, 40, scale);
    pixmap.canvas().clear(Color::BLACK);
    draw(&mut pixmap.canvas());
    pixmap
}

/// How much of the drawing is white, in logical pixels.
fn white(pixmap: &Pixmap) -> f32 {
    let sum: f32 = pixmap.data.chunks(4).map(|p| f32::from(p[0]) / 255.0).sum();
    sum / pixmap.scale_factor.powi(2)
}

#[test]
fn an_area_covers_exactly_what_its_corners_enclose() {
    // The shoelace formula.
    let around = SHAPE.iter().zip(SHAPE.iter().cycle().skip(1));
    let area = around.map(|(a, b)| a[0] * b[1] - b[0] * a[1]).sum::<f32>() / 2.0;
    for scale in [1.0, 2.0, 3.0] {
        let seen = drawn(scale, |c| c.fill_polygon(&points(&SHAPE), Color::WHITE));
        assert!((white(&seen) - area).abs() < 2.0, "{} {area}", white(&seen));
    }
    // Drawn the other way around it is the same area.
    let back: Vec<Point> = points(&SHAPE).into_iter().rev().collect();
    let back = drawn(2.0, |c| c.fill_polygon(&back, Color::WHITE));
    assert!((white(&back) - area).abs() < 2.0);
}

#[test]
fn a_part_that_is_covered_twice_is_filled_once() {
    // Two turns around the same square, half transparent.
    let square = [[10.0, 10.0], [30.0, 10.0], [30.0, 30.0], [10.0, 30.0]];
    let twice = [square, square].concat();
    let half = Color::WHITE.with_alpha(0.5);
    let once = drawn(1.0, |c| c.fill_polygon(&points(&square), half));
    let twice = drawn(1.0, |c| c.fill_polygon(&points(&twice), half));
    assert!(once.data == twice.data);
}

#[test]
fn clips_and_origins_hold_for_areas() {
    let big = [
        [-500.0, -500.0],
        [900.0, -500.0],
        [900.0, 900.0],
        [-500.0, 900.0],
    ];
    let seen = drawn(2.0, |c| {
        c.push_clip(Rect::new(10.0, 10.0, 20.0, 5.0));
        c.fill_polygon(&points(&big), Color::WHITE);
        c.pop_clip();
    });
    assert_eq!(white(&seen), 100.0);
    assert_eq!(seen.pixel(20, 20), Color::WHITE);
    assert_eq!(seen.pixel(19, 20), Color::BLACK);
    let mut moved = Pixmap::new(10, 10, 1.0);
    let corner = [
        [100.0, 100.0],
        [105.0, 100.0],
        [105.0, 110.0],
        [100.0, 110.0],
    ];
    moved
        .canvas_at(Point::new(100.0, 100.0))
        .fill_polygon(&points(&corner), Color::WHITE);
    assert_eq!((moved.pixel(4, 9), moved.pixel(5, 9).a), (Color::WHITE, 0));
}

#[test]
fn areas_that_are_none_draw_nothing() {
    let none: [&[[f32; 2]]; 4] = [
        &[],
        &[[1.0, 1.0], [30.0, 30.0]],
        &[[1.0, 1.0], [f32::NAN, 4.0], [9.0, 9.0]],
        &[[1.0, 1.0], [f32::INFINITY, 4.0], [9.0, 9.0]],
    ];
    for all in none {
        let seen = drawn(1.0, |c| c.fill_polygon(&points(all), Color::WHITE));
        assert_eq!(white(&seen), 0.0, "{all:?}");
        let mut scene = SceneBuilder::new();
        Canvas::record(&mut scene, 50.0, 40.0).fill_polygon(&points(all), Color::WHITE);
        assert!(scene.finish().commands.is_empty(), "{all:?}");
    }
}

#[test]
fn an_area_is_one_command_of_a_scene_and_looks_the_same_from_there() {
    let draw = |c: &mut Canvas<'_>| {
        c.fill_polygon(&points(&SHAPE), Color::WHITE.with_alpha(0.7));
    };
    let mut scene = SceneBuilder::with_background(Color::BLACK);
    draw(&mut Canvas::record_scaled(&mut scene, 50.0, 40.0, 2.0));
    let scene = scene.finish();
    assert!(matches!(
        scene.commands.as_slice(),
        [command] if matches!(command.primitive, Primitive::Polygon(_))
            && command.bounds == Rect::new(6.0, 5.0, 38.0, 30.0)
    ));
    let mut played = Pixmap::new(50, 40, 2.0);
    CpuRenderer::replay_to_canvas(&scene, &mut played.canvas());
    assert!(played.data == drawn(2.0, draw).data);
}

#[test]
fn a_small_copy_shows_the_mixed_colors_of_a_drawing() {
    let size = Size::new(400.0, 200.0);
    let copy = render_small(size, 0.25, Color::BLACK, |c| {
        // Ten faint layers add up, and half of the drawing lies under grey.
        for _ in 0..10 {
            c.fill_rect(
                Rect::new(0.0, 0.0, 400.0, 100.0),
                Color::WHITE.with_alpha(0.1),
            );
        }
        c.fill_rect(
            Rect::new(200.0, 0.0, 200.0, 200.0),
            Color::rgb(128, 128, 128),
        );
        c.draw_text(
            "\u{2588}\u{2588}\u{2588}",
            Point::new(0.0, 100.0),
            80.0,
            rusty_gui::FontWeight::Regular,
            Color::WHITE,
        );
    })
    .expect("a copy");
    assert_eq!((copy.width, copy.height), (100, 50));
    let at = |x, y| copy.pixel(x, y);
    assert!((150..180).contains(&at(10, 10).r), "{:?}", at(10, 10));
    assert_eq!(at(60, 10), Color::rgb(128, 128, 128));
    assert_eq!(at(80, 45), Color::rgb(128, 128, 128));
    assert_eq!(at(20, 37), Color::WHITE);
}

#[test]
fn thin_and_small_things_keep_their_share_of_a_small_copy() {
    // The mean brightness of a copy against the part of the drawing that is white.
    let mean = |draw: &dyn Fn(&mut Canvas<'_>)| {
        let copy = render_small(Size::new(400.0, 400.0), 0.27, Color::BLACK, |c| draw(c));
        let copy = copy.expect("a copy");
        let sum: f32 = copy.data.chunks(4).map(|p| f32::from(p[0]) / 255.0).sum();
        sum / (copy.width * copy.height) as f32
    };
    let each = |c: &mut Canvas<'_>, draw: &dyn Fn(&mut Canvas<'_>, f32, f32)| {
        for i in 0..100 {
            draw(
                c,
                (i % 10) as f32 * 39.3 + 10.0,
                (i / 10) as f32 * 39.3 + 10.0,
            );
        }
    };
    let part = |one: f32| one * 100.0 / 160_000.0;
    for size in [1.0, 2.0, 5.0, 12.0] {
        let rects = mean(&|c| {
            each(c, &|c, x, y| {
                c.fill_rect(Rect::new(x, y, size, size), Color::WHITE)
            });
        });
        let dots = mean(&|c| {
            each(c, &|c, x, y| {
                c.fill_circle(Point::new(x, y), size, Color::WHITE)
            });
        });
        let lines = mean(&|c| {
            each(c, &|c, x, y| {
                c.draw_line(
                    Point::new(x, y),
                    Point::new(x + 30.0, y + 9.0),
                    size,
                    Color::WHITE,
                );
            });
        });
        let line = 981.0f32.sqrt() * size + std::f32::consts::PI * size * size / 4.0;
        for (what, seen, real) in [
            ("rects", rects, part(size * size)),
            ("dots", dots, part(std::f32::consts::PI * size * size)),
            ("lines", lines, part(line)),
        ] {
            assert!(
                seen / real > 0.7 && seen / real < 1.4,
                "{what} of {size}: {seen} for {real}"
            );
        }
    }
}

#[test]
fn a_small_copy_has_a_size() {
    let none = |w, h, scale| render_small(Size::new(w, h), scale, Color::BLACK, |_| {}).is_none();
    assert!(none(0.0, 10.0, 0.25) && none(10.0, f32::NAN, 0.25) && none(10.0, 10.0, 0.0));
    assert!(none(1e9, 1e9, 1.0));
    let odd = render_small(Size::new(10.0, 9.0), 0.27, Color::WHITE, |_| {}).expect("a copy");
    assert_eq!((odd.width, odd.height), (3, 3));
}

#[test]
fn a_small_copy_keeps_letters_between_pixels() {
    // The stems of these letters are about as far apart as two pixels of the copy.
    let row = |by: f32| {
        let draw = |c: &mut Canvas<'_>| {
            let at = Point::new(-by, 0.0);
            c.draw_text(&"I".repeat(60), at, 32.0, FontWeight::Regular, Color::WHITE);
        };
        let copy = render_small(Size::new(300.0, 40.0), 0.275, Color::BLACK, draw);
        let copy = copy.unwrap();
        let middle = copy.height / 2;
        (0..copy.width)
            .map(|x| copy.pixel(x, middle).r)
            .collect::<Vec<_>>()
    };
    let (one, other) = (row(0.0), row(3.6));
    let moved = one
        .iter()
        .zip(&other)
        .filter(|(a, b)| a.abs_diff(**b) > 40)
        .count();
    assert!(
        moved * 3 > one.len(),
        "{moved} of {}: {one:?} {other:?}",
        one.len()
    );
}

#[test]
fn a_small_copy_of_text_is_the_mean_of_the_text() {
    // Blocks, Chinese and emoji come from other fonts and as pictures.
    for word in ["E ", "\u{2588} ", "\u{2591}", "\u{4e2d}", "\u{1f600}"] {
        for size in [12.0f32, 21.0, 47.0] {
            let draw = |c: &mut Canvas<'_>| {
                for row in 0..6 {
                    let at = Point::new(-3.3, row as f32 * size * 1.2);
                    let words = word.repeat(60);
                    c.draw_text(&words, at, size, FontWeight::Regular, Color::WHITE);
                }
            };
            let copy = render_small(Size::new(48.0, 40.0), 0.25, Color::BLACK, draw).unwrap();
            let full = drawn(1.0, draw);
            let mut apart = 0.0;
            for i in 0..12 * 10 {
                let (x, y) = (i % 12, i / 12);
                let parts = (0..16).map(|k| full.pixel(x * 4 + k % 4, y * 4 + k / 4).g);
                let mean = parts.map(f32::from).sum::<f32>() / 16.0;
                apart += (mean - f32::from(copy.pixel(x, y).g)).abs() / 120.0;
            }
            assert!(apart < 8.0, "{word:?} at {size}: {apart:.0} apart");
        }
    }
}
