//! Markdown reading and writing for [`Doc`], including the `[IMAGE:url]` attachment tag.
use super::doc::{Block, BlockKind, Doc, MAX_INDENT, Marks, Run};
use super::safe_url;

/// Deepest nesting of inline syntax; anything below stays literal text.
const MAX_DEPTH: u8 = 32;

/// How pictures are written.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ImageSyntax {
    /// `![alt](src)`.
    Markdown,
    /// `[IMAGE:src]`, the attachment tag task descriptions store.
    Tag,
}

enum Piece {
    Run(Run),
    Image { src: String, alt: String },
}

/// Reads Markdown (with `~~strike~~`, `<u>underline</u>`, task lists, fenced code,
/// `![alt](src)` and `[IMAGE:src]`) into a document. Never fails: anything unrecognized stays text.
pub fn parse(source: &str) -> Doc {
    let text = source.replace("\r\n", "\n");
    let lines: Vec<&str> = text.split('\n').collect();
    let mut blocks: Vec<Block> = Vec::new();
    let mut para: Vec<&str> = Vec::new();
    let mut i = 0;
    fn flush(para: &mut Vec<&str>, blocks: &mut Vec<Block>, kind: BlockKind, indent: u8) {
        if para.is_empty() {
            return;
        }
        let joined = para.join("\n");
        para.clear();
        push_inline(blocks, kind, indent, &joined);
    }
    while i < lines.len() {
        let line = lines[i];
        let trimmed = line.trim_start();
        let ticks = trimmed.bytes().take_while(|&b| b == b'`').count();
        // A line with a later backtick opens inline code, not a fenced block.
        if ticks >= 3 && !trimmed[ticks..].contains('`') {
            let (fence, rest) = trimmed.split_at(ticks);
            flush(&mut para, &mut blocks, BlockKind::Paragraph, 0);
            let lang = rest.split_whitespace().next().unwrap_or("").to_owned();
            let mut body = Vec::new();
            i += 1;
            while i < lines.len() && !lines[i].trim_start().starts_with(fence) {
                body.push(lines[i]);
                i += 1;
            }
            blocks.push(Block::plain(BlockKind::Code { lang }, &body.join("\n")));
            i += 1;
            continue;
        }
        if trimmed.is_empty() {
            flush(&mut para, &mut blocks, BlockKind::Paragraph, 0);
            i += 1;
            continue;
        }
        if let Some((level, rest)) = heading(trimmed) {
            flush(&mut para, &mut blocks, BlockKind::Paragraph, 0);
            push_inline(&mut blocks, BlockKind::Heading(level), 0, rest);
            i += 1;
            continue;
        }
        if is_rule(trimmed) {
            flush(&mut para, &mut blocks, BlockKind::Paragraph, 0);
            blocks.push(Block::new(BlockKind::Rule));
            i += 1;
            continue;
        }
        if trimmed.starts_with('>') {
            flush(&mut para, &mut blocks, BlockKind::Paragraph, 0);
            let mut quoted: Vec<&str> = Vec::new();
            while i < lines.len() && lines[i].trim_start().starts_with('>') {
                let l = lines[i].trim_start()[1..]
                    .strip_prefix(' ')
                    .unwrap_or(&lines[i].trim_start()[1..]);
                if l.trim().is_empty() {
                    flush(&mut quoted, &mut blocks, BlockKind::Quote, 0);
                } else {
                    quoted.push(l);
                }
                i += 1;
            }
            flush(&mut quoted, &mut blocks, BlockKind::Quote, 0);
            continue;
        }
        if let Some((indent, kind, rest)) = list_item(line) {
            flush(&mut para, &mut blocks, BlockKind::Paragraph, 0);
            let mut item = vec![rest];
            i += 1;
            // Indented lines that are not items continue the item.
            while i < lines.len()
                && lines[i].starts_with("  ")
                && !lines[i].trim().is_empty()
                && list_item(lines[i]).is_none()
            {
                item.push(lines[i].trim_start());
                i += 1;
            }
            flush(&mut item, &mut blocks, kind, indent);
            continue;
        }
        para.push(line);
        i += 1;
    }
    flush(&mut para, &mut blocks, BlockKind::Paragraph, 0);
    Doc::from_blocks(blocks)
}

