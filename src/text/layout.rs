//! Shared single-line and wrapped multi-line text layout built on [`crate::font`].
//!
//! One [`TextLayout`] drives measured size, caret geometry, pointer hit-testing,
//! and multi-line selection highlight rectangles so rendering and interaction never drift.

use std::ops::Range;

use crate::font::{self, FontRole, FontStyle, FontWeight};
use crate::geometry::{Point, Rect, Size};
use crate::text::TextBuffer;
use crate::text::editor::Selection;
use std::collections::BTreeMap;

/// Line wrapping strategy for [`TextLayout`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum WrapMode {
    /// Never wrap automatically; break only on explicit `\n` or `\r\n` newlines.
    #[default]
    None,
    /// Wrap at word boundaries when exceeding `max_width`, falling back to grapheme
    /// wrapping if a single word is wider than `max_width`.
    Word,
    /// Wrap at grapheme/glyph boundaries whenever adding the next grapheme exceeds `max_width`.
    Glyph,
}

/// Visual line affinity for a byte offset sitting on a soft-wrap boundary.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Affinity {
    /// Associated with the character following the offset (start of the lower wrapped line).
    #[default]
    Downstream,
    /// Associated with the character preceding the offset (end of the upper wrapped line).
    Upstream,
}

/// A UTF-8 byte offset paired with visual [`Affinity`] at soft-wrap boundaries.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct TextPosition {
    /// UTF-8 byte offset in the laid-out text (`0..=text.len()`).
    pub byte: usize,
    /// Visual line affinity when `byte` falls on a soft-wrap break.
    pub affinity: Affinity,
}

impl TextPosition {
    /// Creates a `TextPosition` with an explicit byte offset and [`Affinity`].
    #[must_use]
    pub const fn new(byte: usize, affinity: Affinity) -> Self {
        Self { byte, affinity }
    }

    /// Creates a `TextPosition` at `byte` with default [`Affinity::Downstream`].
    #[must_use]
    pub const fn at(byte: usize) -> Self {
        Self {
            byte,
            affinity: Affinity::Downstream,
        }
    }
}

/// A single visual line within a [`TextLayout`].
#[derive(Debug, Clone, PartialEq)]
pub struct TextLine {
    /// Byte range of visible text in the source string (excluding trailing `\n` or `\r\n`).
    pub range: Range<usize>,
    /// Byte offset immediately after this line's hard line terminator (`\n` / `\r\n`),
    /// or equal to `range.end` when soft-wrapped or at the end of the text.
    pub end_with_newline: usize,
    /// `true` if this line broke due to soft wrapping rather than an explicit newline or EOF.
    pub is_soft_wrapped: bool,
    /// Bounding box of this line in layout-local logical pixels.
    pub bounds: Rect,
    /// Vertical baseline coordinate relative to the top of the layout.
    pub baseline: f32,
}

/// Measured single-line or multi-line text layout.
#[derive(Debug, Clone, PartialEq)]
pub struct TextLayout {
    /// Total bounding size of all laid-out lines in logical pixels.
    pub size: Size,
    /// Laid-out visual lines in top-to-bottom order (always contains at least one line).
    pub lines: Vec<TextLine>,
    /// Font size in logical pixels used for measurement.
    pub font_size: f32,
    /// Font weight used for measurement.
    pub weight: FontWeight,
    text: String,
    // Byte offsets are line-local so an edit never requires patching every caret stop.
    stops: Vec<Vec<(usize, f32)>>,
    widths: BTreeMap<u32, usize>,
    wrap: WrapMode,
    limit: Option<f32>,
    version: Option<u64>,
    /// The [`font::generation`] measured with.
    fonts: u64,
}

/// A contiguous grapheme-aligned span of the source text with its own typography.
///
/// Pass runs to [`TextLayout::styled`] so the layout measures each span with the right weight
/// and inline padding. Runs should be ordered, non-overlapping and cover byte ranges of the
/// laid-out text; text outside every run uses the layout's base weight.
#[derive(Debug, Clone, PartialEq)]
pub struct StyleRun {
    /// UTF-8 byte range of the styled text.
    pub range: Range<usize>,
    /// Font weight for the run.
    pub weight: FontWeight,
    /// Extra horizontal space reserved at each end of the run (inline code, link targets).
    pub padding: f32,
    /// Font and slant the run is drawn with, when they differ from the text around it.
    pub font: Option<(FontRole, FontStyle)>,
}

