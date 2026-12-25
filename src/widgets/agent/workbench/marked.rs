//! Wrapped text with marked passages.
use super::super::common::{Doc, paragraph, wrapped};
use crate::{Canvas, Color, CornerRadii, Rect, UiContext, font, text::Selection};
use std::ops::Range;

/// How a passage stands out. Every look has a line, so it never depends on color alone.
#[derive(Clone, Copy, Debug)]
pub(super) struct Mark {
    pub fill: Color,
    pub line: Color,
}

/// Adds a paragraph with `marks` and returns its height. `text` must already be safe to show, so
/// that the ranges fit; at most `max_lines` lines are drawn.
#[allow(clippy::too_many_arguments)]
pub(super) fn marked(
    d: &mut Doc,
    (x, y, w): (f32, f32, f32),
    text: &str,
    size: f32,
    ink: Color,
    marks: Vec<(Range<usize>, Mark)>,
    max_lines: usize,
) -> f32 {
    if text.is_empty() {
        return 0.;
    }
    let layout = wrapped(text, size, w);
    let lines = layout.lines.len().min(max_lines);
    let h = layout
        .lines
        .get(lines.saturating_sub(1))
        .map_or(0., |l| l.bounds.bottom())
        .max(font::line_height(size));
    let r = Rect::new(x, y, w, h);
    let text = text.to_owned();
    d.draw(move |c, ctx| {
        c.push_clip(r);
        for (range, mark) in &marks {
            for (n, line) in layout.lines.iter().enumerate().take(lines) {
                // Not under the space a line ends with.
                let shown = text[line.range.clone()].trim_end().len() + line.range.start;
                let (from, to) = (range.start.max(line.range.start), range.end.min(shown));
                if from >= to {
                    continue;
                }
                let selection = Selection::new(from, to);
                for part in layout.selection_on_lines(selection, n..n + 1) {
                    paint_mark(
                        c,
                        Rect::new(r.x + part.x, r.y + part.y, part.width, part.height),
                        *mark,
                        ctx,
                    );
                }
            }
        }
        paragraph(c, r, &text, size, ink);
        c.pop_clip();
    });
    h
}

/// Number of lines `text` wraps to.
pub(super) fn line_count(text: &str, size: f32, w: f32) -> usize {
    wrapped(text, size, w).lines.len()
}

/// Where the words on line `n` begin and end from the left, without the space the line ends with.
pub(super) fn line_ends(text: &str, size: f32, w: f32, n: usize) -> (f32, f32) {
    let layout = wrapped(text, size, w);
    layout.lines.get(n).map_or((0., 0.), |line| {
        let shown = text[line.range.clone()].trim_end();
        let left = layout.line_x(n);
        let wide = font::measure_text(shown, size, crate::FontWeight::Medium).width;
        (left, left + wide)
    })
}

fn paint_mark(c: &mut Canvas<'_>, r: Rect, mark: Mark, ctx: &UiContext<'_>) {
    if r.width <= 0. {
        return;
    }
    let t = ctx.theme;
    c.fill_rounded_rect(r, CornerRadii::all(t.radii.xs * 0.5), mark.fill);
    let line = t.border_width();
    c.fill_rect(Rect::new(r.x, r.bottom() - line, r.width, line), mark.line);
}

/// Every place `needle` occurs in `text`, ignoring ASCII case.
pub(super) fn matches_in(text: &str, needle: &str) -> Vec<Range<usize>> {
    let needle = needle.trim();
    if needle.is_empty() || needle.len() > text.len() {
        return Vec::new();
    }
    let (hay, pin) = (text.to_ascii_lowercase(), needle.to_ascii_lowercase());
    // Lowercasing ASCII keeps every byte offset.
    hay.match_indices(&pin)
        .take(200)
        .map(|(i, m)| i..i + m.len())
        .collect()
}
