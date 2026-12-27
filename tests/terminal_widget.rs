//! The terminal widget: mouse reporting, selection, search, links, IME, replies, clipboard,
//! synchronized output, damage-driven repainting and the four-mode layout audit.
use rusty_gui::clipboard::Clipboard;
use rusty_gui::error::ClipboardError;
use rusty_gui::input::CursorIcon;
use rusty_gui::platform::headless::HeadlessHost;
use rusty_gui::terminal::{ClipboardAccess, LinkKind, Pty, SelectionKind, TermEvent};
use rusty_gui::widgets::terminal::{Terminal, TerminalShell, ansi_palette};
use rusty_gui::{Event, ImeEvent, Key, Modifiers, MouseButton, Point, Theme, Widget};
use std::cell::RefCell;
use std::rc::Rc;

#[derive(Default)]
struct Wire {
    sent: Vec<u8>,
    incoming: Vec<u8>,
    size: (usize, usize),
}
#[derive(Clone, Default)]
struct Rec(Rc<RefCell<Wire>>);
impl Pty for Rec {
    fn try_read(&mut self) -> Vec<u8> {
        std::mem::take(&mut self.0.borrow_mut().incoming)
    }
    fn write_all(&mut self, bytes: &[u8]) -> std::io::Result<()> {
        self.0.borrow_mut().sent.extend_from_slice(bytes);
        Ok(())
    }
    fn resize(&mut self, cols: usize, rows: usize) -> std::io::Result<()> {
        self.0.borrow_mut().size = (cols, rows);
        Ok(())
    }
    fn is_alive(&mut self) -> bool {
        true
    }
    fn needs_poll(&mut self) -> bool {
        false
    }
}
impl Rec {
    fn take(&self) -> String {
        String::from_utf8(std::mem::take(&mut self.0.borrow_mut().sent))
            .unwrap_or_else(|e| panic!("invalid terminal UTF-8: {e}"))
    }
    fn push(&self, bytes: &[u8]) {
        self.0.borrow_mut().incoming.extend_from_slice(bytes);
    }
}

#[derive(Clone, Default)]
struct Shared(Rc<RefCell<Option<String>>>);
impl Clipboard for Shared {
    fn read_text(&mut self) -> Result<Option<String>, ClipboardError> {
        Ok(self.0.borrow().clone())
    }
    fn write_text(&mut self, text: &str) -> Result<(), ClipboardError> {
        *self.0.borrow_mut() = Some(text.to_string());
        Ok(())
    }
}

const NONE: Modifiers = Modifiers {
    shift: false,
    ctrl: false,
    alt: false,
    meta: false,
};
fn host(theme: Theme, compact: bool) -> (HeadlessHost<Terminal>, Rec, Shared) {
    let (pty, clip) = (Rec::default(), Shared::default());
    let term = Terminal::new()
        .with_pty(pty.clone())
        .with_clipboard(clip.clone());
    let mut h = HeadlessHost::new(
        term,
        theme,
        if compact { 520 } else { 700 },
        300,
        2.,
        compact,
    );
    h.layout();
    h.focused = Some(h.widget.id());
    (h, pty, clip)
}
fn at(h: &HeadlessHost<Terminal>, col: usize, row: usize) -> Point {
    h.widget.cell_rect(col, row).center()
}
fn down(p: Point, button: MouseButton, modifiers: Modifiers) -> Event {
    Event::PointerDown {
        pos: p,
        button,
        modifiers,
    }
}
fn up(p: Point, button: MouseButton, modifiers: Modifiers) -> Event {
    Event::PointerUp {
        pos: p,
        button,
        modifiers,
    }
}
/// Feed through the transport as a real child would, then let the widget poll it.
fn output(h: &mut HeadlessHost<Terminal>, pty: &Rec, bytes: &[u8]) {
    pty.push(bytes);
    h.dispatch(&Event::Tick { dt_ms: 16. });
}

const TUI: &str = concat!(
    "\x1b[?1049h\x1b[2J\x1b[H",
    "\x1b[1;36m htop \x1b[0m \x1b[32m|||||||\x1b[0m\x1b[90m|||||\x1b[0m 41.2%\r\n",
    "┌──────────┬────────────┐\r\n",
    "│ \x1b[7m PID  \x1b[0m   │ \x1b[1mCOMMAND\x1b[0m    │\r\n",
    "├──────────┼────────────┤\r\n",
    "│ 4242     │ \x1b[3mcargo\x1b[0m test  │\r\n",
    "│ 4243     │ 日本語 🙂   │\r\n",
    "╞══════════╧════════════╡\r\n",
    "└─ ░▒▓█ ▀▄ ▌▐ ─────────┘\r\n",
    "\x1b[24;1H\x1b[30;46mF1\x1b[0m\x1b[7mHelp \x1b[0m\x1b[38;5;208m F10 \x1b[0m\x1b[4munder\x1b[0m \x1b[9mstrike\x1b[0m"
);

