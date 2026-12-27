//! Rich document model: editing commands, undo, Markdown and HTML round trips.
use rusty_gui::richtext::{
    BlockKind, Doc, Editor, ImageSyntax, Mark, Pos, Selection, html, markdown,
};

fn md(doc: &Doc) -> String {
    markdown::render(doc, ImageSyntax::Markdown)
}
fn typed(text: &str) -> Editor {
    let mut e = Editor::new(Doc::default());
    e.insert_text(text);
    e
}

#[test]
fn markdown_round_trips_every_block_and_mark() {
    let src = "# Title\n\nSome **bold**, *italic*, ~~gone~~, `code` and a [link](https://example.com/a_b).\n\n> quoted\n\n- one\n  - nested\n- [ ] todo\n- [x] done\n\n1. first\n2. second\n\n```rust\nfn main() {}\n```\n\n---\n\n![pic](https://example.com/p.png)";
    let doc = markdown::parse(src);
    assert_eq!(md(&doc), src);
    assert_eq!(markdown::parse(&md(&doc)), doc);
}

#[test]
fn markdown_parses_marks_into_runs() {
    let doc = markdown::parse("a **b *c*** d");
    let runs = &doc.blocks[0].runs;
    assert_eq!(runs.len(), 4);
    assert!(runs[1].marks.bold && !runs[1].marks.italic);
    assert!(runs[2].marks.bold && runs[2].marks.italic);
    assert_eq!(doc.plain_text(), "a b c d");
}

#[test]
fn markdown_escapes_syntax_in_plain_text() {
    let doc = Doc::from_plain("1+1 *is* # not [bold] _x_\n- not a list\n2. nor this");
    let out = md(&doc);
    assert_eq!(markdown::parse(&out).plain_text(), doc.plain_text());
    assert!(
        markdown::parse(&out)
            .blocks
            .iter()
            .all(|b| b.kind == BlockKind::Paragraph)
    );
}

#[test]
fn markdown_keeps_intra_word_underscores_and_unclosed_delimiters() {
    assert_eq!(
        markdown::parse("snake_case_name and 2 * 3 * 4").plain_text(),
        "snake_case_name and 2 * 3 * 4"
    );
    assert_eq!(markdown::parse("**open").plain_text(), "**open");
}

#[test]
fn image_tag_syntax_reads_and_writes() {
    let doc = markdown::parse("before\n\n[IMAGE:https://example.com/a.png]\n\nafter");
    assert!(
        matches!(&doc.blocks[1].kind, BlockKind::Image { src, .. } if src == "https://example.com/a.png")
    );
    assert_eq!(
        markdown::render(&doc, ImageSyntax::Tag),
        "before\n\n[IMAGE:https://example.com/a.png]\n\nafter"
    );
}

#[test]
fn an_image_inside_a_sentence_splits_the_block_without_losing_text() {
    let doc = markdown::parse("see ![x](u.png) here");
    assert_eq!(doc.blocks.len(), 3);
    assert_eq!(doc.blocks[0].text(), "see ");
    assert_eq!(doc.blocks[2].text(), " here");
}

#[test]
fn html_round_trips_and_reads_foreign_markup() {
    let doc = markdown::parse(
        "## Head\n\nA **b** [l](https://e.com) <u>u</u>\n\n- x\n  - y\n- [x] z\n\n> q\n\n```js\n1 < 2\n```",
    );
    assert_eq!(html::parse(&html::render(&doc)), doc);
    let foreign = "<html><head><style>p{}</style></head><body><!--StartFragment--><p>Hi&nbsp;<b>there</b> &amp; <span style=\"font-weight:700;font-style:italic\">you</span></p><ul><li>a</li><li><input type=checkbox checked> done</li></ul><script>x()</script><h1>T</h1></body></html>";
    let parsed = html::parse(foreign);
    assert_eq!(parsed.blocks[0].text(), "Hi there & you");
    assert!(
        parsed.blocks[0]
            .runs
            .iter()
            .any(|r| r.text == "you" && r.marks.bold && r.marks.italic)
    );
    assert_eq!(parsed.blocks[1].kind, BlockKind::Bullet);
    assert_eq!(parsed.blocks[2].kind, BlockKind::Task { checked: true });
    assert_eq!(parsed.blocks[3].kind, BlockKind::Heading(1));
    assert!(!parsed.plain_text().contains("x()"));
}

