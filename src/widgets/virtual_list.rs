//! Virtualized list widget materializing only visible rows plus overscan.
use super::{
    Control, copy_size, label, row_gap,
    scrollable::{SmoothScroll, report_wheel},
};
use crate::{
    AccessRole, Canvas, ClipPolicy, Constraints, CornerRadii, Event, EventResponse, Insets, Key,
    LayoutNode, MouseButton, Point, Rect, Semantics, Size, UiContext, Widget, WidgetId, WidgetRole,
    collections::{Bias, Dimension, Item, SumTree, Summary},
    layout_engine::{ScrollAxes, ScrollState},
};
use std::{cell::Cell, collections::HashMap, ops::Range};

struct Row {
    id: WidgetId,
    text: String,
}

/// One row's vertical extent (height plus the gap below it) in the height index.
#[derive(Clone)]
struct Extent(f32);
/// Row count and total extent of a run of rows.
#[derive(Clone, Default)]
struct Extents {
    rows: usize,
    height: f32,
}
impl Summary for Extents {
    fn add_summary(&mut self, other: &Self) {
        self.rows += other.rows;
        self.height += other.height;
    }
}
impl Item for Extent {
    type Summary = Extents;
    fn summary(&self) -> Extents {
        Extents {
            rows: 1,
            height: self.0,
        }
    }
}
/// Row index dimension.
#[derive(Clone, Copy, Default, PartialEq, PartialOrd)]
struct RowIndex(usize);
impl Dimension<Extents> for RowIndex {
    fn add_summary(&mut self, s: &Extents) {
        self.0 += s.rows;
    }
}
/// Cumulative vertical offset dimension.
#[derive(Clone, Copy, Default, PartialEq, PartialOrd)]
struct Offset(f32);
impl Dimension<Extents> for Offset {
    fn add_summary(&mut self, s: &Extents) {
        self.0 += s.height;
    }
}

/// Above this many pending single-row updates a full rebuild is cheaper.
const INCREMENTAL_LIMIT: usize = 256;

