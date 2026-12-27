//! Tokenizer coverage, multi-line state, incremental invalidation and colours.
use rusty_gui::syntax::*;
use rusty_gui::{Theme, UiContext};

fn kinds(lang: Lang, line: &str) -> Vec<(String, Kind)> {
    tokenize_line(lang, State::Normal, line)
        .0
        .into_iter()
        .filter(|t| t.kind != Kind::Plain)
        .map(|t| (line[t.range].to_owned(), t.kind))
        .collect()
}
fn has(lang: Lang, line: &str, text: &str, kind: Kind) -> bool {
    kinds(lang, line)
        .iter()
        .any(|(t, k)| t == text && *k == kind)
}

#[test]
fn tokens_cover_each_line_contiguously() {
    let samples = [
        (
            Lang::Rust,
            "fn main() { let x = 'a'; println!(\"hi\"); } // end",
        ),
        (
            Lang::Markdown,
            "# Title with `code` and **bold** [x](http://e.com)",
        ),
        (Lang::Html, "<div class=\"a\" id=b>text &amp; more</div>"),
        (Lang::Css, "a:hover { color: #fff; margin: 0 4px; }"),
        (Lang::Yaml, "- name: \"x\" # note"),
        (Lang::Toml, "[package]"),
        (Lang::Shell, "FOO=1 grep -r \"$HOME\" | wc -l"),
        (Lang::Swift, "@MainActor func f() -> Int { 1 }"),
        (Lang::Plain, "anything"),
        (Lang::Rust, ""),
    ];
    for (lang, line) in samples {
        let (tokens, _) = tokenize_line(lang, State::Normal, line);
        let mut at = 0;
        for t in &tokens {
            assert_eq!(t.range.start, at, "{lang:?}: {line:?}");
            assert!(t.range.end > t.range.start);
            at = t.range.end;
        }
        assert_eq!(at, line.len(), "{lang:?}: {line:?}");
    }
}

#[test]
fn rust() {
    let l = Lang::Rust;
    assert!(has(l, "pub fn render(&self) {", "fn", Kind::Keyword));
    assert!(has(l, "pub fn render(&self) {", "render", Kind::Function));
    assert!(has(l, "let v: Vec<u8> = vec![];", "vec!", Kind::Macro));
    assert!(has(l, "let v: Vec<u8> = vec![];", "u8", Kind::Type));
    assert!(has(
        l,
        "#[derive(Debug)]",
        "#[derive(Debug)]",
        Kind::Attribute
    ));
    assert!(has(l, "fn f<'a>(x: &'a str)", "'a", Kind::Type));
    assert!(has(l, "let c = 'x';", "'x'", Kind::String));
    assert!(has(l, "let n = 0xFF_u8 + 1.5e3;", "0xFF_u8", Kind::Number));
    assert!(has(l, "x // note", "// note", Kind::Comment));
    assert!(has(l, "let t = true;", "true", Kind::Constant));
}

#[test]
fn rust_multiline_block_comment_nests_and_raw_strings_span_lines() {
    let (_, s) = tokenize_line(Lang::Rust, State::Normal, "a /* one /* two");
    assert_eq!(s, State::Block(2));
    let (t, s) = tokenize_line(Lang::Rust, s, "*/ still */ done");
    assert_eq!(s, State::Normal);
    assert_eq!(t[0].kind, Kind::Comment);
    let (_, s) = tokenize_line(Lang::Rust, State::Normal, "let r = r#\"raw \"quoted\"");
    assert!(matches!(s, State::Str(_)));
    let (t, s) = tokenize_line(Lang::Rust, s, "end\"# + 1");
    assert_eq!(s, State::Normal);
    assert_eq!(t[0].kind, Kind::String);
}

#[test]
fn typescript_and_javascript() {
    assert!(has(
        Lang::TypeScript,
        "export interface Props<T> {",
        "interface",
        Kind::Keyword
    ));
    assert!(has(
        Lang::TypeScript,
        "const x: string = `a`;",
        "string",
        Kind::Type
    ));
    assert!(has(
        Lang::TypeScript,
        "@Component({})",
        "@Component",
        Kind::Attribute
    ));
    assert!(has(
        Lang::JavaScript,
        "const a = null;",
        "null",
        Kind::Constant
    ));
    let (_, s) = tokenize_line(Lang::JavaScript, State::Normal, "const t = `line one");
    assert!(matches!(s, State::Str(_)));
    assert_eq!(tokenize_line(Lang::JavaScript, s, "two`;").1, State::Normal);
}