fn heading(line: &str) -> Option<(u8, &str)> {
    let hashes = line.chars().take_while(|&c| c == '#').count();
    let rest = line[hashes..].strip_prefix(' ')?;
    (1..=6)
        .contains(&hashes)
        .then_some((hashes.min(3) as u8, rest.trim_end_matches('#').trim_end()))
}

fn is_rule(line: &str) -> bool {
    let t = line.trim_end();
    t.len() >= 3
        && (t.chars().all(|c| c == '-')
            || t.chars().all(|c| c == '*')
            || t.chars().all(|c| c == '_'))
}

fn list_item(line: &str) -> Option<(u8, BlockKind, &str)> {
    let body = line.trim_start_matches(' ');
    let indent = ((line.len() - body.len()) / 2).min(MAX_INDENT as usize) as u8;
    let (kind, rest) = if let Some(r) = ["- ", "* ", "+ "].iter().find_map(|p| body.strip_prefix(p))
    {
        (BlockKind::Bullet, r)
    } else {
        let digits = body.chars().take_while(char::is_ascii_digit).count();
        let r = body[digits..]
            .strip_prefix(". ")
            .or_else(|| body[digits..].strip_prefix(") "))?;
        if digits == 0 || digits > 9 {
            return None;
        }
        (BlockKind::Numbered, r)
    };
    if kind == BlockKind::Bullet {
        for (mark, checked) in [("[ ] ", false), ("[x] ", true), ("[X] ", true)] {
            if let Some(r) = rest.strip_prefix(mark) {
                return Some((indent, BlockKind::Task { checked }, r));
            }
        }
        if rest == "[ ]" || rest == "[x]" {
            return Some((
                indent,
                BlockKind::Task {
                    checked: rest == "[x]",
                },
                "",
            ));
        }
    }
    Some((indent, kind, rest))
}

/// Parses inline content and adds blocks, splitting around pictures.
fn push_inline(blocks: &mut Vec<Block>, kind: BlockKind, indent: u8, text: &str) {
    let mut pieces = Vec::new();
    // Lookaheads that fail are charged, so a run of unmatched openers stays linear.
    let mut budget = text.len().saturating_mul(8).saturating_add(4096);
    inline(text, &Marks::default(), 0, &mut budget, &mut pieces);
    let start = blocks.len();
    let mut current = Block {
        kind: kind.clone(),
        indent,
        runs: Vec::new(),
    };
    let mut any = false;
    for piece in pieces {
        match piece {
            Piece::Run(run) => current.runs.push(run),
            Piece::Image { src, alt } => {
                if !current.runs.is_empty() {
                    blocks.push(std::mem::replace(
                        &mut current,
                        Block {
                            kind: BlockKind::Paragraph,
                            indent: 0,
                            runs: Vec::new(),
                        },
                    ));
                }
                blocks.push(Block::new(BlockKind::Image { src, alt }));
                any = true;
            }
        }
    }
    if !current.runs.is_empty() || !any {
        blocks.push(current);
    }
    // Normalize the blocks that were assembled by hand.
    for b in &mut blocks[start..] {
        b.normalize();
    }
}

/// Offset of the next run of exactly `ticks` backticks in `s`.
fn code_end(s: &str, ticks: usize) -> Option<usize> {
    let mut at = 0;
    while let Some(found) = s[at..].find('`') {
        let start = at + found;
        let run = s[start..].bytes().take_while(|&b| b == b'`').count();
        if run == ticks {
            return Some(start);
        }
        at = start + run;
    }
    None
}

fn find_close(text: &str, from: usize, delim: &str, budget: &mut usize) -> Option<usize> {
    if *budget == 0 {
        return None;
    }
    let mut i = from;
    let mut extra = 0;
    while i < text.len() {
        let rest = &text[i..];
        if let Some(escaped) = rest.strip_prefix('\\') {
            i += 1 + escaped.chars().next().map_or(0, char::len_utf8);
            continue;
        }
        if rest.starts_with('`') {
            // Skip code spans.
            let ticks = rest.bytes().take_while(|&b| b == b'`').count();
            if let Some(end) = code_end(&rest[ticks..], ticks) {
                i += ticks * 2 + end;
            } else {
                extra += rest.len();
                i += ticks;
            }
            continue;
        }
        if rest.starts_with(delim) && i > from && !text[..i].ends_with(char::is_whitespace) {
            // Prefer the end of a run of delimiter characters.
            let c = delim.chars().next().unwrap_or('*');
            let run = text[i..].chars().take_while(|&x| x == c).count();
            return Some(i + run - delim.len());
        }
        i += rest.chars().next().map_or(1, char::len_utf8);
    }
    *budget = budget.saturating_sub((i - from).saturating_add(extra));
    None
}