#[test]
fn four_mode_audit_and_pixels_of_a_tui_fixture() {
    for theme in [Theme::default_dark(), Theme::default_light()] {
        for compact in [false, true] {
            let (mut h, pty, _) = host(theme.clone(), compact);
            output(&mut h, &pty, TUI.as_bytes());
            assert!(
                h.audit().is_empty(),
                "audit {:?} compact={compact}",
                theme.mode
            );
            let img = h.render();
            // Box-drawing runs are seamless: ink at both cell edges of a horizontal rule.
            let rule = h.widget.cell_rect(1, 1);
            let paper = theme.palette.surface_sunken;
            let x = (rule.center().x * 2.) as u32;
            let rows: Vec<u32> = ((rule.y * 2.) as u32..(rule.bottom() * 2.) as u32)
                .filter(|&y| img.pixel(x, y) != paper)
                .collect();
            assert!(!rows.is_empty(), "rule is drawn");
            let ink = img.pixel(x, rows[0]);
            for col in 1..9 {
                let r = h.widget.cell_rect(col, 1);
                for px in [
                    (r.x * 2.).ceil() as u32,
                    (r.right() * 2.).floor() as u32 - 1,
                ] {
                    for &y in &rows {
                        assert_eq!(img.pixel(px, y), ink, "gap in rule at col {col}");
                    }
                }
            }
            // Reverse-video text uses the foreground as its paper.
            let rev = h.widget.cell_rect(3, 2);
            assert_ne!(
                img.pixel((rev.x * 2. + 1.) as u32, (rev.y * 2. + 1.) as u32),
                theme.palette.surface_sunken
            );
        }
    }
}

#[test]
fn pointer_events_are_reported_when_the_program_asks() {
    let (mut h, pty, _) = host(Theme::default_dark(), false);
    output(&mut h, &pty, b"hello world\x1b[?1000h\x1b[?1006h");
    pty.take();
    let p = at(&h, 4, 2);
    assert!(h.dispatch(&down(p, MouseButton::Left, NONE)).request_focus);
    assert_eq!(pty.take(), "\x1b[<0;5;3M");
    assert!(!h.widget.is_pressed(), "reporting replaces selection");
    h.dispatch(&up(p, MouseButton::Left, NONE));
    assert_eq!(pty.take(), "\x1b[<0;5;3m");
    h.dispatch(&down(p, MouseButton::Right, NONE));
    h.dispatch(&up(p, MouseButton::Right, NONE));
    assert_eq!(pty.take(), "\x1b[<2;5;3M\x1b[<2;5;3m");
    h.dispatch(&Event::Scroll {
        pos: p,
        delta_x: 0.,
        delta_y: -40.,
        modifiers: NONE,
    });
    assert!(pty.take().starts_with("\x1b[<64;5;3M"));
    h.dispatch(&Event::Scroll {
        pos: p,
        delta_x: 0.,
        delta_y: 40.,
        modifiers: NONE,
    });
    assert!(pty.take().starts_with("\x1b[<65;5;3M"));
    // Motion only with 1002 + a button, or 1003.
    h.dispatch(&Event::PointerMove(at(&h, 6, 2)));
    assert_eq!(pty.take(), "");
    output(&mut h, &pty, b"\x1b[?1003h");
    h.dispatch(&Event::PointerMove(at(&h, 7, 2)));
    assert_eq!(pty.take(), "\x1b[<35;8;3M");
    output(&mut h, &pty, b"\x1b[?1003l\x1b[?1002h");
    h.dispatch(&down(p, MouseButton::Left, NONE));
    pty.take();
    h.dispatch(&Event::PointerMove(at(&h, 9, 2)));
    assert_eq!(pty.take(), "\x1b[<32;10;3M");
    h.dispatch(&up(at(&h, 9, 2), MouseButton::Left, NONE));
    pty.take();
    // Shift bypasses reporting and selects.
    let shift = Modifiers {
        shift: true,
        ..NONE
    };
    h.dispatch(&down(at(&h, 0, 0), MouseButton::Left, shift));
    h.dispatch(&Event::PointerMove(at(&h, 4, 0)));
    h.dispatch(&up(at(&h, 4, 0), MouseButton::Left, shift));
    assert_eq!(h.widget.selected_text(), "hello");
    assert_eq!(pty.take(), "");
}

