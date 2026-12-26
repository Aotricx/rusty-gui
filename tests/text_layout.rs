//! Integration tests for shared `TextLayout` measurement, wrapping, hit-testing,
//! caret geometry, and multi-line selection rectangles.

use rusty_gui::font::{self, FontWeight};
use rusty_gui::geometry::Point;
use rusty_gui::text::{Affinity, Selection, TextLayout, TextPosition, WrapMode};

#[test]
fn single_line_measurement_matches_font_engine() {
    let text = "Hello, rusty-gui!";
    let font_size = 14.0;
    let weight = FontWeight::Regular;

    let layout = TextLayout::single_line(text, font_size, weight);
    let expected = font::measure_text(text, font_size, weight);

    assert_eq!(layout.lines.len(), 1);
    assert!((layout.size.width - expected.width).abs() < 0.01);
    assert!((layout.size.height - expected.height).abs() < 0.01);
    assert_eq!(layout.lines[0].range, 0..text.len());
    assert!(!layout.lines[0].is_soft_wrapped);
    assert_eq!(layout.line_text(0), text);
}

#[test]
fn word_wrapped_layout_splits_into_multiple_lines() {
    let text = "The quick brown fox jumps over the lazy dog";
    let font_size = 14.0;
    let weight = FontWeight::Regular;
    let single_width = font::measure_text(text, font_size, weight).width;
    let max_width = single_width * 0.4;

    let layout = TextLayout::wrapped(text, font_size, weight, max_width);
    assert!(
        layout.lines.len() >= 3,
        "expected >= 3 wrapped lines, got {}",
        layout.lines.len()
    );

    let lh = font::line_height(font_size);
    assert!((layout.size.height - lh * layout.lines.len() as f32).abs() < 0.01);

    // Every byte of the original text must be covered contiguously without gaps or overlaps.
    let mut cursor = 0;
    for (i, line) in layout.lines.iter().enumerate() {
        assert_eq!(
            line.range.start, cursor,
            "line {i} must start where previous ended"
        );
        assert!(
            line.range.end > line.range.start,
            "wrapped line {i} must be non-empty"
        );
        assert!((line.bounds.y - lh * i as f32).abs() < 0.01);
        assert!((line.bounds.height - lh).abs() < 0.01);
        if i + 1 < layout.lines.len() {
            assert!(line.is_soft_wrapped);
        } else {
            assert!(!line.is_soft_wrapped);
        }
        cursor = line.range.end;
    }
    assert_eq!(cursor, text.len());
}

#[test]
fn a_box_made_for_its_text_keeps_the_last_word() {
    for text in ["Plan it", "Fix the parser", "One more word"] {
        let wide = TextLayout::single_line(text, 14., FontWeight::Regular)
            .size
            .width;
        for step in 0..400 {
            let place = 0.37 * step as f32;
            let room = (place + wide) - place;
            let lines = TextLayout::wrapped(text, 14., FontWeight::Regular, room)
                .lines
                .len();
            assert_eq!(lines, 1, "{text} at {place}");
        }
    }
}

#[test]
fn glyph_wrap_breaks_long_unbroken_word() {
    let text = "supercalifragilisticexpialidocious";
    let font_size = 14.0;
    let weight = FontWeight::Regular;
    let max_width = font::measure_text("supercal", font_size, weight).width;

    let word_wrapped = TextLayout::wrapped(text, font_size, weight, max_width);
    let glyph_wrapped =
        TextLayout::layout(text, font_size, weight, WrapMode::Glyph, Some(max_width));

    assert!(word_wrapped.lines.len() >= 3);
    assert!(glyph_wrapped.lines.len() >= 3);
    // All ranges still cover the entire word cleanly on UTF-8 boundaries.
    let reconstructed: String = glyph_wrapped
        .lines
        .iter()
        .map(|l| &text[l.range.clone()])
        .collect();
    assert_eq!(reconstructed, text);
}