fn push_text(out: &mut Vec<Piece>, text: &str, marks: &Marks) {
    if text.is_empty() {
        return;
    }
    if let Some(Piece::Run(last)) = out.last_mut() {
        if &last.marks == marks {
            last.text.push_str(text);
            return;
        }
    }
    out.push(Piece::Run(Run {
        text: text.to_owned(),
        marks: marks.clone(),
    }));
}

fn inline(text: &str, marks: &Marks, depth: u8, budget: &mut usize, out: &mut Vec<Piece>) {
    if depth >= MAX_DEPTH {
        push_text(out, text, marks);
        return;
    }
    let mut i = 0;
    let mut plain = String::new();
    macro_rules! flush {
        () => {
            push_text(out, &std::mem::take(&mut plain), marks);
        };
    }
    while i < text.len() {
        let rest = &text[i..];
        let ch = rest.chars().next().unwrap_or(' ');
        // Hard line break.
        if rest.starts_with("\\\n") {
            plain.push('\n');
            i += 2;
            continue;
        }
        if rest.starts_with("  \n") {
            plain.push('\n');
            i += 3;
            continue;
        }
        if ch == '\\' {
            if let Some(next) = rest[1..]
                .chars()
                .next()
                .filter(|c| c.is_ascii_punctuation())
            {
                plain.push(next);
                i += 1 + next.len_utf8();
                continue;
            }
        }
        if ch == '`' {
            let ticks = rest.bytes().take_while(|&b| b == b'`').count();
            let end = if *budget > 0 {
                code_end(&rest[ticks..], ticks)
            } else {
                None
            };
            if let Some(end) = end {
                flush!();
                let mut code = &rest[ticks..ticks + end];
                // One space of padding on each side separates backticks from the fence.
                if code.starts_with(' ') && code.ends_with(' ') && code.bytes().any(|b| b != b' ') {
                    code = &code[1..code.len() - 1];
                }
                push_text(
                    out,
                    code,
                    &Marks {
                        code: true,
                        ..marks.clone()
                    },
                );
                i += ticks * 2 + end;
            } else {
                // An unmatched run is literal as a whole.
                *budget = budget.saturating_sub(rest.len());
                plain.push_str(&rest[..ticks]);
                i += ticks;
            }
            continue;
        }
        if rest.starts_with("![") {
            if let Some((alt, src, used)) = link_parts(&rest[1..], budget) {
                flush!();
                let alt = unescape(&alt);
                match safe_url(&src) {
                    Some(src) => out.push(Piece::Image { src, alt }),
                    None => push_text(out, &alt, marks),
                }
                i += 1 + used;
                continue;
            }
        }
        if let Some(tag) = rest.strip_prefix("[IMAGE:") {
            let end = if *budget > 0 { tag.find(']') } else { None };
            if let Some(end) = end {
                if let Some(src) = safe_url(&tag[..end]) {
                    flush!();
                    out.push(Piece::Image {
                        src,
                        alt: String::new(),
                    });
                    i += 7 + end + 1;
                    continue;
                }
            } else {
                *budget = budget.saturating_sub(tag.len());
            }
        }
        if ch == '[' && !rest.starts_with("[FILE:") {
            if let Some((label, url, used)) = link_parts(rest, budget) {
                flush!();
                let link = safe_url(&url);
                inline(
                    &label,
                    &Marks {
                        link,
                        ..marks.clone()
                    },
                    depth + 1,
                    budget,
                    out,
                );
                i += used;
                continue;
            }
        }
        if let Some(inner) = rest.strip_prefix("<u>") {
            let end = if *budget > 0 {
                inner.find("</u>")
            } else {
                None
            };
            if let Some(end) = end {
                flush!();
                inline(
                    &inner[..end],
                    &Marks {
                        underline: true,
                        ..marks.clone()
                    },
                    depth + 1,
                    budget,
                    out,
                );
                i += 3 + end + 4;
                continue;
            }
            *budget = budget.saturating_sub(inner.len());
        }
        let boundary = i == 0 || !text[..i].ends_with(|c: char| c.is_alphanumeric());
        let mut consumed = false;
        for (delim, set) in [("**", 0), ("~~", 1), ("*", 2), ("_", 2)] {
            if !rest.starts_with(delim)
                || rest.len() == delim.len()
                || rest[delim.len()..].starts_with(char::is_whitespace)
            {
                continue;
            }
            if (delim == "_" && !boundary) || (delim == "*" && rest.starts_with("**")) {
                continue;
            }
            let Some(close) = find_close(rest, delim.len(), delim, budget) else {
                continue;
            };
            if delim == "_" && text[i + close + 1..].starts_with(|c: char| c.is_alphanumeric()) {
                *budget = budget.saturating_sub(close);
                continue;
            }
            flush!();
            let mut m = marks.clone();
            match set {
                0 => m.bold = true,
                1 => m.strike = true,
                _ => m.italic = true,
            }
            inline(&rest[delim.len()..close], &m, depth + 1, budget, out);
            i += close + delim.len();
            consumed = true;
            break;
        }
        if !consumed {
            plain.push(ch);
            i += ch.len_utf8();
        }
    }
    flush!();
}

