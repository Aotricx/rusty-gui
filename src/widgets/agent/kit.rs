//! Shared drawing and list-geometry helpers for the developer-artifact widgets.
use crate::{
    Canvas, Color, CornerRadii, Point, Rect, Theme, UiContext,
    clipboard::{Clipboard, SystemClipboard},
    overlay::{scrolled_height, uncovered},
    widgets::{IconName, draw_icon, label},
};
use std::{cell::RefCell, ops::Range, rc::Rc};

/// Picks the theme ink (text or surface) with the higher contrast against `bg`.
pub(crate) fn ink_on(bg: Color, t: &Theme) -> Color {
    let p = &t.palette;
    if bg.contrast_ratio(p.text) >= bg.contrast_ratio(p.surface) {
        p.text
    } else {
        p.surface
    }
}

/// Disclosure chevron: points right when closed and down when open.
pub(crate) fn chevron(c: &mut Canvas<'_>, center: Point, open: bool, color: Color, t: &Theme) {
    let a = t.spacing.s1;
    let w = t.focus_width * 0.75;
    let pts = if open {
        [
            Point::new(center.x - a, center.y - a * 0.5),
            Point::new(center.x, center.y + a * 0.5),
            Point::new(center.x + a, center.y - a * 0.5),
        ]
    } else {
        [
            Point::new(center.x - a * 0.5, center.y - a),
            Point::new(center.x + a * 0.5, center.y),
            Point::new(center.x - a * 0.5, center.y + a),
        ]
    };
    c.draw_line(pts[0], pts[1], w, color);
    c.draw_line(pts[1], pts[2], w, color);
}

/// Bordered surface used as the frame of list-like widgets; returns the inner corner radii.
pub(crate) fn panel(c: &mut Canvas<'_>, r: Rect, t: &Theme) -> CornerRadii {
    let radii = CornerRadii::all(t.radii.lg);
    c.fill_rounded_rect(r, radii, t.palette.surface);
    c.stroke_rounded_rect(r, radii, t.border_width(), t.palette.border);
    radii.inner(t.spacing.s1)
}

/// Lay out a group of controls with the same height. Used for both
/// measurement and placement so wrapping always reserves the next row.
pub(in crate::widgets) fn flow(
    origin: Point,
    width: f32,
    height: f32,
    gap: f32,
    widths: impl IntoIterator<Item = f32>,
) -> (Vec<Rect>, crate::Size) {
    let mut row = 0.;
    let mut y = 0.;
    let mut extent = 0_f32;
    let mut rects = Vec::new();
    for item in widths {
        let w = item.min(width).max(0.);
        if row > 0. && row + w > width {
            row = 0.;
            y += height + gap;
        }
        rects.push(Rect::new(origin.x + row, origin.y + y, w, height));
        row += w;
        extent = extent.max(row);
        row += gap;
    }
    (rects, crate::Size::new(extent, y + height))
}

/// Uniform-height scrolling rows.
#[derive(Debug, Default, Clone, Copy)]
pub(crate) struct RowList {
    pub bounds: Rect,
    pub scroll: f32,
    pub gap: f32,
}
impl RowList {
    pub fn height(count: usize, h: f32, gap: f32) -> f32 {
        count as f32 * h + count.saturating_sub(1) as f32 * gap
    }

    pub fn max_scroll(&self, count: usize, h: f32) -> f32 {
        let content = Self::height(count, h, self.gap);
        (scrolled_height(content, self.bounds) - self.bounds.height).max(0.)
    }
    pub fn clamp(&mut self, count: usize, h: f32) {
        self.scroll = self.scroll.clamp(0., self.max_scroll(count, h));
    }
    pub fn row(&self, i: usize, h: f32) -> Rect {
        Rect::new(
            self.bounds.x,
            self.bounds.y + i as f32 * (h + self.gap) - self.scroll,
            self.bounds.width,
            h,
        )
    }
    pub fn range(&self, count: usize, h: f32) -> Range<usize> {
        if h <= 0. || self.bounds.is_empty() {
            return 0..0;
        }
        let first =
            (((self.scroll + self.gap) / (h + self.gap)).floor().max(0.) as usize).min(count);
        let last =
            (((self.scroll + self.bounds.height) / (h + self.gap)).ceil() as usize).min(count);
        first..last.max(first)
    }
    pub fn hit(&self, p: Point, count: usize, h: f32) -> Option<usize> {
        if !self.bounds.contains_half_open(p) {
            return None;
        }
        let i = ((p.y - self.bounds.y + self.scroll) / (h + self.gap)) as usize;
        (i < count && self.row(i, h).contains_half_open(p)).then_some(i)
    }
    pub fn reveal(&mut self, i: usize, count: usize, h: f32) {
        let top = i as f32 * (h + self.gap);
        let height = uncovered(self.bounds).height;
        if top < self.scroll {
            self.scroll = top;
        } else if top + h > self.scroll + height {
            self.scroll = top + h - height;
        }
        self.clamp(count, h);
    }
    pub fn scroll_by(&mut self, dy: f32, count: usize, h: f32) -> bool {
        let old = self.scroll;
        self.scroll += dy;
        self.clamp(count, h);
        old != self.scroll
    }
    /// Where the thumb is while content overflows.
    pub fn thumb_rect(&self, count: usize, h: f32, t: &Theme) -> Option<Rect> {
        let content = Self::height(count, h, self.gap);
        if content <= self.bounds.height || self.bounds.height <= 0. {
            return None;
        }
        let w = t.spacing.s1;
        let th = (self.bounds.height * self.bounds.height / content)
            .max(t.spacing.s6)
            .min(self.bounds.height);
        let travel = self.bounds.height - th;
        let y = self.bounds.y + travel * (self.scroll / self.max_scroll(count, h).max(1.));
        let x = self.bounds.right() - w - t.spacing.s0_5;
        Some(Rect::new(x, y, w, th))
    }
    /// Thin neutral thumb along the right edge.
    pub fn thumb(&self, c: &mut Canvas<'_>, count: usize, h: f32, t: &Theme) {
        let ink = crate::input::marks::thumb(t.palette.border_strong);
        if let (Some(r), Some(ink)) = (self.thumb_rect(count, h, t), ink) {
            c.fill_rounded_rect(r, CornerRadii::all(t.radii.pill), ink);
        }
    }
}

