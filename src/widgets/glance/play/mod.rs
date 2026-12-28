//! Interactive playing surfaces. The caller owns the score and the result of a move.
use super::{
    GlanceCard, GlanceSize, GlanceState,
    home_parts::{Act, Controls, Deed, text},
    live_parts::{Field, Tones, part},
};
use crate::{AccessAction, prelude::*};
use std::f32::consts::{PI, TAU};
mod evening;
pub use evening::*;
mod aim;
pub use aim::*;
mod teams;
pub use teams::*;

#[derive(Clone, Copy)]
enum Caption {
    Rack,
    Pins,
    Pitch,
    Above,
    Below,
    Left,
    Right,
}

#[derive(Default)]
struct Layout {
    picture: Rect,
    words: Rect,
    extra: Rect,
    side: bool,
}

impl Layout {
    fn new(card: &GlanceCard, t: &Theme, caption: Caption) -> Self {
        let s = t.spacing;
        let mut p = card.bounds().inset(Insets::all(GlanceCard::margin(t)));
        let mut w = card.content(t);
        let small = card.size() == GlanceSize::Small;
        let large = card.size() == GlanceSize::Large;
        let side = !small
            && !large
            && matches!(
                caption,
                Caption::Left | Caption::Right | Caption::Pins | Caption::Rack | Caption::Pitch
            );
        let mut extra = Rect::ZERO;
        if side {
            w.width = if matches!(caption, Caption::Pitch) {
                crate::font::measure_text("Shirt 88", t.type_scale.copy_lg, FontWeight::SemiBold)
                    .width
                    .ceil()
                    + s.s2
            } else {
                (w.width * 0.39).round()
            };
            if matches!(caption, Caption::Left | Caption::Rack | Caption::Pins) {
                let x = w.right() + s.s3;
                p.width = p.right() - x;
                p.x = x;
            } else {
                w.x = card.content(t).right() - w.width;
                p.width = w.x - s.s3 - p.x;
            }
        } else {
            let h = if small {
                s.s5.max(t.type_scale.copy_lg)
            } else {
                s.s8
            };
            let above = matches!(caption, Caption::Above | Caption::Right);
            if large && matches!(caption, Caption::Rack | Caption::Pins) {
                let width = (w.width * 0.25).round();
                extra = Rect::new(w.right() - width, w.y, width, w.height - h - s.s2);
                p.width = extra.x - s.s2 - p.x;
            } else if large {
                let height = s.s8 + s.s4;
                extra = Rect::new(
                    w.x,
                    if above { w.bottom() - height } else { w.y },
                    w.width,
                    height,
                );
                if above {
                    p.height = extra.y - s.s2 - p.y;
                } else {
                    let y = extra.bottom() + s.s2;
                    p.height = p.bottom() - y;
                    p.y = y;
                }
            }
            if above {
                let y = w.y + h + s.s1;
                p.height = p.bottom() - y;
                p.y = y;
            } else {
                w.y = w.bottom() - h;
                p.height = w.y - s.s1 - p.y;
            }
            w.height = h;
        }
        Self {
            picture: p,
            words: w,
            extra,
            side,
        }
    }
}

struct Play {
    id: WidgetId,
    card: GlanceCard,
    controls: Controls,
    layout: Layout,
    value: usize,
    start: Option<usize>,
    sent: Option<usize>,
    progress: f32,
    visible: std::cell::Cell<bool>,
}
impl Play {
    fn new() -> Self {
        Self {
            id: WidgetId::next(),
            card: GlanceCard::new(),
            controls: Controls::default(),
            layout: Layout::default(),
            value: 0,
            start: None,
            sent: None,
            progress: 1.,
            visible: std::cell::Cell::new(true),
        }
    }
    fn cancel(&mut self) {
        if let Some(old) = self.start.take() {
            self.value = old;
        }
        self.progress = 1.;
        self.controls.deactivate();
    }
    fn refresh(&mut self, len: usize) {
        let focus = self.controls.focused();
        self.cancel();
        if len > 0 {
            self.controls.set_focus(focus);
        }
        self.value = self.value.min(len.saturating_sub(1));
        self.sent = None;
    }
}