/// `[label](url)` at the start of `s`: label, url, bytes used.
fn link_parts(s: &str, budget: &mut usize) -> Option<(String, String, usize)> {
    if *budget == 0 {
        return None;
    }
    scan_link(s)
        .inspect_err(|&scanned| *budget = budget.saturating_sub(scanned))
        .ok()
}

/// [`link_parts`], reporting how much was read when there is no link.
fn scan_link(s: &str) -> Result<(String, String, usize), usize> {
    let bytes = s.as_bytes();
    let (mut depth, mut i, mut extra) = (0usize, 0, 0usize);
    let mut close = None;
    while i < bytes.len() {
        match bytes[i] {
            // The escaped byte is skipped; the rest of a longer character matches nothing.
            b'\\' => i += 1,
            b'`' => {
                let ticks = bytes[i..].iter().take_while(|&&b| b == b'`').count();
                if let Some(end) = code_end(&s[i + ticks..], ticks) {
                    i += ticks * 2 + end;
                } else {
                    extra = extra.saturating_add(s.len() - i);
                    i += ticks;
                }
                continue;
            }
            b'[' => depth += 1,
            b']' => {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    close = Some(i);
                    break;
                }
            }
            _ => {}
        }
        i += 1;
    }
    let Some(close) = close else {
        return Err(s.len().saturating_add(extra));
    };
    let Some(after) = s[close + 1..].strip_prefix('(') else {
        return Err(extra.saturating_add(close + 1));
    };
    let mut url = String::new();
    let mut depth = 0usize;
    let mut chars = after.char_indices().peekable();
    while let Some((i, c)) = chars.next() {
        match c {
            '\\' => {
                if let Some((_, next)) = chars.next_if(|(_, n)| n.is_ascii_punctuation()) {
                    url.push(next);
                    continue;
                }
            }
            '(' => depth += 1,
            ')' if depth == 0 => {
                let url = url.split_whitespace().next().unwrap_or("").to_owned();
                return Ok((s[1..close].to_owned(), url, close + 2 + i + 1));
            }
            ')' => depth -= 1,
            _ => {}
        }
        url.push(c);
    }
    Err(s.len().saturating_add(extra))
}

/// Removes the backslashes that escape punctuation.
fn unescape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\\' {
            if let Some(next) = chars.next_if(char::is_ascii_punctuation) {
                out.push(next);
                continue;
            }
        }
        out.push(c);
    }
    out
}

// ---- writing ----

/// Delimited marks, outermost first. Inline code is written as a span of its own.
const ORDER: usize = 5;

fn active(m: &Marks) -> [bool; ORDER] {
    [m.link.is_some(), m.bold, m.italic, m.strike, m.underline]
}

fn escape(text: &str, out: &mut String) {
    for c in text.chars() {
        if matches!(c, '\\' | '*' | '_' | '~' | '`' | '[' | ']' | '<') {
            out.push('\\');
        }
        out.push(c);
    }
}

