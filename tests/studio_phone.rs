//! The live examples, with the same gutter as the compact gallery.
#[path = "../examples/studio.rs"]
mod studio;
use rusty_gui::{platform::headless::HeadlessHost, *};
type Phone = HeadlessHost<Box<dyn Widget>>;

fn phone(widget: Box<dyn Widget>, width: u32, theme: Theme) -> Phone {
    let pad = theme.spacing.s3;
    let mut h = Phone::new(widget, theme, width, 800, 2., true).with_padding(Insets::all(pad));
    let size = h.widget.measure(
        Constraints::loose(Size::new(width as f32 - 2. * pad, f32::INFINITY)),
        &h.context(),
    );
    h.height = (size.height + 2. * pad).ceil() as u32;
    h.layout();
    h
}

#[test]
fn every_studio_sample_fits_phone_text() {
    for width in [320, 390] {
        for theme in [Theme::default_light(), Theme::default_dark()] {
            let examples = studio::SAMPLES.iter().map(|&(name, make)| (name, make()));
            for (name, widget) in examples.chain(cases()) {
                let mut h = phone(widget, width, theme.clone().with_text_scale(2.));
                assert!(h.audit().is_empty(), "{name} {width} {:?}", h.audit());
                if matches!(
                    name,
                    "shortcut"
                        | "repeat"
                        | "monthly"
                        | "long-keys"
                        | "group-schedule"
                        | "review-rule"
                ) {
                    for cmd in &h.record_scene().commands {
                        if let scene::Primitive::TextRun(run) = &cmd.primitive {
                            assert!(!run.text.contains('…'), "{name} at {width}: {}", run.text);
                        }
                    }
                }
                if name == "shortcut" {
                    let tree = h.accessibility_tree();
                    let record = tree.find_by_name("Record shortcut").unwrap().bounds;
                    let clear = tree.find_by_name("Clear shortcut").unwrap().bounds;
                    assert!(record.bottom() + h.theme.spacing.touch_gap <= clear.y);
                }
            }
        }
    }
}

fn cases() -> Vec<(&'static str, Box<dyn Widget>)> {
    let mut recorder = ShortcutRecorder::new(
        "Inhaltsverzeichnis einblenden",
        input::Keystroke::parse("secondary-alt-shift-o").ok(),
    )
    .with_suggestions(
        [
            "secondary-shift-o",
            "alt-shift-o",
            "f6",
            "secondary-alt-shift-o",
        ]
        .into_iter()
        .filter_map(|s| input::Keystroke::parse(s).ok()),
    );
    recorder.set_conflict(Some("Bereits für Kapitelübersicht verwendet"));
    let day = SimpleDate::new(2026, 6, 17).unwrap();
    let busy = Meeting::new("one", "Busy", day, 540, 1020).unwrap();
    vec![
        ("long-keys", Box::new(recorder)),
        ("no-keys", Box::new(ShortcutRecorder::new("Search", None))),
        (
            "long-roles",
            Box::new(
                PermissionMatrix::new(
                    ["Projektleitung", "Mitarbeitende"],
                    [
                        "Bearbeitungsrechte verwalten",
                        "Neue Mitglieder einladen",
                        "Lesen",
                    ],
                )
                .with_grant(0, 0, true)
                .with_grant(0, 1, true)
                .with_grant(1, 2, true)
                .with_lock_reason(0, 0, "Nur für die Projektleitung"),
            ),
        ),
        (
            "no-roles",
            Box::new(PermissionMatrix::new(
                Vec::<String>::new(),
                Vec::<String>::new(),
            )),
        ),
        (
            "monthly",
            Box::new(RepeatEditor::new().with_start(day).with_rule(RepeatRule {
                frequency: Frequency::MonthlyWeekday,
                interval: 2,
                end: RepeatEnd::After(12),
                ..RepeatRule::default()
            })),
        ),
        ("once", Box::new(RepeatEditor::new().with_start(day))),
        (
            "all-busy",
            Box::new(
                Availability::new(day, &[]).with_people([("Charlotta Wintergarten", vec![busy])]),
            ),
        ),
        (
            "all-free",
            Box::new(Availability::new(day, &[]).with_people([("Alexander Morgenstern", vec![])])),
        ),
        (
            "no-cues",
            Box::new(
                RangeSlider::new(0., 120., 0., 120.)
                    .with_label("Aufzeichnung")
                    .with_kept_length(true),
            ),
        ),
        (
            "low-contrast",
            Box::new(ColorPicker::new(Color::WHITE).with_contrast_against(Color::WHITE)),
        ),
    ]
}

