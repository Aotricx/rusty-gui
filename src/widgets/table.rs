//! Sortable tables with a scrolling body and labeled compact cards.
use super::{
    Control, Tone,
    card::{child_ctx, focus, full, ink, navigate, text_node, width},
    copy_size, label,
    list::{RowStyle, Rows},
};
use crate::{
    AccessRole, AccessSort, Canvas, Color, Constraints, CornerRadii, Event, EventResponse, Insets,
    Key, LayoutNode, Point, Rect, Semantics, Size, UiContext, Widget, WidgetId, WidgetRole,
};
use std::cmp::Ordering;
use std::collections::HashMap;

/// Ordering of an active column.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SortDirection {
    /// Smaller values first.
    Asc,
    /// Larger values first.
    Desc,
}
/// Current column and order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TableSort {
    /// Zero-based column index.
    pub column: usize,
    /// Direction of comparison.
    pub direction: SortDirection,
}
/// Cycles a header through ascending, descending and source order.
pub fn next_table_sort(current: Option<TableSort>, column: usize) -> Option<TableSort> {
    let direction = match current.filter(|s| s.column == column).map(|s| s.direction) {
        None => SortDirection::Asc,
        Some(SortDirection::Asc) => SortDirection::Desc,
        Some(SortDirection::Desc) => return None,
    };
    Some(TableSort { column, direction })
}
/// Horizontal alignment of values.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum ColumnAlign {
    /// Align to the leading edge.
    #[default]
    Start,
    /// Align to the trailing edge.
    End,
}
/// Column metadata. Positive widths are relative weights.
#[derive(Debug, Clone, PartialEq)]
pub struct TableColumn {
    /// Application key.
    pub key: String,
    /// Visible column or field name.
    pub header: String,
    /// Value alignment.
    pub align: ColumnAlign,
    /// Relative width. Invalid weights default to one.
    pub width_fraction: f32,
    /// Whether activation changes the sort order.
    pub sortable: bool,
}
impl TableColumn {
    /// Creates a start-aligned, non-sortable column.
    pub fn new(key: impl Into<String>, header: impl Into<String>) -> Self {
        Self {
            key: key.into(),
            header: header.into(),
            align: ColumnAlign::Start,
            width_fraction: 1.,
            sortable: false,
        }
    }
    /// Chooses cell alignment.
    #[must_use]
    pub fn with_align(mut self, v: ColumnAlign) -> Self {
        self.align = v;
        self
    }
    /// Chooses relative width.
    #[must_use]
    pub fn with_width_fraction(mut self, v: f32) -> Self {
        self.width_fraction = v;
        self
    }
    /// Enables or disables the interactive header.
    #[must_use]
    pub fn with_sortable(mut self, v: bool) -> Self {
        self.sortable = v;
        self
    }
    fn weight(&self) -> f32 {
        if self.width_fraction.is_finite() && self.width_fraction > 0. {
            self.width_fraction
        } else {
            1.
        }
    }
}
/// A row of textual values in column order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TableRow {
    /// Application identifier.
    pub id: String,
    /// Missing values display and compare as empty strings.
    pub cells: Vec<String>,
    order: Vec<i64>,
}
impl TableRow {
    /// Creates a row.
    pub fn new(id: impl Into<String>, cells: Vec<String>) -> Self {
        Self {
            id: id.into(),
            cells,
            order: Vec::new(),
        }
    }
    /// Numbers to sort by in place of the shown text, in column order. For cells such as `1.2M`
    /// or `$4.50`. A cell without one sorts by the number it shows, or as a word. Rows with and
    /// without one can stand in the same table.
    #[must_use]
    pub fn with_order(mut self, order: Vec<i64>) -> Self {
        self.order = order;
        self
    }
    fn compare(&self, other: &Self, i: usize) -> Ordering {
        self.worth(i).compare(&other.worth(i))
    }
    /// What the cell sorts by. It depends on this row alone, so any mix of rows has one order.
    fn worth(&self, i: usize) -> Worth<'_> {
        match self.order.get(i) {
            Some(given) => Worth::Whole(*given),
            None => Worth::shown(self.value(i)),
        }
    }
    fn value(&self, i: usize) -> &str {
        self.cells.get(i).map_or("", String::as_str)
    }
}

