//! A spirit level: a bubble under round glass, and one tube for each direction.
use super::daily_parts::{around, sound};
use super::home_parts::{
    Act, Controls, Deed, PICTURE, Story, Told, Wants, card_access, card_methods, tick, word_button,
};
use super::live_parts::{
    Beat, Tones, button_room, eases, is_small, live_card, paint_news, title_button,
};
use super::time_parts::fade;
use super::{GlanceCard, GlanceSize, GlanceState};
use crate::{AccessAction, prelude::*};

/// The words of a [`SpiritLevel`].
#[derive(Clone, Debug)]
pub struct LevelWords {
    /// While the surface is level.
    pub level: String,
    /// Which side is too low: right, left, near, and far.
    pub low: [String; 4],
    /// Below the two values: from side to side, and from front to back.
    pub ways: [String; 2],
    /// The button: take this as zero, and forget it.
    pub zero: [String; 2],
}
impl Default for LevelWords {
    fn default() -> Self {
        Self {
            level: "Level".into(),
            low: [
                "Right side low",
                "Left side low",
                "Near side low",
                "Far side low",
            ]
            .map(Into::into),
            ways: ["Side to side", "Front to back"].map(Into::into),
            zero: ["Set zero", "Reset"].map(Into::into),
        }
    }
}

/// A spirit level for a device that knows how it lies. The app says the tilt in degrees; the
/// bubble floats to the higher side.
///
/// ```
/// use rusty_gui::SpiritLevel;
/// let mut level = SpiritLevel::new("Shelf").with_tolerance(0.3);
/// level.set_tilt([0.1, -0.2]);
/// assert!(level.is_level());
/// if level.take_level() {
///     // It has just come to rest: a short tap for the hand.
/// }
/// ```
#[derive(Debug)]
pub struct SpiritLevel {
    id: WidgetId,
    card: GlanceCard,
    controls: Controls,
    beat: Beat,
    /// The bubble on its way, and the light of a level surface.
    ease: [Animated<f32>; Self::EASES],
    name: String,
    tilt: [f32; 2],
    zero: Option<[f32; 2]>,
    tolerance: f32,
    reached: bool,
    words: LevelWords,
    places: Story,
}
const ZERO: usize = 10;
/// Degrees at which the bubble touches the glass.
const FAR: f32 = 8.;