#[test]
fn json_distinguishes_keys_from_strings() {
    let k = kinds(Lang::Json, "{\"name\": \"x\", \"n\": -1.5e3, \"ok\": true}");
    assert!(k.contains(&("\"name\"".into(), Kind::Property)));
    assert!(k.contains(&("\"x\"".into(), Kind::String)));
    assert!(k.contains(&("-1.5e3".into(), Kind::Number)));
    assert!(k.contains(&("true".into(), Kind::Constant)));
}

#[test]
fn markdown_blocks_and_fenced_code_use_the_fence_language() {
    assert!(has(
        Lang::Markdown,
        "## Heading",
        "## Heading",
        Kind::Heading
    ));
    assert!(has(
        Lang::Markdown,
        "- item with `code`",
        "`code`",
        Kind::String
    ));
    assert!(has(
        Lang::Markdown,
        "see [docs](https://x.y)",
        "docs",
        Kind::Link
    ));
    let (_, s) = tokenize_line(Lang::Markdown, State::Normal, "```rust");
    assert!(matches!(
        s,
        State::Fence {
            lang: Lang::Rust,
            ..
        }
    ));
    let (t, s) = tokenize_line(Lang::Markdown, s, "fn main() {}");
    assert!(t.iter().any(|t| t.kind == Kind::Keyword));
    assert!(matches!(s, State::Fence { .. }));
    assert_eq!(tokenize_line(Lang::Markdown, s, "```").1, State::Normal);
}

#[test]
fn python_shell_yaml_toml() {
    assert!(has(
        Lang::Python,
        "def go(x): return None",
        "go",
        Kind::Function
    ));
    assert!(has(Lang::Python, "class Foo(Base):", "Foo", Kind::Type));
    assert!(has(
        Lang::Python,
        "@dataclass",
        "@dataclass",
        Kind::Attribute
    ));
    let (_, s) = tokenize_line(Lang::Python, State::Normal, "x = \"\"\"doc");
    assert!(matches!(s, State::Str(_)));
    assert_eq!(tokenize_line(Lang::Python, s, "end\"\"\"").1, State::Normal);
    assert!(has(
        Lang::Python,
        "x = f\"a{b}\"",
        "f\"a{b}\"",
        Kind::String
    ));
    assert!(has(Lang::Shell, "echo \"$HOME\" # c", "# c", Kind::Comment));
    assert!(has(Lang::Shell, "ls -la", "-la", Kind::Attribute));
    assert!(has(Lang::Shell, "ls -la", "ls", Kind::Function));
    assert!(has(Lang::Shell, "if [ -n $X ]; then", "if", Kind::Keyword));
    assert!(has(Lang::Yaml, "name: value", "name", Kind::Property));
    assert!(has(Lang::Yaml, "  - key: true", "true", Kind::Constant));
    assert!(has(Lang::Yaml, "# comment", "# comment", Kind::Comment));
    let (_, s) = tokenize_line(Lang::Yaml, State::Normal, "run: |");
    assert!(matches!(s, State::Scalar(_)));
    let (t, s2) = tokenize_line(Lang::Yaml, s, "    echo hi");
    assert_eq!(t[0].kind, Kind::String);
    assert_eq!(s2, s);
    assert_eq!(tokenize_line(Lang::Yaml, s, "next: 1").1, State::Normal);
    assert!(has(
        Lang::Toml,
        "[dependencies]",
        "[dependencies]",
        Kind::Heading
    ));
    assert!(has(Lang::Toml, "name = \"x\"", "name", Kind::Property));
    assert!(has(Lang::Toml, "n = 42", "42", Kind::Number));
    assert!(has(Lang::Toml, "ok = true # c", "true", Kind::Constant));
}