type XY = (f32, f32);
fn tone(i: Tones<'_>, n: usize, l: f32) -> Color {
    i.of(n, [l; 2], 0.16)
}
fn polar((x, y): XY, r: f32, a: f32) -> XY {
    (x + r * a.cos(), y + r * a.sin())
}
fn ring(f: &mut Field<'_, '_>, (x, y): XY, r: f32, width: f32, color: Color) {
    f.c.stroke_rounded_rect(
        f.area(x - r, y - r, r * 2., r * 2.),
        CornerRadii::all(r * f.scale),
        width * f.scale,
        color,
    );
}
fn nearest(p: XY, points: impl Iterator<Item = XY>) -> usize {
    let dist = |(x, y): XY| (x - p.0).hypot(y - p.1);
    points
        .enumerate()
        .min_by(|a, b| dist(a.1).total_cmp(&dist(b.1)))
        .map_or(0, |a| a.0)
}
fn section(r: Rect, a: f32, b: f32) -> Rect {
    Rect::new(r.x + a * r.width, r.y, r.width * (b - a), r.height)
}
fn row(r: Rect, a: f32, b: f32) -> Rect {
    Rect::new(r.x, r.y + a * r.height, r.width, r.height * (b - a))
}
fn words(c: &mut Canvas<'_>, r: Rect, t: &Theme, label: &str, size: f32, align: f32) {
    let muted = size == t.type_scale.label;
    text(
        c,
        t,
        r,
        label,
        (
            size,
            if muted {
                FontWeight::Regular
            } else {
                FontWeight::SemiBold
            },
        ),
        if muted {
            t.palette.muted
        } else {
            t.palette.text
        },
        align,
    );
}
fn fact(c: &mut Canvas<'_>, r: Rect, t: &Theme, label: &str, value: &str) {
    words(c, row(r, 0., 0.45), t, label, t.type_scale.label, 0.5);
    words(c, row(r, 0.45, 1.), t, value, t.type_scale.copy_lg, 0.5);
}