impl SpiritLevel {
    const EASES: usize = 3;
    /// A level surface.
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            id: WidgetId::next(),
            card: GlanceCard::new(),
            controls: Controls::default(),
            beat: Beat::default(),
            ease: eases(),
            name: name.into(),
            tilt: [0.; 2],
            zero: None,
            tolerance: 0.5,
            reached: false,
            words: LevelWords::default(),
            places: Story::default(),
        }
    }
    /// Degrees: the right side lower is above 0, and so is the near side.
    #[must_use]
    pub fn with_tilt(mut self, tilt: [f32; 2]) -> Self {
        self.set_tilt(tilt);
        self.reached = false;
        self
    }
    /// How many degrees still count as level.
    #[must_use]
    pub fn with_tolerance(mut self, degrees: f32) -> Self {
        self.tolerance = sound(degrees, 0.5).max(0.05);
        self
    }
    /// Other words.
    #[must_use]
    pub fn with_words(mut self, words: LevelWords) -> Self {
        self.words = words;
        self
    }
    /// How the device lies now, see [`Self::with_tilt`].
    pub fn set_tilt(&mut self, tilt: [f32; 2]) {
        let was = self.is_level();
        self.tilt = tilt.map(|v| sound(v, 0.).clamp(-180., 180.));
        self.reached = self.is_level() && (self.reached || !was);
    }
    /// The tilt against the zero that a person set.
    #[must_use]
    pub fn tilt(&self) -> [f32; 2] {
        let zero = self.zero.unwrap_or_default();
        [self.tilt[0] - zero[0], self.tilt[1] - zero[1]]
    }
    /// Whether both directions are within the tolerance.
    #[must_use]
    pub fn is_level(&self) -> bool {
        self.tilt().iter().all(|v| v.abs() <= self.tolerance)
    }
    /// Takes the way it lies now as zero, or goes back to the true one.
    pub fn set_zero(&mut self, on: bool) {
        self.zero = on.then_some(self.tilt);
    }
    /// Whether it became level since the last call.
    pub fn take_level(&mut self) -> bool {
        std::mem::take(&mut self.reached)
    }
    card_methods!();

    fn known(&self) -> bool {
        self.card.state().has_value()
    }
    fn aims(&self) -> [f32; Self::EASES] {
        let [x, y] = self.tilt();
        [x, y, f32::from(self.is_level() && self.known())]
    }
    fn runs(&self) -> Option<f32> {
        None
    }
    fn pass(&mut self, _: f32) {}
    fn aloud(&self) -> String {
        if self.is_level() && self.known() {
            self.words.level.clone()
        } else {
            String::new()
        }
    }
    fn act(&mut self, act: Act) {
        if let Act::Press(_) = act {
            self.set_zero(self.zero.is_none());
        }
    }
    fn degrees(v: f32) -> String {
        format!("{:.1}°", (v.abs() * 10.).round() / 10.)
    }
    fn value(&self) -> String {
        let [x, y] = self.tilt();
        match () {
            () if !self.known() => "–".into(),
            () if self.is_level() => self.words.level.clone(),
            () => Self::degrees(x.hypot(y)),
        }
    }
    /// The side that is lowest against its goal.
    fn low(&self) -> &str {
        let [x, y] = self.tilt();
        let i = match () {
            () if !self.known() || self.is_level() => return "",
            () if x.abs() >= y.abs() => usize::from(x < 0.),
            () => 2 + usize::from(y < 0.),
        };
        &self.words.low[i]
    }
    fn summary(&self) -> String {
        super::spoken([self.name.as_str(), &self.value(), self.low()])
    }

    fn arrange(&mut self, r: Rect, ctx: &UiContext<'_>) {
        self.places = Story::arrange(&mut self.card, r, ctx, Wants::default());
        self.controls.start();
        self.places.button = Rect::ZERO;
        if self.card.size() == GlanceSize::Large {
            let words = &self.words.zero[usize::from(self.zero.is_some())];
            self.places.button = title_button(&self.places, words, ctx.theme);
            let room = button_room(&self.places, ctx);
            self.controls
                .add(ZERO, room, words, Deed::Press, self.usable());
        }
    }
    fn paint_parts(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>, seen: f32) {
        let t = ctx.theme;
        self.paint_glass(c, self.card.drawn(PICTURE), t);
        let [x, y] = self.tilt().map(Self::degrees);
        let mut told = Told {
            name: self.name.clone(),
            value: self.value(),
            short: self.name.clone(),
            more: String::new(),
            detail: match self.low() {
                "" => self.value(),
                low => format!("{}  ·  {low}", self.value()),
            },
        };
        paint_news(
            c,
            &self.card,
            &self.places,
            (&mut told, self.low()),
            t,
            seen,
        );
        if self.known() {
            let [side, front] = &self.words.ways;
            let facts = [(x, side.as_str()), (y, front.as_str())];
            self.places.paint_facts(c, &self.card, &facts, t, seen);
        }
        if self.controls.has(ZERO) {
            let look = self.controls.look(self.id, ZERO, ctx);
            let words = &self.words.zero[usize::from(self.zero.is_some())];
            let can = self.controls.enabled(ZERO);
            word_button(
                c,
                self.places.button,
                (None, words),
                (look, None),
                can,
                t,
                seen,
            );
        }
    }

    /// The colors of the liquid from its lit to its dark side.
    fn liquid(ink: &Tones<'_>, level: f32) -> [Color; 2] {
        let off = [ink.of(3, [0.9, 0.84], 0.17), ink.of(3, [0.78, 0.66], 0.15)];
        let on = [ink.of(5, [0.86, 0.82], 0.2), ink.of(5, [0.7, 0.6], 0.17)];
        [off[0].mix(on[0], level), off[1].mix(on[1], level)]
    }
    fn paint_glass(&self, c: &mut Canvas<'_>, r: Rect, t: &Theme) {
        let s = t.spacing;
        let ink = Tones::new(t, &self.card);
        let (small, large) = (is_small(&self.card), self.card.size() == GlanceSize::Large);
        let [x, y, level] = self.now();
        let pull = [x, y].map(|v| -v / FAR);
        // Two tubes beside the round glass, when there is room for them.
        let tube = if small { 0. } else { (r.height * 0.13).round() };
        let gap = if large { s.s4 } else { s.s3 };
        let edge = if small { s.s0_5 } else { s.s2 };
        let side = r.height - edge * 2. - if small { 0. } else { tube + gap };
        let whole = if small { side } else { side + gap + tube };
        let left = r.x + (r.width - whole) * 0.5;
        let vial = Rect::new(left, r.y + edge, side, side);
        self.paint_vial(c, vial, pull, level, &ink, t);
        if small {
            return;
        }
        let across = Rect::new(vial.x, vial.bottom() + gap, side, tube);
        self.paint_tube(c, across, true, pull[0], level, &ink);
        let along = Rect::new(vial.right() + gap, vial.y, tube, side);
        self.paint_tube(c, along, false, pull[1], level, &ink);
    }
    fn paint_vial(
        &self,
        c: &mut Canvas<'_>,
        r: Rect,
        pull: [f32; 2],
        level: f32,
        ink: &Tones<'_>,
        t: &Theme,
    ) {
        let (o, reach) = (r.center(), r.width * 0.5);
        let round = |r: Rect| CornerRadii::all(r.width * 0.5);
        c.draw_elevation_shadow(r, round(r), 2, t.mode);
        // A ring of brushed metal, then the liquid.
        let rim = reach * 0.1;
        fade(
            c,
            r,
            reach,
            &[
                (0., ink.steel(1.)),
                (0.5, ink.steel(0.62)),
                (1., ink.steel(0.3)),
            ],
        );
        let glass = around(o, (reach - rim) * 2.);
        fade(
            c,
            glass,
            reach - rim,
            &[(0., ink.steel(0.15)), (1., ink.steel(0.7))],
        );
        let pool = around(o, (reach - rim - 1.5) * 2.);
        let [lit, deep] = Self::liquid(ink, level);
        fade(
            c,
            pool,
            pool.width * 0.5,
            &[(0., deep), (0.45, lit), (1., lit.mix(deep, 0.35))],
        );
        let free = pool.width * 0.5;
        let bubble = free * 0.27;
        let line = ink.night().with_alpha(0.62);
        // Marks: a ring that the bubble fits in, and a wider one.
        for (k, width) in [(bubble + 3., 1.6), (free * 0.64, 1.)] {
            let ring = around(o, k * 2.);
            c.stroke_rounded_rect(ring, round(ring), width, line);
        }
        for (dx, dy) in [(1., 0.), (-1., 0.), (0., 1.), (0., -1.)] {
            let at = |k: f32| Point::new(o.x + dx * free * k, o.y + dy * free * k);
            c.draw_line(at(0.7), at(0.94), 1., line);
        }
        // The bubble stays inside the glass, whatever the tilt.
        let [px, py] = if self.known() { pull } else { [0.; 2] };
        let long = px.hypot(py);
        let most = free - bubble - 2.;
        let k = if long > 1. { most / long } else { most };
        let at = Point::new(o.x + px * k, o.y + py * k);
        Self::paint_bubble(c, around(at, bubble * 2.), lit, ink);
        // Light on the glass.
        let shine = ink.white();
        let mut arc = Vec::new();
        for i in 0..=20 {
            let turn = -0.17 + 0.2 * i as f32 / 20.;
            arc.push(super::home_parts::on_ring(o, free * 0.9, turn));
        }
        for i in (0..=20).rev() {
            let k = i as f32 / 20.;
            let thin = free * (0.9 - 0.1 * (k * (1. - k) * 4.));
            arc.push(super::home_parts::on_ring(o, thin, -0.17 + 0.2 * k));
        }
        c.fill_polygon(&arc, shine.with_alpha(0.55));
    }
    fn paint_bubble(c: &mut Canvas<'_>, r: Rect, lit: Color, ink: &Tones<'_>) {
        let corner = r.width.min(r.height) * 0.5;
        let (white, night) = (ink.white(), ink.night());
        let edge = lit.mix(night, 0.42);
        fade(c, r, corner, &[(0., edge), (1., lit.mix(night, 0.2))]);
        let inner = r.inset(Insets::all(1.4));
        let stops = [
            (0., lit.mix(white, 0.42)),
            (0.5, lit.mix(white, 0.6)),
            (1., lit.mix(white, 0.9)),
        ];
        fade(c, inner, corner - 1.4, &stops);
        let side = corner * 0.5;
        let spot = Rect::new(r.x + corner * 0.5, r.y + corner * 0.38, side, side * 0.72);
        c.fill_rounded_rect(spot, CornerRadii::all(side * 0.36), white.with_alpha(0.95));
    }
    fn paint_tube(
        &self,
        c: &mut Canvas<'_>,
        r: Rect,
        lies: bool,
        pull: f32,
        level: f32,
        ink: &Tones<'_>,
    ) {
        let corner = r.width.min(r.height) * 0.5;
        fade(
            c,
            r,
            corner,
            &[(0., ink.steel(0.35)), (1., ink.steel(0.85))],
        );
        let pool = r.inset(Insets::all(2.));
        let [lit, deep] = Self::liquid(ink, level);
        fade(
            c,
            pool,
            corner - 2.,
            &[(0., deep), (0.5, lit), (1., lit.mix(deep, 0.4))],
        );
        let long = r.width.max(r.height);
        let (high, wide) = (corner * 2. - 7., long * 0.2);
        let free = (long - wide) * 0.5 - 4.;
        let pull = if self.known() {
            pull.clamp(-1., 1.)
        } else {
            0.
        };
        let shift = pull * free;
        let o = r.center();
        let bubble = if lies {
            Rect::new(o.x + shift - wide * 0.5, o.y - high * 0.5, wide, high)
        } else {
            Rect::new(o.x - high * 0.5, o.y + shift - wide * 0.5, high, wide)
        };
        Self::paint_bubble(c, bubble, lit, ink);
        let line = ink.night().with_alpha(0.62);
        for side in [-1., 1.] {
            let at = side * (wide * 0.5 + 3.);
            let mark = if lies {
                Rect::new(o.x + at - 0.75, pool.y, 1.5, pool.height)
            } else {
                Rect::new(pool.x, o.y + at - 0.75, pool.width, 1.5)
            };
            c.fill_rect(mark, line);
        }
    }
}
live_card!(SpiritLevel);
