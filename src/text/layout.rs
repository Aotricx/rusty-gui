//! Shared single-line and wrapped multi-line text layout built on [`crate::font`].
//!
//! One [`TextLayout`] drives measured size, caret geometry, pointer hit-testing,
//! and multi-line selection highlight rectangles so rendering and interaction never drift.

use std::borrow::Cow;
use std::ops::Range;

use crate::font::{self, FontRole, FontStyle, FontWeight};
use crate::geometry::{Point, Rect, Size};
use crate::text::TextBuffer;
use crate::text::bidi::{self, Direction, Paragraph as Bidi};
use crate::text::editor::Selection;
use std::collections::BTreeMap;

/// A box made as wide as its text comes back a hair narrower from adding its padding and its place.
/// Without this room a browser that measures in fine fractions, as Firefox does, sends the last
/// word to a line nobody sees.
pub(crate) const HAIR: f32 = 0.02;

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

/// Which of its two neighbours a byte offset belongs to where they do not stand together: at a
/// soft wrap, and where text from left to right meets text from right to left.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Affinity {
    /// Associated with the character following the offset (start of the lower wrapped line, or the
    /// edge where that character begins).
    #[default]
    Downstream,
    /// Associated with the character preceding the offset (end of the upper wrapped line, or the
    /// edge where that character ends).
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
    /// Bounding box of this line in layout-local logical pixels. It begins at zero, except for a
    /// line from right to left after [`TextLayout::align_to`].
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
    /// Lines whose letters stand in another order than they are read.
    mixed: Vec<Option<Box<MixedLine>>>,
    /// The width whose right edge lines from right to left end at.
    align: Option<f32>,
    /// The side an empty text starts from.
    side: Direction,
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

#[derive(Default)]
struct NewLines {
    lines: Vec<TextLine>,
    stops: Vec<Vec<(usize, f32)>>,
    mixed: Vec<Option<Box<MixedLine>>>,
}

struct Cluster {
    range: Range<usize>,
    advance: f32,
    kern: f32,
    whitespace: bool,
}

/// Where the letters of a line stand that has some from right to left.
#[derive(Debug, Clone, PartialEq)]
struct MixedLine {
    direction: Direction,
    /// In the order they are read.
    letters: Vec<Place>,
    /// Indices of `letters` from left to right.
    order: Vec<usize>,
    /// Where the line begins that is seen, which is behind the white space at its end when it runs
    /// from right to left.
    seen: f32,
}

/// A letter with its marks on a [`MixedLine`].
#[derive(Debug, Clone, Copy, PartialEq)]
struct Place {
    /// Bytes from the start of the line.
    start: usize,
    end: usize,
    x: f32,
    width: f32,
    level: u8,
}

impl Place {
    fn is_rtl(&self) -> bool {
        self.level % 2 == 1
    }
    /// The edge where it begins to be read.
    fn leading(&self) -> f32 {
        self.x + if self.is_rtl() { self.width } else { 0. }
    }
    /// The edge where the reader leaves it.
    fn trailing(&self) -> f32 {
        self.x + if self.is_rtl() { 0. } else { self.width }
    }
}

impl MixedLine {
    /// `row` holds the byte behind each letter with the width of the line up to there.
    fn new(bidi: &Bidi, text: &str, line: Range<usize>, row: &[(usize, f32)], hangs: bool) -> Self {
        let runs = bidi.runs(text, line.clone());
        let mut letters: Vec<Place> = row
            .windows(2)
            .map(|w| Place {
                start: w[0].0,
                end: w[1].0,
                x: 0.,
                width: w[1].1 - w[0].1,
                level: 0,
            })
            .collect();
        let mut order = Vec::with_capacity(letters.len());
        let mut pen = 0.;
        for run in &runs {
            let at = |byte: usize| letters.partition_point(|l| l.start + line.start < byte);
            let range = at(run.range.start)..at(run.range.end);
            let from = order.len();
            order.extend(range);
            if run.is_rtl() {
                order[from..].reverse();
            }
            for &i in &order[from..] {
                let letter = &mut letters[i];
                letter.level = run.level;
                letter.x = pen;
                pen += letter.width;
            }
        }
        let direction = bidi.direction();
        let shown = text[line.clone()].trim_end_matches(breaks_after).len();
        let seen = if hangs && direction.is_rtl() {
            let hanging = letters.iter().rev().take_while(|l| l.start >= shown);
            hanging.map(|l| l.width).sum()
        } else {
            0.
        };
        Self {
            direction,
            letters,
            order,
            seen,
        }
    }

