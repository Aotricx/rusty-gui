//! A lamp over a table: how bright and how warm it is, drawn as the light it gives.
use super::home_parts::{
    Act, Controls, Deed, Look, along, band, card_access, card_methods, cool, ink_on, paper, text,
    tick, warm, well,
};
use super::{GlanceCard, GlanceSize, GlanceState};
use crate::{AccessAction, font, prelude::*, scene::ImageData, widgets::draw_icon};

/// A setting with a name, such as "Reading".
#[derive(Clone, Debug, PartialEq)]
pub struct LightScene {
    /// Its name.
    pub name: String,
    /// Brightness in percent.
    pub level: f64,
    /// Color temperature in kelvin, or `None` to leave it.
    pub kelvin: Option<f64>,
}
impl LightScene {
    /// A scene with a brightness in percent.
    pub fn new(name: impl Into<String>, level: f64) -> Self {
        Self {
            name: name.into(),
            level,
            kelvin: None,
        }
    }
    /// Sets the color temperature too.
    #[must_use]
    pub fn with_kelvin(mut self, kelvin: f64) -> Self {
        self.kelvin = Some(kelvin);
        self
    }
}

/// What a person changed on a [`RoomLight`]. While a bar is dragged every step is reported, so
/// that the lamp can follow the hand.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum LightChange {
    /// Switched on or off.
    On(bool),
    /// The brightness in percent.
    Level(f64),
    /// The color temperature in kelvin.
    Kelvin(f64),
    /// Chose the scene with this index.
    Scene(usize),
}

/// The words on a [`RoomLight`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LightWords {
    /// Shown instead of the brightness while the lamp is off.
    pub off: String,
    /// Name of the switch.
    pub switch: String,
    /// Name of the first bar.
    pub level: String,
    /// Name of the second bar.
    pub warmth: String,
    /// Stands behind the color temperature.
    pub kelvin: String,
}
impl Default for LightWords {
    fn default() -> Self {
        Self {
            off: "Off".into(),
            switch: "Light".into(),
            level: "Brightness".into(),
            warmth: "Warmth".into(),
            kelvin: " K".into(),
        }
    }
}

const PICTURE: usize = 0;
const POWER: usize = 1;
const LEVEL: usize = 2;
const TITLE: usize = 3;
const DETAIL: usize = 4;
const WARMTH: usize = 5;
const SCENES: usize = 10;

