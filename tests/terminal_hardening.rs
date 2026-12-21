//! Hostile output, snapshots and input: the emulator and widget stay bounded and correct.
use rusty_gui::platform::headless::HeadlessHost;
use rusty_gui::terminal::{
    Cell, ClipboardAccess, LinkKind, Pty, SelectionKind, Snapshot, TermEvent, TerminalState,
};
use rusty_gui::widgets::terminal::Terminal;
use rusty_gui::{Event, Modifiers, MouseButton, Point, Theme, Widget};
use std::cell::RefCell;
use std::rc::Rc;
use std::time::{Duration, Instant};

fn term(cols: usize, rows: usize, bytes: &[u8]) -> TerminalState {
    let mut t = TerminalState::new(cols, rows);
    t.feed_bytes(bytes);
    t
}

/// Every wide cell is followed by its spacer and every spacer follows a wide cell.
fn assert_widths(t: &TerminalState) {
    for y in 0..t.scrollback_len() + t.rows() {
        let row = t.view_row(y);
        assert_eq!(row.len(), t.cols());
        for (x, c) in row.iter().enumerate() {
            match c.width {
                2 => assert_eq!(row.get(x + 1).map(|c| c.width), Some(0), "row {y} col {x}"),
                0 => assert!(x > 0 && row[x - 1].width == 2, "row {y} col {x}"),
                _ => (),
            }
        }
    }
}

/// Every row with its wrap flag, and the cursor.
type Shown = (Vec<(Vec<Cell>, bool)>, (usize, usize));

fn text_of(t: &TerminalState) -> Shown {
    let rows = (0..t.scrollback_len() + t.rows())
        .map(|y| (t.view_row(y).to_vec(), t.row_wraps(y)))
        .collect();
    (rows, t.cursor())
}

#[test]
fn working_directory_reports_cannot_panic_or_smuggle_controls() {
    let t = term(20, 3, "\x1b]7;file:///%€\x07".as_bytes());
    assert_eq!(t.cwd(), Some("/%€"));
    let t = term(20, 3, "\x1b]7;file:///%a€\x07".as_bytes());
    assert_eq!(t.cwd(), Some("/%a€"));
    for bad in ["%00", "%0A", "%1B", "%C2%9B"] {
        let t = term(20, 3, format!("\x1b]7;file:///tmp/{bad}x\x07").as_bytes());
        assert_eq!(t.cwd(), None, "{bad}");
    }
    let t = term(20, 3, b"\x1b]7;file://build.example.com/srv\x07");
    assert_eq!(
        (t.cwd(), t.cwd_host()),
        (Some("/srv"), Some("build.example.com"))
    );
    let restored = TerminalState::restore(&t.serialize(), 100);
    assert_eq!(restored.cwd_host(), Some("build.example.com"));
    let t = term(20, 3, b"\x1b]7;file://localhost/srv\x07");
    assert_eq!(t.cwd_host(), None);
}

#[test]
fn pasted_control_characters_are_removed_in_both_modes() {
    let controls: String = (0u32..0xa0)
        .filter_map(char::from_u32)
        .filter(|c| c.is_control())
        .collect();
    let text = format!("a{controls}b");
    let mut t = TerminalState::new(10, 2);
    // Tab, then the line feed and carriage return in code point order.
    assert_eq!(t.encode_paste(&text), b"a\t\r\rb");
    t.feed_bytes(b"\x1b[?2004h");
    assert_eq!(t.encode_paste(&text), b"\x1b[200~a\t\n\rb\x1b[201~");
    assert_eq!(t.encode_paste("ls\x03\nrm"), b"\x1b[200~ls\nrm\x1b[201~");
}

#[test]
fn c1_controls_are_neither_stored_nor_kept_in_strings() {
    let c1: String = (0x80u32..0xa0).filter_map(char::from_u32).collect();
    let bytes = format!("a{c1}b\x1b]2;t{c1}u\x07\x1b]8;;https://example.com/{c1}\x07c");
    let t = term(20, 2, bytes.as_bytes());
    assert_eq!(t.line_text(0), "abc");
    assert_eq!(t.title(), Some("tu"));
    let cell = t.cell(2, 0).copied().unwrap_or_default();
    assert_eq!(t.hyperlink(&cell), Some("https://example.com/"));
}

#[test]
fn origin_mode_with_a_cursor_above_the_margins_does_not_underflow() {
    let mut t = term(20, 20, b"\x1b[?6h\x1b7\x1b[5;10r\x1b8\x1b[6n");
    assert_eq!(t.take_responses(), b"\x1b[1;1R");
    assert_eq!(t.cursor(), (0, 4), "restored inside the margins");
    let _ = t.serialize();
}

#[test]
fn one_column_resizes_keep_wide_characters_whole() {
    for bytes in ["中", "a中b中", "中中中\x1b[?1049h中"] {
        let mut t = term(6, 3, bytes.as_bytes());
        for cols in [1, 4, 1, 2] {
            t.resize(cols, 3);
            assert_widths(&t);
            t.feed_bytes("x中".as_bytes());
            assert_widths(&t);
        }
    }
}

