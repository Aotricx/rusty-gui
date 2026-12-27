//! A read-only, two-dimensional data viewport.
use super::{label, line_label};
use crate::{
    AccessAction, AccessActionKind, AccessRole, Canvas, ClipPolicy, Constraints, CornerRadii,
    Event, EventResponse, FontWeight, Insets, Key, LayoutNode, MouseButton, Point, Rect, Semantics,
    Size, UiContext, Widget, WidgetId, WidgetRole,
    layout_engine::{ScrollAxes, ScrollState},
    untrusted::display_text,
};
use std::ops::Range;

type Index = (usize, usize);
struct Cell {
    index: Index,
    id: WidgetId,
    rect: Rect,
    text: String,
}
struct Drag {
    start: Point,
    origin: Point,
    moved: bool,
}

/// A virtual grid for a dedicated page. Only visible cells are requested from
/// the source. Coordinates are zero based, in row then column order.
pub struct MatrixView {
    id: WidgetId,
    shape: Index,
    source: Box<dyn Fn(usize, usize) -> Option<String>>,
    size: Option<Size>,
    heading: String,
    header: bool,
    stride: Size,
    gap: f32,
    bounds: Rect,
    scroll: ScrollState,
    cells: Vec<Cell>,
    cursor: Option<Index>,
    pending: Option<Index>,
    drag: Option<Drag>,
    reveal: bool,
}
impl MatrixView {
    /// Creates a grid. Return None for a missing cell in a ragged row.
    pub fn new(shape: Index, source: impl Fn(usize, usize) -> Option<String> + 'static) -> Self {
        Self {
            id: WidgetId::next(),
            shape,
            source: Box::new(source),
            size: None,
            heading: "Sheet preview".into(),
            header: false,
            stride: Size::ZERO,
            gap: 0.,
            bounds: Rect::ZERO,
            scroll: ScrollState::default(),
            cells: Vec::new(),
            cursor: Self::clamped(shape, (0, 0)),
            pending: None,
            drag: None,
            reveal: true,
        }
    }
    /// Names the sheet for assistive technology.
    #[must_use]
    pub fn with_label(mut self, label: impl AsRef<str>) -> Self {
        self.heading = display_text(label.as_ref()).into_owned();
        self
    }
    /// Width and height of a cell, raised to the minimum target size if needed.
    #[must_use]
    pub fn with_cell_size(mut self, size: Size) -> Self {
        self.size = Some(size);
        self
    }
    /// Emphasizes the first row as column headers.
    #[must_use]
    pub fn with_header(mut self, header: bool) -> Self {
        self.header = header;
        self
    }
    /// Replaces the source and clamps the selection. Old accessibility actions expire.
    pub fn replace(
        &mut self,
        shape: Index,
        source: impl Fn(usize, usize) -> Option<String> + 'static,
    ) {
        self.source = Box::new(source);
        self.shape = shape;
        self.cells.clear();
        self.pending = None;
        self.drag = None;
        self.cursor = Self::clamped(shape, self.cursor.unwrap_or_default());
        self.reveal = true;
        self.update_size();
    }
    fn clamped(shape: Index, (r, c): Index) -> Option<Index> {
        Some((
            r.min(shape.0.checked_sub(1)?),
            c.min(shape.1.checked_sub(1)?),
        ))
    }
    /// Current cell, if the sheet has any cells.
    #[must_use]
    pub fn selected(&self) -> Option<Index> {
        self.cursor
    }
    /// Full displayed value of the focused cell when in view.
    #[must_use]
    pub fn selected_text(&self) -> Option<&str> {
        self.cells
            .iter()
            .find(|cell| Some(cell.index) == self.cursor)
            .map(|cell| cell.text.as_str())
    }
    /// A click, tap, assistive press or Enter. Use the row index to open a separate reader.
    pub fn take_selection(&mut self) -> Option<Index> {
        self.pending.take()
    }
    /// Intersecting row and column ranges at the current scroll position.
    #[must_use]
    pub fn visible_cells(&self) -> (Range<usize>, Range<usize>) {
        let range = |offset: f32, extent: f32, step: f32, count: usize| {
            if extent <= 0. || step <= 0. || self.cursor.is_none() {
                return 0..0;
            }
            let start = ((offset + self.gap) / step).floor() as usize;
            let end = ((offset + extent) / step).ceil() as usize;
            start.min(count)..end.min(count)
        };
        (
            range(
                self.scroll.offset_y,
                self.bounds.height,
                self.stride.height,
                self.shape.0,
            ),
            range(
                self.scroll.offset_x,
                self.bounds.width,
                self.stride.width,
                self.shape.1,
            ),
        )
    }
    fn local(&self, (r, c): Index) -> Rect {
        Rect::new(
            c as f32 * self.stride.width,
            r as f32 * self.stride.height,
            self.stride.width - self.gap,
            self.stride.height - self.gap,
        )
    }
    fn update_size(&mut self) {
        self.scroll.viewport_size = self.bounds.size();
        self.scroll.content_size = Size::new(
            (self.shape.1 as f32 * self.stride.width - self.gap).max(0.),
            (self.shape.0 as f32 * self.stride.height - self.gap).max(0.),
        );
        self.scroll.clamp();
        if self.reveal && !self.bounds.is_empty() {
            if let Some(index) = self.cursor {
                self.scroll.scroll_to_rect(self.local(index), 0.);
            }
            self.reveal = false;
        }
    }
    /// Selects and scrolls to the nearest valid cell.
    pub fn reveal(&mut self, row: usize, column: usize) {
        self.cursor = Self::clamped(self.shape, (row, column));
        self.reveal = true;
        self.update_size();
    }
    fn hit(&self, p: Point) -> Option<Index> {
        if !self.bounds.contains_half_open(p) {
            return None;
        }
        let x = p.x - self.bounds.x + self.scroll.offset_x;
        let y = p.y - self.bounds.y + self.scroll.offset_y;
        let index = (
            (y / self.stride.height) as usize,
            (x / self.stride.width) as usize,
        );
        (Self::clamped(self.shape, index) == Some(index)
            && self.local(index).contains_half_open(Point::new(x, y)))
        .then_some(index)
    }
    fn activate(&mut self, index: Index) {
        self.reveal(index.0, index.1);
        self.pending = self.cursor;
    }
}
impl Widget for MatrixView {
    fn id(&self) -> WidgetId {
        self.id
    }
    fn measure(&self, l: Constraints, c: &UiContext<'_>) -> Size {
        let s = c.theme.spacing.s8;
        l.constrain(Size::new(s * 20., s * 12.))
    }
    fn layout(&mut self, r: Rect, c: &UiContext<'_>) -> LayoutNode {
        let t = c.theme;
        let min = if c.compact {
            t.control_heights.touch
        } else {
            t.control_heights.xs
        };
        let size = self.size.unwrap_or(Size::new(
            t.spacing.s8 * 4.,
            c.control_height() + t.spacing.s2,
        ));
        self.gap = if c.compact { t.spacing.touch_gap } else { 0. };
        let step = Size::new(
            size.width.max(min) + self.gap,
            size.height.max(min) + self.gap,
        );
        self.reveal |= self.bounds.size() != r.size() || self.stride != step;
        self.stride = step;
        self.bounds = r;
        self.update_size();
        let title = if self.cursor.is_some() {
            self.heading.as_str()
        } else {
            "Empty table"
        };
        let mut node = LayoutNode::new(self.id, title, WidgetRole::Control, r)
            .with_clip_policy(ClipPolicy::ScrollViewport)
            .with_interactive(self.cursor.is_some())
            .with_semantics(Semantics::new(AccessRole::Table).named(title));
        let (rows, cols) = self.visible_cells();
        let old: std::collections::HashMap<_, _> = self
            .cells
            .drain(..)
            .map(|cell| (cell.index, cell.id))
            .collect();
        for row in rows {
            for col in cols.clone() {
                let index = (row, col);
                let rect = self
                    .scroll
                    .content_to_viewport(Point::new(r.x, r.y), self.local(index));
                let id = old.get(&index).copied().unwrap_or_else(WidgetId::next);
                let value = (self.source)(row, col).unwrap_or_default();
                let text = display_text(&value).into_owned();
                let name = format!(
                    "Row {}, column {}, {}",
                    row + 1,
                    col + 1,
                    if text.is_empty() { "Blank" } else { &text }
                );
                let role = if self.header && row == 0 {
                    AccessRole::ColumnHeader
                } else {
                    AccessRole::Cell
                };
                node.children.push(
                    LayoutNode::new(id, &name, WidgetRole::Control, rect)
                        .with_interactive(true)
                        .with_semantics(
                            Semantics::new(role)
                                .named(&name)
                                .selected(self.cursor == Some(index))
                                .with_place(row + 1, self.shape.0)
                                .with_actions(&[AccessActionKind::Focus, AccessActionKind::Press]),
                        ),
                );
                self.cells.push(Cell {
                    index,
                    id,
                    rect,
                    text,
                });
            }
        }
        node
    }
    fn paint(&self, canvas: &mut Canvas<'_>, c: &UiContext<'_>) {
        let t = c.theme;
        let p = &t.palette;
        canvas.push_clip(self.bounds);
        if self.cursor.is_none() {
            label(
                canvas,
                self.bounds,
                "Empty table",
                t.type_scale.copy,
                p.muted,
                true,
            );
        }
        for cell in &self.cells {
            let header = self.header && cell.index.0 == 0;
            let selected = Some(cell.index) == self.cursor;
            let pressed = self
                .drag
                .as_ref()
                .is_some_and(|d| !d.moved && self.hit(d.start) == Some(cell.index));
            let bg = if pressed {
                p.press
            } else if selected {
                p.selected
            } else if header {
                p.surface_sunken
            } else {
                p.surface
            };
            let r = cell.rect;
            canvas.fill_rect(r, bg);
            let stroke = t.border_width();
            canvas.fill_rect(
                Rect::new(r.x, r.bottom() - stroke, r.width, stroke),
                p.border_subtle,
            );
            canvas.fill_rect(
                Rect::new(r.right() - stroke, r.y, stroke, r.height),
                p.border_subtle,
            );
            line_label(
                canvas,
                r.inset(Insets::symmetric(t.spacing.s3, 0.)),
                &cell.text,
                t.type_scale.copy,
                if header {
                    FontWeight::SemiBold
                } else {
                    FontWeight::Regular
                },
                p.text,
                false,
            );
            if selected {
                canvas.stroke_rounded_rect(
                    r,
                    CornerRadii::ZERO,
                    t.input_border_width(),
                    p.accent_ink,
                );
                if c.is_focus_visible(self.id) {
                    canvas.draw_focus_ring(
                        r.inset(Insets::all(t.focus_width + t.focus_offset)),
                        CornerRadii::ZERO,
                        t.focus_width,
                        t.focus_offset,
                        p.focus,
                    );
                }
            }
        }
        canvas.pop_clip();
    }
    fn handle_event(&mut self, e: &Event, c: &UiContext<'_>) -> EventResponse {
        let Some((row, col)) = self.cursor else {
            return EventResponse::IGNORED;
        };
        match *e {
            Event::PointerDown {
                button: MouseButton::Left,
                pos,
                ..
            } if self.bounds.contains_half_open(pos) => {
                self.drag = Some(Drag {
                    start: pos,
                    origin: Point::new(self.scroll.offset_x, self.scroll.offset_y),
                    moved: false,
                });
            }
            Event::PointerMove(pos) => {
                let Some(d) = &mut self.drag else {
                    return EventResponse::IGNORED;
                };
                let (dx, dy) = (d.start.x - pos.x, d.start.y - pos.y);
                d.moved |= dx.abs().max(dy.abs()) > c.theme.spacing.s1;
                if d.moved {
                    self.scroll.set_offset(d.origin.x + dx, d.origin.y + dy);
                }
                return EventResponse::HANDLED_REPAINT;
            }
            Event::PointerUp {
                button: MouseButton::Left,
                pos,
                ..
            } => {
                let Some(d) = self.drag.take() else {
                    return EventResponse::IGNORED;
                };
                if !d.moved && self.hit(pos) == self.hit(d.start) {
                    if let Some(index) = self.hit(pos) {
                        self.activate(index);
                    }
                }
            }
            Event::Scroll {
                pos,
                delta_x,
                delta_y,
                ..
            } if self.bounds.contains_half_open(pos) => {
                self.drag = None;
                let wheel = self.scroll.apply_wheel(delta_x, delta_y, ScrollAxes::BOTH);
                super::scrollable::report_wheel(wheel);
                return if wheel.consumed_any() {
                    EventResponse::HANDLED_REPAINT
                } else {
                    EventResponse::IGNORED
                };
            }
            Event::KeyDown { key, .. } if c.is_focused(self.id) => {
                let page = (self.bounds.height / self.stride.height).floor().max(1.) as usize;
                let (r, k) = match key {
                    Key::ArrowDown => (row + 1, col),
                    Key::ArrowUp => (row.saturating_sub(1), col),
                    Key::ArrowRight => (row, col + 1),
                    Key::ArrowLeft => (row, col.saturating_sub(1)),
                    Key::PageDown => (row.saturating_add(page), col),
                    Key::PageUp => (row.saturating_sub(page), col),
                    Key::Home => (row, 0),
                    Key::End => (row, self.shape.1 - 1),
                    Key::Enter | Key::Character(' ') => {
                        self.pending = self.cursor;
                        (row, col)
                    }
                    _ => return EventResponse::IGNORED,
                };
                self.reveal(r, k);
            }
            Event::FocusLost => {
                self.drag = None;
                return EventResponse::IGNORED;
            }
            _ => return EventResponse::IGNORED,
        }
        EventResponse {
            request_focus: true,
            ..EventResponse::HANDLED_REPAINT
        }
    }
    fn handle_accessibility_action(
        &mut self,
        id: WidgetId,
        a: &AccessAction,
        c: &UiContext<'_>,
    ) -> EventResponse {
        if let Some(cell) = self.cells.iter().find(|cell| cell.id == id) {
            let (r, k) = cell.index;
            match a {
                AccessAction::Focus => self.reveal(r, k),
                AccessAction::Press => self.activate((r, k)),
                _ => return EventResponse::IGNORED,
            }
            return EventResponse {
                request_focus: true,
                ..EventResponse::HANDLED_REPAINT
            };
        }
        crate::widget::keyboard_action(self, id, a, c)
    }
}
