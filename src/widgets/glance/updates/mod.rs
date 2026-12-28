//! Cards that move from one reported reading to the next.
use super::{
    GlanceCard, GlanceSize, GlanceState,
    home_parts::{Act, Controls, Deed, card_access, card_methods, text, tick, word_button},
    live_parts::{Beat, Field, Tones, eases, live_card, part},
    spoken,
};
use crate::{AccessAction, prelude::*};

struct Reading {
    title: String,
    value: String,
    note: String,
    facts: [(&'static str, String); 3],
}

trait Feed {
    const NAME: &'static str;
    fn reading(&self) -> Reading;
    fn targets(&self) -> [f32; 4];
    fn picture(&self, c: &mut Canvas<'_>, r: Rect, ink: Tones<'_>, now: [f32; 4], size: GlanceSize);
    fn action(&self) -> Option<&'static str> {
        None
    }
    fn press(&mut self) {}
    fn short_note(&self) -> Option<String> {
        None
    }
    fn replace(&mut self, data: Self)
    where
        Self: Sized,
    {
        *self = data;
    }
    fn details(&self) -> String {
        String::new()
    }
}

#[derive(Default, Debug)]
struct Plan {
    scene: Rect,
    words: Rect,
    facts: Rect,
    button: Rect,
}

impl Plan {
    fn new(card: &GlanceCard, ctx: &UiContext<'_>, button: bool) -> Self {
        let t = ctx.theme;
        let s = t.spacing;
        let mut r = card.content(t);
        let mut p = Self::default();
        if button {
            let h = ctx.control_height();
            let w = if card.size() == GlanceSize::Small {
                r.width
            } else {
                s.s8 * 3.
            };
            p.button = Rect::new(r.right() - w, r.bottom() - h, w, h);
            if card.size() != GlanceSize::Large {
                r.height -= h + s.s1;
            }
        }
        match card.size() {
            GlanceSize::Small => {
                let high = (r.height * 0.48).min(s.s8 * 2.);
                p.words = Rect::new(r.x, r.bottom() - high, r.width, high);
                r.height -= high;
                p.scene = r;
            }
            GlanceSize::Medium => {
                let w = r.width * 0.46;
                p.words = Rect::new(r.x, r.y, w, r.height);
                let x = r.x + w + s.s2;
                p.scene = Rect::new(x, r.y, r.right() - x, card.content(t).height);
                if button {
                    p.button.x = r.x;
                }
            }
            GlanceSize::Large => {
                let h = t.control_heights.touch + s.s2;
                p.facts = Rect::new(r.x, r.bottom() - h, r.width, h);
                if button {
                    p.facts.width -= p.button.width + s.s2;
                }
                let high = s.s8 * 2. + s.s3;
                p.words = Rect::new(r.x, p.facts.y - high - s.s1, r.width, high);
                p.scene = Rect::new(r.x, r.y, r.width, p.words.y - r.y - s.s2);
            }
        }
        p
    }
    fn show<F: Feed>(
        &self,
        c: &mut Canvas<'_>,
        ctx: &UiContext<'_>,
        card: &GlanceCard,
        data: &F,
        now: [f32; 4],
    ) {
        let t = ctx.theme;
        let p = &t.palette;
        let f = t.type_scale;
        let size = card.size();
        let small = size == GlanceSize::Small;
        let state = card.state();
        let label = |c: &mut Canvas<'_>, r: Rect, words: &str, px, weight, color, align| {
            text(c, t, r, words, (px, weight), color, align)
        };
        let muted = FontWeight::Regular;
        let bold = FontWeight::SemiBold;
        if !state.has_value() {
            label(c, self.scene, "–", f.display, bold, p.muted, 0.5);
            let mut top = self.words;
            top.height *= 0.5;
            let mut bottom = top;
            bottom.y = top.bottom();
            card.paint_words(c, (top, bottom), (F::NAME, ""), t);
            return;
        }
        card.paint_picture(c, self.scene, [], t, |c, r| {
            data.picture(c, r, Tones::new(t, card), now, size)
        });
        let a = data.reading();
        let note = state.words().unwrap_or(&a.note);
        let w = self.words;
        let band =
            |r: Rect, y: f32, h: f32| Rect::new(r.x, r.y + y * r.height, r.width, r.height * h);
        let side = if small { 0.5 } else { 0. };
        let short = w.height < 58.;
        let combined = if short && state.is_live() {
            data.short_note()
        } else {
            None
        };
        let note = combined.as_deref().unwrap_or(note);
        if !short {
            label(
                c,
                band(w, 0., 0.28),
                &a.title,
                f.label,
                FontWeight::Medium,
                p.muted,
                side,
            );
        }
        let px = if small { f.heading } else { f.display };
        let value = if short {
            band(w, 0., 0.55)
        } else {
            band(w, 0.26, 0.46)
        };
        let px = super::fitted(
            &a.value,
            [px, f.heading, f.copy_lg, f.copy, f.label],
            bold,
            w.width,
        );
        label(c, value, &a.value, px, bold, p.text, side);
        label(
            c,
            band(
                w,
                if short { 0.55 } else { 0.72 },
                if short { 0.45 } else { 0.28 },
            ),
            note,
            if small {
                f.label
            } else {
                super::fitted(note, [f.copy, f.label], muted, w.width)
            },
            muted,
            state.ink(t),
            side,
        );
        if size == GlanceSize::Large {
            let n = if self.button.is_empty() { 3 } else { 2 };
            let width = (self.facts.width + t.spacing.s2) / n as f32;
            for (i, (name, value)) in a.facts.iter().take(n).enumerate() {
                let r = Rect::new(
                    w.x + i as f32 * width,
                    self.facts.y,
                    width - t.spacing.s2,
                    self.facts.height,
                );
                label(c, band(r, 0.1, 0.4), name, f.label, muted, p.muted, 0.);
                label(c, band(r, 0.5, 0.5), value, f.copy_lg, bold, p.text, 0.);
            }
        }
    }
}

