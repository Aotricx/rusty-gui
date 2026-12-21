//! Shared plumbing of the code widgets: monospace metrics, a two-axis scroll
//! pane with draggable scrollbars, and highlighted-run painting.

use super::{card::ink, copy_size};
use crate::{
    Canvas, Color, CornerRadii, Event, FontWeight, Insets, MouseButton, Point, Rect, Size,
    UiContext,
    code::{advance, cols_after, expand_tabs},
    font,
    layout_engine::{ScrollAxes, ScrollState, ScrollbarGeometry, ScrollbarSpec},
    syntax::{self, Kind, Token},
};
use std::ops::Range;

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

#[derive(Clone, Copy)]
struct Drag {
    vertical: bool,
    grab: f32,
}

/// Scroll offsets, extents and scrollbar interaction for a code viewport.
pub(super) struct ScrollPane {
    pub state: ScrollState,
    pub viewport: Rect,
    spec: ScrollbarSpec,
    drag: Option<Drag>,
}

impl ScrollPane {
    pub(super) fn new() -> Self {
        Self {
            state: ScrollState::default(),
            viewport: Rect::ZERO,
            spec: ScrollbarSpec::default(),
            drag: None,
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
            content.height.max(viewport.height),
        );
        self.state.viewport_size = viewport.size();
        self.state.clamp();
    }

    pub(super) fn offset(&self) -> Point {
        Point::new(self.state.offset_x, self.state.offset_y)
    }

    pub(super) fn set_offset(&mut self, x: f32, y: f32) -> bool {
        let old = self.offset();
        self.state.set_offset(x, y);
        old != self.offset()
    }

    pub(super) fn vbar(&self) -> Option<ScrollbarGeometry> {
        self.state
            .vertical_scrollbar(self.viewport, self.spec, self.state.can_scroll_x())
    }

    pub(super) fn hbar(&self) -> Option<ScrollbarGeometry> {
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

    /// Handles wheel and scrollbar pointer events. Returns `Some(changed)` when
    /// the event belonged to the scrollbars or wheel.
    pub(super) fn handle(&mut self, e: &Event, axes: ScrollAxes) -> Option<bool> {
        match *e {
            Event::Scroll {
                pos,
                delta_x,
                delta_y,
                modifiers,
            } if self.viewport.contains_half_open(pos) => {
                let (dx, dy) = if modifiers.shift {
                    (delta_x + delta_y, 0.)
                } else {
                    (delta_x, delta_y)
                };
                let out = self.state.apply_wheel(dx, dy, axes);
                Some(out.consumed_any())
            }
            Event::PointerDown {
                pos,
                button: MouseButton::Left,
                ..
            } => {
                for (vertical, bar) in [(true, self.vbar()), (false, self.hbar())] {
                    if let Some(b) = bar.filter(|b| b.track.contains_half_open(pos)) {
                        let grab = if b.thumb.contains_half_open(pos) {
                            if vertical {
                                pos.y - b.thumb.y
                            } else {
                                pos.x - b.thumb.x
                            }
                        } else if vertical {
                            b.thumb.height * 0.5
                        } else {
                            b.thumb.width * 0.5
                        };
                        let d = Drag { vertical, grab };
                        self.drag = Some(d);
                        self.move_thumb(d, pos);
                        return Some(true);
                    }
                }
                None
            }
            Event::PointerMove(pos) => {
                let d = self.drag?;
                self.move_thumb(d, pos);
                Some(true)
            }
            Event::PointerUp {
                pos,
                button: MouseButton::Left,
                ..
            } => {
                let d = self.drag.take()?;
                self.move_thumb(d, pos);
                Some(true)
            }
            _ => None,
        }
    }

    pub(super) fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        for (vertical, bar) in [(true, self.vbar()), (false, self.hbar())] {
            let Some(b) = bar else { continue };
            let thin = t.spacing.s2;
            let trim = |r: Rect| {
                if vertical {
                    Rect::new(r.right() - thin, r.y, thin, r.height)
                } else {
                    Rect::new(r.x, r.bottom() - thin, r.width, thin)
                }
            };
            let radius = CornerRadii::all(thin * 0.5);
            c.fill_rounded_rect(trim(b.track), radius, t.palette.surface_sunken);
            let pad = t.focus_width * 0.5;
            c.fill_rounded_rect(
                trim(b.thumb).inset(Insets::all(pad)),
                radius.inner(pad),
                if self.drag.is_some_and(|d| d.vertical == vertical) {
                    t.palette.text
                } else {
                    t.palette.muted
                },
            );
        }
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
            if px > clip.right() || px + width < clip.x {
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
            let text = expand_tabs(seg, col, tab);
            c.draw_text(
                &text,
                Point::new(px, y + (m.row - m.text_h) * 0.5),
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
