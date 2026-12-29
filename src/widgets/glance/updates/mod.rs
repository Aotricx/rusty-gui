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
    /// The picture fills its place, so its corners follow those of the card. One of single
    /// things on the card keeps its own.
    const FILLS: bool = true;
    fn reading(&self) -> Reading;
    fn targets(&self) -> [f32; 4];
    fn picture(&self, c: &mut Canvas<'_>, r: Rect, ink: Tones<'_>, now: [f32; 4], size: GlanceSize);
    /// The part of `r` with the rounded picture. [`Feed::around`] writes beside it.
    fn frame(&self, r: Rect, _: &Theme, _: GlanceSize) -> Rect {
        r
    }
    fn around(&self, _: &mut Canvas<'_>, _: Rect, _: Tones<'_>, _: GlanceSize) {}
    fn interval(&self) -> Option<f32> {
        None
    }
    fn footer(&self, t: &Theme) -> f32 {
        t.spacing.s8 * 2. + t.spacing.s4
    }
    fn caption(&self, c: &mut Canvas<'_>, panel: Panel, reading: &Reading) {
        panel.standard(c, reading);
    }
    fn action(&self) -> Option<&'static str> {
        None
    }
    fn press(&mut self) {}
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
    button: Rect,
}

#[derive(Clone, Copy)]
struct Panel<'a> {
    r: Rect,
    ink: Tones<'a>,
    size: GlanceSize,
}

fn row(r: Rect, offset: f32, h: f32) -> Rect {
    Rect::new(r.x, r.y + offset, r.width, h)
}
fn col(r: Rect, start: f32, width: f32) -> Rect {
    Rect::new(r.x + start, r.y, width, r.height)
}
fn line(c: &mut Canvas<'_>, t: &Theme, r: Rect, words: &str, px: f32, color: Color, align: f32) {
    let f = t.type_scale;
    let weight = if px > f.copy {
        FontWeight::SemiBold
    } else {
        FontWeight::Medium
    };
    let px = super::fitted(
        words,
        [
            px,
            px.min(f.heading),
            px.min(f.copy_lg),
            px.min(f.copy),
            f.label,
        ],
        weight,
        r.width,
    );
    // A row lower than the line would cut the tails of its letters.
    let short = (px * 1.4 - r.height).max(0.);
    let r = r.inset(Insets::symmetric(0., -short * 0.5));
    text(c, t, r, words, (px, weight), color, align);
}
/// How far from the side of the picture `r` the middle of a round thing has to stay so that the
/// rounded corner does not cut it. `up` is how far it is from the top or the bottom.
fn past_corner(r: Rect, t: &Theme, up: f32, reach: f32) -> f32 {
    let corner = CornerRadii::all(t.radii.xxl)
        .inner(GlanceCard::margin(t))
        .top_left
        .min(r.width.min(r.height) * 0.5);
    let (free, down) = (corner - reach, (corner - up).max(0.));
    if free <= down {
        return corner.max(reach);
    }
    (corner - (free * free - down * down).sqrt()).max(reach)
}
fn label(c: &mut Canvas<'_>, t: &Theme, r: Rect, words: &str) {
    let p = &t.palette;
    c.fill_rounded_rect(r, CornerRadii::all(t.radii.sm), p.surface);
    line(
        c,
        t,
        r.inset(Insets::symmetric(t.spacing.s1, 0.)),
        words,
        t.type_scale.label,
        p.text,
        0.5,
    );
}

impl Panel<'_> {
    fn note<'a>(&'a self, n: &'a str) -> &'a str {
        self.ink.state.words().unwrap_or(n)
    }
    fn block(self, c: &mut Canvas<'_>, a: &Reading) {
        let t = self.ink.t;
        let f = t.type_scale;
        let p = &t.palette;
        let s = t.spacing;
        let small = self.size == GlanceSize::Small;
        let align = if small { 0.5 } else { 0. };
        let r = self.r;
        let h = if small { s.s6 } else { s.s8 };
        let gap = if small { 0. } else { s.s1 };
        let cap = ((r.height - h - 2. * gap) * 0.5).min(s.s4);
        line(c, t, row(r, 0., cap), &a.title, f.label, p.muted, align);
        line(
            c,
            t,
            row(r, cap + gap, h),
            &a.value,
            if small { f.heading } else { f.display },
            p.text,
            align,
        );
        line(
            c,
            t,
            row(r, cap + h + 2. * gap, cap),
            self.note(&a.note),
            if small { f.label } else { f.copy },
            self.ink.state.ink(t),
            align,
        );
    }
    fn standard(self, c: &mut Canvas<'_>, a: &Reading) {
        let t = self.ink.t;
        let s = t.spacing;
        let p = &t.palette;
        let f = t.type_scale;
        let r = self.r;
        let large = self.size == GlanceSize::Large;
        let split = r.width * 0.51;
        let main = if large { col(r, 0., split - s.s2) } else { r };
        Self { r: main, ..self }.block(c, a);
        if self.size == GlanceSize::Small {
            return;
        }
        let area = if large {
            col(r, split, r.width - split)
        } else {
            row(r, r.height - s.s5 * 2., s.s5 * 2.)
        };
        let n = if large { 3 } else { 2 };
        let h = area.height / n as f32;
        for (i, (key, value)) in a.facts.iter().take(n).enumerate() {
            let band = row(area, i as f32 * h, h);
            let w = area.width * 0.44;
            line(c, t, col(band, 0., w), key, f.label, p.muted, 0.);
            line(
                c,
                t,
                col(band, w, band.width - w),
                value,
                f.copy,
                p.text,
                1.,
            );
        }
    }
}

