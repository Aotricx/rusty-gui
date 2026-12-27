//! CodeEditor: editing, multi-cursor, selection, clipboard, find/replace, read-only,
//! virtualisation, ticks and the four-mode audit.
use rusty_gui::clipboard::{Clipboard, MemoryClipboard};
use rusty_gui::syntax::Lang;
use rusty_gui::*;
use std::{cell::RefCell, rc::Rc};

#[derive(Clone, Default)]
struct Shared(Rc<RefCell<MemoryClipboard>>);
impl Clipboard for Shared {
    fn read_text(&mut self) -> Result<Option<String>, ClipboardError> {
        self.0.borrow_mut().read_text()
    }
    fn write_text(&mut self, t: &str) -> Result<(), ClipboardError> {
        self.0.borrow_mut().write_text(t)
    }
}

const R: Rect = Rect {
    x: 8.,
    y: 8.,
    width: 720.,
    height: 360.,
};
fn primary() -> Modifiers {
    Modifiers {
        meta: cfg!(target_os = "macos"),
        ctrl: !cfg!(target_os = "macos"),
        ..Modifiers::default()
    }
}
fn key(k: Key) -> Event {
    Event::KeyDown {
        keypad: false,
        key: k,
        modifiers: Modifiers::default(),
    }
}
fn chord(ch: char) -> Event {
    Event::KeyDown {
        keypad: false,
        key: Key::Character(ch),
        modifiers: primary(),
    }
}
fn ctx(theme: &Theme, id: Option<WidgetId>, compact: bool) -> UiContext<'_> {
    UiContext {
        theme,
        compact,
        scale_factor: 2.,
        focused: id,
        focus_visible: true,
    }
}
fn down(p: Point, m: Modifiers) -> Event {
    Event::PointerDown {
        pos: p,
        button: MouseButton::Left,
        modifiers: m,
    }
}
fn up(p: Point) -> Event {
    Event::PointerUp {
        pos: p,
        button: MouseButton::Left,
        modifiers: Modifiers::default(),
    }
}
fn typed(e: &mut CodeEditor, c: &UiContext<'_>, s: &str) {
    e.handle_event(&Event::TextInput(s.into()), c);
}
fn setup(text: &str, lang: Lang) -> (CodeEditor, Theme) {
    (CodeEditor::new(text, lang), Theme::default_dark())
}

#[test]
fn four_mode_audit_across_states() {
    for theme in [Theme::default_dark(), Theme::default_light()] {
        for compact in [false, true] {
            for (wrap, find, ro) in [
                (false, false, false),
                (true, true, false),
                (false, true, true),
            ] {
                let mut e = CodeEditor::new("fn main() {\n    println!(\"hi\");\n}\n", Lang::Rust)
                    .wrapped(wrap)
                    .read_only(ro);
                let c = ctx(&theme, Some(e.id()), compact);
                if find {
                    e.open_find(true);
                }
                let n = e.layout(R, &c);
                assert!(
                    audit_tree(&n, R, compact).is_empty(),
                    "{compact} {wrap} {find} {ro}: {:?}",
                    audit_tree(&n, R, compact)
                );
                let mut px = Pixmap::new(740, 380, 2.);
                e.paint(&mut px.canvas(), &c);
            }
        }
    }
}

#[test]
fn typing_enter_indent_and_undo() {
    let (mut e, theme) = setup("", Lang::Rust);
    let c = ctx(&theme, Some(e.id()), false);
    e.layout(R, &c);
    typed(&mut e, &c, "fn f() ");
    typed(&mut e, &c, "{");
    assert_eq!(e.text(), "fn f() {}");
    e.handle_event(&key(Key::Enter), &c);
    assert_eq!(e.text(), "fn f() {\n    \n}");
    typed(&mut e, &c, "x");
    assert!(e.take_changed());
    assert!(!e.take_changed());
    e.handle_event(&chord('z'), &c);
    assert_eq!(e.text(), "fn f() {\n    \n}");
    e.handle_event(
        &Event::KeyDown {
            keypad: false,
            key: Key::Character('z'),
            modifiers: Modifiers {
                shift: true,
                ..primary()
            },
        },
        &c,
    );
    assert_eq!(e.text(), "fn f() {\n    x\n}");
}