/// A lamp in three sizes. The picture shows the light it gives: brighter, dimmer, warmer, cooler.
///
/// Small has a switch, Medium the brightness too, and Large the warmth and the scenes.
///
/// ```
/// use rusty_gui::{LightScene, RoomLight};
/// let mut lamp = RoomLight::new("Reading lamp", 70.)
///     .with_kelvin(2700., [2200., 6500.])
///     .with_scenes([LightScene::new("Reading", 80.).with_kelvin(3500.)]);
/// lamp.set_on(false);
/// assert!(!lamp.is_on());
/// assert_eq!(lamp.level(), 70.);
/// ```
#[derive(Debug)]
pub struct RoomLight {
    id: WidgetId,
    card: GlanceCard,
    controls: Controls,
    name: String,
    on: bool,
    level: f64,
    kelvin: Option<f64>,
    range: [f64; 2],
    scenes: Vec<LightScene>,
    words: LightWords,
    changes: Vec<LightChange>,
    before: Option<f64>,
    shine: Animated<f32>,
    hue: Animated<f32>,
    shown: bool,
    places: Places,
}
#[derive(Clone, Copy, Debug, Default)]
struct Places {
    title: Rect,
    detail: Rect,
    level: Rect,
    warmth: Rect,
    scenes: Rect,
}
impl RoomLight {
    /// A lamp that is on, `level` percent bright.
    pub fn new(name: impl Into<String>, level: f64) -> Self {
        let still = || Animated::new(0., Pace::Slow, Easing::EaseOutCubic);
        Self {
            id: WidgetId::next(),
            card: GlanceCard::new(),
            controls: Controls::default(),
            name: name.into(),
            on: true,
            level: percent(level),
            kelvin: None,
            range: [2200., 6500.],
            scenes: Vec::new(),
            words: LightWords::default(),
            changes: Vec::new(),
            before: None,
            shine: still(),
            hue: still(),
            shown: false,
            places: Places::default(),
        }
    }
    /// Whether it is on.
    #[must_use]
    pub fn with_on(mut self, on: bool) -> Self {
        self.on = on;
        self
    }
    /// The color temperature and the warmest and coolest the lamp can do. Without it the light is
    /// warm and there is no second bar.
    #[must_use]
    pub fn with_kelvin(mut self, kelvin: f64, [low, high]: [f64; 2]) -> Self {
        if low.is_finite() && high.is_finite() && high > low {
            self.range = [low, high];
        }
        self.set_kelvin(kelvin);
        self
    }
    /// Settings with a name, for a row of buttons in Large.
    #[must_use]
    pub fn with_scenes(mut self, scenes: impl IntoIterator<Item = LightScene>) -> Self {
        self.scenes = scenes.into_iter().collect();
        self
    }
    /// Other words.
    #[must_use]
    pub fn with_words(mut self, words: LightWords) -> Self {
        self.words = words;
        self
    }
    card_methods!();
    /// Whether it is on.
    #[must_use]
    pub fn is_on(&self) -> bool {
        self.on
    }
    /// The brightness in percent. A lamp that is off keeps it.
    #[must_use]
    pub fn level(&self) -> f64 {
        self.level
    }
    /// The color temperature.
    #[must_use]
    pub fn kelvin(&self) -> Option<f64> {
        self.kelvin
    }
    /// Switches it, as the device reports.
    pub fn set_on(&mut self, on: bool) {
        self.on = on;
    }
    /// The brightness the device reports. A drag that is going on wins.
    pub fn set_level(&mut self, level: f64) {
        if self.before.is_none() {
            self.level = percent(level);
        }
    }
    /// The color temperature the device reports. A drag that is going on wins.
    pub fn set_kelvin(&mut self, kelvin: f64) {
        if self.before.is_none() && kelvin.is_finite() {
            self.kelvin = Some(self.fit(kelvin));
        }
    }
    /// What a person changed since the last call, in order. Steps of one drag come as one.
    pub fn take_changes(&mut self) -> Vec<LightChange> {
        std::mem::take(&mut self.changes)
    }

