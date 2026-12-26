//! Hebrew and Arabic read from right to left everywhere: on the line, under the caret, in a
//! selection and for a screen reader.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use rusty_gui::Point;
use rusty_gui::font::{self, FontWeight};
use rusty_gui::text::{
    Affinity, Direction, Edit, EditorState, Movement, Selection, StyleRun, TextLayout,
    TextPosition, WrapMode,
};

const SIZE: f32 = 16.;

fn line(text: &str) -> TextLayout {
    TextLayout::single_line(text, SIZE, FontWeight::Regular)
}
fn wrapped(text: &str, width: f32) -> TextLayout {
    let mut layout = TextLayout::wrapped(text, SIZE, FontWeight::Regular, width);
    layout.align_to(width);
    layout
}
fn editing(text: &str) -> EditorState {
    EditorState::multiline(text)
}
/// The text a person reads from left to right, one entry for each part.
fn seen(layout: &TextLayout, row: usize) -> Vec<&str> {
    let pieces = layout.pieces(row, 0..layout.text().len());
    pieces
        .into_iter()
        .map(|p| &layout.text()[p.range])
        .collect()
}

#[test]
fn parts_of_a_line_stand_in_the_order_they_are_read() {
    assert_eq!(seen(&line("abc שלום def"), 0), ["abc ", "שלום", " def"]);
    assert_eq!(seen(&line("שלום abc עולם"), 0), [" עולם", "abc", "שלום "]);
    // A number keeps its own order inside a sentence from right to left.
    assert_eq!(seen(&line("מחיר 1,250 שח"), 0), [" שח", "1,250", "מחיר "]);
    assert_eq!(seen(&line("السعر 25 ريال"), 0), [" ريال", "25", "السعر "]);
    // Nothing changes for other text.
    assert_eq!(seen(&line("Grüße 25 日本"), 0), ["Grüße 25 日本"]);
}

#[test]
fn drawing_a_part_alone_takes_the_room_it_has_in_the_line() {
    for text in ["العربية", "שלום (עולם)!", "سعر 12 لا", "a لاa"] {
        let layout = line(text);
        for (at, _) in text.char_indices().skip(1) {
            for range in [0..at, at..text.len()] {
                for piece in layout.pieces(0, range) {
                    let alone = font::measure_text(&piece.text, SIZE, FontWeight::Regular).width;
                    // Half of a ligature cannot be drawn, and is as wide as its letters.
                    if !text.contains("لا") {
                        // The letters at a cut lose their kerning, which depends on the font.
                        assert!(
                            (alone - piece.width).abs() < SIZE * 0.05,
                            "{text} {:?}: {alone} {}",
                            piece.text,
                            piece.width
                        );
                    }
                }
            }
        }
    }
}

#[test]
fn a_letter_changes_its_shape_beside_others() {
    let run = |text: &str| font::shape_run(text, SIZE, FontWeight::Regular);
    let glyphs = |text: &str| -> Vec<u16> { run(text).glyphs.iter().map(|g| g.glyph_id).collect() };
    if glyphs("ب") == [0] || run("ب").glyphs[0].face_index == usize::MAX {
        return; // No Arabic font on this computer.
    }
    let alone = glyphs("ب");
    let word = glyphs("ببب");
    assert_ne!(
        word.first(),
        word.last(),
        "first and last letter look different"
    );
    assert!(!word.ends_with(&alone) || !word.starts_with(&alone));
    // Joined letters are narrower than three single ones.
    assert!(run("ببب").width < run("ب").width * 3.);
}

#[test]
fn the_first_letter_decides_the_side_and_each_line_of_the_paragraph_follows() {
    let text = "שלום לכולם וברוכים הבאים אל hello world ועוד קצת\nPlain line";
    let layout = wrapped(text, 120.);
    assert!(layout.lines.len() > 3);
    for (i, row) in layout.lines.iter().enumerate() {
        let rtl = layout.text()[..row.range.start].find('\n').is_none();
        assert_eq!(layout.line_direction(i).is_rtl(), rtl);
        assert!(
            (row.bounds.right() - 120.).abs() < 0.01 || !rtl,
            "ends at the edge"
        );
        assert!(row.bounds.x == 0. || rtl);
        // What is drawn stays inside, also when a space hangs at the end.
        assert!(layout.line_x(i) >= -0.01, "{i}");
    }
}

