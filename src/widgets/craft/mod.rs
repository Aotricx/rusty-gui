//! Tools for making things: a film, a mix, a tune, a photo, a drawing, a flow, a curve, a sticker
//! and a pot. Each is one widget with its own undo. None opens a file or makes a sound.
use super::{
    glance::{
        home_parts::{Act, Controls, Deed, Look, ink_on, paper, text},
        reading::line,
    },
    line_label,
};
use crate::{
    AccessAction, AccessRole, IconName, LayoutNode, OverlapPolicy, Semantics, WidgetRole,
    animation::{Easing, Pace},
    font,
    prelude::*,
    scene::ImageData,
    theme_presets::data_color,
};
use std::sync::Arc;

mod adjust_strip;
mod curve_editor;
mod grading_wheels;
mod mixer_desk;
mod node_flow;
mod photo_look;
mod photo_stage;
mod piano_roll;
mod pottery_wheel;
mod sketch_pad;
mod sticker_maker;
mod tone_histogram;
mod video_timeline;
pub use adjust_strip::*;
pub use curve_editor::*;
pub use grading_wheels::*;
pub use mixer_desk::*;
pub use node_flow::*;
pub use photo_look::*;
pub use photo_stage::*;
pub use piano_roll::*;
pub use pottery_wheel::*;
pub use sketch_pad::*;
pub use sticker_maker::*;
pub use tone_histogram::*;
pub use video_timeline::*;

/// How many steps back an editor keeps when nothing else is said.
const STEPS: usize = 200;

/// What was before each change, to go back and forth again.
#[derive(Clone, Debug)]
struct Steps<T> {
    past: std::collections::VecDeque<T>,
    next: Vec<T>,
    most: usize,
}
impl<T: Clone + PartialEq> Steps<T> {
    fn new() -> Self {
        Self {
            past: std::collections::VecDeque::new(),
            next: Vec::new(),
            most: STEPS,
        }
    }
    /// Remembers what was before a change. Nothing is kept when nothing changed.
    fn keep(&mut self, before: T, now: &T) -> bool {
        if before == *now {
            return false;
        }
        self.next.clear();
        self.past.push_back(before);
        while self.past.len() > self.most {
            self.past.pop_front();
        }
        true
    }
    fn undo(&mut self, now: &mut T) -> bool {
        let Some(before) = self.past.pop_back() else {
            return false;
        };
        self.next.push(std::mem::replace(now, before));
        true
    }
    fn redo(&mut self, now: &mut T) -> bool {
        let Some(after) = self.next.pop() else {
            return false;
        };
        self.past.push_back(std::mem::replace(now, after));
        true
    }
    fn clear(&mut self) {
        self.past.clear();
        self.next.clear();
    }
}
/// What an editor offers around its steps, for a type with `steps` and `restored`.
macro_rules! step_methods {
    ($field:ident) => {
        /// How many steps a person can go back, 200 when nothing is said.
        #[must_use]
        pub fn with_undo_steps(mut self, most: usize) -> Self {
            self.steps.most = most;
            self
        }
        /// Takes back the last change. Says no when there is none.
        pub fn undo(&mut self) -> bool {
            let done = self.steps.undo(&mut self.$field);
            if done {
                self.restored();
            }
            done
        }
        /// Does again what was taken back.
        pub fn redo(&mut self) -> bool {
            let done = self.steps.redo(&mut self.$field);
            if done {
                self.restored();
            }
            done
        }
        /// Whether there is something to take back.
        #[must_use]
        pub fn can_undo(&self) -> bool {
            !self.steps.past.is_empty()
        }
        /// Whether there is something to do again.
        #[must_use]
        pub fn can_redo(&self) -> bool {
            !self.steps.next.is_empty()
        }
    };
}
use step_methods;

/// What an editor answers to a screen reader, when its controls know the target.
macro_rules! craft_access {
    () => {
        fn handle_accessibility_action(
            &mut self,
            id: WidgetId,
            action: &AccessAction,
            ctx: &UiContext<'_>,
        ) -> EventResponse {
            let Some(act) = self.controls.access(id, action) else {
                return EventResponse::IGNORED;
            };
            if let Some(act) = act {
                self.act(act, ctx);
            }
            EventResponse {
                request_focus: true,
                request_tick: self.wants_tick(),
                ..EventResponse::HANDLED_REPAINT
            }
        }
    };
}
use craft_access;

