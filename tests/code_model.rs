//! Document index, wrapping grid, multi-cursor editing, undo and find.
use rusty_gui::code::*;
use rusty_gui::syntax::Lang;

fn model(text: &str) -> CodeModel {
    CodeModel::new(text, Lang::Rust)
}
fn at(m: &mut CodeModel, offsets: &[usize]) {
    m.set_selections(offsets.iter().map(|&o| Selection::caret(o)).collect());
}

#[test]
fn line_index_stays_exact_through_random_edits() {
    let mut doc = Document::new("one\ntwo\r\nthree\n\nfive");
    let mut seed = 7u32;
    let mut next = move || {
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (seed >> 8) as usize
    };
    for _ in 0..500 {
        let len = doc.len();
        let a = next() % (len + 1);
        let b = (a + next() % 6).min(len);
        let ins = ["", "x", "\n", "ab\ncd\n", "é\r\n"][next() % 5];
        let (a, b) = (clamp(doc.text(), a), clamp(doc.text(), b));
        doc.replace(a..b, ins);
        let fresh = Document::new(doc.text());
        assert_eq!(doc.line_count(), fresh.line_count());
        for l in 0..fresh.line_count() {
            assert_eq!(doc.line_start(l), fresh.line_start(l));
            assert_eq!(doc.line(l), fresh.line(l));
        }
    }
}
fn clamp(t: &str, mut i: usize) -> usize {
    while !t.is_char_boundary(i) {
        i -= 1;
    }
    i
}

#[test]
fn document_lines_ignore_terminators() {
    let d = Document::new("a\r\nb\n\nc");
    assert_eq!(
        (d.line(0), d.line(1), d.line(2), d.line(3)),
        ("a", "b", "", "c")
    );
    assert_eq!(d.line_count(), 4);
    assert_eq!(d.line_of(2), 0);
    assert_eq!(d.line_of(3), 1);
    assert_eq!(d.eol(), "\r\n");
    assert_eq!(Document::new("").line_count(), 1);
    assert_eq!(Document::new("a\n").line_count(), 2);
}

#[test]
fn grid_columns_tabs_and_wide_chars() {
    assert_eq!(line_cols("a\tb", 4), 5);
    assert_eq!(line_cols("日本", 4), 4);
    assert_eq!(col_of_byte("a\tb", 2, 4), 4);
    assert_eq!(byte_at_col("abc", 1.4, 4), 1);
    assert_eq!(byte_at_col("abc", 1.6, 4), 2);
    assert_eq!(byte_at_col("abc", 99., 4), 3);
    assert_eq!(expand_tabs("a\tb", 0, 4), "a   b");
    assert_eq!(expand_tabs("\tb", 2, 4), "  b");
}

#[test]
fn wrap_map_counts_rows_and_updates_incrementally() {
    let mut m = model("short\nthe quick brown fox jumps over\n");
    let mut w = WrapMap::new(4);
    w.rebuild(m.doc(), Some(10));
    assert!(w.rows_in(1) >= 3);
    let total = w.total_rows();
    assert_eq!(w.line_at_row(w.first_row(1) + 1), (1, 1));
    // Break prefers a space.
    let span = w.row_span(m.doc(), 1, 0);
    assert!(m.doc().line(1)[span].ends_with(' '));
    m.set_selections(vec![Selection::caret(0)]);
    m.insert("some more words here ");
    for e in m.take_edits() {
        w.apply_edit(m.doc(), e);
    }
    let mut fresh = WrapMap::new(4);
    fresh.rebuild(m.doc(), Some(10));
    assert_eq!(w.total_rows(), fresh.total_rows());
    assert!(w.total_rows() > total);
    w.rebuild(m.doc(), None);
    assert_eq!(w.total_rows(), m.doc().line_count());
}

