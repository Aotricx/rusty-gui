use crate::{
    AccessAction, AccessActionKind, AccessRole, Animated, BackPhase, Canvas, Constraints, Easing,
    Event, EventResponse, IconButton, IconButtonVariant, IconName, Key, LayoutNode, Pace, Point,
    Rect, Semantics, Size, UiContext, Widget, WidgetId, WidgetRole, font,
    overlay::safe_area,
    widgets::{card::text_node, label},
};

struct Page {
    title: String,
    child: Box<dyn Widget>,
}

/// Pages on top of each other, as a phone shows a list and then what was chosen in it.
///
/// A new page comes in from the right and stays until the person goes back: with the arrow over it,
/// a swipe from the left edge on an iPhone, the back gesture of Android, or Escape. The page below
/// keeps everything as it was.
pub struct PageStack {
    id: WidgetId,
    pages: Vec<Page>,
    back: IconButton,
    /// How far the upper page is out, from 0 to 1.
    out: Animated<f32>,
    /// The upper page is on its way out for good.
    leaving: bool,
    /// The keyboard is on the arrow and not in the page.
    on_back: bool,
    pressed: bool,
    changed: Option<usize>,
    bounds: Rect,
    /// The arrow and the title of the upper page.
    bar: Rect,
    /// Where the upper page begins while it moves.
    edge: f32,
}

impl PageStack {
    /// Creates a stack with its lowest page.
    #[must_use]
    pub fn new(root: impl Widget + 'static) -> Self {
        Self {
            id: WidgetId::next(),
            pages: vec![Page {
                title: String::new(),
                child: Box::new(root),
            }],
            back: IconButton::new(IconName::ChevronLeft, "Back")
                .with_variant(IconButtonVariant::Ghost),
            out: Animated::new(0., Pace::Slow, Easing::EaseOutCubic),
            leaving: false,
            on_back: false,
            pressed: false,
            changed: None,
            bounds: Rect::ZERO,
            bar: Rect::ZERO,
            edge: 0.,
        }
    }
    /// How many pages lie on top of each other, at least one.
    #[must_use]
    pub fn depth(&self) -> usize {
        self.pages.len() - usize::from(self.leaving)
    }
    /// The number of pages that is left after a person went back, once.
    pub fn take_change(&mut self) -> Option<usize> {
        self.changed.take()
    }
    /// Shows a page over the others. Merge the response into the one of the event that is handled.
    pub fn push(
        &mut self,
        title: impl Into<String>,
        page: impl Widget + 'static,
        ctx: &UiContext<'_>,
    ) -> EventResponse {
        self.finish();
        let lost = self.quiet(ctx);
        self.pages.push(Page {
            title: title.into(),
            child: Box::new(page),
        });
        self.on_back = false;
        self.out.snap_to(1.);
        self.out.set_target(0., &ctx.theme.motion);
        EventResponse {
            handled: true,
            needs_repaint: true,
            request_tick: self.out.active(),
            release_focus: ctx.is_focused(self.id),
            ..lost
        }
    }
    /// Takes the upper page away. Does nothing on the lowest one.
    pub fn pop(&mut self, ctx: &UiContext<'_>) -> EventResponse {
        if self.depth() < 2 {
            return EventResponse::IGNORED;
        }
        let lost = self.quiet(ctx);
        self.leaving = true;
        self.on_back = false;
        self.out.set_target(1., &ctx.theme.motion);
        if !self.out.active() {
            self.finish();
        }
        EventResponse {
            handled: true,
            needs_repaint: true,
            request_tick: self.out.active(),
            release_focus: ctx.is_focused(self.id),
            ..lost
        }
    }
    /// Tells the upper page that neither the keyboard nor the pointer is on it any more.
    fn quiet(&mut self, ctx: &UiContext<'_>) -> EventResponse {
        self.pressed = false;
        self.back.handle_event(&Event::FocusLost, ctx);
        let sub = self.context(ctx);
        let away = Event::PointerMove(Point::new(-1., -1.));
        self.pages
            .last_mut()
            .map_or(EventResponse::IGNORED, |page| {
                let lost = page.child.handle_event(&Event::FocusLost, &sub);
                lost.merge(page.child.handle_event(&away, &sub))
            })
    }
    fn go_back(&mut self, ctx: &UiContext<'_>) -> EventResponse {
        let response = self.pop(ctx);
        if response.handled {
            self.changed = Some(self.depth());
        }
        response
    }
    fn finish(&mut self) {
        if std::mem::take(&mut self.leaving) && self.pages.len() > 1 {
            self.pages.pop();
        }
        self.out.snap_to(0.);
    }
    fn context<'a>(&self, ctx: &UiContext<'a>) -> UiContext<'a> {
        let on = if self.on_back {
            Some(self.back.id())
        } else {
            self.pages.last().map(|p| p.child.id())
        };
        UiContext {
            focused: if ctx.is_focused(self.id) {
                on
            } else {
                ctx.focused
            },
            ..*ctx
        }
    }
    fn bar_height(ctx: &UiContext<'_>) -> f32 {
        ctx.control_height() + ctx.theme.spacing.s1
    }
    fn moving(&self) -> bool {
        self.pages.len() > 1 && self.out.value() > 0.
    }
    /// Follows the gesture of the system that goes back.
    fn gesture(&mut self, phase: BackPhase, ctx: &UiContext<'_>) -> EventResponse {
        match phase {
            BackPhase::Moved(part) if !self.leaving && self.pages.len() > 1 => {
                self.out.snap_to(part.clamp(0., 1.));
                EventResponse::HANDLED_REPAINT
            }
            BackPhase::Cancelled if !self.leaving => {
                self.out.set_target(0., &ctx.theme.motion);
                EventResponse {
                    request_tick: self.out.active(),
                    ..EventResponse::HANDLED_REPAINT
                }
            }
            BackPhase::Done => self.go_back(ctx),
            _ => EventResponse {
                handled: self.pages.len() > 1,
                request_tick: self.out.active(),
                ..EventResponse::IGNORED
            },
        }
    }
}

