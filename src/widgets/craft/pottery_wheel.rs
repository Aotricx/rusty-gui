use super::*;
use crate::color::Oklch;
use std::f32::consts::{PI, TAU};
use std::sync::OnceLock;

/// How many rings the wall of a pot has.
const RINGS: usize = 64;
/// The thinnest and the widest a pot can be, and the highest, in units of the wheel.
const THIN: f32 = 0.16;
const WIDE: f32 = 1.08;
const HIGH: f32 = 2.5;
/// How much clay lies on the wheel.
const CLAY: f32 = 0.62;
/// How thick the wall is.
const WALL: f32 = 0.055;
/// How far the eye looks down, as sine and cosine.
const DOWN: f32 = 0.33;
const ALONG: f32 = 0.944;

/// How a [`Pot`] begins.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PotStart {
    /// A plain lump, as wide above as below.
    #[default]
    Clay,
    /// A vase with a neck.
    Vase,
    /// A bowl.
    Bowl,
    /// A jug with a round belly.
    Belly,
}
/// A pot: its wall from the foot to the rim, its glaze and its grooves.
#[derive(Clone, Debug, PartialEq)]
pub struct Pot {
    walls: Vec<f32>,
    glaze: Vec<u8>,
    grooves: Vec<f32>,
    fired: bool,
}
impl Default for Pot {
    fn default() -> Self {
        Self::new(PotStart::Clay)
    }
}
impl Pot {
    /// A pot of wet clay.
    #[must_use]
    pub fn new(start: PotStart) -> Self {
        let wall = |i: usize| {
            let k = i as f32 / (RINGS - 1) as f32;
            match start {
                PotStart::Clay => 0.62 - 0.05 * k,
                PotStart::Vase => {
                    let belly = (-((k - 0.36) / 0.25).powi(2)).exp();
                    0.3 + 0.42 * belly + 0.2 * smooth(k, 0.8, 1.)
                }
                PotStart::Bowl => 0.4 + 0.62 * k.powf(0.62),
                PotStart::Belly => {
                    let belly = (-((k - 0.42) / 0.33).powi(2)).exp();
                    0.36 + 0.46 * belly + 0.06 * smooth(k, 0.86, 1.)
                }
            }
        };
        Self {
            walls: (0..RINGS).map(wall).collect(),
            glaze: vec![0; RINGS],
            grooves: vec![0.; RINGS],
            fired: false,
        }
    }
    /// Paints a band from `from` to `to`, where 0 is the foot and 1 the rim, with the glaze of
    /// this number, from 1 on. 0 takes it away.
    #[must_use]
    pub fn with_glaze(mut self, from: f32, to: f32, glaze: u8) -> Self {
        for (i, one) in self.glaze.iter_mut().enumerate() {
            if (from..=to).contains(&(i as f32 / (RINGS - 1) as f32)) {
                *one = glaze;
            }
        }
        self
    }
    /// Out of the oven: hard, and with the colors of its glaze.
    #[must_use]
    pub fn with_fired(mut self, fired: bool) -> Self {
        self.fired = fired;
        self
    }
    /// How far out the wall is, from the foot to the rim. The wheel has a radius of about 1.
    #[must_use]
    pub fn walls(&self) -> &[f32] {
        &self.walls
    }
    /// How high it is. Clay does not get less: a thinner pot stands higher.
    #[must_use]
    pub fn height(&self) -> f32 {
        let round: f32 = self.walls.iter().map(|r| r * r).sum::<f32>() / RINGS as f32;
        (CLAY / round.max(1e-3)).clamp(0.45, HIGH)
    }
    /// Whether it is out of the oven.
    #[must_use]
    pub fn is_fired(&self) -> bool {
        self.fired
    }
    fn wall_at(&self, k: f32) -> f32 {
        let at = k.clamp(0., 1.) * (RINGS - 1) as f32;
        let i = (at as usize).min(RINGS - 2);
        self.walls[i] + (self.walls[i + 1] - self.walls[i]) * (at - i as f32)
    }
}
fn smooth(k: f32, from: f32, to: f32) -> f32 {
    let k = ((k - from) / (to - from)).clamp(0., 1.);
    k * k * (3. - 2. * k)
}

/// What a hand does to the pot.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PotTool {
    /// Pushes the wall in or pulls it out.
    #[default]
    Shape,
    /// Takes away what is uneven.
    Smooth,
    /// Cuts a groove.
    Carve,
    /// Paints a band of glaze.
    Glaze,
}
impl PotTool {
    /// All of them.
    pub const ALL: [Self; 4] = [Self::Shape, Self::Smooth, Self::Carve, Self::Glaze];
}

/// The words of a [`PotteryWheel`], for other languages.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PotWords {
    /// The name of the pot.
    pub name: String,
    /// Shape, smooth, carve, glaze.
    pub tools: [String; 4],
    /// Back, again, new clay, turn, fire.
    pub deeds: [String; 5],
    /// A glaze. `{}` is its number.
    pub glaze: String,
    /// The glaze that takes the others away.
    pub bare: String,
    /// What the keyboard and a reader hear: `{height}` and `{width}` in percent.
    pub place: String,
}
impl Default for PotWords {
    fn default() -> Self {
        Self {
            name: "Pot on the wheel".into(),
            tools: ["Shape", "Smooth", "Carve", "Glaze"].map(Into::into),
            deeds: ["Undo", "Redo", "New clay", "Turn the wheel", "Fire it"].map(Into::into),
            glaze: "Glaze {}".into(),
            bare: "No glaze".into(),
            place: "{width} % wide at {height} % of the height".into(),
        }
    }
}

const TOOL: usize = 0;
const UNDO: usize = 10;
const REDO: usize = 11;
const NEW: usize = 12;
const SPIN: usize = 13;
const FIRE: usize = 14;
const POT: usize = 20;
const GLAZE: usize = 30;