    fn fit(&self, kelvin: f64) -> f64 {
        let [low, high] = self.range;
        ((kelvin / 100.).round() * 100.).clamp(low, high)
    }
    fn report(&mut self, change: LightChange) {
        use std::mem::discriminant;
        let same = |last: &&mut LightChange| discriminant(*last) == discriminant(&change);
        match self.changes.last_mut().filter(same) {
            Some(last) => *last = change,
            None => self.changes.push(change),
        }
    }
    fn dim(&mut self, level: f64) {
        let level = percent(level);
        if level != self.level || !self.on {
            self.level = level;
            // Who turns it up wants light.
            self.on = true;
            self.report(LightChange::Level(level));
        }
    }
    fn tune(&mut self, kelvin: f64) {
        let kelvin = self.fit(kelvin);
        if self.kelvin != Some(kelvin) {
            self.kelvin = Some(kelvin);
            self.report(LightChange::Kelvin(kelvin));
        }
    }
    fn act(&mut self, act: Act) {
        let [low, high] = self.range;
        let warmth = self.kelvin.unwrap_or(low);
        match act {
            Act::Press(POWER) => {
                self.on = !self.on;
                self.report(LightChange::On(self.on));
            }
            Act::Press(key) => {
                let i = key.wrapping_sub(SCENES);
                if let Some(scene) = self.scenes.get(i).cloned() {
                    self.on = true;
                    self.level = percent(scene.level);
                    if let (Some(k), true) = (scene.kelvin, self.kelvin.is_some()) {
                        self.kelvin = Some(self.fit(k));
                    }
                    self.report(LightChange::Scene(i));
                }
            }
            Act::Drag(LEVEL, pos) => {
                self.before.get_or_insert(self.level);
                self.dim(along(self.places.level, pos.x) * 99. + 1.);
            }
            Act::Drag(_, pos) => {
                self.before.get_or_insert(warmth);
                self.tune(low + along(self.places.warmth, pos.x) * (high - low));
            }
            Act::Drop(_) => self.before = None,
            Act::Undo(key) => {
                if let Some(old) = self.before.take() {
                    if key == LEVEL {
                        self.dim(old);
                    } else {
                        self.tune(old);
                    }
                }
            }
            Act::Step(LEVEL, n) => self.dim((self.level / 5.).round() * 5. + n * 5.),
            Act::Step(_, n) => self.tune(warmth + n * 100.),
            Act::End(LEVEL, most) => self.dim(if most { 100. } else { 1. }),
            Act::End(_, most) => self.tune(if most { high } else { low }),
            Act::Set(LEVEL, v) => self.dim(v),
            Act::Set(_, v) => self.tune(v),
        }
    }
    fn shine(&self) -> f32 {
        if self.on && self.card.state().has_value() {
            (self.level / 100.) as f32
        } else {
            0.
        }
    }
    fn hue(&self) -> f32 {
        let [low, high] = self.range;
        self.kelvin
            .map_or(0.12, |k| ((k - low) / (high - low)) as f32)
    }
    /// The color of the light, from candle to noon.
    fn color(&self, hue: f32, t: &Theme) -> Color {
        let color = if hue < 0.5 {
            warm(t, 0.12).mix(paper(t), hue * 2.)
        } else {
            paper(t).mix(cool(t, 0.35), (hue - 0.5) * 0.9)
        };
        self.card.state().tint(color, t)
    }
    fn say_level(&self) -> String {
        if !self.card.state().has_value() {
            "–".into()
        } else if self.on {
            format!("{:.0}%", self.level)
        } else {
            self.words.off.clone()
        }
    }
    fn say_kelvin(&self) -> Option<String> {
        self.kelvin.map(|k| format!("{k:.0}{}", self.words.kelvin))
    }
    fn detail(&self) -> String {
        match self.say_kelvin().filter(|_| self.on) {
            Some(k) => format!("{}  ·  {k}", self.say_level()),
            None => self.say_level(),
        }
    }
    fn summary(&self) -> String {
        let mut out = format!("{}, {}", self.name, self.say_level());
        if let Some(k) = self.say_kelvin().filter(|_| self.on) {
            out += &format!(", {} {k}", self.words.warmth);
        }
        if let Some(words) = self.card.state().words() {
            out += &format!(", {words}");
        }
        crate::untrusted::display_text(&out).into_owned()
    }