#[test]
fn html_css_go_swift_sql() {
    assert!(has(Lang::Html, "<div class=\"a\">", "div", Kind::Tag));
    assert!(has(
        Lang::Html,
        "<div class=\"a\">",
        "class",
        Kind::Attribute
    ));
    assert!(has(Lang::Html, "<div class=\"a\">", "\"a\"", Kind::String));
    assert!(has(Lang::Html, "<!-- c -->", "<!-- c -->", Kind::Comment));
    let (_, s) = tokenize_line(Lang::Html, State::Normal, "<script>");
    assert_eq!(s, State::Script);
    let (t, _) = tokenize_line(Lang::Html, s, "const x = 1;");
    assert!(t.iter().any(|t| t.kind == Kind::Keyword));
    assert_eq!(tokenize_line(Lang::Html, s, "</script>").1, State::Normal);
    assert!(has(Lang::Css, ".card:hover {", ".card", Kind::Type));
    assert!(has(Lang::Css, "  color: #fff;", "color", Kind::Property));
    assert!(has(Lang::Css, "  color: #fff;", "#fff", Kind::Number));
    assert!(has(Lang::Css, "  margin: 0 4px;", "4px", Kind::Number));
    assert!(has(Lang::Css, "  width: var(--w);", "--w", Kind::Variable));
    assert!(has(
        Lang::Css,
        "@media (min-width: 1px) {",
        "@media",
        Kind::Keyword
    ));
    assert!(has(
        Lang::Go,
        "func (s *S) Run() error {",
        "func",
        Kind::Keyword
    ));
    assert!(has(Lang::Go, "x := nil", "nil", Kind::Constant));
    assert!(has(Lang::Go, "s := `raw", "`raw", Kind::String));
    assert!(has(
        Lang::Swift,
        "guard let x = y else { return }",
        "guard",
        Kind::Keyword
    ));
    assert!(has(Lang::Swift, "struct Point {", "Point", Kind::Type));
    assert!(has(Lang::Swift, "let s = \"\"\"", "\"\"\"", Kind::String));
    assert!(has(
        Lang::Sql,
        "SELECT id FROM t WHERE x = 1",
        "SELECT",
        Kind::Keyword
    ));
    assert!(has(Lang::Sql, "-- note", "-- note", Kind::Comment));
    assert!(has(Lang::Diff, "+added", "+added", Kind::DiffAdd));
    assert!(has(Lang::Diff, "-gone", "-gone", Kind::DiffRemove));
    assert!(has(Lang::C, "#include <stdio.h>", "#include", Kind::Macro));
    assert!(has(Lang::Java, "public class A {", "public", Kind::Keyword));
    assert!(has(Lang::Kotlin, "fun main() {}", "main", Kind::Function));
    assert!(has(Lang::CSharp, "using System;", "using", Kind::Keyword));
    assert!(has(Lang::Ruby, "def hello; end", "hello", Kind::Function));
}

#[test]
fn dart_php_gradle_lua_and_r_have_colours() {
    for (name, lang) in [
        ("lib/main.dart", Lang::Dart),
        ("web/index.php", Lang::Php),
        ("app/build.gradle", Lang::Groovy),
        ("init.lua", Lang::Lua),
        ("plot.R", Lang::R),
    ] {
        assert_eq!(Lang::from_path(name), lang);
    }
    let dart = "final String name = 'Ada'; // note";
    assert!(has(Lang::Dart, dart, "final", Kind::Keyword));
    assert!(has(Lang::Dart, dart, "String", Kind::Type));
    assert!(has(Lang::Dart, dart, "'Ada'", Kind::String));
    assert!(has(Lang::Dart, "@override", "@override", Kind::Attribute));
    let php = "<?php function hi($name) { # note";
    assert!(has(Lang::Php, php, "<?php", Kind::Tag));
    assert!(has(Lang::Php, php, "hi", Kind::Function));
    assert!(has(Lang::Php, php, "$name", Kind::Variable));
    assert!(has(Lang::Php, php, "# note", Kind::Comment));
    let gradle = "implementation 'com.example:kit:1.2' // note";
    assert!(has(
        Lang::Groovy,
        gradle,
        "'com.example:kit:1.2'",
        Kind::String
    ));
    let lua = "local function greet(name) return [[hi]] end -- note";
    assert!(has(Lang::Lua, lua, "greet", Kind::Function));
    assert!(has(Lang::Lua, lua, "[[hi]]", Kind::String));
    assert!(has(Lang::Lua, lua, "-- note", Kind::Comment));
    let r = "area <- function(x) x^2 # note";
    assert!(has(Lang::R, r, "area", Kind::Function));
    assert!(has(Lang::R, r, "# note", Kind::Comment));
}

