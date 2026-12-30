//! RichTextEditor: keyboard, pointer, clipboard, input method, mentions and layout audits.
use rusty_gui::{
    clipboard::{Clipboard, MemoryClipboard},
    platform::headless::HeadlessHost,
    richtext::{BlockKind, ImageSyntax},
    widgets::{Mention, RichTextEditor},
    *,
};
use std::{cell::RefCell, rc::Rc};

#[derive(Clone, Default)]
struct Shared(Rc<RefCell<MemoryClipboard>>);
impl Clipboard for Shared {
    fn read_text(&mut self) -> Result<Option<String>, ClipboardError> {
        self.0.borrow_mut().read_text()
    }
    fn write_text(&mut self, text: &str) -> Result<(), ClipboardError> {
        self.0.borrow_mut().write_text(text)
    }
    fn read_html(&mut self) -> Result<Option<String>, ClipboardError> {
        self.0.borrow_mut().read_html()
    }
    fn write_rich(&mut self, text: &str, html: &str) -> Result<(), ClipboardError> {
        self.0.borrow_mut().write_rich(text, html)
    }
}

const DOC: &str = "# Plan\n\nWrite **bold**, *italic*, ~~old~~, `code` and a [link](https://example.com).\n\n> A quoted line\n\n- first\n  - nested\n- [x] done\n- [ ] todo\n\n1. one\n2. two\n\n```rust\nlet x = 1;\n```";

fn host(editor: RichTextEditor, theme: Theme, compact: bool) -> HeadlessHost<RichTextEditor> {
    HeadlessHost::new(editor, theme, 360, 420, 2., compact)
}
fn focused(mut h: HeadlessHost<RichTextEditor>) -> HeadlessHost<RichTextEditor> {
    let c = h.layout().bounds.center();
    h.dispatch(&down(c));
    h.dispatch(&up(c));
    h
}
fn down(pos: Point) -> Event {
    Event::PointerDown {
        pos,
        button: MouseButton::Left,
        modifiers: Modifiers::default(),
    }
}
fn up(pos: Point) -> Event {
    Event::PointerUp {
        pos,
        button: MouseButton::Left,
        modifiers: Modifiers::default(),
    }
}
fn key(key: Key, m: Modifiers) -> Event {
    Event::KeyDown {
        key,
        modifiers: m,
        keypad: false,
    }
}
fn primary() -> Modifiers {
    Modifiers {
        meta: true,
        ..Default::default()
    }
}
fn typed(h: &mut HeadlessHost<RichTextEditor>, text: &str) {
    h.dispatch(&Event::TextInput(text.into()));
}
fn md(h: &HeadlessHost<RichTextEditor>) -> String {
    h.widget.markdown(ImageSyntax::Markdown)
}

#[test]
fn four_mode_audits_are_clean_and_render_is_not_blank() {
    for theme in [Theme::default_dark(), Theme::default_light()] {
        for compact in [false, true] {
            let mut h = host(
                RichTextEditor::new().with_markdown(DOC),
                theme.clone(),
                compact,
            );
            assert!(h.audit().is_empty(), "{:?}", h.audit());
            h.focused = Some(h.widget.id());
            let pm = h.render();
            assert!(pm.data.chunks(4).any(|p| p[..3] != pm.data[..3]));
            let mut empty = host(
                RichTextEditor::new().with_placeholder("Details"),
                theme.clone(),
                compact,
            );
            assert!(empty.audit().is_empty());
            let _ = empty.render();
        }
    }
}

#[test]
fn pointer_click_focuses_and_typing_edits_the_document() {
    let mut h = host(RichTextEditor::new(), Theme::default_dark(), false);
    let r = h.layout().bounds;
    let resp = h.dispatch(&down(r.center()));
    assert!(resp.request_focus);
    h.dispatch(&up(r.center()));
    typed(&mut h, "Hello");
    h.dispatch(&key(Key::Enter, Modifiers::default()));
    typed(&mut h, "World");
    assert_eq!(md(&h), "Hello\n\nWorld");
    assert!(h.widget.take_changed());
    assert!(!h.widget.take_changed());
}

#[test]
fn keys_ignore_events_without_focus() {
    let mut h = host(RichTextEditor::new(), Theme::default_dark(), false);
    h.layout();
    assert!(!h.dispatch(&key(Key::Character('b'), primary())).handled);
    assert!(!h.dispatch(&Event::TextInput("x".into())).handled);
    assert_eq!(md(&h), "");
}

