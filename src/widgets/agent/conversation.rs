//! Scrolling, virtualized, stick-to-bottom transcript.

use super::chat_kit::{child_ctx, icon_in, text_in, text_w};
use super::message::Message;
use crate::{
    AccessAction, AccessRole, Canvas, ClipPolicy, Constraints, CornerRadii, Event, EventResponse,
    FontWeight, IconName, Key, LayoutNode, MouseButton, OverlapPolicy, Rect, Semantics, Size,
    UiContext, Widget, WidgetId, WidgetRole,
    collections::{Bias, Dimension, Item, SumTree, Summary},
    font,
    input::CursorIcon,
    overlay::{scrolled_height, uncovered},
};

#[derive(Clone)]
struct Extent(f32);
#[derive(Clone, Default)]
struct Extents {
    rows: usize,
    height: f32,
}
impl Summary for Extents {
    fn add_summary(&mut self, o: &Self) {
        self.rows += o.rows;
        self.height += o.height;
    }
}
impl Item for Extent {
    type Summary = Extents;
    fn summary(&self) -> Extents {
        Extents {
            rows: 1,
            height: self.0,
        }
    }
}
#[derive(Clone, Copy, Default, PartialEq, PartialOrd)]
struct RowIndex(usize);
impl Dimension<Extents> for RowIndex {
    fn add_summary(&mut self, s: &Extents) {
        self.0 += s.rows;
    }
}
#[derive(Clone, Copy, Default, PartialEq, PartialOrd)]
struct Offset(f32);
impl Dimension<Extents> for Offset {
    fn add_summary(&mut self, s: &Extents) {
        self.0 += s.height;
    }
}

/// Height assumed for messages that have not been measured yet.
const ESTIMATE: f32 = 96.;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Focus {
    Message(usize),
    Jump,
}

/// A transcript of [`Message`]s.
///
/// * Sticks to the bottom while content grows (streaming) until the user scrolls up.
/// * Shows an accessible **Jump to latest** button while detached from the bottom.
/// * Only messages intersecting the viewport (plus a neighbor) are measured, laid out and
///   painted; offsets come from a [`SumTree`] so lookups stay `O(log n)`.
pub struct Conversation {
    id: WidgetId,
    items: Vec<Message>,
    measured: Vec<bool>,
    tree: SumTree<Extent>,
    heights: Vec<f32>,
    fit_width: f32,
    bounds: Rect,
    offset: f32,
    stuck: bool,
    visible: Vec<(usize, Rect)>,
    jump_id: WidgetId,
    jump: Rect,
    jump_hover: bool,
    jump_pressed: bool,
    focus: Option<Focus>,
    hover: Option<usize>,
    /// The message a press began in, until it ends.
    held: Option<usize>,
    empty_title: String,
    empty_message: String,
    max_offset: f32,
}

impl std::fmt::Debug for Conversation {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Conversation")
            .field("messages", &self.items.len())
            .field("stuck", &self.stuck)
            .finish()
    }
}

impl Default for Conversation {
    fn default() -> Self {
        Self::new()
    }
}

