//! A single chat message: user, assistant, system or error.

use super::chat_kit::{child_ctx, icon_in, text_in, text_w};
use super::file_tree::short_name;
use super::message_actions::{MessageActionEvent, MessageActions};
use super::streaming_text::StreamingText;
use crate::{
    AccessRole, Avatar, AvatarSize, Canvas, Constraints, CornerRadii, Event, EventResponse,
    FontWeight, IconName, Insets, Key, LayoutNode, OverlapPolicy, Rect, Semantics, Size, Text,
    UiContext, Widget, WidgetId, WidgetRole, font, untrusted::display_text,
};

/// Who a message is from and how it is presented.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MessageRole {
    /// The person typing: right-aligned bubble.
    User,
    /// The model: full-width Markdown with optional avatar.
    Assistant,
    /// A centered notice.
    System,
    /// A failure, shown with an icon and label (never color alone).
    Error,
}

impl MessageRole {
    fn name(self) -> &'static str {
        match self {
            Self::User => "User message",
            Self::Assistant => "Assistant message",
            Self::System => "System message",
            Self::Error => "Error message",
        }
    }
}

enum Body {
    Stream(Box<StreamingText>),
    Plain(Box<Text>, String),
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Focus {
    None,
    Body,
    Actions,
}

#[derive(Default)]
struct Plan {
    height: f32,
    avatar: Rect,
    header: Rect,
    bubble: Rect,
    body: Rect,
    attachments: Vec<(Rect, String)>,
    actions: Rect,
}

fn shift(r: Rect, dx: f32, dy: f32) -> Rect {
    Rect::new(r.x + dx, r.y + dy, r.width, r.height)
}

/// One transcript entry. Build with [`Message::user`], [`Message::assistant`], ...
pub struct Message {
    id: WidgetId,
    role: MessageRole,
    author: Option<String>,
    timestamp: Option<String>,
    avatar: Option<Avatar>,
    body: Body,
    attachments: Vec<String>,
    actions: Option<MessageActions>,
    bounds: Rect,
    plan: Plan,
    hovered: bool,
    focus: Focus,
    /// Tokens arrived since the toolbar was last given the text to copy.
    copy_stale: bool,
}

impl std::fmt::Debug for Message {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Message")
            .field("role", &self.role)
            .field("author", &self.author)
            .finish()
    }
}

