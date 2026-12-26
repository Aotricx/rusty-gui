//! Parser, highlighting, and interactive Markdown regression tests.
use rusty_gui::{
    ClipboardError, Event, Key, Modifiers, MouseButton, Point, Theme, Widget,
    clipboard::Clipboard,
    markdown::{self, *},
    platform::headless::HeadlessHost,
    widgets::{code_block::CodeBlock, markdown::MarkdownView},
};
use std::{cell::RefCell, rc::Rc};

#[test]
fn blocks_and_spans() {
    for level in 1..=6 {
        assert!(
            matches!(parse(&format!("{} title", "#".repeat(level))).blocks[..], [Block::Heading { level:l, .. }] if l as usize == level)
        );
    }
    let doc = markdown::parse(
        "**bold** *em* ~~gone~~ `λ` \\* [guide](https://example.com/é_(a)?x=1#b)\n\n> **quoted**\n> text\n---\n3. first\n4. last\n- [ ] todo\n* [X] done\n+ normal\n***",
    );
    let [
        Block::Paragraph(p),
        Block::Quote(q),
        Block::Rule,
        Block::List {
            start: Some(3),
            tight: true,
            items: o,
        },
        Block::List {
            start: None,
            tight: true,
            items: u,
        },
        Block::Rule,
    ] = &doc.blocks[..]
    else {
        panic!("{doc:?}")
    };
    assert!(
        matches!(&p[..], [Inline::Bold(_),_,Inline::Italic(_),_,Inline::Strike(_),_, Inline::Code(c),Inline::Text(t),Inline::Link{url,..}] if c=="λ" && t==" * " && url=="https://example.com/é_(a)?x=1#b")
    );
    assert!(matches!(&q[..], [Block::Paragraph(p)] if matches!(p[0], Inline::Bold(_))));
    assert_eq!(o.len(), 2);
    assert_eq!(
        u.iter().map(|i| i.checked).collect::<Vec<_>>(),
        [Some(false), Some(true), None]
    );
}

#[test]
fn table_cells_unescape_pipes_inside_code_spans() {
    let doc =
        parse("| Call | Note |\n| --- | --- |\n| `A \\| B` | x \\| y |\n| `C \\\\ D` | \\* |");
    let Block::Table { rows, .. } = &doc.blocks[0] else {
        panic!("{doc:?}")
    };
    // A pipe must be escaped to stay inside a cell, so the backslash is not content.
    assert_eq!(rows[0][0], [Inline::Code("A | B".into())]);
    assert_eq!(rows[0][1], [Inline::Text("x | y".into())]);
    // Every other backslash keeps its meaning: literal in code, an escape in text.
    assert_eq!(rows[1][0], [Inline::Code("C \\\\ D".into())]);
    assert_eq!(rows[1][1], [Inline::Text("*".into())]);
}

#[test]
fn tables_and_fences() {
    let doc = parse(
        "| Name | Unit | Qty |\n| :--- | :---: | ---: |\n| a\\|b | **kg** | 2 |\n````rs extra\n  let x = 1;\n```\n````\n~~~json\n{}",
    );
    let [
        Block::Table {
            alignments, rows, ..
        },
        Block::Code { tag, code },
        Block::Code { tag: t, code: c },
    ] = &doc.blocks[..]
    else {
        panic!("{doc:?}")
    };
    assert_eq!(
        *alignments,
        [Alignment::Left, Alignment::Center, Alignment::Right]
    );
    assert_eq!(rows[0][0], [Inline::Text("a|b".into())]);
    assert!(matches!(rows[0][1][0], Inline::Bold(_)));
    assert_eq!((tag.as_str(), code.as_str()), ("rs", "  let x = 1;\n```"));
    assert_eq!((t.as_str(), c.as_str()), ("json", "{}"));
}

#[test]
fn malformed_sources_and_unsafe_schemes() {
    for source in [
        "[bad](JaVaScRiPt:alert(1))",
        "[bad](data:text/html,hi)",
        "[bad](x\ty)",
        "[bad](//example.com)",
    ] {
        assert!(
            matches!(&parse(source).blocks[..],[Block::Paragraph(p)] if !p.iter().any(|s| matches!(s,Inline::Link{..})))
        );
    }
    for chunk in ["[", "*_λ", "🦀\\", "é](", "> ", "`", "**[🔥](x)"] {
        let _ = parse(&chunk.repeat(5000));
    }
}

