//! Keyed toolbar controls for standalone and composite widgets.

use crate::{
    AccessRole, ClipPolicy, FontWeight, Semantics, WidgetRole,
    prelude::*,
    widgets::{copy_size, draw_icon},
};
use std::collections::HashMap;

struct Part {
    key: String,
    label: String,
    icon: Option<IconName>,
    rect: Rect,
    on: bool,
    /// Whether it scrolls inside the view.
    rolls: bool,
}
/// A keyed row of buttons. Use the action builder for a standalone toolbar.
/// Composite widgets can call start, add, nodes and event for custom placement.
pub struct ActionStrip {
    id: WidgetId,
    gap: f32,
    pending: Option<String>,
    items: Vec<(String, String, Option<IconName>, bool)>,
    parts: Vec<Part>,
    view: Rect,
    rolls: bool,
    ids: HashMap<String, WidgetId>,
    /// Current key, including an optional external field.
    pub focus: String,
    /// Whether focus was set through keyboard navigation.
    pub keyboard: bool,
    hover: String,
    pressed: String,
    /// Where the fields beside the buttons are.
    fields: Vec<(String, Rect)>,
    /// Where the control with the keyboard was when it was last placed.
    last: Rect,
    /// The names have no room, so only their icons show.
    icons_only: bool,
}
impl Default for ActionStrip {
    fn default() -> Self {
        Self::new()
    }
}
impl ActionStrip {
    /// Empty strip with no active controls.
    pub fn new() -> Self {
        Self {
            id: WidgetId::next(),
            gap: Theme::default_dark().spacing.s2,
            pending: None,
            items: vec![],
            parts: vec![],
            view: Rect::ZERO,
            rolls: false,
            ids: HashMap::new(),
            focus: String::new(),
            keyboard: false,
            pressed: String::new(),
            hover: String::new(),
            fields: vec![],
            last: Rect::ZERO,
            icons_only: false,
        }
    }
    /// Append a labelled button. Keys must be unique. An empty key displays static text.
    #[must_use]
    pub fn action(
        mut self,
        key: &str,
        label: &str,
        icon: Option<IconName>,
        selected: bool,
    ) -> Self {
        self.items.push((key.into(), label.into(), icon, selected));
        self
    }
    /// Key of the control under the pointer, or an empty text, for a widget that paints its own.
    #[must_use]
    pub fn hovered(&self) -> &str {
        &self.hover
    }
    /// Key of the control that is held down, or an empty text.
    #[must_use]
    pub fn pressed(&self) -> &str {
        &self.pressed
    }
    /// The key of the placed control that has this identity, for actions of a screen reader.
    #[must_use]
    pub fn key_of(&self, id: WidgetId) -> Option<String> {
        let placed = |p: &&Part| !p.key.is_empty() && self.ids.get(&p.key) == Some(&id);
        self.parts.iter().find(placed).map(|p| p.key.clone())
    }
    /// Consume the most recent activation from standalone event dispatch.
    pub fn take_action(&mut self) -> Option<String> {
        self.pending.take()
    }
    /// Set the spacing between trailing icons in a composite layout.
    pub fn set_gap(&mut self, gap: f32) {
        self.gap = gap.max(0.)
    }