#[test]
fn formatting_shortcuts_toggle_marks_blocks_and_undo() {
    let mut h = focused(host(RichTextEditor::new(), Theme::default_light(), false));
    typed(&mut h, "word");
    h.dispatch(&key(Key::Character('a'), primary()));
    h.dispatch(&key(Key::Character('b'), primary()));
    assert_eq!(md(&h), "**word**");
    h.dispatch(&key(Key::Character('i'), primary()));
    h.dispatch(&key(Key::Character('u'), primary()));
    h.dispatch(&key(
        Key::Character('x'),
        Modifiers {
            meta: true,
            shift: true,
            ..Default::default()
        },
    ));
    h.dispatch(&key(Key::Character('e'), primary()));
    let doc = h.widget.doc().blocks[0].runs[0].marks.clone();
    assert!(doc.bold && doc.italic && doc.underline && doc.strike && doc.code);
    h.dispatch(&key(Key::Character('z'), primary()));
    h.dispatch(&key(Key::Character('z'), primary()));
    h.dispatch(&key(Key::Character('z'), primary()));
    h.dispatch(&key(Key::Character('z'), primary()));
    h.dispatch(&key(Key::Character('z'), primary()));
    assert_eq!(md(&h), "word");
    h.dispatch(&key(
        Key::Character('z'),
        Modifiers {
            meta: true,
            shift: true,
            ..Default::default()
        },
    ));
    assert_eq!(md(&h), "**word**");
    h.dispatch(&key(
        Key::Character('8'),
        Modifiers {
            meta: true,
            shift: true,
            ..Default::default()
        },
    ));
    assert_eq!(md(&h), "- **word**");
    h.dispatch(&key(
        Key::Character('1'),
        Modifiers {
            meta: true,
            alt: true,
            ..Default::default()
        },
    ));
    assert_eq!(h.widget.doc().blocks[0].kind, BlockKind::Heading(1));
}

#[test]
fn list_keys_indent_and_markdown_shortcuts_start_blocks() {
    let mut h = focused(host(RichTextEditor::new(), Theme::default_dark(), false));
    typed(&mut h, "- ");
    typed(&mut h, "a");
    h.dispatch(&key(Key::Enter, Modifiers::default()));
    typed(&mut h, "b");
    assert!(h.dispatch(&key(Key::Tab, Modifiers::default())).handled);
    assert_eq!(md(&h), "- a\n  - b");
    assert!(
        h.dispatch(&key(
            Key::Tab,
            Modifiers {
                shift: true,
                ..Default::default()
            }
        ))
        .handled
    );
    assert!(
        !h.dispatch(&key(
            Key::Tab,
            Modifiers {
                shift: true,
                ..Default::default()
            }
        ))
        .handled
    );
    h.dispatch(&key(Key::Enter, primary()));
    assert_eq!(md(&h), "- a\n- b");
}

#[test]
fn arrow_keys_home_end_and_vertical_motion_follow_wrapped_lines() {
    let mut h = focused(host(
        RichTextEditor::new().with_markdown("first line\n\nsecond line is long enough to wrap around the narrow editor width for sure ok"),
        Theme::default_dark(),
        false,
    ));
    h.dispatch(&key(Key::Character('a'), primary()));
    h.dispatch(&key(Key::ArrowLeft, Modifiers::default()));
    assert_eq!(h.widget.editor().selection().head, richtext::Pos::new(0, 0));
    h.dispatch(&key(Key::ArrowDown, Modifiers::default()));
    assert_eq!(h.widget.editor().selection().head.block, 1);
    h.dispatch(&key(Key::ArrowDown, Modifiers::default()));
    assert_eq!(h.widget.editor().selection().head.block, 1);
    assert!(h.widget.editor().selection().head.offset > 0);
    h.dispatch(&key(Key::End, Modifiers::default()));
    let end_of_line = h.widget.editor().selection().head.offset;
    h.dispatch(&key(Key::ArrowUp, Modifiers::default()));
    assert!(h.widget.editor().selection().head.offset < end_of_line);
    h.dispatch(&key(
        Key::ArrowDown,
        Modifiers {
            meta: true,
            ..Default::default()
        },
    ));
    assert_eq!(h.widget.editor().selection().head, h.widget.doc().end());
}

