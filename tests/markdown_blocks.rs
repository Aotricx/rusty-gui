//! Block nesting, inline code runs, bare links and hostile input in the Markdown parser.
use rusty_gui::{
    Event, Key, LayoutNode, Modifiers, Rect, Size, Theme, Widget,
    markdown::{Block, Inline, parse},
    platform::headless::HeadlessHost,
    scene::{DrawCommand, Primitive},
    widgets::{MarkdownView, Scrollable},
};
use std::time::{Duration, Instant};

fn inline(parts: &[Inline]) -> String {
    parts
        .iter()
        .map(|part| match part {
            Inline::Text(t) => t.clone(),
            Inline::Code(c) => format!("‹{c}›"),
            Inline::Bold(v) => format!("B({})", inline(v)),
            Inline::Italic(v) => format!("I({})", inline(v)),
            Inline::Strike(v) => format!("S({})", inline(v)),
            Inline::Link { label, url } => {
                let label = inline(label);
                if label == *url {
                    format!("<{url}>")
                } else {
                    format!("<{label}|{url}>")
                }
            }
        })
        .collect()
}

fn outline(blocks: &[Block]) -> String {
    let parts: Vec<String> = blocks
        .iter()
        .map(|block| match block {
            Block::Heading { level, content } => format!("h{level}({})", inline(content)),
            Block::Paragraph(content) => format!("p({})", inline(content)),
            Block::Quote(blocks) => format!("quote[{}]", outline(blocks)),
            Block::Rule => "hr".into(),
            Block::List {
                start,
                tight,
                items,
            } => {
                let items: Vec<String> = items
                    .iter()
                    .map(|item| {
                        let mark = match item.checked {
                            None => "-",
                            Some(true) => "x",
                            Some(false) => "o",
                        };
                        format!("{mark}[{}]", outline(&item.blocks))
                    })
                    .collect();
                let kind = start.map_or("ul".into(), |n| format!("ol{n}"));
                let loose = if *tight { "" } else { "~" };
                format!("{kind}{loose}[{}]", items.join(" "))
            }
            Block::Code { tag, code } => format!("code:{tag}{{{code}}}"),
            Block::Table { headers, rows, .. } => {
                let row = |cells: &[Vec<Inline>]| {
                    cells
                        .iter()
                        .map(|c| inline(c))
                        .collect::<Vec<_>>()
                        .join("|")
                };
                let mut lines = vec![row(headers)];
                lines.extend(rows.iter().map(|r| row(r)));
                format!("table({})", lines.join(";"))
            }
        })
        .collect();
    parts.join(" ")
}

#[track_caller]
fn check(cases: &[(&str, &str)]) {
    let wrong: Vec<String> = cases
        .iter()
        .filter_map(|(source, want)| {
            let got = outline(&parse(source).blocks);
            (got != *want).then(|| format!("{source:?}\n  want {want}\n  got  {got}"))
        })
        .collect();
    assert!(
        wrong.is_empty(),
        "{} of {} wrong:\n{}",
        wrong.len(),
        cases.len(),
        wrong.join("\n")
    );
}

#[test]
fn three_backticks_inside_a_line_are_inline_code() {
    check(&[
        ("```cargo test``` runs it", "p(‹cargo test› runs it)"),
        ("Run ```cargo test``` first", "p(Run ‹cargo test› first)"),
        ("```a```", "p(‹a›)"),
        ("before\n```a``` after\nend", "p(before ‹a› after end)"),
        ("```a ` b```", "p(‹a ` b›)"),
        ("- ```a``` b\n- c", "ul[-[p(‹a› b)] -[p(c)]]"),
        ("`` `x` ``", "p(‹`x`›)"),
        // A tilde fence may name backticks, and a backtick fence still opens alone on its line.
        ("~~~ a`b\nx\n~~~", "code:a`b{x}"),
        ("```\n```a```\n```", "code:{```a```}"),
        // A run without an end is literal and leaves later spans alone.
        ("a ``` b `c` d", "p(a ``` b ‹c› d)"),
    ]);
}

