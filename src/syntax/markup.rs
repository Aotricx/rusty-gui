//! Lexers for Markdown, HTML/XML and unified diffs.

use super::{Kind, Lang, Out, State, char_len, string_end, tokenize_line};

pub(super) fn lex(lang: Lang, state: State, s: &str, out: &mut Out) -> State {
    match lang {
        Lang::Diff => diff(s, out),
        Lang::Markdown => markdown(state, s, out),
        _ => html(state, s, out),
    }
}

/// Lexes `s[a..b]` as `lang` and appends its tokens at the right offset.
fn embed(out: &mut Out, lang: Lang, s: &str, a: usize, b: usize) {
    if a >= b {
        return;
    }
    for t in tokenize_line(lang, State::Normal, &s[a..b]).0 {
        out.push(a + t.range.start, a + t.range.end, t.kind);
    }
}

fn diff(s: &str, out: &mut Out) -> State {
    let kind = if s.starts_with("+++") || s.starts_with("---") || s.starts_with("index ") {
        Kind::Keyword
    } else if s.starts_with("@@") || s.starts_with("diff ") {
        Kind::Heading
    } else if s.starts_with('+') {
        Kind::DiffAdd
    } else if s.starts_with('-') {
        Kind::DiffRemove
    } else {
        Kind::Plain
    };
    out.push(0, s.len(), kind);
    State::Normal
}

fn fence_of(s: &str) -> Option<(u8, usize, &str)> {
    let t = s.trim_start();
    if s.len() - t.len() > 3 {
        return None;
    }
    let ch = *t.as_bytes().first()?;
    if ch != b'`' && ch != b'~' {
        return None;
    }
    let n = t.bytes().take_while(|&c| c == ch).count();
    (n >= 3).then_some((ch, n, t[n..].trim()))
}

fn markdown(state: State, s: &str, out: &mut Out) -> State {
    if let State::Fence { lang, ch, len } = state {
        if let Some((c, n, rest)) = fence_of(s) {
            if c == ch && n >= usize::from(len) && rest.is_empty() {
                out.push(0, s.len(), Kind::Punctuation);
                return State::Normal;
            }
        }
        embed(out, lang, s, 0, s.len());
        return state;
    }
    if let Some((ch, n, info)) = fence_of(s) {
        // `info` is trimmed at both ends, so locate its start, not the line's tail.
        let t = s.trim_start();
        let at = s.len() - t[n..].trim_start().len();
        out.push(0, at, Kind::Punctuation);
        out.push(at, at + info.len(), Kind::Emphasis);
        return State::Fence {
            lang: Lang::from_tag(info),
            ch,
            len: u8::try_from(n).unwrap_or(u8::MAX),
        };
    }
    let t = s.trim_start();
    let lead = s.len() - t.len();
    let hashes = t.bytes().take_while(|&c| c == b'#').count();
    if (1..=6).contains(&hashes) && (t.len() == hashes || t[hashes..].starts_with(' ')) {
        out.push(0, s.len(), Kind::Heading);
        return State::Normal;
    }
    if t.len() >= 3
        && t.bytes().all(|c| matches!(c, b'-' | b'*' | b'_' | b' '))
        && t.bytes().filter(|&c| c != b' ').count() >= 3
    {
        out.push(0, s.len(), Kind::Punctuation);
        return State::Normal;
    }
    let mut i = lead;
    loop {
        let r = &s[i..];
        let marker = if r.starts_with("> ")
            || r == ">"
            || r.starts_with("- ")
            || r.starts_with("* ")
            || r.starts_with("+ ")
        {
            1
        } else {
            let d = r.bytes().take_while(u8::is_ascii_digit).count();
            if d > 0 && d < 10 && (r[d..].starts_with(". ") || r[d..].starts_with(") ")) {
                d + 1
            } else {
                0
            }
        };
        if marker == 0 {
            break;
        }
        out.push(i, i + marker, Kind::Punctuation);
        i += marker;
        i += s[i..].len() - s[i..].trim_start().len();
    }
    inline(s, i, out);
    State::Normal
}

fn inline(s: &str, mut i: usize, out: &mut Out) {
    let b = s.as_bytes();
    // A closer missing after one opener is missing after every later one, so
    // each kind is searched for in vain only once per line.
    let mut unclosed: Vec<(u8, usize)> = Vec::new();
    let mut no_link = false;
    while i < b.len() {
        let c = b[i];
        let rest = &s[i..];
        match c {
            b'`' => {
                let n = rest.bytes().take_while(|&x| x == b'`').count();
                if !unclosed.contains(&(c, n)) {
                    if let Some(e) = rest[n..].find(&rest[..n]) {
                        out.push(i, i + n + e + n, Kind::String);
                        i += n + e + n;
                        continue;
                    }
                    unclosed.push((c, n));
                }
                out.push(i, i + n, Kind::Plain);
                i += n;
            }
            b'*' | b'_' => {
                let n = rest.bytes().take_while(|&x| x == c).count().min(3);
                let delim = String::from(c as char).repeat(n);
                let word_inside = i > 0 && b[i - 1].is_ascii_alphanumeric() && c == b'_';
                if !word_inside && !unclosed.contains(&(c, n)) {
                    match rest[n..].find(&delim) {
                        Some(e) if e > 0 && !rest[n..n + e].starts_with(' ') => {
                            out.push(i, i + n + e + n, Kind::Emphasis);
                            i += n + e + n;
                            continue;
                        }
                        Some(_) => {}
                        None => unclosed.push((c, n)),
                    }
                }
                out.push(i, i + n, Kind::Plain);
                i += n;
            }
            b'!' | b'[' => {
                let start = i;
                let open = if c == b'!' && b.get(i + 1) == Some(&b'[') {
                    i + 1
                } else if c == b'[' {
                    i
                } else {
                    usize::MAX
                };
                if open != usize::MAX && !no_link {
                    let link = s[open..].find("](").and_then(|n| {
                        let close = open + n;
                        let end = close + 2 + s[close + 2..].find(')')? + 1;
                        Some((close, end))
                    });
                    if let Some((close, end)) = link {
                        out.push(start, open + 1, Kind::Punctuation);
                        out.push(open + 1, close, Kind::Link);
                        out.push(close, close + 2, Kind::Punctuation);
                        out.push(close + 2, end - 1, Kind::String);
                        out.push(end - 1, end, Kind::Punctuation);
                        i = end;
                        continue;
                    }
                    no_link = true;
                }
                out.push(i, i + 1, Kind::Plain);
                i += 1;
            }
            b'<' if rest.starts_with("<http") || rest.starts_with("<mailto:") => {
                let e = rest.find('>').map_or(s.len(), |n| i + n + 1);
                out.push(i, e, Kind::Link);
                i = e;
            }
            b'|' => {
                out.push(i, i + 1, Kind::Punctuation);
                i += 1;
            }
            _ => {
                let step = char_len(s, i);
                out.push(i, i + step, Kind::Plain);
                i += step;
            }
        }
    }
}