#[test]
fn typing_at_every_caret_and_undo_as_one_group() {
    let mut m = model("a\nb\nc");
    at(&mut m, &[1, 3, 5]);
    m.insert("!");
    assert_eq!(m.text(), "a!\nb!\nc!");
    m.insert("?");
    assert_eq!(m.text(), "a!?\nb!?\nc!?");
    assert_eq!(m.selections().len(), 3);
    assert!(m.undo());
    assert_eq!(m.text(), "a\nb\nc");
    assert_eq!(
        m.selections().iter().map(|s| s.head).collect::<Vec<_>>(),
        vec![1, 3, 5]
    );
    assert!(m.redo());
    assert_eq!(m.text(), "a!?\nb!?\nc!?");
}

#[test]
fn pasting_n_lines_into_n_carets_distributes() {
    let mut m = model("\n\n");
    at(&mut m, &[0, 1, 2]);
    m.insert("x\ny\nz");
    assert_eq!(m.text(), "x\ny\nz");
}

#[test]
fn newline_keeps_indent_and_opens_blocks() {
    let mut m = model("    fn f() {}");
    let end = m.text().len() - 1;
    at(&mut m, &[end]);
    m.newline();
    assert_eq!(m.text(), "    fn f() {\n        \n    }");
    let c = m.primary().head;
    assert_eq!(m.position(c), (2, 9));
    let mut m = model("  let a = 1;");
    at(&mut m, &[12]);
    m.newline();
    assert_eq!(m.text(), "  let a = 1;\n  ");
}

#[test]
fn brackets_and_quotes_pair_surround_and_step_over() {
    let mut m = model("");
    m.insert("(");
    assert_eq!(m.text(), "()");
    m.insert(")");
    assert_eq!(m.text(), "()");
    assert_eq!(m.primary().head, 2);
    m.backspace();
    assert_eq!(m.text(), "(");
    let mut m = model("");
    m.insert("(");
    m.backspace();
    assert_eq!(m.text(), "");
    let mut m = model("word");
    m.select(0..4);
    m.insert("\"");
    assert_eq!(m.text(), "\"word\"");
    // A quote after a word character does not pair.
    let mut m = model("don");
    at(&mut m, &[3]);
    m.insert("'");
    assert_eq!(m.text(), "don'");
    // Plain text never auto-closes.
    let mut p = CodeModel::new("", Lang::Plain);
    p.insert("(");
    assert_eq!(p.text(), "(");
}

#[test]
fn backspace_removes_an_indent_unit_of_spaces() {
    let mut m = model("        x");
    at(&mut m, &[8]);
    m.backspace();
    assert_eq!(m.text(), "    x");
}

#[test]
fn word_and_line_deletes() {
    let mut m = model("hello brave world");
    at(&mut m, &[11]);
    m.delete_word_backward();
    assert_eq!(m.text(), "hello  world");
    m.delete_to_line_start();
    assert_eq!(m.text(), " world");
    m.delete_to_line_end();
    assert_eq!(m.text(), "");
}

#[test]
fn indent_outdent_and_comment_toggle_cover_selected_lines() {
    let mut m = model("a\nb\n\nc");
    m.select_all();
    m.indent();
    assert_eq!(m.text(), "    a\n    b\n\n    c");
    assert_eq!(m.selections().len(), 1);
    assert!(!m.selections()[0].is_empty());
    m.outdent();
    assert_eq!(m.text(), "a\nb\n\nc");
    m.toggle_comment();
    assert_eq!(m.text(), "// a\n// b\n\n// c");
    m.toggle_comment();
    assert_eq!(m.text(), "a\nb\n\nc");
    let mut j = CodeModel::new("x", Lang::Markdown);
    assert!(!j.toggle_comment());
    let mut one = model("x");
    at(&mut one, &[1]);
    one.indent();
    assert_eq!(one.text(), "x   ");
}

