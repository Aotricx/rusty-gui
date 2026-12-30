//! Emulation conformance: escape sequences, modes, replies, text readers and key/mouse encoding.
use rusty_gui::terminal::{
    ClipboardAccess, LinkKind, MouseReport, SelectionKind, TermColor, TermEvent, TerminalState,
    encode_key,
};
use rusty_gui::{Key, Modifiers};

fn term(cols: usize, rows: usize, bytes: &str) -> TerminalState {
    let mut t = TerminalState::new(cols, rows);
    t.feed_bytes(bytes.as_bytes());
    t
}
fn lines(t: &TerminalState) -> Vec<String> {
    (0..t.rows()).map(|r| t.line_text(r)).collect()
}
#[allow(clippy::unwrap_used)] // Malformed test fixtures should fail immediately.
fn reply(t: &mut TerminalState) -> String {
    String::from_utf8(t.take_responses()).unwrap()
}
const NONE: Modifiers = Modifiers {
    shift: false,
    ctrl: false,
    alt: false,
    meta: false,
};
fn mods(shift: bool, ctrl: bool, alt: bool, meta: bool) -> Modifiers {
    Modifiers {
        shift,
        ctrl,
        alt,
        meta,
    }
}

#[test]
fn wide_emoji_and_combining_characters_occupy_the_right_cells() {
    let t = term(20, 3, "a界b");
    assert_eq!(t.line_text(0), "a界b");
    assert_eq!(
        (t.cell(1, 0).unwrap().width, t.cell(2, 0).unwrap().width),
        (2, 0)
    );
    assert_eq!((t.cell(3, 0).unwrap().ch, t.cursor()), ('b', (4, 0)));

    let t = term(20, 3, "e\u{301}x");
    assert_eq!(t.line_text(0), "e\u{301}x");
    assert_eq!(t.cursor(), (2, 0));
    assert_eq!(t.cluster(t.cell(0, 0).unwrap()), "\u{301}");

    let t = term(20, 3, "🙂x");
    assert_eq!(
        (t.cell(0, 0).unwrap().width, t.cell(2, 0).unwrap().ch),
        (2, 'x')
    );

    // A ZWJ family is one wide cell; the next character follows it.
    let family = "👨\u{200d}👩\u{200d}👧";
    let t = term(20, 3, &format!("{family}!"));
    assert_eq!(t.line_text(0), format!("{family}!"));
    assert_eq!(
        (t.cell(0, 0).unwrap().width, t.cell(2, 0).unwrap().ch),
        (2, '!')
    );

    // A flag is two regional indicators in one wide cell; a third starts a new flag.
    let t = term(20, 3, "🇺🇸x");
    assert_eq!(
        (t.cell(0, 0).unwrap().width, t.cell(2, 0).unwrap().ch),
        (2, 'x')
    );

    // VS16 widens a text-presentation symbol.
    let t = term(20, 3, "❤\u{fe0f}x");
    assert_eq!(
        (t.cell(0, 0).unwrap().width, t.cell(2, 0).unwrap().ch),
        (2, 'x')
    );
}

#[test]
fn wide_character_at_the_margin_wraps_and_overwrites_blank_halves() {
    let t = term(5, 3, "abcd界");
    assert_eq!(lines(&t), ["abcd", "界", ""]);
    assert!(t.row_wraps(0));
    let t = term(6, 2, "界\r!");
    assert_eq!(t.line_text(0), "!");
    assert_eq!(t.cell(1, 0).unwrap().width, 1);
    let t = term(6, 2, "界\x1b[2D\x1b[C\x1b[2P");
    assert_eq!(t.line_text(0), "");
}

#[test]
fn scroll_regions_index_reverse_index_and_origin_mode() {
    let mut t = term(10, 5, "1\r\n2\r\n3\r\n4\r\n5");
    t.feed_bytes(b"\x1b[2;4r\x1b[4;1H\n");
    assert_eq!(lines(&t), ["1", "3", "4", "", "5"]);
    t.feed_bytes(b"\x1b[2;1H\x1bM");
    assert_eq!(lines(&t), ["1", "", "3", "4", "5"]);
    assert_eq!(t.scrollback_len(), 0);
    t.feed_bytes(b"\x1b[?6h\x1b[1;1HX\x1b[6n");
    assert_eq!(t.line_text(1), "X");
    assert_eq!(reply(&mut t), "\x1b[1;2R");
    // Changing origin mode homes the cursor.
    t.feed_bytes(b"\x1b[?6l\x1b[6n");
    assert_eq!(reply(&mut t), "\x1b[1;1R");
    // Region updates leave rows outside it alone when lines are inserted and deleted.
    let mut t = term(6, 5, "a\r\nb\r\nc\r\nd\r\ne");
    t.feed_bytes(b"\x1b[2;4r\x1b[2;1H\x1b[L");
    assert_eq!(lines(&t), ["a", "", "b", "c", "e"]);
    t.feed_bytes(b"\x1b[M\x1b[M");
    assert_eq!(lines(&t), ["a", "c", "", "", "e"]);
}

