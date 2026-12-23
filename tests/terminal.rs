//! Streaming terminal, PTY lifecycle, painting and host integration.
use rusty_gui::clipboard::{Clipboard, MemoryClipboard};
use rusty_gui::platform::headless::HeadlessHost;
use rusty_gui::terminal::{CursorStyle, MemoryPty, Pty, TermColor, TerminalState, encode_key};
use rusty_gui::widgets::terminal::{Terminal, cell_colors};
use rusty_gui::{Event, Key, Modifiers, MouseButton, Point, Theme, Widget};

#[test]
fn chunks_do_not_change_unicode_controls_titles_or_rendition() {
    let input = "Hi\rA\t界🙂\x08!\x07\x1b]0;log α\x1b\\\x1b[2;2H\x1b[1;2;3;4;7;31;104mX\x1b[22;23;24;27;38;5;211;48;2;3;4;5mY\x1b[0mZ";
    for split in 0..=input.len() {
        let mut t = TerminalState::new(16, 4);
        let (a, b) = input.as_bytes().split_at(split);
        t.feed_bytes(a);
        t.feed_bytes(b);
        assert_eq!(t.title(), Some("log α"));
        assert_eq!(t.line_text(0), "Ai      界 !");
        assert_eq!(t.bell_count(), 1);
        let x = t.cell(1, 1).unwrap();
        assert_eq!((x.fg, x.bg), (TermColor::Ansi(1), TermColor::Ansi(12)));
        assert!(
            x.flags.bold && x.flags.dim && x.flags.italic && x.flags.underline && x.flags.inverse
        );
        let y = t.cell(2, 1).unwrap();
        assert_eq!(
            (y.fg, y.bg),
            (TermColor::Indexed(211), TermColor::Rgb(3, 4, 5))
        );
        assert_eq!(y.flags, Default::default());
        assert_eq!(t.cell(3, 1).unwrap().fg, TermColor::Default);
        t.feed_bytes(b"\x1b]2;other\x07");
        assert_eq!(t.title(), Some("other"));
    }
}

#[test]
fn motion_erase_insert_delete_and_saved_cursor() {
    let mut t = TerminalState::new(8, 4);
    t.feed_bytes(b"abcd\x1b[2D\x1b[@x\x1b[P\x1b[s\x1b[4;8f!\x1b[u");
    assert_eq!(t.line_text(0), "abxd");
    assert_eq!(t.cursor(), (3, 0));
    t.feed_bytes(b"\x1b[2B\x1b[AX\x1b[2Cz\x1b[E2\x1b[F1\x1b[4G\x1b[1K");
    assert_eq!(t.line_text(1), "      z");
    t.feed_bytes(b"\x1b[L");
    assert_eq!(t.line_text(2), "      z");
    t.feed_bytes(b"\x1b[M\x1b[K");
    assert_eq!(t.line_text(1), "");
    assert_eq!(t.line_text(2), "2");
    t.feed_bytes(b"\x1b[J");
    assert_eq!(t.line_text(2), "");
    t.feed_bytes(b"\x1b[1J");
    assert_eq!(t.line_text(0), "");
    t.feed_bytes(b"ok\x1b[2J");
    assert_eq!(t.line_text(1), "");
}

#[test]
fn margins_wrap_history_selection_and_alternate_resize() {
    let mut t = TerminalState::new(4, 4);
    t.feed_bytes(b"abcd\r\nb\r\nc\r\nd\x1b[2;3r\x1b[3;1H\nx");
    assert_eq!(t.selected_text((0, 3), (1, 0)), "bcd\nc\nx\nd");
    t.feed_bytes(b"\x1b[T");
    assert_eq!(t.line_text(2), "c");
    t.feed_bytes(b"\x1b[S");
    assert_eq!(t.line_text(1), "c");
    assert_eq!(t.scrollback_len(), 0);
    t.feed_bytes(b"\x1b[r\x1b[4;2H\x1b[?25l\x1b[?2004h\x1b[5 q\x1b[?1049h");
    assert!(!t.cursor_visible());
    assert!(t.bracketed_paste());
    assert_eq!(t.cursor_style(), CursorStyle::Bar);
    assert!(t.is_alternate());
    t.feed_bytes(b"12345\r\nx\r\ny\r\nz");
    assert_eq!(t.scrollback_len(), 0);
    t.resize(6, 5);
    t.feed_bytes(b"\x1b[?1049l\x1b[?25h\x1b[?2004l");
    assert_eq!(t.line_text(0), "abcd");
    assert_eq!(t.cursor(), (1, 3));
    assert!(t.cursor_visible() && !t.bracketed_paste());
    t.feed_bytes(b"\x1b[5;1H");
    for i in 0..3000 {
        t.feed_bytes(format!("{i}\r\n").as_bytes());
    }
    assert_eq!(t.scrollback_len(), 2000);
    assert_eq!(t.history_line(0).as_deref(), Some("996"));
    t.resize(0, 0);
    t.feed_bytes(b"\x1b[9999999999999999P\x1b[S\x1b[T!x");
    assert_eq!(t.line_text(0), "x");
}

