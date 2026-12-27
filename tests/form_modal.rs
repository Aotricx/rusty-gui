//! Form routing, focus and dismissal.
#[path = "common/hand.rs"]
mod hand;
use rusty_gui::{platform::headless::HeadlessHost, *};

fn focus<W: Widget>(h: &mut HeadlessHost<W>) -> String {
    h.accessibility_tree()
        .focused()
        .map(|n| n.label.clone())
        .unwrap_or_default()
}
#[test]
fn edits_survive_validation_and_discard_cancellation() {
    for theme in [Theme::default_dark(), Theme::default_light()] {
        for compact in [false, true] {
            let layers = shared_layers();
            let name = shared(TextBox::new());
            let choice = shared(PickList::new(["Read", "Edit"]).with_layers(layers.clone()));
            let body = Column::new()
                .push(FormRow::new("Access", choice.clone()))
                .push(FormRow::new("Name", name.clone()));
            let mut h = HeadlessHost::new(
                WindowRoot::new(Column::new().push(Button::new("Edit person"))),
                theme.clone(),
                if compact { 320 } else { 700 },
                560,
                1.,
                compact,
            );
            h.press_key(Key::Tab);
            h.widget.show(
                "person",
                Dialog::new("Edit details")
                    .with_layers(layers)
                    .with_form(body, Some(name.id())),
            );
            h.dispatch(&Event::Wake);
            h.layout();
            assert_eq!(focus(&mut h), "Name");
            h.dispatch(&Event::Ime(ImeEvent::Preedit {
                text: "é".into(),
                selection: None,
                replacement: None,
            }));
            assert!(name.borrow().composition().is_some());
            assert!(h.widget.ime_cursor_rect(&h.context()).is_some());
            h.dispatch(&Event::Ime(ImeEvent::Cancel));
            h.type_text("Ada");
            h.press_key(Key::Tab);
            assert_eq!(focus(&mut h), "Cancel");
            h.dispatch(&Event::KeyDown {
                key: Key::Tab,
                modifiers: Modifiers {
                    shift: true,
                    ..Default::default()
                },
                keypad: false,
            });
            assert_eq!(focus(&mut h), "Name");
            h.click_on("Access").unwrap();
            assert!(choice.borrow().is_open());
            assert!(h.audit().is_empty(), "{:?}", h.audit());
            h.press_key(Key::Escape);
            assert!(!choice.borrow().is_open());
            assert!(h.widget.is_dialog_open());
            let confirm = h.accessibility_tree().find_by_name("Confirm").unwrap().id;
            assert!(
                h.perform_accessibility_action(confirm, &AccessAction::Press)
                    .handled
            );
            assert_eq!(
                h.widget.take_answer("person"),
                Some(DialogResult::Confirmed)
            );
            assert!(h.widget.is_dialog_open());
            h.widget.set_dialog_dirty(true);
            h.click_on("Cancel").unwrap();
            h.click_on("Keep editing").unwrap();
            assert_eq!(name.borrow().value(), "Ada");
            h.press_key(Key::Escape);
            h.click_on("Discard").unwrap();
            assert_eq!(
                h.widget.take_answer("person"),
                Some(DialogResult::Discarded)
            );
            assert_eq!(focus(&mut h), "Edit person");
        }
    }
}
fn shared_layers() -> std::rc::Rc<std::cell::RefCell<LayerStack>> {
    Default::default()
}

#[test]
fn tall_sheet_keeps_actions_in_reach_and_does_not_lose_content_on_outside_press() {
    let field = shared(TextBox::new());
    let mut hand = hand::Hand::new(WindowRoot::new(Button::new("Edit")));
    hand.host.compact = true;
    hand.host.widget.show(
        "edit",
        Dialog::new("Address").with_form(
            Column::new()
                .push(Text::new("A line\n".repeat(60)))
                .push(FormRow::new("City", field.clone())),
            Some(field.id()),
        ),
    );
    hand.host.dispatch(&Event::Wake);
    let pos = hand
        .host
        .accessibility_tree()
        .find(field.id())
        .unwrap()
        .bounds
        .center();
    assert!(hand.host.viewport().contains_half_open(pos));
    hand.tap(pos);
    hand.host.type_text("London");
    assert_eq!(field.borrow().value(), "London");
    let save = hand
        .host
        .accessibility_tree()
        .find_by_name("Confirm")
        .unwrap()
        .bounds
        .center();
    hand.tap(save);
    assert_eq!(
        hand.host.widget.take_answer("edit"),
        Some(DialogResult::Confirmed)
    );
    hand.host.widget.close_dialog();
    assert!(!hand.host.widget.is_dialog_open());
    hand.host
        .widget
        .show("short", Dialog::new("Edit").with_form(TextBox::new(), None));
    hand.host.dispatch(&Event::Wake);
    hand.host.layout();
    hand.tap(Point::new(8., 8.));
    assert_eq!(
        hand.host.widget.take_answer("short"),
        Some(DialogResult::Cancelled)
    );
    assert!(hand.host.widget.is_dialog_open());
}

#[test]
fn fitted_actions_line_up_with_the_heading_and_leave_no_unused_sheet() {
    for theme in [Theme::default_light(), Theme::default_dark()] {
        for compact in [true, false] {
            let mut host = HeadlessHost::new(
                WindowRoot::new(Column::new()),
                theme.clone(),
                if compact { 360 } else { 940 },
                720,
                2.,
                compact,
            );
            let action = shared(Button::new("Choose"));
            host.widget.show(
                "choices",
                Dialog::new("Options")
                    .with_fitted_content(Column::new().push(action.clone()), Some(action.id())),
            );
            host.dispatch(&Event::Wake);
            host.layout();
            let tree = host.accessibility_tree();
            let bounds = tree
                .iter()
                .find(|n| n.access_role == AccessRole::Dialog)
                .unwrap()
                .bounds;
            let button = tree.find_by_name("Choose").unwrap().bounds;
            let title = tree
                .iter()
                .find(|n| n.label == "Options" && n.access_role != AccessRole::Dialog)
                .unwrap()
                .bounds;
            assert!((title.x - button.x).abs() < 1.);
            assert!(bounds.bottom() - button.bottom() < theme.spacing.s8 * 1.5);
            assert!(host.audit().is_empty(), "{:?}", host.audit());
            host.press_key(Key::Enter);
            assert!(action.borrow_mut().was_clicked());
        }
    }
}