const HAND: Glyph = Glyph::Lines(
    "M4 4C7 8 7 16 4 20M20 4C17 8 17 16 20 20M8.5 12H15.5M10.5 9.8L8.3 12L10.5 14.2M13.5 9.8L15.7 12L13.5 14.2",
);
const SPONGE: Glyph = Glyph::Lines("M3.5 15C6 9 9 19 12 13C15 7 17.5 15 20.5 10M4 20H20");
const CARVE: Glyph = Glyph::Lines("M4 20L9 15M8 12L14.5 4.5L19.5 9.5L12 16ZM4 20H12");
const BRUSH: Glyph = Glyph::Lines(
    "M19.5 4.5C14 7 10.5 10.5 9 13.5L11 15.5C14 14 17.5 10.5 19.5 4.5ZM9 13.5C5.5 13.5 6.5 18 3.5 19.5C7.5 21 11.5 19.5 11 15.5",
);
const FLAME: Glyph = Glyph::Lines(
    "M12 21.5C8 21.5 5.5 18.8 5.5 15.3C5.5 11 9 9.5 9.5 5C12.5 6.5 13.5 9 13.3 11.2C14.5 10.7 15.2 9.6 15.3 8.5C17.3 10.3 18.5 12.7 18.5 15.3C18.5 18.8 16 21.5 12 21.5Z",
);
const TURNS: Glyph = Glyph::Lines(
    "M4 14C4 11.5 7.6 9.5 12 9.5S20 11.5 20 14S16.4 18.5 12 18.5C10 18.5 8.2 18.1 6.8 17.4M9.6 15.8L6.4 17.2L7.8 20.4M12 9.5V4",
);

/// A potter's wheel: wet clay turns under a finger, gets narrow or wide where it is touched and
/// higher as it gets thinner, takes grooves and bands of glaze, and comes out of the oven shining.
///
/// The wall stays where the hand leaves it, and [`pot`](Self::pot) has it as numbers for a drawing
/// or a machine. With the arrow keys a person goes up and down the wall and pushes or pulls it.
/// The wheel can be stopped, and stands still when less motion is asked for.
///
/// ```
/// use rusty_gui::prelude::*;
/// let clay = Pot::new(PotStart::Clay);
/// let vase = Pot::new(PotStart::Vase);
/// assert!(vase.height() > clay.height(), "the same clay in a thinner wall stands higher");
/// let wheel = PotteryWheel::new(vase.with_glaze(0.7, 1., 1));
/// assert_eq!(wheel.pot().walls().len(), 64);
/// ```
pub struct PotteryWheel {
    id: WidgetId,
    pot: Pot,
    steps: Steps<Pot>,
    words: PotWords,
    glazes: Vec<Color>,
    glaze: u8,
    tool: PotTool,
    high: f32,
    spins: bool,
    turn: f32,
    /// The way through the oven.
    oven: Animated<f32>,
    controls: Controls,
    tools: Tools,
    /// The pot before the hand came, where the hand came down and where it is.
    pull: Option<(Pot, Point, Point)>,
    /// Where on the wall the keyboard is, from 0 to 1.
    ring: f32,
    changed: bool,
    field: Rect,
    picture: Option<(Rect, Arc<ImageData>)>,
    /// What the picture shows.
    drawn: Option<(Pot, f32, f32, Rect, bool, bool, f32)>,
    surface: Surface,
}
impl PotteryWheel {
    /// A wheel with this pot on it.
    #[must_use]
    pub fn new(pot: Pot) -> Self {
        let paint = |(l, c, h)| Color::from_oklch(Oklch::new(l, c, h));
        let glazes = [
            (0.42, 0.1, 250.),
            (0.62, 0.09, 190.),
            (0.52, 0.1, 150.),
            (0.93, 0.03, 90.),
            (0.74, 0.14, 72.),
            (0.45, 0.15, 24.),
            (0.26, 0.02, 270.),
        ];
        let baked = f32::from(u8::from(pot.fired));
        Self {
            id: WidgetId::next(),
            pot,
            steps: Steps::new(),
            words: PotWords::default(),
            glazes: glazes.map(paint).to_vec(),
            glaze: 1,
            tool: PotTool::Shape,
            high: 380.,
            spins: true,
            turn: 0.4,
            oven: Animated::new(baked, Pace::Slow, Easing::EaseOutCubic),
            controls: Controls::default(),
            tools: Tools::default(),
            pull: None,
            ring: 0.5,
            changed: false,
            field: Rect::ZERO,
            picture: None,
            drawn: None,
            surface: Surface::default(),
        }
    }
    /// Other glazes to choose from.
    #[must_use]
    pub fn with_glazes(mut self, glazes: impl IntoIterator<Item = Color>) -> Self {
        self.drawn = None;
        self.glazes = glazes.into_iter().take(200).collect();
        self
    }
    /// How high the field with the wheel is, 380 when nothing is said.
    #[must_use]
    pub fn with_height(mut self, height: f32) -> Self {
        self.high = height.max(160.);
        self
    }
    /// Words in another language.
    #[must_use]
    pub fn with_words(mut self, words: PotWords) -> Self {
        self.words = words;
        self
    }
    /// The pot as it is.
    #[must_use]
    pub fn pot(&self) -> &Pot {
        &self.pot
    }
    /// Puts another pot on the wheel. It is a step a person can take back.
    pub fn set_pot(&mut self, pot: Pot) {
        let before = std::mem::replace(&mut self.pot, pot);
        self.steps.keep(before, &self.pot);
        self.oven.snap_to(f32::from(u8::from(self.pot.fired)));
        self.pull = None;
    }
    /// Takes another tool.
    pub fn set_tool(&mut self, tool: PotTool) {
        self.tool = tool;
    }
    /// Turns the wheel or stops it.
    pub fn set_spinning(&mut self, on: bool) {
        self.spins = on;
    }
    /// Whether a person changed the pot since the last time.
    pub fn take_change(&mut self) -> bool {
        std::mem::take(&mut self.changed)
    }
    step_methods!(pot);

