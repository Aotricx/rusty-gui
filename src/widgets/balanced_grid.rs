//! `BalancedGrid`: a keyed, scrollable grid of arbitrary child widgets in balanced rows.
//!
//! Placement comes from the pure [`crate::layout_engine::solve_balanced_grid`] model: one row
//! for one or two items, at least two rows from three items, at most six cells a row (one on
//! compact viewports), longer rows first, and every row the same height. Children are keyed by
//! string so focus, hover, pointer capture and each child's own state follow the item through
//! reorders, inserts, removals and resizes.
//!
//! The grid draws no chrome of its own: each child paints its own tile. The only thing the grid
//! paints is a keyboard (`:focus-visible`) ring around a focused cell whose child has no
//! focusable content of its own; cells are inset by the ring's footprint so it is never clipped.
//!
//! # Input
//!
//! - **Pointer:** events go to the cell under the pointer (half-open hit testing; gaps hit
//!   nothing). A press focuses the cell and captures the pointer until release, so drags that
//!   leave the cell keep reaching it. Leaving a cell delivers a final move to it (hover exit).
//! - **Wheel:** the hovered child scrolls first; the remainder scrolls the grid when minimum
//!   sizes overflow the viewport.
//! - **Keyboard, text and IME:** go only to the focused cell. Keys the child leaves unhandled
//!   navigate: `Tab`/`Shift+Tab` visit every cell in visual order and then leave the grid;
//!   arrow keys move to the spatial neighbor. Keyboard moves scroll the target into view.

use crate::{
    AccessAction, Canvas, Constraints, CornerRadii, Event, EventResponse, Key, LayoutNode, Point,
    Rect, Scrollable, Size, UiContext, Widget, WidgetId, WidgetRole,
    layout_engine::{
        BalancedLayout, BalancedSpec, GridDirection, ScrollAxes, ScrollState, solve_balanced_grid,
    },
};

struct Cell {
    key: String,
    child: Box<dyn Widget>,
    rect: Rect,
    focusable: bool,
}

fn has_focusable(n: &LayoutNode) -> bool {
    n.interactive || n.children.iter().any(has_focusable)
}

#[derive(Default, Clone, Copy)]
struct Overrides {
    gap: Option<f32>,
    min_cell: Option<Size>,
    max_columns: Option<usize>,
    compact_max_columns: Option<usize>,
}

/// The cell collection inside the scroll viewport.
struct Cells {
    id: WidgetId,
    cells: Vec<Cell>,
    overrides: Overrides,
    /// Visible viewport size, set by the grid before each scroll layout.
    viewport: Size,
    geometry: BalancedLayout,
    focus: Option<String>,
    hover: Option<String>,
    capture: Option<String>,
    /// Whether the grid currently holds focus in its parent.
    active: bool,
    changed: Option<String>,
    reveal: bool,
}

impl Cells {
    fn spec(&self, c: &UiContext<'_>) -> BalancedSpec {
        let base = BalancedSpec::from_theme(c.theme, c.compact);
        let o = self.overrides;
        let mut spec = base;
        if let Some(gap) = o.gap {
            spec.gap = if c.compact {
                gap.max(c.theme.spacing.touch_gap)
            } else {
                gap
            };
        }
        if let Some(min) = o.min_cell {
            spec.min_cell = if c.compact {
                Size::new(
                    min.width.max(c.theme.control_heights.touch),
                    min.height.max(c.theme.control_heights.touch),
                )
            } else {
                min
            };
        }
        if let Some(n) = o.max_columns {
            spec = spec.with_max_columns(n);
        }
        if let Some(n) = o.compact_max_columns {
            spec = spec.with_compact_max_columns(n);
        }
        spec
    }

    /// Spec whose column cap is pinned to the viewport, so content wider than the viewport
    /// never changes the row split.
    fn pinned_spec(&self, c: &UiContext<'_>) -> BalancedSpec {
        let spec = self.spec(c);
        let cap = spec.columns_for(self.viewport.width);
        spec.with_max_columns(cap).with_compact_max_columns(cap)
    }