#[test]
fn click_places_the_caret_where_the_pixel_is() {
    let (mut e, theme) = setup("hello\nworld\n", Lang::Plain);
    let c = ctx(&theme, None, false);
    e.layout(R, &c);
    let p = e.point_of(8).expect("visible");
    let r = e.handle_event(
        &down(Point::new(p.x + 1., p.y + 3.), Modifiers::default()),
        &c,
    );
    assert!(r.request_focus);
    e.handle_event(&up(Point::new(p.x + 1., p.y + 3.)), &c);
    assert_eq!(e.model().primary().head, 8);
}

#[test]
fn alt_click_adds_cursors_and_typing_hits_all() {
    let (mut e, theme) = setup("a\nb\nc\n", Lang::Plain);
    let c = ctx(&theme, Some(e.id()), false);
    e.layout(R, &c);
    let alt = Modifiers {
        alt: true,
        ..Modifiers::default()
    };
    for off in [0, 2, 4] {
        let p = e.point_of(off).unwrap();
        e.handle_event(&down(Point::new(p.x + 1., p.y + 3.), alt), &c);
        e.handle_event(&up(Point::new(p.x + 1., p.y + 3.)), &c);
    }
    assert_eq!(e.model().selections().len(), 3);
    typed(&mut e, &c, "-");
    assert_eq!(e.text(), "-a\n-b\n-c\n");
    e.handle_event(&key(Key::Escape), &c);
    assert_eq!(e.model().selections().len(), 1);
}

#[test]
fn cmd_alt_arrows_and_cmd_d_build_multi_cursors() {
    let (mut e, theme) = setup("foo x\nfoo y\nfoo z\n", Lang::Plain);
    let c = ctx(&theme, Some(e.id()), false);
    e.layout(R, &c);
    e.handle_event(
        &Event::KeyDown {
            keypad: false,
            key: Key::ArrowDown,
            modifiers: Modifiers {
                alt: true,
                ..primary()
            },
        },
        &c,
    );
    assert_eq!(e.model().selections().len(), 2);
    e.handle_event(&chord('a'), &c);
    e.handle_event(&key(Key::ArrowLeft), &c);
    e.handle_event(&chord('d'), &c);
    assert_eq!(e.model().primary().range(), 0..3);
    e.handle_event(&chord('d'), &c);
    assert_eq!(e.model().selections().len(), 2);
}

#[test]
fn drag_double_and_triple_click_select() {
    let (mut e, theme) = setup("one two three\nnext line\n", Lang::Plain);
    let c = ctx(&theme, Some(e.id()), false);
    e.layout(R, &c);
    let a = e.point_of(4).unwrap();
    let b = e.point_of(9).unwrap();
    e.handle_event(
        &down(Point::new(a.x + 1., a.y + 3.), Modifiers::default()),
        &c,
    );
    e.handle_event(&Event::PointerMove(Point::new(b.x + 1., b.y + 3.)), &c);
    e.handle_event(&up(Point::new(b.x + 1., b.y + 3.)), &c);
    assert_eq!(e.model().primary().range(), 4..9);
    let w = e.point_of(5).unwrap();
    e.handle_event(
        &Event::MultiClick {
            pos: Point::new(w.x + 1., w.y + 3.),
            button: MouseButton::Left,
            count: 2,
            modifiers: Modifiers::default(),
        },
        &c,
    );
    assert_eq!(e.model().primary().range(), 4..7);
    e.handle_event(
        &Event::MultiClick {
            pos: Point::new(w.x + 1., w.y + 3.),
            button: MouseButton::Left,
            count: 3,
            modifiers: Modifiers::default(),
        },
        &c,
    );
    assert_eq!(e.model().primary().range(), 0..14);
}

#[test]
fn a_selection_dragged_over_the_find_bar_ends_where_the_button_goes_up() {
    let text = (0..200).map(|n| format!("line {n}\n")).collect::<String>();
    let (mut e, theme) = setup(&text, Lang::Plain);
    let c = ctx(&theme, Some(e.id()), false);
    e.open_find(false);
    e.layout(R, &c);
    let start = e.point_of(40).unwrap();
    let start = Point::new(start.x + 1., start.y + 3.);
    let over_bar = Point::new(start.x, R.y + 6.);
    e.handle_event(&down(start, Modifiers::default()), &c);
    e.handle_event(&Event::PointerMove(over_bar), &c);
    let chosen = e.model().primary().range();
    assert_eq!(chosen.end, 40);
    assert!(chosen.start < 7, "it reaches the first line: {chosen:?}");
    e.handle_event(&up(over_bar), &c);
    let below = Point::new(start.x, start.y + 60.);
    e.handle_event(&Event::PointerMove(below), &c);
    assert_eq!(e.model().primary().range(), chosen);
}