#[test]
fn the_caret_begins_right_and_goes_left() {
    let layout = line("שלום");
    let x = |byte| layout.caret_rect(TextPosition::at(byte), 1.).x;
    let width = layout.lines[0].bounds.width;
    assert!((x(0) - width).abs() < 0.01);
    assert!(x(0) > x(2) && x(2) > x(4) && x(4) > x(6) && x(6) > x(8));
    assert!(x(8).abs() < 0.01);
}

#[test]
fn between_two_directions_the_caret_stays_with_the_letter_it_belongs_to() {
    let layout = line("abc שלום");
    let x = |byte, affinity| layout.caret_rect(TextPosition::new(byte, affinity), 1.).x;
    let width = layout.lines[0].bounds.width;
    let hebrew = layout.pieces(0, 4..12)[0].x;
    // Before the first Hebrew letter: behind the space, or at the right edge of the letter.
    assert!((x(4, Affinity::Upstream) - hebrew).abs() < 0.01);
    assert!((x(4, Affinity::Downstream) - width).abs() < 0.01);
    // After the last one: at its left, or at the end of the line.
    assert!((x(12, Affinity::Upstream) - hebrew).abs() < 0.01);
    assert!((x(12, Affinity::Downstream) - width).abs() < 0.01);
}

#[test]
fn a_press_finds_the_letter_under_it() {
    for text in ["שלום abc", "abc שלום def", "سلام 123 عليكم", "كتاب", "שָׁלוֹם"]
    {
        let mut layout = line(text);
        layout.align_to(400.);
        for piece in layout.pieces(0, 0..text.len()) {
            for (at, _) in text[piece.range.clone()].char_indices() {
                let start = piece.range.start + at;
                if !rusty_gui::text::is_grapheme_boundary(text, start) {
                    continue;
                }
                let end = rusty_gui::text::next_grapheme(text, start);
                let letter = &layout.pieces(0, start..end)[0];
                let near_start = if letter.rtl { 0.75 } else { 0.25 };
                for (part, byte) in [(near_start, start), (1. - near_start, end)] {
                    let pos = layout.hit_test(Point::new(letter.x + letter.width * part, 5.));
                    assert_eq!(pos.byte, byte, "{text} {start}..{end}");
                    let caret = layout.caret_rect(pos, 0.).x;
                    let edge = letter.x + if part < 0.5 { 0. } else { letter.width };
                    assert!((caret - edge).abs() < 0.01, "{text}: {caret} {edge}");
                }
            }
        }
    }
}

#[test]
fn a_selection_over_two_directions_is_made_of_pieces() {
    let layout = line("abc שלום def");
    // From inside the Latin word into the Hebrew one: the middle stays unselected.
    let rects = layout.selection_rects(Selection::new(1, 8));
    assert_eq!(rects.len(), 2, "{rects:?}");
    assert!(rects[0].right() < rects[1].x);
    let total: f32 = layout
        .selection_rects(Selection::new(0, layout.text().len()))
        .iter()
        .map(|r| r.width)
        .sum();
    assert!((total - layout.lines[0].bounds.width).abs() < 0.05);
    // A selected line break shows where the line ends, on the left here.
    let layout = wrapped("שלום\nעולם", 200.);
    let rects = layout.selection_rects(Selection::new(0, 9));
    let text = layout.pieces(0, 0..8)[0].x;
    assert!(rects[0].x < text);
}

#[test]
fn arrow_keys_go_where_they_point() {
    let text = "abc שלום 12 עולם def";
    let layout = line(text);
    let mut editor = editing(text);
    editor.apply(Edit::Move(Movement::DocStart), Some(&layout));
    let mut last = -1.;
    // From the left edge to the right one, always to the right and past every letter.
    for _ in 0..text.chars().count() {
        let caret = layout.caret_rect(editor.caret_position(), 0.).x;
        assert!(caret > last, "{caret} after {last}");
        last = caret;
        editor.apply(Edit::Move(Movement::Right), Some(&layout));
    }
    let caret = layout.caret_rect(editor.caret_position(), 0.).x;
    assert!((caret - layout.lines[0].bounds.width).abs() < 0.01);
    last = caret;
    for _ in 0..text.chars().count() {
        editor.apply(Edit::Move(Movement::Left), Some(&layout));
        let caret = layout.caret_rect(editor.caret_position(), 0.).x;
        assert!(caret < last, "{caret} before {last}");
        last = caret;
    }
    assert_eq!(editor.selection.head, 0);
}

