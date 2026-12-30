//! Selectable lists and shared scrolling geometry for tabular rows.
mod actions;
mod branches;
mod multiple;
mod query;
pub mod suggestion_list;
use super::{
    card::{focus, full, ink, navigate, text_node, width},
    copy_size, label,
};
use crate::{
    AccessRole, Canvas, ClipPolicy, Color, Constraints, CornerRadii, Event, EventResponse, Insets,
    Key, LayoutNode, MouseButton, Point, Rect, Semantics, Size, Theme, UiContext, Widget, WidgetId,
    WidgetRole,
    event::is_shortcut,
    font,
    overlay::{scrolled_height, uncovered},
};
pub(super) use actions::Leading;
pub use actions::{ActionList, ListAction};

/// The data for a selectable list row.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ListRowItem {
    /// Stable application identifier.
    pub id: String,
    /// Primary label.
    pub title: String,
    /// Optional second line.
    pub description: Option<String>,
    /// Optional trailing metadata.
    pub meta: Option<String>,
    /// Optional trailing status pill.
    pub badge: Option<String>,
    /// Initial selection.
    pub selected: bool,
    /// Excludes the row from pointer and keyboard selection.
    pub disabled: bool,
    /// How far the row is set in. See [`Self::at_depth`].
    pub depth: usize,
    /// Whether a row with others below it is open. See [`Self::branch`].
    pub expanded: Option<bool>,
}
impl ListRowItem {
    /// Creates an enabled row.
    pub fn new(id: impl Into<String>, title: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            title: title.into(),
            ..Self::default()
        }
    }
    /// Adds supporting text.
    #[must_use]
    pub fn with_description(mut self, s: impl Into<String>) -> Self {
        self.description = Some(s.into());
        self
    }
    /// Adds metadata.
    #[must_use]
    pub fn with_meta(mut self, s: impl Into<String>) -> Self {
        self.meta = Some(s.into());
        self
    }
    /// Adds a status pill.
    #[must_use]
    pub fn with_badge(mut self, s: impl Into<String>) -> Self {
        self.badge = Some(s.into());
        self
    }
    /// Sets initial selection.
    #[must_use]
    pub fn with_selected(mut self, v: bool) -> Self {
        self.selected = v;
        self
    }
    /// Disables input.
    #[must_use]
    pub fn with_disabled(mut self, v: bool) -> Self {
        self.disabled = v;
        self
    }
}
/// Short name for the data rendered in a list row.
pub type ListRow = ListRowItem;
/// List spacing and separators.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ListVariant {
    /// Standard rows with hairlines.
    #[default]
    Default,
    /// Tighter rows with hairlines.
    Dense,
    /// Rounded highlights with outer gutters.
    Inset,
    /// Rounded highlights without outer gutters.
    Plain,
}

