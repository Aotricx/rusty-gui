//! Anchored secondary-click commands and horizontal application menus.
use super::{caption, copy_size, dialog::surface, label, menu::icon_column};
use crate::{
    AccessAction, AccessActionKind, AccessRole, Canvas, Constraints, CornerRadii, Event,
    EventResponse, FontWeight, IconName, Insets, Key, LayerStack, LayoutNode, MenuButton, MenuItem,
    Modifiers, MouseButton, Point, Rect, Semantics, Size, UiContext, Widget, WidgetId, WidgetRole,
    font, overlay::without_window, widgets::draw_icon,
};
use std::{cell::RefCell, collections::HashMap, rc::Rc};

type Layers = Rc<RefCell<LayerStack>>;

// MenuButton already owns the roving index, keyboard traversal, pressed
// activation, wheel paging, placement, and LayerStack entry. Use a virtual
// trigger and paint the resulting rows with an optional leading icon column, for which
// MenuButton reserves the width.
struct Popup {
    menu: MenuButton,
    layers: Layers,
    items: Vec<MenuItem>,
    icons: HashMap<String, IconName>,
    anchor: Rect,
    viewport: Option<Rect>,
    indices: HashMap<WidgetId, usize>,
    overlay: Option<LayoutNode>,
    pressed: Option<WidgetId>,
    action: Option<String>,
}
impl Popup {
    fn new(items: impl IntoIterator<Item = MenuItem>, layers: Layers) -> Self {
        let items: Vec<_> = items.into_iter().collect();
        let menu = MenuButton::new("", items.iter().cloned()).with_layers(layers.clone());
        let mut popup = Self {
            menu,
            layers,
            items,
            icons: HashMap::new(),
            anchor: Rect::ZERO,
            viewport: None,
            indices: HashMap::new(),
            overlay: None,
            pressed: None,
            action: None,
        };
        popup.reserve_icons();
        popup
    }
    /// One icon, or one mark for a disabled or destructive command, indents every label.
    fn has_icons(&self) -> bool {
        !self.icons.is_empty()
            || self.items.iter().any(|item| {
                matches!(
                    item,
                    MenuItem::Action { disabled: true, .. } | MenuItem::Action { danger: true, .. }
                )
            })
    }
    fn reserve_icons(&mut self) {
        let icons = self.has_icons();
        self.menu.reserve_icons(icons);
    }
    fn top(&self) -> bool {
        self.layers.borrow().top_interactive() == Some(self.menu.id())
    }
    fn open(&mut self, anchor: Rect, key: Key, ctx: &UiContext<'_>) {
        self.close();
        self.anchor = anchor;
        self.menu.layout(anchor, ctx);
        let focus = UiContext {
            focused: Some(self.menu.id()),
            ..*ctx
        };
        self.menu.handle_event(
            &Event::KeyDown {
                keypad: false,
                key,
                modifiers: Modifiers::default(),
            },
            &focus,
        );
        // Before clipping the first layout to the viewport, record the stable
        // row IDs. This preserves duplicate labels and scrolling offsets.
        if self.indices.is_empty() {
            let mut all = without_window(|| self.menu.layout(anchor, ctx));
            if let Some(all) = all.children.pop() {
                self.indices = all
                    .children
                    .iter()
                    .enumerate()
                    .map(|(i, n)| (n.id, i))
                    .collect();
            }
        }
        self.layout(ctx);
    }
    fn close(&mut self) {
        self.menu.close();
        self.pressed = None;
        self.overlay = None;
    }
    fn layout(&mut self, ctx: &UiContext<'_>) {
        if self.menu.is_open() {
            if let Some(v) = self.viewport {
                self.menu.set_viewport(v);
            }
            self.overlay = self.menu.layout(self.anchor, ctx).children.pop();
            if let Some(overlay) = &mut self.overlay {
                if let Some(sem) = overlay.semantics.as_mut() {
                    sem.name = Some("Context menu".to_owned());
                }
            }
        } else {
            self.overlay = None;
        }
    }
    fn shortcut(&mut self, event: &Event) -> bool {
        let Event::KeyDown {
            key: Key::Character(key),
            modifiers,
            ..
        } = event
        else {
            return false;
        };
        for item in &self.items {
            if let MenuItem::Action {
                id,
                shortcut_hint: Some(hint),
                disabled: false,
                ..
            } = item
            {
                let Some((prefix, letter)) = hint.rsplit_once('+') else {
                    continue;
                };
                if !letter.eq_ignore_ascii_case(&key.to_string()) {
                    continue;
                }
                let mut mods = Modifiers::default();
                let valid = prefix.split('+').all(|part| {
                    match part.to_ascii_lowercase().as_str() {
                        "cmd" | "command" | "meta" => mods.meta = true,
                        "ctrl" | "control" => mods.ctrl = true,
                        "alt" | "option" => mods.alt = true,
                        "shift" => mods.shift = true,
                        _ => return false,
                    }
                    true
                });
                if valid && mods == *modifiers {
                    self.action = Some(id.clone());
                    self.close();
                    return true;
                }
            }
        }
        false
    }
    fn event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        if !self.top() {
            return EventResponse::IGNORED;
        }
        if self.shortcut(e) {
            return EventResponse::HANDLED_REPAINT;
        }
        match e {
            Event::PointerDown {
                pos,
                button: MouseButton::Left,
                ..
            } => {
                self.pressed = self
                    .overlay
                    .as_ref()
                    .and_then(|n| {
                        n.children
                            .iter()
                            .find(|r| r.interactive && r.bounds.contains_half_open(*pos))
                    })
                    .map(|r| r.id);
            }
            Event::PointerUp { .. } | Event::FocusLost | Event::Scroll { .. } => {
                self.pressed = None
            }
            _ => {}
        }
        let mut response = self.menu.handle_event(e, ctx);
        if let Some(action) = self.menu.take_activated() {
            self.action = Some(action);
        }
        self.layout(ctx);
        if !self.menu.is_open() && matches!(e, Event::PointerDown { .. }) {
            response.handled = true;
        }
        response
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let Some(node) = &self.overlay else {
            return;
        };
        let t = ctx.theme;
        let s = t.spacing;
        let p = &t.palette;
        let radius = CornerRadii::all(t.radii.lg);
        surface(c, node.bounds, radius, 3, ctx);
        let column = if self.has_icons() {
            icon_column(ctx)
        } else {
            0.
        };
        // Match each visible row to the original item, even after wheel scrolling.
        for row in &node.children {
            let mut r = row.bounds.inset(Insets::symmetric(s.s3, 0.));
            let y = r.center().y;
            let Some(sample) = row.contrast else {
                c.draw_line(
                    Point::new(r.x, y),
                    Point::new(r.right(), y),
                    t.focus_width * 0.5,
                    p.border,
                );
                continue;
            };
            let Some(&index) = self.indices.get(&row.id) else {
                continue;
            };
            let MenuItem::Action {
                id,
                label: name,
                shortcut_hint,
                danger,
                disabled,
            } = &self.items[index]
            else {
                continue;
            };
            if self.menu.active_index() == Some(index) || self.pressed == Some(row.id) {
                let pad = t.focus_offset + t.focus_width;
                let fill = row.bounds.inset(Insets::all(pad));
                let radii = radius.inner(s.s1 + pad);
                c.fill_rounded_rect(
                    fill,
                    radii,
                    if self.pressed == Some(row.id) {
                        p.press
                    } else {
                        sample.bg
                    },
                );
                if ctx.focus_visible && self.top() {
                    c.draw_focus_ring(fill, radii, t.focus_width, t.focus_offset, p.focus);
                }
            }
            let icon = if *disabled {
                Some(IconName::Minus)
            } else {
                self.icons
                    .get(id)
                    .copied()
                    .or(danger.then_some(IconName::Warning))
            };
            if let Some(icon) = icon {
                draw_icon(
                    c,
                    Rect::new(r.x, y - s.s2, s.s4, s.s4),
                    icon,
                    t.focus_width,
                    sample.fg,
                );
            }
            r.x += column;
            r.width = (r.width - column).max(0.);
            if let Some(hint) = shortcut_hint {
                let width = font::measure_text(hint, t.type_scale.label, FontWeight::Medium).width;
                if width + s.s6 < r.width {
                    label(
                        c,
                        Rect::new(r.right() - width, r.y, width, r.height),
                        hint,
                        t.type_scale.label,
                        p.muted,
                        false,
                    );
                    r.width -= width + s.s4;
                }
            }
            caption(c, r, name, copy_size(ctx), sample.fg, false, t);
        }
    }
}

