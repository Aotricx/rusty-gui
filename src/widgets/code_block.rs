//! Syntax-highlighted source with a fixed header, gutter and copy action.
use super::{
    Control,
    card::{child_ctx, focus, full, ink, width},
    copy_size, label,
};
use crate::{
    Canvas, Constraints, CornerRadii, Event, EventResponse, FontWeight, Key, LayoutNode,
    MouseButton, Point, Rect, Size, UiContext, Widget, WidgetId, WidgetRole,
    clipboard::{Clipboard, SystemClipboard},
    font,
    input::CursorIcon,
    markdown::{HighlightSpan, Language, highlight, token_color},
    text::{Direction, TextLayout, bidi},
};
use std::{borrow::Cow, cell::RefCell, collections::HashMap, ops::Range, rc::Rc};

/// Code starts on the left, whatever the first letter of a comment is.
fn from_left(text: &str) -> Cow<'_, str> {
    if bidi::has_rtl(text) {
        Cow::Owned(bidi::on_side(text, Direction::LeftToRight))
    } else {
        Cow::Borrowed(text)
    }
}

/// Measured span widths, kept until the font size or family selection changes.
struct Widths {
    key: (u64, u32),
    spans: Vec<Vec<f32>>,
    longest: f32,
}

/// Scrollable, highlighted code with optional line numbers. Enter or Space
/// copies the exact source, including its original line endings and tabs.
pub struct CodeBlock {
    id: WidgetId,
    name: String,
    source: String,
    lines: Vec<Vec<HighlightSpan>>,
    widths: RefCell<Option<Rc<Widths>>>,
    numbers: bool,
    bounds: Rect,
    body: Rect,
    offset: Point,
    limit: Point,
    copy: Control,
    pub(super) clipboard: Rc<RefCell<dyn Clipboard>>,
    feedback_ms: f32,
    failed: bool,
    /// Bytes of the source that the page around this block shows as chosen.
    pub(super) chosen: Option<Range<usize>>,
}