#[test]
fn drag_selects_double_click_selects_a_word_and_shift_extends() {
    let mut h = focused(host(
        RichTextEditor::new().with_markdown("alpha beta gamma"),
        Theme::default_dark(),
        false,
    ));
    let r = h.layout().bounds;
    let y = r.y + 14.;
    h.dispatch(&down(Point::new(r.x + 14., y)));
    h.dispatch(&Event::PointerMove(Point::new(r.x + 60., y)));
    h.dispatch(&up(Point::new(r.x + 60., y)));
    assert!(!h.widget.editor().selection().is_collapsed());
    assert!(h.widget.editor().selected_text().starts_with("al"));
    h.dispatch(&Event::MultiClick {
        pos: Point::new(r.x + 14., y),
        button: MouseButton::Left,
        count: 2,
        modifiers: Modifiers::default(),
    });
    assert_eq!(h.widget.editor().selected_text(), "alpha");
    h.dispatch(&Event::MultiClick {
        pos: Point::new(r.x + 14., y),
        button: MouseButton::Left,
        count: 3,
        modifiers: Modifiers::default(),
    });
    assert_eq!(h.widget.editor().selected_text(), "alpha beta gamma");
}

#[test]
fn copy_writes_markdown_and_html_and_paste_reads_html_first() {
    let clip = Shared::default();
    let mut h = focused(host(
        RichTextEditor::new()
            .with_markdown("one **two** three")
            .with_clipboard(clip.clone()),
        Theme::default_dark(),
        false,
    ));
    h.dispatch(&key(Key::Character('a'), primary()));
    h.dispatch(&key(Key::Character('c'), primary()));
    assert_eq!(clip.0.borrow().as_deref(), Some("one **two** three"));
    assert!(
        clip.0
            .borrow_mut()
            .read_html()
            .unwrap()
            .unwrap()
            .contains("<strong>two</strong>")
    );
    h.dispatch(&key(Key::Character('x'), primary()));
    assert_eq!(md(&h), "");
    h.dispatch(&key(Key::Character('v'), primary()));
    assert_eq!(md(&h), "one **two** three");
    // Foreign HTML pastes with its formatting; plain-paste drops it.
    clip.0
        .borrow_mut()
        .write_rich("x y", "<p>x <em>y</em></p><ul><li>z</li></ul>")
        .unwrap();
    h.dispatch(&key(Key::Character('a'), primary()));
    h.dispatch(&key(Key::Character('v'), primary()));
    assert_eq!(md(&h), "x *y*\n\n- z");
    h.dispatch(&key(Key::Character('a'), primary()));
    h.dispatch(&key(
        Key::Character('v'),
        Modifiers {
            meta: true,
            shift: true,
            ..Default::default()
        },
    ));
    assert_eq!(md(&h), "x y");
}

#[test]
fn plain_text_paste_keeps_lines_without_reading_markdown() {
    let clip = Shared::default();
    clip.0.borrow_mut().write_text("a *b*\nc").unwrap();
    let mut h = focused(host(
        RichTextEditor::new().with_clipboard(clip),
        Theme::default_dark(),
        false,
    ));
    h.dispatch(&key(Key::Character('v'), primary()));
    assert_eq!(h.widget.doc().plain_text(), "a *b*\nc");
    assert_eq!(h.widget.doc().blocks.len(), 2);
}

#[test]
fn input_method_preedit_stays_out_of_the_document_until_commit() {
    let mut h = focused(host(
        RichTextEditor::new().with_markdown("ab"),
        Theme::default_dark(),
        false,
    ));
    h.dispatch(&key(Key::ArrowLeft, Modifiers::default()));
    h.dispatch(&Event::Ime(ImeEvent::Start));
    h.dispatch(&Event::Ime(ImeEvent::Preedit {
        text: "にほ".into(),
        selection: Some(0..6),
        replacement: None,
    }));
    assert_eq!(h.widget.doc().plain_text(), "ab");
    let rect = h.widget.ime_cursor_rect(&h.context()).unwrap();
    assert!(rect.height > 0.);
    // Text of the same length in bytes can be narrower.
    let mut caret_after = |text: &str| {
        h.dispatch(&Event::Ime(ImeEvent::Preedit {
            text: text.into(),
            selection: None,
            replacement: None,
        }));
        h.layout();
        h.widget.ime_cursor_rect(&h.context()).unwrap().x
    };
    assert!(caret_after("www") > caret_after("iii"));
    h.render();
    h.dispatch(&Event::Ime(ImeEvent::Commit {
        text: "日本".into(),
        replacement: None,
    }));
    h.dispatch(&Event::Ime(ImeEvent::End));
    assert_eq!(h.widget.doc().plain_text(), "a日本b");
    h.dispatch(&Event::Ime(ImeEvent::Preedit {
        text: "x".into(),
        selection: None,
        replacement: None,
    }));
    h.dispatch(&Event::Ime(ImeEvent::Cancel));
    assert_eq!(h.widget.doc().plain_text(), "a日本b");
    h.dispatch(&Event::Ime(ImeEvent::Preedit {
        text: "y".into(),
        selection: None,
        replacement: None,
    }));
    h.dispatch(&Event::FocusLost);
    assert_eq!(h.widget.doc().plain_text(), "a日本yb");
}