impl Message {
    fn new(role: MessageRole, text: impl Into<String>) -> Self {
        let text = text.into();
        let body = if role == MessageRole::Assistant {
            Body::Stream(Box::new(StreamingText::new(text)))
        } else {
            let mut label = Text::new(text.clone());
            if matches!(role, MessageRole::System | MessageRole::User) {
                label = label.center_single_line();
            }
            Body::Plain(Box::new(label), text)
        };
        Self {
            id: WidgetId::next(),
            role,
            author: None,
            timestamp: None,
            avatar: None,
            body,
            attachments: Vec::new(),
            actions: None,
            bounds: Rect::ZERO,
            plan: Plan::default(),
            hovered: false,
            focus: Focus::None,
            copy_stale: false,
        }
    }
    /// A message typed by the user.
    #[must_use]
    pub fn user(text: impl Into<String>) -> Self {
        Self::new(MessageRole::User, text)
    }
    /// A model response rendered as Markdown.
    #[must_use]
    pub fn assistant(text: impl Into<String>) -> Self {
        Self::new(MessageRole::Assistant, text)
    }
    /// A centered system notice.
    #[must_use]
    pub fn system(text: impl Into<String>) -> Self {
        Self::new(MessageRole::System, text)
    }
    /// A failure message.
    #[must_use]
    pub fn error(text: impl Into<String>) -> Self {
        Self::new(MessageRole::Error, text)
    }
    /// An empty assistant message that is already streaming.
    #[must_use]
    pub fn assistant_streaming() -> Self {
        let mut m = Self::new(MessageRole::Assistant, "");
        m.body = Body::Stream(Box::new(StreamingText::streaming()));
        m
    }
    /// Sets the author name (also seeds the avatar).
    #[must_use]
    pub fn with_author(mut self, author: impl Into<String>) -> Self {
        self.author = Some(author.into());
        self
    }
    /// Sets a preformatted timestamp label such as `"10:42"`.
    #[must_use]
    pub fn with_timestamp(mut self, timestamp: impl Into<String>) -> Self {
        self.timestamp = Some(timestamp.into());
        self
    }
    /// Shows an avatar beside the message (needs [`Self::with_author`]).
    #[must_use]
    pub fn with_avatar(mut self, avatar: Avatar) -> Self {
        self.avatar = Some(avatar.with_size(AvatarSize::Md));
        self
    }
    /// Lists attachment file names under the body.
    #[must_use]
    pub fn with_attachments(mut self, names: impl IntoIterator<Item = impl Into<String>>) -> Self {
        self.attachments = names.into_iter().map(Into::into).collect();
        self
    }
    /// Adds a hover/focus action toolbar.
    #[must_use]
    pub fn with_actions(mut self, mut actions: MessageActions) -> Self {
        actions.set_copy_text(self.text());
        self.actions = Some(actions);
        self
    }
    /// The message role.
    #[must_use]
    pub fn role(&self) -> MessageRole {
        self.role
    }
    /// The message text.
    #[must_use]
    pub fn text(&self) -> &str {
        match &self.body {
            Body::Stream(s) => s.text(),
            Body::Plain(_, t) => t,
        }
    }
    /// Appends a token to an assistant message and keeps it in the streaming state.
    pub fn push_token(&mut self, token: &str) {
        if let Body::Stream(s) = &mut self.body {
            s.push(token);
            self.copy_stale = true;
        }
    }
    /// Completes a streaming assistant message.
    pub fn finish_stream(&mut self) {
        if let Body::Stream(s) = &mut self.body {
            s.finish();
        }
        self.copy_stale = true;
        self.refresh_copy();
    }
    /// Hands the toolbar the text as it reads now.
    fn refresh_copy(&mut self) {
        if !std::mem::take(&mut self.copy_stale) {
            return;
        }
        if let (Some(a), Body::Stream(s)) = (&mut self.actions, &self.body) {
            a.set_copy_text(s.text());
        }
    }
    /// Whether the response is still streaming.
    #[must_use]
    pub fn is_streaming(&self) -> bool {
        matches!(&self.body, Body::Stream(s) if s.is_streaming())
    }
    /// Mutable access to the toolbar.
    pub fn actions_mut(&mut self) -> Option<&mut MessageActions> {
        self.refresh_copy();
        self.actions.as_mut()
    }
    /// Pops the oldest toolbar event.
    pub fn take_action(&mut self) -> Option<MessageActionEvent> {
        self.actions.as_mut()?.take_event()
    }
    /// Takes the link the user followed in an assistant response. The host decides whether to
    /// open it.
    pub fn take_activated_link(&mut self) -> Option<String> {
        match &mut self.body {
            Body::Stream(s) => s.take_activated_link(),
            Body::Plain(..) => None,
        }
    }
    /// Whether the keyboard can enter this message.
    #[must_use]
    pub fn is_focusable(&self) -> bool {
        self.has_links() || self.has_toolbar()
    }
    /// Moves keyboard focus to the first or last link or toolbar button.
    pub fn focus_edge(&mut self, first: bool) {
        if self.has_links() && (first || !self.has_toolbar()) {
            if let Body::Stream(s) = &mut self.body {
                s.focus_edge(first);
                self.focus = Focus::Body;
            }
        } else if let Some(a) = &mut self.actions {
            a.focus_edge(first);
            self.focus = Focus::Actions;
        }
    }
    fn has_links(&self) -> bool {
        matches!(&self.body, Body::Stream(s) if s.has_links())
    }
    fn has_toolbar(&self) -> bool {
        self.actions
            .as_ref()
            .is_some_and(MessageActions::is_focusable)
    }
    /// Whether the reaction picker is up; it reaches past the message's own bounds.
    pub(super) fn picker_open(&self) -> bool {
        self.actions
            .as_ref()
            .is_some_and(MessageActions::is_picker_open)
    }
    /// Last laid-out bounds.
    #[must_use]
    pub fn bounds(&self) -> Rect {
        self.bounds
    }