/// A child with an anchored command popup. Shift+F10 uses the AppKit F10
/// character (`U+F70D`), and hosts may also send [`Event::ContextMenu`].
pub struct ContextMenu<W: Widget> {
    /// Wrapped widget, retaining its identity and keyboard focus.
    pub child: W,
    popup: Popup,
    bounds: Rect,
}
impl<W: Widget> ContextMenu<W> {
    /// Wraps a widget and its context commands.
    pub fn new(child: W, items: impl IntoIterator<Item = MenuItem>) -> Self {
        Self {
            child,
            popup: Popup::new(items, Rc::default()),
            bounds: Rect::ZERO,
        }
    }
    /// Uses the host's shared overlay stack.
    #[must_use]
    pub fn with_layers(mut self, layers: Layers) -> Self {
        self.popup.menu = self.popup.menu.with_layers(layers.clone());
        self.popup.layers = layers;
        self
    }
    /// Assigns an icon by action ID.
    #[must_use]
    pub fn with_icon(mut self, id: impl Into<String>, icon: IconName) -> Self {
        self.popup.icons.insert(id.into(), icon);
        self.popup.reserve_icons();
        self
    }
    /// Limits the popup to the window rectangle.
    pub fn set_viewport(&mut self, viewport: Rect) {
        self.popup.viewport = Some(viewport);
    }
    /// Whether the popup is visible.
    #[must_use]
    pub fn is_open(&self) -> bool {
        self.popup.menu.is_open()
    }
    /// Takes the last activated command once.
    pub fn take_action(&mut self) -> Option<String> {
        self.popup.action.take()
    }
    /// Dismisses the popup.
    pub fn close(&mut self) {
        self.popup.close();
    }
    /// Opens the menu beside `anchor` and leaves that in sight.
    pub(crate) fn open_beside(&mut self, anchor: Rect, ctx: &UiContext<'_>) {
        self.popup.open(anchor, Key::ArrowDown, ctx);
    }
    /// The row of the open menu that the keyboard is on.
    pub(crate) fn current_row(&self) -> Option<WidgetId> {
        let active = self.popup.menu.active_index()?;
        let rows = &self.popup.overlay.as_ref()?.children;
        let index = |id| self.popup.indices.get(&id) == Some(&active);
        rows.iter().map(|row| row.id).find(|&id| index(id))
    }
}
impl<W: Widget> Widget for ContextMenu<W> {
    fn id(&self) -> WidgetId {
        self.child.id()
    }