#[test]
fn alternate_screen_wheel_sends_cursor_keys_and_scrollback_scrolls_otherwise() {
    let (mut h, pty, _) = host(Theme::default_dark(), false);
    output(&mut h, &pty, "line\r\n".repeat(80).as_bytes());
    let p = at(&h, 2, 2);
    assert!(
        h.dispatch(&Event::Scroll {
            pos: p,
            delta_x: 0.,
            delta_y: -60.,
            modifiers: NONE
        })
        .handled
    );
    assert!(h.widget.scroll_offset() > 0);
    assert_eq!(pty.take(), "");
    output(&mut h, &pty, b"\x1b[?1049h");
    assert_eq!(h.widget.scroll_offset(), 0);
    h.dispatch(&Event::Scroll {
        pos: p,
        delta_x: 0.,
        delta_y: -40.,
        modifiers: NONE,
    });
    assert!(pty.take().starts_with("\x1b[A"));
    h.dispatch(&Event::Scroll {
        pos: p,
        delta_x: 0.,
        delta_y: 40.,
        modifiers: NONE,
    });
    assert!(pty.take().starts_with("\x1b[B"));
}

#[test]
fn modified_link_presses_respect_selection_and_mouse_reporting() {
    for theme in [Theme::default_dark(), Theme::default_light()] {
        for compact in [false, true] {
            let (mut h, pty, _) = host(theme.clone(), compact);
            output(
                &mut h,
                &pty,
                b"\x1b]8;;https://example.com\x07docs\x1b]8;;\x07 text",
            );
            assert!(h.audit().is_empty());
            let link = at(&h, 1, 0);
            let text = at(&h, 6, 0);
            let ctrl = Modifiers { ctrl: true, ..NONE };
            let meta = Modifiers { meta: true, ..NONE };

            for mods in [ctrl, meta] {
                assert!(
                    h.dispatch(&down(link, MouseButton::Left, mods))
                        .request_focus
                );
                assert!(!h.widget.is_pressed());
                let links = h.widget.take_link_activations();
                assert_eq!(links.len(), 1);
                assert_eq!(links[0].target, "https://example.com");
                h.dispatch(&up(link, MouseButton::Left, mods));
                assert!(h.widget.take_link_activations().is_empty());
            }

            for (point, mods) in [(link, NONE), (text, ctrl), (text, meta)] {
                h.dispatch(&down(point, MouseButton::Left, mods));
                assert!(h.widget.is_pressed(), "expected a selection drag");
                h.dispatch(&up(point, MouseButton::Left, mods));
            }
            h.dispatch(&down(link, MouseButton::Right, ctrl));
            h.dispatch(&up(link, MouseButton::Right, ctrl));
            assert!(h.widget.take_link_activations().is_empty());
            assert_eq!(pty.take(), "");

            // When the program requests mouse input it owns modified clicks too.
            output(&mut h, &pty, b"\x1b[?1000h\x1b[?1006h");
            h.dispatch(&down(link, MouseButton::Left, ctrl));
            h.dispatch(&up(link, MouseButton::Left, ctrl));
            assert_eq!(pty.take(), "\x1b[<16;2;1M\x1b[<16;2;1m");
            assert!(h.widget.take_link_activations().is_empty());
        }
    }
}

#[test]
fn double_triple_alt_click_selection_and_link_activation() {
    let (mut h, pty, clip) = host(Theme::default_dark(), false);
    output(
        &mut h,
        &pty,
        b"hello world foo/bar.rs:12\r\nsecond line here\r\nsee https://example.com/x ok",
    );
    let multi = |p, count| Event::MultiClick {
        pos: p,
        button: MouseButton::Left,
        count,
        modifiers: NONE,
    };
    h.dispatch(&down(at(&h, 7, 0), MouseButton::Left, NONE));
    h.dispatch(&multi(at(&h, 7, 0), 2));
    assert_eq!(h.widget.selected_text(), "world");
    assert_eq!(h.widget.selection().unwrap().kind, SelectionKind::Word);
    h.dispatch(&up(at(&h, 7, 0), MouseButton::Left, NONE));
    h.dispatch(&down(at(&h, 3, 1), MouseButton::Left, NONE));
    h.dispatch(&multi(at(&h, 3, 1), 3));
    assert_eq!(h.widget.selected_text(), "second line here");
    h.dispatch(&up(at(&h, 3, 1), MouseButton::Left, NONE));
    // Alt-drag selects a block.
    let alt = Modifiers { alt: true, ..NONE };
    h.dispatch(&down(at(&h, 0, 0), MouseButton::Left, alt));
    h.dispatch(&Event::PointerMove(at(&h, 4, 1)));
    h.dispatch(&up(at(&h, 4, 1), MouseButton::Left, alt));
    assert_eq!(h.widget.selected_text(), "hello\nsecon");
    // Copy puts the selection on the clipboard.
    h.dispatch(&Event::KeyDown {
        keypad: false,
        key: Key::Character('c'),
        modifiers: Modifiers { meta: true, ..NONE },
    });
    assert_eq!(clip.0.borrow().as_deref(), Some("hello\nsecon"));
    // Hovering a link shows the pointing hand; Ctrl-click activates without selecting.
    let link = at(&h, 8, 2);
    h.dispatch(&Event::PointerMove(link));
    assert_eq!(h.cursor(), CursorIcon::Pointer);
    h.dispatch(&Event::PointerMove(at(&h, 0, 2)));
    assert_eq!(h.cursor(), CursorIcon::Text);
    let ctrl = Modifiers { ctrl: true, ..NONE };
    h.dispatch(&down(link, MouseButton::Left, ctrl));
    h.dispatch(&up(link, MouseButton::Left, ctrl));
    let acts = h.widget.take_link_activations();
    assert_eq!(
        (acts[0].kind, acts[0].target.as_str()),
        (LinkKind::Url, "https://example.com/x")
    );
    let file = at(&h, 14, 0);
    h.dispatch(&down(file, MouseButton::Left, ctrl));
    let acts = h.widget.take_link_activations();
    assert_eq!(
        (acts[0].target.as_str(), acts[0].line),
        ("foo/bar.rs", Some(12))
    );
    assert_eq!(pty.take(), "");
}