#[test]
fn tab_stops_wrap_modes_insert_repeat_erase_and_alignment_pattern() {
    let t = term(20, 2, "a\tb");
    assert_eq!(t.cell(8, 0).unwrap().ch, 'b');
    let mut t = term(20, 2, "\x1b[5G\x1bH\r\t");
    assert_eq!(t.cursor(), (4, 0));
    t.feed_bytes(b"\x1b[3g\r\t");
    assert_eq!(t.cursor(), (19, 0));
    let t = term(20, 2, "\x1b[11G\x1b[Z");
    assert_eq!(t.cursor(), (8, 0));
    let t = term(5, 2, "\x1b[?7labcdefg");
    assert_eq!(t.line_text(0), "abcdg");
    let t = term(6, 2, "ab\x1b[4h\rX");
    assert_eq!(t.line_text(0), "Xab");
    let t = term(8, 2, "a\x1b[3b");
    assert_eq!(t.line_text(0), "aaaa");
    let t = term(8, 2, "abcdef\r\x1b[3X");
    assert_eq!(t.line_text(0), "   def");
    let t = term(4, 3, "\x1b#8");
    assert_eq!(lines(&t), ["EEEE", "EEEE", "EEEE"]);
}

#[test]
fn dec_special_graphics_and_shift_out() {
    let t = term(8, 1, "\x1b(0lqk\x1b(Bx");
    assert_eq!(t.line_text(0), "┌─┐x");
    let t = term(8, 1, "\x1b)0\x0elqk\x0fx");
    assert_eq!(t.line_text(0), "┌─┐x");
}

#[test]
fn sgr_extended_colors_and_attributes() {
    let t = term(
        20,
        2,
        "\x1b[38:2::1:2:3mA\x1b[38:2:4:5:6mB\x1b[48:5:9mC\x1b[38;2;7;8;9mD\x1b[0;4:3;9;5;8mE\x1b[4:0mF",
    );
    assert_eq!(t.cell(0, 0).unwrap().fg, TermColor::Rgb(1, 2, 3));
    assert_eq!(t.cell(1, 0).unwrap().fg, TermColor::Rgb(4, 5, 6));
    assert_eq!(t.cell(2, 0).unwrap().bg, TermColor::Indexed(9));
    assert_eq!(t.cell(3, 0).unwrap().fg, TermColor::Rgb(7, 8, 9));
    let e = t.cell(4, 0).unwrap().flags;
    assert!(e.underline && e.strike && e.blink && e.hidden);
    assert!(!t.cell(5, 0).unwrap().flags.underline);
}

#[test]
fn cursor_style_and_blink_follow_decscusr() {
    use rusty_gui::terminal::CursorStyle::*;
    let mut t = term(5, 2, "");
    assert!(t.cursor_blink());
    for (seq, style, blink) in [
        ("\x1b[3 q", Underline, true),
        ("\x1b[4 q", Underline, false),
        ("\x1b[5 q", Bar, true),
        ("\x1b[6 q", Bar, false),
        ("\x1b[2 q", Block, false),
        ("\x1b[0 q", Block, true),
    ] {
        t.feed_bytes(seq.as_bytes());
        assert_eq!(
            (t.cursor_style(), t.cursor_blink()),
            (style, blink),
            "{seq:?}"
        );
    }
}

#[test]
fn queries_are_answered() {
    let mut t = term(30, 10, "");
    t.feed_bytes(b"\x1b[?2004$p\x1b[?2004h\x1b[?2004$p\x1b[?9999$p\x1b[4$p");
    assert_eq!(
        reply(&mut t),
        "\x1b[?2004;2$y\x1b[?2004;1$y\x1b[?9999;0$y\x1b[4;2$y"
    );
    t.feed_bytes(b"\x1b[c\x1b[>c\x1b[5n\x1b[3;7H\x1b[6n\x1b[?6n\x1b[18t\x1b[>q");
    assert_eq!(
        reply(&mut t),
        "\x1b[?62;22c\x1b[>0;276;0c\x1b[0n\x1b[3;7R\x1b[?3;7R\x1b[8;10;30t\x1bP>|rusty-gui\x1b\\"
    );
    t.feed_bytes(b"\x1b[?1h\x1b[?1000h\x1b[?1006h\x1b[?25l\x1b[?1049h");
    t.feed_bytes(
        b"\x1b[?1$p\x1b[?1000$p\x1b[?1002$p\x1b[?1006$p\x1b[?25$p\x1b[?1049$p\x1b[?2026$p",
    );
    assert_eq!(
        reply(&mut t),
        "\x1b[?1;1$y\x1b[?1000;1$y\x1b[?1002;2$y\x1b[?1006;1$y\x1b[?25;2$y\x1b[?1049;1$y\x1b[?2026;2$y"
    );
}