impl Conversation {
    /// Creates an empty transcript that follows new content.
    #[must_use]
    pub fn new() -> Self {
        Self {
            id: WidgetId::next(),
            items: Vec::new(),
            measured: Vec::new(),
            tree: SumTree::new(),
            heights: Vec::new(),
            fit_width: -1.,
            bounds: Rect::ZERO,
            offset: 0.,
            stuck: true,
            visible: Vec::new(),
            jump_id: WidgetId::next(),
            jump: Rect::ZERO,
            jump_hover: false,
            jump_pressed: false,
            focus: None,
            hover: None,
            held: None,
            empty_title: "No messages yet".into(),
            empty_message: "Start a conversation below.".into(),
            max_offset: 0.,
        }
    }
    /// Text shown while the transcript is empty.
    #[must_use]
    pub fn with_empty_state(
        mut self,
        title: impl Into<String>,
        message: impl Into<String>,
    ) -> Self {
        self.empty_title = title.into();
        self.empty_message = message.into();
        self
    }
    /// Appends a message and returns its index. While stuck, the view follows it.
    pub fn push(&mut self, message: Message) -> usize {
        self.items.push(message);
        self.measured.push(false);
        self.heights.push(ESTIMATE);
        self.tree.push(Extent(ESTIMATE));
        self.items.len() - 1
    }
    /// Removes every message.
    pub fn clear(&mut self) {
        self.items.clear();
        self.measured.clear();
        self.heights.clear();
        self.tree = SumTree::new();
        self.focus = None;
        self.hover = None;
        self.stuck = true;
        self.offset = 0.;
    }
    /// Number of messages.
    #[must_use]
    pub fn len(&self) -> usize {
        self.items.len()
    }
    /// Whether the transcript has no messages.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }
    /// Takes the link the user followed in any response. The host decides whether to open it.
    pub fn take_activated_link(&mut self) -> Option<String> {
        self.items.iter_mut().find_map(Message::take_activated_link)
    }
    /// Mutable access to a message. Its cached height is re-measured on the next layout.
    pub fn message_mut(&mut self, index: usize) -> Option<&mut Message> {
        if let Some(m) = self.measured.get_mut(index) {
            *m = false;
        }
        self.items.get_mut(index)
    }
    /// Read-only access to a message.
    #[must_use]
    pub fn message(&self, index: usize) -> Option<&Message> {
        self.items.get(index)
    }
    /// Whether the view is following the newest content.
    #[must_use]
    pub fn is_stuck(&self) -> bool {
        self.stuck
    }
    /// Whether the Jump to latest button is showing.
    #[must_use]
    pub fn is_jump_visible(&self) -> bool {
        !self.jump.is_empty()
    }
    /// Re-attaches to the bottom.
    pub fn scroll_to_bottom(&mut self) {
        self.stuck = true;
    }
    /// Current scroll offset in logical pixels.
    #[must_use]
    pub fn scroll_offset(&self) -> f32 {
        self.offset
    }
    /// Largest scroll offset from the last layout.
    #[must_use]
    pub fn max_offset(&self) -> f32 {
        self.max_offset
    }
    /// Number of messages materialized by the last layout.
    #[must_use]
    pub fn materialized(&self) -> usize {
        self.visible.len()
    }
    /// Range of message indices materialized by the last layout.
    #[must_use]
    pub fn visible_indices(&self) -> std::ops::Range<usize> {
        match (self.visible.first(), self.visible.last()) {
            (Some(a), Some(b)) => a.0..b.0 + 1,
            _ => 0..0,
        }
    }

    fn pad(ctx: &UiContext<'_>) -> f32 {
        ctx.theme.spacing.s4
    }
    fn gap(ctx: &UiContext<'_>) -> f32 {
        ctx.theme.spacing.s4
    }
    fn start(&self, i: usize) -> f32 {
        let mut cursor = self.tree.cursor();
        cursor.seek(&RowIndex(i), Bias::Right);
        cursor.start::<Offset>().0
    }
    /// First message whose bottom edge (excluding the gap below it) lies below `y`.
    fn row_at(&self, y: f32, gap: f32) -> usize {
        if y <= 0. || self.items.is_empty() {
            return 0;
        }
        let mut cursor = self.tree.cursor();
        cursor.seek(&Offset(y + gap), Bias::Right);
        cursor
            .start::<RowIndex>()
            .0
            .min(self.items.len().saturating_sub(1))
    }
    fn total(&self) -> f32 {
        self.tree.summary().height
    }
    fn set_height(&mut self, i: usize, h: f32, gap: f32) -> bool {
        let changed = (self.heights[i] - h).abs() > 0.25 || !self.measured[i];
        self.measured[i] = true;
        if changed {
            self.heights[i] = h;
            self.tree
                .splice(RowIndex(i)..RowIndex(i + 1), [Extent(h + gap)]);
        }
        changed
    }
    fn reveal(&mut self, i: usize, ctx: &UiContext<'_>) {
        let vh = uncovered(self.bounds).height;
        let pad = Self::pad(ctx);
        let top = self.start(i);
        let bottom = top + self.heights[i];
        if top < self.offset {
            self.offset = (top - pad).max(0.);
            self.stuck = false;
        } else if bottom + pad > self.offset + vh {
            self.offset = bottom + pad - vh;
        }
    }
    fn scroll_by(&mut self, dy: f32) -> bool {
        let old = self.offset;
        self.offset = (self.offset + dy).clamp(0., self.max_offset);
        self.stuck = self.offset >= self.max_offset - 0.5;
        old != self.offset
    }
    fn focusable_after(&self, from: Option<usize>, back: bool) -> Option<usize> {
        if back {
            let end = from.unwrap_or(self.items.len());
            (0..end).rev().find(|&i| self.items[i].is_focusable())
        } else {
            let start = from.map_or(0, |i| i + 1);
            (start..self.items.len()).find(|&i| self.items[i].is_focusable())
        }
    }
    fn item_ctx<'a>(&self, ctx: &UiContext<'a>, i: usize) -> UiContext<'a> {
        child_ctx(
            ctx,
            self.id,
            (self.focus == Some(Focus::Message(i))).then(|| self.items[i].id()),
        )
    }
    fn jump_size(&self, ctx: &UiContext<'_>) -> Size {
        let s = ctx.theme.spacing;
        let h = ctx.control_height();
        let w = s.s3
            + s.s5
            + s.s2
            + text_w(
                "Jump to latest",
                ctx.theme.type_scale.label,
                FontWeight::Medium,
            )
            + s.s3;
        Size::new(w.max(h), h)
    }
}

