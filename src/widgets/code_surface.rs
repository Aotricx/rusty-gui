//! Shared plumbing of the code widgets: monospace metrics, a two-axis scroll
//! pane with draggable scrollbars, and highlighted-run painting.

use super::{
    card::ink,
    copy_size,
    rail::{self, Bars, Drag, HANDLED, Press, Rail, Step},
    scrollable::report_wheel,
};
use crate::{
    Canvas, Color, Event, EventResponse, FontWeight, Point, Rect, Size, UiContext,
    code::{advance, cols_after, expand_tabs},
    font,
    layout_engine::{ScrollAxes, ScrollState, ScrollbarGeometry, ScrollbarSpec},
    overlay::{scrolled_height, uncovered},
    syntax::{self, Kind, Token},
    text::{Affinity, StyleRun, TextLayout, TextPosition, WrapMode, bidi, with_shared_line_cache},
};
use std::{ops::Range, sync::Arc};

/// Runs `f` with the monospace font selected.
pub(super) fn mono<R>(f: impl FnOnce() -> R) -> R {
    font::with_text_style(font::FontRole::Mono, font::FontStyle::Normal, f)
}

/// Cell and row geometry for one context.
#[derive(Clone, Copy, Debug)]
pub(super) struct Metrics {
    pub size: f32,
    /// Width of one cell.
    pub cw: f32,
    /// Height of one row.
    pub row: f32,
    /// Height of the glyph box, for vertical centring inside a row.
    pub text_h: f32,
}

pub(super) fn metrics(ctx: &UiContext<'_>) -> Metrics {
    mono(|| {
        let size = copy_size(ctx);
        let m = font::measure_text("M", size, FontWeight::Regular);
        Metrics {
            size,
            cw: m.width.max(1.),
            row: font::line_height(size) + ctx.theme.spacing.s1,
            text_h: m.height,
        }
    })
}

/// Scroll offsets, extents and scrollbar interaction for a code viewport.
pub(super) struct ScrollPane {
    pub state: ScrollState,
    pub viewport: Rect,
    spec: ScrollbarSpec,
    rail: Rail,
    tap: Option<Press>,
    replaying: bool,
}

impl ScrollPane {
    pub(super) fn new() -> Self {
        Self {
            state: ScrollState::default(),
            viewport: Rect::ZERO,
            spec: ScrollbarSpec::default(),
            rail: Rail::default(),
            tap: None,
            replaying: false,
        }
    }

    /// Sets the viewport and content extent, keeping offsets inside the new range.
    pub(super) fn configure(&mut self, viewport: Rect, content: Size, ctx: &UiContext<'_>) {
        let hit = if ctx.compact {
            ctx.control_height()
        } else {
            ctx.theme.control_heights.xs
        };
        self.spec = ScrollbarSpec {
            thickness: hit,
            min_thumb_length: hit,
            margin: 0.,
        };
        self.viewport = viewport;
        self.state.content_size = Size::new(
            content.width.max(viewport.width),
            scrolled_height(content.height, viewport).max(viewport.height),
        );
        self.state.viewport_size = viewport.size();
        self.state.clamp();
    }

    /// Another size of what is shown in the same viewport.
    pub(super) fn reshape(&mut self, content: Size) {
        self.state.content_size = Size::new(
            content.width.max(self.viewport.width),
            scrolled_height(content.height, self.viewport).max(self.viewport.height),
        );
        self.state.clamp();
    }

    /// Scrolls no further than it takes to show the lines from `top` to `bottom`.
    pub(super) fn reveal_lines(&mut self, x: f32, top: f32, bottom: f32) {
        let (y, height) = (self.state.offset_y, uncovered(self.viewport).height);
        self.set_offset(x, if top < y { top } else { y.max(bottom - height) });
    }

    pub(super) fn offset(&self) -> Point {
        Point::new(self.state.offset_x, self.state.offset_y)
    }

    pub(super) fn set_offset(&mut self, x: f32, y: f32) -> bool {
        let old = self.offset();
        self.state.set_offset(x, y);
        old != self.offset()
    }

    fn vbar(&self) -> Option<ScrollbarGeometry> {
        self.state
            .vertical_scrollbar(self.viewport, self.spec, self.state.can_scroll_x())
    }

    fn hbar(&self) -> Option<ScrollbarGeometry> {
        self.state
            .horizontal_scrollbar(self.viewport, self.spec, self.state.can_scroll_y())
    }