    fn header_text(&self) -> Option<(String, Option<String>)> {
        if self.role != MessageRole::Assistant && self.role != MessageRole::User {
            return None;
        }
        if self.author.is_none() && self.timestamp.is_none() {
            return None;
        }
        Some((
            self.author.clone().unwrap_or_default(),
            self.timestamp.clone(),
        ))
    }

    /// Height required at `width`; also refreshes the layout plan.
    pub fn fit(&mut self, width: f32, ctx: &UiContext<'_>) -> f32 {
        self.make_plan(width, ctx);
        self.plan.height
    }

    fn body_height(&mut self, width: f32, ctx: &UiContext<'_>) -> (f32, f32) {
        match &mut self.body {
            Body::Stream(s) => (s.fit(width, ctx), width),
            Body::Plain(t, _) => {
                let sz = t.measure(Constraints::loose(Size::new(width, f32::MAX)), ctx);
                (sz.height, sz.width)
            }
        }
    }

    fn make_plan(&mut self, w: f32, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        let s = t.spacing;
        let label_h = font::line_height(t.type_scale.label);
        let mut plan = Plan::default();
        let header = self.header_text().is_some();
        let pill_h = t.control_heights.sm;
        match self.role {
            MessageRole::Assistant => {
                let lead = if self.avatar.is_some() {
                    t.control_heights.md + s.s3
                } else {
                    0.
                };
                let cw = (w - lead).max(0.);
                let mut y = 0.;
                if self.avatar.is_some() {
                    plan.avatar = Rect::new(0., 0., t.control_heights.md, t.control_heights.md);
                }
                if header {
                    plan.header = Rect::new(lead, y, cw, label_h);
                    y += label_h + s.s1;
                }
                let (bh, _) = self.body_height(cw, ctx);
                plan.body = Rect::new(lead, y, cw, bh);
                y += bh;
                y = self.plan_attachments(&mut plan, lead, y, cw, pill_h, ctx);
                if let Some(actions) = &self.actions {
                    let a = actions.measure(Constraints::loose(Size::new(cw, f32::MAX)), ctx);
                    y += super::chat_kit::gap(ctx);
                    plan.actions = Rect::new(lead, y, a.width, a.height);
                    y += a.height;
                }
                plan.height = y.max(plan.avatar.height);
            }
            MessageRole::User => {
                let maxw = (w * 0.8).max(w.min(s.s8 * 8.));
                let (bh, tw) = self.body_height((maxw - 2. * s.s3).max(0.), ctx);
                let bw = (tw + 2. * s.s3).min(maxw);
                let x = w - bw;
                let mut y = 0.;
                if header {
                    plan.header = Rect::new(w - maxw, y, maxw, label_h);
                    y += label_h + s.s1;
                }
                plan.bubble = Rect::new(x, y, bw, bh + 2. * s.s2);
                plan.body = plan.bubble.inset(Insets::symmetric(s.s3, s.s2));
                y += plan.bubble.height;
                y = self.plan_attachments(&mut plan, w - maxw, y, maxw, pill_h, ctx);
                if let Some(actions) = &self.actions {
                    let a = actions.measure(Constraints::loose(Size::new(w, f32::MAX)), ctx);
                    y += super::chat_kit::gap(ctx);
                    let aw = a.width.min(w);
                    plan.actions = Rect::new(w - aw, y, aw, a.height);
                    y += a.height;
                }
                plan.height = y;
            }
            MessageRole::System => {
                let (bh, tw) = self.body_height((w - 2. * s.s3).max(0.), ctx);
                let bw = (tw + 2. * s.s3).min(w);
                plan.bubble = Rect::new((w - bw) * 0.5, 0., bw, bh + 2. * s.s1);
                plan.body = plan.bubble.inset(Insets::symmetric(s.s3, s.s1));
                plan.height = plan.bubble.height;
            }
            MessageRole::Error => {
                let lead = s.s3 + s.s5 + s.s2;
                let (bh, _) = self.body_height((w - lead - s.s3).max(0.), ctx);
                plan.header = Rect::new(lead, s.s3, w - lead - s.s3, label_h);
                plan.body = Rect::new(lead, s.s3 + label_h + s.s1, w - lead - s.s3, bh);
                plan.bubble = Rect::new(0., 0., w, plan.body.bottom() + s.s3);
                plan.height = plan.bubble.height;
            }
        }
        self.plan = plan;
    }