impl Widget for Conversation {
    fn id(&self) -> WidgetId {
        self.id
    }
    fn measure(&self, c: Constraints, ctx: &UiContext<'_>) -> Size {
        c.constrain(Size::new(
            ctx.theme.spacing.s8 * 14.,
            ctx.theme.spacing.s8 * 12.,
        ))
    }
    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        self.bounds = r;
        let t = ctx.theme;
        let p = &t.palette;
        let pad = Self::pad(ctx);
        let gap = Self::gap(ctx);
        let content_w = (r.width - ctx.theme.spacing.s2).max(0.);
        if (content_w - self.fit_width).abs() > 0.25 {
            self.fit_width = content_w;
            self.measured.iter_mut().for_each(|m| *m = false);
        }
        let seen = self.visible_indices();
        self.visible.clear();
        let n = self.items.len();
        for _ in 0..4 {
            let total = self.total();
            self.max_offset = if n == 0 {
                0.
            } else {
                (scrolled_height(total - gap + 2. * pad, r) - r.height).max(0.)
            };
            if self.stuck {
                self.offset = self.max_offset;
            }
            self.offset = self.offset.clamp(0., self.max_offset);
            if n == 0 {
                break;
            }
            let first = self.row_at(self.offset - pad, gap);
            let mut changed = false;
            let mut i = first;
            let limit = self.offset + r.height;
            while i < n {
                let top = self.start(i) + pad;
                if top > limit && i > first {
                    break;
                }
                if !self.measured[i] || self.items[i].is_streaming() {
                    let h = self.items[i].fit(content_w, ctx);
                    let before = self.total();
                    changed |= self.set_height(i, h, gap);
                    // A message met while scrolling up starts above the view: hold what is
                    // below it still. One already on screen keeps its top instead.
                    if !self.stuck && !seen.contains(&i) && top < self.offset {
                        self.offset = (self.offset + self.total() - before).max(0.);
                    }
                }
                i += 1;
            }
            if !changed {
                break;
            }
        }
        // Materialize.
        let mut nodes = Vec::new();
        if n > 0 {
            let first = self.row_at(self.offset - pad, gap);
            let limit = self.offset + r.height;
            for i in first..n {
                let top = self.start(i);
                let y = r.y + pad + top - self.offset;
                if top + pad > limit && i > first {
                    break;
                }
                let rect = Rect::new(r.x, y, content_w, self.heights[i]);
                self.visible.push((i, rect));
            }
            let visible = self.visible.clone();
            for (i, rect) in visible {
                let ic = self.item_ctx(ctx, i);
                nodes.push(self.items[i].layout(rect, &ic));
            }
        }
        // Jump button.
        let detached = n > 0 && !self.stuck && self.max_offset - self.offset > t.spacing.s8;
        self.jump = if detached {
            let sz = self.jump_size(ctx);
            Rect::new(
                r.center().x - sz.width * 0.5,
                uncovered(r).bottom() - t.spacing.s3 - sz.height,
                sz.width,
                sz.height,
            )
        } else {
            Rect::ZERO
        };
        if !detached && self.focus == Some(Focus::Jump) {
            self.focus = None;
        }
        if detached {
            let fill = if self.jump_pressed {
                p.press
            } else if self.jump_hover {
                p.hover
            } else {
                p.surface_overlay
            };
            nodes.push(
                LayoutNode::new(
                    self.jump_id,
                    "Jump to latest",
                    WidgetRole::Control,
                    self.jump,
                )
                .with_semantics(Semantics::new(AccessRole::Button).named("Jump to latest"))
                .with_contrast(p.text, fill, false),
            );
        }
        if n == 0 {
            nodes.push(
                LayoutNode::new(
                    self.id.derived(0),
                    &self.empty_title,
                    WidgetRole::Text,
                    r.inset(crate::Insets::all(pad)),
                )
                .with_semantics(
                    Semantics::new(AccessRole::StaticText)
                        .named(format!("{}. {}", self.empty_title, self.empty_message)),
                )
                .with_contrast(p.muted, p.bg, false),
            );
        }
        LayoutNode::new(self.id, "Conversation", WidgetRole::Container, r)
            .with_semantics(Semantics::new(AccessRole::ScrollArea).named("Conversation"))
            .with_clip_policy(ClipPolicy::ScrollViewport)
            .with_overlap_policy(OverlapPolicy::AllowIntentional)
            .with_children(nodes)
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        let p = &t.palette;
        let r = self.bounds;
        c.push_clip(r);
        if self.items.is_empty() {
            let pad = Self::pad(ctx);
            let inner = r.inset(crate::Insets::symmetric(0., pad));
            let th = font::line_height(t.type_scale.copy_lg);
            let mh = font::line_height(t.type_scale.copy);
            let total = t.spacing.s6 + t.spacing.s3 + th + t.spacing.s1 + mh;
            let y = inner.center().y - total * 0.5;
            icon_in(
                c,
                Rect::new(
                    inner.center().x - t.spacing.s3,
                    y,
                    t.spacing.s6,
                    t.spacing.s6,
                ),
                IconName::Sparkles,
                p.muted,
                ctx,
            );
            let y = y + t.spacing.s6 + t.spacing.s3;
            text_in(
                c,
                Rect::new(inner.x, y, inner.width, th),
                &self.empty_title,
                t.type_scale.copy_lg,
                FontWeight::SemiBold,
                p.text,
                true,
            );
            text_in(
                c,
                Rect::new(inner.x, y + th + t.spacing.s1, inner.width, mh),
                &self.empty_message,
                t.type_scale.copy,
                FontWeight::Regular,
                p.muted,
                true,
            );
        }
        for &(i, _) in &self.visible {
            let ic = self.item_ctx(ctx, i);
            self.items[i].paint(c, &ic);
        }
        // Thin scrollbar thumb.
        let ink = crate::input::marks::thumb(p.border_strong).filter(|_| self.max_offset > 0.);
        if let Some(ink) = ink {
            let total = self.total() + 2. * Self::pad(ctx);
            let ratio = (r.height / total).clamp(0.05, 1.);
            let th = (r.height * ratio).max(t.spacing.s6);
            let travel = r.height - th;
            let y = r.y + travel * (self.offset / self.max_offset);
            let w = t.spacing.s1;
            c.fill_rounded_rect(
                Rect::new(r.right() - w - t.spacing.s0_5, y, w, th),
                CornerRadii::all(w * 0.5),
                ink,
            );
        }
        if !self.jump.is_empty() {
            let j = self.jump;
            let radii = CornerRadii::all(t.radii.pill);
            c.draw_elevation_shadow(j, radii, 3, t.mode);
            let fill = if self.jump_pressed {
                p.press
            } else if self.jump_hover {
                p.hover
            } else {
                p.surface_overlay
            };
            c.fill_rounded_rect(j, radii, fill);
            c.stroke_rounded_rect(j, radii, t.border_width(), p.border);
            let s = t.spacing;
            icon_in(
                c,
                Rect::new(j.x + s.s3, j.y, s.s5, j.height),
                IconName::ArrowDown,
                p.text,
                ctx,
            );
            text_in(
                c,
                Rect::new(
                    j.x + s.s3 + s.s5 + s.s2,
                    j.y,
                    j.width - s.s3 * 2. - s.s5 - s.s2,
                    j.height,
                ),
                "Jump to latest",
                t.type_scale.label,
                FontWeight::Medium,
                p.text,
                false,
            );
            if ctx.is_focus_visible(self.id) && self.focus == Some(Focus::Jump) {
                c.draw_focus_ring(j, radii, t.focus_width, t.focus_offset, p.focus);
            }
        }
        c.pop_clip();
    }
    fn handle_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        let repaint = EventResponse::HANDLED_REPAINT;
        // An open reaction picker reaches over neighbouring messages, so it sees the pointer
        // before they do.
        let down = matches!(e, Event::PointerDown { .. });
        if down
            || matches!(
                e,
                Event::PointerMove(_) | Event::PointerUp { .. } | Event::MultiClick { .. }
            )
        {
            let open = self.visible.iter().map(|&(i, _)| i);
            if let Some(i) = open.into_iter().find(|&i| self.items[i].picker_open()) {
                let mut ic = self.item_ctx(ctx, i);
                if down {
                    ic.focused = Some(self.items[i].id());
                }
                let mut r = self.items[i].handle_event(e, &ic);
                if r.handled {
                    if down {
                        self.focus = Some(Focus::Message(i));
                        r.request_focus = true;
                    }
                    return r;
                }
            }
        }
        match *e {
            Event::Scroll {
                pos,
                delta_y,
                modifiers,
                ..
            } if self.bounds.contains_half_open(pos) && !modifiers.shift => {
                // Nested scrollers (code blocks) get the first chance.
                if let Some(&(i, _)) = self.visible.iter().find(|(_, r)| r.contains_half_open(pos))
                {
                    let ic = self.item_ctx(ctx, i);
                    let r = self.items[i].handle_event(e, &ic);
                    if r.handled {
                        return r;
                    }
                }
                return if self.scroll_by(delta_y) {
                    repaint
                } else {
                    EventResponse {
                        handled: true,
                        ..EventResponse::IGNORED
                    }
                };
            }
            Event::PointerMove(pos) => {
                let was = self.jump_hover;
                self.jump_hover = self.jump.contains_half_open(pos);
                let hit = self
                    .visible
                    .iter()
                    .find(|(_, r)| r.contains_half_open(pos))
                    .map(|&(i, _)| i);
                let mut resp = EventResponse {
                    needs_repaint: was != self.jump_hover,
                    cursor: self.jump_hover.then_some(CursorIcon::Pointer),
                    ..EventResponse::IGNORED
                };
                let old = std::mem::replace(&mut self.hover, hit);
                // A selection goes on in its message when the pointer leaves it.
                let held = self.held.filter(|&i| old != Some(i) && hit != Some(i));
                let once = old.filter(|_| old != hit);
                for i in [held, once, hit].into_iter().flatten() {
                    if i < self.items.len() {
                        let ic = self.item_ctx(ctx, i);
                        resp = resp.merge(self.items[i].handle_event(e, &ic));
                    }
                }
                return resp;
            }
            Event::PointerDown {
                pos,
                button: MouseButton::Left,
                ..
            } => {
                if self.jump.contains_half_open(pos) {
                    self.jump_pressed = true;
                    self.focus = Some(Focus::Jump);
                    return EventResponse {
                        request_focus: true,
                        ..repaint
                    };
                }
                if let Some(&(i, _)) = self.visible.iter().find(|(_, r)| r.contains_half_open(pos))
                {
                    let mut ic = self.item_ctx(ctx, i);
                    ic.focused = Some(self.items[i].id());
                    let r = self.items[i].handle_event(e, &ic);
                    if r.handled || r.request_focus {
                        self.held = Some(i);
                        self.focus = Some(Focus::Message(i));
                        return EventResponse {
                            request_focus: true,
                            handled: true,
                            needs_repaint: true,
                            ..r
                        };
                    }
                }
                if self.bounds.contains_half_open(pos) {
                    self.focus = None;
                    return EventResponse {
                        request_focus: true,
                        ..repaint
                    };
                }
                return EventResponse {
                    release_focus: ctx.is_focused(self.id),
                    needs_repaint: ctx.is_focused(self.id),
                    ..EventResponse::IGNORED
                };
            }
            Event::PointerUp {
                pos,
                button: MouseButton::Left,
                ..
            } => {
                self.held = None;
                if std::mem::take(&mut self.jump_pressed) {
                    if self.jump.contains_half_open(pos) {
                        self.scroll_to_bottom();
                    }
                    return repaint;
                }
                let mut resp = EventResponse::IGNORED;
                for k in 0..self.visible.len() {
                    let i = self.visible[k].0;
                    let ic = self.item_ctx(ctx, i);
                    resp = resp.merge(self.items[i].handle_event(e, &ic));
                }
                return resp;
            }
            Event::FocusLost => {
                self.held = None;
                self.focus = None;
                self.jump_hover = false;
                self.jump_pressed = false;
                let mut resp = EventResponse {
                    needs_repaint: true,
                    ..EventResponse::IGNORED
                };
                for k in 0..self.visible.len() {
                    let i = self.visible[k].0;
                    resp = resp.merge(self.items[i].handle_event(e, ctx));
                }
                return resp;
            }
            Event::KeyDown { key, modifiers, .. } if ctx.is_focused(self.id) => {
                return self.key(key, modifiers.shift, e, ctx);
            }
            _ => {}
        }
        // Remaining events (ticks, IME, text) go to the focused message.
        if let Some(Focus::Message(i)) = self.focus {
            if i < self.items.len() {
                let ic = self.item_ctx(ctx, i);
                return self.items[i].handle_event(e, &ic);
            }
        }
        EventResponse::IGNORED
    }
    fn handle_accessibility_action(
        &mut self,
        target: WidgetId,
        action: &AccessAction,
        ctx: &UiContext<'_>,
    ) -> EventResponse {
        if target == self.jump_id {
            return match action {
                AccessAction::Press => {
                    self.scroll_to_bottom();
                    EventResponse::HANDLED_REPAINT
                }
                AccessAction::Focus => {
                    self.focus = Some(Focus::Jump);
                    EventResponse {
                        request_focus: true,
                        ..EventResponse::HANDLED_REPAINT
                    }
                }
                _ => EventResponse::IGNORED,
            };
        }
        for i in (0..self.items.len()).rev() {
            let ic = self.item_ctx(ctx, i);
            let r = self.items[i].handle_accessibility_action(target, action, &ic);
            if r.handled || r.needs_repaint || r.request_focus {
                if r.request_focus {
                    self.focus = Some(Focus::Message(i));
                }
                return r;
            }
        }
        if target == self.id && matches!(action, AccessAction::ScrollIntoView) {
            return EventResponse::IGNORED;
        }
        crate::widget::keyboard_action(self, target, action, ctx)
    }
}