#[test]
fn titles_links_cwd_and_bell() {
    let mut t = term(30, 3, "\x1b]0;one\x07\x1b]2;two\x1b\\\x07");
    assert_eq!(t.title(), Some("two"));
    assert_eq!(t.bell_count(), 1);
    assert_eq!(
        t.take_events(),
        [
            TermEvent::Title("one".into()),
            TermEvent::Title("two".into()),
            TermEvent::Bell
        ]
    );
    t.feed_bytes(b"\x1b]7;file://host/home/a%20b/proj\x07");
    assert_eq!(t.cwd(), Some("/home/a b/proj"));
    t.feed_bytes(b"\x1b]8;;https://example.com/x\x07link\x1b]8;;\x07 plain");
    assert_eq!(
        t.hyperlink(t.cell(0, 0).unwrap()),
        Some("https://example.com/x")
    );
    assert_eq!(t.hyperlink(t.cell(5, 0).unwrap()), None);
    let l = t.link_at(2, 0).unwrap();
    assert_eq!(
        (l.kind, l.target.as_str(), l.start, l.end),
        (LinkKind::Url, "https://example.com/x", (0, 0), (3, 0))
    );
}

#[test]
fn osc52_is_gated_and_osc_colors_answer_queries() {
    let mut t = term(30, 3, "");
    t.feed_bytes(b"\x1b]52;c;aGVsbG8=\x07\x1b]52;c;?\x07");
    assert!(t.take_events().is_empty());
    t.set_clipboard_access(ClipboardAccess::WriteOnly);
    t.feed_bytes(b"\x1b]52;c;aGVsbG8\x07\x1b]52;c;?\x07");
    assert_eq!(t.take_events(), [TermEvent::ClipboardWrite("hello".into())]);
    t.set_clipboard_access(ClipboardAccess::ReadWrite);
    t.feed_bytes(b"\x1b]52;c;?\x07");
    assert_eq!(t.take_events(), [TermEvent::ClipboardRead]);
    t.reply_clipboard("hi");
    assert_eq!(reply(&mut t), "\x1b]52;c;aGk=\x1b\\");

    let mut ansi = [(0, 0, 0); 16];
    ansi[1] = (200, 10, 20);
    t.set_theme_colors(ansi, (1, 2, 3), (250, 251, 252));
    t.feed_bytes(b"\x1b]4;1;?\x07\x1b]10;?\x07\x1b]11;?\x1b\\");
    assert_eq!(
        reply(&mut t),
        "\x1b]4;1;rgb:c8c8/0a0a/1414\x07\x1b]10;rgb:0101/0202/0303\x07\x1b]11;rgb:fafa/fbfb/fcfc\x1b\\"
    );
    t.feed_bytes(b"\x1b]4;1;rgb:ff/00/00\x07");
    assert_eq!(t.palette_override(1), Some((255, 0, 0)));
    t.feed_bytes(b"\x1b]104;1\x07");
    assert_eq!(t.palette_override(1), None);
}

#[test]
fn synchronized_output_holds_the_frame_until_reset_or_timeout() {
    let mut t = term(10, 2, "old");
    t.feed_bytes(b"\x1b[?2026h\x1b[2J\x1b[Hnew");
    assert!(t.is_synchronized());
    assert_eq!(t.line_text(0), "new");
    assert_eq!(t.cell_text_in_view(0), "old");
    t.feed_bytes(b"\x1b[?2026l");
    assert!(!t.is_synchronized());
    assert_eq!(t.cell_text_in_view(0), "new");
    t.feed_bytes(b"\x1b[?2026h\x1b[Hx");
    assert!(!t.tick(500.));
    assert!(t.tick(600.));
    assert!(!t.is_synchronized());
    assert_eq!(t.cell_text_in_view(0), "xew");
}

trait ViewText {
    fn cell_text_in_view(&self, row: usize) -> String;
}
impl ViewText for TerminalState {
    fn cell_text_in_view(&self, row: usize) -> String {
        let cells = self.view_row(self.scrollback_len() + row);
        cells
            .iter()
            .map(|c| c.ch)
            .collect::<String>()
            .trim_end()
            .to_string()
    }
}

#[test]
fn kitty_keyboard_flags_and_encoding() {
    let mut t = term(10, 2, "\x1b[?u");
    assert_eq!(reply(&mut t), "\x1b[?0u");
    assert_eq!(
        t.encode_key(Key::Enter, mods(true, false, false, false))
            .unwrap(),
        b"\r"
    );
    t.feed_bytes(b"\x1b[>1u\x1b[?u");
    assert_eq!(reply(&mut t), "\x1b[?1u");
    assert_eq!(t.kitty_flags(), 1);
    let enc = |t: &TerminalState, k, m| String::from_utf8(t.encode_key(k, m).unwrap()).unwrap();
    assert_eq!(enc(&t, Key::Escape, NONE), "\x1b[27u");
    assert_eq!(
        enc(&t, Key::Character('c'), mods(false, true, false, false)),
        "\x1b[99;5u"
    );
    assert_eq!(
        enc(&t, Key::Enter, mods(true, false, false, false)),
        "\x1b[13;2u"
    );
    assert_eq!(enc(&t, Key::Enter, NONE), "\r");
    assert_eq!(
        enc(&t, Key::Character('x'), mods(false, false, true, false)),
        "\x1b[120;3u"
    );
    assert_eq!(
        enc(&t, Key::Tab, mods(false, true, false, false)),
        "\x1b[9;5u"
    );
    t.feed_bytes(b"\x1b[=8;2u\x1b[?u");
    assert_eq!(reply(&mut t), "\x1b[?9u");
    t.feed_bytes(b"\x1b[<2u\x1b[?u");
    assert_eq!(reply(&mut t), "\x1b[?0u");
}

