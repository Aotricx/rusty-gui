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

fn measured_height(key: usize) -> f32 {
    40. + (key % 7) as f32 * 8.
}
/// 100k mixed-height rows with continuous re-measurement, wheel scrolling and
/// reordering. Every operation must stay sub-linear in the row count.
#[test]
fn stress_measured_rows_scroll_remeasure_and_reorder() {
    let t = Theme::default_dark();
    let mut list = VirtualList::new(100_000, |k| k.to_string());
    let c = &UiContext {
        theme: &t,
        compact: false,
        scale_factor: 2.,
        focused: Some(list.id()),
        focus_visible: true,
    };
    let mut measured: std::collections::HashMap<usize, f32> = Default::default();
    for k in (0..100_000).step_by(2) {
        measured.insert(k, measured_height(k));
        list.set_row_height(k, measured_height(k));
    }
    let r = Rect::new(0., 0., 240., 300.);
    let check = |list: &VirtualList,
                 node: &LayoutNode,
                 order: &dyn Fn(usize) -> usize,
                 measured: &std::collections::HashMap<usize, f32>| {
        let range = list.visible_range();
        assert_eq!(node.children.len(), range.len());
        for (n, i) in node.children.iter().zip(range) {
            let expect = measured
                .get(&order(i))
                .copied()
                .unwrap_or(0.)
                .max(c.control_height());
            assert_eq!(n.label, order(i).to_string());
            assert!((n.bounds.height - expect).abs() < 0.01, "row {i}");
        }
        let first = node.children.first().map_or(0., |n| n.bounds.y);
        let last = node.children.last().map_or(300., |n| n.bounds.bottom());
        assert!(first <= r.y + 0.01 && last >= r.bottom() - 0.01);
    };
    let mut node = list.layout(r, c);
    check(&list, &node, &|i| i, &measured);
    let mut seed = 0x2545_f491_4f6c_dd1du64;
    let mut next = move || {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        seed
    };
    let started = std::time::Instant::now();
    for step in 0..2_000 {
        let dy = (next() % 4_000) as f32 - 1_000.;
        list.handle_event(
            &Event::Scroll {
                pos: r.center(),
                delta_x: 0.,
                delta_y: dy,
                modifiers: Modifiers::default(),
            },
            c,
        );
        let range = list.visible_range();
        if !range.is_empty() {
            let key = range.start + (next() as usize % range.len());
            let h = 30. + (next() % 90) as f32;
            measured.insert(key, h);
            list.set_row_height(key, h);
        }
        node = list.layout(r, c);
        if step % 100 == 0 {
            check(&list, &node, &|i| i, &measured);
        }
    }
    // Reorder: reverse, keeping the anchor row on screen.
    let keys: Vec<usize> = (0..100_000).rev().collect();
    list.set_keys(keys);
    node = list.layout(r, c);
    check(&list, &node, &|i| 99_999 - i, &measured);
    for _ in 0..500 {
        let dy = (next() % 2_000) as f32 - 1_000.;
        list.handle_event(
            &Event::Scroll {
                pos: r.center(),
                delta_x: 0.,
                delta_y: dy,
                modifiers: Modifiers::default(),
            },
            c,
        );
        node = list.layout(r, c);
    }
    check(&list, &node, &|i| 99_999 - i, &measured);
    list.handle_event(&key(Key::End), c);
    assert_eq!(list.selected_key(), Some(0));
    println!("stress elapsed: {:?}", started.elapsed());
}

#[test]
fn end_reveals_the_selected_row_above_the_phone_home_indicator() {
    use rusty_gui::platform::portable::PortableHost;
    let rows = VirtualList::new(100_000, |i| format!("Row {i}"));
    let mut app = PortableHost::new(rows, Theme::default_light()).edge_to_edge();
    app.resize(320., 640., 2., true);
    app.host.focused = Some(app.host.widget.id());
    app.insets(
        Insets {
            bottom: 34.,
            ..Insets::ZERO
        },
        0.,
    );
    app.frame();
    app.host.dispatch(&key(Key::End));
    let layout = app.host.layout();
    let last = layout.children.last().unwrap();
    assert_eq!(last.label, "Row 99999");
    assert_eq!(last.bounds.bottom(), 606.);
}

#[test]
fn painted_rows_leave_the_keyboard_focus_ring_visible_at_the_window_edge() {
    matrix(|c| {
        let mut list = VirtualList::new(100, |k| format!("Row {k}"));
        let c = &UiContext {
            focused: Some(list.id()),
            ..*c
        };
        let layout = list.layout(Rect::new(0., 0., 320., 360.), c);
        list.handle_event(&key(Key::Home), c);
        let mut image = Pixmap::new(320, 360, 2.);
        list.paint(&mut image.canvas(), c);
        for row in layout.children.iter().take(3) {
            let p = Point::new(c.theme.focus_width * 0.5, row.bounds.center().y);
            assert_eq!(image.read_logical(p), Some(c.theme.palette.focus));
        }
    });
}
