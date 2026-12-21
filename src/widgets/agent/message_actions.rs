//! Hover/focus-revealed action toolbar for a chat message.

use super::chat_kit::{Pop, Targets, gap, icon_in, part_action, state_fill, text_in, text_w};
use crate::clipboard::{Clipboard, SystemClipboard};
use crate::widget::keyboard_action;
use crate::{
    AccessAction, AccessRole, Canvas, Constraints, CornerRadii, Event, EventResponse, FontWeight,
    IconName, Insets, Key, LayerKind, LayoutNode, OverlapPolicy, Point, Rect, Semantics, Size,
    Tooltip, UiContext, Widget, WidgetId, WidgetRole, overlay::AnchorPlacement,
};
use std::{cell::RefCell, collections::VecDeque, rc::Rc};

/// A button in the toolbar.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MessageAction {
    /// Copy the message text.
    Copy,
    /// Regenerate the response.
    Regenerate,
    /// Edit the message.
    Edit,
    /// Mark the response as good (exclusive with [`Self::Dislike`]).
    Like,
    /// Mark the response as bad (exclusive with [`Self::Like`]).
    Dislike,
    /// Open the reactions picker (needs [`MessageActions::with_reactions`]).
    React,
}

/// Exclusive feedback rating.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Rating {
    /// Good response.
    Positive,
    /// Bad response.
    Negative,
}

/// Something the user did in the toolbar.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MessageActionEvent {
    /// Text was copied to the clipboard.
    Copy,
    /// Regenerate was requested.
    Regenerate,
    /// Edit was requested.
    Edit,
    /// The rating changed (`None` = cleared).
    Rate(Option<Rating>),
    /// Reaction `n` was picked.
    React(usize),
    /// Switch to the previous branch.
    PreviousBranch,
    /// Switch to the next branch.
    NextBranch,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Part {
    Action(MessageAction),
    Prev,
    Next,
}

impl MessageAction {
    fn label(self) -> &'static str {
        match self {
            Self::Copy => "Copy message",
            Self::Regenerate => "Regenerate response",
            Self::Edit => "Edit message",
            Self::Like => "Good response",
            Self::Dislike => "Bad response",
            Self::React => "Add reaction",
        }
    }
    fn icon(self) -> IconName {
        match self {
            Self::Copy => IconName::Copy,
            Self::Regenerate => IconName::Refresh,
            Self::Edit => IconName::Edit,
            Self::Like => IconName::ArrowUp,
            Self::Dislike => IconName::ArrowDown,
            Self::React => IconName::Plus,
        }
    }
    fn key(self) -> Option<(char, bool)> {
        match self {
            Self::Copy => Some(('c', true)),
            Self::Regenerate => Some(('r', false)),
            Self::Edit => Some(('e', false)),
            _ => None,
        }
    }
    fn shortcut(self) -> Option<String> {
        let (k, shift) = self.key()?;
        let prefix = if cfg!(target_os = "macos") {
            if shift { "⌘⇧" } else { "⌘" }
        } else if shift {
            "Ctrl+Shift+"
        } else {
            "Ctrl+"
        };
        Some(format!("{prefix}{}", k.to_ascii_uppercase()))
    }
}

/// Copy / regenerate / edit / rate / react toolbar with optional branch navigation.
///
/// On desktop the toolbar is only drawn while its owner is hovered or focused
/// ([`Self::set_revealed`]); compact layouts always show it.
pub struct MessageActions {
    id: WidgetId,
    bounds: Rect,
    kinds: Vec<Part>,
    actions: Vec<MessageAction>,
    targets: Targets,
    tooltips: Vec<Tooltip>,
    tip_texts: Vec<String>,
    label_rect: Rect,
    rating: Option<Rating>,
    copied: bool,
    copy_text: String,
    clipboard: Rc<RefCell<dyn Clipboard>>,
    branch: Option<(usize, usize)>,
    reactions: Vec<String>,
    chosen: Option<usize>,
    pop: Pop,
    pop_targets: Targets,
    events: VecDeque<MessageActionEvent>,
    revealed: bool,
    viewport: Option<Rect>,
}

impl std::fmt::Debug for MessageActions {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MessageActions")
            .field("actions", &self.actions)
            .field("rating", &self.rating)
            .finish()
    }
}

