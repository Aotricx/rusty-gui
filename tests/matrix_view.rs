//! Windowed cell access and row selection.
#[path = "common/hand.rs"]
mod hand;
use rusty_gui::{platform::headless::HeadlessHost, *};

#[test]
fn requests_only_intersections_even_after_a_replacement() {
    for theme in [Theme::default_dark(), Theme::default_light()] {
        for compact in [false, true] {
            let seen = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
            let log = seen.clone();
            let view = MatrixView::new((100_000, 100_000), move |r, c| {
                log.borrow_mut().push((r, c));
                (c != 99_999).then(|| format!("{r} {c}"))
            })
            .with_cell_size(Size::new(112., 52.))
            .with_header(true);
            let mut h = HeadlessHost::new(
                view,
                theme.clone(),
                if compact { 320 } else { 620 },
                374,
                1.,
                compact,
            );
            h.layout();
            h.widget.reveal(99_999, 99_999);
            seen.borrow_mut().clear();
            assert!(h.audit().is_empty(), "{:?}", h.audit());
            let (rows, cols) = h.widget.visible_cells();
            assert!(rows.contains(&99_999) && cols.contains(&99_999));
            assert!(rows.len() * cols.len() < 80);
            assert!(!seen.borrow().is_empty());
            assert!(
                seen.borrow()
                    .iter()
                    .all(|(r, c)| rows.contains(r) && cols.contains(c))
            );
            assert_eq!(h.widget.selected_text(), Some(""));
            h.widget.replace((2, 2), |_, _| Some("é".repeat(500)));
            let tree = h.accessibility_tree();
            assert_eq!(h.widget.selected(), Some((1, 1)));
            assert!(
                tree.iter()
                    .any(|n| n.label.contains("Row 2, column 2")
                        && n.label.contains(&"é".repeat(500)))
            );
            h.widget.replace((0, 0), |_, _| panic!("empty sheet"));
            assert!(h.audit().is_empty());
            assert_eq!(h.widget.selected(), None);
        }
    }
}
#[test]
fn pointer_touch_keys_and_assistive_press_choose_a_row() {
    let mut finger = hand::Hand::new(MatrixView::new((100_000, 20), |r, c| {
        Some(format!("{r}/{c}"))
    }));
    let h = &mut finger.host;
    let node = h
        .accessibility_tree()
        .iter()
        .find(|n| n.label.starts_with("Row 2, column 2"))
        .unwrap()
        .clone();
    assert!(
        h.perform_accessibility_action(node.id, &AccessAction::Press)
            .handled
    );
    assert_eq!(h.widget.take_selection(), Some((1, 1)));
    h.press_key(Key::ArrowDown);
    h.press_key(Key::Enter);
    assert_eq!(h.widget.take_selection(), Some((2, 1)));
    finger.tap(node.bounds.center());
    assert_eq!(finger.host.widget.take_selection(), Some((1, 1)));
    finger.click(node.bounds.center());
    assert_eq!(finger.host.widget.take_selection(), Some((1, 1)));
    finger.host.dispatch(&Event::Scroll {
        pos: node.bounds.center(),
        delta_x: 240.,
        delta_y: 300.,
        modifiers: Default::default(),
    });
    finger.host.layout();
    let (r, c) = finger.host.widget.visible_cells();
    assert!(r.start > 0 && c.start > 0);
    finger.down(node.bounds.center());
    finger.drag(-120., -100., 8);
    finger.up();
    assert!(finger.host.widget.visible_cells().0.start > r.start);
    assert!(finger.host.widget.take_selection().is_none());
}
