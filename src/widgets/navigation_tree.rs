//! Virtualized navigation with independent disclosure, activation and destination keys.
use super::{
    ContextMenu, IconName, MenuItem, Space,
    agent::kit::{RowList, chevron, row_focus},
    card::child_ctx,
    copy_size,
    drag_targets::DragTarget,
    draw_icon, line_label, option_gap,
    type_ahead::TypeAhead,
};
use crate::{
    AccessAction, AccessActionKind, AccessRole, Canvas, ClipPolicy, Constraints, CornerRadii,
    Event, EventResponse, FontWeight, Insets, Key, LayoutNode, MouseButton, Point, Rect, Semantics,
    Size, UiContext, Widget, WidgetId, WidgetRole, font, untrusted::display_text,
};
use std::collections::{HashMap, VecDeque};

/// One entry in a navigation tree. Supply rows in preorder, including folded descendants.
pub struct NavigationNode {
    key: String,
    destination: Option<String>,
    name: String,
    depth: usize,
    expanded: Option<bool>,
    disabled: bool,
    icon: IconName,
    unread: Option<usize>,
    menu: Vec<MenuItem>,
    id: WidgetId,
}
impl NavigationNode {
    /// An enabled top-level destination. The key is opaque and unique across the tree.
    pub fn new(key: impl Into<String>, name: impl AsRef<str>) -> Self {
        let name = name.as_ref().trim();
        Self {
            key: key.into(),
            destination: None,
            name: if name.is_empty() {
                "Untitled".into()
            } else {
                display_text(name).into_owned()
            },
            depth: 0,
            expanded: None,
            disabled: false,
            icon: IconName::Folder,
            unread: None,
            menu: Vec::new(),
            id: WidgetId::next(),
        }
    }
    /// Points an alias at a destination shared with other entries.
    #[must_use]
    pub fn with_destination(mut self, key: impl Into<String>) -> Self {
        self.destination = Some(key.into());
        self
    }
    /// Sets the zero-based nesting level.
    #[must_use]
    pub fn at_depth(mut self, depth: usize) -> Self {
        self.depth = depth;
        self
    }
    /// Adds a disclosure, even if children are still loading.
    #[must_use]
    pub fn branch(mut self, expanded: bool) -> Self {
        self.expanded = Some(expanded);
        self
    }
    /// Chooses a symbol for the destination.
    #[must_use]
    pub fn with_icon(mut self, icon: IconName) -> Self {
        self.icon = icon;
        self
    }
    /// Shows a count at the trailing edge. Zero shows none.
    #[must_use]
    pub fn with_unread(mut self, count: usize) -> Self {
        self.unread = (count > 0).then_some(count);
        self
    }
    /// Commands for this entry. The tree shows them itself, after a secondary click, a long press,
    /// Shift+F10 or the button at the end of the row, and reports [`NavigationEvent::Command`].
    #[must_use]
    pub fn with_menu(mut self, items: impl IntoIterator<Item = MenuItem>) -> Self {
        self.menu = items.into_iter().collect();
        self
    }
    /// Skips an unavailable destination or a loading placeholder. A retry row stays enabled.
    #[must_use]
    pub fn disabled(mut self) -> Self {
        self.disabled = true;
        self
    }
}

/// An action for the host to handle.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NavigationEvent {
    /// Open the destination identified by a row.
    Open {
        /// Unique occurrence.
        key: String,
        /// May be shared by aliases.
        destination: String,
    },
    /// Expansion changed for a row.
    Toggle(String, bool),
    /// Show commands for an occurrence that has no [menu](NavigationNode::with_menu) of its own.
    Menu(String),
    /// A command was chosen in the menu of a row.
    Command {
        /// Unique occurrence.
        key: String,
        /// The id of the [`MenuItem`].
        action: String,
    },
}

