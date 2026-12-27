//! Virtual widget measurement, scrolling and interaction.
use rusty_gui::{event::TouchPhase, platform::headless::HeadlessHost, *};
use std::{cell::Cell, rc::Rc};

fn wheel(y: f32) -> Event {
    Event::Scroll {
        pos: Point::new(90., 90.),
        delta_x: 0.,
        delta_y: y,
        modifiers: Modifiers::default(),
    }
}

#[test]
fn a_large_history_only_builds_a_window_and_exposes_real_positions() {
    let built = Rc::new(Cell::new(0));
    let calls = built.clone();
    let list = WidgetList::new(0..100_000, move |i| {
        calls.set(calls.get() + 1);
        Space::fixed(10., 48. + (i % 4) as f32 * 12.)
    })
    .with_label("Updates")
    .with_overscan(2);
    let mut host = HeadlessHost::new(list, Theme::default_dark(), 390, 260, 2., true)
        .with_padding(Insets::ZERO);
    host.layout();
    assert!(host.widget.scroll_to(&75_000, RowAlign::Start));
    let node = host.layout();
    assert_eq!(node.semantics.unwrap().name.as_deref(), Some("Updates"));
    assert_eq!(
        node.children[0].semantics.as_ref().unwrap().place,
        Some((75_001, 100_000))
    );
    assert!(built.get() < 30);
    assert!(host.dispatch(&wheel(10_000_000.)).handled);
    host.layout();
    assert_eq!(host.widget.visible_keys().last(), Some(&99_999));
    assert!(host.widget.at_end());
    assert!(host.widget.materialized_len() <= host.widget.visible_keys().len() + 2);
    host.widget.set_keys([]);
    assert!(host.layout().children.is_empty());
    assert_eq!(host.widget.materialized_len(), 0);
}

#[test]
fn measured_rows_keep_their_ids_and_inset_during_prepend_invalidation_and_wrap() {
    let picture = Rc::new(Cell::new(60.));
    let image = picture.clone();
    let list = WidgetList::new(10..100, move |i| -> Box<dyn Widget> {
        if *i == 19 {
            Box::new(Space::fixed(1., image.get()))
        } else {
            Box::new(Text::new(format!(
                "Entry {i} {}",
                "A long line of text. ".repeat(6)
            )))
        }
    });
    let mut h = HeadlessHost::new(list, Theme::default_light(), 640, 250, 2., false)
        .with_padding(Insets::ZERO);
    h.widget.scroll_to(&20, RowAlign::Start);
    h.layout();
    h.dispatch(&wheel(13.));
    let first = h.layout().children.remove(0);
    assert_eq!(first.bounds.y, -13.);
    for start in (0..10).rev() {
        h.widget.set_keys(start..100);
        assert_eq!(h.layout().children[0].children[0].id, first.children[0].id);
    }
    picture.set(800.);
    h.widget.invalidate(&19);
    assert_eq!(h.layout().children[0].bounds.y, -13.);
    h.width = 320;
    let row = h.layout().children.remove(0);
    assert_eq!(row.bounds.y, -13.);
    assert!(row.bounds.height > first.bounds.height);
    assert_eq!(h.widget.visible_keys()[0], 20);
}

fn finger<W: Widget>(h: &mut HeadlessHost<W>, start: Point, end: Point) {
    for (phase, pos) in [
        (TouchPhase::Started, start),
        (TouchPhase::Moved, end),
        (TouchPhase::Ended, end),
    ] {
        h.dispatch(&Event::Touch { id: 1, phase, pos });
        h.dispatch(&Event::Tick { dt_ms: 16. });
    }
    for _ in 0..5 {
        h.dispatch(&Event::Tick { dt_ms: 16. });
    }
}

#[test]
fn viewport_probes_and_touch_scroll() {
    for (mode, density) in [
        (ThemeMode::Dark, Density::Comfortable),
        (ThemeMode::Dark, Density::Compact),
        (ThemeMode::Light, Density::Comfortable),
        (ThemeMode::Light, Density::Compact),
    ] {
        let theme = ThemeSelection {
            mode,
            density,
            ..Default::default()
        }
        .build_theme();
        for (compact, width) in [(false, 800), (true, 320), (true, 390)] {
            let list = WidgetList::new(0..120, |i| {
                Text::new(format!("Note {i} {}", "Text ".repeat(i % 32)))
            });
            let mut h = HeadlessHost::new(list, theme.clone(), width, 280, 2., compact);
            let findings = h.audit();
            assert!(findings.is_empty(), "{findings:?}");
            finger(&mut h, Point::new(100., 210.), Point::new(100., 60.));
            h.layout();
            assert!(h.widget.visible_keys()[0] > 0);
            assert!(h.audit().is_empty());
            h.widget.scroll_to(&119, RowAlign::End);
            assert!(h.audit().is_empty());
            assert!(h.widget.at_end());
        }
    }
}
fn pointer(pos: Point, down: bool) -> Event {
    let modifiers = Modifiers::default();
    let button = MouseButton::Left;
    if down {
        Event::PointerDown {
            pos,
            button,
            modifiers,
        }
    } else {
        Event::PointerUp {
            pos,
            button,
            modifiers,
        }
    }
}

fn tab(back: bool) -> Event {
    Event::KeyDown {
        key: Key::Tab,
        keypad: false,
        modifiers: Modifiers {
            shift: back,
            ..Modifiers::default()
        },
    }
}

