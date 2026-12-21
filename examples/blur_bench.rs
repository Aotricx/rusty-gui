//! Times typing in a dialog over a blurred window: `cargo run --release --example blur_bench`.
//! `RUSTY_GUI_DAMAGE=0` repaints every frame in full for comparison.
use rusty_gui::paint::FramePainter;
use rusty_gui::*;
use std::time::Instant;

fn main() {
    let theme = Theme::default_dark();
    let p = &theme.palette;
    let mut painter = FramePainter::new();
    let mut pixmap = Pixmap::new(1280, 800, 2.0);
    let mut times = Vec::new();
    for key in 0..60_usize {
        let start = Instant::now();
        painter.paint(&mut pixmap, p.bg, |c| {
            for row in 0..24 {
                let y = 16.0 + row as f32 * 32.0;
                c.fill_rounded_rect(
                    Rect::new(16.0, y, 1248.0, 28.0),
                    CornerRadii::all(theme.radii.sm),
                    p.surface,
                );
                c.draw_text(
                    "Coastal survey notes, second draft",
                    Point::new(28.0, y + 6.0),
                    14.0,
                    FontWeight::Regular,
                    p.text,
                );
            }
            c.draw_frosted(
                Rect::new(0.0, 0.0, 1280.0, 800.0),
                CornerRadii::ZERO,
                12.0,
                p.scrim,
            );
            c.fill_rounded_rect(
                Rect::new(340.0, 200.0, 600.0, 400.0),
                CornerRadii::all(theme.radii.xl),
                p.surface_overlay,
            );
            c.draw_text(
                &"typing ".repeat(8)[..key.min(55)],
                Point::new(364.0, 240.0),
                14.0,
                FontWeight::Regular,
                p.text,
            );
        });
        times.push(start.elapsed().as_secs_f32() * 1000.0);
    }
    let first = times.remove(0);
    times.sort_by(f32::total_cmp);
    println!(
        "first {first:.2} ms, then p50 {:.2} p95 {:.2} max {:.2} ms",
        times[times.len() / 2],
        times[times.len() * 95 / 100],
        times[times.len() - 1]
    );
}
