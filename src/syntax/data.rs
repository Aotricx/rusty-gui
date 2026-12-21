//! Lexers for data and style languages: JSON, YAML, TOML and CSS.

use super::{Kind, Lang, Out, State, StrDelim, char_len, ident_end, number_end, string_end};

pub(super) fn lex(lang: Lang, state: State, s: &str, out: &mut Out) -> State {
    match lang {
        Lang::Json => json(state, s, out),
        Lang::Yaml => yaml(state, s, out),
        Lang::Toml => toml(state, s, out),
        _ => css(state, s, out),
    }
}

/// Finishes a `/* ... */` comment that began before `from`; returns the new
/// position, or `None` (comment continues) after painting the rest.
fn block_end(s: &str, from: usize, out: &mut Out, start: usize) -> Option<usize> {
    match s[from..].find("*/") {
        Some(n) => {
            out.push(start, from + n + 2, Kind::Comment);
            Some(from + n + 2)
        }
        None => {
            out.push(start, s.len(), Kind::Comment);
            None
        }
    }
}

fn json(state: State, s: &str, out: &mut Out) -> State {
    let b = s.as_bytes();
    let mut i = 0;
    if matches!(state, State::Block(_)) {
        match block_end(s, 0, out, 0) {
            Some(e) => i = e,
            None => return state,
        }
    }
    while i < b.len() {
        let c = b[i];
        let rest = &s[i..];
        if c.is_ascii_whitespace() {
            i += 1;
        } else if rest.starts_with("//") {
            out.push(i, s.len(), Kind::Comment);
            return State::Normal;
        } else if rest.starts_with("/*") {
            match block_end(s, i + 2, out, i) {
                Some(e) => i = e,
                None => return State::Block(1),
            }
        } else if c == b'"' || c == b'\'' {
            let e = string_end(s, i, c, false).unwrap_or(s.len());
            let key = s[e..].trim_start().starts_with(':');
            out.push(i, e, if key { Kind::Property } else { Kind::String });
            i = e;
        } else if c.is_ascii_digit() || (c == b'-' && b.get(i + 1).is_some_and(u8::is_ascii_digit))
        {
            let e = number_end(s, i + 1);
            out.push(i, e, Kind::Number);
            i = e;
        } else if c.is_ascii_alphabetic() {
            let e = ident_end(s, i);
            let kind = if matches!(&s[i..e], "true" | "false" | "null") {
                Kind::Constant
            } else {
                Kind::Plain
            };
            out.push(i, e, kind);
            i = e;
        } else {
            let kind = if b"[]{},:".contains(&c) {
                Kind::Punctuation
            } else {
                Kind::Plain
            };
            let step = char_len(s, i);
            out.push(i, i + step, kind);
            i += step;
        }
    }
    State::Normal
}

fn scalar_value(s: &str, mut i: usize, out: &mut Out, flow: bool) -> Option<u8> {
    let b = s.as_bytes();
    while i < b.len() {
        let c = b[i];
        if c.is_ascii_whitespace() {
            i += 1;
        } else if c == b'#' && (i == 0 || b[i - 1].is_ascii_whitespace()) {
            out.push(i, s.len(), Kind::Comment);
            return None;
        } else if c == b'"' || c == b'\'' {
            let e = string_end(s, i, c, c == b'\'').unwrap_or(s.len());
            let key = flow && s[e..].trim_start().starts_with(':');
            out.push(i, e, if key { Kind::Property } else { Kind::String });
            i = e;
        } else if (c == b'|' || c == b'>')
            && s[i + 1..]
                .trim_matches([
                    '+', '-', ' ', '0', '1', '2', '3', '4', '5', '6', '7', '8', '9',
                ])
                .is_empty()
            || ((c == b'|' || c == b'>') && s[i + 1..].trim_start().starts_with('#'))
        {
            out.push(i, i + 1, Kind::Operator);
            let indent = s.len() - s.trim_start().len();
            let rest = s[i + 1..].trim_start();
            if rest.starts_with('#') {
                out.push(s.len() - rest.len(), s.len(), Kind::Comment);
            }
            return Some(u8::try_from(indent).unwrap_or(u8::MAX));
        } else if c == b'&' || c == b'*' {
            let e = s[i + 1..]
                .find(|ch: char| ch.is_whitespace() || ",]}".contains(ch))
                .map_or(s.len(), |n| i + 1 + n);
            out.push(i, e, Kind::Variable);
            i = e;
        } else if c == b'!' {
            let e = s[i..].find(char::is_whitespace).map_or(s.len(), |n| i + n);
            out.push(i, e, Kind::Attribute);
            i = e;
        } else if b"[]{},".contains(&c) {
            out.push(i, i + 1, Kind::Punctuation);
            i += 1;
        } else {
            let end = s[i..]
                .find(|ch: char| flow && ",]}".contains(ch))
                .map_or(s.len(), |n| i + n);
            // A plain scalar ends at ` #` or, in a flow, at a separator.
            let end = s[i..end].find(" #").map_or(end, |n| i + n);
            let word = s[i..end].trim_end();
            let kind = if matches!(
                word,
                "true" | "false" | "null" | "~" | "True" | "False" | "Null" | "yes" | "no"
            ) {
                Kind::Constant
            } else if word.parse::<f64>().is_ok() || word.starts_with("0x") {
                Kind::Number
            } else {
                Kind::Plain
            };
            let e = i + word.len().max(char_len(s, i));
            if flow && word.contains(':') && s[i..end].trim_end().ends_with(':') {
                out.push(i, e - 1, Kind::Property);
                out.push(e - 1, e, Kind::Punctuation);
            } else {
                out.push(i, e, kind);
            }
            i = e;
        }
    }
    None
}