#[test]
fn lists_nest_and_keep_continuation_paragraphs() {
    check(&[
        (
            "- a\n  - b\n    - c\n- d",
            "ul[-[p(a) ul[-[p(b) ul[-[p(c)]]]]] -[p(d)]]",
        ),
        (
            "1. a\n   - b\n   - c\n2. d",
            "ol1[-[p(a) ul[-[p(b)] -[p(c)]]] -[p(d)]]",
        ),
        ("- a\n  1. b\n  2. c", "ul[-[p(a) ol1[-[p(b)] -[p(c)]]]]"),
        ("1) a\n2) b", "ol1[-[p(a)] -[p(b)]]"),
        ("- a\n\n  more\n\n- b", "ul~[-[p(a) p(more)] -[p(b)]]"),
        (
            "1. a\n\n   more\n   lines\n\n2. b",
            "ol1~[-[p(a) p(more lines)] -[p(b)]]",
        ),
        (
            "- a\n  wrapped\nlazy\n- b",
            "ul[-[p(a wrapped lazy)] -[p(b)]]",
        ),
        (
            "- a\n  - b\n\n    deep\n- c",
            "ul[-[p(a) ul~[-[p(b) p(deep)]]] -[p(c)]]",
        ),
        ("- a\n\nafter", "ul[-[p(a)]] p(after)"),
        ("- a\n\t- b", "ul[-[p(a) ul[-[p(b)]]]]"),
        ("10. a\n    - b", "ol10[-[p(a) ul[-[p(b)]]]]"),
        (
            "- [ ] a\n  - [x] b\n    text\n- c",
            "ul[o[p(a) ul[x[p(b text)]]] -[p(c)]]",
        ),
        ("- # h\n- > q\n- ***", "ul[-[h1(h)] -[quote[p(q)]] -[hr]]"),
        ("-\n  a\n-\n- b", "ul[-[p(a)] -[] -[p(b)]]"),
        (
            "- | a | b |\n  |---|---|\n  | 1 | 2 |\n- c",
            "ul[-[table(a|b;1|2)] -[p(c)]]",
        ),
        ("- - a\n  - b", "ul[-[ul[-[p(a)] -[p(b)]]]]"),
        // Too little indentation for the ordered item above: a list of its own.
        ("1. a\n- b\n2. c", "ol1[-[p(a)]] ul[-[p(b)]] ol2[-[p(c)]]"),
        // Only a list from one may break into a paragraph.
        ("It was\n1986. A year", "p(It was 1986. A year)"),
        ("Steps:\n1. a", "p(Steps:) ol1[-[p(a)]]"),
        ("-a\n1.b", "p(-a 1.b)"),
        ("- a\n***\n- b", "ul[-[p(a)]] hr ul[-[p(b)]]"),
    ]);
}

#[test]
fn fences_open_and_close_inside_list_items() {
    check(&[
        (
            "1. a\n   ```sh\n   x\n     y\n\n   z\n   ```\n2. b",
            "ol1[-[p(a) code:sh{x\n  y\n\nz}] -[p(b)]]",
        ),
        (
            "- a\n\n  ~~~py\n  ```\n  ~~~\n  b",
            "ul~[-[p(a) code:py{```} p(b)]]",
        ),
        ("- ```rs\n  x\n  ```\n- b", "ul[-[code:rs{x}] -[p(b)]]"),
        (
            "- a\n  - b\n    ```\n    x\n    ```",
            "ul[-[p(a) ul[-[p(b) code:{x}]]]]",
        ),
        // Leaving the item ends its open fence.
        ("- ```\n  x\ny", "ul[-[code:{x}]] p(y)"),
        (
            "- a\n  ```\n  - not a list\n  ```",
            "ul[-[p(a) code:{- not a list}]]",
        ),
        // A fence loses its own indentation and nothing more.
        ("  ```\n  a\n    b\n c\n  ```", "code:{a\n  b\nc}"),
        ("~~~~\n~~~\n~~~~", "code:{~~~}"),
        ("```\n    ```\n```", "code:{    ```}"),
        ("```\n\ta\n```", "code:{\ta}"),
        ("```\r\na\r\n```\r\nb", "code:{a} p(b)"),
        ("~~~\nopen", "code:{open}"),
    ]);
}

