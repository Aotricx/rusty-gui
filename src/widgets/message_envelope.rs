//! The header of one message, separate from its body and permissions.
use super::{Avatar, Button, ButtonVariant, Checkbox, Column, Row, Text, Tone};
use crate::layout_engine::{Length, Sizing};
use crate::{
    AccessAction, Canvas, Constraints, Event, EventResponse, FontWeight, LayoutNode, Rect, Shared,
    Size, UiContext, Widget, WidgetId, shared, untrusted::display_text,
};
use std::collections::VecDeque;

/// A delivery line with a host-supplied label and one or more addresses.
/// Only supply fields the viewer is allowed to see.
pub struct DeliveryField {
    label: String,
    values: Vec<String>,
    required: bool,
}

impl DeliveryField {
    /// An optional row. Empty values do not count toward the folded total.
    pub fn new(label: impl AsRef<str>, values: impl IntoIterator<Item = impl AsRef<str>>) -> Self {
        Self {
            label: display_text(label.as_ref()).into_owned(),
            values: values
                .into_iter()
                .filter_map(|v| {
                    let v = v.as_ref().trim();
                    (!v.is_empty()).then(|| display_text(v).into_owned())
                })
                .collect(),
            required: false,
        }
    }
    /// Keeps the entire row visible even when other fields are folded.
    #[must_use]
    pub fn required(mut self) -> Self {
        self.required = true;
        self
    }
}

/// A request from a message header.
#[derive(Debug, PartialEq, Eq)]
pub enum EnvelopeEvent {
    /// Open the profile for this stable sender key.
    Profile(String),
    /// Save this disclosure state with the message.
    Expanded(bool),
}

/// Header of one message. Give each card its own instance and let the page scroll.
pub struct MessageEnvelope {
    page: Column,
    sender_id: String,
    sender: Shared<Button>,
    subject: String,
    subject_shown: bool,
    avatar: Option<Shared<Avatar>>,
    timestamp: String,
    origin: String,
    read: Option<bool>,
    details: Shared<Text>,
    folded: String,
    full: String,
    reveal: Shared<Checkbox>,
    actions: Option<Shared<Box<dyn Widget>>>,
    events: VecDeque<EnvelopeEvent>,
}

impl MessageEnvelope {
    /// Creates a header. The visible name and subject are independent of the sender key.
    pub fn new(id: impl Into<String>, name: impl AsRef<str>, subject: impl AsRef<str>) -> Self {
        let name = name.as_ref().trim();
        let subject = subject.as_ref().trim();
        let mut header = Self {
            page: Column::new(),
            sender_id: id.into(),
            sender: shared(
                Button::new(if name.is_empty() {
                    "Unknown sender".into()
                } else {
                    display_text(name).into_owned()
                })
                .with_variant(ButtonVariant::Ghost),
            ),
            subject: if subject.is_empty() {
                "No subject".into()
            } else {
                display_text(subject).into_owned()
            },
            subject_shown: true,
            avatar: None,
            timestamp: String::new(),
            origin: String::new(),
            read: None,
            details: shared(Text::new("")),
            folded: String::new(),
            full: String::new(),
            reveal: shared(Checkbox::new("Show all recipients")),
            actions: None,
            events: VecDeque::new(),
        };
        header.compose();
        header
    }
    fn compose(&mut self) {
        let mut page = Column::new();
        if self.subject_shown {
            page = page.push(
                Text::new(&self.subject)
                    .weight(FontWeight::SemiBold)
                    .with_scale(1.35),
            );
        }
        let mut from = Row::new();
        if let Some(avatar) = &self.avatar {
            from = from.push_sized(avatar.clone(), Sizing::new(Length::Shrink, Length::Fill));
        }
        page = page.push(from.push_sized(self.sender.clone(), Sizing::fill()));
        let status = match self.read {
            Some(true) => "Read",
            Some(false) => "Unread",
            None => "",
        };
        let metadata = [self.timestamp.as_str(), self.origin.as_str(), status]
            .into_iter()
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join("  ·  ");
        if !metadata.is_empty() {
            page = page.push(Text::new(metadata).tone(Tone::Neutral));
        }
        if !self.full.is_empty() {
            page = page.push(self.details.clone());
        }
        if self.full != self.folded {
            page = page.push(self.reveal.clone());
        }
        if let Some(actions) = &self.actions {
            page = page.push(actions.clone());
        }
        self.page = page;
    }

