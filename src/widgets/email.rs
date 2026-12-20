//! A local mail reader. The host supplies decoded text, attachments and actions.
use crate::{
    AccessRole, Button, ButtonVariant, Canvas, Constraints, CornerRadii, Event, EventResponse,
    Insets, Key, LayoutNode, MarkdownView, Rect, Semantics, Size, UiContext, Widget, WidgetId,
    WidgetRole,
    markdown::{Block, Document, Inline},
};
mod html;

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
}
impl EmailView {
    /// Read literal text, preserving line boundaries without Markdown interpretation.
    pub fn plain(subject: impl Into<String>, sender: impl Into<String>, body: &str) -> Self {
        Self::build(
            subject.into(),
            sender.into(),
            Document {
                blocks: body
                    .lines()
                    .map(|s| Block::Paragraph(vec![Inline::Text(s.to_owned())]))
                    .collect(),
            },
        )
    }
    /// Read structural HTML including headings, links, emphasis, lists and block quotes.
    /// Images use alt text. No scripts, external content, forms or CSS are executed.
    pub fn html(subject: impl Into<String>, sender: impl Into<String>, body: &str) -> Self {
        Self::build(subject.into(), sender.into(), html::parse(body))
    }
    fn build(subject: String, sender: String, body: Document) -> Self {
        let buttons = [
            ("Reply", EmailAction::Reply),
            ("Reply all", EmailAction::ReplyAll),
            ("Forward", EmailAction::Forward),
        ]
        .into_iter()
        .map(|(label, action)| (Button::new(label), Command::Action(action)))
        .collect();
        let mut view = Self {
            id: WidgetId::next(),
            subject,
            sender,
            body,
            recipients: String::new(),
            timestamp: String::new(),
            quote: None,
            quoted: false,
            reader: MarkdownView::new(""),
            buttons,
            attachments: 0,
            focus: 0,
            action: None,
            reveal_quote: false,
            bounds: Rect::ZERO,
        };
        view.compose();
        view
    }
    fn compose(&mut self) {
        let mut header = vec![
            Block::Heading {
                level: 2,
                content: vec![Inline::Text(self.subject.clone())],
            },
            Block::Paragraph(vec![
                Inline::Bold(vec![Inline::Text(self.sender.clone())]),
                Inline::Text(format!("    {}", self.timestamp)),
            ]),
        ];
        if !self.recipients.is_empty() {
            header.push(Block::Paragraph(vec![Inline::Text(
                self.recipients.clone(),
            )]))
        }
        header.push(Block::Rule);
        header.extend(self.body.blocks.iter().cloned());
        if self.quoted {
            if let Some(quote) = &self.quote {
                header.push(Block::Quote(vec![Inline::Text(quote.clone())]))
            }
        }
        self.reader = MarkdownView::from_document(Document { blocks: header });
    }
    /// Add To and Cc display strings.
    #[must_use]
    pub fn with_recipients(mut self, to: &str, cc: &str) -> Self {
        self.recipients = format!("To  {to}");
        if !cc.is_empty() {
            self.recipients.push_str(&format!("     Cc  {cc}"))
        }
        self.compose();
        self
    }
    /// Localized timestamp supplied by the application.
    #[must_use]
    pub fn with_sent_at(mut self, time: impl Into<String>) -> Self {
        self.timestamp = time.into();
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
        self.quote = Some(quote.into());
        self
    }
    /// Append an attachment. Contents are never opened automatically.
    #[must_use]
    pub fn with_attachment(mut self, name: impl Into<String>) -> Self {
        self.buttons.insert(
            self.attachments,
            (
                Button::new(name).with_round(true),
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
        let gap = s.s2.max(s.touch_gap);
        let h = ctx.control_height();
        let mut buttons = Vec::with_capacity(self.buttons.len());
        let mut x = 0.;
        let mut y = 0.;
        for (i, (button, _)) in self.buttons.iter().enumerate() {
            let w = button
                .measure(Constraints::loose(Size::new(width, h)), ctx)
                .width;
            if x > 0. && (x + w > width || i == self.buttons.len() - 3) {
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
        let (_, h) = self.toolbar(width - 2. * s.s4, ctx);
        c.constrain(Size::new(width, h + s.s8 * 12. + s.s4 * 3.))
    }
    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        self.bounds = r;
        let s = ctx.theme.spacing;
        let inner = r.inset(Insets::all(s.s4));
        let (buttons, h) = self.toolbar(inner.width, ctx);
        let top = inner.bottom() - h;
        let mut node = LayoutNode::new(self.id, "EmailView", WidgetRole::Container, r)
            .with_semantics(
                Semantics::new(AccessRole::Group)
                    .named(&self.subject)
                    .described(&self.sender),
            );
        let child = self.context(ctx);
        node.children.push(self.reader.layout(
            Rect::new(
                inner.x,
                inner.y,
                inner.width,
                (top - inner.y - s.s4).max(0.),
            ),
            &child,
        ));
        if std::mem::take(&mut self.reveal_quote) {
            self.reader.scroll(f32::MAX, &child);
        }
        for ((b, _), mut rect) in self.buttons.iter_mut().zip(buttons) {
            rect.x += inner.x;
            rect.y += top;
            node.children.push(b.layout(rect, &child))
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
        for (button, _) in &self.buttons {
            button.paint(c, &child)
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
                return crate::widget::keyboard_action(self, self.id, action, ctx);
            }
        }
        crate::widget::keyboard_action(self, target, action, ctx)
    }
    fn handle_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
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
        let mut refresh = false;
        for (index, (b, command)) in self.buttons.iter_mut().enumerate() {
            let response = b.handle_event(e, &child);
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
