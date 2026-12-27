//! Controlled icon navigation. Place fixed actions beside the strip in a Row or Column.
use super::{DragTarget, DragTargets, card::navigate, icon::symbol, label, pick_list::RowWheel};
use crate::{
    AccessAction, AccessActionKind, AccessRole, Canvas, Constraints, CornerRadii, Event,
    EventResponse, FontWeight, IconName, Key, LayoutNode, MouseButton, Point, Rect, Semantics,
    Size, TouchPhase, UiContext, Widget, WidgetId, WidgetRole, font, layout_engine::Axis,
};
use std::collections::HashMap;

/// One destination with a stable key and a full accessible name.
#[derive(Clone)]
pub struct NavItem {
    id: WidgetId,
    key: String,
    name: String,
    icon: IconName,
    badge: Option<u32>,
}
impl NavItem {
    /// Keys must be unique within the strip.
    pub fn new(key: impl Into<String>, name: impl Into<String>, icon: IconName) -> Self {
        Self {
            id: WidgetId::next(),
            key: key.into(),
            name: name.into(),
            icon,
            badge: None,
        }
    }
    /// Show a dot for new activity without a count.
    #[must_use]
    pub fn with_dot(mut self) -> Self {
        self.badge = Some(0);
        self
    }
    /// Display up to 99+, retaining the exact count for assistive technology. Zero clears it.
    #[must_use]
    pub fn with_count(mut self, count: u32) -> Self {
        self.badge = (count > 0).then_some(count);
        self
    }
}

/// A request for the host. Selection and order change only when the host accepts them.
#[derive(Clone, Debug, PartialEq)]
pub enum NavIntent {
    /// Open the destination with this key.
    Activate(String),
    /// Place a destination relative to another visible destination.
    Move {
        /// Dragged key.
        key: String,
        /// Neighbor in the new order.
        anchor: String,
        /// Insert after the neighbor when true, before otherwise.
        after: bool,
    },
    /// Open the host's placement and reset menu.
    Context {
        /// Destination key.
        key: String,
        /// Current anchor in window coordinates.
        bounds: Rect,
    },
}
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Slot {
    Back,
    Item(usize),
    Next,
}