    fn ring(c: &UiContext<'_>) -> f32 {
        c.theme.focus_width + c.theme.focus_offset
    }

    /// Right and bottom gutters reserved for scrollbars, so a scrollbar's hit rail never sits
    /// on top of a cell. Mirrors `Scrollable`'s rail thickness (`control_heights.xs`, or the
    /// touch height in compact mode).
    fn gutters(&self, c: &UiContext<'_>) -> (f32, f32) {
        let min = self
            .pinned_spec(c)
            .min_content_size(self.cells.len(), self.viewport.width);
        let ring = Self::ring(c) * 2.0;
        let rail = if c.compact {
            c.control_height()
        } else {
            c.theme.control_heights.xs
        };
        let eps = 0.01;
        let mut over_y = min.height + ring > self.viewport.height + eps;
        let over_x = min.width + ring + if over_y { rail } else { 0.0 } > self.viewport.width + eps;
        over_y = over_y
            || min.height + ring + if over_x { rail } else { 0.0 } > self.viewport.height + eps;
        (
            if over_y { rail } else { 0.0 },
            if over_x { rail } else { 0.0 },
        )
    }

    fn index_of(&self, key: &str) -> Option<usize> {
        self.cells.iter().position(|cell| cell.key == key)
    }

    fn focus_index(&self) -> Option<usize> {
        self.index_of(self.focus.as_deref()?)
    }

    fn set_focus(&mut self, key: Option<String>) {
        if self.focus != key {
            self.focus = key.clone();
            self.changed = key;
        }
    }

    fn child_context<'a>(&self, c: &UiContext<'a>) -> UiContext<'a> {
        if self.active {
            UiContext {
                focused: self.focus_index().map(|i| self.cells[i].child.id()),
                ..*c
            }
        } else {
            *c
        }
    }

    fn hit(&self, pos: Point) -> Option<usize> {
        self.cells
            .iter()
            .position(|cell| cell.rect.contains_half_open(pos))
    }

    fn pointer(&mut self, e: &Event, pos: Point, c: &UiContext<'_>) -> EventResponse {
        let ctx = self.child_context(c);
        let mut result = EventResponse::IGNORED;
        let captured = self.capture.as_deref().and_then(|k| self.index_of(k));
        let target = captured.or_else(|| self.hit(pos));
        if matches!(e, Event::PointerMove(_)) {
            let hovered = self.hover.as_deref().and_then(|k| self.index_of(k));
            if hovered != target {
                if let Some(old) = hovered {
                    result = result.merge(self.cells[old].child.handle_event(e, &ctx));
                }
                self.hover = target.map(|i| self.cells[i].key.clone());
            }
        }
        let is_down = matches!(e, Event::PointerDown { .. });
        if e.is_leave() || matches!(e, Event::PointerUp { .. }) {
            self.capture = None;
        }
        let Some(i) = target else {
            if is_down {
                // A press in a gap leaves no cell focused; the viewport takes focus itself.
                self.set_focus(None);
                self.capture = None;
            }
            return result;
        };
        if is_down {
            let key = self.cells[i].key.clone();
            self.capture = Some(key.clone());
            self.set_focus(Some(key));
            self.active = true;
        }
        let ctx = self.child_context(c);
        let response = self.cells[i].child.handle_event(e, &ctx);
        if response.handled && matches!(e, Event::LongPress { .. }) {
            self.capture = Some(self.cells[i].key.clone());
        }
        result = result.merge(response);
        if is_down {
            result = result.merge(EventResponse {
                request_focus: true,
                ..EventResponse::HANDLED_REPAINT
            });
            result.release_focus = false;
        }
        result
    }

    fn navigate(&mut self, key: Key, shift: bool) -> Option<EventResponse> {
        let count = self.cells.len();
        let current = self.focus_index();
        let next = match key {
            Key::Tab => match (current, shift) {
                (None, false) => (count > 0).then_some(0),
                (None, true) => count.checked_sub(1),
                (Some(i), false) => Some(i + 1).filter(|&n| n < count),
                (Some(i), true) => i.checked_sub(1),
            },
            Key::ArrowLeft | Key::ArrowRight | Key::ArrowUp | Key::ArrowDown => {
                let dir = match key {
                    Key::ArrowLeft => GridDirection::Left,
                    Key::ArrowRight => GridDirection::Right,
                    Key::ArrowUp => GridDirection::Up,
                    _ => GridDirection::Down,
                };
                Some(self.geometry.neighbor(current?, dir)?)
            }
            _ => return None,
        };
        match next {
            Some(n) => {
                self.set_focus(Some(self.cells[n].key.clone()));
                self.reveal = true;
                Some(EventResponse {
                    request_focus: true,
                    ..EventResponse::HANDLED_REPAINT
                })
            }
            None if key == Key::Tab => {
                // Past either end: hand focus back so the parent moves on.
                self.set_focus(None);
                Some(EventResponse {
                    release_focus: true,
                    needs_repaint: true,
                    ..EventResponse::IGNORED
                })
            }
            None => None,
        }
    }
}