    fn plan_attachments(
        &self,
        plan: &mut Plan,
        x: f32,
        y: f32,
        width: f32,
        pill_h: f32,
        ctx: &UiContext<'_>,
    ) -> f32 {
        if self.attachments.is_empty() {
            return y;
        }
        let s = ctx.theme.spacing;
        let size = ctx.theme.type_scale.label;
        let top = y + s.s2;
        let mut cx = x;
        let n = self.attachments.len();
        let counter_width =
            |count| s.s2 * 2. + text_w(&format!("+{count}"), size, FontWeight::Medium);
        for (i, name) in self.attachments.iter().enumerate() {
            let pad = s.s2 + s.s4 + s.s1 + s.s2;
            let natural = pad + text_w(name, size, FontWeight::Medium);
            let left = n - i;
            let reserve = if left > 1 {
                s.s2 + counter_width(left - 1)
            } else {
                0.
            };
            let remaining = (x + width - cx).max(0.);
            let usable = remaining - reserve;
            if usable < pad + s.s4 || (i > 0 && natural > usable) {
                let w = counter_width(left).min(remaining);
                plan.attachments
                    .push((Rect::new(cx, top, w, pill_h), format!("+{left}")));
                break;
            }
            let w = natural.min(usable);
            plan.attachments
                .push((Rect::new(cx, top, w, pill_h), name.clone()));
            cx += w + s.s2;
        }
        if self.role == MessageRole::User {
            let end = plan.attachments.last().map_or(x, |(r, _)| r.right());
            for (rect, _) in &mut plan.attachments {
                rect.x += x + width - end;
            }
        }
        top + pill_h
    }

    fn child_focus(&self) -> Option<WidgetId> {
        match self.focus {
            Focus::Actions => self.actions.as_ref().map(Widget::id),
            Focus::Body => Some(self.body_id()),
            Focus::None => None,
        }
    }
    fn body_id(&self) -> WidgetId {
        match &self.body {
            Body::Stream(s) => s.id(),
            Body::Plain(t, _) => t.id(),
        }
    }
}