#[test]
fn keyboard_movement_and_selection() {
    let (mut e, theme) = setup("ab cd\nef\n", Lang::Plain);
    let c = ctx(&theme, Some(e.id()), false);
    e.layout(R, &c);
    e.handle_event(&key(Key::End), &c);
    assert_eq!(e.model().primary().head, 5);
    e.handle_event(&key(Key::ArrowDown), &c);
    assert_eq!(e.model().primary().head, 8);
    e.handle_event(
        &Event::KeyDown {
            keypad: false,
            key: Key::ArrowLeft,
            modifiers: Modifiers {
                shift: true,
                ..Modifiers::default()
            },
        },
        &c,
    );
    assert_eq!(e.model().primary().range(), 7..8);
    e.handle_event(
        &Event::KeyDown {
            keypad: false,
            key: Key::Home,
            modifiers: primary(),
        },
        &c,
    );
    assert_eq!(e.model().primary().head, 0);
    e.handle_event(
        &Event::KeyDown {
            keypad: false,
            key: Key::ArrowRight,
            modifiers: Modifiers {
                alt: true,
                ..Modifiers::default()
            },
        },
        &c,
    );
    assert_eq!(e.model().primary().head, 2);
}

#[test]
fn clipboard_copy_cut_paste() {
    let clip = Shared::default();
    let mut e = CodeEditor::new("alpha beta", Lang::Plain).with_clipboard(clip.clone());
    let theme = Theme::default_dark();
    let c = ctx(&theme, Some(e.id()), false);
    e.layout(R, &c);
    e.handle_event(
        &Event::KeyDown {
            keypad: false,
            key: Key::ArrowRight,
            modifiers: Modifiers {
                shift: true,
                ..Modifiers::default()
            },
        },
        &c,
    );
    e.handle_event(
        &Event::KeyDown {
            keypad: false,
            key: Key::ArrowRight,
            modifiers: Modifiers {
                shift: true,
                ..Modifiers::default()
            },
        },
        &c,
    );
    e.handle_event(&chord('c'), &c);
    assert_eq!(clip.0.borrow().as_deref(), Some("al"));
    e.handle_event(&chord('x'), &c);
    assert_eq!(e.text(), "pha beta");
    e.handle_event(&key(Key::End), &c);
    e.handle_event(&chord('v'), &c);
    assert_eq!(e.text(), "pha betaal");
}

#[test]
fn find_replace_through_the_bar() {
    let (mut e, theme) = setup("foo bar foo\nFOO\n", Lang::Plain);
    let c = ctx(&theme, Some(e.id()), false);
    e.layout(R, &c);
    e.handle_event(&chord('h'), &c);
    assert!(e.find_open());
    e.layout(R, &c);
    assert!(!e.handle_event(&key(Key::Character('f')), &c).handled);
    typed(&mut e, &c, "foo");
    assert_eq!(e.finder().matches().len(), 3);
    assert_eq!(e.model().primary().range(), 0..3);
    e.handle_event(&key(Key::Enter), &c);
    assert_eq!(e.model().primary().range(), 8..11);
    // Alt+C turns on match case.
    e.handle_event(
        &Event::KeyDown {
            keypad: false,
            key: Key::Character('c'),
            modifiers: Modifiers {
                alt: true,
                ..Modifiers::default()
            },
        },
        &c,
    );
    assert_eq!(e.finder().matches().len(), 2);
    e.handle_event(&key(Key::Tab), &c);
    assert!(!e.handle_event(&key(Key::Character('q')), &c).handled);
    typed(&mut e, &c, "qux");
    e.handle_event(&key(Key::Enter), &c);
    e.handle_event(&key(Key::Enter), &c);
    assert_eq!(e.text(), "qux bar qux\nFOO\n");
    e.handle_event(&key(Key::Escape), &c);
    assert!(!e.find_open());
}

