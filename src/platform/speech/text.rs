//! Which words of a text are said, and where a voice may take a breath.
use crate::markdown::{Block, Flavor, Inline, parse_as};
use crate::text::segmentation::clamp_to_grapheme_boundary;
use std::ops::Range;

/// The longest part in bytes. A text without a full stop is cut at a comma or between words.
const LONGEST: usize = 600;
/// Words that end with a point and do not end a sentence, without that point.
const SHORT_FORMS: [&str; 27] = [
    "dr", "mr", "mrs", "ms", "prof", "st", "vs", "e.g", "i.e", "approx", "no", "nr", "fig", "inc",
    "ltd", "co", "jr", "sr", "z.b", "d.h", "u.a", "bzw", "ca", "p", "pp", "vol", "ch",
];

/// The sentences of `text`. The end of a line ends one too. What has no letter and no digit is left
/// out: some voices never say that they are done with it.
pub(super) fn sentences(text: &str) -> Vec<Range<usize>> {
    let mut found = Vec::new();
    let mut at = 0;
    for line in text.split_inclusive('\n') {
        let mut start = at;
        for (i, c) in line.char_indices() {
            if at + i < start || !matches!(c, '.' | '!' | '?' | '…' | '。' | '！' | '？') {
                continue;
            }
            let rest = &line[i..];
            let end = rest.trim_start_matches(['.', '!', '?', '…', '。', '！', '？']);
            let end =
                end.trim_start_matches(['"', '\'', '”', '’', '»', ')', ']', '」', '』', '）']);
            let end_at = at + line.len() - end.len();
            let wide = matches!(c, '。' | '！' | '？');
            if wide || ends(&text[start..at + i], c, end) {
                add(text, start..end_at, &mut found);
                start = end_at;
            }
        }
        at += line.len();
        add(text, start..at, &mut found);
    }
    found
}

/// Whether the mark `c` after `before` ends a sentence that is followed by `after`.
fn ends(before: &str, c: char, after: &str) -> bool {
    if !after.starts_with(char::is_whitespace) {
        return false;
    }
    // `"Really?" she asked` goes on.
    if after.trim_start().starts_with(char::is_lowercase) {
        return false;
    }
    let word = before.split_whitespace().next_back().unwrap_or_default();
    let first = word.len() == before.trim_start().len();
    let word = word.trim_start_matches(|c: char| !c.is_alphanumeric());
    let initial = word.chars().count() == 1 && word.chars().all(char::is_alphabetic);
    let list = first && !word.is_empty() && word.chars().all(|c| c.is_ascii_digit());
    let short = SHORT_FORMS.contains(&word.to_lowercase().as_str());
    c != '.' || !(initial || list || short)
}

fn add(text: &str, range: Range<usize>, found: &mut Vec<Range<usize>>) {
    let whole = &text[range.clone()];
    let mut start = range.start + whole.len() - whole.trim_start().len();
    let end = range.start + whole.trim_end().len();
    while start < end {
        let left = &text[start..end];
        let cut = if left.len() <= LONGEST {
            left.len()
        } else {
            let most = &left[..clamp_to_grapheme_boundary(left, LONGEST)];
            let after = |marks: &[char]| most.rfind(marks).map(|i| i + first_len(&most[i..]));
            after(&[',', ';', ':', '，', '、', '；', '：'])
                .filter(|cut| *cut > LONGEST / 4)
                .or_else(|| most.rfind(char::is_whitespace))
                .filter(|cut| *cut > 0)
                .unwrap_or(most.len().max(first_len(left)))
        };
        let part = left[..cut].trim_end();
        if part.contains(char::is_alphanumeric) {
            found.push(start..start + part.len());
        }
        start += cut;
        start += text[start..end].len() - text[start..end].trim_start().len();
    }
}

fn first_len(text: &str) -> usize {
    text.chars().next().map_or(0, char::len_utf8)
}

/// The words of a Markdown text that are worth hearing, for [`Speaker::speak`](super::Speaker::speak).
///
/// Marks, blocks of code, addresses of links and emoji are left out. A bare address becomes the
/// name of its site. Each row of a table is read with the titles of its columns. Every paragraph,
/// item and row is a line, so the voice pauses after it.
///
/// ```
/// use rusty_gui::platform::speech::spoken_text;
/// let answer = "## Tides 🌊\n\nSee **[the table](https://example.com/t?id=1)** or https://example.com/tides.\n\n```sh\ntide --now\n```\n\n1. Wear shoes";
/// assert_eq!(spoken_text(answer), "Tides\nSee the table or example.com.\n1. Wear shoes");
/// ```
#[must_use]
pub fn spoken_text(markdown: &str) -> String {
    let mut lines = Vec::new();
    blocks(&parse_as(markdown, Flavor::Message).blocks, &mut lines);
    lines.join("\n")
}