impl Widget for Cells {
    fn id(&self) -> WidgetId {
        self.id
    }

    fn wants_tick(&self) -> bool {
        self.cells.iter().any(|cell| cell.child.wants_tick())
    }

    fn handle_accessibility_action(
        &mut self,
        target: WidgetId,
        action: &AccessAction,
        c: &UiContext<'_>,
    ) -> EventResponse {
        let ctx = self.child_context(c);
        for i in 0..self.cells.len() {
            let mut response = self.cells[i]
                .child
                .handle_accessibility_action(target, action, &ctx);
            if super::claimed(&response) {
                if response.request_focus {
                    let previous = self.focus.clone();
                    let key = self.cells[i].key.clone();
                    self.set_focus(Some(key));
                    self.active = true;
                    self.blur(previous.as_deref(), c, &mut response);
                }
                return response;
            }
        }
        EventResponse::IGNORED
    }

    fn measure(&self, _: Constraints, c: &UiContext<'_>) -> Size {
        let min = self
            .pinned_spec(c)
            .min_content_size(self.cells.len(), self.viewport.width);
        let ring = Self::ring(c) * 2.0;
        let (right, bottom) = self.gutters(c);
        Size::new(min.width + ring + right, min.height + ring + bottom)
    }

    fn layout(&mut self, r: Rect, c: &UiContext<'_>) -> LayoutNode {
        let ring = Self::ring(c);
        let (right, bottom) = self.gutters(c);
        let inner = Rect::new(
            r.x + ring,
            r.y + ring,
            (r.width - ring * 2.0 - right).max(0.0),
            (r.height - ring * 2.0 - bottom).max(0.0),
        );
        self.geometry = solve_balanced_grid(&self.pinned_spec(c), self.cells.len(), inner);
        if self.focus.is_some() && self.focus_index().is_none() {
            self.focus = None;
        }
        let ctx = self.child_context(c);
        let mut node = LayoutNode::new(self.id, "BalancedGrid.cells", WidgetRole::Container, r);
        for (cell, rect) in self.cells.iter_mut().zip(self.geometry.rects.iter()) {
            cell.rect = *rect;
            let child = cell.child.layout(*rect, &ctx);
            cell.focusable = has_focusable(&child);
            node.children.push(child);
        }
        node
    }

    fn paint(&self, canvas: &mut Canvas<'_>, c: &UiContext<'_>) {
        let ctx = self.child_context(c);
        for cell in &self.cells {
            cell.child.paint(canvas, &ctx);
        }
        if let Some(i) = self.focus_index() {
            let cell = &self.cells[i];
            if self.active && c.focus_visible && !cell.focusable {
                let t = c.theme;
                canvas.draw_focus_ring(
                    cell.rect,
                    CornerRadii::all(t.radii.lg),
                    t.focus_width,
                    t.focus_offset,
                    t.palette.focus,
                );
            }
        }
    }

