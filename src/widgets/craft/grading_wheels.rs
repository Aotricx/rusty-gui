use super::*;
use crate::color::Oklch;
use std::collections::VecDeque;

/// One wheel of a [`Grade`].
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct GradeTone {
    /// Which color is mixed in, in degrees: 0 is red, 120 green, 240 blue.
    pub hue: f32,
    /// How much of it, from 0 to 1.
    pub amount: f32,
    /// Darker or lighter, from −1 to 1.
    pub level: f32,
}
impl GradeTone {
    /// A color and how much of it.
    #[must_use]
    pub const fn new(hue: f32, amount: f32) -> Self {
        Self {
            hue,
            amount,
            level: 0.,
        }
    }
    /// Darker or lighter, from −1 to 1.
    #[must_use]
    pub const fn with_level(mut self, level: f32) -> Self {
        self.level = level;
        self
    }
    fn sane(mut self) -> Self {
        let good = |v: f32| if v.is_finite() { v } else { 0. };
        self.hue = good(self.hue).rem_euclid(360.);
        self.amount = good(self.amount).clamp(0., 1.);
        self.level = good(self.level).clamp(-1., 1.);
        self
    }
    /// How far red, green and blue go up or down for this color.
    fn push(&self) -> [f32; 3] {
        let turn = |n: f32| ((self.hue - n).to_radians()).cos() * self.amount;
        [turn(0.), turn(120.), turn(240.)]
    }
}
/// The colors of the dark, the middle and the bright parts of a picture.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Grade {
    /// The dark parts.
    pub shadows: GradeTone,
    /// What lies between.
    pub middle: GradeTone,
    /// The bright parts.
    pub lights: GradeTone,
}
impl Grade {
    fn all(&self) -> [GradeTone; 3] {
        [self.shadows, self.middle, self.lights].map(GradeTone::sane)
    }
    fn of([shadows, middle, lights]: [GradeTone; 3]) -> Self {
        Self {
            shadows,
            middle,
            lights,
        }
    }
    /// What a step of red, green or blue (`n`) becomes.
    pub(super) fn tone(&self, v: f32, n: usize) -> f32 {
        if *self == Self::default() {
            return v;
        }
        let v = v.clamp(0., 1.);
        let weights = [(1. - v).powi(2), 3. * v * (1. - v), v * v];
        let pushes = self.all().map(|t| t.push()[n] * 0.2 + t.level * 0.24);
        v + (0..3).map(|i| weights[i] * pushes[i]).sum::<f32>()
    }
}

/// The words of [`GradingWheels`], for other languages.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GradeWords {
    /// The name of the whole.
    pub name: String,
    /// Dark, middle and bright.
    pub tones: [String; 3],
    /// The slider below a wheel. `{}` is the wheel.
    pub level: String,
    /// Puts a wheel back. `{}` is the wheel.
    pub reset: String,
    /// The colors around the wheel from red on, 60 degrees apart.
    pub hues: [String; 6],
}
impl Default for GradeWords {
    fn default() -> Self {
        Self {
            name: "Color of light and dark".into(),
            tones: ["Shadows", "Midtones", "Highlights"].map(Into::into),
            level: "Light in {}".into(),
            reset: "Reset {}".into(),
            hues: ["Red", "Yellow", "Green", "Cyan", "Blue", "Magenta"].map(Into::into),
        }
    }
}

const WHEEL: usize = 0;
const LEVEL: usize = 10;
const RESET: usize = 20;
const TAB: usize = 30;