#[test]
fn read_only_blocks_edits_but_not_copy_or_find() {
    let clip = Shared::default();
    let mut e = CodeEditor::new("keep me", Lang::Plain)
        .read_only(true)
        .with_clipboard(clip.clone());
    let theme = Theme::default_dark();
    let c = ctx(&theme, Some(e.id()), false);
    e.layout(R, &c);
    typed(&mut e, &c, "x");
    e.handle_event(&key(Key::Backspace), &c);
    e.handle_event(&key(Key::Enter), &c);
    e.handle_event(&chord('v'), &c);
    assert_eq!(e.text(), "keep me");
    assert!(!e.take_changed());
    e.handle_event(&chord('a'), &c);
    e.handle_event(&chord('c'), &c);
    assert_eq!(clip.0.borrow().as_deref(), Some("keep me"));
    e.handle_event(&key(Key::ArrowRight), &c);
    e.handle_event(&chord('h'), &c);
    assert!(e.find_open());
    e.layout(R, &c);
    typed(&mut e, &c, "e");
    assert_eq!(e.finder().matches().len(), 3);
    assert_eq!(e.text(), "keep me");
}

#[test]
fn large_files_paint_only_the_visible_window() {
    let text: String = (0..300_000)
        .map(|i| format!("let value_{i} = compute({i}); // note\n"))
        .collect();
    let (mut e, theme) = setup(&text, Lang::Rust);
    let c = ctx(&theme, Some(e.id()), false);
    e.layout(R, &c);
    let mut px = Pixmap::new(740, 380, 1.);
    e.paint(&mut px.canvas(), &c);
    assert!(e.painted_rows() <= 40, "{}", e.painted_rows());
    e.handle_event(
        &Event::Scroll {
            pos: Point::new(100., 100.),
            delta_x: 0.,
            delta_y: 3.0e6,
            modifiers: Modifiers::default(),
        },
        &c,
    );
    e.layout(R, &c);
    e.paint(&mut px.canvas(), &c);
    assert!(e.painted_rows() <= 40);
    assert!(e.scroll_offset().y > 2.0e6);
    e.handle_event(
        &Event::KeyDown {
            keypad: false,
            key: Key::End,
            modifiers: primary(),
        },
        &c,
    );
    e.layout(R, &c);
    assert!(e.scroll_offset().y > 4.0e6);
    typed(&mut e, &c, "z");
    assert!(e.text().ends_with('z'));
}

#[test]
fn wrapping_scrolls_vertically_and_never_sideways() {
    let long = format!("{}\nend\n", "word ".repeat(200));
    let mut e = CodeEditor::new(long, Lang::Plain).wrapped(true);
    let theme = Theme::default_dark();
    let c = ctx(&theme, Some(e.id()), false);
    e.layout(R, &c);
    e.handle_event(
        &Event::Scroll {
            pos: Point::new(100., 100.),
            delta_x: 400.,
            delta_y: 0.,
            modifiers: Modifiers::default(),
        },
        &c,
    );
    assert_eq!(e.scroll_offset().x, 0.);
    let end = e.text().len();
    e.handle_event(
        &Event::KeyDown {
            keypad: false,
            key: Key::End,
            modifiers: primary(),
        },
        &c,
    );
    assert_eq!(e.model().primary().head, end);
    // Down from inside the wrapped line moves a visual row, not a line.
    e.handle_event(
        &Event::KeyDown {
            keypad: false,
            key: Key::Home,
            modifiers: primary(),
        },
        &c,
    );
    e.handle_event(&key(Key::ArrowDown), &c);
    assert!(e.model().primary().head > 5 && e.model().primary().head < 200 * 5);
    e.set_wrap(false);
    e.layout(R, &c);
    let mut px = Pixmap::new(740, 380, 1.);
    e.paint(&mut px.canvas(), &c);
    e.layout(R, &c);
    e.handle_event(
        &Event::Scroll {
            pos: Point::new(100., 100.),
            delta_x: 400.,
            delta_y: 0.,
            modifiers: Modifiers::default(),
        },
        &c,
    );
    assert!(e.scroll_offset().x > 0.);
}

#[test]
fn blink_ticks_only_while_focused_and_stop_with_reduced_motion() {
    let mut e = CodeEditor::new("x", Lang::Plain);
    let dark = Theme::default_dark();
    let tick = Event::Tick { dt_ms: 16. };
    let idle = ctx(&dark, None, false);
    e.layout(R, &idle);
    assert!(!e.handle_event(&tick, &idle).request_tick);
    let focused = ctx(&dark, Some(e.id()), false);
    assert!(
        e.handle_event(&Event::FocusGained, &focused).request_tick,
        "gaining focus starts the caret"
    );
    e.layout(R, &focused);
    assert!(e.handle_event(&tick, &focused).request_tick);
    assert!(
        !e.wants_tick(),
        "a resting caret is slow, so it must not hold the window at the display rate"
    );
    let mut calm = Theme::default_dark();
    calm.motion.reduced = true;
    let c = ctx(&calm, Some(e.id()), false);
    e.layout(R, &c);
    assert!(!e.handle_event(&tick, &c).request_tick);
    assert!(!e.handle_event(&Event::FocusLost, &idle).request_tick);
    e.layout(R, &idle);
    assert!(!e.handle_event(&tick, &idle).request_tick);
}

