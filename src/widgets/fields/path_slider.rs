//! A slider along any line.
use super::{Own, way::Trace, way::Way};
use crate::widgets::{Control, line_label};
use crate::{
    AccessAction, AccessActionKind, AccessRole, AccessValue, Canvas, Color, Constraints,
    CornerRadii, Event, EventResponse, FontWeight, Insets, Key, LayoutNode, MouseButton, Point,
    Rect, Semantics, Size, TouchPhase, UiContext, Widget, WidgetId, WidgetRole, font,
    input::CursorIcon,
    platform::{Haptic, haptic},
};

/// The room for a line may be this many times higher than wide.
const TALLEST: f32 = 0.8;

/// Chooses a place along any line: a hike with its hairpins, a river, the turns of a race track,
/// a loop in a signature.
///
/// The thumb follows the finger along the line. Where two parts come close to each other or
/// cross, it stays on the one the finger follows. The arrow keys move it by a step, Page Up and
/// Page Down go to the next stop, and a screen reader hears a slider with your words.
///
/// ```
/// use rusty_gui::PathSlider;
/// let mut hike = PathSlider::new(0., 6.4, 1.2)
///     .with_path("M4 56C40 60 60 44 24 38C4 32 60 26 44 14C38 8 60 4 70 4")
///     .with_step(0.1)
///     .with_label("Place on the trail")
///     .with_stops([(2.8, "Lake hut"), (6.4, "Summit")])
///     .with_format(|km| format!("{km:.1} km"));
///
/// // After an event:
/// if let Some(km) = hike.take_changed() {
///     println!("the height at {km} km");
/// }
/// ```
#[derive(Debug)]
pub struct PathSlider {
    control: Control,
    way: Way,
    /// The line where it was laid out last.
    placed: Way,
    min: f32,
    max: f32,
    value: f32,
    /// The value before it was moved onto the steps, while they are still being set.
    asked: f32,
    done: Option<f32>,
    step: f32,
    stops: Vec<(f32, String)>,
    label: String,
    format: Own<dyn Fn(f32) -> String>,
    trace: Trace,
    finger: Option<u64>,
    /// Where the finger is on the line, before it is moved onto the steps.
    held: f32,
    /// The value when it was taken.
    before: f32,
    changed: bool,
    text: String,
    row: Rect,
}
impl PathSlider {
    /// A slider from `min` at the beginning of the line to `max` at its end.
    #[must_use]
    pub fn new(min: f32, max: f32, value: f32) -> Self {
        let min = if min.is_finite() { min } else { 0. };
        let max = if (max - min).is_finite() {
            max.max(min)
        } else {
            min
        };
        let mut slider = Self {
            control: Control::new(),
            way: Way::new([Point::new(0., 0.), Point::new(100., 0.)]),
            placed: Way::default(),
            min,
            max,
            value: min,
            asked: min,
            done: None,
            step: 1.,
            stops: Vec::new(),
            label: String::new(),
            format: Own(Box::new(|v| format!("{v:.0}"))),
            trace: Trace::default(),
            finger: None,
            held: 0.,
            before: min,
            changed: false,
            text: String::new(),
            row: Rect::ZERO,
        };
        slider.write(value);
        slider
    }
    /// The line as the data of an SVG path, in any units. It is fitted into the widget and keeps
    /// its shape. Only its first part counts. Without a line the slider is straight.
    #[must_use]
    pub fn with_path(mut self, path: &str) -> Self {
        self.set_way(Way::svg(path));
        self
    }
    /// The line through points of your own, such as the positions of a recorded walk.
    #[must_use]
    pub fn with_points(mut self, points: impl IntoIterator<Item = Point>) -> Self {
        self.set_way(Way::new(points));
        self
    }
    fn set_way(&mut self, way: Way) {
        if !way.is_empty() {
            self.way = way;
        }
    }
    /// How far an arrow key goes, and where the thumb can stop.
    #[must_use]
    pub fn with_step(mut self, step: f32) -> Self {
        if step.is_finite() && step > 0. {
            self.step = step;
        }
        self.write(self.asked);
        self
    }
    /// Places with a name. The thumb stops there, whatever the step is, and says the name.
    #[must_use]
    pub fn with_stops<S: Into<String>>(
        mut self,
        stops: impl IntoIterator<Item = (f32, S)>,
    ) -> Self {
        let all = stops.into_iter().map(|(at, name)| (at, name.into()));
        self.stops = all
            .filter(|(at, _)| *at >= self.min && *at <= self.max)
            .collect();
        self.stops.sort_by(|a, b| a.0.total_cmp(&b.0));
        self.write(self.asked);
        self
    }
    /// What the line stands for, above it and for a screen reader.
    #[must_use]
    pub fn with_label(mut self, label: impl Into<String>) -> Self {
        self.label = label.into();
        self
    }
    /// The words for a value. Without them it is a whole number.
    #[must_use]
    pub fn with_format(mut self, format: impl Fn(f32) -> String + 'static) -> Self {
        self.format = Own(Box::new(format));
        self.write(self.asked);
        self
    }
    /// How much of the line lies behind, such as the part that was walked. Without it the line is
    /// filled up to the thumb.
    #[must_use]
    pub fn with_done(mut self, value: f32) -> Self {
        self.set_done(Some(value));
        self
    }
    /// The same later. `None` fills the line up to the thumb.
    pub fn set_done(&mut self, value: Option<f32>) {
        self.done = value.filter(|v| v.is_finite());
    }
    /// The value at the thumb.
    #[must_use]
    pub fn value(&self) -> f32 {
        self.value
    }
    /// Moves the thumb. This is not a change of the person.
    pub fn set_value(&mut self, value: f32) {
        self.write(value);
    }
    /// The name of the stop at the thumb.
    #[must_use]
    pub fn stop(&self) -> Option<&str> {
        let mut stops = self.stops.iter();
        stops
            .find(|(at, _)| *at == self.value)
            .map(|(_, name)| name.as_str())
    }
    /// The value when the person moved the thumb since the last call.
    pub fn take_changed(&mut self) -> Option<f32> {
        std::mem::take(&mut self.changed).then_some(self.value)
    }
    /// Whether the thumb is held. Wait for its end before asking a server.
    #[must_use]
    pub fn is_dragging(&self) -> bool {
        self.trace.is_on()
    }
    control_accessors!();