// Drawing and aiming share coordinates: center x = 0, height = 100, half width = w.
trait Game {
    const ANIMATE: bool = false;
    const NAME: &'static str;
    const CAPTION: Caption;
    fn count(&self) -> usize;
    fn hit(&self, p: XY, w: f32) -> usize;
    fn read(&self) -> String;
    fn note(&self) -> String;
    fn draw(&self, f: &mut Field<'_, '_>, i: Tones<'_>, w: f32, large: bool);
    fn detail(&self, c: &mut Canvas<'_>, r: Rect, i: Tones<'_>);
}
fn paint<G: Game>(g: &G, b: &Play, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
    b.visible
        .set(c.current_clip().intersection(&b.card.bounds()).is_some());
    if !b.visible.get() {
        return;
    }
    let t = ctx.theme;
    b.card.paint_card(c, t);
    let state = b.card.state();
    if !state.has_value() || g.count() == 0 {
        words(
            c,
            b.card.content(t),
            t,
            state.words().unwrap_or("No entries"),
            t.type_scale.copy,
            0.5,
        );
        return;
    }
    let l = &b.layout;
    let a = t.type_scale;
    let p = l.picture;
    let ink = Tones::new(t, &b.card);
    let large = b.card.size() == GlanceSize::Large;
    b.card.paint_picture(c, p, [], t, |c, _| {
        let mut f = Field::new(c, p, 100.);
        g.draw(&mut f, ink, p.width * 50. / p.height, large);
    });
    let look = b.controls.look(b.id, 0, ctx);
    let corners = CornerRadii::all(t.radii.xxl).inner(GlanceCard::margin(t));
    if look.hover || look.press {
        c.fill_rounded_rect(
            p,
            corners,
            t.palette
                .text
                .with_alpha(if look.press { 0.12 } else { 0.04 }),
        );
    }
    if look.focus {
        c.draw_focus_ring(p, corners, t.focus_width, t.focus_offset, t.palette.focus);
    }
    let w = l.words;
    let read = g.read();
    let note = g.note();
    let caption = state.words().unwrap_or(&note);
    if l.side {
        words(c, row(w, 0.16, 0.36), t, G::NAME, a.label, 0.);
        let size = if matches!(G::CAPTION, Caption::Pitch) {
            a.copy_lg
        } else {
            a.heading
        };
        words(c, row(w, 0.36, 0.62), t, &read, size, 0.);
        words(c, row(w, 0.62, 0.84), t, caption, a.label, 0.);
    } else if b.card.size() == GlanceSize::Small {
        words(c, w, t, state.words().unwrap_or(&read), a.copy, 0.5);
    } else {
        words(c, section(w, 0., 0.53), t, &read, a.copy_lg, 0.);
        words(c, section(w, 0.55, 1.), t, caption, a.label, 1.);
    }
    if large {
        g.detail(c, l.extra, ink);
    }
}
macro_rules! game {
    ($name:ident, $doc:literal, $($field:ident:$ty:ty),*) => {
        #[doc = $doc]
        pub struct $name {
            b: Play,
            $($field: $ty),*
        }
        impl $name {
            /// Fix one size instead of following the available rectangle.
            #[must_use]
            pub fn with_size(mut self, size: GlanceSize) -> Self {
                self.set_size(Some(size));
                self
            }
            /// Return to automatic layout with None.
            pub fn set_size(&mut self, size: Option<GlanceSize>) {
                self.b.card.set_size(size);
            }
            /// Choose the freshness of the feed.
            #[must_use]
            pub fn with_state(mut self, state: GlanceState) -> Self {
                self.set_state(state);
                self
            }
            /// A non-live feed cancels a gesture and accepts no moves.
            pub fn set_state(&mut self, state: GlanceState) {
                if !state.is_live() {
                    self.b.cancel();
                }
                self.b.card.set_state(state);
            }
            /// Current aim or zero-based choice, including a drag preview. Zero on an empty feed.
            pub fn value(&self) -> usize {
                self.b.value
            }
            /// Display the caller's aim or selection without sending it back.
            pub fn set_value(&mut self, n: usize) {
                self.b.value = n;
                self.b.start = None;
                self.b.refresh(self.count());
            }
            /// Last move, once. A release commits even if the same spot was chosen again.
            pub fn take_move(&mut self) -> Option<usize> {
                self.b.sent.take()
            }
            fn act(&mut self, a: Act) {
                let count = self.count();
                if count == 0 || !self.b.card.state().is_live() {
                    return;
                }
                let old = self.value();
                let n = match a {
                    Act::Drag(_, pos) => {
                        self.b.start.get_or_insert(old);
                        let r = self.b.layout.picture;
                        let k = 100. / r.height;
                        self.b.value = self
                            .hit(
                                ((pos.x - r.center().x) * k, (pos.y - r.y) * k),
                                r.width * k / 2.,
                            )
                            .min(count - 1);
                        return;
                    }
                    Act::Drop(_) => {
                        if self.b.start.take().is_none() {
                            return;
                        }
                        old
                    }
                    Act::Undo(_) => {
                        if let Some(before) = self.b.start.take() {
                            self.b.value = before;
                        }
                        return;
                    }
                    Act::Step(_, delta) => old.saturating_add_signed(delta as isize),
                    Act::Set(_, v) => v.round() as usize,
                    Act::End(_, last) => {
                        if last {
                            count - 1
                        } else {
                            0
                        }
                    }
                    Act::Press(_) => old,
                }
                .min(count - 1);
                self.b.value = n;
                self.b.sent = Some(n);
            }
        }
        impl Widget for $name {
            fn id(&self) -> WidgetId {
                self.b.id
            }
            fn measure(&self, c: Constraints, _: &UiContext<'_>) -> Size {
                self.b.card.measure(c)
            }
            fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
                let t = ctx.theme;
                self.b.card.begin(r, ctx);
                if t.motion.reduced {
                    self.b.progress = 1.;
                }
                let mut motion = t.motion;
                motion.reduced = true;
                self.b.card.advance(0., &motion);
                self.b.layout = Layout::new(&self.b.card, t, Self::CAPTION);
                self.b.controls.start();
                let count = self.count();
                let state = self.b.card.state();
                let desc = if state.has_value() && count > 0 {
                    let desc = format!("{}, {}", self.read(), self.note());
                    self.b.controls.add(
                        0,
                        self.b.layout.picture,
                        Self::NAME,
                        Deed::Turn(
                            [self.value() as f64, 0., (count - 1) as f64, 1.],
                            desc.clone(),
                        ),
                        state.is_live(),
                    );
                    desc
                } else {
                    "No entries".to_string()
                };
                let label = super::super::spoken([Self::NAME, &desc, state.words().unwrap_or_default()]);
                LayoutNode::new(self.id(), &label, WidgetRole::Surface, r)
                    .with_semantics(Semantics::new(AccessRole::Group).named(&label))
                    .with_contrast(t.palette.muted, t.palette.surface, false)
                    .with_children(self.b.controls.nodes())
            }
            fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
                paint(self, &self.b, c, ctx);
            }
            fn wants_tick(&self) -> bool {
                self.b.visible.get() && self.b.progress < 1.
            }
            fn handle_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
                if !self.b.card.state().is_live() {
                    return EventResponse::IGNORED;
                }
                if ctx.is_focused(self.id())
                    && matches!(
                        e,
                        Event::KeyDown {
                            key: Key::Enter | Key::Character(' '),
                            ..
                        }
                    )
                {
                    self.act(Act::Press(0));
                    return EventResponse::HANDLED_REPAINT;
                }
                let (mut response, a) = self.b.controls.event(self.id(), e, ctx);
                if ctx.theme.motion.reduced {
                    self.b.progress = 1.;
                }
                if let Event::Tick { dt_ms } = e {
                    if self.wants_tick() {
                        self.b.progress =
                            part(self.b.progress + dt_ms.max(0.) / ctx.theme.motion.slow_ms.max(1.));
                        response.needs_repaint = true;
                    }
                }
                if Self::ANIMATE
                    && !ctx.theme.motion.reduced
                    && matches!(a, Some(Act::Drop(_)))
                    && self.b.start.is_some()
                {
                    self.b.progress = 0.;
                }
                response.request_tick |= self.wants_tick();
                if let Some(a) = a {
                    self.act(a);
                }
                response
            }
            fn handle_accessibility_action(
                &mut self,
                id: WidgetId,
                action: &AccessAction,
                _: &UiContext<'_>,
            ) -> EventResponse {
                let Some(a) = self.b.controls.access(id, action) else {
                    return EventResponse::IGNORED;
                };
                if let Some(a) = a {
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
use game;
