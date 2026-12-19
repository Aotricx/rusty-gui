//! Serialize/restore round trips: scrollback, both screens, cursor, rendition, modes.
use rusty_gui::terminal::{Cell, TerminalState};

type View = (Vec<Vec<(Cell, String, String)>>, Vec<bool>);

/// Every history and screen row with cluster and link ids resolved to text.
fn view(t: &TerminalState) -> View {
    let total = t.scrollback_len() + t.rows();
    let rows = (0..total)
        .map(|y| {
            t.view_row(y)
                .iter()
                .map(|c| {
                    let mut plain = *c;
                    plain.cluster = 0;
                    plain.link = 0;
                    (
                        plain,
                        t.cluster(c).to_string(),
                        t.hyperlink(c).unwrap_or("").to_string(),
                    )
                })
                .collect()
        })
        .collect();
    (rows, (0..total).map(|y| t.row_wraps(y)).collect())
}

fn roundtrip(bytes: &[u8], cols: usize, rows: usize) {
    let mut a = TerminalState::new(cols, rows);
    a.feed_bytes(bytes);
    let snap = a.serialize();
    assert_eq!((snap.cols, snap.rows), (cols, rows));
    let mut b = TerminalState::restore(&snap, 2000);
    assert_eq!(view(&a), view(&b), "grid after restore");
    assert_eq!(a.cursor(), b.cursor());
    assert_eq!(a.modes(), b.modes());
    assert_eq!(
        (a.cursor_style(), a.cursor_blink()),
        (b.cursor_style(), b.cursor_blink())
    );
    assert_eq!(
        (a.title(), a.cwd(), a.is_alternate()),
        (b.title(), b.cwd(), b.is_alternate())
    );
    assert_eq!(a.kitty_flags(), b.kitty_flags());
    // Both continue identically: pending wrap, pen, margins, charsets and tabs all survived.
    let probe = b"\x1b[999;999Hx\x1b[Hy\r\n\r\n\r\n\x1b[Kz\ty\x1b[?1049l\x1b[?1049hq\x1b(0q\x1b(B";
    a.feed_bytes(probe);
    b.feed_bytes(probe);
    assert_eq!(view(&a), view(&b), "grid after continuing");
    assert_eq!(a.cursor(), b.cursor());
    // Replaying twice is stable.
    let again = TerminalState::restore(&b.serialize(), 2000);
    assert_eq!(view(&b), view(&again));
}

#[test]
fn history_colors_and_attributes_survive() {
    let mut s = String::new();
    for i in 0..40 {
        s.push_str(&format!(
            "\x1b[3{}m\x1b[1mline {i}\x1b[0m \x1b[38;2;1;2;3;48;5;99;4mx\x1b[0m\r\n",
            i % 8
        ));
    }
    s.push_str("\x1b]2;a title\x07\x1b]7;file://h/tmp/my%20dir\x07");
    roundtrip(s.as_bytes(), 30, 10);
}

#[test]
fn wrapped_rows_wide_and_combined_characters_survive() {
    roundtrip("x".repeat(95).as_bytes(), 20, 6);
    roundtrip(
        "abc日本語def🙂👨\u{200d}👩e\u{301}🇺🇸❤\u{fe0f}\r\n界界界界界界界界界界界界界界界界界界界界"
            .as_bytes(),
        10,
        6,
    );
    // Pending wrap at the last column.
    roundtrip(b"0123456789", 10, 3);
    roundtrip("012345678界".as_bytes(), 10, 3);
}

#[test]
fn alternate_screen_modes_and_margins_survive() {
    let primary = "$ vim\r\nprimary text\r\n";
    let alt = "\x1b[?1049h\x1b[2J\x1b[Halt\x1b[2;5r\x1b[?6h\x1b[3;3Hin region\x1b[?7l\x1b[4h";
    let modes = "\x1b[?1h\x1b[?1000h\x1b[?1006h\x1b[?1004h\x1b[?2004h\x1b[?25l\x1b[5 q\x1b=\x1b[>1u\x1b[?1007l";
    roundtrip(format!("{primary}{alt}{modes}").as_bytes(), 24, 8);
    roundtrip(
        format!("{primary}{modes}\x1b[?7l\x1b[1;4r").as_bytes(),
        24,
        8,
    );
}

#[test]
fn links_tabs_charsets_and_palette_survive() {
    let s = "\x1b]8;;https://example.com\x07link\x1b]8;;\x07 \x1b[3g\x1b[5G\x1bH\x1b[10G\x1bH\x1b(0lqk\x1b)0\x0elq\x0f\x1b]4;5;rgb:10/20/30\x07\x1b[7;31mdone";
    let mut a = TerminalState::new(30, 5);
    a.feed_bytes(s.as_bytes());
    let b = TerminalState::restore(&a.serialize(), 2000);
    assert_eq!(view(&a), view(&b));
    assert_eq!(b.palette_override(5), Some((16, 32, 48)));
    roundtrip(s.as_bytes(), 30, 5);
}

#[test]
fn snapshot_text_is_replayable_in_any_xterm_compatible_terminal() {
    let mut a = TerminalState::new(12, 3);
    a.feed_bytes(b"one\r\ntwo\r\nthree\r\nfour");
    let snap = a.serialize();
    let text = String::from_utf8(snap.data.clone()).unwrap();
    assert!(text.starts_with("\x1bc") && text.contains("one\r\ntwo\r\nthree\r\nfour"));
    // Restoring into a different size reflows instead of failing.
    let mut wide = TerminalState::new(40, 6);
    wide.feed_bytes(&snap.data);
    assert_eq!(wide.all_text(), "one\ntwo\nthree\nfour");
}