#[test]
fn text_over_several_lines_stays_text_in_dart_and_lua() {
    let kinds = |lang, lines: &[&str]| {
        let mut state = State::Normal;
        lines
            .iter()
            .map(|line| {
                let (tokens, next) = tokenize_line(lang, state, line);
                state = next;
                tokens.first().map(|t| t.kind)
            })
            .collect::<Vec<_>>()
    };
    let end = |last| {
        [
            Some(Kind::Plain),
            Some(last),
            Some(last),
            Some(Kind::Keyword),
        ]
    };
    assert_eq!(
        kinds(Lang::Dart, &["a = '''one", "if two", "''';", "if"])[1..],
        end(Kind::String)[1..]
    );
    assert_eq!(
        kinds(Lang::Lua, &["a = [==[one", "if ]] two", "]==]", "if"])[1..],
        end(Kind::String)[1..]
    );
    assert_eq!(
        kinds(Lang::Lua, &["x() --[[ one", "if two", "]]", "if"])[1..],
        end(Kind::Comment)[1..]
    );
}

#[test]
fn language_detection() {
    assert_eq!(Lang::from_path("src/main.rs"), Lang::Rust);
    assert_eq!(Lang::from_path("a/b/App.TSX"), Lang::TypeScript);
    assert_eq!(Lang::from_path("Cargo.lock"), Lang::Toml);
    assert_eq!(Lang::from_path("Dockerfile"), Lang::Shell);
    assert_eq!(Lang::from_path("x.yml"), Lang::Yaml);
    assert_eq!(Lang::from_path("README"), Lang::Plain);
    assert_eq!(Lang::from_tag("```sh"), Lang::Plain);
    assert_eq!(Lang::from_tag("zsh"), Lang::Shell);
    assert_eq!(Lang::Swift.name(), "Swift");
}

#[test]
fn highlighter_resumes_after_an_edit_without_relexing_the_prefix() {
    let mut lines: Vec<&str> = vec!["a", "/* open", "inside", "end */", "b"];
    let mut h = Highlighter::new(Lang::Rust);
    let t = h.tokens(&lines[..], 4);
    assert_eq!(t[0].kind, Kind::Plain);
    assert_eq!(h.known_lines(), 5);
    assert_eq!(h.tokens(&lines[..], 2)[0].kind, Kind::Comment);
    // Closing the comment earlier changes every later line.
    lines[1] = "/* open */";
    h.invalidate_from(1);
    assert_eq!(h.known_lines(), 2);
    assert_ne!(h.tokens(&lines[..], 2)[0].kind, Kind::Comment);
}

#[test]
fn far_jumps_resync_instead_of_lexing_the_whole_file() {
    let owned: Vec<String> = (0..60_000).map(|i| format!("let v{i} = {i};")).collect();
    let lines: Vec<&str> = owned.iter().map(String::as_str).collect();
    let mut h = Highlighter::new(Lang::Rust);
    let t = h.tokens(&lines[..], 59_999);
    assert!(t.iter().any(|t| t.kind == Kind::Number));
    assert!(h.is_approximate());
    h.invalidate_from(0);
    assert!(!h.is_approximate());
}

#[test]
fn very_long_lines_are_left_plain() {
    let long = "x ".repeat(6_000);
    let (t, _) = tokenize_line(Lang::Rust, State::Normal, &long);
    assert_eq!(t.len(), 1);
}