#[test]
fn ime_commit_inserts_and_preedit_does_not() {
    let (mut e, theme) = setup("", Lang::Plain);
    let c = ctx(&theme, Some(e.id()), false);
    e.layout(R, &c);
    e.handle_event(
        &Event::Ime(ImeEvent::Preedit {
            text: "にほ".into(),
            selection: None,
            replacement: None,
        }),
        &c,
    );
    assert_eq!(e.text(), "");
    e.handle_event(
        &Event::Ime(ImeEvent::Commit {
            text: "日本".into(),
            replacement: None,
        }),
        &c,
    );
    assert_eq!(e.text(), "日本");
    assert!(e.ime_cursor_rect(&c).is_some());
}

#[test]
fn composed_text_stands_in_the_line_with_the_caret_inside_it() {
    let (mut e, theme) = setup("", Lang::Plain);
    let c = ctx(&theme, Some(e.id()), false);
    e.layout(R, &c);
    typed(&mut e, &c, "ab");
    e.handle_event(&key(Key::ArrowLeft), &c);
    let caret = |e: &CodeEditor| e.ime_cursor_rect(&c).unwrap().x;
    let start = caret(&e);
    let compose = |e: &mut CodeEditor, selection| {
        e.handle_event(
            &Event::Ime(ImeEvent::Preedit {
                text: "nihao".into(),
                selection,
                replacement: None,
            }),
            &c,
        );
    };
    compose(&mut e, Some(2..2));
    let inside = caret(&e);
    compose(&mut e, None);
    let end = caret(&e);
    assert!(start < inside && inside < end, "{start} {inside} {end}");
    // The candidates stand where the text will end.
    e.handle_event(
        &Event::Ime(ImeEvent::Commit {
            text: "nihao".into(),
            replacement: None,
        }),
        &c,
    );
    assert_eq!(e.text(), "anihaob");
    assert!((caret(&e) - end).abs() < 0.5);
}

#[test]
fn goto_line_and_set_text_reset() {
    let text: String = (0..1000).map(|i| format!("{i}\n")).collect();
    let (mut e, theme) = setup(&text, Lang::Plain);
    let c = ctx(&theme, Some(e.id()), false);
    e.layout(R, &c);
    e.goto_line(500);
    e.layout(R, &c);
    assert_eq!(e.model().position(e.model().primary().head), (500, 1));
    assert!(e.scroll_offset().y > 5000.);
    e.set_text("fresh");
    e.layout(R, &c);
    assert_eq!(e.scroll_offset().y, 0.);
    assert!(!e.model().can_undo());
}

#[test]
fn a_huge_line_costs_only_what_is_on_screen() {
    let theme = Theme::default_dark();
    let c = ctx(&theme, None, false);
    let line = "word\t".repeat(400_000);
    for wrap in [true, false] {
        let mut e = CodeEditor::new(line.clone(), Lang::Rust).wrapped(wrap);
        e.layout(R, &c);
        let mut px = Pixmap::new(740, 380, 1.);
        e.paint(&mut px.canvas(), &c);
        let start = std::time::Instant::now();
        for _ in 0..20 {
            e.paint(&mut px.canvas(), &c);
        }
        assert!(
            start.elapsed().as_secs() < 20,
            "{wrap}: {:?}",
            start.elapsed()
        );
    }
}

#[test]
fn dragging_in_a_collapsed_pane_does_not_panic() {
    let (mut e, theme) = setup("one\ntwo\n", Lang::Plain);
    let c = ctx(&theme, Some(e.id()), false);
    e.layout(R, &c);
    let p = Point::new(R.x + 100., R.y + 10.);
    e.handle_event(&down(p, Modifiers::default()), &c);
    e.layout(Rect::new(R.x, R.y, R.width, 0.), &c);
    e.handle_event(&Event::PointerMove(Point::new(p.x, p.y + 50.)), &c);
    e.handle_event(&Event::Tick { dt_ms: 16. }, &c);
    e.handle_event(&up(p), &c);
}