    fn restored(&mut self) {
        self.pull = None;
        self.changed = true;
        self.oven.snap_to(f32::from(u8::from(self.pot.fired)));
    }
    fn edited(&mut self, before: Pot) {
        self.changed |= self.steps.keep(before, &self.pot);
    }
    /// How many points a unit of the wheel takes, and where the middle of its plate is.
    fn eye(&self) -> (f32, Point) {
        let r = self.field;
        let k = (r.height / (HIGH * ALONG + DOWN * 3.35)).min(r.width / 2.95);
        (k, Point::new(r.center().x, r.bottom() - DOWN * 1.92 * k))
    }
    /// Which part of the height a point is at, from 0 at the foot to 1 at the rim.
    fn part(&self, y: f32) -> f32 {
        let (k, o) = self.eye();
        ((o.y - y) / (k * ALONG) / self.pot.height()).clamp(0., 1.)
    }
    /// The hand works for a moment.
    fn work(&mut self, dt: f32) {
        let Some((before, from, at)) = self.pull.clone() else {
            return;
        };
        if self.pot.fired {
            return;
        }
        let (k, o) = self.eye();
        let place = self.part(at.y);
        let out = ((at.x - o.x).abs() - (from.x - o.x).abs()) / k;
        let fast = 1. - (-dt / 90.).exp();
        match self.tool {
            PotTool::Shape => {
                for (i, wall) in self.pot.walls.iter_mut().enumerate() {
                    let far = (i as f32 / (RINGS - 1) as f32 - place) / 0.13;
                    let weight = (-far * far).exp();
                    let to = (before.walls[i] + out).clamp(THIN, WIDE);
                    *wall += (to - *wall) * weight * fast;
                }
                self.even(0.12, None);
            }
            PotTool::Smooth => self.even(0.5 * fast.max(0.1), Some(place)),
            _ => self.touch(place, fast),
        }
    }
    /// Grooves and glaze are there at the first touch.
    fn touch(&mut self, place: f32, fast: f32) {
        for i in 0..RINGS {
            let far = (i as f32 / (RINGS - 1) as f32 - place).abs();
            match self.tool {
                PotTool::Carve if far < 0.013 => {
                    let now = &mut self.pot.grooves[i];
                    *now += (1. - *now) * fast.max(0.5);
                }
                PotTool::Glaze if far < 0.035 => self.pot.glaze[i] = self.glaze,
                _ => {}
            }
        }
    }
    /// Neighbors come closer to each other, everywhere or around a place.
    fn even(&mut self, strong: f32, place: Option<f32>) {
        let was = self.pot.walls.clone();
        for i in 0..RINGS {
            let near = place.map_or(1., |p| {
                let far = (i as f32 / (RINGS - 1) as f32 - p) / 0.16;
                (-far * far).exp()
            });
            let (a, b) = (was[i.saturating_sub(1)], was[(i + 1).min(RINGS - 1)]);
            // The foot and the rim stay free, or they would shrink.
            let mean = if i == 0 || i == RINGS - 1 {
                was[i]
            } else {
                (a + b) * 0.5
            };
            self.pot.walls[i] += (mean - was[i]) * strong * near;
            if place.is_some() {
                self.pot.grooves[i] *= 1. - strong * near;
            }
        }
    }
    fn act(&mut self, act: Act, ctx: &UiContext<'_>) {
        match act {
            Act::Press(key) if key < 4 => self.tool = PotTool::ALL[key],
            Act::Press(UNDO) => {
                self.undo();
            }
            Act::Press(REDO) => {
                self.redo();
            }
            Act::Press(NEW) => {
                self.set_pot(Pot::default());
                (self.changed, self.tool) = (true, PotTool::Shape);
            }
            Act::Press(SPIN) => self.spins = !self.spins,
            Act::Press(FIRE) => {
                let before = self.pot.clone();
                self.pot.fired = !self.pot.fired;
                self.edited(before);
                if ctx.theme.motion.reduced || !self.pot.fired {
                    self.oven.snap_to(f32::from(u8::from(self.pot.fired)));
                }
            }
            Act::Press(key) if key >= GLAZE => {
                self.glaze = (key - GLAZE) as u8;
                self.tool = PotTool::Glaze;
            }
            Act::Drag(POT, at) => {
                if let Some(pull) = &mut self.pull {
                    pull.2 = at;
                } else {
                    self.ring = self.part(at.y);
                    self.pull = Some((self.pot.clone(), at, at));
                }
                let place = self.part(at.y);
                if !self.pot.fired {
                    self.touch(place, 0.5);
                }
                self.ring = place;
            }
            Act::Drop(POT) => {
                if let Some((before, ..)) = self.pull.take() {
                    self.edited(before);
                }
            }
            Act::Undo(POT) => {
                if let Some((before, ..)) = self.pull.take() {
                    self.pot = before;
                }
            }
            Act::Step(POT, by) => self.push(by as f32),
            Act::Set(POT, v) => {
                let now = self.pot.wall_at(self.ring);
                self.push((v as f32 - now) / 0.04);
            }
            _ => {}
        }
    }
    /// The keyboard pushes the wall in or out where it is, or uses the tool there.
    fn push(&mut self, by: f32) {
        if self.pot.fired {
            return;
        }
        let before = self.pot.clone();
        match self.tool {
            PotTool::Shape => {
                for (i, wall) in self.pot.walls.iter_mut().enumerate() {
                    let far = (i as f32 / (RINGS - 1) as f32 - self.ring) / 0.13;
                    *wall = (*wall + by * 0.04 * (-far * far).exp()).clamp(THIN, WIDE);
                }
            }
            PotTool::Smooth => self.even(0.5, Some(self.ring)),
            _ => self.touch(self.ring, 1.),
        }
        self.edited(before);
    }
    fn tool_list(&self) -> Vec<Tool> {
        let w = &self.words;
        let signs = [HAND, SPONGE, CARVE, BRUSH];
        let wet = !self.pot.fired;
        let mut all: Vec<Tool> = (0..4)
            .map(|i| {
                let on = self.tool == PotTool::ALL[i] && wet;
                Tool::new(TOOL + i, signs[i], &w.tools[i], wet).on(on)
            })
            .collect();
        let icon = Glyph::Icon;
        all.push(Tool::new(UNDO, icon(IconName::Undo), &w.deeds[0], self.can_undo()).apart());
        all.push(Tool::new(
            REDO,
            icon(IconName::Redo),
            &w.deeds[1],
            self.can_redo(),
        ));
        all.push(Tool::new(NEW, icon(IconName::Plus), &w.deeds[2], true));
        all.push(
            Tool::new(SPIN, TURNS, &w.deeds[3], true)
                .on(self.spins)
                .apart(),
        );
        all.push(Tool::new(FIRE, FLAME, &w.deeds[4], true).on(self.pot.fired));
        all
    }
    /// How many glazes stand beside each other, and how far apart. Rows are even.
    fn glaze_row(&self, wide: f32, ctx: &UiContext<'_>) -> (usize, f32) {
        let count = self.glazes.len() + 1;
        let gap = if ctx.compact {
            0.
        } else {
            ctx.theme.spacing.s1
        };
        let step = Self::glaze_side(ctx) + gap;
        let most = (((wide + gap) / step) as usize).max(1);
        (count.div_ceil(count.div_ceil(most)).max(1), step)
    }
    fn glazes_high(&self, wide: f32, ctx: &UiContext<'_>) -> f32 {
        let (per, _) = self.glaze_row(wide, ctx);
        Self::glaze_side(ctx) * (self.glazes.len() + 1).div_ceil(per) as f32
    }
    fn glaze_side(ctx: &UiContext<'_>) -> f32 {
        target(ctx).max(ctx.theme.spacing.s8)
    }
    /// The picture of the pot for the size it has on the screen.
    fn render(&mut self, t: &Theme) {
        let dark = t.mode == crate::ThemeMode::Dark;
        let baked = self.oven.value();
        let moves = self.spins && !t.motion.reduced;
        let same_shape = self.drawn.as_ref().is_some_and(|d| {
            d.0 == self.pot
                && d.2 == baked
                && d.3 == self.field
                && (d.4, d.5) == (dark, moves)
                && d.6 == crate::paint::fine::fine()
        });
        if same_shape && self.drawn.as_ref().is_some_and(|d| d.1 == self.turn) {
            return;
        }
        let (k, o) = self.eye();
        // Only the pot itself: the rest of the field costs nothing.
        let widest = self.pot.walls.iter().copied().fold(0., f32::max) * k + 3.;
        let top = o.y - (self.pot.height() + WALL) * k * ALONG - widest * DOWN - 3.;
        let r = Rect::new(o.x - widest, top, widest * 2., o.y + widest * DOWN - top);
        let o = Point::new(o.x - r.x, o.y - r.y);
        let glazes: Vec<[f32; 3]> = self.glazes.iter().map(|c| linear(*c)).collect();
        let look = Kiln {
            pot: &self.pot,
            glazes: &glazes,
            turn: self.turn,
            baked,
            dark,
            moves,
        };
        if !same_shape {
            look.project(r.size(), k, o, &mut self.surface);
        }
        self.picture = Some((r, look.picture(&self.surface)));
        self.drawn = Some((
            self.pot.clone(),
            self.turn,
            baked,
            self.field,
            dark,
            moves,
            crate::paint::fine::fine(),
        ));
    }
}
fn linear(c: Color) -> [f32; 3] {
    [c.r, c.g, c.b].map(|v| (f32::from(v) / 255.).powf(2.2))
}

