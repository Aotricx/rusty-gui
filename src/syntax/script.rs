//! Lexers for Python, Ruby, shell, SQL, Lua and R.

use super::{Kind, Lang, Out, State, StrDelim, char_len, ident_end, number_end, string_end};

const PY_KW: &str = "and as assert async await break class continue def del elif else except finally for from global if import in is lambda nonlocal not or pass raise return try while with yield match case";
const PY_CONST: &str = "True False None self cls";
const PY_TYPES: &str = "int float str bool list dict set tuple bytes object type complex frozenset";
const RB_KW: &str = "alias and begin break case class def defined? do else elsif end ensure for if in module next not or redo rescue retry return super then undef unless until when while yield require require_relative include extend attr_accessor attr_reader attr_writer private protected public lambda proc";
const RB_CONST: &str = "true false nil self";
const SH_KW: &str = "case do done elif else esac export fi for function if in local readonly return select then time until while declare unset set shift source alias";
const SH_BUILTIN: &str = "cd echo eval exec exit printf pwd read test trap type umask wait kill";
const LUA_KW: &str = "and break do else elseif end for function goto if in local not or repeat return then until while";
const LUA_LIB: &str = "coroutine debug io math os package string table utf8";
const R_KW: &str = "break else for function if in next repeat return while library require";
const R_CONST: &str = "TRUE FALSE NULL NA NA_integer_ NA_real_ NA_character_ Inf NaN T F";
const SQL_KW: &str = "select distinct from where as join on left outer right inner full cross group by order limit offset asc desc and or not null true false with in is values insert into update set delete create drop table alter add column index view having union all case when then else end exists between like ilike primary key foreign references default unique constraint returning begin commit rollback if cascade using over partition";
const SQL_TYPES: &str = "int integer bigint smallint serial text varchar char boolean bool date time timestamp timestamptz numeric decimal float double real json jsonb uuid blob";

fn has(list: &str, w: &str, fold: bool) -> bool {
    list.split_ascii_whitespace().any(|k| {
        if fold {
            k.eq_ignore_ascii_case(w)
        } else {
            k == w
        }
    })
}

/// The body and level of a Lua long bracket, `[[` or `[==[`, that starts `s`.
fn long_bracket(s: &str) -> Option<(usize, u8)> {
    let level = s
        .strip_prefix('[')?
        .bytes()
        .take_while(|&c| c == b'=')
        .count();
    let level = u8::try_from(level).ok()?;
    let body = usize::from(level) + 2;
    (s.as_bytes().get(body - 1) == Some(&b'[')).then_some((body, level))
}

fn close_bracket(s: &str, level: u8) -> Option<usize> {
    let end = format!("]{}]", "=".repeat(usize::from(level)));
    s.find(&end).map(|at| at + end.len())
}

fn close(line: &str, d: StrDelim) -> Option<usize> {
    let b = line.as_bytes();
    let mut j = 0;
    while j < b.len() {
        if b[j] == b'\\' && !d.raw {
            j += 2;
        } else if b[j] == d.quote
            && b[j..].iter().take_while(|&&c| c == d.quote).count() >= usize::from(d.count)
        {
            return Some(j + usize::from(d.count));
        } else {
            j += 1;
        }
    }
    None
}

