//! Mixed left-to-right and right-to-left text is ordered as the Unicode Consortium says.
//!
//! `tests/fixtures/bidi` holds a selection of its conformance tests. To run all of them, download
//! `BidiTest.txt` and `BidiCharacterTest.txt` from <https://www.unicode.org/Public/UCD/latest/ucd/>
//! and name their folder in `RUSTY_GUI_UCD`.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use rusty_gui::text::bidi::{Paragraph, has_rtl, mirrored};
use rusty_gui::text::{Direction, bidi};

fn file(name: &str) -> String {
    let folder = std::env::var_os("RUSTY_GUI_UCD").map_or_else(
        || std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/bidi"),
        Into::into,
    );
    std::fs::read_to_string(folder.join(name)).expect("test data")
}

/// The levels as the files write them, with `x` for characters the algorithm removes.
fn check(text: &str, direction: Option<Direction>, levels: &[&str], order: &[usize], line: &str) {
    let paragraph = Paragraph::new(text, direction);
    let runs = paragraph.runs(text, 0..text.len());
    let at: Vec<usize> = text.char_indices().map(|(i, _)| i).collect();
    for (i, want) in levels.iter().enumerate() {
        let run = runs.iter().find(|r| r.range.contains(&at[i])).unwrap();
        if *want != "x" {
            assert_eq!(run.level.to_string(), *want, "level of {i} in {line}");
        }
    }
    let mut seen = Vec::new();
    for run in &runs {
        let from = seen.len();
        seen.extend((0..at.len()).filter(|&i| run.range.contains(&at[i]) && levels[i] != "x"));
        if run.is_rtl() {
            seen[from..].reverse();
        }
    }
    assert_eq!(seen, order, "order of {line}");
}

#[test]
fn every_combination_of_character_types_is_ordered_as_unicode_says() {
    let sample = |class: &str| match class {
        "L" => 'a',
        "R" => '\u{5D0}',
        "AL" => '\u{627}',
        "EN" => '1',
        "ES" => '+',
        "ET" => '#',
        "AN" => '\u{661}',
        "CS" => ',',
        "NSM" => '\u{300}',
        "BN" => '\u{AD}',
        "B" => '\u{2029}',
        "S" => '\t',
        "WS" => ' ',
        "ON" => '!',
        "LRE" => '\u{202A}',
        "RLE" => '\u{202B}',
        "PDF" => '\u{202C}',
        "LRO" => '\u{202D}',
        "RLO" => '\u{202E}',
        "LRI" => '\u{2066}',
        "RLI" => '\u{2067}',
        "FSI" => '\u{2068}',
        "PDI" => '\u{2069}',
        other => panic!("{other}"),
    };
    let data = file("BidiTest.txt");
    let (mut levels, mut order) = (Vec::new(), Vec::new());
    let mut cases = 0;
    for line in data
        .lines()
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
    {
        if let Some(rest) = line.strip_prefix("@Levels:") {
            levels = rest.split_whitespace().collect();
        } else if let Some(rest) = line.strip_prefix("@Reorder:") {
            order = rest
                .split_whitespace()
                .map(|n| n.parse().unwrap())
                .collect();
        } else {
            let (classes, wanted) = line.split_once(';').unwrap();
            let text: String = classes.split_whitespace().map(sample).collect();
            let wanted: u8 = wanted.trim().parse().unwrap();
            for (bit, direction) in [
                (1, None),
                (2, Some(Direction::LeftToRight)),
                (4, Some(Direction::RightToLeft)),
            ] {
                if wanted & bit != 0 {
                    check(&text, direction, &levels, &order, line);
                    cases += 1;
                }
            }
        }
    }
    assert!(cases > 100);
}

#[test]
fn brackets_and_isolates_are_ordered_as_unicode_says() {
    let data = file("BidiCharacterTest.txt");
    let mut cases = 0;
    for line in data
        .lines()
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
    {
        let fields: Vec<&str> = line.split(';').collect();
        let text: String = fields[0]
            .split_whitespace()
            .map(|c| char::from_u32(u32::from_str_radix(c, 16).unwrap()).unwrap())
            .collect();
        let direction = match fields[1] {
            "0" => Some(Direction::LeftToRight),
            "1" => Some(Direction::RightToLeft),
            _ => None,
        };
        let base = u8::from(Paragraph::new(&text, direction).direction().is_rtl());
        assert_eq!(base.to_string(), fields[2], "direction of {line}");
        let levels: Vec<&str> = fields[3].split_whitespace().collect();
        let order: Vec<usize> = (fields[4].split_whitespace())
            .map(|n| n.parse().unwrap())
            .collect();
        check(&text, direction, &levels, &order, line);
        cases += 1;
    }
    assert!(cases > 100);
}

#[test]
fn only_text_that_needs_ordering_is_ordered() {
    for plain in [
        "",
        "Plain text, 12.5 %",
        "Grüße — “naïve” … €",
        "Привет Ελλάδα Հայերեն",
        "日本語 한국어 हिन्दी ไทย",
        "🚀 👩🏽‍💻 \u{FEFF}ﬁ",
    ] {
        assert!(!has_rtl(plain), "{plain}");
    }
    for c in '\u{80}'..='\u{10FFFF}' {
        // Whatever the algorithm would move is found.
        let text = format!("abc{c}");
        let within = has_rtl(&format!("abcdefghij{c}klmnopqrst"));
        assert_eq!(has_rtl(&text), within, "{c:?}");
        if !within {
            assert_eq!(Paragraph::new(&text, None).level_at(3) % 2, 0, "{c:?}");
        }
    }
    // Also far into a long text, and with its bytes on both sides of a block.
    for before in 58..70 {
        assert!(has_rtl(&format!("{}\u{FEFB}", "a".repeat(before))));
    }
}

#[test]
fn the_first_letter_decides_the_direction() {
    for (text, rtl) in [
        ("שלום world", true),
        ("Hello עולם", false),
        ("12. مرحبا", true),
        ("\u{2068}abc\u{2069} שלום", true),
        ("…", false),
    ] {
        assert_eq!(bidi::direction(text).is_rtl(), rtl, "{text}");
    }
    assert_eq!(mirrored('('), ')');
    assert_eq!(mirrored('a'), 'a');
}

#[test]
fn stale_line_breaks_after_an_edit_cannot_split_rtl_characters() {
    let text = "aאב";
    let paragraph = Paragraph::new(text, None);
    assert!(paragraph.runs(text, 0..2).is_empty());
    assert!(paragraph.runs(text, 0..6).is_empty());
}