#[test]
fn control_alt_chords_stay_shortcuts() {
    // AltGr typing reaches widgets as text only, so Control+Alt is a real chord.
    let (mut e, theme) = setup("keep", Lang::Plain);
    let c = ctx(&theme, Some(e.id()), false);
    e.layout(R, &c);
    let event = Event::KeyDown {
        keypad: false,
        key: Key::Character('a'),
        modifiers: Modifiers {
            alt: true,
            ..primary()
        },
    };
    assert!(e.handle_event(&event, &c).handled);
    assert_eq!(e.model().primary().range(), 0..4);
}

#[test]
fn an_ime_commit_replaces_the_range_it_names() {
    let (mut e, theme) = setup("", Lang::Plain);
    let c = ctx(&theme, Some(e.id()), false);
    e.layout(R, &c);
    typed(&mut e, &c, "e");
    e.handle_event(
        &Event::Ime(ImeEvent::Commit {
            text: "é".into(),
            replacement: Some(0..1),
        }),
        &c,
    );
    assert_eq!(e.text(), "é");
    assert_eq!(e.model().primary().head, 2);
}

#[test]
fn blur_keeps_a_composition_in_the_find_bar() {
    let (mut e, theme) = setup("abc", Lang::Plain);
    let c = ctx(&theme, Some(e.id()), false);
    e.open_find(false);
    e.layout(R, &c);
    let caret = e.ime_cursor_rect(&c);
    e.handle_event(
        &Event::Ime(ImeEvent::Preedit {
            text: "にほ".into(),
            selection: None,
            replacement: None,
        }),
        &c,
    );
    let composed = e.ime_cursor_rect(&c);
    assert_ne!(composed, caret);
    e.handle_event(&Event::FocusLost, &c);
    assert_eq!(e.ime_cursor_rect(&c), composed);
}

#[test]
fn the_text_on_screen_is_exposed_and_bounded() {
    let theme = Theme::default_dark();
    let c = ctx(&theme, None, false);
    for text in ["alpha\nbeta".to_owned(), "x".repeat(100_000)] {
        let mut e = CodeEditor::new(text.clone(), Lang::Plain);
        let n = e.layout(R, &c);
        let semantics = n.semantics.as_ref().expect("semantics");
        let value = semantics.value.as_ref().expect("value").display();
        assert!(!value.is_empty() && value.len() <= 4096 && text.starts_with(&value));
    }
}

#[test]
fn an_ime_composition_replaces_the_range_it_names() {
    let (mut e, theme) = setup("", Lang::Plain);
    let c = ctx(&theme, Some(e.id()), false);
    e.layout(R, &c);
    typed(&mut e, &c, "one two");
    let compose = |e: &mut CodeEditor, text: &str, replacement| {
        e.handle_event(
            &Event::Ime(ImeEvent::Preedit {
                text: text.into(),
                selection: None,
                replacement,
            }),
            &c,
        );
    };
    // Cancelling leaves the text and the caret where they were.
    compose(&mut e, "ni", Some(0..3));
    assert_eq!(e.text(), "one two");
    assert_eq!(e.model().primary().range(), 0..3);
    e.handle_event(&Event::Ime(ImeEvent::Cancel), &c);
    assert_eq!(e.model().primary().head, 7);
    assert!(e.model().primary().is_empty());
    // A later update without a range keeps replacing the same text.
    compose(&mut e, "ni", Some(0..3));
    compose(&mut e, "に", None);
    e.handle_event(
        &Event::Ime(ImeEvent::Commit {
            text: "二".into(),
            replacement: None,
        }),
        &c,
    );
    assert_eq!(e.text(), "二 two");
}

#[test]
fn a_pasted_bracket_is_literal_and_undo_keeps_the_previous_typing() {
    let mut clip = Shared::default();
    let mut e = CodeEditor::new("", Lang::Rust).with_clipboard(clip.clone());
    let theme = Theme::default_dark();
    let c = ctx(&theme, Some(e.id()), false);
    e.layout(R, &c);
    typed(&mut e, &c, "f");
    for ch in ["(", "x"] {
        clip.write_text(ch).unwrap();
        e.handle_event(&chord('v'), &c);
        assert_eq!(e.text(), format!("f{ch}"));
        e.handle_event(&chord('z'), &c);
        assert_eq!(e.text(), "f");
    }
}

