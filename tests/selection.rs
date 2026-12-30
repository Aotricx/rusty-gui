//! Integration tests for text selection, cursor navigation, Unicode grapheme safety,
//! pointer click/drag selection, and undo/redo history in `EditorState`.

use rusty_gui::font::FontWeight;
use rusty_gui::text::{
    Edit, EditorState, History, Movement, Selection, TextBuffer, TextLayout, TextPosition,
    clamp_to_char_boundary, clamp_to_grapheme_boundary, next_grapheme, next_word, prev_grapheme,
    prev_word,
};

#[test]
fn shift_arrow_home_end_and_reversed_selection_collapse() {
    let mut editor = EditorState::single_line("hello world");
    // Caret starts at end (11). Move to index 5 (after "hello").
    editor.apply(Edit::Move(Movement::DocStart), None);
    for _ in 0..5 {
        editor.apply(Edit::Move(Movement::Right), None);
    }
    assert_eq!(editor.selection, Selection::caret(5));

    // Shift+Left creates a reversed selection (head < anchor).
    editor.apply(Edit::Extend(Movement::Left), None);
    editor.apply(Edit::Extend(Movement::Left), None);
    assert_eq!(editor.selection, Selection::new(5, 3));
    assert!(editor.selection.is_reversed());
    assert_eq!(editor.selected_text(), "lo");

    // Shift+Home extends head all the way to 0 while keeping anchor at 5.
    editor.apply(Edit::Extend(Movement::LineStart), None);
    assert_eq!(editor.selection, Selection::new(5, 0));
    assert_eq!(editor.selected_text(), "hello");

    // Unshifted Left collapses to start (0).
    editor.apply(Edit::Move(Movement::Left), None);
    assert_eq!(editor.selection, Selection::caret(0));

    // Shift+End selects to end (11), then unshifted Right collapses to end (11).
    editor.apply(Edit::Extend(Movement::LineEnd), None);
    assert_eq!(editor.selection, Selection::new(0, 11));
    assert!(!editor.selection.is_reversed());
    editor.apply(Edit::Move(Movement::Right), None);
    assert_eq!(editor.selection, Selection::caret(11));

    // Reversed selection collapses to start on Left and end on Right.
    editor.selection = Selection::new(9, 2);
    editor.apply(Edit::Move(Movement::Right), None);
    assert_eq!(editor.selection, Selection::caret(9));

    editor.selection = Selection::new(9, 2);
    editor.apply(Edit::Move(Movement::Left), None);
    assert_eq!(editor.selection, Selection::caret(2));
}

#[test]
fn option_word_navigation_and_selection() {
    let mut editor = EditorState::single_line("alpha beta_two  gamma!");
    editor.apply(Edit::Move(Movement::DocStart), None);

    // Option+Right jumps to end of each word.
    editor.apply(Edit::Move(Movement::WordRight), None);
    assert_eq!(editor.selection, Selection::caret(5)); // after "alpha"

    // Shift+Option+Right extends over " beta_two".
    editor.apply(Edit::Extend(Movement::WordRight), None);
    assert_eq!(editor.selection, Selection::new(5, 14));
    assert_eq!(editor.selected_text(), " beta_two");

    // Option+Left from end jumps backward word-by-word.
    editor.apply(Edit::Move(Movement::DocEnd), None);
    editor.apply(Edit::Move(Movement::WordLeft), None);
    assert_eq!(editor.selection, Selection::caret(21)); // before "!"
    editor.apply(Edit::Move(Movement::WordLeft), None);
    assert_eq!(editor.selection, Selection::caret(16)); // before "gamma"
    editor.apply(Edit::Extend(Movement::WordLeft), None);
    assert_eq!(editor.selection, Selection::new(16, 6));
    assert_eq!(editor.selected_text(), "beta_two  ");
}

