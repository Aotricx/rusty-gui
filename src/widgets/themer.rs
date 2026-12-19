//! Subtree theme override wrapper widget.
use crate::{
    AccessAction, Canvas, Constraints, Event, EventResponse, LayoutNode, Rect, Size, Theme,
    UiContext, Widget, WidgetId,
};

/// Replaces only the theme while preserving focus, scale and input density.
pub struct Themer<W> {
    /// Retained subtree.
    pub child: W,
    /// Tokens used for every pass.
    pub theme: Theme,
}
impl<W> Themer<W> {
    /// Wraps a subtree in a local theme.
    pub fn new(child: W, theme: Theme) -> Self {
        Self { child, theme }
    }
}
impl<W: Widget> Widget for Themer<W> {
    fn id(&self) -> WidgetId {
        self.child.id()
    }

    fn wants_tick(&self) -> bool {
        self.child.wants_tick()
    }
    fn measure(&self, l: Constraints, c: &UiContext<'_>) -> Size {
        self.child.measure(
            l,
            &UiContext {
                theme: &self.theme,
                ..*c
            },
        )
    }
    fn layout(&mut self, r: Rect, c: &UiContext<'_>) -> LayoutNode {
        self.child.layout(
            r,
            &UiContext {
                theme: &self.theme,
                ..*c
            },
        )
    }
    fn paint(&self, canvas: &mut Canvas<'_>, c: &UiContext<'_>) {
        self.child.paint(
            canvas,
            &UiContext {
                theme: &self.theme,
                ..*c
            },
        )
    }
    fn handle_event(&mut self, e: &Event, c: &UiContext<'_>) -> EventResponse {
        self.child.handle_event(
            e,
            &UiContext {
                theme: &self.theme,
                ..*c
            },
        )
    }
    fn handle_accessibility_action(
        &mut self,
        t: WidgetId,
        a: &AccessAction,
        c: &UiContext<'_>,
    ) -> EventResponse {
        self.child.handle_accessibility_action(
            t,
            a,
            &UiContext {
                theme: &self.theme,
                ..*c
            },
        )
    }
    fn ime_cursor_rect(&self, c: &UiContext<'_>) -> Option<Rect> {
        self.child.ime_cursor_rect(&UiContext {
            theme: &self.theme,
            ..*c
        })
    }
}