#[test]
fn clicking_a_task_box_toggles_it_and_only_the_box() {
    let mut h = host(
        RichTextEditor::new().with_markdown("- [ ] todo\n- [ ] more"),
        Theme::default_dark(),
        false,
    );
    let r = h.layout().bounds;
    let box_at = Point::new(r.x + 12. + 12., r.y + 6. + 8.);
    h.dispatch(&down(box_at));
    h.dispatch(&up(box_at));
    assert_eq!(md(&h), "- [x] todo\n- [ ] more");
    let text_at = Point::new(r.x + 80., r.y + 6. + 8.);
    h.dispatch(&down(text_at));
    h.dispatch(&up(text_at));
    assert_eq!(md(&h), "- [x] todo\n- [ ] more");
}

#[test]
fn modifier_click_activates_only_safe_links() {
    let mut h = host(
        RichTextEditor::new().with_markdown("[ok](https://example.com) [bad](javascript:x)"),
        Theme::default_dark(),
        false,
    );
    let r = h.layout().bounds;
    let at = Point::new(r.x + 12. + 6., r.y + 6. + 8.);
    h.dispatch(&down(at));
    h.dispatch(&up(at));
    assert_eq!(h.widget.take_activated_link(), None);
    h.dispatch(&Event::PointerDown {
        pos: at,
        button: MouseButton::Left,
        modifiers: primary(),
    });
    assert_eq!(
        h.widget.take_activated_link().as_deref(),
        Some("https://example.com")
    );
    assert_eq!(
        h.dispatch(&Event::PointerMove(at)).cursor,
        Some(input::CursorIcon::Pointer)
    );
    h.dispatch(&key(Key::Character('k'), primary()));
    assert!(h.widget.take_link_request());
    assert!(!h.widget.take_link_request());
}

#[test]
fn mentions_open_filter_accept_and_dismiss_on_the_layer_stack() {
    let layers: Rc<RefCell<LayerStack>> = Rc::default();
    let people = vec![
        Mention {
            id: "u1".into(),
            label: "Ada Lovelace".into(),
        },
        Mention {
            id: "u2".into(),
            label: "Grace Hopper".into(),
        },
        Mention {
            id: "u3".into(),
            label: "Alan Turing".into(),
        },
    ];
    let mut h = focused(host(
        RichTextEditor::new()
            .with_layers(layers.clone())
            .with_people(people),
        Theme::default_dark(),
        false,
    ));
    typed(&mut h, "hi @a");
    assert!(h.widget.overlay_bounds().is_some());
    assert_eq!(layers.borrow().top_interactive(), Some(h.widget.id()));
    h.render();
    typed(&mut h, "d");
    h.dispatch(&key(Key::Enter, Modifiers::default()));
    assert_eq!(h.widget.doc().plain_text(), "hi @Ada Lovelace ");
    assert_eq!(
        h.widget.doc().mentions(),
        vec![("u1".to_string(), "@Ada Lovelace".to_string())]
    );
    assert!(h.widget.overlay_bounds().is_none());
    assert_eq!(layers.borrow().top_interactive(), None);
    // Escape closes only the list; the text stays.
    typed(&mut h, "@g");
    assert!(h.widget.overlay_bounds().is_some());
    assert!(h.dispatch(&key(Key::Escape, Modifiers::default())).handled);
    assert!(h.widget.overlay_bounds().is_none());
    assert_eq!(layers.borrow().top_interactive(), None);
    typed(&mut h, "r");
    assert!(h.widget.overlay_bounds().is_none(), "dismissed for this @");
    // Arrow keys choose; the pointer picks too.
    typed(&mut h, " @");
    assert!(h.widget.overlay_bounds().is_some());
    h.dispatch(&key(Key::ArrowDown, Modifiers::default()));
    h.dispatch(&key(Key::Enter, Modifiers::default()));
    assert!(h.widget.doc().mentions().iter().any(|(id, _)| id == "u2"));
    typed(&mut h, "@t");
    let list = h.widget.overlay_bounds().unwrap();
    h.render();
    h.dispatch(&down(Point::new(list.x + 8., list.y + 6.)));
    assert!(h.widget.doc().mentions().iter().any(|(id, _)| id == "u3"));
    // Mentions are not offered mid-word.
    typed(&mut h, "x@a");
    assert!(h.widget.overlay_bounds().is_none());
}

