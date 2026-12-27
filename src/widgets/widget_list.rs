//! A variable-height, keyed viewport for arbitrary widgets.
mod reading;
mod routing;
use super::{RowAlign, RowPositions, row_gap, scrollable::report_wheel};
use crate::{AccessAction, CornerRadii, input::Router};
use crate::{
    AccessRole, Canvas, ClipPolicy, Constraints, Event, EventResponse, LayoutNode, Rect, Semantics,
    Size, UiContext, Widget, WidgetId, WidgetRole,
    layout_engine::{ScrollAxes, ScrollState},
};
use std::{
    collections::{HashMap, HashSet},
    hash::Hash,
    ops::Range,
};

struct Live {
    id: WidgetId,
    widget: Box<dyn Widget>,
    rect: Rect,
    visible: bool,
    focusable: bool,
    dirty: bool,
    actions: Vec<WidgetId>,
}

type ActionName<K> = Box<dyn Fn(&K) -> String>;
type Factory<K> = Box<dyn FnMut(&K) -> Box<dyn Widget>>;

/// A single scrolling viewport for rows of different heights. Use
/// [`VirtualList`](super::VirtualList) for simple string labels.
///
/// Only the visible rows and a small margin are kept alive. Keep durable
/// data such as drafts in your model or use [`shared`](crate::shared).
/// Row widgets should measure their natural height at the supplied width.
pub struct WidgetList<K> {
    id: WidgetId,
    label: String,
    positions: RowPositions<K>,
    make: Factory<K>,
    rows: HashMap<K, Live>,
    visible: Vec<K>,
    overscan: usize,
    viewport_id: WidgetId,
    history: Option<reading::History<K>>,
    frame: Rect,
    router: Router<K>,
    action_name: Option<ActionName<K>>,
    activation: Option<K>,
    pressed: Option<K>,
    row_focus: bool,
    bounds: Rect,
    scroll: ScrollState,
    gap: f32,
    target: Option<(K, RowAlign)>,
}