#[test]
fn hit_test_and_caret_rect_round_trip_single_and_multiline() {
    let text = "Alpha beta\nGamma delta\nEpsilon";
    let font_size = 14.0;
    let weight = FontWeight::Regular;
    let layout = TextLayout::single_line(text, font_size, weight);

    assert_eq!(layout.lines.len(), 3);

    // Every character boundary on every line must round-trip caret_rect -> hit_test.
    for line in &layout.lines {
        let mut byte = line.range.start;
        loop {
            let pos = TextPosition::new(byte, Affinity::Downstream);
            let rect = layout.caret_rect(pos, 1.5);
            assert!((rect.width - 1.5).abs() < 0.01);
            assert!((rect.y - line.bounds.y).abs() < 0.01);
            assert!((rect.height - line.bounds.height).abs() < 0.01);

            let hit = layout.hit_test(Point::new(rect.x, rect.center().y));
            assert_eq!(
                hit.byte, byte,
                "hit_test did not round-trip at byte {byte} (rect={rect:?}, hit={hit:?})"
            );

            if byte >= line.range.end {
                break;
            }
            let ch = text[byte..].chars().next().expect("valid char");
            byte += ch.len_utf8();
        }
    }
}

#[test]
fn soft_wrap_affinity_distinguishes_line_end_and_next_line_start() {
    let text = "hello world again";
    let font_size = 14.0;
    let weight = FontWeight::Regular;
    let max_width = font::measure_text("hello world", font_size, weight).width * 0.75;
    let layout = TextLayout::wrapped(text, font_size, weight, max_width);
    assert!(layout.lines.len() >= 2);

    let boundary = layout.lines[0].range.end;
    assert_eq!(layout.lines[1].range.start, boundary);

    let up_rect = layout.caret_rect(TextPosition::new(boundary, Affinity::Upstream), 1.5);
    let down_rect = layout.caret_rect(TextPosition::new(boundary, Affinity::Downstream), 1.5);

    assert!((up_rect.y - layout.lines[0].bounds.y).abs() < 0.01);
    assert!((down_rect.y - layout.lines[1].bounds.y).abs() < 0.01);
    assert!(up_rect.x > 0.0);
    assert!((down_rect.x - 0.0).abs() < 0.01);

    // Clicking far past the end of line 0 returns Upstream affinity at the wrap boundary.
    let hit_end_line0 = layout.hit_test(Point::new(
        layout.lines[0].bounds.right() + 50.0,
        layout.lines[0].bounds.center().y,
    ));
    assert_eq!(
        hit_end_line0,
        TextPosition::new(boundary, Affinity::Upstream)
    );
}

#[test]
fn selection_rects_span_one_two_and_three_lines() {
    let text = "first line\nsecond line\nthird line";
    let font_size = 14.0;
    let weight = FontWeight::Regular;
    let layout = TextLayout::single_line(text, font_size, weight);
    let lh = font::line_height(font_size);

    // Collapsed selection yields no rectangles.
    assert!(layout.selection_rects(Selection::caret(3)).is_empty());

    // 1-line selection: "first" (0..5)
    let r1 = layout.selection_rects(Selection::new(0, 5));
    assert_eq!(r1.len(), 1);
    assert!((r1[0].x - 0.0).abs() < 0.01);
    assert!((r1[0].y - 0.0).abs() < 0.01);
    assert!((r1[0].width - font::measure_text("first", font_size, weight).width).abs() < 0.01);
    assert!((r1[0].height - lh).abs() < 0.01);

    // Reversed 1-line selection yields identical rect.
    let r1_rev = layout.selection_rects(Selection::new(5, 0));
    assert_eq!(r1, r1_rev);

    // 2-line selection: "line\nsecond" (6..17)
    let r2 = layout.selection_rects(Selection::new(6, 17));
    assert_eq!(r2.len(), 2);
    assert!((r2[0].y - 0.0).abs() < 0.01);
    assert!((r2[1].y - lh).abs() < 0.01);
    assert!(r2[0].x > 0.0);
    assert!((r2[1].x - 0.0).abs() < 0.01);
    assert!(r2[0].width > 0.0 && r2[1].width > 0.0);

    // 3-line selection: from middle of line 0 to middle of line 2 (6..28)
    let r3 = layout.selection_rects(Selection::new(6, 28));
    assert_eq!(r3.len(), 3);
    assert!((r3[0].y - 0.0).abs() < 0.01);
    assert!((r3[1].y - lh).abs() < 0.01);
    assert!((r3[2].y - 2.0 * lh).abs() < 0.01);
    for rect in &r3 {
        assert!(rect.width > 0.0);
        assert!((rect.height - lh).abs() < 0.01);
    }
}

