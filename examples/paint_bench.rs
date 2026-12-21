//! Fill throughput of the software canvas. Run in release:
//! `cargo run --release --example paint_bench`.
//!
//! A chat screen repaints in full during a live resize, and most of that is rounded rectangles:
//! big translucent panels over an opaque window, and many small anti-aliased edges.
use rusty_gui::{Color, CornerRadii, Pixmap, Rect};
use std::time::Instant;

fn run(name: &str, frames: usize, mut draw: impl FnMut(&mut Pixmap)) {
    let mut pixmap = Pixmap::new(1280, 800, 2.0);
    draw(&mut pixmap);
    let start = Instant::now();
    for _ in 0..frames {
        draw(&mut pixmap);
    }
    let ms = start.elapsed().as_secs_f64() * 1000.0 / frames as f64;
    println!("{name:<44} {ms:>7.3} ms per frame");
    std::hint::black_box(pixmap.data[0]);
}

fn main() {
    let bg = Color::rgb(14, 17, 23);
    let panel = Color::rgba(255, 255, 255, 14);
    let ink = Color::rgba(120, 200, 255, 140);
    run("translucent panels over opaque (6 layers)", 60, |p| {
        let mut c = p.canvas();
        c.clear(bg);
        for i in 0..6 {
            let inset = 8.0 + i as f32 * 12.0;
            c.fill_rounded_rect(
                Rect::new(inset, inset, 1280.0 - 2.0 * inset, 800.0 - 2.0 * inset),
                CornerRadii::all(12.0),
                panel,
            );
        }
    });
    run("opaque panels (6 layers)", 60, |p| {
        let mut c = p.canvas();
        c.clear(bg);
        for i in 0..6 {
            let inset = 8.0 + i as f32 * 12.0;
            c.fill_rounded_rect(
                Rect::new(inset, inset, 1280.0 - 2.0 * inset, 800.0 - 2.0 * inset),
                CornerRadii::all(12.0),
                Color::rgb(20 + i as u8 * 6, 24, 30),
            );
        }
    });
    run("600 small rounded chips with edges", 60, |p| {
        let mut c = p.canvas();
        c.clear(bg);
        for i in 0..600 {
            let (x, y) = ((i % 30) as f32 * 42.0, (i / 30) as f32 * 38.0);
            c.fill_rounded_rect(
                Rect::new(x + 2.0, y + 2.0, 38.0, 28.0),
                CornerRadii::all(8.0),
                ink,
            );
        }
    });
}
