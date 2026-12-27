//! Source formatting shared by shortcuts and host toolbars.
use super::{SourceBlocks, SourceEdit, SourceKind, parser::marker, source_blocks::kind};
use crate::untrusted::is_safe_link;
use std::ops::Range;

/// Style or literal insertion requested by the host.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FormatStyle<'a> {
    /// Strong emphasis.
    Bold,
    /// Emphasis.
    Italic,
    /// Strikethrough.
    Strike,
    /// Inline code with a delimiter longer than every literal run.
    Code,
    /// Plain paragraph, removing a supported block marker.
    Paragraph,
    /// ATX heading, level one through six.
    Heading(u8),
    /// Quoted lines.
    Quote,
    /// Unordered list.
    Bullet,
    /// Ordered list starting at one.
    Numbered,
    /// Unchecked tasks.
    Task,
    /// Label the given destination with the selection.
    Link(&'a str),
    /// Exact caller-supplied source, such as a table or thematic break.
    Template(&'a str),
}

/// Stateless planner for reversible source formatting.
pub struct FormatEdit;
impl FormatEdit {
    /// Plan one edit in document bytes. Declines incompatible line structures,
    /// malformed ranges and unsupported link destinations without rewriting them.
    pub fn plan(
        doc: &SourceBlocks,
        range: Range<usize>,
        style: FormatStyle<'_>,
    ) -> Option<SourceEdit> {
        use FormatStyle::*;
        let s = doc.source();
        let selected = s.get(range.clone())?;
        if let Template(text) = style {
            return doc.plan(range, text);
        }
        if matches!(
            style,
            Paragraph | Heading(_) | Quote | Bullet | Numbered | Task
        ) {
            return lines(doc, range, style);
        }
        if selected.contains(['\n', '\r']) {
            return None;
        }
        let before = &s[..range.start];
        let after = &s[range.end..];
        let label = if selected.is_empty() {
            "text"
        } else {
            selected
        };
        if let Link(url) = style {
            if !is_safe_link(url) {
                return None;
            }
            let url = url.replace('(', "%28").replace(')', "%29");
            let mut escaped = String::new();
            for ch in label.chars() {
                if matches!(ch, '\\' | '[' | ']' | '*' | '_' | '~' | '\x60') {
                    escaped.push('\\');
                }
                escaped.push(ch);
            }
            let left = range.start + 1;
            return Some(
                doc.plan(range.clone(), &format!("[{escaped}]({url})"))?
                    .selections(range, left..left + escaped.len()),
            );
        }
        let (mark, pad) = match style {
            Bold => ("**".to_owned(), ""),
            Italic => ("*".to_owned(), ""),
            Strike => ("~~".to_owned(), ""),
            Code => {
                let n = label
                    .split(|c| c != '\x60')
                    .map(str::len)
                    .max()
                    .unwrap_or(0);
                let pad = label.starts_with('\x60')
                    || label.ends_with('\x60')
                    || label.starts_with(' ') && label.ends_with(' ') && !label.trim().is_empty();
                ("\x60".repeat(n + 1), if pad { " " } else { "" })
            }
            _ => return None,
        };
        let left = format!("{mark}{pad}");
        let right = format!("{pad}{mark}");
        let delimiter = mark.chars().next()?;
        if let (Some(prefix), Some(suffix)) =
            (before.strip_suffix(&left), after.strip_prefix(&right))
        {
            if !prefix.ends_with(delimiter) && !suffix.starts_with(delimiter) {
                let start = prefix.len();
                return Some(
                    doc.plan(start..range.end + right.len(), selected)?
                        .selections(range, start..start + selected.len()),
                );
            }
        }
        if before.ends_with(delimiter) || after.starts_with(delimiter) {
            return None;
        }
        if style != Code
            && selected.len() > 2 * mark.len()
            && selected.starts_with(&mark)
            && selected.ends_with(&mark)
        {
            let inner = &selected[mark.len()..selected.len() - mark.len()];
            if inner.starts_with(delimiter) || inner.ends_with(delimiter) {
                return None;
            }
            let start = range.start;
            return Some(
                doc.plan(range.clone(), inner)?
                    .selections(range, start..start + inner.len()),
            );
        }
        let start = range.start + left.len();
        Some(
            doc.plan(range.clone(), &format!("{left}{label}{right}"))?
                .selections(range, start..start + label.len()),
        )
    }
}

fn lines(doc: &SourceBlocks, range: Range<usize>, style: FormatStyle<'_>) -> Option<SourceEdit> {
    use FormatStyle::*;
    let s = doc.source();
    let start = s[..range.start].rfind('\n').map_or(0, |i| i + 1);
    let stop = if !range.is_empty() && s[..range.end].ends_with('\n') {
        range.end - 1
    } else {
        range.end
    };
    let end = s[stop..].find('\n').map_or(s.len(), |n| stop + n);
    let mut structure = None;
    let blocks = doc.blocks();
    let first = blocks.partition_point(|b| b.range.end < start);
    for block in blocks[first..].iter().take_while(|b| b.range.start <= end) {
        if matches!(
            block.kind,
            SourceKind::Table | SourceKind::Fence | SourceKind::Rule | SourceKind::Opaque
        ) || structure
            .replace(block.kind)
            .is_some_and(|prev| prev != block.kind)
        {
            return None;
        }
    }
    let mut out = String::new();
    let mut count = 0;
    let mut cursor = start;
    for (i, raw) in s[start..end].split('\n').enumerate() {
        if i > 0 {
            out.push('\n');
        }
        let line = raw.strip_suffix('\r').unwrap_or(raw);
        if line.trim().is_empty() && !range.is_empty() {
            out.push_str(raw);
            continue;
        }
        let trimmed = line.trim_start_matches([' ', '\t']);
        let indent = &line[..line.len() - trimmed.len()];
        let body = match kind(line) {
            SourceKind::Paragraph => trimmed,
            SourceKind::Heading => trimmed
                .trim_start_matches('#')
                .strip_prefix(' ')
                .unwrap_or_else(|| trimmed.trim_start_matches('#')),
            SourceKind::Quote => trimmed[1..].strip_prefix(' ').unwrap_or(&trimmed[1..]),
            SourceKind::List | SourceKind::Task => {
                let (_, width, _) = marker(trimmed)?;
                let mut body = trimmed[width..].trim_start();
                if kind(line) == SourceKind::Task {
                    body = body[3..].trim_start();
                }
                body
            }
            _ => return None,
        };
        count += 1;
        let prefix = match style {
            Paragraph => String::new(),
            Heading(n @ 1..=6) => format!("{} ", "#".repeat(n as usize)),
            Quote => "> ".into(),
            Bullet => "- ".into(),
            Numbered => format!("{count}. "),
            Task => "- [ ] ".into(),
            _ => return None,
        };
        out.push_str(indent);
        out.push_str(&prefix);
        cursor = start + out.len();
        out.push_str(body);
        out.push_str(&raw[line.len()..]);
    }
    let selected = if range.is_empty() {
        cursor..cursor
    } else {
        start..start + out.len()
    };
    Some(doc.plan(start..end, &out)?.selections(range, selected))
}