#[test]
fn key_encoding_for_every_modifier_combination() {
    let s = |k, m| String::from_utf8(encode_key(k, m).unwrap()).unwrap();
    let all: Vec<(Modifiers, u32)> = (0..16u32)
        .map(|bits| {
            (
                mods(bits & 1 != 0, bits & 4 != 0, bits & 2 != 0, bits & 8 != 0),
                bits + 1,
            )
        })
        .collect();
    for (m, param) in &all {
        let plain = *param == 1;
        for (key, fin) in [
            (Key::ArrowUp, 'A'),
            (Key::ArrowDown, 'B'),
            (Key::ArrowRight, 'C'),
            (Key::ArrowLeft, 'D'),
            (Key::Home, 'H'),
            (Key::End, 'F'),
        ] {
            let want = if plain {
                format!("\x1b[{fin}")
            } else {
                format!("\x1b[1;{param}{fin}")
            };
            assert_eq!(s(key, *m), want);
        }
        for (key, n) in [
            (Key::PageUp, 5),
            (Key::PageDown, 6),
            (Key::Delete, 3),
            (Key::Character('\u{f727}'), 2),
        ] {
            let want = if plain {
                format!("\x1b[{n}~")
            } else {
                format!("\x1b[{n};{param}~")
            };
            assert_eq!(s(key, *m), want);
        }
        for (i, code) in [11, 12, 13, 14].iter().enumerate() {
            let _ = code;
            let f = ['P', 'Q', 'R', 'S'][i];
            let key = Key::Character(char::from_u32(0xf704 + i as u32).unwrap());
            let want = if plain {
                format!("\x1bO{f}")
            } else {
                format!("\x1b[1;{param}{f}")
            };
            assert_eq!(s(key, *m), want);
        }
        for (i, n) in [15, 17, 18, 19, 20, 21, 23, 24].iter().enumerate() {
            let key = Key::Character(char::from_u32(0xf708 + i as u32).unwrap());
            let want = if plain {
                format!("\x1b[{n}~")
            } else {
                format!("\x1b[{n};{param}~")
            };
            assert_eq!(s(key, *m), want);
        }
    }
    let mut app = term(5, 2, "\x1b[?1h");
    let e = |t: &mut TerminalState, k, m| String::from_utf8(t.encode_key(k, m).unwrap()).unwrap();
    assert_eq!(e(&mut app, Key::ArrowUp, NONE), "\x1bOA");
    assert_eq!(e(&mut app, Key::Home, NONE), "\x1bOH");
    assert_eq!(
        e(&mut app, Key::ArrowUp, mods(false, true, false, false)),
        "\x1b[1;5A"
    );
    assert_eq!(
        s(Key::Character('a'), mods(false, true, false, false)),
        "\x01"
    );
    assert_eq!(
        s(Key::Character('z'), mods(false, true, false, false)),
        "\x1a"
    );
    assert_eq!(
        s(Key::Character(' '), mods(false, true, false, false)),
        "\0"
    );
    assert_eq!(
        s(Key::Character('['), mods(false, true, false, false)),
        "\x1b"
    );
    assert_eq!(
        s(Key::Character('?'), mods(false, true, false, false)),
        "\x7f"
    );
    assert_eq!(
        s(Key::Character('x'), mods(false, false, true, false)),
        "\x1bx"
    );
    assert_eq!(
        s(Key::Character('a'), mods(false, true, true, false)),
        "\x1b\x01"
    );
    assert_eq!(s(Key::Backspace, NONE), "\x7f");
    assert_eq!(s(Key::Backspace, mods(false, true, false, false)), "\x08");
    assert_eq!(
        s(Key::Backspace, mods(false, false, true, false)),
        "\x1b\x7f"
    );
    assert_eq!(s(Key::Tab, mods(true, false, false, false)), "\x1b[Z");
    assert_eq!(s(Key::Enter, mods(false, false, true, false)), "\x1b\r");
    assert_eq!(s(Key::Escape, mods(false, false, true, false)), "\x1b\x1b");
    // Plain printable text arrives as text input, not as a key; Cmd shortcuts are not sent.
    assert!(encode_key(Key::Character('a'), NONE).is_some());
    assert!(encode_key(Key::Character('a'), mods(false, false, false, true)).is_none());
    assert!(encode_key(Key::Unknown, NONE).is_none());
}

