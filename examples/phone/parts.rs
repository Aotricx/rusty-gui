//! What glues the widgets of the library together here.
use rusty_gui::{AccessAction, AccessRole, Semantics, prelude::*};
use std::{cell::RefCell, collections::VecDeque, rc::Rc};

/// What a page asks the app for.
pub enum Ask {
    /// Show a chat.
    Open(usize),
    Archive(usize),
    Delete(usize),
    /// Turn the mark of an unread chat on or off.
    Mark(usize),
    /// Show the pictures, beginning with one.
    Picture(usize),
    /// Ask whether to sign out.
    SignOut,
}

/// Where the pages put it. The app empties it after every event.
#[derive(Clone, Default)]
pub struct Post(Rc<RefCell<VecDeque<Ask>>>);
impl Post {
    pub fn put(&self, ask: Ask) {
        self.0.borrow_mut().push_back(ask);
    }
    pub fn take(&self) -> Option<Ask> {
        self.0.borrow_mut().pop_front()
    }
}

/// A widget that is reached from outside of the tree as well.
pub struct Shared<W: ?Sized>(Rc<RefCell<W>>);
impl<W: ?Sized> Clone for Shared<W> {
    fn clone(&self) -> Self {
        Self(self.0.clone())
    }
}
impl<W> Shared<W> {
    pub fn new(widget: W) -> Self {
        Self(Rc::new(RefCell::new(widget)))
    }
    pub fn with<R>(&self, act: impl FnOnce(&mut W) -> R) -> R {
        act(&mut self.0.borrow_mut())
    }
}
impl<W: Widget + ?Sized> Widget for Shared<W> {
    fn id(&self) -> WidgetId {
        self.0.borrow().id()
    }
    fn wants_tick(&self) -> bool {
        self.0.borrow().wants_tick()
    }
    fn measure(&self, c: Constraints, ctx: &UiContext<'_>) -> Size {
        self.0.borrow().measure(c, ctx)
    }
    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        self.0.borrow_mut().layout(r, ctx)
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        self.0.borrow().paint(c, ctx);
    }
    fn ime_cursor_rect(&self, ctx: &UiContext<'_>) -> Option<Rect> {
        self.0.borrow().ime_cursor_rect(ctx)
    }
    fn handle_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        self.0.borrow_mut().handle_event(e, ctx)
    }
    fn handle_accessibility_action(
        &mut self,
        target: WidgetId,
        action: &AccessAction,
        ctx: &UiContext<'_>,
    ) -> EventResponse {
        self.0
            .borrow_mut()
            .handle_accessibility_action(target, action, ctx)
    }
}

/// A widget, and what to do with it after everything it handled.
pub struct Watch<W, F> {
    child: W,
    then: F,
}
pub fn watch<W: Widget, F>(child: W, then: F) -> Watch<W, F>
where
    F: FnMut(&mut W, &Event, &UiContext<'_>) -> EventResponse,
{
    Watch { child, then }
}
impl<W: Widget, F> Widget for Watch<W, F>
where
    F: FnMut(&mut W, &Event, &UiContext<'_>) -> EventResponse,
{
    fn id(&self) -> WidgetId {
        self.child.id()
    }
    fn wants_tick(&self) -> bool {
        self.child.wants_tick()
    }
    fn measure(&self, c: Constraints, ctx: &UiContext<'_>) -> Size {
        self.child.measure(c, ctx)
    }
    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        self.child.layout(r, ctx)
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        self.child.paint(c, ctx);
    }
    fn ime_cursor_rect(&self, ctx: &UiContext<'_>) -> Option<Rect> {
        self.child.ime_cursor_rect(ctx)
    }
    fn handle_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        let response = self.child.handle_event(e, ctx);
        response.merge((self.then)(&mut self.child, e, ctx))
    }
    fn handle_accessibility_action(
        &mut self,
        target: WidgetId,
        action: &AccessAction,
        ctx: &UiContext<'_>,
    ) -> EventResponse {
        let response = self.child.handle_accessibility_action(target, action, ctx);
        response.merge((self.then)(&mut self.child, &Event::Wake, ctx))
    }
}

/// One of the places of the app: its name in large letters, and what is there. It keeps clear of
/// the status bar.
pub struct Place<W> {
    title: &'static str,
    id: WidgetId,
    line: Rect,
    pub child: W,
}
impl<W: Widget> Place<W> {
    pub fn new(title: &'static str, child: W) -> Self {
        Self {
            title,
            id: WidgetId::next(),
            line: Rect::ZERO,
            child,
        }
    }
}
impl<W: Widget> Widget for Place<W> {
    fn id(&self) -> WidgetId {
        self.child.id()
    }
    fn wants_tick(&self) -> bool {
        self.child.wants_tick()
    }
    fn measure(&self, c: Constraints, _: &UiContext<'_>) -> Size {
        c.constrain(Size::new(c.max_width, c.max_height))
    }
    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        let (t, safe) = (ctx.theme, rusty_gui::overlay::safe_area());
        let size = t.type_scale.display;
        let top = r.y + (safe.top - r.y).max(0.) + t.spacing.s3;
        let h = rusty_gui::font::line_height(size);
        // A phone on its side with the keyboard open has no room for a name.
        let low = rusty_gui::overlay::keyboard_height() > 0. && r.height < h * 8.;
        self.line = Rect::new(
            r.x + t.spacing.s4,
            top,
            r.width - t.spacing.s8,
            if low { 0. } else { h },
        );
        let y = if low {
            r.y + (safe.top - r.y).max(0.)
        } else {
            self.line.bottom() + t.spacing.s2
        };
        let below = Rect::new(r.x, y, r.width, (r.bottom() - y).max(0.));
        let p = &t.palette;
        let title = LayoutNode::new(self.id, self.title, WidgetRole::Text, self.line)
            .with_semantics(Semantics::new(AccessRole::Heading(1)))
            .with_contrast(p.text, p.bg, true);
        let mut all = vec![self.child.layout(below, ctx)];
        if !low {
            all.insert(0, title);
        }
        LayoutNode::new(self.id(), self.title, WidgetRole::Container, r).with_children(all)
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        if self.line.height > 0. {
            c.draw_text(
                self.title,
                Point::new(self.line.x, self.line.y),
                t.type_scale.display,
                FontWeight::SemiBold,
                t.palette.text,
            );
        }
        self.child.paint(c, ctx);
    }
    fn ime_cursor_rect(&self, ctx: &UiContext<'_>) -> Option<Rect> {
        self.child.ime_cursor_rect(ctx)
    }
    fn handle_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        self.child.handle_event(e, ctx)
    }
    fn handle_accessibility_action(
        &mut self,
        target: WidgetId,
        action: &AccessAction,
        ctx: &UiContext<'_>,
    ) -> EventResponse {
        self.child.handle_accessibility_action(target, action, ctx)
    }
}