#[test]
fn empty_text_empty_lines_and_trailing_newlines() {
    let font_size = 14.0;
    let weight = FontWeight::Regular;
    let lh = font::line_height(font_size);

    // Empty string produces 1 empty line with full line height.
    let empty = TextLayout::single_line("", font_size, weight);
    assert_eq!(empty.lines.len(), 1);
    assert!((empty.size.height - lh).abs() < 0.01);
    assert_eq!(empty.line_and_column(0), (0, 0));
    assert_eq!(empty.hit_test(Point::new(20.0, 5.0)).byte, 0);

    // Trailing newline produces a blank final line.
    let trailing = TextLayout::single_line("hello\n", font_size, weight);
    assert_eq!(trailing.lines.len(), 2);
    assert_eq!(trailing.lines[0].range, 0..5);
    assert_eq!(trailing.lines[1].range, 6..6);
    assert_eq!(trailing.line_and_column(5), (0, 5));
    assert_eq!(trailing.line_and_column(6), (1, 0));
    let caret_end = trailing.caret_rect(TextPosition::at(6), 1.5);
    assert!((caret_end.x - 0.0).abs() < 0.01);
    assert!((caret_end.y - lh).abs() < 0.01);

    // Empty middle line is preserved and highlighted when selected across.
    let with_blank = TextLayout::single_line("top\n\nbottom", font_size, weight);
    assert_eq!(with_blank.lines.len(), 3);
    assert_eq!(with_blank.lines[1].range, 4..4);
    assert_eq!(with_blank.line_and_column(4), (1, 0));
    assert_eq!(with_blank.line_and_column(5), (2, 0));
    let rects = with_blank.selection_rects(Selection::new(0, with_blank.text().len()));
    assert_eq!(rects.len(), 3);
    assert!(
        rects[1].width > 0.0,
        "selected empty line should have visible highlight width"
    );
}

#[test]
fn wrapped_selection_rects_and_clamped_hit_test_bounds() {
    let text = "one two three four five six seven eight nine ten";
    let font_size = 14.0;
    let weight = FontWeight::Regular;
    let max_width = font::measure_text("one two three", font_size, weight).width;
    let layout = TextLayout::wrapped(text, font_size, weight, max_width);
    assert!(layout.lines.len() >= 3);

    // Selection spanning from inside line 0 across line 1 into line 2.
    let start = layout.lines[0].range.start + 2;
    let end = layout.lines[2].range.start + 2;
    let rects = layout.selection_rects(Selection::new(start, end));
    assert_eq!(rects.len(), 3);
    for (idx, rect) in rects.iter().enumerate() {
        assert!((rect.y - layout.lines[idx].bounds.y).abs() < 0.01);
        assert!(rect.width > 0.0);
    }

    // Out-of-bounds points clamp cleanly to start and end.
    assert_eq!(layout.hit_test(Point::new(-100.0, -50.0)).byte, 0);
    assert_eq!(
        layout.hit_test(Point::new(10_000.0, 10_000.0)).byte,
        text.len()
    );
}

#[test]
fn hit_test_never_splits_combining_marks_or_emoji_zwj() {
    let text = "cafe\u{0301} 👨\u{200D}👩\u{200D}👧 ok";
    let layout = TextLayout::single_line(text, 14.0, FontWeight::Regular);
    let total_w = layout.size.width;

    // Sample densely across the entire horizontal width of the line.
    for step in 0..=80 {
        let x = (step as f32 / 80.0) * (total_w + 10.0) - 5.0;
        let hit = layout.hit_test(Point::new(x, layout.lines[0].bounds.center().y));
        assert!(
            rusty_gui::text::is_grapheme_boundary(text, hit.byte),
            "hit_test returned non-grapheme byte {} at x={x}",
            hit.byte
        );
    }

    // line_and_column counts graphemes cleanly: "cafe\u{0301}" is 4 graphemes, space is 1, family emoji is 1.
    assert_eq!(layout.line_and_column("cafe\u{0301}".len()), (0, 4));
    assert_eq!(
        layout.line_and_column("cafe\u{0301} 👨\u{200D}👩\u{200D}👧".len()),
        (0, 6)
    );
}

