//! What people and models write in messages beyond plain Markdown.
use rusty_gui::markdown::{Block, Flavor, Inline, parse, parse_as};
use rusty_gui::{Theme, platform::headless::HeadlessHost, widgets::MarkdownView};

fn text(parts: &[Inline]) -> String {
    parts
        .iter()
        .map(|p| match p {
            Inline::Text(s) => s.clone(),
            Inline::Code(s) => format!("`{s}`"),
            Inline::Bold(v) => format!("**{}**", text(v)),
            Inline::Italic(v) => format!("*{}*", text(v)),
            Inline::Strike(v) => format!("~~{}~~", text(v)),
            Inline::Link { label, url } => format!("[{}]({url})", text(label)),
        })
        .collect()
}

fn blocks(blocks: &[Block]) -> Vec<String> {
    blocks
        .iter()
        .map(|b| match b {
            Block::Paragraph(v) => text(v),
            Block::Heading { level, content } => format!("{level}# {}", text(content)),
            Block::Quote(b) => format!("> {}", blocks_joined(b)),
            Block::Rule => "---".into(),
            Block::List { items, .. } => items
                .iter()
                .map(|i| format!("- {}", blocks_joined(&i.blocks)))
                .collect::<Vec<_>>()
                .join("; "),
            Block::Table { headers, rows, .. } => std::iter::once(headers)
                .chain(rows)
                .map(|r| r.iter().map(|c| text(c)).collect::<Vec<_>>().join("|"))
                .collect::<Vec<_>>()
                .join("; "),
            Block::Code { code, .. } => format!("```{code}```"),
        })
        .collect()
}

fn blocks_joined(b: &[Block]) -> String {
    blocks(b).join(" / ")
}

#[track_caller]
fn message(source: &str, expected: &[&str]) {
    assert_eq!(
        blocks(&parse_as(source, Flavor::Message).blocks),
        expected,
        "{source}"
    );
}

#[test]
fn a_message_keeps_the_lines_as_they_were_written() {
    message(
        "Name: Ada\nPlace: Bern\n\n- one\n  more\n- two",
        &["Name: Ada\nPlace: Bern", "- one\nmore; - two"],
    );
    message("a  \nb\\\nc", &["a\nb\nc"]);
    message("`a\nb` c", &["`a b` c"]);
    message(
        "text\n| a | b |\n|--|--|\n| 1<br>2 | 3 |",
        &["text", "a|b; 1\n2|3"],
    );
}

#[test]
fn a_page_flows_together_except_where_a_break_is_asked_for() {
    let page = |s| blocks(&parse_as(s, Flavor::Page).blocks);
    assert_eq!(
        page("one\ntwo  \nthree\\\nfour<br>five"),
        ["one two\nthree\nfour\nfive"]
    );
}

#[test]
fn tags_that_shape_text_do_so_and_others_stay_as_typed() {
    message(
        "<b>Bold</b>, <EM>soft</EM>, <del>gone</del>, press <kbd>Ctrl</kbd>+<kbd>K</kbd>",
        &["**Bold**, *soft*, ~~gone~~, press `Ctrl`+`K`"],
    );
    message(
        "H<sub>2</sub>O, 10<sup>-3</sup>, x<sup>th</sup>",
        &["H₂O, 10⁻³, xth"],
    );
    message(
        "<details>\n<summary>Log of <code>make</code></summary>\n\n```\n<b>raw</b>\n```\n\n</details>\n\nafter",
        &["**Log of `make`**", "```<b>raw</b>```", "after"],
    );
    message("<ul><li>one</li><li>two</li></ul>", &["• one\n• two"]);
    message(
        "Vec<String>, <your-name>, a <b and c> d, 1 <b, `<b>x</b>`, a <b> alone",
        &["Vec<String>, <your-name>, a <b and c> d, 1 <b, `<b>x</b>`, a <b> alone"],
    );
    message("<script>alert(1)</script>", &["<script>alert(1)</script>"]);
    message(
        "a &lt;b&gt; &amp;&nbsp;c &hellip; &nope; &",
        &["a <b> & c … &nope; &"],
    );
    message("one\n\n<hr>\n\ntwo", &["one", "---", "two"]);
}

