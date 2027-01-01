//! Interactive scene, or run with --snapshot FILE [--light] [--large].
#[path = "common/plate.rs"]
mod plate;
#[path = "common/responsive.rs"]
mod responsive;
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let large = std::env::args().any(|s| s == "--large");
    responsive::show("3D view", (800, 560), |_, _| {
        let sample: Box<dyn rusty_gui::Widget> = if let Some(mode) =
            std::env::args().find(|s| matches!(s.as_str(), "--section" | "--changes" | "--handles"))
        {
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