/// Visual state of a small command button.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct StopLook {
    pub hover: bool,
    pub pressed: bool,
    pub focus: bool,
    pub active: bool,
}
impl StopLook {
    pub fn fill(self, t: &Theme) -> Color {
        let p = &t.palette;
        if self.pressed && self.hover {
            p.press
        } else if self.hover {
            p.hover
        } else if self.active {
            p.selected
        } else {
            p.surface_control
        }
    }
}

/// Draws a bordered command button with an optional icon and centered text.
pub(crate) fn command(
    c: &mut Canvas<'_>,
    r: Rect,
    icon: Option<IconName>,
    text: &str,
    look: StopLook,
    ctx: &UiContext<'_>,
) {
    let t = ctx.theme;
    let p = &t.palette;
    let corners = CornerRadii::all(t.radii.md);
    c.fill_rounded_rect(r, corners, look.fill(t));
    let (w, color) = if look.focus {
        (t.focus_width, p.focus)
    } else if look.active {
        (t.focus_width, p.border_strong)
    } else {
        (t.border_width(), p.control_border(look.hover))
    };
    if look.focus {
        c.mark_focus(r);
    }
    c.stroke_rounded_rect(r, corners, w, color);
    let size = t.type_scale.label;
    let tw = if text.is_empty() {
        0.
    } else {
        crate::font::measure_text(text, size, crate::FontWeight::Medium).width
    };
    let icon_d = t.spacing.s4;
    let gap = if icon.is_some() && !text.is_empty() {
        t.spacing.s1_5
    } else {
        0.
    };
    let lead = gap + if icon.is_some() { icon_d } else { 0. };
    let tw = tw.min((r.width - lead - 2. * t.spacing.s1).max(0.));
    let total = tw + lead;
    let mut x = r.center().x - total * 0.5;
    if let Some(icon) = icon {
        let ir = Rect::new(x, r.center().y - icon_d * 0.5, icon_d, icon_d);
        draw_icon(c, ir, icon, t.focus_width * 0.75, p.text);
        x += icon_d + gap;
    }
    if !text.is_empty() {
        label(
            c,
            Rect::new(x, r.y, tw, r.height),
            text,
            size,
            p.text,
            false,
        );
    }
}

/// Outer keyboard focus ring around a whole composite widget.
pub(crate) fn focus_ring(
    c: &mut Canvas<'_>,
    r: Rect,
    radius: f32,
    ctx: &UiContext<'_>,
    id: crate::WidgetId,
) {
    if ctx.is_focus_visible(id) {
        let t = ctx.theme;
        c.draw_focus_ring(
            r,
            CornerRadii::all(radius),
            t.focus_width,
            t.focus_offset,
            t.palette.focus,
        );
    }
}

/// Inner focus indication for the roving-focus row or stop.
pub(crate) fn row_focus(c: &mut Canvas<'_>, r: Rect, radii: CornerRadii, t: &Theme) {
    c.mark_focus(r);
    c.stroke_rounded_rect(r, radii, t.focus_width, t.palette.focus);
}

/// How long a copy confirmation stays up.
const FEEDBACK_MS: f32 = 1500.;

/// Shared clipboard handle with transient "copied" confirmation.
pub(crate) struct Copier {
    clipboard: Rc<RefCell<dyn Clipboard>>,
    feedback_ms: f32,
    failed: bool,
}
impl std::fmt::Debug for Copier {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Copier")
            .field("feedback_ms", &self.feedback_ms)
            .finish_non_exhaustive()
    }
}
impl Copier {
    pub fn new() -> Self {
        Self {
            clipboard: Rc::new(RefCell::new(SystemClipboard::new())),
            feedback_ms: 0.,
            failed: false,
        }
    }
    pub fn set(&mut self, clipboard: impl Clipboard + 'static) {
        self.clipboard = Rc::new(RefCell::new(clipboard));
    }
    pub fn copy(&mut self, text: &str) {
        self.failed = self.clipboard.borrow_mut().write_text(text).is_err();
        self.feedback_ms = FEEDBACK_MS;
    }
    pub fn copied(&self) -> bool {
        self.feedback_ms > 0. && !self.failed
    }
    /// Whether the clipboard refused the last copy and that is still being shown.
    pub fn failed(&self) -> bool {
        self.feedback_ms > 0. && self.failed
    }
    /// Drops the confirmation.
    pub fn clear(&mut self) {
        self.feedback_ms = 0.;
    }
    pub fn pending(&self) -> bool {
        self.feedback_ms > 0.
    }
    /// Advances the confirmation timer; returns whether a repaint is required.
    pub fn tick(&mut self, dt_ms: f32) -> bool {
        if self.feedback_ms <= 0. {
            return false;
        }
        self.feedback_ms = (self.feedback_ms - dt_ms.max(0.)).max(0.);
        // Nothing on screen changes until the confirmation expires.
        self.feedback_ms == 0.
    }
}