#[test]
fn movement_wraps_across_lines_and_collapses_selections() {
    let mut m = model("ab\ncd");
    at(&mut m, &[2]);
    m.move_by(Movement::Right, false);
    assert_eq!(m.primary().head, 3);
    m.move_by(Movement::Left, false);
    assert_eq!(m.primary().head, 2);
    m.move_by(Movement::LineStart, true);
    assert_eq!(m.primary().range(), 0..2);
    m.move_by(Movement::Right, false);
    assert_eq!(m.primary().head, 2);
    m.move_by(Movement::DocEnd, false);
    assert_eq!(m.primary().head, 5);
    let mut m = model("  ab");
    at(&mut m, &[4]);
    m.move_by(Movement::LineStart, false);
    assert_eq!(m.primary().head, 2);
    m.move_by(Movement::LineStart, false);
    assert_eq!(m.primary().head, 0);
}

#[test]
fn vertical_movement_remembers_the_goal_column() {
    let mut m = model("abcdef\nab\nabcdef");
    let mut w = WrapMap::new(4);
    w.rebuild(m.doc(), None);
    at(&mut m, &[5]);
    m.move_vertical(1, false, &w);
    assert_eq!(m.primary().head, 9);
    m.move_vertical(1, false, &w);
    assert_eq!(m.primary().head, 15);
    m.move_vertical(1, false, &w);
    assert_eq!(m.primary().head, m.text().len());
    m.move_vertical(-9, false, &w);
    assert_eq!(m.primary().head, 0);
}

#[test]
fn vertical_movement_follows_soft_wrap() {
    let m0 = model("aaaa bbbb cccc dddd");
    let mut m = m0.clone();
    let mut w = WrapMap::new(4);
    w.rebuild(m.doc(), Some(10));
    at(&mut m, &[2]);
    m.move_vertical(1, false, &w);
    assert!(m.primary().head > 5 && m.primary().head < 19);
    assert_eq!(w.row_col(m.doc(), m.primary().head).0, 1);
}

#[test]
fn multi_cursor_commands() {
    let mut m = model("foo bar foo\nfoo");
    at(&mut m, &[1]);
    assert_eq!(m.select_next_occurrence(), Some(0..3));
    assert_eq!(m.select_next_occurrence(), Some(8..11));
    assert_eq!(m.select_next_occurrence(), Some(12..15));
    assert_eq!(m.selections().len(), 3);
    m.insert("X");
    assert_eq!(m.text(), "X bar X\nX");
    assert_eq!(m.selections().len(), 3);
    let mut m = model("a b a b a");
    at(&mut m, &[0]);
    assert_eq!(m.select_all_occurrences(), 3);
    // Whoever renames a word in a long log or table wants none of them left behind.
    let mut m = model(&"foo bar\n".repeat(10_001));
    at(&mut m, &[1]);
    assert_eq!(m.select_all_occurrences(), 10_001);
    m.insert("X");
    assert_eq!(m.text(), "X bar\n".repeat(10_001));
    let mut m = model("ab\ncd\nef");
    let mut w = WrapMap::new(4);
    w.rebuild(m.doc(), None);
    at(&mut m, &[1]);
    m.add_cursors_vertical(1, &w);
    m.add_cursors_vertical(1, &w);
    assert_eq!(m.selections().len(), 3);
    m.add_caret(0);
    assert_eq!(m.selections().len(), 4);
    m.add_caret(0);
    assert_eq!(m.selections().len(), 4);
}

#[test]
fn double_and_triple_click_selection() {
    let mut m = model("let value = 1;\nnext");
    m.select_word_at(6, false);
    assert_eq!(m.primary().range(), 4..9);
    m.select_line_at(3);
    assert_eq!(m.primary().range(), 0..15);
}

