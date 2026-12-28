//! `Menu` / `MenuButton` popup action list with shortcuts, separators, danger items, and roving focus.
use super::{
    caption, copy_size,
    dialog::{Entrance, Layer, place, shifted, surface},
    label,
    pick_list::RowWheel,
};
use crate::{
    AccessRole, Button, Canvas, Color, Constraints, CornerRadii, Event, EventResponse, FontWeight,
    Insets, Key, LayerKind, LayerStack, LayoutNode, MouseButton, Pace, Point, Rect, Semantics,
    Size, UiContext, Widget, WidgetId, WidgetRole, font,
    overlay::{AnchorPlacement, popup_area, without_window},
    untrusted::display_text,
};
use std::{cell::RefCell, rc::Rc};

/// Entry in an action menu.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MenuItem {
    /// Named command with optional shortcut text.
    Action {
        /// Stable value delivered upon activation.
        id: String,
        /// Visible command name.
        label: String,
        /// Keyboard shortcut displayed on the trailing edge.
        shortcut_hint: Option<String>,
        /// Emphasizes a destructive command.
        danger: bool,
        /// Prevents pointer and keyboard activation.
        disabled: bool,
    },
    /// Non-interactive group divider.
    Separator,
}
impl MenuItem {
    /// Creates an enabled, ordinary command.
    #[must_use]
    pub fn action(id: impl Into<String>, label: impl Into<String>) -> Self {
        Self::Action {
            id: id.into(),
            label: label.into(),
            shortcut_hint: None,
            danger: false,
            disabled: false,
        }
    }
    fn enabled(&self) -> bool {
        matches!(
            self,
            Self::Action {
                disabled: false,
                ..
            }
        )
    }
}
/// The space from the start of a row's icon to the start of its label.
pub(super) fn icon_column(ctx: &UiContext<'_>) -> f32 {
    ctx.theme.spacing.s6
}
/// Popup action menu with its own trigger.
pub type Menu = MenuButton;