impl StyleRun {
    /// A run covering `range` with `weight` and no padding.
    #[must_use]
    pub const fn new(range: Range<usize>, weight: FontWeight) -> Self {
        Self {
            range,
            weight,
            padding: 0.0,
            font: None,
        }
    }

    /// Measures the run in the font and slant it is drawn with, such as inline code.
    #[must_use]
    pub const fn with_font(mut self, role: FontRole, style: FontStyle) -> Self {
        self.font = Some((role, style));
        self
    }

    /// Sets the inline padding on both sides of the run.
    #[must_use]
    pub const fn with_padding(mut self, padding: f32) -> Self {
        self.padding = padding;
        self
    }
}

/// Whether a line may break after `c`: white space other than the no-break spaces.
fn breaks_after(c: char) -> bool {
    c.is_whitespace() && !matches!(c, '\u{A0}' | '\u{2007}' | '\u{202F}')
}

struct Cluster {
    range: Range<usize>,
    advance: f32,
    kern: f32,
    whitespace: bool,
}

impl TextLayout {
    /// Lays out `text` using the given typography, [`WrapMode`], and optional `max_width`.
    #[must_use]
    pub fn layout(
        text: &str,
        font_size: f32,
        weight: FontWeight,
        wrap: WrapMode,
        max_width: Option<f32>,
    ) -> Self {
        Self::styled(text, font_size, weight, wrap, max_width, &[])
    }

    /// Lays out `text` with per-span [`StyleRun`] typography, [`WrapMode`] and optional
    /// `limit` (maximum line width). The result supports the same hit-testing, caret and
    /// selection queries as [`TextLayout::layout`].
    #[must_use]
    pub fn styled(
        text: &str,
        font_size: f32,
        weight: FontWeight,
        wrap: WrapMode,
        limit: Option<f32>,
        styles: &[StyleRun],
    ) -> Self {
        let mut l = Self {
            size: Size::ZERO,
            lines: Vec::new(),
            font_size,
            weight,
            text: text.to_owned(),
            stops: Vec::new(),
            widths: BTreeMap::new(),
            wrap,
            limit,
            version: None,
            fonts: font::generation(),
        };
        l.splice(0..0, 0..text.len(), 0, styles);
        l
    }

    /// Whether the fonts changed since the text was measured: another family was selected, or a
    /// face for characters the first one lacks finished loading.
    pub(crate) fn is_outdated(&self) -> bool {
        self.fonts != font::generation()
    }

    /// Refreshes this layout from a buffer and returns the number of paragraphs shaped.
    /// A single edit invalidates only the affected paragraphs. A different source,
    /// skipped revision, or changed typography or wrapping constraint rebuilds the layout.
    pub fn update(
        &mut self,
        buffer: &TextBuffer,
        size: f32,
        weight: FontWeight,
        wrap: WrapMode,
        limit: Option<f32>,
    ) -> usize {
        if !self.is_outdated()
            && (self.font_size, self.weight, self.wrap, self.limit) == (size, weight, wrap, limit)
        {
            if self.version == Some(buffer.version) {
                return 0;
            }
            if let Some((base, removed)) = &buffer.change {
                if self.version == Some(*base) {
                    let delta = buffer.len() as isize - self.text.len() as isize;
                    let mut start = removed.start;
                    // An insertion after a bare CR can form a CRLF pair.
                    if start > 0 && self.text.as_bytes()[start - 1] == b'\r' {
                        start -= 1;
                    }
                    let mut first = self.line_index_for_position(TextPosition::at(start));
                    while first > 0 && self.lines[first - 1].is_soft_wrapped {
                        first -= 1;
                    }
                    let mut last = self.line_index_for_position(TextPosition::at(removed.end));
                    while self.lines[last].is_soft_wrapped {
                        last += 1;
                    }
                    let affected = self.lines[first].range.start
                        ..self.lines[last]
                            .end_with_newline
                            .saturating_add_signed(delta);
                    let inserted =
                        buffer.slice(removed.start..removed.end.saturating_add_signed(delta));
                    self.text.replace_range(removed.clone(), &inserted);
                    self.version = Some(buffer.version);
                    return self.splice(first..last + 1, affected, delta, &[]);
                }
            }
        }
        *self = Self::layout(buffer.text(), size, weight, wrap, limit);
        self.version = Some(buffer.version);
        self.lines.iter().filter(|l| !l.is_soft_wrapped).count()
    }