    fn wide(&self) -> f32 {
        (self.max - self.min).max(f32::EPSILON)
    }
    fn part(&self, value: f32) -> f32 {
        ((value - self.min) / self.wide()).clamp(0., 1.)
    }
    /// The nearest step or stop.
    fn snap(&self, value: f32) -> f32 {
        let grid = self.min + ((value - self.min) / self.step).round() * self.step;
        let mut best = grid.clamp(self.min, self.max);
        // The end and a stop pull a little more than a step.
        let near = |at: f32| (at - value).abs();
        for at in self.stops.iter().map(|s| s.0).chain([self.max]) {
            if near(at) <= near(best) + self.step * 0.25 {
                best = at;
            }
        }
        best
    }
    fn write(&mut self, value: f32) {
        let value = if value.is_finite() { value } else { self.min };
        self.asked = value.clamp(self.min, self.max);
        self.value = self.snap(self.asked);
        self.text = (self.format.0)(self.value);
    }
    /// A change of the person.
    fn choose(&mut self, value: f32) -> bool {
        let before = self.value;
        self.write(value);
        let changed = self.value != before;
        self.changed |= changed;
        changed
    }
    fn spoken(&self) -> String {
        match self.stop() {
            Some(name) => format!("{}, {name}", self.text),
            None => self.text.clone(),
        }
    }
    fn thumb(ctx: &UiContext<'_>) -> f32 {
        crate::widgets::slider::reach(ctx)
    }
    fn track(ctx: &UiContext<'_>) -> f32 {
        ctx.theme.spacing.s2
    }
    fn words(ctx: &UiContext<'_>) -> f32 {
        font::line_height(ctx.theme.type_scale.copy) + ctx.theme.spacing.s2
    }
    /// How high the line is where it is this wide.
    fn high(&self, wide: f32, ctx: &UiContext<'_>) -> f32 {
        let b = self.way.bounds();
        let edge = Self::thumb(ctx) * 2.;
        let line = (wide - edge).max(0.) * b.height / b.width.max(b.height / TALLEST).max(1e-3);
        (line + edge).max(ctx.control_height())
    }
    fn drag(&mut self, pos: Point, ctx: &UiContext<'_>) {
        if !self.trace.is_on() {
            self.held = self.part(self.value);
            self.before = self.value;
        }
        let grip = ctx.control_height() * 0.5;
        self.held = self.trace.go(&self.placed, pos, self.held, grip);
        let value = self.min + self.held * self.wide();
        let stop = self.stop().is_some();
        if self.choose(value) {
            let end = self.value == self.min || self.value == self.max;
            let few = self.wide() <= self.step * 20.;
            // The finger covers the thumb, so it feels the stops and the ends.
            if end || few || stop != self.stop().is_some() {
                haptic(Haptic::Selection);
            }
        }
    }
    fn drop(&mut self) {
        self.trace.end();
        self.finger = None;
        self.control.reset();
    }
    /// Gives up the drag.
    fn undo(&mut self) {
        if self.trace.is_on() {
            self.choose(self.before);
        }
        self.drop();
    }
    /// A pointer takes the line only near it, so that the page beside it can be scrolled.
    fn is_near(&self, pos: Point, ctx: &UiContext<'_>) -> bool {
        let inside = self.control.bounds.contains_half_open(pos);
        let reach = ctx.control_height() * 0.5 + Self::track(ctx) * 0.5;
        inside && !self.placed.is_empty() && self.placed.nearest(pos, [0., 1.]).1 <= reach
    }
    /// The stop before or after the thumb, or an end.
    fn next(&self, after: bool) -> f32 {
        let mut stops = self.stops.iter().map(|s| s.0);
        if after {
            stops.find(|at| *at > self.value).unwrap_or(self.max)
        } else {
            stops.rev().find(|at| *at < self.value).unwrap_or(self.min)
        }
    }
    fn line(&self, c: &mut Canvas<'_>, [from, to]: [f32; 2], width: f32, color: Color) {
        draw_way(c, &self.placed.between(from, to), width, color);
    }
}
/// A line with round joints and ends.
pub(crate) fn draw_way(c: &mut Canvas<'_>, line: &[Point], width: f32, color: Color) {
    for pair in line.windows(2) {
        c.draw_line(pair[0], pair[1], width, color);
    }
    for end in [line.first(), line.last()].into_iter().flatten() {
        c.fill_circle(*end, width * 0.5, color);
    }
}
impl Widget for PathSlider {
    fn id(&self) -> WidgetId {
        self.control.id
    }
    fn measure(&self, c: Constraints, ctx: &UiContext<'_>) -> Size {
        let wide = (ctx.theme.spacing.s8 * 9.).min(c.max_width);
        c.constrain(Size::new(wide, self.high(wide, ctx) + Self::words(ctx)))
    }
    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        let p = &ctx.theme.palette;
        self.control.bounds = r;
        if self.is_disabled() {
            self.drop();
        }
        let words = Self::words(ctx).min(r.height);
        self.row = Rect::new(r.x, r.y, r.width, words - ctx.theme.spacing.s2);
        let room = Rect::new(r.x, r.y + words, r.width, r.height - words);
        let room = room.inset(Insets::all(Self::thumb(ctx)));
        // As large as it can be, in the middle.
        let b = self.way.bounds();
        let fit = |have: f32, need: f32| {
            if need > 0. {
                have.max(0.) / need
            } else {
                f32::INFINITY
            }
        };
        let scale = fit(room.width, b.width).min(fit(room.height, b.height));
        let scale = if scale.is_finite() { scale } else { 0. };
        let (from, to) = (b.center(), room.center());
        self.placed = self
            .way
            .map(|p| Point::new(to.x + (p.x - from.x) * scale, to.y + (p.y - from.y) * scale));
        let on = !self.is_disabled();
        let min = f64::from(self.min);
        let name = if self.label.is_empty() {
            "PathSlider"
        } else {
            &self.label
        };
        let (at, half) = (
            self.placed.at(self.part(self.value)),
            ctx.control_height() * 0.5,
        );
        LayoutNode::new(self.id(), name, WidgetRole::Control, r)
            .with_interactive(on)
            .with_grip(Rect::new(at.x - half, at.y - half, half * 2., half * 2.))
            .with_contrast(p.text, p.surface, false)
            .with_semantics(
                Semantics::new(AccessRole::Slider)
                    .named(name)
                    .with_actions(&[AccessActionKind::Increment, AccessActionKind::Decrement])
                    .disabled(!on)
                    .with_value(AccessValue::Number {
                        now: f64::from(self.value),
                        min,
                        // Without a range there is nothing to choose, and it still has to be one.
                        max: f64::from(self.max).max(min + f64::EPSILON * min.abs().max(1.)),
                        step: f64::from(self.step),
                        text: Some(self.spoken()),
                    }),
            )
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        let (p, s) = (&t.palette, t.spacing);
        let r = self.control.bounds;
        if r.is_empty() || c.current_clip().intersection(&r).is_none() {
            return;
        }
        let off = self.is_disabled();
        // The words: what it is at the left, where it is at the right.
        let size = t.type_scale.copy;
        let value = match self.stop() {
            Some(name) => format!("{}  ·  {name}", self.text),
            None => self.text.clone(),
        };
        let wide = font::measure_text(&value, size, FontWeight::SemiBold).width;
        let wide = (wide.ceil() + 1.).min(self.row.width);
        let place = Rect::new(self.row.right() - wide, self.row.y, wide, self.row.height);
        let ink = if off { p.muted } else { p.text };
        line_label(c, place, &value, size, FontWeight::SemiBold, ink, false);
        let label = Rect {
            width: (place.x - s.s3 - self.row.x).max(0.),
            ..self.row
        };
        line_label(
            c,
            label,
            &self.label,
            size,
            FontWeight::Medium,
            p.muted,
            false,
        );
        if self.placed.is_empty() {
            return;
        }
        // The line in its bed, and what lies behind.
        let track = Self::track(ctx);
        let edge = t.border_width();
        self.line(c, [0., 1.], track, p.border);
        self.line(c, [0., 1.], track - edge * 2., p.surface_sunken);
        let at = self.part(self.value);
        let done = self.done.map_or(at, |v| self.part(v));
        let tone = if off { p.muted } else { p.accent };
        let tone = if tone.contrast_ratio(p.surface_sunken) >= 3. {
            tone
        } else {
            p.text
        };
        if done > 0. {
            self.line(c, [0., done], track - edge * 2., tone);
        }
        for (stop, _) in &self.stops {
            let k = self.part(*stop);
            let o = self.placed.at(k);
            c.fill_circle(o, track * 0.5 + s.s0_5, p.surface);
            let ink = if k <= done { tone } else { p.muted };
            c.fill_circle(o, track * 0.5, ink);
            c.fill_circle(o, track * 0.5 - s.s0_5, p.surface);
        }
        let (o, radius) = (self.placed.at(at), Self::thumb(ctx));
        let place = Rect::new(o.x - radius, o.y - radius, radius * 2., radius * 2.);
        let round = CornerRadii::all(radius);
        let held = self.trace.is_on();
        if !off {
            c.draw_elevation_shadow(place, round, 1, t.mode);
        }
        let fill = match () {
            () if off => p.bg,
            () if held => p.press,
            () => p.surface_raised,
        };
        c.fill_rounded_rect(place, round, fill);
        let (weight, ink) = match () {
            () if held => (t.focus_width * 1.5, tone),
            () if self.is_hovered() => (t.focus_width, p.text),
            () => (edge.max(1.), p.muted),
        };
        c.stroke_rounded_rect(place, round, weight, ink);
        if ctx.is_focus_visible(self.id()) {
            c.draw_focus_ring(place, round, t.focus_width, t.focus_offset, p.focus);
        }
    }
    fn handle_accessibility_action(
        &mut self,
        target: WidgetId,
        action: &AccessAction,
        _: &UiContext<'_>,
    ) -> EventResponse {
        if target != self.id() || self.is_disabled() {
            return EventResponse::IGNORED;
        }
        match action {
            AccessAction::SetValueNumber(v) if v.is_finite() => self.choose(*v as f32),
            AccessAction::Increment => self.choose(self.value + self.step),
            AccessAction::Decrement => self.choose(self.value - self.step),
            AccessAction::Focus => false,
            _ => return EventResponse::IGNORED,
        };
        EventResponse {
            request_focus: matches!(action, AccessAction::Focus),
            ..EventResponse::HANDLED_REPAINT
        }
    }
    fn handle_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        if self.is_disabled() {
            return EventResponse::IGNORED;
        }
        let held = self.trace.is_on();
        match *e {
            Event::KeyDown {
                key: Key::Escape, ..
            } if held => {
                self.undo();
                EventResponse::HANDLED_REPAINT
            }
            Event::KeyDown { key, .. } if ctx.is_focused(self.id()) => {
                let to = match key {
                    Key::ArrowRight | Key::ArrowUp => self.value + self.step,
                    Key::ArrowLeft | Key::ArrowDown => self.value - self.step,
                    Key::PageUp if self.stops.is_empty() => self.value + self.step * 10.,
                    Key::PageDown if self.stops.is_empty() => self.value - self.step * 10.,
                    Key::PageUp => self.next(true),
                    Key::PageDown => self.next(false),
                    Key::Home => self.min,
                    Key::End => self.max,
                    _ => return EventResponse::IGNORED,
                };
                self.choose(to);
                EventResponse::HANDLED_REPAINT
            }
            Event::FocusLost => {
                self.undo();
                EventResponse {
                    needs_repaint: true,
                    ..EventResponse::IGNORED
                }
            }
            Event::PointerDown {
                pos,
                button: MouseButton::Left,
                ..
            } => {
                if !self.is_near(pos, ctx) {
                    let focused = ctx.is_focused(self.id());
                    return EventResponse {
                        release_focus: focused,
                        needs_repaint: focused,
                        ..EventResponse::IGNORED
                    };
                }
                self.control.pressed = true;
                self.drag(pos, ctx);
                EventResponse {
                    request_focus: true,
                    ..EventResponse::HANDLED_REPAINT
                }
            }
            // A finger on the line moves the thumb instead of the page.
            Event::Touch {
                id,
                phase: TouchPhase::Started,
                pos,
            } if self.finger.is_none() && self.is_near(pos, ctx) => {
                self.finger = Some(id);
                self.control.pressed = true;
                self.drag(pos, ctx);
                EventResponse {
                    request_focus: true,
                    ..EventResponse::HANDLED_REPAINT
                }
            }
            Event::Touch { id, phase, pos } if self.finger == Some(id) => {
                match phase {
                    TouchPhase::Started | TouchPhase::Moved => self.drag(pos, ctx),
                    TouchPhase::Ended => self.drop(),
                    TouchPhase::Cancelled => self.undo(),
                }
                EventResponse::HANDLED_REPAINT
            }
            Event::PointerMove(pos) if held => {
                self.drag(pos, ctx);
                EventResponse::HANDLED_REPAINT
            }
            Event::PointerMove(pos) => {
                let near = self.is_near(pos, ctx);
                let changed = near != std::mem::replace(&mut self.control.hovered, near);
                EventResponse {
                    needs_repaint: changed,
                    cursor: near.then_some(CursorIcon::Pointer),
                    ..EventResponse::IGNORED
                }
            }
            Event::PointerUp {
                pos,
                button: MouseButton::Left,
                ..
            } if held => {
                // The touch host ends a press that became a scroll outside of the window.
                if pos == Point::new(-1., -1.) {
                    self.undo();
                } else {
                    self.drop();
                }
                EventResponse::HANDLED_REPAINT
            }
            _ => EventResponse::IGNORED,
        }
    }
}