    fn handle_event(&mut self, e: &Event, c: &UiContext<'_>) -> EventResponse {
        let previous = self.focus.clone();
        let mut response = self.route(e, c);
        self.blur(previous.as_deref(), c, &mut response);
        response
    }

    fn ime_cursor_rect(&self, c: &UiContext<'_>) -> Option<Rect> {
        if !self.active {
            return None;
        }
        self.cells
            .get(self.focus_index()?)?
            .child
            .ime_cursor_rect(&self.child_context(c))
    }
}

impl Cells {
    /// Tells the cell focus moved away from.
    fn blur(&mut self, previous: Option<&str>, c: &UiContext<'_>, result: &mut EventResponse) {
        let Some(old) = previous.filter(|&old| self.focus.as_deref() != Some(old)) else {
            return;
        };
        let Some(i) = self.index_of(old) else {
            return;
        };
        let ctx = self.child_context(c);
        let response = self.cells[i].child.handle_event(&Event::FocusLost, &ctx);
        result.needs_repaint |= response.needs_repaint;
        result.request_tick |= response.request_tick;
    }

    fn route(&mut self, e: &Event, c: &UiContext<'_>) -> EventResponse {
        if matches!(
            e,
            Event::FocusLost | Event::FocusGained | Event::Tick { .. } | Event::Resize(_)
        ) {
            if matches!(e, Event::FocusLost) {
                self.capture = None;
                self.hover = None;
            }
            let ctx = self.child_context(c);
            return self
                .cells
                .iter_mut()
                .fold(EventResponse::IGNORED, |acc, cell| {
                    acc.merge(cell.child.handle_event(e, &ctx))
                });
        }
        if let Some(pos) = e.pointer_position() {
            return self.pointer(e, pos, c);
        }
        if !self.active {
            return EventResponse::IGNORED;
        }
        let ctx = self.child_context(c);
        let mut result = match self.focus_index() {
            Some(i) => self.cells[i].child.handle_event(e, &ctx),
            None => EventResponse::IGNORED,
        };
        if let Event::KeyDown { key, modifiers, .. } = *e {
            let plain = !(modifiers.ctrl || modifiers.alt || modifiers.meta);
            let arrow = matches!(
                key,
                Key::ArrowLeft | Key::ArrowRight | Key::ArrowUp | Key::ArrowDown
            );
            if !result.handled && plain && (key == Key::Tab || (arrow && !modifiers.shift)) {
                if let Some(nav) = self.navigate(key, modifiers.shift) {
                    result = nav;
                }
            }
        }
        result
    }
}

/// A keyed, balanced, scrollable grid of arbitrary child widgets.
///
/// ```no_run
/// use rusty_gui::{BalancedGrid, Card};
///
/// let mut grid = BalancedGrid::new();
/// for name in ["build", "review", "deploy"] {
///     grid.insert(name, Box::new(Card::new().with_title(name)));
/// }
/// grid.reorder(&["deploy", "build", "review"]);
/// assert_eq!(grid.keys(), vec!["deploy", "build", "review"]);
/// ```
pub struct BalancedGrid {
    id: WidgetId,
    scroll: Scrollable<Cells>,
}

impl Default for BalancedGrid {
    fn default() -> Self {
        Self::new()
    }
}

impl BalancedGrid {
    /// Creates an empty grid with theme-token spacing and minimums.
    #[must_use]
    pub fn new() -> Self {
        let cells = Cells {
            id: WidgetId::next(),
            cells: Vec::new(),
            overrides: Overrides::default(),
            viewport: Size::ZERO,
            geometry: BalancedLayout::default(),
            focus: None,
            hover: None,
            capture: None,
            active: false,
            changed: None,
            reveal: false,
        };
        Self {
            id: WidgetId::next(),
            scroll: Scrollable::new(cells).with_axes(ScrollAxes::BOTH),
        }
    }