impl CodeBlock {
    /// Creates a code block with line numbers enabled.
    pub fn new(language: Language, source: impl Into<String>) -> Self {
        let source = source.into();
        let mut lines = highlight(language, &source);
        for span in lines.iter_mut().flatten() {
            if span.text.contains('\t') {
                span.text = span.text.replace('\t', "    ")
            }
        }
        Self {
            id: WidgetId::next(),
            name: match language {
                Language::Json => "JSON".into(),
                Language::Sql => "SQL".into(),
                Language::Plain => "Text".into(),
                _ => format!("{language:?}"),
            },
            source,
            lines,
            widths: RefCell::default(),
            numbers: true,
            bounds: Rect::ZERO,
            body: Rect::ZERO,
            offset: Point::default(),
            limit: Point::default(),
            copy: Control::new(),
            clipboard: Rc::new(RefCell::new(SystemClipboard::new())),
            feedback_ms: 0.,
            failed: false,
            chosen: None,
        }
    }
    /// Sets whether the gutter displays one-based line numbers.
    #[must_use]
    pub fn line_numbers(mut self, show: bool) -> Self {
        self.numbers = show;
        self
    }
    /// Uses an application-supplied clipboard.
    #[must_use]
    pub fn with_clipboard(mut self, clipboard: impl Clipboard + 'static) -> Self {
        self.clipboard = Rc::new(RefCell::new(clipboard));
        self
    }
    /// Hit rectangle of the Copy control after layout.
    #[must_use]
    pub fn copy_bounds(&self) -> Rect {
        self.copy.bounds
    }
    /// Whether a successful copy is being confirmed.
    #[must_use]
    pub fn copied(&self) -> bool {
        self.feedback_ms > 0. && !self.failed
    }
    /// Current position within the code body in logical pixels.
    #[must_use]
    pub fn scroll_offset(&self) -> Point {
        self.offset
    }
    pub(super) fn feedback(&self) -> bool {
        self.feedback_ms > 0.
    }
    pub(super) fn source(&self) -> &str {
        &self.source
    }
    /// Whether `p` is on the lines and not on the header.
    pub(super) fn lines_contain(&self, p: Point) -> bool {
        self.bounds.contains_half_open(p) && p.y >= self.body.y
    }
    /// Each line of the source as bytes, without what ends it.
    fn line_bytes(&self) -> impl Iterator<Item = Range<usize>> + '_ {
        let mut at = 0;
        self.source.split('\n').map(move |line| {
            let from = at;
            at += line.len() + 1;
            from..from + line.strip_suffix('\r').unwrap_or(line).len()
        })
    }
    /// A line as it is shown, laid out.
    fn shown(&self, line: Range<usize>, size: f32) -> TextLayout {
        let text = self.source[line].replace('\t', "    ");
        TextLayout::single_line(&from_left(&text), size, FontWeight::Regular)
    }
    /// The byte of the source nearest to `p`.
    pub(super) fn byte_at(&self, p: Point, ctx: &UiContext<'_>) -> usize {
        font::with_text_style(font::FontRole::Mono, font::FontStyle::Normal, || {
            let row = (p.y - self.body.y + self.offset.y) / Self::row(ctx);
            let count = self.line_bytes().count();
            let row = (row.max(0.) as usize).min(count.saturating_sub(1));
            let line = self.line_bytes().nth(row).unwrap_or_default();
            let layout = self.shown(line.clone(), copy_size(ctx));
            let x = p.x - self.body.x + self.offset.x;
            // The mark that keeps mixed text on its side is no part of the source.
            let extra = layout.text().len() - self.width_of(&line);
            let to = layout.hit_test(Point::new(x, 0.)).byte;
            let to = to.saturating_sub(extra);
            let mut seen = 0;
            for (at, ch) in self.source[line.clone()].char_indices() {
                let wide = if ch == '\t' { 4 } else { ch.len_utf8() };
                if seen + wide > to {
                    // Within a tab the nearer side counts.
                    let past = usize::from((to - seen) * 2 > wide) * ch.len_utf8();
                    return line.start + at + past;
                }
                seen += wide;
            }
            line.end
        })
    }
    /// Bytes of a line as it is shown.
    fn width_of(&self, line: &Range<usize>) -> usize {
        let text = &self.source[line.clone()];
        text.len() + text.matches('\t').count() * 3
    }
    /// Where the chosen part of line `i` lies.
    fn chosen_in(&self, i: usize, ctx: &UiContext<'_>) -> Vec<Rect> {
        let (Some(chosen), Some(line)) = (&self.chosen, self.line_bytes().nth(i)) else {
            return Vec::new();
        };
        let part = chosen.start.max(line.start)..chosen.end.min(line.end);
        if part.start >= part.end {
            return Vec::new();
        }
        let layout = self.shown(line.clone(), copy_size(ctx));
        let extra = layout.text().len() - self.width_of(&line);
        let at = |byte: usize| extra + self.width_of(&(line.start..byte));
        let row = Self::row(ctx);
        let y = self.body.y + row * i as f32 - self.offset.y;
        let left = self.body.x - self.offset.x;
        let pieces = layout.pieces(0, at(part.start)..at(part.end)).into_iter();
        pieces
            .map(|p| Rect::new(left + p.x, y, p.width, row))
            .collect()
    }
    /// The two ends of the chosen part, as carets.
    pub(super) fn chosen_ends(&self, ctx: &UiContext<'_>) -> Option<(Rect, Rect)> {
        self.chosen.as_ref()?;
        font::with_text_style(font::FontRole::Mono, font::FontStyle::Normal, || {
            let count = self.line_bytes().count();
            let first = (0..count).find_map(|i| self.chosen_in(i, ctx).first().copied())?;
            let last = (0..count)
                .rev()
                .find_map(|i| self.chosen_in(i, ctx).last().copied())?;
            Some((
                Rect::new(first.x, first.y, 0., first.height),
                Rect::new(last.right(), last.y, 0., last.height),
            ))
        })
    }
    fn row(ctx: &UiContext<'_>) -> f32 {
        font::line_height(copy_size(ctx)) + ctx.theme.spacing.s1
    }
    /// Natural height of the whole block (header, padding and every source line), so hosts
    /// can size or cap the block without laying it out first.
    #[must_use]
    pub fn height(&self, ctx: &UiContext<'_>) -> f32 {
        ctx.control_height()
            + ctx.theme.spacing.s2
            + ctx.theme.spacing.s6
            + self.lines.len().max(1) as f32 * Self::row(ctx)
    }
    /// Span widths at `size`. Call inside the monospace text style.
    fn widths(&self, size: f32) -> Rc<Widths> {
        let key = (font::generation(), size.to_bits());
        if let Some(widths) = self.widths.borrow().as_ref().filter(|w| w.key == key) {
            return widths.clone();
        }
        let spans: Vec<Vec<f32>> = self
            .lines
            .iter()
            .map(|line| {
                line.iter()
                    .map(|span| {
                        font::measure_text(&from_left(&span.text), size, FontWeight::Regular).width
                    })
                    .collect()
            })
            .collect();
        let longest = spans
            .iter()
            .map(|w| w.iter().sum::<f32>())
            .fold(0., f32::max);
        let widths = Rc::new(Widths {
            key,
            spans,
            longest,
        });
        *self.widths.borrow_mut() = Some(widths.clone());
        widths
    }
    fn scroll(&mut self, x: f32, y: f32) -> bool {
        let old = self.offset;
        self.offset = Point::new(x.clamp(0., self.limit.x), y.clamp(0., self.limit.y));
        old != self.offset
    }
    pub(super) fn bounds(&self) -> Rect {
        self.bounds
    }

    pub(super) fn copy(&mut self) {
        self.failed = self
            .clipboard
            .borrow_mut()
            .write_text(&self.source)
            .is_err();
        self.feedback_ms = 1500.;
    }
    pub(super) fn pointer_state(&mut self, hover: bool, pressed: bool) {
        self.copy.hovered = hover;
        self.copy.pressed = pressed;
    }

    fn input(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        let repaint = EventResponse::HANDLED_REPAINT;
        let request = EventResponse {
            request_focus: true,
            ..repaint
        };
        let mut x = self.offset.x;
        let mut y = self.offset.y;
        let step = Self::row(ctx);
        match *e {
            Event::FocusLost => self.feedback_ms = 0.,
            Event::Tick { dt_ms } if self.feedback() => {
                self.feedback_ms = (self.feedback_ms - dt_ms.max(0.)).max(0.);
                return EventResponse {
                    needs_repaint: !self.feedback(),
                    ..EventResponse::IGNORED
                };
            }
            Event::KeyDown { key: Key::Tab, .. } if !ctx.is_focused(self.id) => return request,
            Event::KeyDown { key, .. } if ctx.is_focused(self.id) => match key {
                Key::Home => {
                    x = 0.;
                    y = 0.
                }
                Key::End => y = self.limit.y,
                Key::PageUp => y -= self.body.height,
                Key::PageDown => y += self.body.height,
                Key::ArrowUp => y -= step,
                Key::ArrowDown => y += step,
                Key::ArrowLeft => x -= step,
                Key::ArrowRight => x += step,
                Key::Escape => {
                    self.copy.reset();
                    return EventResponse {
                        release_focus: true,
                        ..repaint
                    };
                }
                _ => {}
            },
            Event::Scroll {
                pos,
                delta_x,
                delta_y,
                modifiers,
            } if self.bounds.contains_half_open(pos) => {
                x += delta_x;
                if modifiers.shift {
                    x += delta_y
                } else {
                    y += delta_y
                }
            }
            Event::PointerDown {
                pos,
                button: MouseButton::Left,
                ..
            } if self.bounds.contains_half_open(pos)
                && !self.copy.bounds.contains_half_open(pos) =>
            {
                self.copy.reset();
                return request;
            }
            _ => {}
        }
        if self.scroll(x, y) {
            return repaint;
        }
        let (mut response, activate) = self.copy.handle(e, &child_ctx(ctx, self.id, self.copy.id));
        if activate {
            self.copy()
        }
        if self.copy.hovered && matches!(e, Event::PointerMove(_) | Event::PointerUp { .. }) {
            response.cursor = Some(CursorIcon::Pointer)
        }
        response
    }
}

