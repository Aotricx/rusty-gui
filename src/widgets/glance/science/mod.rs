//! Hand-operated models. The same drawing coordinates locate the moving parts and the fingers.
use super::{
    GlanceCard, GlanceSize, GlanceState,
    home_parts::{Act, Controls, Deed, text},
    live_parts::{Field, Tones},
};
use crate::{AccessAction, prelude::*};
use std::f32::consts::{PI, TAU};

mod earth;
mod machines;
mod optics;
pub use earth::*;
pub use machines::*;
pub use optics::*;

#[derive(Debug, Clone, Copy)]
enum Gesture {
    // Centre and units in one full revolution.
    Wind(f32, f32, f32),
    Across(f32, f32),
    Down(f32, f32),
    Incidence,
    // Change by one per notch, measured from where the finger landed.
    Scrub(f32),
}
#[derive(Debug, Clone, Copy)]
struct Drag {
    start: usize,
    last: Point,
    value: f32,
}

#[derive(Debug)]
struct Bench {
    card: GlanceCard,
    id: WidgetId,
    controls: Controls,
    value: usize,
    min: usize,
    max: usize,
    drag: Option<Drag>,
    changed: Option<usize>,
    plan: Plan,
}
impl Bench {
    fn new(value: usize, min: usize, max: usize) -> Self {
        Self {
            card: GlanceCard::new(),
            id: WidgetId::next(),
            controls: Controls::default(),
            value: value.clamp(min, max),
            min,
            max,
            drag: None,
            changed: None,
            plan: Plan::default(),
        }
    }
    fn cancel(&mut self) {
        if let Some(d) = self.drag.take() {
            self.value = d.start;
        }
        self.controls.let_go();
    }
    fn act(&mut self, act: Act, gesture: Gesture) {
        let before = self.value;
        let mut original = before;
        let v = match act {
            Act::Drag(_, point) => {
                let p = self.plan.local(point);
                let d = self.drag.get_or_insert(Drag {
                    start: before,
                    last: p,
                    value: before as f32,
                });
                let fraction = |x: f32, a: f32, b: f32| {
                    self.min as f32
                        + (self.max - self.min) as f32 * ((x - a) / (b - a)).clamp(0., 1.)
                };
                let next = match gesture {
                    Gesture::Across(a, b) => fraction(p.x, a, b),
                    Gesture::Down(a, b) => fraction(p.y, a, b),
                    Gesture::Incidence => (p.y - 49.76).atan2(-21.5 - p.x).to_degrees() + 30.,
                    Gesture::Scrub(step) => d.value + (p.x - d.last.x) / step,
                    Gesture::Wind(x, y, units) => {
                        let angle = |q: Point| (q.y - y).atan2(q.x - x);
                        let delta = (angle(p) - angle(d.last) + PI).rem_euclid(TAU) - PI;
                        d.value + units * delta / TAU
                    }
                };
                d.last = p;
                d.value = next.clamp(self.min as f32, self.max as f32);
                self.value = d.value.round() as usize;
                return;
            }
            Act::Undo(_) => return self.cancel(),
            Act::Drop(_) => {
                let Some(d) = self.drag.take() else { return };
                original = d.start;
                before
            }
            Act::Step(_, n) => before.saturating_add_signed(n as isize),
            Act::End(_, last) => {
                if last {
                    self.max
                } else {
                    self.min
                }
            }
            Act::Set(_, v) => v.round() as usize,
            Act::Press(_) => return,
        };
        self.value = v.clamp(self.min, self.max);
        if self.value != original {
            self.changed = Some(self.value);
        }
    }
}

