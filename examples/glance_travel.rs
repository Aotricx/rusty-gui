//! Navigation and other cards about places, each in three sizes and once with an old reading.
//!
//! Run live, all of them or one with `--widget NAME`. `--snapshot FILE` with `--light`,
//! `--compact`, `--width N` and `--at MS` renders an audited 2x picture. `--film FOLDER` with
//! `--light` writes the pictures of six seconds on the way through a turn, thirty a second.
use rusty_gui::{platform::headless::HeadlessHost, prelude::*};

#[path = "gallery/glance.rs"]
mod glance;
#[path = "gallery/sheet.rs"]
mod sheet;

/// The arrow goes through a turn, and the map turns with it.
fn film(folder: &str, theme: Theme) -> Result<(), Box<dyn std::error::Error>> {
    std::fs::create_dir_all(folder)?;
    let card = glance::travel::navigation()
        .with_size(GlanceSize::Large)
        .with_heading_up(true)
        .with_fix_interval(500.)
        .with_progress(640.);
    let edge = theme.spacing.s8;
    let size = GlanceSize::Large.ideal_size();
    let [w, h] = [size.width, size.height].map(|v| (v + edge * 2.) as u32);
    let mut host = HeadlessHost::new(card, theme, w, h, 2., false).with_padding(Insets::all(edge));
    host.layout();
    for frame in 0..180_u32 {
        // A new position twice a second, a little slower near the turn.
        if frame % 15 == 0 && frame < 165 {
            let t = (frame + 15) as f32 / 165.;
            let far = 640. + 170. * t;
            host.widget.set_progress(far);
            let left = 710. - (far - 610.);
            let minutes = (left / 180.).ceil();
            host.widget.set_summary(
                format!("{minutes} min"),
                format!(
                    "{} m  \u{b7}  {}",
                    (left / 10.).round() * 10.,
                    glance::travel::clock(10, 42)
                ),
            );
            let slow = (1. - (far - 730.).abs() / 60.).max(0.);
            let speed = 27. - 11. * slow;
            host.widget
                .set_speed(Some((format!("{speed:.0}"), "km/h".into())));
        }
        host.layout();
        host.step_tick(1000. / 30.);
        host.render_to_png(format!("{folder}/{frame:04}.png"))?;
    }
    Ok(())
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<_> = std::env::args().collect();
    if let Some(at) = args.iter().position(|a| a == "--film") {
        let folder = args.get(at + 1).ok_or("--film needs a folder")?;
        let theme = if args.iter().any(|a| a == "--light") {
            Theme::default_light()
        } else {
            Theme::default_dark()
        };
        return film(folder, theme);
    }
    // The board and a margin on both sides.
    let all = [glance::travel::SAMPLES, glance::travel::MOMENTS].concat();
    let one = args.iter().any(|a| a == "--widget");
    let boards = glance::boards(if one { &all } else { glance::travel::SAMPLES });
    sheet::run_wide("Glance", &boards, 748)
}