#[test]
fn html_drops_script_links() {
    let doc = html::parse("<a href=\"javascript:alert(1)\">x</a>");
    assert!(doc.blocks[0].runs.iter().all(|r| r.marks.link.is_none()));
}

#[test]
fn typing_enter_and_backspace_edit_blocks() {
    let mut e = typed("hello");
    e.enter();
    e.insert_text("world");
    assert_eq!(e.doc().plain_text(), "hello\nworld");
    e.set_selection(Selection::caret(Pos::new(1, 0)));
    e.backspace();
    assert_eq!(e.doc().plain_text(), "helloworld");
    assert_eq!(e.selection().head, Pos::new(0, 5));
}

#[test]
fn block_shortcuts_and_list_exit() {
    let mut e = Editor::new(Doc::default());
    e.insert_text("- ");
    assert_eq!(e.block_kind(), &BlockKind::Bullet);
    e.insert_text("item");
    e.enter();
    assert_eq!(e.doc().blocks.len(), 2);
    assert_eq!(e.doc().blocks[1].kind, BlockKind::Bullet);
    e.enter();
    assert_eq!(e.doc().blocks[1].kind, BlockKind::Paragraph);
    let mut e = Editor::new(Doc::default());
    e.insert_text("## ");
    assert_eq!(e.block_kind(), &BlockKind::Heading(2));
    e.insert_text("T");
    e.enter();
    assert_eq!(e.block_kind(), &BlockKind::Paragraph);
    let mut e = Editor::new(Doc::default());
    e.insert_text("[] ");
    assert_eq!(e.block_kind(), &BlockKind::Task { checked: false });
    let mut e = Editor::new(Doc::default());
    e.insert_text("1. ");
    assert_eq!(e.block_kind(), &BlockKind::Numbered);
}

#[test]
fn code_fence_by_typing_and_enter_inside() {
    let mut e = Editor::new(Doc::default());
    e.insert_text("```rust");
    e.enter();
    assert_eq!(
        e.block_kind(),
        &BlockKind::Code {
            lang: "rust".into()
        }
    );
    e.insert_text("a");
    e.enter();
    e.insert_text("b");
    assert_eq!(e.doc().blocks[0].text(), "a\nb");
    e.enter();
    e.enter();
    assert_eq!(e.doc().blocks.len(), 2);
    assert_eq!(e.doc().blocks[0].text(), "a\nb");
}

#[test]
fn marks_toggle_over_selection_and_at_caret() {
    let mut e = typed("one two");
    e.set_selection(Selection {
        anchor: Pos::new(0, 0),
        head: Pos::new(0, 3),
    });
    e.toggle_mark(Mark::Bold);
    assert_eq!(md(e.doc()), "**one** two");
    assert!(e.is_active(Mark::Bold));
    e.toggle_mark(Mark::Bold);
    assert_eq!(md(e.doc()), "one two");
    e.set_selection(Selection::caret(Pos::new(0, 7)));
    e.toggle_mark(Mark::Italic);
    e.insert_text("!");
    e.insert_text("!");
    assert_eq!(md(e.doc()), "one two*!!*");
}

#[test]
fn link_set_edit_and_clear() {
    let mut e = typed("see docs now");
    e.set_selection(Selection {
        anchor: Pos::new(0, 4),
        head: Pos::new(0, 8),
    });
    e.set_link(Some("https://example.com".into()));
    assert_eq!(md(e.doc()), "see [docs](https://example.com) now");
    e.set_selection(Selection::caret(Pos::new(0, 6)));
    assert_eq!(e.link_at_caret().as_deref(), Some("https://example.com"));
    e.set_link(Some("https://other.example".into()));
    assert_eq!(md(e.doc()), "see [docs](https://other.example) now");
    e.set_link(None);
    assert_eq!(md(e.doc()), "see docs now");
}

#[test]
fn typing_at_the_end_of_a_link_leaves_it() {
    let mut e = typed("a b");
    e.set_selection(Selection {
        anchor: Pos::new(0, 2),
        head: Pos::new(0, 3),
    });
    e.set_link(Some("https://e.com".into()));
    e.set_selection(Selection::caret(Pos::new(0, 3)));
    e.insert_text("c");
    assert_eq!(md(e.doc()), "a [b](https://e.com)c");
}