    fn arrange(&mut self, r: Rect, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        let (s, a) = (t.spacing, t.type_scale);
        let size = self.card.begin(r, ctx);
        let (area, inner) = (
            r.inset(Insets::all(GlanceCard::margin(t))),
            self.card.content(t),
        );
        let control = ctx.control_height();
        let disc = t.control_heights.md;
        let first = font::line_height(if size == GlanceSize::Small {
            a.copy_lg
        } else {
            a.heading
        });
        let second = font::line_height(if size == GlanceSize::Small {
            a.meta
        } else {
            a.copy
        });
        let words = first + s.s0_5 + second;
        let mut p = Places::default();
        let (picture, power, y);
        match size {
            GlanceSize::Small => {
                y = inner.bottom() - words;
                picture = Rect::new(area.x, area.y, area.width, y - s.s2 - area.y);
                power = Rect::new(inner.right() - disc, y + (words - disc) * 0.5, disc, disc);
            }
            GlanceSize::Medium => {
                let left = (area.width * 0.5).round();
                picture = Rect::new(area.x + left, area.y, area.width - left, area.height);
                y = inner.y;
                let bar = if ctx.compact {
                    control
                } else {
                    t.control_heights.lg
                };
                let width = picture.x - s.s4 - inner.x;
                p.level = Rect::new(inner.x, inner.bottom() - bar, width, bar);
                // Fingers need the room of both bars for one.
                let above = p.level.y - s.s2 - t.control_heights.sm;
                if self.kelvin.is_some() && !ctx.compact && above > y + words + s.s1 {
                    p.warmth = Rect::new(inner.x, above, width, t.control_heights.sm);
                }
                // In the corner of the picture, which leaves the left side to words and bars.
                let gap = s.s2;
                power = Rect::new(picture.right() - gap - disc, area.y + gap, disc, disc);
            }
            GlanceSize::Large => {
                let mut bottom = inner.bottom();
                let mut row = |on: bool, gap: f32| {
                    if !on {
                        return Rect::ZERO;
                    }
                    bottom -= control;
                    let row = Rect::new(inner.x, bottom, inner.width, control);
                    bottom -= gap;
                    row
                };
                let gap = if ctx.compact { s.touch_gap } else { s.s3 };
                p.scenes = row(!self.scenes.is_empty(), gap);
                p.warmth = row(self.kelvin.is_some(), s.touch_gap);
                p.level = row(true, gap);
                y = bottom - words;
                picture = Rect::new(area.x, area.y, area.width, y - s.s3 - area.y);
                power = Rect::new(inner.right() - disc, y + (words - disc) * 0.5, disc, disc);
            }
        }
        let wide = match size {
            GlanceSize::Medium => p.level.width,
            _ => power.x - s.s2 - inner.x,
        };
        p.title = Rect::new(inner.x, y, wide, first);
        p.detail = Rect::new(inner.x, y + first + s.s0_5, wide, second);
        for (key, place) in [
            (PICTURE, picture),
            (POWER, power),
            (TITLE, p.title),
            (DETAIL, p.detail),
        ] {
            self.card.part(key, place, ctx);
        }
        if !p.level.is_empty() {
            self.card.part(LEVEL, p.level, ctx);
        }
        self.places = p;

        let usable = self.usable();
        let c = &mut self.controls;
        c.start();
        let room = ((control - disc) * 0.5).max(0.);
        let name = &self.words.switch;
        c.add(
            POWER,
            power.inflate(room),
            name,
            Deed::Toggle(self.on),
            usable,
        );
        let said = format!("{:.0}%", self.level);
        let deed = Deed::Turn([self.level, 1., 100., 5.], said);
        c.add(LEVEL, p.level, &self.words.level, deed, usable);
        if let Some(k) = self.kelvin {
            let [low, high] = self.range;
            let said = format!("{k:.0}{}", self.words.kelvin);
            let deed = Deed::Turn([k, low, high, 100.], said);
            c.add(WARMTH, p.warmth, &self.words.warmth, deed, usable);
        }
        let row = if p.scenes.is_empty() {
            &[][..]
        } else {
            &self.scenes[..]
        };
        for (i, scene) in row.iter().enumerate() {
            let on = self.on
                && (scene.level - self.level).abs() < 0.5
                && (scene.kelvin.is_none() || scene.kelvin == self.kelvin);
            let place = chip(p.scenes, i, self.scenes.len(), s.touch_gap);
            c.add(SCENES + i, place, &scene.name, Deed::Toggle(on), usable);
        }
    }