/// Three wheels that tint the dark, the middle and the bright parts of a picture, each with a
/// slider for its light. On a phone one of them shows at a time.
///
/// ```
/// use rusty_gui::prelude::*;
/// let mut wheels = GradingWheels::new(Grade {
///     shadows: GradeTone::new(220., 0.3),
///     ..Grade::default()
/// });
/// wheels.reset(0);
/// assert_eq!(wheels.grade(), Grade::default());
/// ```
pub struct GradingWheels {
    id: WidgetId,
    grade: Grade,
    steps: Steps<Grade>,
    words: GradeWords,
    controls: Controls,
    shown: usize,
    pull: Option<Grade>,
    changes: VecDeque<Grade>,
    disc: Option<(Arc<ImageData>, Color, u32)>,
    wheels: [Rect; 3],
}
impl GradingWheels {
    /// Wheels that stand like this.
    #[must_use]
    pub fn new(grade: Grade) -> Self {
        Self {
            id: WidgetId::next(),
            grade: Grade::of(grade.all()),
            steps: Steps::new(),
            words: GradeWords::default(),
            controls: Controls::default(),
            shown: 1,
            pull: None,
            changes: VecDeque::new(),
            disc: None,
            wheels: [Rect::ZERO; 3],
        }
    }
    /// Words in another language.
    #[must_use]
    pub fn with_words(mut self, words: GradeWords) -> Self {
        self.words = words;
        self
    }
    /// How the wheels stand.
    #[must_use]
    pub fn grade(&self) -> Grade {
        self.grade
    }
    /// Lets the wheels stand like this.
    pub fn set_grade(&mut self, grade: Grade) {
        self.grade = Grade::of(grade.all());
    }
    /// Puts one wheel back: 0 for dark, 1 for the middle and 2 for bright.
    pub fn reset(&mut self, wheel: usize) {
        if wheel < 3 {
            self.change(wheel, |t| *t = GradeTone::default(), true);
        }
    }
    /// The next state a person made.
    pub fn take_change(&mut self) -> Option<Grade> {
        self.changes.pop_front()
    }
    step_methods!(grade);

