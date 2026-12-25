//! Commands in a circle around the pointer.
use crate::widgets::{
    dialog::{Entrance, Layer},
    icon::draw_icon,
    line_label,
};
use crate::{
    AccessAction, AccessActionKind, AccessRole, Canvas, Color, Constraints, Event, EventResponse,
    FontWeight, IconName, Key, LayerKind, LayerStack, LayoutNode, Pace, Point, Rect, Semantics,
    Size, UiContext, Widget, WidgetId, WidgetRole, font, input::CursorIcon,
    overlay::window_viewport,
};
use std::{cell::RefCell, f32::consts::TAU, rc::Rc};

/// The most commands a circle has room for.
const MOST: usize = 8;
/// How far a hand moves without wanting to.
const STILL: f32 = 8.;

/// A command of a [`CommandDial`].
#[derive(Debug, Clone, PartialEq)]
pub struct DialItem {
    /// What [`CommandDial::take_action`] returns.
    pub id: String,
    /// Its name, one or two words.
    pub label: String,
    /// Its picture.
    pub icon: IconName,
    /// Whether it cannot be chosen now.
    pub disabled: bool,
    /// Whether it takes something away.
    pub danger: bool,
}
impl DialItem {
    /// A command that can be chosen.
    #[must_use]
    pub fn new(id: impl Into<String>, label: impl Into<String>, icon: IconName) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            icon,
            disabled: false,
            danger: false,
        }
    }
    /// Shows the command but does not let anybody choose it.
    #[must_use]
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }
    /// Marks a command that takes something away.
    #[must_use]
    pub fn danger(mut self, danger: bool) -> Self {
        self.danger = danger;
        self
    }
}

#[derive(Debug)]
struct Opened {
    center: Point,
    chosen: Option<usize>,
    /// Whether the button that opened it may still be held.
    held: bool,
    /// Where it was asked for, which is not its middle at the edge of a window.
    from: Point,
    entrance: Entrance,
}

