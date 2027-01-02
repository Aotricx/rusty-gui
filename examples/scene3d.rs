//! Interactive scene, or run with --snapshot FILE [--light] [--large].
#[path = "common/plate.rs"]
mod plate;
#[path = "common/responsive.rs"]
mod responsive;
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let large = std::env::args().any(|s| s == "--large");
    responsive::show("3D view", (800, 560), |_, _| {
        let sample: Box<dyn rusty_gui::Widget> = if let Some(mode) = std::env::args().find(|s| {
            matches!(
                s.as_str(),
                "--section" | "--changes" | "--handles" | "--color"
            )
        }) {
            Box::new(plate::demo(large, &mode[2..]))
        } else {
            Box::new(plate::sample(large))
        };
        rusty_gui::WindowRoot::new(sample)
    })
}

#[cfg(test)]
#[test]
#[ignore = "manual optimized timing run"]
fn turn_plate() {
    use rusty_gui::{platform::headless::HeadlessHost, prelude::*};
    use std::time::Instant;
    let start = Instant::now();
    let mut scene = Scene3d::new("Plate");
    scene.set_mesh(0, plate::plate(40, 40, 0.56, true));
    assert_eq!(
        scene.objects().filter(|t| t.kind == Kind3d::Face).count(),
        12806
    );
    let mut host = HeadlessHost::new(scene, Theme::default_light(), 800, 560, 2., false);
    host.render();
    println!("First image {:?}", start.elapsed());
    let mut samples = vec![];
    let mut picks = vec![];
    for i in 0..30 {
        let mut c = host.widget.camera();
        c.orbit(c.target, 0.025, 0.);
        let start = Instant::now();
        host.widget.set_camera(c);
        host.render();
        samples.push(start.elapsed());
        for j in 0..10 {
            let p = Point::new(320. + i as f32 * 5., 230. + j as f32 * 10.);
            let start = Instant::now();
            std::hint::black_box(host.widget.pick(p, false));
            picks.push(start.elapsed());
        }
    }
    samples.sort();
    picks.sort();
    println!(
        "Turn median {:?} p95 {:?}, pick median {:?} p95 {:?}",
        samples[15], samples[28], picks[150], picks[284]
    );
    if let Ok(stats) = std::fs::read_to_string("/proc/self/status") {
        if let Some(line) = stats.lines().find(|s| s.starts_with("VmHWM:")) {
            println!("{line}")
        }
    }
}

#[cfg(any(target_os = "macos", target_os = "linux", windows))]
#[test]
#[ignore = "requires a graphics device or the explicit test driver"]
fn native_plate() {
    use rusty_gui::{platform::headless::HeadlessHost, prelude::*};
    use std::time::Instant;
    let start = Instant::now();
    let mut scene = Scene3d::new("Plate");
    scene.set_mesh(0, plate::plate(40, 40, 0.56, true));
    let theme = Theme::default_light();
    let mut host = HeadlessHost::new(scene, theme.clone(), 800, 560, 2., false);
    host.layout();
    let draw = |s: &Scene3d, theme: &Theme| {
        let (backend, picture) = s
            .render_offscreen(theme, 2.)
            .unwrap_or_else(|| panic!("no image"));
        assert_ne!(backend, Backend3d::Software);
        picture
    };
    let _first = draw(&host.widget, &theme);
    println!("First picture {:?}", start.elapsed());
    let mut turns = vec![];
    let mut picks = vec![];
    for _ in 0..30 {
        let mut c = host.widget.camera();
        c.orbit(c.target, 0.025, 0.);
        let start = Instant::now();
        host.widget.set_camera(c);
        std::hint::black_box(draw(&host.widget, &theme));
        turns.push(start.elapsed());
        for j in 0..10 {
            let start = Instant::now();
            std::hint::black_box(
                host.widget
                    .pick(Point::new(350. + j as f32 * 8., 270.), false),
            );
            picks.push(start.elapsed());
        }
    }
    turns.sort();
    picks.sort();
    println!(
        "Turn median {:?} p95 {:?}, pick median {:?} p95 {:?}",
        turns[15], turns[28], picks[150], picks[284]
    );
    host.widget.set_mesh(0, plate::plate(3, 2, 0.56, false));
    host.widget.fit();
    host.widget.set_grid(true);
    host.widget.set_edges(true, true);
    for mode in 0..3 {
        if mode == 1 {
            host.widget
                .set_cut(Some(
                    Plane3d::new([0.; 3], [0., 0., 1.]).unwrap_or_else(|e| panic!("{e}")),
                ))
                .unwrap_or_else(|e| panic!("{e}"));
        }
        if mode == 2 {
            host.widget
                .set_material(0, Material3d::Removed)
                .unwrap_or_else(|e| panic!("{e}"));
        }
        for palette in [&theme, &Theme::default_dark()] {
            let gpu = draw(&host.widget, palette);
            let cpu = host
                .widget
                .render_software(palette, 2.)
                .unwrap_or_else(|| panic!("software"));
            let error = gpu
                .rgba()
                .iter()
                .zip(cpu.rgba())
                .map(|(a, b)| a.abs_diff(*b) as f64)
                .sum::<f64>()
                / cpu.rgba().len() as f64;
            println!("mode {mode} {:?} mean absolute error {error}", palette.mode);
            assert!(error < 4.);
        }
    }
}
