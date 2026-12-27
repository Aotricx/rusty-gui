//! Incremental, line-oriented syntax tokenizer for the languages the editor and
//! file viewer highlight. Each line is lexed from the state the previous line
//! ended in, so an edit only invalidates the lines after it.

mod clike;
mod data;
mod markup;
mod script;

use crate::{Color, Theme, theme_presets::data_color};
use std::ops::Range;

/// A supported language.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
pub enum Lang {
    /// No highlighting.
    #[default]
    Plain,
    /// Rust.
    Rust,
    /// TypeScript and TSX.
    TypeScript,
    /// JavaScript and JSX.
    JavaScript,
    /// JSON and JSON with comments.
    Json,
    /// Markdown.
    Markdown,
    /// Python.
    Python,
    /// Bourne-style shell.
    Shell,
    /// YAML.
    Yaml,
    /// TOML and INI.
    Toml,
    /// HTML and XML.
    Html,
    /// CSS, SCSS and Less.
    Css,
    /// Go.
    Go,
    /// Swift.
    Swift,
    /// SQL.
    Sql,
    /// C.
    C,
    /// C++.
    Cpp,
    /// Java.
    Java,
    /// Kotlin.
    Kotlin,
    /// C#.
    CSharp,
    /// Ruby.
    Ruby,
    /// Dart.
    Dart,
    /// PHP.
    Php,
    /// Groovy and Gradle build files.
    Groovy,
    /// Lua.
    Lua,
    /// R.
    R,
    /// Unified diff.
    Diff,
}

impl Lang {
    /// Chooses a language from a file name or path (extension, or well-known
    /// names such as `Dockerfile` and `Cargo.lock`).
    #[must_use]
    pub fn from_path(path: &str) -> Self {
        let name = path.rsplit(['/', '\\']).next().unwrap_or(path);
        let lower = name.to_ascii_lowercase();
        match lower.as_str() {
            "dockerfile" | "makefile" | ".bashrc" | ".zshrc" | ".profile" => return Self::Shell,
            "cargo.lock" => return Self::Toml,
            "gemfile" | "rakefile" => return Self::Ruby,
            _ => {}
        }
        match lower.rsplit_once('.').map(|(_, e)| e) {
            Some(ext) => Self::from_tag(ext),
            None => Self::Plain,
        }
    }

    /// Chooses a language from an extension or a Markdown fence tag.
    #[must_use]
    pub fn from_tag(tag: &str) -> Self {
        match tag
            .split_whitespace()
            .next()
            .unwrap_or_default()
            .trim_start_matches('.')
            .to_ascii_lowercase()
            .as_str()
        {
            "rs" | "rust" => Self::Rust,
            "ts" | "tsx" | "mts" | "cts" | "typescript" => Self::TypeScript,
            "js" | "jsx" | "mjs" | "cjs" | "javascript" | "node" => Self::JavaScript,
            "json" | "jsonc" | "json5" | "geojson" => Self::Json,
            "md" | "markdown" | "mdx" => Self::Markdown,
            "py" | "pyi" | "python" | "python3" => Self::Python,
            "sh" | "bash" | "zsh" | "shell" | "fish" | "ksh" | "console" => Self::Shell,
            "yml" | "yaml" => Self::Yaml,
            "toml" | "ini" | "cfg" | "conf" | "properties" => Self::Toml,
            "html" | "htm" | "xml" | "svg" | "xhtml" | "plist" | "vue" => Self::Html,
            "css" | "scss" | "less" | "sass" => Self::Css,
            "go" | "golang" => Self::Go,
            "swift" => Self::Swift,
            "sql" | "psql" | "mysql" => Self::Sql,
            "c" | "h" => Self::C,
            "cc" | "cpp" | "cxx" | "hpp" | "hh" | "hxx" | "c++" => Self::Cpp,
            "java" => Self::Java,
            "kt" | "kts" | "kotlin" => Self::Kotlin,
            "cs" | "csharp" | "c#" => Self::CSharp,
            "rb" | "ruby" | "rake" => Self::Ruby,
            "dart" => Self::Dart,
            "php" | "phtml" => Self::Php,
            "gradle" | "groovy" => Self::Groovy,
            "lua" => Self::Lua,
            "r" => Self::R,
            "diff" | "patch" => Self::Diff,
            _ => Self::Plain,
        }
    }

