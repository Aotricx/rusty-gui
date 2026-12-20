//! Line-oriented Markdown parser. HTML is treated as literal text.

/// Blocks in source order.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Document {
    /// Top-level elements.
    pub blocks: Vec<Block>,
}

/// Horizontal alignment within a table column.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Alignment {
    /// Leading or unspecified.
    Left,
    /// Centered.
    Center,
    /// Trailing.
    Right,
}

/// One list entry.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ListItem {
    /// Task state, absent for ordinary entries.
    pub checked: Option<bool>,
    /// Item text without marker.
    pub content: Vec<Inline>,
}

/// A block in the supported CommonMark/GFM subset.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Block {
    /// ATX heading.
    Heading {
        /// Heading depth from one to six.
        level: u8,
        /// Styled title.
        content: Vec<Inline>,
    },
    /// A run of soft-wrapped text.
    Paragraph(Vec<Inline>),
    /// Consecutive quoted lines.
    Quote(Vec<Inline>),
    /// Thematic break.
    Rule,
    /// Ordered or bulleted list, possibly containing tasks.
    List {
        /// Initial number, absent for bullets.
        start: Option<usize>,
        /// Items in source order.
        items: Vec<ListItem>,
    },
    /// Pipe table with a required delimiter row.
    Table {
        /// Column titles.
        headers: Vec<Vec<Inline>>,
        /// One alignment per title.
        alignments: Vec<Alignment>,
        /// Body rows, with missing trailing cells implicit.
        rows: Vec<Vec<Vec<Inline>>>,
    },
    /// Fenced source, excluding the newline before the closing fence.
    Code {
        /// First word of the info string.
        tag: String,
        /// Source with LF line separators.
        code: String,
    },
}

/// Inline formatting, with bounded nesting for parsed input.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Inline {
    /// Literal or escaped text.
    Text(String),
    /// Strong emphasis.
    Bold(Vec<Inline>),
    /// Emphasis.
    Italic(Vec<Inline>),
    /// GFM deletion.
    Strike(Vec<Inline>),
    /// Literal code.
    Code(String),
    /// A link. Activation is always left to the host.
    Link {
        /// Styled label.
        label: Vec<Inline>,
        /// Unmodified destination.
        url: String,
    },
}

pub(crate) fn safe_url(url: &str) -> bool {
    if url.is_empty()
        || url.starts_with("//")
        || url.contains('\\')
        || url.chars().any(|c| c.is_control() || c.is_whitespace())
    {
        return false;
    }
    match url
        .split(['/', '?', '#'])
        .next()
        .and_then(|part| part.split_once(':'))
    {
        None => true,
        Some((scheme, _)) => matches!(
            scheme.to_ascii_lowercase().as_str(),
            "http" | "https" | "mailto"
        ),
    }
}