#[test]
#[ignore = "Render phone evidence at double text size"]
fn inspect_studio_phones() {
    std::fs::create_dir_all(".private/evidence").unwrap();
    for (tone, theme) in [
        ("dark", Theme::default_dark()),
        ("light", Theme::default_light()),
    ] {
        for width in [320, 390] {
            let examples = studio::SAMPLES.iter().map(|&(name, make)| (name, make()));
            for (name, widget) in examples.chain(cases()) {
                let mut h = phone(widget, width, theme.clone().with_text_scale(2.));
                h.render_to_png(format!(".private/evidence/phone-{name}-{width}-{tone}.png"))
                    .unwrap();
            }
        }
    }
}

fn touch<W: Widget>(h: &mut HeadlessHost<W>, label: &str) {
    let pos = h
        .accessibility_tree()
        .find_by_name(label)
        .unwrap_or_else(|| panic!("Missing {label}"))
        .bounds
        .center();
    assert!(h.viewport().contains(pos), "{label} at {pos:?}");
    for phase in [TouchPhase::Started, TouchPhase::Ended] {
        h.dispatch(&Event::Touch { id: 1, phase, pos });
    }
    // A scroller holds the press highlight briefly before delivering a release.
    h.step_tick(240.);
    h.layout();
}

#[test]
fn recording_and_cancelling_on_a_small_phone_needs_no_keyboard() {
    let theme = Theme::default_dark().with_text_scale(2.);
    let pad = theme.spacing.s3;
    let mut h = HeadlessHost::new(
        Scrollable::new(ShortcutRecorder::new("Kapitelübersicht", None)),
        theme,
        320,
        640,
        2.,
        true,
    )
    .with_padding(Insets::all(pad));
    touch(&mut h, "Record shortcut");
    assert!(h.widget.child.recording());
    touch(&mut h, "Cancel");
    assert!(!h.widget.child.recording());
    assert!(h.audit().is_empty(), "{:?}", h.audit());
}

#[test]
fn larger_text_keeps_end_options_reachable_by_touch() {
    let theme = Theme::default_light().with_text_scale(2.);
    let pad = theme.spacing.s3;
    let mut h = HeadlessHost::new(
        RepeatEditor::new().with_frequency("Daily"),
        theme,
        320,
        800,
        2.,
        true,
    )
    .with_padding(Insets::all(pad));
    touch(&mut h, "Ends");
    assert!(h.widget.is_open());
    touch(&mut h, "After");
    assert_eq!(h.widget.value().end, RepeatEnd::After(2));
    touch(&mut h, "Increase count");
    assert_eq!(h.widget.value().end, RepeatEnd::After(3));
    assert!(h.audit().is_empty(), "{:?}", h.audit());
}

#[test]
fn changing_one_rule_updates_the_form_and_the_table() {
    let make = studio::SAMPLES
        .iter()
        .find(|(name, _)| *name == "review-rule")
        .unwrap()
        .1;
    let mut h = phone(make(), 390, Theme::default_light());
    h.height += 300;
    let shows = |h: &mut Phone, label: &str| h.accessibility_tree().find_by_name(label).is_some();
    assert!(shows(&mut h, "Follow-up note"));
    assert!(shows(&mut h, "Matches · 2"));
    touch(&mut h, "Status · Value 1");
    touch(&mut h, "Closed");
    assert!(!shows(&mut h, "Follow-up note"));
    assert!(shows(&mut h, "Matches · 1"));
    touch(&mut h, "Undo");
    assert!(shows(&mut h, "Follow-up note"));
    assert!(shows(&mut h, "Matches · 2"));
}
