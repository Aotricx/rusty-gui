//! ProseMirror-style JSON documents, the shape the notes plugin stores for rich notes.
use rusty_gui::ipc::json::{JsonValue, parse_json};
use rusty_gui::richtext::{BlockKind, Doc, html, markdown, prosemirror};

const SAMPLE: &str = "# Title\n\nSome **bold**, *italic*, ~~gone~~, `code` and a [link](https://example.com/a).\n\n> quoted\n\n- one\n  - nested\n- [ ] todo\n- [x] done\n\n1. first\n2. second\n\n```rust\nfn main() {}\n```\n\n---\n\n![pic](https://example.com/p.png)";

#[test]
fn every_block_and_mark_round_trips_through_json() {
    let doc = markdown::parse(SAMPLE);
    let json = prosemirror::render(&doc);
    assert_eq!(json.get("type").and_then(JsonValue::as_str), Some("doc"));
    let back = prosemirror::parse(&json).expect("parses");
    assert_eq!(back, doc);
    let text = prosemirror::render_string(&doc);
    assert_eq!(prosemirror::parse_str(&text).expect("text parses"), doc);
}

#[test]
fn the_output_uses_the_node_and_mark_names_of_the_original() {
    let doc = markdown::parse(
        "**b** *i* ~~s~~ `c` [l](https://x.test)\n\n- a\n  - b\n\n1. n\n\nline  \nbreak",
    );
    let s = prosemirror::render_string(&doc);
    for name in [
        "\"paragraph\"",
        "\"strong\"",
        "\"em\"",
        "\"strike\"",
        "\"code\"",
        "\"link\"",
        "\"bullet_list\"",
        "\"list_item\"",
        "\"ordered_list\"",
        "\"hard_break\"",
        "\"href\"",
    ] {
        assert!(s.contains(name), "missing {name} in {s}");
    }
    let tree = parse_json(&s).expect("valid json");
    let list = &tree
        .get("content")
        .and_then(|c| c.index(1))
        .expect("list")
        .clone();
    assert_eq!(
        list.get("type").and_then(JsonValue::as_str),
        Some("bullet_list")
    );
    let inner = list
        .get("content")
        .and_then(|c| c.index(0))
        .and_then(|i| i.get("content"))
        .expect("item");
    assert_eq!(
        inner
            .index(1)
            .and_then(|n| n.get("type"))
            .and_then(JsonValue::as_str),
        Some("bullet_list"),
        "nested list sits inside its item"
    );
}

#[test]
fn a_document_from_another_editor_is_read_leniently() {
    let src = r#"{"type":"doc","content":[
      {"type":"heading","attrs":{"level":2},"content":[{"type":"text","text":"Plan"}]},
      {"type":"paragraph","content":[{"type":"text","text":"hi "},{"type":"text","text":"there","marks":[{"type":"bold"},{"type":"italic"}]},{"type":"hard_break"},{"type":"text","text":"next"}]},
      {"type":"bulletList","content":[{"type":"listItem","content":[{"type":"paragraph","content":[{"type":"text","text":"x"}]}]}]},
      {"type":"taskList","content":[{"type":"taskItem","attrs":{"checked":true},"content":[{"type":"paragraph","content":[{"type":"text","text":"done"}]}]}]},
      {"type":"codeBlock","attrs":{"language":"rs"},"content":[{"type":"text","text":"a\nb"}]},
      {"type":"blockquote","content":[{"type":"paragraph","content":[{"type":"text","text":"q"}]}]},
      {"type":"widget","content":[{"type":"paragraph","content":[{"type":"text","text":"kept"}]}]},
      {"type":"table","content":[{"type":"table_row","content":[
        {"type":"table_cell","content":[{"type":"paragraph","content":[{"type":"text","text":"a"}]}]},
        {"type":"table_cell","content":[{"type":"paragraph","content":[{"type":"text","text":"b"}]}]}]}]}
    ]}"#;
    let doc = prosemirror::parse_str(src).expect("parses");
    assert_eq!(doc.blocks[0].kind, BlockKind::Heading(2));
    assert_eq!(doc.blocks[1].text(), "hi there\nnext");
    assert!(doc.blocks[1].runs[1].marks.bold && doc.blocks[1].runs[1].marks.italic);
    assert_eq!(doc.blocks[2].kind, BlockKind::Bullet);
    assert_eq!(doc.blocks[3].kind, BlockKind::Task { checked: true });
    assert_eq!(doc.blocks[4].kind, BlockKind::Code { lang: "rs".into() });
    assert_eq!(doc.blocks[4].text(), "a\nb");
    assert_eq!(doc.blocks[5].kind, BlockKind::Quote);
    assert_eq!(
        doc.blocks[6].text(),
        "kept",
        "unknown containers keep their text"
    );
    assert_eq!(
        doc.blocks[7].text(),
        "a | b",
        "tables become one line per row"
    );
}