#[test]
fn quotes_hold_blocks_and_other_quotes() {
    check(&[
        ("> a\n> b", "quote[p(a b)]"),
        ("> a\n>\n> b", "quote[p(a) p(b)]"),
        ("> a\n>> b\n> c", "quote[p(a) quote[p(b c)]]"),
        ("> > > a", "quote[quote[quote[p(a)]]]"),
        ("> a\n>\n> > b\n>\n> c", "quote[p(a) quote[p(b)] p(c)]"),
        (
            "> - a\n>   - b\n> - c",
            "quote[ul[-[p(a) ul[-[p(b)]]] -[p(c)]]]",
        ),
        (
            "> ```rs\n> x\n>\n>   y\n> ```\n> z",
            "quote[code:rs{x\n\n  y} p(z)]",
        ),
        ("> ```\n> x\ny", "quote[code:{x}] p(y)"),
        ("> # h\n> ---\n> 1. a", "quote[h1(h) hr ol1[-[p(a)]]]"),
        ("> a\nlazy\n\nout", "quote[p(a lazy)] p(out)"),
        ("> a\n\n> b", "quote[p(a)] quote[p(b)]"),
        ("- a\n  > b\n  > - c", "ul[-[p(a) quote[p(b) ul[-[p(c)]]]]]"),
        ("- > a\n  >\n  > b\n- c", "ul[-[quote[p(a) p(b)]] -[p(c)]]"),
        (
            "> | a | b |\n> |---|---|\n> | 1 | 2 |",
            "quote[table(a|b;1|2)]",
        ),
        ("text\n> a", "p(text) quote[p(a)]"),
        (">", "quote[]"),
    ]);
}

#[test]
fn bare_links_stop_where_the_sentence_goes_on() {
    check(&[
        ("https://example.com", "p(<https://example.com>)"),
        (
            "see http://example.com/a?b=c&d=e#f now",
            "p(see <http://example.com/a?b=c&d=e#f> now)",
        ),
        (
            "Go to https://example.com.",
            "p(Go to <https://example.com>.)",
        ),
        (
            "https://example.com/a.html, then",
            "p(<https://example.com/a.html>, then)",
        ),
        (
            "https://example.com?! yes",
            "p(<https://example.com>?! yes)",
        ),
        ("https://example.com: a", "p(<https://example.com>: a)"),
        ("(https://example.com)", "p((<https://example.com>))"),
        (
            "(see https://example.com/a_(b)).",
            "p((see <https://example.com/a_(b)>).)",
        ),
        (
            "https://example.com/a_(b)",
            "p(<https://example.com/a_(b)>)",
        ),
        ("[https://example.com]", "p([<https://example.com>])"),
        (
            "[https://example.com/a[0]]",
            "p([<https://example.com/a[0]>])",
        ),
        ("<https://example.com/a>", "p(<https://example.com/a>)"),
        ("https://example.com/<b", "p(<https://example.com/><b)"),
        ("\"https://example.com\"", "p(\"<https://example.com>\")"),
        ("**https://example.com**", "p(B(<https://example.com>))"),
        (
            "*https://example.com/a_b*.",
            "p(I(<https://example.com/a_b>).)",
        ),
        (
            "https://example.com/a*b*c",
            "p(<https://example.com/a*b*c>)",
        ),
        ("https://example.com&amp;", "p(<https://example.com>&amp;)"),
        ("HTTPS://Example.com", "p(<HTTPS://Example.com>)"),
        ("http://localhost:8080/x", "p(<http://localhost:8080/x>)"),
        ("http://[::1]:80/x", "p(<http://[::1]:80/x>)"),
        (
            "見る https://example.com/é。",
            "p(見る <https://example.com/é>。)",
        ),
        (
            "| a | b |\n|---|---|\n| https://example.com | x |",
            "table(a|b;<https://example.com>|x)",
        ),
        // Not links.
        ("https://", "p(https://)"),
        ("https:// x", "p(https:// x)"),
        ("xhttps://example.com", "p(xhttps://example.com)"),
        ("`https://example.com`", "p(‹https://example.com›)"),
        ("ftp://example.com", "p(ftp://example.com)"),
        ("https://.", "p(https://.)"),
        // An explicit link keeps its own destination.
        (
            "[https://a.example](https://b.example)",
            "p(<https://a.example|https://b.example>)",
        ),
        (
            "[see https://a.example now](/b)",
            "p(<see https://a.example now|/b>)",
        ),
        ("[x](https://b.example).", "p(<x|https://b.example>.)"),
        (
            "[x](javascript:https://b.example)",
            "p([x](javascript:<https://b.example>))",
        ),
    ]);
}