#[test]
fn paragraph_reflow_is_local_and_matches_fresh_layout() {
    use rusty_gui::text::TextBuffer;
    let mut buffer = TextBuffer::from_text(
        "AV café testing a paragraph that wraps at the margin\r\n".repeat(512) + "end",
    );
    let mut layout = TextLayout::single_line("", 13., FontWeight::Regular);
    let update = |l: &mut TextLayout, b: &TextBuffer| {
        l.update(b, 13., FontWeight::Regular, WrapMode::Word, Some(130.))
    };
    assert_eq!(update(&mut layout, &buffer), 513);
    assert_eq!(update(&mut layout, &buffer), 0);
    buffer.insert_str(buffer.len(), " test");
    assert_eq!(update(&mut layout, &buffer), 1);
    let last = layout.lines.len() - 1;
    let y = layout.lines[last].bounds.y;
    assert_eq!(layout.visible_lines(y, y + 1.), last..last + 1);
    assert_eq!(
        layout.hit_test(Point::new(layout.size.width, y)).byte,
        buffer.len()
    );
    for (range, replacement) in [(4..6, "A\nB"), (5..6, ""), (0..0, "\r\n")] {
        buffer.replace_range(range, replacement);
        assert!(update(&mut layout, &buffer) <= 3);
        let fresh = TextLayout::wrapped(buffer.text(), 13., FontWeight::Regular, 130.);
        assert_eq!(layout.lines, fresh.lines);
        assert_eq!(layout.size, fresh.size);
        assert_eq!(layout.text(), buffer.text());
        for line in layout.lines.iter().step_by(11) {
            let width =
                font::measure_text(&layout.text()[line.range.clone()], 13., FontWeight::Regular)
                    .width;
            // A space that hangs past the margin adds no width.
            assert!((width.min(130.) - line.bounds.width).abs() < 0.001);
            assert_eq!(
                layout.hit_test(line.bounds.center()),
                fresh.hit_test(line.bounds.center())
            );
        }
    }
}

#[test]
fn an_edit_in_a_very_long_paragraph_gives_the_layout_of_the_whole() {
    use rusty_gui::text::TextBuffer;
    let words =
        "AV To fi café 👨\u{200D}👩\u{200D}👧 e\u{301}t, an-other averyveryverylongword   \t end. ";
    let edits = [
        "a",
        "",
        " ",
        "\u{301}",
        "\n",
        "",
        "two words",
        "👧",
        "",
        "longerlonger",
        "\r",
        "V",
    ];
    for (wrap, width) in [
        (WrapMode::Word, 96.),
        (WrapMode::Glyph, 96.),
        (WrapMode::Word, 9.),
    ] {
        let mut buffer = TextBuffer::from_text(words.repeat(12));
        let mut layout = TextLayout::single_line("", 13., FontWeight::Regular);
        let mut seed = 7_usize;
        for i in 0..260 {
            seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12_345) % (1 << 31);
            let at = buffer.clamp_offset((seed >> 8) % (buffer.len() + 1));
            let end = buffer.clamp_offset((at + [0, 1, 0, 40, 9][i % 5]).min(buffer.len()));
            if i > 0 {
                buffer.replace_range(at..end.max(at), edits[(seed >> 5) % edits.len()]);
            }
            layout.update(&buffer, 13., FontWeight::Regular, wrap, Some(width));
            let text = buffer.text();
            let fresh = TextLayout::layout(text, 13., FontWeight::Regular, wrap, Some(width));
            assert_eq!(layout.lines, fresh.lines, "edit {i} at {at} of {text:?}");
            assert_eq!(layout.size, fresh.size);
            for byte in [at, end.min(text.len())] {
                let place = |l: &TextLayout| l.caret_rect(TextPosition::at(byte), 1.);
                assert_eq!(place(&layout), place(&fresh));
            }
        }
    }
}

