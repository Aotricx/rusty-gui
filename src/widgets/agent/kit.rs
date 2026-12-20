//! Shared drawing and list-geometry helpers for the developer-artifact widgets.
use crate::{
    Canvas, Color, CornerRadii, Point, Rect, Theme, UiContext,
    clipboard::{Clipboard, SystemClipboard},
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

/// Uniform-height scrolling rows.
#[derive(Debug, Default, Clone, Copy)]
pub(crate) struct RowList {
    pub bounds: Rect,
    pub scroll: f32,
}
impl RowList {
    pub fn max_scroll(&self, count: usize, h: f32) -> f32 {
        (count as f32 * h - self.bounds.height).max(0.)
    }
    pub fn clamp(&mut self, count: usize, h: f32) {
        self.scroll = self.scroll.clamp(0., self.max_scroll(count, h));
    }
    pub fn row(&self, i: usize, h: f32) -> Rect {
        Rect::new(
            self.bounds.x,
            self.bounds.y + i as f32 * h - self.scroll,
            self.bounds.width,
            h,
        )
    }
    pub fn range(&self, count: usize, h: f32) -> Range<usize> {
        if h <= 0. || self.bounds.is_empty() {
            return 0..0;
        }
        let first = ((self.scroll / h).floor().max(0.) as usize).min(count);
        let last = (((self.scroll + self.bounds.height) / h).ceil() as usize).min(count);
        first..last.max(first)
    }
    pub fn hit(&self, p: Point, count: usize, h: f32) -> Option<usize> {
        if !self.bounds.contains_half_open(p) {
            return None;
        }
        let i = ((p.y - self.bounds.y + self.scroll) / h).floor();
        (i >= 0. && (i as usize) < count).then_some(i as usize)
    }
    pub fn reveal(&mut self, i: usize, count: usize, h: f32) {
        let top = i as f32 * h;
        if top < self.scroll {
            self.scroll = top;
        } else if top + h > self.scroll + self.bounds.height {
            self.scroll = top + h - self.bounds.height;
        }
        self.clamp(count, h);
    }
    pub fn scroll_by(&mut self, dy: f32, count: usize, h: f32) -> bool {
        let old = self.scroll;
        self.scroll += dy;
        self.clamp(count, h);
        old != self.scroll
    }
    /// Thin neutral thumb along the right edge while content overflows.
    pub fn thumb(&self, c: &mut Canvas<'_>, count: usize, h: f32, t: &Theme) {
        let content = count as f32 * h;
        if content <= self.bounds.height || self.bounds.height <= 0. {
            return;
        }
        let w = t.spacing.s1;
        let th = (self.bounds.height * self.bounds.height / content).max(t.spacing.s6);
        let travel = self.bounds.height - th;
        let y = self.bounds.y + travel * (self.scroll / self.max_scroll(count, h).max(1.));
        let r = Rect::new(self.bounds.right() - w - t.spacing.s0_5, y, w, th);
        c.fill_rounded_rect(r, CornerRadii::all(t.radii.pill), t.palette.border_strong);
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
    let total = tw + gap + if icon.is_some() { icon_d } else { 0. };
    let mut x = r.center().x - total * 0.5;
    if let Some(icon) = icon {
        let ir = Rect::new(x, r.center().y - icon_d * 0.5, icon_d, icon_d);
        draw_icon(c, ir, icon, t.focus_width * 0.75, p.text);
        x += icon_d + gap;
    }
    if !text.is_empty() {
        label(
            c,
            Rect::new(x, r.y, tw + 1., r.height),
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
    c.stroke_rounded_rect(r, radii, t.focus_width, t.palette.focus);
}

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
        self.feedback_ms = 1500.;
    }
    pub fn copied(&self) -> bool {
        self.feedback_ms > 0. && !self.failed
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
        true
    }
}
