//! A local mail reader. The host supplies decoded text, attachments and actions.
use crate::{
    AccessRole, Button, ButtonVariant, Canvas, ClipPolicy, Constraints, CornerRadii, Event,
    EventResponse, Insets, Key, LayoutNode, MarkdownView, Point, Rect, Semantics, Size, UiContext,
    Widget, WidgetId, WidgetRole,
    markdown::{Alignment, Block, Document, Inline},
    untrusted::display_text,
};
mod html;
pub use html::{BodyPart, ImageReference, body_parts};

/// Bytes of a body or quote that are read; a message is not allowed to stall the reader.
const MAX_BODY: usize = 512 * 1024;
/// Blocks of a body that are shown.
const MAX_BLOCKS: usize = 5000;

/// The part of `text` that is read, and whether anything was left out.
fn bounded(text: &str) -> (&str, bool) {
    let mut end = text.len().min(MAX_BODY);
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    (&text[..end], end < text.len())
}

fn shown(text: &str) -> String {
    display_text(text).into_owned()
}

/// Actions emitted by the reader. The host controls external navigation and delivery.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EmailAction {
    /// Reply to the sender.
    Reply,
    /// Reply to all recipients.
    ReplyAll,
    /// Forward this message.
    Forward,
    /// Preview the zero-based attachment index.
    Attachment(usize),
    /// Link activated in the body.
    Link(String),
}

