//! Bounded construction, geometry and stable keys.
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

use rusty_gui::widgets::virtual_list::VirtualList;
#[test]
fn hundred_thousand_rows_only_materialize_a_window() {
    matrix(|c| {
        let calls = std::rc::Rc::new(std::cell::Cell::new(0));
        let count = calls.clone();
        let mut list = VirtualList::new(100_000, move |k| {
            count.set(count.get() + 1);
            format!("Row {k}")
        })
        .with_overscan(3);
        let c = &UiContext {
            focused: Some(list.id()),
            ..*c
        };
        let mut r = Rect::new(8., 8., 240., 200.);
        let n = list.layout(r, c);
        assert!(audit_tree(&n, r, c.compact).is_empty());
        assert!(calls.get() <= list.visible_range().len() + 3);
        let mut image = Pixmap::new(300, 240, 2.);
        list.paint(&mut image.canvas(), c);
        assert_eq!(list.painted_rows(), list.visible_range().len());
        let before = calls.get();
        r.width += 32.;
        list.layout(r, c);
        assert_eq!(before, calls.get());
        list.handle_event(&key(Key::End), c);
        assert_eq!(list.selected_key(), Some(99_999));
        assert!(list.visible_range().contains(&99_999));
        assert!(list.materialized_range().len() <= list.visible_range().len() + 6);
        assert!(calls.get() < 30);
        for k in [
            Key::PageUp,
            Key::ArrowDown,
            Key::ArrowUp,
            Key::Home,
            Key::PageDown,
        ] {
            assert!(list.handle_event(&key(k), c).handled);
        }
        list.handle_event(&key(Key::Home), c);
        let y = r.y + c.control_height();
        let p = Point::new(r.x, y);
        list.handle_event(&press(p), c);
        list.handle_event(&release(p), c);
        assert_eq!(list.selected_key(), Some(if c.compact { 0 } else { 1 }));
    });
}
#[test]
fn measured_heights_and_anchor_survive_reordering() {
    let t = Theme::default_dark();
    let mut list = VirtualList::new(5, |i| i.to_string());
    let c = &UiContext {
        theme: &t,
        compact: false,
        scale_factor: 2.,
        focused: Some(list.id()),
        focus_visible: true,
    };
    list.set_row_height(1, 70.);
    let r = Rect::new(0., 0., 200., 80.);
    list.layout(r, c);
    list.handle_event(&key(Key::Home), c);
    list.handle_event(&key(Key::ArrowDown), c);
    assert_eq!(list.selected_key(), Some(1));
    list.handle_event(
        &Event::Scroll {
            pos: r.center(),
            delta_x: 0.,
            delta_y: 20.,
            modifiers: Modifiers::default(),
        },
        c,
    );
    let y = list
        .layout(r, c)
        .children
        .iter()
        .find(|n| n.label == "1")
        .unwrap()
        .bounds
        .y;
    list.set_keys(vec![7, 3, 0, 1, 2, 4]);
    let n = list.layout(r, c);
    let row = n.children.iter().find(|n| n.label == "1").unwrap();
    assert_eq!((row.bounds.y, row.bounds.height), (y, 70.));
    assert_eq!(list.selected_key(), Some(1));
    list.set_keys(vec![]);
    list.layout(r, c);
    assert_eq!(list.selected_key(), None);
}
