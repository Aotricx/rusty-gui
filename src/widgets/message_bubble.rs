//! A content-sized bubble for conversations with custom cards and actions.
use crate::{AccessAction, WidgetRole, prelude::*};

/// Alignment in the conversation.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum BubbleSide {
    /// From someone else, at the left.
    Incoming,
    /// From the viewer, at the right.
    Outgoing,
}

/// Position among consecutive messages from the same author.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum BubbleGroup {
    /// A standalone message.
    Single,
    /// Starts a group and shows the author.
    First,
    /// Between two messages, without a repeated author.
    Middle,
    /// Ends a group, without a repeated author.
    Last,
}

/// A full row containing one aligned bubble. Give it the available width and let the
/// conversation scroll. Keep a [shared] handle to a receipt or action for live updates.
pub struct MessageBubble {
    id: WidgetId,
    side: BubbleSide,
    group: BubbleGroup,
    cap: f32,
    header: Option<Shared<dyn Widget>>,
    quote: Option<Shared<dyn Widget>>,
    body: Shared<dyn Widget>,
    footer: Option<Shared<dyn Widget>>,
    actions: Option<Shared<dyn Widget>>,
    content: Column,
    bubble: Rect,
    marked: bool,
}

impl MessageBubble {
    /// Wraps any body, including a selectable label, a deleted-message placeholder or a card.
    pub fn new(side: BubbleSide, body: impl Widget + 'static) -> Self {
        Self {
            id: WidgetId::next(),
            side,
            group: BubbleGroup::Single,
            cap: 1.,
            header: None,
            quote: None,
            body: shared(body),
            footer: None,
            actions: None,
            content: Column::new(),
            bubble: Rect::ZERO,
            marked: false,
        }
        .compose()
    }
    fn compose(mut self) -> Self {
        let mut column = Column::new();
        if matches!(self.group, BubbleGroup::First | BubbleGroup::Single) {
            if let Some(header) = &self.header {
                column = column.push(header.clone());
            }
        }
        for child in self
            .quote
            .iter()
            .chain([&self.body])
            .chain(&self.footer)
            .chain(&self.actions)
        {
            column = column.push_sized(child.clone(), Sizing::new(Length::Fill, Length::Shrink));
        }
        self.content = column;
        self
    }
    /// Shows identity at the beginning of a group.
    #[must_use]
    pub fn with_header(mut self, child: impl Widget + 'static) -> Self {
        self.header = Some(shared(child));
        self.compose()
    }
    /// Adds a separately measured reply preview.
    #[must_use]
    pub fn with_quote(mut self, child: impl Widget + 'static) -> Self {
        self.quote = Some(shared(child));
        self.compose()
    }
    /// Places metadata below the body.
    #[must_use]
    pub fn with_footer(mut self, child: impl Widget + 'static) -> Self {
        self.footer = Some(shared(child));
        self.compose()
    }
    /// Places controls after the metadata.
    #[must_use]
    pub fn with_actions(mut self, child: impl Widget + 'static) -> Self {
        self.actions = Some(shared(child));
        self.compose()
    }
    /// Connects corners on the author's side and hides repeated headers.
    #[must_use]
    pub fn with_group(mut self, group: BubbleGroup) -> Self {
        self.group = group;
        self.compose()
    }
    /// Limits the bubble to a fraction of the available width, e.g. 0.72.
    /// Invalid fractions restore full width. One minimum target always has priority.
    #[must_use]
    pub fn with_width_cap(mut self, fraction: f32) -> Self {
        self.cap = if fraction > 0. && fraction <= 1. {
            fraction
        } else {
            1.
        };
        self
    }
    /// Draws a stronger line around it, as for the message that a quote or a search led to.
    #[must_use]
    pub fn with_marked(mut self, marked: bool) -> Self {
        self.set_marked(marked);
        self
    }
    /// Changes the mark, as when it goes after a moment.
    pub fn set_marked(&mut self, marked: bool) {
        self.marked = marked;
    }
    fn context<'a>(&self, c: &UiContext<'a>) -> UiContext<'a> {
        UiContext {
            focused: if c.is_focused(self.id) {
                Some(self.content.id())
            } else {
                c.focused
            },
            ..*c
        }
    }
    fn size(&self, width: f32, c: &UiContext<'_>) -> Size {
        let pad = c.theme.spacing.s3 * 2.;
        let limit = (width * self.cap).max(c.control_height() + pad).min(width);
        let measure = |w| {
            self.content
                .measure(Constraints::loose(Size::new(w, f32::INFINITY)), c)
        };
        let room = (limit - pad).max(0.);
        let initial = measure(room);
        let inner = initial.width.ceil().min(room);
        let height = if inner < room {
            measure(inner).height
        } else {
            initial.height
        };
        Size::new((inner + pad).min(width), height + pad)
    }
}
impl Widget for MessageBubble {
    fn id(&self) -> WidgetId {
        self.id
    }
    fn measure(&self, l: Constraints, c: &UiContext<'_>) -> Size {
        let size = self.size(l.max_width, c);
        l.constrain(Size::new(
            if l.max_width.is_finite() {
                l.max_width
            } else {
                size.width
            },
            size.height,
        ))
    }
    fn layout(&mut self, r: Rect, c: &UiContext<'_>) -> LayoutNode {
        let size = self.size(r.width, c);
        let (x, label) = match self.side {
            BubbleSide::Incoming => (r.x, "Incoming message"),
            BubbleSide::Outgoing => (r.right() - size.width, "Outgoing message"),
        };
        self.bubble = Rect::new(x, r.y, size.width, size.height.min(r.height));
        let inner = self.bubble.inset(Insets::all(c.theme.spacing.s3));
        let child = self.content.layout(inner, &self.context(c));
        LayoutNode::new(self.id, label, WidgetRole::Container, r).with_children(vec![child])
    }
    fn paint(&self, canvas: &mut Canvas<'_>, c: &UiContext<'_>) {
        let t = c.theme;
        let mut radii = CornerRadii::all(t.radii.xl);
        let (top, bottom, fill) = match self.side {
            BubbleSide::Incoming => (
                &mut radii.top_left,
                &mut radii.bottom_left,
                t.palette.surface,
            ),
            BubbleSide::Outgoing => (
                &mut radii.top_right,
                &mut radii.bottom_right,
                t.palette.surface_sunken,
            ),
        };
        if matches!(self.group, BubbleGroup::Middle | BubbleGroup::Last) {
            *top = t.radii.xs;
        }
        if matches!(self.group, BubbleGroup::First | BubbleGroup::Middle) {
            *bottom = t.radii.xs;
        }
        canvas.fill_rounded_rect(self.bubble, radii, fill);
        canvas.stroke_rounded_rect(
            self.bubble,
            radii,
            if self.marked {
                t.focus_width
            } else {
                t.border_width()
            },
            if self.marked {
                t.palette.accent
            } else {
                t.palette.border_subtle
            },
        );
        self.content.paint(canvas, &self.context(c));
    }
    fn handle_event(&mut self, e: &Event, c: &UiContext<'_>) -> EventResponse {
        self.content.handle_event(e, &self.context(c))
    }
    fn handle_accessibility_action(
        &mut self,
        id: WidgetId,
        a: &AccessAction,
        c: &UiContext<'_>,
    ) -> EventResponse {
        self.content
            .handle_accessibility_action(id, a, &self.context(c))
    }
    fn wants_tick(&self) -> bool {
        self.content.wants_tick()
    }
    fn ime_cursor_rect(&self, c: &UiContext<'_>) -> Option<Rect> {
        self.content.ime_cursor_rect(&self.context(c))
    }
}
