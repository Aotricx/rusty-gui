//! Lexer for brace-and-semicolon languages.

use super::{Kind, Lang, Out, State, StrDelim, ident_end, number_end, string_end};

struct Cfg {
    keywords: &'static str,
    types: &'static str,
    consts: &'static str,
    rust: bool,
    nested_comments: bool,
    cap_types: bool,
    backtick: bool,
    triple: bool,
    at_attr: bool,
    directive: bool,
}

const RUST: Cfg = Cfg {
    keywords: "as async await break const continue crate dyn else enum extern fn for if impl in let loop match mod move mut pub ref return self Self static struct super trait type unsafe use where while yield union macro_rules",
    types: "i8 i16 i32 i64 i128 isize u8 u16 u32 u64 u128 usize f32 f64 bool char str String Vec Option Result Box Rc Arc",
    consts: "true false None Some Ok Err",
    rust: true,
    nested_comments: true,
    cap_types: true,
    backtick: false,
    triple: false,
    at_attr: false,
    directive: false,
};
const JS: Cfg = Cfg {
    keywords: "async await break case catch class const continue debugger default delete do else export extends finally for from function if import in instanceof let new of return static super switch this throw try typeof var void while with yield get set",
    types: "string number boolean any unknown never object symbol bigint Promise Array Map Set Record",
    consts: "true false null undefined NaN Infinity",
    rust: false,
    nested_comments: false,
    cap_types: true,
    backtick: true,
    triple: false,
    at_attr: false,
    directive: false,
};
const TS: Cfg = Cfg {
    keywords: "abstract as async await break case catch class const constructor continue declare default delete do else enum export extends finally for from function if implements import in instanceof interface is keyof let namespace new of override private protected public readonly return satisfies static super switch this throw try type typeof var void while with yield get set infer module",
    at_attr: true,
    ..JS
};
const GO: Cfg = Cfg {
    keywords: "break case chan const continue default defer else fallthrough for func go goto if import interface map package range return select struct switch type var",
    types: "bool byte complex64 complex128 error float32 float64 int int8 int16 int32 int64 rune string uint uint8 uint16 uint32 uint64 uintptr any",
    consts: "true false nil iota",
    rust: false,
    nested_comments: false,
    cap_types: true,
    backtick: true,
    triple: false,
    at_attr: false,
    directive: false,
};
const SWIFT: Cfg = Cfg {
    keywords: "actor associatedtype async await break case catch class continue default defer deinit do else enum extension fallthrough fileprivate final for func guard if import in indirect init inout internal is lazy let mutating nonisolated open operator override private protocol public repeat required rethrows return self Self some static struct subscript super switch throw throws try typealias var weak where while any",
    types: "Int Int8 Int16 Int32 Int64 UInt UInt8 UInt16 UInt32 UInt64 Float Double Bool String Character Array Dictionary Set Optional Void Any AnyObject",
    consts: "true false nil",
    rust: false,
    nested_comments: true,
    cap_types: true,
    backtick: false,
    triple: true,
    at_attr: true,
    directive: false,
};
const C: Cfg = Cfg {
    keywords: "auto break case const continue default do else enum extern for goto if inline register restrict return sizeof static struct switch typedef union volatile while",
    types: "char double float int long short signed unsigned void size_t bool int8_t int16_t int32_t int64_t uint8_t uint16_t uint32_t uint64_t FILE",
    consts: "true false NULL",
    rust: false,
    nested_comments: false,
    cap_types: false,
    backtick: false,
    triple: false,
    at_attr: false,
    directive: true,
};
const CPP: Cfg = Cfg {
    keywords: "alignas alignof and asm auto break case catch class concept const consteval constexpr constinit const_cast continue co_await co_return co_yield decltype default delete do dynamic_cast else enum explicit export extern for friend goto if inline mutable namespace new noexcept not operator or override private protected public register reinterpret_cast requires return sizeof static static_assert static_cast struct switch template this thread_local throw try typedef typeid typename union using virtual volatile while",
    types: "char double float int long short signed unsigned void size_t bool string vector map set unique_ptr shared_ptr auto",
    consts: "true false nullptr NULL",
    cap_types: false,
    ..C
};
const JAVA: Cfg = Cfg {
    keywords: "abstract assert break case catch class continue default do else enum extends final finally for if implements import instanceof interface native new package private protected public return static strictfp super switch synchronized this throw throws transient try volatile while record sealed permits var yield",
    types: "boolean byte char double float int long short void String Integer Long Double Object List Map Set",
    consts: "true false null",
    rust: false,
    nested_comments: false,
    cap_types: true,
    backtick: false,
    triple: true,
    at_attr: true,
    directive: false,
};
const KOTLIN: Cfg = Cfg {
    keywords: "abstract actual annotation as break by catch class companion const constructor continue crossinline data do dynamic else enum expect external final finally for fun get if import in infix init inline inner interface internal is lateinit noinline object open operator out override package private protected public reified return sealed set super suspend tailrec this throw try typealias typeof val var vararg when where while",
    types: "Int Long Short Byte Float Double Boolean Char String Unit Any Nothing Array List Map Set",
    consts: "true false null",
    nested_comments: true,
    ..JAVA
};
const CSHARP: Cfg = Cfg {
    keywords: "abstract as async await base break case catch checked class const continue default delegate do else enum event explicit extern finally fixed for foreach goto if implicit in interface internal is lock namespace new operator out override params private protected public readonly record ref return sealed sizeof stackalloc static struct switch this throw try typeof unchecked unsafe using virtual volatile while var get set init yield",
    types: "bool byte char decimal double float int long object sbyte short string uint ulong ushort void dynamic String List Dictionary Task",
    consts: "true false null",
    directive: true,
    ..JAVA
};
const DART: Cfg = Cfg {
    keywords: "abstract as assert async await base break case catch class const continue covariant default deferred do else enum export extends extension external factory final finally for get if implements import in interface is late library mixin new on operator part required rethrow return sealed set show hide static super switch sync this throw try typedef var when while with yield",
    types: "int double num bool String List Map Set Future Stream Iterable Object dynamic void Never Widget",
    consts: "true false null",
    nested_comments: true,
    ..JAVA
};
const PHP: Cfg = Cfg {
    keywords: "abstract and as break callable case catch class clone const continue declare default do echo else elseif empty enddeclare endfor endforeach endif endswitch endwhile enum extends final finally fn for foreach function global goto if implements include include_once instanceof insteadof interface isset list match namespace new or print private protected public readonly require require_once return static switch throw trait try unset use var while xor yield",
    types: "array bool float int iterable mixed never object string void",
    consts: "true false null TRUE FALSE NULL self parent",
    triple: false,
    at_attr: false,
    backtick: true,
    ..JAVA
};
const GROOVY: Cfg = Cfg {
    keywords: "abstract as assert break case catch class const continue def default do else enum extends final finally for if implements import in instanceof interface new package private protected public return static super switch synchronized this throw throws trait try var volatile while",
    ..JAVA
};

