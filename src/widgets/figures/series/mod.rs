//! A page of named measurements. Only visible rows format numbers and enter the tree.
use super::BarChart;
use crate::{
    AccessAction, AccessActionKind, AccessRole, Canvas, Color, Constraints, CornerRadii, Event,
    EventResponse, FontWeight, Insets, Key, LayoutNode, MouseButton, Point, Rect, Semantics, Size,
    Theme, UiContext, Widget, WidgetId, WidgetRole, font,
    theme_presets::data_color,
    widgets::{Control, label, line_label},
};
mod bullet;

trait Mark {
    fn summary(&self) -> String;
    fn cells(&self) -> Vec<String>;
    fn draw(&self, c: &mut Canvas<'_>, plot: Plot<'_>);
}

struct Row {
    name: String,
    mark: Option<Box<dyn Mark>>,
}
impl Row {
    fn new(name: impl Into<String>, mark: Option<impl Mark + 'static>) -> Self {
        Self {
            name: name.into(),
            mark: mark.map(|m| Box::new(m) as Box<dyn Mark>),
        }
    }
    fn summary(&self) -> String {
        self.mark
            .as_ref()
            .map_or_else(|| "No data".into(), |m| m.summary())
    }
}
struct Plot<'a> {
    r: Rect,
    t: &'a Theme,
    ink: Color,
}
impl Plot<'_> {
    fn x(&self, f: f32) -> f32 {
        self.r.x + f * self.r.width
    }
    fn bar(&self, c: &mut Canvas<'_>, a: f32, b: f32, h: f32, ink: Color) {
        let r = Rect::new(
            self.x(a.min(b)),
            self.r.center().y - h / 2.,
            (a - b).abs() * self.r.width,
            h,
        );
        if !r.is_empty() {
            c.fill_rounded_rect(
                r,
                CornerRadii::all(self.t.radii.xs.min(h / 2.).min(r.width / 2.)),
                ink,
            );
        }
    }
    fn tick(&self, c: &mut Canvas<'_>, f: f32, ink: Color) {
        let w = self.t.spacing.s0_5;
        c.fill_rect(
            Rect::new(self.x(f) - w / 2., self.r.y, w, self.r.height),
            ink,
        );
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Hit {
    Row(usize),
    Previous,
    Next,
}

/// A paged chart and its accessible table. The row order is the input order.
/// Arrows inspect, Home and End jump, Enter or a tap activates the current row.
pub struct SeriesChart {
    control: Control,
    row_ids: WidgetId,
    title: String,
    legend: String,
    rows: Vec<Row>,
    current: usize,
    first: usize,
    visible: Vec<Rect>,
    pages: [Rect; 2],
    down: Option<Hit>,
    hover: Option<Hit>,
    pressed: Option<usize>,
}
impl SeriesChart {
    fn new(title: impl Into<String>, legend: impl Into<String>, rows: Vec<Row>) -> Self {
        Self {
            control: Control::new(),
            row_ids: WidgetId::next(),
            title: title.into(),
            legend: legend.into(),
            rows,
            current: 0,
            first: 0,
            visible: vec![],
            pages: [Rect::ZERO; 2],
            down: None,
            hover: None,
            pressed: None,
        }
    }
    /// Index of the inspected measurement, or none for an empty chart.
    pub fn active(&self) -> Option<usize> {
        (!self.rows.is_empty()).then_some(self.current)
    }
    /// Takes the last row activated by tap, click, keyboard or assistive technology.
    pub fn take_pressed(&mut self) -> Option<usize> {
        self.pressed.take()
    }
    /// Hit area of a row on the current page, after layout.
    pub fn row_bounds(&self, index: usize) -> Option<Rect> {
        self.visible.get(index.checked_sub(self.first)?).copied()
    }
    fn page(&self) -> std::ops::Range<usize> {
        self.first..self.first + self.visible.len()
    }
    fn header(ctx: &UiContext<'_>) -> f32 {
        let t = ctx.theme;
        (font::line_height(t.type_scale.heading)
            + font::line_height(t.type_scale.label)
            + t.spacing.s1)
            .max(ctx.control_height())
            + t.spacing.s4
    }
    fn height(ctx: &UiContext<'_>) -> f32 {
        let t = ctx.theme;
        (font::line_height(t.type_scale.copy) + t.spacing.s6 + t.spacing.s4)
            .max(ctx.control_height())
    }
    fn hit(&self, p: Point) -> Option<Hit> {
        if self.pages[0].contains_half_open(p) && self.first > 0 {
            return Some(Hit::Previous);
        }
        if self.pages[1].contains_half_open(p) && self.page().end < self.rows.len() {
            return Some(Hit::Next);
        }
        self.visible
            .iter()
            .position(|r| r.contains_half_open(p))
            .map(|i| Hit::Row(self.first + i))
    }
    fn action(&mut self, hit: Hit, activate: bool) {
        let n = self.visible.len();
        self.current = match hit {
            Hit::Row(i) => {
                if activate {
                    self.pressed = Some(i);
                }
                i
            }
            Hit::Previous => self.current.saturating_sub(n),
            Hit::Next => (self.current + n).min(self.rows.len() - 1),
        };
        self.hover = None;
    }
    fn row_id(&self, i: usize) -> WidgetId {
        self.row_ids.derived(i as u32)
    }
    fn paint_row(&self, c: &mut Canvas<'_>, i: usize, r: Rect, t: &Theme) {
        let row = &self.rows[i];
        let s = t.spacing;
        let p = &t.palette;
        let active = self.current == i;
        let hit = Some(Hit::Row(i));
        let bg = if self.down == hit {
            p.press
        } else if self.hover == hit {
            p.hover
        } else if active {
            p.selected
        } else {
            p.surface
        };
        c.fill_rounded_rect(r, CornerRadii::all(t.radii.md), bg);
        if active {
            c.fill_rounded_rect(
                Rect::new(r.x, r.y + s.s2, s.s1, (r.height - 2. * s.s2).max(0.)),
                CornerRadii::all(s.s0_5),
                p.accent_ink,
            );
        }
        let inner = r.inset(Insets::symmetric(s.s3, s.s1_5));
        let size = t.type_scale.copy;
        let text = row.summary();
        let weight = FontWeight::SemiBold;
        let w = font::measure_text(&text, size, weight)
            .width
            .min(inner.width * 0.7);
        let h = font::line_height(size).min(inner.height);
        label(
            c,
            Rect::new(inner.x, inner.y, (inner.width - w - s.s2).max(0.), h),
            &row.name,
            size,
            p.text,
            false,
        );
        line_label(
            c,
            Rect::new(inner.right() - w, inner.y, w, h),
            &text,
            size,
            weight,
            if active { p.accent_ink } else { p.text },
            false,
        );
        if let Some(mark) = &row.mark {
            let y = inner.y + h + s.s1;
            let r = Rect::new(inner.x, y, inner.width, (inner.bottom() - y).max(0.));
            if !r.is_empty() {
                mark.draw(
                    c,
                    Plot {
                        r,
                        t,
                        ink: data_color(t, 0),
                    },
                );
            }
        }
    }
}
impl Widget for SeriesChart {
    fn id(&self) -> WidgetId {
        self.control.id
    }
    fn measure(&self, c: Constraints, ctx: &UiContext<'_>) -> Size {
        let s = ctx.theme.spacing;
        let n = self.rows.len().max(1) as f32;
        c.constrain(Size::new(
            if c.max_width.is_finite() {
                c.max_width
            } else {
                s.s8 * 14.
            },
            Self::header(ctx) + n * Self::height(ctx) + (n - 1.) * s.touch_gap,
        ))
    }
    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        let t = ctx.theme;
        let s = t.spacing;
        let gap = s.touch_gap;
        self.control.bounds = r;
        let y = r.y + Self::header(ctx);
        let room = (r.bottom() - y).max(0.);
        let count = (((room + gap) / (Self::height(ctx) + gap)).floor() as usize).max(1);
        self.first = self.current / count * count;
        let n = count.min(self.rows.len() - self.first);
        let h = ((room + gap) / count.min(self.rows.len().max(1)) as f32 - gap)
            .min(Self::height(ctx) + s.s4)
            .max(0.);
        self.visible = (0..n)
            .map(|j| Rect::new(r.x, y + j as f32 * (h + gap), r.width, h))
            .collect();
        let size = ctx.control_height();
        self.pages = if count < self.rows.len() && r.width >= 2. * size + gap {
            [
                Rect::new(r.right() - 2. * size - gap, r.y, size, size),
                Rect::new(r.right() - size, r.y, size, size),
            ]
        } else {
            [Rect::ZERO; 2]
        };
        let mut sem = Semantics::new(AccessRole::Table)
            .named(&self.title)
            .described(&self.legend);
        if let Some(row) = self.rows.get(self.current) {
            sem = sem
                .with_text_value(format!("{}, {}", row.name, row.summary()))
                .with_actions(&[
                    AccessActionKind::Focus,
                    AccessActionKind::Press,
                    AccessActionKind::Increment,
                    AccessActionKind::Decrement,
                ]);
        } else {
            sem = sem.with_text_value("No data");
        }
        let mut root = LayoutNode::new(self.id(), "SeriesChart", WidgetRole::Control, r)
            .with_interactive(n > 0)
            .with_semantics(sem)
            .with_contrast(t.palette.text, t.palette.surface, false);
        for i in self.page() {
            let row = &self.rows[i];
            let bounds = self.visible[i - self.first];
            let mut node =
                LayoutNode::new(self.row_id(i), "Measurement", WidgetRole::Container, bounds)
                    .with_semantics(
                        Semantics::new(AccessRole::Row)
                            .named(&row.name)
                            .selected(i == self.current)
                            .with_place(i + 1, self.rows.len())
                            .with_actions(&[AccessActionKind::Focus, AccessActionKind::Press]),
                    );
            let cells = row
                .mark
                .as_ref()
                .map_or_else(|| vec!["No data".into()], |m| m.cells());
            let width = bounds.width / (cells.len() + 1) as f32;
            for (j, name) in std::iter::once(row.name.clone()).chain(cells).enumerate() {
                let cell = Rect::new(bounds.x + j as f32 * width, bounds.y, width, bounds.height);
                node.children.push(
                    LayoutNode::new(self.id(), "Value", WidgetRole::Container, cell)
                        .with_semantics(Semantics::new(AccessRole::Cell).named(name)),
                );
            }
            root.children.push(node);
        }
        root
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        let s = t.spacing;
        let p = &t.palette;
        let r = self.control.bounds;
        c.push_clip(r);
        let w = if self.pages[0].is_empty() {
            r.width
        } else {
            (self.pages[0].x - r.x - s.s2).max(0.)
        };
        let h = font::line_height(t.type_scale.heading);
        line_label(
            c,
            Rect::new(r.x, r.y, w, h),
            &self.title,
            t.type_scale.heading,
            FontWeight::SemiBold,
            p.text,
            false,
        );
        let detail = if self.pages[0].is_empty() {
            self.legend.clone()
        } else {
            let count = format!(
                "{}–{} of {}",
                self.first + 1,
                self.page().end,
                self.rows.len()
            );
            let full = format!("{count} · {}", self.legend);
            if font::measure_text(&full, t.type_scale.label, FontWeight::Medium).width <= w {
                full
            } else {
                count
            }
        };
        label(
            c,
            Rect::new(
                r.x,
                r.y + h + s.s1,
                w,
                font::line_height(t.type_scale.label),
            ),
            &detail,
            t.type_scale.label,
            p.muted,
            false,
        );
        for (j, b) in self.pages.iter().enumerate() {
            if b.is_empty() {
                continue;
            }
            let hit = if j == 0 { Hit::Previous } else { Hit::Next };
            let enabled = self.hit(b.center()).is_some();
            c.fill_rounded_rect(
                *b,
                CornerRadii::all(t.radii.control()),
                if self.down == Some(hit) {
                    p.press
                } else if self.hover == Some(hit) {
                    p.hover
                } else {
                    p.surface_sunken
                },
            );
            let mid = b.center();
            let dx = if j == 0 { -s.s0_5 } else { s.s0_5 };
            for dy in [-s.s1, s.s1] {
                c.draw_line(
                    Point::new(mid.x - dx, mid.y + dy),
                    Point::new(mid.x + dx, mid.y),
                    s.s0_5,
                    if enabled { p.text } else { p.border_strong },
                );
            }
        }
        if self.rows.is_empty() {
            label(
                c,
                Rect::new(r.x, r.y + Self::header(ctx), r.width, ctx.control_height()),
                "No data",
                t.type_scale.copy,
                p.muted,
                true,
            );
        }
        for i in self.page() {
            self.paint_row(c, i, self.visible[i - self.first], t);
        }
        c.pop_clip();
        self.control.focus(c, ctx);
        if ctx.is_focused(self.id()) {
            if let Some(b) = self.row_bounds(self.current) {
                c.mark_focus(b);
            }
        }
    }
    fn handle_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        if self.rows.is_empty() {
            return EventResponse::IGNORED;
        }
        let old = (self.down, self.hover);
        let (mut response, click) = self.control.handle(e, ctx);
        match e {
            Event::PointerDown {
                button: MouseButton::Left,
                pos,
                ..
            } => self.down = self.hit(*pos),
            Event::PointerMove(pos) => self.hover = self.hit(*pos),
            Event::PointerUp {
                button: MouseButton::Left,
                pos,
                ..
            } => {
                if let Some(hit) = self
                    .down
                    .take()
                    .filter(|h| click && self.hit(*pos) == Some(*h))
                {
                    self.action(hit, true);
                }
            }
            Event::FocusLost => {
                self.down = None;
                self.hover = None;
            }
            Event::KeyDown { key, .. } if ctx.is_focused(self.id()) => {
                let last = self.rows.len() - 1;
                let hit = match key {
                    Key::ArrowDown | Key::ArrowRight => Hit::Row((self.current + 1).min(last)),
                    Key::ArrowUp | Key::ArrowLeft => Hit::Row(self.current.saturating_sub(1)),
                    Key::PageUp => Hit::Previous,
                    Key::PageDown => Hit::Next,
                    Key::Home => Hit::Row(0),
                    Key::End => Hit::Row(last),
                    Key::Enter | Key::Character(' ') => Hit::Row(self.current),
                    _ => return EventResponse::IGNORED,
                };
                self.action(hit, click);
                return EventResponse::HANDLED_REPAINT;
            }
            _ => {}
        }
        response.needs_repaint |= old != (self.down, self.hover);
        response
    }
    fn handle_accessibility_action(
        &mut self,
        target: WidgetId,
        a: &AccessAction,
        ctx: &UiContext<'_>,
    ) -> EventResponse {
        if self.rows.is_empty() {
            return EventResponse::IGNORED;
        }
        let dest = if target == self.id() {
            match a {
                AccessAction::Increment => Some((self.current + 1).min(self.rows.len() - 1)),
                AccessAction::Decrement => Some(self.current.saturating_sub(1)),
                AccessAction::Press | AccessAction::Focus => Some(self.current),
                _ => None,
            }
        } else if matches!(a, AccessAction::Press | AccessAction::Focus) {
            self.page().find(|i| self.row_id(*i) == target)
        } else {
            None
        };
        if let Some(i) = dest {
            self.action(Hit::Row(i), *a == AccessAction::Press);
            EventResponse {
                request_focus: true,
                ..EventResponse::HANDLED_REPAINT
            }
        } else {
            crate::widget::keyboard_action(self, target, a, ctx)
        }
    }
}
