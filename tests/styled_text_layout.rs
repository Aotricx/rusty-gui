//! Styled text layout is public so apps can hit-test and select on their own.

use rusty_gui::prelude::*;
use rusty_gui::text::{Selection, StyleRun, TextLayout, TextPosition, WrapMode};

#[test]
fn style_runs_change_measurement() {
    let text = "plain bold plain";
    let plain = TextLayout::layout(text, 14.0, FontWeight::Regular, WrapMode::None, None);
    let styled = TextLayout::styled(
        text,
        14.0,
        FontWeight::Regular,
        WrapMode::None,
        None,
        &[StyleRun::new(6..10, FontWeight::SemiBold)],
    );
    assert!(styled.size.width > plain.size.width, "bold run is wider");
    assert_eq!(styled.text(), text);
}

#[test]
fn run_padding_adds_inline_width() {
    let text = "ab link cd";
    let base = TextLayout::styled(text, 14.0, FontWeight::Regular, WrapMode::None, None, &[]);
    let padded = TextLayout::styled(
        text,
        14.0,
        FontWeight::Regular,
        WrapMode::None,
        None,
        &[StyleRun::new(3..7, FontWeight::Regular).with_padding(4.0)],
    );
    assert!(padded.size.width >= base.size.width + 7.9);
}

#[test]
fn hit_testing_and_selection_work_on_styled_layouts() {
    let text = "alpha beta gamma delta epsilon zeta eta theta";
    let layout = TextLayout::styled(
        text,
        14.0,
        FontWeight::Regular,
        WrapMode::Word,
        Some(120.0),
        &[StyleRun::new(6..10, FontWeight::SemiBold)],
    );
    assert!(layout.lines.len() > 1, "wraps at 120px");
    // Every character boundary hit-tests back to itself through the caret rectangle.
    for byte in [0, 6, 10, 17] {
        let caret = layout.caret_rect(TextPosition::at(byte), 1.0);
        let hit = layout.hit_test(Point::new(caret.x + 0.25, caret.y + caret.height / 2.0));
        assert_eq!(hit.byte, byte, "caret at {byte}");
    }
    // A selection spanning lines yields one rectangle per touched line.
    let rects = layout.selection_rects(Selection::new(2, text.len() - 2));
    assert_eq!(rects.len(), layout.lines.len());
    // The per-line variant restricts to the requested lines.
    let one = layout.selection_on_lines(Selection::new(0, text.len()), 1..2);
    assert_eq!(one.len(), 1);
    assert!((one[0].y - layout.lines[1].bounds.y).abs() < 0.01);
    // Positional helpers.
    let (line, col) = layout.line_and_column(0);
    assert_eq!((line, col), (0, 0));
    assert_eq!(
        layout.line_index_for_position(TextPosition::at(text.len())),
        layout.lines.len() - 1
    );
    assert!(layout.x_for_byte(0, 5) > layout.x_for_byte(0, 0));
}

#[test]
fn a_run_in_another_font_is_measured_in_that_font() {
    use rusty_gui::font::{FontRole, FontStyle, measure_text_styled};
    let text = "keep legacy running";
    let layout = TextLayout::styled(
        text,
        14.0,
        FontWeight::Regular,
        WrapMode::None,
        None,
        &[
            StyleRun::new(0..5, FontWeight::Regular),
            StyleRun::new(5..11, FontWeight::Regular).with_font(FontRole::Mono, FontStyle::Normal),
            StyleRun::new(11..19, FontWeight::Regular),
        ],
    );
    let room = layout.x_for_byte(0, 11) - layout.x_for_byte(0, 5);
    let drawn = measure_text_styled(
        "legacy",
        14.0,
        FontWeight::Regular,
        FontRole::Mono,
        FontStyle::Normal,
    )
    .width;
    assert!(
        (room - drawn).abs() < 0.5,
        "the code needs {drawn} and gets {room}"
    );
}
