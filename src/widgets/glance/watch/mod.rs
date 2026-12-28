//! A strip of observations. Only a committed change leaves the card.
use super::home_parts::{Act, Controls, Deed, along, card_access, round_button, text};
use super::live_parts::{Field, Tones};
use super::{GlanceCard, GlanceSize, GlanceState, spoken};
use crate::{AccessAction, prelude::*, widgets::draw_icon};
use std::{cell::Cell, f32::consts::TAU};

mod forecast;
pub use forecast::*;
mod frame;
use frame::*;
mod instruments;
pub use instruments::*;
mod outside;
pub use outside::*;
mod indoors;
pub use indoors::*;

/// A single observation, drawn at the selected position of a [WatchCard].
pub trait WatchReading {
    /// Main reading, short caption and supporting information.
    fn lines(&self) -> [String; 3];
    /// Draw inside the picture. The frame handles cropping and rounding.
    fn draw(&self, canvas: &mut Canvas<'_>, area: Rect, theme: &Theme, card: &GlanceCard);
    /// Offer playback when the observations form a time series.
    const PLAYBACK: bool = false;
}

/// A live view with a thumb strip. Each subject has its own type of reading.
/// Supply readings in order. Replace them as fresh data arrives.
#[derive(Debug)]
pub struct WatchCard<R> {
    id: WidgetId,
    card: GlanceCard,
    name: String,
    readings: Vec<R>,
    index: usize,
    preview: Option<usize>,
    change: Option<usize>,
    controls: Controls,
    picture: Rect,
    copy: Rect,
    visible: Cell<bool>,
    playing: bool,
    elapsed: f32,
    words: [String; 4],
}
const STRIP: usize = 0;
const PREV: usize = 1;
const NEXT: usize = 2;
const PLAY: usize = 3;
const FRAME_MS: f32 = 500.;

impl<R: WatchReading> WatchCard<R> {
    /// Starts at the first reading. An empty collection shows a dash.
    pub fn new(name: impl Into<String>, readings: impl IntoIterator<Item = R>) -> Self {
        Self {
            id: WidgetId::next(),
            card: GlanceCard::new(),
            name: crate::untrusted::display_text(&name.into()).into_owned(),
            readings: readings.into_iter().collect(),
            index: 0,
            preview: None,
            change: None,
            controls: Controls::default(),
            picture: Rect::ZERO,
            copy: Rect::ZERO,
            visible: Cell::new(true),
            playing: false,
            elapsed: 0.,
            words: ["Previous", "Next", "Play", "Pause"].map(String::from),
        }
    }
    glance_accessors!();
    /// Button names in order, previous, next, play and pause.
    #[must_use]
    pub fn with_words(mut self, words: [String; 4]) -> Self {
        self.words = words.map(|s| crate::untrusted::display_text(&s).into_owned());
        self
    }
    /// Replace the collection in place, retaining the selected index where possible.
    pub fn set_readings(&mut self, readings: impl IntoIterator<Item = R>) {
        self.readings = readings.into_iter().collect();
        self.index = self.index.min(self.last());
        self.preview = self.preview.map(|i| i.min(self.last()));
        if self.last() == 0 {
            self.pause();
            self.preview = None;
        }
        self.change = None;
    }
    /// Display a particular entry without reporting user input.
    pub fn select(&mut self, index: usize) {
        self.pause();
        self.index = index.min(self.last());
        self.preview = None;
    }
    /// The displayed index, including any drag preview.
    #[must_use]
    pub fn selected(&self) -> Option<usize> {
        (self.card.state().has_value() && !self.readings.is_empty())
            .then_some(self.preview.unwrap_or(self.index))
    }
    /// The last choice made with a key, a completed gesture or assistive technology.
    pub fn take_change(&mut self) -> Option<usize> {
        self.change.take()
    }
    fn last(&self) -> usize {
        self.readings.len().saturating_sub(1)
    }
    fn pause(&mut self) {
        self.playing = false;
        self.elapsed = 0.;
    }
    fn act(&mut self, act: Act) {
        if !self.card.state().is_live() || self.last() == 0 {
            self.preview = None;
            return;
        }
        if let Act::Press(PLAY) = act {
            self.playing = !self.playing;
            self.elapsed = 0.;
            return;
        }
        self.pause();
        let last = self.last();
        let to = match act {
            Act::Drag(_, p) => {
                self.preview =
                    Some((along(self.controls.rect(STRIP), p.x) * last as f64).round() as usize);
                return;
            }
            Act::Undo(_) => {
                self.preview = None;
                return;
            }
            Act::Drop(_) => self.preview.take().unwrap_or(self.index),
            Act::Step(_, by) => (self.index as f64 + by) as usize,
            Act::End(_, end) => {
                if end {
                    last
                } else {
                    0
                }
            }
            Act::Set(_, v) => v.round() as usize,
            Act::Press(PREV) => {
                if self.index == 0 {
                    last
                } else {
                    self.index - 1
                }
            }
            Act::Press(_) => (self.index + 1) % self.readings.len(),
        }
        .min(last);
        self.preview = None;
        if to != self.index {
            self.index = to;
            self.change = Some(to);
        }
    }
    fn lines(&self) -> [String; 3] {
        let mut lines = self
            .selected()
            .map(|i| self.readings[i].lines())
            .unwrap_or_else(|| ["—".into(), String::new(), String::new()]);
        if let Some(words) = self.card.state().words() {
            lines[1] = words.into();
            lines[2].clear();
        }
        lines
    }
    fn arrange(&mut self, r: Rect, ctx: &UiContext<'_>) {
        let size = self.card.begin(r, ctx);
        let t = ctx.theme;
        let s = t.spacing;
        let a = r.inset(Insets::all(GlanceCard::margin(t)));
        let small = size == GlanceSize::Small;
        let large = size == GlanceSize::Large;
        let h = ctx.control_height();
        let active = self.last() > 0 && self.card.state().is_live();
        let play = active && R::PLAYBACK && !small && !t.motion.reduced;
        if !play {
            self.pause();
        }
        let footer = if small {
            t.control_heights.touch + s.s2
        } else if active {
            h
        } else {
            0.
        };
        let split = if size == GlanceSize::Medium {
            (a.width * 0.48).round()
        } else {
            0.
        };
        let x = a.x + split + if split > 0. { s.s3 } else { s.s1 };
        let w = a.right() - x - s.s1;
        let y = a.bottom() - footer;
        let lines = t.type_scale;
        let high = crate::font::line_height(lines.display)
            + 2. * crate::font::line_height(lines.copy)
            + s.s3;
        self.copy = if small {
            Rect::new(x, y, w, footer)
        } else if large {
            Rect::new(x, y - high, w, high)
        } else {
            Rect::new(x, a.y, w, y - a.y)
        };
        self.picture = if split > 0. {
            Rect::new(a.x, a.y, split, a.height)
        } else {
            Rect::new(a.x, a.y, a.width, self.copy.y - a.y - s.s1)
        };
        self.controls.start();
        if !active {
            return;
        }
        let step = h + s.touch_gap;
        let buttons = large && w >= step * if play { 4. } else { 3. };
        let left = if buttons { step } else { 0. };
        let right = left + if play { step } else { 0. };
        let strip = Rect::new(x + left, y, w - left - right, footer);
        let range = [
            self.selected().unwrap_or_default() as f64,
            0.,
            self.last() as f64,
            1.,
        ];
        let [value, caption, _] = self.lines();
        self.controls.add(
            STRIP,
            strip,
            &self.name,
            Deed::Turn(range, spoken([value.as_str(), &caption])),
            true,
        );
        let button = |x| Rect::new(x, y, h, h);
        if buttons {
            self.controls
                .add(PREV, button(x), &self.words[0], Deed::Press, true);
            self.controls.add(
                NEXT,
                button(x + w - right + s.touch_gap),
                &self.words[1],
                Deed::Press,
                true,
            );
        }
        if play {
            self.controls.add(
                PLAY,
                button(x + w - h),
                &self.words[2 + usize::from(self.playing)],
                Deed::Toggle(self.playing),
                true,
            );
        }
    }
    fn paint_copy(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        let (p, a, s) = (&t.palette, t.type_scale, t.spacing);
        let r = self.copy;
        let [value, caption, detail] = self.lines();
        let small = self.card.size() == GlanceSize::Small;
        let large = self.card.size() == GlanceSize::Large;
        let size = if small {
            a.copy_lg
        } else if large {
            a.display
        } else {
            a.heading
        };
        let line = crate::font::line_height(if large { a.copy } else { a.label });
        let head = crate::font::line_height(size);
        let extra = if small { 0. } else { line + s.s1 };
        let mut y = r.y + ((r.height - head - line - extra) * 0.5).max(0.);
        let align = if small { 0.5 } else { 0. };
        let mut row = |words: &str, height, font, weight, color, width| {
            text(
                c,
                Rect::new(r.x, y, width, height),
                words,
                (font, weight),
                color,
                align,
            );
            y += height;
        };
        if !small {
            row(
                &self.name,
                line + s.s1,
                a.label,
                FontWeight::Medium,
                p.muted,
                if large && !detail.is_empty() {
                    r.width * 0.56 - s.s2
                } else {
                    r.width
                },
            );
        }
        row(
            &value,
            head,
            size,
            FontWeight::SemiBold,
            self.card.state().ink(t),
            r.width,
        );
        row(
            &caption,
            line,
            if large { a.copy } else { a.label },
            FontWeight::Regular,
            p.muted,
            r.width,
        );
        if large && !detail.is_empty() {
            let width = (r.width * 0.44).floor();
            let box_area = Rect::new(r.right() - width, r.y, width, line + s.s2);
            text(
                c,
                box_area,
                &detail,
                (a.label, FontWeight::Medium),
                p.muted,
                1.,
            );
        }
    }
    fn paint_controls(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        let p = &t.palette;
        let r = self.controls.rect(STRIP);
        if r.is_empty() {
            return;
        }
        let look = self.controls.look(self.id, STRIP, ctx);
        let k = self.selected().unwrap_or(0) as f32 / self.last().max(1) as f32;
        let s = t.spacing;
        let small = self.card.size() == GlanceSize::Small;
        let round = CornerRadii::all(if small { t.radii.md } else { t.radii.control() });
        if look.hover || look.press {
            c.fill_rounded_rect(r, round, if look.press { p.press } else { p.hover });
        }
        if look.focus {
            c.draw_focus_ring(r, round, t.focus_width, t.focus_offset, p.focus);
        }
        // Match the stops to the exact travel of the thumb, including the
        // half-height end caps used by along(). Dense feeds get a continuous rail.
        let x = r.x + r.height * 0.5;
        let w = (r.width - r.height).max(0.);
        let y = if small {
            r.bottom() - s.s0_5
        } else {
            r.center().y
        };
        let at = |k: f32| Point::new(x + k * w, y);
        c.draw_line(at(0.), at(1.), s.s0_5, p.field_edge);
        if self.last() > 0 && w / self.last() as f32 >= s.s2 {
            for i in 0..=self.last() {
                c.fill_circle(at(i as f32 / self.last() as f32), s.s0_5, p.muted);
            }
        }
        let radius = if small {
            s.s1
        } else if look.press {
            s.s3
        } else {
            s.s2
        };
        c.fill_circle(at(k), radius, p.accent);
        if !small {
            c.fill_circle(at(k), s.s1, p.accent_text);
        }
        for (key, icon) in [
            (PREV, IconName::ChevronLeft),
            (NEXT, IconName::ChevronRight),
            (
                PLAY,
                if self.playing {
                    IconName::Pause
                } else {
                    IconName::Play
                },
            ),
        ] {
            if self.controls.has(key) {
                round_button(
                    c,
                    self.controls.rect(key),
                    self.controls.look(self.id, key, ctx),
                    true,
                    t,
                    |c, r, ink| draw_icon(c, r, icon, t.input_border_width(), ink),
                );
            }
        }
    }
}
impl<R: WatchReading> Widget for WatchCard<R> {
    fn id(&self) -> WidgetId {
        self.id
    }
    fn measure(&self, c: Constraints, _: &UiContext<'_>) -> Size {
        self.card.measure(c)
    }
    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        self.arrange(r, ctx);
        let [v, b, d] = self.lines();
        let name = spoken([self.name.as_str(), &v, &b, &d]);
        let p = &ctx.theme.palette;
        LayoutNode::new(self.id, &name, WidgetRole::Surface, r)
            .with_semantics(Semantics::new(AccessRole::Group).named(&name))
            .with_contrast(p.muted, p.surface, false)
            .with_children(self.controls.nodes())
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let show = c.current_clip().intersection(&self.card.bounds()).is_some();
        self.visible.set(show);
        if !show {
            return;
        }
        let t = ctx.theme;
        self.card.paint_card(c, t);
        c.push_clip(self.card.open_area(c.current_clip(), t));
        if c.current_clip().intersection(&self.picture).is_some() {
            self.card.paint_picture(c, self.picture, None, t, |c, r| {
                if let Some(i) = self.selected() {
                    self.readings[i].draw(c, r, t, &self.card);
                } else {
                    c.fill_rect(r, t.palette.surface_sunken);
                    text(
                        c,
                        r,
                        &self.name,
                        (t.type_scale.copy, FontWeight::Medium),
                        t.palette.muted,
                        0.5,
                    );
                }
            });
        }
        self.paint_controls(c, ctx);
        self.paint_copy(c, ctx);
        c.pop_clip();
    }
    fn wants_tick(&self) -> bool {
        self.visible.get() && (self.card.is_moving() || self.playing && self.card.state().is_live())
    }
    fn tick_interval_ms(&self) -> Option<f32> {
        (self.wants_tick() && !self.card.is_moving()).then_some(FRAME_MS - self.elapsed)
    }
    fn handle_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        let (mut response, act) = self.controls.event(self.id, e, ctx);
        if let Some(act) = act {
            self.act(act);
        }
        if ctx.theme.motion.reduced {
            self.pause();
        }
        if let Event::Tick { dt_ms } = e {
            if self.wants_tick() {
                response.needs_repaint |= self.card.advance(*dt_ms, &ctx.theme.motion);
                if self.playing && self.last() > 0 {
                    self.elapsed += dt_ms.max(0.);
                    if self.elapsed >= FRAME_MS {
                        let steps = (self.elapsed / FRAME_MS).floor() as usize;
                        self.elapsed %= FRAME_MS;
                        self.index = self.index.wrapping_add(steps) % self.readings.len();
                        response.needs_repaint = true;
                    }
                }
            }
        }
        response.request_tick |= self.wants_tick();
        response
    }
    card_access!();
}

// The illustrations share a 144 by 100 drafting grid, with space at the sides
// for a wider landscape. Keep circular instruments circular on narrow phones.
fn field<'a, 'b>(c: &'a mut Canvas<'b>, r: Rect) -> Field<'a, 'b> {
    let scale = (r.width / 144.).min(r.height / 100.);
    Field {
        c,
        scale,
        o: Point::new(r.center().x, r.center().y - scale * 50.),
    }
}
fn tone(ink: Tones<'_>, index: usize, l: f32) -> Color {
    ink.of(index, [l; 2], 0.15)
}
