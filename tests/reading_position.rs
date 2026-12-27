//! Delayed read markers, independent histories and editor key ownership.
use rusty_gui::{platform::headless::HeadlessHost, *};

#[test]
fn delayed_marker_reveals_once_and_the_tail_is_independent() {
    let mut position = ReadingPosition::waiting();
    assert_eq!(position.reveal(|_| true), None);
    position.resolve(Some(40));
    assert_eq!(position.reveal(|k| *k > 50), None);
    position.observe(true);
    assert_eq!(position.reveal(|_| true), Some(&40));
    assert_eq!(position.reveal(|_| true), None);
    assert_eq!(position.divider(), Some(&40));
    position.observe(false);
    position.arrived([61, 61, 62]);
    position.arrived([62]);
    assert_eq!(position.badge(), 2);
    assert!(position.jump_label().contains('2'));
    position.observe(true);
    assert_eq!(position.badge(), 0);
    position.arrived([63]);
    position.observe(false);
    position.arrived([63, 64]);
    assert_eq!(position.badge(), 1);
    position.jump();
    assert_eq!(position.badge(), 0);
    assert!(position.following());
}

#[test]
fn opening_at_unread_and_jumping_to_latest_works_in_each_viewport() {
    for theme in [Theme::default_dark(), Theme::default_light()] {
        for (compact, width) in [(false, 720), (true, 320), (true, 390)] {
            let list = WidgetList::new(90_000..100_000, |i| Text::new(format!("Note {i}")))
                .with_reading_position(ReadingPosition::open(Some(50_000)));
            let mut h = HeadlessHost::new(list, theme.clone(), width, 320, 2., compact);
            h.layout();
            h.widget.set_keys(0..100_000);
            let node = h.layout();
            assert_eq!(h.widget.visible_keys().first(), Some(&50_000));
            assert!(
                node.children[0].children[0]
                    .children
                    .iter()
                    .any(|n| n.label == "Unread")
            );
            h.widget.arrived([100_000, 100_000, 100_001]);
            h.widget.set_keys(0..100_002);
            let findings = h.audit();
            assert!(findings.is_empty(), "{findings:?}");
            assert_eq!(h.widget.reading_position().unwrap().badge(), 2);
            let button = h.layout().children.pop().unwrap();
            let name = button.semantics.as_ref().unwrap().name.as_ref().unwrap();
            assert!(name.contains("Jump to latest") && name.contains('2'));
            assert!(
                h.perform_accessibility_action(button.id, &AccessAction::Press)
                    .handled
            );
            h.layout();
            assert!(h.widget.at_end());
            assert_eq!(h.widget.reading_position().unwrap().badge(), 0);
            h.widget.set_keys(0..100_003);
            h.layout();
            assert_eq!(h.widget.visible_keys().last(), Some(&100_002));
        }
    }
}

#[test]
fn end_belongs_to_the_editor_and_histories_follow_independently() {
    let first = shared(
        WidgetList::new(0..100, |i| Text::new(format!("Entry {i}")))
            .with_reading_position(ReadingPosition::open(Some(12))),
    );
    let second = shared(
        WidgetList::new(0..100, |i| Text::new(format!("Record {i}")))
            .with_reading_position(ReadingPosition::open(None)),
    );
    let editor = shared(TextBox::new().with_value("Draft").with_label("Reply"));
    let page = Column::new()
        .push(first.clone())
        .push(second.clone())
        .push(editor.clone());
    let mut h = HeadlessHost::new(
        WindowRoot::new(page),
        Theme::default_light(),
        640,
        760,
        2.,
        false,
    );
    h.layout();
    h.click_on("Reply").unwrap();
    h.press_key(Key::Home);
    h.press_key(Key::End);
    h.type_text(" saved");
    assert_eq!(editor.borrow().value(), "Draft saved");
    first.borrow_mut().arrived([100]);
    second.borrow_mut().arrived([100]);
    first.borrow_mut().set_keys(0..101);
    second.borrow_mut().set_keys(0..101);
    h.layout();
    assert_eq!(first.borrow().visible_keys()[0], 12);
    assert_eq!(first.borrow().reading_position().unwrap().badge(), 1);
    assert!(second.borrow().at_end());
    assert_eq!(second.borrow().reading_position().unwrap().badge(), 0);
    h.click_on("Jump to latest · 1 new").unwrap();
    h.layout();
    assert!(first.borrow().at_end());
}

#[test]
fn leaving_the_tail_pauses_follow_and_touch_or_keyboard_can_resume() {
    for touch in [true, false] {
        let list = WidgetList::new(0..50, |i| Space::fixed(10., 48. + (i % 2) as f32 * 8.))
            .with_reading_position(ReadingPosition::waiting());
        let mut h = HeadlessHost::new(list, Theme::default_light(), 320, 340, 2., true);
        h.layout();
        assert_eq!(h.widget.visible_keys()[0], 0);
        h.widget.resolve_unread(None);
        h.layout();
        assert!(h.widget.at_end());
        h.dispatch(&Event::Scroll {
            pos: Point::new(110., 80.),
            delta_x: 0.,
            delta_y: -180.,
            modifiers: Modifiers::default(),
        });
        h.layout();
        let anchor = h.widget.visible_keys()[0];
        h.widget.set_keys(0..51);
        h.widget.arrived([50, 50]);
        let node = h.layout();
        assert_eq!(h.widget.visible_keys()[0], anchor);
        assert!(!h.widget.at_end());
        if touch {
            use rusty_gui::event::TouchPhase;
            let pos = node.children.last().unwrap().bounds.center();
            for phase in [TouchPhase::Started, TouchPhase::Ended] {
                h.dispatch(&Event::Touch { id: 1, phase, pos });
            }
            for _ in 0..6 {
                h.dispatch(&Event::Tick { dt_ms: 16. });
            }
        } else {
            h.press_key(Key::Tab);
            h.press_key(Key::Enter);
        }
        h.layout();
        assert!(h.widget.at_end(), "touch={touch}");
        assert_eq!(h.widget.reading_position().unwrap().badge(), 0);
    }
}

#[test]
fn tab_from_jump_enters_the_unread_row_without_losing_the_reading_position() {
    let list = WidgetList::new(0..10_000, |i| Button::new(format!("Open {i}")))
        .with_reading_position(ReadingPosition::open(Some(9_000)));
    let mut h = HeadlessHost::new(list, Theme::default_dark(), 390, 360, 2., true);
    h.layout();
    h.press_key(Key::Tab);
    h.press_key(Key::Tab);
    assert_eq!(h.widget.focused_key(), Some(&9_000));
    assert_eq!(h.widget.visible_keys().first(), Some(&9_000));
}

#[test]
fn large_text_keeps_the_new_message_count_visible_on_a_phone() {
    let mut list = WidgetList::new(0..50, |i| Text::new(format!("Note {i}")))
        .with_reading_position(ReadingPosition::open(Some(5)));
    list.arrived(38..50);
    let theme = Theme::default_dark().with_text_scale(2.);
    let mut h = HeadlessHost::new(list, theme, 320, 640, 2., true);
    let jump = h.layout().children.pop().unwrap();
    assert!(jump.label.contains("12"));
    let natural =
        Button::new(&jump.label).measure(Constraints::loose(Size::new(1000., 640.)), &h.context());
    assert!(natural.width <= jump.bounds.width);
    h.click_on("Jump to latest · 12 new").unwrap();
    assert!(h.widget.at_end());
}
