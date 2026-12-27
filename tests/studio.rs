//! Studio controls under mouse, keyboard and touch.
use rusty_gui::{platform::headless::HeadlessHost, *};

fn exercise<W: Widget>(make: impl Fn() -> W, check: impl Fn(&mut HeadlessHost<W>, bool)) {
    for mut theme in [Theme::default_light(), Theme::default_dark()] {
        for (width, touch) in [(560, false), (320, true), (390, true)] {
            theme.motion.reduced = touch;
            theme.spacing = Spacing::for_density(if width == 320 {
                Density::Compact
            } else {
                Density::Comfortable
            });
            let mut h = HeadlessHost::new(make(), theme.clone(), width, 1000, 2., touch);
            assert!(h.audit().is_empty(), "{:?}", h.audit());
            check(&mut h, touch);
            assert!(h.audit().is_empty(), "{:?}", h.audit());
            assert!(
                !h.is_tick_armed(),
                "width {width}, tick requested by widget: {}",
                h.widget.wants_tick()
            );
        }
    }
}
fn press<W: Widget>(h: &mut HeadlessHost<W>, touch: bool, name: &str) {
    let tree = h.accessibility_tree();
    let pos = tree
        .find_by_name(name)
        .unwrap_or_else(|| {
            panic!(
                "missing {name}: {:?}",
                tree.iter().map(|n| &n.label).collect::<Vec<_>>()
            )
        })
        .bounds
        .center();
    tap(h, touch, pos);
}
fn tap<W: Widget>(h: &mut HeadlessHost<W>, touch: bool, pos: Point) {
    let button = MouseButton::Left;
    let modifiers = Modifiers::default();
    for e in [
        Event::PointerDown {
            pos,
            button,
            modifiers,
        },
        Event::PointerUp {
            pos,
            button,
            modifiers,
        },
    ] {
        if touch {
            h.dispatch_pointer(&e, PointerInfo::new(1, PointerKind::Touch));
        } else {
            h.dispatch(&e);
        }
    }
}
#[test]
fn common_times_exclude_each_persons_busy_hours() {
    let day = SimpleDate::new(2026, 5, 4).unwrap();
    let busy = |start| Meeting::new("a", "Private", day, start, start + 30).unwrap();
    exercise(
        || {
            Availability::new(day, &[])
                .with_hours(540, 660)
                .with_people([("Kai", vec![busy(540)]), ("Rue", vec![busy(570)])])
        },
        |h, t| {
            assert_eq!(h.widget.openings(), [600..630, 630..660]);
            press(h, t, &locale::current().minutes(600));
            assert_eq!(h.widget.take_selection(), Some(600..630));
            h.press_key(Key::ArrowDown);
            h.press_key(Key::Enter);
            assert_eq!(h.widget.take_selection(), Some(630..660));
            h.widget
                .update(day, &[Meeting::new("b", "Busy", day, 540, 660).unwrap()]);
            assert!(h.widget.openings().is_empty());
            h.widget.update(day, &[]);
            assert_eq!(h.widget.openings().len(), 4);
        },
    );
}
#[test]
fn every_gap_fitting_a_group_meeting_has_a_suggestion() {
    let day = SimpleDate::new(2026, 5, 4).unwrap();
    let busy = |a, b| Meeting::new("event", "Busy", day, a, b).unwrap();
    let group = Availability::new(day, &[]).with_duration(45).with_people([
        ("Mira", vec![busy(540, 585), busy(780, 840)]),
        ("Leon", vec![busy(600, 630), busy(780, 870)]),
        ("Sol", vec![busy(675, 720), busy(915, 955)]),
        ("Nina", vec![]),
        ("Lucia Marin Navarro", vec![busy(600, 630)]),
    ]);
    let slots = group.openings();
    assert_eq!(slots, [630..675, 720..765, 870..915, 960..1005]);
    let group = group
        .with_exact_starts(true)
        .with_duration(15)
        .with_start_step(30);
    let slots = group.openings();
    assert!(slots.contains(&(955..970)) && slots.contains(&(990..1005)));
    assert!(slots.windows(2).all(|p| p[0].end <= p[1].start));
}
#[test]
fn trim_on_cues_then_fine_tune_the_cut() {
    exercise(
        || {
            RangeSlider::new(0., 100., 0., 100.)
                .with_label("Clip")
                .with_markers([75., 25., 25., f32::NAN])
        },
        |h, t| {
            let r = h
                .accessibility_tree()
                .find_by_name("Clip, from")
                .unwrap()
                .bounds;
            let pos = Point::new(r.x + r.width * 0.25, r.y + h.context().theme.spacing.s3);
            tap(h, t, pos);
            assert_eq!(h.widget.range(), (25., 100.));
            h.press_key(Key::ArrowRight);
            assert_eq!(h.widget.range(), (26., 100.));
            h.press_key(Key::Tab);
            h.press_key(Key::PageDown);
            assert_eq!(h.widget.range(), (26., 75.));
            assert!(h.widget.take_changed());
        },
    );
    assert_eq!(
        RangeSlider::new(0., 1., 0., 1.).with_markers([]).range(),
        (0., 1.)
    );
}
#[test]
fn trim_announces_the_kept_length_and_the_current_cue() {
    exercise(
        || {
            RangeSlider::new(0., 120., 24., 92.)
                .with_label("Clip")
                .with_named_markers([(24., "Arrival"), (92., "Close")])
                .with_kept_length(true)
        },
        |h, t| {
            let r = h
                .accessibility_tree()
                .find_by_name("Clip, from")
                .unwrap()
                .bounds;
            let pos = Point::new(r.x + r.width * 0.2, r.y + 12.);
            assert!(h.dispatch(&Event::PointerMove(pos)).needs_repaint);
            tap(h, t, pos);
            let tree = h.accessibility_tree();
            let handle = tree.find_by_name("Clip, from").unwrap();
            assert!(handle.description.as_deref().unwrap().contains("68 kept"));
            assert!(
                matches!(&handle.value,Some(AccessValue::Number{text:Some(v),..}) if v.contains("Arrival"))
            );
            h.press_key(Key::ArrowRight);
            assert!(
                h.accessibility_tree()
                    .find_by_name("Clip, from")
                    .unwrap()
                    .description
                    .as_deref()
                    .unwrap()
                    .contains("67 kept")
            );
        },
    );
}
#[test]
fn shortcut_is_local_until_the_host_accepts_it() {
    exercise(
        || ShortcutRecorder::new("Show outline", None),
        |h, t| {
            press(h, t, "Record shortcut");
            assert!(h.widget.recording());
            h.press_key(Key::Escape);
            assert!(!h.widget.recording());
            h.press_key(Key::Enter);
            let stroke = input::Keystroke::parse("ctrl-shift-o").unwrap();
            h.dispatch(&Event::KeyDown {
                key: stroke.key,
                modifiers: stroke.modifiers,
                keypad: false,
            });
            assert_eq!(h.widget.value(), Some(stroke));
            press(h, t, "Clear shortcut");
            assert_eq!(h.widget.value(), None);
            press(h, t, "Record shortcut");
            h.press_key(Key::Tab);
            assert!(!h.widget.recording());
        },
    );
}
#[test]
fn suggested_shortcuts_work_without_a_physical_keyboard() {
    let stroke = input::Keystroke::parse("secondary-shift-o").unwrap();
    exercise(
        || ShortcutRecorder::new("Outline", None).with_suggestions([stroke]),
        |h, t| {
            press(h, t, &stroke.display(input::Os::current()));
            assert_eq!(h.widget.value(), Some(stroke));
            assert!(h.widget.take_changed());
            assert!(!h.widget.take_changed());
        },
    );
}
#[test]
fn permission_changes_are_scoped_to_one_role_and_respect_locks() {
    exercise(
        || {
            PermissionMatrix::new(["Reader", "Editor"], ["Read", "Edit", "Invite"])
                .with_grant(0, 0, true)
                .with_lock(0, 0)
        },
        |h, t| {
            press(h, t, "Reader, Read");
            assert_eq!(h.widget.granted(0, 0), Some(true));
            press(h, t, "Editor, Edit");
            assert_eq!(h.widget.granted(1, 1), Some(true));
            h.press_key(Key::Enter);
            assert_eq!(h.widget.granted(1, 1), Some(false));
            assert_eq!(h.widget.granted(0, 1), Some(false));
        },
    );
    exercise(
        || PermissionMatrix::new(["Reader"], Vec::<String>::new()),
        |h, _| assert_eq!(h.widget.granted(0, 0), None),
    );
}

