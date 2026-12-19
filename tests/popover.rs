//! Controlled placement, input and dismissal.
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

use rusty_gui::widgets::popover::Popover;
#[test]
fn stacked_popovers_flip_and_dismiss_once() {
    matrix(|c| {
        let stack = std::rc::Rc::new(std::cell::RefCell::new(LayerStack::new()));
        let make =
            || Popover::new(Button::new("Show"), Button::new("Action")).with_layers(stack.clone());
        let mut a = make();
        let mut b = make();
        let v = Rect::new(0., 0., 300., 300.);
        let r = Rect::new(210., 240., 88., c.control_height());
        for w in [&mut a, &mut b] {
            w.set_viewport(v);
            w.set_open(true);
            let n = w.layout(r, c);
            assert!(audit_tree(&n, v, c.compact).is_empty());
            assert!(w.overlay_bounds().unwrap().bottom() < r.y);
        }
        a.layout(r, c);
        assert!(!a.handle_event(&key(Key::Escape), c).handled);
        assert!(b.handle_event(&key(Key::Escape), c).handled);
        assert!(a.is_open() && !b.is_open());
        let p = a.overlay_bounds().unwrap().center();
        a.handle_event(&press(p), c);
        a.handle_event(&release(p), c);
        assert!(a.content.was_clicked());
        a.handle_event(&press(Point::ZERO), c);
        assert!(!a.is_open());
        a.handle_event(&press(r.center()), c);
        a.handle_event(&release(r.center()), c);
        assert!(a.is_open());
    });
}

#[test]
fn nested_content_owns_escape_until_dismissed() {
    matrix(|c| {
        let layers = std::rc::Rc::new(std::cell::RefCell::new(LayerStack::new()));
        let child =
            Popover::new(Button::new("More"), Button::new("Action")).with_layers(layers.clone());
        let mut parent = Popover::new(Button::new("Open"), child).with_layers(layers.clone());
        let c = &UiContext {
            focused: Some(parent.id()),
            ..*c
        };
        let r = Rect::new(24., 24., 180., c.control_height());
        parent.layout(r, c);
        parent.handle_event(&key(Key::Enter), c);
        parent.handle_event(&key(Key::Enter), c);
        assert!(parent.content.is_open());
        assert!(parent.is_open());
        assert!(parent.handle_event(&key(Key::Escape), c).handled);
        assert!(!parent.content.is_open() && parent.is_open());
        assert_eq!(layers.borrow().top_interactive(), Some(parent.id()));
        parent.handle_event(&key(Key::Escape), c);
        assert!(!parent.is_open());
    });
}