struct Row {
    node: usize,
    parent: Option<usize>,
    place: usize,
    children: usize,
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum Part {
    Open,
    Toggle,
    Menu,
}

/// A single scrolling page of folders or categories, with one keyboard stop.
/// Use disabled children for loading and an enabled retry destination on failure.
pub struct NavigationTree {
    id: WidgetId,
    nodes: Vec<NavigationNode>,
    rows: Vec<Row>,
    roots: usize,
    cursor: Option<usize>,
    selected: Option<String>,
    list: RowList,
    height: f32,
    reveal: bool,
    hover: Option<usize>,
    press: Option<(usize, Part)>,
    search: TypeAhead,
    /// The entry whose menu is open.
    menu: Option<(String, ContextMenu<Space>)>,
    events: VecDeque<NavigationEvent>,
}

impl NavigationTree {
    /// Creates a tree. A parent precedes its children.
    pub fn new(nodes: impl IntoIterator<Item = NavigationNode>) -> Self {
        let mut tree = Self {
            id: WidgetId::next(),
            nodes: nodes.into_iter().collect(),
            rows: Vec::new(),
            roots: 0,
            cursor: None,
            selected: None,
            list: RowList::default(),
            height: 0.,
            reveal: true,
            hover: None,
            press: None,
            search: TypeAhead::default(),
            menu: None,
            events: VecDeque::new(),
        };
        tree.rebuild(None);
        tree
    }
    /// Replaces the model, retaining focus and stable accessibility ids by key.
    /// New branch flags specify the desired expansion.
    pub fn set_nodes(&mut self, nodes: impl IntoIterator<Item = NavigationNode>) {
        let focus = self.focused_key().map(str::to_owned);
        // A reader can scroll away from the keyboard cursor to browse other folders.
        // A background refresh should not act like a new keyboard selection.
        let visible = self.list.range(self.rows.len(), self.height);
        let cursor = self.cursor;
        let reveal = self.reveal;
        let old: HashMap<_, _> = self.nodes.drain(..).map(|n| (n.key, n.id)).collect();
        self.nodes.extend(nodes.into_iter().map(|mut n| {
            if let Some(&id) = old.get(&n.key) {
                n.id = id;
            }
            n
        }));
        if self
            .selected
            .as_ref()
            .is_some_and(|k| !self.nodes.iter().any(|n| &n.key == k && !n.disabled))
        {
            self.selected = None;
        }
        self.rebuild(focus.as_deref());
        // A refresh in the background leaves an open menu alone while its row is there.
        let there = |key: &str| self.rows.iter().any(|r| self.nodes[r.node].key == key);
        if self.menu.as_ref().is_some_and(|(key, _)| !there(key)) {
            self.menu = None;
        }
        self.reveal =
            reveal || (cursor != self.cursor && cursor.is_some_and(|i| visible.contains(&i)));
    }
    /// Selects a visible occurrence without emitting an open request.
    pub fn select(&mut self, key: &str) -> bool {
        let Some(i) = self
            .rows
            .iter()
            .position(|r| self.nodes[r.node].key == key && !self.nodes[r.node].disabled)
        else {
            return false;
        };
        self.cursor = Some(i);
        self.selected = Some(key.into());
        self.reveal = true;
        true
    }
    /// Key under the keyboard cursor.
    pub fn focused_key(&self) -> Option<&str> {
        self.cursor.map(|i| self.node(i).key.as_str())
    }
    /// Most recently opened or explicitly selected occurrence.
    pub fn selected_key(&self) -> Option<&str> {
        self.selected.as_deref()
    }
    /// The rows in view as places for a [`DragArea`](crate::widgets::DragArea), by their keys.
    /// A closed branch asks to be opened when a drag rests on it.
    #[must_use]
    pub fn drag_targets(&self) -> Vec<DragTarget<String>> {
        let rows = self.list.range(self.rows.len(), self.height);
        rows.filter_map(|i| {
            let n = self.node(i);
            let bounds = self.list.row(i, self.height);
            let place = DragTarget::new(
                n.key.clone(),
                &n.name,
                bounds.intersection(&self.list.bounds)?,
            );
            Some(match n.expanded {
                _ if n.disabled => place.disabled(),
                Some(false) => place.folder(),
                _ => place,
            })
        })
        .collect()
    }
    /// Removes the next action from the queue.
    pub fn take_event(&mut self) -> Option<NavigationEvent> {
        self.events.pop_front()
    }