#[test]
fn mouse_reports_follow_the_requested_mode_and_encoding() {
    let rep = |button, col, row, m, motion, release| MouseReport {
        button,
        col,
        row,
        modifiers: m,
        motion,
        release,
    };
    let press = rep(Some(0), 4, 2, NONE, false, false);
    let mut t = term(80, 24, "");
    assert!(t.encode_mouse(press).is_none());
    t.feed_bytes(b"\x1b[?1000h");
    assert_eq!(t.encode_mouse(press).unwrap(), [27, b'[', b'M', 32, 37, 35]);
    assert_eq!(
        t.encode_mouse(rep(Some(0), 4, 2, NONE, false, true))
            .unwrap(),
        [27, b'[', b'M', 35, 37, 35]
    );
    assert!(
        t.encode_mouse(rep(Some(0), 5, 2, NONE, true, false))
            .is_none()
    );
    assert_eq!(
        t.encode_mouse(rep(
            Some(0),
            4,
            2,
            mods(true, true, true, false),
            false,
            false
        ))
        .unwrap()[3],
        32 + 4 + 8 + 16
    );
    assert!(
        t.encode_mouse(rep(Some(0), 300, 2, NONE, false, false))
            .is_none()
    );
    t.feed_bytes(b"\x1b[?1006h");
    assert_eq!(t.encode_mouse(press).unwrap(), b"\x1b[<0;5;3M");
    assert_eq!(
        t.encode_mouse(rep(Some(0), 4, 2, NONE, false, true))
            .unwrap(),
        b"\x1b[<0;5;3m"
    );
    assert_eq!(
        t.encode_mouse(rep(Some(2), 300, 2, NONE, false, false))
            .unwrap(),
        b"\x1b[<2;301;3M"
    );
    assert_eq!(
        t.encode_mouse(rep(Some(64), 4, 2, NONE, false, false))
            .unwrap(),
        b"\x1b[<64;5;3M"
    );
    assert_eq!(
        t.encode_mouse(rep(Some(65), 4, 2, NONE, false, false))
            .unwrap(),
        b"\x1b[<65;5;3M"
    );
    t.feed_bytes(b"\x1b[?1002h");
    assert_eq!(
        t.encode_mouse(rep(Some(0), 5, 2, NONE, true, false))
            .unwrap(),
        b"\x1b[<32;6;3M"
    );
    assert!(t.encode_mouse(rep(None, 5, 2, NONE, true, false)).is_none());
    t.feed_bytes(b"\x1b[?1003h");
    assert_eq!(
        t.encode_mouse(rep(None, 5, 2, NONE, true, false)).unwrap(),
        b"\x1b[<35;6;3M"
    );
    t.feed_bytes(b"\x1b[?1003l\x1b[?1006l");
    assert!(t.encode_mouse(press).is_none());
}

#[test]
fn focus_paste_and_wheel_encoding() {
    let mut t = term(10, 3, "");
    assert!(t.encode_focus(true).is_none());
    t.feed_bytes(b"\x1b[?1004h");
    assert_eq!(t.encode_focus(true).unwrap(), b"\x1b[I");
    assert_eq!(t.encode_focus(false).unwrap(), b"\x1b[O");
    assert_eq!(t.encode_paste("a\r\nb\nc"), b"a\rb\rc");
    t.feed_bytes(b"\x1b[?2004h");
    assert_eq!(t.encode_paste("x\x1b[201~y"), b"\x1b[200~x[201~y\x1b[201~");
    assert!(t.encode_wheel_as_keys(true, 3).is_none());
    t.feed_bytes(b"\x1b[?1049h");
    assert_eq!(t.encode_wheel_as_keys(true, 2).unwrap(), b"\x1b[A\x1b[A");
    t.feed_bytes(b"\x1b[?1h");
    assert_eq!(t.encode_wheel_as_keys(false, 1).unwrap(), b"\x1bOB");
    t.feed_bytes(b"\x1b[?1007l");
    assert!(t.encode_wheel_as_keys(false, 1).is_none());
}

#[test]
fn reflow_rewraps_history_and_screen_and_tracks_the_cursor() {
    let mut t = term(10, 4, "0123456789ABCDEF\r\n");
    t.resize(5, 4);
    assert_eq!(lines(&t), ["56789", "ABCDE", "F", ""]);
    assert_eq!(t.history_line(0).as_deref(), Some("01234"));
    assert_eq!(t.cursor(), (0, 3));
    t.resize(20, 4);
    assert_eq!(t.scrollback_len(), 0);
    assert_eq!(lines(&t), ["0123456789ABCDEF", "", "", ""]);
    assert_eq!(t.cursor(), (0, 1));

    let mut t = term(10, 4, "hello wor");
    t.resize(5, 4);
    assert_eq!(lines(&t)[..2], ["hello", " wor"]);
    assert_eq!(t.cursor(), (4, 1));
    t.feed_bytes(b"ld");
    assert_eq!(t.all_text(), "hello world");
    t.resize(11, 4);
    assert_eq!(t.line_text(0), "hello world");

    // Wide characters never split across rows.
    let mut t = term(6, 3, "ab界cd");
    t.resize(3, 4);
    assert_eq!(t.all_text(), "ab界cd");
    for y in 0..t.rows() {
        let r = t.view_row(t.scrollback_len() + y);
        assert!(
            r.iter()
                .enumerate()
                .all(|(i, c)| c.width != 2 || r[i + 1].width == 0)
        );
    }
    // The alternate screen is cropped, not reflowed.
    let mut t = term(8, 3, "main\x1b[?1049hALTSCREEN");
    t.resize(4, 3);
    assert_eq!(t.line_text(0), "ALTS");
    t.feed_bytes(b"\x1b[?1049l");
    assert_eq!(t.all_text(), "main");
}