/// The part of a long line that is shown, such as the time of a film: the value at the left edge
/// and how many pixels one unit takes.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Span {
    at: f64,
    px: f64,
}
impl Span {
    fn x(&self, r: Rect, v: f64) -> f32 {
        r.x + ((v - self.at) * self.px) as f32
    }
    fn value(&self, r: Rect, x: f32) -> f64 {
        self.at + f64::from(x - r.x) / self.px
    }
    fn end(&self, r: Rect) -> f64 {
        self.at + f64::from(r.width) / self.px
    }
    /// All of `whole` in the width of `r`.
    fn all(r: Rect, whole: f64) -> Self {
        Self {
            at: 0.,
            px: f64::from(r.width.max(1.)) / whole.max(1e-6),
        }
    }
    /// Never smaller than the whole and never beside it.
    fn held(mut self, r: Rect, whole: f64, most: f64) -> Self {
        let least = f64::from(r.width.max(1.)) / whole.max(1e-6);
        self.px = self.px.clamp(least, most.max(least));
        let last = (whole - f64::from(r.width) / self.px).max(0.);
        self.at = self.at.clamp(0., last);
        self
    }
}
/// A [`Span`] that glides to where a button sends it.
#[derive(Clone, Debug)]
struct Glide {
    now: Span,
    way: Option<(Span, Span, Animated<f32>)>,
    /// How many pixels one unit takes at most.
    most: f64,
    /// It has not been chosen yet, so the first layout shows everything.
    fresh: bool,
}
impl Glide {
    fn new(most: f64) -> Self {
        Self {
            now: Span { at: 0., px: 1. },
            way: None,
            most,
            fresh: true,
        }
    }
    fn settle(&mut self, r: Rect, whole: f64) {
        if std::mem::take(&mut self.fresh) {
            self.now = Span::all(r, whole);
        }
        self.now = self.now.held(r, whole, self.most);
    }
    fn goal(&self) -> Span {
        self.way.as_ref().map_or(self.now, |w| w.1)
    }
    fn go(&mut self, to: Span, r: Rect, whole: f64, t: &Theme) {
        let to = to.held(r, whole, self.most);
        self.fresh = false;
        if t.motion.reduced {
            (self.now, self.way) = (to, None);
        } else if to != self.now {
            let k = Animated::new(0., Pace::Normal, Easing::EaseOutCubic);
            self.way = Some((self.now, to, k));
        }
    }
    /// Closer around `x`, at once when a hand does it.
    fn zoom(&mut self, by: f64, x: f32, (r, whole): (Rect, f64), glide: Option<&Theme>) {
        let from = if glide.is_some() {
            self.goal()
        } else {
            self.now
        };
        let v = from.value(r, x);
        let least = f64::from(r.width.max(1.)) / whole.max(1e-6);
        let px = (from.px * by).clamp(least, self.most.max(least));
        let to = Span {
            at: v - f64::from(x - r.x) / px,
            px,
        };
        match glide {
            Some(t) => self.go(to, r, whole, t),
            None => {
                self.way = None;
                self.fresh = false;
                self.now = to.held(r, whole, self.most);
            }
        }
    }
    fn pan(&mut self, dx: f32, r: Rect, whole: f64) -> bool {
        let before = self.now;
        self.way = None;
        self.now.at += f64::from(dx) / self.now.px;
        self.now = self.now.held(r, whole, self.most);
        before != self.now
    }
    /// Brings `v` into view with some room around it.
    fn show(&mut self, v: f64, r: Rect, whole: f64, t: &Theme) {
        let goal = self.goal();
        let x = goal.x(r, v);
        let room = (r.width * 0.1).min(t.spacing.s8 * 2.);
        if x < r.x + room || x > r.right() - room {
            let at = v - f64::from(r.width) * 0.5 / goal.px;
            self.go(Span { at, ..goal }, r, whole, t);
        }
    }
    fn tick(&mut self, e: &Event, t: &Theme) -> bool {
        let (Event::Tick { dt_ms }, Some((from, to, mut k))) = (e, self.way.take()) else {
            return false;
        };
        k.set_target(1., &t.motion);
        k.advance(*dt_ms, &t.motion);
        let part = f64::from(k.value());
        // The same part of a doubling each time looks even.
        let px = from.px * (to.px / from.px).powf(part);
        let still = (to.px - from.px).abs() < 1e-9;
        let part = if still {
            part
        } else {
            // The point that stays in place while the scale changes.
            ((1. / px - 1. / from.px) / (1. / to.px - 1. / from.px)).clamp(0., 1.)
        };
        self.now = Span {
            at: from.at + (to.at - from.at) * part,
            px,
        };
        if k.value() < 1. {
            self.way = Some((from, to, k));
        } else {
            self.now = to;
        }
        true
    }
    fn active(&self) -> bool {
        self.way.is_some()
    }
}