    fn body(&self) -> &Cells {
        &self.scroll.child
    }

    fn body_mut(&mut self) -> &mut Cells {
        &mut self.scroll.child
    }

    /// Appends a keyed child (builder form of [`BalancedGrid::insert`]).
    #[must_use]
    pub fn with_cell(mut self, key: impl Into<String>, child: Box<dyn Widget>) -> Self {
        self.insert(key, child);
        self
    }

    /// Overrides the gap between cells (default `spacing.s3`). Compact mode keeps at least
    /// `spacing.touch_gap`.
    #[must_use]
    pub fn with_gap(mut self, gap: f32) -> Self {
        self.body_mut().overrides.gap = Some(if gap.is_finite() { gap.max(0.0) } else { 0.0 });
        self
    }

    /// Overrides the minimum cell size; smaller viewports scroll. Compact mode keeps every
    /// dimension at least `control_heights.touch`.
    #[must_use]
    pub fn with_min_cell_size(mut self, size: Size) -> Self {
        let clean = |v: f32| if v.is_finite() { v.max(0.0) } else { 0.0 };
        self.body_mut().overrides.min_cell = Some(Size::new(clean(size.width), clean(size.height)));
        self
    }

    /// Overrides the regular column cap (default `6`).
    #[must_use]
    pub fn with_max_columns(mut self, columns: usize) -> Self {
        self.body_mut().overrides.max_columns = Some(columns.max(1));
        self
    }

    /// Overrides the column cap on compact-width viewports (default `1`).
    #[must_use]
    pub fn with_compact_max_columns(mut self, columns: usize) -> Self {
        self.body_mut().overrides.compact_max_columns = Some(columns.max(1));
        self
    }

    /// The spec in effect for `ctx`: theme defaults plus any overrides.
    #[must_use]
    pub fn resolved_spec(&self, ctx: &UiContext<'_>) -> BalancedSpec {
        self.body().spec(ctx)
    }

    /// Inset between the grid's bounds and its cells, reserving room for focus rings.
    #[must_use]
    pub fn content_padding(ctx: &UiContext<'_>) -> f32 {
        Cells::ring(ctx)
    }

    /// Inserts `child` under `key`. A new key is appended; an existing key keeps its position
    /// and focus, and its previous child is returned.
    pub fn insert(
        &mut self,
        key: impl Into<String>,
        child: Box<dyn Widget>,
    ) -> Option<Box<dyn Widget>> {
        let key = key.into();
        let body = self.body_mut();
        if let Some(i) = body.index_of(&key) {
            return Some(std::mem::replace(&mut body.cells[i].child, child));
        }
        body.cells.push(Cell {
            key,
            child,
            rect: Rect::ZERO,
            focusable: false,
        });
        None
    }

    /// Removes and returns the child under `key`. Focus, hover and capture on it are dropped.
    pub fn remove(&mut self, key: &str) -> Option<Box<dyn Widget>> {
        let body = self.body_mut();
        let i = body.index_of(key)?;
        for slot in [&mut body.hover, &mut body.capture] {
            if slot.as_deref() == Some(key) {
                *slot = None;
            }
        }
        if body.focus.as_deref() == Some(key) {
            body.focus = None;
        }
        Some(body.cells.remove(i).child)
    }

