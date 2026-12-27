//! Stable recipients with duplicate names and a draft alongside them.
use rusty_gui::{AccessAction, platform::headless::HeadlessHost, prelude::*};

fn person(id: &str, address: &str) -> IdentityToken {
    IdentityToken::new(id, "Ada Lovelace", address).with_avatar(Avatar::new("Ada Lovelace"))
}

#[test]
fn identical_names_are_distinct_and_refresh_never_redirects_a_recipient() {
    let mut field = TagInput::new(["unknown"]).with_identities([
        person("one", "a@example.com"),
        person("two", "b@example.com"),
    ]);
    assert!(!field.accept(person("one", "other@example.com")));
    assert!(!field.accept(person("three", "A@example.com")));
    assert_eq!(
        field.tags().collect::<Vec<_>>(),
        ["unknown", "a@example.com", "b@example.com"]
    );
    assert!(field.resolve(0, person("three", "c@example.com")));
    field.reconcile([
        IdentityToken::new("one", "Ada", "a@example.com"),
        person("two", "other@example.com"),
    ]);
    assert_eq!(field.identity(1).unwrap().label(), "Ada");
    assert_eq!(field.identity(1).unwrap().id(), "one");
    assert_eq!(
        field.unresolved().collect::<Vec<_>>(),
        ["c@example.com", "b@example.com"]
    );
    assert!(field.edit_id("one"));
    assert_eq!(field.take_edited_id().as_deref(), Some("one"));
    assert_eq!(field.draft(), "a@example.com");
}

#[test]
fn press_the_named_identity_without_losing_unresolved_text() {
    for theme in [Theme::default_dark(), Theme::default_light()] {
        for (width, compact) in [(320, true), (390, true), (560, false)] {
            let field = TagInput::new(["undecided"]).with_identities([
                person("one", "a@example.com"),
                person("two", "b@example.com"),
            ]);
            let mut h = HeadlessHost::new(field, theme.clone(), width, 480, 2., compact);
            let issues = h.audit();
            assert!(issues.is_empty(), "{issues:#?}");
            let tree = h.accessibility_tree();
            let edit = tree
                .find_by_name("Edit Ada Lovelace, b@example.com")
                .unwrap();
            h.perform_accessibility_action(edit.id, &AccessAction::Press);
            assert_eq!(h.widget.take_edited_id().as_deref(), Some("two"));
            assert_eq!(h.widget.draft(), "b@example.com");
            h.press_key(Key::Enter);
            assert_eq!(
                h.widget.unresolved().collect::<Vec<_>>(),
                ["undecided", "b@example.com"]
            );
            h.click_on("Remove Ada Lovelace, a@example.com").unwrap();
            assert!(h.widget.take_changed());
            h.widget.set_draft("Ada");
            assert!(h.widget.accept(person("one", "a@example.com")));
            assert_eq!(h.widget.draft(), "");
            let tree = h.accessibility_tree();
            let pos = tree
                .find_by_name("Edit Ada Lovelace, a@example.com")
                .unwrap()
                .bounds
                .center();
            let button = MouseButton::Left;
            let modifiers = Modifiers::default();
            for event in [
                Event::PointerDown {
                    pos,
                    button,
                    modifiers,
                },
                Event::PointerUp {
                    pos,
                    button,
                    modifiers,
                },
            ] {
                h.dispatch_pointer(&event, PointerInfo::new(3, PointerKind::Touch));
            }
            assert_eq!(h.widget.draft(), "a@example.com");
        }
    }
}

#[test]
fn a_large_directory_refresh_keeps_the_last_matching_address() {
    let mut field = TagInput::new([""; 0]).with_identities([person("99999", "ada@example.com")]);
    field.reconcile(
        (0..100_000)
            .map(|i| IdentityToken::new(i.to_string(), format!("Person {i}"), "ada@example.com")),
    );
    assert_eq!(field.identity(0).unwrap().label(), "Person 99999");
    assert_eq!(field.remove_id("99999").as_deref(), Some("ada@example.com"));
    assert!(field.tags().next().is_none());
}