/// A step between two marks, so that they stand at least `room` apart.
fn mark_step(room: f64, steps: &[f64]) -> f64 {
    let last = steps.last().copied().unwrap_or(1.);
    steps
        .iter()
        .copied()
        .find(|s| *s >= room)
        .unwrap_or_else(|| (room / last).ceil() * last)
}
/// A time as `0:05`, with hours when there are some and tenths when asked for.
fn clock(seconds: f64, fine: bool) -> String {
    let tenths = (seconds.max(0.) * 10. + 0.001).floor() as u64;
    let (all, tenth) = (tenths / 10, tenths % 10);
    let (h, m, s) = (all / 3600, all / 60 % 60, all % 60);
    let mut out = if h > 0 {
        format!("{h}:{m:02}:{s:02}")
    } else {
        format!("{m}:{s:02}")
    };
    if fine {
        out.push('.');
        out.push_str(&tenth.to_string());
    }
    out
}

/// A picture on a tool: an icon of the set or lines on a field of 24 by 24.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Glyph {
    Icon(IconName),
    Lines(&'static str),
    Shape(&'static str),
}
const SCISSORS: Glyph = Glyph::Lines(
    "M8.6 8.4L20 18M8.6 15.6L20 6M6 9.2A2.7 2.7 0 1 0 6 3.8A2.7 2.7 0 0 0 6 9.2ZM6 20.2A2.7 2.7 0 1 0 6 14.8A2.7 2.7 0 0 0 6 20.2Z",
);
const ZOOM_IN: Glyph = Glyph::Lines(
    "M10.5 17A6.5 6.5 0 1 0 10.5 4A6.5 6.5 0 0 0 10.5 17ZM15.3 15.3L20 20M10.5 8V13M8 10.5H13",
);
const ZOOM_OUT: Glyph =
    Glyph::Lines("M10.5 17A6.5 6.5 0 1 0 10.5 4A6.5 6.5 0 0 0 10.5 17ZM15.3 15.3L20 20M8 10.5H13");
const FIT: Glyph = Glyph::Lines("M4 5V19M20 5V19M7.5 12H16.5M10 9L7 12L10 15M14 9L17 12L14 15");

/// Lines from path data on a field of 24 by 24 in the middle of `r`.
fn glyph(c: &mut Canvas<'_>, r: Rect, sign: Glyph, width: f32, ink: Color) {
    let (data, filled) = match sign {
        Glyph::Icon(icon) => return super::draw_icon(c, r, icon, width, ink),
        Glyph::Lines(data) => (data, false),
        Glyph::Shape(data) => (data, true),
    };
    let scale = r.width.min(r.height) / 24.;
    let o = r.center();
    for line in crate::svg::parse_path_data(data).flatten(0.2 / scale.max(0.1)) {
        let mut points: Vec<_> = line
            .points
            .iter()
            .map(|p| Point::new(o.x + (p.x - 12.) * scale, o.y + (p.y - 12.) * scale))
            .collect();
        if filled {
            c.fill_polygon(&points, ink);
            continue;
        }
        if line.closed {
            points.extend(points.first().copied());
        }
        trace(c, &points, width, ink);
    }
}
/// A line through all points, with round joins and ends.
fn trace(c: &mut Canvas<'_>, points: &[Point], width: f32, ink: Color) {
    line(c, points, width, ink);
}

/// One button of a row of tools.
#[derive(Clone, Debug)]
struct Tool {
    key: usize,
    sign: Glyph,
    name: String,
    /// Pressed in, for a tool that stays on.
    on: Option<bool>,
    enabled: bool,
    /// Room before it.
    apart: bool,
}
impl Tool {
    fn new(key: usize, sign: Glyph, name: &str, enabled: bool) -> Self {
        Self {
            key,
            sign,
            name: name.into(),
            on: None,
            enabled,
            apart: false,
        }
    }
    fn on(mut self, on: bool) -> Self {
        self.on = Some(on);
        self
    }
    fn apart(mut self) -> Self {
        self.apart = true;
        self
    }
}
/// A row of tools that takes another row when the width asks for it.
#[derive(Clone, Debug, Default)]
struct Tools {
    all: Vec<Tool>,
}
impl Tools {
    fn gap(ctx: &UiContext<'_>) -> f32 {
        if ctx.compact {
            ctx.theme.spacing.touch_gap
        } else {
            ctx.theme.spacing.s1
        }
    }
    fn places(tools: &[Tool], wide: f32, ctx: &UiContext<'_>) -> (Vec<Rect>, f32) {
        let (side, gap) = (ctx.control_height(), Self::gap(ctx));
        let apart = ctx.theme.spacing.s3;
        let long = |row: &[Tool]| -> f32 {
            let before = |t: &Tool| if t.apart { apart } else { gap };
            row.iter().skip(1).map(before).sum::<f32>() + side * row.len() as f32
        };
        let whole = long(tools);
        // Two rows part between groups, as evenly as they can.
        let part = (1..tools.len())
            .filter(|i| whole > wide && tools[*i].apart)
            .map(|i| (i, long(&tools[..i]).max(long(&tools[i..]))))
            .filter(|(_, most)| *most <= wide)
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(i, _)| i);
        let (mut x, mut y, mut out) = (0., 0., Vec::with_capacity(tools.len()));
        for (i, tool) in tools.iter().enumerate() {
            // The room between two groups is the first to go.
            let loose = whole <= wide || part.is_some();
            let before = if tool.apart && loose { apart } else { gap };
            x += if i == 0 || x == 0. { 0. } else { before };
            if part == Some(i) || x + side > wide + 0.5 && x > 0. {
                (x, y) = (0., y + side + gap);
            }
            out.push(Rect::new(x, y, side, side));
            x += side;
        }
        (out, if tools.is_empty() { 0. } else { y + side })
    }
    fn height(tools: &[Tool], wide: f32, ctx: &UiContext<'_>) -> f32 {
        Self::places(tools, wide, ctx).1
    }
    fn lay(&mut self, tools: Vec<Tool>, r: Rect, controls: &mut Controls, ctx: &UiContext<'_>) {
        let (places, _) = Self::places(&tools, r.width, ctx);
        for (tool, at) in tools.iter().zip(places) {
            let at = Rect::new(r.x + at.x, r.y + at.y, at.width, at.height);
            let deed = tool.on.map_or(Deed::Press, Deed::Toggle);
            controls.add(tool.key, at, tool.name.as_str(), deed, tool.enabled);
        }
        self.all = tools;
    }
    fn paint(&self, c: &mut Canvas<'_>, id: WidgetId, controls: &Controls, ctx: &UiContext<'_>) {
        for tool in &self.all {
            let r = controls.rect(tool.key);
            if !r.is_empty() {
                let look = controls.look(id, tool.key, ctx);
                tool_face(c, r, tool, look, ctx.theme);
            }
        }
    }
}
fn tool_face(c: &mut Canvas<'_>, r: Rect, tool: &Tool, look: Look, t: &Theme) {
    let p = &t.palette;
    let round = CornerRadii::all(t.radii.control().min(r.height * 0.5));
    let on = tool.on == Some(true);
    if on {
        c.fill_rounded_rect(r, round, p.selected);
        c.stroke_rounded_rect(r, round, t.border_width(), p.border_strong);
    } else if look.hover || look.press {
        c.fill_rounded_rect(r, round, plate(look, p.surface, t));
    }
    ring(c, r, round, look, t);
    let ink = if tool.enabled {
        p.text
    } else {
        p.muted.mix(p.surface, 0.45)
    };
    let side = t.spacing.s4 + t.spacing.s0_5;
    let width = t.border_width().max(1.) * 1.6;
    glyph(c, middle(r, side), tool.sign, width, ink);
}
/// The fill of something that can be pressed.
fn plate(look: Look, rest: Color, t: &Theme) -> Color {
    match look {
        Look { press: true, .. } => t.palette.press,
        Look { hover: true, .. } => t.palette.hover,
        _ => rest,
    }
}
/// The ring of the keyboard.
fn ring(c: &mut Canvas<'_>, r: Rect, round: CornerRadii, look: Look, t: &Theme) {
    if look.focus {
        c.draw_focus_ring(r, round, t.focus_width, t.focus_offset, t.palette.focus);
    }
}
/// `side` in the middle of `r`.
fn middle(r: Rect, side: f32) -> Rect {
    around(r.center(), side)
}
fn around(o: Point, side: f32) -> Rect {
    Rect::new(o.x - side * 0.5, o.y - side * 0.5, side, side)
}
/// `r` grown around its middle until a finger can hit it.
fn reach(r: Rect, least: f32) -> Rect {
    let (w, h) = (r.width.max(least), r.height.max(least));
    let o = r.center();
    Rect::new(o.x - w * 0.5, o.y - h * 0.5, w, h)
}
/// `r` moved until it lies in `room`, and cut where it is larger.
fn kept(r: Rect, room: Rect) -> Rect {
    let (w, h) = (r.width.min(room.width), r.height.min(room.height));
    let x = r.x.clamp(room.x, (room.right() - w).max(room.x));
    let y = r.y.clamp(room.y, (room.bottom() - h).max(room.y));
    Rect::new(x, y, w, h)
}
/// The least size of what is pressed.
fn target(ctx: &UiContext<'_>) -> f32 {
    if ctx.compact {
        ctx.theme.control_heights.touch
    } else {
        ctx.theme.control_heights.xs
    }
}
/// A sunken field that an editor works on.
fn well(c: &mut Canvas<'_>, r: Rect, t: &Theme) {
    let round = CornerRadii::all(t.radii.md);
    c.fill_rounded_rect(r, round, t.palette.surface_sunken);
    c.stroke_rounded_rect(r, round, t.border_width(), t.palette.border_subtle);
}
/// The frame of an editor whose controls lie on top of each other on purpose.
fn frame(id: WidgetId, name: &str, r: Rect, nodes: Vec<LayoutNode>) -> LayoutNode {
    LayoutNode::new(id, name, WidgetRole::Container, r)
        .with_overlap_policy(OverlapPolicy::AllowIntentional)
        .with_semantics(Semantics::new(AccessRole::Group).named(name))
        .with_children(nodes)
}
/// Which step a shortcut asks for: back is `Some(true)`, forth is `Some(false)`.
fn undo_key(e: &Event) -> Option<bool> {
    let Event::KeyDown { key, modifiers, .. } = e else {
        return None;
    };
    if !modifiers.primary() || modifiers.alt {
        return None;
    }
    match key {
        Key::Character('z' | 'Z') => Some(!modifiers.shift),
        Key::Character('y' | 'Y') if !modifiers.shift => Some(false),
        _ => None,
    }
}
/// How an arrow goes: right, down.
fn arrow(key: Key) -> Option<(f64, f64)> {
    Some(match key {
        Key::ArrowLeft => (-1., 0.),
        Key::ArrowRight => (1., 0.),
        Key::ArrowUp => (0., -1.),
        Key::ArrowDown => (0., 1.),
        _ => return None,
    })
}
/// A slider on one line, as it lies beside other tools: the way, the part before the knob, the knob.
fn slim(c: &mut Canvas<'_>, r: Rect, part: f32, (look, color): (Look, Color), t: &Theme) {
    let (p, s) = (&t.palette, t.spacing);
    let side = s.s4;
    let (a, b) = (r.x + side * 0.5, r.right() - side * 0.5);
    let y = r.center().y;
    let way = Rect::new(a, y - s.s0_5, b - a, s.s1);
    let x = a + (b - a) * part.clamp(0., 1.);
    let round = CornerRadii::all(s.s0_5);
    c.fill_rounded_rect(way, round, p.surface_sunken);
    c.stroke_rounded_rect(way, round, t.border_width(), p.field_edge);
    c.fill_rounded_rect(Rect::new(a, way.y, x - a, way.height), round, color);
    knob(c, Point::new(x, y), side, (look, color), t);
}
/// The round end that is held.
fn knob(c: &mut Canvas<'_>, o: Point, side: f32, (look, color): (Look, Color), t: &Theme) {
    let r = around(o, side);
    let round = CornerRadii::all(side * 0.5);
    c.draw_elevation_shadow(r, round, 1, t.mode);
    c.fill_rounded_rect(r, round, t.palette.surface_raised);
    c.stroke_rounded_rect(r, round, t.focus_width, color);
    ring(c, r, round, look, t);
}
/// The part of a slim slider under `x`.
fn slim_part(r: Rect, x: f32, t: &Theme) -> f32 {
    let side = t.spacing.s4;
    ((x - r.x - side * 0.5) / (r.width - side).max(1.)).clamp(0., 1.)
}
/// Pixels `wide` by `high` from their colors, straight alpha.
fn paint_pixels(wide: u32, high: u32, mut f: impl FnMut(u32, u32) -> [u8; 4]) -> Arc<ImageData> {
    let mut rgba = Vec::with_capacity(wide as usize * high as usize * 4);
    for y in 0..high {
        for x in 0..wide {
            rgba.extend_from_slice(&f(x, y));
        }
    }
    Arc::new(
        ImageData::new(wide, high, rgba)
            .unwrap_or_else(|| ImageData::from_solid(1, 1, Color::rgba(0, 0, 0, 0))),
    )
}