fn yaml(state: State, s: &str, out: &mut Out) -> State {
    let indent = s.len() - s.trim_start().len();
    if let State::Scalar(base) = state {
        if s.trim().is_empty() || indent > usize::from(base) {
            out.push(0, s.len(), Kind::String);
            return state;
        }
    }
    let t = s.trim_start();
    if (s.starts_with("---") || s.starts_with("...")) && s[3..].trim().is_empty() {
        out.push(0, 3, Kind::Punctuation);
        return State::Normal;
    }
    if t.starts_with('#') {
        out.push(indent, s.len(), Kind::Comment);
        return State::Normal;
    }
    let mut i = indent;
    let mut base = indent;
    while s[i..].starts_with("- ") || &s[i..] == "-" {
        out.push(i, i + 1, Kind::Punctuation);
        i += 1;
        let ws = s[i..].len() - s[i..].trim_start().len();
        i += ws;
        base = i;
    }
    // `key:` at the start of what remains.
    let rest = &s[i..];
    let key_end = if rest.starts_with('"') || rest.starts_with('\'') {
        string_end(s, i, rest.as_bytes()[0], rest.starts_with('\''))
            .filter(|&e| s[e..].starts_with(':'))
    } else if rest.starts_with(['[', '{', '&', '*', '!', '|', '>', '#']) {
        None
    } else {
        let mut found = None;
        for (n, ch) in rest.char_indices() {
            if ch == ':' && rest[n + 1..].chars().next().is_none_or(char::is_whitespace) {
                found = Some(i + n);
                break;
            }
            if ch == '#' && n > 0 && rest[..n].ends_with(' ') {
                break;
            }
        }
        found
    };
    if let Some(e) = key_end {
        out.push(i, e, Kind::Property);
        out.push(e, e + 1, Kind::Punctuation);
        i = e + 1;
        return match scalar_value(s, i, out, false) {
            Some(_) => State::Scalar(u8::try_from(base).unwrap_or(u8::MAX)),
            None => State::Normal,
        };
    }
    match scalar_value(s, i, out, false) {
        Some(_) => State::Scalar(u8::try_from(indent).unwrap_or(u8::MAX)),
        None => State::Normal,
    }
}