#[test]
fn scrollback_cap_is_configurable() {
    let mut t = TerminalState::new(10, 3);
    t.set_scrollback_limit(5);
    for i in 0..20 {
        t.feed_bytes(format!("{i}\r\n").as_bytes());
    }
    assert_eq!(t.scrollback_len(), 5);
    assert_eq!(t.history_line(0).as_deref(), Some("13"));
    t.set_scrollback_limit(2);
    assert_eq!(t.scrollback_len(), 2);
    t.set_scrollback_limit(0);
    t.feed_bytes(b"x\r\ny\r\nz\r\n");
    assert_eq!(t.scrollback_len(), 0);
    let mut t = TerminalState::new(10, 3);
    t.set_scrollback_limit(1_000_000);
    for _ in 0..5000 {
        t.feed_bytes(b"line\r\n");
    }
    assert_eq!(t.scrollback_len(), 5000 - 2);
}

#[test]
fn text_readers_join_soft_wraps() {
    let t = term(5, 3, "abcdefgh\r\nxyz");
    assert_eq!(t.screen_text(), "abcde\nfgh\nxyz");
    let mut t = TerminalState::new(5, 2);
    t.feed_bytes(b"one\r\ntwo\r\nthree\r\nfour");
    assert_eq!(t.scrollback_text(), "one\ntwo\n");
    assert_eq!(t.all_text(), "one\ntwo\nthree\nfour");
    assert_eq!(t.screen_text(), "three\nfour");
}

#[test]
fn search_finds_matches_across_history_case_and_wraps() {
    let t = term(20, 4, "foo bar\r\nbaz FOO\r\n");
    let m = t.search("foo", false);
    assert_eq!(
        m.iter().map(|m| (m.start, m.end)).collect::<Vec<_>>(),
        [((0, 0), (2, 0)), ((4, 1), (6, 1))]
    );
    assert_eq!(t.search("foo", true).len(), 1);
    assert!(t.search("", true).is_empty());
    let t = term(5, 3, "xxabcdefg");
    let m = t.search("cde", true);
    assert_eq!((m[0].start, m[0].end), ((4, 0), (1, 1)));
    assert!(m[0].contains(0, 1) && !m[0].contains(2, 1));
    let mut t = TerminalState::new(10, 2);
    t.feed_bytes(b"needle\r\n1\r\n2\r\n3");
    assert_eq!(t.search("needle", true)[0].start, (0, 0));
    assert_eq!(t.scrollback_len(), 2);
}

#[test]
fn word_line_and_block_selection() {
    use rusty_gui::terminal::Selection;
    let t = term(10, 4, "hello world foo/bar.rs\r\n  x");
    // "hello world " wraps at 10 columns: row 0 = "hello worl", row 1 = "d foo/bar.", row 2 = "rs".
    let w = Selection {
        anchor: (7, 0),
        head: (7, 0),
        kind: SelectionKind::Word,
    };
    assert_eq!(w.text(&t), "world");
    let sel = Selection {
        anchor: (2, 1),
        head: (2, 1),
        kind: SelectionKind::Word,
    };
    assert_eq!(sel.text(&t), "foo/bar.rs");
    let blank = Selection::new((0, 3), SelectionKind::Word);
    assert_eq!(blank.range(&t), ((0, 3), (1, 3)));
    let line = Selection::new((3, 1), SelectionKind::Line);
    assert_eq!(line.text(&t), "hello world foo/bar.rs");
    assert!(line.contains(&t, 0, 0) && line.contains(&t, 1, 2) && !line.contains(&t, 0, 3));
    let t = term(8, 4, "abcdefgh\r\nijklmnop\r\nqrstuvwx");
    let block = Selection {
        anchor: (1, 0),
        head: (3, 2),
        kind: SelectionKind::Block,
    };
    assert_eq!(block.text(&t), "bcd\njkl\nrst");
    assert!(block.contains(&t, 2, 1) && !block.contains(&t, 4, 1));
    let simple = Selection {
        anchor: (6, 0),
        head: (1, 1),
        kind: SelectionKind::Simple,
    };
    assert_eq!(simple.text(&t), "gh\nij");
}

