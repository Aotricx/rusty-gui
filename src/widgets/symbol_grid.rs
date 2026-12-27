//! Search and pick symbols from an application catalog.
use super::message_controls::Hints;
use crate::{AccessAction, AccessRole, Semantics, WidgetRole, prelude::*, untrusted::display_text};
use std::{
    cell::RefCell,
    collections::{HashMap, HashSet, VecDeque},
    ops::Range,
    rc::Rc,
};

/// One selectable symbol, regardless of the number of code points in the glyph.
pub struct SymbolItem {
    id: String,
    glyph: String,
    name: String,
    group: String,
    search: String,
    control: WidgetId,
}
impl SymbolItem {
    /// Supply a unique ID, the complete glyph, a readable name and a group.
    pub fn new(
        id: impl Into<String>,
        glyph: impl Into<String>,
        name: impl AsRef<str>,
        group: impl Into<String>,
    ) -> Self {
        let name = display_text(name.as_ref()).into_owned();
        let glyph = glyph.into();
        let name = if name.trim().is_empty() {
            glyph.clone()
        } else {
            name
        };
        let search = format!("{name} {glyph}").to_lowercase();
        Self {
            id: id.into(),
            glyph,
            name,
            group: group.into(),
            search,
            control: WidgetId::next(),
        }
    }
    /// Includes alternative names and short codes in word matching.
    #[must_use]
    pub fn with_aliases(mut self, aliases: impl IntoIterator<Item = impl AsRef<str>>) -> Self {
        for alias in aliases {
            self.search.push(' ');
            self.search.push_str(&alias.as_ref().to_lowercase());
        }
        self
    }
}

#[derive(Default)]
struct Plan {
    field: Rect,
    cols: usize,
    pitch: f32,
    gap: f32,
    height: f32,
}
impl Plan {
    fn new(r: Rect, count: usize, c: &UiContext<'_>) -> Self {
        let gap = c.theme.spacing.touch_gap;
        let side = c.control_height().max(c.theme.control_heights.lg);
        let cols = (((r.width + gap) / (side + gap)).floor() as usize).max(1);
        let pitch = side + gap;
        let field = Rect::new(r.x, r.y, r.width, c.control_height());
        let height = field.height + count.div_ceil(cols).max(1) as f32 * pitch;
        Self {
            field,
            cols,
            pitch,
            gap,
            height,
        }
    }
    fn cell(&self, i: usize) -> Rect {
        let w = (self.field.width + self.gap) / self.cols as f32;
        Rect::new(
            self.field.x + (i % self.cols) as f32 * w,
            self.field.bottom() + self.gap + (i / self.cols) as f32 * self.pitch,
            w - self.gap,
            self.pitch - self.gap,
        )
    }
    fn visible(&self, r: Rect, count: usize) -> Range<usize> {
        let Some(view) = crate::overlay::visible_area().unwrap_or(r).intersection(&r) else {
            return 0..0;
        };
        let row = |y: f32| ((y - self.field.bottom() - self.gap) / self.pitch).floor() as usize;
        let first = row(view.y).saturating_mul(self.cols).min(count);
        let end = row(view.bottom())
            .saturating_add(1)
            .saturating_mul(self.cols)
            .min(count);
        first..end
    }
}

enum Group {
    All,
    Recent,
    Named(String),
}