/// A widget with commands in a circle: a right click or a long press opens it around the
/// pointer, and a flick toward a command chooses it.
///
/// Every command keeps its direction, so the hand learns it: hold the right button, flick, let
/// go. It works without haste as well, by click, arrow keys, or the digits. Up to eight commands
/// fit; put the ones used most at the top, right, bottom and left.
///
/// ```
/// use rusty_gui::{Button, CommandDial, DialItem, IconName};
/// let mut canvas = CommandDial::new(Button::new("Shape"), [
///     DialItem::new("copy", "Copy", IconName::Copy),
///     DialItem::new("edit", "Edit", IconName::Edit),
///     DialItem::new("delete", "Delete", IconName::Trash).danger(true),
/// ]);
/// assert_eq!(canvas.take_action(), None);
/// ```
#[derive(Debug)]
pub struct CommandDial<W> {
    child: W,
    bounds: Rect,
    /// The window at the last layout, which the circle stays inside.
    window: Rect,
    items: Vec<DialItem>,
    layer: Layer,
    opened: Option<Opened>,
    label: String,
    action: Option<String>,
}
impl<W: Widget> CommandDial<W> {
    /// Gives `child` commands, clockwise from the top. More than eight are left out.
    #[must_use]
    pub fn new(child: W, items: impl IntoIterator<Item = DialItem>) -> Self {
        Self {
            child,
            bounds: Rect::ZERO,
            window: Rect::ZERO,
            items: items.into_iter().take(MOST).collect(),
            layer: Layer::new(),
            opened: None,
            label: "Commands".into(),
            action: None,
        }
    }
    /// The name of the circle for a screen reader.
    #[must_use]
    pub fn with_label(mut self, label: impl Into<String>) -> Self {
        self.label = label.into();
        self
    }
    /// Uses the overlay stack of the host.
    #[must_use]
    pub fn with_layers(mut self, layers: Rc<RefCell<LayerStack>>) -> Self {
        self.layer.bind(layers);
        self
    }
    /// Replaces the commands and closes the circle.
    pub fn set_items(&mut self, items: impl IntoIterator<Item = DialItem>) {
        self.close();
        self.items = items.into_iter().take(MOST).collect();
    }
    /// The widget inside.
    #[must_use]
    pub fn child(&self) -> &W {
        &self.child
    }
    /// The widget inside, to change it.
    pub fn child_mut(&mut self) -> &mut W {
        &mut self.child
    }
    /// Whether the circle is open.
    #[must_use]
    pub fn is_open(&self) -> bool {
        self.opened.is_some()
    }
    /// The id of the command the person chose, once.
    pub fn take_action(&mut self) -> Option<String> {
        self.action.take()
    }
    /// Closes the circle without choosing.
    pub fn close(&mut self) {
        self.opened = None;
        self.layer.remove();
    }
    /// Opens the circle in the middle of the widget, for a button that does the same.
    ///
    /// While it is open, hand this widget every event first and paint it last, as with any
    /// other widget that opens something above its neighbors.
    pub fn open(&mut self) {
        self.open_at(self.bounds.center());
    }
    /// Opens the circle around `center`, or as near to it as the window allows.
    pub fn open_at(&mut self, center: Point) {
        if !self.items.is_empty() {
            self.opened = Some(Opened {
                center,
                chosen: None,
                held: false,
                from: center,
                entrance: Entrance::start(Pace::Fast),
            });
        }
    }
    fn radius(ctx: &UiContext<'_>) -> f32 {
        ctx.theme.spacing.s8 * if ctx.compact { 4.5 } else { 3.75 }
    }
    /// Radius of the free middle, where nothing is chosen.
    fn hole(ctx: &UiContext<'_>) -> f32 {
        Self::radius(ctx) * 0.36
    }
    fn center(&self, ctx: &UiContext<'_>) -> Point {
        let Some(open) = &self.opened else {
            return Point::ZERO;
        };
        let room = self.window;
        let need = Self::radius(ctx) + ctx.theme.spacing.s2;
        let fit = |v: f32, from: f32, long: f32| {
            if long < need * 2. {
                from + long * 0.5
            } else {
                v.clamp(from + need, from + long - need)
            }
        };
        Point::new(
            fit(open.center.x, room.x, room.width),
            fit(open.center.y, room.y, room.height),
        )
    }
    /// The middle of command `i`, `far` from the center.
    fn spot(&self, center: Point, i: usize, far: f32) -> Point {
        let (sin, cos) = (TAU * i as f32 / self.items.len() as f32).sin_cos();
        Point::new(center.x + sin * far, center.y - cos * far)
    }
    fn hit(&self, p: Point, ctx: &UiContext<'_>) -> Option<usize> {
        let center = self.center(ctx);
        let (x, y) = (p.x - center.x, p.y - center.y);
        if x.hypot(y) < Self::hole(ctx) {
            return None;
        }
        let n = self.items.len() as f32;
        let turn = (x.atan2(-y) / TAU).rem_euclid(1.);
        // However far out: a flick does not have to be measured.
        let i = (turn * n).round() as usize % self.items.len();
        Some(i).filter(|i| !self.items[*i].disabled)
    }
    fn step(&self, from: Option<usize>, way: isize) -> Option<usize> {
        let n = self.items.len() as isize;
        let mut at = from.map_or(if way > 0 { -1 } else { 0 }, |i| i as isize);
        for _ in 0..n {
            at = (at + way).rem_euclid(n);
            if !self.items[at as usize].disabled {
                return Some(at as usize);
            }
        }
        None
    }
    fn choose(&mut self, i: usize) {
        if let Some(item) = self.items.get(i).filter(|i| !i.disabled) {
            self.action = Some(item.id.clone());
            self.close();
        }
    }
    fn ink(item: &DialItem, chosen: bool, ctx: &UiContext<'_>) -> Color {
        let p = &ctx.theme.palette;
        if item.disabled {
            p.border_strong
        } else if item.danger && p.danger.contrast_ratio(p.surface_overlay) >= 4.5 && !chosen {
            p.danger
        } else {
            p.text
        }
    }
    fn paint_dial(&self, open: &Opened, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        let (p, s) = (&t.palette, t.spacing);
        let grown = open.entrance.progress(ctx);
        let center = self.center(ctx);
        let full = Self::radius(ctx) * (0.86 + 0.14 * grown);
        let hole = Self::hole(ctx);
        let disc = Rect::new(center.x - full, center.y - full, full * 2., full * 2.);
        crate::widgets::dialog::surface(c, disc, crate::CornerRadii::all(full), 3, ctx);
        let n = self.items.len();
        let half = 0.5 / n as f32;
        let turn = |turn: f32, far: f32| {
            let (sin, cos) = (TAU * turn).sin_cos();
            Point::new(center.x + sin * far, center.y - cos * far)
        };
        if let Some(i) = open.chosen {
            // A piece of the ring, with even room to everything around it.
            let (inner, outer) = (hole + s.s1, full - s.s1);
            let mid = i as f32 / n as f32;
            let steps = 20;
            let mut shape = [Point::ZERO; 42];
            for k in 0..=steps {
                let part = k as f32 / steps as f32 * 2. - 1.;
                let gap = |far: f32| if n == 1 { 0. } else { s.s0_5 / (TAU * far) };
                shape[k] = turn(mid + part * (half - gap(outer)), outer);
                shape[steps * 2 + 1 - k] = turn(mid + part * (half - gap(inner)), inner);
            }
            let danger = self.items[i].danger;
            let tone = if danger { p.danger } else { p.accent };
            c.fill_polygon(&shape, p.surface_overlay.mix(tone, 0.22));
            // A rim at the outer edge, for those who cannot tell the colors apart.
            let mut from = shape[0];
            for to in &shape[1..=steps] {
                c.draw_line(from, *to, t.focus_width, tone);
                from = *to;
            }
        }
        for i in 0..n {
            if n > 1 {
                let edge = (i as f32 + 0.5) / n as f32;
                let near = open.chosen.is_some_and(|c| c == i || c == (i + 1) % n);
                if !near {
                    let (a, b) = (turn(edge, hole + s.s2), turn(edge, full - s.s2));
                    c.draw_line(a, b, t.border_width(), p.border);
                }
            }
        }
        let size = t.type_scale.label;
        let line = font::line_height(size);
        let far = hole + (full - hole) * 0.54;
        let icon = s.s5;
        let room = (TAU * far / n as f32 * 0.86).min((full - hole) * 1.05);
        for (i, item) in self.items.iter().enumerate() {
            let chosen = open.chosen == Some(i);
            let ink = Self::ink(item, chosen, ctx).with_alpha(grown);
            let at = self.spot(center, i, far);
            let top = at.y - (icon + s.s0_5 + line) * 0.5;
            let place = Rect::new(at.x - icon * 0.5, top, icon, icon);
            draw_icon(c, place, item.icon, t.focus_width, ink);
            let row = Rect::new(at.x - room * 0.5, top + icon + s.s0_5, room, line);
            let weight = if chosen {
                FontWeight::SemiBold
            } else {
                FontWeight::Medium
            };
            line_label(c, row, &item.label, size, weight, ink, true);
        }
        c.stroke_rounded_rect(
            Rect::new(center.x - hole, center.y - hole, hole * 2., hole * 2.),
            crate::CornerRadii::all(hole),
            t.border_width(),
            p.border,
        );
        let cross = Rect::new(center.x - s.s2, center.y - s.s2, s.s4, s.s4);
        draw_icon(c, cross, IconName::Close, t.focus_width, p.muted);
    }
}
impl<W: Widget> Widget for CommandDial<W> {
    fn id(&self) -> WidgetId {
        self.child.id()
    }
    fn wants_tick(&self) -> bool {
        let opens = self.opened.as_ref().is_some_and(|o| o.entrance.pending());
        opens || self.child.wants_tick()
    }
    fn tick_interval_ms(&self) -> Option<f32> {
        if self.is_open() {
            None
        } else {
            self.child.tick_interval_ms()
        }
    }
    fn measure(&self, c: Constraints, ctx: &UiContext<'_>) -> Size {
        self.child.measure(c, ctx)
    }
    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        self.bounds = r;
        self.window = window_viewport().unwrap_or(r);
        let mut node = self.child.layout(r, ctx);
        if self.opened.is_none() {
            return node;
        }
        let t = ctx.theme;
        let p = &t.palette;
        let full = Self::radius(ctx);
        let center = self.center(ctx);
        let disc = Rect::new(center.x - full, center.y - full, full * 2., full * 2.);
        self.layer.register(LayerKind::Popover, vec![disc], true);
        let hole = Self::hole(ctx);
        let far = hole + (full - hole) * 0.54;
        let side = t.control_heights.touch;
        let nodes = (self.items.iter().enumerate())
            .map(|(i, item)| {
                let at = self.spot(center, i, far);
                let place = Rect::new(at.x - side * 0.5, at.y - side * 0.5, side, side);
                let chosen = self.opened.as_ref().and_then(|o| o.chosen) == Some(i);
                let id = self.layer.id.derived(i as u32 + 1);
                LayoutNode::new(id, item.label.clone(), WidgetRole::Text, place)
                    .with_contrast(p.text, p.surface_overlay, false)
                    .with_semantics(
                        Semantics::new(AccessRole::MenuItem)
                            .named(&item.label)
                            .disabled(item.disabled)
                            .selected(chosen)
                            .with_shortcut((i + 1).to_string())
                            .with_actions(&[AccessActionKind::Press]),
                    )
            })
            .collect();
        node.children.push(
            LayoutNode::new(self.layer.id, "CommandDial", WidgetRole::Overlay, disc)
                .with_semantics(Semantics::new(AccessRole::Menu).named(&self.label))
                .with_children(nodes),
        );
        node
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        self.child.paint(c, ctx);
        if let Some(open) = &self.opened {
            self.paint_dial(open, c, ctx);
        }
    }
    fn ime_cursor_rect(&self, ctx: &UiContext<'_>) -> Option<Rect> {
        self.child.ime_cursor_rect(ctx)
    }
    fn handle_accessibility_action(
        &mut self,
        target: WidgetId,
        action: &AccessAction,
        ctx: &UiContext<'_>,
    ) -> EventResponse {
        if self.is_open() && matches!(action, AccessAction::Press) {
            let id = self.layer.id;
            if let Some(i) = (0..self.items.len()).find(|i| id.derived(*i as u32 + 1) == target) {
                self.choose(i);
                return EventResponse::HANDLED_REPAINT;
            }
        }
        if target == self.id() && matches!(action, AccessAction::ShowMenu) {
            self.open();
            return EventResponse {
                request_focus: true,
                request_tick: true,
                ..EventResponse::HANDLED_REPAINT
            };
        }
        self.child.handle_accessibility_action(target, action, ctx)
    }
    fn handle_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        if self.opened.is_none() {
            let covered = self.layer.top_id().is_some();
            let (pos, keys) = match e {
                Event::ContextMenu { pos } if self.bounds.contains_half_open(*pos) => (*pos, false),
                Event::KeyDown { key, modifiers, .. }
                    if key.opens_context_menu(*modifiers) && ctx.is_focused(self.id()) =>
                {
                    (self.bounds.center(), true)
                }
                _ => return self.child.handle_event(e, ctx),
            };
            if covered || self.items.is_empty() {
                return EventResponse::IGNORED;
            }
            self.open_at(pos);
            let first = self.step(None, 1).filter(|_| keys);
            if let Some(open) = &mut self.opened {
                open.chosen = first;
                open.held = !keys;
            }
            return EventResponse {
                request_focus: true,
                request_tick: true,
                ..EventResponse::HANDLED_REPAINT
            };
        }
        self.while_open(e, ctx)
    }
}
impl<W: Widget> CommandDial<W> {
    fn while_open(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        if self.layer.top_id().is_some() && !self.layer.top() {
            return EventResponse::IGNORED;
        }
        let point = match e {
            Event::PointerMove(p) => Some(*p),
            Event::PointerDown { pos, .. } | Event::PointerUp { pos, .. } => Some(*pos),
            _ => None,
        };
        let on = point.and_then(|p| self.hit(p, ctx));
        let center = self.center(ctx);
        let inside =
            point.is_some_and(|p| (p.x - center.x).hypot(p.y - center.y) <= Self::radius(ctx));
        let Some(open) = &mut self.opened else {
            return EventResponse::IGNORED;
        };
        // At the edge of a window the circle is not around the pointer, and the press that
        // opened it would already lie on a command.
        let still = open.held
            && point.is_some_and(|p| (p.x - open.from.x).hypot(p.y - open.from.y) < STILL);
        let on = on.filter(|_| !still);
        match e {
            Event::PointerMove(_) => {
                let old = open.chosen;
                // Beyond the circle only a flick with the button held still chooses.
                open.chosen = on.filter(|_| inside || open.held);
                EventResponse {
                    handled: true,
                    needs_repaint: old != open.chosen,
                    request_tick: open.entrance.pending(),
                    cursor: open.chosen.map(|_| CursorIcon::Pointer),
                    ..EventResponse::IGNORED
                }
            }
            Event::PointerUp { .. } => {
                if let Some(i) = on.filter(|_| inside || open.held) {
                    self.choose(i);
                } else {
                    // Let go where it began: it stays open for a click.
                    open.held = false;
                }
                EventResponse::HANDLED_REPAINT
            }
            Event::PointerDown { .. } => {
                if inside && on.is_some() {
                    open.chosen = on;
                } else {
                    self.close();
                }
                EventResponse::HANDLED_REPAINT
            }
            Event::KeyDown { key, .. } => {
                let old = open.chosen;
                let to = match key {
                    Key::Escape => {
                        self.close();
                        return EventResponse::HANDLED_REPAINT;
                    }
                    Key::Enter | Key::Character(' ') => {
                        if let Some(i) = old {
                            self.choose(i);
                        }
                        return EventResponse::HANDLED_REPAINT;
                    }
                    Key::Character(d) if d.is_ascii_digit() => {
                        if let Some(i) = d.to_digit(10).and_then(|d| d.checked_sub(1)) {
                            self.choose(i as usize);
                        }
                        return EventResponse::HANDLED_REPAINT;
                    }
                    Key::ArrowRight | Key::ArrowDown | Key::Tab => self.step(old, 1),
                    Key::ArrowLeft | Key::ArrowUp => self.step(old, -1),
                    Key::Home => self.step(None, 1),
                    Key::End => self.step(None, -1),
                    _ => return EventResponse::HANDLED_REPAINT,
                };
                if let Some(open) = &mut self.opened {
                    open.chosen = to;
                }
                EventResponse::HANDLED_REPAINT
            }
            Event::Tick { .. } => {
                let r = open.entrance.advance(e, ctx);
                r.merge(self.child.handle_event(e, ctx))
            }
            Event::FocusLost | Event::Resize(_) => {
                self.close();
                self.child.handle_event(e, ctx).merge(EventResponse {
                    needs_repaint: true,
                    ..EventResponse::IGNORED
                })
            }
            Event::Scroll { .. } | Event::TextInput(_) | Event::MultiClick { .. } => {
                EventResponse::HANDLED_REPAINT
            }
            _ => self.child.handle_event(e, ctx),
        }
    }
}