#[test]
fn invalid_and_oversized_strings_recover_without_leaking_payload() {
    let mut t = TerminalState::new(20, 2);
    t.feed_bytes(b"\xc3A\x1b]0;");
    t.feed_bytes(&[b'x'; 65536]);
    t.feed_bytes(b"\x07ok\x1b[38;2;1;2;3;48;5;200m#");
    assert_eq!(t.title(), None);
    assert_eq!(t.line_text(0), "�Aok#");
    let c = t.cell(4, 0).unwrap();
    assert_eq!(
        (c.fg, c.bg),
        (TermColor::Rgb(1, 2, 3), TermColor::Indexed(200))
    );
}

#[test]
fn keys_and_loopback() -> std::io::Result<()> {
    let mut p = MemoryPty::default();
    p.resize(80, 24)?;
    for (key, seq) in [
        (Key::ArrowUp, "\x1b[A"),
        (Key::ArrowDown, "\x1b[B"),
        (Key::ArrowRight, "\x1b[C"),
        (Key::ArrowLeft, "\x1b[D"),
        (Key::Home, "\x1b[H"),
        (Key::End, "\x1b[F"),
        (Key::PageUp, "\x1b[5~"),
        (Key::PageDown, "\x1b[6~"),
        (Key::Backspace, "\x7f"),
        (Key::Delete, "\x1b[3~"),
        (Key::Enter, "\r"),
        (Key::Tab, "\t"),
        (Key::Escape, "\x1b"),
    ] {
        p.write_all(&encode_key(key, Modifiers::default()).unwrap())?;
        assert_eq!(p.try_read(), seq.as_bytes());
        assert!(p.try_read().is_empty());
    }
    for key in b'a'..=b'z' {
        assert_eq!(
            encode_key(
                Key::Character(char::from(key)),
                Modifiers {
                    ctrl: true,
                    ..Default::default()
                }
            ),
            Some(vec![key - 96])
        );
    }
    Ok(())
}

#[cfg(unix)]
mod unix {
    use super::*;
    use rusty_gui::terminal::PosixPty;
    use std::time::{Duration, Instant};

    fn drain(pty: &mut PosixPty, needle: &str) -> String {
        let start = Instant::now();
        let mut out = Vec::new();
        while start.elapsed() < Duration::from_secs(5) {
            out.extend(pty.try_read());
            if String::from_utf8_lossy(&out).contains(needle) {
                break;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        String::from_utf8_lossy(&out).into_owned()
    }
    #[test]
    fn shell_output_and_exit() -> std::io::Result<()> {
        let mut p = PosixPty::spawn("/bin/sh", &["-c", "printf 'hello-pty\n'"], 80, 24)?;
        assert!(drain(&mut p, "hello-pty").contains("hello-pty"));
        let start = Instant::now();
        while p.is_alive() && start.elapsed() < Duration::from_secs(3) {
            std::thread::yield_now();
        }
        assert!(!p.is_alive());
        assert!(PosixPty::spawn("/no/such/program", &[], 80, 24).is_err());
        Ok(())
    }

    fn drop_and_check_reaped(pty: PosixPty, output: &str) -> std::io::Result<()> {
        let pid = output
            .lines()
            .find_map(|line| line.strip_prefix("pid="))
            .and_then(|id| id.parse::<u32>().ok())
            .ok_or_else(|| std::io::Error::other("child did not announce its PID"))?;
        let (send, recv) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            drop(pty);
            let _ = send.send(());
        });
        recv.recv_timeout(Duration::from_secs(2))
            .map_err(|_| std::io::Error::other("PTY shutdown stalled"))?;
        // Signal zero checks existence, including unreaped zombies.
        let status = std::process::Command::new("kill")
            .args(["-0", &pid.to_string()])
            .output()?;
        assert!(!status.status.success(), "PTY child {pid} still exists");
        Ok(())
    }