impl MessageActions {
    /// Creates a toolbar with the given actions in order.
    #[must_use]
    pub fn new(actions: impl IntoIterator<Item = MessageAction>) -> Self {
        Self {
            id: WidgetId::next(),
            bounds: Rect::ZERO,
            kinds: Vec::new(),
            actions: actions.into_iter().collect(),
            targets: Targets::default(),
            tooltips: Vec::new(),
            tip_texts: Vec::new(),
            label_rect: Rect::ZERO,
            rating: None,
            copied: false,
            copy_text: String::new(),
            clipboard: Rc::new(RefCell::new(SystemClipboard::new())),
            branch: None,
            reactions: Vec::new(),
            chosen: None,
            pop: Pop::new(),
            pop_targets: Targets::default(),
            events: VecDeque::new(),
            revealed: false,
            viewport: None,
        }
    }
    /// Copy, regenerate, good and bad response.
    #[must_use]
    pub fn standard() -> Self {
        Self::new([
            MessageAction::Copy,
            MessageAction::Regenerate,
            MessageAction::Like,
            MessageAction::Dislike,
        ])
    }
    /// Sets the text written by Copy.
    #[must_use]
    pub fn with_copy_text(mut self, text: impl Into<String>) -> Self {
        self.copy_text = text.into();
        self
    }
    /// Updates the text written by Copy.
    pub fn set_copy_text(&mut self, text: &str) {
        if self.copy_text != text {
            self.copy_text = text.to_string();
        }
    }
    /// Replaces the system clipboard.
    #[must_use]
    pub fn with_clipboard(mut self, clipboard: impl Clipboard + 'static) -> Self {
        self.clipboard = Rc::new(RefCell::new(clipboard));
        self
    }
    /// Shows `< current/total >` navigation (`current` is 1-based).
    #[must_use]
    pub fn with_branches(mut self, current: usize, total: usize) -> Self {
        self.set_branches(current, total);
        self
    }
    /// Updates branch navigation.
    pub fn set_branches(&mut self, current: usize, total: usize) {
        self.branch = (total > 1).then(|| (current.clamp(1, total), total));
    }
    /// Reaction labels offered by [`MessageAction::React`].
    #[must_use]
    pub fn with_reactions(
        mut self,
        reactions: impl IntoIterator<Item = impl Into<String>>,
    ) -> Self {
        self.reactions = reactions.into_iter().map(Into::into).collect();
        self
    }
    /// Shares a layer stack so the picker dismisses with the rest of the app's overlays.
    #[must_use]
    pub fn with_layers(mut self, stack: Rc<RefCell<crate::LayerStack>>) -> Self {
        self.pop.bind(stack);
        self
    }
    /// Constrains tooltips and the picker to `viewport`.
    pub fn set_viewport(&mut self, viewport: Rect) {
        self.viewport = Some(viewport);
        for t in &mut self.tooltips {
            t.set_viewport(viewport);
        }
    }
    /// Shows or hides the toolbar on desktop (set while the owner is hovered).
    pub fn set_revealed(&mut self, revealed: bool) {
        self.revealed = revealed;
    }
    /// Sets the current rating programmatically.
    pub fn set_rating(&mut self, rating: Option<Rating>) {
        self.rating = rating;
    }
    /// The current rating.
    #[must_use]
    pub fn rating(&self) -> Option<Rating> {
        self.rating
    }
    /// The picked reaction, if any.
    #[must_use]
    pub fn reaction(&self) -> Option<usize> {
        self.chosen
    }
    /// Whether the reactions picker is open.
    #[must_use]
    pub fn is_picker_open(&self) -> bool {
        self.pop.is_open()
    }
    /// Pops the oldest unconsumed event.
    pub fn take_event(&mut self) -> Option<MessageActionEvent> {
        self.events.pop_front()
    }
    /// Moves keyboard focus to the first or last button (used when entering from outside).
    pub fn focus_edge(&mut self, first: bool) {
        self.targets.focus_edge(first);
    }
    /// Whether any button is reachable by keyboard.
    #[must_use]
    pub fn is_focusable(&self) -> bool {
        !self.actions.is_empty() || self.branch.is_some()
    }
    /// Bounds from the last layout.
    #[must_use]
    pub fn bounds(&self) -> Rect {
        self.bounds
    }