#[test]
fn a_held_nested_action_and_keyboard_focus_survive_prepend() {
    let button = shared(Button::new("Open journal"));
    let live = button.clone();
    let mut list = WidgetList::new(10..100, move |i| {
        Column::new().push(if *i == 12 {
            live.clone()
        } else {
            shared(Button::new(format!("Open {i}")))
        })
    });
    list.scroll_to(&12, RowAlign::Start);
    let mut h = HeadlessHost::new(list, Theme::default_dark(), 320, 240, 2., true);
    let node = h.layout();
    let p = node.children[0].children[0].children[0].bounds.center();
    h.dispatch(&pointer(p, true));
    h.widget.set_keys(0..100);
    h.layout();
    h.dispatch(&pointer(p, false));
    assert!(button.borrow_mut().was_clicked());
    assert_eq!(h.widget.focused_key(), Some(&12));
    assert_eq!(h.widget.take_activation(), None);
    h.press_key(Key::Enter);
    assert!(button.borrow_mut().was_clicked());
    h.widget.set_keys(18..100);
    h.layout();
    assert_eq!(h.widget.focused_key(), None);
    h.press_key(Key::Enter);
    assert!(!button.borrow_mut().was_clicked());
}

#[test]
fn tab_leaves_a_passive_history_without_searching_the_archive() {
    let built = Rc::new(Cell::new(0));
    let calls = built.clone();
    let list = WidgetList::new(0..100_000, move |i| {
        calls.set(calls.get() + 1);
        Text::new(format!("Note {i}"))
    });
    let mut h = HeadlessHost::new(list, Theme::default_dark(), 320, 180, 2., false);
    h.widget.scroll_to(&50_000, RowAlign::Start);
    h.layout();
    let visible = h.widget.visible_keys().to_vec();
    for back in [false, true] {
        h.focused = Some(h.widget.id());
        let reply = h.dispatch(&tab(back));
        assert!(!reply.handled && reply.release_focus);
        assert_eq!(h.widget.focused_key(), None);
        h.layout();
        assert_eq!(h.widget.visible_keys(), visible);
    }
    assert!(built.get() < 100);
}

#[test]
fn tab_skips_passive_neighbors_of_a_visible_control_in_both_directions() {
    let list = WidgetList::new(0..3, |i| {
        let row = Column::new().push(Text::new(format!("Note {i}")));
        if *i == 1 {
            row.push(Button::new("Read more"))
        } else {
            row
        }
    });
    let mut h = HeadlessHost::new(list, Theme::default_light(), 320, 320, 2., false);
    h.layout();
    for back in [false, true] {
        assert!(h.dispatch(&tab(back)).handled);
        assert_eq!(h.widget.focused_key(), Some(&1));
        assert!(h.dispatch(&tab(back)).release_focus);
    }
}

#[test]
fn tab_crosses_both_edges_of_the_window_and_leaves_the_collection() {
    let list = WidgetList::new(0..12, |i| Button::new(format!("Open {i}"))).with_overscan(0);
    let mut h = HeadlessHost::new(list, Theme::default_dark(), 320, 180, 2., true);
    h.layout();
    for back in [false, true] {
        for n in 0..12 {
            let key = if back { 11 - n } else { n };
            assert!(h.dispatch(&tab(back)).handled);
            h.layout();
            assert_eq!(h.widget.focused_key(), Some(&key));
            assert!(h.widget.visible_keys().contains(&key));
        }
        let release = h.dispatch(&tab(back));
        assert!(!release.handled && release.release_focus);
        assert_eq!(h.widget.focused_key(), None);
    }
}

#[test]
fn a_drag_cancels_the_tap_and_stale_assistive_actions_cannot_hit_recycled_rows() {
    let button = shared(Button::new("Review sample"));
    let live = button.clone();
    let list = WidgetList::new(0..100_000, move |i| {
        if *i == 0 {
            live.clone()
        } else {
            shared(Button::new(format!("Review {i}")))
        }
    });
    let mut h = HeadlessHost::new(list, Theme::default_light(), 320, 270, 2., true);
    let p = h.layout().children[0].bounds.center();
    let id = button.borrow().id();
    assert!(
        h.perform_accessibility_action(id, &AccessAction::Press)
            .handled
    );
    assert!(button.borrow_mut().was_clicked());
    finger(&mut h, p, p);
    assert!(button.borrow_mut().was_clicked());
    finger(&mut h, p, Point::new(p.x, p.y - 130.));
    h.layout();
    assert!(!button.borrow_mut().was_clicked());
    assert!(!h.widget.visible_keys().contains(&0));
    let theme = Theme::default_light();
    let ctx = UiContext {
        theme: &theme,
        compact: true,
        scale_factor: 2.,
        focused: Some(h.widget.id()),
        focus_visible: true,
    };
    assert!(
        !h.widget
            .handle_accessibility_action(id, &AccessAction::Press, &ctx)
            .handled
    );
    assert!(!button.borrow_mut().was_clicked());
}

#[test]
fn passive_rows_offer_named_activation_by_mouse_keyboard_and_reader() {
    let list = WidgetList::new(0..80, |_| Space::fixed(1., 60.))
        .with_row_action(|i| format!("Read update {i}"));
    let mut h = HeadlessHost::new(list, Theme::default_dark(), 320, 250, 2., true);
    let node = h.layout();
    let p = node.children[1].bounds.center();
    h.dispatch(&pointer(p, true));
    h.dispatch(&pointer(p, false));
    assert_eq!(h.widget.take_activation(), Some(1));
    assert!(h.widget.focus_key(&45));
    let node = h.layout();
    h.press_key(Key::Enter);
    assert_eq!(h.widget.take_activation(), Some(45));
    let row = node
        .children
        .iter()
        .find(|n| n.semantics.as_ref().unwrap().name.as_deref() == Some("Read update 45"))
        .unwrap();
    assert!(
        h.perform_accessibility_action(row.id, &AccessAction::Press)
            .handled
    );
    assert_eq!(h.widget.take_activation(), Some(45));
    assert!(h.audit().is_empty());
}