#[test]
fn search_highlights_and_scrolls_to_matches() {
    let theme = Theme::default_dark();
    let (mut h, pty, _) = host(theme.clone(), false);
    let mut text = String::new();
    for i in 0..60 {
        text.push_str(&format!(
            "row {i}{}\r\n",
            if i % 20 == 5 { " needle" } else { "" }
        ));
    }
    output(&mut h, &pty, text.as_bytes());
    assert_eq!(h.widget.set_search("NEEDLE", false), 3);
    assert_eq!(h.widget.search_count(), 3);
    let current = h.widget.search_current().unwrap();
    let top = h.widget.state().scrollback_len() - h.widget.scroll_offset();
    assert!(
        (top..top + h.widget.state().rows()).contains(&current.start.1),
        "current match is on screen"
    );
    let img = h.render();
    let row = current.start.1 - top;
    let r = h.widget.cell_rect(current.start.0, row);
    assert_eq!(
        img.pixel((r.x * 2. + 1.) as u32, (r.y * 2. + 1.) as u32),
        theme.palette.accent
    );
    let first = h.widget.search_current().unwrap();
    h.widget.search_next();
    assert_ne!(h.widget.search_current().unwrap(), first);
    h.widget.search_prev();
    assert_eq!(h.widget.search_current().unwrap(), first);
    assert_eq!(h.widget.set_search("needle", true), 3);
    assert_eq!(h.widget.set_search("zzz", true), 0);
    assert!(h.widget.search_current().is_none());
    h.widget.clear_search();
    assert_eq!(h.widget.search_count(), 0);
}

#[test]
fn ime_composition_focus_reports_and_paste() {
    let (mut h, pty, _) = host(Theme::default_dark(), false);
    output(&mut h, &pty, b"\x1b[?1004h\x1b[?2004h$ ");
    pty.take();
    assert_eq!(
        h.widget.ime_cursor_rect(&h.context()),
        Some(h.widget.cell_rect(2, 0))
    );
    h.dispatch(&Event::Ime(ImeEvent::Start));
    h.dispatch(&Event::Ime(ImeEvent::Preedit {
        text: "にほ".into(),
        selection: None,
        replacement: None,
    }));
    assert_eq!(pty.take(), "", "preedit is not sent");
    let img = h.render();
    let r = h.widget.cell_rect(2, 0);
    assert_ne!(
        img.pixel((r.x * 2. + 2.) as u32, (r.y * 2. + 2.) as u32),
        Theme::default_dark().palette.surface_sunken
    );
    h.dispatch(&Event::Ime(ImeEvent::Commit {
        text: "日本".into(),
        replacement: None,
    }));
    assert_eq!(pty.take(), "日本");
    h.dispatch(&Event::FocusLost);
    assert_eq!(pty.take(), "\x1b[O");
    h.dispatch(&Event::FocusGained);
    assert_eq!(pty.take(), "\x1b[I");
    h.widget.paste("a\x1b[201~b");
    assert_eq!(pty.take(), "\x1b[200~a[201~b\x1b[201~");
}

