//! Run with --widget group-schedule --compact --light --snapshot FILE or --proof group-schedule for all four.
#[path = "gallery/sheet.rs"]
mod sheet;
use rusty_gui::{Availability, Meeting, SimpleDate, prelude::*};
#[allow(clippy::type_complexity)]
pub(crate) const SAMPLES: &[(&str, fn() -> Box<dyn Widget>)] = &[
    ("trim-range", trim),
    ("shortcut", shortcut),
    ("permissions", permissions),
    ("repeat", repeat),
    ("contrast", contrast),
    ("group-schedule", meeting),
];
fn meeting() -> Box<dyn Widget> {
    let Some(day) = SimpleDate::new(2026, 5, 4) else {
        return Box::new(Text::new("Invalid day"));
    };
    let busy = |times: &[(u16, u16)]| {
        times
            .iter()
            .filter_map(|&(a, b)| Meeting::new("event", "Busy", day, a, b))
            .collect::<Vec<_>>()
    };
    Box::new(Availability::new(day, &[]).with_duration(45).with_people([
        ("Mira", busy(&[(540, 585), (780, 840)])),
        ("Leon", busy(&[(600, 630), (780, 870)])),
        ("Sol", busy(&[(675, 720), (915, 955)])),
        ("Nina", vec![]),
        ("Lucia Marin Navarro", busy(&[(600, 630)])),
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
                    .with_kept_length(true)
                    .with_named_markers([
                        (12., "Birdsong"),
                        (24., "Footsteps"),
                        (56., "Wind in the reeds"),
                        (92., "Boat leaves"),
                        (108., "Quiet"),
                    ]),
                Sizing::new(Length::Fill, Length::Shrink),
            )
            .push(Text::new("Tap a cue or drag either end to trim.")),
    )
}
fn shortcut() -> Box<dyn Widget> {
    let mut recorder = ShortcutRecorder::new(
        "Show outline for all open chapters",
        rusty_gui::input::Keystroke::parse("secondary-shift-o").ok(),
    )
    .with_suggestions(
        ["secondary-o", "alt-shift-o", "f6"]
            .into_iter()
            .filter_map(|k| rusty_gui::input::Keystroke::parse(k).ok()),
    );
    recorder.set_conflict(Some("Used by Open recent chapter"));
    Box::new(recorder)
}
fn permissions() -> Box<dyn Widget> {
    Box::new(
        PermissionMatrix::new(
            ["Guest", "Editor", "Owner"],
            [
                "Read",
                "Add notes",
                "Edit shared chapters",
                "Invite others",
                "Delete",
            ],
        )
        .with_grant(0, 0, true)
        .with_grant(1, 0, true)
        .with_grant(1, 1, true)
        .with_grant(1, 2, true)
        .with_grant(2, 0, true)
        .with_grant(2, 1, true)
        .with_grant(2, 2, true)
        .with_grant(2, 3, true)
        .with_grant(2, 4, true)
        .with_lock_reason(2, 4, "An owner must be able to delete the document.")
        .with_lock_reason(0, 4, "Guests cannot delete documents."),
    )
}
fn repeat() -> Box<dyn Widget> {
    let start = SimpleDate {
        year: 2026,
        month: 6,
        day: 17,
    };
    Box::new(RepeatEditor::new().with_start(start).with_rule(RepeatRule {
        frequency: Frequency::Weekly,
        interval: 2,
        days: [true, false, true, false, true, false, false],
        end: RepeatEnd::Until(SimpleDate {
            year: 2026,
            month: 9,
            day: 30,
        }),
        ..RepeatRule::default()
    }))
}
fn contrast() -> Box<dyn Widget> {
    Box::new({
        let palette = Theme::default_light().palette;
        Column::new()
            .push(Text::new("Caption color").weight(FontWeight::SemiBold))
            .push_sized(
                ColorPicker::new(palette.accent_ink)
                    .with_label("Caption color")
                    .with_contrast_against(palette.surface),
                Sizing::new(Length::Fill, Length::Shrink),
            )
    })
}
