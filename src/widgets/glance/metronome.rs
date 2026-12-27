//! A metronome with a pendulum whose weight is pulled to the tempo.
use super::daily_parts::{label, sound};
use super::home_parts::{
    Act, BUTTON, Controls, Deed, PICTURE, Story, Told, Wants, card_access, card_methods, tick,
    word_button, word_width,
};
use super::live_parts::{
    Beat, Field, Tones, button_room, choice_height, choice_place, choices, eases, is_small,
    live_card, story_button,
};
use super::time_parts::fade;
use super::{GlanceCard, GlanceSize, GlanceState};
use crate::{AccessAction, prelude::*};

/// One beat of a [`Metronome`], for a sound.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MetronomeBeat {
    /// The number of the beat in its bar, counted from 0.
    pub number: usize,
    /// Whether it is the first of its bar, which sounds stronger.
    pub first: bool,
    /// How many seconds ago it was. An app that plays sound can start it that much further in.
    pub late: f32,
}

/// The words of a [`Metronome`].
#[derive(Clone, Debug)]
pub struct MetronomeWords {
    /// Names of the button: start, and stop.
    pub buttons: [String; 2],
    /// The button that a person taps in the tempo.
    pub tap: String,
    /// What the weight on the pendulum sets.
    pub tempo: String,
    /// A tempo: "96 BPM".
    pub beats: fn(u16) -> String,
    /// What musicians call a tempo: "Andante".
    pub mark: fn(u16) -> String,
    /// A bar of so many beats: "4/4".
    pub bar: fn(u8) -> String,
}
impl Default for MetronomeWords {
    fn default() -> Self {
        Self {
            buttons: ["Start", "Stop"].map(Into::into),
            tap: "Tap".into(),
            tempo: "Tempo".into(),
            beats: |n| format!("{n} BPM"),
            mark: |n| {
                match n {
                    0..=59 => "Largo",
                    60..=75 => "Adagio",
                    76..=107 => "Andante",
                    108..=119 => "Moderato",
                    120..=167 => "Allegro",
                    _ => "Presto",
                }
                .into()
            },
            bar: |n| match n {
                6 => "6/8".into(),
                n => format!("{n}/4"),
            },
        }
    }
}

/// A metronome. The weight on its pendulum is pulled up for a slow tempo and down for a fast
/// one, and a person can tap the tempo instead.
///
/// It keeps the beat by itself, also where motion is reduced: then only the lights change. Ask
/// [`Self::take_beats`] after each tick to play the sounds.
///
/// ```
/// use rusty_gui::Metronome;
/// let mut beat = Metronome::new("Metronome", 96).with_bar(3);
/// beat.set_running(true);
/// for beat in beat.take_beats() {
///     // Play a click, a stronger one when `beat.first`.
/// }
/// ```
#[derive(Debug)]
pub struct Metronome {
    id: WidgetId,
    card: GlanceCard,
    controls: Controls,
    beat: Beat,
    /// Where the weight is, and how far the pendulum swings out.
    ease: [Animated<f32>; Self::EASES],
    name: String,
    tempo: u16,
    before: Option<u16>,
    bar: u8,
    running: bool,
    /// Beats since the start.
    gone: f64,
    beats: Vec<MetronomeBeat>,
    /// Seconds since the last tap, and the time between the taps before it.
    tapped: Option<f32>,
    taps: Vec<f32>,
    change: Option<u16>,
    words: MetronomeWords,
    places: Story,
}
const WEIGHT: usize = 10;
const TAP: usize = 11;
const BARS: usize = 20;
/// The bars a person can choose.
const CHOICE: [u8; 4] = [2, 3, 4, 6];
/// The slowest and the fastest tempo.
const ENDS: [u16; 2] = [40, 208];
/// Where the weight is at the slowest and at the fastest tempo, on a field of 100.
const WAY: [f32; 2] = [16., 62.];
/// The point around which the pendulum swings.
const PIVOT: f32 = 78.;