#[test]
fn a_bracket_that_is_no_link_leaves_formatting_alone() {
    check(&[
        ("**see [1] here**", "p(B(see [1] here))"),
        (
            &format!("{}**b**", "[1] ".repeat(40)),
            &format!("p({}B(b))", "[1] ".repeat(40)),
        ),
    ]);
}

/// The deepest chain of containers in `blocks`, found without recursion.
fn depth(blocks: &[Block]) -> usize {
    let mut deepest = 0;
    let mut todo = vec![(blocks, 1)];
    while let Some((blocks, at)) = todo.pop() {
        deepest = deepest.max(at);
        for block in blocks {
            nested(block, at + 1, &mut todo);
        }
    }
    deepest
}

fn nested<'a>(block: &'a Block, at: usize, todo: &mut Vec<(&'a [Block], usize)>) {
    match block {
        Block::Quote(blocks) => todo.push((blocks, at)),
        Block::List { items, .. } => todo.extend(items.iter().map(|i| (&i.blocks[..], at))),
        _ => {}
    }
}

#[test]
fn nesting_is_bounded_on_a_small_stack() {
    let run = || {
        for source in [
            ">".repeat(100_000),
            "> ".repeat(100_000),
            "- ".repeat(100_000) + "x",
            "1. ".repeat(100_000) + "x",
            "> - ".repeat(50_000) + "x",
            (0..2_000).map(|i| "  ".repeat(i) + "- x\n").collect(),
            (0..2_000).map(|i| ">".repeat(i) + " x\n").collect(),
        ] {
            let doc = parse(&source);
            let deepest = depth(&doc.blocks);
            assert!((16..=40).contains(&deepest), "{deepest} levels");
            // Comparing, copying and dropping recurse too.
            assert!(doc.clone() == doc);
        }
    };
    let thread = std::thread::Builder::new().stack_size(512 * 1024);
    assert!(thread.spawn(run).unwrap().join().is_ok());
}

#[test]
fn hostile_input_costs_time_in_proportion_to_its_length() {
    // The worst openers of every kind, long enough that a quadratic pass would take minutes.
    let size = 1 << 20;
    let fill = |unit: &str| unit.repeat(size / unit.len());
    for (name, source) in [
        ("quotes", fill(">")),
        (
            "quote lines",
            fill(">>>>>>>>>>>>>>>>>>>>>>>>>>>>>>>>>>>>>>>> x\n"),
        ),
        ("list markers", fill("- ")),
        ("list lines", fill("- a\n")),
        ("deep list lines", fill(&("  ".repeat(40) + "- a\n"))),
        ("spaces", fill(" ") + "x"),
        ("tabs", fill("\t") + "- x"),
        ("lazy lines", format!("> - > - a\n{}", fill("b\n"))),
        ("table headers", fill("a|b\n")),
        ("dashes", fill("- - ") + "x"),
        ("backticks", fill("` `` ``` ")),
        (
            "growing backticks",
            (1..1_400).map(|n| "`".repeat(n) + " ").collect(),
        ),
        ("open fences", fill("```\n```a\n")),
        ("links", fill("https://a.b/((")),
        ("bare schemes", fill("https://")),
        ("angle links", fill("<https://a")),
        ("closing parentheses", format!("https://a.b/{}", fill(")"))),
        ("entities", format!("https://a.b/{}", fill("&a;"))),
        ("links in brackets", fill("[https://a.b ")),
        ("link labels", fill("[https://a.b](x")),
        ("brackets", fill("[]")),
    ] {
        let start = Instant::now();
        let doc = parse(&source);
        let spent = start.elapsed();
        assert!(!doc.blocks.is_empty());
        assert!(spent < Duration::from_secs(6), "{name} took {spent:?}");
    }
}

const NESTED: &str = "1. one [a](/a)\n   - [ ] two https://example.com/a/long/address/that/wraps/on/a/phone.\n\
    \u{20}    - deep\n\n       ```\n       x\n       ```\n2. - [x] three\n   > quote\n   > > inner [b](/b)\n\
    \u{20}  > ```\n   > y\n   > ```\n3.\n4. | a | b |\n   |---|---|\n   | [c](/c) | [d](/d) |\n\n> - [ ] four\n";