#[test]
fn queries_clipboard_requests_and_events_flow_through_the_widget() {
    let (mut h, pty, clip) = host(Theme::default_dark(), false);
    output(
        &mut h,
        &pty,
        b"\x1b[c\x1b[6n\x1b]0;build\x07\x1b]7;file://h/srv/app\x07\x07\x1b]52;c;aGVsbG8=\x07",
    );
    assert_eq!(pty.take(), "\x1b[?62;22c\x1b[1;1R");
    assert_eq!(
        h.widget.take_events(),
        [
            TermEvent::Title("build".into()),
            TermEvent::Cwd("/srv/app".into()),
            TermEvent::Bell
        ]
    );
    assert_eq!(*clip.0.borrow(), None, "OSC 52 is denied by default");

    let (pty2, clip2) = (Rec::default(), Shared::default());
    *clip2.0.borrow_mut() = Some("pasted".into());
    let term = Terminal::new()
        .with_pty(pty2.clone())
        .with_clipboard(clip2.clone())
        .with_clipboard_access(ClipboardAccess::ReadWrite);
    let mut h = HeadlessHost::new(term, Theme::default_dark(), 600, 240, 2., false);
    h.layout();
    pty2.push(b"\x1b]52;c;aGVsbG8=\x07\x1b]52;c;?\x07");
    h.dispatch(&Event::Tick { dt_ms: 16. });
    assert_eq!(clip2.0.borrow().as_deref(), Some("hello"));
    assert_eq!(pty2.take(), "\x1b]52;c;aGVsbG8=\x1b\\");
}

#[test]
fn synchronized_output_holds_back_paint_and_repaints_on_release() {
    let theme = Theme::default_dark();
    let (mut h, pty, _) = host(theme.clone(), false);
    output(&mut h, &pty, b"\x1b[1;1H\x1b[48;2;250;0;0m  \x1b[0m");
    let r = h.widget.cell_rect(0, 0);
    let red = (r.x * 2. + 1.) as u32;
    let y = (r.y * 2. + 1.) as u32;
    assert_eq!(h.render().pixel(red, y), rusty_gui::Color::rgb(250, 0, 0));
    pty.push(b"\x1b[?2026h\x1b[1;1H\x1b[2K");
    let resp = h.dispatch(&Event::Tick { dt_ms: 16. });
    assert!(
        !resp.needs_repaint && resp.request_tick,
        "frame is held back, watchdog keeps ticking"
    );
    assert!(h.widget.wants_tick());
    assert_eq!(
        h.render().pixel(red, y),
        rusty_gui::Color::rgb(250, 0, 0),
        "old frame still painted"
    );
    let resp = h.dispatch(&Event::Tick { dt_ms: 1100. });
    assert!(resp.needs_repaint);
    assert_ne!(h.render().pixel(red, y), rusty_gui::Color::rgb(250, 0, 0));
    assert!(!h.widget.wants_tick());
    // An explicit reset repaints immediately.
    pty.push(b"\x1b[?2026h\x1b[1;1Hx");
    h.dispatch(&Event::Tick { dt_ms: 16. });
    pty.push(b"\x1b[?2026l");
    assert!(h.dispatch(&Event::Tick { dt_ms: 16. }).needs_repaint);
}

#[test]
fn only_changed_output_repaints_and_idle_windows_stop_ticking() {
    let (mut h, pty, _) = host(Theme::default_dark(), false);
    h.focused = None;
    let idle = h.dispatch(&Event::Tick { dt_ms: 16. });
    assert!(!idle.needs_repaint && !idle.request_tick);
    pty.push(b"x");
    assert!(h.dispatch(&Event::Wake).needs_repaint);
    assert!(!h.dispatch(&Event::Wake).needs_repaint);
}

#[test]
fn layout_resizes_the_transport_and_reflows() {
    let (mut h, pty, _) = host(Theme::default_dark(), false);
    let (cols, rows) = (h.widget.state().cols(), h.widget.state().rows());
    assert_eq!(pty.0.borrow().size, (cols, rows));
    output(&mut h, &pty, "0123456789".repeat(12).as_bytes());
    assert!(cols < 120);
    h.width = 380;
    h.layout();
    let state = h.widget.state();
    assert!(state.cols() < cols);
    assert_eq!(state.all_text(), "0123456789".repeat(12));
    assert_eq!(pty.0.borrow().size, (state.cols(), state.rows()));
}

#[test]
fn keys_use_the_programs_modes() {
    let (mut h, pty, _) = host(Theme::default_dark(), false);
    let key = |k, m| Event::KeyDown {
        keypad: false,
        key: k,
        modifiers: m,
    };
    h.dispatch(&key(Key::ArrowUp, NONE));
    assert_eq!(pty.take(), "\x1b[A");
    output(&mut h, &pty, b"\x1b[?1h\x1b[>1u");
    h.dispatch(&key(Key::ArrowUp, NONE));
    h.dispatch(&key(Key::Escape, NONE));
    h.dispatch(&key(
        Key::Enter,
        Modifiers {
            shift: true,
            ..NONE
        },
    ));
    h.dispatch(&key(Key::Character('\u{f705}'), NONE));
    assert_eq!(pty.take(), "\x1bOA\x1b[27u\x1b[13;2u\x1bOQ");
}