// A panel can put the readout above, below or beside its mechanism. Wide subjects
// keep their whole span in a medium card. The large lower panel belongs to the model.
#[derive(Clone, Copy)]
enum Panel {
    Gears,
    Orbits,
    Atom,
    Right,
    Wide,
    Cylinder,
    Ocean,
    Landscape,
    Spectrum,
}
impl Panel {
    fn has_backdrop(self) -> bool {
        matches!(
            self,
            Self::Orbits | Self::Spectrum | Self::Ocean | Self::Landscape
        )
    }
}
#[derive(Debug, Default)]
struct Plan {
    picture: Rect,
    words: Rect,
    detail: Rect,
    scale: f32,
}
impl Plan {
    fn new(card: &GlanceCard, t: &Theme, panel: Panel) -> Self {
        let s = t.spacing;
        let mut area = card.bounds().inset(Insets::all(GlanceCard::margin(t)));
        let mut words = card.content(t);
        let mut detail = Rect::ZERO;
        let small = card.size() == GlanceSize::Small;
        let large = card.size() == GlanceSize::Large;
        let rail = large && matches!(panel, Panel::Cylinder);
        if rail {
            let wide =
                crate::font::measure_text("Compress", t.type_scale.label, FontWeight::SemiBold)
                    .width
                    .ceil()
                    + s.s4;
            words.height = s.s8 + s.s5;
            let y = words.bottom() + s.s2;
            detail = Rect::new(words.right() - wide, y, wide, area.bottom() - y);
            area = Rect::new(area.x, y, detail.x - s.s2 - area.x, detail.height);
        } else if large {
            let h = s.s8 + s.s6;
            if matches!(panel, Panel::Spectrum) {
                detail = band(words, 0., h / words.height);
                let y = detail.bottom() + s.s2;
                area = Rect::new(area.x, y, area.width, area.bottom() - y);
            } else {
                detail = Rect::new(words.x, words.bottom() - h, words.width, h);
                area.height = detail.y - s.s2 - area.y;
                words.height = area.bottom() - words.y;
            }
        }
        if !small
            && !large
            && matches!(
                panel,
                Panel::Orbits
                    | Panel::Atom
                    | Panel::Right
                    | Panel::Cylinder
                    | Panel::Ocean
                    | Panel::Landscape
                    | Panel::Spectrum
            )
        {
            words.width = (words.width * 0.43).round();
            if matches!(panel, Panel::Orbits | Panel::Atom | Panel::Landscape) {
                let x = words.right() + s.s3;
                area.width = area.right() - x;
                area.x = x;
            } else {
                words.x = card.content(t).right() - words.width;
                area.width = words.x - s.s3 - area.x;
            }
        } else if !rail {
            let h = if small {
                s.s6
            } else if large {
                s.s8 + s.s5
            } else {
                s.s8
            };
            if matches!(
                panel,
                Panel::Ocean | Panel::Right | Panel::Landscape | Panel::Cylinder
            ) {
                words.height = h;
                let y = words.bottom() + s.s1;
                area.height = area.bottom() - y;
                area.y = y;
            } else {
                words.y = words.bottom() - h;
                words.height = h;
                area.height = words.y - s.s1 - area.y;
            }
        }
        // The medium train is straight and has two extra wheels.
        let (width, height) = match panel {
            Panel::Gears if !large && !small => (224., 70.),
            Panel::Cylinder if rail => (76., 100.),
            Panel::Cylinder => (110., 100.),
            _ => (144., 100.),
        };
        let scale = (area.width / width)
            .min(area.height / height)
            .max(f32::EPSILON);
        if rail {
            // Start the stroke list at the valve head and end it at the crankcase.
            area.height = height * scale;
            detail.height = area.height;
        } else if panel.has_backdrop() {
            let center = area.center();
            let (w, h) = (width * scale, height * scale);
            area = Rect::new(center.x - w / 2., center.y - h / 2., w, h);
        }
        Self {
            picture: area,
            words,
            detail,
            scale,
        }
    }
    fn grip(&self, t: &Theme, x: f32, y: f32, width: f32, height: f32) -> Rect {
        let center = self.picture.center();
        let w = (width * self.scale)
            .max(t.control_heights.touch)
            .min(self.picture.width);
        let h = (height * self.scale)
            .max(t.control_heights.touch)
            .min(self.picture.height);
        let left = (center.x + x * self.scale - w / 2.)
            .max(self.picture.x)
            .min(self.picture.right() - w);
        let top = (center.y + (y - 50.) * self.scale - h / 2.)
            .max(self.picture.y)
            .min(self.picture.bottom() - h);
        Rect::new(left, top, w, h)
    }
    fn local(&self, p: Point) -> Point {
        let o = self.picture.center();
        Point::new((p.x - o.x) / self.scale, (p.y - o.y) / self.scale + 50.)
    }
    fn field<'a, 'b>(&self, c: &'a mut Canvas<'b>) -> Field<'a, 'b> {
        let o = self.picture.center();
        Field {
            c,
            o: Point::new(o.x, o.y - self.scale * 50.),
            scale: self.scale,
        }
    }
}
fn label(c: &mut Canvas<'_>, r: Rect, words: &str, t: &Theme, size: f32, align: f32) {
    text(
        c,
        t,
        r,
        words,
        (size, FontWeight::SemiBold),
        t.palette.text,
        align,
    );
}
fn note(c: &mut Canvas<'_>, r: Rect, words: &str, t: &Theme, align: f32) {
    text(
        c,
        t,
        r,
        words,
        (t.type_scale.label, FontWeight::Regular),
        t.palette.muted,
        align,
    );
}
fn slice(r: Rect, start: f32, end: f32) -> Rect {
    Rect::new(
        r.x + r.width * start,
        r.y,
        r.width * (end - start),
        r.height,
    )
}
fn band(r: Rect, start: f32, end: f32) -> Rect {
    Rect::new(
        r.x,
        r.y + r.height * start,
        r.width,
        r.height * (end - start),
    )
}
fn pair(c: &mut Canvas<'_>, r: Rect, name: &str, value: &str, t: &Theme) {
    note(c, band(r, 0., 0.45), name, t, 0.5);
    label(c, band(r, 0.45, 1.), value, t, t.type_scale.copy_lg, 0.5);
}
fn point((x, y): (f32, f32), r: f32, a: f32) -> (f32, f32) {
    (x + r * a.cos(), y + r * a.sin())
}
fn ring(f: &mut Field<'_, '_>, at: (f32, f32), radius: f32, width: f32, ink: Color) {
    let r = f.area(at.0 - radius, at.1 - radius, radius * 2., radius * 2.);
    f.c.stroke_rounded_rect(r, CornerRadii::all(radius * f.scale), width * f.scale, ink);
}
fn tone(i: Tones<'_>, n: usize, l: f32) -> Color {
    i.of(n, [l; 2], 0.15)
}