#[test]
fn links_are_detected_in_text() {
    let t = term(
        80,
        6,
        concat!(
            "see https://example.com/a?b=1, and (https://x.org/p_(1)). ok\r\n",
            "error at src/main.rs:42:7 here\r\n",
            "open ./a.txt or /usr/bin/vim or ~/notes.md.\r\n",
            "mail foo@bar.com site example.com v1.2.3 www.rust-lang.org/learn!\r\n",
        ),
    );
    let at = |col, row| t.link_at(col, row);
    let l = at(10, 0).unwrap();
    assert_eq!(
        (l.kind, l.target.as_str()),
        (LinkKind::Url, "https://example.com/a?b=1")
    );
    assert_eq!((l.start, l.end), ((4, 0), (28, 0)));
    assert_eq!(at(40, 0).unwrap().target, "https://x.org/p_(1)");
    assert!(at(1, 0).is_none());
    let f = at(15, 1).unwrap();
    assert_eq!(
        (f.kind, f.target.as_str(), f.line, f.column),
        (LinkKind::File, "src/main.rs", Some(42), Some(7))
    );
    assert_eq!((f.start, f.end), ((9, 1), (24, 1)));
    assert_eq!(at(7, 2).unwrap().target, "./a.txt");
    assert_eq!(at(22, 2).unwrap().target, "/usr/bin/vim");
    assert_eq!(at(33, 2).unwrap().target, "~/notes.md");
    assert!(at(7, 3).is_none() && at(20, 3).is_none() && at(33, 3).is_none());
    let w = at(46, 3).unwrap();
    assert_eq!(
        (w.kind, w.target.as_str()),
        (LinkKind::Url, "https://www.rust-lang.org/learn")
    );
    // A URL that wraps across rows is one link.
    let t = term(12, 3, "go https://example.com/long/path now");
    let l = t.link_at(2, 1).unwrap();
    assert_eq!(
        (l.target.as_str(), l.start, l.end),
        ("https://example.com/long/path", (3, 0), (7, 2))
    );
}

#[test]
fn damage_is_tracked_per_row() {
    let mut t = TerminalState::new(10, 6);
    assert_eq!(t.take_damage(), Some(0..=5));
    assert_eq!(t.take_damage(), None);
    t.feed_bytes(b"\x1b[3;1Hx");
    assert!(t.has_damage());
    assert_eq!(t.take_damage(), Some(2..=2));
    t.feed_bytes(b"\x1b[2;1Ha\x1b[5;1Hb");
    assert_eq!(t.take_damage(), Some(1..=4));
    t.feed_bytes(b"\x1b[6;1H\n");
    assert_eq!(t.take_damage(), Some(0..=5));
    t.feed_bytes(b"\x1b[H");
    assert_eq!(t.take_damage(), None);
}

#[test]
fn malformed_input_never_panics() {
    let mut t = TerminalState::new(7, 3);
    let mut seed = 0x1234_5678u32;
    let mut bytes = Vec::new();
    for _ in 0..200_000 {
        seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
        bytes.push((seed >> 24) as u8);
    }
    for chunk in bytes.chunks(97) {
        t.feed_bytes(chunk);
        t.take_responses();
        t.take_events();
    }
    t.resize(3, 2);
    t.resize(30, 10);
    t.feed_bytes(b"\x1b[999999;999999H\x1b[999999999@\x1b[999999999L\x1b[999999999S\x1b[1;1;1;1;1;1;1;1;1;1;1;1;1;1;1;1;1;1;1;1;1;1;1;1;1;1;1;1;1;1;1;1;1;1;1;1;1m");
    let _ = t.serialize();
    let _ = t.search("a", false);
    let _ = t.link_at(0, 0);
}

#[test]
fn decrqss_reports_sgr_margins_and_cursor_style_and_rejects_unknown() {
    let mut t = term(
        20,
        10,
        "\x1b[1;3;38;2;1;2;3;44m\x1b[3;7r\x1b[5 q\x1bP$qm\x1b\\\x1bP$qr\x1b\\\x1bP$q q\x1b\\\x1bP$qz\x1b\\",
    );
    assert_eq!(
        reply(&mut t),
        "\x1bP1$r0;1;3;38;2;1;2;3;44m\x1b\\\x1bP1$r3;7r\x1b\\\x1bP1$r5 q\x1b\\\x1bP0$r\x1b\\"
    );
    // A split request still answers, and an oversized payload is dropped without a reply.
    let mut t = TerminalState::new(10, 4);
    t.feed_bytes(b"\x1bP$");
    t.feed_bytes(b"qm\x1b");
    t.feed_bytes(b"\\");
    assert_eq!(reply(&mut t), "\x1bP1$r0m\x1b\\");
    t.feed_bytes(format!("\x1bP{}\x1b\\ok", "x".repeat(200)).as_bytes());
    assert_eq!(reply(&mut t), "");
    assert_eq!(t.line_text(0), "ok");
}

#[test]
fn platform_function_and_insert_characters_encode_for_the_pty() {
    // The platform layers (see tests/platform_backends.rs) map F1-F12 and Insert to these.
    assert_eq!(
        encode_key(Key::Character('\u{f704}'), NONE).unwrap(),
        b"\x1bOP"
    );
    assert_eq!(
        encode_key(Key::Character('\u{f70f}'), NONE).unwrap(),
        b"\x1b[24~"
    );
    assert_eq!(
        encode_key(Key::Character('\u{f727}'), NONE).unwrap(),
        b"\x1b[2~"
    );
    assert_eq!(
        encode_key(Key::Character('\u{f708}'), mods(true, false, false, false)).unwrap(),
        b"\x1b[15;2~"
    );
}