#[test]
fn incremental_and_fresh_layout_agree_across_line_endings_and_forked_edits() {
    use rusty_gui::text::TextBuffer;
    let mut buffer = TextBuffer::from_text("a\r\nb\nc\rd");
    let mut layout = TextLayout::single_line("", 14., FontWeight::Regular);
    let update = |l: &mut TextLayout, b: &TextBuffer| {
        l.update(b, 14., FontWeight::Regular, WrapMode::Glyph, Some(24.));
        let fresh = TextLayout::layout(
            b.text(),
            14.,
            FontWeight::Regular,
            WrapMode::Glyph,
            Some(24.),
        );
        assert_eq!(l.lines, fresh.lines);
        assert_eq!(l.text(), fresh.text());
    };
    update(&mut layout, &buffer);
    let mut fork = buffer.clone();
    for i in 0..96 {
        let start = (i * 7) % (buffer.len() + 1);
        buffer.replace_range(
            start..(start + i % 3).min(buffer.len()),
            ["a", "\r", "\n", "\r\n", "", "word"][i % 6],
        );
        update(&mut layout, &buffer);
    }
    fork.insert_str(1, "other");
    update(&mut layout, &fork);
}

#[test]
fn words_in_a_long_run_of_flags_are_found_in_one_pass() {
    let flags = "\u{1F1E6}\u{1F1FA}".repeat(50_000);
    let text = format!("one two\n{flags} end");
    let run = 8..8 + flags.len();
    let started = std::time::Instant::now();
    assert_eq!(
        rusty_gui::text::word_range_at(&text, run.start + flags.len() / 2),
        run
    );
    assert_eq!(rusty_gui::text::prev_word(&text, run.end + 1), run.start);
    assert_eq!(rusty_gui::text::next_word(&text, run.start), run.end);
    assert!(started.elapsed() < std::time::Duration::from_secs(10));
}

#[test]
fn word_motion_crosses_blank_lines() {
    let text = "a-b  \n\n  c d";
    assert_eq!(rusty_gui::text::prev_word(text, 10), 9);
    assert_eq!(rusty_gui::text::prev_word(text, 9), 2);
    assert_eq!(rusty_gui::text::prev_word(text, 2), 1);
    assert_eq!(rusty_gui::text::word_range_at(text, 4), 3..5);
    assert_eq!(rusty_gui::text::word_range_at(text, 5), 5..6);
    assert_eq!(rusty_gui::text::word_range_at(text, text.len()), 11..12);
}

#[test]
fn a_space_that_does_not_fit_hangs_instead_of_indenting_the_next_line() {
    let text = "alpha beta  gamma";
    let whole = TextLayout::wrapped(text, 14., FontWeight::Regular, 1_000.);
    for tenths in 0..2_000 {
        let limit = tenths as f32 * 0.1;
        let layout = TextLayout::wrapped(text, 14., FontWeight::Regular, limit);
        for line in &layout.lines {
            let shown = &text[line.range.clone()];
            assert!(!shown.starts_with(' '), "{limit}: {shown:?}");
        }
        for i in 0..layout.lines.len() {
            // The visible text leaves the hanging space out, so it fits where it is drawn.
            assert!(!layout.line_text(i).ends_with(' '), "{limit}");
        }
        assert_eq!(layout.lines.last().map(|l| l.range.end), Some(text.len()));
    }
    // The hanging space keeps a caret position inside the line.
    let word = whole.x_for_byte(0, 5);
    let layout = TextLayout::wrapped(text, 14., FontWeight::Regular, word + 0.5);
    assert_eq!(layout.lines[0].range, 0..6);
    assert!(layout.x_for_byte(0, 6) <= word + 0.51);
}

#[test]
fn a_no_break_space_keeps_its_words_together() {
    let text = "price 10\u{A0}EUR";
    let limit = TextLayout::wrapped(text, 14., FontWeight::Regular, 1_000.).x_for_byte(0, 11);
    let layout = TextLayout::wrapped(text, 14., FontWeight::Regular, limit);
    assert_eq!(&text[layout.lines[1].range.clone()], "10\u{A0}EUR");
}

#[test]
fn highlights_cover_the_emoji_even_when_byte_offsets_split_it() {
    let layout = TextLayout::single_line("a🌊b", 14., FontWeight::Regular);
    let pieces = layout.pieces(0, 2..4);
    assert_eq!(pieces[0].text, "🌊");
    assert_eq!(pieces[0].range, 1..5);
}

#[test]
fn selecting_after_deletion_ignores_lines_that_disappeared() {
    let layout = TextLayout::single_line("a", 14., FontWeight::Regular);
    let selection = Selection::new(0, 1);
    assert_eq!(
        layout.selection_on_lines(selection, 0..3),
        layout.selection_rects(selection)
    );
}