    /// Reorders cells so the listed keys come first, in the given order. Unknown and repeated
    /// keys are ignored; unlisted cells follow in their current order. Children are moved, never
    /// rebuilt. Returns `true` if the order changed.
    pub fn reorder<S: AsRef<str>>(&mut self, keys: &[S]) -> bool {
        let body = self.body_mut();
        let before: Vec<String> = body.cells.iter().map(|c| c.key.clone()).collect();
        let mut rest: Vec<Option<Cell>> = body.cells.drain(..).map(Some).collect();
        let mut next = Vec::with_capacity(rest.len());
        for key in keys {
            if let Some(slot) = rest
                .iter_mut()
                .find(|s| s.as_ref().is_some_and(|c| c.key == key.as_ref()))
            {
                next.extend(slot.take());
            }
        }
        next.extend(rest.into_iter().flatten());
        body.cells = next;
        body.cells.iter().map(|c| &c.key).ne(before.iter())
    }

    /// Moves the cell under `key` to position `index` (clamped). Returns `false` if absent.
    pub fn move_cell(&mut self, key: &str, index: usize) -> bool {
        let body = self.body_mut();
        let Some(from) = body.index_of(key) else {
            return false;
        };
        let cell = body.cells.remove(from);
        let to = index.min(body.cells.len());
        body.cells.insert(to, cell);
        true
    }

    /// Keys in display order (row-major).
    #[must_use]
    pub fn keys(&self) -> Vec<&str> {
        self.body().cells.iter().map(|c| c.key.as_str()).collect()
    }

    /// Number of cells.
    #[must_use]
    pub fn len(&self) -> usize {
        self.body().cells.len()
    }

    /// `true` when the grid has no cells.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.body().cells.is_empty()
    }

    /// `true` when a cell exists under `key`.
    #[must_use]
    pub fn contains(&self, key: &str) -> bool {
        self.body().index_of(key).is_some()
    }

    /// The child under `key`.
    #[must_use]
    pub fn child(&self, key: &str) -> Option<&dyn Widget> {
        let body = self.body();
        Some(body.cells[body.index_of(key)?].child.as_ref())
    }

    /// The child under `key`, mutably.
    pub fn child_mut(&mut self, key: &str) -> Option<&mut Box<dyn Widget>> {
        let body = self.body_mut();
        let i = body.index_of(key)?;
        Some(&mut body.cells[i].child)
    }

    /// Window-space rectangle of the cell under `key` from the last layout (scroll applied).
    #[must_use]
    pub fn cell_rect(&self, key: &str) -> Option<Rect> {
        let body = self.body();
        Some(body.cells[body.index_of(key)?].rect)
    }

    /// Key of the cell under a window-space point (half-open; gaps return `None`).
    #[must_use]
    pub fn key_at(&self, pos: Point) -> Option<&str> {
        let body = self.body();
        body.hit(pos).map(|i| body.cells[i].key.as_str())
    }

    /// The solved geometry from the last layout, in window space with scroll applied.
    #[must_use]
    pub fn geometry(&self) -> &BalancedLayout {
        &self.body().geometry
    }

    /// Current scroll offset and extents.
    #[must_use]
    pub fn scroll_state(&self) -> ScrollState {
        self.scroll.state()
    }

    /// Key of the focused cell, if any.
    #[must_use]
    pub fn focused_key(&self) -> Option<&str> {
        self.body().focus.as_deref()
    }

    /// Focuses the cell under `key` and scrolls it into view on the next layout. The grid itself
    /// must hold focus in its parent for the child to receive input. Returns `false` if absent.
    pub fn focus_key(&mut self, key: &str) -> bool {
        let body = self.body_mut();
        if body.index_of(key).is_none() {
            return false;
        }
        body.set_focus(Some(key.to_string()));
        body.active = true;
        body.reveal = true;
        true
    }

    /// Takes the most recent focused-cell change (pointer, keyboard or [`Self::focus_key`]).
    pub fn take_focus_changed(&mut self) -> Option<String> {
        self.body_mut().changed.take()
    }

    /// The viewport owns focus (its ring, arrow-key scrolling) only while no cell is focused;
    /// otherwise focus belongs to the cell layer.
    fn scroll_context<'a>(&self, c: &UiContext<'a>) -> UiContext<'a> {
        if c.is_focused(self.id) {
            UiContext {
                focused: Some(if self.body().focus.is_some() {
                    self.body().id
                } else {
                    self.scroll.id()
                }),
                ..*c
            }
        } else {
            *c
        }
    }

    fn reveal(&mut self, c: &UiContext<'_>) {
        let body = self.body_mut();
        if !std::mem::take(&mut body.reveal) {
            return;
        }
        let Some(i) = body.focus_index() else {
            return;
        };
        let cell = body.cells[i].rect;
        let origin = body.geometry.bounds;
        let ring = Cells::ring(c);
        // `geometry.bounds` is the ring-inset content box; convert to content-local space.
        let local = Rect::new(
            cell.x - origin.x + ring,
            cell.y - origin.y + ring,
            cell.width,
            cell.height,
        );
        let ctx = self.scroll_context(c);
        self.scroll.scroll_to_rect(local, ring, &ctx);
    }
}