    #[test]
    fn drop_allows_hangup_handler_to_finish() -> std::io::Result<()> {
        let nonce = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir =
            std::env::temp_dir().join(format!("rusty-gui-pty-{}-{nonce}", std::process::id()));
        std::fs::create_dir(&dir)?;
        let marker = dir.join("hangup");
        let mut p = PosixPty::spawn(
            "/bin/sh",
            &[
                "-c",
                r#"trap 'echo done > "$1"; exit' HUP; echo pid=$$; echo ready; while :; do :; done"#,
                "sh",
                marker.to_str().unwrap(),
            ],
            80,
            24,
        )?;
        let output = drain(&mut p, "ready");
        drop_and_check_reaped(p, &output)?;
        let result = std::fs::read_to_string(&marker);
        std::fs::remove_dir_all(dir)?;
        assert_eq!(result?, "done\n");
        Ok(())
    }

    #[test]
    fn drop_reaps_child_ignoring_hangup() -> std::io::Result<()> {
        let mut p = PosixPty::spawn(
            "/bin/sh",
            &["-c", "trap '' HUP; echo pid=$$; echo ready; exec sleep 10"],
            80,
            24,
        )?;
        let output = drain(&mut p, "ready");
        drop_and_check_reaped(p, &output)
    }

    #[test]
    fn controlling_tty_input_resize_and_forced_drop() -> std::io::Result<()> {
        let mut p = PosixPty::spawn(
            "/bin/sh",
            &[
                "-c",
                "test -t 0 && stty size </dev/tty; read line; stty size; trap '' HUP; echo pid=$$; echo got-$line; while :; do echo more; done",
            ],
            80,
            24,
        )?;
        assert!(drain(&mut p, "24 80").contains("24 80"));
        p.resize(100, 40)?;
        p.write_all(b"ping\n")?;
        let output = drain(&mut p, "got-ping");
        assert!(
            output.contains("40 100") && output.contains("got-ping"),
            "{output}"
        );
        drop_and_check_reaped(p, &output)
    }
}

fn key(c: char, meta: bool) -> Event {
    Event::KeyDown {
        keypad: false,
        key: Key::Character(c),
        modifiers: Modifiers {
            meta,
            ctrl: !meta,
            ..Default::default()
        },
    }
}
fn down(pos: Point) -> Event {
    Event::PointerDown {
        pos,
        button: MouseButton::Left,
        modifiers: Modifiers::default(),
    }
}
#[test]
fn interaction_and_contrast_matrix() {
    for theme in [Theme::default_dark(), Theme::default_light()] {
        for compact in [false, true] {
            let widget = Terminal::new().with_clipboard(MemoryClipboard::new());
            let mut h = HeadlessHost::new(
                widget,
                theme.clone(),
                if compact { 340 } else { 640 },
                240,
                2.,
                compact,
            );
            assert!(h.audit().is_empty());
            h.widget.feed_bytes(b"hello world\x1b[?2004h");
            let a = h.widget.cell_rect(0, 0).center();
            let b = h.widget.cell_rect(4, 0).center();
            assert!(!h.dispatch(&key('c', false)).handled);
            assert!(h.dispatch(&Event::PointerMove(a)).needs_repaint);
            assert!(h.dispatch(&down(a)).request_focus);
            assert!(h.widget.is_pressed() && h.is_tick_armed());
            assert!(!h.context().is_focus_visible(h.widget.id()));
            h.dispatch(&Event::PointerMove(b));
            h.dispatch(&Event::PointerUp {
                pos: b,
                button: MouseButton::Left,
                modifiers: Modifiers::default(),
            });
            assert_eq!(h.widget.selected_text(), "hello");
            assert!(!h.widget.is_pressed());
            h.dispatch(&key('c', cfg!(target_os = "macos")));
            h.dispatch(&key('v', true));
            h.dispatch(&key('c', false));
            h.dispatch(&Event::TextInput("é".into()));
            assert_eq!(
                h.widget.take_input(),
                "\x1b[200~hello\x1b[201~\x03é".as_bytes()
            );
            assert!(h.step_tick(550.).unwrap().needs_repaint);
            h.theme.motion.reduced = true;
            assert!(!h.step_tick(550.).unwrap().request_tick);
            h.widget.feed_bytes(&b"output\r\n".repeat(100));
            assert!(
                h.dispatch(&Event::Scroll {
                    pos: a,
                    delta_x: 0.,
                    delta_y: -80.,
                    modifiers: Modifiers::default()
                })
                .handled
            );
            assert!(h.widget.scroll_offset() > 0);
            h.render();
            h.dispatch(&Event::TextInput("x".into()));
            assert_eq!(h.widget.scroll_offset(), 0);
            assert!(h.audit().is_empty());
            h.widget.set_disabled(true);
            assert!(!h.dispatch(&down(a)).handled);
            assert!(!h.dispatch(&key('v', false)).handled);
            assert!(h.audit().is_empty());
        }
        for n in 0..=255 {
            let mut cell = rusty_gui::terminal::Cell {
                fg: TermColor::Indexed(n),
                bg: TermColor::Rgb(n, 128, 100),
                ..Default::default()
            };
            cell.flags.inverse = n % 2 == 0;
            cell.flags.dim = n % 3 == 0;
            let (fg, bg) = cell_colors(&cell, &theme);
            assert!(fg.contrast_ratio(bg) >= 4.5);
        }
    }
}