#[test]
fn caret_blinks_on_demand_and_stays_solid_with_reduced_motion() {
    let mut h = focused(host(
        RichTextEditor::new().with_markdown("x"),
        Theme::default_dark(),
        false,
    ));
    assert!(h.dispatch(&Event::Tick { dt_ms: 16. }).request_tick);
    assert!(h.dispatch(&Event::Tick { dt_ms: 600. }).needs_repaint);
    assert!(!h.dispatch(&Event::FocusLost).request_tick);
    assert!(!h.dispatch(&Event::Tick { dt_ms: 16. }).request_tick);
    let mut calm = Theme::default_dark();
    calm.motion.reduced = true;
    let mut r = focused(host(RichTextEditor::new(), calm, false));
    assert!(!r.dispatch(&Event::Tick { dt_ms: 600. }).request_tick);
    assert!(
        !r.dispatch(&key(Key::Character('b'), primary()))
            .request_tick
    );
}

#[test]
fn disabled_editor_ignores_input() {
    let mut e = RichTextEditor::new().with_markdown("x");
    e.set_disabled(true);
    let mut h = host(e, Theme::default_dark(), false);
    let c = h.layout().bounds.center();
    assert!(!h.dispatch(&down(c)).request_focus);
    assert!(h.audit().is_empty());
}

#[test]
fn scrolling_clamps_and_keeps_the_caret_in_view() {
    let long: String = (0..60)
        .map(|i| format!("line {i}"))
        .collect::<Vec<_>>()
        .join("\n\n");
    let mut h = focused(host(
        RichTextEditor::new().with_markdown(&long),
        Theme::default_dark(),
        false,
    ));
    let r = h.layout().bounds;
    assert!(
        h.dispatch(&Event::Scroll {
            pos: r.center(),
            delta_x: 0.,
            delta_y: 400.,
            modifiers: Modifiers::default()
        })
        .handled
    );
    h.dispatch(&Event::Scroll {
        pos: r.center(),
        delta_x: 0.,
        delta_y: 1.0e6,
        modifiers: Modifiers::default(),
    });
    h.render();
    h.dispatch(&key(Key::ArrowDown, primary()));
    h.dispatch(&key(Key::ArrowUp, primary()));
    typed(&mut h, "!");
    h.render();
    assert!(h.widget.doc().plain_text().starts_with("!line 0"));
}

/// A box that grows with its text kept the place it had scrolled to while it was small.
#[test]
fn a_box_that_grew_shows_its_text_from_the_start() {
    let long = vec!["a line"; 20].join("\n\n");
    let mut editor = RichTextEditor::new().with_markdown(&long);
    let theme = Theme::default_dark();
    let host = HeadlessHost::new(RichTextEditor::new(), theme, 360, 420, 1., true);
    let ctx = host.context();
    let small = Rect::new(0., 0., 360., 120.);
    editor.layout(small, &ctx);
    let end = Event::Scroll {
        pos: small.center(),
        delta_x: 0.,
        delta_y: 1.0e6,
        modifiers: Modifiers::default(),
    };
    assert!(editor.handle_event(&end, &ctx).handled);
    editor.layout(Rect::new(0., 0., 360., 4000.), &ctx);
    editor.layout(small, &ctx);
    let start = Event::Scroll {
        pos: small.center(),
        delta_x: 0.,
        delta_y: -1.,
        modifiers: Modifiers::default(),
    };
    assert!(
        !editor.handle_event(&start, &ctx).handled,
        "it is at its start"
    );
}

const LINKED: &str = "Read the [docs](https://example.com/docs) first.\n\n- one\n- two";

