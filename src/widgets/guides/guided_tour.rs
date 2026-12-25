//! A walk through a window: one thing after the other in the light, with a few words to each.
use super::{Glide, Wrap};
use crate::widgets::{
    dialog::{Layer, place, surface},
    line_label,
};
use crate::{
    AccessAction, AccessRole, Button, ButtonVariant, Canvas, Constraints, CornerRadii, Event,
    EventResponse, FontWeight, Key, LayerKind, LayerStack, LayoutNode, LivePoliteness, Point, Rect,
    Semantics, Size, UiContext, Widget, WidgetId, WidgetRole, font, overlay::AnchorPlacement,
    text::TextLayout, untrusted::display_text,
};
use std::{cell::RefCell, f32::consts::TAU, rc::Rc};

#[derive(Debug, Clone, PartialEq, Eq)]
enum Target {
    Window,
    Name(String),
    Widget(WidgetId),
}

/// A stop of a [`GuidedTour`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TourStep {
    title: String,
    text: String,
    target: Target,
    open: bool,
}
impl TourStep {
    /// A stop without a place: its words stand in the middle of the window.
    #[must_use]
    pub fn new(title: impl Into<String>, text: impl Into<String>) -> Self {
        Self {
            title: title.into(),
            text: text.into(),
            target: Target::Window,
            open: false,
        }
    }
    /// Shows the first widget with this name: what a screen reader calls it, or the label of its
    /// layout node.
    #[must_use]
    pub fn at(mut self, name: impl Into<String>) -> Self {
        self.target = Target::Name(name.into());
        self
    }
    /// Shows a widget by its id.
    #[must_use]
    pub fn at_widget(mut self, id: WidgetId) -> Self {
        self.target = Target::Widget(id);
        self
    }
    /// Lets the person use the widget in the light during this stop, with the pointer or with the
    /// keyboard: Tab goes from the buttons to it and back.
    #[must_use]
    pub fn with_open_target(mut self, open: bool) -> Self {
        self.open = open;
        self
    }
}

/// How a tour came to its end.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TourEnd {
    /// The person saw the last stop.
    Finished,
    /// The person left at the stop with this index.
    Skipped(usize),
}

const CLOSE: usize = 0;
const BACK: usize = 1;
const NEXT: usize = 2;
/// The widget in the light, after the buttons.
const LIT: usize = 3;