impl Metronome {
    const EASES: usize = 2;
    /// A name and the beats in a minute, from 40 to 208.
    pub fn new(name: impl Into<String>, tempo: u16) -> Self {
        Self {
            id: WidgetId::next(),
            card: GlanceCard::new(),
            controls: Controls::default(),
            beat: Beat::default(),
            ease: eases(),
            name: name.into(),
            tempo: tempo.clamp(ENDS[0], ENDS[1]),
            before: None,
            bar: 4,
            running: false,
            gone: 0.,
            beats: Vec::new(),
            tapped: None,
            taps: Vec::new(),
            change: None,
            words: MetronomeWords::default(),
            places: Story::default(),
        }
    }
    /// Beats in a bar, from 1 to 12.
    #[must_use]
    pub fn with_bar(mut self, beats: u8) -> Self {
        self.bar = beats.clamp(1, 12);
        self
    }
    /// Other words.
    #[must_use]
    pub fn with_words(mut self, words: MetronomeWords) -> Self {
        self.words = words;
        self
    }
    /// Beats in a minute, from 40 to 208.
    pub fn set_tempo(&mut self, tempo: u16) {
        self.tempo = tempo.clamp(ENDS[0], ENDS[1]);
    }
    /// Beats in a minute.
    #[must_use]
    pub fn tempo(&self) -> u16 {
        self.tempo
    }
    /// Beats in a bar.
    #[must_use]
    pub fn bar(&self) -> u8 {
        self.bar
    }
    /// Starts it with the first beat of a bar, or stops it.
    pub fn set_running(&mut self, on: bool) {
        if on && !self.running {
            self.gone = 0.;
            self.hear(0, 0.);
        }
        self.running = on;
    }
    /// Whether it beats.
    #[must_use]
    pub fn is_running(&self) -> bool {
        self.running
    }
    /// The beats since the last call.
    pub fn take_beats(&mut self) -> Vec<MetronomeBeat> {
        std::mem::take(&mut self.beats)
    }
    /// The tempo that a person chose since the last call.
    pub fn take_change(&mut self) -> Option<u16> {
        self.change.take()
    }
    card_methods!();