#[test]
fn pasted_lines_take_the_line_ends_of_the_file() {
    for (file, end) in [("one\r\ntwo\r\n", "\r\n"), ("one\ntwo\n", "\n")] {
        for clipboard in ["a\nb\n", "a\r\nb\r\n"] {
            let mut clip = Shared::default();
            let mut e = CodeEditor::new(file, Lang::Plain).with_clipboard(clip.clone());
            let theme = Theme::default_dark();
            let c = ctx(&theme, Some(e.id()), false);
            e.layout(R, &c);
            clip.write_text(clipboard).unwrap();
            e.handle_event(&chord('v'), &c);
            assert_eq!(e.text(), format!("a{end}b{end}{file}"));
        }
    }
}

#[test]
fn replace_advances_to_the_very_next_match() {
    let (mut e, theme) = setup("foo foo foo", Lang::Plain);
    let c = ctx(&theme, Some(e.id()), false);
    e.open_find(true);
    e.layout(R, &c);
    typed(&mut e, &c, "foo");
    e.handle_event(&key(Key::Tab), &c);
    typed(&mut e, &c, "x");
    e.handle_event(&key(Key::Enter), &c);
    assert_eq!(e.model().primary().range(), 2..5);
    e.handle_event(&key(Key::Enter), &c);
    assert_eq!(e.text(), "x x foo");
}

#[test]
fn replace_all_includes_matches_beyond_the_highlight_limit() {
    let original = "Foo\n".repeat(10_001);
    let (mut e, theme) = setup(&original, Lang::Plain);
    let c = ctx(&theme, Some(e.id()), false);
    e.open_find(true);
    let n = e.layout(R, &c);
    typed(&mut e, &c, "foo");
    assert!(e.finder().truncated());
    e.handle_event(&key(Key::Tab), &c);
    typed(&mut e, &c, "food");
    let button = n.children.iter().find(|n| n.label == "All").unwrap();
    let p = button.bounds.center();
    e.handle_event(&down(p, Modifiers::default()), &c);
    e.handle_event(&up(p), &c);
    assert_eq!(e.text().matches("food").count(), 10_001);
    e.handle_event(&key(Key::Escape), &c);
    e.handle_event(&chord('z'), &c);
    assert_eq!(e.text(), original);
}

#[test]
fn clicking_the_right_half_of_a_letter_keeps_its_accent_on_that_letter() {
    let (mut e, theme) = setup("e\u{301}!", Lang::Plain);
    let c = ctx(&theme, Some(e.id()), false);
    e.layout(R, &c);
    let left = e.point_of(0).unwrap();
    let right = e.point_of("e\u{301}".len()).unwrap();
    let p = Point::new(left.x + (right.x - left.x) * 0.75, left.y + 3.);
    e.handle_event(&down(p, Modifiers::default()), &c);
    e.handle_event(&up(p), &c);
    typed(&mut e, &c, "x");
    assert_eq!(e.text(), "e\u{301}x!");
}

#[test]
fn painted_highlight_keeps_an_accent_with_its_letter() {
    let (editor, theme) = setup("e\u{301}(!", Lang::Rust);
    let mut h = platform::headless::HeadlessHost::new(editor, theme, 320, 154, 2., true);
    h.layout();
    let scene = h.record_scene();
    let runs: Vec<_> = scene
        .commands
        .iter()
        .filter_map(|c| match &c.primitive {
            scene::Primitive::TextRun(run) => Some(run.text.as_str()),
            _ => None,
        })
        .collect();
    assert!(runs.iter().any(|s| s.contains("e\u{301}")), "{runs:?}");
}

#[test]
fn painted_monospace_accent_does_not_push_the_next_letter_past_the_caret() {
    use font::{FontRole, FontStyle, FontWeight, shape_run, with_text_style};
    with_text_style(FontRole::Mono, FontStyle::Normal, || {
        let width = |s| shape_run(s, 16., FontWeight::Regular).width;
        assert!((width("e\u{301}x") - width("ex")).abs() < 0.1);
    });
}

const NESTED: &str = "fn a() {\n    if b {\n        c();\n    }\n}\nfn d() {\n    e();\n}\nend";

