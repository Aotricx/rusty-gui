use super::*;
use std::collections::VecDeque;

/// The sign on a dial of an [`AdjustStrip`].
#[derive(Clone, Debug, PartialEq)]
enum Sign {
    Glyph(Glyph),
    Words(String),
}
/// One dial of an [`AdjustStrip`].
#[derive(Clone, Debug, PartialEq)]
pub struct Adjustment {
    name: String,
    sign: Sign,
    value: f32,
    rest: f32,
    least: f32,
    most: f32,
    step: f32,
}
impl Adjustment {
    /// A dial that goes from −100 to 100 and rests at 0. Its sign is the first letter of the name
    /// until [`with_icon`](Self::with_icon) gives it one.
    #[must_use]
    pub fn new(name: impl Into<String>) -> Self {
        let name = name.into();
        Self {
            sign: Sign::Words(name.chars().take(1).collect()),
            name,
            value: 0.,
            rest: 0.,
            least: -100.,
            most: 100.,
            step: 1.,
        }
    }
    /// An icon.
    #[must_use]
    pub fn with_icon(mut self, icon: IconName) -> Self {
        self.sign = Sign::Glyph(Glyph::Icon(icon));
        self
    }
    /// The value it has now.
    #[must_use]
    pub fn with_value(mut self, value: f32) -> Self {
        self.value = self.held(value);
        self
    }
    /// Other ends and another step. It rests at `rest`, where a second press puts it.
    #[must_use]
    pub fn with_range(mut self, least: f32, most: f32, step: f32, rest: f32) -> Self {
        let good = [least, most, step, rest].iter().all(|v| v.is_finite());
        if good && most > least && step > 0. {
            (self.least, self.most, self.step) = (least, most, step);
            self.rest = rest.clamp(least, most);
            self.value = self.held(self.value);
        }
        self
    }
    /// The name.
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }
    /// The value.
    #[must_use]
    pub fn value(&self) -> f32 {
        self.value
    }
    fn held(&self, v: f32) -> f32 {
        if v.is_finite() {
            ((v / self.step).round() * self.step).clamp(self.least, self.most)
        } else {
            self.rest
        }
    }
    fn part(&self, v: f32) -> f32 {
        (v - self.least) / (self.most - self.least)
    }
    fn said(&self) -> String {
        let digits = usize::from(self.step < 1.) + usize::from(self.step < 0.1);
        let sign = if self.value > 0. && self.least < 0. {
            "+"
        } else if self.value < 0. {
            "−"
        } else {
            ""
        };
        format!("{sign}{:.digits$}", self.value.abs())
    }
}

const SUN: Glyph = Glyph::Lines(
    "M12 16A4 4 0 1 0 12 8A4 4 0 0 0 12 16ZM12 2.5V4.5M12 19.5V21.5M2.5 12H4.5M19.5 12H21.5M5.3 5.3L6.7 6.7M17.3 17.3L18.7 18.7M5.3 18.7L6.7 17.3M17.3 6.7L18.7 5.3",
);
const HALF: Glyph =
    Glyph::Lines("M12 20A8 8 0 1 0 12 4A8 8 0 0 0 12 20ZM12 4V20M12 8H18.9M12 12H20M12 16H18.9");
const BRIGHT: Glyph = Glyph::Lines("M12 5A7 7 0 0 1 12 19ZM9 5H4M8 9.7H3M8 14.3H3M9 19H4");
const DEEP: Glyph =
    Glyph::Lines("M12 5A7 7 0 0 1 12 19ZM14 6V18M16.5 7.5V16.5M9 7L4 5M8 12H3M9 17L4 19");
const HEAT: Glyph =
    Glyph::Lines("M10 13.5V5.5A2 2 0 0 1 14 5.5V13.5A4 4 0 1 1 10 13.5ZM12 9V17M17 6H20M17 9.5H19");
const DROP: Glyph = Glyph::Lines(
    "M12 3.5C15.5 8 18 11 18 14.3A6 6 0 0 1 6 14.3C6 11 8.5 8 12 3.5ZM9 14.5A3 3 0 0 0 12 17.5",
);
const HUES: Glyph = Glyph::Lines(
    "M9 15A5 5 0 1 0 9 5A5 5 0 0 0 9 15ZM15 15A5 5 0 1 0 15 5A5 5 0 0 0 15 15ZM12 20A5 5 0 1 0 12 10A5 5 0 0 0 12 20Z",
);
const PRINT: Glyph = Glyph::Lines("M4 5H20V19H4ZM7 8H17V13.5H7ZM8 16.3H16");
const CORNERS: Glyph =
    Glyph::Lines("M4 5H20V19H4ZM12 16.5A5.5 4.5 0 1 0 12 7.5A5.5 4.5 0 0 0 12 16.5Z");

