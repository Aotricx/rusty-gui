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

#[test]
fn tab_leaves_the_strip_at_either_end_and_keys_need_focus() {
    let theme = Theme::default_dark();
    let mut strip = ActionStrip::new()
        .action("edit", "Edit", None, true)
        .action("close", "Close", None, false);
    let outside = UiContext {
        theme: &theme,
        focused: Some(WidgetId::next()),
        scale_factor: 1.,
        compact: false,
        focus_visible: true,
    };
    let inside = UiContext {
        focused: Some(strip.id()),
        ..outside
    };
    strip.layout(Rect::new(0., 0., 320., 40.), &inside);
    assert_eq!(
        strip.handle_event(&key(Key::Enter), &outside),
        EventResponse::IGNORED
    );
    assert!(strip.take_action().is_none());
    assert!(strip.handle_event(&key(Key::Tab), &inside).handled);
    let past = strip.handle_event(&key(Key::Tab), &inside);
    assert!(past.release_focus && !past.handled);
    strip.layout(Rect::new(0., 0., 320., 40.), &inside);
    strip.handle_event(&Event::FocusLost, &outside);
    assert!(strip.focus.is_empty() && !strip.keyboard);
}

#[test]
fn a_column_moves_on_past_a_strip() {
    let theme = Theme::default_dark();
    let strip = ActionStrip::new().action("edit", "Edit", None, false);
    let mut column = Column::new().push(strip).push(Button::new("Next"));
    let c = UiContext {
        theme: &theme,
        focused: Some(column.id()),
        scale_factor: 1.,
        compact: false,
        focus_visible: true,
    };
    column.layout(Rect::new(0., 0., 320., 200.), &c);
    for _ in 0..3 {
        // Into the strip, out of it to the button, then Enter on the button.
        column.handle_event(&key(Key::Tab), &c);
        column.layout(Rect::new(0., 0., 320., 200.), &c);
        column.handle_event(&key(Key::Tab), &c);
        column.layout(Rect::new(0., 0., 320., 200.), &c);
        assert!(column.handle_event(&key(Key::Enter), &c).handled);
        column.handle_event(&key(Key::Tab), &c);
    }
}