    fn hear(&mut self, beat: u64, late: f32) {
        let number = (beat % u64::from(self.bar)) as usize;
        // An app that never asks does not fill the memory.
        if self.beats.len() < 64 {
            let first = number == 0;
            self.beats.push(MetronomeBeat {
                number,
                first,
                late,
            });
        }
    }
    fn aims(&self) -> [f32; Self::EASES] {
        [Self::height(self.tempo), f32::from(self.running)]
    }
    fn runs(&self) -> Option<f32> {
        if self.tapped.is_some() || (self.running && self.beat.lively) {
            return Some(16.);
        }
        // Without motion it wakes for the beats alone.
        let left = 1. - self.gone.fract() as f32;
        self.running
            .then(|| (left * 60_000. / f32::from(self.tempo)).max(8.))
    }
    fn pass(&mut self, seconds: f32) {
        if let Some(since) = &mut self.tapped {
            *since += seconds;
            if *since > 2.2 {
                self.tapped = None;
                self.taps.clear();
            }
        }
        if !self.running {
            return;
        }
        let speed = f64::from(self.tempo) / 60.;
        let before = self.gone;
        // A window that was asleep goes on from now, and does not catch up.
        self.gone += f64::from(seconds.min(2.)) * speed;
        let last = (self.gone + 1e-4).floor();
        if last > before.floor() {
            let late = ((self.gone - last).max(0.) / speed) as f32;
            self.gone = self.gone.max(last);
            self.hear(last as u64, late);
        }
    }
    fn choose(&mut self, tempo: f32) {
        let was = self.tempo;
        self.set_tempo(sound(tempo, 96.).round().clamp(1., 999.) as u16);
        if self.tempo != was {
            self.change = Some(self.tempo);
        }
    }
    fn act(&mut self, act: Act) {
        match act {
            Act::Press(BUTTON) => self.set_running(!self.running),
            Act::Press(TAP) => {
                if let Some(since) = self.tapped.filter(|s| *s > 0.12) {
                    self.taps.push(since);
                    let from = self.taps.len().saturating_sub(4);
                    let last = &self.taps[from..];
                    let mean = last.iter().sum::<f32>() / last.len() as f32;
                    self.choose(60. / mean);
                }
                self.tapped = Some(0.);
            }
            Act::Press(key) => {
                if let Some(bar) = key.checked_sub(BARS).and_then(|i| CHOICE.get(i)) {
                    self.bar = *bar;
                }
            }
            Act::Drag(_, pos) => {
                self.before.get_or_insert(self.tempo);
                let r = self.places.place(PICTURE);
                let y = (pos.y - r.y) / r.height * 100.;
                let k = ((y - WAY[0]) / (WAY[1] - WAY[0])).clamp(0., 1.);
                let [low, high] = ENDS.map(f32::from);
                self.set_tempo((low * (high / low).powf(k)).round() as u16);
            }
            Act::Drop(_) => {
                if self.before.take().is_some_and(|was| was != self.tempo) {
                    self.change = Some(self.tempo);
                }
            }
            Act::Undo(_) => self.tempo = self.before.take().unwrap_or(self.tempo),
            // Up is faster for the keyboard, as in every field with a number.
            Act::Step(_, n) => self.choose(f32::from(self.tempo) + n as f32),
            Act::End(_, most) => self.choose(f32::from(ENDS[usize::from(most)])),
            Act::Set(_, to) => self.choose(to as f32),
        }
    }
    fn height(tempo: u16) -> f32 {
        let [low, high] = ENDS.map(f32::from);
        let k = (f32::from(tempo) / low).ln() / (high / low).ln();
        WAY[0] + (WAY[1] - WAY[0]) * k
    }
    fn value(&self) -> String {
        if self.card.state().has_value() {
            (self.words.beats)(self.tempo)
        } else {
            "–".into()
        }
    }
    fn detail(&self) -> String {
        let (mark, bar) = ((self.words.mark)(self.tempo), (self.words.bar)(self.bar));
        format!("{mark}  ·  {bar}")
    }
    fn aloud(&self) -> String {
        String::new()
    }
    fn summary(&self) -> String {
        let mark = (self.words.mark)(self.tempo);
        super::spoken([self.name.as_str(), &self.value(), &mark])
    }

    fn arrange(&mut self, r: Rect, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        let wants = Wants {
            bar: choice_height(ctx),
            beside: Some(word_width(false, &self.words.tap, t)),
            small_button: true,
        };
        self.places = Story::arrange_with(&mut self.card, r, ctx, wants, false);
        self.controls.start();
        let usable = self.usable();
        if self.card.size() == GlanceSize::Large {
            let place = self.places.place(PICTURE);
            let step = place.height / 100.;
            let y = place.y + Self::height(self.tempo) * step;
            let grip = Rect::new(
                place.center().x - 13. * step,
                y - 7. * step,
                26. * step,
                14. * step,
            );
            // The whole front takes the finger, wherever the pendulum is.
            let high = WAY[1] - WAY[0] + 20.;
            let front = Rect::new(
                place.center().x - 26. * step,
                place.y + (WAY[0] - 10.) * step,
                52. * step,
                high * step,
            );
            let value = [self.tempo, ENDS[0], ENDS[1], 1].map(f64::from);
            let deed = Deed::Turn(value, self.value());
            let name = &self.words.tempo;
            self.controls.add(WEIGHT, front, name, deed, usable);
            self.controls.grip(grip);
            self.controls.next_row();
            let more = ((ctx.control_height() - self.places.beside.height) * 0.5).max(0.);
            let tap = self.places.beside.inflate(more);
            self.controls
                .add(TAP, tap, &self.words.tap, Deed::Press, usable);
        }
        let name = &self.words.buttons[usize::from(self.running)];
        let room = button_room(&self.places, ctx);
        self.controls.add(BUTTON, room, name, Deed::Press, usable);
        if !self.places.bar.is_empty() {
            self.controls.next_row();
            for (i, bar) in CHOICE.into_iter().enumerate() {
                let place = choice_place(self.places.bar, CHOICE.len(), i, t);
                let deed = Deed::Pick(bar == self.bar);
                self.controls
                    .add(BARS + i, place, (self.words.bar)(bar), deed, usable);
            }
        }
    }
    fn paint_parts(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>, seen: f32) {
        let t = ctx.theme;
        self.paint_body(c, self.card.drawn(PICTURE), ctx, seen);
        let value = self.value();
        let large = self.card.size() == GlanceSize::Large;
        let mark = (self.words.mark)(self.tempo);
        let told = Told {
            name: if large { value.clone() } else { mark.clone() },
            value,
            short: mark,
            more: (self.words.bar)(self.bar),
            detail: self.detail(),
        };
        self.places.paint(c, &self.card, &told, t, seen);
        let icon = if self.running {
            IconName::Stop
        } else {
            IconName::Play
        };
        let parts = (&self.card, &self.controls, self.id);
        story_button(c, parts, icon, Some(t.palette.accent), ctx);
        if self.controls.has(TAP) {
            let look = self.controls.look(self.id, TAP, ctx);
            let can = self.controls.enabled(TAP);
            let words = (None, self.words.tap.as_str());
            word_button(c, self.places.beside, words, (look, None), can, t, seen);
        }
        if !self.places.bar.is_empty() {
            let names = CHOICE.map(self.words.bar);
            let bars = names.iter().enumerate().map(|(i, name)| {
                let look = self.controls.look(self.id, BARS + i, ctx);
                (name.as_str(), self.controls.is_on(BARS + i), look)
            });
            choices(c, self.places.bar, bars, (self.usable(), seen), t);
        }
    }