#[test]
fn theme_palette_and_font_are_exposed_and_reported() {
    for theme in [Theme::default_dark(), Theme::default_light()] {
        let ansi = ansi_palette(&theme);
        assert_eq!(ansi[1], theme.palette.danger);
        assert_eq!(ansi[2], theme.palette.success);
        for pair in ansi.windows(2) {
            assert_ne!(pair[0], pair[1]);
        }
        let (mut h, pty, _) = host(theme.clone(), false);
        output(&mut h, &pty, b"\x1b]4;1;?\x07\x1b]11;?\x07");
        let d = theme.palette.danger;
        let b = theme.palette.surface_sunken;
        let want = format!(
            "\x1b]4;1;rgb:{0:02x}{0:02x}/{1:02x}{1:02x}/{2:02x}{2:02x}\x07\x1b]11;rgb:{3:02x}{3:02x}/{4:02x}{4:02x}/{5:02x}{5:02x}\x07",
            d.r, d.g, d.b, b.r, b.g, b.b
        );
        assert_eq!(pty.take(), want);
    }
    let t = Terminal::new();
    assert_eq!(
        t.font_family(),
        rusty_gui::font::family_name(rusty_gui::font::FontRole::Mono)
    );
}

#[test]
fn widget_snapshot_restores_for_reattach() {
    let (mut h, pty, _) = host(Theme::default_dark(), false);
    output(
        &mut h,
        &pty,
        "\x1b]2;job\x07history\r\n".repeat(60).as_bytes(),
    );
    output(&mut h, &pty, TUI.as_bytes());
    let snap = h.widget.serialize();
    let (mut h2, _, _) = host(Theme::default_dark(), false);
    h2.widget.restore(&snap);
    assert_eq!(
        h2.widget.state().screen_text(),
        h.widget.state().screen_text()
    );
    assert_eq!(h2.widget.state().title(), Some("job"));
    assert!(h2.widget.state().is_alternate());
    assert_eq!(h.render().width, h2.render().width);
}

#[test]
fn reduced_motion_and_disabled_state() {
    let (mut h, pty, _) = host(Theme::default_dark(), false);
    h.theme.motion.reduced = true;
    h.dispatch(&Event::FocusGained);
    let r = h.dispatch(&Event::Tick { dt_ms: 600. });
    assert!(!r.request_tick, "no blink ticks when motion is reduced");
    h.widget.set_disabled(true);
    assert!(
        !h.dispatch(&down(at(&h, 1, 1), MouseButton::Left, NONE))
            .handled
    );
    output(&mut h, &pty, b"still shows output");
    assert_eq!(h.widget.state().line_text(0), "still shows output");
}

#[test]
fn keypad_keys_follow_application_keypad_mode() {
    let (mut h, pty, _) = host(Theme::default_dark(), false);
    let key = |k, keypad| Event::KeyDown {
        key: k,
        modifiers: NONE,
        keypad,
    };
    h.dispatch(&key(Key::Character('5'), true));
    h.dispatch(&key(Key::Enter, true));
    assert_eq!(pty.take(), "5\r");
    output(&mut h, &pty, b"\x1b=");
    h.dispatch(&key(Key::Character('5'), true));
    h.dispatch(&key(Key::Enter, true));
    h.dispatch(&key(Key::Character('5'), false));
    h.dispatch(&key(Key::Enter, false));
    assert_eq!(pty.take(), "\x1bOu\x1bOM5\r");
    output(&mut h, &pty, b"\x1b>");
    h.dispatch(&key(Key::Enter, true));
    assert_eq!(pty.take(), "\r");
}

#[test]
fn public_boxdraw_fills_quadrants_and_full_blocks_edge_to_edge() {
    use rusty_gui::widgets::terminal::boxdraw;
    use rusty_gui::{Canvas, Color, Pixmap, Rect};
    let mut pixmap = Pixmap::new(20, 20, 2.);
    let ink = Color::rgb(255, 0, 0);
    let paper = Color::rgb(0, 0, 0);
    {
        let mut canvas = Canvas::new(&mut pixmap);
        canvas.fill_rect(Rect::new(0., 0., 20., 20.), paper);
        let light = boxdraw::light_stroke(14., 2.);
        assert!((light - 1.).abs() < f32::EPSILON);
        assert!(boxdraw::draw(
            &mut canvas,
            '█',
            Rect::new(0., 0., 10., 10.),
            ink,
            paper,
            0.5,
            light
        ));
        assert!(boxdraw::draw(
            &mut canvas,
            '▛',
            Rect::new(10., 0., 10., 10.),
            ink,
            paper,
            0.5,
            light
        ));
        assert!(!boxdraw::draw(
            &mut canvas,
            'a',
            Rect::new(0., 10., 10., 10.),
            ink,
            paper,
            0.5,
            light
        ));
    }
    assert!(boxdraw::handles('▝') && !boxdraw::handles('M'));
    let at = |x: usize, y: usize| {
        let i = (y * 40 + x) * 4;
        [pixmap.data[i], pixmap.data[i + 1], pixmap.data[i + 2]]
    };
    // Full block reaches every edge pixel; ▛ fills three quadrants and leaves the fourth.
    for (x, y) in [
        (0, 0),
        (19, 0),
        (0, 19),
        (19, 19),
        (20, 0),
        (39, 9),
        (20, 19),
    ] {
        assert_eq!(at(x, y), [255, 0, 0], "ink at {x},{y}");
    }
    assert_eq!(at(39, 19), [0, 0, 0], "▛ open quadrant");
    assert_eq!(at(5, 30), [0, 0, 0], "non-box glyph untouched");
}