    fn splice(
        &mut self,
        old: Range<usize>,
        bytes: Range<usize>,
        delta: isize,
        styles: &[StyleRun],
    ) -> usize {
        let lh = font::line_height(self.font_size).max(1.);
        let baseline = ((lh + self.font_size * 0.72) * 0.5).clamp(0., lh);
        let mut paragraphs = split_paragraphs(&self.text[bytes.clone()]);
        if old.end < self.lines.len() {
            paragraphs.pop();
        }
        let count = paragraphs.len();
        let mut lines = vec![];
        let mut stops = vec![];
        let mut clusters = vec![];
        for para in paragraphs {
            let start = para.range.start + bytes.start;
            let end = para.range.end + bytes.start;
            clusters.clear();
            let mut at = start;
            let mut style = styles.partition_point(|s| s.range.end <= start);
            while at < end {
                let span = styles.get(style);
                let until = span.map_or(end, |s| end.min(s.range.end));
                let (text, weight) = (
                    &self.text[at..until],
                    span.map_or(self.weight, |s| s.weight),
                );
                let run = match span.and_then(|s| s.font) {
                    Some((role, slant)) => {
                        font::shape_run_styled(text, self.font_size, weight, role, slant)
                    }
                    None => font::shape_run(text, self.font_size, weight),
                };
                for group in run.glyphs.chunk_by(|a, b| a.cluster == b.cluster) {
                    let r = &group[0].cluster;
                    let range = at + r.start..at + r.end;
                    let padding = span.map_or(0., |s| s.padding);
                    let mut advance = group.iter().map(|g| g.advance).sum::<f32>();
                    if range.start == at {
                        advance += padding;
                    }
                    if range.end == until {
                        advance += padding;
                    }
                    clusters.push(Cluster {
                        whitespace: self.text[range.clone()].starts_with(breaks_after),
                        range,
                        advance,
                        kern: group[0].offset.x,
                    });
                }
                at = until;
                style += 1;
            }
            let mut i = 0;
            loop {
                let mut j = i;
                let mut width = 0.;
                let mut word_break = i;
                let mut row = vec![(0, 0.)];
                let line_start = clusters.get(i).map_or(start, |c| c.range.start);
                while let Some(c) = clusters.get(j) {
                    let mut next = width
                        + (if i == j {
                            c.advance - c.kern
                        } else {
                            c.advance
                        });
                    // Spaces that do not fit hang at the end of the line they follow, so the
                    // next line starts with a word.
                    let hangs = self.wrap == WrapMode::Word && c.whitespace && j > i;
                    if let (true, Some(max)) = (hangs, self.limit) {
                        next = next.min(max.max(width));
                    }
                    if j > i
                        && !hangs
                        && self.wrap != WrapMode::None
                        && self.limit.is_some_and(|max| next > max)
                    {
                        if self.wrap == WrapMode::Word && word_break > i {
                            j = word_break;
                            row.truncate(j - i + 1);
                            width = row[j - i].1;
                        }
                        break;
                    }
                    width = next;
                    row.push((c.range.end - line_start, width));
                    j += 1;
                    if c.whitespace {
                        word_break = j;
                    }
                }
                let soft = j < clusters.len();
                let line_end = clusters.get(j).map_or(end, |c| c.range.start);
                let y = (old.start + lines.len()) as f32 * lh;
                lines.push(TextLine {
                    range: line_start..line_end,
                    end_with_newline: if soft {
                        line_end
                    } else {
                        bytes.start + para.end_with_newline
                    },
                    is_soft_wrapped: soft,
                    bounds: Rect::new(0., y, width, lh),
                    baseline: y + baseline,
                });
                stops.push(row);
                *self.widths.entry(width.to_bits()).or_default() += 1;
                if !soft {
                    break;
                }
                i = j;
            }
        }
        for line in &self.lines[old.clone()] {
            let key = line.bounds.width.to_bits();
            if let Some(n) = self.widths.get_mut(&key) {
                *n -= 1;
                if *n == 0 {
                    self.widths.remove(&key);
                }
            }
        }
        let suffix = old.start + lines.len();
        let moved = suffix != old.end || delta != 0;
        self.lines.splice(old.clone(), lines);
        self.stops.splice(old, stops);
        if moved {
            for (i, line) in self.lines[suffix..].iter_mut().enumerate() {
                line.range.start = line.range.start.saturating_add_signed(delta);
                line.range.end = line.range.end.saturating_add_signed(delta);
                line.end_with_newline = line.end_with_newline.saturating_add_signed(delta);
                line.bounds.y = (suffix + i) as f32 * lh;
                line.baseline = line.bounds.y + baseline;
            }
        }
        self.size = Size::new(
            self.widths
                .last_key_value()
                .map_or(0., |(&w, _)| f32::from_bits(w)),
            self.lines.len() as f32 * lh,
        );
        count
    }

