//! Agent presence orb driven by a conversational state and by sound.
mod shade;
mod state;

use super::kit::ink_on;
use crate::{
    AccessRole, Canvas, Color, Constraints, CornerRadii, Event, EventResponse, FontWeight,
    LayoutNode, LivePoliteness, Point, Rect, Semantics, Size, Theme, UiContext, Widget, WidgetId,
    WidgetRole, font,
    media::Spectrum,
    overlay::is_visible,
    scene::ImageData,
    widgets::{IconName, data_viz::arc, draw_icon, label},
};
use shade::{Ball, DROP_ROOM, Reel};
use state::{Colors, Look, colors, glide};
pub use state::{OrbState, OrbTint};
use std::{cell::RefCell, f32::consts::TAU, sync::Arc, time::Duration};

/// How many parts of the sound an orb tells apart.
const BANDS: usize = Spectrum::BANDS;
/// A calm orb is drawn this often.
const CALM_FRAME_MS: f32 = 1000. / 30.;
/// One breath.
const BREATH_MS: f32 = 4_200.;
/// How long an idle orb breathes before it rests.
const REST_AFTER: Duration = Duration::from_secs(12);

/// Orb diameter in token multiples, with the light around the ball.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum OrbSize {
    /// 32 logical pixels, beside a line of text.
    Xs,
    /// 48 logical pixels.
    Sm,
    /// 96 logical pixels.
    #[default]
    Md,
    /// 160 logical pixels.
    Lg,
    /// 240 logical pixels.
    Xl,
    /// As large as the place it is given, up to a whole screen.
    Fill,
}
impl OrbSize {
    fn diameter(self, t: &Theme) -> f32 {
        t.spacing.s8
            * match self {
                Self::Xs => 1.,
                Self::Sm => 1.5,
                Self::Md => 3.,
                Self::Lg => 5.,
                Self::Xl => 7.5,
                Self::Fill => f32::INFINITY,
            }
    }
}

/// What an orb is made of.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum OrbStyle {
    /// A glass ball with folds of colored silk drifting inside.
    #[default]
    Silk,
    /// A drop whose outline follows the sound.
    Liquid,
    /// Threads of light wound into a ring.
    Threads,
    /// A ball of small points that the sound pushes apart.
    Dust,
}
impl OrbStyle {
    /// Every style.
    pub const ALL: [Self; 4] = [Self::Silk, Self::Liquid, Self::Threads, Self::Dust];
    /// A name for a menu.
    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Self::Silk => "Silk",
            Self::Liquid => "Liquid",
            Self::Threads => "Threads",
            Self::Dust => "Dust",
        }
    }
}

/// The pictures of the last frame and what they were made for.
#[derive(Debug, Default)]
struct Studio {
    ball: Reel,
    ground: Reel,
    glow: Reel,
    made: Option<(Key, Pictures)>,
}
#[derive(Debug, Clone)]
struct Pictures {
    /// The style's own ball. Points need none.
    ball: Option<Arc<ImageData>>,
    /// A full ball below a sign, for the styles that can be looked through.
    ground: Option<Arc<ImageData>>,
    glow: Arc<ImageData>,
}
#[derive(Debug, Clone, Copy, PartialEq)]
struct Key {
    frame: u64,
    side: u32,
    detail: u32,
    reach: f32,
    colors: Colors,
    shine: bool,
}

