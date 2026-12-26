//! The few HTML tags people and models write inside Markdown. They only shape text: nothing is
//! loaded or run, and a tag that is not one of these stays as typed.

/// What a tag does to the text in or after it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Tag {
    Bold,
    Italic,
    Strike,
    Code,
    Raised,
    Lowered,
    Link,
    Picture,
    /// Starts a new line.
    Break,
    /// A line of its own, set apart by its weight.
    Title,
    /// Something that stands on lines of its own.
    Line,
    /// An entry of a list.
    Item,
    /// A cell of a table.
    Cell,
    /// Leaves its text as it is.
    Plain,
}

/// A tag at the start of a text.
pub(super) struct Found<'a> {
    pub(super) kind: Tag,
    pub(super) name: &'a str,
    pub(super) attrs: &'a str,
    pub(super) closing: bool,
    /// Bytes from `<` to `>`.
    pub(super) len: usize,
}

fn kind(name: &str) -> Option<Tag> {
    Some(match name.to_ascii_lowercase().as_str() {
        "b" | "strong" => Tag::Bold,
        "i" | "em" | "cite" => Tag::Italic,
        "s" | "del" | "strike" => Tag::Strike,
        "code" | "kbd" | "samp" | "tt" => Tag::Code,
        "sup" => Tag::Raised,
        "sub" => Tag::Lowered,
        "a" => Tag::Link,
        "img" => Tag::Picture,
        "br" => Tag::Break,
        "summary" | "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => Tag::Title,
        "p" | "div" | "details" | "center" | "ul" | "ol" | "dl" | "dt" | "dd" | "table"
        | "thead" | "tbody" | "tfoot" | "tr" => Tag::Line,
        "li" => Tag::Item,
        "td" | "th" => Tag::Cell,
        "u" | "ins" | "mark" | "small" | "span" | "abbr" | "font" | "picture" | "source" => {
            Tag::Plain
        }
        _ => return None,
    })
}

/// The tag that starts `s`, when it is one of those read here.
pub(super) fn tag(s: &str) -> Option<Found<'_>> {
    let body = s.strip_prefix('<')?;
    let (body, closing) = match body.strip_prefix('/') {
        Some(body) => (body, true),
        None => (body, false),
    };
    let end = body
        .bytes()
        .take(11)
        .position(|b| !b.is_ascii_alphanumeric())?;
    let name = &body[..end];
    let kind = kind(name)?;
    let rest = &body[end..];
    if !rest.starts_with(['>', '/', ' ', '\n', '\t']) {
        return None;
    }
    let mut quote = None;
    let close = rest.bytes().take(4096).position(|b| match quote {
        Some(q) => {
            if b == q {
                quote = None;
            }
            false
        }
        None => {
            if matches!(b, b'"' | b'\'') {
                quote = Some(b);
            }
            b == b'>'
        }
    })?;
    let attrs = rest[..close].trim_end_matches('/').trim();
    // `a < b > c` and `<b and c>` are not tags: what follows a name is written `key="value"`.
    if !attrs.is_empty() && !attrs.contains('=') && !matches!(attrs, "open" | "hidden") {
        return None;
    }
    Some(Found {
        kind,
        name,
        attrs,
        closing,
        len: s.len() - rest.len() + close + 1,
    })
}

/// Where the text of the tag `name` ends in `s`, and where what follows begins.
pub(super) fn end_of(s: &str, name: &str) -> Option<(usize, usize)> {
    let mut from = 0;
    while let Some(at) = s[from..].find("</") {
        let start = from + at;
        let after = &s[start + 2..];
        if after
            .get(..name.len())
            .is_some_and(|n| n.eq_ignore_ascii_case(name))
        {
            let rest = after[name.len()..].trim_start();
            if let Some(rest) = rest.strip_prefix('>') {
                return Some((start, s.len() - rest.len()));
            }
        }
        from = start + 2;
    }
    None
}

/// Digits and signs raised or lowered as far as Unicode has them, otherwise the plain text.
pub(super) fn shifted(s: &str, raised: bool) -> String {
    let text = decoded(s.trim());
    let (from, to) = if raised {
        ("0123456789+-=()ni", "⁰¹²³⁴⁵⁶⁷⁸⁹⁺⁻⁼⁽⁾ⁿⁱ")
    } else {
        ("0123456789+-=()aeox", "₀₁₂₃₄₅₆₇₈₉₊₋₌₍₎ₐₑₒₓ")
    };
    let one = |c: char| from.chars().zip(to.chars()).find(|(f, _)| *f == c);
    text.chars()
        .map(|c| one(c).map(|(_, t)| t))
        .collect::<Option<String>>()
        .unwrap_or(text)
}