#[test]
fn a_reader_is_flowing_text_with_no_box_and_reports_its_height() {
    for compact in [false, true] {
        let mut h = host(
            RichTextEditor::new().with_markdown(LINKED).with_reader(),
            Theme::default_light(),
            compact,
        );
        let node = h.layout();
        assert_eq!(node.padding, Insets::ZERO, "no padding");
        assert!(!node.interactive, "a reader takes no focus");
        let height = h.widget.content_height();
        assert!(height > 20.0 && height < 160.0, "{height}");
        assert!(h.audit().is_empty(), "compact={compact}: {:?}", h.audit());
        // No fill and no border: the corner shows the host background.
        let pm = h.render();
        let bg = Theme::default_light().palette.bg;
        let corner = h.read_pixel(Point::new(24.5, 24.5)).expect("pixel");
        assert_eq!(corner, bg, "corner is the surrounding surface");
        assert!(pm.data.chunks(4).any(|p| p[..3] != pm.data[..3]));
    }
}

#[test]
fn a_plain_click_on_a_link_activates_it_and_never_takes_focus() {
    let mut h = host(
        RichTextEditor::new().with_markdown(LINKED).with_reader(),
        Theme::default_light(),
        false,
    );
    let node = h.layout();
    // The link text starts a few characters in on the first line.
    let y = node.bounds.y + 8.0;
    let mut hit = None;
    let mut x = node.bounds.x + 2.0;
    while x < node.bounds.x + 200.0 {
        let resp = h.dispatch(&down(Point::new(x, y)));
        assert!(!resp.request_focus);
        h.dispatch(&up(Point::new(x, y)));
        if let Some(url) = h.widget.take_activated_link() {
            hit = Some(url);
            break;
        }
        x += 6.0;
    }
    assert_eq!(hit.as_deref(), Some("https://example.com/docs"));
    let before = md(&h);
    h.dispatch(&Event::TextInput("typed".into()));
    assert_eq!(md(&h), before, "a reader ignores typing");
}

#[test]
fn a_reader_shows_a_pointer_over_a_link_and_the_default_cursor_elsewhere() {
    let mut h = host(
        RichTextEditor::new().with_markdown(LINKED).with_reader(),
        Theme::default_light(),
        false,
    );
    let node = h.layout();
    let y = node.bounds.y + 8.0;
    let mut saw_pointer = false;
    let mut x = node.bounds.x + 2.0;
    while x < node.bounds.x + 200.0 {
        if h.dispatch(&Event::PointerMove(Point::new(x, y))).cursor
            == Some(rusty_gui::input::CursorIcon::Pointer)
        {
            saw_pointer = true;
        }
        x += 6.0;
    }
    assert!(saw_pointer);
    let resp = h.dispatch(&Event::PointerMove(Point::new(
        node.bounds.x + 2.0,
        y + 60.0,
    )));
    assert_ne!(resp.cursor, Some(rusty_gui::input::CursorIcon::Text));
}

#[test]
fn a_shorter_document_set_before_the_next_layout_does_not_panic() {
    for reader in [false, true] {
        let editor = RichTextEditor::new().with_markdown(DOC);
        let editor = if reader { editor.with_reader() } else { editor };
        let mut h = host(editor, Theme::default_dark(), false);
        let bottom = Point::new(40., 400.);
        h.layout();
        h.dispatch(&down(Point::new(40., 20.)));
        h.widget.set_markdown("x");
        h.dispatch(&Event::PointerMove(bottom));
        h.dispatch(&up(bottom));
        h.widget.set_doc(rusty_gui::richtext::Doc::default());
        h.dispatch(&down(bottom));
        h.render();
    }
}

#[test]
fn a_paste_over_the_size_cap_falls_back_to_plain_text() {
    let mut clip = Shared::default();
    let huge = format!("<p>{}</p>", "a".repeat(5 * 1024 * 1024));
    clip.write_rich("small", &huge).expect("clipboard");
    let mut h = focused(host(
        RichTextEditor::new().with_clipboard(clip),
        Theme::default_dark(),
        false,
    ));
    h.dispatch(&key(Key::Character('v'), primary()));
    assert_eq!(h.widget.doc().plain_text(), "small");
}