#[test]
fn undo_redo_coalesces_typing_and_restores_selection() {
    let mut e = Editor::new(Doc::default());
    for c in "abc".chars() {
        e.insert_text(&c.to_string());
    }
    e.enter();
    e.insert_text("d");
    assert!(e.undo());
    assert_eq!(e.doc().plain_text(), "abc\n");
    assert!(e.undo());
    assert_eq!(e.doc().plain_text(), "abc");
    assert!(e.undo());
    assert_eq!(e.doc().plain_text(), "");
    assert!(!e.undo());
    assert!(e.redo() && e.redo() && e.redo());
    assert_eq!(e.doc().plain_text(), "abc\nd");
    assert!(!e.redo());
    e.undo();
    e.insert_text("x");
    assert!(!e.can_redo());
}

#[test]
fn delete_across_blocks_merges_and_keeps_formatting() {
    let mut e = Editor::new(markdown::parse("# Head\n\nbody **bold** text"));
    e.set_selection(Selection {
        anchor: Pos::new(0, 2),
        head: Pos::new(1, 5),
    });
    e.backspace();
    assert_eq!(md(e.doc()), "# He**bold** text");
    assert_eq!(e.selection().head, Pos::new(0, 2));
}

#[test]
fn indent_outdent_and_task_toggle() {
    let mut e = Editor::new(markdown::parse("- a\n- b"));
    e.set_selection(Selection::caret(Pos::new(1, 1)));
    assert!(e.indent(1));
    assert_eq!(md(e.doc()), "- a\n  - b");
    assert!(e.indent(-1));
    assert!(!e.indent(-1));
    e.toggle_block(BlockKind::Task { checked: false });
    assert_eq!(md(e.doc()), "- a\n- [ ] b");
    e.toggle_task(1);
    assert_eq!(md(e.doc()), "- a\n- [x] b");
}

#[test]
fn numbered_lists_renumber_after_edits() {
    let mut e = Editor::new(markdown::parse("1. a\n2. b\n3. c"));
    e.set_selection(Selection::caret(Pos::new(1, 0)));
    e.backspace();
    assert_eq!(md(e.doc()), "1. a\n\nb\n\n1. c");
}

#[test]
fn paste_fragments_merge_into_the_caret_block() {
    let mut e = typed("ab");
    e.set_selection(Selection::caret(Pos::new(0, 1)));
    e.insert_doc(&markdown::parse("**X**"));
    assert_eq!(md(e.doc()), "a**X**b");
    e.insert_doc(&markdown::parse("# H\n\nlast"));
    assert_eq!(e.doc().blocks.len(), 2);
    assert!(e.doc().plain_text().ends_with("last") || e.doc().plain_text().contains("last"));
    assert_eq!(e.doc().plain_text().replace('\n', "|"), "aXH|lastb");
}

#[test]
fn copy_selection_as_fragment() {
    let mut e = Editor::new(markdown::parse("one **two**\n\nthree"));
    e.set_selection(Selection {
        anchor: Pos::new(0, 4),
        head: Pos::new(1, 3),
    });
    assert_eq!(md(&e.selected_doc()), "**two**\n\nthr");
    assert_eq!(e.selected_text(), "two\nthr");
}

#[test]
fn images_insert_on_their_own_line_and_delete_cleanly() {
    let mut e = typed("ab");
    e.set_selection(Selection::caret(Pos::new(0, 1)));
    e.insert_image("https://example.com/i.png", "i");
    assert_eq!(md(e.doc()), "a\n\n![i](https://example.com/i.png)\n\nb");
    e.backspace();
    assert_eq!(md(e.doc()), "a\n\nb");
}

#[test]
fn mentions_delete_as_a_whole_and_list_in_order() {
    let mut e = typed("hi @ad");
    e.insert_mention(3..6, "u1", "@Ada");
    assert_eq!(e.doc().plain_text(), "hi @Ada ");
    assert_eq!(
        e.doc().mentions(),
        vec![("u1".to_string(), "@Ada".to_string())]
    );
    e.backspace();
    e.backspace();
    assert_eq!(e.doc().plain_text(), "hi ");
    assert!(e.doc().mentions().is_empty());
}