/// Things in a row that is longer than the room for them: how far it is moved.
#[derive(Clone, Copy, Debug, Default)]
struct Slide {
    at: f32,
    room: f32,
    whole: f32,
    /// Where it was when a hand took the bar, and where that was.
    held: Option<(f32, f32)>,
}
impl Slide {
    fn settle(&mut self, room: f32, whole: f32) {
        (self.room, self.whole) = (room, whole);
        self.at = self.at.clamp(0., self.far());
    }
    fn far(&self) -> f32 {
        (self.whole - self.room).max(0.)
    }
    fn go(&mut self, to: f32) -> bool {
        let to = to.clamp(0., self.far());
        std::mem::replace(&mut self.at, to) != to
    }
    /// Brings what lies from `a` to `b` into view.
    fn show(&mut self, a: f32, b: f32) {
        if a < self.at {
            self.go(a);
        } else if b > self.at + self.room {
            self.go(b - self.room);
        }
    }
    fn deed(&self, step: f32) -> Deed {
        let part = if self.far() > 0. {
            self.at / self.far()
        } else {
            0.
        };
        let now = [self.at, 0., self.far(), step].map(f64::from);
        Deed::Turn(now, format!("{:.0} %", part * 100.))
    }
    /// What a control that moves it was told.
    fn act(&mut self, act: &Act, bar: Rect, step: f32) {
        match *act {
            Act::Drag(_, p) => {
                let (at, x) = *self.held.get_or_insert((self.at, p.x));
                self.go(at + (p.x - x) / bar.width.max(1.) * self.whole);
            }
            Act::Drop(_) => self.held = None,
            Act::Undo(_) => {
                if let Some((at, _)) = self.held.take() {
                    self.go(at);
                }
            }
            Act::Step(_, by) => {
                self.go(self.at + by as f32 * step);
            }
            Act::End(_, last) => {
                self.go(if last { self.far() } else { 0. });
            }
            Act::Set(_, v) => {
                self.go(v as f32);
            }
            Act::Press(_) => {}
        }
    }
    fn paint(&self, c: &mut Canvas<'_>, r: Rect, look: Look, t: &Theme) {
        let (p, s) = (&t.palette, t.spacing);
        let way = Rect::new(r.x, r.center().y - s.s0_5, r.width, s.s1);
        let round = CornerRadii::all(s.s0_5);
        c.fill_rounded_rect(way, round, p.surface_sunken);
        let k = r.width / self.whole.max(1.);
        let at = Rect::new(r.x + self.at * k, way.y, self.room * k, way.height);
        let ink = if look.hover || look.press {
            p.muted
        } else {
            p.border_strong
        };
        c.fill_rounded_rect(at, round, ink);
        ring(c, at, round, look, t);
    }
    /// A wheel or a finger that goes sideways.
    fn scroll(&mut self, e: &Event) -> bool {
        let Event::Scroll {
            delta_x,
            delta_y,
            modifiers,
            ..
        } = *e
        else {
            return false;
        };
        let dx = if modifiers.shift && delta_x == 0. {
            delta_y
        } else {
            delta_x
        };
        let sideways = modifiers.shift || delta_x.abs() > delta_y.abs();
        sideways && !modifiers.primary() && self.go(self.at + dx)
    }
}
/// A round dial that shows a value from its middle or its start: the ring, the part that is
/// turned up and a mark. `part` goes from 0 to 1.
fn dial(
    c: &mut Canvas<'_>,
    r: Rect,
    part: f32,
    from: f32,
    (look, color): (Look, Color),
    t: &Theme,
) {
    use std::f32::consts::PI;
    let p = &t.palette;
    let o = r.center();
    let far = r.width.min(r.height) * 0.5;
    let wide = (far * 0.16).max(2.);
    let turn = |k: f32| PI * (0.75 + 1.5 * k.clamp(0., 1.));
    let arc = |a: f32, b: f32| -> Vec<Point> {
        let n = ((b - a).abs() * 12.).ceil().max(1.) as usize;
        (0..=n)
            .map(|i| {
                let a = a + (b - a) * i as f32 / n as f32;
                let d = far - wide * 0.5;
                Point::new(o.x + a.cos() * d, o.y + a.sin() * d)
            })
            .collect()
    };
    trace(
        c,
        &arc(turn(0.), turn(1.)),
        wide,
        p.surface_sunken.mix(p.border_strong, 0.55),
    );
    if (part - from).abs() > 0.004 {
        trace(c, &arc(turn(from), turn(part)), wide, color);
    }
    let inner = around(o, (far - wide * 1.7) * 2.);
    let round = CornerRadii::all(inner.width * 0.5);
    c.draw_elevation_shadow(inner, round, 1, t.mode);
    c.fill_rounded_rect(inner, round, plate(look, p.surface_raised, t));
    c.stroke_rounded_rect(inner, round, t.border_width(), p.border);
    let a = turn(part);
    let (near, end) = (inner.width * 0.16, inner.width * 0.4);
    let at = |d: f32| Point::new(o.x + a.cos() * d, o.y + a.sin() * d);
    c.draw_line(at(near), at(end), wide * 0.8, p.text);
    ring(c, r, CornerRadii::all(far), look, t);
}