    fn side(ctx: &UiContext<'_>) -> f32 {
        ctx.control_height()
    }
    fn parts(&self) -> Vec<Part> {
        let mut v = Vec::new();
        if self.branch.is_some() {
            v.push(Part::Prev);
            v.push(Part::Next);
        }
        for &a in &self.actions {
            if a != MessageAction::React || !self.reactions.is_empty() {
                v.push(Part::Action(a));
            }
        }
        v
    }
    fn branch_label(&self) -> String {
        self.branch
            .map_or_else(String::new, |(c, t)| format!("{c}/{t}"))
    }
    fn shown(&self, ctx: &UiContext<'_>) -> bool {
        ctx.compact
            || self.revealed
            || ctx.is_focused(self.id)
            || self.pop.is_open()
            || self.targets.hover.is_some()
    }
    fn part_enabled(&self, p: Part) -> bool {
        match (p, self.branch) {
            (Part::Prev, Some((c, _))) => c > 1,
            (Part::Next, Some((c, t))) => c < t,
            _ => true,
        }
    }
    fn part_name(&self, p: Part) -> String {
        match p {
            Part::Prev => "Previous version".into(),
            Part::Next => "Next version".into(),
            Part::Action(a) => a.label().into(),
        }
    }
    fn part_icon(&self, p: Part) -> IconName {
        match p {
            Part::Prev => IconName::ChevronLeft,
            Part::Next => IconName::ChevronRight,
            Part::Action(MessageAction::Copy) if self.copied => IconName::Check,
            Part::Action(a) => a.icon(),
        }
    }
    fn selected(&self, p: Part) -> bool {
        match p {
            Part::Action(MessageAction::Like) => self.rating == Some(Rating::Positive),
            Part::Action(MessageAction::Dislike) => self.rating == Some(Rating::Negative),
            Part::Action(MessageAction::React) => self.chosen.is_some() || self.pop.is_open(),
            _ => false,
        }
    }

    /// Queues a command unless it is already waiting for the host.
    fn push_once(&mut self, event: MessageActionEvent) {
        if !self.events.contains(&event) {
            self.events.push_back(event);
        }
    }

    fn activate(&mut self, i: usize, ctx: &UiContext<'_>) {
        let Some(&part) = self.kinds.get(i) else {
            return;
        };
        match part {
            Part::Prev => self.events.push_back(MessageActionEvent::PreviousBranch),
            Part::Next => self.events.push_back(MessageActionEvent::NextBranch),
            Part::Action(MessageAction::Copy) => {
                let ok = self
                    .clipboard
                    .borrow_mut()
                    .write_text(&self.copy_text)
                    .is_ok();
                self.copied = ok;
                // Only a copy that happened is reported as one.
                if ok {
                    self.events.push_back(MessageActionEvent::Copy);
                }
            }
            Part::Action(MessageAction::Regenerate) => {
                self.push_once(MessageActionEvent::Regenerate);
            }
            Part::Action(MessageAction::Edit) => {
                self.push_once(MessageActionEvent::Edit);
            }
            Part::Action(a @ (MessageAction::Like | MessageAction::Dislike)) => {
                let want = if a == MessageAction::Like {
                    Rating::Positive
                } else {
                    Rating::Negative
                };
                self.rating = if self.rating == Some(want) {
                    None
                } else {
                    Some(want)
                };
                self.events.push_back(MessageActionEvent::Rate(self.rating));
            }
            Part::Action(MessageAction::React) => {
                if self.pop.is_open() {
                    self.pop.close();
                } else {
                    self.open_picker(i, ctx);
                    self.pop_targets.active = Some(0);
                }
            }
        }
    }

    fn picker(&self, origin: Point, width: f32, ctx: &UiContext<'_>) -> (Vec<Rect>, Size) {
        let s = ctx.theme.spacing;
        let side = Self::side(ctx);
        let widths = self.reactions.iter().map(|r| {
            (text_w(r, ctx.theme.type_scale.label, FontWeight::Medium) + 2. * s.s3).max(side)
        });
        let (rects, size) = super::kit::flow(
            Point::new(origin.x + s.s2, origin.y + s.s2),
            width - 2. * s.s2,
            side,
            gap(ctx),
            widths,
        );
        (
            rects,
            Size::new(size.width + 2. * s.s2, size.height + 2. * s.s2),
        )
    }

