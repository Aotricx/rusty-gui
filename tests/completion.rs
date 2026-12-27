//! Caret placement and committed document edits.
use rusty_gui::{AccessAction, platform::headless::HeadlessHost, prelude::*, richtext::Doc};
fn choices() -> Vec<CompletionItem> {
    vec![
        CompletionItem::new("a", "Ada Lovelace").with_text("@ada "),
        CompletionItem::new("b", "Ada Lovelace").with_text("@ada2 "),
    ]
}
fn field() -> Completion<TextBox> {
    let mut f = TextBox::new().with_label("To").with_value("é @Ada L→");
    f.set_caret(8);
    Completion::new(f).with_tab_accept(true)
}
fn host<W: Widget>(widget: W) -> HeadlessHost<W> {
    let id = widget.id();
    let mut h = HeadlessHost::new(widget, Theme::default_dark(), 420, 320, 2., false);
    h.focused = Some(id);
    h.layout();
    h
}
#[test]
fn only_a_current_range_can_replace_text_and_the_suffix_survives() {
    let mut h = host(field());
    assert!(h.widget.begin(1..9).is_none());
    assert!(h.widget.begin(3..10).is_none());
    let token = h.widget.begin(3..9).unwrap();
    assert!(h.widget.supply(token, choices()));
    h.layout();
    assert_eq!(h.widget.active_key(), Some("a"));
    h.press_key(Key::ArrowDown);
    h.press_key(Key::Tab);
    assert_eq!(h.widget.editor().value(), "é @ada2 →");
    let accepted = h.widget.take_intent().unwrap();
    assert_eq!((accepted.key.as_str(), accepted.range), ("b", 3..9));
    assert!(!h.widget.editor_mut().was_submitted());
    assert!(!h.widget.supply(token, choices()));
}
#[test]
fn escape_suppresses_reopening_and_tab_can_leave() {
    let mut h = host(field());
    let token = h.widget.begin(3..9).unwrap();
    h.widget.supply(token, choices());
    h.layout();
    assert!(h.press_key(Key::Escape).handled);
    assert_eq!(h.focused, Some(h.widget.id()));
    assert!(h.widget.begin(3..9).is_none());
    assert!(!h.press_key(Key::Tab).handled);
    h.type_text("o");
    assert!(h.widget.begin(3..10).is_some());
}
#[test]
fn no_replacement_after_a_move_or_an_edit() {
    let mut h = host(field());
    let first = h.widget.begin(3..9).unwrap();
    h.widget.editor_mut().set_caret(3);
    assert!(!h.widget.supply(first, choices()));
    h.widget.editor_mut().set_caret(8);
    let second = h.widget.begin(3..9).unwrap();
    h.widget.editor_mut().set_value("é @Ada L!");
    assert!(!h.widget.supply(second, choices()));
}
#[test]
fn ime_confirmation_then_command_does_not_add_a_newline() {
    let mut h = host(Completion::new(TextEditor::new().with_label("Note")));
    h.dispatch(&Event::Ime(ImeEvent::Preedit {
        text: "/é".into(),
        selection: None,
        replacement: None,
    }));
    assert!(h.widget.begin(0..3).is_none());
    h.dispatch(&Event::Ime(ImeEvent::Commit {
        text: "/é".into(),
        replacement: None,
    }));
    let token = h.widget.begin(0..3).unwrap();
    h.widget
        .supply(token, vec![CompletionItem::new("format", "Format")]);
    h.layout();
    h.press_key(Key::Enter);
    assert_eq!(h.widget.take_intent().unwrap().range, 0..3);
    assert_eq!(h.widget.editor().value(), "/é");
    assert!(h.widget.supply(token, choices()));
    h.layout();
    h.press_key(Key::ArrowUp);
    h.press_key(Key::Enter);
    assert_eq!(h.widget.editor().value(), "@ada2 ");
}
#[test]
fn rich_mentions_keep_identity_and_undo_together() {
    let mut rich = RichTextEditor::new();
    rich.set_doc(Doc::from_plain("Hello\n@A"));
    let mut h = host(Completion::new(rich));
    let token = h.widget.begin(6..8).unwrap();
    h.widget.supply(
        token,
        vec![CompletionItem::new("ada", "Ada").with_mention("@Ada")],
    );
    h.layout();
    h.press_key(Key::Enter);
    assert_eq!(
        h.widget.editor().doc().mentions(),
        vec![("ada".to_string(), "@Ada".to_string())]
    );
    h.widget.editor_mut().editor_mut().undo();
    assert_eq!(h.widget.editor().doc().plain_text(), "Hello\n@A");
}
#[test]
fn empty_and_pass_through_choices_leave_enter_to_field() {
    for rows in [
        vec![],
        vec![CompletionItem::new("a", "Ada").with_enter(false)],
    ] {
        let mut h = host(field());
        let token = h.widget.begin(3..9).unwrap();
        h.widget.supply(token, rows);
        h.layout();
        h.press_key(Key::Enter);
        assert!(h.widget.editor_mut().was_submitted());
        assert!(h.widget.take_intent().is_none());
    }
}
#[test]
fn popup_flips_and_touch_or_reader_keeps_focus() {
    for theme in [Theme::default_light(), Theme::default_dark()] {
        for (compact, w) in [(false, 580), (true, 320), (true, 390)] {
            let mut view = field();
            let token = view.begin(3..9).unwrap();
            view.supply(
                token,
                vec![
                    CompletionItem::new("x", "Unavailable").with_disabled(true),
                    CompletionItem::new("doc", "É".repeat(200)).with_text("File"),
                ],
            );
            let mut h =
                HeadlessHost::new(view, theme.clone(), w, 320, 2., compact).with_padding(Insets {
                    top: 240.,
                    ..Default::default()
                });
            h.focused = Some(h.widget.id());
            h.layout();
            assert!(h.widget.overlay_bounds().unwrap().bottom() <= 240.);
            assert!(h.audit().is_empty(), "{:?}", h.audit());
            let tree = h.accessibility_tree();
            let row = tree.find_by_name(&"É".repeat(200)).unwrap();
            if compact {
                let (pos, button, modifiers) =
                    (row.bounds.center(), MouseButton::Left, Modifiers::default());
                for e in [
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
                    h.dispatch_pointer(&e, PointerInfo::new(4, PointerKind::Touch));
                }
            } else {
                h.perform_accessibility_action(row.id, &AccessAction::Press);
            }
            assert_eq!(h.widget.editor().value(), "é File→");
            assert_eq!(h.focused, Some(h.widget.id()));
        }
    }
}

