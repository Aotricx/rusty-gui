//! Interaction and geometry of adaptive panel.
use rusty_gui::{platform::headless::HeadlessHost, *};
#[test]
fn small_slot_uses_one_trigger_and_keeps_the_same_child() {
    for theme in [Theme::default_dark(), Theme::default_light()] {
        for compact in [false, true] {
            let content = Calendar::new();
            let mut w = AdaptivePanel::new("Pick a day", content);
            w.set_viewport(Rect::new(0., 0., 480., 640.));
            let mut h = HeadlessHost::new(w, theme.clone(), 480, 110, 2., compact);
            h.focused = Some(h.widget.id());
            let id = h.widget.content().id();
            h.layout();
            assert!(h.widget.is_collapsed());
            assert!(h.audit().is_empty(), "{:?}", h.audit());
            for (key, open) in [(Key::Enter, true), (Key::Escape, false)] {
                h.dispatch(&Event::KeyDown {
                    keypad: false,
                    key,
                    modifiers: Modifiers::default(),
                });
                h.layout();
                assert_eq!(h.widget.is_open(), open);
            }
            h.height = 640;
            h.layout();
            assert!(!h.widget.is_collapsed());
            assert_eq!(h.widget.content().id(), id);
            assert!(h.audit().is_empty(), "{:?}", h.audit());
        }
    }
}
