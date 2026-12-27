//! Inline formatting: emphasis, code spans, links and bare web addresses.

use super::html::{self, Tag};
use super::parser::{Inline, Reading};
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

/// The start of `s`, far enough for any address or title a person writes.
fn near(s: &str) -> &str {
    let mut end = s.len().min(4096);
    while !s.is_char_boundary(end) {
        end -= 1;
    }
    &s[..end]
}

/// A destination that may stand between angle brackets and have a title after it.
fn titled<'a>(s: &'a str, budget: &mut usize) -> Option<(&'a str, &'a str)> {
    if let Some((url, tail)) = destination(s, budget) {
        let inside = url.strip_prefix('<').and_then(|u| u.strip_suffix('>'));
        return Some((inside.unwrap_or(url), tail));
    }
    let s = s.trim_start_matches([' ', '\n']);
    let (url, rest) = match s.strip_prefix('<') {
        Some(inside) => inside.split_at(near(inside).find(['>', '<', '\n'])?),
        None => s.split_at(near(s).find(char::is_whitespace)?),
    };
    *budget = budget.checked_sub(url.len())?;
    let rest = rest.strip_prefix('>').unwrap_or(rest);
    let after = rest.trim_start_matches([' ', '\n']);
    if let Some(tail) = after.strip_prefix(')') {
        return Some((url, tail));
    }
    let quote = after.chars().next().filter(|c| matches!(c, '"' | '\''))?;
    let title = &after[1..];
    let end = near(title).find(quote)?;
    *budget = budget.checked_sub(end)?;
    let tail = title[end + 1..].trim_start_matches([' ', '\n']);
    Some((url, tail.strip_prefix(')')?))
}

/// The name of a reference link at the start of `s`, up to its closing bracket.
fn reference(s: &str) -> Option<(&str, &str)> {
    let s = s.strip_prefix('[')?;
    let end = s
        .bytes()
        .take(1000)
        .position(|b| matches!(b, b'[' | b']'))?;
    s[end..].strip_prefix(']').map(|tail| (&s[..end], tail))
}

/// The words of `parts` without their looks.
fn words(parts: &[Inline], out: &mut String) {
    for part in parts {
        match part {
            Inline::Text(s) | Inline::Code(s) => out.push_str(s),
            Inline::Bold(v) | Inline::Italic(v) | Inline::Strike(v) => words(v, out),
            Inline::Link { label, .. } => words(label, out),
        }
    }
}

/// A picture, which is never fetched here: the link to it, named by its alternative text.
fn picture(alt: &str, url: &str) -> Inline {
    let label = if alt.trim().is_empty() {
        "Open picture"
    } else {
        alt.trim()
    };
    if is_safe_link(url) {
        Inline::Link {
            label: vec![Inline::Text(label.to_owned())],
            url: url.to_owned(),
        }
    } else {
        Inline::Text(label.to_owned())
    }
}

/// Reads `![text](address)` or `![text][name]` after the exclamation mark.
fn marked_picture<'a>(s: &'a str, how: &Reading, budget: &mut usize) -> Option<(Inline, &'a str)> {
    let (alt, tail) = reference(s)?;
    *budget = budget.checked_sub(alt.len())?;
    if let Some(to) = tail.strip_prefix('(') {
        let (url, tail) = titled(to, budget)?;
        return Some((picture(alt, url), tail));
    }
    let (name, tail) = reference(tail)?;
    let url = how.link(if name.is_empty() { alt } else { name })?;
    Some((picture(alt, url), tail))
}

/// Whether what follows stands at the start of a line.
fn at_line_start(out: &[Inline], stack: &[(&str, usize)]) -> bool {
    match out.last() {
        None => true,
        Some(_) if stack.last().is_some_and(|(_, i)| *i + 1 == out.len()) => true,
        Some(Inline::Text(last)) => last.ends_with('\n'),
        Some(_) => false,
    }
}

fn fresh_line(out: &mut Vec<Inline>, stack: &[(&str, usize)]) {
    if !at_line_start(out, stack) {
        literal(out, stack, "\n");
    }
}