#[test]
fn a_reader_link_activates_on_release_over_its_own_text() {
    let mut h = host(
        RichTextEditor::new().with_markdown(LINKED).with_reader(),
        Theme::default_light(),
        false,
    );
    let node = h.layout();
    let y = node.bounds.y + 8.0;
    let on: Vec<f32> = (0..100)
        .map(|i| node.bounds.x + 2.0 + i as f32 * 3.0)
        .filter(|&x| {
            h.dispatch(&Event::PointerMove(Point::new(x, y))).cursor
                == Some(rusty_gui::input::CursorIcon::Pointer)
        })
        .collect();
    let link = Point::new(on[on.len() / 2], y);
    // Press, drag off, release.
    h.dispatch(&down(link));
    assert_eq!(h.widget.take_activated_link(), None);
    h.dispatch(&up(Point::new(node.bounds.x + 2.0, y)));
    assert_eq!(h.widget.take_activated_link(), None);
    // Blank space beside and below the text is not the link.
    for pos in [
        Point::new(node.bounds.right() - 2.0, y),
        Point::new(link.x, node.bounds.bottom() + 40.0),
    ] {
        h.dispatch(&down(pos));
        h.dispatch(&up(pos));
        assert_eq!(h.widget.take_activated_link(), None);
    }
}

#[test]
fn a_reader_link_is_reachable_with_the_keyboard() {
    let mut h = host(
        RichTextEditor::new().with_markdown(LINKED).with_reader(),
        Theme::default_light(),
        false,
    );
    h.layout();
    h.dispatch(&key(Key::Tab, Modifiers::default()));
    assert_eq!(h.focused, Some(h.widget.id()));
    h.dispatch(&key(Key::Enter, Modifiers::default()));
    assert_eq!(
        h.widget.take_activated_link().as_deref(),
        Some("https://example.com/docs")
    );
    h.dispatch(&key(Key::Tab, Modifiers::default()));
    assert_eq!(h.focused, None, "Tab past the last link leaves the reader");
}

#[test]
fn control_alt_shortcuts_reach_the_editor() {
    // AltGr typing never arrives as these, so the chords keep working.
    let editor = RichTextEditor::new().with_markdown("keep");
    let mut h = focused(host(editor, Theme::default_dark(), false));
    let chord = Modifiers {
        ctrl: true,
        alt: true,
        ..Default::default()
    };
    assert!(h.dispatch(&key(Key::Character('1'), chord)).handled);
    assert_eq!(md(&h).trim_end(), "# keep");
}

#[test]
fn wrapped_lines_start_at_a_word() {
    let text = "Answer waiting questions while you are away,  then say what was decided.";
    for width in (150..400).step_by(5) {
        let editor = RichTextEditor::new().with_markdown(text);
        let mut h = HeadlessHost::new(editor, Theme::default_dark(), width, 700, 2., true);
        h.layout();
        let scene = h.record_scene();
        let lines: Vec<&str> = (scene.commands.iter())
            .filter_map(|c| match &c.primitive {
                scene::Primitive::TextRun(run) => Some(run.text.as_str()),
                _ => None,
            })
            .collect();
        for line in &lines {
            assert!(!line.starts_with(' '), "{width}: {lines:?}");
        }
        assert_eq!(h.widget.doc().plain_text(), text);
    }
}

/// A browser on a Mac says Command as Control and Meta together.
#[test]
fn command_backspace_clears_the_line_in_a_browser_too() {
    for ctrl in [false, true] {
        let editor = RichTextEditor::new().with_markdown("two words");
        let mut h = focused(host(editor, Theme::default_light(), false));
        h.dispatch(&key(Key::End, Modifiers::default()));
        let command = Modifiers {
            meta: true,
            ctrl,
            ..Default::default()
        };
        h.dispatch(&key(Key::Backspace, command));
        assert_eq!(md(&h), "");
    }
}

/// A log pasted between fences, and typing goes on at its end.
#[test]
fn a_long_block_draws_only_the_lines_in_sight() {
    let log: String = (0..3_000).map(|i| format!("line {i}\n")).collect();
    let editor = RichTextEditor::new().with_markdown(&format!("```\n{log}```"));
    let mut h = focused(host(editor, Theme::default_dark(), false));
    let end = Modifiers {
        ctrl: true,
        meta: cfg!(target_os = "macos"),
        ..Default::default()
    };
    h.dispatch(&key(Key::End, end));
    h.layout();
    let scene = h.record_scene();
    let last = |c: &scene::DrawCommand| matches!(&c.primitive, scene::Primitive::TextRun(r) if r.text.contains("2999"));
    assert!(scene.commands.iter().any(last));
    assert!(scene.commands.len() < 300, "{}", scene.commands.len());
}