/// What a pot looks like.
struct Kiln<'a> {
    pot: &'a Pot,
    glazes: &'a [[f32; 3]],
    turn: f32,
    baked: f32,
    dark: bool,
    /// It turns, so that nobody sees the finest pixels.
    moves: bool,
}
/// A ring of the wall: how far out, how high, which way it faces (out and up), the place on the
/// wall from 0 to 1, and whether it is the inside.
#[derive(Clone, Copy)]
struct Ring {
    r: f32,
    h: f32,
    out: f32,
    up: f32,
    place: f32,
    inner: bool,
}
// Rotation changes the glaze and grain, but not which wall the eye sees, the
// direction it faces or how the light falls on it. Keep just the visible samples.
#[derive(Default)]
struct Surface {
    width: usize,
    height: usize,
    columns: Vec<Vec<Sample>>,
}
#[derive(Clone, Copy, Default)]
struct Sample {
    offset: usize,
    angle: f32,
    h: f32,
    place: f32,
    inner: bool,
    sky: f32,
    deep: f32,
    lit: f32,
    specular: f32,
    side: f32,
    alpha: u8,
}

impl Kiln<'_> {
    fn rings(&self) -> Vec<Ring> {
        let high = self.pot.height();
        let n = 96;
        let mut line: Vec<(f32, f32, f32, bool)> = Vec::with_capacity(n * 2 + 8);
        for i in 0..=n {
            let k = i as f32 / n as f32;
            let at = k * (RINGS - 1) as f32;
            let j = (at as usize).min(RINGS - 2);
            let f = at - j as f32;
            let mix = |all: &[f32]| all[j] + (all[j + 1] - all[j]) * f;
            let groove = mix(&self.pot.grooves);
            // Fingers leave soft rings in wet clay.
            let hand = (k * high * 34.).sin() * 0.0035 * (1. - self.baked * 0.3);
            let foot = 0.02 * (1. - smooth(k, 0., 0.03));
            line.push((
                mix(&self.pot.walls) - groove * 0.022 + hand - foot,
                k * high,
                k,
                false,
            ));
        }
        let (top, rim) = (line[n], high);
        for i in 1..6 {
            let a = i as f32 / 6. * PI;
            let r = top.0 - WALL * 0.5 + a.cos() * WALL * 0.5;
            line.push((r, rim + a.sin() * WALL * 0.42, 1., false));
        }
        for i in (0..=n / 2).rev() {
            let k = i as f32 / (n / 2) as f32;
            let r = (self.pot.wall_at(k) - WALL).max(0.02);
            line.push((r, (k * high).max(WALL), k, true));
        }
        line.push((0., WALL, 0., true));
        (0..line.len())
            .map(|i| {
                let (a, b) = (line[i.saturating_sub(1)], line[(i + 1).min(line.len() - 1)]);
                let (dr, dh) = (b.0 - a.0, b.1 - a.1);
                let long = dr.hypot(dh).max(1e-5);
                let (r, h, place, inner) = line[i];
                Ring {
                    r,
                    h,
                    out: dh / long,
                    up: -dr / long,
                    place,
                    inner,
                }
            })
            .collect()
    }
    fn project(&self, size: Size, k: f32, o: Point, surface: &mut Surface) {
        // As fine as a sharp screen, up to a size that still turns smoothly.
        let most = if self.moves { 480. } else { 680. } * crate::paint::fine::fine();
        let fine = (most / size.width.max(size.height)).clamp(0.5, 2.);
        let (w, h) = (
            (size.width * fine).round().max(1.) as usize,
            (size.height * fine).round().max(1.) as usize,
        );
        let (k, o) = (k * fine, Point::new(o.x * fine, o.y * fine));
        let rings = self.rings();
        let widest = rings.iter().map(|r| r.r).fold(0., f32::max);
        surface.width = w;
        surface.height = h;
        // The wall grows a little with each pull. Reuse small columns instead
        // of repeatedly growing a several-megabyte allocation in Wasm memory.
        surface.columns.resize_with(w, Vec::new);
        for samples in &mut surface.columns {
            samples.clear();
        }
        let mut solid = vec![false; w * h];
        let mut column = vec![Sample::default(); h];
        let mut depth = vec![f32::NEG_INFINITY; h];
        let (from, to) = (
            (o.x - widest * k).floor().max(0.) as usize,
            ((o.x + widest * k).ceil() as usize + 1).min(w),
        );
        for (px, samples) in surface.columns.iter_mut().enumerate().take(to).skip(from) {
            depth.fill(f32::NEG_INFINITY);
            let x = (px as f32 + 0.5 - o.x) / k;
            let far = x.abs();
            for pair in rings.windows(2) {
                let (a, b) = (pair[0], pair[1]);
                if a.r <= far && b.r <= far {
                    continue;
                }
                // The part of the piece that reaches this column.
                let cut = |a: &Ring, b: &Ring| (far - a.r) / (b.r - a.r);
                let (s0, s1) = (
                    if a.r < far { cut(&a, &b) } else { 0. },
                    if b.r < far { 1. - cut(&b, &a) } else { 1. },
                );
                let at = |s: f32| {
                    let r = a.r + (b.r - a.r) * s;
                    ((r * r - x * x).max(0.).sqrt(), a.h + (b.h - a.h) * s, r)
                };
                let (p, q) = (at(s0), at(s1));
                for side in [1., -1.] {
                    let (z0, z1) = (p.0 * side, q.0 * side);
                    let (y0, y1) = (
                        o.y - (p.1 * ALONG - z0 * DOWN) * k,
                        o.y - (q.1 * ALONG - z1 * DOWN) * k,
                    );
                    // The far wall is hidden by the near one, except through the mouth.
                    let away = |ring: &Ring, z: f32, r: f32| {
                        ring.up * DOWN + ring.out * z / r.max(1e-3) * ALONG < -0.05
                    };
                    let hidden = away(&a, z0, p.2) && away(&b, z0, p.2);
                    if hidden && away(&a, z1, q.2) && away(&b, z1, q.2) {
                        continue;
                    }
                    let (d0, d1) = (p.1 * DOWN + z0 * ALONG, q.1 * DOWN + z1 * ALONG);
                    let (low, high) = (y0.min(y1), y0.max(y1));
                    let first = (low - 0.5).ceil().max(0.) as usize;
                    let last = ((high + 0.5).ceil().max(0.) as usize).min(h);
                    for (py, deep) in depth.iter_mut().enumerate().take(last).skip(first) {
                        let f = if (y1 - y0).abs() > 1e-4 {
                            ((py as f32 + 0.5 - y0) / (y1 - y0)).clamp(0., 1.)
                        } else {
                            0.5
                        };
                        let d = d0 + (d1 - d0) * f;
                        if d <= *deep {
                            continue;
                        }
                        let s = s0 + (s1 - s0) * f;
                        let (z, r) = (z0 + (z1 - z0) * f, p.2 + (q.2 - p.2) * f);
                        let mix = |u: f32, v: f32| u + (v - u) * s;
                        let (out, up) = (mix(a.out, b.out), mix(a.up, b.up));
                        let (cos, sin) = (x / r.max(1e-3), z / r.max(1e-3));
                        let face = [out * cos, up, out * sin];
                        // What faces away is hidden by the wall in front of it.
                        if face[1] * DOWN + face[2] * ALONG < -0.02 {
                            continue;
                        }
                        *deep = d;
                        let ring = Ring {
                            place: mix(a.place, b.place),
                            h: mix(a.h, b.h),
                            ..a
                        };
                        let offset = py * w + px;
                        solid[offset] = true;
                        column[py] = self.sample(face, &ring, around(cos, sin), offset);
                    }
                }
            }
            for (&d, &sample) in depth.iter().zip(&column) {
                if d > f32::NEG_INFINITY {
                    samples.push(sample);
                }
            }
        }
        // Pixels at the edge of the pot let some of the ground through.
        for sample in surface.columns.iter_mut().flatten() {
            let i = sample.offset;
            if i >= w && i + w < w * h && i % w != 0 && i % w + 1 < w {
                let open = [i - 1, i + 1, i - w, i + w]
                    .iter()
                    .filter(|n| !solid[**n])
                    .count();
                sample.alpha = [255, 175, 110, 70, 40][open];
            }
        }
    }
    fn sample(&self, n: [f32; 3], ring: &Ring, angle: f32, offset: usize) -> Sample {
        let light = [-0.52, 0.62, 0.585];
        let side = [0.83, 0.2, 0.52];
        let dot = |a: [f32; 3], b: [f32; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
        let main = dot(n, light).max(0.);
        let other = dot(n, side).max(0.);
        let sky = 0.5 + 0.5 * n[1];
        // The foot stands in its own shade, and the inside gets darker towards the floor.
        let foot = 0.55 + 0.45 * smooth(ring.place, 0., 0.12);
        let deep = if ring.inner {
            0.16 + 0.6 * ring.place * ring.place
        } else {
            1.
        };
        let ground = if self.dark { 0.16 } else { 0.26 };
        let lit = (ground * sky + main * 1.02 + other * 0.2) * foot * deep;
        let half = {
            let v = [light[0], light[1] + DOWN, light[2] + ALONG];
            let long = dot(v, v).sqrt();
            v.map(|x| x / long)
        };
        Sample {
            offset,
            angle,
            h: ring.h,
            place: ring.place,
            inner: ring.inner,
            sky,
            deep,
            lit,
            specular: dot(n, half),
            side: dot(n, side),
            alpha: 255,
        }
    }
    fn picture(&self, surface: &Surface) -> Arc<ImageData> {
        let (w, h) = (surface.width, surface.height);
        let mut rgba = vec![0; w * h * 4];
        let (grain, tones) = (Self::grain(), tones());
        let heat = if self.pot.fired && self.baked < 1. {
            (self.baked * PI).sin().max(0.)
        } else {
            0.
        };
        for sample in surface.columns.iter().flatten() {
            let i = sample.offset * 4;
            rgba[i..i + 3].copy_from_slice(&self.color(sample, grain, tones, heat));
            rgba[i + 3] = sample.alpha;
        }
        let empty = || ImageData::from_solid(1, 1, Color::rgba(0, 0, 0, 0));
        Arc::new(ImageData::new(w as u32, h as u32, rgba).unwrap_or_else(empty))
    }
    /// Specks and soft spots of the clay, around and up.
    fn grain() -> &'static [f32] {
        static NOISE: OnceLock<Vec<f32>> = OnceLock::new();
        NOISE.get_or_init(|| {
            let mut all = vec![0.; 128 * 64];
            for (i, v) in all.iter_mut().enumerate() {
                let n = (i as u32).wrapping_mul(2_654_435_761);
                let n = (n ^ (n >> 15)).wrapping_mul(0x2c1b_3c6d);
                *v = ((n ^ (n >> 12)) & 1023) as f32 / 1023.;
            }
            all
        })
    }
    #[inline(always)]
    fn color(&self, ring: &Sample, grain: &[f32], tones: &[u8], heat: f32) -> [u8; 3] {
        let baked = self.baked;
        // This runs for every pixel of every frame, also on a phone in a browser. So there are no
        // powers and no angles here but the ones below.
        let part = |v: f32| v - v.floor();
        let around = part(ring.angle + self.turn);
        let spot = |u: f32, v: f32| {
            let (x, y) = (part(u) * 128., part(v * 0.375) * 64.);
            let (i, j) = (x as usize % 128, y as usize % 64);
            let (fx, fy) = (smooth(part(x), 0., 1.), smooth(part(y), 0., 1.));
            let at = |i: usize, j: usize| grain[(j % 64) * 128 + i % 128];
            let (a, b) = (at(i, j), at(i + 1, j));
            let (c, d) = (at(i, j + 1), at(i + 1, j + 1));
            let (top, low) = (a + (b - a) * fx, c + (d - c) * fx);
            top + (low - top) * fy
        };
        let rough = spot(around, ring.h) - 0.5;
        let cloud = spot(around * 0.25, ring.h * 0.22) - 0.5;
        let wet = [0.235, 0.125, 0.075];
        let hard = [0.5, 0.235, 0.12];
        let bare = |i: usize| wet[i] + (hard[i] - wet[i]) * baked;
        let mut base = [bare(0), bare(1), bare(2)];
        let bare_shine = 0.34 * (1. - baked) + 0.03;
        let mut shine = bare_shine;
        let mut tight = 26.;
        // Glaze runs a little in the oven, so that its edge is never quite straight.
        let run = if baked > 0. {
            baked * (0.012 + 0.03 * cloud + 0.012 * (around * TAU * 5.).sin())
        } else {
            0.
        };
        let along = (ring.place + run).clamp(0., 1.) * (RINGS - 1) as f32;
        let at = (along as usize).min(RINGS - 2);
        // Two bands meet in a soft line between their rings.
        let next = smooth(along - at as f32, 0.3, 0.7);
        let inside = ring.inner && ring.place < 0.97;
        for (i, share) in [(at, 1. - next), (at + 1, next)] {
            let glaze = usize::from(self.pot.glaze[i]).checked_sub(1);
            let Some(tint) = glaze.and_then(|g| self.glazes.get(g)).filter(|_| !inside) else {
                continue;
            };
            for i in 0..3 {
                // Before the oven it is a pale powder.
                let pale = tint[i] * 0.35 + 0.42;
                let rich = tint[i] * (1. + cloud * 0.5);
                let bare = wet[i] + (hard[i] - wet[i]) * baked;
                base[i] += (pale + (rich - pale) * baked - bare) * share;
            }
            shine += (0.9 - bare_shine) * baked * share;
            tight += 60. * baked * share;
        }
        let groove = {
            let of = |i: usize| self.pot.grooves[i];
            of(at) + (of(at + 1) - of(at)) * (along - at as f32)
        };
        let dim = (1. - groove * 0.5) * (1. + rough * 0.16 * (1. - shine * 0.6) + cloud * 0.2);
        // Close to `near` to the power of `tight`.
        let spark = |near: f32, tight: f32| {
            let v = (1. - (1. - near) * tight / 16.).max(0.);
            let v = v * v;
            let v = v * v;
            let v = v * v;
            v * v
        };
        let (deep, sky, lit) = (ring.deep, ring.sky, ring.lit);
        let gloss = spark(ring.specular, tight) * shine * deep;
        let window = spark(ring.side, tight * 0.5) * shine * 0.22 * deep;
        let glow = [1.5, 0.42, 0.06];
        let channel = |i: usize| {
            let v = base[i] * lit * dim + gloss + window + glow[i] * heat * (0.55 + 0.45 * sky);
            tones[((v.max(0.).sqrt() * TONES) as usize).min(tones.len() - 1)]
        };
        [channel(0), channel(1), channel(2)]
    }
}
/// Steps of [`tones`] for light of one.
const TONES: f32 = 1024.;
/// How bright a pixel is for the square root of its light, up to four.
fn tones() -> &'static [u8] {
    static ALL: OnceLock<Vec<u8>> = OnceLock::new();
    ALL.get_or_init(|| {
        (0..=TONES as usize * 2)
            .map(|i| {
                let v = (i as f32 / TONES).powi(2);
                // Bright light bends instead of breaking off.
                let v = if v > 0.7 {
                    0.7 + 0.3 * (1. - (-(v - 0.7) / 0.3).exp())
                } else {
                    v
                };
                (v.powf(1. / 2.2) * 255. + 0.5) as u8
            })
            .collect()
    })
}
/// The part of a whole turn at which a point lies, from -0.5 to 0.5, closer than a speck of clay.
fn around(x: f32, y: f32) -> f32 {
    let (wide, high) = (x.abs(), y.abs());
    let k = wide.min(high) / wide.max(high).max(1e-6);
    let q = k * k;
    let a = k * (0.159_155 + q * (-0.052_1 + q * (0.026_2 - q * 0.008_2)));
    let a = if high > wide { 0.25 - a } else { a };
    let a = if x < 0. { 0.5 - a } else { a };
    if y < 0. { -a } else { a }
}
impl PotteryWheel {
    fn oval(o: Point, wide: f32, high: f32) -> Vec<Point> {
        (0..64)
            .map(|i| {
                let a = i as f32 / 64. * TAU;
                Point::new(o.x + a.cos() * wide, o.y + a.sin() * high)
            })
            .collect()
    }
    fn paint_wheel(&self, c: &mut Canvas<'_>, t: &Theme) {
        let p = &t.palette;
        let (k, o) = self.eye();
        let dark = t.mode == crate::ThemeMode::Dark;
        let step =
            |light: usize, night: usize| p.neutral_scale.step(if dark { night } else { light });
        let (far, flat) = (1.32 * k, 1.32 * k * DOWN);
        let shade = Color::BLACK;
        for i in 0..14 {
            let grow = 0.98 + i as f32 * 0.012;
            let r = Self::oval(Point::new(o.x, o.y + k * 0.19), far * grow, flat * grow);
            c.fill_polygon(&r, shade.with_alpha(if dark { 0.06 } else { 0.018 }));
        }
        // The plate has a rim that is seen from the front.
        let thick = k * 0.11;
        let mut side = Vec::with_capacity(66);
        for i in 0..=32 {
            let a = i as f32 / 32. * PI;
            side.push(Point::new(o.x + a.cos() * far, o.y + a.sin() * flat));
        }
        for i in (0..=32).rev() {
            let a = i as f32 / 32. * PI;
            side.push(Point::new(
                o.x + a.cos() * far,
                o.y + a.sin() * flat + thick,
            ));
        }
        c.fill_polygon(&side, step(8, 5));
        c.fill_polygon(&Self::oval(o, far, flat), step(6, 7));
        c.fill_polygon(&Self::oval(o, far * 0.985, flat * 0.985), step(4, 6));
        for ring in [0.9, 0.78, 0.66] {
            let mut line = Self::oval(o, far * ring, flat * ring);
            line.extend(line.first().copied());
            trace(c, &line, 1., step(6, 4).with_alpha(0.8));
        }
        // Marks that show how it turns.
        for i in 0..3 {
            let a = (self.turn + i as f32 / 3.) * TAU;
            let at = |d: f32| Point::new(o.x + a.cos() * far * d, o.y - a.sin() * flat * d);
            c.draw_line(at(0.8), at(0.93), k * 0.03, step(8, 9).with_alpha(0.75));
        }
        let foot = self.pot.walls[0];
        for i in 0..10 {
            let grow = 1.02 + i as f32 * 0.03;
            let r = Self::oval(
                Point::new(o.x + k * 0.03, o.y + k * 0.015),
                foot * k * grow,
                foot * k * DOWN * grow,
            );
            c.fill_polygon(&r, shade.with_alpha(0.055));
        }
    }
    fn paint_hand(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let (p, s) = (&ctx.theme.palette, ctx.theme.spacing);
        let (k, o) = self.eye();
        let look = self.controls.look(self.id, POT, ctx);
        let held = self.pull.is_some();
        if !(look.focus || held) || self.pot.fired {
            return;
        }
        // The ring on the wall that is touched, seen from the front.
        let r = self.pot.wall_at(self.ring) * k;
        let y = o.y - self.ring * self.pot.height() * k * ALONG;
        let line: Vec<_> = (0..=32)
            .map(|i| {
                let a = i as f32 / 32. * PI;
                Point::new(o.x + a.cos() * (r + 2.), y + a.sin() * r * DOWN)
            })
            .collect();
        let color = if held { Color::WHITE } else { p.accent };
        trace(
            c,
            &line,
            if held { 1.5 } else { 2.5 },
            color.with_alpha(if held { 0.5 } else { 1. }),
        );
        if let Some((.., at)) = &self.pull {
            for (far, a) in [(s.s5, 0.16), (s.s3, 0.3)] {
                c.fill_circle(*at, far, Color::WHITE.with_alpha(a));
            }
        }
    }
}
impl Widget for PotteryWheel {
    fn id(&self) -> WidgetId {
        self.id
    }
    fn measure(&self, c: Constraints, ctx: &UiContext<'_>) -> Size {
        let s = ctx.theme.spacing;
        let wide = c.max_width.min(s.s8 * 20.);
        let tools = Tools::height(&self.tool_list(), wide, ctx);
        c.constrain(Size::new(
            wide,
            tools + s.s2 + self.high + s.s2 + self.glazes_high(wide, ctx),
        ))
    }
    fn fills_width(&self) -> bool {
        true
    }
    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        let (p, s) = (&ctx.theme.palette, ctx.theme.spacing);
        self.controls.start();
        let list = self.tool_list();
        let tools = Rect::new(r.x, r.y, r.width, Tools::height(&list, r.width, ctx));
        let mut row = std::mem::take(&mut self.tools);
        row.lay(list, tools, &mut self.controls, ctx);
        self.tools = row;
        let side = Self::glaze_side(ctx);
        let glazes = self.glazes_high(r.width, ctx);
        let top = tools.bottom() + s.s2;
        self.field = Rect::new(
            r.x,
            top,
            r.width,
            (r.bottom() - glazes - s.s2 - top).max(1.),
        );
        self.render(ctx.theme);
        let (k, o) = self.eye();
        let widest = self.pot.walls.iter().copied().fold(0., f32::max) * k;
        let high = self.pot.height() * k * ALONG;
        let pot = Rect::new(o.x - widest, o.y - high, widest * 2., high + widest * DOWN);
        // A little beside the wall belongs to it, so that it can be pressed in from outside.
        let around = pot.inflate(s.s5).intersection(&self.field).unwrap_or(pot);
        let wall = self.pot.wall_at(self.ring);
        let text = self
            .words
            .place
            .replace("{width}", &format!("{:.0}", wall * 100.));
        let text = text.replace("{height}", &format!("{:.0}", self.ring * 100.));
        let now = [wall, THIN, WIDE, 0.04].map(f64::from);
        let name = self.words.name.as_str();
        self.controls
            .add(POT, around, name, Deed::Turn(now, text), true);
        if !self.pot.fired {
            self.controls.grip(around);
        }
        self.controls.next_row();
        let count = self.glazes.len() + 1;
        let (per, step) = self.glaze_row(r.width, ctx);
        let left = r.center().x - (step * per as f32 - (step - side)) * 0.5;
        for i in 0..count {
            let (x, y) = ((i % per) as f32 * step, (i / per) as f32 * side);
            let at = Rect::new(left + x, r.bottom() - glazes + y, side, side);
            let name = if i == 0 {
                self.words.bare.clone()
            } else {
                self.words.glaze.replace("{}", &i.to_string())
            };
            let on = self.tool == PotTool::Glaze && usize::from(self.glaze) == i;
            self.controls
                .add(GLAZE + i, at, name, Deed::Pick(on), !self.pot.fired);
        }
        let nodes = self.controls.nodes();
        frame(self.id, &self.words.name, r, nodes).with_contrast(p.text, p.bg, false)
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let (t, p, s) = (ctx.theme, &ctx.theme.palette, ctx.theme.spacing);
        self.tools.paint(c, self.id, &self.controls, ctx);
        well(c, self.field, t);
        c.push_clip(self.field.inset(Insets::all(1.)));
        self.paint_wheel(c, t);
        if let Some((r, picture)) = &self.picture {
            c.draw_shared_image(picture, *r, *r, CornerRadii::ZERO, 1.);
        }
        self.paint_hand(c, ctx);
        c.pop_clip();
        let look = self.controls.look(self.id, POT, ctx);
        ring(
            c,
            self.controls.rect(POT),
            CornerRadii::all(t.radii.md),
            look,
            t,
        );
        for i in 0..=self.glazes.len() {
            let r = self.controls.rect(GLAZE + i);
            let look = self.controls.look(self.id, GLAZE + i, ctx);
            let on = self.tool == PotTool::Glaze && usize::from(self.glaze) == i;
            let side = s.s5 + s.s1;
            let dot = middle(r, side);
            let round = CornerRadii::all(side * 0.5);
            let faint = if self.pot.fired { 0.35 } else { 1. };
            if on && !self.pot.fired {
                c.stroke_rounded_rect(dot.inflate(3.), CornerRadii::all(side), 2., p.text);
            }
            match i.checked_sub(1).and_then(|i| self.glazes.get(i)) {
                Some(color) => {
                    c.fill_rounded_rect(dot, round, color.with_alpha(faint));
                    let shine = Point::new(dot.x + side * 0.34, dot.y + side * 0.32);
                    c.fill_circle(shine, side * 0.1, Color::WHITE.with_alpha(0.6 * faint));
                }
                None => {
                    let (a, b) = (
                        Point::new(dot.x + side * 0.2, dot.bottom() - side * 0.2),
                        Point::new(dot.right() - side * 0.2, dot.y + side * 0.2),
                    );
                    c.draw_line(a, b, 1.5, p.muted.with_alpha(faint));
                }
            }
            let edge = if look.hover { p.text } else { p.border_strong };
            c.stroke_rounded_rect(dot, round, 1., edge.with_alpha(faint));
            ring(c, dot.inflate(3.), CornerRadii::all(side), look, t);
        }
    }
    fn wants_tick(&self) -> bool {
        self.spins || self.pull.is_some() || self.pot.fired && self.oven.value() < 1.
    }
    fn handle_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        const DONE: EventResponse = EventResponse::HANDLED_REPAINT;
        let still = ctx.theme.motion.reduced;
        let mut response = match *e {
            Event::Tick { dt_ms } => {
                let baking = self.pot.fired && self.oven.value() < 1.;
                if baking {
                    self.oven.set_target(1., &ctx.theme.motion);
                    // The heat may be seen for longer than a control takes to move.
                    self.oven.advance(dt_ms * 0.16, &ctx.theme.motion);
                }
                let turns = self.spins && !still;
                if turns {
                    // Out of the oven it is shown around slowly.
                    let speed = if self.pot.fired { 9000. } else { 1500. };
                    self.turn = (self.turn + dt_ms.min(100.) / speed).fract();
                }
                let held = self.pull.is_some();
                self.work(dt_ms.min(100.));
                EventResponse {
                    needs_repaint: turns || held || baking,
                    ..EventResponse::IGNORED
                }
            }
            Event::KeyDown { key, .. } if ctx.is_focused(self.id) && self.keyed(e, key) => DONE,
            _ => {
                let (response, act) = self.controls.event(self.id, e, ctx);
                if let Some(act) = act {
                    self.act(act, ctx);
                }
                response
            }
        };
        let quiet = still
            && self.pull.is_none()
            && self.oven.value() == f32::from(u8::from(self.pot.fired));
        response.request_tick |= self.wants_tick() && !quiet;
        response
    }
    craft_access!();
}
impl PotteryWheel {
    fn keyed(&mut self, e: &Event, key: Key) -> bool {
        if let Some(back) = undo_key(e) {
            return if back { self.undo() } else { self.redo() };
        }
        if self.controls.focused() != Some(POT) {
            return false;
        }
        if let Some((dx, dy)) = arrow(key) {
            if dy != 0. {
                self.ring = (self.ring - dy as f32 * 0.04).clamp(0., 1.);
            } else {
                self.push(dx as f32);
            }
            return true;
        }
        if matches!(key, Key::Enter | Key::Character(' ')) {
            self.push(0.);
            return true;
        }
        false
    }
}
