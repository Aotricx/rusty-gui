use super::*;
use std::collections::VecDeque;

/// The loudest a fader goes, in dB.
const MOST: f32 = 6.;
/// Below this nothing is heard.
const QUIET: f32 = -60.;
/// How far up a level stands: most of the way belongs to what is used most.
const LAW: [(f32, f32); 6] = [
    (QUIET, 0.),
    (-40., 0.12),
    (-20., 0.32),
    (-10., 0.52),
    (0., 0.8),
    (MOST, 1.),
];
fn part_of(db: f32) -> f32 {
    let mut last = LAW[0];
    for mark in LAW {
        if db <= mark.0 {
            let k = (db - last.0) / (mark.0 - last.0).max(1e-3);
            return (last.1 + (mark.1 - last.1) * k).clamp(0., 1.);
        }
        last = mark;
    }
    1.
}
fn level_of(part: f32) -> f32 {
    let mut last = LAW[0];
    if part <= 0. {
        return f32::NEG_INFINITY;
    }
    for mark in LAW {
        if part <= mark.1 {
            let k = (part - last.1) / (mark.1 - last.1).max(1e-3);
            return last.0 + (mark.0 - last.0) * k;
        }
        last = mark;
    }
    MOST
}
fn sane(db: f32) -> f32 {
    if db.is_nan() || db <= QUIET {
        f32::NEG_INFINITY
    } else {
        db.min(MOST)
    }
}
fn said(db: f32) -> String {
    if db <= QUIET {
        "−∞".into()
    } else {
        let db = (db * 10.).round() / 10.;
        let sign = if db < 0. {
            "−"
        } else if db > 0. {
            "+"
        } else {
            ""
        };
        format!("{sign}{:.1}", db.abs())
    }
}

/// One strip of a [`MixerDesk`].
#[derive(Clone, Debug, PartialEq)]
pub struct MixerChannel {
    name: String,
    level: f32,
    pan: f32,
    mute: bool,
    solo: bool,
    color: Option<usize>,
}
impl MixerChannel {
    /// A channel at 0 dB in the middle.
    #[must_use]
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            level: 0.,
            pan: 0.,
            mute: false,
            solo: false,
            color: None,
        }
    }
    /// How loud it is in dB, from silence below −60 to +6.
    #[must_use]
    pub fn with_level(mut self, db: f32) -> Self {
        self.level = sane(db);
        self
    }
    /// Where it stands, from −1 for left to 1 for right.
    #[must_use]
    pub fn with_pan(mut self, pan: f32) -> Self {
        self.pan = if pan.is_finite() {
            pan.clamp(-1., 1.)
        } else {
            0.
        };
        self
    }
    /// Silent for now.
    #[must_use]
    pub fn with_mute(mut self, mute: bool) -> Self {
        self.mute = mute;
        self
    }
    /// Heard alone, with the others that are.
    #[must_use]
    pub fn with_solo(mut self, solo: bool) -> Self {
        self.solo = solo;
        self
    }
    /// A data color of the theme. Without one each channel takes the next.
    #[must_use]
    pub fn with_color(mut self, color: usize) -> Self {
        self.color = Some(color);
        self
    }
    /// The name.
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }
    /// How loud it is in dB. Silence is minus infinity.
    #[must_use]
    pub fn level(&self) -> f32 {
        self.level
    }
    /// Where it stands, from −1 to 1.
    #[must_use]
    pub fn pan(&self) -> f32 {
        self.pan
    }
    /// Whether it is silent for now.
    #[must_use]
    pub fn is_mute(&self) -> bool {
        self.mute
    }
    /// Whether it is heard alone.
    #[must_use]
    pub fn is_solo(&self) -> bool {
        self.solo
    }
}