#[test]
fn every_kind_meets_aa_on_both_code_surfaces() {
    let kinds = [
        Kind::Plain,
        Kind::Keyword,
        Kind::Type,
        Kind::String,
        Kind::Number,
        Kind::Comment,
        Kind::Function,
        Kind::Macro,
        Kind::Operator,
        Kind::Punctuation,
        Kind::Constant,
        Kind::Property,
        Kind::Tag,
        Kind::Attribute,
        Kind::Variable,
        Kind::Heading,
        Kind::Emphasis,
        Kind::Link,
        Kind::DiffAdd,
        Kind::DiffRemove,
    ];
    for theme in [Theme::default_dark(), Theme::default_light()] {
        let _ = UiContext {
            theme: &theme,
            focused: None,
            scale_factor: 1.,
            compact: false,
            focus_visible: false,
        };
        for k in kinds {
            let c = color(k, &theme, theme.palette.surface_sunken);
            assert!(
                c.contrast_ratio(theme.palette.surface_sunken) >= 4.5,
                "{k:?}"
            );
        }
    }
}

#[test]
fn non_ascii_text_never_splits_a_character() {
    const LANGS: [Lang; 27] = [
        Lang::Plain,
        Lang::Rust,
        Lang::TypeScript,
        Lang::JavaScript,
        Lang::Json,
        Lang::Markdown,
        Lang::Python,
        Lang::Shell,
        Lang::Yaml,
        Lang::Toml,
        Lang::Html,
        Lang::Css,
        Lang::Go,
        Lang::Swift,
        Lang::Sql,
        Lang::C,
        Lang::Cpp,
        Lang::Java,
        Lang::Kotlin,
        Lang::CSharp,
        Lang::Ruby,
        Lang::Dart,
        Lang::Php,
        Lang::Groovy,
        Lang::Lua,
        Lang::R,
        Lang::Diff,
    ];
    // Each prefix leaves the lexer in one of the states that spans lines.
    const OPENERS: [(Lang, &str); 9] = [
        (Lang::Rust, "/* open"),
        (Lang::Toml, "a = \"\"\""),
        (Lang::Html, "<!-- open"),
        (Lang::Html, "<a "),
        (Lang::Html, "<script>"),
        (Lang::Html, "<style>"),
        (Lang::Yaml, "a: |"),
        (Lang::Markdown, "```css"),
        (Lang::Python, "x = \"\"\""),
    ];
    let check = |lang: Lang, state: State, line: &str| {
        let (tokens, next) = tokenize_line(lang, state, line);
        let mut at = 0;
        for t in &tokens {
            assert_eq!(t.range.start, at, "{lang:?} {line:?}");
            assert!(line.is_char_boundary(t.range.end), "{lang:?} {line:?}");
            at = t.range.end;
        }
        assert_eq!(at, line.len(), "{lang:?} {line:?}");
        next
    };
    let odd = ["é", "→", "\u{a0}", "\u{3000}", "\u{feff}"];
    let punct = [
        "", " ", "a", "1", "{", "}", "<", "<a", "</", ">", "&", "$", "${", "$(", "\"", "'",
        "\"\"\"", "`", "```", "\\", "#", "@", ":", "=", "-", "- ", "!", "*", "_", "[", "](", "|",
        ".", "/*", "//", "<!--", "a: ", "a = ", "--",
    ];
    let mut lines = vec![
        "{é:1}".to_string(),
        "a → b".to_string(),
        "a = →".to_string(),
        "a: \u{a0}".to_string(),
        "<a\u{a0}b>".to_string(),
        "echo $→".to_string(),
        "```é\u{3000}".to_string(),
    ];
    for o in odd {
        for p in punct {
            for q in punct {
                lines.push(format!("{p}{o}{q}"));
            }
        }
    }
    for line in &lines {
        for lang in LANGS {
            check(lang, State::Normal, line);
        }
        for (lang, opener) in OPENERS {
            let state = check(lang, State::Normal, opener);
            check(lang, state, line);
        }
    }
}

#[test]
fn unmatched_markdown_delimiters_are_scanned_once() {
    let lines = ["[".repeat(10_000), "[a](".repeat(2_500)];
    let start = std::time::Instant::now();
    for _ in 0..200 {
        for line in &lines {
            let _ = tokenize_line(Lang::Markdown, State::Normal, line);
        }
    }
    assert!(start.elapsed().as_secs() < 10, "{:?}", start.elapsed());
}