#[test]
fn shrinking_while_alternate_preserves_displaced_primary_lines() {
    let mut t = TerminalState::new(8, 4);
    t.feed_bytes(b"one\r\ntwo\r\nthree\r\nfour\x1b[?1049h");
    t.resize(8, 2);
    assert_eq!(t.scrollback_len(), 0);
    t.feed_bytes(b"\x1b[?1049l");
    assert_eq!(t.history_line(0).as_deref(), Some("one"));
    assert_eq!(t.history_line(1).as_deref(), Some("two"));
    assert_eq!(t.line_text(0), "three");
    assert_eq!(t.line_text(1), "four");
}

#[test]
fn focus_pixels_and_adjacent_backgrounds_are_solid() {
    let theme = Theme::default_dark();
    let mut h = HeadlessHost::new(Terminal::new(), theme.clone(), 500, 200, 2., false);
    let bounds = h.layout().bounds;
    h.widget
        .feed_bytes(b"\x1b[48;2;240;210;50m                    \x1b[0m");
    let a = h.widget.cell_rect(0, 0).center();
    let b = h.widget.cell_rect(19, 0).center();
    let img = h.render();
    for x in (a.x * 2.) as u32..(b.x * 2.) as u32 {
        assert_eq!(
            img.pixel(x, (a.y * 2.) as u32),
            rusty_gui::Color::rgb(240, 210, 50)
        );
    }
    let ring_x = ((bounds.x - theme.focus_offset - theme.focus_width / 2.) * 2.) as u32;
    let y = (bounds.center().y * 2.) as u32;
    let tab = Event::KeyDown {
        keypad: false,
        key: Key::Tab,
        modifiers: Modifiers::default(),
    };
    assert!(h.dispatch(&tab).request_focus);
    assert_eq!(h.render().pixel(ring_x, y), theme.palette.focus);
    h.dispatch(&down(a));
    let img = h.render();
    assert_eq!(img.pixel(ring_x, y), theme.palette.bg);
    assert_eq!(
        img.pixel((bounds.x * 2.) as u32 + 1, y),
        theme.palette.focus
    );
    h.dispatch(&Event::FocusLost);
    assert!(!h.widget.is_pressed());
    assert!(!h.is_tick_armed());
}

#[test]
fn keyboard_selection_history_and_loopback() {
    let mut h = HeadlessHost::new(
        Terminal::new()
            .with_pty(MemoryPty::default())
            .with_clipboard(MemoryClipboard::new()),
        Theme::default_light(),
        450,
        200,
        2.,
        false,
    );
    h.layout();
    h.focused = Some(h.widget.id());
    let shifted = |key| Event::KeyDown {
        keypad: false,
        key,
        modifiers: Modifiers {
            shift: true,
            ..Default::default()
        },
    };
    h.widget.feed_bytes(b"abc");
    for _ in 0..3 {
        h.dispatch(&shifted(Key::ArrowLeft));
    }
    assert_eq!(h.widget.selected_text(), "abc");
    h.dispatch(&key('c', true));
    h.dispatch(&key('v', cfg!(target_os = "macos")));
    assert_eq!(h.widget.state().line_text(0), "abcabc");
    h.widget.feed_bytes(&b"\r\nxyz".repeat(35));
    h.dispatch(&shifted(Key::Home));
    let old = h.widget.scroll_offset();
    assert!(old > 0);
    h.widget.feed_bytes(b"\r\nnext");
    assert_eq!(h.widget.scroll_offset(), old + 1);
    h.dispatch(&shifted(Key::PageDown));
    assert!(h.widget.scroll_offset() < old);
    h.dispatch(&shifted(Key::End));
    assert_eq!(h.widget.scroll_offset(), 0);
    h.dispatch(&Event::Ime(rusty_gui::ImeEvent::Commit {
        text: "é".into(),
        replacement: None,
    }));
    assert_eq!(
        h.widget.state().line_text(h.widget.state().rows() - 1),
        "nexté"
    );
}