/// A button and its anchored, keyboard-navigable command list.
pub struct MenuButton {
    trigger: Button,
    entrance: Entrance,
    layer: Layer,
    popup_id: WidgetId,
    items: Vec<(WidgetId, MenuItem)>,
    /// Rows start with a column for icons, as [`icon_column`] measures it.
    icons: bool,
    anchor: Rect,
    viewport: Option<Rect>,
    popup: Option<Rect>,
    active: Option<usize>,
    pressed: Option<usize>,
    activated: Option<String>,
    wheel: RowWheel,
    first: usize,
    rows: Vec<(usize, Rect)>,
}
impl MenuButton {
    /// Creates a trigger with commands in display order.
    #[must_use]
    pub fn new(label: impl Into<String>, items: impl IntoIterator<Item = MenuItem>) -> Self {
        let trigger = Button::new(label);
        let mut layer = Layer::new();
        layer.id = trigger.id();
        Self {
            layer,
            trigger,
            popup_id: WidgetId::next(),
            items: items.into_iter().map(|i| (WidgetId::next(), i)).collect(),
            icons: false,
            entrance: Entrance::settled(),
            anchor: Rect::ZERO,
            viewport: None,
            popup: None,
            active: None,
            pressed: None,
            activated: None,
            wheel: RowWheel::default(),
            first: 0,
            rows: Vec::new(),
        }
    }
    /// Reserves room in front of every label for icons that the owner paints.
    pub(super) fn reserve_icons(&mut self, icons: bool) {
        self.icons = icons;
    }
    /// Connects this menu to the host stack.
    #[must_use]
    pub fn with_layers(mut self, layers: Rc<RefCell<LayerStack>>) -> Self {
        self.layer.bind(layers);
        self
    }
    /// Sets the window bounds for flip and shift placement.
    pub fn set_viewport(&mut self, v: Rect) {
        self.viewport = Some(v)
    }
    /// Currently visible popup, excluding the trigger.
    #[must_use]
    pub fn overlay_bounds(&self) -> Option<Rect> {
        self.popup
    }
    /// Whether the popup is visible.
    #[must_use]
    pub fn is_open(&self) -> bool {
        self.popup.is_some()
    }
    /// Focused command index, counting separators.
    #[must_use]
    pub fn active_index(&self) -> Option<usize> {
        self.active
    }
    /// Takes the last chosen command once.
    pub fn take_activated(&mut self) -> Option<String> {
        self.activated.take()
    }
    /// Dismisses the popup without choosing an action.
    pub fn close(&mut self) {
        self.layer.remove();
        self.popup = None;
        self.active = None;
        self.pressed = None;
        self.rows.clear();
        self.first = 0;
        self.wheel = RowWheel::default();
    }
    fn activate(&mut self) {
        if let Some(i) = self.active {
            if let MenuItem::Action {
                id,
                disabled: false,
                ..
            } = &self.items[i].1
            {
                self.activated = Some(id.clone());
                self.close();
            }
        }
    }
    fn navigate(&mut self, key: Key, ctx: &UiContext<'_>) {
        let n = self.items.len();
        if n == 0 {
            return;
        }
        let back = matches!(key, Key::ArrowUp | Key::End);
        let from = match (key, self.active) {
            (Key::Home | Key::End, _) | (_, None) => {
                if back {
                    0
                } else {
                    n - 1
                }
            }
            (_, Some(i)) => i,
        };
        self.active = (1..=n)
            .map(|step| {
                if back {
                    (from + n - step) % n
                } else {
                    (from + step) % n
                }
            })
            .find(|&i| self.items[i].1.enabled());
        self.position(ctx, true);
    }
    fn height(item: &MenuItem, ctx: &UiContext<'_>) -> f32 {
        if matches!(item, MenuItem::Separator) {
            ctx.theme.spacing.s2
        } else if ctx.compact {
            ctx.control_height() + ctx.theme.spacing.touch_gap * 0.5
        } else {
            ctx.control_height()
        }
    }
    fn gap_before(&self, i: usize, ctx: &UiContext<'_>) -> f32 {
        if i > 0
            && matches!(self.items[i - 1].1, MenuItem::Action { .. })
            && matches!(self.items[i].1, MenuItem::Action { .. })
        {
            super::option_gap(ctx)
        } else {
            0.
        }
    }
    fn position(&mut self, ctx: &UiContext<'_>, reveal: bool) {
        let s = ctx.theme.spacing;
        let pad = s.s1;
        let column = if self.icons { icon_column(ctx) } else { 0. };
        let mut width = self.anchor.width.max(s.s8 * 5.);
        let mut height = pad * 2.;
        for (i, (_, item)) in self.items.iter().enumerate() {
            height += Self::height(item, ctx) + self.gap_before(i, ctx);
            if let MenuItem::Action {
                label,
                shortcut_hint,
                ..
            } = item
            {
                let hint = shortcut_hint.as_ref().map_or(0., |text| {
                    font::measure_text(text, ctx.theme.type_scale.label, FontWeight::Medium).width
                        + s.s4
                });
                // Measured as it is painted. Whole pixels, so that rounding in the layout
                // cannot leave a label a hair too little and cost it a word.
                let name = display_text(label);
                let name = font::measure_text(&name, copy_size(ctx), FontWeight::Medium).width;
                width = width.max((column + name + hint + 2. * (pad + s.s3)).ceil());
            }
        }
        if let (None, Some(window)) = (self.viewport, popup_area()) {
            // A menu that has to scroll stays beside its trigger while that leaves a usable list.
            let above = self.anchor.y - window.y;
            let below = window.bottom() - self.anchor.bottom();
            let room = above.max(below) - 2. * s.s2;
            if room >= super::pick_list::FEWEST_ROWS as f32 * ctx.control_height() + 2. * pad {
                height = height.min(room);
            }
        }
        let size = Size::new(width, height);
        let place = || {
            let bottom = AnchorPlacement::BottomStart;
            place(self.anchor, size, self.viewport, bottom, ctx)
        };
        let row = ctx.control_height();
        let too_small = |inner: Rect| inner.height < row || inner.width < row;
        let mut popup = place();
        let mut inner = popup.inset(Insets::all(pad));
        if self.viewport.is_none() && too_small(inner) {
            // Not one row fits in the window, so the menu is cut off rather than kept shut.
            popup = without_window(place);
            inner = popup.inset(Insets::all(pad));
        }
        if too_small(inner) {
            self.close();
            return;
        }
        // Never leave an empty tail when the popup grows or a wheel skips many rows.
        let mut remaining = inner.height;
        for j in (0..self.items.len()).rev() {
            remaining -= Self::height(&self.items[j].1, ctx);
            if remaining < 0. {
                break;
            }
            self.first = self.first.min(j);
            remaining -= self.gap_before(j, ctx);
        }
        if let Some(i) = self.active.filter(|_| reveal) {
            self.first = self.first.min(i);
            let mut remaining = inner.height;
            for j in (self.first..=i).rev() {
                remaining -= Self::height(&self.items[j].1, ctx);
                if j < i {
                    remaining -= self.gap_before(j + 1, ctx);
                }
                if remaining < 0. {
                    self.first = j + 1;
                    break;
                }
            }
        }
        self.rows.clear();
        let mut y = inner.y;
        for (i, (_, item)) in self.items.iter().enumerate().skip(self.first) {
            if i > self.first {
                y += self.gap_before(i, ctx);
            }
            let h = Self::height(item, ctx);
            if y + h > inner.bottom() {
                break;
            }
            self.rows.push((i, Rect::new(inner.x, y, inner.width, h)));
            y += h;
        }
        if self.popup.is_none() {
            self.entrance = Entrance::start(Pace::Fast);
        }
        self.popup = Some(popup);
        self.layer
            .register(LayerKind::Popover, vec![self.anchor, popup], true);
    }
    fn hit(&self, p: Point) -> Option<usize> {
        self.rows
            .iter()
            .find_map(|&(i, r)| (r.contains_half_open(p) && self.items[i].1.enabled()).then_some(i))
    }
    fn colors(&self, i: usize, ctx: &UiContext<'_>) -> (Color, Color) {
        let p = &ctx.theme.palette;
        let fill = if self.pressed == Some(i) {
            p.press
        } else if self.active == Some(i) {
            p.hover
        } else {
            p.surface_overlay
        };
        let ink = match self.items[i].1 {
            MenuItem::Action { disabled: true, .. } => p.muted,
            MenuItem::Action { danger: true, .. } if p.danger.contrast_ratio(fill) >= 4.5 => {
                p.danger
            }
            _ => p.text,
        };
        (ink, fill)
    }
}
impl Widget for MenuButton {
    fn id(&self) -> WidgetId {
        self.layer.id
    }
    fn measure(&self, c: Constraints, ctx: &UiContext<'_>) -> Size {
        self.trigger.measure(c, ctx)
    }
    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        self.anchor = r;
        let mut root = self.trigger.layout(r, ctx);
        root.semantics = Some(
            Semantics::new(AccessRole::Button)
                .named(root.label.clone())
                .expanded(self.is_open())
                .adding_action(crate::AccessActionKind::ShowMenu, root.interactive),
        );
        if self.is_open() {
            self.entrance.prepare(ctx);
            self.position(ctx, false)
        }
        if let Some(popup) = self.popup {
            let mut menu = LayoutNode::new(self.popup_id, "Menu", WidgetRole::Overlay, popup)
                .with_semantics(Semantics::new(AccessRole::Menu).named("Actions menu"));
            for &(i, row) in &self.rows {
                let (id, item) = &self.items[i];
                if let MenuItem::Action { label, .. } = item {
                    let (fg, bg) = self.colors(i, ctx);
                    menu.children.push(
                        LayoutNode::new(*id, label, WidgetRole::Control, row)
                            .with_semantics(
                                Semantics::new(AccessRole::MenuItem)
                                    .named(label)
                                    .disabled(!item.enabled()),
                            )
                            .with_interactive(item.enabled())
                            .with_contrast(fg, bg, false),
                    );
                } else {
                    menu.children.push(
                        LayoutNode::new(*id, "Separator", WidgetRole::Surface, row)
                            .with_semantics(Semantics::new(AccessRole::Separator)),
                    );
                }
            }
            root.children.push(menu)
        }
        root
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        self.trigger.paint(c, ctx);
        let Some(popup) = self.popup else { return };
        self.entrance
            .paint_popup(c, self.anchor, popup, ctx, |c, delta| {
                self.paint_menu(c, popup, delta, ctx);
            });
    }
    fn handle_accessibility_action(
        &mut self,
        target: WidgetId,
        action: &crate::AccessAction,
        ctx: &UiContext<'_>,
    ) -> EventResponse {
        // Enter inside the open menu runs a command. A press named the trigger itself.
        if target == self.id() && self.is_open() && matches!(action, crate::AccessAction::Press) {
            if !self.layer.top() {
                return EventResponse::IGNORED;
            }
            self.close();
            return EventResponse {
                request_focus: true,
                ..EventResponse::HANDLED_REPAINT
            };
        }
        // ShowMenu opens the popup exactly like activating the trigger.
        let action = match action {
            crate::AccessAction::ShowMenu if !self.is_open() => &crate::AccessAction::Press,
            crate::AccessAction::ShowMenu => return EventResponse::IGNORED,
            other => other,
        };
        crate::widget::keyboard_action(self, target, action, ctx)
    }
    fn handle_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        let response = self.input(e, ctx);
        if self.is_open() {
            response.merge(self.entrance.advance(e, ctx))
        } else {
            response
        }
    }
}
impl MenuButton {
    fn paint_menu(&self, c: &mut Canvas<'_>, popup: Rect, delta: Point, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        let s = t.spacing;
        let p = &t.palette;
        let radii = CornerRadii::all(t.radii.lg);
        surface(c, shifted(popup, delta), radii, 3, ctx);
        let inner = radii.inner(s.s1);
        for &(i, row) in &self.rows {
            let row = shifted(row, delta);
            let mut text = row.inset(Insets::symmetric(s.s3, 0.));
            let MenuItem::Action {
                label: name,
                shortcut_hint,
                danger,
                disabled,
                ..
            } = &self.items[i].1
            else {
                c.draw_line(
                    Point::new(text.x, text.center().y),
                    Point::new(text.right(), text.center().y),
                    t.focus_width * 0.5,
                    p.border,
                );
                continue;
            };
            let (ink, bg) = self.colors(i, ctx);
            if self.active == Some(i) || self.pressed == Some(i) {
                let inset = t.focus_width + t.focus_offset;
                let fill = row.inset(Insets::all(inset));
                let corners = inner.inner(inset);
                c.fill_rounded_rect(fill, corners, bg);
                if ctx.is_focus_visible(self.id()) {
                    c.draw_focus_ring(fill, corners, t.focus_width, t.focus_offset, p.focus);
                }
            }
            if *danger && !disabled {
                c.fill_circle(Point::new(row.x + s.s1_5, row.center().y), s.s0_5, ink)
            }
            if let Some(hint) = shortcut_hint {
                let width = font::measure_text(hint, t.type_scale.label, FontWeight::Medium).width;
                if width + s.s6 < text.width {
                    label(
                        c,
                        Rect::new(text.right() - width, text.y, width, text.height),
                        hint,
                        t.type_scale.label,
                        p.muted,
                        false,
                    );
                    text.width -= width + s.s4;
                }
            }
            caption(c, text, name, copy_size(ctx), ink, false, t);
            if *disabled {
                let x = row.x + s.s1_5;
                let y = row.center().y;
                c.draw_line(
                    Point::new(x - s.s0_5, y),
                    Point::new(x + s.s0_5, y),
                    t.focus_width,
                    ink,
                )
            }
        }
    }
    fn input(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        if self.items.is_empty() {
            return EventResponse::IGNORED;
        }
        if let Some(popup) = self.popup {
            if !self.layer.top() {
                return EventResponse::IGNORED;
            }
            if let Some(r) = self.layer.dismissal(e) {
                self.close();
                return r;
            }
            match e {
                Event::FocusLost | Event::KeyDown { key: Key::Tab, .. } => {
                    self.close();
                    self.trigger.handle_event(&Event::FocusLost, ctx);
                    return EventResponse {
                        needs_repaint: true,
                        ..EventResponse::IGNORED
                    };
                }
                Event::KeyDown { key, .. } => {
                    match key {
                        Key::ArrowUp | Key::ArrowDown | Key::Home | Key::End => {
                            self.navigate(*key, ctx)
                        }
                        Key::Enter | Key::Character(' ') => self.activate(),
                        _ => return EventResponse::IGNORED,
                    }
                    return EventResponse::HANDLED_REPAINT;
                }
                Event::PointerDown {
                    pos,
                    button: MouseButton::Left,
                    ..
                } if popup.contains_half_open(*pos) => {
                    self.pressed = self.hit(*pos);
                    self.active = self.pressed.or(self.active);
                    return EventResponse::HANDLED_REPAINT;
                }
                Event::PointerMove(pos) if popup.contains_half_open(*pos) => {
                    self.active = self.hit(*pos).or(self.active);
                    return EventResponse::HANDLED_REPAINT;
                }
                Event::PointerUp {
                    pos,
                    button: MouseButton::Left,
                    ..
                } if self.pressed.is_some() => {
                    let pressed = self.pressed.take();
                    if self.hit(*pos) == pressed {
                        self.active = pressed;
                        self.activate()
                    }
                    return EventResponse::HANDLED_REPAINT;
                }
                Event::Scroll {
                    pos,
                    delta_x,
                    delta_y,
                    ..
                } if popup.contains_half_open(*pos) => {
                    let Some(steps) = self.wheel.steps(*delta_x, *delta_y, ctx) else {
                        return EventResponse::IGNORED;
                    };
                    if steps != 0 {
                        self.first = self.first.saturating_add_signed(steps);
                        self.pressed = None;
                        self.position(ctx, false);
                    }
                    return EventResponse {
                        handled: true,
                        needs_repaint: steps != 0,
                        ..EventResponse::IGNORED
                    };
                }
                _ => {}
            }
        } else if ctx.is_focused(self.id()) {
            if let Event::KeyDown {
                key: key @ (Key::ArrowDown | Key::ArrowUp),
                ..
            } = e
            {
                self.navigate(*key, ctx);
                return EventResponse::HANDLED_REPAINT;
            }
        }
        let r = self.trigger.handle_event(e, ctx);
        if self.trigger.was_clicked() {
            if self.is_open() {
                self.close()
            } else {
                self.navigate(Key::Home, ctx)
            }
        }
        r
    }
}