#[test]
fn overwriting_a_spacer_does_not_orphan_the_next_wide_character() {
    let t = term(8, 2, "中国\x1b[1;2Ha".as_bytes());
    assert_widths(&t);
    assert_eq!(t.line_text(0), " a国");
    for bytes in [
        "中国\x1b[4h\x1b[1;2Ha",
        "a中国中\x1b[4h\x1b[1;1H国",
        "☺中\x1b[1;2H\u{fe0f}",
    ] {
        assert_widths(&term(8, 2, bytes.as_bytes()));
    }
}

#[test]
fn a_joiner_does_not_swallow_text_after_the_cursor_moves() {
    let t = term(10, 3, "👨\u{200d}\r\nH".as_bytes());
    assert_eq!(t.line_text(1), "H");
    let t = term(10, 3, "a\u{200d}H".as_bytes());
    assert_eq!(t.line_text(0), "a\u{200d}H");
}

#[test]
fn a_frame_that_ends_and_restarts_in_one_chunk_is_logged_once() {
    let mut a = term(20, 4, b"\x1b[?2026h");
    a.feed_bytes(b"A\x1b[?2026lB\x1b[?2026hC");
    let mut b = TerminalState::restore(&a.serialize(), 100);
    a.feed_bytes(b"\x1b[?2026l");
    b.feed_bytes(b"\x1b[?2026l");
    assert_eq!(a.line_text(0), "ABC");
    assert_eq!(b.line_text(0), "ABC");
}

#[test]
fn a_wrap_followed_by_a_blank_row_survives_a_snapshot() {
    let mut bytes = "x".repeat(81).into_bytes();
    bytes.extend_from_slice(b"\x1b[2K\r\nnext");
    let a = term(80, 5, &bytes);
    let b = TerminalState::restore(&a.serialize(), 100);
    assert_eq!(text_of(&a), text_of(&b));
    // The padding left by a wide character that no longer follows.
    let a = term(5, 3, "abcd中\x1b[2K".as_bytes());
    let b = TerminalState::restore(&a.serialize(), 100);
    assert_eq!(a.row_wraps(0), b.row_wraps(0));
    assert_eq!(text_of(&a).1, text_of(&b).1);
}

#[test]
fn snapshots_resume_a_sequence_split_at_every_byte() {
    let input = "ab\x1b[31;4:3m中\x1b]2;title\x1b\\\x1b]8;;https://example.com/\x07é\
                 \x1b[?25l\x1bP$qm\x1b\\\x1b(0q\x1b(B\x1b_hidden\x1b\\z"
        .as_bytes();
    let mut whole = term(20, 4, input);
    let expected = (text_of(&whole), whole.title().map(str::to_string));
    whole.take_responses();
    for split in 0..=input.len() {
        let first = term(20, 4, &input[..split]);
        let mut second = TerminalState::restore(&first.serialize(), 100);
        second.feed_bytes(&input[split..]);
        assert_eq!(text_of(&second).0, expected.0.0, "split at {split}");
        assert_eq!(second.cursor(), expected.0.1, "split at {split}");
        assert_eq!(second.title(), expected.1.as_deref(), "split at {split}");
    }
}

#[test]
fn snapshots_keep_the_saved_cursor() {
    let mut a = term(20, 5, b"\x1b[3;4H\x1b[32m\x1b7\x1b[H\x1b[0mtop");
    let mut b = TerminalState::restore(&a.serialize(), 100);
    a.feed_bytes(b"\x1b8x");
    b.feed_bytes(b"\x1b8x");
    assert_eq!(text_of(&a), text_of(&b));
}

#[test]
fn oversized_snapshots_and_sizes_are_refused_or_clamped() {
    let huge = Snapshot {
        cols: usize::MAX,
        rows: usize::MAX,
        data: b"x".to_vec(),
    };
    assert!(TerminalState::try_restore(&huge, 100).is_err());
    let blank = TerminalState::restore(&huge, 100);
    assert!(blank.cols() <= 4096 && blank.cols() * blank.rows() <= 1 << 21);
    let mut t = TerminalState::new(usize::MAX, usize::MAX);
    assert!(t.cols() * t.rows() <= 1 << 21);
    t.resize(usize::MAX, 2);
    assert_eq!((t.cols(), t.rows()), (4096, 2));
    assert!(
        format!("{huge:?}").contains("data_len: 1"),
        "no stream bytes"
    );
}

#[test]
fn clipboard_contents_stay_out_of_replies_and_logs_when_too_large() {
    let mut t = TerminalState::new(10, 2);
    t.set_clipboard_access(ClipboardAccess::ReadWrite);
    t.reply_clipboard(&"x".repeat(100 * 1024));
    assert_eq!(t.take_responses(), b"\x1b]52;c;\x1b\\");
    let text = format!("{:?}", TermEvent::ClipboardWrite("s3cret".into()));
    assert!(!text.contains("s3cret"), "{text}");
}