const RULE: usize = 0;
const DIAL: usize = 10;

/// A row of round dials and one fine rule for the chosen one, as a photo app has them under the
/// picture. The whole strip works with one thumb.
///
/// [`photo`](Self::photo) makes the nine of a [`PhotoLook`], and any others go as well.
///
/// ```
/// use rusty_gui::prelude::*;
/// let mut strip = AdjustStrip::photo(&PhotoLook::default());
/// strip.set_value(0, 40.);
/// assert_eq!(strip.photo_look().get(PhotoSetting::Exposure), 0.4);
/// ```
pub struct AdjustStrip {
    id: WidgetId,
    all: Vec<Adjustment>,
    steps: Steps<Vec<Adjustment>>,
    name: String,
    chosen: usize,
    controls: Controls,
    slide: Slide,
    pull: Option<(Vec<Adjustment>, f32, f32)>,
    changes: VecDeque<usize>,
    row: Rect,
    line: Rect,
}
impl AdjustStrip {
    /// A strip with these dials.
    #[must_use]
    pub fn new(all: impl IntoIterator<Item = Adjustment>) -> Self {
        Self {
            id: WidgetId::next(),
            all: all.into_iter().collect(),
            steps: Steps::new(),
            name: "Adjust".into(),
            chosen: 0,
            controls: Controls::default(),
            slide: Slide::default(),
            pull: None,
            changes: VecDeque::new(),
            row: Rect::ZERO,
            line: Rect::ZERO,
        }
    }
    /// The nine settings of a photo.
    #[must_use]
    pub fn photo(look: &PhotoLook) -> Self {
        let names = [
            "Exposure",
            "Contrast",
            "Highlights",
            "Shadows",
            "Warmth",
            "Tint",
            "Color",
            "Fade",
            "Vignette",
        ];
        let signs = [SUN, HALF, BRIGHT, DEEP, HEAT, DROP, HUES, PRINT, CORNERS];
        let all = PhotoSetting::ALL
            .into_iter()
            .zip(names.into_iter().zip(signs));
        Self::new(all.map(|(what, (name, sign))| {
            let mut one = Adjustment::new(name).with_value(look.get(what) * 100.);
            one.sign = Sign::Glyph(sign);
            one
        }))
    }
    /// Its name in another language.
    #[must_use]
    pub fn with_name(mut self, name: impl Into<String>) -> Self {
        self.name = name.into();
        self
    }
    /// The names of the dials in another language.
    #[must_use]
    pub fn with_names<T: Into<String>>(mut self, names: impl IntoIterator<Item = T>) -> Self {
        for (one, name) in self.all.iter_mut().zip(names) {
            one.name = name.into();
        }
        self
    }
    /// The dials as they stand.
    #[must_use]
    pub fn adjustments(&self) -> &[Adjustment] {
        &self.all
    }
    /// The first nine values as the look of a photo.
    #[must_use]
    pub fn photo_look(&self) -> PhotoLook {
        let mut look = PhotoLook::default();
        for (one, what) in self.all.iter().zip(PhotoSetting::ALL) {
            look.set(what, one.value / one.most.abs().max(1e-3));
        }
        look
    }
    /// Sets a dial.
    pub fn set_value(&mut self, dial: usize, value: f32) {
        if let Some(one) = self.all.get_mut(dial) {
            one.value = one.held(value);
        }
    }
    /// Which dial the rule belongs to.
    #[must_use]
    pub fn chosen(&self) -> usize {
        self.chosen
    }
    /// Gives the rule to another dial.
    pub fn choose(&mut self, dial: usize) {
        self.chosen = dial.min(self.all.len().saturating_sub(1));
        self.slide.room = 0.;
    }
    /// The next dial whose value a person changed.
    pub fn take_change(&mut self) -> Option<usize> {
        self.changes.pop_front()
    }
    step_methods!(all);