#[test]
fn copy_and_cut_use_the_line_when_nothing_is_selected() {
    let mut m = model("one\ntwo\nthree");
    at(&mut m, &[5]);
    assert_eq!(m.copy_text().as_deref(), Some("two\n"));
    assert_eq!(m.cut_text().as_deref(), Some("two\n"));
    assert_eq!(m.text(), "one\nthree");
    m.select(0..3);
    assert_eq!(m.copy_text().as_deref(), Some("one"));
    at(&mut m, &[0, 4]);
    m.select_all();
    let mut m2 = model("ab cd");
    m2.set_selections(vec![
        Selection { anchor: 0, head: 2 },
        Selection { anchor: 3, head: 5 },
    ]);
    assert_eq!(m2.copy_text().as_deref(), Some("ab\ncd"));
}

#[test]
fn undo_breaks_at_a_space_after_a_word() {
    let mut m = model("");
    for c in "ab cd".chars() {
        m.insert(&c.to_string());
    }
    assert_eq!(m.text(), "ab cd");
    m.undo();
    assert_eq!(m.text(), "ab");
    m.undo();
    assert_eq!(m.text(), "");
    assert!(!m.undo());
}

#[test]
fn edits_are_reported_for_incremental_caches() {
    let mut m = model("a\nb");
    m.take_edits();
    at(&mut m, &[1]);
    m.insert("\n");
    let e = m.take_edits();
    assert_eq!(e.len(), 1);
    assert_eq!((e[0].first_line, e[0].old_lines, e[0].new_lines), (0, 1, 2));
    m.set_text("fresh");
    assert_eq!(m.take_edits()[0].new_lines, 1);
    assert!(!m.can_undo());
}

#[test]
fn find_matches_options_and_navigation() {
    let doc = Document::new("Foo foo FOO food foo_bar");
    let mut f = Finder::new();
    f.set_query("foo");
    f.update(&doc, 0);
    assert_eq!(f.matches().len(), 6 - 1);
    f.set_options(FindOptions {
        case_sensitive: true,
        whole_word: false,
    });
    f.update(&doc, 0);
    assert_eq!(f.matches().len(), 3);
    f.set_options(FindOptions {
        case_sensitive: false,
        whole_word: true,
    });
    f.update(&doc, 0);
    assert_eq!(f.matches(), &[0..3, 4..7, 8..11]);
    assert_eq!(f.current(), Some(0));
    assert_eq!(f.forward(), Some(4..7));
    assert_eq!(f.backward(), Some(0..3));
    assert_eq!(f.backward(), Some(8..11));
    f.update(&doc, 5);
    assert_eq!(f.current(), Some(2)); // unchanged document keeps the highlighted match
    let doc2 = Document::new("zz foo");
    f.update(&doc2, 1);
    assert_eq!(f.current_match(), Some(3..6));
    f.set_query("");
    f.update(&doc2, 0);
    assert!(f.matches().is_empty());
}

#[test]
fn replace_ranges_is_one_undo_step() {
    let mut m = model("a x a x a");
    m.replace_ranges(&[0..1, 4..5, 8..9], "bb");
    assert_eq!(m.text(), "bb x bb x bb");
    m.undo();
    assert_eq!(m.text(), "a x a x a");
}

#[test]
fn large_documents_edit_in_place() {
    let text: String = (0..200_000).map(|i| format!("line {i}\n")).collect();
    let mut m = model(&text);
    let mid = m.doc().line_start(100_000);
    at(&mut m, &[mid]);
    m.insert("X");
    assert_eq!(m.doc().line(100_000), "Xline 100000");
    assert_eq!(m.doc().line_count(), 200_001);
}

