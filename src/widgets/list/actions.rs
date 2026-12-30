//! Accessories belong to keys. Pointer and keyboard targets exist only for visible rows.
use super::*;
use crate::{Avatar, AvatarPair, IconName, LayerStack, MenuButton, MenuItem};
use std::{cell::RefCell, collections::HashMap, rc::Rc};

/// An independently enabled command beside a list row.
#[derive(Clone, Debug)]
pub struct ListAction {
    key: String,
    label: String,
    icon: IconName,
    disabled: bool,
}
impl ListAction {
    /// The label names the icon for readers and appears in the overflow menu.
    pub fn new(key: impl Into<String>, label: impl Into<String>, icon: IconName) -> Self {
        Self {
            key: key.into(),
            label: label.into(),
            icon,
            disabled: false,
        }
    }
    /// Leaves this action visible but unavailable.
    #[must_use]
    pub fn with_disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }
}
#[derive(Debug)]
pub(in crate::widgets) enum Leading {
    Icon(IconName),
    Avatar(Box<Avatar>),
    Pair(Box<AvatarPair>),
}
impl Clone for Leading {
    fn clone(&self) -> Self {
        match self {
            Self::Icon(icon) => Self::Icon(*icon),
            Self::Pair(pair) => Self::Pair(Box::new(pair.duplicate())),
            Self::Avatar(face) => Self::Avatar(Box::new(face.duplicate())),
        }
    }
}
#[derive(Debug, Default)]
pub(super) struct Accessory {
    pub leading: Option<Leading>,
    pub unread: bool,
    actions: Vec<ListAction>,
    action_ids: Option<WidgetId>,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Target(usize, Option<usize>);
#[derive(Debug, Default)]
pub(super) struct Accessories {
    pub mark_column: bool,
    pub avatars: usize,
    pub pairs: usize,
    pub items: HashMap<String, Accessory>,
    focus: Option<Target>,
    hover: Option<Target>,
    down: Option<Target>,
}

/// A list with independently operable row buttons and a window-local overflow menu.
/// Build it with [`List::with_actions`]. All selection methods remain available.
pub struct ActionList {
    list: List,
    choice: Option<(String, String)>,
    layers: Option<Rc<RefCell<LayerStack>>>,
    menu: Option<(usize, WidgetId, MenuButton)>,
}
impl std::ops::Deref for ActionList {
    type Target = List;
    fn deref(&self) -> &List {
        &self.list
    }
}
impl std::ops::DerefMut for ActionList {
    fn deref_mut(&mut self) -> &mut List {
        &mut self.list
    }
}
impl Widget for ActionList {
    fn id(&self) -> WidgetId {
        self.list.id()
    }
    fn measure(&self, c: Constraints, ctx: &UiContext<'_>) -> Size {
        self.list.measure(c, ctx)
    }
    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        let mut node = self.list.layout(r, ctx);
        self.layout_buttons(&mut node, ctx);
        node
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        self.list.paint(c, ctx);
        self.paint_buttons(c, ctx);
    }
    fn handle_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        if self
            .menu
            .as_ref()
            .is_some_and(|(_, generation, _)| *generation != self.list.row_ids)
        {
            self.menu = None;
        }
        self.actions_event(e, ctx)
            .unwrap_or_else(|| self.list.handle_event(e, ctx))
    }
}
impl Accessories {
    pub fn reset(&mut self) {
        self.focus = None;
        self.hover = None;
        self.down = None;
    }
    pub fn refresh(&mut self, previous: &[ListRowItem], items: &[ListRowItem]) {
        // A press belongs to the old geometry. Keyboard focus follows the row's key.
        self.hover = None;
        self.down = None;
        self.focus = self.focus.and_then(|Target(i, command)| {
            let id = &previous.get(i)?.id;
            let row = items.iter().position(|r| !r.disabled && r.id == *id)?;
            Some(Target(row, command))
        });
        if !self.items.is_empty() {
            let mut old = std::mem::take(&mut self.items);
            self.avatars = 0;
            self.pairs = 0;
            for row in items {
                if let Some(info) = old.remove(&row.id) {
                    self.avatars += usize::from(matches!(info.leading, Some(Leading::Avatar(_))));
                    self.pairs += usize::from(matches!(info.leading, Some(Leading::Pair(_))));
                    self.items.insert(row.id.clone(), info);
                }
            }
        }
    }
    pub fn focused(&self) -> bool {
        self.focus.is_some()
    }
}
impl List {
    /// Enables independent row commands and the overflow menu. Configure the list first.
    #[must_use]
    pub fn with_actions(self) -> ActionList {
        ActionList {
            list: self,
            choice: None,
            layers: None,
            menu: None,
        }
    }
    /// Reserves two lines below the title for an excerpt. Status and time end the title's line, as
    /// in a list of mails.
    #[must_use]
    pub fn with_excerpts(mut self, enabled: bool) -> Self {
        self.excerpts = enabled;
        self
    }
    /// Sets the leading mark independently of selection.
    pub fn set_unread(&mut self, id: &str, unread: bool) {
        self.accessories.mark_column |= unread;
        self.accessories.items.entry(id.into()).or_default().unread = unread;
    }
    pub(super) fn set_leading(&mut self, id: &str, leading: Leading) {
        let a = self.accessories.items.entry(id.into()).or_default();
        self.accessories.avatars -= usize::from(matches!(a.leading, Some(Leading::Avatar(_))));
        self.accessories.avatars += usize::from(matches!(leading, Leading::Avatar(_)));
        self.accessories.pairs -= usize::from(matches!(a.leading, Some(Leading::Pair(_))));
        self.accessories.pairs += usize::from(matches!(leading, Leading::Pair(_)));
        a.leading = Some(leading);
    }
    /// Shows an icon before the title, replacing any avatar for this key.
    pub fn set_row_icon(&mut self, id: &str, icon: IconName) {
        self.set_leading(id, Leading::Icon(icon));
    }
    /// Shows a photo or initials with optional presence in the leading icon column.
    /// The list sizes the avatar to 32 logical pixels, or 40 on compact layouts.
    /// A later icon replaces it.
    pub fn set_row_avatar(&mut self, id: &str, avatar: Avatar) {
        self.set_leading(id, Leading::Avatar(Box::new(avatar)));
    }
    /// Shows two members as one image before the row title. Replaces a previous
    /// icon or face. Rows with leading images share the wider column.
    pub fn set_row_avatar_pair(&mut self, id: &str, pair: AvatarPair) {
        self.set_leading(id, Leading::Pair(Box::new(pair)));
    }
    fn commands(&self, i: usize) -> &[ListAction] {
        self.accessory(i).map_or(&[], |a| &a.actions)
    }
    pub(super) fn accessory(&self, i: usize) -> Option<&Accessory> {
        self.accessories.items.get(&self.items[i].id)
    }
    fn buttons(
        &self,
        i: usize,
        ctx: &UiContext<'_>,
    ) -> (Rect, impl Iterator<Item = (Target, Rect)> + use<>) {
        let s = ctx.theme.spacing;
        let row = self.rows.row(i);
        let side = ctx.control_height().min(row.height);
        let gap = if ctx.compact { s.touch_gap } else { s.s2 };
        let n = self.commands(i).len();
        let pad = if n == 0 {
            0.
        } else {
            ctx.theme.focus_width + ctx.theme.focus_offset
        };
        let overflow = n > 1 && row.width - pad - (side + gap) * (n as f32) < s.s8 * 8.;
        let count = if overflow { 1 } else { n };
        let mut body = row;
        body.width = (body.width - pad - (side + gap) * count as f32).max(0.);
        (
            body,
            (0..count).map(move |j| {
                let r = Rect::new(
                    body.right() + gap + j as f32 * (side + gap),
                    row.center().y - side * 0.5,
                    side,
                    side,
                );
                (Target(i, (!overflow).then_some(j)), r)
            }),
        )
    }
    pub(super) fn reveal_command(&mut self, ctx: &UiContext<'_>) {
        if let Some(target) = self.accessories.focus {
            // A narrower row may now show only the overflow button.
            let first = self.buttons(target.0, ctx).1.next().map(|(t, _)| t);
            if target.1.is_none() || first.is_some_and(|t| t.1.is_none()) {
                self.accessories.focus = first.filter(|t| t.1.is_none());
            }
            if self.accessories.focused() && ctx.is_focus_visible(self.id) {
                self.rows.reveal(target.0);
            }
        }
    }
    pub(super) fn body(&self, i: usize, ctx: &UiContext<'_>) -> Rect {
        self.buttons(i, ctx).0
    }
    fn command(&self, t: Target) -> Option<&ListAction> {
        self.commands(t.0).get(t.1?)
    }
    fn enabled(&self, t: Target) -> bool {
        !self.items[t.0].disabled && self.command(t).is_none_or(|a| !a.disabled)
    }
}
impl ActionList {
    /// Connects row menus to the window's shared layer stack.
    #[must_use]
    pub fn with_layers(mut self, layers: Rc<RefCell<LayerStack>>) -> Self {
        self.layers = Some(layers);
        self
    }
    /// Replaces a row's buttons. Pass an empty iterator to remove them.
    pub fn set_row_actions(&mut self, id: &str, actions: impl IntoIterator<Item = ListAction>) {
        let owns = |i: usize| self.list.items.get(i).is_some_and(|row| row.id == id);
        if self.menu.as_ref().is_some_and(|(i, ..)| owns(*i)) {
            self.menu = None;
        }
        let a = &mut self.list.accessories;
        for target in [&mut a.hover, &mut a.down] {
            if target.is_some_and(|t| owns(t.0)) {
                *target = None;
            }
        }
        let info = a.items.entry(id.into()).or_default();
        let actions: Vec<_> = actions.into_iter().collect();
        if let Some(Target(i, command)) = a.focus.filter(|t| owns(t.0)) {
            a.focus = match command {
                Some(j) => {
                    let key = &info.actions[j].key;
                    actions
                        .iter()
                        .position(|c| !c.disabled && c.key == *key)
                        .map(|k| Target(i, Some(k)))
                }
                None => (actions.len() > 1).then_some(Target(i, None)),
            };
        }
        info.actions = actions;
        info.action_ids = Some(WidgetId::next());
    }
    /// Consumes the last (row key, action key) pair. The row selection is unchanged.
    pub fn take_row_action(&mut self) -> Option<(String, String)> {
        self.choice.take()
    }
    /// [`List::ids_at`], and nothing on the buttons of a row or its open menu.
    #[must_use]
    pub fn ids_at(&self, pos: Point) -> Vec<String> {
        if self.menu.is_some() || self.accessories.hover.is_some() {
            return vec![];
        }
        self.list.ids_at(pos)
    }
    fn layout_buttons(&mut self, root: &mut LayoutNode, ctx: &UiContext<'_>) {
        let mut anchored = false;
        for i in self.rows.visible() {
            let Some(ids) = self.accessory(i).and_then(|a| a.action_ids) else {
                continue;
            };
            for (target, r) in self.buttons(i, ctx).1 {
                let enabled = self.enabled(target);
                let name = self
                    .command(target)
                    .map_or("More actions", |a| a.label.as_str())
                    .to_owned();
                let mut semantics = Semantics::new(AccessRole::Button)
                    .named(&name)
                    .described(&self.items[i].title)
                    .disabled(!enabled);
                if target.1.is_none() {
                    let menu = self.menu.as_mut().filter(|(owner, generation, _)| {
                        *owner == i && *generation == self.list.row_ids
                    });
                    semantics = semantics.expanded(menu.is_some());
                    if let Some((_, _, menu)) = menu {
                        anchored = true;
                        root.children.extend(menu.layout(r, ctx).children);
                    }
                }
                root.children.push(
                    LayoutNode::new(
                        ids.derived(target.1.map_or(u32::MAX, |j| j as u32)),
                        &name,
                        WidgetRole::Control,
                        r,
                    )
                    .with_semantics(semantics)
                    .with_interactive(enabled),
                );
            }
        }
        if !anchored {
            self.menu = None;
        }
    }
    fn paint_buttons(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        if self.accessories.items.is_empty() {
            return;
        }
        let t = ctx.theme;
        let p = &t.palette;
        let a = &self.accessories;
        c.push_clip(self.rows.bounds);
        for i in self.rows.visible() {
            for (target, r) in self.buttons(i, ctx).1 {
                let radius = CornerRadii::all(t.radii.control());
                let mut color = p.muted;
                if self.enabled(target) {
                    if a.hover == Some(target) {
                        c.fill_rounded_rect(
                            r,
                            radius,
                            if a.down == Some(target) {
                                p.press
                            } else {
                                p.hover
                            },
                        );
                    }
                    if a.focus == Some(target) && ctx.is_focus_visible(self.id) {
                        focus(c, r, radius, t)
                    }
                    color = p.text;
                }
                let icon = self
                    .command(target)
                    .map_or(IconName::MoreHorizontal, |a| a.icon);
                let side = t.spacing.s5;
                super::super::draw_icon(
                    c,
                    r.inset(Insets::all((r.width - side) * 0.5)),
                    icon,
                    t.input_border_width(),
                    color,
                );
            }
        }
        c.pop_clip();
        if let Some((_, _, menu)) = &self.menu {
            menu.paint(
                c,
                &super::super::card::child_ctx(ctx, self.list.id, menu.id()),
            );
        }
    }
    fn activate_button(&mut self, target: Target, ctx: &UiContext<'_>) {
        let i = target.0;
        let Some((_, r)) = self.buttons(i, ctx).1.find(|(t, _)| *t == target) else {
            return;
        };
        if !self.enabled(target) {
            return;
        }
        if let Some(cmd) = self.command(target) {
            self.choice = Some((self.items[i].id.clone(), cmd.key.clone()));
        } else {
            let mut menu = MenuButton::new(
                "…",
                self.commands(i).iter().map(|a| MenuItem::Action {
                    id: a.key.clone(),
                    label: a.label.clone(),
                    shortcut_hint: None,
                    danger: false,
                    disabled: a.disabled,
                }),
            );
            if let Some(stack) = &self.layers {
                menu = menu.with_layers(stack.clone())
            }
            menu.layout(r, ctx);
            menu.handle_event(
                &Event::KeyDown {
                    key: Key::ArrowDown,
                    modifiers: Default::default(),
                    keypad: false,
                },
                &UiContext {
                    focused: Some(menu.id()),
                    ..*ctx
                },
            );
            if menu.is_open() {
                self.menu = Some((i, self.list.row_ids, menu));
            }
        }
    }
    fn actions_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> Option<EventResponse> {
        if self.accessories.items.is_empty() {
            return None;
        }
        if let Some((i, _, menu)) = &mut self.menu {
            let response = menu.handle_event(
                e,
                &super::super::card::child_ctx(ctx, self.list.id, menu.id()),
            );
            if let Some(key) = menu.take_activated() {
                self.choice = Some((self.list.items[*i].id.clone(), key));
            }
            if !menu.is_open() {
                self.menu = None;
            }
            if !matches!(e, Event::FocusLost | Event::KeyDown { key: Key::Tab, .. }) {
                return Some(response);
            }
        }
        if let Event::KeyDown { key, modifiers, .. } = e {
            if !ctx.is_focused(self.id) {
                return None;
            }
            let current = self.accessories.focus;
            match key {
                Key::Tab => {
                    let i = current.map(|t| t.0).or_else(|| self.cursor())?;
                    let order: Vec<_> = self
                        .buttons(i, ctx)
                        .1
                        .map(|(t, _)| t)
                        .filter(|&t| self.enabled(t))
                        .collect();
                    let index = current.and_then(|t| order.iter().position(|&v| v == t));
                    if modifiers.shift {
                        self.accessories.focus = index?.checked_sub(1).map(|j| order[j]);
                        if self.accessories.focus.is_none() {
                            self.list.rows.reveal(self.list.cursor()?);
                        }
                    } else {
                        self.accessories.focus = order.get(index.map_or(0, |j| j + 1)).copied();
                        self.accessories.focus?;
                        self.rows.reveal(i);
                    }
                    return Some(EventResponse::HANDLED_REPAINT);
                }
                Key::Enter | Key::Character(' ') if current.is_some() => {
                    self.activate_button(current?, ctx);
                    return Some(EventResponse {
                        request_tick: self.menu.is_some(),
                        ..EventResponse::HANDLED_REPAINT
                    });
                }
                Key::ArrowUp
                | Key::ArrowDown
                | Key::PageUp
                | Key::PageDown
                | Key::Home
                | Key::End => self.accessories.focus = None,
                _ => {}
            }
        }
        if matches!(e, Event::FocusLost | Event::Scroll { .. }) {
            self.accessories.reset();
            return None;
        }
        let p = e.pointer_position()?;
        let i = self.rows.hit(p, &|_| true);
        let hit = i.and_then(|i| {
            self.buttons(i, ctx)
                .1
                .find(|(t, r)| self.enabled(*t) && r.contains_half_open(p))
                .map(|(t, _)| t)
        });
        let hover_changed = self.accessories.hover != hit;
        self.accessories.hover = hit;
        let over_end = i.is_some_and(|i| !self.body(i, ctx).contains_half_open(p));
        match e {
            Event::PointerDown {
                button: MouseButton::Left,
                ..
            } => {
                self.accessories.focus = hit;
                self.accessories.down = hit;
                if over_end {
                    self.rows.forget();
                    return Some(EventResponse {
                        request_focus: hit.is_some(),
                        handled: hit.is_some(),
                        needs_repaint: true,
                        ..EventResponse::IGNORED
                    });
                }
            }
            Event::PointerUp {
                button: MouseButton::Left,
                ..
            } => {
                if let Some(pressed) = self.accessories.down.take() {
                    if hit == Some(pressed) {
                        self.activate_button(pressed, ctx);
                    }
                    return Some(EventResponse {
                        request_tick: self.menu.is_some(),
                        ..EventResponse::HANDLED_REPAINT
                    });
                }
                if over_end {
                    self.rows.forget();
                    return Some(EventResponse::HANDLED_REPAINT);
                }
            }
            Event::PointerMove(_) if over_end || hover_changed => {
                self.rows.hovered = i.filter(|&i| !over_end && !self.items[i].disabled);
                return Some(EventResponse {
                    needs_repaint: true,
                    ..EventResponse::IGNORED
                });
            }
            _ => {}
        }
        None
    }
}