    fn restored(&mut self) {
        self.pull = None;
        self.changes = (0..self.all.len()).collect();
    }
    fn change(&mut self, i: usize, v: f32) {
        let Some(one) = self.all.get_mut(i) else {
            return;
        };
        let v = one.held(v);
        if v != one.value {
            one.value = v;
            if !self.changes.contains(&i) {
                self.changes.push_back(i);
            }
        }
    }
    fn act(&mut self, act: Act, ctx: &UiContext<'_>) {
        let i = self.chosen;
        let Some(one) = self.all.get(i) else { return };
        let (value, step, ends) = (one.value, one.step, [one.least, one.most]);
        let before = || self.all.clone();
        let done = match act {
            Act::Press(key) if key >= DIAL => {
                let key = key - DIAL;
                let before = before();
                if key == i {
                    let rest = self.all[i].rest;
                    self.change(i, rest);
                } else {
                    self.chosen = key.min(self.all.len() - 1);
                    self.show(ctx);
                }
                before
            }
            Act::Drag(_, at) => {
                let start = (self.all.clone(), at.x, value);
                let (_, x, from) = self.pull.get_or_insert(start);
                let to = *from - (at.x - *x) / ctx.theme.spacing.s2 * step;
                self.change(i, to);
                return;
            }
            Act::Drop(_) => match self.pull.take() {
                Some((before, ..)) => before,
                None => return,
            },
            Act::Undo(_) => {
                if let Some((before, _, from)) = self.pull.take() {
                    self.change(i, from);
                    self.all = before;
                }
                return;
            }
            Act::Step(_, by) => {
                let before = before();
                self.change(i, value + by as f32 * step);
                before
            }
            Act::End(_, last) => {
                let before = before();
                self.change(i, ends[usize::from(last)]);
                before
            }
            Act::Set(_, v) => {
                let before = before();
                self.change(i, v as f32);
                before
            }
            Act::Press(_) => return,
        };
        self.steps.keep(done, &self.all);
    }
    fn cell(ctx: &UiContext<'_>) -> f32 {
        let s = ctx.theme.spacing;
        ctx.theme.control_heights.touch + s.s4 + s.s1
    }
    fn dial_side(ctx: &UiContext<'_>) -> f32 {
        ctx.theme.control_heights.touch
    }
    /// The chosen dial and the ones beside it.
    fn show(&mut self, ctx: &UiContext<'_>) {
        let cell = Self::cell(ctx);
        let x = cell * self.chosen as f32;
        self.slide.show((x - cell).max(0.), x + cell * 2.);
    }
}
impl Widget for AdjustStrip {
    fn id(&self) -> WidgetId {
        self.id
    }
    fn measure(&self, c: Constraints, ctx: &UiContext<'_>) -> Size {
        let (t, s) = (ctx.theme, ctx.theme.spacing);
        let words = font::line_height(t.type_scale.label);
        let high =
            Self::dial_side(ctx) + s.s1 + words + s.s2 + words + s.s1 + t.control_heights.touch;
        let whole = Self::cell(ctx) * self.all.len() as f32;
        c.constrain(Size::new(whole.max(s.s8 * 8.).min(c.max_width), high))
    }
    fn fills_width(&self) -> bool {
        true
    }
    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        let (t, p, s) = (ctx.theme, &ctx.theme.palette, ctx.theme.spacing);
        self.controls.start();
        let (cell, side) = (Self::cell(ctx), Self::dial_side(ctx));
        let words = font::line_height(t.type_scale.label);
        self.row = Rect::new(r.x, r.y, r.width, side + s.s1 + words);
        let whole = cell * self.all.len() as f32;
        let fresh = self.slide.room == 0.;
        self.slide.settle(r.width, whole);
        if fresh {
            self.show(ctx);
        }
        // What fits stands in the middle.
        let left = r.x + ((r.width - whole) * 0.5).max(0.) - self.slide.at;
        for (i, one) in self.all.iter().enumerate() {
            let x = left + cell * i as f32;
            let at = Rect::new(x + (cell - side) * 0.5, r.y, side, side);
            let Some(shown) = at
                .intersection(&self.row)
                .filter(|s| s.width >= target(ctx) - 0.5)
            else {
                continue;
            };
            let name = format!("{} {}", one.name, one.said());
            let deed = Deed::Pick(i == self.chosen);
            self.controls.add(DIAL + i, shown, name, deed, true);
        }
        let high = t.control_heights.touch;
        let wide = r.width.min(s.s8 * 14.);
        self.line = Rect::new(r.center().x - wide * 0.5, r.bottom() - high, wide, high);
        if let Some(one) = self.all.get(self.chosen) {
            let now = [one.value, one.least, one.most, one.step].map(f64::from);
            let deed = Deed::Turn(now, one.said());
            self.controls
                .add(RULE, self.line, one.name.as_str(), deed, true);
            self.controls.grip(self.line);
        }
        let nodes = self.controls.nodes();
        frame(self.id, &self.name, r, nodes).with_contrast(p.text, p.bg, false)
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let (t, p, s) = (ctx.theme, &ctx.theme.palette, ctx.theme.spacing);
        let size = t.type_scale.label;
        let words = font::line_height(size);
        c.push_clip(self.row.inflate(t.focus_offset + t.focus_width));
        let (cell, side) = (Self::cell(ctx), Self::dial_side(ctx));
        let left = self.row.x + ((self.row.width - self.slide.whole) * 0.5).max(0.) - self.slide.at;
        for (i, one) in self.all.iter().enumerate() {
            let column = Rect::new(left + cell * i as f32, self.row.y, cell, self.row.height);
            if column.intersection(&self.row).is_none() {
                continue;
            }
            let r = Rect::new(column.x + (cell - side) * 0.5, column.y, side, side);
            let look = self.controls.look(self.id, DIAL + i, ctx);
            let on = i == self.chosen;
            let changed = one.value != one.rest;
            self.paint_dial(c, r, one, (on, look), t);
            let weight = if on {
                FontWeight::SemiBold
            } else {
                FontWeight::Medium
            };
            let ink = if on || changed { p.text } else { p.muted };
            let at = Rect::new(column.x + 1., r.bottom() + s.s1, cell - 2., words);
            line_label(c, at, &one.name, size, weight, ink, true);
        }
        c.pop_clip();
        if let Some(one) = self.all.get(self.chosen) {
            let look = self.controls.look(self.id, RULE, ctx);
            let at = Rect::new(
                self.line.x,
                self.line.y - s.s1 - words,
                self.line.width,
                words,
            );
            line_label(c, at, &one.said(), size, FontWeight::SemiBold, p.text, true);
            rule(
                c,
                self.line,
                [one.value, one.least, one.most, one.step],
                look,
                t,
            );
        }
    }
    fn handle_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        const DONE: EventResponse = EventResponse::HANDLED_REPAINT;
        match *e {
            Event::Scroll { pos, .. } if self.row.contains_half_open(pos) => {
                return if self.slide.scroll(e) {
                    DONE
                } else {
                    EventResponse::IGNORED
                };
            }
            Event::MultiClick { pos, count: 2, .. } if self.controls.at(pos) == Some(RULE) => {
                let before = self.pull.take().map_or_else(|| self.all.clone(), |p| p.0);
                if let Some(rest) = self.all.get(self.chosen).map(|one| one.rest) {
                    self.change(self.chosen, rest);
                }
                self.steps.keep(before, &self.all);
                return DONE;
            }
            Event::KeyDown { .. } if ctx.is_focused(self.id) => {
                if let Some(back) = undo_key(e) {
                    let done = if back { self.undo() } else { self.redo() };
                    return if done { DONE } else { EventResponse::IGNORED };
                }
            }
            _ => {}
        }
        let (response, act) = self.controls.event(self.id, e, ctx);
        if let Some(act) = act {
            self.act(act, ctx);
        }
        response
    }
    craft_access!();
}
impl AdjustStrip {
    fn paint_dial(
        &self,
        c: &mut Canvas<'_>,
        r: Rect,
        one: &Adjustment,
        (on, look): (bool, Look),
        t: &Theme,
    ) {
        use std::f32::consts::{PI, TAU};
        let (p, s) = (&t.palette, t.spacing);
        let o = r.center();
        let far = r.width * 0.5 - s.s0_5;
        let wide = s.s0_5 * 1.25;
        let round = CornerRadii::all(r.width * 0.5);
        let at = around(o, far * 2.);
        c.fill_rounded_rect(
            at,
            round,
            plate(look, if on { p.selected } else { p.surface }, t),
        );
        c.stroke_rounded_rect(at, round, wide, p.surface_sunken.mix(p.border, 0.7));
        // The ring fills from the top: to the right for more, to the left for less.
        let (from, to) = (one.part(one.rest), one.part(one.value));
        let sweep = if one.rest > one.least && one.rest < one.most {
            TAU
        } else {
            TAU * 0.999
        };
        let turn = (to - from) * sweep;
        if turn.abs() > 0.01 {
            let n = (turn.abs() * 10.).ceil().max(2.) as usize;
            let d = far - wide * 0.5;
            let arc: Vec<_> = (0..=n)
                .map(|i| {
                    let a = -PI * 0.5 + turn * i as f32 / n as f32;
                    Point::new(o.x + a.cos() * d, o.y + a.sin() * d)
                })
                .collect();
            let ink = if on { p.accent } else { p.text };
            trace(c, &arc, wide, ink);
        }
        ring(c, at, round, look, t);
        let ink = if on || one.value != one.rest {
            p.text
        } else {
            p.muted
        };
        match &one.sign {
            Sign::Glyph(sign) => glyph(
                c,
                middle(r, s.s5),
                *sign,
                t.border_width().max(1.) * 1.5,
                ink,
            ),
            Sign::Words(words) => {
                line_label(
                    c,
                    r,
                    words,
                    t.type_scale.copy_lg,
                    FontWeight::SemiBold,
                    ink,
                    true,
                );
            }
        }
    }
}