pub(super) fn lex(lang: Lang, state: State, s: &str, out: &mut Out) -> State {
    let b = s.as_bytes();
    let mut i = 0;
    match state {
        // A long bracket of Lua keeps its level in `hashes`.
        State::Str(d) => match if d.quote == b']' {
            close_bracket(s, d.hashes)
        } else {
            close(s, d)
        } {
            Some(e) => {
                out.push(0, e, Kind::String);
                i = e;
            }
            None => {
                out.push(0, s.len(), Kind::String);
                return state;
            }
        },
        State::Block(depth) => {
            // SQL `/* */`, Ruby `=begin`/`=end`.
            let end = if lang == Lang::Ruby {
                s.starts_with("=end").then_some(s.len())
            } else if lang == Lang::Lua {
                close_bracket(s, depth - 1)
            } else {
                s.find("*/").map(|n| n + 2)
            };
            match end {
                Some(e) => {
                    out.push(0, e, Kind::Comment);
                    i = e;
                }
                None => {
                    out.push(0, s.len(), Kind::Comment);
                    return State::Block(depth);
                }
            }
        }
        _ => {}
    }
    if lang == Lang::Ruby && i == 0 && s.starts_with("=begin") {
        out.push(0, s.len(), Kind::Comment);
        return State::Block(1);
    }
    let mut prev: Option<&str> = None;
    let mut command_position = true;
    while i < b.len() {
        let c = b[i];
        let rest = &s[i..];
        if c.is_ascii_whitespace() {
            i += 1;
            continue;
        }
        let hash_comment = c == b'#'
            && match lang {
                Lang::Shell => i == 0 || b[i - 1].is_ascii_whitespace(),
                Lang::Sql | Lang::Lua => false,
                _ => true,
            };
        if lang == Lang::Lua {
            let comment = rest.starts_with("--");
            let at = i + if comment { 2 } else { 0 };
            if let Some((body, level)) = long_bracket(&s[at..]) {
                let kind = if comment { Kind::Comment } else { Kind::String };
                match close_bracket(&s[at + body..], level) {
                    Some(e) => {
                        let e = at + body + e;
                        out.push(i, e, kind);
                        i = e;
                        continue;
                    }
                    None => {
                        out.push(i, s.len(), kind);
                        return if comment {
                            State::Block(level.saturating_add(1))
                        } else {
                            State::Str(StrDelim {
                                quote: b']',
                                count: 1,
                                hashes: level,
                                raw: true,
                            })
                        };
                    }
                }
            }
        }
        if hash_comment || (matches!(lang, Lang::Sql | Lang::Lua) && rest.starts_with("--")) {
            out.push(i, s.len(), Kind::Comment);
            return State::Normal;
        }
        if lang == Lang::Sql && rest.starts_with("/*") {
            match s[i + 2..].find("*/") {
                Some(n) => {
                    out.push(i, i + 4 + n, Kind::Comment);
                    i += 4 + n;
                    continue;
                }
                None => {
                    out.push(i, s.len(), Kind::Comment);
                    return State::Block(1);
                }
            }
        }
        if c == b'"' || c == b'\'' || (c == b'`' && !matches!(lang, Lang::Python | Lang::Lua)) {
            let raw = c == b'\'' && matches!(lang, Lang::Shell | Lang::Sql);
            let triple = lang == Lang::Python && rest.starts_with(&s[i..i + 1].repeat(3));
            if triple {
                let d = StrDelim {
                    quote: c,
                    count: 3,
                    hashes: 0,
                    raw: false,
                };
                match close(&s[i + 3..], d) {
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
            match string_end(s, i, c, raw || lang == Lang::Sql) {
                Some(e) => {
                    let ident = (lang == Lang::Sql && c == b'"') || (lang == Lang::R && c == b'`');
                    out.push(i, e, if ident { Kind::Property } else { Kind::String });
                    i = e;
                }
                None => {
                    out.push(i, s.len(), Kind::String);
                    // Shell and Ruby strings may span lines; Python and SQL ones may not.
                    return if matches!(lang, Lang::Shell | Lang::Ruby | Lang::R)
                        || (lang == Lang::Sql && c == b'\'')
                    {
                        State::Str(StrDelim {
                            quote: c,
                            count: 1,
                            hashes: 0,
                            raw,
                        })
                    } else {
                        State::Normal
                    };
                }
            }
            command_position = false;
            continue;
        }
        if lang == Lang::Python
            && (c == b'r'
                || c == b'b'
                || c == b'f'
                || c == b'u'
                || c == b'R'
                || c == b'B'
                || c == b'F')
        {
            // String prefix such as r"..", f'..', rb"..".
            let p = b[i..]
                .iter()
                .take_while(|x| x.is_ascii_alphabetic())
                .count();
            if p <= 2 && matches!(b.get(i + p), Some(b'"' | b'\'')) {
                let q = b[i + p];
                let triple = s[i + p..].starts_with(&s[i + p..i + p + 1].repeat(3));
                if triple {
                    let d = StrDelim {
                        quote: q,
                        count: 3,
                        hashes: 0,
                        raw: false,
                    };
                    match close(&s[i + p + 3..], d) {
                        Some(e) => {
                            out.push(i, i + p + 3 + e, Kind::String);
                            i += p + 3 + e;
                            continue;
                        }
                        None => {
                            out.push(i, s.len(), Kind::String);
                            return State::Str(d);
                        }
                    }
                }
                let e = string_end(s, i + p, q, false).unwrap_or(s.len());
                out.push(i, e, Kind::String);
                i = e;
                continue;
            }
        }
        if c.is_ascii_digit() {
            let e = number_end(s, i);
            out.push(i, e, Kind::Number);
            i = e;
            command_position = false;
            continue;
        }
        if lang == Lang::Shell && c == b'$' {
            let e = if b.get(i + 1) == Some(&b'{') {
                s[i..].find('}').map_or(s.len(), |n| i + n + 1)
            } else if b.get(i + 1) == Some(&b'(') {
                i + 2
            } else {
                let id = ident_end(s, i + 1);
                if id == i + 1 {
                    // `$?`, or a lone `$` before anything else.
                    if i + 1 < s.len() {
                        i + 1 + char_len(s, i + 1)
                    } else {
                        s.len()
                    }
                } else {
                    id
                }
            };
            out.push(i, e, Kind::Variable);
            i = e;
            command_position = false;
            continue;
        }
        if lang == Lang::Shell && c == b'-' && command_position_flag(b, i) {
            let e = s[i..].find(char::is_whitespace).map_or(s.len(), |n| i + n);
            out.push(i, e, Kind::Attribute);
            i = e;
            continue;
        }
        if (lang == Lang::Python && c == b'@' && s[..i].trim().is_empty())
            || (lang == Lang::Ruby && c == b'@')
            || (lang == Lang::Ruby && c == b'$')
        {
            let e = ident_end(s, i + 1 + usize::from(b.get(i + 1) == Some(&b'@')));
            out.push(
                i,
                e,
                if c == b'@' && lang == Lang::Python {
                    Kind::Attribute
                } else {
                    Kind::Variable
                },
            );
            i = e;
            continue;
        }
        if lang == Lang::Ruby
            && c == b':'
            && b.get(i + 1)
                .is_some_and(|x| x.is_ascii_alphabetic() || *x == b'_')
        {
            let e = ident_end(s, i + 1);
            out.push(i, e, Kind::Constant);
            i = e;
            continue;
        }
        if c.is_ascii_alphabetic() || c == b'_' || c >= 0x80 {
            let e = ident_end(s, i).max(i + s[i..].chars().next().map_or(1, char::len_utf8));
            let mut w = &s[i..e];
            let mut e = e;
            if lang == Lang::Ruby && matches!(b.get(e), Some(b'?' | b'!')) {
                e += 1;
                w = &s[i..e];
            }
            let after = s[e..].trim_start();
            let fold = lang == Lang::Sql;
            let (kw, konst, types) = match lang {
                Lang::Python => (PY_KW, PY_CONST, PY_TYPES),
                Lang::Ruby => (RB_KW, RB_CONST, ""),
                Lang::Shell => (SH_KW, "true false", SH_BUILTIN),
                Lang::Lua => (LUA_KW, "true false nil self", LUA_LIB),
                Lang::R => (R_KW, R_CONST, ""),
                _ => (SQL_KW, "", SQL_TYPES),
            };
            let kind = if has(kw, w, fold) {
                Kind::Keyword
            } else if has(konst, w, fold) {
                Kind::Constant
            } else if matches!(prev, Some("def"))
                || (lang == Lang::Lua && matches!(prev, Some("function")))
                || (lang == Lang::R && names_function(after))
            {
                Kind::Function
            } else if matches!(prev, Some("class" | "module")) {
                Kind::Type
            } else if lang == Lang::Shell && has(types, w, false) {
                Kind::Macro
            } else if lang == Lang::Shell && command_position && !after.starts_with('=') {
                Kind::Function
            } else if lang != Lang::Shell && has(types, w, fold) {
                Kind::Type
            } else if lang == Lang::Shell && after.starts_with('=') {
                Kind::Variable
            } else if after.starts_with('(') && lang != Lang::Shell {
                Kind::Function
            } else if lang != Lang::Sql && w.starts_with(char::is_uppercase) && lang != Lang::Shell
            {
                Kind::Type
            } else {
                Kind::Plain
            };
            prev = (kind == Kind::Keyword).then_some(w);
            command_position = false;
            out.push(i, e, kind);
            i = e;
            continue;
        }
        let kind = if b"+-*/%=<>!&|^~?:".contains(&c) {
            Kind::Operator
        } else if b"()[]{}.,;".contains(&c) {
            Kind::Punctuation
        } else {
            Kind::Plain
        };
        command_position = lang == Lang::Shell && matches!(c, b'|' | b'&' | b';' | b'(' | b'{');
        prev = None;
        out.push(i, i + 1, kind);
        i += 1;
    }
    State::Normal
}

/// Whether what follows a name in R makes it a function: `<- function(` or `= function(`.
fn names_function(after: &str) -> bool {
    after
        .strip_prefix("<-")
        .or_else(|| after.strip_prefix('='))
        .is_some_and(|v| {
            v.trim_start()
                .strip_prefix("function")
                .is_some_and(|v| v.trim_start().starts_with('('))
        })
}

fn command_position_flag(b: &[u8], i: usize) -> bool {
    (i == 0 || b[i - 1].is_ascii_whitespace())
        && b.get(i + 1)
            .is_some_and(|c| c.is_ascii_alphabetic() || *c == b'-')
}
