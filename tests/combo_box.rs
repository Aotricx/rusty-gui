//! Filtered selection and popup geometry.
use rusty_gui::*;
fn key(k: Key) -> Event {
    Event::KeyDown {
        keypad: false,
        key: k,
        modifiers: Modifiers::default(),
    }
}
fn press(p: Point) -> Event {
    Event::PointerDown {
        pos: p,
        button: MouseButton::Left,
        modifiers: Modifiers::default(),
    }
}
fn release(p: Point) -> Event {
    Event::PointerUp {
        pos: p,
        button: MouseButton::Left,
        modifiers: Modifiers::default(),
    }
}
fn matrix(mut f: impl FnMut(&UiContext<'_>)) {
    for theme in [Theme::default_dark(), Theme::default_light()] {
        for compact in [true, false] {
            f(&UiContext {
                theme: &theme,
                compact,
                scale_factor: 2.,
                focused: None,
                focus_visible: true,
            });
        }
    }
}

use rusty_gui::widgets::combo_box::ComboBox;
#[test]
fn query_keyboard_and_pointer() {
    matrix(|c| {
        let mut w = ComboBox::new(["Oak", "Spruce", "Blue spruce", "Birch"]);
        let c = &UiContext {
            focused: Some(w.id()),
            ..*c
        };
        let r = Rect::new(24., 24., 240., c.control_height());
        let v = Rect::new(0., 0., 340., 400.);
        w.set_viewport(v);
        w.layout(r, c);
        w.handle_event(&Event::TextInput("RUc".into()), c);
        assert_eq!(w.matches(), &[1, 2]);
        assert!(w.is_open());
        let n = w.layout(r, c);
        let findings = audit_tree(&n, v, c.compact);
        assert!(findings.is_empty(), "{findings:?}");
        let rows = &n.children.last().unwrap().children;
        assert_eq!(
            rows[1].bounds.y - rows[0].bounds.bottom(),
            if c.compact { 8. } else { 4. }
        );
        w.handle_event(&key(Key::ArrowDown), c);
        w.handle_event(&key(Key::Enter), c);
        assert_eq!(w.selected(), Some(2));
        assert_eq!(w.query(), "Blue spruce");
        w.clear();
        w.handle_event(&Event::TextInput("zz".into()), c);
        assert!(w.matches().is_empty());
        let n = w.layout(r, c);
        assert_eq!(n.children.last().unwrap().children[0].label, "No matches");
        w.handle_event(&key(Key::Backspace), c);
        assert_eq!(w.query(), "z");
        w.handle_event(&key(Key::Escape), c);
        assert!(!w.is_open());
        w.clear();
        w.handle_event(&press(r.center()), c);
        w.handle_event(&release(r.center()), c);
        let n = w.layout(r, c);
        let row = n.children.last().unwrap().children[1].bounds;
        let p = Point::new(row.x, row.y);
        w.handle_event(&press(p), c);
        w.handle_event(&release(p), c);
        assert_eq!(w.selected(), Some(1));
        w.set_disabled(true);
        assert!(!w.handle_event(&key(Key::ArrowDown), c).handled);
    });
}

#[test]
fn empty_feedback_is_inert_and_clear_restores_options() {
    matrix(|c| {
        let mut w = ComboBox::new(["Orchid", "Rose"]);
        let c = &UiContext {
            focused: Some(w.id()),
            ..*c
        };
        let r = Rect::new(8., 8., 240., c.control_height());
        w.layout(r, c);
        w.handle_event(&Event::TextInput("zzz".into()), c);
        let n = w.layout(r, c);
        let p = n.children.last().unwrap().children[0].bounds.center();
        w.handle_event(&press(p), c);
        w.handle_event(&release(p), c);
        assert!(w.is_open());
        assert_eq!(w.selected(), None);
        let clear = n
            .children
            .iter()
            .find(|n| n.label == "Clear search")
            .unwrap()
            .bounds
            .center();
        w.handle_event(&press(clear), c);
        w.handle_event(&release(clear), c);
        assert_eq!(w.matches(), &[0, 1]);
        assert_eq!(w.query(), "");
        w.handle_event(&key(Key::ArrowDown), c);
        w.handle_event(&key(Key::ArrowUp), c);
        w.handle_event(&key(Key::Enter), c);
        assert_eq!(w.selected(), Some(0));
    });
}

#[test]
fn only_the_rows_on_screen_are_measured() {
    let t = Theme::default_dark();
    let c = UiContext {
        theme: &t,
        compact: false,
        scale_factor: 2.,
        focused: None,
        focus_visible: true,
    };
    let long = format!("Match {}", "very long name ".repeat(12));
    let mut options: Vec<String> = (0..10_000).map(|i| format!("Match {i}")).collect();
    options.push(long);
    let mut w = ComboBox::new(options);
    let c = UiContext {
        focused: Some(w.id()),
        ..c
    };
    let r = Rect::new(24., 24., 240., c.control_height());
    w.set_viewport(Rect::new(0., 0., 1200., 400.));
    w.layout(r, &c);
    w.handle_event(&Event::TextInput("Match".into()), &c);
    w.layout(r, &c);
    assert_eq!(w.matches().len(), 10_001);
    assert_eq!(w.overlay_bounds().unwrap().width, r.width);
}

#[test]
fn escape_clears_a_closed_box_without_reopening_it() {
    matrix(|c| {
        let mut w = ComboBox::new(["Orchid", "Rose"]);
        let c = &UiContext {
            focused: Some(w.id()),
            ..*c
        };
        let r = Rect::new(24., 24., 240., c.control_height());
        w.set_viewport(Rect::new(0., 0., 340., 400.));
        w.layout(r, c);
        w.handle_event(&Event::TextInput("Ros".into()), c);
        w.handle_event(&key(Key::Escape), c);
        assert!(!w.is_open());
        assert!(w.handle_event(&key(Key::Escape), c).handled);
        assert_eq!(w.query(), "");
        assert!(!w.is_open());
        assert!(w.handle_event(&key(Key::Escape), c).release_focus);
        assert!(!w.is_open());
    });
}

#[test]
fn selecting_text_ends_where_the_button_goes_up_also_over_the_open_list() {
    matrix(|c| {
        for below in [30., 390.] {
            let mut w = ComboBox::new(["Oak", "Spruce", "Birch"]);
            let c = &UiContext {
                focused: Some(w.id()),
                ..*c
            };
            let r = Rect::new(24., 24., 240., c.control_height());
            w.set_viewport(Rect::new(0., 0., 340., 400.));
            w.layout(r, c);
            w.handle_event(&Event::TextInput("Oak".into()), c);
            w.layout(r, c);
            let up = Point::new(r.x + 2., r.bottom() + below);
            w.handle_event(&press(r.center()), c);
            w.layout(r, c);
            w.handle_event(&Event::PointerMove(Point::new(r.x + 2., r.center().y)), c);
            w.handle_event(&release(up), c);
            // Nothing is held any more, so passing over the field changes nothing.
            w.handle_event(&Event::PointerMove(r.center()), c);
            w.handle_event(&Event::TextInput("B".into()), c);
            assert_eq!(w.query(), "B", "released {below} below");
        }
    });
}