    fn node(&self, i: usize) -> &NavigationNode {
        &self.nodes[self.rows[i].node]
    }
    fn rebuild(&mut self, focus: Option<&str>) {
        self.rows.clear();
        self.roots = 0;
        self.cursor = None;
        let mut stack = Vec::<usize>::new();
        for (index, n) in self.nodes.iter().enumerate() {
            while stack
                .last()
                .is_some_and(|&i| self.nodes[self.rows[i].node].depth >= n.depth)
            {
                stack.pop();
            }
            let parent = stack.last().copied();
            if let Some(p) = parent {
                let ancestor = &self.nodes[self.rows[p].node];
                if ancestor.expanded == Some(false) {
                    if focus == Some(&n.key) && !ancestor.disabled {
                        self.cursor = Some(p);
                    }
                    continue;
                }
            }
            let count = match parent {
                Some(p) => &mut self.rows[p].children,
                None => &mut self.roots,
            };
            *count += 1;
            let place = *count;
            let i = self.rows.len();
            self.rows.push(Row {
                node: index,
                parent,
                place,
                children: 0,
            });
            if focus == Some(&n.key) && !n.disabled {
                self.cursor = Some(i);
            }
            if n.expanded.is_some() {
                stack.push(i);
            }
        }
        if self.cursor.is_none() {
            self.cursor = (0..self.rows.len()).find(|&i| !self.node(i).disabled);
        }
        self.reveal = true;
        self.hover = None;
        self.press = None;
        self.search.clear();
    }
    /// Whether the button for the menu stands at the end of a row.
    fn has_button(&self, i: usize, ctx: &UiContext<'_>) -> bool {
        let n = self.node(i);
        let open = |(key, _): &(String, _)| *key == n.key;
        !n.menu.is_empty()
            && !n.disabled
            && (self.hover == Some(i)
                || self.menu.as_ref().is_some_and(open)
                || ctx.compact && self.selected.as_ref() == Some(&n.key)
                || self.cursor == Some(i) && ctx.is_focus_visible(self.id))
    }
    fn button(&self, i: usize) -> Rect {
        let r = self.list.row(i, self.height);
        Rect::new(r.right() - self.height, r.y, self.height, self.height)
    }
    /// Shows the menu of a row beside `at`, or leaves it to the host.
    fn show_menu(&mut self, i: usize, at: Rect, ctx: &UiContext<'_>) {
        self.cursor = Some(i);
        self.press = None;
        self.search.clear();
        let n = self.node(i);
        let key = n.key.clone();
        if n.menu.is_empty() {
            self.events.push_back(NavigationEvent::Menu(key));
            return;
        }
        let mut menu = ContextMenu::new(Space::fixed(0., 0.), n.menu.iter().cloned());
        menu.open_beside(at, &child_ctx(ctx, self.id, menu.id()));
        self.menu = menu.is_open().then_some((key, menu));
    }
    /// Events belong to an open menu, except for those that everything has to hear.
    fn menu_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> Option<EventResponse> {
        let (key, menu) = self.menu.as_mut()?;
        let response = menu.handle_event(e, &child_ctx(ctx, self.id, menu.id()));
        if let Some(action) = menu.take_action() {
            let key = key.clone();
            self.events
                .push_back(NavigationEvent::Command { key, action });
        }
        if !menu.is_open() {
            self.menu = None;
        }
        (!matches!(e, Event::FocusLost)).then_some(response)
    }
    fn activate(&mut self, i: usize, part: Part) {
        self.cursor = Some(i);
        self.reveal = true;
        let n = self.node(i);
        let key = n.key.clone();
        let event = match part {
            // It opens beside the row, for which `show_menu` knows the place.
            Part::Menu => return,
            Part::Toggle => {
                let Some(expanded) = n.expanded else { return };
                self.nodes[self.rows[i].node].expanded = Some(!expanded);
                self.rebuild(Some(&key));
                NavigationEvent::Toggle(key, !expanded)
            }
            Part::Open => {
                let destination = n.destination.clone().unwrap_or_else(|| key.clone());
                self.selected = Some(key.clone());
                NavigationEvent::Open { key, destination }
            }
        };
        self.events.push_back(event);
    }
    fn target(&self, i: usize, ctx: &UiContext<'_>) -> Rect {
        let r = self.list.row(i, self.height);
        let s = ctx.theme.spacing;
        let indent = (self.node(i).depth as f32 * s.s4)
            .min((r.width - self.height * 2. - s.s8 * 3.).max(0.));
        Rect::new(r.x + indent, r.y, self.height, self.height)
    }
    fn hit(&self, pos: Point, ctx: &UiContext<'_>) -> Option<(usize, Part)> {
        let i = self.list.hit(pos, self.rows.len(), self.height)?;
        let n = self.node(i);
        if n.disabled {
            return None;
        }
        if self.has_button(i, ctx) && self.button(i).contains_half_open(pos) {
            return Some((i, Part::Menu));
        }
        let toggle = self.target(i, ctx);
        if n.expanded.is_some() {
            if toggle.contains_half_open(pos) {
                return Some((i, Part::Toggle));
            }
            if pos.x < toggle.right() + self.list.gap {
                return None;
            }
        }
        Some((i, Part::Open))
    }
    fn keyboard(&mut self, e: &Event, key: Key) -> EventResponse {
        let Some(i) = self.cursor else {
            return EventResponse::IGNORED;
        };
        let count = self.rows.len();
        if let Some(ch) = self.search.letter(e) {
            let nodes = &self.nodes;
            let rows = &self.rows;
            if let Some(next) = self.search.find(ch, i, count, |j| {
                let n = &nodes[rows[j].node];
                if n.disabled { "" } else { &n.name }
            }) {
                self.cursor = Some(next);
            }
        } else {
            self.search.clear();
            let enabled = |&j: &usize| !self.node(j).disabled;
            let next = match key {
                Key::Home => (0..count).find(enabled),
                Key::End => (0..count).rev().find(enabled),
                Key::ArrowDown => (i + 1..count).find(enabled),
                Key::ArrowUp => (0..i).rev().find(enabled),
                Key::ArrowRight if self.node(i).expanded == Some(true) => (i + 1..count)
                    .take_while(|&j| self.node(j).depth > self.node(i).depth)
                    .find(enabled),
                Key::ArrowLeft if self.node(i).expanded != Some(true) => {
                    self.rows[i].parent.filter(enabled)
                }
                Key::ArrowLeft | Key::ArrowRight => {
                    self.activate(i, Part::Toggle);
                    None
                }
                Key::Enter | Key::Character(' ') => {
                    self.activate(i, Part::Open);
                    None
                }
                _ => return EventResponse::IGNORED,
            };
            if next.is_some() {
                self.cursor = next;
            }
        }
        self.reveal = true;

        EventResponse {
            request_tick: self.search.is_active(),
            ..EventResponse::HANDLED_REPAINT
        }
    }
}

impl Widget for NavigationTree {
    fn id(&self) -> WidgetId {
        self.id
    }
    fn wants_tick(&self) -> bool {
        self.search.is_active()
    }
    fn measure(&self, l: Constraints, ctx: &UiContext<'_>) -> Size {
        l.constrain(Size::new(
            ctx.theme.spacing.s8 * 9.,
            RowList::height(self.rows.len(), ctx.control_height(), option_gap(ctx)),
        ))
    }
    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        self.list.bounds = r;
        self.height = ctx.control_height();
        self.list.gap = option_gap(ctx);
        self.list.clamp(self.rows.len(), self.height);
        if self.reveal {
            if let Some(i) = self.cursor {
                self.list.reveal(i, self.rows.len(), self.height);
            }
            self.reveal = false;
        }
        let mut root = LayoutNode::new(self.id, "Folders", WidgetRole::Container, r)
            .with_interactive(self.cursor.is_some())
            .with_clip_policy(ClipPolicy::ScrollViewport)
            .with_semantics(Semantics::new(AccessRole::Tree).named("Folders"));
        for i in self.list.range(self.rows.len(), self.height) {
            let n = self.node(i);
            let row = &self.rows[i];
            let count = row.parent.map_or(self.roots, |p| self.rows[p].children);
            let name = n
                .unread
                .map_or_else(|| n.name.clone(), |num| format!("{}, {num} unread", n.name));
            let mut a = Semantics::new(AccessRole::TreeItem)
                .named(&name)
                .disabled(n.disabled)
                .with_level(n.depth.saturating_add(1))
                .with_place(row.place, count)
                .selected(self.selected.as_ref() == Some(&n.key));
            let mut actions = vec![
                AccessActionKind::Press,
                AccessActionKind::Focus,
                AccessActionKind::ShowMenu,
            ];
            if let Some(open) = n.expanded {
                a = a.expanded(open);
                actions.push(if open {
                    AccessActionKind::Collapse
                } else {
                    AccessActionKind::Expand
                });
            }
            if !n.disabled {
                a = a.with_actions(&actions);
            }
            root.children.push(
                LayoutNode::new(
                    n.id,
                    name,
                    WidgetRole::Control,
                    self.list.row(i, self.height),
                )
                .with_interactive(!n.disabled)
                .with_tab_index(-1)
                .with_semantics(a),
            );
        }
        if let Some((_, menu)) = &mut self.menu {
            let ctx = child_ctx(ctx, self.id, menu.id());
            root.children.extend(menu.layout(Rect::ZERO, &ctx).children);
        }
        root
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        let p = &t.palette;
        let s = t.spacing;
        c.push_clip(self.list.bounds);
        for i in self.list.range(self.rows.len(), self.height) {
            let n = self.node(i);
            let r = self.list.row(i, self.height);
            let selected = self.selected.as_ref() == Some(&n.key);
            let radius = CornerRadii::all(t.radii.sm);
            if self.press.is_some_and(|(j, _)| i == j) {
                c.fill_rounded_rect(r, radius, p.press);
            } else if selected {
                c.fill_rounded_rect(r, radius, p.selected);
            } else if self.hover == Some(i) {
                c.fill_rounded_rect(r, radius, p.hover);
            }
            let ink = if n.disabled { p.muted } else { p.text };
            let target = self.target(i, ctx);
            if let Some(open) = n.expanded {
                chevron(c, target.center(), open, ink, t);
            }
            let mut x = target.right() + self.list.gap;
            let mut end = r.right() - s.s3;
            let button = self.has_button(i, ctx);
            if button {
                let b = self.button(i);
                let icon = b.inset(Insets::all((b.width - s.s4) * 0.5));
                draw_icon(
                    c,
                    icon,
                    IconName::MoreHorizontal,
                    t.input_border_width(),
                    p.text,
                );
                end = b.x;
            }
            // Under a pointer the button takes the place of the count, so that nothing moves.
            if let Some(num) = n.unread.filter(|_| !button || ctx.compact) {
                let text = num.to_string();
                let size = t.type_scale.label;
                let w = font::measure_text(&text, size, FontWeight::SemiBold)
                    .width
                    .ceil()
                    .min(r.width / 3.);
                line_label(
                    c,
                    Rect::new(end - w, r.y, w, r.height),
                    &text,
                    size,
                    FontWeight::SemiBold,
                    ink,
                    false,
                );
                end -= w + s.s2;
            }
            if end - x > s.s8 * 2. {
                let icon = Rect::new(x, r.center().y - s.s2, s.s4, s.s4);
                draw_icon(
                    c,
                    icon,
                    if n.disabled && n.icon == IconName::Folder {
                        IconName::Minus
                    } else {
                        n.icon
                    },
                    t.input_border_width(),
                    p.muted,
                );
                x += s.s4 + s.s2;
            }
            if selected {
                c.fill_rounded_rect(
                    Rect::new(r.x + s.s1, r.y + s.s2, s.s0_5, r.height - s.s4),
                    CornerRadii::all(t.radii.pill),
                    p.accent_ink,
                );
            }
            let weight = if selected || n.unread.is_some_and(|v| v > 0) {
                FontWeight::SemiBold
            } else {
                FontWeight::Regular
            };
            line_label(
                c,
                Rect::new(x, r.y, (end - x).max(0.), r.height),
                &n.name,
                copy_size(ctx),
                weight,
                ink,
                false,
            );
            if self.cursor == Some(i) && ctx.is_focus_visible(self.id) {
                row_focus(c, r, radius, t);
            }
        }
        self.list.thumb(c, self.rows.len(), self.height, t);
        c.pop_clip();
        if let Some((_, menu)) = &self.menu {
            menu.paint(c, &child_ctx(ctx, self.id, menu.id()));
        }
    }
    fn handle_accessibility_action(
        &mut self,
        id: WidgetId,
        action: &AccessAction,
        ctx: &UiContext<'_>,
    ) -> EventResponse {
        let Some(i) = self
            .list
            .range(self.rows.len(), self.height)
            .find(|&i| self.node(i).id == id && !self.node(i).disabled)
        else {
            return crate::widget::keyboard_action(self, id, action, ctx);
        };
        match action {
            AccessAction::Focus => {
                self.cursor = Some(i);
                self.reveal = true;
            }
            AccessAction::Press => self.activate(i, Part::Open),
            AccessAction::ShowMenu => self.show_menu(i, self.list.row(i, self.height), ctx),
            AccessAction::Expand if self.node(i).expanded == Some(false) => {
                self.activate(i, Part::Toggle)
            }
            AccessAction::Collapse if self.node(i).expanded == Some(true) => {
                self.activate(i, Part::Toggle)
            }
            _ => return EventResponse::IGNORED,
        }
        EventResponse {
            request_focus: true,
            ..EventResponse::HANDLED_REPAINT
        }
    }
    fn handle_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        if let Some(response) = self.menu_event(e, ctx) {
            return response;
        }
        match *e {
            Event::Tick { dt_ms } => return self.search.tick(dt_ms),
            Event::FocusLost => {
                self.hover = None;
                self.press = None;
                self.search.clear();
                return EventResponse {
                    needs_repaint: true,
                    ..EventResponse::IGNORED
                };
            }
            Event::KeyDown { key, modifiers, .. } if ctx.is_focused(self.id) => {
                if key.opens_context_menu(modifiers) {
                    if let Some(i) = self.cursor {
                        self.show_menu(i, self.list.row(i, self.height), ctx);
                    }
                } else {
                    return self.keyboard(e, key);
                }
            }
            // The press goes first. The menu opens with the event that every system sends after it.
            Event::PointerDown {
                pos,
                button: MouseButton::Right,
                ..
            } => {
                let Some((i, _)) = self.hit(pos, ctx) else {
                    return EventResponse::IGNORED;
                };
                self.cursor = Some(i);
            }
            Event::ContextMenu { pos } => {
                let Some((i, _)) = self.hit(pos, ctx) else {
                    return EventResponse::IGNORED;
                };
                self.show_menu(i, Rect::new(pos.x, pos.y, 0., 0.), ctx);
                return EventResponse {
                    request_focus: true,
                    ..EventResponse::HANDLED_REPAINT
                };
            }
            Event::PointerMove(pos) => {
                let old = self.hover;
                self.hover = self.hit(pos, ctx).map(|(i, _)| i);
                return EventResponse {
                    needs_repaint: old != self.hover,
                    ..EventResponse::IGNORED
                };
            }
            Event::PointerDown {
                pos,
                button: MouseButton::Left,
                ..
            } => {
                self.press = self.hit(pos, ctx);
                if self.press.is_none() {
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
            } => {
                let Some(hit) = self.press.take() else {
                    return EventResponse::IGNORED;
                };
                if Some(hit) == self.hit(pos, ctx) {
                    match hit {
                        (i, Part::Menu) => self.show_menu(i, self.button(i), ctx),
                        (i, part) => self.activate(i, part),
                    }
                }
            }
            Event::Scroll { pos, delta_y, .. } if self.list.bounds.contains_half_open(pos) => {
                self.press = None;
                self.hover = None;
                if !self.list.scroll_by(delta_y, self.rows.len(), self.height) {
                    return EventResponse::IGNORED;
                }
            }
            _ => return EventResponse::IGNORED,
        }
        EventResponse::HANDLED_REPAINT
    }
}