macro_rules! report {
    ($name:ident,$data:ty,$doc:literal) => {
        #[doc=$doc]
        #[derive(Debug)]
        pub struct $name {
            id: WidgetId,
            card: GlanceCard,
            controls: Controls,
            beat: Beat,
            ease: [Animated<f32>; 4],
            plan: Plan,
            data: $data,
        }
        impl $name {
            const EASES: usize = 4;
            /// Starts with the latest report.
            pub fn new(data: $data) -> Self {
                Self {
                    id: WidgetId::next(),
                    card: GlanceCard::new(),
                    controls: Controls::default(),
                    beat: Beat::default(),
                    ease: eases(),
                    plan: Plan::default(),
                    data,
                }
            }
            /// Replaces the report. The picture follows it without extrapolating.
            pub fn update(&mut self, data: $data) {
                self.data.replace(data);
            }
            card_methods!();
            fn aims(&self) -> [f32; 4] {
                self.data.targets()
            }
            fn runs(&self) -> Option<f32> {
                None
            }
            fn pass(&mut self, _: f32) {}
            fn act(&mut self, a: Act) {
                if matches!(a, Act::Press(0)) && self.card.state().is_live() {
                    self.data.press();
                }
            }
            fn aloud(&self) -> String {
                String::new()
            }
            fn summary(&self) -> String {
                let name = <$data>::NAME;
                if !self.card.state().has_value() {
                    return name.into();
                }
                let a = self.data.reading();
                let facts = a.facts.map(|(k, v)| format!("{k} {v}")).join(", ");
                spoken([
                    name,
                    &a.title,
                    &a.value,
                    &a.note,
                    &facts,
                    &self.data.details(),
                ])
            }
            fn arrange(&mut self, r: Rect, ctx: &UiContext<'_>) {
                self.card.begin(r, ctx);
                // Hidden values must not keep the host awake or replay when it reconnects.
                if !self.card.state().is_live() || ctx.theme.motion.reduced {
                    for (ease, target) in self.ease.iter_mut().zip(self.data.targets()) {
                        ease.snap_to(target);
                    }
                }
                self.controls.start();
                let button = self.data.action().filter(|_| self.card.state().is_live());
                self.plan = Plan::new(&self.card, ctx, button.is_some());
                if let Some(name) = button {
                    self.controls
                        .add(0, self.plan.button, name, Deed::Press, true);
                }
            }
            fn paint_parts(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>, seen: f32) {
                self.plan.show(c, ctx, &self.card, &self.data, self.now());
                if let Some(name) = self.data.action().filter(|_| self.controls.has(0)) {
                    word_button(
                        c,
                        self.plan.button,
                        (None, name),
                        (self.controls.look(self.id, 0, ctx), None),
                        true,
                        ctx.theme,
                        seen,
                    );
                }
            }
        }
        live_card!($name);
    };
}
mod parcel;
pub use parcel::*;
mod tide;
pub use tide::*;
mod golf;
pub use golf::*;
fn field<'a, 'p>(c: &'a mut Canvas<'p>, r: Rect, w: f32, h: f32) -> Field<'a, 'p> {
    let scale = (r.width / w).min(r.height / h);
    Field {
        c,
        o: Point::new(r.center().x, r.center().y - h * scale * 0.5),
        scale,
    }
}

mod greenhouse;
pub use greenhouse::*;
mod scale;
pub use scale::*;
mod farm;
pub use farm::*;
mod kite;
pub use kite::*;
mod game;
pub use game::*;