    fn move_thumb(&mut self, d: Drag, pos: Point) {
        if d.vertical {
            if let Some(b) = self.vbar() {
                self.state
                    .drag_vertical_thumb(b.track, b.thumb.height, pos.y - d.grab - b.thumb.y);
            }
        } else if let Some(b) = self.hbar() {
            self.state
                .drag_horizontal_thumb(b.track, b.thumb.width, pos.x - d.grab - b.thumb.x);
        }
    }

    fn bars(&self) -> Bars {
        [self.vbar(), self.hbar()]
    }

    /// Handles wheel and scrollbar pointer events. Returns the response when the event belonged
    /// to the scrollbars or wheel. Ask [`Self::take_tap`] afterwards.
    pub(super) fn handle(
        &mut self,
        e: &Event,
        axes: ScrollAxes,
        ctx: &UiContext<'_>,
    ) -> Option<EventResponse> {
        if let Event::Scroll {
            pos,
            delta_x,
            delta_y,
            modifiers,
        } = *e
        {
            if !self.viewport.contains_half_open(pos) {
                return None;
            }
            let (dx, dy) = if modifiers.shift {
                (delta_x + delta_y, 0.)
            } else {
                (delta_x, delta_y)
            };
            // What is left over belongs to the page around, as everything does when all fits.
            let out = self.state.apply_wheel(dx, dy, axes);
            report_wheel(out);
            return Some(if out.consumed_any() {
                EventResponse::HANDLED_REPAINT
            } else {
                EventResponse::IGNORED
            });
        }
        if self.replaying {
            return None;
        }
        match self.rail.feed(e, &self.bars(), ctx) {
            Step::Pass => None,
            Step::Hold => Some(HANDLED),
            Step::Move { drag, to, start } => {
                self.move_thumb(drag, to);
                Some(EventResponse {
                    request_focus: start,
                    ..EventResponse::HANDLED_REPAINT
                })
            }
            Step::Tap(press) => {
                self.tap = Some(press);
                Some(HANDLED)
            }
        }
    }

    /// Whether a mouse at `pos` is on the painted line of a bar and not on the code below.
    pub(super) fn on_bar(&self, pos: Point, ctx: &UiContext<'_>) -> bool {
        rail::covers(&self.bars(), pos, ctx)
    }

    /// A tap on a bar that belongs to the code below. Replay it between [`Self::replaying`]
    /// calls, so the bars let it through.
    pub(super) fn take_tap(&mut self) -> Option<Press> {
        self.tap.take()
    }

    /// Lets presses pass the bars while `on`.
    pub(super) fn replaying(&mut self, on: bool) {
        self.replaying = on;
    }

    pub(super) fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        self.rail.paint(c, &self.bars(), ctx);
    }
}

/// The part of one visual row that falls in `cells` (counted from the row's
/// start, at cell `row_col`), and the cell that part starts at. Painting works on
/// this alone, so a very long line costs what is on screen.
pub(super) fn visible(
    line: &str,
    row: Range<usize>,
    row_col: usize,
    tab: usize,
    cells: Range<usize>,
) -> (Range<usize>, usize) {
    // Zero-width characters take no cells, so bound the bytes too.
    let most = cells.len().saturating_add(1).saturating_mul(32);
    let (lo, hi) = (row_col + cells.start, row_col + cells.end);
    let mut col = row_col;
    let mut first = None;
    for (i, c) in line[row.clone()].char_indices() {
        let at = row.start + i;
        let next = advance(col, c, tab);
        if first.is_none() && next > lo {
            first = Some((at, col));
        }
        if let Some((from, from_col)) = first {
            if col >= hi || at - from >= most {
                return (from..at, from_col);
            }
        }
        col = next;
    }
    match first {
        Some((from, from_col)) => (from..row.end, from_col),
        None => (row.end..row.end, col),
    }
}

/// The cells of a row that show when its start is scrolled `scrolled` pixels out
/// of a `width`-pixel view, with a margin of two on each side.
pub(super) fn visible_cells(scrolled: f32, width: f32, cw: f32) -> Range<usize> {
    let first = ((scrolled / cw).max(0.) as usize).saturating_sub(2);
    first..((scrolled + width) / cw).max(0.).ceil() as usize + 2
}

/// A longer row stays in cells, also with letters from right to left, so that it is quick to draw.
pub(super) const LONG_ROW: usize = 64 * 1024;

/// A row that has letters from right to left. Its letters stand where they are drawn, not in
/// cells, because Arabic letters join and have no fixed width. Code itself still starts on the
/// left, whatever its first letter is.
pub(super) struct MixedRow {
    layout: Arc<TextLayout>,
    marks: Vec<Mark>,
    end: usize,
}