#[test]
fn images_mentions_and_the_plain_text_mirror() {
    let mut doc = markdown::parse("hi ![p](https://x.test/p.png) there");
    assert!(
        doc.blocks
            .iter()
            .any(|b| matches!(b.kind, BlockKind::Image { .. }))
    );
    let json = prosemirror::render(&doc);
    assert_eq!(prosemirror::parse(&json).expect("parses"), doc);
    doc = html::parse("<p>ping <span data-mention=\"u1\">@Ada</span> now</p>");
    assert_eq!(doc.mentions(), vec![("u1".into(), "@Ada".into())]);
    assert_eq!(html::parse(&html::render(&doc)), doc, "HTML keeps mentions");
    let back = prosemirror::parse(&prosemirror::render(&doc)).expect("parses");
    assert_eq!(back.mentions(), doc.mentions());
    let note = prosemirror::note_json(&doc);
    assert_eq!(
        note.get("plainText").and_then(JsonValue::as_str),
        Some("ping @Ada now")
    );
    assert_eq!(note.get("type").and_then(JsonValue::as_str), Some("doc"));
}

#[test]
fn bad_input_is_rejected_and_odd_input_never_panics() {
    assert!(prosemirror::parse_str("nope").is_none());
    assert!(prosemirror::parse_str("{\"type\":\"paragraph\"}").is_none());
    assert_eq!(
        prosemirror::parse_str("{\"type\":\"doc\"}").expect("empty doc"),
        Doc::default()
    );
    let deep = format!(
        "{}{}",
        "{\"type\":\"bullet_list\",\"content\":[{\"type\":\"list_item\",\"content\":[".repeat(28),
        "]}]}".repeat(28)
    );
    let src = format!("{{\"type\":\"doc\",\"content\":[{deep}]}}");
    assert!(prosemirror::parse_str(&src).is_some_and(|d| d.blocks.iter().all(|b| b.indent <= 4)));
    assert!(
        prosemirror::parse_str(
            "{\"type\":\"doc\",\"content\":[1,null,{\"type\":5},{\"type\":\"text\"}]}"
        )
        .is_some()
    );
}

#[test]
fn list_runs_close_when_the_kind_or_depth_changes() {
    let doc = markdown::parse("- a\n\n1. b\n\n- [ ] c\n\ntext\n\n- d\n  - e\n    - f\n- g");
    let back = prosemirror::parse(&prosemirror::render(&doc)).expect("parses");
    assert_eq!(back, doc);
    let s = prosemirror::render_string(&doc);
    assert_eq!(s.matches("\"ordered_list\"").count(), 1);
    assert_eq!(s.matches("\"task_list\"").count(), 1);
}

#[test]
fn the_widget_loads_and_saves_every_format() {
    use rusty_gui::widgets::rich_editor::RichTextEditor;
    let mut w = RichTextEditor::new();
    assert!(w.set_prosemirror(r#"{"type":"doc","content":[{"type":"paragraph","content":[{"type":"text","text":"hi","marks":[{"type":"strong"}]}]}]}"#));
    assert_eq!(
        w.markdown(rusty_gui::richtext::ImageSyntax::Markdown),
        "**hi**"
    );
    assert!(!w.set_prosemirror("[]"), "a bad document is refused");
    assert_eq!(w.doc().plain_text(), "hi", "and leaves the old one alone");
    w.set_html("<h1>T</h1><p>x</p>");
    assert_eq!(w.doc().blocks[0].kind, BlockKind::Heading(1));
    assert_eq!(
        prosemirror::parse_str(&w.prosemirror()).expect("parses"),
        *w.doc()
    );
}

#[test]
fn pictures_keep_their_place_inside_text_and_list_items() {
    let src = r#"{"type":"doc","content":[
      {"type":"paragraph","content":[{"type":"text","text":"a"},{"type":"image","attrs":{"src":"p.png"}},{"type":"text","text":"b"}]},
      {"type":"bullet_list","content":[{"type":"list_item","content":[
        {"type":"paragraph","content":[{"type":"text","text":"c"}]},
        {"type":"paragraph","content":[{"type":"text","text":"d"},{"type":"image","attrs":{"src":"q.png"}},{"type":"text","text":"e"}]}]}]}
    ]}"#;
    let doc = prosemirror::parse_str(src).expect("parses");
    let order: Vec<String> = doc
        .blocks
        .iter()
        .map(|b| match &b.kind {
            BlockKind::Image { src, .. } => src.clone(),
            _ => b.text(),
        })
        .collect();
    assert_eq!(order, ["a", "p.png", "b", "c\nd", "q.png", "e"]);
}

#[test]
fn unsafe_link_marks_and_picture_sources_are_dropped() {
    for url in ["javascript:x", "\\u0001javascript:x", "data:text/html,x"] {
        let src = format!(
            r#"{{"type":"doc","content":[{{"type":"paragraph","content":[{{"type":"text","text":"a","marks":[{{"type":"link","attrs":{{"href":"{url}"}}}}]}}]}},{{"type":"image","attrs":{{"src":"{url}"}}}}]}}"#
        );
        let doc = prosemirror::parse_str(&src).expect("parses");
        let out = html::render(&doc);
        assert!(
            !out.contains("href") && !out.contains("src="),
            "{url}: {out}"
        );
    }
}