#[test]
fn shell_words_keep_flags_paths_and_addresses_whole() {
    use TokenKind::*;
    let tokens = |line: &str| {
        highlight_line(Language::Shell, line)
            .into_iter()
            .filter(|span| !span.text.trim().is_empty())
            .map(|span| (span.text, span.kind))
            .collect::<Vec<_>>()
    };
    let owned = |expected: &[(&str, TokenKind)]| {
        expected
            .iter()
            .map(|(text, kind)| ((*text).to_owned(), *kind))
            .collect::<Vec<_>>()
    };
    // Dashes, slashes, dots and colons belong to the word they are written in.
    assert_eq!(
        tokens("cargo run --release -- ./scripts/web.sh https://example.com/a.git#main"),
        owned(&[
            ("cargo", Plain),
            ("run", Plain),
            ("--release", Plain),
            ("--", Plain),
            ("./scripts/web.sh", Plain),
            ("https://example.com/a.git#main", Plain),
        ])
    );
    // What controls the shell still stands out.
    assert_eq!(
        tokens("if make -j4 2>&1 | tee ~/out.log; then echo \"ok\" # done"),
        owned(&[
            ("if", Keyword),
            ("make", Plain),
            ("-j4", Plain),
            ("2", Number),
            (">", Operator),
            ("&", Operator),
            ("1", Number),
            ("|", Operator),
            ("tee", Plain),
            ("~/out.log", Plain),
            (";", Punctuation),
            ("then", Keyword),
            ("echo", Plain),
            ("\"ok\"", String),
            ("# done", Comment),
        ])
    );
    // Other languages keep their operators.
    let rust = highlight_line(Language::Rust, "a - b / c");
    assert_eq!(rust.iter().filter(|span| span.kind == Operator).count(), 2);
}

#[test]
fn highlighting_is_lossless_and_tracks_block_comments() {
    use TokenKind::*;
    let lines = highlight(Language::Rust, "fn main() { /* α\n*/ println!(\"/*\"); }");
    assert_eq!(lines[0][0].kind, Keyword);
    assert_eq!(lines[1][0].kind, Comment);
    assert!(lines[1].iter().any(|s| s.kind == Macro));
    assert!(lines[1].iter().any(|s| s.kind == String));
    for (tag, lang, line, kind) in [
        ("rs", Language::Rust, "struct Point", Type),
        ("rust,no_run", Language::Rust, "struct Point", Type),
        ("TS", Language::TypeScript, "let x: number", Type),
        ("js", Language::JavaScript, "f(42)", Function),
        ("py", Language::Python, "def λ(): # hi", Comment),
        ("json", Language::Json, "{\"λ\": -3.2}", Number),
        ("bash", Language::Shell, "echo '🦀'", String),
        ("sql", Language::Sql, "SELECT * FROM a", Keyword),
        ("diff", Language::Diff, "+ok", DiffAdd),
        ("diff", Language::Diff, "-no", DiffRemove),
        ("?", Language::Plain, "🦀 * &", Plain),
    ] {
        assert_eq!(Language::from_tag(tag), lang);
        let spans = highlight_line(lang, line);
        assert_eq!(
            spans
                .iter()
                .map(|s| s.text.as_str())
                .collect::<std::string::String>(),
            line
        );
        assert!(spans.iter().any(|s| s.kind == kind), "{spans:?}");
    }
    for t in [Theme::default_dark(), Theme::default_light()] {
        for k in [
            Plain,
            Keyword,
            Type,
            String,
            Number,
            Comment,
            Function,
            Macro,
            Operator,
            Punctuation,
            DiffAdd,
            DiffRemove,
        ] {
            for bg in [t.palette.surface_sunken, t.palette.surface] {
                assert!(token_color(k, &t, bg).contrast_ratio(bg) >= 4.5);
            }
        }
    }
}

