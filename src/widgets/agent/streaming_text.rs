//! Markdown response text that grows as tokens arrive.

use super::chat_kit::child_ctx;
use crate::{
    AccessRole, Canvas, Constraints, Event, EventResponse, LayoutNode, LivePoliteness,
    MarkdownView, Rect, Semantics, Size, UiContext, Widget, WidgetId, WidgetRole, font,
};

/// Streaming Markdown response (`TextResponse`).
///
/// Append tokens with [`Self::push`]; the text re-flows immediately (no timers). While streaming a
/// steady caret bar marks the insertion line. The accessibility node is a polite live region that
/// stays silent per token and announces the full text once, when [`Self::finish`] is called.
pub struct StreamingText {
    id: WidgetId,
    text: String,
    view: MarkdownView,
    streaming: bool,
    bounds: Rect,
    height: f32,
    revision: u64,
}

impl std::fmt::Debug for StreamingText {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("StreamingText")
            .field("len", &self.text.len())
            .field("streaming", &self.streaming)
            .finish()
    }
}

/// Alias of [`StreamingText`] for static (non-streaming) responses.
pub type TextResponse = StreamingText;

impl StreamingText {
    /// Creates a finished response showing `text`.
    #[must_use]
    pub fn new(text: impl Into<String>) -> Self {
        let text = text.into();
        Self {
            id: WidgetId::next(),
            view: MarkdownView::new(&text),
            text,
            streaming: false,
            bounds: Rect::ZERO,
            height: 0.,
            revision: 0,
        }
    }
    /// Creates an empty response that is already streaming.
    #[must_use]
    pub fn streaming() -> Self {
        let mut s = Self::new("");
        s.streaming = true;
        s
    }
    /// Appends a token or chunk and marks the response as streaming.
    pub fn push(&mut self, chunk: &str) {
        if chunk.is_empty() {
            return;
        }
        self.text.push_str(chunk);
        self.streaming = true;
        self.rebuild();
    }
    /// Replaces the whole text without changing the streaming state.
    pub fn set_text(&mut self, text: impl Into<String>) {
        self.text = text.into();
        self.rebuild();
    }
    /// Marks the response complete (triggers the live-region announcement).
    pub fn finish(&mut self) {
        self.streaming = false;
        self.revision += 1;
    }
    /// Whether tokens are still arriving.
    #[must_use]
    pub fn is_streaming(&self) -> bool {
        self.streaming
    }
    /// The accumulated source text.
    #[must_use]
    pub fn text(&self) -> &str {
        &self.text
    }
    /// Takes the latest activated link target.
    pub fn take_activated_link(&mut self) -> Option<String> {
        self.view.take_activated_link()
    }
    fn rebuild(&mut self) {
        self.view = MarkdownView::new(&self.text);
        self.revision += 1;
    }
    fn caret_height(&self, ctx: &UiContext<'_>) -> f32 {
        if self.streaming {
            font::line_height(ctx.theme.type_scale.copy) + ctx.theme.spacing.s2
        } else {
            0.
        }
    }
    /// Height needed at `width`, including the streaming caret line.
    pub fn fit(&mut self, width: f32, ctx: &UiContext<'_>) -> f32 {
        let body = if self.text.is_empty() {
            0.
        } else {
            self.view.content_height(width, ctx)
        };
        self.height = body + self.caret_height(ctx);
        self.height
    }
    fn body_rect(&self, ctx: &UiContext<'_>) -> Rect {
        let h = (self.bounds.height - self.caret_height(ctx)).max(0.);
        Rect::new(self.bounds.x, self.bounds.y, self.bounds.width, h)
    }
}

impl Widget for StreamingText {
    fn id(&self) -> WidgetId {
        self.id
    }
    fn measure(&self, c: Constraints, _: &UiContext<'_>) -> Size {
        c.constrain(Size::new(c.max_width.min(f32::MAX), self.height))
    }
    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        self.bounds = r;
        let p = &ctx.theme.palette;
        let body = self.body_rect(ctx);
        let fc = child_ctx(ctx, self.id, Some(self.view.id()));
        let mut children = Vec::new();
        if !self.text.is_empty() {
            children.push(self.view.layout(body, &fc));
        }
        let value = if self.streaming {
            ""
        } else {
            self.text.as_str()
        };
        LayoutNode::new(self.id, "Response", WidgetRole::Container, r)
            .with_semantics(
                Semantics::new(AccessRole::Status)
                    .named("Response")
                    .described(if self.streaming {
                        "Generating"
                    } else {
                        "Complete"
                    })
                    .with_text_value(value)
                    .live(LivePoliteness::Polite),
            )
            .with_contrast(p.text, p.bg, false)
            .with_children(children)
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let fc = child_ctx(ctx, self.id, Some(self.view.id()));
        if !self.text.is_empty() {
            self.view.paint(c, &fc);
        }
        if self.streaming {
            let t = ctx.theme;
            let h = font::line_height(t.type_scale.copy);
            let x = self.bounds.x + t.spacing.s2;
            let y = self.bounds.bottom() - h - t.spacing.s1;
            c.fill_rounded_rect(
                Rect::new(x, y, t.focus_width, h),
                crate::CornerRadii::all(t.focus_width * 0.5),
                t.palette.accent,
            );
        }
    }
    fn handle_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        if self.text.is_empty() {
            return EventResponse::IGNORED;
        }
        let fc = child_ctx(ctx, self.id, Some(self.view.id()));
        self.view.handle_event(e, &fc)
    }
}