/// Where a byte of the line is in the layout. Up to the next mark one byte is one byte.
#[derive(Clone, Copy)]
struct Mark {
    line: usize,
    /// The end of what stands before the byte, and its own place behind a mark of direction.
    before: usize,
    at: usize,
}

impl MixedRow {
    /// Bytes `row` of `line`, which start at cell `base`. `None` when it has no such letters.
    ///
    /// Each of `tokens` is ordered on its own, as Unicode advises for code (UTS #55): a string and
    /// the comment behind it would change places otherwise. Without any the row is one sentence.
    pub(super) fn new(
        line: &str,
        row: Range<usize>,
        base: usize,
        tab: usize,
        size: f32,
        tokens: impl FnOnce() -> Vec<Token>,
    ) -> Option<Self> {
        const LEFT: char = '\u{200E}';
        let text = &line[row.clone()];
        if !bidi::has_rtl(text) {
            return None;
        }
        let mut shown = String::with_capacity(text.len() + 8);
        shown.push(LEFT);
        let mark = |i: usize, before: usize, shown: &str| Mark {
            line: row.start + i,
            before,
            at: shown.len(),
        };
        let mut marks = vec![mark(0, 0, &shown)];
        let tokens = tokens();
        let mut starts = tokens.iter().map(|t| t.range.start).peekable();
        let mut col = base;
        for (i, c) in text.char_indices() {
            let next = advance(col, c, tab);
            while starts.next_if(|&start| start < row.start + i).is_some() {}
            if i > 0 && starts.peek() == Some(&(row.start + i)) {
                let before = shown.len();
                shown.push(LEFT);
                marks.push(mark(i, before, &shown));
            }
            if c == '\t' {
                // What a tab divides is ordered on its own.
                shown.push(LEFT);
                shown.extend(std::iter::repeat_n(' ', next - col));
                marks.push(mark(i + 1, shown.len(), &shown));
            } else {
                shown.push(c);
            }
            col = next;
        }
        let style = StyleRun::new(0..shown.len(), FontWeight::Regular)
            .with_font(font::FontRole::Mono, font::FontStyle::Normal);
        let layout = with_shared_line_cache(|cache| {
            let (weight, wrap) = (FontWeight::Regular, WrapMode::None);
            cache.styled(&shown, size, weight, wrap, None, 1., &[style])
        });
        Some(Self {
            layout,
            marks,
            end: row.end,
        })
    }

    /// Where `byte` is in the layout: with the letter behind it, or with the one before it.
    fn inside(&self, byte: usize, affinity: Affinity) -> usize {
        let byte = byte.min(self.end);
        let at = self.marks.partition_point(|m| m.line <= byte).max(1) - 1;
        let mark = self.marks[at];
        if byte == mark.line && affinity == Affinity::Upstream && at > 0 {
            return mark.before;
        }
        mark.at + byte.saturating_sub(mark.line)
    }

    fn position(&self, byte: usize, affinity: Affinity) -> TextPosition {
        TextPosition::new(self.inside(byte, affinity), affinity)
    }

    fn seen(&self, range: Range<usize>) -> Range<usize> {
        self.inside(range.start, Affinity::Downstream)..self.inside(range.end, Affinity::Upstream)
    }

    fn outside(&self, byte: usize) -> usize {
        let at = self.marks.partition_point(|m| m.before <= byte).max(1) - 1;
        let mark = self.marks[at];
        let most = self.marks.get(at + 1).map_or(self.end, |next| next.line);
        (mark.line + byte.saturating_sub(mark.at)).min(most)
    }

    /// Where a caret stands, from the start of the row. Without `affinity` it stays with the
    /// letter before it, if that runs to the left: there the next one is typed.
    pub(super) fn caret(&self, byte: usize, affinity: Option<Affinity>) -> f32 {
        let affinity = affinity.unwrap_or_else(|| {
            let at = self.inside(byte, Affinity::Upstream);
            let before = crate::text::prev_grapheme(self.layout.text(), at);
            match self.layout.pieces(0, before..at).first() {
                Some(piece) if piece.rtl => Affinity::Upstream,
                _ => Affinity::Downstream,
            }
        });
        (self.layout.caret_rect(self.position(byte, affinity), 0.)).x
    }

    /// Left edge and width of every part `range` is seen in.
    pub(super) fn spans(&self, range: Range<usize>) -> Vec<(f32, f32)> {
        let pieces = self.layout.pieces(0, self.seen(range)).into_iter();
        pieces.map(|p| (p.x, p.width)).collect()
    }

