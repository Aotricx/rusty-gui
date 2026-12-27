//! Typed and pasted drafts use the same token boundaries.
use rusty_gui::{
    AccessAction,
    clipboard::{Clipboard, MemoryClipboard},
    platform::headless::HeadlessHost,
    prelude::*,
};

fn addresses() -> TagInput {
    TagInput::new([""; 0])
        .with_edit_on_backspace(true)
        .with_tokenizer(recipient_tokens)
        .with_validation(|value| {
            if value.contains('@') {
                Ok(())
            } else {
                Err("Missing address".into())
            }
        })
}

#[test]
fn quotes_protect_commas_and_partial_tokens_stay_editable() {
    let mut clipboard = MemoryClipboard::new();
    let input = r#""Lovelace, Ada" <ada@example.com>;grace@example.com,unresolved"#;
    clipboard.write_text(input).unwrap();
    for paste in [true, false] {
        let mut h = HeadlessHost::new(
            addresses().with_clipboard(clipboard.clone()),
            Theme::default_dark(),
            480,
            360,
            2.,
            false,
        );
        h.press_key(Key::Tab);
        if paste {
            h.dispatch(&Event::KeyDown {
                key: Key::Character('v'),
                modifiers: Modifiers {
                    ctrl: true,
                    meta: true,
                    ..Default::default()
                },
                keypad: false,
            });
        } else {
            h.type_text(input);
        }
        assert_eq!(
            h.widget.tags().collect::<Vec<_>>(),
            [r#""Lovelace, Ada" <ada@example.com>"#, "grace@example.com"]
        );
        assert_eq!(h.widget.draft(), "unresolved");
        h.press_key(Key::Enter);
        assert_eq!(h.widget.invalid_reason(2), Some("Missing address"));
        h.press_key(Key::Backspace);
        assert_eq!(h.widget.take_edit().as_deref(), Some("unresolved"));
        h.type_text("@example.com");
        h.press_key(Key::Enter);
        assert!(h.widget.is_valid());
        h.widget.set_draft("GRACE@example.com");
        h.press_key(Key::Enter);
        assert_eq!(h.widget.tags().count(), 3);
        h.widget.set_draft("\"Unfinished, name");
        assert_eq!(h.widget.commit_draft(), "\"Unfinished, name");
    }
}

#[test]
fn independent_edit_and_remove_actions_work_across_input_modes() {
    for theme in [Theme::default_dark(), Theme::default_light()] {
        for (compact, width) in [(false, 600), (true, 320), (true, 390)] {
            let mut field = addresses();
            field.add("ada@example.com");
            field.add("x");
            field.add("雪".repeat(150));
            let mut h = HeadlessHost::new(field, theme.clone(), width, 450, 2., compact);
            let issues = h.audit();
            assert!(issues.is_empty(), "{issues:#?}");
            let tree = h.accessibility_tree();
            let edit = tree.find_by_name("Edit ada@example.com").unwrap();
            let close = tree.find_by_name("Remove ada@example.com").unwrap();
            if compact {
                assert!(edit.bounds.width >= 44. && close.bounds.height >= 44.);
                assert!(close.bounds.x - edit.bounds.right() >= 8.);
            }
            let pos = edit.bounds.center();
            let button = MouseButton::Left;
            let modifiers = Modifiers::default();
            for ev in [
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
                h.dispatch_pointer(&ev, PointerInfo::new(7, PointerKind::Touch));
            }
            assert_eq!(h.widget.draft(), "ada@example.com");
            h.press_key(Key::Enter);
            h.click_on("Remove ada@example.com").unwrap();
            let tree = h.accessibility_tree();
            let edit = tree.iter().find(|n| n.label.starts_with("Edit x")).unwrap();
            assert!(edit.label.contains("Missing address"));
            h.perform_accessibility_action(edit.id, &AccessAction::Press);
            assert_eq!(h.widget.draft(), "x");
            assert_eq!(h.widget.tags().count(), 1);
        }
    }
}

#[test]
fn a_custom_separator_keeps_the_remainder() {
    let mut h = HeadlessHost::new(
        TagInput::new([""; 0])
            .with_limit(2)
            .with_tokenizer(|s, force| {
                let mut parts = s.split('|').map(str::to_owned).collect::<Vec<_>>();
                let rest = if force {
                    String::new()
                } else {
                    parts.pop().unwrap_or_default()
                };
                (parts, rest)
            }),
        Theme::default_dark(),
        400,
        240,
        2.,
        false,
    );
    h.press_key(Key::Tab);
    h.type_text("a,b|part");
    assert_eq!(h.widget.tags().collect::<Vec<_>>(), ["a,b"]);
    assert_eq!(h.widget.draft(), "part");
    h.widget.set_draft("part|third");
    assert_eq!(h.widget.commit_draft(), "part|third");
    assert_eq!(h.widget.tags().count(), 1);
    h.widget.remove(0);
    assert_eq!(h.widget.commit_draft(), "");
    assert_eq!(h.widget.tags().collect::<Vec<_>>(), ["part", "third"]);
}

#[test]
fn a_pasted_column_replaces_the_selection_and_honors_escapes() {
    let mut clipboard = MemoryClipboard::new();
    clipboard
        .write_text("Ada\\, A <a@example.com>\r\nb@example.com")
        .unwrap();
    let mut h = HeadlessHost::new(
        addresses().with_clipboard(clipboard),
        Theme::default_light(),
        480,
        300,
        2.,
        false,
    );
    h.press_key(Key::Tab);
    h.type_text("replacement");
    for ch in ['a', 'v'] {
        h.dispatch(&Event::KeyDown {
            key: Key::Character(ch),
            modifiers: Modifiers {
                ctrl: true,
                meta: true,
                ..Default::default()
            },
            keypad: false,
        });
    }
    h.press_key(Key::Enter);
    assert_eq!(
        h.widget.tags().collect::<Vec<_>>(),
        ["Ada\\, A <a@example.com>", "b@example.com"]
    );
    h.press_key(Key::ArrowLeft);
    h.press_key(Key::Enter);
    assert_eq!(h.widget.draft(), "b@example.com");
}