#[derive(Clone, Default)]
struct Capture(Rc<RefCell<String>>);
impl Clipboard for Capture {
    fn read_text(&mut self) -> Result<Option<String>, ClipboardError> {
        Ok(None)
    }
    fn write_text(&mut self, s: &str) -> Result<(), ClipboardError> {
        *self.0.borrow_mut() = s.to_string();
        Ok(())
    }
}
fn key(key: Key) -> Event {
    Event::KeyDown {
        keypad: false,
        key,
        modifiers: Modifiers::default(),
    }
}
fn mouse(pos: Point, down: bool) -> Event {
    let button = MouseButton::Left;
    let modifiers = Modifiers::default();
    if down {
        Event::PointerDown {
            pos,
            button,
            modifiers,
        }
    } else {
        Event::PointerUp {
            pos,
            button,
            modifiers,
        }
    }
}
fn click<W: Widget>(h: &mut HeadlessHost<W>, p: Point) {
    assert_eq!(
        h.dispatch(&Event::PointerMove(p)).cursor,
        Some(rusty_gui::input::CursorIcon::Pointer)
    );
    assert!(h.dispatch(&mouse(p, true)).request_focus);
    assert!(!h.context().is_focus_visible(h.widget.id()));
    assert!(h.dispatch(&mouse(p, false)).handled);
}
const DOC: &str = "# Heading\n[Open](/guide)\n- [ ] Test\n```rust\nfn main() {}\n```\n\n> note\n\n| A | B |\n|---|---|\n|α|β|";
#[test]
fn audit_and_copy_in_both_densities_and_modes() {
    for t in [Theme::default_dark(), Theme::default_light()] {
        for compact in [false, true] {
            let clipboard = Capture::default();
            let code = "let long = 100; ".repeat(8) + "\n" + &"// row\n".repeat(40);
            let mut h = HeadlessHost::new(
                CodeBlock::new(Language::Rust, &code)
                    .line_numbers(true)
                    .with_clipboard(clipboard.clone()),
                t.clone(),
                320,
                220,
                2.,
                compact,
            );
            let findings = h.audit();
            assert!(findings.is_empty(), "{findings:?}");
            let p = h.widget.copy_bounds().center();
            assert!(h.widget.copy_bounds().height >= if compact { 44. } else { 24. });
            h.dispatch(&mouse(p, true));
            h.dispatch(&mouse(Point::new(0., 0.), false));
            assert!(clipboard.0.borrow().is_empty());
            click(&mut h, p);
            assert_eq!(*clipboard.0.borrow(), code);
            assert!(h.widget.copied());
            h.step_tick(2500.);
            assert!(!h.widget.copied());
            assert!(h.dispatch(&key(Key::End)).handled);
            assert!(h.dispatch(&key(Key::ArrowRight)).handled);
            assert!(h.widget.scroll_offset().y > 0. && h.widget.scroll_offset().x > 0.);
            h.dispatch(&key(Key::Enter));
            assert!(h.widget.copied());
            let _ = h.render();
            let mut view =
                HeadlessHost::new(MarkdownView::new(DOC), t.clone(), 320, 260, 2., compact);
            let findings = view.audit();
            assert!(findings.is_empty(), "{findings:?}");
            assert!(view.dispatch(&key(Key::Tab)).request_focus);
            assert!(view.context().is_focus_visible(view.widget.id()));
            view.dispatch(&key(Key::Enter));
            assert_eq!(view.widget.take_activated_link().as_deref(), Some("/guide"));
            view.dispatch(&key(Key::Tab));
            view.dispatch(&key(Key::Character(' ')));
            assert_eq!(view.widget.take_toggled_task(), Some((0, true)));
            view.dispatch(&key(Key::Tab));
            assert!(view.widget.scroll_offset() > 0.);
            assert!(view.audit().is_empty());
            let _ = view.render();
        }
    }
}
#[test]
fn embedded_controls_are_pointer_and_keyboard_accessible() {
    let clipboard = Capture::default();
    let mut h = HeadlessHost::new(
        MarkdownView::from_document(parse(DOC)).with_clipboard(clipboard.clone()),
        Theme::default_dark(),
        480,
        640,
        2.,
        false,
    );
    let tree = h.layout();
    let link = tree
        .children
        .iter()
        .find(|n| n.label == "Link")
        .unwrap()
        .bounds
        .center();
    let task = tree
        .children
        .iter()
        .find(|n| n.label == "Task")
        .unwrap()
        .bounds
        .center();
    let copy = tree
        .children
        .iter()
        .find(|n| n.label == "CodeBlock")
        .unwrap()
        .children
        .iter()
        .find(|n| n.label == "Copy")
        .unwrap()
        .bounds
        .center();
    click(&mut h, link);
    assert_eq!(h.widget.take_activated_link().as_deref(), Some("/guide"));
    assert_eq!(h.widget.take_activated_link(), None);
    click(&mut h, task);
    assert_eq!(h.widget.take_toggled_task(), Some((0, true)));
    click(&mut h, copy);
    assert_eq!(&*clipboard.0.borrow(), "fn main() {}");
    clipboard.0.borrow_mut().clear();
    h.dispatch(&key(Key::Enter));
    assert_eq!(&*clipboard.0.borrow(), "fn main() {}");
    assert!(h.is_tick_armed());
    h.step_tick(2500.);
    assert!(!h.is_tick_armed());
}

#[test]
fn escapes_at_openers_and_nested_formatting() {
    let doc = parse(r"**\*yes\*** and *a **bold** word* [\*label](#top)");
    let [Block::Paragraph(parts)] = &doc.blocks[..] else {
        panic!()
    };
    assert!(
        matches!(&parts[..],[Inline::Bold(first),_,Inline::Italic(second),_,Inline::Link{label,..}]
        if first==&[Inline::Text("*yes*".into())] && matches!(second[1],Inline::Bold(_)) && label==&[Inline::Text("*label".into())]),
        "{parts:?}"
    );
}