    fn empty(direction: Direction) -> Self {
        Self {
            direction,
            letters: Vec::new(),
            order: Vec::new(),
            seen: 0.,
        }
    }

    fn width(&self) -> f32 {
        self.letters.iter().map(|l| l.width).sum()
    }

    /// The letter that begins at `byte` or holds it.
    fn letter(&self, byte: usize) -> Option<&Place> {
        let at = self.letters.partition_point(|l| l.end <= byte);
        self.letters.get(at)
    }

    /// Where a caret stands at `byte`.
    fn caret(&self, byte: usize, affinity: Affinity) -> f32 {
        let before = byte.checked_sub(1).and_then(|b| self.letter(b));
        match (self.letter(byte), before) {
            (Some(next), before) => match before.filter(|_| affinity == Affinity::Upstream) {
                Some(before) => before.trailing(),
                None => next.leading(),
            },
            (None, Some(before)) if affinity == Affinity::Upstream => before.trailing(),
            // The end of the line, on the side it runs to.
            _ if self.direction.is_rtl() => 0.,
            _ => self.width(),
        }
    }

    /// The spans that `range`, bytes from the start of the line, covers from left to right, each
    /// with the letters it holds.
    fn spans(&self, range: Range<usize>) -> Vec<Span> {
        let mut spans: Vec<Span> = Vec::new();
        for &i in &self.order {
            let letter = &self.letters[i];
            if letter.start >= range.end || letter.end <= range.start {
                continue;
            }
            match spans.last_mut() {
                Some(span)
                    if span.level == letter.level
                        && (span.bytes.end == letter.start || letter.end == span.bytes.start) =>
                {
                    span.bytes.start = span.bytes.start.min(letter.start);
                    span.bytes.end = span.bytes.end.max(letter.end);
                    span.width += letter.width;
                }
                _ => spans.push(Span {
                    bytes: letter.start..letter.end,
                    x: letter.x,
                    width: letter.width,
                    level: letter.level,
                }),
            }
        }
        spans
    }
}

struct Span {
    bytes: Range<usize>,
    x: f32,
    width: f32,
    level: u8,
}

/// Part of a line that is drawn at one place; see [`TextLayout::pieces`].
#[derive(Debug, Clone, PartialEq)]
pub struct TextPiece<'a> {
    /// What to draw. It is the text of `range`, with invisible characters added where it would
    /// not run or join as in the line when it stands alone.
    pub text: Cow<'a, str>,
    /// Bytes of the laid-out text.
    pub range: Range<usize>,
    /// Left edge from the origin of the layout.
    pub x: f32,
    /// Width in logical pixels.
    pub width: f32,
    /// Whether it reads from right to left.
    pub rtl: bool,
}