    /// The line-comment prefix, if the language has one.
    #[must_use]
    pub fn line_comment(self) -> Option<&'static str> {
        match self {
            Self::Rust
            | Self::TypeScript
            | Self::JavaScript
            | Self::Json
            | Self::Go
            | Self::Swift
            | Self::C
            | Self::Cpp
            | Self::Java
            | Self::Kotlin
            | Self::Dart
            | Self::Php
            | Self::Groovy
            | Self::CSharp => Some("//"),
            Self::Python | Self::Shell | Self::Yaml | Self::Toml | Self::Ruby | Self::R => {
                Some("#")
            }
            Self::Sql | Self::Lua => Some("--"),
            Self::Markdown | Self::Html | Self::Css | Self::Diff | Self::Plain => None,
        }
    }

    /// Display name, e.g. for a status bar.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Self::Plain => "Plain Text",
            Self::Rust => "Rust",
            Self::TypeScript => "TypeScript",
            Self::JavaScript => "JavaScript",
            Self::Json => "JSON",
            Self::Markdown => "Markdown",
            Self::Python => "Python",
            Self::Shell => "Shell",
            Self::Yaml => "YAML",
            Self::Toml => "TOML",
            Self::Html => "HTML",
            Self::Css => "CSS",
            Self::Go => "Go",
            Self::Swift => "Swift",
            Self::Sql => "SQL",
            Self::C => "C",
            Self::Cpp => "C++",
            Self::Java => "Java",
            Self::Kotlin => "Kotlin",
            Self::CSharp => "C#",
            Self::Ruby => "Ruby",
            Self::Dart => "Dart",
            Self::Php => "PHP",
            Self::Groovy => "Groovy",
            Self::Lua => "Lua",
            Self::R => "R",
            Self::Diff => "Diff",
        }
    }
}

/// Syntactic role of a token.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    /// Identifiers, whitespace and anything unclassified.
    Plain,
    /// Reserved word.
    Keyword,
    /// Type name.
    Type,
    /// String or character literal.
    String,
    /// Numeric literal.
    Number,
    /// Comment.
    Comment,
    /// Function or method name.
    Function,
    /// Macro, preprocessor directive or built-in command.
    Macro,
    /// Operator.
    Operator,
    /// Brackets, separators.
    Punctuation,
    /// Language constant such as `true` or `null`.
    Constant,
    /// Object key, YAML/TOML key or CSS property.
    Property,
    /// Markup tag or CSS selector.
    Tag,
    /// Attribute, decorator or annotation.
    Attribute,
    /// Variable reference such as `$HOME` or `var(--x)`.
    Variable,
    /// Markdown heading or TOML table header.
    Heading,
    /// Emphasis, inline code and other secondary markup.
    Emphasis,
    /// Link target.
    Link,
    /// Added line in a diff.
    DiffAdd,
    /// Removed line in a diff.
    DiffRemove,
}

/// A classified byte range within one line. Tokens of a line are contiguous
/// and cover it completely.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Token {
    /// Byte range within the line.
    pub range: Range<usize>,
    /// Classification.
    pub kind: Kind,
}

/// Delimiter of a string that continues onto following lines.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StrDelim {
    /// Quote byte.
    pub quote: u8,
    /// Quote repetitions that close it (`1` or `3`).
    pub count: u8,
    /// Trailing `#` count of a Rust raw string.
    pub hashes: u8,
    /// `true` when backslashes do not escape.
    pub raw: bool,
}

/// What a line ends inside; the next line starts here.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum State {
    /// Ordinary code.
    #[default]
    Normal,
    /// Block comment at this nesting depth.
    Block(u8),
    /// Multi-line string.
    Str(StrDelim),
    /// Markdown fenced code of the given language.
    Fence {
        /// Language of the fenced code.
        lang: Lang,
        /// Fence character.
        ch: u8,
        /// Fence length.
        len: u8,
    },
    /// HTML comment.
    HtmlComment,
    /// Inside an HTML tag spanning lines.
    HtmlTag,
    /// Inside `<script>`.
    Script,
    /// Inside `<style>`.
    Style,
    /// YAML block scalar whose body is indented deeper than this column.
    Scalar(u8),
}

/// Collects tokens, merging neighbours of the same kind.
pub(crate) struct Out {
    pub tokens: Vec<Token>,
}

