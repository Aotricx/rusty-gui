//! Filled areas as a drawing command, and the small copy of a drawing.
use rusty_gui::paint::{Canvas, Pixmap};
use rusty_gui::renderer::cpu::CpuRenderer;
use rusty_gui::scene::{Primitive, SceneBuilder};
use rusty_gui::{Color, Point, Rect};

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