#[test]
fn word_and_grapheme_movement_cross_blocks() {
    let mut e = Editor::new(Doc::from_plain("ab cd\nef"));
    e.set_selection(Selection::caret(Pos::new(0, 5)));
    e.step(true, false);
    assert_eq!(e.selection().head, Pos::new(1, 0));
    e.step_word(true, false);
    assert_eq!(e.selection().head, Pos::new(1, 2));
    e.step_word(false, true);
    assert_eq!(
        e.selection(),
        Selection {
            anchor: Pos::new(1, 2),
            head: Pos::new(1, 0)
        }
    );
    e.step(false, false);
    assert_eq!(e.selection().head, Pos::new(1, 0));
    let mut e = typed("e\u{301}x");
    e.step(false, false);
    e.step(false, false);
    assert_eq!(e.selection().head, Pos::new(0, 0).max(Pos::new(0, 0)));
}

fn links(doc: &Doc) -> Vec<String> {
    doc.blocks
        .iter()
        .flat_map(|b| b.runs.iter())
        .filter_map(|r| r.marks.link.clone())
        .collect()
}

#[test]
fn deeply_nested_markdown_stays_within_a_small_stack() {
    let worker = std::thread::Builder::new()
        .stack_size(512 * 1024)
        .spawn(|| {
            let stars = markdown::parse(&format!("x{}", "*".repeat(200_000)));
            assert!(stars.plain_text().starts_with('x'));
            assert!(stars.plain_text().len() > 199_000);
            let nested = format!("{}x{}", "[".repeat(50_000), "](u)".repeat(50_000));
            assert!(markdown::parse(&nested).plain_text().contains('x'));
        })
        .expect("thread");
    worker.join().expect("parses without overflowing");
}

#[test]
fn unmatched_markdown_openers_stay_linear() {
    let start = std::time::Instant::now();
    for opener in [
        "[", "![", "`", "``a", "*a ", "<u>", "[IMAGE:", "[a](", "_a ", "~~a ",
    ] {
        // The leading word keeps a run of backticks from opening a fenced block.
        let source = format!("x {}", opener.repeat(100_000 / opener.len()));
        assert!(
            !markdown::parse(&source).plain_text().is_empty(),
            "{opener}"
        );
    }
    assert!(start.elapsed() < std::time::Duration::from_secs(20));
}

#[test]
fn hostile_html_is_read_in_bounded_time_and_memory() {
    let start = std::time::Instant::now();
    html::parse(&"&".repeat(1_000_000));
    html::parse(&"<".repeat(1_000_000));
    html::parse(&"<b>".repeat(300_000));
    html::parse(&"<b>x</b>x".repeat(100_000));
    html::parse(&format!("<pre>{}</pre>", "<i>x</i>y".repeat(100_000)));
    let long = format!(
        "<a href=\"{}\">{}",
        "a".repeat(500_000),
        "<b>x".repeat(160_000)
    );
    assert!(links(&html::parse(&long)).is_empty());
    let repeated = format!(
        "<a href=\"{}\">{}",
        "a".repeat(8_000),
        "<b>x</b>x".repeat(100_000)
    );
    let copied: usize = links(&html::parse(&repeated)).iter().map(String::len).sum();
    assert!(copied <= 4 * 1024 * 1024, "{copied}");
    assert!(start.elapsed() < std::time::Duration::from_secs(20));
}

#[test]
fn unsafe_addresses_are_dropped_by_every_reader_and_the_html_writer() {
    let payloads = [
        "javascript:alert(1)",
        "JaVaScRiPt:alert(1)",
        "\u{1}javascript:alert(1)",
        "java\tscript:alert(1)",
        "data:text/html,x",
        "vbscript:x",
        "file:///etc/passwd",
        "//evil.example/x",
    ];
    for url in payloads {
        let entity = url.replace('\t', "&#9;");
        let mut docs = vec![html::parse(&format!(
            "<a href=\"{entity}\">x</a><img src=\"{entity}\">"
        ))];
        // Markdown ends an address at whitespace, leaving a harmless relative one.
        if !url.contains('\t') {
            docs.push(markdown::parse(&format!(
                "[x]({url}) ![y]({url})\n\n[IMAGE:{url}]"
            )));
        }
        for doc in docs {
            let out = html::render(&doc);
            assert!(
                !out.contains("href") && !out.contains("src="),
                "{url:?}: {out}"
            );
        }
        // A document built by the host is filtered when it is written.
        let mut doc = Doc::from_plain("x");
        doc.blocks[0].runs[0].marks.link = Some(url.into());
        doc.blocks
            .push(rusty_gui::richtext::Block::new(BlockKind::Image {
                src: url.into(),
                alt: "y".into(),
            }));
        let out = html::render(&doc);
        assert!(
            !out.contains("href") && !out.contains("src="),
            "{url:?}: {out}"
        );
    }
}

