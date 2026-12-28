//! Silent instruments. The host owns the audio clock and supplies transport positions.
use super::{live_parts::Tones, time_parts::fade};
mod finish;
use super::daily_parts::{around, turn_of};
use super::home_parts::{Act, Controls, Deed, band, ink_on, on_ring, text};
use crate::{AccessAction, prelude::*};
use finish::*;
use std::f32::consts::TAU;

fn at(r: Rect, x: f32, y: f32) -> Point {
    Point::new(r.x + x * r.width, r.y + y * r.height)
}
fn section(r: Rect, x: f32, y: f32, w: f32, h: f32) -> Rect {
    Rect::new(
        r.x + x * r.width,
        r.y + y * r.height,
        r.width * w,
        r.height * h,
    )
}
fn column(r: Rect, i: usize, n: usize, gap: f32) -> Rect {
    let step = (r.width + gap) / n as f32;
    Rect::new(r.x + i as f32 * step, r.y, step - gap, r.height)
}
fn row(r: Rect, i: usize, n: usize, gap: f32) -> Rect {
    let step = (r.height + gap) / n as f32;
    Rect::new(r.x, r.y + i as f32 * step, r.width, step - gap)
}
fn bottom(r: Rect, h: f32, gap: f32) -> (Rect, Rect) {
    (
        Rect::new(r.x, r.y, r.width, r.height - h - gap),
        Rect::new(r.x, r.bottom() - h, r.width, h),
    )
}
fn caption(c: &mut Canvas<'_>, r: Rect, s: &str, t: &Theme, ink: Color) {
    text(
        c,
        t,
        r,
        s,
        (t.type_scale.label, FontWeight::Medium),
        ink,
        0.5,
    )
}
fn round(c: &mut Canvas<'_>, r: Rect, radius: f32, color: Color) {
    c.fill_rounded_rect(r, CornerRadii::all(radius), color);
}

#[derive(Debug)]
struct Panel {
    id: WidgetId,
    card: GlanceCard,
    keys: Controls,
    area: Rect,
    count: usize,
    changed: bool,
    vibration: f32,
}
impl Default for Panel {
    fn default() -> Self {
        Self {
            id: WidgetId::next(),
            card: GlanceCard::new(),
            keys: Controls::default(),
            area: Rect::ZERO,
            count: 0,
            changed: false,
            vibration: 0.,
        }
    }
}
impl Panel {
    fn small(&self) -> bool {
        self.card.size() == GlanceSize::Small
    }
    fn large(&self) -> bool {
        self.card.size() == GlanceSize::Large
    }
    fn rect(&self, i: usize) -> Rect {
        self.keys.rect(i)
    }
    fn add(&mut self, i: usize, r: Rect, name: &str, deed: Deed) {
        self.count = self.count.max(i + 1);
        self.keys.add(i, r, name, deed, true);
    }
    fn value(&mut self, i: usize, r: Rect, name: &str, [now, lo, hi]: [i32; 3], words: String) {
        self.add(
            i,
            r,
            name,
            Deed::Turn([now as f64, lo as f64, hi as f64, 1.], words),
        );
    }
    fn button(&self, c: &mut Canvas<'_>, i: usize, s: &str, on: bool, t: &Theme) {
        let p = &t.palette;
        let r = self.rect(i);
        if on {
            c.draw_line(
                at(r, 0.33, 0.87),
                at(r, 0.67, 0.87),
                t.focus_width,
                p.accent_ink,
            );
        }
        caption(c, r, s, t, p.text);
    }
}
fn amount(a: Act, now: i32, lo: i32, hi: i32, drag: impl FnOnce(Point) -> f32) -> i32 {
    match a {
        Act::Step(_, by) => now + by as i32,
        Act::Set(_, v) => v.round() as i32,
        Act::End(_, high) => {
            if high {
                hi
            } else {
                lo
            }
        }
        Act::Drag(_, p) => lo + ((hi - lo) as f32 * drag(p).clamp(0., 1.)).round() as i32,
        _ => now,
    }
    .clamp(lo, hi)
}
fn key(a: Act) -> usize {
    match a {
        Act::Press(i)
        | Act::Drop(i)
        | Act::Undo(i)
        | Act::Drag(i, _)
        | Act::Step(i, _)
        | Act::Set(i, _)
        | Act::End(i, _) => i,
    }
}

