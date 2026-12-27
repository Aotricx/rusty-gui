//! Manual text resolution through the real controls.
#[path = "common/hand.rs"]
mod hand;
use ConflictSide::*;
use rusty_gui::{platform::headless::HeadlessHost, *};

fn parts(text: &str) -> Vec<ConflictPart> {
    vec![
        ConflictPart::clean("Title\n"),
        ConflictPart::new("one", "A\n", text),
        ConflictPart::clean("End\n"),
        ConflictPart::new("two", "old", "").with_initial(Second),
    ]
}
#[test]
fn only_matching_versions_keep_decisions_and_merge_in_source_order() {
    let source = parts("B\n");
    let mut view = ConflictChoices::new(source.clone());
    assert_eq!(view.result(), None);
    assert!(view.choose("one", Both));
    assert_eq!(view.result().as_deref(), Some("Title\nA\nB\nEnd\n"));
    view.set_parts(source.clone());
    assert_eq!(view.decisions(), [("one", Both), ("two", Second)]);
    view.set_parts(parts("new"));
    assert_eq!(view.result(), None);
    view.choose("one", First);
    view.choose("two", Deferred);
    assert!(view.result().is_none());
    assert_eq!(source, parts("B\n"));
    assert_eq!(ConflictChoices::new(vec![]).result().as_deref(), Some(""));
}

#[test]
fn deletion_and_long_text_have_named_reachable_choices() {
    for theme in [Theme::default_dark(), Theme::default_light()] {
        for compact in [false, true] {
            let view = shared(ConflictChoices::new(vec![
                ConflictPart::clean("Opening"),
                ConflictPart::new("a", "", "New text").with_labels("Local", "Incoming"),
            ]));
            let mut h = HeadlessHost::new(
                WindowRoot::new(view.clone()),
                theme.clone(),
                if compact { 320 } else { 640 },
                620,
                1.,
                compact,
            );
            assert!(h.audit().is_empty(), "{:?}", h.audit());
            assert!(h.accessibility_tree().find_by_name("Removed").is_some());
            h.press_key(Key::Tab);
            h.press_key(Key::Character(' '));
            assert_eq!(view.borrow().result().as_deref(), Some("Opening"));
            h.click_on("Incoming").unwrap();
            assert_eq!(view.borrow().result().as_deref(), Some("OpeningNew text"));
            let id = h
                .accessibility_tree()
                .find_by_name("Decide later")
                .unwrap()
                .id;
            assert!(
                h.perform_accessibility_action(id, &AccessAction::Press)
                    .handled
            );
            assert_eq!(view.borrow().result(), None);
            view.borrow_mut().set_parts(parts(&"é → ".repeat(1000)));
            assert!(h.audit().is_empty(), "{:?}", h.audit());
        }
    }
    let mut finger = hand::Hand::new(ConflictChoices::new(vec![ConflictPart::new(
        "id", "A", "B",
    )]));
    let p = finger
        .host
        .accessibility_tree()
        .find_by_name("Keep both")
        .unwrap()
        .bounds
        .center();
    finger.tap(p);
    assert_eq!(finger.host.widget.result().as_deref(), Some("AB"));
}
