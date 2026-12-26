//! Interaction and geometry of calendar.
use rusty_gui::{platform::headless::HeadlessHost, *};
#[test]
fn inline_month_survives_selection_navigation_and_focus_changes() {
    for theme in [Theme::default_dark(), Theme::default_light()] {
        for compact in [false, true] {
            let date = SimpleDate::new(2024, 1, 31).unwrap();
            let mut h = HeadlessHost::new(
                Calendar::new().with_date(date),
                theme.clone(),
                420,
                470,
                2.,
                compact,
            );
            h.focused = Some(h.widget.id());
            h.layout();
            for key in [Key::PageDown, Key::Enter] {
                assert!(
                    h.dispatch(&Event::KeyDown {
                        keypad: false,
                        key,
                        modifiers: Modifiers::default()
                    })
                    .handled
                );
                h.layout();
            }
            assert_eq!(h.widget.date(), date.add_months(1));
            for name in ["Next month", "15"] {
                let pos = h
                    .layout()
                    .children
                    .iter()
                    .find(|n| n.label == name)
                    .unwrap()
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
            }
            assert_eq!(h.widget.date().format_iso(), "2024-03-15");
            h.dispatch(&Event::FocusLost);
            assert!(h.layout().children.len() >= 30);
        }
    }
}

#[test]
fn a_month_is_shown_on_the_narrowest_phone_and_with_large_text() {
    for scale in [1., 1.5] {
        let theme = Theme::default_light().with_text_scale(scale);
        let date = SimpleDate::new(2026, 6, 18).unwrap();
        // What a page with a small margin leaves of 320.
        let calendar = Calendar::new().with_date(date);
        let mut h =
            HeadlessHost::new(calendar, theme, 304, 700, 2., true).with_padding(Insets::ZERO);
        let page = h.layout();
        let day = page.children.iter().find(|n| n.label == "20");
        let pos = day.expect("the days are there").bounds.center();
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
        assert_eq!(h.widget.date().format_iso(), "2026-06-20");
        assert!(h.audit().is_empty(), "{scale}: {:?}", h.audit());
    }
}