    /// Visual lines intersecting the half-open layout-local vertical interval.
    #[must_use]
    pub fn visible_lines(&self, top: f32, bottom: f32) -> Range<usize> {
        let first = self.lines.partition_point(|l| l.bounds.bottom() <= top);
        first
            ..self
                .lines
                .partition_point(|l| l.bounds.y < bottom)
                .max(first)
    }

    /// Convenience constructor for unwrapped text (`WrapMode::None`, breaking only on `\n`/`\r\n`).
    #[must_use]
    pub fn single_line(text: &str, font_size: f32, weight: FontWeight) -> Self {
        Self::layout(text, font_size, weight, WrapMode::None, None)
    }

    /// Convenience constructor for word-wrapped multi-line text constrained to `max_width`.
    #[must_use]
    pub fn wrapped(text: &str, font_size: f32, weight: FontWeight, max_width: f32) -> Self {
        Self::layout(text, font_size, weight, WrapMode::Word, Some(max_width))
    }

    /// Returns the full source text laid out by this `TextLayout`.
    #[must_use]
    pub fn text(&self) -> &str {
        &self.text
    }

    /// Returns the visible text slice for visual line `line_index`, or `""` if out of bounds.
    ///
    /// Word wrapping lets the spaces that end a line hang past its width. They are left out here,
    /// so the slice fits the wrap width and can be measured, centred or drawn as it is. The
    /// line's `range` still covers them.
    #[must_use]
    pub fn line_text(&self, line_index: usize) -> &str {
        let Some(line) = self.lines.get(line_index) else {
            return "";
        };
        let text = &self.text[line.range.clone()];
        if self.wrap == WrapMode::Word && self.limit.is_some() {
            text.trim_end_matches(breaks_after)
        } else {
            text
        }
    }

    /// Maps a layout-local `point` to the nearest valid [`TextPosition`] on a grapheme boundary.
    #[must_use]
    pub fn hit_test(&self, point: Point) -> TextPosition {
        let lh = font::line_height(self.font_size).max(1.0);
        let line_idx = if point.y <= 0.0 {
            0
        } else {
            ((point.y / lh).floor() as usize).min(self.lines.len().saturating_sub(1))
        };

        let Some(line) = self.lines.get(line_idx) else {
            return TextPosition::at(0);
        };
        let row = &self.stops[line_idx];
        let mut lo = 0;
        let mut hi = row.len() - 1;
        while lo < hi {
            let mid = (lo + hi) / 2;
            if point.x < (row[mid].1 + row[mid + 1].1) * 0.5 {
                hi = mid;
            } else {
                lo = mid + 1;
            }
        }
        let local_byte = row[lo].0;
        let byte = line.range.start + local_byte;
        let affinity = if local_byte == line.range.len() && line.is_soft_wrapped {
            Affinity::Upstream
        } else {
            Affinity::Downstream
        };
        TextPosition::new(byte, affinity)
    }

    /// Computes the vertical caret rectangle for `pos` with width `caret_width`.
    #[must_use]
    pub fn caret_rect(&self, pos: TextPosition, caret_width: f32) -> Rect {
        let byte = pos.byte;
        let line_idx = self.line_index_for_position(TextPosition::new(byte, pos.affinity));
        let Some(line) = self.lines.get(line_idx) else {
            return Rect::new(
                0.0,
                0.0,
                caret_width.max(0.0),
                font::line_height(self.font_size),
            );
        };
        let x = self.x_for_byte(line_idx, byte);
        Rect::new(x, line.bounds.y, caret_width.max(0.0), line.bounds.height)
    }

    /// Tells a touch surface where the ends of `selection` are, for the handles a finger drags.
    /// `origin` is where this layout starts in the window.
    pub(crate) fn mark(
        &self,
        selection: Selection,
        origin: crate::Point,
        clip: Rect,
        editable: bool,
    ) {
        use crate::input::marks::{Marks, report, wanted};
        if !wanted() {
            return;
        }
        let at = |pos| {
            let r = self.caret_rect(TextPosition::at(pos), 0.);
            Rect::new(origin.x + r.x, origin.y + r.y, 0., r.height)
        };
        report(Marks {
            anchor: at(selection.anchor),
            head: at(selection.head),
            clip,
            editable,
        });
    }