#[test]
fn double_click_triple_click_and_drag_selection() {
    let text = "first word here\nsecond line text";
    let mut editor = EditorState::multiline(text);
    let layout = TextLayout::single_line(text, 14.0, FontWeight::Regular);

    // Double-click inside "word" (byte 7 -> 'o' in "word").
    let word_pt = layout.caret_rect(TextPosition::at(7), 1.0).center();
    editor.pointer_down(word_pt, 2, false, &layout);
    editor.pointer_up();
    assert_eq!(editor.selected_text(), "word");

    // Triple-click on line 1 selects logical line 1 ("second line text").
    let line1_pt = layout.caret_rect(TextPosition::at(20), 1.0).center();
    editor.pointer_down(line1_pt, 3, false, &layout);
    editor.pointer_up();
    assert_eq!(editor.selected_text(), "second line text");

    // Single-line editor triple-click selects entire input.
    let mut single = EditorState::single_line("one two three");
    let single_layout = TextLayout::single_line(single.text(), 14.0, FontWeight::Regular);
    let mid_pt = single_layout.caret_rect(TextPosition::at(5), 1.0).center();
    single.pointer_down(mid_pt, 3, false, &single_layout);
    single.pointer_up();
    assert_eq!(single.selected_text(), "one two three");

    // Drag selection across lines (forward and reversed).
    let start_pt = layout.caret_rect(TextPosition::at(6), 1.0).center(); // start of "word"
    let end_pt = layout.caret_rect(TextPosition::at(22), 1.0).center(); // end of "second"
    editor.pointer_down(start_pt, 1, false, &layout);
    editor.pointer_drag(end_pt, &layout);
    editor.pointer_up();
    assert_eq!(editor.selected_text(), "word here\nsecond");
    assert!(!editor.selection.is_reversed());

    // Drag backward (reversed).
    editor.pointer_down(end_pt, 1, false, &layout);
    editor.pointer_drag(start_pt, &layout);
    editor.pointer_up();
    assert_eq!(editor.selected_text(), "word here\nsecond");
    assert!(editor.selection.is_reversed());
}

#[test]
fn typing_backspace_delete_and_word_delete_replace_active_selection() {
    let mut editor = EditorState::single_line("hello world");
    editor.selection = Selection::new(6, 11); // "world"

    // Typing replaces selection.
    editor.apply(Edit::Insert("rust".to_string()), None);
    assert_eq!(editor.text(), "hello rust");
    assert_eq!(editor.selection, Selection::caret(10));

    // Backspace deletes active selection instead of just 1 char.
    editor.selection = Selection::new(5, 0); // reversed "hello"
    editor.apply(Edit::DeleteBackward, None);
    assert_eq!(editor.text(), " rust");
    assert_eq!(editor.selection, Selection::caret(0));

    // Forward Delete deletes active selection.
    editor.selection = Selection::new(1, 5); // "rust"
    editor.apply(Edit::DeleteForward, None);
    assert_eq!(editor.text(), " ");
    assert_eq!(editor.selection, Selection::caret(1));

    // DeleteWordBackward removes previous word cleanly.
    let mut editor2 = EditorState::single_line("one two three");
    editor2.apply(Edit::DeleteWordBackward, None);
    assert_eq!(editor2.text(), "one two ");
}

#[test]
fn single_line_mode_strips_newlines() {
    let mut editor = EditorState::single_line("a\nb\r\nc");
    assert_eq!(editor.text(), "abc");

    editor.apply(Edit::Insert("d\ne\r\nf".to_string()), None);
    assert_eq!(editor.text(), "abcdef");
}