// Fixed-stride viewport. Only visible rows need layout nodes or painting.
#[derive(Debug, Default)]
pub(super) struct Rows {
    pub bounds: Rect,
    height: f32,
    gap: f32,
    len: usize,
    offset: f32,
    pub(super) hovered: Option<usize>,
    pressed: Option<usize>,
}
impl Rows {
    /// The rows are others now: nothing is hovered or pressed until the pointer says so again.
    pub fn forget(&mut self) {
        (self.hovered, self.pressed) = (None, None);
    }
    pub fn extent(len: usize, h: f32, gap: f32) -> f32 {
        (len as f32 * (h + gap) - gap).max(0.)
    }
    pub fn layout(&mut self, bounds: Rect, len: usize, height: f32, gap: f32) {
        self.bounds = bounds;
        self.height = height;
        self.gap = gap;
        self.len = len;
        self.scroll(0.);
    }
    fn scroll(&mut self, delta: f32) {
        let content = Self::extent(self.len, self.height, self.gap);
        let max = (scrolled_height(content, self.bounds) - self.bounds.height).max(0.);
        let old = self.offset;
        self.offset = (old + delta).clamp(0., max);
        if old != self.offset {
            self.hovered = None;
            self.pressed = None;
        }
    }
    pub fn visible(&self) -> std::ops::Range<usize> {
        let stride = self.height + self.gap;
        (self.offset / stride) as usize
            ..(((self.offset + self.bounds.height) / stride).ceil() as usize).min(self.len)
    }
    pub fn row(&self, i: usize) -> Rect {
        let b = self.bounds;
        Rect::new(
            b.x,
            b.y + i as f32 * (self.height + self.gap) - self.offset,
            b.width,
            self.height,
        )
    }
    pub fn reveal(&mut self, i: usize) {
        let r = self.row(i);
        self.scroll(if r.y < self.bounds.y {
            r.y - self.bounds.y
        } else {
            (r.bottom() - uncovered(self.bounds).bottom()).max(0.)
        });
    }
    /// The row PageUp or PageDown selects: one viewport of rows away from `current`,
    /// landing on an enabled row.
    pub fn page_target(
        &self,
        current: Option<usize>,
        down: bool,
        enabled: impl Fn(usize) -> bool,
    ) -> Option<usize> {
        let last = self.len.checked_sub(1)?;
        let stride = (self.height + self.gap).max(1.);
        let page = (((self.bounds.height + self.gap) / stride).floor() as usize).max(1);
        let from = current.unwrap_or(0);
        if down {
            let target = from.saturating_add(page).min(last);
            (target..self.len)
                .find(|&i| enabled(i))
                .or_else(|| (0..target).rev().find(|&i| enabled(i)))
        } else {
            let target = from.saturating_sub(page).min(last);
            (0..=target)
                .rev()
                .find(|&i| enabled(i))
                .or_else(|| (target + 1..self.len).find(|&i| enabled(i)))
        }
    }
    pub fn node(&self, id: WidgetId, name: &str) -> LayoutNode {
        LayoutNode::new(id, name, WidgetRole::Container, self.bounds)
            .with_clip_policy(ClipPolicy::ScrollViewport)
    }
    fn hit(&self, p: Point, enabled: &impl Fn(usize) -> bool) -> Option<usize> {
        if !self.bounds.contains_half_open(p) {
            return None;
        }
        let i = ((p.y - self.bounds.y + self.offset) / (self.height + self.gap)) as usize;
        (i < self.len && self.row(i).contains_half_open(p) && enabled(i)).then_some(i)
    }
    pub fn pointer(
        &mut self,
        e: &Event,
        focused: bool,
        enabled: impl Fn(usize) -> bool,
    ) -> (EventResponse, Option<usize>) {
        let old = self.hovered;
        match *e {
            Event::PointerMove(p) => self.hovered = self.hit(p, &enabled),
            Event::PointerDown {
                pos,
                button: MouseButton::Left,
                ..
            } => {
                self.hovered = self.hit(pos, &enabled);
                self.pressed = self.hovered;
                if self.pressed.is_some() {
                    return (
                        EventResponse {
                            request_focus: true,
                            ..EventResponse::HANDLED_REPAINT
                        },
                        None,
                    );
                }
                return (
                    EventResponse {
                        release_focus: focused,
                        needs_repaint: focused || old != self.hovered,
                        ..EventResponse::IGNORED
                    },
                    None,
                );
            }
            Event::PointerUp {
                pos,
                button: MouseButton::Left,
                ..
            } if self.pressed.is_some() => {
                self.hovered = self.hit(pos, &enabled);
                return (
                    EventResponse::HANDLED_REPAINT,
                    self.pressed.take().filter(|&i| Some(i) == self.hovered),
                );
            }
            Event::Scroll { pos, delta_y, .. } if self.bounds.contains_half_open(pos) => {
                let prev = self.offset;
                self.scroll(delta_y);
                if self.offset != prev {
                    return (EventResponse::HANDLED_REPAINT, None);
                }
            }
            Event::FocusLost => {
                self.hovered = None;
                self.pressed = None;
            }
            _ => {}
        }
        (
            EventResponse {
                needs_repaint: old != self.hovered,
                ..EventResponse::IGNORED
            },
            None,
        )
    }
    pub fn fill(&self, i: usize, selected: bool, base: Color, t: &Theme) -> Color {
        let p = &t.palette;
        if self.hovered == Some(i) {
            if self.pressed == Some(i) {
                p.press
            } else {
                p.hover
            }
        } else if selected {
            p.selected
        } else {
            base
        }
    }
    pub fn decorate(&self, c: &mut Canvas<'_>, i: usize, style: RowStyle, t: &Theme) {
        let p = &t.palette;
        let r = self.row(i);
        let radius = CornerRadii::all(style.radius);
        // Without lines between them, rows at rest leave a dialog or a card behind them as it is.
        if style.divider || style.fill != p.bg {
            c.fill_rounded_rect(r, radius, style.fill);
        }
        if style.selected {
            c.fill_rounded_rect(
                Rect::new(
                    r.x + t.spacing.s1,
                    r.y + t.spacing.s2,
                    t.spacing.s1,
                    r.height - t.spacing.s4,
                ),
                CornerRadii::all(t.radii.pill),
                ink(p.accent_ink, style.fill, t),
            );
        }
        if style.focused {
            let pad = t.focus_width + t.focus_offset;
            focus(c, r.inset(Insets::all(pad)), radius.inner(pad), t);
        }
        if style.divider && i + 1 < self.len {
            let h = t.border_width();
            let y = if self.gap >= h {
                r.bottom() + (self.gap - h) * 0.5
            } else {
                r.bottom() - h
            };
            c.fill_rect(Rect::new(r.x, y, r.width, h), p.border_subtle);
        }
    }
}
#[derive(Clone, Copy)]
pub(super) struct RowStyle {
    pub fill: Color,
    pub radius: f32,
    pub selected: bool,
    pub focused: bool,
    pub divider: bool,
}