    fn picker_size(&self, ctx: &UiContext<'_>) -> Size {
        let margin = ctx.theme.spacing.s2;
        let width = self
            .viewport
            .map_or(self.bounds.width, |r| r.width - 2. * margin);
        self.picker(Point::ZERO, width, ctx).1
    }
    fn open_picker(&mut self, part: usize, ctx: &UiContext<'_>) {
        let anchor = self.targets.rects[part];
        let size = self.picker_size(ctx);
        let r = self.pop.open(
            anchor,
            size,
            self.viewport,
            AnchorPlacement::TopStart,
            LayerKind::Popover,
            ctx,
        );
        self.layout_picker(r, ctx);
    }
    fn layout_picker(&mut self, r: Rect, ctx: &UiContext<'_>) {
        let (rects, _) = self.picker(Point::new(r.x, r.y), r.width, ctx);
        let n = rects.len();
        self.pop_targets.set(rects, vec![true; n]);
    }

    // Previous, counter and Next form one unit, even across line breaks.
    fn toolbar(&self, r: Rect, parts: &[Part], ctx: &UiContext<'_>) -> (Vec<Rect>, Rect, Size) {
        let side = Self::side(ctx);
        let g = gap(ctx);
        let controls = parts.iter().filter_map(|part| match part {
            Part::Prev => Some(
                2. * (side + g)
                    + text_w(
                        &self.branch_label(),
                        ctx.theme.type_scale.label,
                        FontWeight::Medium,
                    )
                    + ctx.theme.spacing.s3,
            ),
            Part::Next => None,
            _ => Some(side),
        });
        let (mut rects, mut size) =
            super::kit::flow(Point::new(r.x, r.y), r.width, side, g, controls);
        // A version switcher and the message commands are separate groups.
        // Keep the commands together if they fit on their own row.
        if self.branch.is_some() && size.height > side {
            let width = (rects.len() - 1) as f32 * (side + g) - g;
            if width <= r.width {
                for (index, button) in rects[1..].iter_mut().enumerate() {
                    button.x = r.x + index as f32 * (side + g);
                    button.y = r.y + side + g;
                }
                size.width = width.max(rects[0].width);
            }
        }
        let center = (r.height - size.height).max(0.) * 0.5;
        for rect in &mut rects {
            rect.y += center;
        }
        let mut label = Rect::ZERO;
        if self.branch.is_some() {
            let group = rects[0];
            rects[0].width = side;
            let w = (group.width - 2. * (side + g)).max(0.);
            label = Rect::new(group.x + side + g, group.y, w, side);
            rects.insert(1, Rect::new(group.right() - side, group.y, side, side));
        }
        (rects, label, size)
    }
}