/// The words of a [`MixerDesk`], for other languages. `{}` is the name of the channel.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MixerWords {
    /// The name of the whole.
    pub name: String,
    /// The strip that all others run into.
    pub main: String,
    /// The fader.
    pub level: String,
    /// The dial for left and right.
    pub pan: String,
    /// What it is called when it stands in the middle, and the letters for left and right.
    pub sides: [String; 3],
    /// The button that makes it silent, and its letter.
    pub mute: [String; 2],
    /// The button that makes it heard alone, and its letter.
    pub solo: [String; 2],
    /// The lamp that says it was too loud.
    pub clipped: String,
    /// The bar that moves the strips.
    pub more: String,
}
impl Default for MixerWords {
    fn default() -> Self {
        Self {
            name: "Mixer".into(),
            main: "Main".into(),
            level: "Level of {}".into(),
            pan: "Left and right of {}".into(),
            sides: ["Center".into(), "L".into(), "R".into()],
            mute: ["Mute {}".into(), "M".into()],
            solo: ["Solo {}".into(), "S".into()],
            clipped: "{} was too loud".into(),
            more: "Channels in view".into(),
        }
    }
}

/// How loud one side is now, with the peak that stays for a moment.
#[derive(Clone, Copy, Debug, Default)]
struct Needle {
    now: f32,
    peak: f32,
    /// How long the peak still stays, in milliseconds.
    stay: f32,
}
impl Needle {
    /// The lower end is 0 and the upper is 1, as on the fader.
    fn hit(&mut self, part: f32) {
        self.now = self.now.max(part);
        if part >= self.peak {
            (self.peak, self.stay) = (part, 1200.);
        }
    }
    fn fall(&mut self, dt: f32) {
        self.now = (self.now - dt * 0.0011).max(0.);
        self.stay -= dt;
        if self.stay <= 0. {
            self.peak = (self.peak - dt * 0.0007).max(self.now);
        }
    }
    fn still(&self) -> bool {
        self.peak <= 0.
    }
}
#[derive(Clone, Copy, Debug, Default)]
struct Meter {
    sides: [Needle; 2],
    clipped: bool,
}

const LEVEL: usize = 0;
const PAN: usize = 1;
const MUTE: usize = 2;
const SOLO: usize = 3;
const LAMP: usize = 4;
const PER: usize = 8;
const MORE: usize = 1;