impl<K: Clone + Eq + Hash> WidgetList<K> {
    /// Builds each row on demand. The first occurrence of a key wins.
    pub fn new<W: Widget + 'static>(
        keys: impl IntoIterator<Item = K>,
        mut make: impl FnMut(&K) -> W + 'static,
    ) -> Self {
        let mut positions = RowPositions::new(1.);
        positions.replace(keys);
        Self {
            id: WidgetId::next(),
            label: "Items".into(),
            positions,
            make: Box::new(move |key| Box::new(make(key))),
            rows: HashMap::new(),
            visible: vec![],
            overscan: 2,
            viewport_id: WidgetId::next(),
            history: None,
            frame: Rect::ZERO,
            router: Router::new(),
            action_name: None,
            activation: None,
            pressed: None,
            row_focus: false,
            bounds: Rect::ZERO,
            scroll: ScrollState::default(),
            gap: 0.,
            target: None,
        }
    }

    /// Names this collection for assistive technology.
    #[must_use]
    pub fn with_label(mut self, label: impl Into<String>) -> Self {
        self.label = label.into();
        self
    }

    /// Keeps this many extra rows on each side of the viewport.
    #[must_use]
    pub fn with_overscan(mut self, count: usize) -> Self {
        self.overscan = count;
        self
    }

    /// Replaces the order, keeping the first visible key and its pixel inset.
    pub fn set_keys(&mut self, keys: impl IntoIterator<Item = K>) {
        let anchor = self.positions.anchor(self.scroll.offset_y);
        self.positions.replace(keys);
        self.router.retain(|k| self.positions.index(k).is_some());
        if self
            .pressed
            .as_ref()
            .is_some_and(|k| self.positions.index(k).is_none())
        {
            self.pressed = None;
        }
        self.rows.retain(|k, _| self.positions.index(k).is_some());
        self.visible.retain(|k| self.rows.contains_key(k));
        self.scroll.offset_y = anchor
            .as_ref()
            .and_then(|a| self.positions.restore(a))
            .unwrap_or_default();
    }

    /// Rebuilds a row from its source the next time it is needed. Its last
    /// measurement remains an estimate until then.
    pub fn invalidate(&mut self, key: &K) {
        if let Some(row) = self.rows.get_mut(key) {
            row.dirty = true;
        }
    }

    /// Requests alignment on the next layout. Returns false for unknown keys.
    pub fn scroll_to(&mut self, key: &K, align: RowAlign) -> bool {
        if self.positions.index(key).is_none() {
            return false;
        }
        self.target = Some((key.clone(), align));
        true
    }

    /// Keys intersecting the viewport at the last layout, in reading order.
    pub fn visible_keys(&self) -> &[K] {
        &self.visible
    }

    /// Number of live rows including overscan.
    pub fn materialized_len(&self) -> usize {
        self.rows.len()
    }

    /// Whether the latest layout or scroll reached the end.
    pub fn at_end(&self) -> bool {
        self.scroll.offset_y >= self.scroll.max_offset_y()
    }

    fn window(&self) -> Range<usize> {
        if self.bounds.is_empty() {
            return 0..0;
        }
        let mut range = self
            .positions
            .visible_range(self.scroll.offset_y, self.bounds.height);
        if !range.is_empty()
            && self.positions.top(range.start + 1) - self.gap <= self.scroll.offset_y
        {
            range.start += 1;
        }
        range
    }

    fn measure_window(&mut self, c: &UiContext<'_>) {
        let anchor = self.positions.anchor(self.scroll.offset_y);
        self.gap = row_gap(c);
        self.positions.set_estimate(c.control_height() + self.gap);
        self.positions.set_width(self.bounds.width);
        let target = self.target.take();
        let mut measured = HashSet::new();
        // Each pass measures only newly exposed rows. Re-evaluate the target
        // after measuring, including when aligning the very last row.
        loop {
            let count = self.positions.keys().len();
            self.scroll.viewport_size = self.bounds.size();
            self.scroll.content_size =
                Size::new(self.bounds.width, self.positions.top(count) - self.gap);
            // Align above the jump button. ScrollState clamps the last
            // page against the full height, where the button goes away.
            let target_height = self.bounds.height - self.footer_height(c) + self.gap;
            let y = target
                .as_ref()
                .and_then(|(k, a)| self.positions.reveal(k, *a, target_height))
                .or_else(|| anchor.as_ref().and_then(|a| self.positions.restore(a)))
                .unwrap_or_default();
            self.scroll.set_offset(0., y);
            let range = self.window();
            let keep = if range.is_empty() {
                0..0
            } else {
                range.start.saturating_sub(self.overscan)
                    ..range.end.saturating_add(self.overscan).min(count)
            };
            let mut changed = false;
            for i in keep.clone() {
                if !measured.insert(i) {
                    continue;
                }
                let key = self.positions.keys()[i].clone();
                let row = self.rows.entry(key.clone()).or_insert_with(|| Live {
                    id: WidgetId::next(),
                    widget: (self.make)(&key),
                    rect: Rect::ZERO,
                    visible: false,
                    focusable: false,
                    dirty: false,
                    actions: vec![],
                });
                if row.dirty && self.router.captured() != Some(&key) {
                    row.widget = (self.make)(&key);
                    row.dirty = false;
                }
                let size = row.widget.measure(
                    Constraints::loose(Size::new(self.bounds.width, f32::INFINITY)),
                    c,
                );
                let h = if size.height.is_finite() {
                    size.height.max(c.control_height())
                } else {
                    c.control_height()
                };
                let divider = self.divider_height(&key, c);
                self.positions.measure(&key, h + self.gap + divider);
                changed = true;
            }
            if !changed {
                self.rows.retain(|k, _| {
                    self.router.captured() == Some(k)
                        || self.router.focused() == Some(k)
                        || self.positions.index(k).is_some_and(|i| keep.contains(&i))
                });
                self.visible = self.positions.keys()[range].to_vec();
                break;
            }
        }
    }
}

