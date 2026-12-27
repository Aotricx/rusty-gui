//! A readable text alternative for outgoing messages, excerpts and plain clipboards.
//! Unlike [Doc::plain_text], these offsets do not correspond to positions in the editor.
use super::{Block, BlockKind, Doc, MAX_INDENT, safe_url};

/// Choices for [render].
#[derive(Debug, Clone, Copy)]
pub struct Options {
    /// Append a safe destination when the link text does not already show it (default true).
    pub include_links: bool,
}
impl Default for Options {
    fn default() -> Self {
        Self {
            include_links: true,
        }
    }
}

fn inline(b: &Block, options: Options) -> String {
    let mut text = String::new();
    let mut runs = b.runs.iter().peekable();
    while let Some(run) = runs.next() {
        let start = text.len();
        text.push_str(&run.text);
        if options.include_links {
            if let Some(url) = &run.marks.link {
                while let Some(next) = runs.next_if(|r| r.marks.link.as_ref() == Some(url)) {
                    text.push_str(&next.text);
                }
                if let Some(address) = safe_url(url) {
                    let visible = text[start..].trim();
                    if visible != address && visible != url {
                        text.push_str(" <");
                        text.push_str(&address);
                        text.push('>');
                    }
                }
            }
        }
    }
    text
}

/// Writes paragraphs separated by blank lines, with list depth, task checks,
/// quote markers, image descriptions and visible mention names. Never opens links.
#[must_use]
pub fn render(doc: &Doc, options: Options) -> String {
    let mut out = String::new();
    let mut numbers = [0usize; MAX_INDENT as usize + 1];
    let mut list = false;
    for (i, b) in doc.blocks.iter().enumerate() {
        let is_list = b.kind.is_list();
        if i != 0 {
            out.push('\n');
            if !(is_list && list) {
                out.push('\n');
            }
        }
        list = is_list;
        let depth = if list {
            usize::from(b.indent.min(MAX_INDENT))
        } else {
            0
        };
        numbers[depth + 1..].fill(0);
        if b.kind != BlockKind::Numbered {
            numbers[depth] = 0;
        }
        let indent = "  ".repeat(depth);
        let prefix = match &b.kind {
            BlockKind::Numbered => {
                numbers[depth] += 1;
                format!("{indent}{}. ", numbers[depth])
            }
            BlockKind::Bullet => format!("{indent}- "),
            BlockKind::Task { checked } => {
                format!("{indent}- [{}] ", if *checked { 'x' } else { ' ' })
            }
            BlockKind::Quote => "> ".to_owned(),
            BlockKind::Rule => {
                out.push_str("---");
                continue;
            }
            BlockKind::Image { alt, .. } => {
                out.push_str(if alt.trim().is_empty() {
                    "[Image]"
                } else {
                    alt
                });
                continue;
            }
            _ => String::new(),
        };
        let text = inline(b, options);
        for (line, part) in text.split('\n').enumerate() {
            if line != 0 {
                out.push('\n');
            }
            if line == 0 || !list {
                out.push_str(&prefix);
            } else {
                out.extend(std::iter::repeat_n(' ', prefix.len()));
            }
            out.push_str(part);
        }
    }
    out
}
