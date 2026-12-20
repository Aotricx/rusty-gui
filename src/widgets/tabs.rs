//! Page-level `Tabs` (underline & pill variants) and closable `DocumentTabs`.
use super::{
    copy_size,
    icon::{IconName, square, symbol},
    label,
};
use crate::{
    AccessAction, AccessRole, Animated, Canvas, Color, Constraints, CornerRadii, Event,
    EventResponse, FontWeight, Insets, Key, LayoutNode, MouseButton, Point, Rect, Semantics, Size,
    UiContext, Widget, WidgetId, WidgetRole, font,
    widget::{keyboard_action, pointer_action},
};

pub(super) fn navigate(
    key: Key,
    index: usize,
    count: usize,
    enabled: impl Fn(usize) -> bool,
) -> Option<usize> {
    let (first, step) = match key {
        Key::Home => (0, 1),
        Key::End => (count.checked_sub(1)?, count - 1),
        Key::ArrowRight => (index + 1, 1),
        Key::ArrowLeft if count > 0 => (index + count - 1, count - 1),
        _ => return None,
    };
    (0..count)
        .map(|i| (first + i * step) % count)
        .find(|&i| enabled(i))
}

pub(super) fn row_slot(r: Rect, index: usize, count: usize, gap: f32) -> Rect {
    if index >= count {
        return Rect::ZERO;
    }
    let pitch = (r.width + gap) / count as f32;
    Rect::new(r.x + index as f32 * pitch, r.y, pitch - gap, r.height)
}

// Interpolate in slots so resizing a strip never invalidates its destination.
pub(super) fn slide_at(index: usize) -> Animated<f32> {
    Animated::new(
        index as f32,
        crate::Pace::Normal,
        crate::Easing::EaseInOutCubic,
    )
}

pub(super) fn indicator_slot(
    mut first: Rect,
    gap: f32,
    slide: &Animated<f32>,
    index: usize,
    ctx: &UiContext<'_>,
) -> Rect {
    first.x += (first.width + gap) * super::button::sample(slide, index as f32, ctx.theme);
    first
}

pub(super) fn paint_track(c: &mut Canvas<'_>, r: Rect, radius: CornerRadii, ctx: &UiContext<'_>) {
    let t = ctx.theme;
    c.fill_rounded_rect(r, radius, t.palette.surface_sunken);
    c.stroke_rounded_rect(r, radius, t.border_width(), t.palette.border);
}

// On a pale track the white selection needs a visible edge, even at rest.
pub(super) fn paint_thumb(c: &mut Canvas<'_>, rect: Rect, radii: CornerRadii, ctx: &UiContext<'_>) {
    let t = ctx.theme;
    c.fill_rounded_rect(rect, radii, t.palette.surface_control);
    if t.mode == crate::ThemeMode::Light {
        c.stroke_rounded_rect(rect, radii, t.border_width(), t.palette.muted);
    }
}

pub(super) fn animate_slide(
    slide: &mut Animated<f32>,
    index: usize,
    event: &Event,
    ctx: &UiContext<'_>,
    response: EventResponse,
) -> EventResponse {
    let instant = matches!(event, Event::FocusLost)
        || response.handled && matches!(event, Event::KeyDown { .. });
    response.merge(super::button::animate(
        slide,
        index as f32,
        event,
        ctx,
        instant,
    ))
}

pub(super) fn gap(ctx: &UiContext<'_>) -> f32 {
    if ctx.compact {
        ctx.theme.spacing.touch_gap
    } else {
        0.
    }
}

fn tab_gap(ctx: &UiContext<'_>) -> f32 {
    if ctx.compact {
        ctx.theme.spacing.touch_gap
    } else {
        ctx.theme.spacing.s1
    }
}

pub(super) fn target(ctx: &UiContext<'_>) -> f32 {
    if ctx.compact {
        ctx.theme.control_heights.touch
    } else {
        ctx.theme.control_heights.xs
    }
}