    fn wants_tick(&self) -> bool {
        self.child.wants_tick()
    }
    fn fills_width(&self) -> bool {
        self.child.fills_width()
    }
    fn measure(&self, c: Constraints, ctx: &UiContext<'_>) -> Size {
        self.child.measure(c, ctx)
    }
    fn layout(&mut self, bounds: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        self.bounds = bounds;
        let mut root = self.child.layout(bounds, ctx);
        // Advertise ShowMenu on the wrapped widget so assistive technology can open the menu.
        let semantics = root.semantics.take().unwrap_or_else(|| Semantics {
            role: Some(crate::AccessRole::from_widget_role(root.role)),
            ..Semantics::default()
        });
        root.semantics =
            Some(semantics.adding_action(AccessActionKind::ShowMenu, root.interactive));
        self.popup.layout(ctx);
        if let Some(node) = &self.popup.overlay {
            root.children.push(node.clone());
        }
        root
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let child_ctx = UiContext {
            focus_visible: ctx.focus_visible && !self.is_open(),
            ..*ctx
        };
        self.child.paint(c, &child_ctx);
        self.popup.paint(c, ctx);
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
        if target == self.id() && matches!(action, AccessAction::ShowMenu) {
            // Same path as Shift+F10 / the Menu key: open anchored at the widget.
            if self.is_open() || self.popup.layers.borrow().top_interactive().is_some() {
                return EventResponse::IGNORED;
            }
            self.popup.open(
                Rect::new(self.bounds.center().x, self.bounds.center().y, 0., 0.),
                Key::ArrowDown,
                ctx,
            );
            return if self.is_open() {
                EventResponse {
                    request_focus: true,
                    ..EventResponse::HANDLED_REPAINT
                }
            } else {
                EventResponse::IGNORED
            };
        }
        self.child.handle_accessibility_action(target, action, ctx)
    }
    fn handle_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        if self.is_open() {
            let r = self.popup.event(e, ctx);
            if matches!(e, Event::FocusLost | Event::Resize(_) | Event::Tick { .. }) {
                return r.merge(self.child.handle_event(e, ctx));
            }
            return r;
        }
        if self.popup.layers.borrow().top_interactive().is_some()
            && matches!(
                e,
                Event::ContextMenu { .. } | Event::KeyDown { .. } | Event::PointerDown { .. }
            )
        {
            return EventResponse::IGNORED;
        }
        let pos = match e {
            Event::ContextMenu { pos } if self.bounds.contains_half_open(*pos) => Some(*pos),
            Event::KeyDown { key, modifiers, .. }
                if key.opens_context_menu(*modifiers) && ctx.is_focused(self.id()) =>
            {
                Some(self.bounds.center())
            }
            _ => None,
        };
        if let Some(p) = pos {
            self.popup
                .open(Rect::new(p.x, p.y, 0., 0.), Key::ArrowDown, ctx);
            if self.is_open() {
                return EventResponse {
                    request_focus: true,
                    ..EventResponse::HANDLED_REPAINT
                };
            }
        }
        if ctx.is_focused(self.id()) && self.popup.shortcut(e) {
            return EventResponse::HANDLED_REPAINT;
        }
        self.child.handle_event(e, ctx)
    }
}