#[test]
fn combining_marks_crlf_and_emoji_zwj_are_never_split() {
    // Base + combining acute accent: "e\u{0301}" (3 bytes, 1 grapheme)
    // Family emoji ZWJ sequence: "👨\u{200D}👩\u{200D}👧" (18 bytes, 1 grapheme)
    // Variation selector emoji: "❤️" = "\u{2764}\u{FE0F}" (6 bytes, 1 grapheme)
    let text = "e\u{0301} 👨\u{200D}👩\u{200D}👧 ❤\u{FE0F}";
    let mut editor = EditorState::single_line(text);
    editor.apply(Edit::Move(Movement::DocStart), None);

    // Step right across all 5 graphemes: "é", " ", "👨‍👩‍👧", " ", "❤️"
    let mut positions = vec![editor.selection.head];
    for _ in 0..5 {
        editor.apply(Edit::Move(Movement::Right), None);
        positions.push(editor.selection.head);
    }
    assert_eq!(positions.len(), 6);
    assert_eq!(*positions.first().expect("first"), 0);
    assert_eq!(*positions.last().expect("last"), text.len());
    // "e\u{0301}" is 3 bytes
    assert_eq!(positions[1], "e\u{0301}".len());
    // Next is space (1 byte)
    assert_eq!(positions[2], "e\u{0301} ".len());
    // Next is whole ZWJ family emoji
    assert_eq!(positions[3], "e\u{0301} 👨\u{200D}👩\u{200D}👧".len());

    // Backspace deletes whole "❤️" grapheme at once, never leaving orphaned U+2764.
    editor.apply(Edit::DeleteBackward, None);
    assert_eq!(editor.text(), "e\u{0301} 👨\u{200D}👩\u{200D}👧 ");

    // Backspace space, then backspace whole ZWJ family emoji in one stroke.
    editor.apply(Edit::DeleteBackward, None);
    editor.apply(Edit::DeleteBackward, None);
    assert_eq!(editor.text(), "e\u{0301} ");

    // Forward delete from start deletes whole "e\u{0301}" grapheme in one stroke.
    editor.apply(Edit::Move(Movement::DocStart), None);
    editor.apply(Edit::DeleteForward, None);
    assert_eq!(editor.text(), " ");

    // CRLF is treated as a single grapheme on navigation and deletion.
    let mut crlf = EditorState::multiline("a\r\nb");
    crlf.apply(Edit::Move(Movement::DocStart), None);
    crlf.apply(Edit::Move(Movement::Right), None); // after 'a' (1)
    crlf.apply(Edit::Move(Movement::Right), None); // after "\r\n" (3)
    assert_eq!(crlf.selection.head, 3);
    crlf.apply(Edit::DeleteBackward, None);
    assert_eq!(crlf.text(), "ab");
}

#[test]
fn preferred_x_is_preserved_across_empty_line_during_vertical_arrows() {
    let text = "hello world\n\nhello world";
    let mut editor = EditorState::multiline(text);
    let layout = TextLayout::single_line(text, 14.0, FontWeight::Regular);

    // Put caret at byte 6 ('w' on line 0).
    editor.selection = Selection::caret(6);
    let expected_x = layout.caret_rect(TextPosition::at(6), 1.0).x;

    // Down to line 1 (empty line, byte 12). preferred_x must stay at expected_x.
    editor.apply(Edit::Move(Movement::Down), Some(&layout));
    assert_eq!(editor.selection, Selection::caret(12));
    assert!((editor.preferred_x.expect("preferred_x set") - expected_x).abs() < 0.01);

    // Down again to line 2: must land right back at 'w' (byte 19 = 13 + 6).
    editor.apply(Edit::Move(Movement::Down), Some(&layout));
    assert_eq!(editor.selection, Selection::caret(19));

    // Up twice brings us back to byte 6 on line 0.
    editor.apply(Edit::Move(Movement::Up), Some(&layout));
    assert_eq!(editor.selection, Selection::caret(12));
    editor.apply(Edit::Move(Movement::Up), Some(&layout));
    assert_eq!(editor.selection, Selection::caret(6));

    // Horizontal movement clears preferred_x.
    editor.apply(Edit::Move(Movement::Left), Some(&layout));
    assert!(editor.preferred_x.is_none());
}

#[test]
fn undo_and_redo_coalesce_typing_and_restore_text_and_selection() {
    let mut editor = EditorState::single_line("");

    // Sequential typing coalesces into a single undo transaction.
    for ch in ["h", "e", "l", "l", "o"] {
        editor.apply(Edit::Insert(ch.to_string()), None);
    }
    assert_eq!(editor.text(), "hello");
    assert_eq!(editor.history.undo_len(), 1);

    // Replacing a selection is a distinct undo step.
    editor.selection = Selection::new(1, 4); // "ell"
    editor.apply(Edit::Insert("a".to_string()), None);
    assert_eq!(editor.text(), "hao");
    assert_eq!(editor.selection, Selection::caret(2));
    assert_eq!(editor.history.undo_len(), 2);

    // Delete is also a distinct undo step.
    editor.apply(Edit::DeleteBackward, None);
    assert_eq!(editor.text(), "ho");
    assert_eq!(editor.history.undo_len(), 3);

    // Undo 1: restores "hao" with caret at 2.
    assert!(editor.apply(Edit::Undo, None));
    assert_eq!(editor.text(), "hao");
    assert_eq!(editor.selection, Selection::caret(2));

    // Undo 2: restores "hello" AND restores selection (1..4)!
    assert!(editor.apply(Edit::Undo, None));
    assert_eq!(editor.text(), "hello");
    assert_eq!(editor.selection, Selection::new(1, 4));

    // Undo 3: restores "" with caret at 0.
    assert!(editor.apply(Edit::Undo, None));
    assert_eq!(editor.text(), "");
    assert_eq!(editor.selection, Selection::caret(0));

    // Redo replays both text and selection.
    assert!(editor.apply(Edit::Redo, None));
    assert_eq!(editor.text(), "hello");
    assert_eq!(editor.selection, Selection::caret(5));

    assert!(editor.apply(Edit::Redo, None));
    assert_eq!(editor.text(), "hao");
    assert_eq!(editor.selection, Selection::caret(2));
}