fn words(list: &str, w: &str) -> bool {
    list.split_ascii_whitespace().any(|k| k == w)
}

/// Finds the end of a string continuing from a previous line.
fn close_at(line: &str, d: StrDelim) -> Option<usize> {
    let b = line.as_bytes();
    let mut j = 0;
    while j < b.len() {
        if b[j] == b'\\' && !d.raw {
            j += 2;
            continue;
        }
        if b[j] == d.quote {
            let need = usize::from(d.count);
            let run = b[j..].iter().take_while(|&&c| c == d.quote).count();
            if run >= need {
                let h = usize::from(d.hashes);
                let after = &b[j + need..];
                if after.len() >= h && after[..h].iter().all(|&c| c == b'#') {
                    return Some(j + need + h);
                }
            }
            j += run.max(1);
            continue;
        }
        j += 1;
    }
    None
}

pub(super) fn lex(lang: Lang, mut state: State, s: &str, out: &mut Out) -> State {
    let cfg = match lang {
        Lang::Rust => &RUST,
        Lang::TypeScript => &TS,
        Lang::JavaScript => &JS,
        Lang::Go => &GO,
        Lang::Swift => &SWIFT,
        Lang::C => &C,
        Lang::Cpp => &CPP,
        Lang::Java => &JAVA,
        Lang::Kotlin => &KOTLIN,
        Lang::Dart => &DART,
        Lang::Php => &PHP,
        Lang::Groovy => &GROOVY,
        _ => &CSHARP,
    };
    let b = s.as_bytes();
    let mut i = 0;
    // Continue what the previous line left open.
    match state {
        State::Block(mut depth) => {
            let mut j = 0;
            loop {
                if s[j..].starts_with("*/") {
                    j += 2;
                    depth -= 1;
                    if depth == 0 {
                        break;
                    }
                } else if cfg.nested_comments && s[j..].starts_with("/*") {
                    j += 2;
                    depth = depth.saturating_add(1);
                } else if j < s.len() {
                    j += s[j..].chars().next().map_or(1, char::len_utf8);
                } else {
                    out.push(0, s.len(), Kind::Comment);
                    return State::Block(depth);
                }
            }
            out.push(0, j, Kind::Comment);
            i = j;
            state = State::Normal;
        }
        State::Str(d) => match close_at(s, d) {
            Some(end) => {
                out.push(0, end, Kind::String);
                i = end;
                state = State::Normal;
            }
            None => {
                out.push(0, s.len(), Kind::String);
                return State::Str(d);
            }
        },
        _ => state = State::Normal,
    }
    let _ = state;
    let mut prev_kw: Option<&str> = None;
    let trimmed = s.trim_start();
    if cfg.directive && trimmed.starts_with('#') && i == 0 {
        let word = s.len() - trimmed.len() + 1;
        let word = word + (s[word..].len() - s[word..].trim_start().len());
        let end = s[word..]
            .find(|c: char| !c.is_alphanumeric())
            .map_or(s.len(), |n| word + n);
        out.push(s.len() - trimmed.len(), end, Kind::Macro);
        i = end;
        if s[word..end] == *"include" {
            if let Some(q) = s[end..].find(['<', '"']) {
                out.push(end + q, s.len(), Kind::String);
                return State::Normal;
            }
        }
    }
    while i < b.len() {
        let c = b[i];
        let rest = &s[i..];
        if c.is_ascii_whitespace() {
            i += 1;
            continue;
        }
        if rest.starts_with("//") || (lang == Lang::Php && c == b'#' && !rest.starts_with("#[")) {
            out.push(i, s.len(), Kind::Comment);
            return State::Normal;
        }
        if rest.starts_with("/*") {
            let mut depth: u8 = 1;
            let mut j = i + 2;
            loop {
                if s[j..].starts_with("*/") {
                    j += 2;
                    depth -= 1;
                    if depth == 0 {
                        break;
                    }
                } else if cfg.nested_comments && s[j..].starts_with("/*") {
                    j += 2;
                    depth = depth.saturating_add(1);
                } else if j < s.len() {
                    j += s[j..].chars().next().map_or(1, char::len_utf8);
                } else {
                    out.push(i, s.len(), Kind::Comment);
                    return State::Block(depth);
                }
            }
            out.push(i, j, Kind::Comment);
            i = j;
            continue;
        }
        // Rust raw and byte strings: r"..", r#".."#, br".."
        if cfg.rust && (c == b'r' || (c == b'b' && b.get(i + 1) == Some(&b'r'))) {
            let k = i + if c == b'b' { 2 } else { 1 };
            let hashes = b[k.min(b.len())..]
                .iter()
                .take_while(|&&x| x == b'#')
                .count();
            if b.get(k + hashes) == Some(&b'"')
                && (i == 0 || !(b[i - 1].is_ascii_alphanumeric() || b[i - 1] == b'_'))
            {
                let d = StrDelim {
                    quote: b'"',
                    count: 1,
                    hashes: hashes as u8,
                    raw: true,
                };
                let body = k + hashes + 1;
                return match close_at(&s[body..], d) {
                    Some(e) => {
                        out.push(i, body + e, Kind::String);
                        i = body + e;
                        continue;
                    }
                    None => {
                        out.push(i, s.len(), Kind::String);
                        State::Str(d)
                    }
                };
            }
        }
        if lang == Lang::Php {
            // Where the code starts and ends in a page.
            if let Some(tag) = ["<?php", "<?=", "?>"]
                .into_iter()
                .find(|t| rest.starts_with(t))
            {
                out.push(i, i + tag.len(), Kind::Tag);
                i += tag.len();
                continue;
            }
            if c == b'$' {
                let e = ident_end(s, i + 1);
                if e > i + 1 {
                    out.push(i, e, Kind::Variable);
                    i = e;
                    prev_kw = None;
                    continue;
                }
            }
        }
        let single = c == b'\'' && matches!(lang, Lang::Dart | Lang::Groovy);
        if c == b'"' || (c == b'`' && cfg.backtick) || (single && rest.starts_with("'''")) {
            let triple = cfg.triple && (single || rest.starts_with("\"\"\""));
            if triple {
                let d = StrDelim {
                    quote: c,
                    count: 3,
                    hashes: 0,
                    raw: false,
                };
                match close_at(&s[i + 3..], d) {
                    Some(e) => {
                        out.push(i, i + 3 + e, Kind::String);
                        i += 3 + e;
                        continue;
                    }
                    None => {
                        out.push(i, s.len(), Kind::String);
                        return State::Str(d);
                    }
                }
            }
            match string_end(s, i, c, c == b'`' && lang == Lang::Go) {
                Some(e) => {
                    out.push(i, e, Kind::String);
                    i = e;
                }
                None if c == b'`' => {
                    out.push(i, s.len(), Kind::String);
                    return State::Str(StrDelim {
                        quote: b'`',
                        count: 1,
                        hashes: 0,
                        raw: lang == Lang::Go,
                    });
                }
                None => {
                    out.push(i, s.len(), Kind::String);
                    return State::Normal;
                }
            }
            continue;
        }
        if c == b'\'' {
            if cfg.rust {
                // Lifetime `'a` versus char literal `'a'`.
                let id = ident_end(s, i + 1);
                if id > i + 1 && b.get(id) != Some(&b'\'') {
                    out.push(i, id, Kind::Type);
                    i = id;
                    continue;
                }
            }
            let e = string_end(s, i, b'\'', false).unwrap_or(s.len());
            out.push(i, e, Kind::String);
            i = e;
            continue;
        }
        if c.is_ascii_digit() || (c == b'.' && b.get(i + 1).is_some_and(u8::is_ascii_digit)) {
            let e = number_end(s, i + usize::from(c == b'.'));
            out.push(i, e, Kind::Number);
            i = e;
            continue;
        }
        if cfg.rust && (rest.starts_with("#[") || rest.starts_with("#![")) {
            let mut depth = 0;
            let mut e = s.len();
            for (n, ch) in s[i..].char_indices() {
                match ch {
                    '[' => depth += 1,
                    ']' => {
                        depth -= 1;
                        if depth == 0 {
                            e = i + n + 1;
                            break;
                        }
                    }
                    _ => {}
                }
            }
            out.push(i, e, Kind::Attribute);
            i = e;
            continue;
        }
        if c == b'@' && cfg.at_attr {
            let e = ident_end(s, i + 1);
            if e > i + 1 {
                out.push(i, e, Kind::Attribute);
                i = e;
                continue;
            }
        }
        if c.is_ascii_alphabetic() || c == b'_' || c == b'$' || c >= 0x80 {
            let e = ident_end(s, i).max(i + s[i..].chars().next().map_or(1, char::len_utf8));
            let w = &s[i..e];
            let after = &s[e..];
            let kind = if words(cfg.keywords, w) {
                Kind::Keyword
            } else if words(cfg.consts, w) {
                Kind::Constant
            } else if cfg.rust && after.starts_with('!') && !after.starts_with("!=") {
                out.push(i, e + 1, Kind::Macro);
                i = e + 1;
                prev_kw = None;
                continue;
            } else if matches!(
                prev_kw,
                Some(
                    "struct"
                        | "enum"
                        | "trait"
                        | "type"
                        | "impl"
                        | "class"
                        | "interface"
                        | "protocol"
                        | "mod"
                        | "union"
                        | "typealias"
                        | "namespace"
                        | "record"
                        | "object"
                        | "extension"
                        | "actor"
                )
            ) {
                Kind::Type
            } else if matches!(prev_kw, Some("fn" | "func" | "function" | "fun")) {
                Kind::Function
            } else if words(cfg.types, w) {
                Kind::Type
            } else if after.trim_start().starts_with('(') {
                Kind::Function
            } else if cfg.cap_types && w.starts_with(char::is_uppercase) {
                Kind::Type
            } else {
                Kind::Plain
            };
            prev_kw = (kind == Kind::Keyword).then_some(w);
            out.push(i, e, kind);
            i = e;
            continue;
        }
        prev_kw = None;
        let kind = if b"+-*/%=<>!&|^~?:".contains(&c) {
            Kind::Operator
        } else if b"()[]{}.,;".contains(&c) {
            Kind::Punctuation
        } else {
            Kind::Plain
        };
        out.push(i, i + 1, kind);
        i += 1;
    }
    State::Normal
}