#[test]
fn mouse_accepts_the_last_visible_command_from_a_large_catalog() {
    let mut h = host(field());
    let token = h.widget.begin(3..9).unwrap();
    let items = (0..100_000)
        .map(|i| CompletionItem::new(i.to_string(), format!("Command {i}")))
        .collect();
    h.widget.supply(token, items);
    h.layout();
    h.press_key(Key::End);
    h.click_on("Command 99999").unwrap();
    assert_eq!(h.widget.take_intent().unwrap().key, "99999");
    assert_eq!(h.widget.editor().value(), "é @Ada L→");
}

#[test]
fn escape_while_waiting_cancels_a_late_result() {
    let mut h = host(field());
    let token = h.widget.begin(3..9).unwrap();
    assert!(h.press_key(Key::Escape).handled);
    assert!(!h.widget.supply(token, choices()));
    assert!(h.widget.begin(3..9).is_none());
    assert_eq!(h.focused, Some(h.widget.id()));
    assert_eq!(h.widget.editor().value(), "é @Ada L→");
}

#[test]
fn a_composer_offers_names_and_takes_text_where_the_caret_stands() {
    let mut composer = Composer::new(ComposerStyle::Minimal);
    composer.set_value("Hello @Ad");
    composer.insert("a");
    let mut h = host(Completion::new(composer).with_tab_accept(true));
    let token = h.widget.begin(6..10).unwrap();
    assert!(h.widget.supply(token, choices()));
    h.layout();
    h.press_key(Key::Enter);
    assert_eq!(h.widget.editor().value(), "Hello @ada ");
    assert!(h.widget.editor_mut().take_action().is_none(), "Enter chose");
    h.widget.editor_mut().insert("🎉");
    assert_eq!(h.widget.editor().value(), "Hello @ada 🎉");
    assert_eq!(h.widget.editor().editor().caret(), 12);
}
#[test]
fn a_prompt_input_offers_names_and_takes_text_where_the_caret_stands() {
    let mut prompt = PromptInput::new().with_value("Hello @Ad");
    prompt.insert("a");
    let mut h = host(Completion::new(prompt));
    let token = h.widget.begin(6..10).unwrap();
    assert!(h.widget.supply(token, choices()));
    h.layout();
    h.press_key(Key::Enter);
    assert_eq!(h.widget.editor().value(), "Hello @ada ");
}