struct Heading {
    id: WidgetId,
    name: String,
    rect: Rect,
    popup: Popup,
}
/// A horizontal menu bar with roving focus and anchored command lists.
pub struct MenuBar {
    id: WidgetId,
    menus: Vec<Heading>,
    current: usize,
    hovered: Option<usize>,
    action: Option<String>,
    layers: Layers,
}
impl MenuBar {
    /// Creates a bar from (title, commands) pairs.
    pub fn new(menus: impl IntoIterator<Item = (impl Into<String>, Vec<MenuItem>)>) -> Self {
        let layers: Layers = Rc::default();
        Self {
            id: WidgetId::next(),
            menus: menus
                .into_iter()
                .map(|(name, items)| Heading {
                    id: WidgetId::next(),
                    name: name.into(),
                    rect: Rect::ZERO,
                    popup: Popup::new(items, layers.clone()),
                })
                .collect(),
            current: 0,
            hovered: None,
            action: None,
            layers,
        }
    }
    /// Uses the host's shared overlay stack.
    #[must_use]
    pub fn with_layers(mut self, layers: Layers) -> Self {
        self.layers = layers.clone();
        self.menus = self
            .menus
            .into_iter()
            .map(|mut heading| {
                heading.popup.menu = heading.popup.menu.with_layers(layers.clone());
                heading.popup.layers = layers.clone();
                heading
            })
            .collect();
        self
    }
    /// Limits dropdowns to the window rectangle.
    pub fn set_viewport(&mut self, v: Rect) {
        for h in &mut self.menus {
            h.popup.viewport = Some(v);
        }
    }
    /// Whether any menu is open.
    #[must_use]
    pub fn is_open(&self) -> bool {
        self.menus
            .get(self.current)
            .is_some_and(|h| h.popup.menu.is_open())
    }
    /// Takes the last activated command once.
    pub fn take_action(&mut self) -> Option<String> {
        self.action.take()
    }
    /// Dismisses the current menu.
    pub fn close(&mut self) {
        if let Some(h) = self.menus.get_mut(self.current) {
            h.popup.close();
        }
    }
    fn select(&mut self, i: usize, open: bool, key: Key, ctx: &UiContext<'_>) {
        self.close();
        self.current = i;
        let h = &mut self.menus[i];
        if open {
            h.popup.open(h.rect, key, ctx);
        }
    }
    fn width(h: &Heading, ctx: &UiContext<'_>) -> f32 {
        let w = font::measure_text(&h.name, copy_size(ctx), FontWeight::Medium).width;
        (w + ctx.theme.spacing.s6).max(ctx.control_height())
    }
}
impl Widget for MenuBar {
    fn id(&self) -> WidgetId {
        self.id
    }
    fn measure(&self, c: Constraints, ctx: &UiContext<'_>) -> Size {
        let w = self.menus.iter().map(|m| Self::width(m, ctx)).sum::<f32>()
            + super::option_gap(ctx) * self.menus.len().saturating_sub(1) as f32;
        c.constrain(Size::new(w, ctx.control_height()))
    }
    fn layout(&mut self, bounds: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        let mut root = LayoutNode::new(self.id, "Menu bar", WidgetRole::Container, bounds)
            .with_semantics(Semantics::new(AccessRole::MenuBar).named("Menu bar"));
        let gap = super::option_gap(ctx);
        let mut x = bounds.x;
        let count = self.menus.len();
        for (i, h) in self.menus.iter_mut().enumerate() {
            let left = (count - i - 1) as f32;
            let w = Self::width(h, ctx)
                .min((bounds.right() - x - left * (gap + ctx.control_height())).max(0.));
            h.rect = Rect::new(x, bounds.y, w, bounds.height.min(ctx.control_height()));
            root.children.push(
                LayoutNode::new(h.id, &h.name, WidgetRole::Control, h.rect)
                    .with_semantics(
                        Semantics::new(AccessRole::MenuItem)
                            .named(&h.name)
                            .expanded(h.popup.menu.is_open()),
                    )
                    .with_contrast(ctx.theme.palette.text, ctx.theme.palette.surface, false),
            );
            x += w + gap;
            if h.popup.menu.is_open() {
                h.popup.anchor = h.rect;
                h.popup.layout(ctx);
                if let Some(node) = &h.popup.overlay {
                    root.children.push(node.clone());
                }
            }
        }
        root
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        let p = &t.palette;
        let corners = CornerRadii::all(t.radii.md);
        for (i, h) in self.menus.iter().enumerate() {
            if h.popup.menu.is_open() {
                c.fill_rounded_rect(h.rect, corners, p.press);
            } else if self.hovered == Some(i) {
                c.fill_rounded_rect(h.rect, corners, p.hover);
            }
            label(c, h.rect, &h.name, copy_size(ctx), p.text, true);
            if i == self.current && ctx.is_focus_visible(self.id) && !self.is_open() {
                c.draw_focus_ring(h.rect, corners, t.focus_width, t.focus_offset, p.focus);
            }
        }
        if let Some(h) = self.menus.get(self.current) {
            h.popup.paint(c, ctx);
        }
    }
    fn handle_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        let n = self.menus.len();
        if n == 0 {
            return EventResponse::IGNORED;
        }
        let open = self.is_open();
        if open && !self.menus[self.current].popup.top() {
            return EventResponse::IGNORED;
        }
        if !open && self.layers.borrow().top_interactive().is_some() {
            return EventResponse::IGNORED;
        }
        let hit = |p: Point| self.menus.iter().position(|h| h.rect.contains_half_open(p));
        match e {
            Event::PointerDown {
                pos,
                button: MouseButton::Left,
                ..
            } => {
                if let Some(i) = hit(*pos) {
                    self.select(i, !open || self.current != i, Key::ArrowDown, ctx);
                    return EventResponse {
                        request_focus: true,
                        ..EventResponse::HANDLED_REPAINT
                    };
                }
            }
            Event::PointerMove(pos) => {
                let old = self.hovered;
                self.hovered = hit(*pos);
                if open {
                    if let Some(i) = self.hovered.filter(|&i| i != self.current) {
                        self.select(i, true, Key::ArrowDown, ctx);
                        return EventResponse::HANDLED_REPAINT;
                    }
                } else {
                    return EventResponse {
                        needs_repaint: old != self.hovered,
                        ..EventResponse::IGNORED
                    };
                }
            }
            Event::KeyDown { key, .. } if open || ctx.is_focused(self.id) => match key {
                Key::ArrowLeft | Key::ArrowRight => {
                    let i = if *key == Key::ArrowLeft {
                        (self.current + n - 1) % n
                    } else {
                        (self.current + 1) % n
                    };
                    self.select(i, open, Key::ArrowDown, ctx);
                    return EventResponse::HANDLED_REPAINT;
                }
                Key::Enter | Key::Character(' ') | Key::ArrowUp | Key::ArrowDown if !open => {
                    self.select(
                        self.current,
                        true,
                        if *key == Key::ArrowUp {
                            Key::ArrowUp
                        } else {
                            Key::ArrowDown
                        },
                        ctx,
                    );
                    return EventResponse::HANDLED_REPAINT;
                }
                Key::Home | Key::End if !open => {
                    self.current = if *key == Key::Home { 0 } else { n - 1 };
                    return EventResponse::HANDLED_REPAINT;
                }
                _ => {}
            },
            Event::FocusLost => self.hovered = None,
            _ => {}
        }
        if open {
            let popup = &mut self.menus[self.current].popup;
            let r = popup.event(e, ctx);
            if let Some(action) = popup.action.take() {
                self.action = Some(action);
            }
            return r;
        }
        for h in &mut self.menus {
            if h.popup.shortcut(e) {
                self.action = h.popup.action.take();
                return EventResponse::HANDLED_REPAINT;
            }
        }
        EventResponse::IGNORED
    }
}