#[test]
fn adjacent_wrapped_links_have_independent_targets() {
    for compact in [true, false] {
        for w in [220, 240, 260, 280, 300, 320] {
            let mut h = HeadlessHost::new(
                MarkdownView::new(
                    "[a rather long label with some text](#a)[X](#b)[Y](#c)\n\n- [ ] [one](#1) [two](#2)",
                ),
                Theme::default_light(),
                w,
                300,
                2.,
                compact,
            );
            let findings = h.audit();
            assert!(findings.is_empty(), "{findings:?}");
        }
    }
}

#[test]
fn scroll_blur_failures_and_tick_lifetime() {
    struct Failure;
    impl Clipboard for Failure {
        fn read_text(&mut self) -> Result<Option<String>, ClipboardError> {
            Ok(None)
        }
        fn write_text(&mut self, _: &str) -> Result<(), ClipboardError> {
            Err(ClipboardError::Failed("offline".into()))
        }
    }
    let mut h = HeadlessHost::new(
        CodeBlock::new(Language::Python, "pass\n".repeat(60))
            .line_numbers(false)
            .with_clipboard(Failure),
        Theme::default_dark(),
        280,
        200,
        2.,
        false,
    );
    h.layout();
    let p = h.widget.copy_bounds().center();
    click(&mut h, p);
    assert!(!h.widget.copied());
    h.dispatch(&Event::PointerMove(Point::ZERO));
    assert!(h.is_tick_armed());
    h.dispatch(&Event::FocusLost);
    assert!(!h.is_tick_armed());
    h.dispatch(&Event::FocusGained);
    h.dispatch(&Event::Scroll {
        pos: p,
        delta_x: 0.,
        delta_y: 64.,
        modifiers: Modifiers::default(),
    });
    assert_eq!(h.widget.scroll_offset().y, 64.);
    h.dispatch(&key(Key::Home));
    assert_eq!(h.widget.scroll_offset().y, 0.);
    let mut view = HeadlessHost::new(
        MarkdownView::new(DOC),
        Theme::default_light(),
        280,
        200,
        2.,
        true,
    );
    view.layout();
    view.dispatch(&Event::KeyDown {
        keypad: false,
        key: Key::Tab,
        modifiers: Modifiers {
            shift: true,
            ..Default::default()
        },
    });
    assert!(view.widget.scroll_offset() > 0.);
    view.dispatch(&key(Key::End));
    let end = view.widget.scroll_offset();
    view.dispatch(&key(Key::PageUp));
    assert!(view.widget.scroll_offset() < end);
    view.dispatch(&key(Key::Home));
    assert_eq!(view.widget.scroll_offset(), 0.);
    view.dispatch(&key(Key::Escape));
    assert_eq!(view.focused, None);
}

#[test]
fn numbers_stop_at_method_calls_and_ranges() {
    let tokens = highlight_line(Language::Rust, "2_u64.pow(2) + 0.25 + (1..3)");
    assert!(
        tokens
            .iter()
            .any(|s| s.kind == TokenKind::Function && s.text == "pow")
    );
    assert_eq!(
        tokens
            .iter()
            .filter(|s| s.kind == TokenKind::Number)
            .map(|s| s.text.as_str())
            .collect::<Vec<_>>(),
        ["2_u64", "2", "0.25", "1", "3"]
    );
}

#[test]
fn shift_wheel_scrolls_code_without_moving_document() {
    let source = format!(
        "~~~rust\n{}\n~~~\n\n{}",
        "let x = 1; ".repeat(20),
        "more\n\n".repeat(30)
    );
    let mut h = HeadlessHost::new(
        MarkdownView::new(source),
        Theme::default_light(),
        320,
        240,
        2.,
        false,
    );
    let pos = h.layout().children[0].bounds.center();
    let event = Event::Scroll {
        pos,
        delta_x: 0.,
        delta_y: 40.,
        modifiers: Modifiers {
            shift: true,
            ..Default::default()
        },
    };
    assert!(h.dispatch(&event).handled);
    assert_eq!(h.widget.scroll_offset(), 0.);
}

#[test]
fn outer_ring_is_keyboard_only() {
    let mut h = HeadlessHost::new(
        CodeBlock::new(Language::Rust, "fn f() {}").with_clipboard(Capture::default()),
        Theme::default_light(),
        320,
        180,
        2.,
        false,
    );
    let r = h.layout().bounds;
    let x = ((r.x - h.theme.focus_offset - h.theme.focus_width * 0.5) * 2.) as u32;
    let y = (r.center().y * 2.) as u32;
    h.dispatch(&key(Key::Tab));
    assert_eq!(h.render().pixel(x, y), h.theme.palette.focus);
    h.dispatch(&mouse(r.center(), true));
    h.dispatch(&mouse(r.center(), false));
    assert_eq!(h.render().pixel(x, y), h.theme.palette.bg);
}
