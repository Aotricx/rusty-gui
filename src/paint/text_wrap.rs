//! Wrapped, aligned text drawing for labels, empty states and captions.

use super::Canvas;
use crate::color::Color;
use crate::font::{self, FontWeight};
use crate::geometry::{Point, Rect, Size};
use crate::text::TextLayout;

/// Horizontal alignment of each wrapped line inside its box.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TextAlign {
    /// Lines start at the left edge, or at the right one in a paragraph that runs from right to
    /// left.
    #[default]
    Start,
    /// Lines are centered.
    Center,
    /// Lines end at the right edge, or at the left one in a paragraph that runs from right to
    /// left.
    End,
}

/// Vertical placement of the wrapped block inside its box.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum VerticalAlign {
    /// The block starts at the top edge.
    #[default]
    Top,
    /// The block is centered vertically.
    Middle,
    /// The block ends at the bottom edge.
    Bottom,
}

/// Typography and placement for [`Canvas::draw_text_wrapped`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WrappedText {
    /// Font size in logical pixels.
    pub font_size: f32,
    /// Font weight.
    pub weight: FontWeight,
    /// Ink color.
    pub color: Color,
    /// Horizontal alignment of every line.
    pub align: TextAlign,
    /// Vertical placement of the block.
    pub vertical: VerticalAlign,
}

impl WrappedText {
    /// Top-left aligned text.
    #[must_use]
    pub const fn new(font_size: f32, weight: FontWeight, color: Color) -> Self {
        Self {
            font_size,
            weight,
            color,
            align: TextAlign::Start,
            vertical: VerticalAlign::Top,
        }
    }

    /// Centers lines horizontally and the block vertically.
    #[must_use]
    pub const fn centered(mut self) -> Self {
        self.align = TextAlign::Center;
        self.vertical = VerticalAlign::Middle;
        self
    }

    /// Sets the horizontal alignment.
    #[must_use]
    pub const fn with_align(mut self, align: TextAlign) -> Self {
        self.align = align;
        self
    }

    /// Sets the vertical placement.
    #[must_use]
    pub const fn with_vertical(mut self, vertical: VerticalAlign) -> Self {
        self.vertical = vertical;
        self
    }
}

/// Measures `text` word-wrapped to `max_width` (width is the widest line's width).
#[must_use]
pub fn measure_wrapped(text: &str, font_size: f32, weight: FontWeight, max_width: f32) -> Size {
    let layout = TextLayout::wrapped(text, font_size, weight, max_width.max(1.0));
    let widest = layout
        .lines
        .iter()
        .map(|l| {
            font::measure_text(layout.text()[l.range.clone()].trim_end(), font_size, weight).width
        })
        .fold(0.0_f32, f32::max);
    Size::new(widest, layout.size.height)
}

impl Canvas<'_> {
    /// Draws [`TextLayout::line_text`] of one line of `layout` in a column whose left edge is at
    /// `at.x`, with the top of the line at `at.y`. Draw the lines of a layout with this instead of
    /// [`Canvas::draw_text`]: a line cut out of its paragraph can no longer tell where letters from
    /// right to left belong. See [`TextLayout::aligned`] for lines that end at the right edge.
    pub fn draw_text_line(&mut self, layout: &TextLayout, line: usize, at: Point, color: Color) {
        let (size, weight) = (layout.font_size, layout.weight);
        let text = layout.line_text(line);
        if !layout.is_mixed(line) {
            self.draw_text(text, at, size, weight, color);
            return;
        }
        let start = layout.lines[line].range.start;
        for piece in layout.pieces(line, start..start + text.len()) {
            let at = Point::new(at.x + piece.x, at.y);
            self.draw_text(&piece.text, at, size, weight, color);
        }
    }

    /// Word-wraps `text` to `rect.width` and draws it aligned inside `rect`, clipped to it.
    /// Returns the rectangle the text block actually occupies (it may be taller than
    /// `rect` when the text overflows; the overflow is clipped, not drawn).
    pub fn draw_text_wrapped(&mut self, text: &str, rect: Rect, style: &WrappedText) -> Rect {
        let WrappedText {
            font_size,
            weight,
            color,
            align,
            vertical,
        } = *style;
        if text.is_empty() || rect.is_empty() || font_size <= 0.0 {
            return Rect::new(rect.x, rect.y, 0.0, 0.0);
        }
        let layout = TextLayout::wrapped(text, font_size, weight, rect.width);
        let block_h = layout.size.height;
        let top = match vertical {
            VerticalAlign::Top => rect.y,
            VerticalAlign::Middle => rect.y + (rect.height - block_h) * 0.5,
            VerticalAlign::Bottom => rect.bottom() - block_h,
        };
        let mut widest = 0.0_f32;
        let mut lines = Vec::with_capacity(layout.lines.len());
        for (i, line) in layout.lines.iter().enumerate() {
            let content = layout.text()[line.range.clone()].trim_end();
            let w = font::measure_text(content, font_size, weight).width;
            widest = widest.max(w);
            lines.push((i, w, line.bounds.y));
        }
        self.push_clip(rect);
        let place = |line: usize, w: f32| match (align, layout.line_direction(line).is_rtl()) {
            (TextAlign::Start, false) | (TextAlign::End, true) => rect.x,
            (TextAlign::Center, _) => rect.x + (rect.width - w) * 0.5,
            (TextAlign::End, false) | (TextAlign::Start, true) => rect.right() - w,
        };
        for &(i, w, y) in &lines {
            let left = place(i, w) - layout.line_x(i);
            self.draw_text_line(&layout, i, Point::new(left, top + y), color);
        }
        self.pop_clip();
        let x = lines.iter().map(|&(i, w, _)| place(i, w));
        let x = x.fold(f32::INFINITY, f32::min);
        Rect::new(x, top, widest, block_h)
    }

    /// Draws `text` word-wrapped and centered both ways in `rect`; see
    /// [`Canvas::draw_text_wrapped`].
    pub fn draw_text_centered(
        &mut self,
        text: &str,
        rect: Rect,
        font_size: f32,
        weight: FontWeight,
        color: Color,
    ) -> Rect {
        self.draw_text_wrapped(
            text,
            rect,
            &WrappedText::new(font_size, weight, color).centered(),
        )
    }
}