#[test]
fn recorder_protects_typing_and_announces_host_conflicts() {
    let default = input::Keystroke::parse("secondary-s").unwrap();
    exercise(
        || ShortcutRecorder::new("Save", None),
        |h, t| {
            h.widget.set_value(Some(default));
            assert!(!h.widget.take_changed());
            h.widget.set_conflict(Some("Used by Search"));
            let tree = h.accessibility_tree();
            assert_eq!(
                tree.find_by_name("Used by Search").unwrap().live,
                LivePoliteness::Assertive
            );
            press(h, t, "Record shortcut");
            h.press_key(Key::Character('s'));
            assert!(
                h.accessibility_tree()
                    .find_by_name("Add Ctrl, Alt or Cmd")
                    .is_some()
            );
            assert_eq!(h.widget.value(), Some(default));
            assert!(!h.widget.take_changed());
            h.press_key(Key::function(6));
            assert!(h.widget.take_changed());
            assert_eq!(h.widget.value().unwrap().key, Key::function(6));
            assert!(
                h.accessibility_tree()
                    .find_by_name("Used by Search")
                    .is_none()
            );
        },
    );
    exercise(
        || ShortcutRecorder::new("Tool", None).with_plain_keys(true),
        |h, t| {
            press(h, t, "Record shortcut");
            h.press_key(Key::Character('v'));
            assert_eq!(h.widget.value().unwrap().key, Key::Character('v'));
        },
    );
}
#[test]
fn weekly_rule_is_readable_and_never_silently_loses_days() {
    exercise(
        || RepeatEditor::new().with_weekdays([0, 2]),
        |h, t| {
            assert_eq!(h.widget.summary(), "Every week on Monday and Wednesday");
            for day in ["Sunday", "Saturday"] {
                let bounds = h.accessibility_tree().find_by_name(day).unwrap().bounds;
                assert!(
                    bounds.x >= 0. && bounds.right() <= h.width as f32,
                    "{day} off screen: {bounds:?}"
                );
            }
            press(h, t, "Tuesday");
            press(h, t, "Increase interval");
            assert_eq!(
                h.widget.summary(),
                "Every 2 weeks on Monday, Tuesday and Wednesday"
            );
            h.press_key(Key::Enter);
            assert_eq!(h.widget.interval(), 3);
            if t {
                press(h, t, "Frequency");
            }
            press(h, t, "Never");
            assert_eq!(h.widget.summary(), "Does not repeat");
            if t {
                press(h, t, "Frequency");
            }
            press(h, t, "Weekly");
            h.step_tick(240.);
            assert_eq!(h.widget.weekdays().collect::<Vec<_>>(), [0, 1, 2]);
        },
    );
    exercise(
        || RepeatEditor::new().with_weekdays(0..7),
        |h, t| {
            if t {
                press(h, t, "Frequency");
            }
            press(h, t, "Daily");
            h.step_tick(240.);
            assert_eq!(h.widget.summary(), "Every day");
        },
    );
}
#[test]
fn locks_explain_the_policy_and_bulk_changes_skip_them() {
    exercise(
        || {
            PermissionMatrix::new(["Guest", "Editor"], ["Read", "Invite", "Edit"]).with_lock_reason(
                0,
                1,
                "Only editors can invite",
            )
        },
        |h, t| {
            let why = "Only editors can invite";
            let tree = h.accessibility_tree();
            assert!(
                tree.find_by_name("Guest, Invite")
                    .unwrap()
                    .description
                    .as_deref()
                    .unwrap()
                    .contains(why)
            );
            press(h, t, "Guest, Invite");
            assert_eq!(
                h.accessibility_tree()
                    .find_by_name(why)
                    .unwrap()
                    .access_role,
                AccessRole::Tooltip
            );
            press(h, t, "Guest");
            press(h, t, "Allow all for Guest");
            assert_eq!(h.widget.granted(0, 1), Some(false));
            assert_eq!(h.widget.granted(0, 2), Some(true));
            assert_eq!(h.widget.granted(1, 2), Some(false));
            press(h, t, "Guest");
            press(h, t, "Allow none for Guest");
            assert_eq!(h.widget.granted(0, 2), Some(false));
        },
    );
}