    /// The room: a wall, the lamp, a table, and the light between them.
    fn paint_room(&self, c: &mut Canvas<'_>, r: Rect, t: &Theme) {
        let p = &t.palette;
        let (shine, hue) = if t.motion.reduced {
            (self.shine(), self.hue())
        } else {
            (self.shine.value(), self.hue.value())
        };
        let color = self.color(hue, t);
        let dark = t.mode == ThemeMode::Dark;
        let wall = p.neutral_scale.step(if dark { 2 } else { 4 });
        c.fill_rect(r, wall);
        let unit = r.height.min(r.width * 0.75);
        let table = r.bottom() - unit * 0.2;
        let half = unit * 0.21;
        let bulb = Point::new(r.center().x, r.y + unit * 0.4);
        let rim = bulb.y - unit * 0.015;
        // Eyes see half the power as much more than half the light.
        let strength = shine.max(0.).powf(0.6);
        if strength > 0.01 {
            let (w, h) = (96_u32, 64_u32);
            let mut rgba = Vec::with_capacity((w * h * 4) as usize);
            // White paper is warm in this light, a dark room keeps the color of the lamp.
            let core = color.mix(paper(t), if dark { 0.45 } else { 0.9 });
            for y in 0..h {
                for x in 0..w {
                    let at = Point::new(
                        r.x + (x as f32 + 0.5) / w as f32 * r.width - bulb.x,
                        r.y + (y as f32 + 0.5) / h as f32 * r.height - bulb.y,
                    );
                    let far = at.x.hypot(at.y) / unit;
                    // Below the shade the light opens like a cone with a soft edge.
                    let open = (at.y + unit * 0.05).max(0.) / (at.x.abs() + unit * 0.05);
                    let cone = smooth((open - 0.28) / 0.9);
                    let beam = cone / (1. + 2.2 * far * far);
                    let air = 0.34 / (1. + 9. * far * far);
                    let a = (beam * 0.92 + air).min(1.);
                    let near = core.mix(color, (far * 1.9).min(1.));
                    rgba.extend([near.r, near.g, near.b, (a * 255.).round() as u8]);
                }
            }
            if let Some(image) = ImageData::new(w, h, rgba) {
                let most = if dark { 0.82 } else { 1. };
                c.draw_image(&image, r, r, CornerRadii::ZERO, strength * most);
            }
        }
        // The table with a pool of light, a cup and a book.
        let wood = p.neutral_scale.step(if dark { 4 } else { 6 });
        let lit = wood.mix(color, strength * if dark { 0.55 } else { 0.5 });
        let top = Rect::new(bulb.x - unit * 0.62, table, unit * 1.24, unit * 0.045);
        let round = CornerRadii::all(top.height * 0.5);
        for leg in [-0.42, 0.42] {
            let x = bulb.x + unit * leg;
            let foot = Point::new(x + leg.signum() * unit * 0.04, r.bottom());
            c.draw_line(Point::new(x, table), foot, unit * 0.028, wood);
        }
        c.fill_rounded_rect(top, round, lit);
        let thing = p.neutral_scale.step(if dark { 6 } else { 8 });
        let side = |k: f32| thing.mix(color, strength * k);
        let book = Rect::new(
            bulb.x - unit * 0.36,
            table - unit * 0.05,
            unit * 0.3,
            unit * 0.05,
        );
        c.fill_rounded_rect(book, CornerRadii::all(unit * 0.012), side(0.35));
        let upper = Rect::new(
            book.x + unit * 0.03,
            book.y - unit * 0.04,
            unit * 0.24,
            unit * 0.04,
        );
        c.fill_rounded_rect(upper, CornerRadii::all(unit * 0.012), side(0.6));
        let cup = Point::new(bulb.x + unit * 0.24, table);
        let (w, h) = (unit * 0.055, unit * 0.1);
        let handle = Rect::new(cup.x + w * 0.4, cup.y - h * 0.82, w * 1.1, h * 0.5);
        c.stroke_rounded_rect(
            handle,
            CornerRadii::all(handle.height * 0.5),
            unit * 0.014,
            side(0.3),
        );
        let body = Rect::new(cup.x - w, cup.y - h, w * 2., h);
        let radii = CornerRadii {
            top_left: unit * 0.008,
            top_right: unit * 0.008,
            bottom_left: w * 0.7,
            bottom_right: w * 0.7,
        };
        c.fill_rounded_rect(body, radii, side(0.45));
        // The lamp last: it hangs in front.
        let metal = p.neutral_scale.step(if dark { 8 } else { 12 });
        let metal = self.card.state().tint(metal, t);
        let high = unit * 0.17;
        c.draw_line(
            Point::new(bulb.x, r.y),
            Point::new(bulb.x, rim - high),
            unit * 0.014,
            metal,
        );
        let glass = p.neutral_scale.step(if dark { 7 } else { 6 });
        let glass = glass.mix(color.mix(paper(t), 0.6), strength.sqrt());
        c.fill_circle(Point::new(bulb.x, rim), unit * 0.062, glass);
        let mut shade: Vec<Point> = (0..=32)
            .map(|i| {
                let (sin, cos) = (std::f32::consts::PI * (1. + i as f32 / 32.)).sin_cos();
                Point::new(bulb.x + cos * half, rim + sin * high)
            })
            .collect();
        shade.push(Point::new(bulb.x + half, rim + unit * 0.012));
        shade.push(Point::new(bulb.x - half, rim + unit * 0.012));
        c.fill_polygon(&shade, metal);
        let neck = Rect::new(
            bulb.x - unit * 0.03,
            rim - high - unit * 0.035,
            unit * 0.06,
            unit * 0.06,
        );
        c.fill_rounded_rect(neck, CornerRadii::all(unit * 0.012), metal);
        // The light catches the edge of the shade.
        c.draw_line(
            Point::new(bulb.x - half * 0.96, rim + unit * 0.012),
            Point::new(bulb.x + half * 0.96, rim + unit * 0.012),
            unit * 0.012,
            metal.mix(color, strength * 0.9),
        );
    }
    fn paint_level(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>, seen: f32) {
        let r = self.card.drawn(LEVEL);
        if self.places.level.is_empty() {
            return;
        }
        let t = ctx.theme;
        let (p, s) = (&t.palette, t.spacing);
        let look = self.controls.look(self.id, LEVEL, ctx);
        let corner = t.radii.control().max(t.radii.lg).min(r.height * 0.5);
        let round = CornerRadii::all(corner);
        c.fill_rounded_rect(r, round, well(t).with_alpha(seen));
        let shine = if t.motion.reduced {
            self.shine()
        } else {
            self.shine.value()
        };
        let color = self.color(self.hue(), t);
        let ground = p
            .surface
            .mix(color, if t.mode == ThemeMode::Dark { 0.9 } else { 0.8 });
        let end = r.height * 0.5;
        let reach = end + (r.width - end * 2.) * ((shine * 100. - 1.) / 99.).max(0.);
        let on = self.shine() > 0.;
        if on {
            let fill = Rect::new(r.x, r.y, (reach + s.s1_5).min(r.width), r.height);
            let mut radii = round;
            // The end is soft and becomes round where the bar does.
            let left = (r.width - fill.width).clamp(0., corner);
            let soft = corner - left.min(corner - t.radii.xs);
            (radii.top_right, radii.bottom_right) = (soft, soft);
            c.fill_rounded_rect(fill, radii, ground.with_alpha(seen));
        }
        if on {
            grip(c, r, reach, ink_on(ground, t).with_alpha(seen), t);
        }
        if look.focus {
            c.draw_focus_ring(r, round, t.focus_width, t.focus_offset, p.focus);
        }
        let side = s.s4;
        let sun = Rect::new(r.x + s.s2 + s.s0_5, r.center().y - side * 0.5, side, side);
        if reach > sun.right() - r.x + s.s1_5 || !on {
            let ink = if on { ink_on(ground, t) } else { p.muted };
            draw_icon(
                c,
                sun,
                IconName::Sun,
                t.input_border_width(),
                ink.with_alpha(seen),
            );
        }
        if self.card.size() == GlanceSize::Large && reach < r.width * 0.78 {
            let font = (t.type_scale.copy, FontWeight::Medium);
            let place = r.inset(Insets::symmetric(s.s3, 0.));
            text(
                c,
                place,
                &self.say_level(),
                font,
                p.muted.with_alpha(seen),
                1.,
            );
        }
    }
    fn paint_warmth(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>, seen: f32) {
        let r = self.places.warmth;
        if r.is_empty() {
            return;
        }
        let t = ctx.theme;
        let p = &t.palette;
        let look = self.controls.look(self.id, WARMTH, ctx);
        let corner = t.radii.control().max(t.radii.lg).min(r.height * 0.5);
        let round = CornerRadii::all(corner);
        // One picture of the whole range, so that the round corners cut it.
        let (w, h) = (64_u32, 1_u32);
        let end = r.height * 0.5 / r.width;
        let rgba: Vec<u8> = (0..w)
            .flat_map(|x| {
                let part = ((x as f32 + 0.5) / w as f32 - end) / (1. - end * 2.);
                let color = p.surface.mix(self.color(part.clamp(0., 1.), t), 0.86);
                [color.r, color.g, color.b, 255]
            })
            .collect();
        if let Some(image) = ImageData::new(w, h, rgba) {
            c.draw_image(&image, r, r, round, seen);
        }
        if t.mode == ThemeMode::Light {
            c.stroke_rounded_rect(r, round, t.border_width(), p.border_subtle.with_alpha(seen));
        }
        let hue = if t.motion.reduced {
            self.hue()
        } else {
            self.hue.value()
        };
        let reach = r.height * 0.5 + (r.width - r.height) * hue;
        let ground = p.surface.mix(self.color(hue, t), 0.86);
        grip(c, r, reach, ink_on(ground, t).with_alpha(seen), t);
        if look.focus {
            c.draw_focus_ring(r, round, t.focus_width, t.focus_offset, p.focus);
        }
    }
    fn paint_scenes(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>, seen: f32) {
        let t = ctx.theme;
        let p = &t.palette;
        if self.places.scenes.is_empty() {
            return;
        }
        let dark = t.mode == ThemeMode::Dark;
        let much = if dark { 0.26 } else { 0.5 };
        let chosen = p.surface.mix(self.color(self.hue(), t), much);
        for (i, scene) in self.scenes.iter().enumerate() {
            let r = self.controls.rect(SCENES + i);
            let look = self.controls.look(self.id, SCENES + i, ctx);
            let on = self.controls.is_on(SCENES + i);
            let round = CornerRadii::all(t.radii.control().min(r.height * 0.5));
            let fill = match look {
                Look { press: true, .. } => p.press,
                Look { hover: true, .. } => p.hover,
                _ if on => chosen,
                _ => well(t),
            };
            c.fill_rounded_rect(r, round, fill.with_alpha(seen));
            if look.focus {
                c.draw_focus_ring(r, round, t.focus_width, t.focus_offset, p.focus);
            }
            let ink = match (self.usable(), on) {
                (false, _) => p.muted,
                (_, true) => ink_on(chosen, t),
                _ => p.text,
            };
            // Not by its color alone.
            let weight = if on {
                FontWeight::SemiBold
            } else {
                FontWeight::Medium
            };
            let font = (t.type_scale.copy, weight);
            let place = r.inset(Insets::symmetric(t.spacing.s1, 0.));
            text(c, place, &scene.name, font, ink.with_alpha(seen), 0.5);
        }
    }
}
fn percent(level: f64) -> f64 {
    if level.is_finite() {
        level.round().clamp(1., 100.)
    } else {
        1.
    }
}
fn smooth(t: f32) -> f32 {
    let t = t.clamp(0., 1.);
    t * t * (3. - 2. * t)
}
fn chip(r: Rect, i: usize, count: usize, gap: f32) -> Rect {
    let width = (r.width + gap) / count.max(1) as f32;
    let x = (r.x + width * i as f32).round();
    let end = (r.x + width * (i + 1) as f32 - gap).round();
    Rect::new(x, r.y, (end - x).max(0.), r.height)
}
/// The handle of a bar.
fn grip(c: &mut Canvas<'_>, r: Rect, at: f32, ink: Color, t: &Theme) {
    let high = r.height * 0.5;
    let wide = t.spacing.s0_5 * 1.5;
    let line = Rect::new(r.x + at - wide * 0.5, r.center().y - high * 0.5, wide, high);
    c.fill_rounded_rect(line, CornerRadii::all(t.spacing.s0_5), ink);
}