#[test]
fn block_glyph_splits_never_blend_on_cells_with_odd_pixel_sizes() {
    use rusty_gui::widgets::terminal::boxdraw;
    use rusty_gui::{Canvas, Color, Pixmap, Rect};
    let (ink, paper) = (Color::rgb(255, 0, 0), Color::rgb(0, 0, 255));
    for scale in [1., 1.5, 2.] {
        let px = 1. / scale;
        for (w, h) in [(17., 41.), (9., 21.), (7., 15.)] {
            // Shades are a deliberate mix, every other block is pure ink or paper.
            for c in ('\u{2580}'..='\u{259f}').filter(|c| !('\u{2591}'..='\u{2593}').contains(c)) {
                let mut pixmap = Pixmap::new(40, 40, scale);
                {
                    let mut canvas = Canvas::new(&mut pixmap);
                    canvas.fill_rect(Rect::new(0., 0., 40., 40.), paper);
                    let cell = Rect::new(3. * px, 2. * px, w * px, h * px);
                    assert!(boxdraw::draw(&mut canvas, c, cell, ink, paper, px, px));
                }
                let mut inked = 0;
                for p in pixmap.data.chunks_exact(4) {
                    assert!(
                        p[..3] == [255, 0, 0] || p[..3] == [0, 0, 255],
                        "{c} blends to {p:?} on {w}x{h} at {scale}"
                    );
                    inked += usize::from(p[0] == 255);
                }
                assert!(inked > 0, "{c} vanished on {w}x{h} at {scale}");
            }
        }
    }
}

#[test]
fn a_failed_clipboard_write_is_reported() {
    struct Refuses;
    impl Clipboard for Refuses {
        fn read_text(&mut self) -> Result<Option<String>, ClipboardError> {
            Ok(None)
        }
        fn write_text(&mut self, _: &str) -> Result<(), ClipboardError> {
            Err(ClipboardError::Failed("too large".into()))
        }
    }
    let pty = Rec::default();
    let term = Terminal::new()
        .with_pty(pty.clone())
        .with_clipboard(Refuses)
        .with_clipboard_access(ClipboardAccess::ReadWrite);
    let mut h = HeadlessHost::new(term, Theme::default_dark(), 600, 240, 2., false);
    h.layout();
    pty.push(b"\x1b]52;c;aGVsbG8=\x07");
    h.dispatch(&Event::Tick { dt_ms: 16. });
    let error = h.widget.take_error().map(|e| e.to_string());
    assert!(error.is_some_and(|e| e.contains("too large")));
}

struct Copied(Vec<std::path::PathBuf>);
impl Clipboard for Copied {
    fn read_text(&mut self) -> Result<Option<String>, ClipboardError> {
        Ok(Some("plain text\nfallback".into()))
    }
    fn write_text(&mut self, _: &str) -> Result<(), ClipboardError> {
        Ok(())
    }
    fn read_files(&mut self) -> Result<Vec<std::path::PathBuf>, ClipboardError> {
        Ok(self.0.clone())
    }
}

#[test]
fn a_line_break_in_a_copied_name_cannot_submit_the_previous_path() {
    let mut term = Terminal::new().with_clipboard(Copied(vec!["first".into(), "a\nb".into()]));
    let result = term.paste_clipboard();
    assert!(term.take_input().is_empty());
    assert!(result.is_err());
}