impl Widget for BalancedGrid {
    fn id(&self) -> WidgetId {
        self.id
    }

    fn wants_tick(&self) -> bool {
        self.scroll.wants_tick()
    }

    fn handle_accessibility_action(
        &mut self,
        target: WidgetId,
        action: &AccessAction,
        c: &UiContext<'_>,
    ) -> EventResponse {
        if target == self.id {
            return crate::widget::keyboard_action(self, target, action, c);
        }
        let ctx = self.scroll_context(c);
        self.scroll
            .handle_accessibility_action(target, action, &ctx)
    }

    fn measure(&self, l: Constraints, c: &UiContext<'_>) -> Size {
        let width = if l.max_width.is_finite() {
            l.max_width
        } else {
            self.body().viewport.width
        };
        let body = self.body();
        let min = body.spec(c).min_content_size(body.cells.len(), width);
        let ring = Cells::ring(c) * 2.0;
        let fill = |max: f32, min: f32| if max.is_finite() { max } else { min };
        l.constrain(Size::new(
            fill(l.max_width, min.width + ring),
            fill(l.max_height, min.height + ring),
        ))
    }

    fn layout(&mut self, r: Rect, c: &UiContext<'_>) -> LayoutNode {
        self.body_mut().viewport = r.size();
        self.body_mut().active = c.is_focused(self.id);
        let ctx = self.scroll_context(c);
        let mut scroll = self.scroll.layout(r, &ctx);
        if self.body().reveal {
            self.reveal(c);
            scroll = self.scroll.layout(r, &ctx);
        }
        LayoutNode::new(self.id, "BalancedGrid", WidgetRole::Container, r)
            .with_children(vec![scroll])
    }

    fn paint(&self, canvas: &mut Canvas<'_>, c: &UiContext<'_>) {
        self.scroll.paint(canvas, &self.scroll_context(c));
    }

    fn handle_event(&mut self, e: &Event, c: &UiContext<'_>) -> EventResponse {
        let is_tab = matches!(e, Event::KeyDown { key: Key::Tab, .. });
        // Nothing focused anywhere: Tab may enter the grid.
        let active = c.is_focused(self.id) || (is_tab && c.focused.is_none());
        self.body_mut().active = active;
        let ctx = if active {
            UiContext {
                focused: Some(self.id),
                ..*c
            }
        } else {
            *c
        };
        let scroll_ctx = self.scroll_context(&ctx);
        let mut response = self.scroll.handle_event(e, &scroll_ctx);
        if response.request_focus {
            self.body_mut().active = true;
        }
        if response.release_focus && !response.request_focus {
            self.body_mut().active = false;
        }
        if self.body().reveal {
            self.reveal(&scroll_ctx);
            response.needs_repaint = true;
        }
        response
    }

    fn ime_cursor_rect(&self, c: &UiContext<'_>) -> Option<Rect> {
        if !c.is_focused(self.id) {
            return None;
        }
        self.scroll.ime_cursor_rect(&self.scroll_context(c))
    }
}