/// Reads an HTML tag of the few that only shape text. Returns what is left of the source, or
/// nothing when the tag is to be read as typed.
fn tagged<'a>(
    s: &'a str,
    out: &mut Vec<Inline>,
    stack: &mut Vec<(&'a str, usize)>,
    how: &Reading,
    budget: &mut usize,
) -> Option<&'a str> {
    let tag = html::tag(s)?;
    let mut tail = &s[tag.len..];
    *budget = budget.checked_sub(tag.len)?;
    let mut until = |tail: &'a str| {
        let found = html::end_of(tail, tag.name);
        *budget = budget.checked_sub(found.map_or(tail.len(), |f| f.1))?;
        let found = found?;
        Some((&tail[..found.0], &tail[found.1..]))
    };
    let skip = |tail: &'a str| tail.trim_start_matches([' ', '\n']);
    let (marker, whole_line) = match tag.kind {
        Tag::Bold => ("<b>", false),
        Tag::Title => ("<h>", true),
        Tag::Italic => ("<i>", false),
        Tag::Strike => ("<s>", false),
        Tag::Break => {
            literal(out, stack, "\n");
            return Some(tail.strip_prefix(['\n', ' ']).unwrap_or(tail));
        }
        Tag::Line => {
            fresh_line(out, stack);
            return Some(skip(tail));
        }
        Tag::Item => {
            fresh_line(out, stack);
            if !tag.closing {
                literal(out, stack, "• ");
            }
            return Some(skip(tail));
        }
        Tag::Cell => {
            if !tag.closing && !at_line_start(out, stack) {
                literal(out, stack, " | ");
            }
            return Some(tail);
        }
        Tag::Plain => return Some(tail),
        Tag::Picture => {
            let url = html::attr(tag.attrs, "src").unwrap_or_default();
            let alt = html::attr(tag.attrs, "alt").unwrap_or_default();
            out.push(picture(&alt, &url));
            return Some(tail);
        }
        _ if tag.closing => return Some(tail),
        Tag::Code => {
            let (inside, rest) = until(tail)?;
            out.push(Inline::Code(
                html::decoded(inside.trim()).replace('\n', " "),
            ));
            return Some(rest);
        }
        Tag::Raised | Tag::Lowered => {
            let (inside, rest) = until(tail)?;
            let small = html::shifted(inside, matches!(tag.kind, Tag::Raised));
            literal(out, stack, &small);
            return Some(rest);
        }
        Tag::Link => {
            let (inside, rest) = until(tail)?;
            let label = unlink(spans(inside, how));
            let url = html::attr(tag.attrs, "href").unwrap_or_default();
            if !label.is_empty() && is_safe_link(&url) && !url.is_empty() {
                out.push(Inline::Link { label, url });
            } else {
                out.extend(label);
            }
            return Some(rest);
        }
    };
    if !tag.closing {
        if stack.len() >= 32 {
            return None;
        }
        if whole_line {
            fresh_line(out, stack);
            tail = skip(tail);
        }
        stack.push((marker, out.len()));
        out.push(Inline::Text(s[..tag.len].to_owned()));
        return Some(tail);
    }
    let idx = stack.iter().rposition(|(m, _)| *m == marker)?;
    let (_, at) = stack[idx];
    stack.truncate(idx);
    let inner = out.split_off(at + 1);
    out.pop();
    if !inner.is_empty() {
        out.push(match marker {
            "<i>" => Inline::Italic(inner),
            "<s>" => Inline::Strike(inner),
            _ => Inline::Bold(inner),
        });
    }
    if whole_line {
        fresh_line(out, stack);
        tail = skip(tail);
    }
    Some(tail)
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
            Inline::Link { label, .. } => {
                let mut text = String::new();
                words(&label, &mut text);
                Inline::Text(text)
            }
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
pub(super) fn spans<'a>(mut s: &'a str, how: &Reading) -> Vec<Inline> {
    #[cfg(test)]
    work::BYTES.with(|n| n.set(n.get() + s.len()));
    let mut out = Vec::new();
    let mut stack: Vec<(&'a str, usize)> = Vec::new();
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
                    out.push(Inline::Code(code.replace('\n', " ")));
                    s = &tail[i + n..];
                } else {
                    unpaired |= bit;
                    literal(&mut out, &stack, marker);
                    s = tail
                }
                continue;
            }
            '!' if how.github() && rest.starts_with('[') => {
                if let Some((picture, tail)) = marked_picture(rest, how, &mut budget) {
                    out.push(picture);
                    s = tail;
                    continue;
                }
            }
            '&' if how.github() => {
                if let Some((c, len)) = html::entity(rest) {
                    literal(&mut out, &stack, c.encode_utf8(&mut [0; 4]));
                    s = &rest[len..];
                    continue;
                }
            }
            '<' | 'h' | 'H' if ch == '<' || !word => {
                if ch == '<' && how.github() {
                    if let Some(tail) = tagged(s, &mut out, &mut stack, how, &mut budget) {
                        s = tail;
                        continue;
                    }
                }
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
                    let filled = out.len() > at + 1;
                    let link = rest
                        .strip_prefix('(')
                        .filter(|_| filled)
                        .and_then(|to| {
                            if how.github() {
                                titled(to, &mut budget)
                            } else {
                                destination(to, &mut budget)
                            }
                        })
                        .or_else(|| {
                            // A link whose address stands elsewhere in the text.
                            if !filled || !how.has_links() {
                                return None;
                            }
                            let (name, tail) = reference(rest).unwrap_or(("", rest));
                            let mut label = String::new();
                            if name.is_empty() {
                                words(&out[at + 1..], &mut label);
                            }
                            let name = if name.is_empty() { &label } else { name };
                            Some((how.link(name)?, tail))
                        })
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
    if how.github() {
        // What only ended a line of HTML leaves no empty line behind.
        while let Some(Inline::Text(last)) = out.last_mut() {
            last.truncate(last.trim_end().len());
            if !last.is_empty() {
                break;
            }
            out.pop();
        }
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