#[test]
fn application_keypad_mode_changes_only_keypad_keys() {
    let mut t = term(20, 5, "");
    let pad = |t: &TerminalState, c: char| t.encode_key_at(Key::Character(c), NONE, true).unwrap();
    // Numeric keypad (DECKPNM, the default) sends what the keys print.
    assert_eq!(pad(&t, '5'), b"5");
    assert_eq!(t.encode_key_at(Key::Enter, NONE, true).unwrap(), b"\r");
    t.feed_bytes(b"\x1b=");
    for (c, f) in [
        ('0', 'p'),
        ('1', 'q'),
        ('5', 'u'),
        ('9', 'y'),
        ('.', 'n'),
        (',', 'l'),
        ('+', 'k'),
        ('-', 'm'),
        ('*', 'j'),
        ('/', 'o'),
        ('=', 'X'),
    ] {
        assert_eq!(pad(&t, c), format!("\x1bO{f}").into_bytes(), "keypad {c}");
        // The same character from the main block is still text.
        assert_eq!(
            t.encode_key_at(Key::Character(c), NONE, false).unwrap(),
            c.to_string().into_bytes()
        );
    }
    assert_eq!(t.encode_key_at(Key::Enter, NONE, true).unwrap(), b"\x1bOM");
    assert_eq!(t.encode_key_at(Key::Enter, NONE, false).unwrap(), b"\r");
    assert_eq!(
        t.encode_key_at(Key::Enter, mods(true, false, false, false), true)
            .unwrap(),
        b"\x1bO2M"
    );
    assert_eq!(
        t.encode_key_at(Key::Character('5'), mods(false, true, false, false), true)
            .unwrap(),
        b"\x1bO5u"
    );
    // Navigation keys from the keypad keep their cursor sequences.
    assert_eq!(
        t.encode_key_at(Key::ArrowUp, NONE, true).unwrap(),
        b"\x1b[A"
    );
    // DECSET 66 and DECKPNM switch it off again; the plain API is the main block.
    t.feed_bytes(b"\x1b>");
    assert_eq!(pad(&t, '5'), b"5");
    t.feed_bytes(b"\x1b[?66h");
    assert_eq!(pad(&t, '5'), b"\x1bOu");
    assert_eq!(t.encode_key(Key::Character('5'), NONE).unwrap(), b"5");
}

#[test]
fn mouse_utf8_1005_and_urxvt_1015_encodings() {
    let rep = |col, row, release| MouseReport {
        button: Some(0),
        col,
        row,
        modifiers: NONE,
        motion: false,
        release,
    };
    let mut t = term(300, 24, "\x1b[?1000h\x1b[?1005h");
    // Small coordinates are identical to the legacy bytes.
    assert_eq!(
        t.encode_mouse(rep(4, 2, false)).unwrap(),
        [27, b'[', b'M', 32, 37, 35]
    );
    // Past 222 the fields become two-byte UTF-8 characters instead of being dropped.
    let far = t.encode_mouse(rep(299, 2, false)).unwrap();
    let mut want = b"\x1b[M ".to_vec();
    want.extend_from_slice(char::from_u32(299 + 33).unwrap().to_string().as_bytes());
    want.push(35);
    assert_eq!(far, want);
    assert_eq!(
        t.encode_mouse(rep(4, 2, true)).unwrap(),
        [27, b'[', b'M', 35, 37, 35]
    );
    assert!(t.encode_mouse(rep(3000, 2, false)).is_none());
    t.feed_bytes(b"\x1b[?1015h");
    // Setting urxvt replaces UTF-8; the report is decimal and releases are button 3.
    assert_eq!(
        t.encode_mouse(rep(299, 2, false)).unwrap(),
        b"\x1b[32;300;3M"
    );
    assert_eq!(
        t.encode_mouse(rep(299, 2, true)).unwrap(),
        b"\x1b[35;300;3M"
    );
    t.feed_bytes(b"\x1b[?1006h");
    assert_eq!(
        t.encode_mouse(rep(299, 2, false)).unwrap(),
        b"\x1b[<0;300;3M"
    );
    // DECRQM tracks whichever encoding is active.
    t.feed_bytes(b"\x1b[?1005$p\x1b[?1015$p\x1b[?1006$p");
    assert_eq!(reply(&mut t), "\x1b[?1005;2$y\x1b[?1015;2$y\x1b[?1006;1$y");
    t.feed_bytes(b"\x1b[?1006l\x1b[?1005h");
    t.feed_bytes(b"\x1b[?1005$p");
    assert_eq!(reply(&mut t), "\x1b[?1005;1$y");
    t.feed_bytes(b"\x1b[?1005l\x1b[?1005$p");
    assert_eq!(reply(&mut t), "\x1b[?1005;2$y");
}

#[test]
fn output_after_a_resize_keeps_the_last_character_of_a_full_row() {
    for text in ["abcd", "ab界"] {
        for cols in [8, 4, 2] {
            let mut t = term(4, 3, text);
            t.resize(cols, 4);
            t.feed_bytes(b"!");
            assert_eq!(t.all_text(), format!("{text}!"), "{cols} columns");
        }
    }
}