#[test]
fn comments_are_left_out() {
    message("a <!-- hidden --> b", &["a  b"]);
    message("<!-- hidden\n\n- list\n-->\nshown", &["shown"]);
    // What never ends does not take the rest of the message with it.
    message(
        "the sign <!-- opens one\n\nmore",
        &["the sign <!-- opens one", "more"],
    );
    message("`<!-- x -->`", &["`<!-- x -->`"]);
}

#[test]
fn links_find_the_address_given_elsewhere() {
    message(
        "See [the docs][Docs], [docs][] and [docs], not [other].\n\n[docs]: https://example.com/a \"Title\"",
        &[
            "See [the docs](https://example.com/a), [docs](https://example.com/a) and [docs](https://example.com/a), not [other].",
        ],
    );
    message(
        "[a](https://example.com \"Title\") [b](<https://example.com/x>)",
        &["[a](https://example.com) [b](https://example.com/x)"],
    );
    message("[x][y]\n\n[y]: javascript:alert(1)", &["[x][y]"]);
    message(
        "<a href=\"https://example.com?a=1&amp;b=2\">go <b>on</b></a> <a href=\"javascript:x\">no</a>",
        &["[go **on**](https://example.com?a=1&b=2) no"],
    );
    message(
        "a note[^1]\n\n[^1]: the note",
        &["a note[^1]", "[^1]: the note"],
    );
}

#[test]
fn pictures_are_links_and_never_fetched() {
    message(
        "![Chart](https://example.com/c.png) ![](https://example.com/d.png \"t\")",
        &["[Chart](https://example.com/c.png) [Open picture](https://example.com/d.png)"],
    );
    message(
        "[![Build](https://example.com/b.svg)](https://example.com/ci)",
        &["[Build](https://example.com/ci)"],
    );
    message(
        "<p align=\"center\">\n  <img src=\"https://example.com/e.png\" alt=\"Logo\" width=\"40\">\n</p>",
        &["[Logo](https://example.com/e.png)"],
    );
    message("![a](file:///etc/x) ![broken", &["a ![broken"]);
}

#[test]
fn callouts_say_what_they_are() {
    message(
        "> [!WARNING]\n> Hot surface\n>\n> - gloves\n\n> [!other]\n> x",
        &["> **Warning** / Hot surface / - gloves", "> [!other]\nx"],
    );
    message("> [!note]\n>\n> later", &["> **Note** / later"]);
}

#[test]
fn plain_markdown_is_read_as_before() {
    let s = "a\nb <b>c</b> &amp; ![d](https://example.com) \\\ne\n\n[x]: https://example.com\n\n> [!NOTE]";
    assert_eq!(
        blocks(&parse(s).blocks),
        [
            "a b <b>c</b> &amp; ![d](https://example.com) \\ e",
            "[x]: [https://example.com](https://example.com)",
            "> [!NOTE]"
        ]
    );
}

#[test]
fn a_long_message_of_openers_is_read_in_little_time() {
    // Work grows with the text, not with its square.
    for unit in [
        "<code>",
        "<a href=\"x\">",
        "<b>",
        "![",
        "[a][",
        "<!--",
        "&",
        "</b>",
        "<sub>x",
    ] {
        let source = unit.repeat(200_000 / unit.len());
        let _ = parse_as(&source, Flavor::Message);
    }
}

#[test]
fn a_line_break_starts_a_line_on_the_screen_in_text_and_in_a_cell() {
    let high = |s: &str| {
        let page = MarkdownView::from_document(parse_as(s, Flavor::Message));
        let host = HeadlessHost::new(page, Theme::default_dark(), 400, 300, 1., false);
        MarkdownView::from_document(parse_as(s, Flavor::Message))
            .content_height(400., &host.context())
    };
    assert!(high("one\ntwo") > high("one two") + 8.);
    let table = |cell: &str| format!("| a |\n|---|\n| {cell} |");
    assert!(high(&table("one<br>two")) > high(&table("one two")) + 8.);
}