#[test]
fn page_navigation_select_commands_and_drag_granularity() {
    let text = "line 0 alpha\nline 1 beta\nline 2 gamma\nline 3 delta\nline 4 epsilon";
    let mut editor = EditorState::multiline(text);
    let layout = TextLayout::single_line(text, 14.0, FontWeight::Regular);

    // Start at line 0, col 5.
    editor.selection = Selection::caret(5);
    editor.apply(Edit::Move(Movement::PageDown(2)), Some(&layout));
    assert_eq!(layout.line_and_column(editor.selection.head).0, 2);

    editor.apply(Edit::Extend(Movement::PageDown(2)), Some(&layout));
    assert_eq!(layout.line_and_column(editor.selection.head).0, 4);
    assert!(!editor.selection.is_collapsed());

    // Unshifted PageUp from a non-empty selection (line 2..line 4) moves up from selection start (line 2 -> line 1).
    editor.apply(Edit::Move(Movement::PageUp(1)), Some(&layout));
    assert_eq!(layout.line_and_column(editor.selection.head).0, 1);

    // From collapsed line 4, PageUp(3) lands on line 1.
    editor.apply(Edit::Move(Movement::DocEnd), Some(&layout));
    editor.apply(Edit::Move(Movement::PageUp(3)), Some(&layout));
    assert_eq!(layout.line_and_column(editor.selection.head).0, 1);

    // SelectWordAt, SelectLineAt, SelectAll, Replace.
    editor.apply(Edit::SelectWordAt(8), None);
    assert_eq!(editor.selected_text(), "alpha");

    editor.apply(Edit::SelectLineAt(15), None);
    assert_eq!(editor.selected_text(), "line 1 beta");

    editor.apply(Edit::SelectAll, None);
    assert_eq!(editor.selected_text(), text);

    // Double-click + drag selects whole words backward.
    let p_beta = layout.caret_rect(TextPosition::at(21), 1.0).center(); // inside "beta"
    let p_line1 = layout.caret_rect(TextPosition::at(14), 1.0).center(); // inside "line" on line 1
    editor.pointer_down(p_beta, 2, false, &layout);
    assert_eq!(editor.selected_text(), "beta");
    editor.pointer_drag(p_line1, &layout);
    editor.pointer_up();
    assert_eq!(editor.selected_text(), "line 1 beta");
    assert!(editor.selection.is_reversed());

    // Shift+Click extends from existing anchor.
    let p0 = layout.caret_rect(TextPosition::at(0), 1.0).center();
    let p4 = layout.caret_rect(TextPosition::at(4), 1.0).center();
    editor.pointer_down(p0, 1, false, &layout);
    editor.pointer_down(p4, 1, true, &layout);
    editor.pointer_up();
    assert_eq!(editor.selected_text(), "line");
}

