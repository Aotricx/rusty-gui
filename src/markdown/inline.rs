//! Inline formatting: emphasis, code spans, links and bare web addresses.

use super::parser::Inline;
use crate::untrusted::{display_host, is_safe_link, reorders_text};

/// The destination after `](`, up to its balanced closing parenthesis. Charge failed lookaheads
/// to a finite budget so a run of malformed openers cannot repeatedly scan the whole input.
fn destination<'a>(s: &'a str, budget: &mut usize) -> Option<(&'a str, &'a str)> {
    let mut depth = 0;
    for (i, ch) in s.char_indices() {
        *budget = budget.checked_sub(1)?;
        match ch {
            '(' => depth += 1,
            ')' if depth == 0 => return Some((&s[..i], &s[i + 1..])),
            ')' => depth -= 1,
            _ if ch.is_whitespace() => return None,
            _ => {}
        }
    }
    None
}

/// Length of a leading `http://` or `https://`.
fn web_scheme(s: &str) -> Option<usize> {
    ["https://", "http://"]
        .iter()
        .find(|scheme| {
            s.get(..scheme.len())
                .is_some_and(|head| head.eq_ignore_ascii_case(scheme))
        })
        .map(|scheme| scheme.len())
}

/// Whether a host can start here: a name, or an IPv6 address in brackets.
fn host_starts(s: &str) -> bool {
    match s.strip_prefix('[') {
        Some(v6) => v6
            .bytes()
            .take(64)
            .find(|b| !(b.is_ascii_hexdigit() || matches!(b, b':' | b'.')))
            .is_some_and(|b| b == b']'),
        None => s.starts_with(char::is_alphanumeric),
    }
}

/// Characters no address in running text contains.
fn ends_address(c: char) -> bool {
    matches!(
        c,
        '<' | '>' | '`' | '\\' | '"' | '\u{2018}'..='\u{201F}' | '…'
            // Ideographic and full-width punctuation follows an address without a space.
            | '\u{3000}'..='\u{303F}' | '\u{FF01}'..='\u{FF0F}' | '\u{FF1A}'..='\u{FF20}'
    ) || c.is_whitespace()
        || c.is_control()
        || reorders_text(c)
}

/// The text at the start of `s` that reads as a web address, without the punctuation that
/// belongs to the sentence around it. `closer` is the emphasis marker still open there.
fn address<'a>(s: &'a str, closer: Option<&str>) -> Option<&'a str> {
    let scheme = web_scheme(s)?;
    if !host_starts(&s[scheme..]) {
        return None;
    }
    let mut end = s.len();
    let (mut open, mut close, mut square) = (0_usize, 0_usize, 0_usize);
    for (i, c) in s.char_indices().skip(scheme) {
        match c {
            _ if ends_address(c) || closer.is_some_and(|m| s[i..].starts_with(m)) => {
                end = i;
                break;
            }
            ']' if square == 0 => {
                end = i;
                break;
            }
            '[' => square += 1,
            ']' => square -= 1,
            '(' => open += 1,
            ')' => close += 1,
            _ => {}
        }
    }
    while let Some(last) = s[..end].chars().next_back() {
        match last {
            '?' | '!' | '.' | ',' | ':' | '*' | '_' | '~' | '\'' => {}
            // A closing parenthesis without its opener closes one from the sentence.
            ')' if close > open => close -= 1,
            ';' => {
                let body = &s[..end - 1];
                let name = body.trim_end_matches(|c: char| c.is_ascii_alphanumeric());
                if name.len() < body.len() && name.ends_with('&') {
                    end = name.len() - 1;
                    continue;
                }
            }
            _ => break,
        }
        end -= last.len_utf8();
    }
    Some(&s[..end])
}

/// A web address between angle brackets.
fn bracketed(s: &str) -> Option<&str> {
    let body = s.strip_prefix('<')?;
    web_scheme(body)?;
    let end = body.find(|c: char| c == '>' || c == '<' || c.is_whitespace())?;
    (body[end..].starts_with('>') && leads_somewhere(&body[..end])).then_some(&body[..end])
}

fn leads_somewhere(url: &str) -> bool {
    display_host(url).is_some_and(|host| host.contains(char::is_alphanumeric))
}

fn literal(out: &mut Vec<Inline>, stack: &[(&str, usize)], s: &str) {
    // Openers are placeholders, never merge literal text into them.
    if stack.last().is_some_and(|(_, i)| *i + 1 == out.len()) {
        out.push(Inline::Text(s.to_owned()));
        return;
    }
    if let Some(Inline::Text(last)) = out.last_mut() {
        last.push_str(s)
    } else if !s.is_empty() {
        out.push(Inline::Text(s.to_owned()))
    }
}

/// Turns bare addresses inside a link label back into text: a link cannot hold another.
fn unlink(parts: Vec<Inline>) -> Vec<Inline> {
    let mut out: Vec<Inline> = Vec::with_capacity(parts.len());
    for part in parts {
        let part = match part {
            Inline::Link { url, .. } => Inline::Text(url),
            Inline::Bold(v) => Inline::Bold(unlink(v)),
            Inline::Italic(v) => Inline::Italic(unlink(v)),
            Inline::Strike(v) => Inline::Strike(unlink(v)),
            other => other,
        };
        match (out.last_mut(), part) {
            (Some(Inline::Text(last)), Inline::Text(more)) => last.push_str(&more),
            (_, part) => out.push(part),
        }
    }
    out
}