/// The character of an entity such as `amp;` and its length, after the ampersand.
pub(crate) fn entity(s: &str) -> Option<(char, usize)> {
    let end = s.bytes().take(12).position(|b| b == b';')?;
    let name = &s[..end];
    let value = match name {
        "amp" => '&',
        "lt" => '<',
        "gt" => '>',
        "nbsp" | "ensp" | "emsp" | "thinsp" => ' ',
        "quot" => '"',
        "apos" => '\'',
        "ndash" => '–',
        "mdash" => '—',
        "hellip" => '…',
        "lsquo" => '‘',
        "rsquo" => '’',
        "ldquo" => '“',
        "rdquo" => '”',
        "laquo" => '«',
        "raquo" => '»',
        "middot" => '·',
        "bull" => '•',
        "copy" => '©',
        "reg" => '®',
        "trade" => '™',
        "times" => '×',
        "deg" => '°',
        "euro" => '€',
        "plusmn" => '±',
        "ne" => '≠',
        "le" => '≤',
        "ge" => '≥',
        "larr" => '←',
        "uarr" => '↑',
        "rarr" => '→',
        "darr" => '↓',
        _ => {
            let digits = name.strip_prefix('#')?;
            let code = match digits.strip_prefix(['x', 'X']) {
                Some(hex) => u32::from_str_radix(hex, 16).ok()?,
                None => digits.parse().ok()?,
            };
            char::from_u32(code)?
        }
    };
    Some((value, end + 1))
}

/// `text` with its entities replaced.
pub(crate) fn decoded(mut text: &str) -> String {
    let mut out = String::new();
    while let Some((prefix, rest)) = text.split_once('&') {
        out.push_str(prefix);
        match entity(rest) {
            Some((c, len)) => {
                out.push(c);
                text = &rest[len..];
            }
            None => {
                out.push('&');
                text = rest;
            }
        }
    }
    out.push_str(text);
    out
}

/// The value of the attribute `wanted`.
pub(crate) fn attr(mut text: &str, wanted: &str) -> Option<String> {
    while !text.trim().is_empty() {
        text = text.trim_start();
        let end = text
            .find(|c: char| c == '=' || c.is_whitespace())
            .unwrap_or(text.len());
        let key = &text[..end];
        text = text[end..].trim_start();
        let Some(value) = text.strip_prefix('=') else {
            continue;
        };
        text = value.trim_start();
        let (value, rest) = if let Some(q @ ('\'' | '"')) = text.chars().next() {
            text[1..].split_once(q)?
        } else {
            text.split_once(char::is_whitespace).unwrap_or((text, ""))
        };
        if key.eq_ignore_ascii_case(wanted) {
            return Some(decoded(value));
        }
        text = rest;
    }
    None
}

/// `line` without its comments. `open` says whether one began before it and goes on after it.
/// One that starts in the middle of a line has to end there, or it stays as typed.
pub(super) fn without_comments(line: &str, open: &mut bool) -> String {
    let mut out = String::with_capacity(line.len());
    let mut rest = line;
    if *open {
        let Some((_, after)) = rest.split_once("-->") else {
            return out;
        };
        *open = false;
        rest = after;
    }
    while let Some(at) = rest.find(['`', '<']) {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        if rest.starts_with('`') {
            // What stands between backticks is shown as typed.
            let n = rest.bytes().take_while(|&b| b == b'`').count();
            let (marker, tail) = rest.split_at(n);
            let end = tail.find(marker).map_or(n, |i| i + 2 * n);
            out.push_str(&rest[..end]);
            rest = &rest[end..];
        } else if let Some(body) = rest.strip_prefix("<!--") {
            if let Some((_, after)) = body.split_once("-->") {
                rest = after;
            } else if out.trim().is_empty() {
                *open = true;
                return out;
            } else {
                break;
            }
        } else {
            out.push('<');
            rest = &rest[1..];
        }
    }
    out.push_str(rest);
    out
}