impl Out {
    pub(crate) fn push(&mut self, start: usize, end: usize, kind: Kind) {
        if start >= end {
            return;
        }
        if let Some(last) = self.tokens.last_mut() {
            if last.kind == kind && last.range.end == start {
                last.range.end = end;
                return;
            }
        }
        self.tokens.push(Token {
            range: start..end,
            kind,
        });
    }

    fn finish(self, len: usize) -> Vec<Token> {
        let mut out = Out { tokens: Vec::new() };
        let mut at = 0;
        for t in self.tokens {
            out.push(at, t.range.start, Kind::Plain);
            out.push(t.range.start, t.range.end, t.kind);
            at = at.max(t.range.end);
        }
        out.push(at, len, Kind::Plain);
        out.tokens
    }
}

/// Lexes one line starting in `state`. Returns the tokens and the state the next
/// line starts in. Lines over 10,000 bytes are not highlighted.
#[must_use]
pub fn tokenize_line(lang: Lang, state: State, line: &str) -> (Vec<Token>, State) {
    if line.len() > 10_000 || lang == Lang::Plain {
        let t = if line.is_empty() {
            Vec::new()
        } else {
            vec![Token {
                range: 0..line.len(),
                kind: Kind::Plain,
            }]
        };
        return (t, state);
    }
    let mut out = Out { tokens: Vec::new() };
    let next = match lang {
        Lang::Rust
        | Lang::TypeScript
        | Lang::JavaScript
        | Lang::Go
        | Lang::Swift
        | Lang::C
        | Lang::Cpp
        | Lang::Java
        | Lang::Kotlin
        | Lang::Dart
        | Lang::Php
        | Lang::Groovy
        | Lang::CSharp => clike::lex(lang, state, line, &mut out),
        Lang::Python | Lang::Shell | Lang::Ruby | Lang::Sql | Lang::Lua | Lang::R => {
            script::lex(lang, state, line, &mut out)
        }
        Lang::Json | Lang::Yaml | Lang::Toml | Lang::Css => data::lex(lang, state, line, &mut out),
        Lang::Markdown | Lang::Html | Lang::Diff => markup::lex(lang, state, line, &mut out),
        Lang::Plain => state,
    };
    (out.finish(line.len()), next)
}

/// Random access to the lines of a document, for [`Highlighter`].
pub trait LineSource {
    /// Number of lines (at least one).
    fn line_count(&self) -> usize;
    /// Text of line `index` without its terminator.
    fn line(&self, index: usize) -> &str;
}

impl LineSource for [&str] {
    fn line_count(&self) -> usize {
        self.len().max(1)
    }
    fn line(&self, index: usize) -> &str {
        self.get(index).copied().unwrap_or("")
    }
}

/// Lines to lex between the last known state and a requested line before the
/// tokenizer gives up on exactness and restarts from [`State::Normal`] shortly
/// before it, as editors do for very large files.
const MAX_CATCHUP: usize = 20_000;
const RESYNC_LOOKBACK: usize = 400;

/// Caches the state each line starts in, so lexing resumes at an edit instead of
/// at the top of the file.
#[derive(Clone, Debug)]
pub struct Highlighter {
    lang: Lang,
    /// `starts[i]` is the state line `i` starts in, for every known `i`.
    starts: Vec<State>,
    /// Lines whose start state came from a lookback restart, not from the top.
    approximate_from: Option<usize>,
}

impl Highlighter {
    /// Creates a highlighter for `lang`.
    #[must_use]
    pub fn new(lang: Lang) -> Self {
        Self {
            lang,
            starts: vec![State::Normal],
            approximate_from: None,
        }
    }

    /// The language lexed.
    #[must_use]
    pub fn lang(&self) -> Lang {
        self.lang
    }

    /// Switches language and forgets all state.
    pub fn set_lang(&mut self, lang: Lang) {
        *self = Self::new(lang);
    }

    /// Records that `line` changed (or that lines were inserted or removed at
    /// it): the start state of every later line is recomputed on demand.
    pub fn invalidate_from(&mut self, line: usize) {
        self.starts.truncate(line + 1);
        if self.starts.is_empty() {
            self.starts.push(State::Normal);
        }
        if self.approximate_from.is_some_and(|a| a > line) {
            self.approximate_from = None;
        }
    }

