//! Run with --widget meeting --compact --light --snapshot FILE or --proof meeting for all four.
#[path = "gallery/sheet.rs"]
mod sheet;
use rusty_gui::{Availability, Meeting, SimpleDate, prelude::*};
#[allow(clippy::type_complexity)]
pub(crate) const SAMPLES: &[(&str, fn() -> Box<dyn Widget>)] =
    &[("trim", trim), ("meeting", meeting)];
fn meeting() -> Box<dyn Widget> {
    let day = SimpleDate::new(2026, 5, 4).unwrap();
    let busy = |a, b| Meeting::new("event", "Busy", day, a, b).unwrap();
    Box::new(Availability::new(day, &[]).with_duration(45).with_people([
        ("Mira", vec![busy(540, 585), busy(780, 840)]),
        ("Leon", vec![busy(600, 630), busy(780, 870)]),
        ("Sol", vec![busy(675, 720), busy(915, 955)]),
        ("Nina", vec![]),
        ("Lucia Marin Navarro", vec![busy(600, 630)]),
    ]))
}

#[allow(dead_code)] // Also included as a gallery section.
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args().skip(1);
    if args.next().as_deref() == Some("--proof") {
        let name = args.next().ok_or("Supply a sample name")?;
        if !SAMPLES.iter().any(|(n, _)| *n == name) {
            return Err("Unknown sample".into());
        }
        std::fs::create_dir_all(".private/evidence")?;
        for (i, flags) in [
            vec![],
            vec!["--light"],
            vec!["--compact"],
            vec!["--compact", "--light"],
        ]
        .iter()
        .enumerate()
        {
            if !std::process::Command::new(std::env::current_exe()?)
                .args([
                    "--widget",
                    &name,
                    "--snapshot",
                    &format!(".private/evidence/{name}{i}.png"),
                ])
                .args(flags)
                .status()?
                .success()
            {
                return Err("Render failed".into());
            }
        }
        return Ok(());
    }
    sheet::run("Studio", SAMPLES)
}

fn trim() -> Box<dyn Widget> {
    Box::new(
        Column::new()
            .push(Text::new("Field recording   /   2:00").weight(FontWeight::SemiBold))
            .push_sized(
                RangeSlider::new(0., 120., 24., 92.)
                    .with_label("Recording")
                    .with_format(|v| format!("{}:{:02}", v as u32 / 60, v as u32 % 60))
                    .with_min_gap(1.)
                    .with_histogram((0..84).map(|i| {
                        let x = i as f32;
                        0.08 + (x * 0.17).sin().abs() * (0.52 + 0.46 * (x * 1.76).cos())
                    }))
                    .with_markers([12., 24., 56., 92., 108.]),
                Sizing::new(Length::Fill, Length::Shrink),
            )
            .push(Text::new("Tap a cue or drag either end to trim.")),
    )
}