#[test]
fn only_current_committed_text_accepts_commands() {
    for compact in [false, true] {
        let mut h = host(RichTextEditor::new(), Theme::default_light(), compact);
        let p = h.layout().bounds.center();
        let kind = if compact {
            PointerKind::Touch
        } else {
            PointerKind::Mouse
        };
        h.dispatch_pointer(&down(p), PointerInfo::new(1, kind));
        h.dispatch_pointer(&up(p), PointerInfo::new(2, kind));
        let old = h.widget.editor().revision();
        typed(&mut h, "@a");
        let sel = h.widget.editor().selection();
        assert!(!h.widget.try_edit_committed(old, |e| e.select_all()));
        assert_eq!(h.widget.editor().selection(), sel);
        assert!(h.widget.overlay_bounds().is_none());
        let rev = h.widget.editor().revision();
        assert!(h.widget.try_edit_committed(rev, |e| e.insert_mention(
            0..2,
            "ada",
            "Ada Lovelace"
        )));
        assert_eq!(h.widget.doc().mentions().len(), 1);
        assert!(
            h.accessibility_tree()
                .find_by_name("Rich text editor")
                .is_some()
        );
        assert!(h.audit().is_empty());
        h.widget.set_disabled(true);
        assert!(
            !h.widget
                .try_edit_committed(h.widget.editor().revision(), |e| e.select_all())
        );
    }
    let mut reader = RichTextEditor::new().with_reader();
    reader.set_disabled(false);
    assert!(!reader.try_edit_committed(0, |e| e.insert_text("edit")));
}

#[test]
fn confirming_composition_never_accepts_a_mention_or_submits() {
    let mut h = focused(host(
        RichTextEditor::new().with_people(vec![Mention {
            id: "ada".into(),
            label: "Ada".into(),
        }]),
        Theme::default_dark(),
        false,
    ));
    typed(&mut h, "@a");
    assert!(h.widget.overlay_bounds().is_some());
    let rev = h.widget.editor().revision();
    h.dispatch(&Event::Ime(ImeEvent::Start));
    assert!(h.widget.is_composing());
    h.dispatch(&Event::Ime(ImeEvent::Preedit {
        text: "d".into(),
        selection: None,
        replacement: None,
    }));
    assert!(h.widget.overlay_bounds().is_none());
    assert!(!h.widget.try_edit_committed(rev, |e| e.insert_text("x")));
    assert!(h.dispatch(&key(Key::Enter, Modifiers::default())).handled);
    h.dispatch(&Event::Ime(ImeEvent::Commit {
        text: "d".into(),
        replacement: None,
    }));
    assert!(!h.widget.is_composing());
    assert_eq!(h.widget.doc().plain_text(), "@ad");
    assert!(h.widget.doc().mentions().is_empty());
    assert!(h.widget.overlay_bounds().is_some());
    h.widget.set_people(vec![]);
    assert!(h.widget.overlay_bounds().is_none());
}

#[test]
fn composing_over_a_selection_is_one_undo_and_cancel_preserves_redo() {
    let mut h = focused(host(
        RichTextEditor::new().with_markdown("**old**"),
        Theme::default_dark(),
        false,
    ));
    h.dispatch(&key(Key::Character('a'), primary()));
    let mark = Event::Ime(ImeEvent::Preedit {
        text: "ka".into(),
        selection: None,
        replacement: None,
    });
    h.dispatch(&Event::Ime(ImeEvent::Start));
    h.dispatch(&mark);
    h.dispatch(&Event::Ime(ImeEvent::Commit {
        text: "か".into(),
        replacement: None,
    }));
    assert_eq!(h.widget.doc().plain_text(), "か");
    h.dispatch(&key(Key::Character('z'), primary()));
    assert_eq!(md(&h), "**old**");
    assert!(!h.widget.editor().selection().is_collapsed());
    h.widget.take_changed();
    h.dispatch(&Event::Ime(ImeEvent::Start));
    h.dispatch(&mark);
    assert!(!h.widget.take_changed());
    assert_eq!(md(&h), "**old**");
    h.dispatch(&Event::Ime(ImeEvent::Cancel));
    assert!(h.widget.editor_mut().redo());
    assert_eq!(h.widget.doc().plain_text(), "か");
}