impl Conversation {
    fn key(&mut self, key: Key, back: bool, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        let repaint = EventResponse {
            request_focus: true,
            ..EventResponse::HANDLED_REPAINT
        };
        if key == Key::Tab {
            return self.tab(back, e, ctx);
        }
        match self.focus {
            Some(Focus::Message(i)) if i < self.items.len() => {
                let ic = self.item_ctx(ctx, i);
                let r = self.items[i].handle_event(e, &ic);
                if r.handled {
                    return r;
                }
                if key == Key::Escape {
                    self.focus = None;
                    return repaint;
                }
            }
            Some(Focus::Jump) => {
                if matches!(key, Key::Enter | Key::Character(' ')) {
                    self.scroll_to_bottom();
                    return repaint;
                }
            }
            _ => {}
        }
        let page = self.bounds.height - ctx.theme.spacing.s8;
        let step = ctx.theme.spacing.s8;
        let moved = match key {
            Key::ArrowUp => self.scroll_by(-step),
            Key::ArrowDown => self.scroll_by(step),
            Key::PageUp => self.scroll_by(-page),
            Key::PageDown => self.scroll_by(page),
            Key::Home => self.scroll_by(-self.max_offset),
            Key::End => {
                self.scroll_to_bottom();
                true
            }
            _ => return EventResponse::IGNORED,
        };
        if moved {
            repaint
        } else {
            EventResponse {
                handled: true,
                ..EventResponse::IGNORED
            }
        }
    }
    fn tab(&mut self, back: bool, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        let repaint = EventResponse {
            request_focus: true,
            ..EventResponse::HANDLED_REPAINT
        };
        let cur = match self.focus {
            Some(Focus::Message(i)) if i < self.items.len() => {
                let ic = self.item_ctx(ctx, i);
                let r = self.items[i].handle_event(e, &ic);
                if r.handled {
                    return r;
                }
                Some(i)
            }
            Some(Focus::Jump) => {
                if back {
                    self.focus = self.focusable_after(None, true).map(Focus::Message);
                    if let Some(Focus::Message(i)) = self.focus {
                        self.items[i].focus_edge(false);
                        self.reveal(i, ctx);
                    }
                    return if self.focus.is_some() {
                        repaint
                    } else {
                        EventResponse::IGNORED
                    };
                }
                self.focus = None;
                return EventResponse::IGNORED;
            }
            _ => None,
        };
        if let Some(next) = self.focusable_after(cur, back) {
            self.items[next].focus_edge(!back);
            self.focus = Some(Focus::Message(next));
            self.reveal(next, ctx);
            return repaint;
        }
        if !back && !self.jump.is_empty() {
            self.focus = Some(Focus::Jump);
            return repaint;
        }
        self.focus = None;
        EventResponse::IGNORED
    }
}
