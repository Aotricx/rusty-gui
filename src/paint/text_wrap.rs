//! Wrapped, aligned text drawing for labels, empty states and captions.

use super::Canvas;
use crate::color::Color;
use crate::font::{self, FontWeight};
use crate::geometry::{Point, Rect, Size};
use crate::text::TextLayout;

/// Horizontal alignment of each wrapped line inside its box.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TextAlign {
    /// Lines start at the left edge.
    #[default]
    Start,
    /// Lines are centered.
    Center,
    /// Lines end at the right edge.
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
        for line in &layout.lines {
            let content = layout.text()[line.range.clone()].trim_end();
            let w = font::measure_text(content, font_size, weight).width;
            widest = widest.max(w);
            lines.push((content, w, line.bounds.y));
        }
        self.push_clip(rect);
        for (content, w, y) in &lines {
            let x = match align {
                TextAlign::Start => rect.x,
                TextAlign::Center => rect.x + (rect.width - w) * 0.5,
                TextAlign::End => rect.right() - w,
            };
            self.draw_text(content, Point::new(x, top + y), font_size, weight, color);
        }
        self.pop_clip();
        let x = match align {
            TextAlign::Start => rect.x,
            TextAlign::Center => rect.x + (rect.width - widest) * 0.5,
            TextAlign::End => rect.right() - widest,
        };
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