/// A mixing desk: a strip for each track with a fader, a meter, left and right, mute and solo,
/// and the main strip that stays beside them.
///
/// It plays nothing. [`gains`](Self::gains) says what your player multiplies each track with, and
/// [`set_levels`](Self::set_levels) moves the meters with what it measured. A double press puts a
/// fader or a dial back.
///
/// ```
/// use rusty_gui::prelude::*;
/// let mut desk = MixerDesk::new([
///     MixerChannel::new("Voice"),
///     MixerChannel::new("Piano").with_level(-6.).with_pan(-0.5),
/// ]);
/// assert!(desk.gains(1)[0] > desk.gains(1)[1]);
/// desk.set_solo(0, true);
/// assert_eq!(desk.gains(1), [0., 0.]);
/// ```
pub struct MixerDesk {
    id: WidgetId,
    /// The channels, and the main strip as the last.
    all: Vec<MixerChannel>,
    steps: Steps<Vec<MixerChannel>>,
    words: MixerWords,
    meters: Vec<Meter>,
    controls: Controls,
    slide: Slide,
    /// What was before a hand took something: the desk, where the hand was and where the value.
    pull: Option<(Vec<MixerChannel>, Point, f32)>,
    changes: VecDeque<usize>,
    strips: Vec<Rect>,
    field: Rect,
    bar: Rect,
}
impl MixerDesk {
    /// A desk with these channels.
    #[must_use]
    pub fn new(channels: impl IntoIterator<Item = MixerChannel>) -> Self {
        let mut all: Vec<_> = channels.into_iter().collect();
        all.push(MixerChannel::new(""));
        Self {
            id: WidgetId::next(),
            meters: vec![Meter::default(); all.len()],
            all,
            steps: Steps::new(),
            words: MixerWords::default(),
            controls: Controls::default(),
            slide: Slide::default(),
            pull: None,
            changes: VecDeque::new(),
            strips: Vec::new(),
            field: Rect::ZERO,
            bar: Rect::ZERO,
        }
    }
    /// The level of the main strip in dB.
    #[must_use]
    pub fn with_main(mut self, db: f32) -> Self {
        if let Some(main) = self.all.last_mut() {
            main.level = sane(db);
        }
        self
    }
    /// Words in another language.
    #[must_use]
    pub fn with_words(mut self, words: MixerWords) -> Self {
        self.words = words;
        self
    }
    /// The channels as they stand.
    #[must_use]
    pub fn channels(&self) -> &[MixerChannel] {
        &self.all[..self.all.len() - 1]
    }
    /// The level of the main strip in dB.
    #[must_use]
    pub fn main(&self) -> f32 {
        self.all.last().map_or(0., |m| m.level)
    }
    /// Other channels. The main strip stays.
    pub fn set_channels(&mut self, channels: impl IntoIterator<Item = MixerChannel>) {
        let main = self.all.pop();
        self.all = channels.into_iter().collect();
        self.all.extend(main);
        self.meters = vec![Meter::default(); self.all.len()];
        self.steps.clear();
        self.pull = None;
    }
    /// Sets the fader of a channel, as an automatic mix does.
    pub fn set_level(&mut self, channel: usize, db: f32) {
        if let Some(c) = self.all.get_mut(channel) {
            c.level = sane(db);
        }
    }
    /// Makes a channel silent or not.
    pub fn set_mute(&mut self, channel: usize, mute: bool) {
        if let Some(c) = self.all.get_mut(channel) {
            c.mute = mute;
        }
    }
    /// Lets a channel be heard alone or not.
    pub fn set_solo(&mut self, channel: usize, solo: bool) {
        if channel + 1 < self.all.len() {
            self.all[channel].solo = solo;
        }
    }
    /// What the left and the right side of a channel are multiplied with: fader, main fader, mute,
    /// solo and side in one.
    #[must_use]
    pub fn gains(&self, channel: usize) -> [f32; 2] {
        let (Some(c), Some(main)) = (self.channels().get(channel), self.all.last()) else {
            return [0.; 2];
        };
        let alone = self.channels().iter().any(|c| c.solo);
        if c.mute || main.mute || alone && !c.solo {
            return [0.; 2];
        }
        let loud = |db: f32| {
            if db <= QUIET {
                0.
            } else {
                10_f32.powf(db / 20.)
            }
        };
        let k = loud(c.level) * loud(main.level);
        [k * (1. - c.pan).min(1.), k * (1. + c.pan).min(1.)]
    }
    /// Moves the meters: the loudest value of the left and the right side since the last time, for
    /// each channel and then for the main strip. 1 is as loud as a file can be.
    pub fn set_levels(&mut self, levels: &[[f32; 2]]) {
        for (meter, sides) in self.meters.iter_mut().zip(levels) {
            for (needle, loud) in meter.sides.iter_mut().zip(sides) {
                let loud = if loud.is_finite() { loud.abs() } else { 0. };
                needle.hit(part_of(20. * loud.max(1e-6).log10()));
                meter.clipped |= loud > 1.;
            }
        }
    }
    /// The next channel a person changed. The number after the last channel is the main strip.
    pub fn take_change(&mut self) -> Option<usize> {
        self.changes.pop_front()
    }
    step_methods!(all);