fn toml(state: State, s: &str, out: &mut Out) -> State {
    let b = s.as_bytes();
    let mut i = 0;
    if let State::Str(d) = state {
        let mut j = 0;
        while j < b.len() {
            if b[j] == b'\\' && !d.raw {
                j += 2;
            } else if b[j..].starts_with(&[d.quote; 3]) {
                out.push(0, j + 3, Kind::String);
                i = j + 3;
                break;
            } else {
                j += 1;
            }
        }
        if i == 0 {
            out.push(0, s.len(), Kind::String);
            return state;
        }
    }
    let t = s.trim_start();
    let lead = s.len() - t.len();
    if i == 0 && t.starts_with('[') && !t.contains('=') {
        let e = t.find('#').map_or(s.len(), |n| lead + n);
        out.push(lead, s[..e].trim_end().len(), Kind::Heading);
        if e < s.len() {
            out.push(e, s.len(), Kind::Comment);
        }
        return State::Normal;
    }
    // Key before the first `=` outside quotes.
    if i == 0 {
        let mut q = None;
        let mut eq = None;
        for (n, ch) in s.char_indices() {
            match (q, ch) {
                (None, '"' | '\'') => q = Some(ch),
                (Some(x), c) if c == x => q = None,
                (None, '=') => {
                    eq = Some(n);
                    break;
                }
                (None, '#') => break,
                _ => {}
            }
        }
        if let Some(n) = eq {
            if !s[..n].trim().is_empty() && !s[..n].trim_start().starts_with('[') {
                let key = s[..n].trim_end();
                out.push(lead, key.len(), Kind::Property);
                out.push(n, n + 1, Kind::Operator);
                i = n + 1;
            }
        }
    }
    while i < b.len() {
        let c = b[i];
        let rest = &s[i..];
        if c.is_ascii_whitespace() {
            i += 1;
        } else if c == b'#' || (c == b';' && i == lead) {
            out.push(i, s.len(), Kind::Comment);
            return State::Normal;
        } else if rest.starts_with("\"\"\"") || rest.starts_with("'''") {
            let q = c;
            let d = StrDelim {
                quote: q,
                count: 3,
                hashes: 0,
                raw: q == b'\'',
            };
            match s[i + 3..].find(&String::from(q as char).repeat(3)) {
                Some(n) => {
                    out.push(i, i + 6 + n, Kind::String);
                    i += 6 + n;
                }
                None => {
                    out.push(i, s.len(), Kind::String);
                    return State::Str(d);
                }
            }
        } else if c == b'"' || c == b'\'' {
            let e = string_end(s, i, c, c == b'\'').unwrap_or(s.len());
            let key = s[e..].trim_start().starts_with('=');
            out.push(i, e, if key { Kind::Property } else { Kind::String });
            i = e;
        } else if c.is_ascii_digit()
            || ((c == b'+' || c == b'-') && b.get(i + 1).is_some_and(u8::is_ascii_digit))
        {
            let e = i
                + 1
                + s[i + 1..]
                    .find(|ch: char| !(ch.is_ascii_alphanumeric() || "_.:+-".contains(ch)))
                    .unwrap_or(s.len() - i - 1);
            out.push(i, e, Kind::Number);
            i = e;
        } else if c.is_ascii_alphabetic() || c == b'_' {
            let e = s[i..]
                .find(|ch: char| !(ch.is_alphanumeric() || ch == '_' || ch == '-' || ch == '.'))
                .map_or(s.len(), |n| i + n);
            let w = &s[i..e];
            let kind = if matches!(w, "true" | "false" | "inf" | "nan") {
                Kind::Constant
            } else if s[e..].trim_start().starts_with('=') {
                Kind::Property
            } else {
                Kind::Plain
            };
            out.push(i, e, kind);
            i = e;
        } else {
            let kind = if b"[]{},".contains(&c) {
                Kind::Punctuation
            } else {
                Kind::Plain
            };
            let step = char_len(s, i);
            out.push(i, i + step, kind);
            i += step;
        }
    }
    State::Normal
}