#[test]
fn close_carets_delete_the_union_of_their_ranges() {
    type Delete = fn(&mut CodeModel) -> bool;
    const DELETES: [Delete; 6] = [
        CodeModel::backspace,
        CodeModel::delete_forward,
        CodeModel::delete_word_backward,
        CodeModel::delete_word_forward,
        CodeModel::delete_to_line_start,
        CodeModel::delete_to_line_end,
    ];
    let text = "hello wörld ()\n    two more\n";
    let offsets: Vec<usize> = (0..=text.len())
        .filter(|&i| text.is_char_boundary(i))
        .collect();
    for delete in DELETES {
        for (n, &a) in offsets.iter().enumerate() {
            for &b in &offsets[n + 1..] {
                let c = offsets[(n + 7) % offsets.len()];
                let carets = [a, b, c];
                let mut gone = vec![false; text.len()];
                for &h in &carets {
                    let mut one = model(text);
                    at(&mut one, &[h]);
                    delete(&mut one);
                    let from = one.primary().head;
                    let len = text.len() - one.text().len();
                    gone[from..from + len].fill(true);
                }
                let kept: Vec<u8> = text
                    .bytes()
                    .zip(&gone)
                    .filter(|&(_, &g)| !g)
                    .map(|(byte, _)| byte)
                    .collect();
                let mut m = model(text);
                at(&mut m, &carets);
                delete(&mut m);
                assert_eq!(m.text().as_bytes(), kept, "carets {carets:?}");
                if m.can_undo() {
                    assert!(m.undo());
                    assert_eq!(m.text(), text);
                    assert!(m.redo());
                    assert_eq!(m.text().as_bytes(), kept);
                }
            }
        }
    }
}

#[test]
fn many_carets_edit_the_document_in_one_pass() {
    let text = "abcdefghij\n".repeat(10_000);
    let mut m = model(&text);
    let carets: Vec<usize> = (0..10_000).map(|i| i * 11 + 5).collect();
    at(&mut m, &carets);
    let _ = m.take_edits();
    assert!(m.insert("xy"));
    assert_eq!(m.take_edits().len(), 1);
    assert_eq!(m.text(), "abcdexyfghij\n".repeat(10_000));
    assert_eq!(m.selections()[9_999].head, 9_999 * 13 + 7);
    assert!(m.undo());
    assert_eq!(m.take_edits().len(), 1);
    assert_eq!(m.text(), text);
    assert!(m.redo());
    assert_eq!(m.text(), "abcdexyfghij\n".repeat(10_000));
}

#[test]
fn comments_toggle_after_unicode_indentation() {
    for indent in ["\u{3000}", "\u{a0}", " \u{3000}"] {
        let text = format!("{indent}// x");
        let mut m = model(&text);
        assert!(m.toggle_comment());
        assert_eq!(m.text(), format!("{indent}x"));
        assert!(m.toggle_comment());
        assert!(m.text().contains("// "));
    }
}

#[test]
fn wrapped_rows_keep_tab_columns() {
    let doc = Document::new("a\tbb ccc\tdddd 日本語 e\tf".repeat(3));
    let mut w = WrapMap::new(4);
    w.rebuild(&doc, Some(9));
    let line = doc.line(0);
    for sub in 0..w.rows_in(0) {
        let span = w.row_span(&doc, 0, sub);
        let row = w.first_row(0) + sub;
        for (at, _) in line[span.clone()].char_indices() {
            let at = span.start + at;
            let col = col_of_byte(line, at, 4) - col_of_byte(line, span.start, 4);
            assert_eq!(w.row_col(&doc, at), (row, col));
            assert_eq!(w.offset_at(&doc, row, col), at);
        }
    }
}

#[test]
fn cut_only_removes_what_was_copied_even_with_an_extra_caret() {
    let mut m = model("first second");
    m.select(0..5);
    m.add_caret(12);
    assert_eq!(m.cut_text().as_deref(), Some("first"));
    assert_eq!(m.doc().text(), " second");
    m.undo();
    assert_eq!(m.doc().text(), "first second");
}

#[test]
fn wrapping_and_vertical_navigation_keep_emoji_whole() {
    let emoji = "👩‍💻";
    let line = format!("a{emoji}b");
    let breaks = wrap_breaks(&line, 3, 4);
    assert_eq!(breaks, [1, 1 + emoji.len()]);
    let doc = Document::new(&line);
    let mut map = WrapMap::new(4);
    map.rebuild(&doc, Some(3));
    assert_eq!(map.offset_at(&doc, 1, 10), 1);
}