/// What a cell sorts by: numbers by their value and before words, words by their letters.
#[derive(Clone, Copy)]
enum Worth<'a> {
    Whole(i64),
    /// Finite, and never a negative zero.
    Real(f64),
    Word(&'a str),
}
impl<'a> Worth<'a> {
    /// The number a cell shows, also one with separators such as `1,204`.
    fn shown(cell: &'a str) -> Self {
        let grouped = || {
            let mut parts = cell.split('.').next()?.split(',').skip(1).peekable();
            parts.peek()?;
            parts.all(|p| p.len() == 3).then(|| cell.replace(',', ""))
        };
        let number = |text: &str| match text.parse() {
            Ok(whole) => Some(Self::Whole(whole)),
            Err(_) => {
                let real: f64 = text.parse().ok()?;
                real.is_finite().then_some(Self::Real(real + 0.0))
            }
        };
        number(cell)
            .or_else(|| number(&grouped()?))
            .unwrap_or(Self::Word(cell))
    }
    fn compare(&self, other: &Self) -> Ordering {
        match (self, other) {
            (Self::Whole(a), Self::Whole(b)) => a.cmp(b),
            (Self::Real(a), Self::Real(b)) => a.total_cmp(b),
            (Self::Whole(a), Self::Real(b)) => whole_and_real(*a, *b),
            (Self::Real(a), Self::Whole(b)) => whole_and_real(*b, *a).reverse(),
            (Self::Word(a), Self::Word(b)) => a.cmp(b),
            (Self::Word(_), _) => Ordering::Greater,
            (_, Self::Word(_)) => Ordering::Less,
        }
    }
}
/// Compares without rounding the whole number, which a float does above 2^53.
fn whole_and_real(whole: i64, real: f64) -> Ordering {
    const END: f64 = 9_223_372_036_854_775_808.;
    if real >= END {
        Ordering::Less
    } else if real < -END {
        Ordering::Greater
    } else {
        // In range, so nothing but the fraction is cut off.
        whole
            .cmp(&(real.trunc() as i64))
            .then_with(|| 0f64.total_cmp(&(real.fract() + 0.0)))
    }
}

