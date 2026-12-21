//! Markdown response text that grows as tokens arrive.

use super::chat_kit::child_ctx;
use crate::{
    AccessAction, AccessRole, Canvas, Constraints, Event, EventResponse, LayoutNode,
    LivePoliteness, MarkdownView, Rect, Semantics, Size, UiContext, Widget, WidgetId, WidgetRole,
    font,
    markdown::{Block, Document, parse},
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
    /// The view is behind the text.
    stale: bool,
    source: Parsed,
}

/// Parsing progress, so each new chunk costs only the block still being written.
#[derive(Default)]
struct Parsed {
    /// Blocks that later text can no longer change, and the bytes they came from.
    blocks: Vec<Block>,
    len: usize,
    /// Bytes of complete lines already looked at, and the code fence open there.
    scanned: usize,
    fence: Option<(u8, usize)>,
}

impl Parsed {
    /// The document for `text`, which only ever grew since the last call.
    fn document(&mut self, text: &str) -> Document {
        let mut boundary = self.len;
        while let Some(n) = text[self.scanned..].find('\n') {
            let line = text[self.scanned..self.scanned + n].trim();
            self.scanned += n + 1;
            match self.fence {
                Some((mark, count)) => {
                    if line.len() >= count && line.bytes().all(|b| b == mark) {
                        self.fence = None;
                    }
                }
                // A blank line outside a fence ends every block.
                None if line.is_empty() => boundary = self.scanned,
                None if line.starts_with("```") || line.starts_with("~~~") => {
                    let mark = line.as_bytes()[0];
                    self.fence = Some((mark, line.bytes().take_while(|&b| b == mark).count()));
                }
                None => {}
            }
        }
        if boundary > self.len {
            self.blocks.extend(parse(&text[self.len..boundary]).blocks);
            self.len = boundary;
        }
        let mut blocks = self.blocks.clone();
        blocks.extend(parse(&text[self.len..]).blocks);
        Document { blocks }
    }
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
            stale: false,
            source: Parsed::default(),
        }
    }
    /// Creates an empty response that is already streaming.
    #[must_use]
    pub fn streaming() -> Self {
        let mut s = Self::new("");
        s.streaming = true;
        s
    }
    /// Appends a token or chunk and marks the response as streaming. The next layout shows it.
    pub fn push(&mut self, chunk: &str) {
        if chunk.is_empty() {
            return;
        }
        self.text.push_str(chunk);
        self.streaming = true;
        self.stale = true;
    }
    /// Replaces the whole text without changing the streaming state.
    pub fn set_text(&mut self, text: impl Into<String>) {
        self.text = text.into();
        self.reparse();
    }
    /// Marks the response complete (triggers the live-region announcement).
    pub fn finish(&mut self) {
        self.streaming = false;
        // The finished text is read as a whole, exactly as `new` would.
        self.reparse();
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
    pub(crate) fn has_links(&self) -> bool {
        self.view.has_links()
    }
    pub(crate) fn focus_edge(&mut self, first: bool) {
        self.view.focus_edge(first);
    }
    /// Takes the latest activated link target, only ever a safe one.
    pub fn take_activated_link(&mut self) -> Option<String> {
        self.view.take_activated_link()
    }
    fn reparse(&mut self) {
        self.source = Parsed::default();
        self.stale = true;
    }
    /// Brings the view up to the text.
    fn sync(&mut self) {
        if std::mem::take(&mut self.stale) {
            let document = self.source.document(&self.text);
            self.view.set_document(document);
        }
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
        self.sync();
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
        self.sync();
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
    fn handle_accessibility_action(
        &mut self,
        target: WidgetId,
        action: &AccessAction,
        ctx: &UiContext<'_>,
    ) -> EventResponse {
        if target == self.id {
            return crate::widget::keyboard_action(self, target, action, ctx);
        }
        let fc = child_ctx(ctx, self.id, Some(self.view.id()));
        self.view.handle_accessibility_action(target, action, &fc)
    }
    fn handle_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        if self.text.is_empty() {
            return EventResponse::IGNORED;
        }
        let fc = child_ctx(ctx, self.id, Some(self.view.id()));
        self.view.handle_event(e, &fc)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = "# Title\n\nSome **bold** and a [link](https://example.com).\n\
        \n- one\n- two\n\n```rust\nlet a = 1;\n\n\nlet b = 2;\n```\n\n\
        ~~~~\n~~~\n\nstill code\n~~~~\n> quote\n\n| a | b |\n|---|---|\n| 1 | 2 |\n\ntail";

    #[test]
    fn every_partial_stream_reads_like_the_whole_text() {
        let mut s = StreamingText::streaming();
        for c in SAMPLE.chars() {
            s.push(&c.to_string());
            s.sync();
            assert_eq!(s.view.document(), &parse(&s.text), "{:?}", s.text);
        }
        s.finish();
        s.sync();
        assert_eq!(s.view.document(), &parse(SAMPLE));
    }

    #[test]
    fn tokens_between_layouts_are_parsed_once_and_settled_blocks_never_again() {
        let mut s = StreamingText::streaming();
        for _ in 0..10_000 {
            s.push("word\n\n");
        }
        assert!(s.view.document().blocks.is_empty(), "nothing parsed yet");
        s.sync();
        assert_eq!(s.view.document().blocks.len(), 10_000);
        assert_eq!(s.source.len, s.text.len());
    }
}