#[test]
fn markdown_round_trips_awkward_text() {
    let mut doc = Doc::from_plain("label]\nq\nsee!\ncode");
    doc.blocks[0].runs[0].marks.link = Some("https://example.com/a)b".into());
    doc.blocks[1].runs[0].marks.code = true;
    doc.blocks[1].runs[0].text = "a`b``c".into();
    doc.blocks[2].runs[0].marks.code = true;
    doc.blocks[2].runs[0].text = "`tick`".into();
    doc.blocks[3] = rusty_gui::richtext::Block::plain(
        BlockKind::Code { lang: "md".into() },
        "```\ninner\n````",
    );
    doc.blocks
        .push(rusty_gui::richtext::Block::new(BlockKind::Image {
            src: "https://example.com/i(.png".into(),
            alt: "a]b".into(),
        }));
    assert_eq!(markdown::parse(&md(&doc)), doc, "{}", md(&doc));
}

#[test]
fn html_keeps_bare_angle_brackets_and_bounds_list_depth() {
    assert_eq!(html::parse("<p>a < b > c</p>").plain_text(), "a < b > c");
    let deep = html::parse(&format!("{}<li>x</li>", "<ul>".repeat(257)));
    assert!(deep.blocks.iter().any(|b| b.indent == 4 && b.text() == "x"));
}

#[test]
fn replacing_inside_a_character_does_not_panic() {
    let mut e = typed("a\u{1F600}b");
    e.replace_flat(2..3, "x");
    assert_eq!(e.doc().plain_text(), "ax\u{1F600}b");
}

#[test]
fn clear_range_keeps_tokens_and_undo_restores_the_whole_selection() {
    use rusty_gui::richtext::{ClearScope, FormatState};
    let mut e = Editor::new(markdown::parse(
        "> [**café**](https://example.com)\n\n1. *finish*",
    ));
    e.move_to(Pos::new(1, 0), false);
    e.insert_mention(0..0, "ada", "Ada");
    let sel = Selection {
        anchor: e.doc().end(),
        head: Pos::new(0, 1),
    };
    e.set_selection(sel);
    let before = e.doc().clone();
    assert_eq!(e.formatting_state(Mark::Bold), FormatState::Mixed);
    assert!(e.clear_formatting(ClearScope::All));
    assert_eq!(e.doc().plain_text(), before.plain_text());
    assert_eq!(e.doc().mentions(), before.mentions());
    assert_eq!(e.selection(), sel);
    assert!(
        e.doc()
            .blocks
            .iter()
            .all(|b| b.kind == BlockKind::Paragraph && b.indent == 0)
    );
    assert_eq!(e.runs(0)[0].text, "c");
    assert!(e.runs(0)[0].marks.link.is_some());
    assert_eq!(e.runs(0)[1].marks, Default::default());
    assert_eq!(e.formatting_state(Mark::Italic), FormatState::Off);
    let after = e.doc().clone();
    let rev = e.revision();
    assert!(!e.clear_formatting(ClearScope::All));
    assert_eq!(e.revision(), rev);
    assert!(e.undo());
    assert_eq!(e.doc(), &before);
    assert_eq!(e.selection(), sel);
    assert!(e.redo());
    assert_eq!(e.doc(), &after);
}

#[test]
fn clear_at_a_caret_changes_only_future_typing() {
    use rusty_gui::richtext::{ClearScope, FormatState};
    let mut e = Editor::new(markdown::parse("> **hello**"));
    e.move_to(e.doc().end(), false);
    e.toggle_mark(Mark::Italic);
    assert!(e.clear_formatting(ClearScope::Inline));
    assert_eq!(e.formatting_state(Mark::Bold), FormatState::Off);
    assert!(e.undo());
    assert!(e.is_active(Mark::Italic));
    assert!(e.redo());
    e.insert_text(" world");
    assert_eq!(md(e.doc()), "> **hello** world");
    let mut empty = Editor::new(Doc::default());
    assert!(!empty.clear_formatting(ClearScope::All));
    assert!(!empty.can_undo());
}