#[test]
fn copied_and_dropped_files_use_the_same_arguments_for_the_selected_shell() {
    use TerminalShell::{Cmd, Posix, PowerShell};
    let windows = [r"C:\O'Brien\my file", r"\\server\Zoë & Co\$cost`s.txt"];
    let pty = Rec::default();
    let mut term = Terminal::new().with_pty(pty.clone());
    assert_eq!(term.shell(), if cfg!(windows) { PowerShell } else { Posix });
    for (shell, names, expected) in [
        (
            Posix,
            ["/tmp/a.txt", "/tmp/it's here.txt"],
            r"/tmp/a.txt '/tmp/it'\''s here.txt' ",
        ),
        (
            PowerShell,
            windows,
            r#""C:\O'Brien\my file" '\\server\Zoë & Co\$cost`s.txt' "#,
        ),
        (
            Cmd,
            windows,
            r#""C:\O'Brien\my file" "\\server\Zoë & Co\$cost`s.txt" "#,
        ),
        (
            Posix,
            windows,
            r"'C:\O'\''Brien\my file' '\\server\Zoë & Co\$cost`s.txt' ",
        ),
        (
            PowerShell,
            ["$O'Brien", "file.txt"],
            r#"'$O''Brien' "file.txt" "#,
        ),
    ] {
        let files: Vec<std::path::PathBuf> = names.into_iter().map(Into::into).collect();
        term.set_shell(shell);
        assert_eq!(term.shell().quote_paths(&files).as_deref(), Some(expected));
        term = term.with_clipboard(Copied(files));
        term.paste_clipboard().unwrap();
        assert_eq!(pty.take(), expected, "{shell:?}");
    }
}

#[test]
fn file_paste_preserves_bracketing_and_text_is_never_quoted() {
    let mut term = Terminal::new()
        .with_shell(TerminalShell::Cmd)
        .with_clipboard(Copied(vec![r"C:\A & B".into()]));
    term.feed_bytes(b"\x1b[?2004h");
    term.paste_clipboard().unwrap();
    assert_eq!(term.take_input(), b"\x1b[200~\"C:\\A & B\" \x1b[201~");
    term = term.with_clipboard(Copied(vec![]));
    term.paste_clipboard().unwrap();
    assert_eq!(term.take_input(), b"\x1b[200~plain text\nfallback\x1b[201~");
}

/// Someone who listens types at the cursor and scrolls back to read what went by.
#[test]
fn a_reader_finds_the_cursor_and_the_lines_that_are_scrolled_into_view() {
    let (mut h, pty, _) = host(Theme::default_dark(), false);
    output(&mut h, &pty, "日本 done\r\n$ ".as_bytes());
    let said = |h: &mut HeadlessHost<Terminal>| {
        let tree = h.accessibility_tree();
        let node = tree.find(h.widget.id()).cloned();
        let node = node.unwrap_or_else(|| panic!("no terminal"));
        let text = node.value.map(|v| v.display()).unwrap_or_default();
        (text, node.text_selection.map(|s| s.end))
    };
    assert_eq!(said(&mut h), ("日本 done\n$ ".into(), Some(14)));
    output(&mut h, &pty, b"ls -l\x1b[2D");
    assert_eq!(said(&mut h), ("日本 done\n$ ls -l".into(), Some(17)));
    for line in 0..60 {
        output(&mut h, &pty, format!("\r\nline {line}").as_bytes());
    }
    let (text, at) = said(&mut h);
    assert!(text.ends_with("line 59") && at == Some(text.len()));
    let top = |text: &str| text.lines().next().unwrap_or_default().to_owned();
    let first = top(&text);
    let modifiers = Modifiers {
        shift: true,
        ..NONE
    };
    h.dispatch(&Event::KeyDown {
        key: Key::PageUp,
        modifiers,
        keypad: false,
    });
    let (text, at) = said(&mut h);
    assert!(!text.contains(&first) && text.contains("line"), "{text}");
    assert_eq!(at, Some(0));
}

#[test]
fn copying_across_a_wrap_keeps_a_wide_character_touched_on_its_right_half() -> std::io::Result<()> {
    for (name, theme) in [
        ("light", Theme::default_light()),
        ("dark", Theme::default_dark()),
    ] {
        for compact in [false, true] {
            let (mut h, pty, clip) = host(theme.clone(), compact);
            let cols = h.widget.state().cols();
            let line = format!("$ echo {}界🙂tail", "x".repeat(cols - 9));
            output(&mut h, &pty, line.as_bytes());
            let start = at(&h, cols - 1, 0);
            let end = at(&h, 5, 1);
            for (from, to) in [(start, end), (end, start)] {
                h.dispatch(&down(from, MouseButton::Left, NONE));
                h.dispatch(&Event::PointerMove(to));
                h.dispatch(&up(to, MouseButton::Left, NONE));
                h.dispatch(&Event::KeyDown {
                    key: Key::Character('c'),
                    modifiers: Modifiers { meta: true, ..NONE },
                    keypad: false,
                });
                assert_eq!(clip.0.borrow().as_deref(), Some("界🙂tail"));
            }
            assert!(h.audit().is_empty());
            if let Some(dir) = std::env::var_os("WIDE_EVIDENCE") {
                std::fs::create_dir_all(&dir)?;
                h.render_to_png(
                    std::path::PathBuf::from(dir).join(format!("wide-{name}-{compact}.png")),
                )?;
            }
        }
    }
    Ok(())
}