/// A living ball of light that shows what an agent is doing.
///
/// Give it a state, and the sound of whoever speaks: a level with [`Self::set_level`], single
/// bands with [`Self::set_bands`], or both from samples with [`Self::hear`]. Any state glides
/// into any other.
///
/// Every state has its own movement and shape, offline, muted and failed also a sign, and the
/// caption names it, so nothing depends on color. With reduced motion each state is one still
/// picture with its sign. An idle orb breathes for twelve seconds and then rests; at rest, still
/// or scrolled out of sight it asks for no frames.
///
/// ```
/// use rusty_gui::{Orb, OrbSize, OrbState, OrbStyle, media::Spectrum};
/// let mut orb = Orb::new().with_size(OrbSize::Xl).with_style(OrbStyle::Liquid);
/// orb.set_state(OrbState::Speaking);
/// // For every block of sound that is played:
/// let mut sound = Spectrum::new(48_000);
/// sound.push(&[0.2; 480]);
/// orb.hear(&sound);
/// ```
#[derive(Debug)]
pub struct Orb {
    id: WidgetId,
    bounds: Rect,
    state: OrbState,
    size: OrbSize,
    style: OrbStyle,
    tint: OrbTint,
    rest_after: Option<Duration>,
    level: f32,
    bands: Option<[f32; BANDS]>,
    shown: f32,
    shown_bands: [f32; BANDS],
    look: Look,
    /// Whose sign is drawn: one that fades stays what it was.
    sign: OrbState,
    colors: Option<Colors>,
    /// Whether look and colors are where the state wants them.
    settled: bool,
    phase: [f32; 6],
    spin: f32,
    /// Time in turns of a second, for the parts that circle.
    clock: f32,
    breath: f32,
    /// Time in this state.
    ms: f32,
    /// Time not drawn yet.
    owed: f32,
    /// Counts what is drawn, so that a picture is made once.
    frame: u64,
    caption: bool,
    /// Whether the last layout had motion enabled, and showed any of the orb.
    motion: bool,
    visible: bool,
    laid_out: bool,
    studio: RefCell<Studio>,
}
impl Default for Orb {
    fn default() -> Self {
        Self::new()
    }
}
impl Orb {
    /// An idle medium orb with its state caption.
    #[must_use]
    pub fn new() -> Self {
        Self {
            id: WidgetId::next(),
            bounds: Rect::ZERO,
            state: OrbState::Idle,
            size: OrbSize::Md,
            style: OrbStyle::Silk,
            tint: OrbTint::Accent,
            rest_after: Some(REST_AFTER),
            level: 0.,
            bands: None,
            shown: 0.,
            shown_bands: [0.; BANDS],
            look: Look::of(OrbState::Idle, false, false),
            sign: OrbState::Idle,
            colors: None,
            settled: true,
            // A moment at which every style looks good, for pictures that stand still.
            phase: [0.12, 0.55, 0.31, 0.78, 0.04, 0.42],
            spin: 0.06,
            clock: 0.15,
            breath: 0.,
            ms: 0.,
            owed: 0.,
            frame: 0,
            caption: true,
            motion: false,
            visible: true,
            laid_out: false,
            studio: RefCell::default(),
        }
    }
    /// Chooses the diameter.
    #[must_use]
    pub fn with_size(mut self, size: OrbSize) -> Self {
        self.size = size;
        self
    }
    /// Chooses what it is made of.
    #[must_use]
    pub fn with_style(mut self, style: OrbStyle) -> Self {
        self.style = style;
        self
    }
    /// Chooses the colors. An orb that failed always takes the danger color.
    #[must_use]
    pub fn with_tint(mut self, tint: OrbTint) -> Self {
        self.tint = tint;
        self
    }
    /// Sets the initial state.
    #[must_use]
    pub fn with_state(mut self, state: OrbState) -> Self {
        self.set_state(state);
        self
    }
    /// Shows or hides the state caption beneath the orb. Without it, show the state nearby.
    #[must_use]
    pub fn with_caption(mut self, caption: bool) -> Self {
        self.caption = caption;
        self
    }
    /// How long an idle orb breathes before it rests, twelve seconds unless you say otherwise.
    /// With `None` it breathes for as long as it is on screen, at thirty frames a second.
    #[must_use]
    pub fn with_rest_after(mut self, rest: Option<Duration>) -> Self {
        self.rest_after = rest;
        self
    }
    /// Changes the style while it is on screen.
    pub fn set_style(&mut self, style: OrbStyle) {
        self.style = style;
        self.frame += 1;
    }
    /// What it is made of.
    #[must_use]
    pub fn style(&self) -> OrbStyle {
        self.style
    }
    /// Changes the colors. They fade into each other.
    pub fn set_tint(&mut self, tint: OrbTint) {
        if self.tint != tint {
            self.tint = tint;
            self.settled &= !self.laid_out;
        }
    }
    /// Changes the state. The picture glides there from whatever it shows.
    pub fn set_state(&mut self, state: OrbState) {
        if self.state == state {
            return;
        }
        self.state = state;
        if state.has_sign() || !self.motion {
            self.sign = state;
        }
        self.ms = 0.;
        if self.laid_out {
            self.settled = false;
        } else {
            self.look = Look::of(state, false, false);
        }
    }
    /// Current state.
    #[must_use]
    pub fn state(&self) -> OrbState {
        self.state
    }
    /// Lets a resting orb breathe again, for example when somebody comes back.
    pub fn stir(&mut self) {
        self.ms = 0.;
        self.settled = false;
    }
    /// Feeds the audio level; values are clamped to `0.0..=1.0` and NaN counts as silence.
    /// It moves the orb while it is listening or speaking.
    pub fn set_level(&mut self, level: f32) {
        self.level = whole(level);
    }
    /// Feeds the loudness of single parts of the sound, from the lowest to the highest, any
    /// number of them. An empty slice goes back to the level alone.
    pub fn set_bands(&mut self, bands: &[f32]) {
        self.bands = (!bands.is_empty()).then(|| spread(bands));
    }
    /// Takes level and bands from the sound that was just heard or played.
    pub fn hear(&mut self, sound: &Spectrum) {
        self.set_level(sound.level());
        self.set_bands(sound.bands());
    }
    /// Requested audio level.
    #[must_use]
    pub fn level(&self) -> f32 {
        self.level
    }
    /// Smoothed level currently drawn.
    #[must_use]
    pub fn displayed_level(&self) -> f32 {
        self.shown
    }
    /// Whether an idle orb has breathed long enough.
    fn is_rested(&self) -> bool {
        self.rest_after
            .is_some_and(|rest| self.ms >= rest.as_secs_f32() * 1000.)
    }
    fn goal(&self, still: bool) -> Look {
        Look::of(self.state, self.is_rested(), still)
    }
    fn is_active(&self) -> bool {
        self.visible
            && (self.motion || !self.settled)
            && (!self.settled
                || self.state.is_lasting()
                || (self.state == OrbState::Idle && !self.is_rested())
                || self.shown > 0.)
    }
    fn is_calm(&self) -> bool {
        self.settled && self.state == OrbState::Idle
    }
    fn caption_h(&self, t: &Theme) -> f32 {
        if self.caption {
            t.spacing.s2 + t.spacing.s5 * t.growth()
        } else {
            0.
        }
    }
    /// The place of the orb with its light.
    fn disc(&self, t: &Theme) -> Rect {
        let room = self.bounds.height - self.caption_h(t);
        let d = self.size.diameter(t).min(self.bounds.width).min(room);
        let d = d.max(0.);
        Rect::new(self.bounds.center().x - d * 0.5, self.bounds.y, d, d)
    }
    /// Radius of a ball of full size. A small one leaves less room around it.
    fn radius(disc: Rect) -> f32 {
        let small = ((80. - disc.width) / 40.).clamp(0., 1.);
        disc.width * 0.5 * (0.66 + 0.16 * small)
    }
    /// Low, middle and high part of the shown sound.
    fn sound(&self) -> [f32; 3] {
        let b = &self.shown_bands;
        let mean = |r: std::ops::Range<usize>| {
            let n = r.len() as f32;
            b[r].iter().sum::<f32>() / n
        };
        [mean(0..5), mean(5..10), mean(10..BANDS)]
    }
    /// The color behind the sign, and the color of the sign.
    fn ground(&self, t: &Theme) -> (Color, Color) {
        // The ball around its sign as this state shows it, whatever it shows at the moment.
        let ball = Ball {
            phase: Default::default(),
            spin: 0.,
            stir: 0.,
            flat: Look::of(self.state, false, false).flat,
            sound: [0.; 3],
            ..self.ball(&colors(self.tint, self.state, t), t)
        };
        let [a, b, c, d] =
            [(-0.3, -0.3), (0.3, 0.3), (0.3, -0.3), (-0.3, 0.3)].map(|(x, y)| ball.color_at(x, y));
        let ground = a.mix(b, 0.5).mix(c.mix(d, 0.5), 0.5);
        let hollow = if self.state == OrbState::Offline {
            HOLLOW
        } else {
            0.
        };
        let ground = ground.mix(t.palette.surface, hollow);
        (ground, ink_on(ground, t))
    }
    /// Follows the sound. A sound that begins is shown at once, one that ends fades.
    fn listen(&mut self, dt: f32, fast: f32) {
        let hears = self.state.hears();
        let up = 1. - (-dt / (fast * 0.4)).exp();
        let down = 1. - (-dt / (fast * 1.3)).exp();
        let to = if hears { self.level } else { 0. };
        let share = if to > self.shown { up } else { down };
        glide(&mut self.shown, to, share);
        for i in 0..BANDS {
            let to = match (&self.bands, hears) {
                (_, false) => 0.,
                (Some(bands), _) => bands[i],
                // One number for all: spread it as a voice would be, never twice the same.
                (None, _) => {
                    let voice = 1. - 0.45 * (i as f32 / BANDS as f32);
                    let beat = (TAU * (self.clock * 1.9 + i as f32 * 0.37)).sin();
                    let beat = beat * (TAU * (self.clock * 1.1 + i as f32 * 0.61)).cos();
                    self.level * voice * (0.72 + 0.38 * beat)
                }
            };
            let now = &mut self.shown_bands[i];
            glide(now, to, if to > *now { up } else { down });
        }
    }
    fn advance(&mut self, dt: f32, t: &Theme) {
        let m = &t.motion;
        self.ms += dt;
        self.listen(dt, m.fast_ms.max(1.));
        if !self.settled || self.look != self.goal(false) {
            let k = 1. - (-dt / (m.slow_ms.max(1.) * 0.65)).exp();
            let mut there = self.look.approach(self.goal(false), k);
            let to = colors(self.tint, self.state, t);
            for (now, to) in self.colors.get_or_insert(to).iter_mut().zip(to) {
                for (now, to) in now.iter_mut().zip(to) {
                    there &= glide(now, to, k);
                }
            }
            self.settled = there;
        }
        let s = dt / 1000.;
        let flow = self.look.flow * (1. + 1.6 * self.shown);
        for (phase, speed) in self.phase.iter_mut().zip(SPEEDS) {
            *phase = (*phase + speed * flow * s).rem_euclid(1.);
        }
        self.spin = (self.spin + (0.02 * flow + 0.07 * self.look.sparks) * s).fract();
        self.clock = (self.clock + s) % 1000.;
        if self.look.breath > 0. {
            self.breath = (self.breath + dt / BREATH_MS).fract();
        }
        self.frame += 1;
    }
    /// Goes straight to where the state leads. Whether that changed anything.
    fn stand(&mut self) -> bool {
        let goal = self.goal(true);
        self.sign = self.state;
        let moved = self.look != goal || self.shown != 0. || !self.settled;
        self.look = goal;
        self.colors = None;
        self.shown = 0.;
        self.shown_bands = [0.; BANDS];
        self.breath = 0.;
        self.settled = true;
        self.frame += u64::from(moved);
        moved
    }
}
/// How fast each current inside flows, in turns a second.
const SPEEDS: [f32; 6] = [0.061, -0.047, 0.053, 0.039, -0.071, 0.043];
/// How much of the background shows through an orb that is offline.
const HOLLOW: f32 = 0.72;

