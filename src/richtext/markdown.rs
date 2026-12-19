//! Markdown reading and writing for [`Doc`], including the `[IMAGE:url]` attachment tag.
use super::doc::{Block, BlockKind, Doc, MAX_INDENT, Marks, Run};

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
        if let Some(rest) = trimmed.strip_prefix("```") {
            flush(&mut para, &mut blocks, BlockKind::Paragraph, 0);
            let lang = rest
                .trim()
                .split_whitespace()
                .next()
                .unwrap_or("")
                .to_owned();
            let mut body = Vec::new();
            i += 1;
            while i < lines.len() && !lines[i].trim_start().starts_with("```") {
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
    inline(text, &Marks::default(), &mut pieces);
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
    for b in blocks.iter_mut().rev().take(3) {
        let runs = std::mem::take(&mut b.runs);
        for r in runs {
            b.insert(b.len(), &r.text, &r.marks);
        }
    }
}

fn find_close(text: &str, from: usize, delim: &str) -> Option<usize> {
    let mut i = from;
    while i < text.len() {
        let rest = &text[i..];
        if rest.starts_with('\\') {
            i += 1 + rest[1..].chars().next().map_or(0, char::len_utf8);
            continue;
        }
        if delim != "`" && rest.starts_with('`') {
            // Skip code spans.
            if let Some(end) = rest[1..].find('`') {
                i += end + 2;
                continue;
            }
        }
        if rest.starts_with(delim) && i > from && !text[..i].ends_with(char::is_whitespace) {
            // Prefer the end of a run of delimiter characters.
            let c = delim.chars().next().unwrap_or('*');
            let run = text[i..].chars().take_while(|&x| x == c).count();
            return Some(i + run - delim.len());
        }
        i += rest.chars().next().map_or(1, char::len_utf8);
    }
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

fn inline(text: &str, marks: &Marks, out: &mut Vec<Piece>) {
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
            let ticks = rest.chars().take_while(|&c| c == '`').count();
            let fence = "`".repeat(ticks);
            if let Some(end) = rest[ticks..].find(&fence) {
                flush!();
                let code = rest[ticks..ticks + end].trim_matches(' ');
                push_text(
                    out,
                    code,
                    &Marks {
                        code: true,
                        ..marks.clone()
                    },
                );
                i += ticks * 2 + end;
                continue;
            }
        }
        if rest.starts_with("![") {
            if let Some((alt, src, used)) = link_parts(&rest[1..]) {
                flush!();
                out.push(Piece::Image { src, alt });
                i += 1 + used;
                continue;
            }
        }
        if let Some(tag) = rest.strip_prefix("[IMAGE:") {
            if let Some(end) = tag.find(']') {
                flush!();
                out.push(Piece::Image {
                    src: tag[..end].to_owned(),
                    alt: String::new(),
                });
                i += 7 + end + 1;
                continue;
            }
        }
        if ch == '[' && !rest.starts_with("[FILE:") {
            if let Some((label, url, used)) = link_parts(rest) {
                flush!();
                inline(
                    &label,
                    &Marks {
                        link: Some(url),
                        ..marks.clone()
                    },
                    out,
                );
                i += used;
                continue;
            }
        }
        if let Some(inner) = rest.strip_prefix("<u>") {
            if let Some(end) = inner.find("</u>") {
                flush!();
                inline(
                    &inner[..end],
                    &Marks {
                        underline: true,
                        ..marks.clone()
                    },
                    out,
                );
                i += 3 + end + 4;
                continue;
            }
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
            let Some(close) = find_close(rest, delim.len(), delim) else {
                continue;
            };
            if delim == "_" && text[i + close + 1..].starts_with(|c: char| c.is_alphanumeric()) {
                continue;
            }
            flush!();
            let mut m = marks.clone();
            match set {
                0 => m.bold = true,
                1 => m.strike = true,
                _ => m.italic = true,
            }
            inline(&rest[delim.len()..close], &m, out);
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
fn link_parts(s: &str) -> Option<(String, String, usize)> {
    let mut depth = 0;
    let mut close = None;
    for (i, c) in s.char_indices() {
        match c {
            '\\' => {}
            '[' => depth += 1,
            ']' => {
                depth -= 1;
                if depth == 0 {
                    close = Some(i);
                    break;
                }
            }
            _ => {}
        }
    }
    let close = close?;
    let after = s[close + 1..].strip_prefix('(')?;
    let mut depth = 0;
    for (i, c) in after.char_indices() {
        match c {
            '(' => depth += 1,
            ')' if depth == 0 => {
                let url = after[..i].trim().split_whitespace().next().unwrap_or("");
                return Some((s[1..close].to_owned(), url.to_owned(), close + 2 + i + 1));
            }
            ')' => depth -= 1,
            _ => {}
        }
    }
    None
}

// ---- writing ----

const ORDER: usize = 6;

fn active(m: &Marks) -> [bool; ORDER] {
    [
        m.link.is_some(),
        m.bold,
        m.italic,
        m.strike,
        m.underline,
        m.code,
    ]
}

fn escape(text: &str, out: &mut String) {
    for c in text.chars() {
        if matches!(c, '\\' | '*' | '_' | '~' | '`' | '[' | ']' | '<') {
            out.push('\\');
        }
        out.push(c);
    }
}

fn render_runs(runs: &[Run], first_block_line: bool) -> String {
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
                            out.push_str(&format!("]({})", link.take().unwrap_or_default()));
                        }
                        1 => out.push_str("**"),
                        2 => out.push('*'),
                        3 => out.push_str("~~"),
                        4 => out.push_str("</u>"),
                        _ => out.push('`'),
                    }
                    open[j] = false;
                }
            }
            out.push_str(&held);
        };
    for run in runs {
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
                        out.push('[');
                        link = run.marks.link.clone();
                    }
                    1 => out.push_str("**"),
                    2 => out.push('*'),
                    3 => out.push_str("~~"),
                    4 => out.push_str("<u>"),
                    _ => out.push('`'),
                }
                open[j] = true;
            }
        }
        let text = if opening { body } else { run.text.as_str() };
        if run.marks.code {
            out.push_str(&text.replace('\n', " "));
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
                let c = &mut counters[block.indent as usize];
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
                out.push_str(&format!("```{lang}\n{body}\n```"));
            }
            BlockKind::Image { src, alt } => out.push_str(&match images {
                ImageSyntax::Markdown => format!("![{alt}]({src})"),
                ImageSyntax::Tag => format!("[IMAGE:{src}]"),
            }),
            BlockKind::Rule => out.push_str("---"),
        }
    }
    out
}

fn continued(text: &str, indent: &str) -> String {
    text.replace("\\\n", &format!("\\\n{indent}  "))
}
