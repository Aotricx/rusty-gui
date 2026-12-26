//! Lossless lexical highlighting. No execution, parsing of imports, or I/O.
use crate::{Color, Theme, theme_presets::data_color};

/// Language selected by a fence info string.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Language {
    /// Rust source.
    Rust,
    /// TypeScript or TSX.
    TypeScript,
    /// JavaScript or JSX.
    JavaScript,
    /// Python source.
    Python,
    /// JSON data.
    Json,
    /// Bourne-style shell.
    Shell,
    /// SQL statements.
    Sql,
    /// Unified diff.
    Diff,
    /// Unknown or untagged input.
    #[default]
    Plain,
}

impl Language {
    /// Maps a case-insensitive fence tag to a language. What follows a comma, as in
    /// `rust,no_run`, says something else.
    #[must_use]
    pub fn from_tag(tag: &str) -> Self {
        match tag
            .split(|c: char| c == ',' || c.is_whitespace())
            .next()
            .unwrap_or_default()
            .to_ascii_lowercase()
            .as_str()
        {
            "rust" | "rs" => Self::Rust,
            "ts" | "tsx" | "typescript" => Self::TypeScript,
            "js" | "jsx" | "javascript" | "mjs" => Self::JavaScript,
            "py" | "python" | "python3" => Self::Python,
            "json" | "jsonc" => Self::Json,
            "sh" | "bash" | "shell" | "zsh" => Self::Shell,
            "sql" => Self::Sql,
            "diff" | "patch" => Self::Diff,
            _ => Self::Plain,
        }
    }
}

/// Syntactic role used to choose a foreground.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum TokenKind {
    /// Identifier, whitespace, or literal text.
    Plain,
    /// Reserved word or language constant.
    Keyword,
    /// Built-in or capitalized type.
    Type,
    /// Quoted literal.
    String,
    /// Numeric literal.
    Number,
    /// Line or block comment.
    Comment,
    /// Function call or definition.
    Function,
    /// Rust macro invocation.
    Macro,
    /// Symbolic operator.
    Operator,
    /// Delimiter or separator.
    Punctuation,
    /// Added diff line.
    DiffAdd,
    /// Removed diff line.
    DiffRemove,
}

/// One token, including all original whitespace.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HighlightSpan {
    /// Token classification.
    pub kind: TokenKind,
    /// Source substring.
    pub text: String,
}

/// Chooses theme inks, mixing toward primary text until AA on the code surface.
#[must_use]
pub fn token_color(kind: TokenKind, theme: &Theme, surface: Color) -> Color {
    use TokenKind::*;
    let p = &theme.palette;
    let color = match kind {
        Plain => p.text,
        Comment | Punctuation => p.muted,
        Keyword => data_color(theme, 6),
        Type => data_color(theme, 2),
        String | DiffAdd => data_color(theme, 5),
        Number => data_color(theme, 1),
        Function => data_color(theme, 0),
        Macro | Operator => data_color(theme, 4),
        DiffRemove => data_color(theme, 7),
    };
    for i in 0..16 {
        let candidate = color.mix(p.text, i as f32 / 16.);
        if candidate.contrast_ratio(surface) >= 4.5 {
            return candidate;
        }
    }
    p.text
}

fn identifier(lang: Language, word: &str, rest: &str) -> TokenKind {
    use Language::*;
    let keywords = match lang {
        Rust => {
            "as async await break const continue crate dyn else enum extern false fn for if impl in let loop match mod move mut pub ref return self Self static struct super trait true type unsafe use where while yield"
        }
        TypeScript | JavaScript => {
            "abstract as async await break case catch class const continue default delete do else enum export extends false finally for from function if implements import in instanceof interface let new null of private protected public readonly return static switch this throw true try type typeof undefined var void while yield"
        }
        Python => {
            "and as assert async await break class continue def del elif else except False finally for from global if import in is lambda None nonlocal not or pass raise return True try while with yield"
        }
        Shell => {
            "case do done elif else esac export false fi for function if in local return then true until while"
        }
        Json => "true false null",
        Sql => {
            "select distinct from where as join on left outer right inner group by order limit asc desc and or not null true false with in is values insert into update set delete create drop table alter having union case when then else end"
        }
        _ => "",
    };
    if keywords.split_ascii_whitespace().any(|k| {
        if lang == Sql {
            k.eq_ignore_ascii_case(word)
        } else {
            k == word
        }
    }) {
        return TokenKind::Keyword;
    }
    if lang == Rust && rest.starts_with('!') {
        return TokenKind::Macro;
    }
    if rest.trim_start().starts_with('(') {
        return TokenKind::Function;
    }
    if matches!(lang, Rust | TypeScript | JavaScript | Python)
        && (word.starts_with(char::is_uppercase)
            || matches!(
                word,
                "i8" | "i16"
                    | "i32"
                    | "i64"
                    | "i128"
                    | "u8"
                    | "u16"
                    | "u32"
                    | "u64"
                    | "u128"
                    | "f32"
                    | "f64"
                    | "usize"
                    | "isize"
                    | "str"
                    | "char"
                    | "bool"
                    | "string"
                    | "number"
                    | "boolean"
                    | "any"
                    | "unknown"
                    | "int"
                    | "float"
                    | "list"
                    | "dict"
            ))
    {
        return TokenKind::Type;
    }
    TokenKind::Plain
}