#[test]
fn recurring_calendar_dates_anchor_month_ends_and_leap_years_without_clock_math() {
    let date = |s: &str| SimpleDate::parse_iso(s).unwrap();
    for (frequency, start, next, last) in [
        (Frequency::Monthly, "2024-01-31", "2024-02-29", "2024-03-31"),
        (Frequency::Yearly, "2024-02-29", "2025-02-28", "2026-02-28"),
        (Frequency::Daily, "2026-03-07", "2026-03-08", "2026-03-09"),
        (
            Frequency::MonthlyWeekday,
            "2026-06-17",
            "2026-07-15",
            "2026-08-19",
        ),
    ] {
        let rule = RepeatRule {
            frequency,
            end: RepeatEnd::After(3),
            ..Default::default()
        };
        assert_eq!(
            rule.dates(date(start)).collect::<Vec<_>>(),
            [date(start), date(next), date(last)]
        );
    }
    let start = date("2026-06-17");
    let mut editor = RepeatEditor::new()
        .with_start(start)
        .with_frequency("Monthly");
    assert!(editor.summary().contains("on the 17th"));
    editor.set_value(RepeatRule {
        frequency: Frequency::MonthlyWeekday,
        end: RepeatEnd::Until(date("2026-06-30")),
        ..Default::default()
    });
    assert!(editor.summary().contains("third Wednesday"));
    assert!(editor.summary().contains("June 30"));
    assert_eq!(editor.value().dates(start).collect::<Vec<_>>(), [start]);
    let rule = RepeatEditor::new()
        .with_start(start)
        .with_weekdays([0, 2])
        .with_interval(2)
        .value();
    assert_eq!(
        rule.dates(start).take(3).collect::<Vec<_>>(),
        [start, date("2026-06-29"), date("2026-07-01")]
    );
}
#[test]
fn series_can_end_by_count_or_on_a_date() {
    let start = SimpleDate::new(2026, 6, 17).unwrap();
    exercise(
        || {
            RepeatEditor::new()
                .with_start(start)
                .with_frequency("Monthly")
        },
        |h, t| {
            press(h, t, "On the third Wednesday");
            press(h, t, "After");
            press(h, t, "Increase count");
            assert_eq!(h.widget.value().end, RepeatEnd::After(3));
            press(h, t, "On date");
            assert!(h.accessibility_tree().find_by_name("Last date").is_some());
            assert!(matches!(h.widget.value().end, RepeatEnd::Until(_)));
            press(h, t, "Show calendar");
            assert!(h.widget.is_open());
            h.press_key(Key::Escape);
            assert!(!h.widget.is_open());
            press(h, t, "No end");
            assert_eq!(h.widget.value().end, RepeatEnd::Never);
            h.press_key(Key::ArrowRight);
            assert!(matches!(h.widget.value().end, RepeatEnd::Until(_)));
            h.step_tick(240.);
        },
    );
}
#[test]
fn contrast_follows_shade_and_hex_without_accepting_invalid_drafts() {
    exercise(
        || ColorPicker::new(Color::BLACK).with_contrast_against(Color::WHITE),
        |h, t| {
            assert!((h.widget.contrast_ratio().unwrap() - 21.).abs() < 0.0001);
            let r = h.widget.shade_bounds();
            tap(h, t, Point::new(r.x, r.y));
            assert_eq!(h.widget.contrast_ratio(), Some(1.));
            assert!(
                h.accessibility_tree()
                    .iter()
                    .any(|n| n.label.contains("Low contrast"))
            );
            h.press_key(Key::ArrowDown);
            assert!(h.widget.contrast_ratio().unwrap() > 1.);
            assert!(h.widget.set_hex("#767676"));
            assert!(h.widget.contrast_ratio().unwrap() >= 4.5);
            assert!(!h.widget.set_hex("bad!"));
            assert!(h.widget.contrast_ratio().unwrap() >= 4.5);
            h.widget.set_contrast_against(None);
            assert_eq!(h.widget.contrast_ratio(), None);
        },
    );
}
