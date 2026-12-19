//! Action strip keyboard traversal and half-open hit testing.
use rusty_gui::{platform::headless::HeadlessHost, prelude::*};
fn key(key: Key) -> Event {
    Event::KeyDown {
        key,
        modifiers: Modifiers::default(),
        keypad: false,
    }
}
#[test]
fn interaction_and_layout() {
    for compact in [false, true] {
        for theme in [Theme::default_dark(), Theme::default_light()] {
            let mut h = HeadlessHost::new(
                ActionStrip::new()
                    .action("edit", "Edit", Some(IconName::File), true)
                    .action("close", "Close", None, false),
                theme,
                360,
                110,
                2.,
                compact,
            );
            let tree = h.layout();
            assert_eq!(tree.children.len(), 2);
            assert!(h.audit().is_empty());
            let first = tree.children[0].bounds;
            let pos = first.center();
            let button = MouseButton::Left;
            let modifiers = Modifiers::default();
            h.dispatch(&Event::PointerDown {
                pos,
                button,
                modifiers,
            });
            h.dispatch(&Event::PointerUp {
                pos: Point::new(first.right(), pos.y),
                button,
                modifiers,
            });
            assert!(h.widget.take_action().is_none());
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
            assert_eq!(h.widget.take_action().as_deref(), Some("edit"));
            assert!(!h.widget.keyboard);
            h.dispatch(&key(Key::Tab));
            h.dispatch(&key(Key::Enter));
            assert_eq!(h.widget.take_action().as_deref(), Some("close"));
            assert!(h.widget.keyboard);
            assert_eq!(tree.children[1].id, h.layout().children[1].id);
        }
    }
}