fn quoted(s: &str, quote: char) -> usize {
    let mut escaped = false;
    for (i, c) in s.char_indices().skip(1) {
        if !escaped && c == quote {
            return i + c.len_utf8();
        }
        escaped = c == '\\' && !escaped;
    }
    s.len()
}

/// Characters a shell word may contain besides letters and digits: flags, paths and addresses
/// such as `--release`, `./scripts/web.sh` and `https://example.com/a.git` are one word each.
const SHELL_WORD: &str = "-/.~+@%:,";

fn lex(lang: Language, mut s: &str, block: &mut bool) -> Vec<HighlightSpan> {
    use TokenKind::*;
    let mut out = Vec::new();
    let shell = lang == Language::Shell;
    let slash = matches!(
        lang,
        Language::Rust | Language::JavaScript | Language::TypeScript | Language::Json
    );
    while let Some(ch) = s.chars().next() {
        let (kind, n) = if lang == Language::Plain {
            (Plain, s.len())
        } else if lang == Language::Diff {
            let kind = if s.starts_with('+') && !s.starts_with("+++") {
                DiffAdd
            } else if s.starts_with('-') && !s.starts_with("---") {
                DiffRemove
            } else if s.starts_with("@@") {
                Keyword
            } else {
                Plain
            };
            (kind, s.len())
        } else if *block || ((slash || lang == Language::Sql) && s.starts_with("/*")) {
            let start = if *block { 0 } else { 2 };
            let end = s[start..].find("*/");
            *block = end.is_none();
            (Comment, end.map_or(s.len(), |i| start + i + 2))
        } else if (slash && s.starts_with("//"))
            || (lang == Language::Sql && s.starts_with("--"))
            || (matches!(lang, Language::Python | Language::Shell) && ch == '#')
        {
            (Comment, s.len())
        } else if ch.is_whitespace() {
            (Plain, s.len() - s.trim_start().len())
        } else if ch == '\''
            && lang == Language::Rust
            && s[1..].starts_with(char::is_alphabetic)
            && s.chars().nth(2) != Some('\'')
        {
            (Punctuation, 1)
        } else if matches!(ch, '"' | '\'' | '`') {
            (String, quoted(s, ch))
        } else if ch.is_ascii_digit() {
            let mut decimal = false;
            let mut n = 0;
            for (i, b) in s.bytes().enumerate() {
                if b == b'.' && !decimal && s.as_bytes().get(i + 1).is_some_and(u8::is_ascii_digit)
                {
                    decimal = true;
                } else if !b.is_ascii_alphanumeric() && b != b'_' {
                    break;
                }
                n += 1;
            }
            (Number, n)
        } else if ch.is_alphabetic() || ch == '_' || ch == '$' || (shell && SHELL_WORD.contains(ch))
        {
            // `#` starts a shell comment only at the start of a word.
            let inside = |c: char| {
                c.is_alphanumeric()
                    || c == '_'
                    || c == '$'
                    || (shell && (c == '#' || SHELL_WORD.contains(c)))
            };
            let n = s.find(|c: char| !inside(c)).unwrap_or(s.len());
            let kind = identifier(lang, &s[..n], &s[n..]);
            (kind, n + usize::from(kind == Macro))
        } else if "+-*/=<>!&|%^~?".contains(ch) {
            (Operator, 1)
        } else if "()[]{}.:,;".contains(ch) {
            (Punctuation, 1)
        } else {
            (Plain, ch.len_utf8())
        };
        out.push(HighlightSpan {
            kind,
            text: s[..n].to_owned(),
        });
        s = &s[n..];
    }
    out
}

/// Highlights an isolated line, starting outside a comment.
#[must_use]
pub fn highlight_line(lang: Language, line: &str) -> Vec<HighlightSpan> {
    lex(lang, line, &mut false)
}

/// Highlights source lines in order, retaining block comment state across lines.
#[must_use]
pub fn highlight(lang: Language, code: &str) -> Vec<Vec<HighlightSpan>> {
    let mut block = false;
    code.lines()
        .map(|line| lex(lang, line, &mut block))
        .collect()
}
