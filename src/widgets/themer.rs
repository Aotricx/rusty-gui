//! Subtree theme override wrapper widget.
use crate::{
    AccessAction, Canvas, Constraints, Event, EventResponse, LayoutNode, Rect, Size, Theme,
    UiContext, Widget, WidgetId,
};

/// Replaces the theme while preserving focus, scale, input density and
/// any inherited reduced-motion preference.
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
// Keep the common path borrowed. An ancestor can suppress motion without
// overwriting the subtree's preference when normal motion returns.
pub(super) fn effective<'a>(theme: &'a Theme, ctx: &UiContext<'_>) -> std::borrow::Cow<'a, Theme> {
    if ctx.theme.motion.reduced && !theme.motion.reduced {
        let mut quiet = theme.clone();
        quiet.motion.reduced = true;
        std::borrow::Cow::Owned(quiet)
    } else {
        std::borrow::Cow::Borrowed(theme)
    }
}
impl<W: Widget> Widget for Themer<W> {
    fn id(&self) -> WidgetId {
        self.child.id()
    }

    fn wants_tick(&self) -> bool {
        self.child.wants_tick()
    }
    fn fills_width(&self) -> bool {
        self.child.fills_width()
    }
    fn measure(&self, l: Constraints, c: &UiContext<'_>) -> Size {
        self.child.measure(
            l,
            &UiContext {
                theme: &effective(&self.theme, c),
                ..*c
            },
        )
    }
    fn layout(&mut self, r: Rect, c: &UiContext<'_>) -> LayoutNode {
        self.child.layout(
            r,
            &UiContext {
                theme: &effective(&self.theme, c),
                ..*c
            },
        )
    }
    fn paint(&self, canvas: &mut Canvas<'_>, c: &UiContext<'_>) {
        self.child.paint(
            canvas,
            &UiContext {
                theme: &effective(&self.theme, c),
                ..*c
            },
        )
    }
    fn handle_event(&mut self, e: &Event, c: &UiContext<'_>) -> EventResponse {
        self.child.handle_event(
            e,
            &UiContext {
                theme: &effective(&self.theme, c),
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
                theme: &effective(&self.theme, c),
                ..*c
            },
        )
    }
    fn ime_cursor_rect(&self, c: &UiContext<'_>) -> Option<Rect> {
        self.child.ime_cursor_rect(&UiContext {
            theme: &effective(&self.theme, c),
            ..*c
        })
    }
}