fn blocks(all: &[Block], lines: &mut Vec<String>) {
    for block in all {
        match block {
            Block::Heading { content, .. } | Block::Paragraph(content) => {
                lines.extend(words(content));
            }
            Block::Quote(inside) => blocks(inside, lines),
            Block::Rule | Block::Code { .. } => {}
            Block::List { start, items, .. } => {
                for (i, item) in items.iter().enumerate() {
                    let first = lines.len();
                    blocks(&item.blocks, lines);
                    if let (Some(start), Some(line)) = (start, lines.get_mut(first)) {
                        *line = format!("{}. {line}", start + i);
                    }
                }
            }
            Block::Table { headers, rows, .. } => {
                let titles: Vec<_> = headers.iter().map(|h| words(h)).collect();
                for row in rows {
                    let cells = row.iter().enumerate().filter_map(|(i, cell)| {
                        let cell = words(cell)?;
                        Some(match titles.get(i).cloned().flatten() {
                            Some(title) if titles.len() > 1 => format!("{title}: {cell}"),
                            _ => cell,
                        })
                    });
                    let cells: Vec<_> = cells.collect();
                    lines.extend((!cells.is_empty()).then(|| cells.join(", ")));
                }
            }
        }
    }
}

/// The words of one line, if there are any.
fn words(content: &[Inline]) -> Option<String> {
    let mut raw = String::new();
    collect(content, &mut raw);
    let mut line = String::new();
    // A line break the writer wanted stays one.
    for (i, part) in raw.split('\n').enumerate() {
        let before = line.len();
        for word in part.split_whitespace() {
            let word = without_emoji(&without_address(word));
            if word.is_empty() {
                continue;
            }
            if line.len() > before {
                line.push(' ');
            } else if i > 0 && !line.is_empty() {
                line.push('\n');
            }
            line.push_str(&word);
        }
    }
    line.contains(char::is_alphanumeric).then_some(line)
}

fn collect(content: &[Inline], out: &mut String) {
    for inline in content {
        match inline {
            Inline::Text(text) | Inline::Code(text) => out.push_str(text),
            Inline::Bold(inside) | Inline::Italic(inside) | Inline::Strike(inside) => {
                collect(inside, out);
            }
            Inline::Link { label, .. } => collect(label, out),
        }
    }
}

/// `https://example.com/a?b=1.` is `example.com.`.
fn without_address(word: &str) -> String {
    let lower = word.to_ascii_lowercase();
    let starts = ["https://", "http://", "www."];
    let Some(at) = starts.iter().filter_map(|s| lower.find(s)).min() else {
        return word.to_owned();
    };
    let address = &word[at..];
    let bare = address.trim_end_matches(|c: char| !c.is_alphanumeric() && c != '/');
    let site = bare.split_once("://").map_or(bare, |(_, rest)| rest);
    let site = site.split(['/', '?', '#']).next().unwrap_or_default();
    let site = site.rsplit('@').next().unwrap_or_default();
    let site = site.strip_prefix("www.").unwrap_or(site);
    format!("{}{site}{}", &word[..at], &address[bare.len()..])
}

/// A voice would read the names of the pictures in the middle of a sentence.
fn without_emoji(word: &str) -> String {
    let mut out = String::new();
    let mut picture = false;
    for c in word.chars() {
        let joins = matches!(c, '\u{200d}' | '\u{fe0e}' | '\u{fe0f}' | '\u{20e3}');
        let tag = matches!(c, '\u{e0020}'..='\u{e007f}');
        let own = matches!(c, '\u{1f000}'..='\u{1faff}' | '\u{2600}'..='\u{27bf}' | '\u{2b00}'..='\u{2bff}');
        // The joiner also belongs into words of some languages.
        if own || tag || (joins && (picture || c != '\u{200d}')) {
            picture = true;
            continue;
        }
        picture = false;
        out.push(c);
    }
    out
}