/// Writes a link target so that reading it gives the same address back.
fn encode_url(url: &str) -> String {
    let mut depth = 0i64;
    let balanced = url.chars().all(|c| {
        depth += match c {
            '(' => 1,
            ')' => -1,
            _ => 0,
        };
        depth >= 0
    }) && depth == 0;
    let mut out = String::with_capacity(url.len());
    for c in url.chars() {
        match c {
            '(' | ')' if !balanced => {
                out.push('\\');
                out.push(c);
            }
            '\\' => out.push_str("%5C"),
            c if c.is_ascii_whitespace() || c.is_ascii_control() => {
                out.push_str(&format!("%{:02X}", u32::from(c)));
            }
            c => out.push(c),
        }
    }
    out
}

/// A code span whose fence cannot be closed by any backtick run inside it.
fn code_span(text: &str, out: &mut String) {
    let text = text.replace('\n', " ");
    let mut runs: Vec<usize> = text
        .split(|c| c != '`')
        .map(str::len)
        .filter(|&n| n > 0)
        .collect();
    runs.sort_unstable();
    runs.dedup();
    let mut ticks = 1;
    for n in runs {
        if n == ticks {
            ticks += 1;
        }
    }
    let pad = text.starts_with('`')
        || text.ends_with('`')
        || (text.starts_with(' ') && text.ends_with(' ') && text.bytes().any(|b| b != b' '));
    let pad = if pad { " " } else { "" };
    let fence = "`".repeat(ticks);
    out.push_str(&format!("{fence}{pad}{text}{pad}{fence}"));
}

fn render_runs(runs: &[Run], first_block_line: bool) -> String {
    // Neighbouring code must be one span, or their fences would run together.
    let mut joined: Vec<Run> = Vec::with_capacity(runs.len());
    for run in runs {
        match joined.last_mut() {
            Some(last)
                if last.marks.code
                    && run.marks.code
                    && active(&last.marks) == active(&run.marks)
                    && last.marks.link == run.marks.link =>
            {
                last.text.push_str(&run.text);
            }
            _ => joined.push(run.clone()),
        }
    }
    let mut out = String::new();
    let mut open: [bool; ORDER] = [false; ORDER];
    let mut link: Option<String> = None;
    let mut started = false;
    let close_from =
        |k: usize, open: &mut [bool; ORDER], out: &mut String, link: &mut Option<String>| {
            let held: String = {
                let trimmed = out.trim_end_matches(' ').len();
                out.split_off(trimmed)
            };
            for j in (k..ORDER).rev() {
                if open[j] {
                    match j {
                        0 => {
                            let url = link.take().unwrap_or_default();
                            out.push_str(&format!("]({})", encode_url(&url)));
                        }
                        1 => out.push_str("**"),
                        2 => out.push('*'),
                        3 => out.push_str("~~"),
                        _ => out.push_str("</u>"),
                    }
                    open[j] = false;
                }
            }
            out.push_str(&held);
        };
    for run in &joined {
        let want = active(&run.marks);
        // First level where the open stack differs from the wanted one.
        let mut k = 0;
        while k < ORDER && open[k] == want[k] && (k != 0 || link == run.marks.link) {
            k += 1;
        }
        // Everything from `k` on is closed, then reopened as wanted.
        if k < ORDER {
            close_from(k, &mut open, &mut out, &mut link);
        }
        let lead_len = run.text.len() - run.text.trim_start_matches(' ').len();
        let (lead, body) = run.text.split_at(lead_len);
        let opening = (k..ORDER).any(|j| want[j]);
        if opening {
            escape_plain(lead, &mut out);
        }
        for j in k..ORDER {
            if want[j] {
                match j {
                    0 => {
                        // A `!` before the link would turn it into a picture.
                        if out.ends_with('!') {
                            out.pop();
                            out.push_str("\\!");
                        }
                        out.push('[');
                        link = run.marks.link.clone();
                    }
                    1 => out.push_str("**"),
                    2 => out.push('*'),
                    3 => out.push_str("~~"),
                    _ => out.push_str("<u>"),
                }
                open[j] = true;
            }
        }
        let text = if opening { body } else { run.text.as_str() };
        if run.marks.code {
            if !text.is_empty() {
                code_span(text, &mut out);
            }
        } else {
            let mut piece = String::new();
            escape(text, &mut piece);
            let piece = piece.replace('\n', "\\\n");
            if !started && first_block_line {
                out.push_str(&guard_block_start(&piece));
            } else {
                out.push_str(&piece);
            }
        }
        started = true;
    }
    close_from(0, &mut open, &mut out, &mut link);
    out
}

