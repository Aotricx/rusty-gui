//! What the samples that do something share: widgets below each other, and a script.
use rusty_gui::{AccessAction, Router, input::RouteItem, prelude::*};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

thread_local! {
    /// The stage with something open that reaches over what is around it.
    static RAISED: Cell<Option<WidgetId>> = const { Cell::new(None) };
    /// Whether the keyboard comes from below, with Shift+Tab.
    static BACK: Cell<bool> = const { Cell::new(false) };
}
/// Says from which side the group that gains the focus next is entered.
#[allow(dead_code)]
pub fn enter(back: bool) {
    BACK.set(back);
}
/// Gives the keyboard to the first or last part of a group that has just got it.
#[allow(dead_code)]
pub fn entered<K: Clone + PartialEq>(
    router: &mut Router<K>,
    group: WidgetId,
    items: &mut [RouteItem<'_, K>],
    e: &Event,
    ctx: &UiContext<'_>,
) {
    if matches!(e, Event::FocusGained) && ctx.is_focused(group) && router.focused().is_none() {
        router.traverse(group, items, BACK.get(), ctx);
    }
}
/// The stage that must hear of everything first and be painted last, until it is closed.
#[allow(dead_code)]
pub fn raised() -> Option<WidgetId> {
    RAISED.get()
}

/// Widgets below each other, and the script that ties them together.
pub struct Stage<S> {
    id: WidgetId,
    pub parts: S,
    rects: Vec<Rect>,
    router: Router<usize>,
    play: fn(&mut S, f32) -> bool,
    runs: fn(&S) -> bool,
}
/// The widgets of a [`Stage`], in the order they are shown.
pub trait Parts {
    fn all(&self) -> Vec<&dyn Widget>;
    fn all_mut(&mut self) -> Vec<&mut dyn Widget>;
    /// The one that has something open above the others.
    fn front(&self) -> Option<usize> {
        None
    }
    /// Whether that reaches over the other samples too.
    fn reaches(&self) -> bool {
        false
    }
}
impl<S: Parts> Stage<S> {
    pub fn new(parts: S, play: fn(&mut S, f32) -> bool, runs: fn(&S) -> bool) -> Self {
        Self {
            id: WidgetId::next(),
            parts,
            rects: Vec::new(),
            router: Router::new(),
            play,
            runs,
        }
    }
    /// Runs the script once, so that a still picture shows something.
    #[allow(dead_code)]
    pub fn started(mut self) -> Self {
        (self.play)(&mut self.parts, 0.);
        self
    }
    fn child<'a>(&self, ctx: &UiContext<'a>) -> UiContext<'a> {
        let all = self.parts.all();
        let front = self.parts.front();
        let focus = (front.as_ref().or(self.router.focused())).and_then(|i| all.get(*i));
        self.router.paint_ctx(self.id, focus.map(|w| w.id()), ctx)
    }
    fn after(&mut self, mut r: EventResponse, dt: f32) -> EventResponse {
        r.needs_repaint |= (self.play)(&mut self.parts, dt);
        r.request_tick |= self.wants_tick();
        self.tell();
        r
    }
    fn tell(&self) {
        if self.parts.front().is_some() && self.parts.reaches() {
            RAISED.set(Some(self.id));
        } else if RAISED.get() == Some(self.id) {
            RAISED.set(None);
        }
    }
    /// Places the parts below each other, small ones such as buttons side by side, and returns
    /// the size of it all.
    fn place(&self, r: Rect, ctx: &UiContext<'_>, mut put: impl FnMut(Rect)) -> Size {
        let gap = ctx.theme.spacing.s4;
        let room = Constraints::loose(Size::new(r.width, f32::INFINITY));
        let sizes: Vec<_> = (self.parts.all().iter())
            .map(|w| w.measure(room, ctx))
            .collect();
        let small =
            |s: &Size| s.height <= ctx.theme.control_heights.touch && s.width <= r.width * 0.45;
        let (mut i, mut y, mut most) = (0, r.y, 0_f32);
        while i < sizes.len() {
            let (from, mut wide) = (i, sizes[i].width);
            i += 1;
            while i < sizes.len()
                && small(&sizes[i - 1])
                && small(&sizes[i])
                && wide + gap + sizes[i].width <= r.width
            {
                wide += gap + sizes[i].width;
                i += 1;
            }
            let high = sizes[from..i].iter().fold(0_f32, |m, s| m.max(s.height));
            let mut x = r.x + (r.width - wide) * 0.5;
            for size in &sizes[from..i] {
                let y = y + (high - size.height) * 0.5;
                put(Rect::new(x, y, size.width, size.height));
                x += size.width + gap;
            }
            most = most.max(wide);
            y += high + gap;
        }
        Size::new(most, (y - gap - r.y).max(0.))
    }
}
impl<S> Drop for Stage<S> {
    fn drop(&mut self) {
        if RAISED.get() == Some(self.id) {
            RAISED.set(None);
        }
    }
}
impl<S: Parts> Widget for Stage<S> {
    fn id(&self) -> WidgetId {
        self.id
    }
    fn wants_tick(&self) -> bool {
        (self.runs)(&self.parts) || self.parts.all().iter().any(|w| w.wants_tick())
    }
    fn measure(&self, c: Constraints, ctx: &UiContext<'_>) -> Size {
        let size = self.place(Rect::new(0., 0., c.max_width, 0.), ctx, |_| {});
        // All of the width: what stands side by side depends on it.
        c.constrain(Size::new(c.max_width, size.height))
    }
    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        let mut rects = Vec::new();
        self.place(r, ctx, |r| rects.push(r));
        self.rects = rects;
        let child = self.child(ctx);
        let nodes = (self.parts.all_mut().into_iter().zip(&self.rects))
            .map(|(w, r)| w.layout(*r, &child))
            .collect();
        LayoutNode::new(self.id, "Stage", WidgetRole::Container, r).with_children(nodes)
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let child = self.child(ctx);
        let all = self.parts.all();
        for w in &all {
            w.paint(c, &child);
        }
        if let Some(w) = self.parts.front().and_then(|i| all.get(i)) {
            w.paint(c, &child);
        }
    }
    fn handle_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        let dt = match e {
            Event::Tick { dt_ms } => *dt_ms,
            _ => 0.,
        };
        if let (Some(i), false) = (self.parts.front(), matches!(e, Event::Tick { .. })) {
            let child = self.child(ctx);
            let r = (self.parts.all_mut().into_iter().nth(i))
                .map_or(EventResponse::IGNORED, |w| w.handle_event(e, &child));
            return self.after(r, dt);
        }
        let mut items: Vec<RouteItem<'_, usize>> = (self.parts.all_mut().into_iter())
            .zip(&self.rects)
            .enumerate()
            .map(|(i, (w, r))| RouteItem::leaf(i, *r, w))
            .collect();
        entered(&mut self.router, self.id, &mut items, e, ctx);
        let r = self.router.route(self.id, &mut items, e, ctx);
        self.after(r, dt)
    }
    fn handle_accessibility_action(
        &mut self,
        target: WidgetId,
        action: &AccessAction,
        ctx: &UiContext<'_>,
    ) -> EventResponse {
        let child = self.child(ctx);
        let mut response = EventResponse::IGNORED;
        for (i, w) in self.parts.all_mut().into_iter().enumerate() {
            let r = w.handle_accessibility_action(target, action, &child);
            if r.handled || r.request_focus {
                if r.request_focus {
                    self.router.set_focused(Some(i));
                }
                response = r;
                break;
            }
        }
        self.after(response, 0.)
    }
}

