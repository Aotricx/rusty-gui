//! Reversible Markdown formatting from commands and keyboard shortcuts.
#![allow(clippy::unwrap_used)]
use FormatStyle::*;
use rusty_gui::{platform::headless::HeadlessHost, *};

#[test]
fn marks_toggle_without_losing_literal_ticks_or_surrounding_bytes() {
    for (style, plain, styled) in [
        (Bold, "é", "**é**"),
        (Italic, "word", "*word*"),
        (Strike, "old", "~~old~~"),
        (Code, "a\x60b", "\x60\x60a\x60b\x60\x60"),
        (Code, "\x60x\x60z", "\x60\x60 \x60x\x60z \x60\x60"),
    ] {
        let s = format!("start {plain} end\r\n\r\n:::keep");
        let mut doc = SourceBlocks::parse(&s);
        let edit = FormatEdit::plan(&doc, 6..6 + plain.len(), style).unwrap();
        assert!(doc.apply(&edit));
        assert_eq!(doc.source(), s.replacen(plain, styled, 1));
        let undo = FormatEdit::plan(&doc, edit.selection(), style).unwrap();
        assert!(doc.apply(&undo));
        assert_eq!(doc.source(), s);
    }
}
#[test]
fn whole_lines_keep_indentation_trailing_spaces_and_mixed_endings() {
    let mut doc = SourceBlocks::parse("  one  \r\n\ttwo\n\n---");
    let edit = FormatEdit::plan(&doc, 3..12, Quote).unwrap();
    assert!(doc.apply(&edit));
    assert_eq!(doc.source(), "  > one  \r\n\t> two\n\n---");
    assert!(doc.apply(&edit.inverse()));
    assert!(FormatEdit::plan(&doc, 0..doc.source().len(), Heading(1)).is_none());
    let doc = SourceBlocks::parse("a|b\n-|-\n1|2");
    assert!(FormatEdit::plan(&doc, 0..3, Bullet).is_none());
}
#[test]
fn links_are_data_and_a_caret_gets_editable_words() {
    let mut doc = SourceBlocks::parse("a[b]");
    let edit = FormatEdit::plan(&doc, 0..4, Link("https://example.com")).unwrap();
    assert!(doc.apply(&edit));
    assert_eq!(doc.source(), r"[a\[b\]](https://example.com)");
    assert!(FormatEdit::plan(&doc, 0..0, Link("javascript:alert")).is_none());
    let empty = SourceBlocks::parse("");
    let edit = FormatEdit::plan(&empty, 0..0, Bold).unwrap();
    assert_eq!(&edit.text()[edit.selection()], "text");
    assert_eq!(
        FormatEdit::plan(&empty, 0..0, Template("|a|\n|-|"))
            .unwrap()
            .text(),
        "|a|\n|-|"
    );
}
#[test]
fn shortcuts_and_toolbar_apply_the_same_undoable_change() {
    for shortcut in [false, true] {
        let mut h = HeadlessHost::new(
            LiveNote::new(SourceBlocks::parse("café")),
            Theme::default_light(),
            320,
            380,
            2.,
            false,
        );
        h.focused = Some(h.widget.id());
        h.widget.activate_at(0);
        h.layout();
        let modifiers = Modifiers {
            ctrl: !cfg!(target_os = "macos"),
            meta: cfg!(target_os = "macos"),
            ..Modifiers::default()
        };
        h.dispatch(&Event::KeyDown {
            key: Key::Character('a'),
            modifiers,
            keypad: false,
        });
        if shortcut {
            h.dispatch(&Event::KeyDown {
                key: Key::Character('b'),
                modifiers,
                keypad: false,
            });
        } else {
            assert!(h.widget.format(Bold));
        }
        assert_eq!(h.widget.source(), "**café**");
        assert_eq!(h.widget.selection(), Some(2..7));
        assert!(h.widget.undo());
        assert_eq!(h.widget.source(), "café");
        assert_eq!(h.widget.selection(), Some(0..5));
        assert!(h.widget.redo());
        assert_eq!(h.widget.source(), "**café**");
    }
}