    fn restored(&mut self) {
        self.pull = None;
        self.told();
    }
    /// Only the last state counts while a hand moves.
    fn told(&mut self) {
        self.changes.clear();
        self.changes.push_back(self.grade);
    }
    fn change(&mut self, wheel: usize, f: impl FnOnce(&mut GradeTone), done: bool) {
        let before = self.grade;
        let mut all = self.grade.all();
        f(&mut all[wheel]);
        self.grade = Grade::of(all.map(GradeTone::sane));
        if done {
            self.steps.keep(before, &self.grade);
        }
        if before != self.grade {
            self.told();
        }
    }
    fn act(&mut self, act: Act, ctx: &UiContext<'_>) {
        match act {
            Act::Press(key) if key >= TAB => self.shown = (key - TAB).min(2),
            Act::Press(key) if key >= RESET => self.reset(key - RESET),
            Act::Drag(key, at) => {
                self.pull.get_or_insert(self.grade);
                if key >= LEVEL {
                    let r = self.controls.rect(key);
                    let v = slim_part(r, at.x, ctx.theme) * 2. - 1.;
                    let v = if v.abs() < 0.05 { 0. } else { v };
                    self.change(key - LEVEL, |t| t.level = v, false);
                } else {
                    let r = self.wheels[key];
                    let o = r.center();
                    let far = r.width * 0.5 - ctx.theme.spacing.s2;
                    let (x, y) = ((at.x - o.x) / far, (o.y - at.y) / far);
                    self.to(key, x, y, false);
                }
            }
            Act::Drop(_) => {
                if let Some(before) = self.pull.take() {
                    self.steps.keep(before, &self.grade);
                }
            }
            Act::Undo(_) => {
                if let Some(before) = self.pull.take() {
                    self.grade = before;
                    self.told();
                }
            }
            Act::Step(key, by) if key >= LEVEL => {
                self.change(key - LEVEL, |t| t.level += by as f32 * 0.05, true);
            }
            Act::End(key, last) if key >= LEVEL => {
                let v = if last { 1. } else { -1. };
                self.change(key - LEVEL, |t| t.level = v, true);
            }
            Act::Set(key, v) if key >= LEVEL => {
                self.change(key - LEVEL, |t| t.level = v as f32, true);
            }
            Act::Step(key, by) => self.change(key, |t| t.amount += by as f32 * 0.05, true),
            Act::End(key, last) => self.change(key, |t| t.amount = f32::from(u8::from(last)), true),
            Act::Set(key, v) => self.change(key, |t| t.amount = v as f32, true),
            Act::Press(_) => {}
        }
    }
    /// The mark of a wheel goes to a place on it: right and up, 1 at the edge.
    fn to(&mut self, wheel: usize, x: f32, y: f32, done: bool) {
        let amount = x.hypot(y).min(1.);
        let amount = if amount < 0.04 { 0. } else { amount };
        self.change(
            wheel,
            |t| {
                t.amount = amount;
                if amount > 0. {
                    t.hue = y.atan2(x).to_degrees();
                }
            },
            done,
        );
    }
    fn many(wide: f32, ctx: &UiContext<'_>) -> bool {
        wide >= ctx.theme.spacing.s8 * 13.5
    }
    fn side(wide: f32, ctx: &UiContext<'_>) -> f32 {
        let s = ctx.theme.spacing;
        if Self::many(wide, ctx) {
            ((wide - s.s6 * 2.) / 3.).min(s.s8 * 5.5)
        } else {
            wide.min(s.s8 * 7.)
        }
    }
    /// The disc of all colors, gray in the middle.
    fn paint_disc(side: u32, gray: Color, dark: bool) -> Arc<ImageData> {
        let far = side as f32 * 0.5;
        let ring: Vec<[f32; 3]> = (0..360)
            .map(|h| {
                // Even steps of what an eye sees, with the red of the wheel at 0 degrees.
                let hue = Color::from_oklch(Oklch::new(
                    if dark { 0.62 } else { 0.72 },
                    if dark { 0.15 } else { 0.13 },
                    wheel_hue(h as f32),
                ));
                [hue.r, hue.g, hue.b].map(f32::from)
            })
            .collect();
        // What a screen cannot show makes corners in the ring. Neighbors take them away.
        let ring: Vec<[f32; 3]> = (0..360)
            .map(|h| {
                let near = (0..49).map(|d| ring[(h + 336 + d) % 360]);
                let sum = near.fold([0.; 3], |a, b| [a[0] + b[0], a[1] + b[1], a[2] + b[2]]);
                sum.map(|v| v / 49.)
            })
            .collect();
        let gray = [gray.r, gray.g, gray.b].map(f32::from);
        paint_pixels(side, side, |x, y| {
            let (dx, dy) = (x as f32 + 0.5 - far, far - y as f32 - 0.5);
            let d = dx.hypot(dy) / far;
            let cover = ((1. - d) * far).clamp(0., 1.);
            let h = dy.atan2(dx).to_degrees().rem_euclid(360.) as usize % 360;
            let k = d.min(1.).powf(1.35) * 0.95;
            let mix = |i: usize| (gray[i] + (ring[h][i] - gray[i]) * k) as u8;
            [mix(0), mix(1), mix(2), (cover * 255.) as u8]
        })
    }
    fn paint_wheel(&self, c: &mut Canvas<'_>, i: usize, ctx: &UiContext<'_>) {
        let (t, p, s) = (ctx.theme, &ctx.theme.palette, ctx.theme.spacing);
        let r = self.wheels[i];
        let tone = self.grade.all()[i];
        let round = CornerRadii::all(r.width * 0.5);
        let o = r.center();
        if let Some((disc, ..)) = &self.disc {
            c.draw_shared_image(disc, r, r, round, 1.);
        }
        c.stroke_rounded_rect(r, round, t.border_width().max(1.), p.border_strong);
        let cross = p.text.with_alpha(0.22);
        let far = r.width * 0.5 - s.s2;
        for (dx, dy) in [(1., 0.), (0., 1.)] {
            let a = Point::new(o.x - dx * far, o.y - dy * far);
            let b = Point::new(o.x + dx * far, o.y + dy * far);
            c.draw_line(a, b, 1., cross);
        }
        c.stroke_rounded_rect(around(o, far), CornerRadii::all(far * 0.5), 1., cross);
        let look = self.controls.look(self.id, WHEEL + i, ctx);
        let a = tone.hue.to_radians();
        let at = Point::new(
            o.x + a.cos() * tone.amount * far,
            o.y - a.sin() * tone.amount * far,
        );
        c.draw_line(o, at, s.s0_5 * 0.75, p.text.with_alpha(0.7));
        let fill = self.color_at(tone, t);
        let puck = around(at, s.s5);
        let own = CornerRadii::all(s.s5 * 0.5);
        c.draw_elevation_shadow(puck, own, 2, t.mode);
        c.fill_circle(at, s.s5 * 0.5, paper(t));
        c.fill_circle(at, s.s5 * 0.5 - s.s0_5, fill);
        if look.press || look.hover {
            c.stroke_rounded_rect(puck, own, 1., p.text);
        }
        ring(c, puck, own, look, t);
    }
    fn color_at(&self, tone: GradeTone, t: &Theme) -> Color {
        let gray = t.palette.neutral_scale.step(8);
        let hue = Color::from_oklch(Oklch::new(0.68, 0.16, wheel_hue(tone.hue)));
        gray.mix(hue, tone.amount.powf(0.7))
    }
    fn said(&self, tone: GradeTone) -> String {
        if tone.amount <= 0. {
            return "0 %".into();
        }
        let hue = (tone.hue / 60.).round() as usize % 6;
        format!("{} {:.0} %", self.words.hues[hue], tone.amount * 100.)
    }
}
/// Where a hue of red, green and blue stands among the hues an eye sees as even.
fn wheel_hue(hue: f32) -> f32 {
    const MARKS: [f32; 7] = [29., 105., 142., 195., 264., 328., 389.];
    let at = hue.rem_euclid(360.) / 60.;
    let i = (at as usize).min(5);
    (MARKS[i] + (MARKS[i + 1] - MARKS[i]) * (at - i as f32)).rem_euclid(360.)
}
impl Widget for GradingWheels {
    fn id(&self) -> WidgetId {
        self.id
    }
    fn measure(&self, c: Constraints, ctx: &UiContext<'_>) -> Size {
        let s = ctx.theme.spacing;
        let wide = c.max_width.min(s.s8 * 18.);
        let side = Self::side(wide, ctx);
        let head = target(ctx).max(font::line_height(ctx.theme.type_scale.copy));
        c.constrain(Size::new(wide, head + s.s2 + side + s.s2 + target(ctx)))
    }
    fn fills_width(&self) -> bool {
        true
    }
    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        let (t, p, s) = (ctx.theme, &ctx.theme.palette, ctx.theme.spacing);
        self.controls.start();
        let many = Self::many(r.width, ctx);
        let side = Self::side(r.width, ctx).min((r.height - target(ctx) * 2. - s.s4).max(1.));
        let head = target(ctx).max(font::line_height(t.type_scale.copy));
        let pixels = (side * 2.) as u32;
        let gray = p.neutral_scale.step(if t.mode == crate::ThemeMode::Dark {
            5
        } else {
            4
        });
        if self
            .disc
            .as_ref()
            .is_none_or(|d| (d.1, d.2) != (gray, pixels))
        {
            let disc = Self::paint_disc(pixels.max(1), gray, t.mode == crate::ThemeMode::Dark);
            self.disc = Some((disc, gray, pixels));
        }
        if !many {
            let gap = if ctx.compact { s.touch_gap } else { s.s1 };
            let reset = target(ctx);
            let wide = (r.width - reset - gap * 3.) / 3.;
            for i in 0..3 {
                let at = Rect::new(r.x + (wide + gap) * i as f32, r.y, wide, head);
                let name = self.words.tones[i].as_str();
                self.controls
                    .add(TAB + i, at, name, Deed::Pick(i == self.shown), true);
            }
        }
        self.wheels = [Rect::ZERO; 3];
        let room = (r.width - s.s6 * 2.) / 3.;
        let all = self.grade.all();
        for (i, tone) in all.into_iter().enumerate() {
            if !many && i != self.shown {
                continue;
            }
            let column = if many {
                Rect::new(r.x + (room + s.s6) * i as f32, r.y, room, r.height)
            } else {
                r
            };
            let x = column.center().x - side * 0.5;
            let wheel = Rect::new(x, column.y + head + s.s2, side, side);
            self.wheels[i] = wheel;
            let name = self.words.tones[i].clone();
            let deed = Deed::Turn([f64::from(tone.amount), 0., 1., 0.05], self.said(tone));
            self.controls
                .add(WHEEL + i, wheel, name.as_str(), deed, true);
            let far = side * 0.5 - s.s2;
            let a = tone.hue.to_radians();
            let o = wheel.center();
            let puck = Point::new(
                o.x + a.cos() * tone.amount * far,
                o.y - a.sin() * tone.amount * far,
            );
            let grip = around(puck, target(ctx)).intersection(&wheel);
            self.controls.grip(grip.unwrap_or(wheel));
            let at = Rect::new(x, wheel.bottom() + s.s2, side, target(ctx));
            let text = format!("{:+.0}", tone.level * 100.);
            let deed = Deed::Turn([f64::from(tone.level), -1., 1., 0.05], text);
            let words = self.words.level.replace("{}", &name);
            self.controls.add(LEVEL + i, at, words, deed, true);
            self.controls.grip(at);
            let edge = if many { x + side } else { r.right() };
            let small = target(ctx);
            let at = Rect::new(edge - small, column.y + (head - small) * 0.5, small, small);
            let words = self.words.reset.replace("{}", &name);
            let on = tone != GradeTone::default();
            self.controls.add(RESET + i, at, words, Deed::Press, on);
        }
        let nodes = self.controls.nodes();
        frame(self.id, &self.words.name, r, nodes).with_contrast(p.text, p.bg, false)
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let (t, p, s) = (ctx.theme, &ctx.theme.palette, ctx.theme.spacing);
        let size = t.type_scale.copy;
        for i in 0..3 {
            if self.controls.has(TAB + i) {
                let r = self.controls.rect(TAB + i);
                let look = self.controls.look(self.id, TAB + i, ctx);
                let round = CornerRadii::all(t.radii.control().min(r.height * 0.5));
                let on = i == self.shown;
                if on {
                    c.fill_rounded_rect(r, round, p.selected);
                    c.stroke_rounded_rect(r, round, t.border_width(), p.border_strong);
                } else if look.hover || look.press {
                    c.fill_rounded_rect(r, round, plate(look, p.surface, t));
                }
                ring(c, r, round, look, t);
                let weight = if on {
                    FontWeight::SemiBold
                } else {
                    FontWeight::Medium
                };
                let ink = if on { p.text } else { p.muted };
                line_label(c, r, &self.words.tones[i], size, weight, ink, true);
            }
            let wheel = self.wheels[i];
            if wheel.is_empty() {
                continue;
            }
            let reset = self.controls.rect(RESET + i);
            if self.controls.enabled(RESET + i) {
                let look = self.controls.look(self.id, RESET + i, ctx);
                let tool = Tool::new(RESET + i, Glyph::Icon(IconName::Undo), "", true);
                tool_face(c, reset, &tool, look, t);
            }
            if !self.controls.has(TAB) {
                let at = Rect::new(wheel.x, reset.y, reset.x - wheel.x, reset.height);
                line_label(
                    c,
                    at,
                    &self.words.tones[i],
                    size,
                    FontWeight::SemiBold,
                    p.text,
                    false,
                );
            }
            self.paint_wheel(c, i, ctx);
            let r = self.controls.rect(LEVEL + i);
            let look = self.controls.look(self.id, LEVEL + i, ctx);
            let level = self.grade.all()[i].level;
            // A way that begins in the middle.
            let (a, b) = (r.x + s.s2, r.right() - s.s2);
            let way = Rect::new(a, r.center().y - s.s0_5, b - a, s.s1);
            let round = CornerRadii::all(s.s0_5);
            c.fill_rounded_rect(way, round, p.surface_sunken);
            c.stroke_rounded_rect(way, round, t.border_width(), p.field_edge);
            let (mid, x) = (way.center().x, a + (b - a) * (level * 0.5 + 0.5));
            let part = Rect::new(mid.min(x), way.y, (x - mid).abs(), way.height);
            c.fill_rounded_rect(part, round, p.text);
            c.fill_rect(
                Rect::new(mid - 0.5, way.y - s.s1, 1., way.height + s.s2),
                p.border_strong,
            );
            knob(c, Point::new(x, r.center().y), s.s4, (look, p.text), t);
        }
    }
    fn handle_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        if let Event::KeyDown { key, .. } = *e {
            if ctx.is_focused(self.id) {
                if let Some(back) = undo_key(e) {
                    let done = if back { self.undo() } else { self.redo() };
                    return if done {
                        EventResponse::HANDLED_REPAINT
                    } else {
                        EventResponse::IGNORED
                    };
                }
                let wheel = self.controls.focused().filter(|k| *k < 3);
                if let (Some(i), Some((dx, dy))) = (wheel, arrow(key)) {
                    let tone = self.grade.all()[i];
                    let a = tone.hue.to_radians();
                    let (x, y) = (a.cos() * tone.amount, a.sin() * tone.amount);
                    self.to(i, x + dx as f32 * 0.05, y - dy as f32 * 0.05, true);
                    return EventResponse::HANDLED_REPAINT;
                }
            }
        }
        if let Event::MultiClick { pos, count: 2, .. } = *e {
            if let Some(key) = self.controls.at(pos).filter(|k| *k < RESET) {
                let before = self.pull.take().unwrap_or(self.grade);
                if key >= LEVEL {
                    self.change(key - LEVEL, |t| t.level = 0., false);
                } else {
                    self.change(key, |t| t.amount = 0., false);
                }
                self.steps.keep(before, &self.grade);
                return EventResponse::HANDLED_REPAINT;
            }
        }
        let (response, act) = self.controls.event(self.id, e, ctx);
        if let Some(act) = act {
            self.act(act, ctx);
        }
        response
    }
    craft_access!();
}
