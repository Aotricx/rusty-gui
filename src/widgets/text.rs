//! Selectable labels backed by the same layout and selection engine as rich text.
use super::rich_text::{RichText, TextSpan};
use crate::{
    Canvas, Constraints, Event, EventResponse, FontWeight, LayoutNode, Rect, Size, Tone, UiContext,
    Widget, WidgetId, clipboard::Clipboard, text::WrapMode,
};

/// Read-only, selectable label. Word wrapping is enabled by default.
pub struct Text(RichText);
impl Text {
    /// Creates a selectable label.
    pub fn new(text: impl Into<String>) -> Self {
        Self(RichText::new([TextSpan::new(text)]))
    }
    /// Shows other words. What was selected in the old ones is let go.
    pub fn set_text(&mut self, text: impl Into<String>) {
        let span = self.0.spans[0].clone().with_text(text);
        self.0.set_spans([span]);
    }
    pub(super) fn center_single_line(mut self) -> Self {
        self.0.center_single_line = true;
        self
    }
    /// Sets the semantic text tone.
    #[must_use]
    pub fn tone(mut self, tone: Tone) -> Self {
        self.0.spans[0].tone = Some(tone);
        self
    }
    /// Sets the text weight.
    #[must_use]
    pub fn weight(mut self, weight: FontWeight) -> Self {
        self.0.spans[0].weight = weight;
        self
    }
    /// Sets the wrapping strategy.
    #[must_use]
    pub fn wrap(mut self, wrap: WrapMode) -> Self {
        self.0.wrap = wrap;
        self
    }
    /// Fits a single line using an ellipsis. Select All still copies the original source.
    #[must_use]
    pub fn ellipsis(mut self, enabled: bool) -> Self {
        self.0.ellipsis = enabled;
        self
    }
    /// Sets an explicit font size in logical pixels, e.g. a heading size from the type scale.
    #[must_use]
    pub fn with_font_size(mut self, size: f32) -> Self {
        self.0 = self.0.with_font_size(size);
        self
    }
    /// Lets Tab stop here, so that the keyboard can select and copy the text, such as a code or an
    /// error that people pass on. A click or a screen reader always gets there.
    #[must_use]
    pub fn with_tab_stop(mut self, stops: bool) -> Self {
        self.0 = self.0.with_tab_stop(stops);
        self
    }
    /// Multiplies the effective font size.
    #[must_use]
    pub fn with_scale(mut self, scale: f32) -> Self {
        self.0 = self.0.with_scale(scale);
        self
    }
    /// Replaces the default system clipboard.
    #[must_use]
    pub fn with_clipboard(self, clipboard: impl Clipboard + 'static) -> Self {
        Self(self.0.with_clipboard(clipboard))
    }
    /// Returns the selected substring.
    #[must_use]
    pub fn selected_text(&self) -> &str {
        self.0.selected_text()
    }
    /// Returns the displayed string after layout and truncation.
    #[must_use]
    pub fn display_text(&self) -> &str {
        self.0.display_text()
    }
    /// Number of visual lines.
    #[must_use]
    pub fn line_count(&self) -> usize {
        self.0.line_count()
    }
}
impl Widget for Text {
    fn id(&self) -> WidgetId {
        self.0.id()
    }
    fn measure(&self, c: Constraints, ctx: &UiContext<'_>) -> Size {
        self.0.measure(c, ctx)
    }
    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        self.0.layout(r, ctx)
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        self.0.paint(c, ctx);
    }
    fn handle_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        self.0.handle_event(e, ctx)
    }
}