// Layout, focus and gesture cancellation are shared. Each instrument owns its model,
// the shape of its playing surface and the meaning of a movement across it.
macro_rules! instrument {
    ($name:ident,$title:literal,$doc:literal,$state:ty,$initial:expr) => {
        #[doc=$doc]
        #[derive(Debug)]
        pub struct $name {
            panel: Panel,
            data: $state,
            before: Option<$state>,
        }
        impl Default for $name {
            fn default() -> Self {
                Self::new()
            }
        }
        impl $name {
            /// Creates an instrument at rest.
            pub fn new() -> Self {
                Self {
                    panel: Panel::default(),
                    data: $initial,
                    before: None,
                }
            }
            /// Chooses a layout instead of following the available space.
            #[must_use]
            pub fn with_size(mut self, size: GlanceSize) -> Self {
                self.set_size(Some(size));
                self
            }
            /// Returns to automatic sizing with `None`.
            pub fn set_size(&mut self, size: Option<GlanceSize>) {
                self.panel.card.set_size(size)
            }
            /// Show a read-only snapshot when the source is stale or offline.
            /// A missing reading shows the caller's message alone.
            #[must_use]
            pub fn with_state(mut self, state: GlanceState) -> Self {
                self.panel.card.set_state(state);
                self
            }
            /// Whether input changed the instrument since the last call. Read after each event.
            pub fn take_changed(&mut self) -> bool {
                std::mem::take(&mut self.panel.changed)
            }
            fn apply(&mut self, a: Act) {
                let old = Clone::clone(&self.data);
                match a {
                    Act::Drag(..) => {
                        self.before.get_or_insert_with(|| Clone::clone(&old));
                        self.play(a);
                    }
                    Act::Undo(_) => {
                        if let Some(saved) = self.before.take() {
                            self.data = saved;
                        }
                    }
                    Act::Drop(_) => {
                        self.play(a);
                        self.before = None;
                    }
                    _ => self.play(a),
                }
                self.panel.changed |= old != self.data;
            }
        }
        impl Widget for $name {
            fn id(&self) -> WidgetId {
                self.panel.id
            }
            fn measure(&self, c: Constraints, _: &UiContext<'_>) -> Size {
                self.panel.card.measure(c)
            }
            fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
                let t = ctx.theme;
                let f = &mut self.panel;
                f.card.begin(r, ctx);
                f.card.advance(t.motion.slow_ms, &t.motion);
                f.keys.start();
                f.count = 0;
                if t.motion.reduced {
                    f.vibration = 0.;
                }
                let body = r.inset(Insets::all(if f.small() {
                    t.spacing.s2
                } else {
                    t.spacing.s3
                }));
                let head = if f.large() {
                    t.spacing.s8 + t.spacing.s2
                } else {
                    t.spacing.s6
                };
                f.area = Rect::new(body.x, body.y + head, body.width, body.height - head);
                if f.card.state().has_value() {
                    self.arrange(t);
                }
                if !self.panel.card.state().is_live() {
                    self.panel.keys.deactivate();
                }
                let f = &self.panel;
                let name = format!(
                    "{} · {}",
                    $title,
                    f.card
                        .state()
                        .words()
                        .map_or_else(|| self.reading(), str::to_owned)
                );
                LayoutNode::new(f.id, &name, WidgetRole::Surface, r)
                    .with_semantics(Semantics::new(AccessRole::Group).named(&name))
                    .with_contrast(t.palette.text, t.palette.surface, false)
                    .with_children(f.keys.nodes())
            }
            fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
                let f = &self.panel;
                let Some(clip) = c.current_clip().intersection(&f.card.bounds()) else {
                    return;
                };
                let t = ctx.theme;
                let p = &t.palette;
                f.card.paint_card(c, t);
                c.push_clip(clip);
                let body = f.card.bounds().inset(Insets::all(if f.small() {
                    t.spacing.s2
                } else {
                    t.spacing.s3
                }));
                let head = Rect::new(body.x, body.y, body.width, f.area.y - body.y - t.spacing.s1);
                if !f.small() {
                    text(
                        c,
                        t,
                        section(head, 0., 0., 0.58, 1.),
                        $title,
                        (
                            if f.large() {
                                t.type_scale.heading
                            } else {
                                t.type_scale.copy_lg
                            },
                            FontWeight::Medium,
                        ),
                        p.text,
                        0.,
                    );
                }
                let read = if f.small() {
                    head
                } else {
                    section(head, 0.58, 0., 0.42, 1.)
                };
                text(
                    c,
                    t,
                    read,
                    f.card.state().words().unwrap_or(&self.reading()),
                    (
                        if f.large() {
                            t.type_scale.copy_lg
                        } else {
                            t.type_scale.label
                        },
                        FontWeight::Regular,
                    ),
                    p.muted,
                    if f.small() { 0.5 } else { 1. },
                );
                if f.card.state().has_value() {
                    self.draw(c, t);
                    if !f.card.state().is_live() {
                        round(c, f.area, t.radii.md, p.surface.with_alpha(0.46));
                    }
                } else {
                    caption(c, f.area, "—", t, p.muted);
                }
                for i in 0..f.count {
                    let r = f.rect(i);
                    if r.is_empty() {
                        continue;
                    }
                    let look = f.keys.look(f.id, i, ctx);
                    let radii = CornerRadii::all(t.radii.md);
                    if look.hover {
                        c.fill_rounded_rect(
                            r,
                            radii,
                            if look.press { p.press } else { p.hover }.with_alpha(0.22),
                        );
                    }
                    if look.focus {
                        c.draw_focus_ring(r, radii, t.focus_width, t.focus_offset, p.focus);
                    }
                }
                c.pop_clip();
            }
            fn wants_tick(&self) -> bool {
                self.panel.vibration > 0.
            }
            fn handle_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
                let (mut response, act) = self.panel.keys.event(self.panel.id, e, ctx);
                if let Some(a) = act {
                    self.apply(a);
                }
                let motion = &ctx.theme.motion;
                if motion.reduced || matches!(act, Some(Act::Undo(_))) {
                    self.panel.vibration = 0.;
                } else if let Event::Tick { dt_ms } = e {
                    if self.wants_tick() {
                        self.panel.vibration =
                            (self.panel.vibration - dt_ms / motion.slow_ms.max(1.)).max(0.);
                        response.needs_repaint = true;
                    }
                }
                response.request_tick |= self.wants_tick();
                response
            }
            fn handle_accessibility_action(
                &mut self,
                id: WidgetId,
                action: &AccessAction,
                _: &UiContext<'_>,
            ) -> EventResponse {
                let Some(act) = self.panel.keys.access(id, action) else {
                    return EventResponse::IGNORED;
                };
                if let Some(a) = act {
                    self.apply(a);
                }
                EventResponse {
                    request_focus: true,
                    ..EventResponse::HANDLED_REPAINT
                }
            }
        }
    };
}
mod decks;
mod harmony;
mod patch;
mod play;
mod shape;
pub use decks::*;
pub use harmony::*;
pub use patch::*;
pub use play::*;
pub use shape::*;