    pub(super) fn width(&self) -> f32 {
        self.layout.size.width
    }

    /// The byte of the line at `x`, and the letter the caret belongs to there.
    pub(super) fn hit(&self, x: f32) -> (usize, Affinity) {
        let found = self.layout.hit_test(Point::new(x, 0.));
        (self.outside(found.byte), found.affinity)
    }

    /// One letter to the left or right as the eyes see it. `None` past the edge.
    pub(super) fn step(
        &self,
        byte: usize,
        affinity: Option<Affinity>,
        right: bool,
    ) -> Option<(usize, Affinity)> {
        let x = self.caret(byte, affinity);
        let settled = [Affinity::Downstream, Affinity::Upstream]
            .into_iter()
            .find(|&a| (self.caret(byte, Some(a)) - x).abs() < 0.01)
            .unwrap_or_default();
        let mut at = self.position(byte, settled);
        loop {
            let next = self.layout.step(at, right).filter(|next| *next != at)?;
            let found = self.outside(next.byte);
            // Several spaces stand for one tab, and a mark between two tokens has no width.
            let moved = (self.caret(found, Some(next.affinity)) - x).abs() > 0.01;
            if found != byte || moved && next == self.position(found, next.affinity) {
                return Some((found, next.affinity));
            }
            at = next;
        }
    }

    fn paint(&self, c: &mut Canvas<'_>, range: Range<usize>, at: Point, size: f32, color: Color) {
        for piece in self.layout.pieces(0, self.seen(range)) {
            let at = Point::new(at.x + piece.x, at.y);
            c.draw_text(&piece.text, at, size, FontWeight::Regular, color);
        }
    }
}

/// Paints bytes `span` of `line` with syntax colours. `x` is where its first
/// character goes, which is at cell `base`; `y` the row top.
#[allow(clippy::too_many_arguments)]
pub(super) fn paint_runs(
    c: &mut Canvas<'_>,
    ctx: &UiContext<'_>,
    m: &Metrics,
    line: &str,
    span: Range<usize>,
    base: usize,
    tokens: &[Token],
    x: f32,
    y: f32,
    tab: usize,
    bg: Color,
    cache: &mut Vec<(Kind, Color)>,
    mixed: Option<&MixedRow>,
) {
    let clip = c.current_clip();
    mono(|| {
        let plain = [Token {
            range: 0..line.len(),
            kind: Kind::Plain,
        }];
        let tokens = if tokens.is_empty() {
            &plain[..]
        } else {
            tokens
        };
        let (mut at, mut col) = (span.start, base);
        for t in tokens {
            let a = t.range.start.max(span.start);
            let b = t.range.end.min(span.end);
            if a >= b {
                continue;
            }
            col = cols_after(&line[at..a], col, tab);
            at = a;
            let px = x + (col - base) as f32 * m.cw;
            let seg = &line[a..b];
            if seg.trim().is_empty() {
                continue;
            }
            let width = seg.chars().count() as f32 * m.cw * 2.;
            if mixed.is_none() && (px > clip.right() || px + width < clip.x) {
                continue;
            }
            let color = match cache.iter().find(|(k, _)| *k == t.kind) {
                Some((_, col)) => *col,
                None => {
                    let col = ink(syntax::color(t.kind, ctx.theme, bg), bg, ctx.theme);
                    cache.push((t.kind, col));
                    col
                }
            };
            let top = y + (m.row - m.text_h) * 0.5;
            if let Some(row) = mixed {
                row.paint(c, a..b, Point::new(x, top), m.size, color);
                continue;
            }
            let text = expand_tabs(seg, col, tab);
            c.draw_text(
                &text,
                Point::new(px, top),
                m.size,
                FontWeight::Regular,
                color,
            );
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_visible_part_of_a_long_row_is_taken() {
        let line = "ab\t".repeat(100_000);
        let cells = visible_cells(800., 400., 8.);
        let (span, col) = visible(&line, 0..line.len(), 0, 4, cells.clone());
        assert!(span.len() < 100, "{span:?}");
        assert_eq!(col, cols_after(&line[..span.start], 0, 4));
        assert!(col <= cells.start && cols_after(&line[..span.end], 0, 4) >= cells.end);
        assert_eq!(visible("abc", 0..3, 0, 4, 10..20), (3..3, 3));
        let marks = "\u{301}".repeat(100_000);
        assert!(visible(&marks, 0..marks.len(), 0, 4, 0..10).0.len() < 1000);
    }
}
