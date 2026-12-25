//! Sound as it is heard or spoken.
use super::level;
use crate::{
    AccessRole, Canvas, Constraints, CornerRadii, Event, EventResponse, LayoutNode, Point, Rect,
    Semantics, Size, Theme, UiContext, Widget, WidgetId, WidgetRole, media::Spectrum,
    overlay::is_visible,
};
use std::f32::consts::TAU;

const BANDS: usize = Spectrum::BANDS;
/// Moments that are remembered, more than a wide window shows.
const MOMENTS: usize = 256;
/// How long one bar of the past stands for.
const MOMENT_MS: f32 = 55.;

/// How a [`Waveform`] is drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum WaveformStyle {
    /// The last seconds as bars that move to the left, the newest on the right.
    #[default]
    Bars,
    /// The parts of the sound at this moment, low notes in the middle and both sides alike.
    Mirrored,
    /// Woven lines that swing with the voice.
    Line,
    /// Bars around a circle, for a picture or an [`Orb`](crate::Orb) in the middle.
    Circular,
}
impl WaveformStyle {
    /// Every style.
    pub const ALL: [Self; 4] = [Self::Bars, Self::Mirrored, Self::Line, Self::Circular];
    /// A name for a menu.
    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Self::Bars => "Bars",
            Self::Mirrored => "Mirrored",
            Self::Line => "Line",
            Self::Circular => "Circular",
        }
    }
}