impl Widget for RoomLight {
    fn id(&self) -> WidgetId {
        self.id
    }
    fn measure(&self, c: Constraints, _: &UiContext<'_>) -> Size {
        self.card.measure(c)
    }
    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        if !std::mem::replace(&mut self.shown, true) {
            self.shine.snap_to(self.shine());
            self.hue.snap_to(self.hue());
        }
        self.arrange(r, ctx);
        let p = &ctx.theme.palette;
        let name = self.summary();
        LayoutNode::new(self.id, &name, WidgetRole::Surface, r)
            .with_semantics(Semantics::new(AccessRole::Group).named(&name))
            .with_contrast(p.muted, p.surface, false)
            .with_children(self.controls.nodes())
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        let (p, a) = (&t.palette, t.type_scale);
        let small = self.card.size() == GlanceSize::Small;
        let seen = self.seen(t);
        self.card.paint_card(c, t);
        let picture = self.card.drawn(PICTURE);
        self.card
            .paint_picture(c, picture, None, t, |c, r| self.paint_room(c, r, t));
        let (title, detail) = (self.card.drawn(TITLE), self.card.drawn(DETAIL));
        // In Small the brightness is what one looks for.
        let (first, second) = if small {
            (self.say_level(), self.name.clone())
        } else {
            (self.name.clone(), self.detail())
        };
        let font = (
            if small { a.copy_lg } else { a.heading },
            FontWeight::SemiBold,
        );
        let ink = if small {
            self.card.state().ink(t)
        } else {
            p.text
        };
        text(c, title, &first, font, ink, 0.);
        let size = if small { a.meta } else { a.copy };
        self.card.paint_detail(c, detail, &second, size, p.muted, t);
        let look = self.controls.look(self.id, POWER, ctx);
        let r = self.card.drawn(POWER);
        let on = self.on && self.usable();
        let tone = on.then(|| p.surface.mix(self.color(self.hue(), t), 0.9));
        power(c, r, look, tone, self.usable(), t);
        self.paint_level(c, ctx, seen);
        self.paint_warmth(c, ctx, seen);
        self.paint_scenes(c, ctx, seen);
    }
    fn wants_tick(&self) -> bool {
        self.card.is_moving()
            || self.shine.value() != self.shine()
            || self.hue.value() != self.hue()
    }
    fn handle_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        let (mut response, act) = self.controls.event(self.id, e, ctx);
        if let Some(act) = act {
            self.act(act);
        }
        if let Event::Tick { dt_ms } = e {
            response.needs_repaint |= self.card.advance(*dt_ms, &ctx.theme.motion);
        }
        let (shine, hue) = (self.shine(), self.hue());
        if self.before.is_some() {
            self.shine.snap_to(shine);
            self.hue.snap_to(hue);
        }
        response = response
            .merge(tick(&mut self.shine, shine, e, ctx.theme))
            .merge(tick(&mut self.hue, hue, e, ctx.theme));
        response.request_tick |= self.card.is_moving();
        response
    }
    card_access!();
}