/// Single-select table. Header navigation uses Left/Right and row navigation uses Up/Down.
#[derive(Debug)]
pub struct Table {
    id: WidgetId,
    columns: Vec<TableColumn>,
    headers: Vec<Control>,
    rows: Vec<TableRow>,
    source: Vec<usize>,
    sort: Option<TableSort>,
    selected: Option<usize>,
    header: Option<usize>,
    body: Rows,
    label: Option<String>,
    activated: Option<String>,
    pending_reveal: bool,
    row_ids: WidgetId,
    hints: HashMap<String, HashMap<String, (String, Tone)>>,
}
impl Table {
    /// Keeps input order until a sortable header is activated.
    pub fn new(columns: Vec<TableColumn>, rows: Vec<TableRow>) -> Self {
        let header = columns.iter().position(|c| c.sortable);
        let headers = columns
            .iter()
            .map(|col| {
                let mut h = Control::new();
                h.disabled = !col.sortable;
                h
            })
            .collect();
        Self {
            id: WidgetId::next(),
            columns,
            headers,
            source: (0..rows.len()).collect(),
            rows,
            sort: None,
            selected: None,
            header,
            body: Rows::default(),
            label: None,
            activated: None,
            pending_reveal: false,
            row_ids: WidgetId::next(),
            hints: HashMap::new(),
        }
    }
    /// Sets the accessible name of the table (`"Projects"`).
    #[must_use]
    pub fn with_label(mut self, label: impl Into<String>) -> Self {
        self.label = Some(label.into());
        self
    }
    /// Starts in an order the person chose before, as when the table is made anew.
    #[must_use]
    pub fn with_sort(mut self, sort: Option<TableSort>) -> Self {
        self.sort = sort.filter(|sort| sort.column < self.columns.len());
        self.arrange(false);
        self
    }
    /// Rows in visible order, including rows outside the viewport.
    pub fn rows(&self) -> &[TableRow] {
        &self.rows
    }
    /// Active ordering, or source order.
    pub fn sort(&self) -> Option<TableSort> {
        self.sort
    }
    /// Selected index in current sort order.
    pub fn selected_index(&self) -> Option<usize> {
        self.selected
    }
    /// Drains the key activated by click, Enter or an assistive press. Navigation alone is quiet.
    pub fn take_activated_id(&mut self) -> Option<String> {
        self.activated.take()
    }
    /// Selects a row and scrolls it into view on the next layout, including the first.
    pub fn reveal_id(&mut self, id: &str) -> bool {
        let Some(i) = self.rows.iter().position(|r| r.id == id) else {
            return false;
        };
        self.selected = Some(i);
        self.header = None;
        self.pending_reveal = true;
        true
    }
    /// Supplies an expanded value for hover, selection and assistive reading. Keys survive sorting
    /// and refresh. An empty detail removes the hint.
    pub fn set_cell_hint(
        &mut self,
        row: &str,
        column: &str,
        detail: impl Into<String>,
        tone: Tone,
    ) {
        let detail = detail.into();
        if detail.is_empty() {
            if let Some(cells) = self.hints.get_mut(row) {
                cells.remove(column);
                if cells.is_empty() {
                    self.hints.remove(row);
                }
            }
        } else {
            self.hints
                .entry(row.into())
                .or_default()
                .insert(column.into(), (detail, tone));
        }
    }
    fn hint(&self, i: usize, j: usize) -> Option<&(String, Tone)> {
        self.hints.get(&self.rows[i].id)?.get(&self.columns[j].key)
    }
    fn row_id(&self, i: usize) -> WidgetId {
        self.row_ids.derived(self.source[i] as u32)
    }
    fn activate_row(&mut self, i: usize) {
        self.header = None;
        self.selected = Some(i);
        self.activated = Some(self.rows[i].id.clone());
    }
    /// Shows other rows, as when a file was read again. The order the person chose stays, and so
    /// does the selected row when its ID is still there. Refreshing a table
    /// after scrolling away from the selection leaves it offscreen unless
    /// [Self::reveal_id] requested otherwise.
    pub fn set_rows(&mut self, rows: Vec<TableRow>) {
        let follow = self.pending_reveal
            || self
                .selected
                .is_some_and(|i| self.body.visible().contains(&i));
        let chosen = self
            .selected
            .and_then(|i| self.rows.get(i))
            .map(|row| row.id.clone());
        self.selected = chosen.and_then(|id| rows.iter().position(|row| row.id == id));
        self.source = (0..rows.len()).collect();
        self.rows = rows;
        self.row_ids = WidgetId::next();
        self.pending_reveal = follow && self.selected.is_some();
        self.body.forget();
        self.arrange(false);
    }
    fn cycle(&mut self, column: usize) {
        self.sort = next_table_sort(self.sort, column);
        self.arrange(true);
    }
    /// Puts the rows into the chosen order. `reveal` scrolls to the selected one.
    fn arrange(&mut self, reveal: bool) {
        let selected = self.selected.map(|i| self.source[i]);
        let mut paired: Vec<_> = self.source.drain(..).zip(self.rows.drain(..)).collect();
        // The source ordinal breaks ties even after switching columns or reversing.
        paired.sort_unstable_by(|(ia, a), (ib, b)| {
            let source = ia.cmp(ib);
            if let Some(sort) = self.sort {
                let cmp = a.compare(b, sort.column);
                return match sort.direction {
                    SortDirection::Asc => cmp,
                    SortDirection::Desc => cmp.reverse(),
                }
                .then(source);
            }
            source
        });
        for (i, row) in paired {
            if selected == Some(i) {
                self.selected = Some(self.rows.len());
            }
            self.source.push(i);
            self.rows.push(row);
        }
        if let Some(i) = self.selected.filter(|_| reveal) {
            self.body.reveal(i);
        }
    }
    fn header_gap(ctx: &UiContext<'_>) -> f32 {
        if ctx.compact {
            ctx.theme.spacing.touch_gap
        } else {
            ctx.theme.spacing.s2
        }
    }
    fn stacked(&self, w: f32, ctx: &UiContext<'_>) -> bool {
        ctx.compact || self.per_line(w, ctx) < self.columns.len()
    }
    fn row_height(&self, w: f32, ctx: &UiContext<'_>) -> f32 {
        let t = ctx.theme;
        if self.stacked(w, ctx) {
            (t.spacing.s4 + self.columns.len() as f32 * t.control_heights.xs)
                .max(ctx.control_height())
        } else {
            ctx.control_height() + t.spacing.s2
        }
    }
    fn per_line(&self, w: f32, ctx: &UiContext<'_>) -> usize {
        let gap = Self::header_gap(ctx);
        let min = if ctx.compact {
            ctx.control_height()
        } else {
            ctx.theme.control_heights.xs
        };
        (((w + gap) / (min.max(ctx.theme.control_heights.md * 2.) + gap)).floor() as usize)
            .min(self.columns.len())
            .max(1)
    }
    fn header_height(&self, w: f32, ctx: &UiContext<'_>) -> f32 {
        self.columns.len().div_ceil(self.per_line(w, ctx)) as f32
            * (ctx.control_height() + ctx.theme.spacing.touch_gap)
    }
    fn header_fill(&self, i: usize, ctx: &UiContext<'_>) -> Color {
        let p = &ctx.theme.palette;
        let h = &self.headers[i];
        if h.hovered && h.pressed {
            p.press
        } else if h.hovered {
            p.hover
        } else {
            p.surface_sunken
        }
    }
    fn cell(&self, row: Rect, j: usize, ctx: &UiContext<'_>) -> (Rect, Option<Rect>, Rect) {
        let t = ctx.theme;
        let s = t.spacing;
        if self.stacked(row.width, ctx) {
            let h = t.control_heights.xs;
            let r = Rect::new(
                row.x + s.s3,
                row.y + s.s2 + j as f32 * h,
                row.width - 2. * s.s3,
                h,
            );
            let field = Rect::new(r.x, r.y, r.width * 0.4, h);
            (
                r,
                Some(field),
                Rect::new(
                    field.right() + s.s2,
                    r.y,
                    r.right() - field.right() - s.s2,
                    h,
                ),
            )
        } else {
            let h = self.headers[j].bounds;
            let r = Rect::new(h.x, row.y, h.width, row.height);
            (r, None, r.inset(Insets::symmetric(s.s3, 0.)))
        }
    }
    fn row_style(&self, i: usize, ctx: &UiContext<'_>) -> RowStyle {
        let t = ctx.theme;
        let selected = Some(i) == self.selected;
        RowStyle {
            fill: self.body.fill(i, selected, t.palette.surface, t),
            selected,
            radius: if ctx.compact { t.radii.lg } else { 0. },
            divider: true,
            focused: ctx.is_focus_visible(self.id)
                && self.header.is_none()
                && i == self.selected.unwrap_or(0),
        }
    }
    fn keyboard(&mut self, key: Key) -> EventResponse {
        let len = self.columns.len();
        let enabled = |i: usize| self.columns[i].sortable;
        match key {
            Key::ArrowLeft | Key::ArrowRight | Key::Home | Key::End if self.header.is_some() => {
                self.header = navigate(self.header, len, key, enabled);
            }
            Key::ArrowUp if self.header.is_none() && self.selected.unwrap_or(0) == 0 => {
                self.header = self.columns.iter().position(|c| c.sortable);
            }
            Key::ArrowUp | Key::ArrowDown | Key::Home | Key::End if !self.rows.is_empty() => {
                if self.header.is_some() && key == Key::ArrowUp {
                    return EventResponse::IGNORED;
                }
                self.selected = if self.header.take().is_some() {
                    Some(0)
                } else {
                    navigate(self.selected, self.rows.len(), key, |_| true)
                };
                if let Some(i) = self.selected {
                    self.body.reveal(i);
                }
            }
            Key::PageUp | Key::PageDown if self.header.is_none() && !self.rows.is_empty() => {
                self.selected = self
                    .body
                    .page_target(self.selected, key == Key::PageDown, |_| true);
                if let Some(i) = self.selected {
                    self.body.reveal(i);
                }
            }
            Key::Enter | Key::Character(' ') => {
                if let Some(j) = self.header {
                    self.cycle(j);
                } else if !self.rows.is_empty() {
                    let i = *self.selected.get_or_insert(0);
                    self.activate_row(i);
                } else {
                    return EventResponse::IGNORED;
                }
            }
            _ => return EventResponse::IGNORED,
        }
        EventResponse::HANDLED_REPAINT
    }
}
impl Widget for Table {
    fn id(&self) -> WidgetId {
        self.id
    }
    fn measure(&self, c: Constraints, ctx: &UiContext<'_>) -> Size {
        let w = full(c, 0., ctx.theme).width;
        full(
            c,
            self.header_height(w, ctx)
                + Rows::extent(
                    self.rows.len(),
                    self.row_height(w, ctx),
                    super::row_gap(ctx),
                ),
            ctx.theme,
        )
    }
    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        let t = ctx.theme;
        let p = &t.palette;
        let gap = Self::header_gap(ctx);
        let per = self.per_line(r.width, ctx);
        let mut root = LayoutNode::new(self.id, "Table", WidgetRole::Container, r).with_semantics(
            Semantics::new(AccessRole::Table).named(self.label.as_deref().unwrap_or("Data table")),
        );
        let mut y = r.y;
        for (line, cols) in self.columns.chunks(per).enumerate() {
            let total: f64 = cols.iter().map(|c| f64::from(c.weight())).sum();
            let min = if ctx.compact {
                ctx.control_height()
            } else {
                t.control_heights.xs
            };
            let extra = (r.width + gap - (min + gap) * cols.len() as f32).max(0.);
            let mut x = r.x;
            for (k, col) in cols.iter().enumerate() {
                let j = line * per + k;
                let w = min + extra * (f64::from(col.weight()) / total) as f32;
                let b = Rect::new(x, y, w, ctx.control_height());
                self.headers[j].bounds = b;
                let order = match self.sort {
                    Some(s) if s.column == j => Some(match s.direction {
                        SortDirection::Asc => AccessSort::Ascending,
                        SortDirection::Desc => AccessSort::Descending,
                    }),
                    _ if col.sortable => Some(AccessSort::None),
                    _ => None,
                };
                let mut header = Semantics::new(AccessRole::ColumnHeader).named(&col.header);
                header.sort = order;
                root.children.push(
                    LayoutNode::new(self.headers[j].id, &col.header, WidgetRole::Control, b)
                        .with_semantics(header)
                        .with_interactive(col.sortable)
                        .with_contrast(p.text, self.header_fill(j, ctx), false),
                );
                x += w + gap;
            }
            y += ctx.control_height() + t.spacing.touch_gap;
        }
        let body = Rect::new(r.x, y.min(r.bottom()), r.width, r.bottom() - y);
        self.body.layout(
            body,
            self.rows.len(),
            self.row_height(r.width, ctx),
            super::row_gap(ctx),
        );
        if std::mem::take(&mut self.pending_reveal) {
            if let Some(i) = self.selected {
                self.body.reveal(i);
            }
        }
        let mut viewport = self.body.node(self.id, "Rows");
        for i in self.body.visible() {
            let data = &self.rows[i];
            let r = self.body.row(i);
            let bg = self.row_style(i, ctx).fill;
            let mut row = LayoutNode::new(self.row_id(i), &data.id, WidgetRole::Control, r)
                .with_interactive(true)
                .with_tab_index(-1)
                .with_semantics(
                    Semantics::new(AccessRole::Row)
                        .with_actions(&[
                            crate::AccessActionKind::Press,
                            crate::AccessActionKind::Focus,
                        ])
                        .named(data.value(0).to_owned())
                        .selected(self.selected == Some(i))
                        .with_place(i + 1, self.rows.len()),
                );
            for (j, col) in self.columns.iter().enumerate() {
                let (cell, field, value) = self.cell(r, j, ctx);
                let mut sem = Semantics::new(AccessRole::Cell).named(data.value(j));
                if let Some((detail, tone)) = self.hint(i, j) {
                    let prefix = match tone {
                        Tone::Warning => "Warning: ",
                        Tone::Danger => "Error: ",
                        _ => "",
                    };
                    sem = sem
                        .named(format!("{prefix}{}", data.value(j)))
                        .described(detail);
                }
                let mut node = LayoutNode::new(self.id, &col.key, WidgetRole::Container, cell)
                    .with_semantics(sem);
                if let Some(field) = field {
                    node.children.push(text_node(
                        self.id,
                        &col.header,
                        field,
                        ink(p.muted, bg, t),
                        bg,
                    ));
                }
                node.children
                    .push(text_node(self.id, data.value(j), value, p.text, bg));
                row.children.push(node);
            }
            viewport.children.push(row);
        }
        root.children.push(viewport);
        root
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        let p = &t.palette;
        let s = t.spacing;
        for (j, col) in self.columns.iter().enumerate() {
            let r = self.headers[j].bounds;
            let radius = CornerRadii::all(t.radii.sm);
            let bg = self.header_fill(j, ctx);
            c.fill_rounded_rect(r, radius, bg);
            if self.header == Some(j) && ctx.is_focus_visible(self.id) {
                let d = t.focus_width + t.focus_offset;
                focus(c, r.inset(Insets::all(d)), radius.inner(d), t);
            }
            let text_w = width(&col.header, t.type_scale.label);
            // Words that would be cut may come closer to the edges.
            let edge = if text_w <= r.width - s.s3 * 2. {
                s.s3
            } else {
                s.s1
            };
            let mut slot = r.inset(Insets::symmetric(edge, 0.));
            if col.align == ColumnAlign::End {
                let w = (text_w + if col.sortable { s.s4 } else { 0. }).min(slot.width);
                slot.x = slot.right() - w;
                slot.width = w;
            }
            let active = self.sort.filter(|v| v.column == j);
            // The words come first: a narrow column that is not sorted leaves the sign out.
            if col.sortable && (active.is_some() || text_w + s.s4 <= slot.width) {
                let x = if col.align == ColumnAlign::End {
                    let x = slot.x + s.s1;
                    slot.x += s.s4;
                    x
                } else {
                    (slot.x + text_w + s.s2 + s.s0_5).min(slot.right() - s.s1)
                };
                let y = r.center().y;
                let mut tip = |y: f32, sign: f32, color| {
                    for dx in [-s.s1, s.s1] {
                        c.draw_line(
                            Point::new(x + dx, y + sign * s.s1),
                            Point::new(x, y),
                            t.focus_width,
                            color,
                        );
                    }
                };
                if let Some(active) = active {
                    let up = active.direction == SortDirection::Asc;
                    let sign = if up { 1. } else { -1. };
                    let color = ink(p.accent_ink, bg, t);
                    tip(y - sign * s.s1, sign, color);
                    c.draw_line(
                        Point::new(x, y - sign * s.s1),
                        Point::new(x, y + sign * s.s1),
                        t.focus_width,
                        color,
                    );
                } else {
                    // Both ways, as neither is chosen.
                    let color = ink(p.muted, bg, t);
                    tip(y - s.s1 - s.s0_5, 1., color);
                    tip(y + s.s1 + s.s0_5, -1., color);
                }
                slot.width = (slot.width - s.s4).max(0.);
            }
            label(c, slot, &col.header, t.type_scale.label, p.text, false);
        }
        let body = self.body.bounds;
        if let Some(last) = self.headers.last() {
            let h = t.border_width();
            let gap = body.y - last.bounds.bottom();
            if gap >= h && body.height > 0. {
                let y = body.y - (gap + h) * 0.5;
                c.fill_rect(Rect::new(body.x, y, body.width, h), p.border_subtle);
            }
        }
        c.push_clip(body);
        for i in self.body.visible() {
            let style = self.row_style(i, ctx);
            let bg = style.fill;
            self.body.decorate(c, i, style, t);
            for (j, col) in self.columns.iter().enumerate() {
                let (_, field, mut value) = self.cell(self.body.row(i), j, ctx);
                if let Some(field) = field {
                    label(
                        c,
                        field,
                        &col.header,
                        t.type_scale.label,
                        ink(p.muted, bg, t),
                        false,
                    );
                }
                let mut text = self.rows[i].value(j);
                let mut color = p.text;
                let marked;
                if let Some((detail, tone)) = self.hint(i, j) {
                    color = ink(tone.color(t), bg, t);
                    if self.body.hovered == Some(i) || self.selected == Some(i) {
                        text = detail;
                    }
                    if matches!(tone, Tone::Warning | Tone::Danger) {
                        marked = format!("! {text}");
                        text = &marked;
                    }
                }
                // Beside their names the values stand in one column, numbers too.
                if col.align == ColumnAlign::End && field.is_none() {
                    let w = width(text, copy_size(ctx)).min(value.width);
                    value.x = value.right() - w;
                    value.width = w;
                }
                label(c, value, text, copy_size(ctx), color, false);
            }
        }
        c.pop_clip();
    }
    fn handle_accessibility_action(
        &mut self,
        target: WidgetId,
        action: &crate::AccessAction,
        ctx: &UiContext<'_>,
    ) -> EventResponse {
        use crate::AccessAction::{Focus, Press};
        if !matches!(action, Focus | Press) {
            return EventResponse::IGNORED;
        }
        if let Some(j) = self
            .headers
            .iter()
            .position(|h| h.id == target && !h.disabled)
        {
            self.header = Some(j);
            if matches!(action, Press) {
                self.cycle(j);
            }
        } else if let Some(i) = self
            .body
            .visible()
            .find(|&i| i < self.rows.len() && self.row_id(i) == target)
        {
            self.header = None;
            self.selected = Some(i);
            self.pending_reveal = true;
            if matches!(action, Press) {
                self.activate_row(i);
            }
        } else {
            return crate::widget::keyboard_action(self, target, action, ctx);
        }
        EventResponse {
            request_focus: true,
            ..EventResponse::HANDLED_REPAINT
        }
    }
    fn handle_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        let focused = ctx.is_focused(self.id);
        if let Event::KeyDown { key, .. } = *e {
            if focused {
                return self.keyboard(key);
            }
        }
        let (mut result, selected) = self.body.pointer(e, focused, |_| true);
        if let Some(i) = selected {
            self.activate_row(i);
        }

        let hit = match e {
            Event::PointerMove(pos)
            | Event::PointerDown { pos, .. }
            | Event::PointerUp { pos, .. } => self
                .headers
                .iter()
                .position(|h| h.bounds.contains_half_open(*pos)),
            _ => None,
        };
        let mut sort = None;
        for (j, h) in self.headers.iter_mut().enumerate() {
            if matches!(
                e,
                Event::PointerMove(_) | Event::PointerDown { .. } | Event::PointerUp { .. }
            ) && hit != Some(j)
                && !h.pressed
            {
                result.needs_repaint |= h.hovered;
                h.reset();
                continue;
            }
            let (response, clicked) = h.handle(e, &child_ctx(ctx, self.id, h.id));
            result = result.merge(response);
            if response.request_focus {
                self.header = Some(j);
            }
            if clicked && hit == Some(j) {
                sort = Some(j);
            }
        }
        if let Some(j) = sort {
            self.cycle(j);
        }
        result.release_focus &= !result.request_focus;
        result
    }
}