// Scan balanced destination parentheses. Charge failed lookaheads to a finite
// budget so a run of malformed openers cannot repeatedly scan the whole input.
fn destination<'a>(s: &'a str, budget: &mut usize) -> Option<(&'a str, &'a str)> {
    let mut depth = 0;
    for (i, ch) in s.char_indices() {
        *budget = budget.checked_sub(1)?;
        match ch {
            '(' => depth += 1,
            ')' if depth == 0 => return Some((&s[..i], &s[i + 1..])),
            ')' => depth -= 1,
            _ => {}
        }
    }
    None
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

fn spans(mut s: &str) -> Vec<Inline> {
    let mut out = Vec::new();
    let mut stack: Vec<(&str, usize)> = Vec::new();
    let mut budget = s.len().saturating_mul(2);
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
                let mut end = None;
                for (i, b) in tail.bytes().enumerate() {
                    if budget == 0 {
                        break;
                    }
                    budget -= 1;
                    if b == b'`'
                        && (i == 0 || tail.as_bytes()[i - 1] != b'`')
                        && tail[i..].starts_with(marker)
                        && tail.as_bytes().get(i + n) != Some(&b'`')
                    {
                        end = Some(i);
                        break;
                    }
                }
                if let Some(i) = end {
                    out.push(Inline::Code(tail[..i].to_owned()));
                    s = &tail[i + n..];
                } else {
                    literal(&mut out, &stack, marker);
                    s = tail
                }
                continue;
            }
            ']' if rest.starts_with('(') => {
                if let Some(idx) = stack.iter().rposition(|(m, _)| *m == "[") {
                    let (_, at) = stack[idx];
                    stack.truncate(idx);
                    if let Some((url, tail)) = destination(&rest[1..], &mut budget) {
                        if safe_url(url)
                            && out.len() > at + 1
                            && !out[at + 1..]
                                .iter()
                                .any(|v| matches!(v, Inline::Link { .. }))
                        {
                            let label = out.split_off(at + 1);
                            out[at] = Inline::Link {
                                label,
                                url: url.to_owned(),
                            };
                            s = tail;
                            continue;
                        }
                    }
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

fn cells(line: &str) -> Vec<&str> {
    let s = line.trim();
    let mut start = usize::from(s.starts_with('|'));
    let mut cells = Vec::new();
    let mut escape = false;
    for (i, c) in s.char_indices().skip(start) {
        if c == '|' && !escape {
            cells.push(s[start..i].trim());
            start = i + 1
        }
        escape = c == '\\' && !escape;
    }
    if start < s.len() {
        cells.push(s[start..].trim())
    }
    cells
}

fn table(header: &str, delimiter: &str) -> Option<Vec<Alignment>> {
    if !header.contains('|') || !delimiter.contains('|') {
        return None;
    }
    let marks = cells(delimiter);
    if marks.is_empty() || marks.len() != cells(header).len() {
        return None;
    }
    marks
        .iter()
        .map(|m| {
            let left = m.starts_with(':');
            let right = m.ends_with(':');
            let bar = m.strip_prefix(':').unwrap_or(m);
            let bar = bar.strip_suffix(':').unwrap_or(bar);
            if bar.is_empty() || !bar.bytes().all(|c| c == b'-') {
                return None;
            }
            Some(match (left, right) {
                (true, true) => Alignment::Center,
                (_, true) => Alignment::Right,
                _ => Alignment::Left,
            })
        })
        .collect()
}

fn list(line: &str) -> Option<(Option<usize>, &str)> {
    let (start, body) = if let Some(body) = line.strip_prefix(['-', '*', '+']) {
        (None, body)
    } else {
        let (digits, body) = line.split_once('.')?;
        if digits.len() > 9 || !digits.bytes().all(|c| c.is_ascii_digit()) {
            return None;
        }
        (Some(digits.parse().ok()?), body)
    };
    Some((start, body.strip_prefix(char::is_whitespace)?.trim_start()))
}
fn rule(line: &str) -> bool {
    let mut marks = line.chars().filter(|c| !c.is_whitespace());
    let first = marks.next();
    matches!(first, Some('-' | '*' | '_'))
        && marks.next() == first
        && marks.next() == first
        && marks.all(|c| Some(c) == first)
}

fn flush(blocks: &mut Vec<Block>, p: &mut String) {
    if !p.is_empty() {
        blocks.push(Block::Paragraph(spans(p)));
        p.clear()
    }
}

/// Parses Markdown into an owned document. Soft line breaks become spaces.
/// Unclosed fences extend to EOF. Links accept HTTP(S), mailto, or relative
/// references and are never opened by this library.
#[must_use]
pub fn parse(source: &str) -> Document {
    let mut blocks = Vec::new();
    let mut p = String::new();
    let mut lines = source.lines().peekable();
    while let Some(raw) = lines.next() {
        let line = raw.trim();
        let level = line.bytes().take_while(|&c| c == b'#').count();
        let block = if line.is_empty() {
            flush(&mut blocks, &mut p);
            continue;
        } else if line.starts_with("```") || line.starts_with("~~~") {
            let n = line
                .bytes()
                .take_while(|&c| c == line.as_bytes()[0])
                .count();
            let tag = line[n..]
                .split_whitespace()
                .next()
                .unwrap_or_default()
                .to_owned();
            let mut code = Vec::new();
            for src in lines.by_ref() {
                let end = src.trim();
                if end.len() >= n && end.bytes().all(|b| b == line.as_bytes()[0]) {
                    break;
                }
                code.push(src);
            }
            Block::Code {
                tag,
                code: code.join("\n"),
            }
        } else if (1..=6).contains(&level)
            && (line.len() == level || line[level..].starts_with(char::is_whitespace))
        {
            let title = line[level..].trim_end_matches('#');
            let title = if title.ends_with(char::is_whitespace) {
                title
            } else {
                &line[level..]
            };
            Block::Heading {
                level: level as u8,
                content: spans(title.trim()),
            }
        } else if rule(line) {
            Block::Rule
        } else if let Some(first) = line.strip_prefix('>') {
            let mut q = first.trim().to_owned();
            while let Some(more) = lines.next_if(|l| l.trim_start().starts_with('>')) {
                q.push(' ');
                q.push_str(more.trim_start()[1..].trim())
            }
            Block::Quote(spans(&q))
        } else if let Some((start, first)) = list(line) {
            let mut bodies = vec![first];
            while let Some((num, body)) = lines.peek().and_then(|s| list(s.trim())) {
                if num.is_some() != start.is_some() || lines.peek().is_some_and(|l| rule(l)) {
                    break;
                }
                bodies.push(body);
                lines.next();
            }
            let items = bodies
                .into_iter()
                .map(|body| {
                    let (checked, text) = match body.get(..3) {
                        Some(token @ ("[ ]" | "[x]" | "[X]"))
                            if body.len() == 3 || body[3..].starts_with(char::is_whitespace) =>
                        {
                            (Some(token != "[ ]"), body[3..].trim_start())
                        }
                        _ => (None, body),
                    };
                    ListItem {
                        checked,
                        content: spans(text),
                    }
                })
                .collect();
            Block::List { start, items }
        } else if let Some(alignments) = lines.peek().and_then(|l| table(line, l)) {
            lines.next();
            // A pipe has to be escaped to stay inside a cell, even in a code span, so the
            // backslash belongs to the table syntax and is removed before inline parsing.
            let parse_row = |s: &str| {
                cells(s)
                    .into_iter()
                    .take(alignments.len())
                    .map(|cell| spans(&cell.replace("\\|", "|")))
                    .collect()
            };
            let headers = parse_row(line);
            let mut rows = Vec::new();
            while let Some(row) = lines.next_if(|s| {
                s.contains('|') && !s.trim().starts_with("```") && !s.trim().starts_with("~~~")
            }) {
                rows.push(parse_row(row));
            }
            Block::Table {
                headers,
                alignments,
                rows,
            }
        } else {
            if !p.is_empty() {
                p.push(' ')
            }
            p.push_str(line);
            continue;
        };
        flush(&mut blocks, &mut p);
        blocks.push(block);
    }
    flush(&mut blocks, &mut p);
    Document { blocks }
}