    /// Number of lines whose start state is currently cached.
    #[must_use]
    pub fn known_lines(&self) -> usize {
        self.starts.len()
    }

    /// `true` when some cached state was reached by a lookback restart.
    #[must_use]
    pub fn is_approximate(&self) -> bool {
        self.approximate_from.is_some()
    }

    /// Tokens of `line`, lexing forward from the last known state if needed.
    pub fn tokens(&mut self, source: &(impl LineSource + ?Sized), line: usize) -> Vec<Token> {
        let count = source.line_count();
        let line = line.min(count.saturating_sub(1));
        if line >= self.starts.len() {
            let known = self.starts.len() - 1;
            if line - known > MAX_CATCHUP {
                let from = line - RESYNC_LOOKBACK;
                self.starts.resize(from + 1, State::Normal);
                self.approximate_from.get_or_insert(from);
            }
            while self.starts.len() <= line {
                let i = self.starts.len() - 1;
                let (_, next) = tokenize_line(self.lang, self.starts[i], source.line(i));
                self.starts.push(next);
            }
        }
        tokenize_line(self.lang, self.starts[line], source.line(line)).0
    }
}

/// Foreground for a token kind drawn on `surface`: a theme data hue, mixed toward
/// the primary text colour until it reaches WCAG AA (4.5:1).
#[must_use]
pub fn color(kind: Kind, theme: &Theme, surface: Color) -> Color {
    let p = &theme.palette;
    let base = match kind {
        Kind::Plain => p.text,
        Kind::Comment | Kind::Punctuation => p.muted,
        Kind::Keyword => data_color(theme, 6),
        Kind::Type => data_color(theme, 2),
        Kind::String | Kind::DiffAdd => data_color(theme, 5),
        Kind::Number | Kind::Constant => data_color(theme, 1),
        Kind::Function => data_color(theme, 0),
        Kind::Macro | Kind::Operator | Kind::Attribute => data_color(theme, 4),
        Kind::Property | Kind::Tag => data_color(theme, 3),
        Kind::Variable => data_color(theme, 2),
        Kind::Heading => data_color(theme, 0),
        Kind::Emphasis => data_color(theme, 1),
        Kind::Link => data_color(theme, 0),
        Kind::DiffRemove => data_color(theme, 7),
    };
    for i in 0..16 {
        let candidate = base.mix(p.text, i as f32 / 16.);
        if candidate.contrast_ratio(surface) >= 4.5 {
            return candidate;
        }
    }
    p.text
}

/// Bytes in the character starting at `i`. Fallback branches advance by this, so
/// no token boundary ever splits a character.
pub(crate) fn char_len(s: &str, i: usize) -> usize {
    s[i..].chars().next().map_or(1, char::len_utf8)
}

/// Byte index after the identifier starting at `i` (letters with their accents, digits, `_`, `$`).
pub(crate) fn ident_end(s: &str, i: usize) -> usize {
    s[i..]
        .find(|c: char| !(c.is_alphanumeric() || c == '_' || c == '$' || crate::font::is_accent(c)))
        .map_or(s.len(), |n| i + n)
}

/// Byte index of the end of a quoted string starting at `i` (the quote), honouring
/// backslash escapes unless `raw`. `None` when the line ends first.
pub(crate) fn string_end(s: &str, i: usize, quote: u8, raw: bool) -> Option<usize> {
    let b = s.as_bytes();
    let mut j = i + 1;
    while j < b.len() {
        match b[j] {
            b'\\' if !raw => j += 2,
            c if c == quote => return Some(j + 1),
            _ => j += 1,
        }
    }
    None
}

/// Length of a numeric literal at `i`, accepting radix prefixes, separators,
/// fractions, exponents and type suffixes.
pub(crate) fn number_end(s: &str, i: usize) -> usize {
    let b = s.as_bytes();
    let mut j = i;
    while j < b.len() {
        let c = b[j];
        if c.is_ascii_alphanumeric() || c == b'_' {
            if (c == b'e' || c == b'E')
                && !s[i..].starts_with("0x")
                && matches!(b.get(j + 1), Some(b'+' | b'-'))
            {
                j += 1;
            }
            j += 1;
        } else if c == b'.' && b.get(j + 1).is_some_and(u8::is_ascii_digit) {
            j += 1;
        } else {
            break;
        }
    }
    j
}
