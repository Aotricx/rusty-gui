//! Stroke throughput of the software rasterizer. Run in release:
//! `cargo run --release --example stroke_bench [milliseconds per case] [name]`.
//!
//! Hatching, chart ticks and waveforms are many short straight lines, which cost the
//! rasterizer differently from long lines and curves.
use rusty_gui::graphics::{Fill, LineCap, Path, PathBuilder, Stroke, fill_path, stroke_path};
use rusty_gui::{Color, Pixmap, Point};
use std::time::Instant;

fn run(name: &str, budget: f64, mut draw: impl FnMut(&mut Pixmap)) {
    // A second argument names the cases to run.
    if std::env::args()
        .nth(2)
        .is_some_and(|only| !name.contains(&only))
    {
        return;
    }
    let mut pixmap = Pixmap::new(800, 600, 2.0);
    draw(&mut pixmap);
    let mut times = Vec::new();
    let start = Instant::now();
    // A budget of zero means forty draws, for counting instructions.
    let fixed = if budget > 0.0 { 5 } else { 40 };
    while times.len() < fixed || start.elapsed().as_secs_f64() * 1000.0 < budget {
        let one = Instant::now();
        draw(&mut pixmap);
        times.push(one.elapsed().as_secs_f64() * 1000.0);
    }
    times.sort_by(f64::total_cmp);
    println!("{name}\t{:.4}\t{:.4}", times[times.len() / 2], times[0]);
    std::hint::black_box(pixmap.data[0]);
}

/// Parallel lines of `length` at `degrees`, on a grid over the picture.
fn hatch(length: f32, degrees: f32) -> Vec<(Point, Point)> {
    let (sin, cos) = degrees.to_radians().sin_cos();
    (0..1200)
        .map(|i| {
            let a = Point::new(12.3 + (i % 40) as f32 * 19.1, 12.6 + (i / 40) as f32 * 18.7);
            (a, Point::new(a.x + cos * length, a.y + sin * length))
        })
        .collect()
}

fn one_path(lines: &[(Point, Point)]) -> Path {
    let mut b = PathBuilder::new();
    for (a, z) in lines {
        b.move_to(*a).line_to(*z);
    }
    b.build()
}

fn main() {
    let budget: f64 = std::env::args()
        .nth(1)
        .and_then(|a| a.parse().ok())
        .unwrap_or(400.0);
    let ink = Color::rgba(120, 200, 255, 160);
    let stroke = |width: f32, cap: LineCap| {
        let mut s = Stroke::new(width, ink);
        s.cap = cap;
        s
    };
    let caps = [
        ("butt", LineCap::Butt),
        ("round", LineCap::Round),
        ("square", LineCap::Square),
    ];
    for (cap_name, cap) in caps {
        for width in [1.0, 2.0, 5.0] {
            for degrees in [0.0, 90.0, 45.0, 30.0] {
                let lines = hatch(9.0, degrees);
                let path = one_path(&lines);
                run(
                    &format!("one path, {cap_name} w{width} a{degrees}"),
                    budget,
                    |p| stroke_path(p, &path, stroke(width, cap)),
                );
                let paths: Vec<Path> = lines.iter().map(|l| one_path(&[*l])).collect();
                run(
                    &format!("1200 calls, {cap_name} w{width} a{degrees}"),
                    budget,
                    |p| {
                        for path in &paths {
                            stroke_path(p, path, stroke(width, cap));
                        }
                    },
                );
            }
        }
    }
    let long: Vec<(Point, Point)> = (0..60)
        .map(|i| {
            let y = 5.0 + i as f32 * 8.0;
            (Point::new(4.0, y), Point::new(790.0, y + 90.0))
        })
        .collect();
    let long = one_path(&long);
    run("long lines", budget, |p| {
        stroke_path(p, &long, stroke(2.0, LineCap::Butt));
    });
    let mut wave = PathBuilder::new();
    for row in 0..12 {
        let base = 30.0 + row as f32 * 46.0;
        wave.move_to(Point::new(4.0, base));
        for i in 1..260 {
            let y = base + if i % 2 == 0 { -14.0 } else { 14.0 };
            wave.line_to(Point::new(4.0 + i as f32 * 3.0, y));
        }
    }
    let wave = wave.build();
    run("polylines", budget, |p| {
        stroke_path(p, &wave, stroke(1.5, LineCap::Round));
    });
    let mut curves = PathBuilder::new();
    for i in 0..80 {
        let c = Point::new(50.0 + (i % 10) as f32 * 76.0, 50.0 + (i / 10) as f32 * 70.0);
        curves.circle(c, 30.0);
    }
    let curves = curves.build();
    run("curves", budget, |p| {
        stroke_path(p, &curves, stroke(3.0, LineCap::Round));
    });
    // Wide spans, where only the two ends of each row need working out.
    let mut discs = PathBuilder::new();
    for i in 0..12 {
        let c = Point::new(
            100.0 + (i % 4) as f32 * 200.0,
            100.0 + (i / 4) as f32 * 200.0,
        );
        discs.circle(c, 95.0);
    }
    let discs = discs.build();
    run("wide fills", budget, |p| {
        fill_path(p, &discs, Fill::new(ink));
    });
}
