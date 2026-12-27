//! Structural editing on UTF-8 Markdown spans.
use super::{
    SourceBlocks, SourceEdit, SourceKind,
    parser::{fence, marker},
    source_blocks::closes,
};
use crate::Key;
use std::ops::Range;

/// Plan keyboard commands that cross a block boundary.
pub struct BlockEdit;

impl BlockEdit {
    /// Destination of an unmodified arrow at a collapsed block edge.
    pub fn destination(doc: &SourceBlocks, at: usize, key: Key) -> Option<usize> {
        let i = doc.at(at)?;
        let rows = doc.blocks();
        let here = &rows[i].range;
        match key {
            Key::ArrowUp | Key::ArrowLeft if at == here.start => {
                Some(rows.get(i.checked_sub(1)?)?.range.end)
            }
            Key::ArrowDown | Key::ArrowRight if at == here.end => {
                Some(rows.get(i + 1)?.range.start)
            }
            _ => None,
        }
    }

    /// Plan Enter, leading Backspace or trailing Delete. Other keys and
    /// in-field deletes belong to the ordinary text editor.
    pub fn plan(doc: &SourceBlocks, selection: Range<usize>, key: Key) -> Option<SourceEdit> {
        let s = doc.source();
        s.get(selection.clone())?;
        let at = selection.start;
        if selection.is_empty() && matches!(key, Key::Delete | Key::Backspace) {
            let arrow = if key == Key::Delete {
                Key::ArrowRight
            } else {
                Key::ArrowLeft
            };
            let to = Self::destination(doc, at, arrow)?;
            let join = at.min(to);
            return Some(
                doc.plan(join..at.max(to), "")?
                    .selections(selection, join..join),
            );
        }
        if key != Key::Enter {
            return None;
        }
        let nl = line_ending(s, at);
        let Some(block) = doc
            .at(at)
            .and_then(|i| doc.blocks().get(i))
            .filter(|b| b.range.start <= at && selection.end <= b.range.end)
        else {
            return doc.plan(selection, &nl.repeat(2));
        };
        let text = &s[block.range.clone()];
        let start = s[..at].rfind('\n').map_or(0, |i| i + 1);
        let line = s[start..].split('\n').next()?.trim_end_matches('\r');
        use SourceKind::*;
        let replacement = match block.kind {
            Table => nl.into(),
            Fence => {
                let (mark, width, _) = fence(text.lines().next()?.trim_start())?;
                if at == block.range.end && start > block.range.start && closes(line, mark, width) {
                    nl.repeat(2)
                } else {
                    nl.into()
                }
            }
            List | Task | Quote => {
                let (prefix, empty) = continuation(line, block.kind)?;
                if empty {
                    return Some(
                        doc.plan(start..start + line.len(), "")?
                            .selections(selection, start..start),
                    );
                }
                format!("{nl}{prefix}")
            }
            _ => nl.repeat(2),
        };
        doc.plan(selection, &replacement)
    }
}

pub(super) fn line_ending(s: &str, at: usize) -> &'static str {
    let next = s[at..]
        .find('\n')
        .map(|i| at + i)
        .or_else(|| s[..at].rfind('\n'));
    if next.is_some_and(|i| s[..i].ends_with('\r')) {
        "\r\n"
    } else {
        "\n"
    }
}

fn continuation(line: &str, kind: SourceKind) -> Option<(String, bool)> {
    let trimmed = line.trim_start();
    let indent = &line[..line.len() - trimmed.len()];
    let mut prefix = indent.to_owned();
    if kind == SourceKind::Quote {
        let body = trimmed.trim_start_matches(['>', ' ', '\t']);
        prefix.push_str(&trimmed[..trimmed.len() - body.len()]);
        return Some((prefix, body.is_empty()));
    }
    let (number, width, _) = marker(trimmed)?;
    if let Some(n) = number {
        prefix.push_str(&(n + 1).to_string());
        prefix.push_str(&trimmed[width - 1..width]);
    } else {
        prefix.push_str(&trimmed[..width]);
    }
    let tail = &trimmed[width..];
    let mut body = tail.trim_start();
    prefix.push_str(&tail[..tail.len() - body.len()]);
    if kind == SourceKind::Task {
        prefix.push_str("[ ]");
        let tail = body.get(3..)?;
        body = tail.trim_start();
        prefix.push_str(&tail[..tail.len() - body.len()]);
    }
    Some((prefix, body.is_empty()))
}