/// A searchable grid that grows with its results. Place it in the page's [Scrollable].
/// The search field and grid are two Tab stops. Arrows move among results, Enter picks
/// from either stop, and the host decides whether to keep the picker open.
pub struct SymbolGrid {
    id: WidgetId,
    items: Vec<SymbolItem>,
    recent: Vec<usize>,
    matches: Vec<usize>,
    group: Group,
    search: SearchField,
    plan: Plan,
    visible: Range<usize>,
    cursor: Option<usize>,
    hover: Option<usize>,
    pressed: Option<usize>,
    picks: VecDeque<String>,
    hints: Hints,
}
impl SymbolGrid {
    /// Builds a searchable catalog, keeping the first occurrence of each ID.
    pub fn new(items: impl IntoIterator<Item = SymbolItem>) -> Self {
        let mut seen = HashSet::new();
        let items: Vec<_> = items
            .into_iter()
            .filter(|s| seen.insert(s.id.clone()))
            .collect();
        Self {
            id: WidgetId::next(),
            matches: (0..items.len()).collect(),
            items,
            recent: vec![],
            group: Group::All,
            search: SearchField::new()
                .with_label("Search symbols")
                .with_placeholder("Search symbols"),
            plan: Plan::default(),
            visible: 0..0,
            cursor: None,
            hover: None,
            pressed: None,
            picks: VecDeque::new(),
            hints: Hints::default(),
        }
    }
    /// Registers passive tooltips on the host's overlay stack.
    #[must_use]
    pub fn with_layers(mut self, layers: Rc<RefCell<LayerStack>>) -> Self {
        self.hints.layers = Some(layers);
        self
    }
    /// Filters to a group, or all groups for None. Keeps the query.
    pub fn set_group(&mut self, group: Option<&str>) {
        self.group = group.map_or(Group::All, |g| Group::Named(g.into()));
        self.filter()
    }
    /// Changes the search text. Every word must match the name, glyph or aliases.
    pub fn set_query(&mut self, query: impl Into<String>) {
        self.search.set_value(query);
        self.filter()
    }
    /// Current search text.
    #[must_use]
    pub fn query(&self) -> &str {
        self.search.value()
    }
    /// Sets recents in caller order, keeping the focused symbol if it is still present.
    /// Unknown and repeated IDs are ignored.
    pub fn set_recent(&mut self, ids: impl IntoIterator<Item = impl AsRef<str>>) {
        let by_id: HashMap<_, _> = self
            .items
            .iter()
            .enumerate()
            .map(|(i, s)| (s.id.as_str(), i))
            .collect();
        let mut seen = HashSet::new();
        self.recent = ids
            .into_iter()
            .filter_map(|id| by_id.get(id.as_ref()).copied())
            .filter(|i| seen.insert(*i))
            .collect();
        if matches!(self.group, Group::Recent) {
            let focused = self.cursor.map(|i| self.matches[i]);
            self.filter();
            if let Some(item) = focused {
                self.cursor = self.matches.iter().position(|&i| i == item);
            }
        }
    }
    /// Shows only recent symbols matching the query.
    pub fn show_recent(&mut self) {
        self.group = Group::Recent;
        self.filter()
    }
    /// Takes the next picked symbol ID. Does not change recents, close or clear the query.
    pub fn take_picked(&mut self) -> Option<String> {
        self.picks.pop_front()
    }
    fn filter(&mut self) {
        let lower = self.search.value().to_lowercase();
        let words: Vec<_> = lower.split_whitespace().collect();
        let matches = |i: &usize| words.iter().all(|w| self.items[*i].search.contains(w));
        self.matches = match &self.group {
            Group::All => (0..self.items.len()).filter(matches).collect(),
            Group::Named(g) => (0..self.items.len())
                .filter(|&i| self.items[i].group == *g)
                .filter(matches)
                .collect(),
            Group::Recent => self.recent.iter().copied().filter(matches).collect(),
        };
        self.cursor = self.cursor.and((!self.matches.is_empty()).then_some(0));
        self.pressed = None;
        self.hover = None;
        self.visible = 0..0;
        self.hints.clear();
    }
    fn empty(&self) -> &'static str {
        if self.items.is_empty() {
            "No symbols"
        } else if self.search.value().trim().is_empty() && matches!(self.group, Group::Recent) {
            "No recent symbols"
        } else {
            "No matches"
        }
    }
    fn context<'a>(&self, c: &UiContext<'a>) -> UiContext<'a> {
        let focused = c.is_focused(self.id).then(|| {
            self.cursor
                .map_or(self.search.id(), |i| self.items[self.matches[i]].control)
        });
        UiContext { focused, ..*c }
    }
    fn pick(&mut self, i: usize) {
        if let Some(&j) = self.matches.get(i) {
            self.picks.push_back(self.items[j].id.clone());
        }
    }
    fn event(&mut self, e: &Event, c: &UiContext<'_>) -> EventResponse {
        let focus = EventResponse {
            request_focus: true,
            ..EventResponse::HANDLED_REPAINT
        };
        let hit = |p| {
            self.visible
                .clone()
                .find(|&i| self.plan.cell(i).contains_half_open(p))
        };
        let n = self.matches.len();
        let child = self.context(c);
        match *e {
            Event::PointerMove(p) => {
                let old = self.hover;
                self.hover = hit(p);
                return self.search.handle_event(e, &child).merge(EventResponse {
                    needs_repaint: old != self.hover,
                    cursor: self.hover.map(|_| crate::input::CursorIcon::Pointer),
                    ..EventResponse::IGNORED
                });
            }
            Event::PointerDown {
                pos,
                button: MouseButton::Left,
                ..
            } => {
                self.pressed = hit(pos);
                if let Some(i) = self.pressed {
                    self.cursor = Some(i);
                    return focus.merge(
                        self.search
                            .handle_event(&Event::FocusLost, &self.context(c)),
                    );
                }
                if self.plan.field.contains_half_open(pos) {
                    self.cursor = None;
                }
            }
            Event::PointerUp {
                pos,
                button: MouseButton::Left,
                ..
            } if self.pressed.is_some() => {
                if let Some(i) = self.pressed.take().filter(|&i| hit(pos) == Some(i)) {
                    self.pick(i);
                }
                return EventResponse::HANDLED_REPAINT;
            }
            Event::FocusLost => {
                self.cursor = None;
                self.hover = None;
                self.pressed = None;
            }
            Event::Scroll { .. } | Event::LongPress { .. } => {
                self.pressed = None;
            }
            Event::KeyDown {
                key: Key::Tab,
                modifiers,
                ..
            } if c.focused.is_none() => {
                self.cursor = (modifiers.shift && n > 0).then_some(0);
                return focus;
            }
            Event::KeyDown { key, modifiers, .. } if c.is_focused(self.id) => {
                self.hover = None;
                if key == Key::Enter {
                    self.pick(self.cursor.unwrap_or(0));
                    return EventResponse::HANDLED_REPAINT;
                }
                if key == Key::Tab {
                    if modifiers.shift && self.cursor.is_some() {
                        self.cursor = None;
                        return focus;
                    }
                    if !modifiers.shift && self.cursor.is_none() && n > 0 {
                        self.cursor = Some(0);
                        return focus;
                    }
                    return EventResponse {
                        release_focus: true,
                        needs_repaint: true,
                        ..EventResponse::IGNORED
                    };
                }
                if let Some(i) = self.cursor {
                    let cols = self.plan.cols;
                    self.cursor = match key {
                        Key::ArrowLeft => Some(i.saturating_sub(1)),
                        Key::ArrowRight => Some((i + 1).min(n - 1)),
                        Key::ArrowUp => i.checked_sub(cols),
                        Key::ArrowDown => Some((i + cols).min(n - 1)),
                        Key::Home => Some(0),
                        Key::End => Some(n - 1),
                        Key::Character(' ') => {
                            self.pick(i);
                            Some(i)
                        }
                        _ => return EventResponse::IGNORED,
                    };
                    return focus;
                }
                if key == Key::ArrowDown && n > 0 {
                    self.cursor = Some(0);
                    return focus;
                }
            }
            _ => {}
        }
        let response = self.search.handle_event(e, &self.context(c));
        if self.search.take_changed() {
            self.filter()
        }
        response
    }
}
impl Widget for SymbolGrid {
    fn id(&self) -> WidgetId {
        self.id
    }
    fn measure(&self, l: Constraints, c: &UiContext<'_>) -> Size {
        let plan = Plan::new(Rect::new(0., 0., l.max_width, 0.), self.matches.len(), c);
        l.constrain(Size::new(l.max_width, plan.height))
    }
    fn layout(&mut self, r: Rect, c: &UiContext<'_>) -> LayoutNode {
        self.plan = Plan::new(r, self.matches.len(), c);
        self.visible = self.plan.visible(r, self.matches.len());
        let ctx = self.context(c);
        let mut node = LayoutNode::new(self.id, "Symbols", WidgetRole::Container, r);
        node.children
            .push(self.search.layout(self.plan.field, &ctx));
        if self.matches.is_empty() {
            node.children.push(LayoutNode::new(
                self.id.derived(0),
                self.empty(),
                WidgetRole::Text,
                Rect {
                    width: r.width,
                    ..self.plan.cell(0)
                },
            ));
        }
        for i in self.visible.clone() {
            let item = &self.items[self.matches[i]];
            node.children.push(
                LayoutNode::new(
                    item.control,
                    &item.name,
                    WidgetRole::Control,
                    self.plan.cell(i),
                )
                .with_interactive(true)
                .with_semantics(
                    Semantics::new(AccessRole::Button)
                        .named(&item.name)
                        .described(&item.group)
                        .with_place(i + 1, self.matches.len()),
                ),
            );
        }
        self.hints.layout(
            &mut node,
            self.visible.clone().map(|i| {
                let item = &self.items[self.matches[i]];
                (item.control, self.plan.cell(i), item.name.as_str())
            }),
            &ctx,
        );
        node
    }
    fn paint(&self, canvas: &mut Canvas<'_>, c: &UiContext<'_>) {
        let t = c.theme;
        let ctx = self.context(c);
        self.search.paint(canvas, &ctx);
        if self.matches.is_empty() {
            super::label(
                canvas,
                Rect {
                    width: self.plan.field.width,
                    ..self.plan.cell(0)
                },
                self.empty(),
                t.type_scale.copy,
                t.palette.muted,
                true,
            );
        }
        let radii = CornerRadii::all(t.radii.control());
        for i in self.visible.clone() {
            let item = &self.items[self.matches[i]];
            let r = self.plan.cell(i);
            if self.pressed == Some(i) {
                canvas.fill_rounded_rect(r, radii, t.palette.press)
            } else if self.hints.navigating() && ctx.is_focused(item.control) {
                canvas.fill_rounded_rect(r, radii, t.palette.hover);
                canvas.mark_focus(r);
            } else if self.hover == Some(i) {
                canvas.fill_rounded_rect(r, radii, t.palette.hover)
            }
            super::label(
                canvas,
                r,
                &item.glyph,
                t.type_scale.heading,
                t.palette.text,
                true,
            );
        }
        if let Some(i) = self.cursor.filter(|_| c.is_focus_visible(self.id)) {
            canvas.draw_focus_ring(
                self.plan.cell(i),
                radii,
                t.focus_width,
                t.focus_offset,
                t.palette.focus,
            );
        }
        self.hints.paint(canvas, &ctx);
    }
    fn handle_event(&mut self, e: &Event, c: &UiContext<'_>) -> EventResponse {
        let response = self.event(e, c);
        response.merge(self.hints.event(e, &self.context(c)))
    }
    fn handle_accessibility_action(
        &mut self,
        id: WidgetId,
        a: &AccessAction,
        c: &UiContext<'_>,
    ) -> EventResponse {
        if let Some(i) = self
            .visible
            .clone()
            .find(|&i| self.items[self.matches[i]].control == id)
        {
            if matches!(a, AccessAction::Press | AccessAction::Focus) {
                self.cursor = Some(i);
                if *a == AccessAction::Press {
                    self.pick(i)
                }
                return EventResponse {
                    request_focus: true,
                    ..EventResponse::HANDLED_REPAINT
                };
            }
        }
        let response = self
            .search
            .handle_accessibility_action(id, a, &self.context(c));
        if response.request_focus {
            self.cursor = None
        }
        if self.search.take_changed() {
            self.filter()
        }
        response
    }
    fn wants_tick(&self) -> bool {
        self.search.wants_tick() || self.hints.wants_tick()
    }
    fn ime_cursor_rect(&self, c: &UiContext<'_>) -> Option<Rect> {
        self.search.ime_cursor_rect(&self.context(c))
    }
}
