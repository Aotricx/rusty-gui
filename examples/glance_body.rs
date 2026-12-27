//! Cards about the body, each in three sizes and once with an old reading.
//!
//! Run live, all of them or one with `--widget NAME`. `--snapshot FILE` with `--light`,
//! `--compact`, `--width N` and `--at MS` renders an audited 2x picture. `--film FOLDER` with
//! `--light` and `--medium` writes six seconds from rest to a hard effort, thirty pictures a second.
use rusty_gui::{platform::headless::HeadlessHost, prelude::*};

#[path = "gallery/glance.rs"]
mod glance;
#[path = "gallery/sheet.rs"]
mod sheet;

/// Somebody sets off: the rate climbs from rest to a hard effort, and beats and color follow it.
fn film(folder: &str, size: GlanceSize, theme: Theme) -> Result<(), Box<dyn std::error::Error>> {
    std::fs::create_dir_all(folder)?;
    // The rate at a moment: a second of rest, the climb, and a second at the top.
    let rate = |t: f32| {
        let part = ((t - 1.) / 4.).clamp(0., 1.);
        62. + 94. * part * part * (3. - 2. * part)
    };
    // The line runs a little behind the beats, so the film begins with those of the time before.
    let card = glance::body::heart(size).with_beats([970.; 6]);
    let edge = theme.spacing.s8;
    let room = size.ideal_size();
    let [w, h] = [room.width, room.height].map(|v| (v + edge * 2.) as u32);
    let mut host = HeadlessHost::new(card, theme, w, h, 2., false).with_padding(Insets::all(edge));
    host.layout();
    let (mut next, mut last) = (0., 0.);
    for frame in 0..180_u32 {
        let t = frame as f32 / 30.;
        while next <= t + 1. {
            let interval = 60. / rate(next);
            host.widget.beat(interval * 1000.);
            next += interval;
        }
        if t - last >= 0.2 || frame == 0 {
            host.widget.set_bpm(rate(t).round() as u16);
            last = t;
        }
        host.layout();
        host.step_tick(1000. / 30.);
        host.render_to_png(format!("{folder}/{frame:04}.png"))?;
    }
    Ok(())
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<_> = std::env::args().collect();
    let has = |name: &str| args.iter().any(|a| a == name);
    if let Some(at) = args.iter().position(|a| a == "--film") {
        let folder = args.get(at + 1).ok_or("--film needs a folder")?;
        let theme = if has("--light") {
            Theme::default_light()
        } else {
            Theme::default_dark()
        };
        let size = if has("--medium") {
            GlanceSize::Medium
        } else {
            GlanceSize::Large
        };
        return film(folder, size, theme);
    }
    // The board and a margin on both sides.
    let all = [glance::body::SAMPLES, glance::body::MOMENTS].concat();
    let one = std::env::args().any(|a| a == "--widget");
    let boards = glance::boards(if one { &all } else { glance::body::SAMPLES });
    sheet::run_wide("Glance", &boards, 748)
}