pub(super) struct Caption<'a> {
    pub text: &'a str,
    pub icon: Option<IconName>,
    pub badge: Option<&'a str>,
}
impl Caption<'_> {
    fn metrics(&self, ctx: &UiContext<'_>) -> (f32, f32, f32) {
        let s = ctx.theme.spacing;
        let icon = self.icon.map_or(0., |_| s.s4 + s.s1);
        let text = font::measure_text(self.text, copy_size(ctx), FontWeight::Medium).width;
        let badge = self.badge.map_or(0., |b| {
            font::measure_text(b, ctx.theme.type_scale.label, FontWeight::Medium).width + s.s3
        });
        (icon, text, badge)
    }
    pub fn width(&self, ctx: &UiContext<'_>) -> f32 {
        let (icon, text, badge) = self.metrics(ctx);
        icon + text + badge + 2. * ctx.theme.spacing.s3
    }
    pub fn paint(&self, c: &mut Canvas<'_>, r: Rect, ink: Color, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        let s = t.spacing;
        let (icon, text, badge) = self.metrics(ctx);
        let r = r.inset(Insets::symmetric(s.s1, 0.));
        let x = r.x + 0.5 * (r.width - icon - text - badge).max(0.);
        c.push_clip(r);
        if let Some(name) = self.icon {
            symbol(
                c,
                square(Rect::new(x, r.y, s.s4, r.height), s.s4),
                name,
                ink,
                ctx,
            );
        }
        label(
            c,
            Rect::new(x + icon, r.y, text, r.height),
            self.text,
            copy_size(ctx),
            ink,
            false,
        );
        if let Some(count) = self.badge {
            let h = s.s5.min(r.height);
            let pill = Rect::new(
                x + icon + text + s.s1,
                r.center().y - h * 0.5,
                badge - s.s1,
                h,
            );
            c.fill_rounded_rect(
                pill,
                CornerRadii::all(t.radii.pill).inner(s.s1),
                t.palette.press,
            );
            label(c, pill, count, t.type_scale.label, t.palette.text, true);
        }
        c.pop_clip();
    }
}

// Leave the hit target intact. Reserve the same space on every tab so
// captions, hover fills and close buttons stay still when the selection moves.
fn tab_body(slot: Rect, ctx: &UiContext<'_>) -> Rect {
    let t = ctx.theme;
    slot.inset(Insets {
        bottom: t.focus_width + t.spacing.s0_5,
        ..Insets::ZERO
    })
}
fn underline(c: &mut Canvas<'_>, slot: Rect, ctx: &UiContext<'_>) {
    let t = ctx.theme;
    c.fill_rounded_rect(
        Rect::new(
            slot.x,
            slot.bottom() - t.focus_width,
            slot.width,
            t.focus_width,
        ),
        CornerRadii::all(t.radii.pill),
        t.palette.accent_ink,
    );
}

pub(super) fn focus(c: &mut Canvas<'_>, r: Rect, radii: CornerRadii, ctx: &UiContext<'_>) {
    let t = ctx.theme;
    c.draw_focus_ring(r, radii, t.focus_width, t.focus_offset, t.palette.focus);
}

pub(super) const FOCUS: EventResponse = EventResponse {
    request_focus: true,
    ..EventResponse::HANDLED_REPAINT
};

/// Presentation of the active page.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub enum TabsVariant {
    /// Accent rule below the active label.
    #[default]
    Underline,
    /// A filled capsule on a sunken surface.
    Pill,
}