#[test]
fn a_press_beside_the_number_folds_a_block_and_its_mark_brings_it_back() {
    let (mut e, theme) = setup(NESTED, Lang::Rust);
    let c = ctx(&theme, Some(e.id()), false);
    e.layout(R, &c);
    let line = |e: &CodeEditor, text: &str| e.point_of(e.text().find(text).unwrap()).unwrap();
    let (first, below) = (line(&e, "fn a"), line(&e, "fn d"));
    let beside = Point::new(first.x - 16., first.y + 4.);
    e.handle_event(&down(beside, Modifiers::default()), &c);
    e.handle_event(&up(beside), &c);
    e.layout(R, &c);
    assert!(e.is_folded(1));
    let row = line(&e, "}\nfn d").y - first.y;
    assert_eq!(line(&e, "fn d").y, first.y + row * 2.);
    assert_eq!(e.text(), NESTED, "nothing of the text is lost");
    // The caret steps over what is hidden, up and down.
    e.goto_line(1);
    e.layout(R, &c);
    e.handle_event(&key(Key::ArrowDown), &c);
    assert_eq!(e.model().primary().head, NESTED.find("}\nfn d").unwrap());
    e.handle_event(&key(Key::ArrowUp), &c);
    assert_eq!(e.model().primary().head, 0);
    // The mark after the line shows it again.
    let end = e.point_of("fn a() {".len()).unwrap();
    let mark = Point::new(end.x + 16., end.y + 4.);
    e.handle_event(&down(mark, Modifiers::default()), &c);
    e.handle_event(&up(mark), &c);
    e.layout(R, &c);
    assert!(!e.is_folded(1));
    assert_eq!(line(&e, "fn d").y, below.y);
}

#[test]
fn a_finger_folds_with_the_number_and_gets_no_keyboard_for_it() {
    let (mut e, theme) = setup(NESTED, Lang::Rust);
    let c = ctx(&theme, None, true);
    let tall = |e: &CodeEditor| {
        let room = Constraints::loose(Size::new(300., f32::INFINITY));
        e.measure(room, &c).height
    };
    let new = tall(&e);
    e.layout(R, &c);
    let before = tall(&e);
    assert_eq!(new, before, "the same height before it was ever shown");
    let first = e.point_of(0).unwrap();
    let number = Point::new(R.x + 6., first.y + 4.);
    let answer = e.handle_event(&down(number, Modifiers::default()), &c);
    e.handle_event(&up(number), &c);
    e.layout(R, &c);
    assert!(e.is_folded(1) && !answer.request_focus);
    assert!(
        tall(&e) < before,
        "a page gets the room of the hidden lines"
    );
    // A line with nothing under it is still selected by its number.
    let last = e.point_of(NESTED.len()).unwrap();
    e.handle_event(
        &down(Point::new(R.x + 6., last.y + 4.), Modifiers::default()),
        &c,
    );
    assert_eq!(e.model().primary().range(), NESTED.len() - 3..NESTED.len());
}

#[test]
fn a_fold_moves_with_edits_and_opens_for_what_is_searched_in_it() {
    let (mut e, theme) = setup(NESTED, Lang::Rust);
    let c = ctx(&theme, Some(e.id()), false);
    e.goto_line(7);
    e.layout(R, &c);
    let chord = |ch| Event::KeyDown {
        keypad: false,
        key: Key::Character(ch),
        modifiers: Modifiers {
            alt: cfg!(target_os = "macos"),
            shift: !cfg!(target_os = "macos"),
            ..primary()
        },
    };
    // From inside of a block its head folds, and the caret comes out.
    e.handle_event(&chord('['), &c);
    e.layout(R, &c);
    assert!(e.is_folded(6));
    let head = NESTED.find("fn d() {").unwrap() + "fn d() {".len();
    assert_eq!(e.model().primary().head, head);
    // A line added above carries it along.
    e.goto_line(1);
    e.handle_event(&key(Key::Enter), &c);
    e.layout(R, &c);
    assert!(e.is_folded(7) && !e.is_folded(6));
    // Finding text in it opens it, and only it.
    e.toggle_fold(2);
    e.find_for("e()");
    e.layout(R, &c);
    assert!(!e.is_folded(7) && e.is_folded(2));
    e.unfold_all();
    e.fold_all();
    e.layout(R, &c);
    assert!(e.is_folded(2) && e.is_folded(7) && !e.is_folded(3));
    // Wrapped and folded lines are counted together.
    e.set_wrap(true);
    e.layout(Rect::new(8., 8., 160., 360.), &c);
    e.goto_line(10);
    e.layout(Rect::new(8., 8., 160., 360.), &c);
    assert!(e.point_of(e.text().len()).is_some());
    assert!(e.is_folded(7));
}