fn hosts(source: &str, width: u32) -> Vec<HeadlessHost<MarkdownView>> {
    let mut hosts = Vec::new();
    for theme in [Theme::default_dark(), Theme::default_light()] {
        for compact in [false, true] {
            let view = MarkdownView::new(source);
            hosts.push(HeadlessHost::new(
                view,
                theme.clone(),
                width,
                1600,
                1.,
                compact,
            ));
        }
    }
    hosts
}

#[test]
fn nested_blocks_pass_the_probe_at_every_width() {
    let deep: String = (0..30)
        .map(|i| "  ".repeat(i) + "- item https://a.example\n")
        .collect();
    let quotes: String = (1..30).map(|i| ">".repeat(i) + " - [ ] task\n\n").collect();
    for source in [
        NESTED,
        &deep,
        &quotes,
        &"- ".repeat(28),
        &(">".repeat(28) + "```\nx"),
    ] {
        for width in [240, 320, 390, 720] {
            for mut h in hosts(source, width) {
                let findings = h.audit();
                assert!(findings.is_empty(), "{width}: {source:?}\n{findings:?}");
                let inner = h.layout().bounds;
                for child in h.layout().children {
                    assert!(
                        child.bounds.x >= inner.x && child.bounds.right() <= inner.right() + 0.5,
                        "{width}: {:?} leaves the page",
                        child.bounds
                    );
                }
                let _ = h.render();
            }
        }
    }
}

#[test]
fn nested_controls_act_in_reading_order() {
    let press = |key| Event::KeyDown {
        keypad: false,
        key,
        modifiers: Modifiers::default(),
    };
    for mut h in hosts(NESTED, 390) {
        let mut seen = Vec::new();
        h.layout();
        for _ in 0..10 {
            h.dispatch(&press(Key::Tab));
            h.dispatch(&press(Key::Enter));
            if let Some(url) = h.widget.take_activated_link() {
                seen.push(url);
            } else if let Some((task, on)) = h.widget.take_toggled_task() {
                seen.push(format!("task {task} {on}"));
            } else {
                seen.push("copy".into());
            }
        }
        assert_eq!(
            seen,
            [
                "/a",
                "task 0 true",
                "https://example.com/a/long/address/that/wraps/on/a/phone",
                "copy",
                "task 1 false",
                "/b",
                "copy",
                "/c",
                "/d",
                "task 2 true",
            ]
        );
    }
}

/// Painted text runs with their left edge and the middle of their line.
fn painted(h: &mut HeadlessHost<MarkdownView>) -> Vec<(String, f32, f32)> {
    h.layout();
    (h.record_scene().commands.iter())
        .filter_map(|c| match &c.primitive {
            Primitive::TextRun(run) => Some((
                run.text.clone(),
                run.origin.x,
                run.origin.y + rusty_gui::font::line_height(run.font_size) * 0.5,
            )),
            _ => None,
        })
        .collect()
}

fn run<'a>(runs: &'a [(String, f32, f32)], text: &str) -> &'a (String, f32, f32) {
    let found = runs.iter().find(|r| r.0.trim_end() == text);
    found.unwrap_or_else(|| panic!("{text:?} is not in {runs:?}"))
}

#[test]
fn markers_line_up_with_their_text_and_nested_text_steps_in() {
    for mut h in hosts(
        "9. nine\n10. ten\n    - in\n\n      more\n- [ ] do\n- plain",
        390,
    ) {
        let runs = painted(&mut h);
        for (marker, text) in [("9.", "nine"), ("10.", "ten"), ("•", "in")] {
            let (marker, text) = (run(&runs, marker), run(&runs, text));
            assert!((marker.2 - text.2).abs() < 0.6, "{marker:?} {text:?}");
            assert!(marker.1 < text.1);
        }
        assert_eq!(run(&runs, "nine").1, run(&runs, "ten").1);
        assert!(run(&runs, "in").1 > run(&runs, "ten").1);
        assert_eq!(run(&runs, "in").1, run(&runs, "more").1);
        assert_eq!(run(&runs, "do").1, run(&runs, "plain").1);
        let tree = h.layout();
        let task = node(&tree, "Task");
        assert!((task.center().y - run(&runs, "do").2).abs() < 0.6);
    }
}