#[test]
fn ime_composition_commit_cancel_and_bounded_history() {
    let mut editor = EditorState::single_line("hello world");
    editor.selection = Selection::new(6, 11); // "world"

    // Preedit updates do not push undo entries.
    editor.set_composition("に", Some(0..3));
    assert_eq!(editor.text(), "hello に");
    assert!(editor.composition.is_some());
    assert_eq!(editor.history.undo_len(), 0);

    editor.set_composition("にほん", Some(0..9));
    assert_eq!(editor.text(), "hello にほん");
    assert_eq!(editor.history.undo_len(), 0);

    // Cancel restores original text and selection.
    editor.cancel_composition();
    assert!(editor.composition.is_none());
    assert_eq!(editor.text(), "hello world");
    assert_eq!(editor.selection, Selection::new(6, 11));

    // Commit records a single undoable transaction.
    editor.set_composition("にほん", None);
    editor.commit_composition("日本");
    assert!(editor.composition.is_none());
    assert_eq!(editor.text(), "hello 日本");
    assert_eq!(editor.history.undo_len(), 1);

    editor.apply(Edit::Undo, None);
    assert_eq!(editor.text(), "hello world");
    assert_eq!(editor.selection, Selection::new(6, 11));

    // Bounded history drops oldest entries and clears redo on new edit.
    let mut bounded = EditorState::single_line("");
    bounded.history = History::with_max_entries(2);
    bounded.paste_text("one");
    bounded.paste_text(" two");
    bounded.paste_text(" three");
    assert_eq!(bounded.history.undo_len(), 2);
    assert!(bounded.apply(Edit::Undo, None));
    assert!(bounded.apply(Edit::Undo, None));
    assert!(!bounded.apply(Edit::Undo, None)); // oldest ("one") was evicted
    assert_eq!(bounded.text(), "one");
    assert!(bounded.history.can_redo());
    bounded.paste_text("!");
    assert!(!bounded.history.can_redo());
}

#[test]
fn regional_indicators_skin_tones_and_mid_utf8_offsets_are_safe() {
    let text = "🇺🇸🇬🇧👋🏽1\u{FE0F}\u{20E3}";
    let g1 = next_grapheme(text, 0);
    assert_eq!(&text[0..g1], "🇺🇸");
    let g2 = next_grapheme(text, g1);
    assert_eq!(&text[g1..g2], "🇬🇧");
    let g3 = next_grapheme(text, g2);
    assert_eq!(&text[g2..g3], "👋🏽");
    let g4 = next_grapheme(text, g3);
    assert_eq!(&text[g3..g4], "1\u{FE0F}\u{20E3}");
    assert_eq!(g4, text.len());

    // Reverse traversal hits the exact same boundaries.
    assert_eq!(prev_grapheme(text, g4), g3);
    assert_eq!(prev_grapheme(text, g3), g2);
    assert_eq!(prev_grapheme(text, g2), g1);
    assert_eq!(prev_grapheme(text, g1), 0);

    // Passing mid-UTF-8 byte offsets never panics in segmentation or TextBuffer.
    for offset in 0..=text.len() + 5 {
        let cb = clamp_to_char_boundary(text, offset);
        assert!(text.is_char_boundary(cb));
        let gb = clamp_to_grapheme_boundary(text, offset);
        assert!(text.is_char_boundary(gb));
        let _ = prev_grapheme(text, offset);
        let _ = next_grapheme(text, offset);
    }

    let mut buf = TextBuffer::from_text(text);
    let _ = buf.slice(1..text.len() + 10);
    let rev0 = buf.revision();
    let _ = buf.replace_range(1..3, "x");
    assert_eq!(buf.revision(), rev0 + 1);
}

#[test]
fn cutting_marked_text_never_deletes_the_underlying_suffix() {
    use rusty_gui::clipboard::MemoryClipboard;
    for (mark, original) in [("X", Selection::caret(1)), ("語", Selection::new(2, 1))] {
        let mut editor = EditorState::single_line("abc");
        editor.selection = original;
        editor.set_composition(mark, None);
        editor.apply(Edit::Extend(Movement::Left), None);
        let mut clipboard = MemoryClipboard::new();
        assert_eq!(editor.cut(&mut clipboard), Ok(true));
        assert_eq!(clipboard.as_deref(), Some(mark));
        let after = if original.is_empty() { "abc" } else { "ac" };
        assert_eq!(editor.text(), after);
        assert!(editor.apply(Edit::Undo, None));
        assert_eq!(editor.selected_text(), mark);
        assert!(editor.selection.is_reversed());
        assert!(editor.apply(Edit::Undo, None));
        assert_eq!(editor.text(), "abc");
        assert_eq!(editor.selection, original);
        assert!(editor.apply(Edit::Redo, None));
        assert!(editor.apply(Edit::Redo, None));
        assert_eq!(editor.text(), after);
    }
}