/// Selectable list with keyboard navigation and scroll-to-selection.
#[derive(Debug)]
pub struct List {
    id: WidgetId,
    // Reader presses target the displayed row, even if the list has a different cursor.
    // An old snapshot must not target a new item at the same index.
    row_ids: WidgetId,
    arrow_ids: WidgetId,
    items: Vec<ListRowItem>,
    variant: ListVariant,
    rows: Rows,
    selected: Option<usize>,
    activated: bool,
    multiple: Option<Box<multiple::Multiple>>,
    selection_changed: bool,
    accessories: actions::Accessories,
    excerpts: bool,
    headings: Vec<usize>,
    marks: query::Marks,
    reveal_selection: bool,
    descriptions: bool,
    label: Option<String>,
    /// Some row opens, so all leave room for the arrow.
    branches: bool,
    arrow_down: Option<usize>,
    toggled: Option<(String, bool)>,
    letters: bool,
}
impl List {
    /// Uses the first enabled row marked selected, if any.
    pub fn new(items: Vec<ListRowItem>) -> Self {
        let selected = items.iter().position(|x| x.selected && !x.disabled);
        let descriptions = items.iter().any(|x| x.description.is_some());
        let branches = items.iter().any(|x| x.expanded.is_some());
        Self {
            id: WidgetId::next(),
            row_ids: WidgetId::next(),
            arrow_ids: WidgetId::next(),
            items,
            variant: ListVariant::Default,
            rows: Rows::default(),
            selected,
            activated: false,
            multiple: None,
            selection_changed: false,
            accessories: Default::default(),
            excerpts: false,
            headings: Vec::new(),
            marks: Default::default(),
            reveal_selection: false,
            descriptions,
            label: None,
            branches,
            arrow_down: None,
            toggled: None,
            letters: false,
        }
    }
    /// Sets the accessible name of the list (`"Collections"`).
    #[must_use]
    pub fn with_label(mut self, label: impl Into<String>) -> Self {
        self.label = Some(label.into());
        self
    }
    /// Changes row chrome and density.
    #[must_use]
    pub fn with_variant(mut self, v: ListVariant) -> Self {
        self.variant = v;
        self
    }
    /// Shows other rows, as when a file was read again. The selected row stays selected when its ID
    /// is still there, and the list stays where it was scrolled to.
    pub fn set_items(&mut self, items: Vec<ListRowItem>) {
        self.row_ids = WidgetId::next();
        self.arrow_ids = WidgetId::next();
        self.accessories.refresh(&self.items, &items);
        self.refresh_selection(&items);
        self.descriptions = items.iter().any(|row| row.description.is_some());
        self.branches = items.iter().any(|row| row.expanded.is_some());
        self.arrow_down = None;
        self.items = items;
        self.rows.forget();
    }
    /// Whether the bottom of the last row has come into view after layout or scrolling.
    /// False for an empty list. Useful for requesting another page before calling
    /// [`set_items`](Self::set_items) with the longer list.
    #[must_use]
    pub fn at_end(&self) -> bool {
        let rows = &self.rows;
        !self.items.is_empty()
            && rows.len == self.items.len()
            && rows.bounds.height > 0.
            && rows.offset >= Rows::extent(rows.len, rows.height, rows.gap) - rows.bounds.height
    }
    /// Selected cursor row, or the first chosen row when the cursor was toggled off.
    pub fn selected_index(&self) -> Option<usize> {
        self.selected.filter(|&i| self.is_chosen(i)).or_else(|| {
            self.multiple.as_ref()?;
            self.items
                .iter()
                .enumerate()
                .position(|(i, _)| self.is_chosen(i))
        })
    }
    /// Selects the row with this ID, as when the application opened something from elsewhere, and
    /// brings it into view. `None`, or an ID that is not in the list, leaves nothing selected.
    pub fn set_selected_id(&mut self, id: Option<&str>) {
        if let Some(i) = self
            .items
            .iter()
            .position(|row| !row.disabled && Some(row.id.as_str()) == id)
        {
            self.choose_one(i);
        } else {
            self.clear_selection();
        }
        self.reveal_selection = self.selected.is_some();
    }
    /// Enabled row underneath the pointer.
    pub fn hovered_index(&self) -> Option<usize> {
        self.rows.hovered
    }
    /// Consumes the last click or Enter activation.
    pub fn was_activated(&mut self) -> bool {
        std::mem::take(&mut self.activated)
    }
    pub(super) fn current(&self) -> Option<&ListRowItem> {
        self.cursor().and_then(|i| self.items.get(i))
    }
    fn cursor(&self) -> Option<usize> {
        self.selected
            .or_else(|| self.items.iter().position(|x| !x.disabled))
    }
    /// Height of the words beside a title. With excerpts they share its line.
    fn trailing_height(&self, ctx: &UiContext<'_>) -> f32 {
        if self.excerpts {
            font::line_height(copy_size(ctx))
        } else {
            ctx.theme.control_heights.xs
        }
    }
    fn avatar_side(ctx: &UiContext<'_>) -> f32 {
        ctx.theme.control_heights.md
            + if ctx.compact {
                ctx.theme.spacing.s2
            } else {
                0.
            }
    }
    fn metrics(&self, ctx: &UiContext<'_>) -> (f32, f32, f32) {
        let t = ctx.theme;
        let s = t.spacing;
        let dense = self.variant == ListVariant::Dense;
        let line = font::line_height(copy_size(ctx))
            + if self.descriptions {
                s.s0_5 + font::line_height(t.type_scale.label) * if self.excerpts { 2. } else { 1. }
            } else {
                0.
            };
        let line = if self.accessories.avatars + self.accessories.pairs != 0 {
            line.max(Self::avatar_side(ctx))
        } else {
            line
        };
        let h = (line + if dense { s.s2 } else { s.s4 }).max(if dense && !ctx.compact {
            t.control_heights.xs
        } else {
            ctx.control_height()
        });
        (
            h,
            if ctx.compact {
                s.touch_gap
            } else if matches!(self.variant, ListVariant::Inset | ListVariant::Plain) {
                s.s1
            } else {
                0.
            },
            if self.variant == ListVariant::Inset {
                s.s2
            } else {
                0.
            },
        )
    }
    fn style(&self, i: usize, ctx: &UiContext<'_>, cursor: Option<usize>) -> RowStyle {
        let t = ctx.theme;
        let selected = self.is_chosen(i);
        let divider = matches!(self.variant, ListVariant::Default | ListVariant::Dense);
        RowStyle {
            selected,
            fill: self.rows.fill(
                i,
                selected,
                if divider {
                    t.palette.surface
                } else {
                    t.palette.bg
                },
                t,
            ),
            radius: if divider { 0. } else { t.radii.md },
            focused: !self.accessories.focused()
                && cursor == Some(i)
                && ctx.is_focus_visible(self.id),
            divider,
        }
    }
    fn slots(&self, i: usize, ctx: &UiContext<'_>) -> [Rect; 5] {
        let t = ctx.theme;
        let s = t.spacing;
        let item = &self.items[i];
        let mut r = self.body(i, ctx).inset(Insets::symmetric(s.s3, 0.));
        let leading = self.accessory(i).and_then(|a| a.leading.as_ref());
        let marks = self.branch_room(i, ctx)
            + if self.show_checks() { s.s5 + s.s2 } else { 0. }
            + if self.accessories.mark_column {
                s.s4
            } else {
                0.
            };
        let side = if self.accessories.avatars + self.accessories.pairs != 0 {
            Self::avatar_side(ctx)
        } else {
            s.s5
        };
        let gap = if self.accessories.avatars + self.accessories.pairs != 0 {
            s.s3
        } else {
            s.s2
        };
        let art_x = r.x + marks;
        let art_width = if self.accessories.pairs > 0 {
            side + s.s4
        } else {
            side
        };
        let start = marks
            + if leading.is_some() {
                art_width + gap
            } else {
                0.
            };
        r.x += start;
        r.width = (r.width - start).max(0.);
        let h = font::line_height(copy_size(ctx));
        // One line of an excerpt stands in the middle, not where two would begin.
        let two = item.description.as_ref().is_some_and(|v| {
            self.excerpts && (v.contains('\n') || width(v, t.type_scale.label) > r.width)
        });
        let lines = if two { 2. } else { 1. };
        let (gap_y, d) = if item.description.is_some() {
            (s.s0_5, font::line_height(t.type_scale.label) * lines)
        } else {
            (0., 0.)
        };
        let top = r.center().y - (h + gap_y + d) * 0.5;
        let middle = if self.excerpts {
            top + h * 0.5
        } else {
            r.center().y
        };
        let high = self.trailing_height(ctx);
        let mut end = r.right();
        let mut trailing = |text: &Option<String>, pad: f32, most: f32| {
            let w = text.as_ref().map_or(0., |v| {
                (width(v, t.type_scale.label).ceil() + pad).min(r.width * most)
            });
            let slot = Rect::new(end - w, middle - high * 0.5, w, high);
            if w > 0. {
                end -= w + s.s2;
            }
            slot
        };
        // The time of a message ends its first line, so the status stands before it.
        let (meta, badge) = if self.excerpts {
            let meta = trailing(&item.meta, 0., 0.35);
            (meta, trailing(&item.badge, s.s4, 0.3))
        } else {
            let badge = trailing(&item.badge, s.s4, 0.25);
            (trailing(&item.meta, 0., 0.4), badge)
        };
        let title = Rect::new(r.x, top, (end - r.x).max(0.), h);
        let below = if self.excerpts { r.width } else { title.width };
        let art_y = self.rows.row(i).center().y - side * 0.5;
        [
            title,
            Rect::new(r.x, title.bottom() + gap_y, below, d),
            meta,
            badge,
            Rect::new(art_x, art_y, art_width, side),
        ]
    }
}
impl Widget for List {
    fn id(&self) -> WidgetId {
        self.id
    }
    fn measure(&self, c: Constraints, ctx: &UiContext<'_>) -> Size {
        let (h, g, p) = self.metrics(ctx);
        full(c, Rows::extent(self.items.len(), h, g) + p * 2., ctx.theme)
    }
    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        let (h, g, pad) = self.metrics(ctx);
        self.rows
            .layout(r.inset(Insets::all(pad)), self.items.len(), h, g);
        if std::mem::take(&mut self.reveal_selection) {
            if let Some(i) = self.selected {
                self.rows.reveal(i);
                if i > 0
                    && self.headings.binary_search(&(i - 1)).is_ok()
                    && h * 2. + g <= self.rows.bounds.height
                {
                    self.rows.reveal(i - 1);
                }
            } else {
                self.rows.scroll(-self.rows.offset);
            }
        }
        self.reveal_command(ctx);
        let mut root = self
            .rows
            .node(self.id, "List")
            .with_semantics(self.list_semantics());
        root.bounds = r;
        let t = ctx.theme;
        let p = &t.palette;
        let cursor = self.cursor();
        for i in self.rows.visible() {
            let item = &self.items[i];
            let bg = self.style(i, ctx, cursor).fill;
            let muted = ink(p.muted, bg, t);
            let before = self.headings.partition_point(|&at| at < i);
            if self.headings.get(before) == Some(&i) {
                root.children.push(
                    LayoutNode::new(self.id, &item.title, WidgetRole::Text, self.rows.row(i))
                        .with_semantics(Semantics::new(AccessRole::Heading(2)).named(&item.title))
                        .with_contrast(muted, bg, false),
                );
                continue;
            }
            let presence = match self.accessory(i).and_then(|a| a.leading.as_ref()) {
                Some(Leading::Avatar(face)) => face.presence(),
                _ => None,
            };
            let description = [
                presence.as_deref(),
                self.accessory(i).filter(|a| a.unread).map(|_| "Unread"),
                item.description.as_deref(),
                item.meta.as_deref(),
                item.badge.as_deref(),
            ]
            .into_iter()
            .flatten()
            .collect::<Vec<_>>()
            .join(", ");
            let mut state = Semantics::new(AccessRole::ListBoxOption)
                .named(&item.title)
                .described(description)
                .selected(self.is_chosen(i))
                .with_place(i + 1 - before, self.items.len() - self.headings.len())
                .disabled(item.disabled);
            if self.branches {
                state = state.with_level(item.depth + 1);
            }
            let mut row = LayoutNode::new(
                self.row_ids.derived(i as u32),
                &item.id,
                WidgetRole::Control,
                self.body(i, ctx),
            )
            .with_semantics(state)
            .with_interactive(!item.disabled);
            let [title, desc, meta, badge, art] = self.slots(i, ctx);
            row.children.push(text_node(
                self.id,
                &item.title,
                title,
                if item.disabled { muted } else { p.text },
                bg,
            ));
            for (s, r) in [(&item.description, desc), (&item.meta, meta)] {
                if let Some(v) = s {
                    row.children.push(text_node(self.id, v, r, muted, bg));
                }
            }
            if let Some(s) = &item.badge {
                row.children
                    .push(text_node(self.id, s, badge, p.text, p.surface_sunken));
            }
            if let (Some(r), Some(open)) = (self.arrow(i, ctx), item.expanded) {
                // It has a name and a place of its own, so that a screen reader can press it.
                let id = self.arrow_ids.derived(i as u32);
                let arrow = Semantics::new(AccessRole::Button)
                    .named(&item.title)
                    .expanded(open)
                    .disabled(item.disabled);
                row.children.push(
                    LayoutNode::new(id, "arrow", WidgetRole::Control, r)
                        .with_semantics(arrow)
                        .with_interactive(!item.disabled),
                );
            }
            match self
                .accessories
                .items
                .get_mut(&item.id)
                .and_then(|a| a.leading.as_mut())
            {
                Some(Leading::Avatar(face)) => row.children.push(face.layout_row(art, ctx)),
                Some(Leading::Pair(pair)) => row.children.push(pair.layout(art, ctx)),
                _ => {}
            }
            root.children.push(row);
        }
        root
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        let p = &t.palette;
        let cursor = self.cursor();
        c.push_clip(self.rows.bounds);
        for i in self.rows.visible() {
            let item = &self.items[i];
            let style = self.style(i, ctx, cursor);
            let muted = ink(p.muted, style.fill, t);
            if self.headings.binary_search(&i).is_ok() {
                let r = self.rows.row(i).inset(Insets::symmetric(t.spacing.s3, 0.));
                super::line_label(
                    c,
                    r,
                    &item.title,
                    t.type_scale.label,
                    crate::FontWeight::SemiBold,
                    muted,
                    false,
                );
                continue;
            }
            self.rows.decorate(c, i, style, t);
            let [title, desc, meta, badge, art] = self.slots(i, ctx);
            let mut x = self.body(i, ctx).x + t.spacing.s3;
            let y = self.body(i, ctx).center().y;
            if self.show_checks() {
                let size = t.spacing.s5;
                if self.is_chosen(i) {
                    super::draw_icon(
                        c,
                        Rect::new(x, y - size * 0.5, size, size),
                        crate::IconName::Check,
                        t.input_border_width(),
                        ink(p.accent_ink, style.fill, t),
                    );
                }
                x += size + t.spacing.s2;
            }
            if let Some(r) = self.arrow(i, ctx) {
                self.paint_arrow(c, i, muted, t, r);
            }
            x += self.branch_room(i, ctx);
            let unread = self.accessory(i).is_some_and(|a| a.unread);
            if unread {
                c.fill_circle(
                    Point::new(x + t.spacing.s1, y),
                    t.spacing.s1,
                    ink(p.accent_ink, style.fill, t),
                );
            }
            match self.accessory(i).and_then(|a| a.leading.as_ref()) {
                Some(Leading::Icon(icon)) => super::draw_icon(
                    c,
                    art.inset(Insets::symmetric(
                        (art.width - t.spacing.s5) * 0.5,
                        (art.height - t.spacing.s5) * 0.5,
                    )),
                    *icon,
                    t.input_border_width(),
                    muted,
                ),
                Some(Leading::Avatar(face)) => face.paint(c, ctx),
                Some(Leading::Pair(pair)) => pair.paint(c, ctx),
                None => {}
            }
            let title_ink = if item.disabled { muted } else { p.text };
            if self.marks.is_empty() {
                super::line_label(
                    c,
                    title,
                    &item.title,
                    copy_size(ctx),
                    if unread {
                        crate::FontWeight::Bold
                    } else {
                        crate::FontWeight::Medium
                    },
                    title_ink,
                    false,
                );
            } else {
                self.marks
                    .paint(c, title, &item.title, title_ink, ctx, false);
            }
            if item.disabled {
                let len = width(&item.title, copy_size(ctx)).min(title.width);
                c.fill_rect(
                    Rect::new(title.x, title.center().y, len, t.focus_width * 0.5),
                    muted,
                );
            }
            for (s, r) in [(&item.description, desc), (&item.meta, meta)] {
                if let Some(v) = s {
                    if !self.marks.is_empty() && r == desc {
                        self.marks.paint(c, r, v, muted, ctx, true);
                    } else if self.excerpts && r == desc && r.width > 0. {
                        let size = t.type_scale.label;
                        let words = crate::text::TextLayout::wrapped(
                            v,
                            size,
                            crate::FontWeight::Medium,
                            r.width,
                        );
                        for j in 0..words
                            .lines
                            .len()
                            .min((r.height / font::line_height(size)).round() as usize)
                        {
                            let line = Rect::new(
                                r.x,
                                r.y + j as f32 * font::line_height(size),
                                r.width,
                                font::line_height(size),
                            );
                            if j == 1 && words.lines.len() > 2 {
                                super::cut_line(c, line, &words, j, muted)
                            } else {
                                label(c, line, words.line_text(j), size, muted, false)
                            }
                        }
                    } else {
                        label(c, r, v, t.type_scale.label, muted, false);
                    }
                }
            }
            if let Some(s) = &item.badge {
                c.fill_rounded_rect(badge, CornerRadii::all(t.radii.pill), p.surface_sunken);
                label(
                    c,
                    badge.inset(Insets::symmetric(t.spacing.s1, 0.)),
                    s,
                    t.type_scale.label,
                    p.text,
                    true,
                );
            }
        }
        c.pop_clip();
    }
    fn handle_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        let focused = ctx.is_focused(self.id);
        if let Event::LongPress { pos } = *e {
            if let Some(r) = self.hold(pos, ctx) {
                return r;
            }
        }
        if let Event::KeyDown { key, modifiers, .. } = *e {
            if focused {
                if self.selection_key(key, modifiers) || self.branch_key(key, modifiers) {
                    return EventResponse::HANDLED_REPAINT;
                }
                let key = match key {
                    Key::Character('j') if self.letters && !is_shortcut(modifiers) => {
                        Key::ArrowDown
                    }
                    Key::Character('k') if self.letters && !is_shortcut(modifiers) => Key::ArrowUp,
                    key => key,
                };
                let next = match key {
                    Key::Home | Key::End | Key::ArrowUp | Key::ArrowDown => {
                        navigate(self.selected, self.items.len(), key, |i| {
                            !self.items[i].disabled
                        })
                    }
                    Key::PageUp | Key::PageDown => {
                        self.rows
                            .page_target(self.selected, key == Key::PageDown, |i| {
                                !self.items[i].disabled
                            })
                    }
                    Key::Enter | Key::Character(' ') => self.cursor(),
                    _ => None,
                };
                if let Some(i) = next {
                    let open = matches!(key, Key::Enter | Key::Character(' '));
                    if modifiers.shift && !open {
                        self.choose(i, modifiers);
                    } else if modifiers.primary() && matches!(key, Key::ArrowUp | Key::ArrowDown) {
                        self.move_cursor(i);
                    } else {
                        self.choose_one(i);
                    }
                    self.activated |= open;
                    self.rows.reveal(i);
                    return EventResponse::HANDLED_REPAINT;
                }
            }
        }
        if let Some(response) = self.branch_pointer(e, ctx) {
            return response;
        }
        let (resp, clicked) = self.rows.pointer(e, focused, |i| !self.items[i].disabled);
        if let Some(i) = clicked {
            if let Event::PointerUp { modifiers, .. } = *e {
                self.click(i, modifiers);
            }
        }
        resp
    }
}