    fn restored(&mut self) {
        self.pull = None;
        self.changes.extend(0..self.all.len());
    }
    fn name(&self, i: usize) -> &str {
        if i + 1 == self.all.len() {
            &self.words.main
        } else {
            &self.all[i].name
        }
    }
    fn told(&mut self, i: usize) {
        if self.changes.back() != Some(&i) {
            self.changes.push_back(i);
        }
    }
    fn put(&mut self, i: usize, what: usize, value: f32) {
        let c = &mut self.all[i];
        match what {
            LEVEL => c.level = sane((value * 10.).round() / 10.),
            _ => c.pan = (value.clamp(-1., 1.) * 100.).round() / 100.,
        }
        self.told(i);
    }
    fn act(&mut self, act: Act, _: &UiContext<'_>) {
        let (Act::Press(key)
        | Act::Drag(key, _)
        | Act::Drop(key)
        | Act::Undo(key)
        | Act::Step(key, _)
        | Act::End(key, _)
        | Act::Set(key, _)) = act;
        let Some(key) = key.checked_sub(PER) else {
            let step = self.strips.first().map_or(1., |r| r.width);
            return self.slide.act(&act, self.bar, step);
        };
        let (i, what) = (key / PER, key % PER);
        if i >= self.all.len() {
            return;
        }
        let way = self.fader(self.strips[i]).height;
        let before = self.all.clone();
        match act {
            Act::Press(_) => {
                match what {
                    MUTE => self.all[i].mute = !self.all[i].mute,
                    SOLO => self.all[i].solo = !self.all[i].solo,
                    _ => self.meters[i].clipped = false,
                }
                if what != LAMP {
                    self.told(i);
                }
            }
            Act::Drag(_, at) => {
                let c = &self.all[i];
                let start = if what == LEVEL {
                    part_of(c.level)
                } else {
                    c.pan
                };
                let (_, from, start) = self.pull.get_or_insert((before, at, start));
                let (up, start) = (from.y - at.y, *start);
                let side = at.x - from.x;
                if up != 0. || side != 0. {
                    if what == LEVEL {
                        let part = start + up / way.max(1.);
                        // 0 dB is easy to find again.
                        let db = level_of(part);
                        let db = if db.abs() < 0.35 { 0. } else { db };
                        self.put(i, what, db);
                    } else {
                        let pan = start + (up + side) / 80.;
                        self.put(i, what, if pan.abs() < 0.04 { 0. } else { pan });
                    }
                }
                return;
            }
            Act::Drop(_) => {
                if let Some((before, ..)) = self.pull.take() {
                    self.steps.keep(before, &self.all);
                }
                return;
            }
            Act::Undo(_) => {
                if let Some((before, ..)) = self.pull.take() {
                    self.all = before;
                    self.told(i);
                }
                return;
            }
            Act::Step(_, by) => {
                let by = by as f32;
                if what == LEVEL {
                    let from = self.all[i].level.max(QUIET);
                    let by = if by.abs() > 1. { by.signum() * 6. } else { by };
                    self.put(i, what, (from + by).max(QUIET));
                } else {
                    self.put(i, what, self.all[i].pan + by * 0.05);
                }
            }
            Act::End(_, last) => {
                let ends = if what == LEVEL {
                    [QUIET, MOST]
                } else {
                    [-1., 1.]
                };
                self.put(i, what, ends[usize::from(last)]);
            }
            Act::Set(_, v) => self.put(i, what, v as f32),
        }
        self.steps.keep(before, &self.all);
    }
    fn strip_width(ctx: &UiContext<'_>) -> f32 {
        let s = ctx.theme.spacing;
        if ctx.compact {
            ctx.theme.control_heights.touch + s.s4 + s.s1
        } else {
            s.s8 * 2.5
        }
    }
    /// The parts of a strip from above: name, dial, field of the fader, value, buttons.
    fn parts(strip: Rect, ctx: &UiContext<'_>) -> [Rect; 5] {
        let t = ctx.theme;
        let s = t.spacing;
        let r = strip.inset(Insets::symmetric(s.s1, s.s2));
        let name = Rect::new(r.x, r.y, r.width, font::line_height(t.type_scale.label));
        let side = target(ctx).max(s.s8);
        let dial = Rect::new(r.center().x - side * 0.5, name.bottom() + s.s2, side, side);
        let small = target(ctx);
        let buttons = if ctx.compact {
            small * 2. + s.touch_gap
        } else {
            small
        };
        let buttons = Rect::new(r.x, r.bottom() - buttons, r.width, buttons);
        let high = font::line_height(t.type_scale.label);
        let value = Rect::new(r.x, buttons.y - s.s2 - high, r.width, high);
        let top = dial.bottom() + s.s2;
        let field = Rect::new(r.x, top, r.width, value.y - s.s1 - top);
        [name, dial, field, value, buttons]
    }
    /// The way of the middle of the cap.
    fn fader(&self, strip: Rect) -> Rect {
        let field = self
            .controls
            .rect(PER + LEVEL)
            .intersection(&self.field)
            .unwrap_or(self.field);
        Rect::new(strip.x, field.y, strip.width, (field.height - 24.).max(1.))
    }
    fn paint_strip(&self, c: &mut Canvas<'_>, i: usize, ctx: &UiContext<'_>) {
        let (t, p, s) = (ctx.theme, &ctx.theme.palette, ctx.theme.spacing);
        let r = self.strips[i];
        let channel = &self.all[i];
        let main = i + 1 == self.all.len();
        let [name, dial_at, field, value, _] = Self::parts(r, ctx);
        let round = CornerRadii::all(t.radii.md);
        let ground = if main { p.surface_raised } else { p.surface };
        c.fill_rounded_rect(r, round, ground);
        c.stroke_rounded_rect(r, round, t.border_width(), p.border_subtle);
        let color = if main {
            p.muted
        } else {
            data_color(t, channel.color.unwrap_or(i))
        };
        let look = |what: usize| self.controls.look(self.id, PER + i * PER + what, ctx);
        let size = t.type_scale.label;
        line_label(
            c,
            name,
            self.name(i),
            size,
            FontWeight::SemiBold,
            p.text,
            true,
        );
        let mark = Rect::new(name.x + s.s2, name.bottom() + 1., name.width - s.s4, s.s0_5);
        c.fill_rounded_rect(mark, CornerRadii::all(1.), color);
        if !main {
            let color = color.mix(p.text, 0.15);
            dial(
                c,
                dial_at.inset(Insets::all(1.)),
                channel.pan * 0.5 + 0.5,
                0.5,
                (look(PAN), color),
                t,
            );
        }
        // The scale, the meter and the fader share one height.
        let cap = Size::new(s.s6 + s.s1, s.s5);
        let (top, bottom) = (
            field.y + cap.height * 0.5,
            field.bottom() - cap.height * 0.5,
        );
        let y_of = |part: f32| bottom - (bottom - top) * part;
        let x = field.x + field.width * 0.68;
        let slot = Rect::new(x - s.s0_5, top, s.s1, bottom - top);
        c.fill_rounded_rect(
            slot,
            CornerRadii::all(s.s0_5),
            p.surface_sunken.mix(p.border, 0.5),
        );
        for db in [MOST, 0., -10., -20., -40.] {
            let y = y_of(part_of(db)).round() + 0.5;
            let half = if db == 0. { s.s3 } else { s.s2 };
            let ink = if db == 0. { p.border_strong } else { p.border };
            c.draw_line(Point::new(x - half, y), Point::new(x + half, y), 1., ink);
        }
        self.paint_meter(
            c,
            i,
            Rect::new(field.x + s.s1_5, top, s.s2 + s.s0_5, bottom - top),
            ctx,
        );
        let level = look(LEVEL);
        let y = y_of(part_of(channel.level));
        let at = Rect::new(
            x - cap.width * 0.5,
            y - cap.height * 0.5,
            cap.width,
            cap.height,
        );
        let corners = CornerRadii::all(t.radii.xs);
        c.draw_elevation_shadow(at, corners, 2, t.mode);
        c.fill_rounded_rect(at, corners, plate(level, p.surface_raised, t));
        c.stroke_rounded_rect(at, corners, t.border_width().max(1.), p.border_strong);
        for d in [-1., 1.] {
            let y = y + d * s.s1_5;
            let (a, b) = (at.x + s.s1, at.right() - s.s1);
            c.draw_line(Point::new(a, y), Point::new(b, y), 1., p.border);
        }
        let ink = if main { p.text } else { color };
        c.fill_rect(
            Rect::new(at.x + s.s0_5, y - 1., at.width - s.s1, s.s0_5),
            ink,
        );
        ring(c, at, corners, level, t);
        let words = said(channel.level);
        line_label(c, value, &words, size, FontWeight::Medium, p.muted, true);
        for (what, on, words, tint) in [
            (MUTE, channel.mute, &self.words.mute[1], p.danger),
            (SOLO, channel.solo, &self.words.solo[1], p.warning),
        ] {
            let at = self.controls.rect(PER + i * PER + what);
            if at.is_empty() || main && what == SOLO {
                continue;
            }
            let look = look(what);
            let round = CornerRadii::all(t.radii.sm);
            let fill = if on {
                tint
            } else {
                plate(look, p.surface_control, t)
            };
            c.fill_rounded_rect(at, round, fill);
            if !on {
                c.stroke_rounded_rect(at, round, t.border_width(), p.border);
            }
            ring(c, at, round, look, t);
            let ink = if on { ink_on(fill, t) } else { p.text };
            line_label(c, at, words, size, FontWeight::Bold, ink, true);
        }
    }
    fn paint_meter(&self, c: &mut Canvas<'_>, i: usize, r: Rect, ctx: &UiContext<'_>) {
        let (t, p, s) = (ctx.theme, &ctx.theme.palette, ctx.theme.spacing);
        let meter = &self.meters[i];
        let wide = (r.width - 2.) * 0.5;
        let ends = [
            (0., p.success),
            (part_of(-10.), p.warning),
            (part_of(0.), p.danger),
        ];
        for (n, needle) in meter.sides.iter().enumerate() {
            let x = r.x + n as f32 * (wide + 2.);
            let at = Rect::new(x, r.y, wide, r.height);
            c.fill_rounded_rect(
                at,
                CornerRadii::all(1.),
                p.surface_sunken.mix(p.border, 0.3),
            );
            for (k, (from, color)) in ends.iter().enumerate() {
                let to = ends.get(k + 1).map_or(1., |e| e.0).min(needle.now);
                if to > *from {
                    let (a, b) = (r.bottom() - r.height * to, r.bottom() - r.height * from);
                    c.fill_rect(Rect::new(x, a, wide, b - a), *color);
                }
            }
            if needle.peak > 0.01 {
                let color = ends.iter().rev().find(|e| needle.peak >= e.0);
                let color = color.map_or(p.success, |e| e.1);
                let y = r.bottom() - r.height * needle.peak;
                c.fill_rect(Rect::new(x, y, wide, s.s0_5), color);
            }
        }
        let lamp = Rect::new(r.x, r.y - s.s2, r.width, s.s1);
        let ink = if meter.clipped {
            p.danger
        } else {
            p.surface_sunken.mix(p.border, 0.5)
        };
        c.fill_rounded_rect(lamp, CornerRadii::all(s.s0_5), ink);
        let key = PER + i * PER + LAMP;
        if meter.clipped {
            let look = self.controls.look(self.id, key, ctx);
            ring(c, lamp, CornerRadii::all(s.s0_5), look, t);
        }
    }
}
impl Widget for MixerDesk {
    fn id(&self) -> WidgetId {
        self.id
    }
    fn measure(&self, c: Constraints, ctx: &UiContext<'_>) -> Size {
        let s = ctx.theme.spacing;
        let strip = Self::strip_width(ctx) + s.s1;
        let whole = strip * self.all.len() as f32 + s.s2;
        let high = if ctx.compact { s.s8 * 15. } else { s.s8 * 12. };
        let more = if whole > c.max_width { target(ctx) } else { 0. };
        c.constrain(Size::new(whole.min(c.max_width), high + more))
    }
    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        let (p, s) = (&ctx.theme.palette, ctx.theme.spacing);
        self.controls.start();
        self.strips.clear();
        let (wide, count) = (Self::strip_width(ctx), self.all.len() - 1);
        let step = wide + s.s1;
        let room = (r.width - wide - s.s2).max(0.);
        let whole = (step * count as f32 - s.s1).max(0.);
        self.slide.settle(room, whole);
        let over = self.slide.far() > 0.5;
        let high = if over {
            r.height - target(ctx)
        } else {
            r.height
        };
        self.field = Rect::new(r.x, r.y, room, high);
        for i in 0..count {
            let x = r.x + step * i as f32 - self.slide.at;
            self.strips.push(Rect::new(x, r.y, wide, high));
        }
        let x = r.x + whole.min(room) + s.s2;
        self.strips.push(Rect::new(x, r.y, wide, high));
        for i in 0..self.all.len() {
            let strip = self.strips[i];
            let main = i == count;
            let view = if main { strip } else { self.field };
            let base = PER + i * PER;
            let name = self.name(i).to_owned();
            let [_, dial, field, _, buttons] = Self::parts(strip, ctx);
            let channel = &self.all[i];
            let mut add = |what: usize, at: Rect, words: &str, deed: Deed| {
                let least = target(ctx) - 0.5;
                let Some(at) = at.intersection(&view) else {
                    return;
                };
                if at.width >= least.min(strip.width) {
                    let words = words.replace("{}", &name);
                    self.controls.add(base + what, at, words, deed, true);
                }
            };
            if !main {
                let pan = channel.pan;
                let text = if pan == 0. {
                    self.words.sides[0].clone()
                } else {
                    let side = &self.words.sides[if pan < 0. { 1 } else { 2 }];
                    format!("{side} {:.0}", pan.abs() * 100.)
                };
                let deed = Deed::Turn([f64::from(pan), -1., 1., 0.05], text);
                add(PAN, dial, &self.words.pan, deed);
            }
            if self.meters[i].clipped {
                let side = target(ctx);
                let at = Rect::new(field.x, field.y - side * 0.5, side, side);
                add(LAMP, at, &self.words.clipped, Deed::Press);
            }
            let db = f64::from(channel.level.max(QUIET));
            let deed = Deed::Turn(
                [db, f64::from(QUIET), f64::from(MOST), 1.],
                format!("{} dB", said(channel.level)),
            );
            add(LEVEL, field, &self.words.level, deed);
            if self.controls.has(base + LEVEL) {
                let cap = s.s5;
                let part = part_of(channel.level);
                let y = field.bottom() - cap * 0.5 - (field.height - cap) * part;
                let side = target(ctx);
                let x = field.x + field.width * 0.68;
                let at = around(Point::new(x, y), side);
                self.controls.grip(at.intersection(&view).unwrap_or(at));
            }
            let mut add = |what: usize, at: Rect, words: &str, deed: Deed| {
                if at.intersection(&view) == Some(at) {
                    let words = words.replace("{}", &name);
                    self.controls.add(base + what, at, words, deed, true);
                }
            };
            let least = target(ctx);
            let (a, b) = if ctx.compact {
                let a = Rect::new(buttons.x, buttons.y, buttons.width, least);
                let b = Rect::new(buttons.x, buttons.bottom() - least, buttons.width, least);
                (a, b)
            } else {
                let w = (buttons.width - s.s1) * 0.5;
                let b = Rect::new(buttons.right() - w, buttons.y, w, least);
                (Rect::new(buttons.x, buttons.y, w, least), b)
            };
            add(
                MUTE,
                if main && !ctx.compact { buttons } else { a },
                &self.words.mute[0],
                Deed::Toggle(channel.mute),
            );
            if !main {
                add(SOLO, b, &self.words.solo[0], Deed::Toggle(channel.solo));
            }
        }
        self.bar = Rect::new(r.x, r.bottom() - target(ctx), room, target(ctx));
        if over {
            let words = self.words.more.as_str();
            self.controls
                .add(MORE, self.bar, words, self.slide.deed(step), true);
            self.controls.grip(self.bar);
        }
        let nodes = self.controls.nodes();
        frame(self.id, &self.words.name, r, nodes).with_contrast(p.text, p.surface, false)
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let Some(main) = self.strips.len().checked_sub(1) else {
            return;
        };
        c.push_clip(self.field);
        for i in 0..main {
            if self.strips[i].intersection(&self.field).is_some() {
                self.paint_strip(c, i, ctx);
            }
        }
        c.pop_clip();
        self.paint_strip(c, main, ctx);
        if self.controls.has(MORE) {
            let look = self.controls.look(self.id, MORE, ctx);
            self.slide.paint(c, self.bar, look, ctx.theme);
        }
    }
    fn wants_tick(&self) -> bool {
        let mut sides = self.meters.iter().flat_map(|m| &m.sides);
        sides.any(|n| !n.still())
    }
    fn handle_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        const DONE: EventResponse = EventResponse::HANDLED_REPAINT;
        let mut response = match *e {
            Event::Tick { dt_ms } => {
                let moves = self.wants_tick();
                for needle in self.meters.iter_mut().flat_map(|m| &mut m.sides) {
                    needle.fall(dt_ms);
                }
                EventResponse {
                    needs_repaint: moves,
                    ..EventResponse::IGNORED
                }
            }
            Event::Scroll { pos, .. } if self.field.contains_half_open(pos) => {
                if self.slide.scroll(e) {
                    DONE
                } else {
                    EventResponse::IGNORED
                }
            }
            Event::MultiClick { pos, count: 2, .. } => {
                let key = self.controls.at(pos).and_then(|k| k.checked_sub(PER));
                match key.map(|k| (k / PER, k % PER)) {
                    Some((i, what @ (LEVEL | PAN))) => {
                        let before = self.all.clone();
                        self.pull = None;
                        self.put(i, what, 0.);
                        self.steps.keep(before, &self.all);
                        DONE
                    }
                    _ => EventResponse::IGNORED,
                }
            }
            Event::KeyDown { .. } if ctx.is_focused(self.id) && undo_key(e).is_some() => {
                if undo_key(e) == Some(true) {
                    self.undo();
                } else {
                    self.redo();
                }
                DONE
            }
            _ => {
                let tabbed = matches!(e, Event::KeyDown { key: Key::Tab, .. });
                let (response, act) = self.controls.event(self.id, e, ctx);
                if let Some(act) = act {
                    self.act(act, ctx);
                }
                if tabbed {
                    self.show_focus(ctx);
                }
                response
            }
        };
        response.request_tick |= self.wants_tick();
        response
    }
    craft_access!();
}
impl MixerDesk {
    /// The strip under the keyboard, and the next one with it, so that Tab goes on.
    fn show_focus(&mut self, ctx: &UiContext<'_>) {
        let Some(key) = self.controls.focused().and_then(|k| k.checked_sub(PER)) else {
            return;
        };
        let i = key / PER;
        let step = Self::strip_width(ctx) + ctx.theme.spacing.s1;
        if i + 1 < self.all.len() {
            let x = step * i as f32;
            let before = if i > 0 { step } else { 0. };
            let after = if i + 2 < self.all.len() { step } else { 0. };
            self.slide.show(x - before, x + step + after);
        }
    }
}