impl Widget for MessageActions {
    fn id(&self) -> WidgetId {
        self.id
    }
    fn measure(&self, c: Constraints, ctx: &UiContext<'_>) -> Size {
        c.constrain(
            self.toolbar(Rect::new(0., 0., c.max_width, 0.), &self.parts(), ctx)
                .2,
        )
    }
    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        self.bounds = r;
        let t = ctx.theme;
        let p = &t.palette;
        let parts = self.parts();
        let (rects, label_rect, _) = self.toolbar(r, &parts, ctx);
        let enabled: Vec<bool> = parts.iter().map(|&q| self.part_enabled(q)).collect();
        self.kinds = parts;
        self.targets.set(rects, enabled);
        self.tooltips.truncate(self.kinds.len());
        self.tip_texts.truncate(self.kinds.len());
        for (i, &k) in self.kinds.iter().enumerate() {
            let text = match k {
                Part::Action(a) => match a.shortcut() {
                    Some(s) => format!("{}  {s}", a.label()),
                    None => a.label().to_string(),
                },
                other => self.part_name(other),
            };
            let target = self.targets.ids[i];
            if self.tip_texts.get(i) != Some(&text) || self.tooltips.len() <= i {
                let mut tip = Tooltip::new(text.clone()).with_target(target);
                if let Some(v) = self.viewport {
                    tip.set_viewport(v);
                }
                if i < self.tooltips.len() {
                    self.tooltips[i] = tip;
                    self.tip_texts[i] = text;
                } else {
                    self.tooltips.push(tip);
                    self.tip_texts.push(text);
                }
            }
        }
        self.label_rect = label_rect;
        let shown = self.shown(ctx);
        let tctx = UiContext {
            focused: self.targets.focused_id(self.id, ctx),
            ..*ctx
        };
        let mut children = Vec::new();
        for i in 0..self.kinds.len() {
            let k = self.kinds[i];
            let rect = self.targets.rects[i];
            let fill = state_fill(
                ctx,
                self.targets.hover == Some(i),
                self.targets.pressed == Some(i),
                self.selected(k),
            );
            let bg = if fill.a == 0 { p.bg } else { fill };
            let ink = if self.targets.enabled[i] {
                p.text
            } else {
                p.muted
            };
            let mut sem = Semantics::new(AccessRole::Button)
                .named(self.part_name(k))
                .disabled(!self.targets.enabled[i]);
            if let Part::Action(a) = k {
                if let Some(s) = a.shortcut() {
                    sem = sem.with_shortcut(s);
                }
                if matches!(a, MessageAction::Like | MessageAction::Dislike) {
                    sem = sem.pressed(self.selected(k));
                }
                if a == MessageAction::React {
                    sem = sem.expanded(self.pop.is_open());
                }
            }
            sem.states.hidden = !shown;
            let mut n = LayoutNode::new(
                self.targets.ids[i],
                self.part_name(k),
                WidgetRole::Control,
                rect,
            )
            .with_semantics(sem)
            .with_interactive(shown && self.targets.enabled[i]);
            if shown && self.targets.enabled[i] {
                n = n.with_contrast(ink, bg, true);
            }
            children.push(n);
            let tnode = self.tooltips[i].layout(rect, &tctx);
            children.push(tnode);
        }
        if self.branch.is_some() && !label_rect.is_empty() {
            let mut sem = Semantics::new(AccessRole::StaticText).named(self.branch_label());
            sem.states.hidden = !shown;
            let mut n = LayoutNode::new(self.id, self.branch_label(), WidgetRole::Text, label_rect)
                .with_semantics(sem);
            if shown {
                n = n.with_contrast(p.muted, p.bg, false);
            }
            children.push(n);
        }
        if let Some(pr) = self.pop.rect() {
            let part = self
                .kinds
                .iter()
                .position(|k| *k == Part::Action(MessageAction::React));
            if let Some(i) = part {
                let size = self.picker_size(ctx);
                let anchor = self.targets.rects[i];
                let rect = self.pop.open(
                    anchor,
                    size,
                    self.viewport,
                    AnchorPlacement::TopStart,
                    LayerKind::Popover,
                    ctx,
                );
                self.layout_picker(rect, ctx);
                let _ = pr;
                let items = (0..self.reactions.len())
                    .map(|j| {
                        let fill = state_fill(
                            ctx,
                            self.pop_targets.hover == Some(j),
                            self.pop_targets.pressed == Some(j),
                            self.chosen == Some(j),
                        );
                        let bg = if fill.a == 0 { p.surface_overlay } else { fill };
                        LayoutNode::new(
                            self.pop_targets.ids[j],
                            &self.reactions[j],
                            WidgetRole::Control,
                            self.pop_targets.rects[j],
                        )
                        .with_semantics(
                            Semantics::new(AccessRole::MenuItem)
                                .named(self.reactions[j].clone())
                                .selected(self.chosen == Some(j)),
                        )
                        .with_contrast(p.text, bg, false)
                    })
                    .collect();
                children.push(
                    LayoutNode::new(self.pop.id(), "Reactions", WidgetRole::Overlay, rect)
                        .with_semantics(Semantics::new(AccessRole::Menu).named("Reactions"))
                        .with_children(items),
                );
            }
        }
        LayoutNode::new(self.id, "MessageActions", WidgetRole::Container, r)
            .with_semantics(Semantics::new(AccessRole::Toolbar).named("Message actions"))
            .with_overlap_policy(OverlapPolicy::AllowIntentional)
            .with_children(children)
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        let p = &t.palette;
        if !self.shown(ctx) {
            return;
        }
        let radii = CornerRadii::all(t.radii.md);
        for (i, &k) in self.kinds.iter().enumerate() {
            let rect = self.targets.rects[i];
            let selected = self.selected(k);
            let fill = state_fill(
                ctx,
                self.targets.hover == Some(i),
                self.targets.pressed == Some(i),
                selected,
            );
            if fill.a != 0 {
                c.fill_rounded_rect(rect, radii, fill);
            }
            if selected {
                c.stroke_rounded_rect(rect, radii, t.border_width(), p.border_strong);
            }
            let ink = if !self.targets.enabled[i] {
                p.muted
            } else if selected {
                p.accent_ink
            } else {
                p.text
            };
            icon_in(c, rect, self.part_icon(k), ink, ctx);
            self.targets.ring(c, i, radii, self.id, ctx);
        }
        if self.branch.is_some() && !self.label_rect.is_empty() {
            text_in(
                c,
                self.label_rect,
                &self.branch_label(),
                t.type_scale.label,
                FontWeight::Medium,
                p.muted,
                true,
            );
        }
        if !ctx.compact {
            let tctx = UiContext {
                focused: self.targets.focused_id(self.id, ctx),
                ..*ctx
            };
            for tip in &self.tooltips {
                tip.paint(c, &tctx);
            }
        }
        if let Some(r) = self.pop.rect() {
            self.pop.paint_surface(c, ctx);
            let size = t.type_scale.label;
            let inner = radii.inner(0.);
            for j in 0..self.reactions.len() {
                let rect = self.pop_targets.rects[j];
                let fill = state_fill(
                    ctx,
                    self.pop_targets.hover == Some(j),
                    self.pop_targets.pressed == Some(j),
                    self.chosen == Some(j),
                );
                if fill.a != 0 {
                    c.fill_rounded_rect(rect, inner, fill);
                }
                text_in(
                    c,
                    rect.inset(Insets::symmetric(t.spacing.s2, 0.)),
                    &self.reactions[j],
                    size,
                    FontWeight::Medium,
                    p.text,
                    true,
                );
                self.pop_targets.ring(c, j, inner, self.id, ctx);
            }
            let _ = r;
        }
    }
    fn handle_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        let mut resp = EventResponse::IGNORED;
        // Tooltips follow pointer and keyboard focus.
        let tctx = UiContext {
            focused: self.targets.focused_id(self.id, ctx),
            ..*ctx
        };
        if self.shown(ctx) {
            for tip in &mut self.tooltips {
                resp = resp.merge(tip.handle_event(e, &tctx));
            }
        }
        if self.pop.is_open() {
            if let Some(r) = self.pop.dismissal(e) {
                self.pop_targets.clear_focus();
                if matches!(e, Event::KeyDown { .. }) || r.handled {
                    return resp.merge(r);
                }
                resp = resp.merge(r);
            } else {
                let (r, act) = self.pop_targets.handle(e, self.id, ctx, true);
                if let Some(j) = act {
                    self.chosen = Some(j);
                    self.events.push_back(MessageActionEvent::React(j));
                    self.pop.close();
                    self.pop_targets.clear_focus();
                    return resp.merge(EventResponse::HANDLED_REPAINT);
                }
                if r.handled {
                    return resp.merge(r);
                }
                if matches!(e, Event::KeyDown { key: Key::Tab, .. }) {
                    self.pop.close();
                    return resp.merge(EventResponse::HANDLED_REPAINT);
                }
            }
        }
        if let Event::KeyDown {
            key: Key::Character(ch),
            modifiers,
            ..
        } = e
        {
            if ctx.is_focused(self.id) && modifiers.primary() {
                let want = ch.to_ascii_lowercase();
                let hit = self.kinds.iter().position(|k| match k {
                    Part::Action(a) => a
                        .key()
                        .is_some_and(|(k, shift)| k == want && shift == modifiers.shift),
                    _ => false,
                });
                if let Some(i) = hit {
                    self.activate(i, ctx);
                    return resp.merge(EventResponse::HANDLED_REPAINT);
                }
            }
        }
        if matches!(
            e,
            Event::PointerMove(_) | Event::PointerDown { .. } | Event::PointerUp { .. }
        ) && !self.shown(ctx)
        {
            return resp;
        }
        let was_hover = self.targets.hover;
        let (r, act) = self.targets.handle(e, self.id, ctx, true);
        if was_hover != self.targets.hover || matches!(e, Event::FocusLost) {
            self.copied = false;
        }
        if let Some(i) = act {
            self.activate(i, ctx);
        }
        resp.merge(r)
    }
    fn handle_accessibility_action(
        &mut self,
        target: WidgetId,
        action: &AccessAction,
        ctx: &UiContext<'_>,
    ) -> EventResponse {
        if let Some(i) = self.targets.index_of(target) {
            let center = self.targets.rects[i].center();
            if matches!(action, AccessAction::Focus) {
                self.targets.active = Some(i);
            }
            return part_action(self, center, action, ctx);
        }
        if let Some(j) = self.pop_targets.index_of(target) {
            if matches!(action, AccessAction::Press) {
                self.chosen = Some(j);
                self.events.push_back(MessageActionEvent::React(j));
                self.pop.close();
                return EventResponse::HANDLED_REPAINT;
            }
        }
        keyboard_action(self, target, action, ctx)
    }
}
