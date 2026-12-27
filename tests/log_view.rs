//! Following and reviewing a live record stream.
#[path = "common/hand.rs"]
mod hand;
use rusty_gui::{platform::headless::HeadlessHost, *};
fn record(i: usize) -> LogRecord {
    LogRecord::new(i.to_string(), "10:32", "Info", format!("Record {i}")).with_repeat(3)
}
#[test]
fn expiration_filter_clear_and_resume_preserve_the_readers_place() {
    let mut view = LogView::new();
    view.set_records((0..100_000).map(record));
    let mut h = HeadlessHost::new(view, Theme::default_dark(), 390, 540, 1., true);
    h.layout();
    assert_eq!(h.widget.visible_rows().end, 100_000);
    h.widget.reveal("20");
    h.layout();
    let top = h.widget.visible_rows().start;
    assert!(top > 3);
    h.widget.set_records((3..50).map(record));
    h.layout();
    assert_eq!(h.widget.visible_rows().start, top - 3);
    assert_eq!(h.widget.selected(), Some("20"));
    h.widget.append([record(50), record(51)]);
    assert_eq!(h.widget.unseen(), 2);
    h.widget.set_records([record(2)]);
    assert_eq!(h.widget.selected(), None);
    h.widget.set_records([record(20), record(21)]);
    assert_eq!(h.widget.selected(), Some("20"));
    h.widget.set_records([]);
    assert!(!h.widget.is_following());
    assert!(h.accessibility_tree().find_by_name("No records").is_some());
    h.widget.append((200..300).map(record));
    h.click_on("Resume").unwrap();
    assert_eq!(h.widget.unseen(), 0);
    assert_eq!(h.widget.visible_rows().end, 100);
    h.widget.append([record(300)]);
    h.layout();
    assert_eq!(h.widget.visible_rows().end, 101);
}
#[test]
fn scrolling_pauses_and_actions_refer_to_the_record_key() {
    for theme in [Theme::default_dark(), Theme::default_light()] {
        for compact in [false, true] {
            let mut view = LogView::new();
            view.append((0..100).map(record));
            view.append([LogRecord::new(
                "last",
                "10:33",
                "Warning",
                "Long message ".repeat(100),
            )]);
            let mut h = HeadlessHost::new(
                view,
                theme.clone(),
                if compact { 320 } else { 700 },
                480,
                1.,
                compact,
            );
            assert!(h.audit().is_empty(), "{:?}", h.audit());
            h.dispatch(&Event::Scroll {
                pos: h.viewport().center(),
                delta_y: -260.,
                delta_x: 0.,
                modifiers: Default::default(),
            });
            assert!(!h.widget.is_following());
            h.widget.append([record(200)]);
            assert_eq!(h.widget.unseen(), 1);
            let tree = h.accessibility_tree();
            let row = tree.iter().find(|n| n.label.contains(", Record ")).unwrap();
            assert!(
                h.perform_accessibility_action(row.id, &AccessAction::Press)
                    .handled
            );
            let key = h.widget.selected().unwrap().to_owned();
            assert_eq!(
                h.widget.take_action(),
                Some(LogAction::Details(key.clone()))
            );
            h.click_on("Copy").unwrap();
            assert_eq!(h.widget.take_action(), Some(LogAction::Copy(key)));
            h.click_on("Resume").unwrap();
            h.click_on("Pause").unwrap();
            assert!(!h.widget.is_following());
        }
    }
    let mut view = LogView::new();
    view.append([record(1), record(2)]);
    let mut finger = hand::Hand::new(view);
    let p = finger
        .host
        .accessibility_tree()
        .iter()
        .find(|n| n.label.contains("Record 1"))
        .unwrap()
        .bounds
        .center();
    finger.tap(p);
    assert_eq!(
        finger.host.widget.take_action(),
        Some(LogAction::Details("1".into()))
    );
    finger.host.press_key(Key::ArrowDown);
    finger.host.press_key(Key::Enter);
    assert_eq!(
        finger.host.widget.take_action(),
        Some(LogAction::Details("2".into()))
    );
}

#[test]
fn returning_to_the_tail_resumes_only_a_scroll_pause() {
    let mut view = LogView::new();
    view.append((0..100).map(record));
    assert!(view.reveal("50"));
    let mut h = HeadlessHost::new(view, Theme::default_light(), 390, 540, 1., true);
    h.layout();
    assert!(h.widget.visible_rows().contains(&50));
    h.click_on("Resume").unwrap();
    let pos = h.viewport().center();
    let scroll = |delta_y| Event::Scroll {
        pos,
        delta_y,
        delta_x: 0.,
        modifiers: Default::default(),
    };
    h.dispatch(&scroll(-200.));
    h.widget.append([record(100)]);
    assert_eq!(h.widget.unseen(), 1);
    h.dispatch(&scroll(500.));
    assert!(h.widget.is_following());
    assert_eq!(h.widget.unseen(), 0);
    h.click_on("Pause").unwrap();
    h.dispatch(&scroll(-200.));
    h.dispatch(&scroll(500.));
    h.widget.append([record(101)]);
    assert!(!h.widget.is_following());
    assert_eq!(h.widget.unseen(), 1);
}