    fn paint_body(&self, c: &mut Canvas<'_>, r: Rect, ctx: &UiContext<'_>, seen: f32) {
        let t = ctx.theme;
        let ink = Tones::new(t, &self.card);
        let (small, large) = (is_small(&self.card), self.card.size() == GlanceSize::Large);
        let [weight, swing] = self.now();
        let wood = [
            ink.of(1, [0.62, 0.5], 0.09),
            ink.of(1, [0.5, 0.4], 0.085),
            ink.of(1, [0.38, 0.3], 0.07),
        ];
        let accent = ink.state.tint(t.palette.accent, t);
        let mut f = Field::new(c, r, 100.);
        // The case: a pyramid with a side in the shade, on two feet.
        let base = f.area(-33., 91., 66., 5.);
        f.c.draw_elevation_shadow(base, CornerRadii::all(3.), 1, t.mode);
        f.poly(
            &[(-17.5, 5.), (17.5, 5.), (30.5, 88.), (-30.5, 88.)],
            wood[1],
        );
        f.poly(&[(17.5, 5.), (21.5, 8.), (35., 85.), (30.5, 88.)], wood[2]);
        f.poly(&[(-17.5, 5.), (-13.5, 2.), (21., 2.), (17.5, 5.)], wood[0]);
        f.poly(&[(17.5, 5.), (21., 2.), (21.5, 8.)], wood[1]);
        // Grain, so that it is wood and not a plain shape.
        for i in 0..9 {
            let k = i as f32 / 8. * 2. - 1.;
            let bow = (i as f32 * 1.7).sin() * 0.8;
            let line = wood[2].with_alpha(0.28);
            f.line((k * 16.6, 6.), (k * 23. + bow, 48.), 0.35, line);
            f.line((k * 23. + bow, 48.), (k * 29.4, 87.), 0.35, line);
        }
        // The front plate with its scale.
        let night = ink
            .night()
            .mix(ink.steel(0.4), if ink.dark { 0.16 } else { 0.1 });
        f.poly(&[(-14., 9.), (14., 9.), (21., 73.), (-21., 73.)], night);
        let chalk = ink.white().with_alpha(0.75);
        for (i, tempo) in [40, 50, 60, 72, 88, 108, 132, 160, 184, 208]
            .into_iter()
            .enumerate()
        {
            let y = Self::height(tempo);
            let half = 14. + (y - 9.) * 7. / 64. - 1.8;
            // A line at one side, and the number at the other.
            let side = if i % 2 == 0 { -1. } else { 1. };
            f.line((-side * half, y), (-side * (half - 6.), y), 0.55, chalk);
            if !large {
                f.line((side * half, y), (side * (half - 6.), y), 0.55, chalk);
            } else {
                let o = f.at(side * (half - 5.), y);
                let font = (t.type_scale.meta, FontWeight::Medium);
                let words = tempo.to_string();
                label(f.c, o, &words, font, ink.white().with_alpha(0.8 * seen));
            }
        }
        f.rect([-33., 86.6, 66., 5.4], 1.6, wood[0]);
        f.rect([-33., 90.2, 66., 1.8], 0.9, wood[2]);
        for x in [-27., 19.] {
            f.rect([x, 92., 8., 2.6], 1., ink.night());
        }
        // The pendulum passes its middle on the beat.
        let turn = (self.gone * std::f64::consts::PI).sin() as f32;
        let lively = if self.beat.lively { 1. } else { 0. };
        let angle = turn * 0.4 * swing * lively;
        let (sin, cos) = angle.sin_cos();
        let on = |along: f32, off: f32| {
            let up = PIVOT - along;
            (up * sin + off * cos, PIVOT - up * cos + off * sin)
        };
        let shade = ink.night().with_alpha(0.3);
        let (a, b) = (on(6., 0.), on(PIVOT, 0.));
        f.line((a.0 + 1.2, a.1 + 1.), (b.0 + 1.2, b.1 + 1.), 1.5, shade);
        f.line(on(6., 0.), on(PIVOT, 0.), 1.7, ink.steel(0.85));
        f.line(on(6., -0.4), on(PIVOT, -0.4), 0.5, ink.white());
        let block = |f: &mut Field<'_, '_>, dx: f32, grow: f32, color: Color| {
            let at = |along: f32, off: f32| {
                let (x, y) = on(weight + along * grow, off * grow);
                (x + dx, y + dx)
            };
            f.poly(
                &[at(-5., -7.6), at(-5., 7.6), at(5., 5.), at(5., -5.)],
                color,
            );
        };
        let look = self.controls.look(self.id, WEIGHT, ctx);
        let grow = if look.press { 1.1 } else { 1. };
        block(&mut f, 1., grow, shade);
        block(&mut f, 0., grow, accent.mix(ink.night(), 0.25));
        let face = if look.hover {
            accent.mix(ink.white(), 0.16)
        } else {
            accent
        };
        block(&mut f, 0., grow * 0.86, face);
        if look.focus {
            let o = f.at(on(weight, 0.).0, on(weight, 0.).1);
            let place = super::daily_parts::around(o, 19. * f.scale);
            let round = CornerRadii::all(t.radii.control());
            f.c.draw_focus_ring(place, round, t.focus_width, 0., t.palette.focus);
        }
        let hub = f.at(0., PIVOT);
        let hub = super::daily_parts::around(hub, 9. * f.scale);
        fade(
            f.c,
            hub,
            hub.width * 0.5,
            &[(0., ink.steel(1.)), (1., ink.steel(0.35))],
        );
        if small {
            return;
        }
        // A light for each beat of the bar, at the side.
        let count = f32::from(self.bar);
        let here = self.gone.floor() as u64 % u64::from(self.bar);
        let step = (78. / count).min(15.);
        for i in 0..self.bar {
            let y = 48. + (f32::from(i) - (count - 1.) * 0.5) * step;
            let on = self.running && u64::from(i) == here;
            let size = if i == 0 { 3.6 } else { 2.6 };
            let x = if large { -52. } else { -44. };
            let quiet = t.palette.neutral_scale.step(if ink.dark { 6 } else { 5 });
            if on {
                let left = 1. - self.gone.fract() as f32;
                f.light((x, y), [size * 3.4; 2], accent, 0.5 * left);
            }
            f.dot(x, y, size, if on { accent } else { quiet });
        }
    }
}
live_card!(Metronome);