#[test]
fn arrow_keys_cross_lines_the_way_they_are_read() {
    let layout = wrapped("שלום\nעולם", 200.);
    let mut editor = editing("שלום\nעולם");
    editor.apply(Edit::Move(Movement::DocStart), Some(&layout));
    // Left goes on into the next line, right comes back.
    for _ in 0..5 {
        editor.apply(Edit::Move(Movement::Left), Some(&layout));
    }
    assert_eq!(editor.selection.head, 9);
    editor.apply(Edit::Move(Movement::Right), Some(&layout));
    assert_eq!(editor.selection.head, 8);
    // Before the first letter there is nothing further right.
    editor.apply(Edit::Move(Movement::DocStart), Some(&layout));
    editor.apply(Edit::Move(Movement::Right), Some(&layout));
    assert_eq!(editor.selection.head, 0);
}

#[test]
fn words_and_line_ends_follow_the_paragraph() {
    let text = "שלום עולם טוב";
    let layout = line(text);
    let mut editor = editing(text);
    editor.apply(Edit::Move(Movement::DocStart), Some(&layout));
    editor.apply(Edit::Move(Movement::WordLeft), Some(&layout));
    assert_eq!(editor.selection.head, 8, "left is onward here");
    editor.apply(Edit::Move(Movement::WordRight), Some(&layout));
    assert_eq!(editor.selection.head, 0);
    // Deleting is about before and after, not left and right.
    editor.apply(Edit::Move(Movement::DocEnd), Some(&layout));
    editor.apply(Edit::DeleteWordBackward, Some(&layout));
    assert_eq!(editor.text(), "שלום עולם ");
    editor.apply(Edit::Move(Movement::DocStart), None);
    editor.apply(Edit::DeleteWordForward, None);
    assert_eq!(editor.text(), " עולם ");
}

#[test]
fn a_selection_is_left_on_the_side_of_the_arrow() {
    let text = "שלום עולם";
    let layout = line(text);
    let mut editor = editing(text);
    editor.selection = Selection::new(2, 6);
    editor.apply(Edit::Move(Movement::Left), Some(&layout));
    assert_eq!(editor.selection, Selection::caret(6));
    editor.selection = Selection::new(2, 6);
    editor.apply(Edit::Move(Movement::Right), Some(&layout));
    assert_eq!(editor.selection, Selection::caret(2));
}

#[test]
fn typing_goes_on_where_the_last_letter_was_typed() {
    let mut editor = editing("abc ");
    editor.apply(Edit::Move(Movement::DocEnd), None);
    for c in "שלום".chars() {
        editor.apply(Edit::Insert(c.to_string()), None);
        let layout = line(editor.text());
        let caret = layout.caret_rect(editor.caret_position(), 0.).x;
        let word = layout.pieces(0, 4..editor.text().len())[0].x;
        assert!((caret - word).abs() < 0.01, "left of the last letter");
    }
    // Latin inside Hebrew: right of the last letter.
    let mut editor = editing("שלום ");
    editor.apply(Edit::Move(Movement::DocEnd), None);
    editor.apply(Edit::Insert("ok".into()), None);
    let layout = line(editor.text());
    let word = &layout.pieces(0, 9..11)[0];
    let caret = layout.caret_rect(editor.caret_position(), 0.).x;
    assert!((caret - word.x - word.width).abs() < 0.01);
}