#[cfg(unix)]
#[test]
fn concurrent_child_sessions_keep_distinct_output_and_reap() {
    use rusty_gui::terminal::PosixPty;
    std::thread::scope(|scope| {
        for i in 0..6 {
            scope.spawn(move || {
                let mut p = PosixPty::spawn(
                    "/bin/sh",
                    &["-c", "printf '%s' \"$1\"; exit 2", "sh", &i.to_string()],
                    80,
                    24,
                )
                .unwrap();
                let mut data = Vec::new();
                let start = std::time::Instant::now();
                while p.needs_poll() {
                    data.extend(p.try_read());
                    assert!(start.elapsed() < std::time::Duration::from_secs(5));
                    std::thread::yield_now();
                }
                data.extend(p.try_read());
                assert_eq!(data, i.to_string().as_bytes());
                assert!(!p.is_alive());
            });
        }
    });
}

#[test]
fn attaching_a_transport_matches_the_current_grid_even_without_a_resize() {
    use std::cell::Cell;
    use std::rc::Rc;
    struct RecordedSize(Rc<Cell<(usize, usize)>>);
    impl Pty for RecordedSize {
        fn resize(&mut self, cols: usize, rows: usize) -> std::io::Result<()> {
            self.0.set((cols, rows));
            Ok(())
        }
        fn try_read(&mut self) -> Vec<u8> {
            Vec::new()
        }
        fn write_all(&mut self, _: &[u8]) -> std::io::Result<()> {
            Ok(())
        }
        fn is_alive(&mut self) -> bool {
            false
        }
    }
    let size = Rc::new(Cell::new((0, 0)));
    let mut h = HeadlessHost::new(Terminal::new(), Theme::default_dark(), 560, 260, 2., false);
    h.layout();
    h.widget = h.widget.with_pty(RecordedSize(size.clone()));
    h.layout();
    assert_eq!(
        size.get(),
        (h.widget.state().cols(), h.widget.state().rows())
    );
    h.width = 380;
    h.layout();
    assert_eq!(
        size.get(),
        (h.widget.state().cols(), h.widget.state().rows())
    );
}

/// Each system has one key that copies and pastes, and the program gets the other one.
#[test]
fn control_belongs_to_the_program_where_command_copies_and_pastes() {
    let mac = cfg!(target_os = "macos");
    let mut clipboard = MemoryClipboard::new();
    clipboard.write_text("pasted").unwrap();
    let widget = Terminal::new().with_clipboard(clipboard);
    let mut h = HeadlessHost::new(widget, Theme::default_dark(), 640, 240, 2., false);
    h.layout();
    let a = h.widget.cell_rect(0, 0).center();
    h.dispatch(&down(a));
    h.dispatch(&Event::PointerUp {
        pos: a,
        button: MouseButton::Left,
        modifiers: Modifiers::default(),
    });
    let mut sent = |key, ctrl, shift, meta| {
        h.dispatch(&Event::KeyDown {
            key,
            modifiers: Modifiers {
                ctrl,
                shift,
                meta,
                ..Default::default()
            },
            keypad: false,
        });
        String::from_utf8(h.widget.take_input()).unwrap()
    };
    let v = Key::Character('v');
    assert_eq!(
        sent(v, true, false, false),
        if mac { "\x16" } else { "pasted" }
    );
    assert_eq!(sent(v, false, false, true), "pasted");
    if !mac {
        assert_eq!(sent(Key::INSERT, false, true, false), "pasted");
        // Nothing is selected, and a copy must not end the program.
        assert_eq!(sent(Key::Character('C'), true, true, false), "");
    }
    assert_eq!(sent(Key::Character('c'), true, false, false), "\x03");
}