impl Widget for CodeBlock {
    fn id(&self) -> WidgetId {
        self.id
    }
    fn measure(&self, c: Constraints, ctx: &UiContext<'_>) -> Size {
        font::with_text_style(font::FontRole::Mono, font::FontStyle::Normal, || {
            full(c, self.height(ctx), ctx.theme)
        })
    }
    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        font::with_text_style(font::FontRole::Mono, font::FontStyle::Normal, || {
            self.bounds = r;
            let t = ctx.theme;
            let s = t.spacing;
            let p = &t.palette;
            let h = ctx.control_height();
            let w = (width("Copied", t.type_scale.label) + s.s6)
                .max(h)
                .min((r.width - s.s2).max(0.));
            self.copy.bounds = Rect::new(r.right() - s.s1 - w, r.y + s.s1, w, h);
            let gutter = if self.numbers {
                width(
                    &"8".repeat(self.lines.len().to_string().len()),
                    t.type_scale.label,
                ) + s.s4
            } else {
                0.
            };
            let top = h + s.s2 + s.s3;
            self.body = Rect::new(
                r.x + s.s4 + gutter,
                r.y + top,
                r.width - s.s8 - gutter,
                r.height - top - s.s3,
            );
            let max_width = self.widths(copy_size(ctx)).longest;
            self.limit = Point::new(
                (max_width - self.body.width).max(0.),
                (self.height(ctx) - r.height).max(0.),
            );
            self.scroll(self.offset.x, self.offset.y);
            let copy = LayoutNode::new(self.copy.id, "Copy", WidgetRole::Control, self.copy.bounds)
                .with_contrast(p.text, p.surface_control, false);
            LayoutNode::new(self.id, "CodeBlock", WidgetRole::Surface, r)
                .with_contrast(p.text, p.surface_sunken, false)
                .with_children(vec![copy])
        })
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        font::with_text_style(font::FontRole::Mono, font::FontStyle::Normal, || {
            let t = ctx.theme;
            let p = &t.palette;
            let s = t.spacing;
            let r = self.bounds;
            let radius = CornerRadii::all(t.radii.lg);
            let small = t.type_scale.label;
            let button = self.copy.bounds;
            let header = Rect::new(r.x, r.y, r.width, button.height + s.s2);
            c.push_clip(r);
            c.fill_rounded_rect(r, radius, p.surface_sunken);
            c.push_clip(header);
            c.fill_rounded_rect(r, radius, p.surface);
            c.pop_clip();
            let border = t.border_width();
            c.fill_rect(
                Rect::new(r.x, header.bottom(), r.width, border),
                p.border_subtle,
            );
            let badge = Rect::new(
                r.x + s.s3,
                header.center().y - t.control_heights.xs * 0.5,
                (width(&self.name, small) + s.s4).min(button.x - r.x - s.s5),
                t.control_heights.xs,
            );
            if !badge.is_empty() {
                c.fill_rounded_rect(badge, CornerRadii::all(t.radii.sm), p.surface_raised);
                label(
                    c,
                    badge,
                    &self.name,
                    small,
                    ink(p.muted, p.surface_raised, t),
                    true,
                );
            }
            let bg = if self.copy.pressed {
                p.press
            } else if self.copy.hovered {
                p.hover
            } else {
                p.surface_control
            };
            let br = radius.inner(s.s1);
            c.fill_rounded_rect(button, br, bg);
            c.stroke_rounded_rect(button, br, border, p.control_border(self.copy.hovered));
            let status = if self.copied() {
                "Copied"
            } else if self.feedback() {
                "Failed"
            } else {
                "Copy"
            };
            label(c, button, status, small, p.text, true);
            if ctx.is_focus_visible(self.id) {
                focus(c, button, br, t)
            }
            let body = self.body;
            let row = Self::row(ctx);
            let size = copy_size(ctx);
            let mut colors = HashMap::new();
            let widths = self.widths(size);
            let text_height = font::measure_text("M", size, FontWeight::Regular).height;
            c.push_clip(Rect::new(r.x, body.y, r.width, body.height));
            // A page can show a part of the block only.
            let seen = c.current_clip();
            let top = body.y - self.offset.y;
            let first = ((seen.y - top) / row) as usize;
            let end = ((seen.bottom() - top) / row).ceil() as usize;
            for i in first..end.min(self.lines.len()) {
                let y = body.y + row * i as f32 - self.offset.y;
                if self.numbers {
                    let n = (i + 1).to_string();
                    let w = width(&n, small);
                    label(
                        c,
                        Rect::new(body.x - s.s4 - w, y, w, row),
                        &n,
                        small,
                        ink(p.muted, p.surface_sunken, t),
                        false,
                    );
                }
                c.push_clip(body);
                for chosen in self.chosen_in(i, ctx) {
                    c.fill_rect(chosen, p.selected);
                }
                let mut x = body.x - self.offset.x;
                for (span, &advance) in self.lines[i].iter().zip(&widths.spans[i]) {
                    if x >= body.right() {
                        break;
                    }
                    if x + advance > body.x {
                        let color = *colors
                            .entry(span.kind)
                            .or_insert_with(|| token_color(span.kind, t, p.surface_sunken));
                        c.draw_text(
                            &from_left(&span.text),
                            Point::new(x, y + (row - text_height) * 0.5),
                            size,
                            FontWeight::Regular,
                            color,
                        );
                    }
                    x += advance;
                }
                c.pop_clip();
            }
            c.pop_clip();
            if self.limit.x > 0. {
                // Longer lines go on at the side: a thin mark shows how far.
                let all = body.width + self.limit.x;
                let wide = (body.width * body.width / all).max(s.s6).min(body.width);
                let x = body.x + (body.width - wide) * self.offset.x / self.limit.x;
                let y = r.bottom() - s.s1 - s.s0_5;
                c.fill_rounded_rect(
                    Rect::new(x, y, wide, s.s0_5),
                    CornerRadii::all(t.radii.pill),
                    p.muted,
                );
            }
            c.stroke_rounded_rect(r, radius, border, p.border);
            c.pop_clip();
            if ctx.is_focus_visible(self.id) {
                focus(c, r, radius, t)
            }
        });
    }
    fn handle_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        let mut response = self.input(e, ctx);
        response.request_tick = self.feedback();
        response
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spans_are_measured_once_per_size() {
        let code = CodeBlock::new(Language::Plain, "one\ntwo longer line");
        let first = code.widths(13.);
        assert!(Rc::ptr_eq(&first, &code.widths(13.)));
        let larger = code.widths(26.);
        assert!(!Rc::ptr_eq(&first, &larger));
        assert!(larger.longest > first.longest);
    }
}
