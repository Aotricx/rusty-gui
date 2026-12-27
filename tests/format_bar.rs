//! A single toolbar stop above a document.
use FormatCommand::{Block, Clear, Link, Toggle};
use rusty_gui::{
    platform::headless::HeadlessHost,
    richtext::{BlockKind, ClearScope, Mark},
    *,
};

fn editor(text: &str) -> FormattedEditor {
    let mut editor = RichTextEditor::new().with_markdown(text);
    editor.editor_mut().select_all();
    FormatBar::new([
        Toggle(Mark::Bold),
        Toggle(Mark::Italic),
        Block(BlockKind::Quote),
        Link,
        Clear(ClearScope::All),
    ])
    .with_shortcut(Toggle(Mark::Bold), "Ctrl+B")
    .with_editor(editor)
}

#[test]
fn selecting_a_command_with_arrows_returns_to_the_same_selection() {
    let mut h = HeadlessHost::new(
        editor("**one** two"),
        Theme::default_light(),
        320,
        480,
        2.,
        true,
    );
    let tree = h.accessibility_tree();
    let bold = tree.find_by_name("Bold").unwrap();
    assert_eq!(bold.states.pressed, Some(Toggled::Mixed));
    assert_eq!(bold.shortcut.as_deref(), Some("Ctrl+B"));
    let selection = h.widget.editor().editor().selection();
    h.press_key(Key::Tab);
    h.press_key(Key::ArrowRight);
    h.press_key(Key::Enter);
    let e = h.widget.editor().editor();
    assert_eq!(e.selection(), selection);
    assert!(e.is_active(Mark::Italic));
    assert!(h.widget.ime_cursor_rect(&h.context()).is_some());
    assert!(h.press_key(Key::Tab).release_focus);
}

#[test]
fn commands_wrap_and_work_by_touch_mouse_and_accessible_press() {
    for theme in [Theme::default_light(), Theme::default_dark()] {
        for (compact, width) in [(false, 760), (true, 320), (true, 390)] {
            let mut h = HeadlessHost::new(
                editor(&"text ".repeat(500)),
                theme.clone(),
                width,
                540,
                2.,
                compact,
            );
            assert!(h.audit().is_empty(), "{:?}", h.audit());
            let tree = h.accessibility_tree();
            let bold = tree.find_by_name("Bold").unwrap();
            let clear = tree.find_by_name("Clear formatting").unwrap();
            if compact {
                assert!(clear.bounds.y >= bold.bounds.bottom() + theme.spacing.touch_gap);
                let pos = bold.bounds.center();
                let button = MouseButton::Left;
                let modifiers = Modifiers::default();
                h.dispatch_pointer(
                    &Event::PointerDown {
                        pos,
                        button,
                        modifiers,
                    },
                    PointerInfo::new(1, PointerKind::Touch),
                );
                h.dispatch_pointer(
                    &Event::PointerUp {
                        pos,
                        button,
                        modifiers,
                    },
                    PointerInfo::new(2, PointerKind::Touch),
                );
            } else {
                h.click_on("Bold").unwrap();
            }
            assert!(h.widget.editor().editor().is_active(Mark::Bold));
            assert!(
                h.perform_accessibility_action(clear.id, &AccessAction::Press)
                    .handled
            );
            assert!(!h.widget.editor().editor().is_active(Mark::Bold));
            h.click_on("Link").unwrap();
            assert!(h.widget.take_link_request());
            assert!(!h.widget.take_link_request());
        }
    }
}

#[test]
fn unconfirmed_and_read_only_documents_disable_the_bar() {
    let mut h = HeadlessHost::new(editor(""), Theme::default_dark(), 320, 480, 2., true);
    h.click_on("Rich text editor").unwrap();
    h.dispatch(&Event::Ime(ImeEvent::Start));
    let tree = h.accessibility_tree();
    let bold = tree.find_by_name("Bold").unwrap();
    assert!(bold.states.disabled);
    h.perform_accessibility_action(bold.id, &AccessAction::Press);
    assert!(!h.widget.editor().editor().is_active(Mark::Bold));
    assert!(h.widget.editor().is_composing());
    h.click_on("Bold").unwrap();
    assert!(!h.widget.editor().editor().is_active(Mark::Bold));
    h.dispatch(&Event::Ime(ImeEvent::Cancel));
    h.widget.editor_mut().set_disabled(true);
    assert!(
        h.accessibility_tree()
            .find_by_name("Bold")
            .unwrap()
            .states
            .disabled
    );
    assert!(h.audit().is_empty());
}

#[test]
fn editing_a_link_at_the_caret_updates_the_whole_styled_label() {
    let mut h = HeadlessHost::new(
        editor("[one **two** three](https://example.com/old) [next](https://example.com/next)"),
        Theme::default_dark(),
        760,
        480,
        2.,
        false,
    );
    h.widget
        .editor_mut()
        .editor_mut()
        .move_to(richtext::Pos::new(0, 6), false);
    h.click_on("Link").unwrap();
    assert!(h.widget.take_link_request());
    let editor = h.widget.editor_mut();
    let rev = editor.editor().revision();
    assert!(editor.try_edit_committed(rev, |e| e.set_link(Some("https://example.com/new".into()))));
    let copy = richtext::plain::render(editor.doc(), Default::default());
    assert_eq!(
        copy,
        "one two three <https://example.com/new> next <https://example.com/next>"
    );
    assert!(editor.editor_mut().undo());
    assert!(editor.editor().is_active(Mark::Bold));
    assert_eq!(
        editor.editor().link_at_caret().as_deref(),
        Some("https://example.com/old")
    );
}