    /// Clear placement for a new layout pass, retaining stable control IDs.
    pub fn start(&mut self) {
        let here = |(key, rect): (&String, &Rect)| (*key == self.focus).then_some(*rect);
        let placed = self.parts.iter().map(|p| (&p.key, &p.rect));
        let placed = placed.chain(self.fields.iter().map(|(key, rect)| (key, rect)));
        if self.focus.is_empty() {
            self.last = Rect::ZERO
        } else if let Some(rect) = placed.into_iter().find_map(here) {
            self.last = rect
        }
        self.fields.clear();
        self.parts.clear();
        self.view = Rect::ZERO;
        self.rolls = false;
    }
    /// Place what follows in a list that scrolls inside `view`, until `None` ends it. Rows may stand
    /// partly outside: only what is inside is drawn and pressed, and [`nodes`](Self::nodes) puts
    /// them in a node that says it scrolls. A strip has one such list.
    pub fn scroll_in(&mut self, view: Option<Rect>) {
        self.rolls = view.is_some();
        self.view = view.unwrap_or(self.view);
    }
    /// Place a keyed button or an unkeyed label in a custom rectangle.
    pub fn add(&mut self, key: &str, label: &str, rect: Rect, icon: Option<IconName>, on: bool) {
        if rect.is_empty() {
            return;
        }
        self.ids.entry(key.into()).or_insert_with(WidgetId::next);
        self.parts.push(Part {
            key: key.into(),
            label: label.into(),
            icon,
            rect,
            on,
            rolls: self.rolls,
        });
    }
    /// Say where the field `key` is that [`event`](Self::event) gets, so that Tab comes to it where
    /// it stands: before what is below it and after what is above it. Without a place it comes after
    /// all buttons.
    pub fn place_field(&mut self, key: &str, rect: Rect) {
        if !rect.is_empty() {
            self.fields.push((key.into(), rect))
        }
    }
    /// Place as many trailing icon buttons as fit and return the remaining right edge.
    pub fn tools(&mut self, r: Rect, actions: &[(&str, &str, IconName)]) -> f32 {
        let mut x = r.right();
        let start = self.parts.len();
        for (k, l, i) in actions.iter().rev() {
            if x - r.height < r.x {
                break;
            }
            x -= r.height;
            self.add(k, l, Rect::new(x, r.y, r.height, r.height), Some(*i), false);
            x -= self.gap
        }
        self.parts[start..].reverse();
        x
    }
    /// The parts as they are read and as Tab goes: what was placed one after the other in one row
    /// goes from left to right, because a row often gets its buttons first and its name last.
    fn read(&self) -> Vec<&Part> {
        let mut parts: Vec<&Part> = self.parts.iter().collect();
        let row = |a: &&Part, b: &&Part| {
            let (one, other) = (a.rect.center().y, b.rect.center().y);
            let within = |r: Rect, y: f32| y >= r.y && y < r.bottom();
            a.rolls == b.rolls && within(a.rect, other) && within(b.rect, one)
        };
        for row in parts.chunk_by_mut(row) {
            row.sort_by(|a, b| a.rect.x.total_cmp(&b.rect.x))
        }
        parts
    }
    /// The keys in the order of Tab: the buttons as they are read, with the fields among them.
    fn order<'a>(&'a self, fields: &[&'a str]) -> Vec<(&'a str, Rect)> {
        let mut order: Vec<(&str, Rect)> = self
            .read()
            .into_iter()
            .filter(|p| !p.key.is_empty())
            .map(|p| {
                // What is scrolled out stands at the edge of its list.
                let (r, v) = (p.rect, self.view);
                let y = if p.rolls && r.bottom() > v.bottom() {
                    v.bottom() - r.height
                } else {
                    r.y
                };
                let y = if p.rolls { y.max(v.y) } else { y };
                (p.key.as_str(), Rect { y, ..r })
            })
            .collect();
        let above = |a: Rect, b: Rect| a.bottom() <= b.y + 1. && a.x < b.right() && b.x < a.right();
        for key in fields {
            let at = self.fields.iter().find(|(k, _)| k == key);
            let rect = at.map_or(Rect::ZERO, |(_, rect)| *rect);
            let place = if rect.is_empty() {
                None
            } else {
                let below = order.iter().position(|(_, r)| above(rect, *r));
                below.or_else(|| {
                    let last = order.iter().rposition(|(_, r)| above(*r, rect));
                    last.map(|i| i + 1)
                })
            };
            order.insert(place.unwrap_or(order.len()), (key, rect));
        }
        order
    }
    /// Where Tab goes when the control with the keyboard is gone: to what took its place, or else to
    /// the nearest one before it. The next one may undo what was just done.
    fn beside(&self, order: &[(&str, Rect)]) -> Option<usize> {
        let gone = self.last;
        if self.focus.is_empty() || gone.is_empty() {
            return None;
        }
        let there = |(_, r): &(&str, Rect)| r.contains_half_open(gone.center());
        let apart = |r: Rect| {
            let x = (r.x - gone.right()).max(gone.x - r.right()).max(0.);
            let y = (r.y - gone.bottom()).max(gone.y - r.bottom()).max(0.);
            x + y
        };
        let before = |r: Rect| r.y < gone.y - 1. || (r.y < gone.bottom() && r.x < gone.x);
        let nearest = |all: &mut dyn Iterator<Item = (usize, Rect)>| {
            all.min_by(|a, b| apart(a.1).total_cmp(&apart(b.1)))
                .map(|(i, _)| i)
        };
        let places = || order.iter().map(|(_, r)| *r).enumerate();
        order
            .iter()
            .position(there)
            .or_else(|| nearest(&mut places().filter(|(_, r)| !r.is_empty() && before(*r))))
            .or_else(|| nearest(&mut places().filter(|(_, r)| !r.is_empty())))
    }
    /// Interactive layout nodes for the current placement.
    pub fn nodes(&self) -> Vec<LayoutNode> {
        let mut nodes = self.nodes_of(false);
        if !self.view.is_empty() {
            let list = WidgetRole::Container;
            nodes.push(
                LayoutNode::new(self.id.derived(0), "List", list, self.view)
                    .with_clip_policy(ClipPolicy::ScrollViewport)
                    .with_children(self.nodes_of(true)),
            );
        }
        nodes
    }
    fn nodes_of(&self, rolls: bool) -> Vec<LayoutNode> {
        self.read()
            .into_iter()
            .filter(|p| !p.key.is_empty() && p.rolls == rolls)
            .map(|p| {
                let node = LayoutNode::new(
                    self.ids[&p.key],
                    p.label.clone(),
                    WidgetRole::Control,
                    p.rect,
                )
                .with_interactive(true);
                if p.on {
                    node.with_semantics(
                        Semantics::new(AccessRole::Button)
                            .named(p.label.clone())
                            .pressed(true),
                    )
                } else {
                    node
                }
            })
            .collect()
    }
    /// Paint the current placement, including its local keyboard focus. While the keys go
    /// elsewhere (`ctx.focused` is `None`) no control wears the ring; the place is kept.
    pub fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        self.draw(c, ctx, self.keyboard && ctx.focused.is_some());
    }
    fn draw(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>, ring: bool) {
        let t = ctx.theme;
        let p = &t.palette;
        for part in &self.parts {
            let r = part.rect;
            if part.rolls {
                c.push_clip(self.view)
            }
            let corner = CornerRadii::all(t.radii.md);
            let live = !part.key.is_empty();
            let ink = if part.on { p.accent_ink } else { p.text };
            if live {
                if self.pressed == part.key {
                    c.fill_rounded_rect(r, corner, p.press)
                } else if part.on {
                    c.fill_rounded_rect(r, corner, p.selected)
                } else if self.hover == part.key {
                    c.fill_rounded_rect(r, corner, p.hover)
                }
                if self.focus == part.key && ring {
                    c.draw_focus_ring(r, corner, t.focus_width, t.focus_offset, p.focus)
                }
            }
            c.push_clip(r);
            let mut x = r.x + t.spacing.s2;
            let icon_only = part.icon.is_some() && (self.icons_only || r.width <= r.height);
            if let Some(icon) = part.icon {
                let left = if icon_only {
                    r.center().x - t.spacing.s2
                } else {
                    x
                };
                draw_icon(
                    c,
                    Rect::new(
                        left,
                        r.center().y - t.spacing.s2,
                        t.spacing.s4,
                        t.spacing.s4,
                    ),
                    icon,
                    1.5,
                    ink,
                );
                x += t.spacing.s6
            }
            if !icon_only {
                let label = Rect::new(x, r.y, (r.right() - x - t.spacing.s2).max(0.), r.height);
                let words = [(part.label.as_str(), label.width)];
                let size = super::caption_size(words, copy_size(ctx), FontWeight::Medium, t);
                super::label(
                    c,
                    label,
                    &fit(&part.label, size, label.width),
                    size,
                    ink,
                    false,
                );
            }
            c.pop_clip();
            if part.rolls {
                c.pop_clip()
            }
        }
    }
    fn hit(&self, pos: Point) -> String {
        self.parts
            .iter()
            .find(|p| {
                p.rect.contains_half_open(pos) && (!p.rolls || self.view.contains_half_open(pos))
            })
            .map_or_else(String::new, |p| p.key.clone())
    }
    /// Route a composite event with the keys of outside fields, which come after the buttons or where
    /// [`place_field`](Self::place_field) put them. An empty returned key requests a repaint.
    pub fn event(&mut self, e: &Event, fields: &[&str]) -> Option<String> {
        match e {
            Event::KeyDown {
                key: Key::Escape, ..
            } if !self.pressed.is_empty() => {
                self.pressed.clear();
                return Some(String::new());
            }
            Event::PointerMove(pos) => {
                let hit = self.hit(*pos);
                if hit != self.hover {
                    self.hover = hit;
                    return Some(String::new());
                }
            }
            Event::PointerDown {
                pos,
                button: MouseButton::Left,
                ..
            } => {
                self.keyboard = false;
                self.pressed = self.hit(*pos);
                if !self.pressed.is_empty() {
                    self.focus = self.pressed.clone();
                    return Some(String::new());
                }
            }
            Event::PointerUp {
                pos,
                button: MouseButton::Left,
                ..
            } if !self.pressed.is_empty() => {
                let key = std::mem::take(&mut self.pressed);
                return Some(if key == self.hit(*pos) {
                    key
                } else {
                    String::new()
                });
            }
            Event::KeyDown {
                key: Key::Tab,
                modifiers,
                ..
            } => {
                self.keyboard = true;
                let places = self.order(fields);
                let beside = self.beside(&places);
                let order: Vec<&str> = places.iter().map(|(key, _)| *key).collect();
                if !order.is_empty() {
                    let next = match order.iter().position(|k| *k == self.focus) {
                        None if beside.is_some() => beside.and_then(|i| order.get(i)),
                        None if modifiers.shift => order.last(),
                        None => order.first(),
                        Some(i) if modifiers.shift => i.checked_sub(1).and_then(|i| order.get(i)),
                        Some(i) => order.get(i + 1),
                    };
                    let next = next.map(|k| (*k).to_owned());
                    let goes_on = next.is_some();
                    self.focus = next.unwrap_or_default();
                    return goes_on.then(String::new);
                }
            }
            Event::KeyDown {
                key: Key::Enter | Key::Character(' '),
                ..
            } if self
                .parts
                .iter()
                .any(|p| !p.key.is_empty() && p.key == self.focus) =>
            {
                return Some(self.focus.clone());
            }
            _ => {}
        }
        None
    }
    /// Build the context for an external field on this focus chain. The field has no focus
    /// while the keys go elsewhere (`ctx.focused` is `None`).
    pub fn local<'a>(&self, ctx: &UiContext<'a>, key: &str, id: WidgetId) -> UiContext<'a> {
        UiContext {
            focused: (ctx.focused.is_some() && self.focus == key).then_some(id),
            focus_visible: self.keyboard,
            ..*ctx
        }
    }
}
fn fit(text: &str, size: f32, width: f32) -> String {
    let fits = |s: &str| crate::font::measure_text(s, size, FontWeight::Medium).width <= width;
    if fits(text) {
        return text.into();
    }
    let chars: Vec<_> = text.chars().collect();
    let (mut lo, mut hi) = (0, chars.len());
    while lo < hi {
        let mid = (lo + hi).div_ceil(2);
        if fits(&(chars[..mid].iter().collect::<String>() + "…")) {
            lo = mid
        } else {
            hi = mid - 1
        }
    }
    chars[..lo].iter().collect::<String>() + "…"
}
impl Widget for ActionStrip {
    fn id(&self) -> WidgetId {
        self.id
    }
    fn measure(&self, c: Constraints, ctx: &UiContext<'_>) -> Size {
        Size::new(c.max_width, ctx.control_height().min(c.max_height))
    }
    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        self.start();
        self.gap = if ctx.compact {
            ctx.theme.spacing.touch_gap
        } else {
            ctx.theme.spacing.s2
        };
        let h = ctx.control_height().min(r.height);
        let n = self.items.len().max(1) as f32;
        let w = ((r.width + self.gap) / n - self.gap).max(0.);
        // Icons alone say more than names that are cut after a letter. Readers hear the names.
        let s = ctx.theme.spacing;
        let size = copy_size(ctx);
        self.icons_only = self.items.iter().all(|i| i.2.is_some())
            && self.items.iter().any(|(_, label, ..)| {
                crate::font::measure_text(label, size, FontWeight::Medium).width + s.s2 * 3. + s.s4
                    > w
            });
        for i in 0..self.items.len() {
            let (k, l, icon, selected) = self.items[i].clone();
            self.add(
                &k,
                &l,
                Rect::new(r.x + (w + self.gap) * i as f32, r.y, w, h),
                icon,
                selected,
            );
        }
        // Focus that arrives from a parent lands on the first action.
        if ctx.is_focused(self.id) && self.focus.is_empty() {
            if let Some(first) = self.parts.iter().find(|p| !p.key.is_empty()) {
                self.focus = first.key.clone();
                self.keyboard = ctx.focus_visible;
            }
        }
        LayoutNode::new(self.id, "Actions", WidgetRole::Container, r).with_children(self.nodes())
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        self.draw(c, ctx, self.keyboard && ctx.is_focused(self.id));
    }
    fn handle_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        match e {
            Event::FocusLost => {
                let changed =
                    !(self.focus.is_empty() && self.hover.is_empty() && self.pressed.is_empty());
                self.focus.clear();
                self.hover.clear();
                self.pressed.clear();
                self.keyboard = false;
                return EventResponse {
                    needs_repaint: changed,
                    ..EventResponse::IGNORED
                };
            }
            Event::KeyDown { key, modifiers, .. } => {
                let entering = *key == Key::Tab && ctx.focused.is_none();
                if !entering && !ctx.is_focused(self.id) {
                    return EventResponse::IGNORED;
                }
                if *key == Key::Tab {
                    let keys: Vec<&str> = self
                        .parts
                        .iter()
                        .map(|p| p.key.as_str())
                        .filter(|k| !k.is_empty())
                        .collect();
                    let at = keys.iter().position(|k| *k == self.focus);
                    let past_end = match at {
                        Some(i) if modifiers.shift => i == 0,
                        Some(i) => i + 1 == keys.len(),
                        None => keys.is_empty(),
                    };
                    let last = keys.last().map(|k| (*k).to_owned());
                    if past_end {
                        self.focus.clear();
                        self.keyboard = false;
                        return EventResponse {
                            release_focus: true,
                            needs_repaint: true,
                            ..EventResponse::IGNORED
                        };
                    }
                    // Shift+Tab into the strip starts at its far end.
                    if let (None, true, Some(last)) = (at, modifiers.shift, last) {
                        self.focus = last;
                        self.keyboard = true;
                        return EventResponse {
                            request_focus: true,
                            ..EventResponse::HANDLED_REPAINT
                        };
                    }
                }
            }
            _ => {}
        }
        if let Some(key) = self.event(e, &[]) {
            if !key.is_empty() {
                self.pending = Some(key)
            }
            EventResponse {
                request_focus: matches!(e, Event::PointerDown { .. } | Event::KeyDown { .. }),
                ..EventResponse::HANDLED_REPAINT
            }
        } else {
            EventResponse::IGNORED
        }
    }
}