fn whole(v: f32) -> f32 {
    if v.is_nan() { 0. } else { v.clamp(0., 1.) }
}
/// Any number of bands on the number an orb has.
fn spread(bands: &[f32]) -> [f32; BANDS] {
    let mut out = [0.; BANDS];
    for (i, out) in out.iter_mut().enumerate() {
        if bands.len() >= BANDS {
            let from = i * bands.len() / BANDS;
            let to = ((i + 1) * bands.len() / BANDS).max(from + 1);
            let sum: f32 = bands[from..to].iter().map(|v| whole(*v)).sum();
            *out = sum / (to - from) as f32;
        } else {
            let at = i as f32 * (bands.len() - 1) as f32 / (BANDS - 1) as f32;
            let next = (at as usize + 1).min(bands.len() - 1);
            let (a, b) = (whole(bands[at as usize]), whole(bands[next]));
            *out = a + (b - a) * at.fract();
        }
    }
    out
}

/// A point on the circle of radius `r`, `turn` turns from the top, clockwise.
fn around(center: Point, r: f32, turn: f32) -> Point {
    let (sin, cos) = (TAU * turn).sin_cos();
    Point::new(center.x + r * sin, center.y - r * cos)
}

impl Orb {
    fn ball(&self, colors: &Colors, t: &Theme) -> Ball {
        Ball {
            shine: f32::from(t.palette.surface.to_oklch().l < 0.6),
            phase: self.phase,
            spin: self.spin,
            stir: self.look.stir,
            flat: self.look.flat,
            sound: self.sound(),
            colors: *colors,
        }
    }
    /// The pictures for this frame, made only when something changed.
    fn pictures(&self, side: u32, detail: u32, reach: f32, colors: &Colors, t: &Theme) -> Pictures {
        let mut studio = self.studio.borrow_mut();
        let key = Key {
            frame: self.frame,
            side,
            detail,
            reach,
            colors: *colors,
            shine: t.palette.surface.to_oklch().l < 0.6,
        };
        if let Some((made, pictures)) = &studio.made {
            if *made == key {
                return pictures.clone();
            }
        }
        studio.made = None;
        let ball = self.ball(colors, t);
        let clear = matches!(self.style, OrbStyle::Threads | OrbStyle::Dust);
        let own = match self.style {
            OrbStyle::Silk => Some(ball.round(&mut studio.ball, side)),
            OrbStyle::Liquid => Some(ball.drop(&mut studio.ball, side)),
            OrbStyle::Threads if self.look.sign < 1. => {
                Some(ball.threads(&mut studio.ball, side, detail))
            }
            _ => None,
        };
        let below = clear && self.look.sign > 0.;
        let strength = self.look.glow * (0.62 + 0.5 * self.shown);
        let open = if clear { 1. - self.look.sign } else { 0. };
        let pictures = Pictures {
            ball: own,
            ground: below.then(|| ball.round(&mut studio.ground, side)),
            glow: shade::glow(
                &mut studio.glow,
                colors,
                strength,
                reach,
                ball.sound,
                self.spin,
                open,
            ),
        };
        studio.made = Some((key, pictures.clone()));
        pictures
    }
    /// The points of [`OrbStyle::Dust`], far ones first.
    fn dust(&self, c: &mut Canvas<'_>, center: Point, r: f32, colors: &Colors, t: &Theme) {
        let count = ((r * 5.5) as usize).clamp(70, 640);
        let sound = self.sound();
        let [deep, near, far, bright] = colors.map(Color::from_linear_rgb);
        let (sin, cos) = (TAU * self.spin * 2.).sin_cos();
        let size = (r * 0.0155).max(0.75);
        let paper = t.palette.surface;
        // On a light ground a point stands out by being darker.
        let dark = paper.to_oklch().l > 0.6;
        let (near, far) = if dark {
            (near.mix(deep, 0.45), far.mix(deep, 0.30))
        } else {
            (near, far)
        };
        let calm = 1. - self.look.flat;
        let seen = 1. - self.look.sign;
        let mut dots = c.browser_draws().then(|| Vec::with_capacity(count * 16));
        for back in [true, false] {
            for i in 0..count {
                // Points a golden angle apart cover a ball evenly.
                let h = 1. - 2. * (i as f32 + 0.5) / count as f32;
                let turn = i as f32 * 0.381_966;
                let band = (h.abs() * (BANDS - 1) as f32) as usize;
                let wide = (1. - h * h).sqrt();
                let (s, co) = (TAU * turn.fract()).sin_cos();
                let (x, z) = (wide * co, wide * s);
                let (x, z) = (x * cos - z * sin, x * sin + z * cos);
                // Leaning toward the person, so that its poles can be seen.
                let (y, z) = (h * 0.94 - z * 0.34, h * 0.34 + z * 0.94);
                if (z < 0.) != back {
                    continue;
                }
                let ripple = (TAU * (h * 1.5 + turn.fract() + self.phase[0] * 3.)).sin();
                let push =
                    0.92 + (0.03 * self.look.stir * ripple + 0.30 * self.shown_bands[band]) * calm;
                let depth = 0.5 + 0.5 * z;
                let ink = near.mix(far, 0.5 + 0.5 * x);
                let ink = paper.mix(ink, 0.16 + 0.84 * depth);
                let ink = ink.mix(bright, if dark { 0. } else { 0.45 * depth * depth });
                // A wave of larger points runs over the ball, and louder bands push theirs.
                let crest = (0.5 + 0.5 * ripple).powi(2) * calm;
                let swell = 0.75 + 0.75 * crest + 1.1 * self.shown_bands[band] * calm;
                let swell = swell + 0.3 * sound[1] * calm;
                let at = Point::new(center.x + x * r * push, center.y - y * r * push);
                let radius = size * (0.45 + 0.95 * depth) * swell;
                let color = ink.with_alpha(seen);
                if let Some(bytes) = &mut dots {
                    for v in [at.x, at.y, radius] {
                        bytes.extend_from_slice(&v.to_le_bytes());
                    }
                    bytes.extend([color.b, color.g, color.r, color.a]);
                } else {
                    c.fill_circle(at, radius, color);
                }
            }
        }
        if let Some(dots) = dots {
            let reach = r * 1.25 + size * 5.;
            let area = Rect::new(center.x - reach, center.y - reach, reach * 2., reach * 2.);
            c.drawing(
                crate::platform::portable::drawing::Drawing::Dots(dots),
                area,
                1.,
            );
        }
    }
    /// The sign of the state, in a square of `side` around `center`.
    fn draw_sign(
        &self,
        c: &mut Canvas<'_>,
        center: Point,
        side: f32,
        ink: Color,
        back: impl Fn(Point) -> Color,
    ) {
        let w = (side * 0.078).max(1.5);
        let place = |k: f32| {
            let d = side * k;
            Rect::new(center.x - d * 0.5, center.y - d * 0.5, d, d)
        };
        let slash = |c: &mut Canvas<'_>| {
            let k = side * 0.34;
            let (a, b) = (
                Point::new(center.x - k, center.y - k),
                Point::new(center.x + k, center.y + k),
            );
            // The gap beside the stroke has the color the ball has at each place.
            for i in 0..12 {
                let at = |i: i32| {
                    let k = i as f32 / 12.;
                    Point::new(a.x + (b.x - a.x) * k, a.y + (b.y - a.y) * k)
                };
                c.draw_line(at(i), at(i + 1), w * 2.2, back(at(i)));
            }
            c.draw_line(a, b, w, ink);
        };
        let bars = |c: &mut Canvas<'_>, heights: &[f32]| {
            let gap = side * 0.6 / (heights.len() - 1) as f32;
            for (i, k) in heights.iter().enumerate() {
                let x = center.x - side * 0.3 + i as f32 * gap;
                c.draw_line(
                    Point::new(x, center.y - side * 0.3 * k),
                    Point::new(x, center.y + side * 0.3 * k),
                    w,
                    ink,
                );
            }
        };
        match self.sign {
            OrbState::Idle => arc(c, place(0.6), w, 0., 1., ink),
            OrbState::Listening => bars(c, &[0.5, 1., 0.5]),
            OrbState::Speaking => bars(c, &[0.35, 0.7, 1., 0.7, 0.35]),
            OrbState::Thinking => {
                for i in -1..=1 {
                    let x = center.x + i as f32 * side * 0.28;
                    c.fill_circle(Point::new(x, center.y), w * 0.95, ink);
                }
            }
            OrbState::Connecting => arc(c, place(0.6), w, 0.08, 0.7, ink),
            OrbState::Offline => {
                let foot = Point::new(center.x, center.y + side * 0.27);
                for d in [0.5, 0.98] {
                    let r = Rect::new(
                        foot.x - side * d * 0.5,
                        foot.y - side * d * 0.5,
                        side * d,
                        side * d,
                    );
                    arc(c, r, w, -0.125, 0.25, ink);
                }
                c.fill_circle(foot, w * 0.75, ink);
                slash(c);
            }
            OrbState::Muted => {
                draw_icon(c, place(0.86), IconName::Microphone, w, ink);
                slash(c);
            }
            OrbState::Error => {
                c.draw_line(
                    Point::new(center.x, center.y - side * 0.32),
                    Point::new(center.x, center.y + side * 0.06),
                    w * 1.25,
                    ink,
                );
                c.fill_circle(Point::new(center.x, center.y + side * 0.29), w * 0.85, ink);
            }
        }
    }
    /// Everything that moves around the ball.
    fn surroundings(
        &self,
        c: &mut Canvas<'_>,
        disc: Rect,
        r: f32,
        full: f32,
        colors: &Colors,
        t: &Theme,
    ) {
        let center = disc.center();
        let look = &self.look;
        let edge = disc.width * 0.5;
        let [_, middle, second, _] = colors.map(Color::from_linear_rgb);
        let thin = (edge * 0.014).clamp(1., 3.);
        if look.bars > 0. {
            let from = full * 0.99;
            let room = (edge - from - thin).max(thin);
            let count = ((TAU * from / (thin * 3.4)) as usize / 2 * 2).clamp(20, 96);
            for i in 0..count {
                let turn = i as f32 / count as f32;
                // Low notes at one end, high ones at the other, both sides alike.
                let at = (1. - 2. * (turn - 0.5).abs()) * (BANDS - 1) as f32;
                let k = at as usize;
                let next = (k + 1).min(BANDS - 1);
                let band = self.shown_bands[k]
                    + (self.shown_bands[next] - self.shown_bands[k]) * at.fract();
                // Two loud bands alone would pull the round crown into a square.
                let band = 0.62 * band + 0.38 * self.shown;
                let turn = turn + 0.5 + self.spin;
                let long = room * (0.06 + 0.94 * band.powf(0.85)) * look.bars;
                let ink = middle.mix(second, at / BANDS as f32);
                c.draw_line(
                    around(center, from, turn),
                    around(center, from + long, turn),
                    thin * 1.25,
                    ink.with_alpha(look.bars * (0.55 + 0.45 * band)),
                );
            }
        }
        if look.rings > 0. {
            for i in 0..3 {
                let way = (self.clock * 0.42 + i as f32 / 3.).fract();
                let ring = r + (edge - r) * way;
                let fade = (1. - way) * (way * 8.).min(1.);
                let ink = middle.with_alpha(fade * look.rings * (0.18 + 0.72 * self.shown));
                let place = Rect::new(center.x - ring, center.y - ring, ring * 2., ring * 2.);
                let wide = thin * (0.8 + 1.4 * self.shown);
                c.stroke_rounded_rect(place, CornerRadii::all(ring), wide, ink);
            }
        }
        if look.sparks > 0. {
            for i in 0..3 {
                let head = self.clock * 0.55 + i as f32 / 3.;
                let path = r + (edge - r) * 0.55;
                for tail in (0..14).rev() {
                    let k = 1. - tail as f32 / 14.;
                    let at = around(center, path, head - tail as f32 * 0.0125);
                    let ink = if i == 1 { second } else { middle };
                    let ink = ink.with_alpha(k * k * look.sparks);
                    c.fill_circle(at, thin * (0.7 + 1.5 * k), ink);
                }
            }
        }
        if look.sweep > 0. {
            let path = r + (edge - r) * 0.42;
            let place = Rect::new(center.x - path, center.y - path, path * 2., path * 2.);
            let track = t.palette.border_strong.with_alpha(0.55 * look.sweep);
            c.stroke_rounded_rect(place, CornerRadii::all(path), thin, track);
            // It melts out of the track, so that no joint shows.
            let ground = t.palette.border_strong.with_alpha(1.);
            for tail in (0..30).rev() {
                let k = 1. - tail as f32 / 30.;
                let turn = self.clock * 0.7 - tail as f32 * 0.0125;
                let line = path - thin * 0.5;
                c.draw_line(
                    around(center, line, turn - 0.0125),
                    around(center, line, turn),
                    thin * (1. + 1.4 * k),
                    ground
                        .mix(middle, k)
                        .with_alpha(look.sweep * (k * 6.).min(1.)),
                );
            }
        }
        if look.hollow > 0. {
            let ring = Rect::new(center.x - r, center.y - r, r * 2., r * 2.);
            let dashes = ((r * 0.75) as usize).clamp(10, 40);
            for i in 0..dashes {
                let (from, part) = (i as f32 / dashes as f32, 0.55 / dashes as f32);
                let ink = t.palette.muted.with_alpha(look.hollow);
                arc(c, ring, thin.max(1.5), from, part, ink);
            }
        }
    }
}
impl Widget for Orb {
    fn id(&self) -> WidgetId {
        self.id
    }
    fn wants_tick(&self) -> bool {
        self.motion && self.is_active()
    }
    fn tick_interval_ms(&self) -> Option<f32> {
        (self.wants_tick() && self.is_calm()).then_some(CALM_FRAME_MS)
    }
    fn measure(&self, c: Constraints, ctx: &UiContext<'_>) -> Size {
        let t = ctx.theme;
        let under = self.caption_h(t);
        let d = if self.size == OrbSize::Fill {
            let room = c.max_width.min(c.max_height - under);
            if room.is_finite() {
                room.max(0.)
            } else {
                OrbSize::Xl.diameter(t)
            }
        } else {
            self.size.diameter(t)
        };
        let w = if self.caption {
            let words = font::measure_text("Connecting", t.type_scale.copy, FontWeight::Medium);
            d.max(words.width.ceil())
        } else {
            d
        };
        c.constrain(Size::new(w, d + under))
    }
    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        self.bounds = r;
        let t = ctx.theme;
        self.laid_out = true;
        self.visible = is_visible(r);
        self.motion = !t.motion.reduced;
        if t.motion.reduced {
            self.stand();
        } else if self.look.sign > 0. && self.goal(false).sign == 0. && self.settled {
            // Motion was just allowed again.
            self.settled = false;
        }
        if self
            .colors
            .is_some_and(|now| self.settled && now != colors(self.tint, self.state, t))
        {
            // Another theme.
            self.settled = false;
        }
        let (ground, ink) = self.ground(t);
        // What a person has to know now is read out; the turns of a conversation are not.
        let live = match self.state {
            OrbState::Offline | OrbState::Connecting | OrbState::Muted | OrbState::Error => {
                LivePoliteness::Polite
            }
            _ => LivePoliteness::Off,
        };
        LayoutNode::new(self.id, "Orb", WidgetRole::Surface, r)
            .with_contrast(ink, ground, true)
            .with_semantics(
                Semantics::new(AccessRole::Image)
                    .named(format!("Agent {}", self.state.label().to_lowercase()))
                    .live(live),
            )
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        let disc = self.disc(t);
        if disc.is_empty() || c.current_clip().intersection(&self.bounds).is_none() {
            return;
        }
        c.push_clip(self.bounds);
        let center = disc.center();
        let look = &self.look;
        let full = Self::radius(disc);
        let breath = look.breath * (0.5 - 0.5 * (TAU * self.breath).cos());
        let voice = if look.bars > 0.5 { 0.04 } else { 0.14 } * self.shown;
        let r = full * (look.scale + 0.045 * breath + voice);
        let colors = self
            .colors
            .unwrap_or_else(|| colors(self.tint, self.state, t));
        let reach = disc.width * 0.5 / r;
        let drop = matches!(self.style, OrbStyle::Liquid | OrbStyle::Threads);
        let room = if drop { r * DROP_ROOM } else { r };
        let scale = ctx.scale_factor * crate::paint::fine::fine();
        // Sample moving light at about one texel per logical pixel. Keep at
        // least the detail of a medium orb at 2× so small folds stay distinct.
        // Outlines and signs still use the screen, threads their original width.
        let diameter = full * 2. * room / r;
        let detail = shade::side_for(diameter * scale);
        let side = if c.browser_draws() && self.is_active() {
            detail.min(shade::side_for(diameter * 1.5).max(72))
        } else {
            detail
        };
        let Pictures { ball, ground, glow } = self.pictures(side, detail, reach, &colors, t);
        if look.glow > 0. {
            c.draw_shared_image(&glow, disc, disc, CornerRadii::ZERO, 1.);
        }
        self.surroundings(c, disc, r, full, &colors, t);
        let place = Rect::new(center.x - room, center.y - room, room * 2., room * 2.);
        let round = CornerRadii::all(if drop { 0. } else { r });
        let solid = 1. - HOLLOW * look.hollow;
        if let Some(ground) = ground {
            // A sign needs ground, which threads and points do not give.
            let place = Rect::new(center.x - r, center.y - r, r * 2., r * 2.);
            let all = CornerRadii::all(r);
            c.draw_shared_image(&ground, place, place, all, solid * look.sign);
        }
        if let Some(ball) = ball {
            let clear = self.style == OrbStyle::Threads;
            let seen = if clear { 1. - look.sign } else { solid };
            c.draw_shared_image(&ball, place, place, round, seen);
        }
        if self.style == OrbStyle::Dust && look.sign < 1. {
            self.dust(c, center, r, &colors, t);
        }
        if look.sign > 0. {
            let (_, ink) = self.ground(t);
            let ball = self.ball(&colors, t);
            // A small orb gives its sign more of the room.
            let part = 0.95 + 0.4 * ((48. - r * 2.) / 24.).clamp(0., 1.);
            self.draw_sign(c, center, r * part, ink.with_alpha(look.sign), |at| {
                let here = ball.color_at((at.x - center.x) / r, (at.y - center.y) / r);
                t.palette.surface.mix(here, solid).with_alpha(look.sign)
            });
        }
        if self.caption {
            let r = Rect::new(
                self.bounds.x,
                disc.bottom() + t.spacing.s2,
                self.bounds.width,
                t.spacing.s5 * t.growth(),
            );
            let ink = t.palette.text;
            label(c, r, self.state.label(), t.type_scale.copy, ink, true);
        }
        c.pop_clip();
    }
    fn handle_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        let t = ctx.theme;
        self.motion = !t.motion.reduced;
        if !self.motion {
            // A still orb takes the new look at once and never asks for frames.
            return EventResponse {
                needs_repaint: self.stand(),
                ..EventResponse::IGNORED
            };
        }
        let mut r = EventResponse::IGNORED;
        if self.colors.is_none() {
            self.colors = Some(colors(self.tint, self.state, t));
        }
        if let Event::Tick { dt_ms } = e {
            if dt_ms.is_finite() && *dt_ms > 0. && self.is_active() {
                // After a pause of the window it goes on where it was.
                self.owed += dt_ms.min(250.);
                if !self.is_calm() || self.owed >= CALM_FRAME_MS - 2. {
                    let dt = std::mem::take(&mut self.owed);
                    self.advance(dt, t);
                    r.needs_repaint = true;
                }
            }
        }
        r.request_tick = self.is_active();
        r
    }
}