impl Widget for PageStack {
    fn id(&self) -> WidgetId {
        self.id
    }
    fn wants_tick(&self) -> bool {
        self.out.active() || self.pages.last().is_some_and(|p| p.child.wants_tick())
    }
    fn measure(&self, c: Constraints, ctx: &UiContext<'_>) -> Size {
        let bar = if self.pages.len() > 1 {
            Self::bar_height(ctx) + safe_area().top
        } else {
            0.
        };
        let inner = Constraints {
            max_height: (c.max_height - bar).max(0.),
            min_height: 0.,
            ..c
        };
        let page = self.pages.last();
        let height = page.map_or(0., |p| p.child.measure(inner, ctx).height);
        c.constrain(Size::new(c.max_width, height + bar))
    }
    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        self.bounds = r;
        let sub = self.context(ctx);
        let t = ctx.theme;
        let mut node = LayoutNode::new(self.id, "PageStack", WidgetRole::Container, r);
        let n = self.pages.len();
        // A page over the others keeps clear of the status bar and of a cut-out at the side. The
        // lowest one has the whole area and does so itself.
        let safe = safe_area();
        let pad = (safe.top - r.y).max(0.);
        let left = (safe.left - r.x).max(0.);
        let place = |r: Rect, i: usize| {
            if i == 0 {
                return r;
            }
            let bar = pad + Self::bar_height(ctx);
            Rect::new(
                r.x + left,
                r.y + bar,
                (r.width - left - safe.right).max(0.),
                (r.height - bar).max(0.),
            )
        };
        if self.moving() {
            // It only shows behind the page that moves.
            let x = r.x - r.width * 0.3 * (1. - self.out.value());
            let under = Rect::new(x, r.y, r.width, r.height);
            if let Some(page) = self.pages.get_mut(n - 2) {
                page.child.layout(place(under, n - 2), &sub);
            }
        }
        let x = r.x + (r.width * self.out.value()).round();
        // What is out of the window is not part of the page a person hears.
        let over = Rect::new(x, r.y, r.width, r.height);
        self.edge = x;
        if self.moving() {
            node = node.with_clip_policy(crate::ClipPolicy::ScrollViewport);
        }
        if n > 1 {
            let side = ctx.control_height();
            let wide = place(over, n - 1);
            self.bar = Rect::new(wide.x, r.y + pad, wide.width, Self::bar_height(ctx));
            let arrow = Rect::new(wide.x, r.y + pad, side, side);
            node.children.push(self.back.layout(arrow, &sub));
            let title = self.title(ctx);
            let text = self.pages.last().map_or("", |p| &p.title);
            let p = &t.palette;
            node.children
                .push(text_node(self.id, text, title, p.text, p.bg));
            node = node.with_semantics(
                Semantics::new(AccessRole::Group)
                    .named(text)
                    .with_actions(&[AccessActionKind::Back]),
            );
        }
        if let Some(page) = self.pages.last_mut() {
            node.children
                .push(page.child.layout(place(over, n - 1), &sub));
        }
        node
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let sub = self.context(ctx);
        let (t, r) = (ctx.theme, self.bounds);
        let n = self.pages.len();
        let moving = self.moving();
        if moving {
            c.push_clip(r);
            if let Some(page) = self.pages.get(n - 2) {
                page.child.paint(c, &sub);
            }
            if n > 2 {
                self.paint_title(c, n - 2, ctx);
            }
            let shade = 1. - self.out.value();
            let x = self.edge;
            let dim = t.palette.scrim.with_alpha(0.);
            c.fill_rect(r, dim.mix(t.palette.scrim, shade * 0.5));
            let over = Rect::new(x, r.y, r.width, r.height);
            c.fill_rect(over, t.palette.bg);
            let line = Rect::new(x - t.border_width(), r.y, t.border_width(), r.height);
            c.fill_rect(line, t.palette.border);
        }
        if let Some(page) = self.pages.last() {
            page.child.paint(c, &sub);
        }
        if n > 1 {
            self.back.paint(c, &sub);
            self.paint_title(c, n - 1, ctx);
        }
        if moving {
            c.pop_clip();
        }
    }
    fn ime_cursor_rect(&self, ctx: &UiContext<'_>) -> Option<Rect> {
        let page = self.pages.last().filter(|_| !self.on_back)?;
        page.child.ime_cursor_rect(&self.context(ctx))
    }
    fn handle_accessibility_action(
        &mut self,
        target: WidgetId,
        action: &AccessAction,
        ctx: &UiContext<'_>,
    ) -> EventResponse {
        if let (AccessAction::Back(phase), true) = (action, target == self.id) {
            return self.gesture(*phase, ctx);
        }
        if self.pages.len() > 1 && target == self.back.id() {
            let sub = self.context(ctx);
            let response = self.back.handle_accessibility_action(target, action, &sub);
            self.on_back |= response.request_focus;
            if self.back.was_clicked() {
                return self.go_back(ctx);
            }
            return response;
        }
        let sub = self.context(ctx);
        let Some(page) = self.pages.last_mut() else {
            return EventResponse::IGNORED;
        };
        let response = page.child.handle_accessibility_action(target, action, &sub);
        self.on_back &= !response.request_focus;
        response
    }
    fn handle_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        if let Event::Tick { dt_ms } = *e {
            let moved = self.out.active();
            let more = self.out.advance(dt_ms, &ctx.theme.motion);
            if moved && !more && self.leaving {
                self.finish();
            }
            let mut response = self.input(e, ctx);
            response.needs_repaint |= moved;
            response.request_tick |= more;
            return response;
        }
        let mut response = self.input(e, ctx);
        // The host replaces the request for frames with every event.
        response.request_tick |= self.out.active();
        response
    }
}
impl PageStack {
    fn title(&self, ctx: &UiContext<'_>) -> Rect {
        let (s, side) = (ctx.theme.spacing, ctx.control_height());
        let h = font::line_height(ctx.theme.type_scale.heading);
        let x = self.bar.x + side + s.s1;
        let w = (self.bar.right() - x - s.s3).max(0.);
        Rect::new(x, self.bar.y + (side - h) * 0.5, w, h)
    }
    fn paint_title(&self, c: &mut Canvas<'_>, i: usize, ctx: &UiContext<'_>) {
        let mut place = self.title(ctx);
        if i + 1 < self.pages.len() {
            place.x += self.bounds.x - self.edge;
        }
        let Some(page) = self.pages.get(i) else {
            return;
        };
        let t = ctx.theme;
        label(
            c,
            place,
            &page.title,
            t.type_scale.heading,
            t.palette.text,
            false,
        );
    }
    fn input(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        let sub = self.context(ctx);
        // Nothing is pressed while the pages move.
        let press = matches!(
            e,
            Event::PointerDown { .. } | Event::MultiClick { .. } | Event::Scroll { .. }
        );
        if self.moving() && press {
            return EventResponse {
                handled: true,
                ..EventResponse::IGNORED
            };
        }
        let mut response = EventResponse::IGNORED;
        if self.pages.len() > 1 {
            let key = matches!(e, Event::KeyDown { .. } | Event::KeyUp { .. });
            if !key || self.on_back {
                response = self.back.handle_event(e, &sub);
                self.on_back |= response.request_focus;
            }
            if self.back.was_clicked() {
                return self.go_back(ctx);
            }
            if response.handled && matches!(e, Event::PointerDown { .. } | Event::KeyDown { .. }) {
                return response;
            }
            let on_bar = |p: Point| self.bar.contains_half_open(p);
            if press && e.pointer_position().is_some_and(on_bar) {
                return response;
            }
        }
        let Some(page) = self.pages.last_mut() else {
            return response;
        };
        let own = page.child.handle_event(e, &sub);
        if own.request_focus {
            self.on_back = false;
        }
        match e {
            Event::PointerDown { .. } => self.pressed = own.handled,
            Event::PointerUp { .. } => self.pressed = false,
            _ => {}
        }
        let response = response.merge(own);
        let Event::KeyDown { key, modifiers, .. } = e else {
            return response;
        };
        let back = match key {
            Key::Escape => true,
            Key::ArrowLeft => modifiers.alt,
            Key::Character('[') => modifiers.meta,
            _ => false,
        };
        if back && !response.handled && self.depth() > 1 {
            return self.go_back(ctx);
        }
        response
    }
}