/// Lines under a mark in the middle, pulled along to change a value. `apart` is how far one step
/// is from the next, and every tenth step is a long line.
fn rule(c: &mut Canvas<'_>, r: Rect, [now, least, most, step]: [f32; 4], look: Look, t: &Theme) {
    let (p, s) = (&t.palette, t.spacing);
    let (o, apart) = (r.center(), s.s2);
    let far = r.width * 0.5;
    c.push_clip(r);
    let first = ((now - far / apart * step).max(least) / step).ceil() as i32;
    let last = ((now + far / apart * step).min(most) / step).floor() as i32;
    for n in first..=last {
        let x = o.x + (n as f32 * step - now) / step * apart;
        let long = n % 10 == 0;
        let high = if long { s.s4 } else { s.s2 };
        // The ends fade, so that the lines seem to go on around a wheel.
        let faint = 1. - ((x - o.x).abs() / far).powi(2);
        let ink = if long { p.text } else { p.muted };
        let ink = ink.with_alpha(faint.clamp(0.08, 1.));
        c.fill_rect(Rect::new(x - 0.5, o.y - high * 0.5, 1., high), ink);
    }
    c.pop_clip();
    let mark = Rect::new(o.x - s.s0_5 * 0.75, o.y - s.s3, s.s0_5 * 1.5, s.s6);
    c.fill_rounded_rect(mark, CornerRadii::all(s.s0_5), p.accent);
    ring(c, r, CornerRadii::all(t.radii.sm), look, t);
}