/// Finds the end of a code span opened by `n` backticks at the start of `tail`.
fn code_end(tail: &str, n: usize, budget: &mut usize) -> Option<usize> {
    let bytes = tail.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        *budget = budget.checked_sub(1)?;
        if bytes[i] != b'`' {
            i += 1;
            continue;
        }
        let run = bytes[i..].iter().take_while(|&&b| b == b'`').count();
        if run == n {
            return Some(i);
        }
        *budget = budget.saturating_sub(run);
        i += run;
    }
    None
}

/// Styled runs of one paragraph, heading or cell.
pub(super) fn spans(mut s: &str) -> Vec<Inline> {
    #[cfg(test)]
    work::BYTES.with(|n| n.set(n.get() + s.len()));
    let mut out = Vec::new();
    let mut stack: Vec<(&str, usize)> = Vec::new();
    let mut budget = s.len().saturating_mul(8);
    // Lengths of backtick runs known to have no partner further on.
    let mut unpaired = 0_u64;
    let mut prev_word = false;
    while let Some(ch) = s.chars().next() {
        let rest = &s[ch.len_utf8()..];
        let word = prev_word;
        prev_word = ch.is_alphanumeric();
        match ch {
            '\\' if rest
                .as_bytes()
                .first()
                .is_some_and(u8::is_ascii_punctuation) =>
            {
                literal(&mut out, &stack, &rest[..1]);
                s = &rest[1..];
                continue;
            }
            '`' => {
                let n = s.bytes().take_while(|&b| b == b'`').count();
                let (marker, tail) = s.split_at(n);
                let bit = if n < 64 { 1_u64 << n } else { 0 };
                let end = if unpaired & bit == 0 {
                    code_end(tail, n, &mut budget)
                } else {
                    None
                };
                if let Some(i) = end {
                    let mut code = &tail[..i];
                    // One space on each side separates the content from the backticks.
                    if code.starts_with(' ') && code.ends_with(' ') && code.trim() != "" {
                        code = &code[1..code.len() - 1];
                    }
                    out.push(Inline::Code(code.to_owned()));
                    s = &tail[i + n..];
                } else {
                    unpaired |= bit;
                    literal(&mut out, &stack, marker);
                    s = tail
                }
                continue;
            }
            '<' | 'h' | 'H' if ch == '<' || !word => {
                let closer = stack
                    .last()
                    .map(|(m, _)| *m)
                    .filter(|m| matches!(*m, "*" | "**" | "~~"));
                let (url, used) = if let Some(url) = bracketed(s) {
                    (url, url.len() + 2)
                } else if let Some(url) = address(s, closer) {
                    (url, url.len())
                } else {
                    literal(&mut out, &stack, &s[..1]);
                    s = rest;
                    continue;
                };
                if leads_somewhere(url) {
                    out.push(Inline::Link {
                        label: vec![Inline::Text(url.to_owned())],
                        url: url.to_owned(),
                    });
                } else {
                    literal(&mut out, &stack, &s[..used]);
                }
                prev_word = s[..used].ends_with(char::is_alphanumeric);
                s = &s[used..];
                continue;
            }
            ']' => {
                if let Some(idx) = stack.iter().rposition(|(m, _)| *m == "[") {
                    let (_, at) = stack[idx];
                    let link = rest
                        .strip_prefix('(')
                        .filter(|_| out.len() > at + 1)
                        .and_then(|to| destination(to, &mut budget))
                        .filter(|(url, _)| is_safe_link(url));
                    if let Some((url, tail)) = link {
                        // Links do not nest, so no bracket before this one can open another.
                        stack.truncate(idx);
                        stack.retain(|(m, _)| *m != "[");
                        let label = unlink(out.split_off(at + 1));
                        out[at] = Inline::Link {
                            label,
                            url: url.to_owned(),
                        };
                        s = tail;
                        continue;
                    }
                    // An ordinary pair of brackets must not hold up the emphasis around it.
                    stack.remove(idx);
                }
            }
            '*' | '_' | '[' | '~' if ch != '~' || rest.starts_with('~') => {
                let top = stack.last().copied();
                let double = rest.starts_with(ch)
                    && ch != '['
                    && !(rest[1..].starts_with(ch)
                        && matches!(top,Some((m,_)) if m.len()==1 && m.starts_with(ch)));
                let (marker, tail) = s.split_at(if double { 2 } else { 1 });
                let next = tail.chars().next();
                if ch == '_' && word && next.is_some_and(char::is_alphanumeric) {
                    literal(&mut out, &stack, marker)
                } else if let Some((_, at)) =
                    top.filter(|(m, i)| *m == marker && ch != '[' && out.len() > i + 1)
                {
                    stack.pop();
                    let inner = out.split_off(at + 1);
                    out[at] = match marker {
                        "~~" => Inline::Strike(inner),
                        "**" | "__" => Inline::Bold(inner),
                        _ => Inline::Italic(inner),
                    };
                } else if stack.len() < 32 && next.is_some_and(|c| !c.is_whitespace()) {
                    stack.push((marker, out.len()));
                    out.push(Inline::Text(marker.to_owned()));
                } else {
                    literal(&mut out, &stack, marker)
                }
                s = tail;
                continue;
            }
            _ => {}
        }
        literal(&mut out, &stack, &s[..ch.len_utf8()]);
        s = rest;
    }
    out
}

/// Bytes read by [`spans`] on this thread, to prove that settled text is not read again.
#[cfg(test)]
pub(super) mod work {
    use std::cell::Cell;
    thread_local! {
        pub(in crate::markdown) static BYTES: Cell<usize> = const { Cell::new(0) };
    }
}