impl<K: Clone + Eq + Hash> Widget for WidgetList<K> {
    fn id(&self) -> WidgetId {
        self.id
    }
    fn measure(&self, l: Constraints, c: &UiContext<'_>) -> Size {
        let n = self.positions.keys().len().min(8);
        l.constrain(Size::new(
            c.theme.spacing.s8 * 8.,
            c.control_height() * n as f32 + row_gap(c) * n.saturating_sub(1) as f32,
        ))
    }
    fn layout(&mut self, mut r: Rect, c: &UiContext<'_>) -> LayoutNode {
        self.frame = r;
        r.height = (r.height - crate::overlay::covered_below(r)).max(0.);
        self.bounds = r;
        self.prepare_history();
        self.measure_window(c);
        let jump = self.history_layout(c);
        let mut nodes = Vec::new();
        for row in self.rows.values_mut() {
            row.visible = false;
        }
        for key in &self.visible {
            let Some(i) = self.positions.index(key) else {
                continue;
            };
            let divider = self.divider_height(key, c);
            let Some(row) = self.rows.get_mut(key) else {
                continue;
            };
            let y = r.y + (self.positions.top(i) - self.scroll.offset_y);
            let full = Rect::new(r.x, y, r.width, self.positions.height(key) - self.gap);
            row.rect = Rect::new(r.x, y + divider, r.width, full.height - divider);
            let mut contents = Vec::new();
            if divider > 0. {
                if let Some(h) = &mut self.history {
                    contents.push(h.divider_node(full, divider, c));
                }
            }
            row.visible = true;
            let ctx = self.router.child_ctx(self.id, key, row.widget.id(), c);
            let child = row.widget.layout(row.rect, &ctx);
            row.focusable = super::containers::focusable(&child);
            row.actions.clear();
            routing::actions(&child, self.bounds, &mut row.actions);
            let mut semantics =
                Semantics::new(AccessRole::ListItem).with_place(i + 1, self.positions.keys().len());
            if let Some(name) = &self.action_name {
                semantics = semantics.named(name(key));
            }
            contents.push(child);
            nodes.push(
                LayoutNode::new(row.id, "Item", WidgetRole::Container, full)
                    .with_interactive(self.action_name.is_some())
                    .with_semantics(semantics)
                    .with_children(contents),
            );
        }
        if let Some(jump) = jump {
            let viewport =
                LayoutNode::new(self.viewport_id, "Rows", WidgetRole::Container, self.bounds)
                    .with_clip_policy(ClipPolicy::ScrollViewport)
                    .with_children(nodes);
            nodes = vec![viewport, jump];
        }
        LayoutNode::new(self.id, "WidgetList", WidgetRole::Container, r)
            .with_clip_policy(ClipPolicy::ScrollViewport)
            .with_semantics(Semantics::new(AccessRole::List).named(&self.label))
            .with_children(nodes)
    }
    fn paint(&self, canvas: &mut Canvas<'_>, c: &UiContext<'_>) {
        let room = c.theme.focus_width + c.theme.focus_offset;
        canvas.push_clip(self.bounds.inflate(if c.is_focus_visible(self.id) {
            room
        } else {
            0.
        }));
        for key in &self.visible {
            if let Some(row) = self.rows.get(key) {
                let ctx = self.router.child_ctx(self.id, key, row.widget.id(), c);
                let t = c.theme;
                let radii = CornerRadii::all(t.radii.sm);
                if self.action_name.is_some() {
                    if self.pressed.as_ref() == Some(key) {
                        canvas.fill_rounded_rect(row.rect, radii, t.palette.press);
                    } else if self.router.hovered() == Some(key) {
                        canvas.fill_rounded_rect(row.rect, radii, t.palette.hover);
                    }
                }
                row.widget.paint(canvas, &ctx);
                if self.row_focus && ctx.is_focus_visible(row.widget.id()) {
                    canvas.draw_focus_ring(
                        row.rect,
                        radii,
                        t.focus_width,
                        t.focus_offset,
                        t.palette.focus,
                    );
                }
            }
        }
        if let Some(h) = &self.history {
            h.paint_line(canvas, c);
        }
        canvas.pop_clip();
        if let Some(h) = &self.history {
            h.paint_jump(self.id, canvas, c);
        }
    }
    fn handle_event(&mut self, e: &Event, c: &UiContext<'_>) -> EventResponse {
        let jump = self.jump_event(e, c).unwrap_or(EventResponse::IGNORED);
        if jump.handled || jump.release_focus {
            return jump;
        }
        let before = self.scroll.offset_y;
        let result = jump.merge(self.input(e, c));
        if before != self.scroll.offset_y {
            let end = self.at_end();
            if let Some(h) = &mut self.history {
                h.position.observe(end);
            }
        }
        result
    }
    fn wants_tick(&self) -> bool {
        self.rows
            .values()
            .any(|r| r.visible && r.widget.wants_tick())
    }
    fn ime_cursor_rect(&self, c: &UiContext<'_>) -> Option<Rect> {
        let key = self.focused_key()?;
        let row = self.rows.get(key).filter(|r| r.visible)?;
        let ctx = self.router.child_ctx(self.id, key, row.widget.id(), c);
        row.widget.ime_cursor_rect(&ctx)?.intersection(&self.bounds)
    }
    fn handle_accessibility_action(
        &mut self,
        target: WidgetId,
        action: &AccessAction,
        c: &UiContext<'_>,
    ) -> EventResponse {
        if let Some(response) = self.jump_action(target, action, c) {
            return response;
        }
        self.assist(target, action, c)
    }
}