impl TextPiece<'_> {
    /// How far right of the edge the letters begin when the piece is of a [`StyleRun`] over `run`
    /// with `padding`: zero when the end with that room is not in the piece.
    #[must_use]
    pub fn inset(&self, run: &Range<usize>, padding: f32) -> f32 {
        let begins = if self.rtl {
            self.range.end == run.end
        } else {
            self.range.start == run.start
        };
        if begins { padding } else { 0. }
    }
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
            mixed: Vec::new(),
            align: None,
            side: Direction::LeftToRight,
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
                    let start = self.before_line_end(removed.start);
                    let inserted =
                        buffer.slice(removed.start..removed.end.saturating_add_signed(delta));
                    self.text.replace_range(removed.clone(), &inserted);
                    self.version = Some(buffer.version);
                    let rtl = bidi::has_rtl(&inserted);
                    if let Some(count) = self.reflow(start..removed.end, delta, rtl, &[]) {
                        return count;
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
                    return self.splice(first..last + 1, affected, delta, &[]);
                }
            }
        }
        let (align, side) = (self.align, self.side);
        *self = Self::layout(buffer.text(), size, weight, wrap, limit);
        self.side = side;
        if let Some(width) = align {
            self.align_to(width);
        }
        self.version = Some(buffer.version);
        self.lines.iter().filter(|l| !l.is_soft_wrapped).count()
    }

    /// Takes over `text`, which differs from the text before only in the bytes `old`, also in its
    /// `styles`. Returns `false` when it has to be laid out from the start.
    pub(crate) fn change(&mut self, text: &str, old: Range<usize>, styles: &[StyleRun]) -> bool {
        if self.is_outdated() {
            return false;
        }
        let delta = text.len() as isize - self.text.len() as isize;
        let start = self.before_line_end(old.start);
        let new = &text[old.start..old.end.saturating_add_signed(delta)];
        let rtl = bidi::has_rtl(new);
        self.text.replace_range(old.clone(), new);
        self.version = None;
        self.reflow(start..old.end, delta, rtl, styles).is_some()
    }

    /// An insertion after a bare CR can form a CRLF pair.
    fn before_line_end(&self, at: usize) -> usize {
        at - usize::from(at > 0 && self.text.as_bytes()[at - 1] == b'\r')
    }

    /// Lays out only the lines around a change of `old` bytes, which is in `text` already, and
    /// returns the number of paragraphs it touched. The lines behind it are kept from the first
    /// one that begins where one began before. `None` where a direction has to be known from the
    /// whole paragraph.
    fn reflow(
        &mut self,
        old: Range<usize>,
        delta: isize,
        rtl: bool,
        styles: &[StyleRun],
    ) -> Option<usize> {
        let mut first = self.line_index_for_position(TextPosition::at(old.start));
        let until = self.line_index_for_position(TextPosition::at(old.end));
        if rtl || self.mixed[first..=until].iter().any(Option::is_some) {
            return None;
        }
        // The line before can take in a word that became shorter, and a word that is longer than
        // its line reaches back one more.
        for _ in 0..2 {
            if first > 0 && self.lines[first - 1].is_soft_wrapped {
                first -= 1;
            }
        }
        let start = self.lines[first].range.start;
        let changed = old.end.saturating_add_signed(delta);
        let mut more = 4;
        loop {
            let mut last = until;
            while self.lines[last].is_soft_wrapped && last < until + more {
                last += 1;
            }
            let cut = self.lines[last].is_soft_wrapped;
            let end = self.lines[last].end_with_newline;
            let bytes = start..end.saturating_add_signed(delta);
            let mut paragraphs = split_paragraphs(&self.text[bytes.clone()]);
            if !cut && last + 1 < self.lines.len() {
                paragraphs.pop();
            }
            let count = paragraphs.len();
            let mut new = NewLines::default();
            let mut clusters = Vec::new();
            let mut kept = (!cut).then_some(last + 1);
            for (i, para) in paragraphs.iter().enumerate() {
                let text = start + para.range.start..start + para.range.end;
                clusters.clear();
                let open = (
                    i == 0 && first > 0 && self.lines[first - 1].is_soft_wrapped,
                    cut && i + 1 == count,
                );
                self.measure_plain(text.clone(), open, styles, &mut clusters);
                let known = |at: usize| {
                    let before = at.checked_add_signed(-delta).filter(|_| at > changed)?;
                    let lines = &self.lines[first..=last];
                    let found = lines.binary_search_by_key(&before, |l| l.range.start);
                    found.ok().map(|found| first + found)
                };
                let newline = start + para.end_with_newline;
                if let Some(at) = self.break_lines(&clusters, None, text, newline, &mut new, known)
                {
                    kept = Some(at);
                    break;
                }
            }
            if let Some(kept) = kept {
                self.replace_lines(first..kept, new, delta);
                return Some(count);
            }
            more *= 4;
        }
    }

    fn splice(
        &mut self,
        old: Range<usize>,
        bytes: Range<usize>,
        delta: isize,
        styles: &[StyleRun],
    ) -> usize {
        let mut paragraphs = split_paragraphs(&self.text[bytes.clone()]);
        if old.end < self.lines.len() {
            paragraphs.pop();
        }
        let count = paragraphs.len();
        let mut new = NewLines::default();
        let mut clusters = vec![];
        for para in paragraphs {
            let text = para.range.start + bytes.start..para.range.end + bytes.start;
            clusters.clear();
            let bidi = bidi::has_rtl(&self.text[text.clone()])
                .then(|| Bidi::new(&self.text[text.clone()], None));
            match &bidi {
                Some(bidi) => self.measure_mixed(bidi, text.clone(), styles, &mut clusters),
                None => self.measure_plain(text.clone(), (false, false), styles, &mut clusters),
            }
            let newline = bytes.start + para.end_with_newline;
            self.break_lines(&clusters, bidi.as_ref(), text, newline, &mut new, |_| None);
        }
        self.replace_lines(old, new, delta);
        count
    }

    /// Breaks the letters of the paragraph `text` into lines. It stops where a line begins that is
    /// `known` from before, and returns that line.
    fn break_lines(
        &self,
        clusters: &[Cluster],
        bidi: Option<&Bidi>,
        text: Range<usize>,
        newline: usize,
        new: &mut NewLines,
        known: impl Fn(usize) -> Option<usize>,
    ) -> Option<usize> {
        let Range { start, end } = text;
        let mut i = 0;
        loop {
            let mut j = i;
            let mut width = 0.;
            let mut word_break = i;
            let mut row = vec![(0, 0.)];
            let line_start = clusters.get(i).map_or(start, |c| c.range.start);
            if let Some(line) = known(line_start) {
                return Some(line);
            }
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
                    && self.limit.is_some_and(|max| next > max + HAIR)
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
            new.lines.push(TextLine {
                range: line_start..line_end,
                end_with_newline: if soft { line_end } else { newline },
                is_soft_wrapped: soft,
                bounds: Rect::new(0., 0., width, 0.),
                baseline: 0.,
            });
            new.mixed.push(bidi.map(|bidi| {
                let line = line_start - start..line_end - start;
                let hangs = self.wrap == WrapMode::Word && self.limit.is_some();
                let text = &self.text[start..end];
                Box::new(MixedLine::new(bidi, text, line, &row, hangs))
            }));
            new.stops.push(row);
            if !soft {
                return None;
            }
            i = j;
        }
    }

    /// Puts `new` in the place of the lines `old` and moves those behind them by `delta` bytes.
    fn replace_lines(&mut self, old: Range<usize>, new: NewLines, delta: isize) {
        let lh = font::line_height(self.font_size).max(1.);
        let baseline = ((lh + self.font_size * 0.72) * 0.5).clamp(0., lh);
        for line in &new.lines {
            *self.widths.entry(line.bounds.width.to_bits()).or_default() += 1;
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
        let suffix = old.start + new.lines.len();
        let moved = suffix != old.end || delta != 0;
        self.lines.splice(old.clone(), new.lines);
        self.stops.splice(old.clone(), new.stops);
        self.mixed.splice(old.clone(), new.mixed);
        self.place_lines(old.start..suffix);
        let below = if moved { self.lines.len() } else { suffix };
        for (i, line) in self.lines[..below].iter_mut().enumerate().skip(old.start) {
            if i >= suffix {
                line.range.start = line.range.start.saturating_add_signed(delta);
                line.range.end = line.range.end.saturating_add_signed(delta);
                line.end_with_newline = line.end_with_newline.saturating_add_signed(delta);
            }
            line.bounds.y = i as f32 * lh;
            line.bounds.height = lh;
            line.baseline = line.bounds.y + baseline;
        }
        self.size = Size::new(
            self.widths
                .last_key_value()
                .map_or(0., |(&w, _)| f32::from_bits(w)),
            self.lines.len() as f32 * lh,
        );
    }

    /// The letters of a paragraph that has none from right to left. `open` says whether it goes on
    /// before and behind the range.
    fn measure_plain(
        &self,
        Range { start, end }: Range<usize>,
        open: (bool, bool),
        styles: &[StyleRun],
        clusters: &mut Vec<Cluster>,
    ) {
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
                Some((role, slant)) => font::with_text_style(role, slant, || {
                    font::shared_run(text, self.font_size, weight)
                }),
                None => font::shared_run(text, self.font_size, weight),
            };
            for group in run.glyphs.chunk_by(|a, b| a.cluster == b.cluster) {
                let r = &group[0].cluster;
                let range = at + r.start..at + r.end;
                let mut advance = group.iter().map(|g| g.advance).sum::<f32>();
                if let Some(s) = span {
                    let cut = open.0 && at == start && s.range.start < at;
                    if range.start == at && !cut {
                        advance += s.padding;
                    }
                    let cut = open.1 && until == end && s.range.end > until;
                    if range.end == until && !cut {
                        advance += s.padding;
                    }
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
    }

    /// The letters of a paragraph that has some from right to left, in the order they are read.
    fn measure_mixed(
        &self,
        bidi: &Bidi,
        paragraph: Range<usize>,
        styles: &[StyleRun],
        clusters: &mut Vec<Cluster>,
    ) {
        let text = &self.text[paragraph.clone()];
        let from = paragraph.start;
        let mut glyphs = Vec::new();
        let mut style = styles.partition_point(|s| s.range.end <= from);
        for part in bidi.parts(text) {
            let mut at = part.range.start;
            while at < part.range.end {
                while styles.get(style).is_some_and(|s| s.range.end <= from + at) {
                    style += 1;
                }
                let span = styles.get(style);
                let until = span.map_or(part.range.end, |s| part.range.end.min(s.range.end - from));
                let weight = span.map_or(self.weight, |s| s.weight);
                let rtl = part.is_rtl();
                let shape = |glyphs: &mut Vec<_>| {
                    font::mixed::shape_part(text, at..until, rtl, self.font_size, weight, glyphs)
                };
                glyphs.clear();
                match span.and_then(|s| s.font) {
                    Some((role, slant)) => {
                        font::with_text_style(role, slant, || shape(&mut glyphs))
                    }
                    None => shape(&mut glyphs),
                };
                let first = clusters.len();
                for group in glyphs.chunk_by(|a, b| a.cluster == b.cluster) {
                    let own = &group[0].cluster;
                    let range = from + own.start..from + own.end;
                    let mut advance = group.iter().map(|g| g.advance).sum::<f32>();
                    if let Some(s) = span {
                        if range.start == s.range.start {
                            advance += s.padding;
                        }
                        if range.end == s.range.end {
                            advance += s.padding;
                        }
                    }
                    clusters.push(Cluster {
                        whitespace: self.text[range.clone()].starts_with(breaks_after),
                        range,
                        advance,
                        kern: 0.,
                    });
                }
                if rtl {
                    clusters[first..].reverse();
                }
                at = until;
            }
        }
    }

    /// Makes lines that run from right to left end at the right edge of a box of `width`, also
    /// after later calls of [`Self::update`]. All positions of the layout follow, and a line that
    /// is wider begins left of zero. Other lines, and every line until this is called, begin at
    /// zero.
    pub fn align_to(&mut self, width: f32) {
        if self.align != Some(width) {
            self.align = Some(width);
            self.place_lines(0..self.lines.len());
        }
    }

    /// The side an empty text starts from, once lines are [aligned](Self::align_to).
    pub(crate) fn begin_from(&mut self, side: Direction) {
        if self.side != side {
            self.side = side;
            self.place_lines(0..self.lines.len());
        }
    }

    /// [`Self::align_to`] the width the text was wrapped to, for text that fills a column.
    #[must_use]
    pub fn aligned(mut self) -> Self {
        if let Some(width) = self.limit {
            self.align_to(width);
        }
        self
    }

    fn place_lines(&mut self, which: Range<usize>) {
        let Some(width) = self.align else { return };
        for i in which.start..self.lines.len() {
            let line = &mut self.lines[i];
            if line.range.is_empty() {
                // An empty line goes on like the one before it, so that the caret does not jump
                // with the first letter typed there.
                let rtl = match i.checked_sub(1).map(|i| self.mixed[i].as_ref()) {
                    Some(before) => before.is_some_and(|m| m.direction.is_rtl()),
                    None => self.side.is_rtl(),
                };
                self.mixed[i] = rtl.then(|| Box::new(MixedLine::empty(Direction::RightToLeft)));
                line.bounds.x = 0.;
            } else if i >= which.end {
                break;
            }
            if self.mixed[i].as_ref().is_some_and(|m| m.direction.is_rtl()) {
                line.bounds.x = width - line.bounds.width;
            }
        }
    }

    /// Whether any line has letters from right to left.
    #[must_use]
    pub fn has_rtl(&self) -> bool {
        self.mixed.iter().any(Option::is_some)
    }

    /// Whether a visual line has letters from right to left.
    pub(crate) fn is_mixed(&self, line: usize) -> bool {
        self.mixed.get(line).is_some_and(Option::is_some)
    }

    /// The side the paragraph of a visual line starts from.
    #[must_use]
    pub fn line_direction(&self, line: usize) -> Direction {
        let mixed = self.mixed.get(line).and_then(Option::as_ref);
        mixed.map_or(Direction::LeftToRight, |m| m.direction)
    }

    /// Where [`Self::line_text`] of a visual line begins to be drawn: zero, unless the line runs
    /// from right to left.
    #[must_use]
    pub fn line_x(&self, line: usize) -> f32 {
        let seen = self.mixed.get(line).and_then(Option::as_ref);
        seen.map_or(0., |m| m.seen) + self.lines.get(line).map_or(0., |l| l.bounds.x)
    }

    /// The parts that `range` has on visual line `line`, from left to right. Each is drawn, filled
    /// and underlined on its own, because a range of bytes can stand in several places where text
    /// from left to right meets text from right to left. In other text there is one part, and the
    /// text of it is the slice itself. An endpoint inside a UTF-8 character expands
    /// to include the whole grapheme.
    #[must_use]
    pub fn pieces(&self, line: usize, range: Range<usize>) -> Vec<TextPiece<'_>> {
        let Some(row) = self.lines.get(line) else {
            return Vec::new();
        };
        let range = range.start.max(row.range.start)..range.end.min(row.range.end);
        if range.start >= range.end {
            return Vec::new();
        }
        let mut range = range;
        if !self.text.is_char_boundary(range.start) {
            range.start = row.range.start + self.stops[line][self.column(line, range.start)].0;
        }
        if !self.text.is_char_boundary(range.end) {
            range.end = row.range.start + self.stops[line][self.column(line, range.end) + 1].0;
        }
        let Some(mixed) = &self.mixed[line] else {
            let x = self.x_for_byte(line, range.start);
            return vec![TextPiece {
                text: Cow::Borrowed(&self.text[range.clone()]),
                x,
                width: self.x_for_byte(line, range.end) - x,
                rtl: false,
                range,
            }];
        };
        let from = row.range.start;
        mixed
            .spans(range.start - from..range.end - from)
            .into_iter()
            .map(|span| {
                let range = from + span.bytes.start..from + span.bytes.end;
                let rtl = span.level % 2 == 1;
                TextPiece {
                    text: bidi::alone(&self.text, range.clone(), rtl),
                    range,
                    x: row.bounds.x + span.x,
                    width: span.width,
                    rtl,
                }
            })
            .collect()
    }

    /// The byte up to which the text of the first line fits in `room`.
    pub(crate) fn fitting(&self, room: f32) -> usize {
        let row = &self.stops[0];
        let count = row.partition_point(|&(_, width)| width <= room);
        row[count.saturating_sub(1)].0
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
        if let Some(mixed) = &self.mixed[line_idx] {
            let x = point.x - line.bounds.x;
            let letters = &mixed.letters;
            let last = mixed.order.len().saturating_sub(1);
            let at = mixed
                .order
                .partition_point(|&i| letters[i].x + letters[i].width <= x)
                .min(last);
            let Some(letter) = mixed.order.get(at).map(|&i| letters[i]) else {
                return TextPosition::at(line.range.start);
            };
            let left = x < letter.x + letter.width * 0.5;
            let (byte, affinity) = if left == letter.is_rtl() {
                (letter.end, Affinity::Upstream)
            } else {
                (letter.start, Affinity::Downstream)
            };
            return self.settled(line_idx, line.range.start + byte, affinity);
        }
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
        let x = match &self.mixed[line_idx] {
            Some(mixed) => {
                let byte = byte.saturating_sub(line.range.start).min(line.range.len());
                line.bounds.x + mixed.caret(byte, pos.affinity)
            }
            None => self.x_for_byte(line_idx, byte),
        };
        Rect::new(x, line.bounds.y, caret_width.max(0.0), line.bounds.height)
    }

    /// Tells a touch screen where the ends of `selection` are, as [`mark_selection`] does. Call it
    /// while painting. `origin` is where this layout starts in the window, and `clip` the part of
    /// the window its text shows in. An empty selection is the caret, for text that is `editable`.
    ///
    /// [`mark_selection`]: crate::text::mark_selection
    pub fn mark(&self, selection: Selection, origin: crate::Point, clip: Rect, editable: bool) {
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
        let mut rects: Vec<Rect> = Vec::new();

        let first = visible
            .start
            .max(self.line_index_for_position(TextPosition::at(start)));
        for i in first..visible.end.min(self.lines.len()) {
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
            let crosses = l_end_nl > l_end && end >= l_end_nl;

            if let Some(mixed) = &self.mixed[i] {
                let (y, height) = (line.bounds.y, line.bounds.height);
                let mut add = |x: f32, width: f32| {
                    if width <= 0. {
                        return;
                    }
                    match rects.last_mut() {
                        Some(last) if last.y == y && (last.right() - x).abs() < 0.01 => {
                            last.width += width;
                        }
                        _ => rects.push(Rect::new(x, y, width, height)),
                    }
                };
                let rtl = mixed.direction.is_rtl();
                if crosses && rtl {
                    add(line.bounds.x - newline_highlight_w, newline_highlight_w);
                }
                for span in mixed.spans(sel_start - l_start..sel_end - l_start) {
                    add(line.bounds.x + span.x, span.width);
                }
                if crosses && !rtl {
                    add(line.bounds.right(), newline_highlight_w);
                }
                continue;
            }

            let x0 = self.x_for_byte(i, sel_start);
            let mut x1 = self.x_for_byte(i, sel_end);

            // Include a visible width when the selection crosses a hard line break
            // (which also highlights empty selected lines).
            if crosses {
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

    /// Horizontal offset, from the layout origin, of byte `byte` on visual line `line`: the edge
    /// where the letter there begins. Two of them do not span the text between them when the line
    /// has letters from right to left; [`Self::pieces`] and [`Self::selection_rects`] do.
    /// Panics if `line` is out of range of [`Self::lines`].
    #[must_use]
    pub fn x_for_byte(&self, i: usize, byte: usize) -> f32 {
        if let Some(mixed) = &self.mixed[i] {
            let line = &self.lines[i];
            let byte = byte.saturating_sub(line.range.start).min(line.range.len());
            return line.bounds.x + mixed.caret(byte, Affinity::Downstream);
        }
        self.stops[i][self.column(i, byte)].1
    }

    /// A position on `line`, without an affinity that changes nothing.
    fn settled(&self, line: usize, byte: usize, affinity: Affinity) -> TextPosition {
        let pos = TextPosition::new(byte, affinity);
        let plain = TextPosition::at(byte);
        if affinity == Affinity::Downstream
            || self.caret_rect(pos, 0.) == self.caret_rect(plain, 0.)
                && self.line_index_for_position(plain) == line
        {
            plain
        } else {
            pos
        }
    }

    /// The outermost place on `line`, on the side where it begins or on the other.
    fn edge(&self, line: usize, begin: bool) -> TextPosition {
        let row = &self.lines[line];
        let Some(mixed) = &self.mixed[line] else {
            return match (begin, row.is_soft_wrapped) {
                (true, _) => TextPosition::at(row.range.start),
                (false, false) => TextPosition::at(row.range.end),
                (false, true) => TextPosition::new(row.range.end, Affinity::Upstream),
            };
        };
        let right = begin == mixed.direction.is_rtl();
        let outer = if right {
            mixed.order.last()
        } else {
            mixed.order.first()
        };
        let Some(letter) = outer.map(|&i| mixed.letters[i]) else {
            return TextPosition::at(row.range.start);
        };
        let (byte, affinity) = if right == letter.is_rtl() {
            (letter.start, Affinity::Downstream)
        } else {
            (letter.end, Affinity::Upstream)
        };
        self.settled(line, row.range.start + byte, affinity)
    }

    /// Where a caret at `pos` goes with one step to the left or right as the eyes see it. `None`
    /// on a line without letters from right to left, where that is the order of the text.
    pub(crate) fn step(&self, pos: TextPosition, right: bool) -> Option<TextPosition> {
        let index = self.line_index_for_position(pos);
        let mixed = self.mixed.get(index)?.as_ref()?;
        let line = &self.lines[index];
        let from = line.range.start;
        // The gap between letters where the caret is, counted from the left.
        let x = mixed.caret(
            pos.byte.saturating_sub(from).min(line.range.len()),
            pos.affinity,
        );
        let letters = &mixed.letters;
        let middle = |&i: &usize| letters[i].x + letters[i].width * 0.5;
        let gap = mixed.order.partition_point(|i| middle(i) < x);
        let shown = |&&i: &&usize| letters[i].width > 0.;
        let next = if right {
            mixed.order[gap..].iter().find(shown)
        } else {
            mixed.order[..gap].iter().rev().find(shown)
        };
        let Some(letter) = next.map(|&i| letters[i]) else {
            // Over the edge, to the line that is read after or before this one.
            let onward = right != mixed.direction.is_rtl();
            let next = if onward {
                Some(index + 1).filter(|&i| i < self.lines.len())
            } else {
                index.checked_sub(1)
            };
            return Some(next.map_or(pos, |line| self.edge(line, onward)));
        };
        // The caret stays with the letter it passed.
        let (byte, affinity) = if right == letter.is_rtl() {
            (letter.start, Affinity::Downstream)
        } else {
            (letter.end, Affinity::Upstream)
        };
        let onward = right != mixed.direction.is_rtl();
        if onward && from + byte == line.range.end && line.is_soft_wrapped {
            return Some(TextPosition::at(line.range.end));
        }
        Some(self.settled(index, from + byte, affinity))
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