impl Widget for Message {
    fn id(&self) -> WidgetId {
        self.id
    }
    fn measure(&self, c: Constraints, _: &UiContext<'_>) -> Size {
        c.constrain(Size::new(c.max_width, self.plan.height))
    }
    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        self.make_plan(r.width, ctx);
        self.bounds = Rect::new(
            r.x,
            r.y,
            r.width,
            self.plan.height.min(r.height.max(self.plan.height)),
        );
        let (dx, dy) = (r.x, r.y);
        let t = ctx.theme;
        let p = &t.palette;
        let s = t.spacing;
        let fc = child_ctx(ctx, self.id, self.child_focus());
        if let Some(a) = &mut self.actions {
            a.set_revealed(self.hovered || self.focus == Focus::Actions);
        }
        let mut children = Vec::new();
        let plan = &self.plan;
        if let Some(av) = &mut self.avatar {
            children.push(av.layout(shift(plan.avatar, dx, dy), ctx));
        }
        if let Some((author, ts)) = self.header_text() {
            let label = match (author.is_empty(), &ts) {
                (false, Some(ts)) => format!("{author}  {ts}"),
                (false, None) => author,
                (true, Some(ts)) => ts.clone(),
                (true, None) => String::new(),
            };
            children.push(
                LayoutNode::new(
                    self.id.derived(0),
                    label.clone(),
                    WidgetRole::Text,
                    shift(plan.header, dx, dy),
                )
                .with_semantics(Semantics::new(AccessRole::StaticText).named(label))
                .with_contrast(p.muted, p.bg, false),
            );
        }
        let body_rect = shift(plan.body, dx, dy);
        children.push(match &mut self.body {
            Body::Stream(st) => st.layout(body_rect, &fc),
            Body::Plain(tx, _) => tx.layout(body_rect, &fc),
        });
        for (i, (rect, name)) in self.plan.attachments.iter().enumerate() {
            children.push(
                LayoutNode::new(
                    self.id.derived(i as u32 + 1),
                    name.clone(),
                    WidgetRole::Text,
                    shift(*rect, dx, dy),
                )
                .with_semantics(
                    Semantics::new(AccessRole::StaticText).named(format!("Attachment {name}")),
                )
                .with_contrast(p.text, p.surface_sunken, false),
            );
        }
        if let Some(a) = &mut self.actions {
            let ar = shift(self.plan.actions, dx, dy);
            children.push(a.layout(ar, &fc));
        }
        let role_sem = match self.role {
            MessageRole::Error => AccessRole::Alert,
            _ => AccessRole::Group,
        };
        LayoutNode::new(
            self.id,
            self.role.name(),
            WidgetRole::Container,
            self.bounds,
        )
        .with_semantics(Semantics::new(role_sem).named(self.role.name()))
        .with_overlap_policy(OverlapPolicy::AllowIntentional)
        .with_children(children)
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        let p = &t.palette;
        let s = t.spacing;
        let (dx, dy) = (self.bounds.x, self.bounds.y);
        let plan = &self.plan;
        let fc = child_ctx(ctx, self.id, self.child_focus());
        match self.role {
            MessageRole::User => {
                let r = shift(plan.bubble, dx, dy);
                c.fill_rounded_rect(r, CornerRadii::all(t.radii.xl), p.surface_raised);
                c.stroke_rounded_rect(r, CornerRadii::all(t.radii.xl), t.border_width(), p.border);
            }
            MessageRole::System => {
                let r = shift(plan.bubble, dx, dy);
                c.fill_rounded_rect(r, CornerRadii::all(t.radii.pill), p.surface_sunken);
            }
            MessageRole::Error => {
                let r = shift(plan.bubble, dx, dy);
                c.fill_rounded_rect(r, CornerRadii::all(t.radii.lg), p.surface_sunken);
                c.stroke_rounded_rect(
                    r,
                    CornerRadii::all(t.radii.lg),
                    t.focus_width * 0.75,
                    p.danger,
                );
                let h = shift(plan.header, dx, dy);
                icon_in(
                    c,
                    Rect::new(r.x + s.s3, h.y, s.s5, h.height),
                    IconName::AlertCircle,
                    p.danger,
                    ctx,
                );
                text_in(
                    c,
                    h,
                    "Error",
                    t.type_scale.label,
                    FontWeight::SemiBold,
                    p.text,
                    false,
                );
            }
            MessageRole::Assistant => {}
        }
        if let Some(av) = &self.avatar {
            av.paint(c, ctx);
        }
        if let Some((author, ts)) = self.header_text() {
            if self.role != MessageRole::Error {
                let h = shift(plan.header, dx, dy);
                let size = t.type_scale.label;
                let spacing = if !author.is_empty() && ts.is_some() {
                    s.s2
                } else {
                    0.
                };
                let time_width = ts
                    .as_ref()
                    .map_or(0., |time| text_w(time, size, FontWeight::Regular));
                let time_width = time_width.min(if author.is_empty() {
                    h.width
                } else {
                    h.width * 0.5
                });
                let author_width = text_w(&author, size, FontWeight::SemiBold)
                    .min((h.width - time_width - spacing).max(0.));
                let x = if self.role == MessageRole::User {
                    h.right() - time_width - spacing - author_width
                } else {
                    h.x
                };
                if !author.is_empty() {
                    text_in(
                        c,
                        Rect::new(x, h.y, author_width, h.height),
                        &author,
                        size,
                        FontWeight::SemiBold,
                        p.text,
                        false,
                    );
                }
                if let Some(time) = ts {
                    text_in(
                        c,
                        Rect::new(x + author_width + spacing, h.y, time_width, h.height),
                        &time,
                        size,
                        FontWeight::Regular,
                        p.muted,
                        false,
                    );
                }
            }
        }
        match &self.body {
            Body::Stream(st) => st.paint(c, &fc),
            Body::Plain(tx, _) => {
                let ink_scope = tx;
                ink_scope.paint(c, &fc);
            }
        }
        for (index, (rect, name)) in plan.attachments.iter().enumerate() {
            let r = shift(*rect, dx, dy);
            let radii = CornerRadii::all(t.radii.md);
            c.fill_rounded_rect(r, radii, p.surface_sunken);
            c.stroke_rounded_rect(r, radii, t.border_width(), p.border);
            let is_more = self.attachments.get(index) != Some(name);
            let mut x = r.x + s.s2;
            if !is_more {
                crate::widgets::icon::symbol(
                    c,
                    Rect::new(x, r.center().y - s.s2, s.s4, s.s4),
                    IconName::File,
                    p.muted,
                    ctx,
                );
                x += s.s4 + s.s1;
            }
            let width = (r.right() - s.s2 - x).max(0.);
            let shown = display_text(name);
            let short = short_name(&shown, width, t.type_scale.label);
            text_in(
                c,
                Rect::new(x, r.y, width, r.height),
                short.as_deref().unwrap_or(&shown),
                t.type_scale.label,
                FontWeight::Medium,
                p.text,
                false,
            );
        }
        if let Some(a) = &self.actions {
            a.paint(c, &fc);
        }
    }
    fn handle_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        if matches!(e, Event::PointerUp { .. } | Event::KeyDown { .. }) {
            self.refresh_copy();
        }
        let fc = child_ctx(ctx, self.id, self.child_focus());
        let mut resp = EventResponse::IGNORED;
        let (dx, dy) = (self.bounds.x, self.bounds.y);
        let actions_rect = shift(self.plan.actions, dx, dy);
        let body_rect = shift(self.plan.body, dx, dy);
        // The open picker lies outside the toolbar's row, so it sees the pointer first.
        if matches!(
            e,
            Event::PointerMove(_)
                | Event::PointerDown { .. }
                | Event::PointerUp { .. }
                | Event::MultiClick { .. }
        ) && self.picker_open()
        {
            if let Some(a) = &mut self.actions {
                let mut r = a.handle_event(e, &fc);
                if r.handled {
                    if matches!(e, Event::PointerDown { .. }) {
                        self.focus = Focus::Actions;
                        r.request_focus = true;
                    }
                    return r;
                }
            }
        }
        match e {
            Event::PointerMove(pos) => {
                let was = self.hovered;
                let inside = self.bounds.contains_half_open(*pos);
                self.hovered = inside;
                if let Some(a) = &mut self.actions {
                    a.set_revealed(inside || self.focus == Focus::Actions);
                    resp = resp.merge(a.handle_event(e, &fc));
                }
                if let Body::Plain(tx, _) = &mut self.body {
                    resp = resp.merge(tx.handle_event(e, &fc));
                } else if let Body::Stream(st) = &mut self.body {
                    resp = resp.merge(st.handle_event(e, &fc));
                }
                resp.needs_repaint |= was != inside;
                return resp;
            }
            Event::PointerDown { pos, .. } | Event::MultiClick { pos, .. } => {
                if self.actions.is_some() && actions_rect.contains_half_open(*pos) {
                    let a = self.actions.as_mut();
                    if let Some(a) = a {
                        let r = a.handle_event(e, &fc);
                        if r.handled {
                            self.focus = Focus::Actions;
                            return EventResponse {
                                request_focus: true,
                                ..r
                            };
                        }
                    }
                } else if body_rect.contains_half_open(*pos) {
                    self.focus = Focus::Body;
                    let r = match &mut self.body {
                        Body::Stream(st) => {
                            st.handle_event(e, &child_ctx(ctx, self.id, Some(st.id())))
                        }
                        Body::Plain(tx, _) => {
                            tx.handle_event(e, &child_ctx(ctx, self.id, Some(tx.id())))
                        }
                    };
                    return EventResponse {
                        request_focus: true,
                        handled: true,
                        needs_repaint: true,
                        ..r
                    };
                } else if self.focus != Focus::None && ctx.is_focused(self.id) {
                    self.focus = Focus::None;
                    return EventResponse {
                        release_focus: true,
                        needs_repaint: true,
                        ..EventResponse::IGNORED
                    };
                }
                return EventResponse::IGNORED;
            }
            Event::PointerUp { .. } => {
                if let Some(a) = &mut self.actions {
                    resp = resp.merge(a.handle_event(e, &fc));
                }
                let r = match &mut self.body {
                    Body::Stream(st) => st.handle_event(e, &fc),
                    Body::Plain(tx, _) => tx.handle_event(e, &fc),
                };
                return resp.merge(r);
            }
            Event::FocusLost => {
                self.focus = Focus::None;
                self.hovered = false;
                if let Some(a) = &mut self.actions {
                    a.set_revealed(false);
                    resp = resp.merge(a.handle_event(e, &fc));
                }
                let r = match &mut self.body {
                    Body::Stream(st) => st.handle_event(e, &fc),
                    Body::Plain(tx, _) => tx.handle_event(e, &fc),
                };
                resp.needs_repaint = true;
                return resp.merge(r);
            }
            Event::KeyDown { key, modifiers, .. } if ctx.is_focused(self.id) => {
                let back = modifiers.shift;
                if *key == Key::Tab {
                    return self.tab(e, back, ctx);
                }
                return match self.focus {
                    Focus::Actions => self
                        .actions
                        .as_mut()
                        .map_or(EventResponse::IGNORED, |a| a.handle_event(e, &fc)),
                    Focus::Body => match &mut self.body {
                        Body::Stream(st) => {
                            st.handle_event(e, &child_ctx(ctx, self.id, Some(st.id())))
                        }
                        Body::Plain(tx, _) => {
                            tx.handle_event(e, &child_ctx(ctx, self.id, Some(tx.id())))
                        }
                    },
                    Focus::None => EventResponse::IGNORED,
                };
            }
            _ => {}
        }
        let r = match &mut self.body {
            Body::Stream(st) => st.handle_event(e, &fc),
            Body::Plain(tx, _) => tx.handle_event(e, &fc),
        };
        resp.merge(r)
    }
    fn ime_cursor_rect(&self, _: &UiContext<'_>) -> Option<Rect> {
        None
    }
    fn handle_accessibility_action(
        &mut self,
        target: WidgetId,
        action: &crate::AccessAction,
        ctx: &UiContext<'_>,
    ) -> EventResponse {
        self.refresh_copy();
        let fc = child_ctx(ctx, self.id, self.child_focus());
        if let Body::Stream(st) = &mut self.body {
            let r = st.handle_accessibility_action(
                target,
                action,
                &child_ctx(ctx, self.id, Some(st.id())),
            );
            if r.request_focus {
                self.focus = Focus::Body;
                return r;
            }
        }
        if let Some(a) = &mut self.actions {
            let r = a.handle_accessibility_action(target, action, &fc);
            if r.handled || r.needs_repaint || r.request_focus {
                if r.request_focus {
                    self.focus = Focus::Actions;
                }
                return r;
            }
        }
        crate::widget::keyboard_action(self, target, action, ctx)
    }
}