impl Plan {
    fn new(card: &GlanceCard, ctx: &UiContext<'_>, button: bool, footer: f32) -> Self {
        let t = ctx.theme;
        let s = t.spacing;
        let mut r = card.content(t);
        let mut p = Self::default();
        if button {
            let h = ctx.control_height();
            let width = if card.size() == GlanceSize::Large {
                s.s8 * 3.
            } else if card.size() == GlanceSize::Medium {
                r.width * 0.46
            } else {
                r.width
            };
            let x = if card.size() == GlanceSize::Large {
                r.right() - width
            } else {
                r.x
            };
            p.button = Rect::new(x, r.bottom() - h, width, h);
            if card.size() != GlanceSize::Large {
                r.height -= h + s.s2;
            }
        }
        match card.size() {
            GlanceSize::Small => {
                let h = if button { s.s8 } else { s.s8 + s.s6 };
                p.words = row(r, r.height - h, h);
                p.scene = row(r, 0., r.height - h - s.s2);
            }
            GlanceSize::Medium => {
                let w = r.width * 0.46;
                p.words = col(r, 0., w);
                p.scene = col(card.content(t), w + s.s2, r.width - w - s.s2);
            }
            GlanceSize::Large => {
                p.words = row(r, r.height - footer, footer);
                p.scene = row(r, 0., r.height - footer - s.s3);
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
        let size = card.size();
        if !card.state().has_value() {
            line(
                c,
                t,
                self.scene,
                "–",
                t.type_scale.display,
                t.palette.muted,
                0.5,
            );
            let h = self.words.height * 0.5;
            card.paint_words(
                c,
                (row(self.words, 0., h), row(self.words, h, h)),
                (F::NAME, ""),
                t,
            );
            return;
        }
        let ink = Tones::new(t, card);
        let frame = data.frame(self.scene, t, size);
        if F::FILLS {
            card.paint_picture(c, frame, [], t, |c, r| data.picture(c, r, ink, now, size));
        } else {
            c.push_clip(frame);
            data.picture(c, frame, ink, now, size);
            c.pop_clip();
        }
        data.around(c, self.scene, ink, size);
        data.caption(
            c,
            Panel {
                r: self.words,
                ink,
                size,
            },
            &data.reading(),
        );
    }
}

macro_rules! report {
    ($name:ident,$data:ty,$doc:literal) => {
        report!($name, $data, $data, $doc);
    };
    ($name:ident,$data:ty,$input:ty,$doc:literal) => {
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
            pub fn new(data: $input) -> Self {
                Self {
                    id: WidgetId::next(),
                    card: GlanceCard::new(),
                    controls: Controls::default(),
                    beat: Beat::default(),
                    ease: eases(),
                    plan: Plan::default(),
                    data: data.into(),
                }
            }
            /// Replaces the report. The picture follows it without extrapolating.
            pub fn update(&mut self, data: $input) {
                self.data.replace(data.into());
            }
            card_methods!();
            fn aims(&self) -> [f32; 4] {
                self.data.targets()
            }
            fn runs(&self) -> Option<f32> {
                self.data
                    .interval()
                    .filter(|_| self.beat.lively && self.card.state().is_live())
            }
            fn pass(&mut self, seconds: f32) {
                self.beat.clock += seconds.min(0.12);
            }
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
                let facts = a
                    .facts
                    .into_iter()
                    .filter(|(_, v)| !v.is_empty())
                    .map(|(k, v)| format!("{k} {v}"))
                    .collect::<Vec<_>>()
                    .join(", ");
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
                self.plan = Plan::new(
                    &self.card,
                    ctx,
                    button.is_some(),
                    self.data.footer(ctx.theme),
                );
                if let Some(name) = button {
                    self.controls
                        .add(0, self.plan.button, name, Deed::Press, true);
                }
            }
            fn paint_parts(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>, seen: f32) {
                let mut now = self.now();
                if self.data.interval().is_some() {
                    now[3] = self.beat.clock;
                }
                self.plan.show(c, ctx, &self.card, &self.data, now);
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