trait Model {
    const NAME: &'static str;
    fn title(&self) -> &str {
        Self::NAME
    }
    const PANEL: Panel;
    fn gesture(&self) -> Gesture;
    fn reading(&self) -> String;
    fn caption(&self) -> String;
    // More than the short caption, so a listener can follow the moving parts.
    fn spoken_detail(&self) -> String {
        self.caption()
    }
    fn draw(&self, f: &mut Field<'_, '_>, ink: Tones<'_>, large: bool);
    fn detail(&self, c: &mut Canvas<'_>, r: Rect, t: &Theme);
    fn empty(&self) -> bool {
        false
    }
    fn grip(&self, plan: &Plan, t: &Theme) -> Option<Rect> {
        if let Gesture::Wind(x, y, _) = self.gesture() {
            let size = match Self::PANEL {
                Panel::Cylinder => 46.,
                Panel::Landscape => 82.,
                Panel::Gears => 68.,
                _ => 98.,
            };
            return Some(plan.grip(t, x, y, size, size));
        }
        None
    }
}

fn paint<M: Model>(model: &M, b: &Bench, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
    let t = ctx.theme;
    let r = b.card.bounds();
    if c.current_clip().intersection(&r).is_none() {
        return;
    }
    b.card.paint_card(c, t);
    let plan = &b.plan;
    let state = b.card.state();
    let size = b.card.size();
    let large = size == GlanceSize::Large;
    let valid = state.has_value() && !model.empty();
    let a = t.type_scale;
    let w = plan.words;
    let name = state.words().map_or_else(|| model.caption(), String::from);
    if !valid {
        note(
            c,
            b.card.content(t),
            state.words().unwrap_or("No samples"),
            t,
            0.5,
        );
        return;
    }
    let read = model.reading();
    let look = b.controls.look(b.id, 0, ctx);
    let picture = plan.picture;
    if picture.is_empty() {
        return;
    }
    let draw =
        |c: &mut Canvas<'_>, _: Rect| model.draw(&mut plan.field(c), Tones::new(t, &b.card), large);
    if M::PANEL.has_backdrop() {
        let fades = [GlanceEdge::Left, GlanceEdge::Right]
            .into_iter()
            .filter(|_| matches!(M::PANEL, Panel::Landscape))
            .map(|edge| GlanceFade::new(edge, 0., t.spacing.s4));
        b.card.paint_picture(c, picture, fades, t, draw);
    } else {
        c.push_clip(picture);
        draw(c, picture);
        c.pop_clip();
    }
    let corners = CornerRadii::all(t.radii.xxl).inner(GlanceCard::margin(t));
    if look.press || look.hover {
        c.fill_rounded_rect(
            picture,
            corners,
            t.palette
                .text
                .with_alpha(if look.press { 0.11 } else { 0.045 }),
        );
    }
    if look.focus {
        c.draw_focus_ring(
            picture,
            corners,
            t.focus_width,
            t.focus_offset,
            t.palette.focus,
        );
    }
    if size == GlanceSize::Small {
        label(
            c,
            w,
            if state.is_live() { &read } else { &name },
            t,
            a.copy_lg,
            0.5,
        );
    } else if !large && w.height > t.spacing.s8 {
        note(c, band(w, 0.1, 0.32), model.title(), t, 0.);
        label(
            c,
            band(w, 0.32, 0.64),
            &read,
            t,
            if w.width < 120. { a.copy_lg } else { a.heading },
            0.,
        );
        note(c, band(w, 0.64, 0.9), &name, t, 0.);
    } else {
        let n = if large { a.heading } else { a.copy_lg };
        let width = (crate::font::measure_text(&read, n, FontWeight::SemiBold).width
            + t.spacing.s2)
            .ceil()
            .min(w.width);
        let rest = Rect::new(w.x, w.y, w.width - width, w.height);
        label(
            c,
            Rect::new(rest.right(), w.y, width, w.height),
            &read,
            t,
            n,
            1.,
        );
        if large {
            label(c, band(rest, 0., 0.55), model.title(), t, a.copy_lg, 0.);
            note(c, band(rest, 0.55, 1.), &name, t, 0.);
        } else {
            note(c, rest, &name, t, 0.);
        }
    }
    if large {
        model.detail(c, plan.detail, t);
    }
}

macro_rules! instrument {
    ($name:ident, $doc:literal $(, $extra:ident: $ty:ty)*) => {
        #[doc = $doc]
        #[derive(Debug)]
        pub struct $name {
            bench: Bench,
            $($extra: $ty,)*
        }
        impl $name {
            /// Current setting, including a drag in progress.
            #[must_use]
            pub fn value(&self) -> usize {
                self.bench.value
            }
            /// Set the model without reporting a user change.
            pub fn set_value(&mut self, v: usize) {
                let b = &mut self.bench;
                b.cancel();
                b.value = v.clamp(b.min, b.max);
                b.changed = None;
            }
            /// Most recent completed edit since the last call.
            pub fn take_change(&mut self) -> Option<usize> {
                self.bench.changed.take()
            }
            /// Choose a fixed layout.
            #[must_use]
            pub fn with_size(mut self, size: GlanceSize) -> Self {
                self.set_size(Some(size));
                self
            }
            /// Use the available rectangle with `None`.
            pub fn set_size(&mut self, size: Option<GlanceSize>) {
                self.bench.card.set_size(size);
            }
            /// Start with an explicit reading state.
            #[must_use]
            pub fn with_state(mut self, state: GlanceState) -> Self {
                self.set_state(state);
                self
            }
            /// A non-live instrument is read-only.
            pub fn set_state(&mut self, state: GlanceState) {
                self.bench.cancel();
                self.bench.card.set_state(state);
            }
            fn act(&mut self, a: Act) {
                let g = self.gesture();
                self.bench.act(a, g);
            }
        }
        impl Widget for $name {
            fn id(&self) -> WidgetId {
                self.bench.id
            }
            fn measure(&self, c: Constraints, _: &UiContext<'_>) -> Size {
                self.bench.card.measure(c)
            }
            fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
                let t = ctx.theme;
                let valid = self.bench.card.state().has_value() && !self.empty();
                let read = if valid {
                    format!("{}, {}", self.reading(), self.spoken_detail())
                } else {
                    "No reading".into()
                };
                let name = super::super::spoken([
                    Self::NAME,
                    &read,
                    self.bench.card.state().words().unwrap_or_default(),
                ]);
                let b = &mut self.bench;
                b.card.begin(r, ctx);
                // Reflow immediately so painted and touch geometry never diverge.
                let mut motion = t.motion;
                motion.reduced = true;
                b.card.advance(0., &motion);
                b.plan = Plan::new(&b.card, t, Self::PANEL);
                b.controls.start();
                if valid {
                    b.controls.add(
                        0,
                        b.plan.picture,
                        Self::NAME,
                        Deed::Turn([b.value as f64, b.min as f64, b.max as f64, 1.], read),
                        b.card.state().is_live() && b.min < b.max,
                    );
                    if let Some(grip) = self.grip(&self.bench.plan, t) {
                        self.bench.controls.grip(grip);
                    }
                }
                LayoutNode::new(self.id(), &name, WidgetRole::Surface, r)
                    .with_semantics(Semantics::new(AccessRole::Group).named(&name))
                    .with_contrast(t.palette.muted, t.palette.surface, false)
                    .with_children(self.bench.controls.nodes())
            }
            fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
                paint(self, &self.bench, c, ctx);
            }
            fn handle_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
                let id = self.id();
                let (response, act) = self.bench.controls.event(id, e, ctx);
                if let Some(a) = act {
                    if self.bench.card.state().is_live() {
                        self.act(a);
                    }
                }
                response
            }
            fn handle_accessibility_action(
                &mut self,
                id: WidgetId,
                a: &AccessAction,
                _: &UiContext<'_>,
            ) -> EventResponse {
                if !self.bench.card.state().is_live() {
                    return EventResponse::IGNORED;
                }
                let Some(act) = self.bench.controls.access(id, a) else {
                    return EventResponse::IGNORED;
                };
                if let Some(a) = act {
                    self.act(a);
                }
                EventResponse {
                    request_focus: true,
                    ..EventResponse::HANDLED_REPAINT
                }
            }
        }
    };
}
use instrument;