fn node(tree: &LayoutNode, label: &str) -> Rect {
    let found = tree.children.iter().find(|n| n.label == label);
    found.unwrap_or_else(|| panic!("no {label}")).bounds
}

#[test]
fn a_wrapped_address_leaves_no_hole_in_its_sentence() {
    let mut wrapped = 0;
    for width in 240..420 {
        for mut h in hosts("At https://example.com/guide/of/backups. Then more.", width) {
            let runs = painted(&mut h);
            let after = runs.iter().position(|r| r.0.starts_with('.')).unwrap();
            let (last, stop) = (&runs[after - 1], &runs[after]);
            if last.2 == stop.2 {
                let end = last.1
                    + rusty_gui::font::measure_text(
                        &last.0,
                        if h.context().compact { 16. } else { 14. },
                        Default::default(),
                    )
                    .width;
                assert!((stop.1 - end).abs() < 1., "{width}: {runs:?}");
            }
            wrapped += usize::from(after > 2);
        }
    }
    assert!(wrapped > 100, "the address must wrap: {wrapped}");
}

#[test]
fn table_cells_sit_in_the_middle_of_their_row() {
    for mut h in hosts("| Aa | Bb |\n|---|---|\n| one | two |\n| end | end |", 390) {
        let runs = painted(&mut h);
        let step = run(&runs, "one").2 - run(&runs, "Aa").2;
        // The page starts one inset below its bounds, and so does the header row.
        let top = h.layout().bounds.y + h.theme.spacing.s2;
        assert!(
            (run(&runs, "Aa").2 - top - step * 0.5).abs() < 1.6,
            "{runs:?}"
        );
        assert_eq!(run(&runs, "one").2, run(&runs, "two").2);
    }
}

#[test]
fn a_screen_reader_hears_the_words_of_a_link_and_of_a_task() {
    let source =
        "Read [the *new* notes](https://example.com/notes).\n\n- [x] Write them\n- [ ] Send";
    for mut h in hosts(source, 480) {
        let tree = h.layout();
        let said: Vec<_> = tree
            .children
            .iter()
            .filter_map(|n| n.semantics.as_ref())
            .filter_map(|s| Some((s.name.clone()?, s.states.checked)))
            .collect();
        let expected = [
            ("the new notes", None),
            ("Write them", Some(true.into())),
            ("Send", Some(false.into())),
        ];
        assert_eq!(said, expected.map(|(name, on)| (name.to_owned(), on)));
    }
}

/// An assistant wrote a long file, or a long text, and the person scrolls to its end.
#[test]
fn a_long_answer_draws_only_what_is_in_sight() {
    let lines = |n: usize| -> String { (0..n).map(|i| format!("let line{i} = {i};\n")).collect() };
    let code = format!("```rust\n{}```", lines(1_000));
    let prose = lines(1_000).replace('\n', "\n\n");
    for text in [&code, &prose] {
        let mut own = HeadlessHost::new(
            MarkdownView::new(text),
            Theme::default_dark(),
            390,
            600,
            2.,
            false,
        );
        own.focused = Some(own.widget.id());
        own.layout();
        own.dispatch(&Event::KeyDown {
            key: Key::End,
            modifiers: Modifiers::default(),
            keypad: false,
        });
        own.layout();
        // A page that scrolls itself gives the text its whole height.
        let tall = Size::new(390., 60_000.);
        let page = Scrollable::new(MarkdownView::new(text)).with_content_size(tall);
        let mut page = HeadlessHost::new(page, Theme::default_dark(), 390, 600, 2., false);
        page.layout();
        let scenes = [(own.record_scene(), "999"), (page.record_scene(), "0")];
        for (scene, seen) in scenes {
            let shown = |c: &&DrawCommand| matches!(&c.primitive, Primitive::TextRun(r) if r.text.contains(seen));
            assert!(scene.commands.iter().any(|c| shown(&c)), "{seen}");
            let drawn = scene.commands.len();
            assert!(drawn < 600, "{drawn}");
        }
    }
}