#[test]
fn backspace_takes_one_vowel_and_undo_brings_it_back() {
    let mut editor = editing("שָׁ");
    editor.apply(Edit::Move(Movement::DocEnd), None);
    editor.apply(Edit::DeleteBackward, None);
    assert_eq!(
        editor.text().chars().count(),
        2,
        "the letter and one mark stay"
    );
    editor.apply(Edit::Undo, None);
    assert_eq!(editor.text(), "שָׁ");
    // Forward the whole letter goes, and an accent of Latin text goes with its letter as before.
    editor.apply(Edit::Move(Movement::DocStart), None);
    editor.apply(Edit::DeleteForward, None);
    assert_eq!(editor.text(), "");
    let mut editor = editing("e\u{301}");
    editor.apply(Edit::Move(Movement::DocEnd), None);
    editor.apply(Edit::DeleteBackward, None);
    assert_eq!(editor.text(), "");
}

/// Whoever holds Backspace too long gets a sentence of the Koran or of a school book back at once.
#[test]
fn one_undo_brings_back_a_voweled_word_that_a_held_backspace_removed() {
    for text in ["مُحَمَّدٌ", "שָׁלוֹם", "قال مُحَمَّدٌ"] {
        let mut editor = editing(text);
        editor.apply(Edit::Move(Movement::DocEnd), None);
        while !editor.text().is_empty() {
            assert!(editor.apply(Edit::DeleteBackward, None));
        }
        editor.apply(Edit::Undo, None);
        assert_eq!(editor.text(), text);
        editor.apply(Edit::Redo, None);
        assert_eq!(editor.text(), "");
    }
}

#[test]
fn bold_and_code_inside_a_sentence_keep_their_place() {
    let text = "קרא את README עכשיו";
    let from = text.find('R').unwrap();
    let run = StyleRun::new(from..from + 6, FontWeight::Bold).with_padding(4.);
    let runs = [
        StyleRun::new(0..from, FontWeight::Regular),
        run.clone(),
        StyleRun::new(from + 6..text.len(), FontWeight::Regular),
    ];
    let layout = TextLayout::styled(text, SIZE, FontWeight::Regular, WrapMode::None, None, &runs);
    let pieces = layout.pieces(0, run.range.clone());
    assert_eq!(pieces.len(), 1);
    assert_eq!(pieces[0].inset(&run.range, run.padding), 4.);
    let bold = font::measure_text("README", SIZE, FontWeight::Bold).width;
    assert!((pieces[0].width - bold - 8.).abs() < 0.01);
    let before = &layout.pieces(0, 0..from)[0];
    assert!(
        (pieces[0].x + pieces[0].width - before.x).abs() < 0.01,
        "right of it"
    );
    // A coloured half of a joined word stays joined.
    let layout = line("سلام");
    let half = &layout.pieces(0, 0..4)[0];
    assert!(half.text.ends_with('\u{200D}'));
}

#[test]
fn an_edit_measures_only_its_paragraph_and_gives_the_same_layout() {
    let text = "Latin\nשלום לך\nمرحبا بك في البيت\nend";
    let mut editor = editing(text);
    let mut layout = line("");
    let limit = Some(90.);
    let update = |layout: &mut TextLayout, editor: &EditorState| {
        layout.update(
            &editor.buffer,
            SIZE,
            FontWeight::Regular,
            WrapMode::Word,
            limit,
        )
    };
    layout.align_to(90.);
    update(&mut layout, &editor);
    editor.selection = Selection::caret(10);
    editor.apply(Edit::Insert("ם abc".into()), Some(&layout));
    assert_eq!(update(&mut layout, &editor), 1);
    let fresh = wrapped(editor.text(), 90.);
    assert_eq!(layout.lines, fresh.lines);
    for byte in 0..=editor.text().len() {
        let pos = TextPosition::at(byte);
        assert_eq!(layout.caret_rect(pos, 1.), fresh.caret_rect(pos, 1.));
    }
}

#[test]
fn single_line_helpers_agree_with_the_layout() {
    let text = "שלום abc";
    let width = font::measure_text(text, SIZE, FontWeight::Regular).width;
    let first = font::char_x_offset(text, 0, SIZE, FontWeight::Regular);
    assert!((first - width).abs() < 0.05);
    assert_eq!(
        font::hit_test_x(text, width - 1., SIZE, FontWeight::Regular),
        0
    );
    assert_eq!(line("abc").line_direction(0), Direction::LeftToRight);
}