#[test]
fn explicit_edits_address_displayed_bytes_and_undo_cancels_preedit_first() {
    let mut e = EditorState::single_line("abc");
    e.selection = Selection::caret(1);
    e.set_composition("語", None);
    e.apply(Edit::Replace(1..4, "X".into()), None);
    assert_eq!(e.text(), "aXbc");
    e.set_composition("い", None);
    assert!(e.apply(Edit::Undo, None));
    assert_eq!(e.text(), "aXbc");
    assert!(e.apply(Edit::Undo, None));
    assert_eq!(e.text(), "a語bc");
}

#[test]
fn preedit_paste_delete_and_pointer_hits_use_the_displayed_buffer() {
    use rusty_gui::{ImeEvent, Point};
    let mut e = EditorState::single_line("abc");
    e.selection = Selection::caret(1);
    e.handle_ime(&ImeEvent::Preedit {
        text: "界".into(),
        selection: Some(std::ops::Range { start: 3, end: 0 }),
        replacement: None,
    });
    let mut pasted = e.clone();
    pasted.paste_text("ok");
    assert_eq!(pasted.text(), "aokbc");
    let mut deleted = e.clone();
    deleted.apply(Edit::DeleteForward, None);
    assert_eq!(deleted.text(), "abc");
    let layout = TextLayout::single_line(e.text(), 13., FontWeight::Regular);
    e.pointer_down(Point::new(layout.size.width, 0.), 1, false, &layout);
    e.apply(Edit::Insert("!".into()), None);
    assert_eq!(e.text(), "a界bc!");
    e.handle_ime(&ImeEvent::Commit {
        text: "é".into(),
        replacement: Some(1..4),
    });
    assert_eq!(e.text(), "aébc!");
    e.apply(Edit::Undo, None);
    assert_eq!(e.text(), "a界bc!");
}

#[test]
fn visual_deletion_honors_wrap_affinity_and_selection() {
    use rusty_gui::text::Affinity;
    let original = "one two three four five";
    let layout = TextLayout::wrapped(original, 13., FontWeight::Regular, 44.);
    let line = &layout.lines[1];
    let mut e = EditorState::multiline(original);
    e.selection = Selection::caret(line.range.end);
    e.affinity = Affinity::Upstream;
    assert!(e.apply(Edit::DeleteToLineStart, Some(&layout)));
    let mut expected = original.to_owned();
    expected.replace_range(line.range.clone(), "");
    assert_eq!(e.text(), expected);
    e.apply(Edit::Undo, None);
    assert_eq!(e.affinity, Affinity::Upstream);
    e.selection = Selection::caret(line.range.start);
    e.affinity = Affinity::Downstream;
    assert!(e.apply(Edit::DeleteToLineEnd, Some(&layout)));
    assert_eq!(e.text(), expected);
    e.apply(Edit::Undo, None);
    e.selection = Selection::new(2, 1);
    e.apply(Edit::DeleteToLineStart, Some(&layout));
    assert_eq!(e.text(), "oe two three four five");
}

#[test]
fn backspace_after_a_dangling_emoji_joiner_keeps_the_emoji() {
    for ch in ['界', 'é', '한'] {
        let mut editor = EditorState::single_line(format!("👩🏽\u{200d}{ch}"));
        editor.apply(Edit::DeleteBackward, None);
        assert_eq!(editor.text(), "👩🏽\u{200d}");
    }
}

#[test]
fn one_line_of_any_length_is_edited_by_letters_and_words() {
    // Flags pair up from the first one, so the place of a letter can hang on much text before it.
    for part in ["ab cd-", "\u{1F1E6}\u{1F1FA}", "e\u{301}\u{302}", "x"] {
        let text = part.repeat(700);
        for at in [0, 1, 5, 1400, 2801, text.len()] {
            let mut editor = EditorState::multiline(text.clone());
            editor.selection = Selection::caret(at);
            for (movement, find) in [
                (Movement::Left, prev_grapheme as fn(&str, usize) -> usize),
                (Movement::Right, next_grapheme),
                (Movement::WordLeft, prev_word),
                (Movement::WordRight, next_word),
            ] {
                let from = clamp_to_grapheme_boundary(&text, at);
                editor.selection = Selection::caret(at);
                editor.apply(Edit::Move(movement), None);
                let want = find(&text, from);
                assert_eq!(
                    editor.selection.head, want,
                    "{movement:?} from {at} in {part:?}"
                );
            }
        }
    }
}