/// Single-selection list with stable numeric keys and lazy labels. Uniform lists
/// need no per-item metadata. Measured lists keep row extents in a [`SumTree`]
/// (row count + total height), so offset → row and row → offset are `O(log n)`
/// and re-measuring one row is an `O(log n)` splice rather than a full reindex.
pub struct VirtualList {
    control: Control,
    len: usize,
    keys: Option<Vec<usize>>,
    render: Box<dyn Fn(usize) -> String>,
    heights: HashMap<usize, f32>,
    index: Option<SumTree<Extent>>,
    positions: HashMap<usize, usize>,
    pending: Vec<usize>,
    dirty: bool,
    height: f32,
    gap: f32,
    overscan: usize,
    rows: HashMap<usize, Row>,
    painted: Cell<usize>,
    label: Option<String>,
    smooth: SmoothScroll,
    scroll: ScrollState,
    selected: Option<usize>,
    hovered: Option<usize>,
    pressed: Option<usize>,
}
impl VirtualList {
    /// Sets the accessible name of the list (`"Messages"`).
    #[must_use]
    pub fn with_label(mut self, label: impl Into<String>) -> Self {
        self.label = Some(label.into());
        self
    }
    /// Starts with keys in the range 0..count. The label factory receives a key.
    pub fn new(count: usize, label: impl Fn(usize) -> String + 'static) -> Self {
        Self {
            control: Control::new(),
            len: count,
            keys: None,
            render: Box::new(label),
            heights: HashMap::new(),
            index: None,
            positions: HashMap::new(),
            pending: Vec::new(),
            dirty: true,
            height: 0.,
            gap: 0.,
            overscan: 2,
            rows: HashMap::new(),
            painted: Cell::new(0),
            label: None,
            smooth: SmoothScroll::default(),
            scroll: ScrollState::default(),
            selected: None,
            hovered: None,
            pressed: None,
        }
    }
    /// Sets the number of extra cached rows before and after the visible range.
    #[must_use]
    pub fn with_overscan(mut self, count: usize) -> Self {
        self.overscan = count;
        self
    }
    /// Assigns a measured height by key, clamped to the current control height on layout.
    pub fn set_row_height(&mut self, key: usize, height: f32) {
        if height.is_finite() && height > 0. {
            self.heights.insert(key, height);
        } else {
            self.heights.remove(&key);
        }
        if self.index.is_some() && !self.dirty {
            self.pending.push(key);
        } else {
            self.dirty = true;
        }
    }
    /// Row position of a key in the current ordering.
    fn position(&self, key: usize) -> Option<usize> {
        match &self.keys {
            Some(_) => self.positions.get(&key).copied(),
            None => (key < self.len).then_some(key),
        }
    }
    fn extent_of(&self, key: usize) -> f32 {
        self.heights
            .get(&key)
            .copied()
            .unwrap_or_default()
            .max(self.height)
            + self.gap
    }
    fn key(&self, i: usize) -> usize {
        self.keys.as_ref().map_or(i, |v| v[i])
    }
    /// Replaces the ordering, retaining selection and the first visible key's
    /// displacement. Later duplicate keys are ignored.
    pub fn set_keys(&mut self, mut keys: Vec<usize>) {
        let mut seen = std::collections::HashSet::new();
        keys.retain(|k| seen.insert(*k));
        let first = self.visible_range().start;
        let anchor =
            (first < self.len).then(|| (self.key(first), self.scroll.offset_y - self.start(first)));
        let positions: HashMap<usize, usize> =
            keys.iter().enumerate().map(|(i, &k)| (k, i)).collect();
        self.selected = self
            .selected
            .map(|i| self.key(i))
            .and_then(|k| positions.get(&k).copied());
        self.len = keys.len();
        self.keys = Some(keys);
        self.positions = positions;
        self.hovered = None;
        self.pressed = None;
        self.heights.retain(|k, _| seen.contains(k));
        self.reindex();
        self.update_content_size();
        if let Some((key, dy)) = anchor {
            if let Some(i) = self.position(key) {
                self.scroll.offset_y = self.start(i) + dy;
            }
        }
        self.refresh();
    }
    /// Current selection as a stable key.
    pub fn selected_key(&self) -> Option<usize> {
        self.selected.map(|i| self.key(i))
    }
    /// Invalidates cached labels after the backing data changes.
    pub fn invalidate(&mut self) {
        self.rows.clear();
        self.refresh();
    }
    /// Top of row `i` (the total content extent for `i == len`). `O(log n)`.
    fn start(&self, i: usize) -> f32 {
        match &self.index {
            Some(tree) => {
                let mut cursor = tree.cursor();
                cursor.seek(&RowIndex(i), Bias::Right);
                cursor.start::<Offset>().0
            }
            None => i as f32 * (self.height + self.gap),
        }
    }
    fn reindex(&mut self) {
        self.smooth.cancel();
        self.pending.clear();
        self.index = (!self.heights.is_empty()).then(|| {
            (0..self.len)
                .map(|i| Extent(self.extent_of(self.key(i))))
                .collect()
        });
        self.dirty = false;
    }
    /// Re-measures changed rows as `O(log n)` splices (or rebuilds when many changed).
    fn apply_pending(&mut self) {
        let pending = std::mem::take(&mut self.pending);
        if pending.len() > INCREMENTAL_LIMIT {
            self.reindex();
            return;
        }
        self.smooth.cancel();
        for key in pending {
            let Some(i) = self.position(key) else {
                continue;
            };
            let extent = Extent(self.extent_of(key));
            if let Some(tree) = &mut self.index {
                tree.splice(RowIndex(i)..RowIndex(i + 1), [extent]);
            }
        }
    }
    /// Room for all rows and for what a phone draws over the lower end, which changes when it is
    /// turned and while its keyboard is open.
    fn update_content_size(&mut self) {
        self.scroll.content_size = Size::new(
            self.control.bounds.width,
            (self.start(self.len) - self.gap).max(0.)
                + crate::overlay::covered_below(self.control.bounds),
        );
    }
    /// Number of rows whose top is strictly above `y`.
    fn rows_starting_before(&self, y: f32) -> usize {
        if y <= 0. || self.len == 0 {
            return 0;
        }
        match &self.index {
            Some(tree) => {
                // Row i starts before y iff row i-1 ends before y, so the answer
                // is the index of the first row ending at or after y, plus one.
                let mut cursor = tree.cursor();
                if cursor.seek(&Offset(y), Bias::Left) {
                    (cursor.start::<RowIndex>().0 + 1).min(self.len)
                } else {
                    self.len
                }
            }
            None => ((y / (self.height + self.gap)).ceil() as usize).min(self.len),
        }
    }
    /// First row whose bottom edge (excluding the gap) lies below `y`.
    fn first_row_ending_after(&self, y: f32) -> usize {
        let pitch_y = y + self.gap;
        match &self.index {
            Some(tree) => {
                let mut cursor = tree.cursor();
                cursor.seek(&Offset(pitch_y), Bias::Right);
                cursor.start::<RowIndex>().0.min(self.len)
            }
            None => ((pitch_y / (self.height + self.gap)).floor().max(0.) as usize).min(self.len),
        }
    }
    /// Indices intersecting the viewport, excluding inter-row gaps.
    pub fn visible_range(&self) -> Range<usize> {
        if self.control.bounds.is_empty() {
            return 0..0;
        }
        let y = self.scroll.offset_y;
        self.first_row_ending_after(y)..self.rows_starting_before(y + self.control.bounds.height)
    }
    /// Indices kept in memory, including overscan.
    pub fn materialized_range(&self) -> Range<usize> {
        let range = self.visible_range();
        if range.is_empty() {
            return range;
        }
        range.start.saturating_sub(self.overscan)
            ..range.end.saturating_add(self.overscan).min(self.len)
    }
    /// Number of labels actually drawn by the last paint pass.
    pub fn painted_rows(&self) -> usize {
        self.painted.get()
    }
    fn refresh(&mut self) {
        self.scroll.clamp();
        let mut old = std::mem::take(&mut self.rows);
        for i in self.materialized_range() {
            let key = self.key(i);
            let row = old.remove(&key).unwrap_or_else(|| Row {
                id: WidgetId::next(),
                text: (self.render)(key),
            });
            self.rows.insert(key, row);
        }
    }
    fn rect(&self, i: usize) -> Rect {
        let r = self.control.bounds;
        let y = self.start(i);
        Rect::new(
            r.x,
            r.y + (y - self.scroll.offset_y),
            r.width,
            self.start(i + 1) - y - self.gap,
        )
    }
    fn hit(&self, p: Point) -> Option<usize> {
        if !self.control.bounds.contains_half_open(p) {
            return None;
        }
        self.visible_range()
            .find(|&i| self.rect(i).contains_half_open(p))
    }
    fn row_target(&self, i: usize) -> ScrollState {
        let mut target = self.scroll;
        let mut r = self.rect(i);
        r.y = self.start(i);
        r.x = 0.;
        // Leave room below the row for the same system inset used in content_size.
        r.height += crate::overlay::covered_below(self.control.bounds);
        target.scroll_to_rect(r, 0.);
        target
    }
    /// Smoothly reveals a row by index after layout without changing selection.
    /// Merge the response into the host event to schedule frames. Invalid indices are ignored.
    pub fn scroll_to_row_smooth(&mut self, index: usize, c: &UiContext<'_>) -> EventResponse {
        if index >= self.len {
            return EventResponse::IGNORED;
        }
        let dest = self.row_target(index);
        let response = self.smooth.start(&mut self.scroll, dest, c);
        if response.request_tick || response.needs_repaint {
            self.hovered = None;
            self.pressed = None;
        }
        if response.needs_repaint {
            self.refresh();
        }
        response
    }
    fn select(&mut self, i: usize) {
        self.smooth.cancel();
        self.selected = Some(i);
        self.scroll = self.row_target(i);
        self.refresh();
    }
    fn fill(&self, i: usize, c: &UiContext<'_>) -> crate::Color {
        let p = &c.theme.palette;
        if self.pressed == Some(i) {
            p.press
        } else if self.selected == Some(i) {
            p.selected
        } else if self.hovered == Some(i) {
            p.hover
        } else {
            p.surface
        }
    }
}
impl Widget for VirtualList {
    fn id(&self) -> WidgetId {
        self.control.id
    }
    fn measure(&self, l: Constraints, c: &UiContext<'_>) -> Size {
        l.constrain(Size::new(
            c.theme.spacing.s8 * 8.,
            c.control_height() * self.len.min(8) as f32,
        ))
    }
    fn layout(&mut self, r: Rect, c: &UiContext<'_>) -> LayoutNode {
        self.control.bounds = r;
        self.scroll.viewport_size = r.size();
        if self.dirty || self.height != c.control_height() || self.gap != row_gap(c) {
            self.height = c.control_height();
            self.gap = row_gap(c);
            self.reindex();
        } else if !self.pending.is_empty() {
            self.apply_pending();
        }
        self.update_content_size();
        self.smooth.advance(&mut self.scroll, 0., c);
        self.refresh();
        let nodes = self
            .visible_range()
            .map(|i| {
                let row = &self.rows[&self.key(i)];
                LayoutNode::new(row.id, &row.text, WidgetRole::Control, self.rect(i))
                    .with_semantics(
                        Semantics::new(AccessRole::ListBoxOption)
                            .named(&row.text)
                            .selected(self.selected == Some(i))
                            .with_place(i + 1, self.len),
                    )
                    .with_contrast(c.theme.palette.text, self.fill(i, c), false)
            })
            .collect();
        LayoutNode::new(self.id(), "VirtualList", WidgetRole::Container, r)
            .with_semantics(
                Semantics::new(AccessRole::ListBox).named(self.label.as_deref().unwrap_or("Items")),
            )
            .with_clip_policy(ClipPolicy::ScrollViewport)
            .with_children(nodes)
    }
    fn paint(&self, canvas: &mut Canvas<'_>, c: &UiContext<'_>) {
        let t = c.theme;
        let s = t.spacing;
        let p = &t.palette;
        canvas.push_clip(self.control.bounds);
        self.painted.set(0);
        for i in self.visible_range() {
            let Some(row) = self.rows.get(&self.key(i)) else {
                continue;
            };
            let r = self.rect(i);
            canvas.fill_rounded_rect(r, CornerRadii::all(t.radii.sm), self.fill(i, c));
            if self.selected == Some(i) {
                canvas.fill_circle(Point::new(r.x + s.s3, r.center().y), s.s1, p.accent_ink);
            }
            label(
                canvas,
                r.inset(Insets::symmetric(s.s6, 0.)),
                &row.text,
                copy_size(c),
                p.text,
                false,
            );
            self.painted.set(self.painted.get() + 1);
        }
        canvas.pop_clip();
        // After the rows, which reach under it where the list fills the window.
        self.control.focus(canvas, c);
    }
    fn handle_event(&mut self, e: &Event, c: &UiContext<'_>) -> EventResponse {
        let response = self.input(e, c);
        let dt = match *e {
            Event::Tick { dt_ms } => dt_ms,
            _ => 0.,
        };
        let motion = self.smooth.advance(&mut self.scroll, dt, c);
        if motion.needs_repaint {
            self.refresh();
        }
        response.merge(motion)
    }
}
impl VirtualList {
    fn input(&mut self, e: &Event, c: &UiContext<'_>) -> EventResponse {
        match *e {
            Event::KeyDown { key, .. } if self.len > 0 && c.is_focused(self.id()) => {
                let last = self.len - 1;
                let i = self.selected.unwrap_or_default();
                let target = match key {
                    Key::Home => 0,
                    Key::End => last,
                    Key::ArrowDown => self.selected.map_or(0, |i| (i + 1).min(last)),
                    Key::ArrowUp => self.selected.map_or(last, |i| i.saturating_sub(1)),
                    Key::PageUp => self
                        .rows_starting_before(self.start(i) - self.control.bounds.height)
                        .min(i.saturating_sub(1)),
                    Key::PageDown => self
                        .rows_starting_before(self.start(i) + self.control.bounds.height)
                        .max(i + 1)
                        .min(last),
                    _ => return EventResponse::IGNORED,
                };
                self.select(target);
            }
            Event::Scroll {
                pos,
                delta_x,
                delta_y,
                ..
            } if self.control.bounds.contains_half_open(pos) => {
                self.smooth.cancel();
                let out = self
                    .scroll
                    .apply_wheel(delta_x, delta_y, ScrollAxes::VERTICAL);
                report_wheel(out);
                if !out.consumed_any() {
                    return EventResponse::IGNORED;
                }
                self.hovered = None;
                self.pressed = None;
                self.refresh();
            }
            Event::PointerMove(p) => {
                let prev = self.hovered;
                self.hovered = self.hit(p);
                return EventResponse {
                    needs_repaint: prev != self.hovered,
                    ..EventResponse::IGNORED
                };
            }
            Event::PointerDown {
                pos,
                button: MouseButton::Left,
                ..
            } => {
                self.pressed = self.hit(pos);
                if self.pressed.is_some() {
                    self.smooth.cancel();
                }
                if self.pressed.is_none() {
                    return EventResponse::IGNORED;
                }
                return EventResponse {
                    request_focus: true,
                    ..EventResponse::HANDLED_REPAINT
                };
            }
            Event::PointerUp {
                pos,
                button: MouseButton::Left,
                ..
            } if self.pressed.is_some() => {
                if let Some(i) = self.pressed.take().filter(|&i| Some(i) == self.hit(pos)) {
                    self.select(i);
                }
            }
            Event::FocusLost => {
                self.hovered = None;
                self.pressed = None;
                return EventResponse {
                    needs_repaint: true,
                    ..EventResponse::IGNORED
                };
            }
            _ => return EventResponse::IGNORED,
        }
        EventResponse::HANDLED_REPAINT
    }
}