/// Reorderable horizontal strip or vertical rail. Arrows focus, Enter activates,
/// Alt+arrow proposes a move and the context key requests the placement menu.
/// Hold a dragged item over an overflow arrow to keep scrolling.
pub struct NavStrip {
    id: WidgetId,
    items: Vec<NavItem>,
    selected: Option<String>,
    selected_index: Option<usize>,
    axis: Axis,
    cursor: usize,
    first: usize,
    visible: usize,
    slots: Vec<(Slot, Rect)>,
    hover: Option<Slot>,
    pressed: Option<Slot>,
    drag: DragTargets<Slot>,
    hold: Option<f32>,
    elapsed: f32,
    wheel: RowWheel,
    intent: Option<NavIntent>,
}
impl NavStrip {
    /// Create a horizontal strip without a selected destination.
    pub fn new(items: impl IntoIterator<Item = NavItem>) -> Self {
        Self {
            id: WidgetId::next(),
            items: items.into_iter().collect(),
            selected: None,
            selected_index: None,
            axis: Axis::Horizontal,
            cursor: 0,
            first: 0,
            visible: 0,
            slots: vec![],
            hover: None,
            pressed: None,
            drag: DragTargets::new(),
            hold: None,
            elapsed: 0.,
            wheel: RowWheel::default(),
            intent: None,
        }
    }
    /// Choose the direction at construction.
    #[must_use]
    pub fn with_axis(mut self, axis: Axis) -> Self {
        self.set_axis(axis);
        self
    }
    /// Rotate without losing the selected key.
    pub fn set_axis(&mut self, axis: Axis) {
        if self.axis != axis {
            self.axis = axis;
            self.reset();
        }
    }
    /// Replace the visible order, preserving selection even while its key is hidden.
    /// Updating labels, icons or badges alone keeps a press or drag in progress.
    pub fn set_items(&mut self, items: impl IntoIterator<Item = NavItem>) {
        let items: Vec<_> = items.into_iter().collect();
        if self
            .items
            .iter()
            .map(|i| &i.key)
            .eq(items.iter().map(|i| &i.key))
        {
            for (old, new) in self.items.iter_mut().zip(items) {
                *old = NavItem { id: old.id, ..new };
            }
            return;
        }
        let cursor = self.items.get(self.cursor).map(|item| item.id);
        let old: HashMap<_, _> = self.items.drain(..).map(|i| (i.key, i.id)).collect();
        self.items.extend(items.into_iter().map(|mut i| {
            if let Some(id) = old.get(&i.key) {
                i.id = *id;
            }
            i
        }));
        self.selected_index = self
            .items
            .iter()
            .position(|i| Some(&i.key) == self.selected.as_ref());
        self.reset();
        if let Some(i) = self.items.iter().position(|item| Some(item.id) == cursor) {
            self.cursor = i;
        }
    }
    fn reset(&mut self) {
        self.drag.cancel();
        self.hold = None;
        self.pressed = None;
        self.hover = None;
        self.slots.clear();
        self.visible = 0;
        self.cursor = self.selected_index.unwrap_or_default();
        self.wheel = RowWheel::default();
    }
    /// The host's current key, including a temporarily hidden destination.
    #[must_use]
    pub fn selected(&self) -> Option<&str> {
        self.selected.as_deref()
    }
    /// Select and reveal by key.
    pub fn set_selected(&mut self, key: &str) {
        self.selected = Some(key.to_owned());
        self.selected_index = self.items.iter().position(|i| i.key == key);
        if let Some(i) = self.selected_index {
            self.focus(i);
        }
    }
    /// Take the latest user request.
    pub fn take_action(&mut self) -> Option<NavIntent> {
        self.intent.take()
    }
    fn focus(&mut self, i: usize) {
        self.cursor = i;
        if self.visible == 0 {
            return;
        }
        self.first = self
            .first
            .min(i)
            .max((i + 1).saturating_sub(self.visible.max(1)));
    }
    fn hit(&self, pos: Point) -> Option<Slot> {
        self.slots
            .iter()
            .find(|(_, r)| r.contains_half_open(pos))
            .map(|s| s.0)
    }
    fn arrow(&self, slot: Slot) -> bool {
        match slot {
            Slot::Back => self.first > 0,
            Slot::Next => self.first + self.visible < self.items.len(),
            _ => true,
        }
    }
    fn scroll(&mut self, n: isize) {
        self.first = self
            .first
            .saturating_add_signed(n)
            .min(self.items.len().saturating_sub(self.visible));
        if self.visible > 0 {
            self.cursor = self.cursor.clamp(self.first, self.first + self.visible - 1);
        }
    }
    fn activate(&mut self, slot: Slot) {
        match slot {
            Slot::Item(i) => {
                self.focus(i);
                self.intent = Some(NavIntent::Activate(self.items[i].key.clone()));
            }
            Slot::Back => self.scroll(-(self.visible as isize)),
            Slot::Next => self.scroll(self.visible as isize),
        }
    }
    fn context(&mut self, i: usize) {
        if let Some((_, r)) = self.slots.iter().find(|(s, _)| *s == Slot::Item(i)) {
            self.intent = Some(NavIntent::Context {
                key: self.items[i].key.clone(),
                bounds: *r,
            });
        }
    }
    fn propose(&mut self, i: usize, j: usize, after: bool) {
        if i != j {
            self.intent = Some(NavIntent::Move {
                key: self.items[i].key.clone(),
                anchor: self.items[j].key.clone(),
                after,
            });
        }
    }
    fn after(&self, pos: Point, r: Rect) -> bool {
        if self.axis == Axis::Horizontal {
            pos.x >= r.center().x
        } else {
            pos.y >= r.center().y
        }
    }
    fn side(ctx: &UiContext<'_>) -> f32 {
        ctx.control_height().max(ctx.theme.control_heights.touch)
    }
    fn step(ctx: &UiContext<'_>) -> f32 {
        Self::side(ctx) + ctx.theme.spacing.touch_gap
    }
    fn details(&self, slot: Slot) -> (WidgetId, &str, IconName) {
        let vertical = self.axis == Axis::Vertical;
        match slot {
            Slot::Back => (
                self.id.derived(0),
                "Previous destinations",
                if vertical {
                    IconName::ChevronUp
                } else {
                    IconName::ChevronLeft
                },
            ),
            Slot::Next => (
                self.id.derived(1),
                "More destinations",
                if vertical {
                    IconName::ChevronDown
                } else {
                    IconName::ChevronRight
                },
            ),
            Slot::Item(i) => {
                let item = &self.items[i];
                (item.id, &item.name, item.icon)
            }
        }
    }
    fn edge(&self) -> Option<isize> {
        let slot = *self.drag.highlight()?;
        if !self.arrow(slot) {
            return None;
        }
        match slot {
            Slot::Back => Some(-1),
            Slot::Next => Some(1),
            _ => None,
        }
    }
    fn badge(c: &mut Canvas<'_>, r: Rect, n: u32, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        let (s, p) = (t.spacing, &t.palette);
        let text = if n > 99 {
            "99+".to_owned()
        } else {
            n.to_string()
        };
        let size = t.type_scale.label;
        let h = if n == 0 {
            s.s2
        } else {
            font::line_height(size)
        };
        let w = if n == 0 {
            h
        } else {
            (font::measure_text(&text, size, FontWeight::Medium).width + s.s1)
                .max(h)
                .min(r.width)
        };
        let mark = Rect::new(r.right() - w, r.y, w, h);
        c.fill_rounded_rect(mark, CornerRadii::all(t.radii.pill), p.text);
        if n > 0 {
            label(c, mark, &text, size, p.surface, true);
        }
    }
}
impl Widget for NavStrip {
    fn id(&self) -> WidgetId {
        self.id
    }
    fn wants_tick(&self) -> bool {
        self.hold.is_some() || self.edge().is_some()
    }
    fn measure(&self, c: Constraints, ctx: &UiContext<'_>) -> Size {
        c.constrain(self.axis.pack_size(
            (Self::step(ctx) * self.items.len() as f32 - ctx.theme.spacing.touch_gap).max(0.),
            Self::side(ctx),
        ))
    }
    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        let a = self.axis;
        let step = Self::step(ctx);
        let span = a.main_size(r.size());
        let cross = a.cross_size(r.size());
        let side = Self::side(ctx).min(cross);
        let fit = ((span + ctx.theme.spacing.touch_gap) / step).floor() as usize;
        let arrows = fit >= 3 && self.items.len() > fit;
        let visible = (fit - if arrows { 2 } else { 0 }).min(self.items.len());
        if self.visible != visible {
            self.visible = visible;
            self.focus(self.cursor);
        }
        self.scroll(0);
        self.slots.clear();
        let mut add = |slot| {
            let rect = a.pack_rect(
                a.main_origin(r) + self.slots.len() as f32 * step,
                a.cross_origin(r) + (cross - side) * 0.5,
                side,
                side,
            );
            self.slots.push((slot, rect));
        };
        if arrows {
            add(Slot::Back);
        }
        for i in self.first..self.first + visible {
            add(Slot::Item(i));
        }
        if arrows {
            add(Slot::Next);
        }
        self.drag.set_targets(
            self.slots
                .iter()
                .map(|&(slot, b)| DragTarget::new(slot, "", b)),
        );
        let nodes = self
            .slots
            .iter()
            .map(|&(slot, b)| {
                let (id, name, _) = self.details(slot);
                let semantics = if let Slot::Item(i) = slot {
                    let mut sem = Semantics::new(AccessRole::Tab)
                        .named(name)
                        .selected(self.selected_index == Some(i))
                        .with_place(i + 1, self.items.len())
                        .with_actions(&[
                            AccessActionKind::Focus,
                            AccessActionKind::Press,
                            AccessActionKind::ShowMenu,
                            AccessActionKind::Increment,
                            AccessActionKind::Decrement,
                        ]);
                    if let Some(n) = self.items[i].badge {
                        sem = sem.described(if n == 0 {
                            "New activity".into()
                        } else {
                            format!("{n} new")
                        });
                    }
                    sem
                } else {
                    Semantics::new(AccessRole::Button)
                        .named(name)
                        .disabled(!self.arrow(slot))
                };
                LayoutNode::new(id, name, WidgetRole::Control, b)
                    .with_interactive(self.arrow(slot))
                    .with_semantics(semantics)
            })
            .collect();
        LayoutNode::new(self.id, "Destinations", WidgetRole::Container, r)
            .with_semantics(Semantics::new(AccessRole::TabList).named("Destinations"))
            .with_children(nodes)
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        let (p, s) = (&t.palette, t.spacing);
        let radius = CornerRadii::all(t.radii.control());
        for &(slot, r) in &self.slots {
            let (_, _, icon) = self.details(slot);
            let selected = self.selected_index.map(Slot::Item) == Some(slot);
            let ink = if selected { p.accent_ink } else { p.muted };
            if self.pressed == Some(slot) {
                c.fill_rounded_rect(r, radius, p.press);
            } else if self.hover == Some(slot) && self.arrow(slot) {
                c.fill_rounded_rect(r, radius, p.hover);
            } else if selected {
                c.fill_rounded_rect(r, radius, p.selected);
            }
            if !self.arrow(slot) {
                continue;
            }
            let badge = if let Slot::Item(i) = slot {
                self.items[i].badge
            } else {
                None
            };
            let at = r.center();
            let dy = if badge.is_some_and(|n| n > 0) {
                s.s1
            } else {
                0.
            };
            symbol(
                c,
                Rect::new(at.x - s.s5 * 0.5, at.y - s.s5 * 0.5 + dy, s.s5, s.s5),
                icon,
                ink,
                ctx,
            );
            if let Some(n) = badge {
                Self::badge(c, r, n, ctx);
            }
            if selected {
                let a = self.axis;
                c.fill_rounded_rect(
                    a.pack_rect(
                        a.main_origin(r) + s.s3,
                        match a {
                            // At the outer edge, clear of the count.
                            Axis::Vertical => a.cross_origin(r) + s.s0_5,
                            Axis::Horizontal => a.cross_origin(r) + a.cross_size(r.size()) - s.s1,
                        },
                        a.main_size(r.size()) - s.s6,
                        s.s0_5,
                    ),
                    CornerRadii::all(t.radii.pill),
                    ink,
                );
            }
            if slot == Slot::Item(self.cursor) && ctx.is_focus_visible(self.id) {
                c.draw_focus_ring(r, radius, t.focus_width, t.focus_offset, p.focus);
            }
            if let Some((pos, _)) = self
                .drag
                .preview()
                .filter(|_| self.drag.highlight() == Some(&slot) && matches!(slot, Slot::Item(_)))
            {
                let a = self.axis;
                let x = a.main_origin(r)
                    + if self.after(pos, r) {
                        a.main_size(r.size()) + s.s0_5
                    } else {
                        -s.s1
                    };
                c.fill_rect(
                    a.pack_rect(
                        x,
                        a.cross_origin(r) + s.s1,
                        t.focus_width,
                        a.cross_size(r.size()) - s.s2,
                    ),
                    p.accent_ink,
                );
            }
        }
    }
    fn handle_accessibility_action(
        &mut self,
        id: WidgetId,
        action: &AccessAction,
        ctx: &UiContext<'_>,
    ) -> EventResponse {
        let Some(&(slot, _)) = self
            .slots
            .iter()
            .find(|(s, _)| self.details(*s).0 == id && self.arrow(*s))
        else {
            return crate::widget::keyboard_action(self, id, action, ctx);
        };
        match (slot, action) {
            (_, AccessAction::Press) => self.activate(slot),
            (Slot::Item(i), AccessAction::Focus) => {
                self.focus(i);
                return EventResponse {
                    request_focus: true,
                    ..EventResponse::HANDLED_REPAINT
                };
            }
            (Slot::Item(i), AccessAction::ShowMenu) => self.context(i),
            (Slot::Item(i), AccessAction::Increment) => {
                self.propose(i, (i + 1).min(self.items.len() - 1), true)
            }
            (Slot::Item(i), AccessAction::Decrement) => self.propose(i, i.saturating_sub(1), false),
            _ => return EventResponse::IGNORED,
        }
        EventResponse::HANDLED_REPAINT
    }
    fn handle_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        if self.drag.active() {
            let previous = self.edge();
            let mut response = self.drag.event(e);
            if !self.drag.active() || self.drag.preview().is_some() {
                self.hold = None;
            }
            if let (Some(remaining), Event::Tick { dt_ms }, Some(Slot::Item(i))) =
                (&mut self.hold, e, self.pressed)
            {
                *remaining -= dt_ms;
                if *remaining <= 0. {
                    self.drag.cancel();
                    self.hold = None;
                    self.pressed = None;
                    self.context(i);
                    return EventResponse::HANDLED_REPAINT;
                }
            }
            if self.edge() != previous {
                self.elapsed = 0.;
            }
            if let (Some(n), Event::Tick { dt_ms }) = (self.edge(), e) {
                self.elapsed += dt_ms;
                if self.elapsed >= 180. {
                    self.scroll(n);
                    self.elapsed = 0.;
                    response.needs_repaint = true;
                }
            }
            response.request_tick = self.wants_tick();
            if !self.drag.active() {
                let pressed = self.pressed.take();
                self.hover = None;
                if let Event::PointerUp { pos, .. }
                | Event::Touch {
                    phase: TouchPhase::Ended,
                    pos,
                    ..
                } = *e
                {
                    if let Some((_, slot)) = self.drag.take_move() {
                        if let (Some(Slot::Item(i)), Slot::Item(j)) = (pressed, slot) {
                            if let Some((_, r)) = self.slots.iter().find(|(s, _)| *s == slot) {
                                self.propose(i, j, self.after(pos, *r));
                            }
                        }
                    } else if let Some(slot) = pressed.filter(|s| self.hit(pos) == Some(*s)) {
                        self.activate(slot);
                    }
                }
            }
            return response;
        }
        match *e {
            Event::PointerDown {
                pos,
                button: MouseButton::Left,
                ..
            }
            | Event::Touch {
                phase: TouchPhase::Started,
                pos,
                ..
            } => {
                let Some(slot) = self.hit(pos).filter(|s| self.arrow(*s)) else {
                    return EventResponse::IGNORED;
                };
                self.pressed = Some(slot);
                let mut result = self.drag.begin([slot], e);
                if matches!(e, Event::Touch { .. }) && matches!(slot, Slot::Item(_)) {
                    self.hold = Some(
                        crate::input::GestureConfig::new(ctx.compact)
                            .long_press
                            .as_secs_f32()
                            * 1000.,
                    );
                    result.request_tick = true;
                }
                return result;
            }
            Event::PointerMove(pos) => {
                let old = self.hover;
                self.hover = self.hit(pos);
                return EventResponse {
                    needs_repaint: self.hover != old,
                    ..EventResponse::IGNORED
                };
            }
            Event::Scroll {
                pos,
                delta_x,
                delta_y,
                ..
            } if self.hit(pos).is_some() && self.visible < self.items.len() => {
                let delta = if delta_x.abs() > delta_y.abs() {
                    delta_x
                } else {
                    delta_y
                };
                if (delta < 0. && !self.arrow(Slot::Back))
                    || (delta > 0. && !self.arrow(Slot::Next))
                {
                    self.wheel = RowWheel::default();
                    return EventResponse::IGNORED;
                }
                let Some(n) = self.wheel.steps(0., delta, ctx) else {
                    return EventResponse::IGNORED;
                };
                self.scroll(n);
            }
            Event::ContextMenu { pos } | Event::LongPress { pos } => {
                if let Some(Slot::Item(i)) = self.hit(pos) {
                    self.context(i);
                } else {
                    return EventResponse::IGNORED;
                }
            }
            Event::KeyDown { key, modifiers, .. }
                if ctx.is_focused(self.id) && !self.items.is_empty() =>
            {
                let i = self.cursor;
                match key {
                    Key::Enter | Key::Character(' ') => self.activate(Slot::Item(i)),
                    _ if key.opens_context_menu(modifiers) => self.context(i),
                    Key::ArrowLeft
                    | Key::ArrowRight
                    | Key::ArrowUp
                    | Key::ArrowDown
                    | Key::Home
                    | Key::End => {
                        if let Some(to) = navigate(Some(i), self.items.len(), key, |_| true) {
                            if modifiers.alt {
                                self.propose(i, to, to > i);
                            } else {
                                self.focus(to);
                            }
                        }
                    }
                    _ => return EventResponse::IGNORED,
                }
            }
            Event::FocusLost => {
                return EventResponse {
                    needs_repaint: self.hover.take().is_some(),
                    ..EventResponse::IGNORED
                };
            }
            _ => return EventResponse::IGNORED,
        }
        EventResponse::HANDLED_REPAINT
    }
}
