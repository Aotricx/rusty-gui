//! Keyboard navigation and reversible structural splices.
#![allow(clippy::unwrap_used)]
use rusty_gui::{platform::headless::HeadlessHost, *};

#[test]
fn enter_follows_the_local_structure_and_line_ending() {
    for (before, after) in [
        ("abc|def", "abc\n\ndef"),
        ("- one|", "- one\n- "),
        ("  3. three|", "  3. three\n  4. "),
        ("* [x] done|", "* [x] done\n* [ ] "),
        ("  > quote|", "  > quote\n  > "),
        ("> |", ""),
        ("- [ ] |", ""),
        ("# Head\r\n\r\none|two", "# Head\r\n\r\none\r\n\r\ntwo"),
        ("a|b\n-|- \nx|y§", "a|b\n-|- \nx|y\n"),
        (
            "\x60\x60\x60\nabc|\n\x60\x60\x60",
            "\x60\x60\x60\nabc\n\n\x60\x60\x60",
        ),
        ("~~~\na\n~~~|", "~~~\na\n~~~\n\n"),
    ] {
        let mark = if before.contains('§') { '§' } else { '|' };
        let i = before.find(mark).unwrap();
        let original = before.replace(mark, "");
        let mut doc = SourceBlocks::parse(original.clone());
        let edit = BlockEdit::plan(&doc, i..i, Key::Enter).unwrap();
        assert!(doc.apply(&edit));
        assert_eq!(doc.source(), after);
        assert!(doc.apply(&edit.inverse()));
        assert_eq!(doc.source(), original);
    }
}

#[test]
fn join_from_either_side_and_split_over_selection_undo_exactly() {
    let mut doc = SourceBlocks::parse("é\r\n \r\nnext");
    for (i, key) in [(2, Key::Delete), (7, Key::Backspace)] {
        let edit = BlockEdit::plan(&doc, i..i, key).unwrap();
        assert_eq!(edit.selection(), 2..2);
        assert!(doc.apply(&edit));
        assert_eq!(doc.source(), "énext");
        assert!(doc.apply(&edit.inverse()));
    }
    let edit = BlockEdit::plan(&doc, 7..9, Key::Enter).unwrap();
    assert!(doc.apply(&edit));
    assert!(doc.apply(&edit.inverse()));
    assert_eq!(edit.inverse().selection(), 7..9);
    assert_eq!(doc.source(), "é\r\n \r\nnext");
    assert!(BlockEdit::plan(&doc, 8..8, Key::Backspace).is_none());
}
#[test]
fn arrows_cross_only_at_edges_and_undo_reopens_the_right_block() {
    let mut h = HeadlessHost::new(
        LiveNote::new(SourceBlocks::parse("a\n\nb")),
        Theme::default_dark(),
        320,
        360,
        2.,
        true,
    );
    h.focused = Some(h.widget.id());
    h.widget.activate_at(0);
    h.press_key(Key::ArrowRight);
    assert_eq!(h.widget.selection(), Some(1..1));
    h.press_key(Key::ArrowRight);
    assert_eq!(h.widget.selection(), Some(3..3));
    h.press_key(Key::Backspace);
    assert_eq!(h.widget.source(), "ab");
    assert!(h.widget.undo());
    assert_eq!(h.widget.source(), "a\n\nb");
    assert_eq!(h.widget.selection(), Some(3..3));
    h.press_key(Key::ArrowLeft);
    assert_eq!(h.widget.selection(), Some(1..1));
    h.press_key(Key::Enter);
    h.type_text("middle");
    assert_eq!(h.widget.source(), "a\n\nmiddle\n\nb");
}