impl Message {
    fn tab(&mut self, e: &Event, back: bool, ctx: &UiContext<'_>) -> EventResponse {
        let fc = child_ctx(ctx, self.id, self.child_focus());
        let repaint = EventResponse {
            request_focus: true,
            ..EventResponse::HANDLED_REPAINT
        };
        match self.focus {
            Focus::Actions => {
                if let Some(a) = &mut self.actions {
                    let r = a.handle_event(e, &fc);
                    if r.handled {
                        return r;
                    }
                }
                if back && self.has_links() {
                    if let Body::Stream(st) = &mut self.body {
                        st.focus_edge(false);
                        self.focus = Focus::Body;
                    }
                    return repaint;
                }
                self.focus = Focus::None;
                EventResponse::IGNORED
            }
            Focus::Body => {
                if self.has_links() {
                    if let Body::Stream(st) = &mut self.body {
                        let r = st.handle_event(e, &child_ctx(ctx, self.id, Some(st.id())));
                        if r.handled {
                            return r;
                        }
                    }
                }
                if !back && self.has_toolbar() {
                    if let Some(a) = &mut self.actions {
                        a.focus_edge(true);
                        self.focus = Focus::Actions;
                    }
                    return repaint;
                }
                EventResponse::IGNORED
            }
            Focus::None => EventResponse::IGNORED,
        }
    }
}