    /// Computes selection highlight rectangles for `selection` across one or more visual lines.
    ///
    /// Returns an empty `Vec` when `selection` is collapsed.
    #[must_use]
    pub fn selection_rects(&self, selection: Selection) -> Vec<Rect> {
        self.selection_on_lines(selection, 0..self.lines.len())
    }

    /// Like [`Self::selection_rects`] but only considers the visual lines in `visible`
    /// (indices into [`Self::lines`]), so a long document costs O(visible lines).
    #[must_use]
    pub fn selection_on_lines(&self, selection: Selection, visible: Range<usize>) -> Vec<Rect> {
        let start = selection.start();
        let end = selection.end();
        if start >= end {
            return Vec::new();
        }

        let newline_highlight_w = font::measure_text(" ", self.font_size, self.weight)
            .width
            .max(4.0);
        let mut rects = Vec::new();

        let first = visible
            .start
            .max(self.line_index_for_position(TextPosition::at(start)));
        for i in first..visible.end {
            let line = &self.lines[i];
            let l_start = line.range.start;
            let l_end = line.range.end;
            let l_end_nl = line.end_with_newline;

            if end <= l_start {
                break;
            }
            if start >= l_end_nl {
                continue;
            }

            let sel_start = start.max(l_start).min(l_end);
            let sel_end = end.min(l_end).max(sel_start);

            let x0 = self.x_for_byte(i, sel_start);
            let mut x1 = self.x_for_byte(i, sel_end);

            // Include a visible width when the selection crosses a hard line break
            // (which also highlights empty selected lines).
            if l_end_nl > l_end && end >= l_end_nl {
                x1 += newline_highlight_w;
            }

            if x1 > x0 {
                rects.push(Rect::new(x0, line.bounds.y, x1 - x0, line.bounds.height));
            }
        }

        rects
    }

    /// Returns the 0-based `(visual_line, grapheme_column)` for `byte_offset`
    /// using [`Affinity::Downstream`].
    #[must_use]
    pub fn line_and_column(&self, byte_offset: usize) -> (usize, usize) {
        self.line_and_column_for_position(TextPosition::at(byte_offset))
    }

    /// Returns the 0-based `(visual_line, grapheme_column)` for `pos` honoring [`Affinity`].
    #[must_use]
    pub fn line_and_column_for_position(&self, pos: TextPosition) -> (usize, usize) {
        let i = self.line_index_for_position(pos);
        (i, self.column(i, pos.byte))
    }

    fn column(&self, i: usize, byte: usize) -> usize {
        let local = byte.saturating_sub(self.lines[i].range.start);
        self.stops[i]
            .partition_point(|&(b, _)| b <= local)
            .saturating_sub(1)
    }

    /// Horizontal offset, from the line origin, of byte `byte` on visual line `line`.
    /// Panics if `line` is out of range of [`Self::lines`].
    #[must_use]
    pub fn x_for_byte(&self, i: usize, byte: usize) -> f32 {
        self.stops[i][self.column(i, byte)].1
    }

    /// Index of the visual line that holds `pos`, honoring [`Affinity`] at soft wraps.
    #[must_use]
    pub fn line_index_for_position(&self, pos: TextPosition) -> usize {
        let idx = self
            .lines
            .partition_point(|l| l.range.start <= pos.byte)
            .saturating_sub(1);
        if pos.affinity == Affinity::Upstream
            && idx > 0
            && self.lines[idx - 1].is_soft_wrapped
            && self.lines[idx].range.start == pos.byte
        {
            idx - 1
        } else {
            idx
        }
    }
}

struct Paragraph {
    range: Range<usize>,
    end_with_newline: usize,
}

fn split_paragraphs(text: &str) -> Vec<Paragraph> {
    let bytes = text.as_bytes();
    let mut paragraphs = Vec::new();
    let mut start = 0;
    let mut i = 0;

    while i < bytes.len() {
        if bytes[i] == b'\n' {
            paragraphs.push(Paragraph {
                range: start..i,
                end_with_newline: i + 1,
            });
            i += 1;
            start = i;
        } else if bytes[i] == b'\r' {
            let nl_end = if i + 1 < bytes.len() && bytes[i + 1] == b'\n' {
                i + 2
            } else {
                i + 1
            };
            paragraphs.push(Paragraph {
                range: start..i,
                end_with_newline: nl_end,
            });
            i = nl_end;
            start = i;
        } else {
            i += 1;
        }
    }

    // Always include the final paragraph (including empty trailing line after `\n`).
    paragraphs.push(Paragraph {
        range: start..bytes.len(),
        end_with_newline: bytes.len(),
    });
    paragraphs
}