    /// Leaves the subject out where the page around it already says it, as in a conversation.
    #[must_use]
    pub fn with_subject_visible(mut self, visible: bool) -> Self {
        self.subject_shown = visible;
        self.compose();
        self
    }
    /// Places an optional face next to the sender.
    #[must_use]
    pub fn with_avatar(mut self, avatar: Avatar) -> Self {
        self.avatar = Some(shared(avatar));
        self.compose();
        self
    }
    /// Shows the caller's localized time.
    #[must_use]
    pub fn with_timestamp(mut self, time: impl AsRef<str>) -> Self {
        self.timestamp = display_text(time.as_ref()).into_owned();
        self.compose();
        self
    }
    /// Identifies the account or source.
    #[must_use]
    pub fn with_origin(mut self, source: impl AsRef<str>) -> Self {
        self.origin = display_text(source.as_ref()).into_owned();
        self.compose();
        self
    }
    /// Shows the read state in words.
    #[must_use]
    pub fn with_unread(mut self, unread: bool) -> Self {
        self.read = Some(!unread);
        self.compose();
        self
    }
    /// Adds independent controls. Use a shared handle to read their results.
    #[must_use]
    pub fn with_actions(mut self, actions: impl Widget + 'static) -> Self {
        self.actions = Some(shared(Box::new(actions)));
        self.compose();
        self
    }
    /// Supplies the visible delivery lines in display order.
    #[must_use]
    pub fn with_fields(mut self, fields: impl IntoIterator<Item = DeliveryField>) -> Self {
        let fields: Vec<_> = fields
            .into_iter()
            .filter(|f| !f.values.is_empty())
            .collect();
        let count: usize = fields
            .iter()
            .filter(|f| !f.required)
            .map(|f| f.values.len())
            .sum();
        let mut full = Vec::new();
        let mut folded = Vec::new();
        let mut first = true;
        for f in fields {
            let line = format!("{}  {}", f.label, f.values.join(", "));
            if f.required || count <= 1 {
                folded.push(line.clone());
            } else if first {
                folded.push(format!("{}  {}  +{}", f.label, f.values[0], count - 1));
                first = false;
            }
            full.push(line);
        }
        self.folded = folded.join("\n");
        self.full = full.join("\n");
        self.set_expanded(self.expanded());
        self.compose();
        self
    }
    /// Restores a message's saved state without emitting an event.
    pub fn set_expanded(&mut self, expanded: bool) {
        self.reveal.borrow_mut().set_checked(expanded);
        self.details
            .borrow_mut()
            .set_text(if expanded { &self.full } else { &self.folded });
    }
    /// Whether all supplied recipients are shown by request.
    pub fn expanded(&self) -> bool {
        self.reveal.borrow().is_checked()
    }
    /// Takes the earliest pending request.
    pub fn take_event(&mut self) -> Option<EnvelopeEvent> {
        self.events.pop_front()
    }
    fn collect(&mut self, before: bool) {
        if self.sender.borrow_mut().was_clicked() {
            self.events
                .push_back(EnvelopeEvent::Profile(self.sender_id.clone()));
        }
        let now = self.expanded();
        if before != now {
            self.set_expanded(now);
            self.events.push_back(EnvelopeEvent::Expanded(now));
        }
    }
}

impl Widget for MessageEnvelope {
    fn id(&self) -> WidgetId {
        self.page.id()
    }
    fn measure(&self, c: Constraints, ctx: &UiContext<'_>) -> Size {
        self.page.measure(c, ctx)
    }
    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        let mut node = self.page.layout(r, ctx);
        node.label = "Message header".into();
        for child in &mut node.children {
            if child.id == self.reveal.borrow().id() {
                if let Some(s) = child.semantics.take() {
                    child.semantics = Some(s.expanded(self.expanded()));
                }
            }
        }
        node
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        self.page.paint(c, ctx);
    }
    fn handle_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        let before = self.expanded();
        let response = self.page.handle_event(e, ctx);
        self.collect(before);
        response
    }
    fn handle_accessibility_action(
        &mut self,
        id: WidgetId,
        action: &AccessAction,
        ctx: &UiContext<'_>,
    ) -> EventResponse {
        let before = self.expanded();
        let response = self.page.handle_accessibility_action(id, action, ctx);
        self.collect(before);
        response
    }
    fn wants_tick(&self) -> bool {
        self.page.wants_tick()
    }
    fn ime_cursor_rect(&self, ctx: &UiContext<'_>) -> Option<Rect> {
        self.page.ime_cursor_rect(ctx)
    }
}