fn escape_plain(text: &str, out: &mut String) {
    out.push_str(text);
}

/// Stops a paragraph that starts like block syntax from becoming a block.
fn guard_block_start(text: &str) -> String {
    let t = text.trim_start();
    let digits = t.chars().take_while(char::is_ascii_digit).count();
    let numbered = digits > 0 && (t[digits..].starts_with(". ") || t[digits..].starts_with(") "));
    let marker = ["# ", "## ", "### ", "> ", "- ", "+ ", "---", "```"]
        .iter()
        .any(|p| t.starts_with(p))
        || t == "#"
        || t == ">"
        || t == "-";
    if numbered {
        return format!("{}\\{}", &t[..digits], &t[digits..]);
    }
    if marker {
        return format!("\\{t}");
    }
    text.to_owned()
}

/// Writes the document as Markdown.
pub fn render(doc: &Doc, images: ImageSyntax) -> String {
    let mut out = String::new();
    let mut counters = [0usize; MAX_INDENT as usize + 1];
    for (n, block) in doc.blocks.iter().enumerate() {
        let prev = n.checked_sub(1).map(|p| &doc.blocks[p]);
        if let Some(p) = prev {
            let both_list = p.kind.is_list()
                && block.kind.is_list()
                && (p.kind == BlockKind::Numbered) == (block.kind == BlockKind::Numbered);
            let both_quote = p.kind == BlockKind::Quote && block.kind == BlockKind::Quote;
            out.push_str(if both_list {
                "\n"
            } else if both_quote {
                "\n>\n"
            } else {
                "\n\n"
            });
        }
        if !matches!(block.kind, BlockKind::Numbered) {
            counters = [0; MAX_INDENT as usize + 1];
        } else {
            for c in counters.iter_mut().skip(block.indent as usize + 1) {
                *c = 0;
            }
        }
        let indent = "  ".repeat(block.indent as usize);
        match &block.kind {
            BlockKind::Paragraph => out.push_str(&render_runs(&block.runs, true)),
            BlockKind::Heading(l) => {
                out.push_str(&"#".repeat((*l).clamp(1, 3) as usize));
                out.push(' ');
                out.push_str(&render_runs(&block.runs, false).replace("\\\n", " "));
            }
            BlockKind::Bullet => out.push_str(&format!(
                "{indent}- {}",
                continued(&render_runs(&block.runs, false), &indent)
            )),
            BlockKind::Task { checked } => {
                out.push_str(&format!(
                    "{indent}- [{}] {}",
                    if *checked { 'x' } else { ' ' },
                    continued(&render_runs(&block.runs, false), &indent)
                ));
            }
            BlockKind::Numbered => {
                let c = &mut counters[usize::from(block.indent.min(MAX_INDENT))];
                *c += 1;
                out.push_str(&format!(
                    "{indent}{c}. {}",
                    continued(&render_runs(&block.runs, false), &indent)
                ));
            }
            BlockKind::Quote => {
                let body = render_runs(&block.runs, false).replace("\\\n", "\n");
                out.push_str(
                    &body
                        .split('\n')
                        .map(|l| format!("> {l}"))
                        .collect::<Vec<_>>()
                        .join("\n"),
                );
            }
            BlockKind::Code { lang } => {
                let body = block.text();
                let longest = body.split(|c| c != '`').map(str::len).max().unwrap_or(0);
                let fence = "`".repeat(longest.saturating_add(1).max(3));
                let lang: String = lang
                    .chars()
                    .filter(|c| !c.is_whitespace() && *c != '`')
                    .collect();
                out.push_str(&format!("{fence}{lang}\n{body}\n{fence}"));
            }
            BlockKind::Image { src, alt } => out.push_str(&match images {
                ImageSyntax::Markdown => {
                    let mut text = String::new();
                    escape(&alt.replace('\n', " "), &mut text);
                    format!("![{text}]({})", encode_url(src))
                }
                ImageSyntax::Tag => format!("[IMAGE:{}]", encode_url(src).replace(']', "%5D")),
            }),
            BlockKind::Rule => out.push_str("---"),
        }
    }
    out
}

fn continued(text: &str, indent: &str) -> String {
    text.replace("\\\n", &format!("\\\n{indent}  "))
}