/// The sound of a microphone or a voice, live.
///
/// Feed it with [`Self::hear`] from samples, or with [`Self::set_level`] when only one number is
/// known. It moves while there is something to hear and asks for no frames in silence, when it is
/// paused, or out of sight. With reduced motion it shows the present level without moving on.
///
/// ```
/// use rusty_gui::{Waveform, WaveformStyle, media::Spectrum};
/// let mut wave = Waveform::new().with_style(WaveformStyle::Mirrored).with_label("Microphone");
/// let mut sound = Spectrum::new(16_000);
/// sound.push_i16(&[4_000; 320]);
/// wave.hear(&sound);
/// ```
#[derive(Debug)]
pub struct Waveform {
    id: WidgetId,
    bounds: Rect,
    style: WaveformStyle,
    label: Option<String>,
    height: Option<f32>,
    paused: bool,
    level: f32,
    bands: Option<[f32; BANDS]>,
    shown: f32,
    shown_bands: [f32; BANDS],
    /// A ring of past levels. `at` is where the next one goes.
    past: [f32; MOMENTS],
    at: usize,
    /// How long ago the last loud moment was, in moments.
    quiet: usize,
    /// Time since the last moment, and the loudest level in it.
    ms: f32,
    peak: f32,
    phase: f32,
    motion: bool,
    visible: bool,
}
impl Default for Waveform {
    fn default() -> Self {
        Self::new()
    }
}
impl Waveform {
    /// A silent waveform of bars.
    #[must_use]
    pub fn new() -> Self {
        Self {
            id: WidgetId::next(),
            bounds: Rect::ZERO,
            style: WaveformStyle::Bars,
            label: None,
            height: None,
            paused: false,
            level: 0.,
            bands: None,
            shown: 0.,
            shown_bands: [0.; BANDS],
            past: [0.; MOMENTS],
            at: 0,
            quiet: MOMENTS,
            ms: 0.,
            peak: 0.,
            phase: 0.,
            motion: true,
            visible: true,
        }
    }
    /// Chooses how it is drawn.
    #[must_use]
    pub fn with_style(mut self, style: WaveformStyle) -> Self {
        self.style = style;
        self
    }
    /// Names the sound for a screen reader, such as "Microphone".
    #[must_use]
    pub fn with_label(mut self, label: impl Into<String>) -> Self {
        self.label = Some(label.into());
        self
    }
    /// Sets the height, and for [`WaveformStyle::Circular`] the width as well.
    #[must_use]
    pub fn with_height(mut self, height: f32) -> Self {
        self.height = (height.is_finite() && height > 0.).then_some(height);
        self
    }
    /// Starts with levels that were heard before, the oldest first, as after opening a window in
    /// the middle of a call.
    #[must_use]
    pub fn with_past(mut self, levels: impl IntoIterator<Item = f32>) -> Self {
        for now in levels {
            self.level = level(now);
            self.past[self.at] = self.level;
            self.at = (self.at + 1) % MOMENTS;
            self.quiet = if self.level > 0. { 0 } else { self.quiet + 1 };
        }
        self.shown = self.level;
        for i in 0..BANDS {
            self.shown_bands[i] = self.band(i);
        }
        self
    }
    /// Changes how it is drawn.
    pub fn set_style(&mut self, style: WaveformStyle) {
        self.style = style;
    }
    /// How it is drawn.
    #[must_use]
    pub fn style(&self) -> WaveformStyle {
        self.style
    }
    /// Feeds how loud it is, `0.0..=1.0`.
    pub fn set_level(&mut self, now: f32) {
        self.level = level(now);
        self.bands = None;
    }
    /// Takes level and bands from the sound that was just heard or played.
    pub fn hear(&mut self, sound: &Spectrum) {
        self.level = sound.level();
        self.bands = Some(*sound.bands());
    }
    /// How loud it is, as it was fed.
    #[must_use]
    pub fn level(&self) -> f32 {
        self.level
    }
    /// Freezes the picture, for example while a recording is paused.
    pub fn set_paused(&mut self, paused: bool) {
        self.paused = paused;
    }
    /// Whether the picture stands still.
    #[must_use]
    pub fn is_paused(&self) -> bool {
        self.paused
    }
    /// Forgets the past.
    pub fn clear(&mut self) {
        self.past = [0.; MOMENTS];
        self.shown_bands = [0.; BANDS];
        (self.shown, self.level, self.bands) = (0., 0., None);
        self.quiet = MOMENTS;
    }
    /// The levels of the last moments, the newest first.
    pub fn past(&self) -> impl Iterator<Item = f32> + '_ {
        (0..MOMENTS).map(|i| self.past[(self.at + MOMENTS - 1 - i) % MOMENTS])
    }
    fn is_active(&self) -> bool {
        self.motion
            && self.visible
            && !self.paused
            && (self.level > 0.
                || self.shown > 0.
                || (self.style == WaveformStyle::Bars && self.quiet < self.count()))
    }
    /// Width of a bar and of the room behind it.
    fn rhythm(&self) -> (f32, f32) {
        let k = (self.bounds.height / 48.).clamp(0.75, 2.);
        ((3. * k).round(), (2. * k).round())
    }
    fn count(&self) -> usize {
        let (bar, gap) = self.rhythm();
        (((self.bounds.width / (bar + gap)).ceil() + 1.).max(0.) as usize).min(MOMENTS)
    }
    /// How loud band `i` is, or a guess when only the level is known.
    fn band(&self, i: usize) -> f32 {
        match &self.bands {
            Some(bands) => bands[i],
            None => {
                let voice = 1. - 0.5 * (i as f32 / BANDS as f32);
                let beat = (TAU * (self.phase * 1.3 + i as f32 * 0.37)).sin();
                self.level * voice * (0.75 + 0.35 * beat)
            }
        }
    }
    fn advance(&mut self, dt: f32, t: &Theme) {
        let fast = t.motion.fast_ms.max(1.);
        let share = |up: bool| 1. - (-dt / (fast * if up { 0.35 } else { 1.1 })).exp();
        let follow = |now: &mut f32, to: f32| {
            *now += (to - *now) * share(to > *now);
            if (to - *now).abs() < 0.003 {
                *now = to;
            }
        };
        follow(&mut self.shown, self.level);
        for i in 0..BANDS {
            let to = self.band(i);
            follow(&mut self.shown_bands[i], to);
        }
        self.phase = (self.phase + dt / 1000. * (0.5 + 0.6 * self.shown)) % 1000.;
        self.peak = self.peak.max(self.level);
        self.ms += dt;
        while self.ms >= MOMENT_MS {
            self.ms -= MOMENT_MS;
            self.past[self.at] = self.peak;
            self.at = (self.at + 1) % MOMENTS;
            let silent = self.peak <= 0.;
            self.quiet = if silent {
                (self.quiet + 1).min(MOMENTS)
            } else {
                0
            };
            self.peak = self.level;
        }
    }
    fn bars(&self, c: &mut Canvas<'_>, r: Rect, t: &Theme) {
        let p = &t.palette;
        let (bar, gap) = self.rhythm();
        let step = bar + gap;
        let way = if self.motion { self.ms / MOMENT_MS } else { 0. };
        // Rounded to whole pixels, the bars stay sharp while they move.
        let shift = (way * step * c.scale_factor()).round() / c.scale_factor();
        for (i, loud) in self.past().take(self.count()).enumerate() {
            let x = r.right() - (i as f32) * step - shift;
            if x + bar <= r.x {
                break;
            }
            let h = (r.height * loud).max(bar);
            let ink = if loud > 0. { p.accent } else { p.border_strong };
            let place = Rect::new(x, r.center().y - h * 0.5, bar, h);
            c.fill_rounded_rect(place, CornerRadii::all(bar * 0.5), ink);
        }
    }
    fn mirrored(&self, c: &mut Canvas<'_>, r: Rect, t: &Theme) {
        let p = &t.palette;
        let half = BANDS as f32;
        let step = (r.width / (2. * half - 1.)).min(r.height * 0.24).max(3.);
        let bar = (step * 0.56).max(2.);
        for (i, loud) in self.shown_bands.into_iter().enumerate() {
            // Toward the edges it grows quieter, so that the picture ends softly.
            let far = i as f32 / half;
            let h = (r.height * loud * (1. - 0.35 * far * far)).max(bar);
            let ink = if loud > 0. { p.accent } else { p.border_strong };
            for side in [-1., 1.] {
                if i == 0 && side > 0. {
                    continue;
                }
                let x = r.center().x + side * i as f32 * step - bar * 0.5;
                if x < r.x || x + bar > r.right() {
                    continue;
                }
                let place = Rect::new(x, r.center().y - h * 0.5, bar, h);
                c.fill_rounded_rect(place, CornerRadii::all(bar * 0.5), ink);
            }
        }
    }
    fn lines(&self, c: &mut Canvas<'_>, r: Rect, t: &Theme) {
        let p = &t.palette;
        let steps = ((r.width / 4.) as usize).clamp(12, 220);
        let [low, high] = [0..6, 6..BANDS].map(|part| {
            let n = part.len() as f32;
            self.shown_bands[part].iter().sum::<f32>() / n
        });
        let thick = t.input_border_width();
        for (k, (size, waves, speed)) in [(0.45, 1.5, -0.7), (0.7, 2.2, 0.9), (1., 1.8, 1.3)]
            .into_iter()
            .enumerate()
        {
            let front = k == 2;
            let ink = if self.shown <= 0. {
                p.border_strong
            } else if front {
                p.accent
            } else {
                // Opaque, or the joints would show.
                p.surface.mix(p.accent, 0.28 + 0.14 * k as f32)
            };
            let swing = r.height * 0.46 * size * (0.55 * self.shown + 0.5 * low);
            let at = |i: usize| {
                let x = i as f32 / steps as f32;
                // Held at both ends like a string.
                let hold = (0.5 * TAU * x).sin();
                let hold = hold * hold;
                let y = (TAU * (waves * x + speed * self.phase)).sin()
                    + 0.55 * high * (TAU * (waves * 2.6 * x - self.phase * 1.7)).sin();
                Point::new(r.x + x * r.width, r.center().y + y * hold * swing)
            };
            let mut from = at(0);
            for i in 1..=steps {
                let to = at(i);
                c.draw_line(from, to, if front { thick * 1.4 } else { thick }, ink);
                from = to;
            }
            if self.shown <= 0. {
                break;
            }
        }
    }
    fn circle(&self, c: &mut Canvas<'_>, r: Rect, t: &Theme) {
        let p = &t.palette;
        let edge = r.width.min(r.height) * 0.5;
        let from = edge * 0.72;
        let bar = (edge * 0.035).clamp(1.5, 5.);
        let count = ((TAU * from / (bar * 2.3)) as usize / 2 * 2).clamp(16, 120);
        let center = r.center();
        for i in 0..count {
            let turn = i as f32 / count as f32;
            let at = (1. - 2. * (turn - 0.5).abs()) * (BANDS - 1) as f32;
            let k = at as usize;
            let next = (k + 1).min(BANDS - 1);
            let loud =
                self.shown_bands[k] + (self.shown_bands[next] - self.shown_bands[k]) * at.fract();
            let long = (edge - from - bar) * loud;
            let (sin, cos) = (TAU * (turn + 0.5)).sin_cos();
            let on = |d: f32| Point::new(center.x + d * sin, center.y - d * cos);
            let ink = if loud > 0. { p.accent } else { p.border_strong };
            c.draw_line(on(from), on(from + long.max(0.1)), bar, ink);
        }
    }
}
impl Widget for Waveform {
    fn id(&self) -> WidgetId {
        self.id
    }
    fn wants_tick(&self) -> bool {
        self.is_active()
    }
    fn measure(&self, c: Constraints, ctx: &UiContext<'_>) -> Size {
        let s = ctx.theme.spacing;
        let h = self.height.unwrap_or(s.s8 * 1.5);
        c.constrain(if self.style == WaveformStyle::Circular {
            let d = self.height.unwrap_or(s.s8 * 5.);
            Size::new(d, d)
        } else {
            Size::new(s.s8 * 10., h)
        })
    }
    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        self.bounds = r;
        self.visible = is_visible(r);
        self.motion = !ctx.theme.motion.reduced;
        let p = &ctx.theme.palette;
        let ink = if p.accent.contrast_ratio(p.surface) >= 3. {
            p.accent
        } else {
            p.text
        };
        // Not the level itself: a reader would talk without end.
        let state = if self.paused {
            "Paused"
        } else if self.level > 0. {
            "Sound"
        } else {
            "Silence"
        };
        LayoutNode::new(self.id, "Waveform", WidgetRole::Surface, r)
            .with_contrast(ink, p.surface, true)
            .with_semantics(
                Semantics::new(AccessRole::Image)
                    .named(self.label.as_deref().unwrap_or("Waveform"))
                    .with_text_value(state),
            )
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let r = self.bounds;
        if r.is_empty() || c.current_clip().intersection(&r).is_none() {
            return;
        }
        c.push_clip(r);
        match self.style {
            WaveformStyle::Bars => self.bars(c, r, ctx.theme),
            WaveformStyle::Mirrored => self.mirrored(c, r, ctx.theme),
            WaveformStyle::Line => self.lines(c, r, ctx.theme),
            WaveformStyle::Circular => self.circle(c, r, ctx.theme),
        }
        c.pop_clip();
    }
    fn handle_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        let mut r = EventResponse::IGNORED;
        self.motion = !ctx.theme.motion.reduced;
        if !self.motion {
            // The present level, without the way there.
            if self.shown != self.level && !self.paused {
                self.shown = self.level;
                for i in 0..BANDS {
                    self.shown_bands[i] = self.band(i);
                }
                self.past[self.at] = self.level;
                self.at = (self.at + 1) % MOMENTS;
                r.needs_repaint = true;
            }
            return r;
        }
        if let Event::Tick { dt_ms } = e {
            if self.is_active() && dt_ms.is_finite() && *dt_ms > 0. {
                self.advance(dt_ms.min(250.), ctx.theme);
                r.needs_repaint = true;
            }
        }
        r.request_tick = self.is_active();
        r
    }
}