/// A widget that lies on a page and that the app still talks to.
#[allow(dead_code)]
pub struct Held<W>(Rc<RefCell<W>>);
#[allow(dead_code)]
impl<W> Held<W> {
    pub fn new(w: W) -> Self {
        Self(Rc::new(RefCell::new(w)))
    }
    pub fn share(&self) -> Self {
        Self(self.0.clone())
    }
    pub fn with<T>(&self, f: impl FnOnce(&mut W) -> T) -> T {
        f(&mut self.0.borrow_mut())
    }
}
impl<W: Widget> Widget for Held<W> {
    fn id(&self) -> WidgetId {
        self.0.borrow().id()
    }
    fn measure(&self, c: Constraints, ctx: &UiContext<'_>) -> Size {
        self.0.borrow().measure(c, ctx)
    }
    fn fills_width(&self) -> bool {
        self.0.borrow().fills_width()
    }
    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        self.0.borrow_mut().layout(r, ctx)
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        self.0.borrow().paint(c, ctx);
    }
    fn wants_tick(&self) -> bool {
        self.0.borrow().wants_tick()
    }
    fn tick_interval_ms(&self) -> Option<f32> {
        self.0.borrow().tick_interval_ms()
    }
    fn ime_cursor_rect(&self, ctx: &UiContext<'_>) -> Option<Rect> {
        self.0.borrow().ime_cursor_rect(ctx)
    }
    fn handle_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        self.0.borrow_mut().handle_event(e, ctx)
    }
    fn handle_accessibility_action(
        &mut self,
        id: WidgetId,
        action: &AccessAction,
        ctx: &UiContext<'_>,
    ) -> EventResponse {
        let mut own = self.0.borrow_mut();
        own.handle_accessibility_action(id, action, ctx)
    }
}

/// Something that wants all of a screen, in a frame of its own height.
#[allow(dead_code)]
pub struct Screen<W>(pub W, pub f32);
impl<W: Widget> Widget for Screen<W> {
    fn id(&self) -> WidgetId {
        self.0.id()
    }
    fn measure(&self, c: Constraints, _: &UiContext<'_>) -> Size {
        let high = if c.max_height.is_finite() {
            c.max_height
        } else {
            self.1
        };
        c.constrain(Size::new(c.max_width.min(900.), high))
    }
    fn fills_width(&self) -> bool {
        true
    }
    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        self.0.layout(r, ctx)
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        self.0.paint(c, ctx);
    }
    fn wants_tick(&self) -> bool {
        self.0.wants_tick()
    }
    fn tick_interval_ms(&self) -> Option<f32> {
        self.0.tick_interval_ms()
    }
    fn ime_cursor_rect(&self, ctx: &UiContext<'_>) -> Option<Rect> {
        self.0.ime_cursor_rect(ctx)
    }
    fn handle_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        self.0.handle_event(e, ctx)
    }
    fn handle_accessibility_action(
        &mut self,
        id: WidgetId,
        action: &AccessAction,
        ctx: &UiContext<'_>,
    ) -> EventResponse {
        self.0.handle_accessibility_action(id, action, ctx)
    }
}