/// Leads through a window: darkens it, keeps one widget in the light, and says a few words.
///
/// Wrap the root of the window, so that everything can be reached. Stops name their widgets, so
/// the tour needs no change in them; a widget in a scrolled area is scrolled into view, and one
/// that is missing puts the words in the middle. Enter or the right arrow goes on, the left
/// arrow back, Escape ends the tour.
///
/// ```
/// use rusty_gui::{Button, GuidedTour, TourStep};
/// let mut window = GuidedTour::new(Button::new("Export"), [
///     TourStep::new("Welcome", "Two things to know before you start."),
///     TourStep::new("Take it with you", "This saves the page as a file.").at("Export"),
/// ]);
/// window.start();
/// assert_eq!(window.step(), Some(0));
/// ```
#[derive(Debug)]
pub struct GuidedTour<W> {
    child: W,
    bounds: Rect,
    steps: Vec<TourStep>,
    at: Option<usize>,
    /// Left, top, right and bottom of the light.
    light: [Glide; 4],
    /// Left and top of the words.
    card: [Glide; 2],
    shown: Glide,
    /// Nothing is placed yet, so nothing glides there.
    fresh: bool,
    seek: bool,
    size: Size,
    /// The title and the text, and the stop and the room they were wrapped for.
    words: Option<((usize, Wrap), TextLayout, TextLayout)>,
    buttons: [Button; 3],
    places: [Rect; 3],
    focus: usize,
    /// The widget in the light, when this stop is open to it.
    lit: Option<WidgetId>,
    /// Whether the keys go to that widget.
    inside: bool,
    /// Whether a press that began in the light still lasts.
    held: bool,
    layer: Layer,
    ended: Option<TourEnd>,
}
impl<W: Widget> GuidedTour<W> {
    /// A tour of `child`. It waits for [`Self::start`].
    #[must_use]
    pub fn new(child: W, steps: impl IntoIterator<Item = TourStep>) -> Self {
        Self {
            child,
            bounds: Rect::ZERO,
            steps: steps.into_iter().collect(),
            at: None,
            light: Default::default(),
            card: Default::default(),
            shown: Glide::default(),
            fresh: true,
            seek: false,
            size: Size::ZERO,
            words: None,
            buttons: Self::buttons(false),
            places: [Rect::ZERO; 3],
            focus: NEXT,
            lit: None,
            inside: false,
            held: false,
            layer: Layer::new(),
            ended: None,
        }
    }
    /// Uses the overlay stack of the host.
    #[must_use]
    pub fn with_layers(mut self, layers: Rc<RefCell<LayerStack>>) -> Self {
        self.layer.bind(layers);
        self
    }
    /// The widget inside.
    #[must_use]
    pub fn child(&self) -> &W {
        &self.child
    }
    /// The widget inside, to change it.
    pub fn child_mut(&mut self) -> &mut W {
        &mut self.child
    }
    /// Begins at the first stop.
    pub fn start(&mut self) {
        if !self.steps.is_empty() {
            self.fresh = true;
            self.ended = None;
            self.shown = Glide { at: 0., to: 1. };
            self.go(0);
        }
    }
    /// Ends the tour where it is.
    pub fn stop(&mut self) {
        if let Some(at) = self.at {
            self.end(TourEnd::Skipped(at));
        }
    }
    /// The stop the person is at, or `None` when there is no tour.
    #[must_use]
    pub fn step(&self) -> Option<usize> {
        self.at
    }
    /// How the tour ended, once.
    pub fn take_ended(&mut self) -> Option<TourEnd> {
        self.ended.take()
    }
    fn buttons(last: bool) -> [Button; 3] {
        let next = if last { "Done" } else { "Next" };
        [
            Button::new("Skip").with_variant(ButtonVariant::Ghost),
            Button::new("Back").with_variant(ButtonVariant::Secondary),
            Button::new(next).with_variant(ButtonVariant::Primary),
        ]
    }
    fn go(&mut self, at: usize) {
        self.at = Some(at);
        self.seek = true;
        self.focus = NEXT;
        (self.inside, self.held) = (false, false);
        self.buttons = Self::buttons(at + 1 == self.steps.len());
    }
    fn end(&mut self, end: TourEnd) {
        self.at = None;
        (self.inside, self.held) = (false, false);
        self.ended = Some(end);
        self.layer.remove();
    }
    fn press(&mut self, button: usize) {
        let Some(at) = self.at else { return };
        match button {
            CLOSE => self.end(TourEnd::Skipped(at)),
            BACK if at > 0 => self.go(at - 1),
            NEXT if at + 1 < self.steps.len() => self.go(at + 1),
            NEXT => self.end(TourEnd::Finished),
            _ => {}
        }
    }
    fn has(&self, button: usize) -> bool {
        let at = self.at.unwrap_or_default();
        match button {
            BACK => at > 0,
            CLOSE => at + 1 < self.steps.len(),
            _ => true,
        }
    }
    fn find<'a>(&self, node: &'a LayoutNode, target: &Target) -> Option<&'a LayoutNode> {
        let said = node.semantics.as_ref().and_then(|s| s.name.as_deref());
        let is = match target {
            Target::Window => false,
            Target::Name(name) => said == Some(name) || node.label == *name,
            Target::Widget(id) => node.id == *id,
        };
        if is && !node.bounds.is_empty() {
            return Some(node);
        }
        node.children.iter().find_map(|n| self.find(n, target))
    }
    fn child_ctx<'a>(&self, ctx: &UiContext<'a>) -> UiContext<'a> {
        UiContext {
            focused: (!self.inside).then(|| self.buttons[self.focus].id()),
            ..*ctx
        }
    }
    fn wide(&self, ctx: &UiContext<'_>) -> f32 {
        let s = ctx.theme.spacing;
        (self.bounds.width - s.s3 * 2.).clamp(1., s.s8 * 10.)
    }
    /// Finds the light and the place of the words, and lays out the buttons.
    fn arrange(&mut self, light: Option<Rect>, ctx: &UiContext<'_>) {
        let Some(at) = self.at else { return };
        let t = ctx.theme;
        let s = t.spacing;
        let wide = self.wide(ctx);
        let pad = s.s4;
        let room = (wide - pad * 2.).max(1.);
        let key = (at, Wrap::new(room, t));
        if (self.words.as_ref()).is_none_or(|w| w.0 != key) {
            let step = &self.steps[at];
            let (big, copy) = (t.type_scale.copy_lg, t.type_scale.copy);
            let title =
                TextLayout::wrapped(&display_text(&step.title), big, FontWeight::SemiBold, room)
                    .aligned();
            let text =
                TextLayout::wrapped(&display_text(&step.text), copy, FontWeight::Regular, room)
                    .aligned();
            self.words = Some((key, title, text));
        }
        let high =
            |words: &TextLayout| words.lines.len() as f32 * font::line_height(words.font_size);
        let words = self.words.as_ref();
        let (title, text) = words.map_or((0., 0.), |w| (high(&w.1), high(&w.2)));
        let row = ctx.control_height();
        self.size = Size::new(wide, pad * 2. + title + s.s1 + text + s.s4 + row);
        let r = self.bounds;
        let scale = |v: f32| (v * 2.).round() * 0.5;
        let light = light.map(|l| {
            let l = l.inflate(s.s1_5).intersection(&r).unwrap_or(l);
            Rect::new(scale(l.x), scale(l.y), scale(l.width), scale(l.height))
        });
        let (side, anchor) = match light {
            Some(light) => (AnchorPlacement::BottomStart, light),
            None => (AnchorPlacement::Center, Rect::ZERO),
        };
        let mut card = place(anchor, self.size, Some(r), side, ctx);
        if let Some(light) = light.filter(|l| card.intersection(l).is_some()) {
            // Neither below nor above is room for the words: beside, or inside a large light.
            let beside = place(light, self.size, Some(r), AnchorPlacement::RightStart, ctx);
            card = if beside.intersection(&light).is_none() {
                beside
            } else {
                let y = light.bottom().min(r.bottom()) - self.size.height - s.s3;
                let x = light.center().x - wide * 0.5;
                let x = x.clamp(r.x + s.s3, (r.right() - wide - s.s3).max(r.x + s.s3));
                Rect::new(x, y.max(r.y + s.s3), wide, self.size.height)
            };
        }
        // Without a place the light closes in the middle of the words.
        let light = light.unwrap_or_else(|| {
            let c = card.center();
            Rect::new(c.x, c.y, 0., 0.)
        });
        let to = [light.x, light.y, light.right(), light.bottom()];
        for (glide, to) in self.light.iter_mut().zip(to) {
            glide.to = to;
        }
        for (glide, to) in self.card.iter_mut().zip([card.x, card.y]) {
            glide.to = scale(to);
        }
        if self.fresh || t.motion.reduced {
            self.fresh = false;
            for glide in self.light.iter_mut().chain(&mut self.card) {
                glide.at = glide.to;
            }
        }
        if t.motion.reduced {
            self.shown.at = self.shown.to;
        }
        let y = self.card[1].at + self.size.height - pad - row;
        let mut right = self.card[0].at + wide - pad;
        let room = Constraints::loose(Size::new(wide, row));
        for i in [NEXT, BACK, CLOSE] {
            self.places[i] = Rect::ZERO;
            if self.has(i) {
                let size = self.buttons[i].measure(room, ctx);
                right -= size.width;
                self.places[i] = Rect::new(right, y, size.width, row);
                right -= if ctx.compact { s.touch_gap } else { s.s2 };
            }
        }
    }
    fn light_rect(&self) -> Rect {
        let [x, y, right, bottom] = self.light.map(|g| g.at);
        Rect::new(x, y, (right - x).max(0.), (bottom - y).max(0.))
    }
    fn card_rect(&self) -> Rect {
        let [x, y] = self.card.map(|g| g.at);
        Rect::new(x, y, self.size.width, self.size.height)
    }
    fn paint_shade(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        let r = self.bounds;
        let ink = t.palette.scrim.with_alpha(self.shown.at);
        let light = self.light_rect();
        let light = light.intersection(&r).unwrap_or(Rect::ZERO);
        if light.width < 1. || light.height < 1. {
            c.fill_rounded_rect(r, CornerRadii::ZERO, ink);
            return;
        }
        // Whole pixels, or the four parts would show their seams.
        let scale = c.scale_factor();
        let snap = |v: f32| (v * scale).round() / scale;
        let (x, y) = (snap(light.x), snap(light.y));
        let (right, bottom) = (snap(light.right()), snap(light.bottom()));
        for part in [
            Rect::new(r.x, r.y, r.width, y - r.y),
            Rect::new(r.x, bottom, r.width, r.bottom() - bottom),
            Rect::new(r.x, y, x - r.x, bottom - y),
            Rect::new(right, y, r.right() - right, bottom - y),
        ] {
            if part.width > 0. && part.height > 0. {
                c.fill_rounded_rect(part, CornerRadii::ZERO, ink);
            }
        }
        // What is left of the corners when the light is round.
        let round = (t.radii.lg).min((right - x).min(bottom - y) * 0.5);
        for (i, corner) in [(x, y), (right, y), (right, bottom), (x, bottom)]
            .into_iter()
            .enumerate()
        {
            let sign = [(1., 1.), (-1., 1.), (-1., -1.), (1., -1.)][i];
            let mid = Point::new(corner.0 + sign.0 * round, corner.1 + sign.1 * round);
            let mut shape = [Point::new(corner.0, corner.1); 10];
            for (k, point) in shape.iter_mut().skip(1).enumerate() {
                let (sin, cos) = (TAU * 0.25 * k as f32 / 8.).sin_cos();
                *point = Point::new(mid.x - sign.0 * round * sin, mid.y - sign.1 * round * cos);
            }
            c.fill_polygon(&shape, ink);
        }
        let edge = Rect::new(x, y, right - x, bottom - y);
        let ink = t.palette.focus.with_alpha(self.shown.at);
        c.stroke_rounded_rect(edge, CornerRadii::all(round), t.focus_width, ink);
    }
    fn paint_card(&self, at: usize, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        let (p, s) = (&t.palette, t.spacing);
        let r = self.card_rect();
        surface(c, r, CornerRadii::all(t.radii.xl), 3, ctx);
        let pad = s.s4;
        let mut spot = Point::new(r.x + pad, r.y + pad);
        if let Some((_, title, text)) = &self.words {
            for (words, ink) in [(title, p.text), (text, p.muted)] {
                let size = words.font_size;
                for i in 0..words.lines.len() {
                    c.draw_text_line(words, i, spot, ink);
                    spot.y += font::line_height(size);
                }
                spot.y += s.s1;
            }
        }
        // Where the person is, as dots; as numbers where there are too many.
        let row = self.places[NEXT];
        let n = self.steps.len();
        let left = self.places.iter().filter(|r| !r.is_empty());
        let free = left.fold(row.x, |x, r| x.min(r.x)) - spot.x - s.s2;
        let step = s.s1_5 + s.s1;
        if n as f32 * step <= free {
            for i in 0..n {
                let mid = Point::new(spot.x + s.s1 + i as f32 * step, row.center().y);
                let now = i == at;
                let ink = if now { p.accent } else { p.border_strong };
                c.fill_circle(mid, if now { s.s1 } else { s.s0_5 * 1.25 }, ink);
            }
        } else {
            let text = format!("{}/{n}", at + 1);
            let place = Rect::new(spot.x, row.y, free.max(0.), row.height);
            let size = t.type_scale.label;
            line_label(c, place, &text, size, FontWeight::Medium, p.muted, false);
        }
        let child = self.child_ctx(ctx);
        for i in [CLOSE, BACK, NEXT] {
            if self.has(i) {
                self.buttons[i].paint(c, &child);
            }
        }
    }
}
impl<W: Widget> Widget for GuidedTour<W> {
    fn id(&self) -> WidgetId {
        self.child.id()
    }
    fn wants_tick(&self) -> bool {
        let mut all = self.light.iter().chain(&self.card).chain([&self.shown]);
        let goes = self.at.is_some() && all.any(|g| g.moving());
        goes || self.buttons.iter().any(Widget::wants_tick) || self.child.wants_tick()
    }
    fn tick_interval_ms(&self) -> Option<f32> {
        if self.at.is_some() {
            None
        } else {
            self.child.tick_interval_ms()
        }
    }
    fn measure(&self, c: Constraints, ctx: &UiContext<'_>) -> Size {
        self.child.measure(c, ctx)
    }
    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        self.bounds = r;
        let mut node = self.child.layout(r, ctx);
        let Some(at) = self.at else {
            return node;
        };
        let target = self.steps[at].target.clone();
        if std::mem::take(&mut self.seek) {
            if let Some(id) = self.find(&node, &target).map(|n| n.id) {
                self.child
                    .handle_accessibility_action(id, &AccessAction::ScrollIntoView, ctx);
                node = self.child.layout(r, ctx);
            }
        }
        let found = (self.find(&node, &target)).filter(|n| n.bounds.intersection(&r).is_some());
        let (light, id) = (found.map(|n| n.bounds), found.map(|n| n.id));
        self.lit = id.filter(|_| self.steps[at].open);
        self.inside &= self.lit.is_some();
        self.arrange(light, ctx);
        let card = self.card_rect();
        self.layer.register(LayerKind::Modal, vec![card], false);
        let child = self.child_ctx(ctx);
        let mut nodes = Vec::new();
        for i in [CLOSE, BACK, NEXT] {
            if self.has(i) {
                nodes.push(self.buttons[i].layout(self.places[i], &child));
            }
        }
        let step = &self.steps[at];
        let p = &ctx.theme.palette;
        let count = format!("{} Step {} of {}.", step.text, at + 1, self.steps.len());
        node.children.push(
            LayoutNode::new(self.layer.id, "GuidedTour", WidgetRole::Overlay, card)
                .with_contrast(p.muted, p.surface_overlay, false)
                .with_semantics(
                    Semantics::new(AccessRole::Dialog)
                        .named(&step.title)
                        .described(count)
                        .live(LivePoliteness::Polite),
                )
                .with_children(nodes),
        );
        node
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        self.child.paint(c, ctx);
        if let Some(at) = self.at {
            self.paint_shade(c, ctx);
            self.paint_card(at, c, ctx);
        }
    }
    fn ime_cursor_rect(&self, ctx: &UiContext<'_>) -> Option<Rect> {
        if self.at.is_some() && !self.inside {
            None
        } else {
            self.child.ime_cursor_rect(ctx)
        }
    }
    fn handle_accessibility_action(
        &mut self,
        target: WidgetId,
        action: &AccessAction,
        ctx: &UiContext<'_>,
    ) -> EventResponse {
        if self.at.is_some() {
            if let Some(i) = self.buttons.iter().position(|b| b.id() == target) {
                match action {
                    AccessAction::Press if self.has(i) => self.press(i),
                    AccessAction::Focus => (self.focus, self.inside) = (i, false),
                    _ => return EventResponse::IGNORED,
                }
                return EventResponse {
                    request_tick: true,
                    ..EventResponse::HANDLED_REPAINT
                };
            }
        }
        self.child.handle_accessibility_action(target, action, ctx)
    }
    fn handle_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        let Some(at) = self.at else {
            return self.child.handle_event(e, ctx);
        };
        let going = EventResponse {
            request_tick: true,
            ..EventResponse::HANDLED_REPAINT
        };
        let calm = EventResponse {
            handled: true,
            ..EventResponse::IGNORED
        };
        let child = self.child_ctx(ctx);
        let open = |p: &Point| {
            let (light, card) = (self.light_rect(), self.card_rect());
            self.steps[at].open && light.contains_half_open(*p) && !card.contains_half_open(*p)
        };
        match e {
            Event::Tick { dt_ms } => {
                let reduced = ctx.theme.motion.reduced;
                let mut moved = self.shown.step(*dt_ms, 0.01, reduced);
                for glide in self.light.iter_mut().chain(&mut self.card) {
                    moved |= glide.step(*dt_ms, 0.25, reduced);
                }
                let mut r = self.child.handle_event(e, ctx);
                for button in &mut self.buttons {
                    r = r.merge(button.handle_event(e, &child));
                }
                r.needs_repaint |= moved;
                r.request_tick |= self.wants_tick();
                r
            }
            Event::PointerMove(_) if self.held => self.child.handle_event(e, ctx),
            Event::PointerUp { .. } if self.held => {
                // A handle or marked text may have been pulled out of the light.
                self.held = false;
                self.child.handle_event(e, ctx)
            }
            Event::PointerDown { pos, .. } if open(pos) => {
                self.held = true;
                let r = self.child.handle_event(e, ctx);
                self.inside |= r.request_focus;
                r
            }
            Event::PointerMove(pos)
            | Event::PointerUp { pos, .. }
            | Event::Scroll { pos, .. }
            | Event::MultiClick { pos, .. }
                if open(pos) =>
            {
                self.child.handle_event(e, ctx)
            }
            Event::PointerDown { .. } | Event::PointerMove(_) | Event::PointerUp { .. } => {
                let mut r = calm;
                if matches!(e, Event::PointerMove(_)) {
                    // Nothing in the dark looks as if it could be pressed.
                    let away = Event::PointerMove(Point::new(-1e6, -1e6));
                    r.needs_repaint |= self.child.handle_event(&away, ctx).needs_repaint;
                }
                for i in [CLOSE, BACK, NEXT] {
                    if !self.has(i) {
                        continue;
                    }
                    let more = self.buttons[i].handle_event(e, &child);
                    if more.request_focus {
                        (self.focus, self.inside) = (i, false);
                    }
                    r = r.merge(EventResponse {
                        request_focus: false,
                        release_focus: false,
                        ..more
                    });
                    if self.buttons[i].was_clicked() {
                        self.press(i);
                        return going;
                    }
                }
                r
            }
            Event::KeyDown { key, .. } if self.inside && !matches!(key, Key::Escape | Key::Tab) => {
                self.child.handle_event(e, ctx)
            }
            Event::KeyUp { .. } | Event::TextInput(_) | Event::Ime(_) if self.inside => {
                self.child.handle_event(e, ctx)
            }
            Event::KeyDown { key, modifiers, .. } => {
                match key {
                    Key::Escape => self.press(CLOSE),
                    Key::Enter | Key::Character(' ') => self.press(self.focus),
                    Key::ArrowRight | Key::PageDown => self.press(NEXT),
                    Key::ArrowLeft | Key::PageUp => self.press(BACK),
                    Key::Tab => {
                        // The buttons in a circle, and between the last and the first the
                        // widget in the light when it can be used.
                        let way = if modifiers.shift { 3 } else { 1 };
                        let mut to = if self.inside { LIT } else { self.focus };
                        loop {
                            to = (to + way) % 4;
                            if to != LIT && self.has(to) {
                                (self.focus, self.inside) = (to, false);
                                break;
                            }
                            if let Some(id) = self.lit.filter(|_| to == LIT) {
                                let focus = AccessAction::Focus;
                                let r = self.child.handle_accessibility_action(id, &focus, ctx);
                                if r.handled {
                                    self.inside = true;
                                    return r.merge(going);
                                }
                            }
                        }
                    }
                    _ => return calm,
                }
                going
            }
            Event::KeyUp { .. }
            | Event::TextInput(_)
            | Event::Ime(_)
            | Event::Scroll { .. }
            | Event::MultiClick { .. }
            | Event::ContextMenu { .. }
            | Event::LongPress { .. } => calm,
            _ => self.child.handle_event(e, ctx),
        }
    }
}