/// Lexes the inside of a tag from `i` to its `>`. Returns the index after `>`,
/// or `None` when the line ends first.
fn tag_body(s: &str, mut i: usize, out: &mut Out) -> Option<usize> {
    let b = s.as_bytes();
    while i < b.len() {
        let c = b[i];
        if c.is_ascii_whitespace() {
            i += 1;
        } else if c == b'>' {
            out.push(i, i + 1, Kind::Punctuation);
            return Some(i + 1);
        } else if s[i..].starts_with("/>") || s[i..].starts_with("?>") {
            out.push(i, i + 2, Kind::Punctuation);
            return Some(i + 2);
        } else if c == b'=' {
            out.push(i, i + 1, Kind::Operator);
            i += 1;
        } else if c == b'"' || c == b'\'' {
            let e = string_end(s, i, c, true).unwrap_or(s.len());
            out.push(i, e, Kind::String);
            i = e;
        } else {
            let e = s[i..]
                .find(|ch: char| ch.is_whitespace() || "=<>/\"'".contains(ch))
                .map_or(s.len(), |n| i + n)
                .max(i + char_len(s, i));
            out.push(i, e, Kind::Attribute);
            i = e;
        }
    }
    None
}

fn html(state: State, s: &str, out: &mut Out) -> State {
    let mut i = 0;
    match state {
        State::HtmlComment => match s.find("-->") {
            Some(n) => {
                out.push(0, n + 3, Kind::Comment);
                i = n + 3;
            }
            None => {
                out.push(0, s.len(), Kind::Comment);
                return state;
            }
        },
        State::HtmlTag => match tag_body(s, 0, out) {
            Some(e) => i = e,
            None => return state,
        },
        State::Script | State::Style => {
            let close = if state == State::Script {
                "</script"
            } else {
                "</style"
            };
            let lang = if state == State::Script {
                Lang::JavaScript
            } else {
                Lang::Css
            };
            match s.to_ascii_lowercase().find(close) {
                Some(n) => {
                    embed(out, lang, s, 0, n);
                    i = n;
                }
                None => {
                    embed(out, lang, s, 0, s.len());
                    return state;
                }
            }
        }
        _ => {}
    }
    while i < s.len() {
        let rest = &s[i..];
        if let Some(after) = rest.strip_prefix("<!--") {
            match after.find("-->") {
                Some(n) => {
                    out.push(i, i + 7 + n, Kind::Comment);
                    i += 7 + n;
                }
                None => {
                    out.push(i, s.len(), Kind::Comment);
                    return State::HtmlComment;
                }
            }
        } else if rest.starts_with("<!") || rest.starts_with("<?") {
            let e = rest.find('>').map_or(s.len(), |n| i + n + 1);
            out.push(i, e, Kind::Macro);
            i = e;
        } else if rest.starts_with('<')
            && rest[1..].starts_with(|c: char| c.is_ascii_alphabetic() || c == '/')
        {
            let open = if rest.starts_with("</") { 2 } else { 1 };
            let name_end = rest[open..]
                .find(|c: char| c.is_whitespace() || c == '>' || c == '/')
                .map_or(s.len(), |n| i + open + n);
            out.push(i, i + open, Kind::Punctuation);
            out.push(i + open, name_end, Kind::Tag);
            let name = s[i + open..name_end].to_ascii_lowercase();
            match tag_body(s, name_end, out) {
                Some(e) => {
                    let self_closed = s[..e].ends_with("/>");
                    i = e;
                    if open == 1 && !self_closed {
                        if name == "script" {
                            embed(out, Lang::JavaScript, s, i, s.len());
                            return State::Script;
                        }
                        if name == "style" {
                            embed(out, Lang::Css, s, i, s.len());
                            return State::Style;
                        }
                    }
                }
                None => return State::HtmlTag,
            }
        } else if let Some(after) = rest.strip_prefix('&') {
            let e = after
                .find(|c: char| !(c.is_ascii_alphanumeric() || c == '#'))
                .map(|n| i + 1 + n);
            match e {
                Some(e) if s[e..].starts_with(';') => {
                    out.push(i, e + 1, Kind::Variable);
                    i = e + 1;
                }
                _ => {
                    out.push(i, i + 1, Kind::Plain);
                    i += 1;
                }
            }
        } else {
            let step = char_len(s, i);
            out.push(i, i + step, Kind::Plain);
            i += step;
        }
    }
    State::Normal
}