/// One page in a tab strip.
#[derive(Debug, Clone)]
pub struct TabItem {
    /// Stable page identifier.
    pub id: String,
    /// Visible page name.
    pub label: String,
    /// Optional leading symbol.
    pub icon: Option<IconName>,
    /// Optional count or short status.
    pub badge: Option<String>,
}
impl TabItem {
    /// Creates a plain page.
    #[must_use]
    pub fn new(id: impl Into<String>, label: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            icon: None,
            badge: None,
        }
    }
    /// Adds a leading symbol.
    #[must_use]
    pub fn with_icon(mut self, icon: IconName) -> Self {
        self.icon = Some(icon);
        self
    }
    /// Adds a small trailing badge.
    #[must_use]
    pub fn with_badge(mut self, badge: impl Into<String>) -> Self {
        self.badge = Some(badge.into());
        self
    }
    fn caption(&self) -> Caption<'_> {
        Caption {
            text: &self.label,
            icon: self.icon,
            badge: self.badge.as_deref(),
        }
    }
}

/// Mutually exclusive page navigation with immediate keyboard selection.
#[derive(Debug)]
pub struct Tabs {
    columns: usize,
    id: WidgetId,
    items: Vec<TabItem>,
    ids: Vec<WidgetId>,
    variant: TabsVariant,
    active: usize,
    slide: Animated<f32>,
    changed: bool,
    bounds: Rect,
    gap: f32,
    hover: Option<usize>,
    down: Option<usize>,
    label: Option<String>,
}
impl Tabs {
    /// Selects the first page when present.
    #[must_use]
    pub fn new(items: Vec<TabItem>) -> Self {
        Self {
            id: WidgetId::next(),
            columns: usize::MAX,
            ids: items.iter().map(|_| WidgetId::next()).collect(),
            items,
            variant: TabsVariant::default(),
            active: 0,
            slide: slide_at(0),
            changed: false,
            bounds: Rect::ZERO,
            gap: 0.,
            hover: None,
            down: None,
            label: None,
        }
    }
    /// Wrap underline tabs at a fixed number of columns on narrow screens.
    #[must_use]
    pub fn with_columns(mut self, columns: usize) -> Self {
        self.columns = columns.max(1);
        self
    }
    fn columns(&self) -> usize {
        if self.variant == TabsVariant::Pill {
            self.items.len().max(1)
        } else {
            self.columns.min(self.items.len()).max(1)
        }
    }
    /// Chooses the presentation.
    #[must_use]
    pub fn with_variant(mut self, v: TabsVariant) -> Self {
        self.variant = v;
        self
    }
    /// Sets the accessible name of the tab strip (`"Settings sections"`).
    #[must_use]
    pub fn with_label(mut self, label: impl Into<String>) -> Self {
        self.label = Some(label.into());
        self
    }
    /// Chooses an initial page by ID.
    #[must_use]
    pub fn with_selected(mut self, id: &str) -> Self {
        if let Some(i) = self.items.iter().position(|a| a.id == id) {
            self.active = i;
            self.slide = slide_at(i);
        }
        self
    }
    /// Current page identifier.
    #[must_use]
    pub fn selected(&self) -> Option<&str> {
        self.items.get(self.active).map(|item| item.id.as_str())
    }
    /// Consumes the selection change flag.
    pub fn take_changed(&mut self) -> bool {
        std::mem::take(&mut self.changed)
    }
    /// Hit target of a page in the last layout.
    #[must_use]
    pub fn tab_bounds(&self, i: usize) -> Rect {
        if i >= self.items.len() {
            return Rect::ZERO;
        }
        let cols = self.columns();
        let rows = self.items.len().div_ceil(cols);
        let row = i / cols;
        let pitch = (self.bounds.height + self.gap) / rows as f32;
        let band = Rect::new(
            self.bounds.x,
            self.bounds.y + row as f32 * pitch,
            self.bounds.width,
            pitch - self.gap,
        );
        row_slot(
            band,
            i % cols,
            cols.min(self.items.len() - row * cols),
            self.gap,
        )
    }
    fn hit(&self, p: Point) -> Option<usize> {
        (0..self.items.len()).find(|&i| self.tab_bounds(i).contains_half_open(p))
    }
    fn select(&mut self, i: usize) {
        self.changed |= self.active != i;
        self.active = i;
    }
    fn colors(&self, i: usize, ctx: &UiContext<'_>) -> (Color, Color) {
        let p = &ctx.theme.palette;
        let active = self.active == i;
        let pill = self.variant == TabsVariant::Pill;
        let bg = if self.hover == Some(i) && self.down == Some(i) {
            p.press
        } else if active && pill {
            p.surface_control
        } else if self.hover == Some(i) {
            p.hover
        } else if pill {
            p.surface_sunken
        } else {
            p.bg
        };
        (if active { p.accent_ink } else { p.muted }, bg)
    }
}
impl Widget for Tabs {
    fn id(&self) -> WidgetId {
        self.id
    }
    fn measure(&self, c: Constraints, ctx: &UiContext<'_>) -> Size {
        let width = self
            .items
            .iter()
            .map(|a| a.caption().width(ctx))
            .fold(target(ctx), f32::max);
        let count = self.columns();
        let rows = self.items.len().div_ceil(count).max(1);
        c.constrain(Size::new(
            width * count as f32 + tab_gap(ctx) * count.saturating_sub(1) as f32,
            ctx.control_height() * rows as f32 + tab_gap(ctx) * rows.saturating_sub(1) as f32,
        ))
    }
    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        self.bounds = r;
        self.gap = tab_gap(ctx);
        let nodes = self
            .items
            .iter()
            .enumerate()
            .map(|(i, item)| {
                let (ink, bg) = self.colors(i, ctx);
                LayoutNode::new(
                    self.ids[i],
                    &item.label,
                    WidgetRole::Control,
                    self.tab_bounds(i),
                )
                .with_semantics(
                    Semantics::new(AccessRole::Tab)
                        .named(&item.label)
                        .selected(self.active == i),
                )
                .with_interactive(true)
                .with_contrast(ink, bg, false)
            })
            .collect();
        LayoutNode::new(self.id, "Tabs", WidgetRole::Control, r)
            .with_semantics(
                Semantics::new(AccessRole::TabList)
                    .named(self.label.as_deref().unwrap_or("Sections")),
            )
            .with_interactive(!self.items.is_empty())
            .with_children(nodes)
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        let pill = self.variant == TabsVariant::Pill;
        let radius = CornerRadii::all(if pill { t.radii.pill } else { t.radii.md });
        let pad = if pill { t.spacing.s1 } else { t.spacing.s0_5 };
        let content = |i| {
            let slot = self.tab_bounds(i);
            let body = if pill { slot } else { tab_body(slot, ctx) };
            body.inset(Insets::all(pad))
        };
        if ctx.is_focus_visible(self.id) {
            focus(c, self.bounds, radius, ctx);
        }
        if pill {
            paint_track(c, self.bounds, radius, ctx);
        }
        if self.items.is_empty() {
            return;
        }
        let r = if self.columns() < self.items.len() {
            self.tab_bounds(self.active)
        } else {
            indicator_slot(self.tab_bounds(0), self.gap, &self.slide, self.active, ctx)
        };
        if pill {
            paint_thumb(c, r.inset(Insets::all(pad)), radius.inner(pad), ctx);
        }
        if let Some(i) = self.hover {
            if !pill || i != self.active || self.down == Some(i) {
                let inner = content(i);
                c.fill_rounded_rect(inner, radius.inner(pad), self.colors(i, ctx).1);
            }
        }
        for (i, item) in self.items.iter().enumerate() {
            let inner = content(i);
            item.caption().paint(c, inner, self.colors(i, ctx).0, ctx);
        }
        if !pill {
            underline(c, r, ctx);
        }
    }
    fn handle_accessibility_action(
        &mut self,
        target: WidgetId,
        action: &AccessAction,
        ctx: &UiContext<'_>,
    ) -> EventResponse {
        match self.ids.iter().position(|id| *id == target) {
            Some(i) if matches!(action, AccessAction::Press) => {
                pointer_action(self, self.tab_bounds(i).center(), ctx)
            }
            Some(_) => EventResponse::IGNORED,
            None => keyboard_action(self, target, action, ctx),
        }
    }
    fn handle_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        let response = self.interact(e, ctx);
        if self.columns() < self.items.len() {
            self.slide.snap_to(self.active as f32);
            return response;
        }
        animate_slide(&mut self.slide, self.active, e, ctx, response)
    }
}
impl Tabs {
    fn interact(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        match *e {
            Event::PointerDown {
                pos,
                button: MouseButton::Left,
                ..
            } => {
                self.down = self.hit(pos);
                self.hover = self.down;
                if self.down.is_some() {
                    return FOCUS;
                }
                return EventResponse {
                    release_focus: ctx.is_focused(self.id),
                    ..EventResponse::IGNORED
                };
            }
            Event::PointerMove(p) => {
                let old = self.hover;
                self.hover = self.hit(p);
                return EventResponse {
                    needs_repaint: old != self.hover,
                    ..EventResponse::IGNORED
                };
            }
            Event::PointerUp {
                pos,
                button: MouseButton::Left,
                ..
            } if self.down.is_some() => {
                self.hover = self.hit(pos);
                if let Some(i) = self.down.take() {
                    if self.hover == Some(i) {
                        self.select(i);
                    }
                }
            }
            Event::KeyDown { key, .. } if ctx.is_focused(self.id) => {
                let Some(i) = navigate(key, self.active, self.items.len(), |_| true) else {
                    return EventResponse::IGNORED;
                };
                self.select(i);
            }
            Event::FocusLost => {
                self.down = None;
                self.hover = None;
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

/// A closable document identified independently of its display title.
#[derive(Debug, Clone)]
pub struct DocumentTab {
    /// Stable document identifier.
    pub id: String,
    /// Visible title.
    pub title: String,
    /// Whether there are unsaved edits.
    pub dirty: bool,
}
impl DocumentTab {
    /// Creates a clean document.
    #[must_use]
    pub fn new(id: impl Into<String>, title: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            title: title.into(),
            dirty: false,
        }
    }
    /// Marks unsaved edits for the status dot.
    #[must_use]
    pub fn with_dirty(mut self, dirty: bool) -> Self {
        self.dirty = dirty;
        self
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Action {
    Select(usize),
    Close(usize),
    Add,
}

/// Open sessions with close targets and a trailing new-document action.
/// Scroll to reveal overflow. Delete closes the active tab and Ctrl/Cmd+T requests a new one.
#[derive(Debug)]
pub struct DocumentTabs {
    id: WidgetId,
    plus: WidgetId,
    items: Vec<DocumentTab>,
    ids: Vec<(WidgetId, WidgetId)>,
    active: usize,
    first: usize,
    capacity: usize,
    bounds: Rect,
    side: f32,
    gap: f32,
    hover: Option<Action>,
    down: Option<(Action, MouseButton)>,
    closed: std::collections::VecDeque<String>,
    add: bool,
}
impl DocumentTabs {
    /// Creates a strip with the first document selected.
    #[must_use]
    pub fn new(items: Vec<DocumentTab>) -> Self {
        Self {
            id: WidgetId::next(),
            plus: WidgetId::next(),
            ids: items
                .iter()
                .map(|_| (WidgetId::next(), WidgetId::next()))
                .collect(),
            items,
            active: 0,
            first: 0,
            capacity: 1,
            bounds: Rect::ZERO,
            side: 0.,
            gap: 0.,
            hover: None,
            down: None,
            closed: Default::default(),
            add: false,
        }
    }
    /// Selects an initial document by ID.
    #[must_use]
    pub fn with_selected(mut self, id: &str) -> Self {
        if let Some(i) = self.items.iter().position(|a| a.id == id) {
            self.active = i;
        }
        self
    }
    /// Current document identifier.
    #[must_use]
    pub fn selected(&self) -> Option<&str> {
        self.items.get(self.active).map(|item| item.id.as_str())
    }
    /// All open documents in strip order.
    #[must_use]
    pub fn items(&self) -> &[DocumentTab] {
        &self.items
    }
    /// Opens and activates a new tab, or refreshes an existing one by ID.
    pub fn open(&mut self, item: DocumentTab) {
        if let Some(i) = self.items.iter().position(|a| a.id == item.id) {
            self.items[i] = item;
            self.active = i;
        } else {
            self.active = self.items.len();
            self.items.push(item);
            self.ids.push((WidgetId::next(), WidgetId::next()));
        }
        self.down = None;
        self.hover = None;
        self.reveal();
    }
    /// Consumes a closed ID, oldest first. Closing only removes the tab from this strip.
    pub fn take_closed(&mut self) -> Option<String> {
        self.closed.pop_front()
    }
    /// Consumes the new-document request.
    pub fn take_add_requested(&mut self) -> bool {
        std::mem::take(&mut self.add)
    }
    fn preferred_slot(&self, ctx: &UiContext<'_>) -> f32 {
        let s = ctx.theme.spacing;
        let title = self
            .items
            .iter()
            .map(|doc| {
                let dot = if doc.dirty { s.s3 } else { 0. };
                font::measure_text(&doc.title, copy_size(ctx), FontWeight::Medium).width
                    + s.s3
                    + s.s2
                    + dot
            })
            .fold(target(ctx), f32::max);
        title + target(ctx) + 2. * tab_gap(ctx)
    }
    fn reveal(&mut self) {
        self.first = self
            .first
            .min(self.active)
            .min(self.items.len().saturating_sub(self.capacity))
            .max((self.active + 1).saturating_sub(self.capacity));
    }
    fn visible(&self) -> std::ops::Range<usize> {
        self.first..(self.first + self.capacity).min(self.items.len())
    }
    /// Target for the new-document action.
    #[must_use]
    pub fn add_bounds(&self) -> Rect {
        Rect::new(
            self.bounds.right() - self.side,
            self.bounds.y,
            self.side,
            self.bounds.height,
        )
    }
    fn slot(&self, i: usize) -> Rect {
        if !self.visible().contains(&i) {
            return Rect::ZERO;
        }
        let r = self.bounds;
        row_slot(
            Rect::new(r.x, r.y, r.width - self.side - self.gap, r.height),
            i - self.first,
            self.visible().len(),
            self.gap,
        )
    }
    /// Title hit target, excluding the close action.
    #[must_use]
    pub fn tab_bounds(&self, i: usize) -> Rect {
        let r = self.slot(i);
        Rect::new(r.x, r.y, r.width - self.side - self.gap, r.height)
    }
    /// Close hit target for a visible document.
    #[must_use]
    pub fn close_bounds(&self, i: usize) -> Rect {
        let r = self.slot(i);
        if r.is_empty() {
            return Rect::ZERO;
        }
        Rect::new(r.right() - self.side, r.y, self.side, r.height)
    }
    fn hit(&self, p: Point, button: MouseButton) -> Option<Action> {
        if self.add_bounds().contains(p) && button == MouseButton::Left {
            return Some(Action::Add);
        }
        for i in self.visible() {
            if self.close_bounds(i).contains(p)
                || button == MouseButton::Middle && self.slot(i).contains(p)
            {
                return Some(Action::Close(i));
            }
            if self.tab_bounds(i).contains(p) {
                return Some(Action::Select(i));
            }
        }
        None
    }
    fn activate(&mut self, a: Action) {
        match a {
            Action::Select(i) => self.active = i,
            Action::Add => self.add = true,
            Action::Close(i) => {
                self.closed.push_back(self.items.remove(i).id);
                self.ids.remove(i);
                if i < self.active || self.active == self.items.len() {
                    self.active = self.active.saturating_sub(1);
                }
                self.down = None;
                self.hover = None;
            }
        }
        self.reveal();
    }
}
impl Widget for DocumentTabs {
    fn id(&self) -> WidgetId {
        self.id
    }
    fn measure(&self, c: Constraints, ctx: &UiContext<'_>) -> Size {
        c.constrain(Size::new(
            self.preferred_slot(ctx) * self.items.len() as f32 + target(ctx),
            ctx.control_height(),
        ))
    }
    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        self.bounds = r;
        self.side = target(ctx);
        self.gap = tab_gap(ctx);
        let capacity = ((r.width - self.side) / self.preferred_slot(ctx))
            .floor()
            .max(1.) as usize;
        if self.capacity != capacity {
            self.capacity = capacity;
            self.reveal();
        }
        let p = &ctx.theme.palette;
        let mut children = vec![];
        for i in self.visible() {
            let item = &self.items[i];
            let bg = if self.active == i {
                p.surface_control
            } else {
                p.bg
            };
            let title = if item.dirty {
                format!("{} (unsaved)", item.title)
            } else {
                item.title.clone()
            };
            children.push(
                LayoutNode::new(
                    self.ids[i].0,
                    title,
                    WidgetRole::Control,
                    self.tab_bounds(i),
                )
                .with_semantics(
                    Semantics::new(AccessRole::Tab)
                        .named(item.title.clone())
                        .selected(self.active == i),
                )
                .with_interactive(true)
                .with_contrast(p.text, bg, false),
            );
            children.push(
                LayoutNode::new(
                    self.ids[i].1,
                    format!("Close {}", item.title),
                    WidgetRole::Control,
                    self.close_bounds(i),
                )
                .with_interactive(true)
                .with_contrast(p.muted, bg, true),
            );
        }
        children.push(
            LayoutNode::new(
                self.plus,
                "New document",
                WidgetRole::Control,
                self.add_bounds(),
            )
            .with_interactive(true)
            .with_contrast(p.text, p.bg, true),
        );
        LayoutNode::new(self.id, "Documents", WidgetRole::Control, r)
            .with_semantics(Semantics::new(AccessRole::TabList).named("Documents"))
            .with_interactive(true)
            .with_children(children)
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        let p = &t.palette;
        let s = t.spacing;
        let radius = CornerRadii::all(t.radii.md);
        if ctx.is_focus_visible(self.id) {
            focus(c, self.bounds, radius, ctx);
        }
        let active = |a| self.down.map(|d| d.0) == Some(a) && self.hover == Some(a);
        let button = |c: &mut Canvas<'_>, a, r: Rect, icon, icon_size: f32, ink| {
            if self.hover == Some(a) {
                let pad = s.s1;
                c.fill_rounded_rect(
                    r.inset(Insets::all(pad)),
                    radius.inner(pad),
                    if active(a) { p.press } else { p.hover },
                );
            }
            symbol(c, square(r, icon_size), icon, ink, ctx);
        };
        let fill_pad = s.s0_5;
        let fill_radius = radius.inner(fill_pad);
        for i in self.visible() {
            let a = Action::Select(i);
            let r = self.slot(i);
            let pill = tab_body(r, ctx).inset(Insets::all(fill_pad));
            if self.active == i || self.hover == Some(a) {
                c.fill_rounded_rect(
                    pill,
                    fill_radius,
                    if active(a) {
                        p.press
                    } else if self.active == i {
                        p.surface_control
                    } else {
                        p.hover
                    },
                );
            }
            if i == self.active {
                underline(c, r, ctx);
            }
            let item = &self.items[i];
            let title_area = tab_body(self.tab_bounds(i), ctx).inset(Insets {
                right: s.s1,
                left: s.s3,
                ..Insets::ZERO
            });
            let text_w = font::measure_text(&item.title, copy_size(ctx), FontWeight::Medium).width;
            if item.dirty {
                let dot_r = s.s1_5 * 0.5;
                let dot_span = dot_r * 2. + s.s1_5;
                let group_w = (dot_span + text_w).min(title_area.width);
                let start_x = title_area.x + (title_area.width - group_w).max(0.) * 0.5;
                c.fill_circle(
                    Point::new(start_x + dot_r, title_area.center().y),
                    dot_r,
                    p.text,
                );
                let text_rect = Rect::new(
                    start_x + dot_span,
                    title_area.y,
                    (title_area.right() - (start_x + dot_span)).max(0.),
                    title_area.height,
                );
                label(c, text_rect, &item.title, copy_size(ctx), p.text, false);
            } else {
                label(c, title_area, &item.title, copy_size(ctx), p.text, true);
            }
            button(
                c,
                Action::Close(i),
                tab_body(self.close_bounds(i), ctx),
                IconName::Close,
                s.s3,
                p.muted,
            );
        }
        button(
            c,
            Action::Add,
            tab_body(self.add_bounds(), ctx),
            IconName::Plus,
            s.s4,
            p.text,
        );
    }
    fn handle_accessibility_action(
        &mut self,
        target: WidgetId,
        action: &AccessAction,
        ctx: &UiContext<'_>,
    ) -> EventResponse {
        if !matches!(action, AccessAction::Press) {
            return keyboard_action(self, target, action, ctx);
        }
        let pos = if target == self.plus {
            Some(self.add_bounds().center())
        } else {
            self.visible().find_map(|i| {
                if self.ids[i].0 == target {
                    Some(self.tab_bounds(i).center())
                } else if self.ids[i].1 == target {
                    Some(self.close_bounds(i).center())
                } else {
                    None
                }
            })
        };
        match pos {
            Some(p) => pointer_action(self, p, ctx),
            None => keyboard_action(self, target, action, ctx),
        }
    }
    fn handle_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        match *e {
            Event::PointerDown {
                pos,
                button: button @ (MouseButton::Left | MouseButton::Middle),
                ..
            } => {
                self.hover = self.hit(pos, button);
                self.down = self.hover.map(|a| (a, button));
                if self.down.is_some() {
                    return FOCUS;
                }
                return EventResponse {
                    release_focus: ctx.is_focused(self.id),
                    ..EventResponse::IGNORED
                };
            }
            Event::PointerMove(p) => {
                let old = self.hover;
                self.hover = self.hit(p, self.down.map_or(MouseButton::Left, |d| d.1));
                return EventResponse {
                    needs_repaint: old != self.hover,
                    ..EventResponse::IGNORED
                };
            }
            Event::PointerUp { pos, button, .. } if self.down.is_some_and(|d| d.1 == button) => {
                self.hover = self.hit(pos, button);
                if let Some((a, _)) = self.down.take() {
                    if self.hover == Some(a) {
                        self.activate(a);
                    }
                }
            }
            Event::Scroll {
                pos,
                delta_y,
                delta_x,
                ..
            } if self.bounds.contains(pos) && self.capacity < self.items.len() => {
                self.first = if delta_y + delta_x > 0. {
                    (self.first + 1).min(self.items.len() - self.capacity)
                } else {
                    self.first.saturating_sub(1)
                };
                self.down = None;
                self.hover = None;
            }
            Event::KeyDown { key, modifiers } if ctx.is_focused(self.id) => match key {
                Key::Delete if !self.items.is_empty() => self.activate(Action::Close(self.active)),
                Key::Character('t' | 'T') if modifiers.ctrl || modifiers.meta => {
                    self.activate(Action::Add)
                }
                _ => {
                    if let Some(i) = navigate(key, self.active, self.items.len(), |_| true) {
                        self.activate(Action::Select(i));
                    } else {
                        return EventResponse::IGNORED;
                    }
                }
            },
            Event::FocusLost => {
                self.down = None;
                self.hover = None;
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
