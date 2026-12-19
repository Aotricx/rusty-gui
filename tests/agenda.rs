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