/// A round switch with the sign for power. On, it is filled with `tone`.
fn power(c: &mut Canvas<'_>, r: Rect, look: Look, tone: Option<Color>, usable: bool, t: &Theme) {
    let p = &t.palette;
    let round = CornerRadii::all(r.height * 0.5);
    let fill = match (tone, look) {
        (Some(tone), Look { hover: true, .. }) => tone.mix(ink_on(tone, t), 0.12),
        (Some(tone), _) => tone,
        (_, Look { press: true, .. }) => p.press,
        (_, Look { hover: true, .. }) => p.hover,
        _ => p.surface,
    };
    c.draw_elevation_shadow(r, round, 1, t.mode);
    c.fill_rounded_rect(r, round, fill);
    if tone.is_none() {
        c.stroke_rounded_rect(r, round, t.border_width(), p.border);
    }
    if look.focus {
        c.draw_focus_ring(r, round, t.focus_width, t.focus_offset, p.focus);
    }
    let ink = match (tone, usable) {
        (Some(tone), _) => ink_on(tone, t),
        (_, true) => p.text,
        _ => p.muted,
    };
    let (o, w) = (r.center(), t.input_border_width() * 1.15);
    let radius = r.height * 0.2;
    band(c, o, radius, w, [0.11, 0.89], ink);
    c.draw_line(
        Point::new(o.x, o.y - radius * 1.25),
        Point::new(o.x, o.y - radius * 0.1),
        w,
        ink,
    );
}