enum Command {
    Action(EmailAction),
    Quote,
}
/// Scrollable email with formatted text, attachment chips and keyboard-accessible actions.
/// Accepts a decoded body. MIME decoding and network access remain with the host.
pub struct EmailView {
    id: WidgetId,
    header_visible: bool,
    subject: String,
    sender: String,
    recipients: String,
    timestamp: String,
    body: Document,
    quote: Option<String>,
    quoted: bool,
    reader: MarkdownView,
    buttons: Vec<(Button, Command)>,
    attachments: usize,
    focus: usize,
    action: Option<EmailAction>,
    reveal_quote: bool,
    bounds: Rect,
    /// The box the buttons scroll in when there are too many to show at once.
    actions_view: Rect,
    actions_offset: f32,
    actions_limit: f32,
    reveal_focus: bool,
}
impl EmailView {
    /// Read literal text, preserving line boundaries without Markdown interpretation.
    pub fn plain(subject: impl Into<String>, sender: impl Into<String>, body: &str) -> Self {
        let (body, cut) = bounded(body);
        Self::build(
            subject.into(),
            sender.into(),
            Document {
                blocks: body
                    .lines()
                    .take(MAX_BLOCKS + 1)
                    .map(|s| Block::Paragraph(vec![Inline::Text(shown(s))]))
                    .collect(),
            },
            cut,
        )
    }
    /// Read structural HTML including headings, links, emphasis, lists and block quotes.
    /// Images use alt text. No scripts, external content, forms or CSS are executed. A link
    /// whose text names another site than the one it opens is followed by the real one.
    pub fn html(subject: impl Into<String>, sender: impl Into<String>, body: &str) -> Self {
        let (body, cut) = bounded(body);
        Self::build(subject.into(), sender.into(), html::parse(body), cut)
    }
    fn build(subject: String, sender: String, mut body: Document, cut: bool) -> Self {
        if cut || body.blocks.len() > MAX_BLOCKS {
            body.blocks.truncate(MAX_BLOCKS);
            body.blocks.push(Block::Paragraph(vec![Inline::Text(
                "Message truncated.".to_owned(),
            )]));
        }
        let mut view = Self {
            id: WidgetId::next(),
            header_visible: true,
            subject: shown(&subject),
            sender: shown(&sender),
            body,
            recipients: String::new(),
            timestamp: String::new(),
            quote: None,
            quoted: false,
            reader: MarkdownView::new(""),
            buttons: Self::reply_buttons(),
            attachments: 0,
            focus: 0,
            action: None,
            reveal_quote: false,
            bounds: Rect::ZERO,
            actions_view: Rect::ZERO,
            actions_offset: 0.,
            actions_limit: 0.,
            reveal_focus: false,
        };
        view.compose();
        view
    }
    fn reply_buttons() -> Vec<(Button, Command)> {
        [
            ("Reply", EmailAction::Reply),
            ("Reply all", EmailAction::ReplyAll),
            ("Forward", EmailAction::Forward),
        ]
        .into_iter()
        .map(|(label, action)| (Button::new(label), Command::Action(action)))
        .collect()
    }
    /// Show the built-in subject, sender and recipient rows (default true).
    #[must_use]
    pub fn with_header_visible(mut self, visible: bool) -> Self {
        self.header_visible = visible;
        self.compose();
        self
    }
    /// Include Reply, Reply all and Forward (default true). Attachments and quotes remain available.
    #[must_use]
    pub fn with_reply_actions(mut self, enabled: bool) -> Self {
        let count = self.attachments + usize::from(self.quote.is_some());
        self.buttons.truncate(count);
        if self.focus > count {
            self.focus = 0;
        }
        if enabled {
            self.buttons.extend(Self::reply_buttons());
        }
        self
    }
    /// Text selected in the rendered message.
    #[must_use]
    pub fn selected_text(&self) -> Option<&str> {
        self.reader.selected_text()
    }
    /// Link under the pointer, independent of keyboard focus.
    #[must_use]
    pub fn hovered_link(&self) -> Option<&str> {
        self.reader.hovered_link()
    }
    fn compose(&mut self) {
        let mut header = Vec::new();
        if self.header_visible {
            // The time goes to the next line as a whole.
            let time = self.timestamp.replace(' ', "\u{a0}");
            header.extend([
                Block::Heading {
                    level: 2,
                    content: vec![Inline::Text(self.subject.clone())],
                },
                Block::Paragraph(vec![
                    Inline::Bold(vec![Inline::Text(self.sender.clone())]),
                    Inline::Text(format!("    {time}")),
                ]),
            ]);
            if !self.recipients.is_empty() {
                header.push(Block::Paragraph(vec![Inline::Text(
                    self.recipients.clone(),
                )]))
            }
            header.push(Block::Rule);
        }
        header.extend(self.body.blocks.iter().cloned());
        if self.quoted {
            if let Some(quote) = &self.quote {
                header.push(Block::Quote(vec![Block::Paragraph(vec![Inline::Text(
                    quote.clone(),
                )])]))
            }
        }
        self.reader = MarkdownView::from_document(Document { blocks: header });
    }
    /// Add To and Cc display strings.
    #[must_use]
    pub fn with_recipients(mut self, to: &str, cc: &str) -> Self {
        self.recipients = format!("To  {}", shown(to));
        if !cc.is_empty() {
            self.recipients.push_str(&format!("     Cc  {}", shown(cc)))
        }
        self.compose();
        self
    }
    /// Localized timestamp supplied by the application.
    #[must_use]
    pub fn with_sent_at(mut self, time: impl Into<String>) -> Self {
        self.timestamp = shown(&time.into());
        self.compose();
        self
    }
    /// Add a collapsed, literal quoted reply.
    #[must_use]
    pub fn with_quote(mut self, quote: impl Into<String>) -> Self {
        if self.quote.is_none() {
            self.buttons.insert(
                self.attachments,
                (
                    Button::new("Show quoted text").with_variant(ButtonVariant::Ghost),
                    Command::Quote,
                ),
            )
        }
        self.quote = Some(shown(bounded(&quote.into()).0));
        self
    }
    /// Append an attachment. Contents are never opened automatically.
    #[must_use]
    pub fn with_attachment(mut self, name: impl Into<String>) -> Self {
        self.buttons.insert(
            self.attachments,
            (
                Button::new(shown(&name.into())).with_round(true),
                Command::Action(EmailAction::Attachment(self.attachments)),
            ),
        );
        self.attachments += 1;
        self
    }
    /// Parsed body without envelope fields.
    #[must_use]
    pub fn document(&self) -> &Document {
        &self.body
    }
    /// Whether quoted history is shown.
    #[must_use]
    pub fn quote_visible(&self) -> bool {
        self.quoted
    }
    /// Consume a request once.
    pub fn take_action(&mut self) -> Option<EmailAction> {
        self.action.take()
    }
    fn toolbar(&self, width: f32, ctx: &UiContext<'_>) -> (Vec<Rect>, f32) {
        let s = ctx.theme.spacing;
        if self.buttons.is_empty() {
            return (Vec::new(), 0.);
        }
        let gap = s.s2.max(s.touch_gap);
        let h = ctx.control_height();
        let mut buttons = Vec::with_capacity(self.buttons.len());
        let mut x = 0.;
        let mut y = 0.;
        for (i, (button, _)) in self.buttons.iter().enumerate() {
            let w = button
                .measure(Constraints::loose(Size::new(width, h)), ctx)
                .width;
            if x > 0.
                && (x + w > width
                    || matches!(self.buttons[i].1, Command::Action(EmailAction::Reply)))
            {
                x = 0.;
                y += h + gap
            }
            buttons.push(Rect::new(x, y, w, h));
            x += w + gap;
        }
        (buttons, y + h)
    }
    fn context<'a>(&self, c: &UiContext<'a>) -> UiContext<'a> {
        let focused = c.is_focused(self.id).then(|| {
            if self.focus == 0 {
                self.reader.id()
            } else {
                self.buttons[self.focus - 1].0.id()
            }
        });
        UiContext { focused, ..*c }
    }
}
impl Widget for EmailView {
    fn id(&self) -> WidgetId {
        self.id
    }
    fn measure(&self, c: Constraints, ctx: &UiContext<'_>) -> Size {
        let s = ctx.theme.spacing;
        let width = if c.max_width.is_finite() {
            c.max_width
        } else {
            s.s8 * 22.
        };
        let inner = (width - 2. * s.s4).max(0.);
        let (_, h) = self.toolbar(inner, ctx);
        // A column first measures an unbounded page, then places its children using
        // the resulting finite height. Embedded messages must agree on both passes.
        if !self.header_visible || (ctx.compact && !c.max_height.is_finite()) {
            let body = self.reader.natural_height(inner, ctx).max(s.s8 * 4.);
            return c.constrain(Size::new(width, (body + h + s.s4 * 3.).ceil()));
        }
        c.constrain(Size::new(width, h.min(s.s8 * 6.) + s.s8 * 12. + s.s4 * 3.))
    }
    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        self.bounds = r;
        let s = ctx.theme.spacing;
        let inner = r.inset(Insets::all(s.s4));
        let (buttons, h) = self.toolbar(inner.width, ctx);
        // Many attachments scroll, so that the message keeps room to be read.
        let room = inner.height - s.s4 - s.s8 * 4.;
        let view = h.min(room.max(ctx.control_height())).min(inner.height);
        let top = inner.bottom() - view;
        let gap = if self.buttons.is_empty() { 0. } else { s.s4 };
        self.actions_view = Rect::new(inner.x, top, inner.width, view);
        self.actions_limit = (h - view).max(0.);
        if std::mem::take(&mut self.reveal_focus) {
            if let Some(rect) = self.focus.checked_sub(1).and_then(|i| buttons.get(i)) {
                self.actions_offset = self.actions_offset.max(rect.bottom() - view).min(rect.y);
            }
        }
        self.actions_offset = self.actions_offset.clamp(0., self.actions_limit);
        let group = Semantics::new(AccessRole::Group);
        let mut node = LayoutNode::new(self.id, "EmailView", WidgetRole::Container, r)
            .with_semantics(if self.header_visible {
                group.named(&self.subject).described(&self.sender)
            } else {
                group.named("Message body")
            });
        let child = self.context(ctx);
        node.children.push(self.reader.layout(
            Rect::new(inner.x, inner.y, inner.width, (top - inner.y - gap).max(0.)),
            &child,
        ));
        if std::mem::take(&mut self.reveal_quote) {
            self.reader.scroll(f32::MAX, &child);
        }
        let mut actions = Vec::with_capacity(self.buttons.len());
        for ((b, _), mut rect) in self.buttons.iter_mut().zip(buttons) {
            rect.x += inner.x;
            rect.y += top - self.actions_offset;
            actions.push(b.layout(rect, &child))
        }
        if self.actions_limit > 0. {
            node.children.push(
                LayoutNode::new(
                    self.id.derived(0),
                    "EmailActions",
                    WidgetRole::Container,
                    self.actions_view,
                )
                .with_clip_policy(ClipPolicy::ScrollViewport)
                .with_children(actions),
            );
        } else {
            node.children.extend(actions);
        }
        node
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        let radii = CornerRadii::all(t.radii.xl);
        c.fill_rounded_rect(self.bounds, radii, t.palette.surface);
        c.stroke_rounded_rect(self.bounds, radii, t.border_width(), t.palette.border);
        let child = self.context(ctx);
        self.reader.paint(c, &child);
        if self.actions_limit > 0. {
            // Room for the focus ring of a button at the edge.
            c.push_clip(self.actions_view.inflate(t.focus_width + t.focus_offset));
        }
        for (button, _) in &self.buttons {
            button.paint(c, &child)
        }
        if self.actions_limit > 0. {
            c.pop_clip();
        }
    }
    fn handle_accessibility_action(
        &mut self,
        target: WidgetId,
        action: &crate::AccessAction,
        ctx: &UiContext<'_>,
    ) -> EventResponse {
        if let Some(index) = self
            .buttons
            .iter()
            .position(|(button, _)| button.id() == target)
        {
            if matches!(
                action,
                crate::AccessAction::Press | crate::AccessAction::Focus
            ) {
                self.focus = index + 1;
                self.reveal_focus = true;
                return crate::widget::keyboard_action(self, self.id, action, ctx);
            }
        }
        if target != self.id {
            let child = self.context(ctx);
            let response = self
                .reader
                .handle_accessibility_action(target, action, &child);
            if response.request_focus {
                self.focus = 0;
            }
            if let Some(url) = self.reader.take_activated_link() {
                self.action = Some(EmailAction::Link(url));
            }
            return response;
        }
        crate::widget::keyboard_action(self, target, action, ctx)
    }
    fn handle_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        if let Event::Scroll { pos, delta_y, .. } = *e {
            if self.actions_limit > 0. && self.actions_view.contains_half_open(pos) {
                let next = (self.actions_offset + delta_y).clamp(0., self.actions_limit);
                if next == self.actions_offset {
                    return EventResponse::IGNORED;
                }
                self.actions_offset = next;
                return EventResponse::HANDLED_REPAINT;
            }
        }
        let child = self.context(ctx);
        let mut result = EventResponse::IGNORED;
        if !matches!(e, Event::KeyDown { .. }) || ctx.is_focused(self.id) && self.focus == 0 {
            result = self.reader.handle_event(e, &child);
            if result.request_focus {
                self.focus = 0
            }
            if let Some(url) = self.reader.take_activated_link() {
                self.action = Some(EmailAction::Link(url))
            }
        }
        if let Event::KeyDown {
            key: Key::Tab,
            modifiers,
            ..
        } = e
        {
            if !result.handled && ctx.is_focused(self.id) {
                self.reveal_focus = true;
                if modifiers.shift && self.focus > 0 {
                    self.focus -= 1
                } else if !modifiers.shift && self.focus < self.buttons.len() {
                    self.focus += 1
                } else {
                    return result;
                }
                return EventResponse::HANDLED_REPAINT;
            }
        }
        // Buttons scrolled out of their box must not be hovered or pressed through the message.
        let clipped = self.actions_limit > 0.
            && e.pointer_position()
                .is_some_and(|p| !self.actions_view.contains_half_open(p));
        let nowhere = Point::new(-1., -1.);
        let routed = match *e {
            Event::PointerMove(_) if clipped => Some(Event::PointerMove(nowhere)),
            Event::PointerUp {
                button, modifiers, ..
            } if clipped => Some(Event::PointerUp {
                pos: nowhere,
                button,
                modifiers,
            }),
            _ if clipped => None,
            _ => Some(e.clone()),
        };
        let mut refresh = false;
        for (index, (b, command)) in self.buttons.iter_mut().enumerate() {
            let Some(event) = &routed else { break };
            let response = b.handle_event(event, &child);
            if response.request_focus {
                self.focus = index + 1
            }
            result = result.merge(response);
            if b.was_clicked() {
                match command {
                    Command::Action(a) => self.action = Some(a.clone()),
                    Command::Quote => {
                        self.quoted = !self.quoted;
                        *b = Button::new(if self.quoted {
                            "Hide quoted text"
                        } else {
                            "Show quoted text"
                        })
                        .with_variant(ButtonVariant::Ghost);
                        refresh = true;
                    }
                }
            }
        }
        if refresh {
            self.reveal_quote = self.quoted;
            self.compose()
        }
        result.release_focus &= !result.request_focus;
        result
    }
}
