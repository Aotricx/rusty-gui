//! Selection, overlap boundaries and meeting responses.
use rusty_gui::{platform::headless::HeadlessHost, *};

#[test]
fn changing_range_preserves_responses_and_conflicts_exclude_adjacent_meetings() {
    let d = SimpleDate::new(2026, 6, 18).unwrap();
    for t in [Theme::default_dark(), Theme::default_light()] {
        for compact in [false, true] {
            let meetings = vec![
                Meeting::new("a", "Review", d, 540, 600)
                    .unwrap()
                    .online()
                    .with_attendees(["Ada", "Kai"]),
                Meeting::new("b", "Check in", d, 590, 640).unwrap(),
                Meeting::new("c", "Lunch", d, 640, 670).unwrap(),
            ];
            let widget = Agenda::new(d, meetings);
            assert!(widget.conflicts("a"));
            assert!(!widget.conflicts("c"));
            let mut h = HeadlessHost::new(widget, t.clone(), 390, 1300, 2., compact);
            for name in ["Review", "Accept", "Join", "Week"] {
                let n = h.layout();
                let pos = n
                    .children
                    .iter()
                    .find(|n| n.label == name)
                    .unwrap_or_else(|| panic!("missing {name}"))
                    .bounds
                    .center();
                let (button, modifiers) = (MouseButton::Left, Modifiers::default());
                h.dispatch(&Event::PointerDown {
                    pos,
                    button,
                    modifiers,
                });
                h.dispatch(&Event::PointerUp {
                    pos,
                    button,
                    modifiers,
                });
                assert!(h.audit().is_empty(), "{:?}", h.audit());
                if name == "Accept" {
                    assert_eq!(
                        h.widget.take_action(),
                        Some(AgendaAction::Respond("a".into(), Rsvp::Accepted))
                    )
                }
                if name == "Join" {
                    assert_eq!(h.widget.take_action(), Some(AgendaAction::Join("a".into())))
                }
            }
            assert!(h.widget.is_week());
            assert_eq!(h.widget.response("a"), Some(Rsvp::Accepted));
        }
    }
}

#[test]
fn time_finder_combines_busy_intervals_and_offers_selectable_openings() {
    let day = SimpleDate::new(2026, 6, 18).unwrap();
    let meetings = [
        Meeting::new("1", "Early", day, 480, 570).unwrap(),
        Meeting::new("2", "Overlap", day, 540, 600).unwrap(),
        Meeting::new("3", "Declined", day, 600, 630)
            .unwrap()
            .with_response(Rsvp::Declined),
        Meeting::new("4", "Later", day, 650, 660).unwrap(),
    ];
    for theme in [Theme::default_dark(), Theme::default_light()] {
        for compact in [true, false] {
            let finder = Availability::new(day, &meetings)
                .with_hours(540, 720)
                .with_duration(30);
            assert_eq!(finder.openings(), vec![600..630, 660..690, 690..720]);
            let mut h = HeadlessHost::new(finder, theme.clone(), 390, 380, 2., compact);
            h.focused = Some(h.widget.id());
            assert!(h.audit().is_empty(), "{:?}", h.audit());
            h.dispatch(&Event::KeyDown {
                keypad: false,
                key: Key::Enter,
                modifiers: Modifiers::default(),
            });
            assert_eq!(h.widget.take_selection(), Some(600..630));
            assert_eq!(h.widget.take_selection(), None);
        }
    }
}

#[test]
fn range_indicator_clears_the_button_and_keyboard_focus_ring() {
    let date = SimpleDate::new(2026, 6, 18).unwrap();
    for t in [Theme::default_dark(), Theme::default_light()] {
        for compact in [false, true] {
            let mut h =
                HeadlessHost::new(Agenda::new(date, vec![]), t.clone(), 390, 720, 2., compact);
            h.focused = Some(h.widget.id());
            for label in ["Day", "Week"] {
                if label == "Week" {
                    for key in [Key::Tab, Key::Enter] {
                        h.dispatch(&Event::KeyDown {
                            keypad: false,
                            key,
                            modifiers: Modifiers::default(),
                        });
                    }
                    assert!(h.widget.is_week());
                }
                let tree = h.layout();
                let button = tree
                    .children
                    .iter()
                    .find(|n| n.label == label)
                    .unwrap()
                    .bounds;
                let image = h.render();
                let ring_edge = button.bottom() + t.focus_offset + t.focus_width;
                let x = (button.center().x * 2.) as u32;
                assert_ne!(
                    image.pixel(x, (button.bottom() * 2.) as u32 - 1),
                    t.palette.accent_ink
                );
                assert_eq!(
                    image.pixel(x, (ring_edge * 2.) as u32 + 1),
                    t.palette.surface
                );
                let y = ((ring_edge + t.spacing.s0_5 + t.focus_width * 0.5) * 2.) as u32;
                for x in [
                    button.x + t.spacing.s1,
                    button.center().x,
                    button.right() - t.spacing.s1,
                ] {
                    assert_eq!(image.pixel((x * 2.) as u32, y), t.palette.accent_ink);
                }
                assert!(h.audit().is_empty(), "{:?}", h.audit());
            }
        }
    }
}

#[test]
fn every_opening_of_a_free_day_can_be_picked() {
    let day = SimpleDate::new(2026, 6, 18).unwrap();
    for t in [Theme::default_dark(), Theme::default_light()] {
        for compact in [false, true] {
            let finder = Availability::new(day, &[]);
            let count = finder.openings().len();
            assert_eq!(count, 16);
            let mut h = HeadlessHost::new(finder, t.clone(), 390, 900, 2., compact);
            assert!(h.audit().is_empty(), "{:?}", h.audit());
            let tree = h.layout();
            let late = tree
                .children
                .iter()
                .find(|n| n.label == "4:30 PM")
                .unwrap()
                .bounds
                .center();
            let button = MouseButton::Left;
            let modifiers = Modifiers::default();
            h.dispatch(&Event::PointerDown {
                pos: late,
                button,
                modifiers,
            });
            h.dispatch(&Event::PointerUp {
                pos: late,
                button,
                modifiers,
            });
            assert_eq!(h.widget.take_selection(), Some(990..1020));
        }
    }
}