fn css(state: State, s: &str, out: &mut Out) -> State {
    let b = s.as_bytes();
    let mut i = 0;
    if matches!(state, State::Block(_)) {
        match block_end(s, 0, out, 0) {
            Some(e) => i = e,
            None => return state,
        }
    }
    // A declaration line has a `:` before any `{`; anything else is a selector.
    let (mut in_decl, mut selector) = (false, true);
    {
        let t = s[i..].trim_start();
        let colon = t.find(':');
        let brace = t.find('{');
        if t.starts_with("--") || t.starts_with('}') {
            selector = false;
            in_decl = true;
        } else if let Some(c) = colon {
            if brace.is_none_or(|bz| c < bz)
                && (t.contains(';') || t.ends_with('}') || !t.ends_with(','))
                && !t.ends_with('{')
                && !t.starts_with('@')
                && !t.starts_with('&')
                && !t.starts_with('.')
                && !t.starts_with('#')
            {
                selector = false;
                in_decl = true;
            }
        }
    }
    let mut value = false;
    while i < b.len() {
        let c = b[i];
        let rest = &s[i..];
        if c.is_ascii_whitespace() {
            i += 1;
        } else if rest.starts_with("/*") {
            match block_end(s, i + 2, out, i) {
                Some(e) => i = e,
                None => return State::Block(1),
            }
        } else if rest.starts_with("//") {
            out.push(i, s.len(), Kind::Comment);
            return State::Normal;
        } else if c == b'{' {
            out.push(i, i + 1, Kind::Punctuation);
            selector = false;
            in_decl = true;
            value = false;
            i += 1;
        } else if c == b'}' || c == b';' {
            out.push(i, i + 1, Kind::Punctuation);
            value = false;
            i += 1;
        } else if c == b'"' || c == b'\'' {
            let e = string_end(s, i, c, false).unwrap_or(s.len());
            out.push(i, e, Kind::String);
            i = e;
        } else if c == b'@' {
            let e = ident_end(s, i + 1).max(i + 1);
            out.push(i, e, Kind::Keyword);
            i = e;
        } else if selector {
            if c == b'.' || c == b'#' {
                let e = s[i + 1..]
                    .find(|ch: char| !(ch.is_alphanumeric() || ch == '-' || ch == '_'))
                    .map_or(s.len(), |n| i + 1 + n);
                out.push(
                    i,
                    e,
                    if c == b'.' {
                        Kind::Type
                    } else {
                        Kind::Constant
                    },
                );
                i = e;
            } else if c == b':' {
                let e = s[i..]
                    .find(|ch: char| !(ch.is_alphanumeric() || ch == '-' || ch == ':'))
                    .map_or(s.len(), |n| i + n)
                    .max(i + 1);
                out.push(i, e, Kind::Attribute);
                i = e;
            } else if c.is_ascii_alphabetic() || c == b'*' {
                let e = s[i + 1..]
                    .find(|ch: char| !(ch.is_alphanumeric() || ch == '-' || ch == '_'))
                    .map_or(s.len(), |n| i + 1 + n);
                out.push(i, e, Kind::Tag);
                i = e;
            } else {
                let step = char_len(s, i);
                out.push(
                    i,
                    i + step,
                    if b"[]()>+~,".contains(&c) {
                        Kind::Punctuation
                    } else {
                        Kind::Plain
                    },
                );
                i += step;
            }
        } else if in_decl && !value {
            if c.is_ascii_alphabetic() || c == b'-' || c == b'_' {
                let e = s[i..]
                    .find(|ch: char| !(ch.is_alphanumeric() || ch == '-' || ch == '_'))
                    .map_or(s.len(), |n| i + n);
                let custom = s[i..e].starts_with("--");
                if s[e..].trim_start().starts_with(':') {
                    out.push(
                        i,
                        e,
                        if custom {
                            Kind::Variable
                        } else {
                            Kind::Property
                        },
                    );
                    i = e;
                    continue;
                }
                out.push(i, e, Kind::Plain);
                i = e;
            } else if c == b':' {
                out.push(i, i + 1, Kind::Punctuation);
                value = true;
                i += 1;
            } else {
                let step = char_len(s, i);
                out.push(i, i + step, Kind::Plain);
                i += step;
            }
        } else if c == b'#' {
            let e = s[i + 1..]
                .find(|ch: char| !ch.is_ascii_hexdigit())
                .map_or(s.len(), |n| i + 1 + n);
            out.push(i, e, Kind::Number);
            i = e;
        } else if c.is_ascii_digit()
            || (c == b'.' && b.get(i + 1).is_some_and(u8::is_ascii_digit))
            || (c == b'-'
                && b.get(i + 1)
                    .is_some_and(|x| x.is_ascii_digit() || *x == b'.'))
        {
            let mut e = i + 1;
            while e < b.len() && (b[e].is_ascii_digit() || b[e] == b'.') {
                e += 1;
            }
            while e < b.len() && (b[e].is_ascii_alphabetic() || b[e] == b'%') {
                e += 1;
            }
            out.push(i, e, Kind::Number);
            i = e;
        } else if c == b'!' {
            let e = ident_end(s, i + 1);
            out.push(i, e, Kind::Keyword);
            i = e;
        } else if c.is_ascii_alphabetic() || c == b'-' || c == b'_' {
            let e = s[i..]
                .find(|ch: char| !(ch.is_alphanumeric() || ch == '-' || ch == '_'))
                .map_or(s.len(), |n| i + n);
            let w = &s[i..e];
            let kind = if w.starts_with("--") {
                Kind::Variable
            } else if s[e..].starts_with('(') {
                Kind::Function
            } else {
                Kind::Plain
            };
            out.push(i, e, kind);
            i = e;
        } else {
            let step = char_len(s, i);
            out.push(
                i,
                i + step,
                if b"(),/:".contains(&c) {
                    Kind::Punctuation
                } else {
                    Kind::Operator
                },
            );
            i += step;
        }
    }
    State::Normal
}