#[test]
fn hovering_a_huge_token_is_quick_and_links_say_whether_they_are_web_safe() {
    let mut bytes = b"http://x".to_vec();
    bytes.extend(std::iter::repeat_n(b')', 160_000));
    let t = term(80, 24, &bytes);
    let started = Instant::now();
    assert_eq!(t.link_at(0, 0), None);
    let _ = t.word_bounds((0, 0));
    assert!(started.elapsed() < Duration::from_secs(5));

    let t = term(80, 3, b"...");
    assert_eq!(t.link_at(0, 0), None);

    let t = term(
        80,
        3,
        b"https://example.com/a) \x1b]8;;file:///etc/hosts\x07f\x1b]8;;\x07",
    );
    let web = t.link_at(0, 0);
    assert!(web.as_ref().is_some_and(|l| l.is_safe_web_link()));
    assert_eq!(
        web.map(|l| l.target),
        Some("https://example.com/a".to_string())
    );
    let file = t.link_at(23, 0);
    assert!(file.is_some_and(|l| {
        l.kind == LinkKind::Url && l.target == "file:///etc/hosts" && !l.is_safe_web_link()
    }));
}

#[derive(Clone, Default)]
struct Wire(Rc<RefCell<Vec<u8>>>);
impl Wire {
    fn push(&self, bytes: &[u8]) {
        self.0.borrow_mut().extend_from_slice(bytes);
    }
}
impl Pty for Wire {
    fn try_read(&mut self) -> Vec<u8> {
        std::mem::take(&mut *self.0.borrow_mut())
    }
    fn write_all(&mut self, _: &[u8]) -> std::io::Result<()> {
        Ok(())
    }
    fn resize(&mut self, _: usize, _: usize) -> std::io::Result<()> {
        Ok(())
    }
    fn is_alive(&mut self) -> bool {
        true
    }
    fn needs_poll(&mut self) -> bool {
        false
    }
}

fn host() -> (HeadlessHost<Terminal>, Wire) {
    let pty = Wire::default();
    let widget = Terminal::new().with_pty(pty.clone());
    let mut h = HeadlessHost::new(widget, Theme::default_dark(), 600, 240, 2., false);
    h.layout();
    h.focused = Some(h.widget.id());
    (h, pty)
}

#[test]
fn output_is_still_drained_while_the_window_is_in_the_background() {
    let (mut h, pty) = host();
    h.dispatch(&Event::FocusLost);
    pty.push(b"built");
    h.dispatch(&Event::Wake);
    assert_eq!(h.widget.state().line_text(0), "built");
}

#[test]
fn a_frame_finished_before_the_next_one_began_is_repainted() {
    let (mut h, pty) = host();
    h.dispatch(&Event::Wake);
    pty.push(b"\x1b[?2026h");
    h.dispatch(&Event::Wake);
    pty.push(b"done\x1b[?2026l\x1b[?2026h");
    assert!(h.dispatch(&Event::Wake).needs_repaint);
}

#[test]
fn only_the_latest_title_waits_for_the_host() {
    let (mut h, pty) = host();
    for i in 0..10_000 {
        pty.push(format!("\x1b]2;{i}\x07").as_bytes());
        h.dispatch(&Event::Wake);
    }
    assert_eq!(h.widget.take_events(), [TermEvent::Title("9999".into())]);
}

fn press(pos: Point) -> Event {
    Event::PointerDown {
        pos,
        button: MouseButton::Left,
        modifiers: Modifiers::default(),
    }
}

#[test]
fn a_press_on_the_far_edge_belongs_to_the_neighbour() {
    let (mut h, _) = host();
    // The headless host insets the widget by 24: its right edge is at 576.
    assert!(!h.dispatch(&press(Point::new(576., 100.))).request_focus);
    assert!(!h.widget.is_pressed());
    assert!(h.dispatch(&press(Point::new(24., 24.))).request_focus);
}

#[test]
fn clearing_the_selection_mid_auto_scroll_stops_the_ticks() {
    let (mut h, pty) = host();
    pty.push("line\r\n".repeat(100).as_bytes());
    h.dispatch(&Event::Wake);
    h.dispatch(&press(Point::new(40., 100.)));
    h.dispatch(&Event::PointerMove(Point::new(40., -20.)));
    assert!(h.widget.wants_tick());
    h.widget.clear_selection();
    assert!(!h.widget.wants_tick());
}

#[test]
fn painting_a_word_selection_on_a_long_line_stays_quick() {
    let (mut h, pty) = host();
    pty.push("a".repeat(150_000).as_bytes());
    h.dispatch(&Event::Wake);
    let at = h.widget.cell_rect(2, 2).center();
    h.dispatch(&Event::MultiClick {
        pos: at,
        button: MouseButton::Left,
        count: 2,
        modifiers: Modifiers::default(),
    });
    assert_eq!(
        h.widget.selection().map(|s| s.kind),
        Some(SelectionKind::Word)
    );
    h.widget.set_search("a", true);
    let started = Instant::now();
    let _ = h.render();
    assert!(started.elapsed() < Duration::from_secs(20));
}
