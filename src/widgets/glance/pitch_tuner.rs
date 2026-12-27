//! A tuner: the note that sounds, how far it is off, and stripes that stand still when it is right.
use super::daily_parts::{label, sound};
use super::home_parts::{
    Act, Controls, Deed, PICTURE, Story, Told, Wants, card_access, card_methods, on_ring, tick,
};
use super::live_parts::{
    Beat, Tones, choice_place, choices, choices_height, eases, is_small, live_card, paint_news,
};
use super::{GlanceCard, GlanceSize, GlanceState};
use crate::{AccessAction, prelude::*};

/// A string of an instrument, for a [`PitchTuner`].
#[derive(Clone, Debug, PartialEq)]
pub struct TunerString {
    /// Its note: "E2".
    pub name: String,
    /// How it sounds when it is right, in hertz.
    pub hertz: f32,
}
impl TunerString {
    /// A name and its pitch in hertz.
    pub fn new(name: impl Into<String>, hertz: f32) -> Self {
        Self {
            name: name.into(),
            hertz: sound(hertz, 440.).clamp(8., 20_000.),
        }
    }
    /// The six strings of a guitar.
    #[must_use]
    pub fn guitar() -> [Self; 6] {
        [
            ("E2", 82.41),
            ("A2", 110.),
            ("D3", 146.83),
            ("G3", 196.),
            ("B3", 246.94),
            ("E4", 329.63),
        ]
        .map(|(name, hertz)| Self::new(name, hertz))
    }
    /// The four strings of a ukulele.
    #[must_use]
    pub fn ukulele() -> [Self; 4] {
        [("G4", 392.), ("C4", 261.63), ("E4", 329.63), ("A4", 440.)]
            .map(|(name, hertz)| Self::new(name, hertz))
    }
    /// The four strings of a violin.
    #[must_use]
    pub fn violin() -> [Self; 4] {
        [("G3", 196.), ("D4", 293.66), ("A4", 440.), ("E5", 659.26)]
            .map(|(name, hertz)| Self::new(name, hertz))
    }
}

/// The words of a [`PitchTuner`].
#[derive(Clone, Debug)]
pub struct TunerWords {
    /// The twelve notes, beginning with C.
    pub notes: [String; 12],
    /// Too low, right, and too high.
    pub hints: [String; 3],
    /// While nothing sounds.
    pub listen: String,
    /// How far it is off: "−12 cents".
    pub cents: fn(i32) -> String,
}
impl Default for TunerWords {
    fn default() -> Self {
        let notes = [
            "C", "C♯", "D", "D♯", "E", "F", "F♯", "G", "G♯", "A", "A♯", "B",
        ];
        Self {
            notes: notes.map(Into::into),
            hints: ["Too low", "In tune", "Too high"].map(Into::into),
            listen: "Play a note".into(),
            cents: |n| match n {
                0 => "0 cents".into(),
                n if n > 0 => format!("+{n} cents"),
                n => format!("−{} cents", -n),
            },
        }
    }
}

/// A tuner. The app listens and says the pitch; the card says which note it is, turns the needle
/// and lets stripes run: to the left while it is too low, to the right while it is too high, and
/// not at all when it is right.
///
/// ```
/// use rusty_gui::{PitchTuner, TunerString};
/// let mut tuner = PitchTuner::new("Guitar").with_strings(TunerString::guitar());
/// tuner.set_pitch(Some(109.2));
/// assert_eq!(tuner.note(), "A2");
/// assert_eq!(tuner.cents(), Some(-13));
/// ```
#[derive(Debug)]
pub struct PitchTuner {
    id: WidgetId,
    card: GlanceCard,
    controls: Controls,
    beat: Beat,
    /// The needle, whether something sounds, and whether it is right.
    ease: [Animated<f32>; Self::EASES],
    name: String,
    strings: Vec<TunerString>,
    /// The string that a person holds on to. Otherwise the nearest one counts.
    held: Option<usize>,
    pitch: Option<f32>,
    /// The pitch of the A above middle C.
    concert: f32,
    tolerance: f32,
    reached: bool,
    words: TunerWords,
    places: Story,
}
const STRINGS: usize = 20;
/// Strings that have room.
const MOST: usize = 8;
/// The end of the scale in cents.
const FAR: f32 = 50.;

impl PitchTuner {
    const EASES: usize = 3;
    /// A tuner for every note.
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            id: WidgetId::next(),
            card: GlanceCard::new(),
            controls: Controls::default(),
            beat: Beat::default(),
            ease: eases(),
            name: name.into(),
            strings: Vec::new(),
            held: None,
            pitch: None,
            concert: 440.,
            tolerance: 4.,
            reached: false,
            words: TunerWords::default(),
            places: Story::default(),
        }
    }
    /// The strings of an instrument. Then a note counts for the nearest of them. Eight have room.
    #[must_use]
    pub fn with_strings(mut self, strings: impl IntoIterator<Item = TunerString>) -> Self {
        self.strings = strings.into_iter().take(MOST).collect();
        self
    }
    /// The pitch of the A above middle C, usually 440. For a tuner without strings.
    #[must_use]
    pub fn with_concert_pitch(mut self, hertz: f32) -> Self {
        self.concert = sound(hertz, 440.).clamp(380., 500.);
        self
    }
    /// How many cents still count as right.
    #[must_use]
    pub fn with_tolerance(mut self, cents: f32) -> Self {
        self.tolerance = sound(cents, 4.).clamp(0.5, 25.);
        self
    }
    /// Other words.
    #[must_use]
    pub fn with_words(mut self, words: TunerWords) -> Self {
        self.words = words;
        self
    }
    /// The pitch that sounds in hertz, or `None` while it is quiet.
    pub fn set_pitch(&mut self, hertz: Option<f32>) {
        let was = self.is_right();
        let heard = |h: &f32| h.is_finite() && *h > 8. && *h < 20_000.;
        self.pitch = hertz.filter(heard);
        self.reached = self.is_right() && (self.reached || !was);
    }
    /// Holds on to one string, or lets the nearest one count again.
    pub fn set_string(&mut self, i: Option<usize>) {
        self.held = i.filter(|i| *i < self.strings.len());
    }
    /// The string that sounds, or the one a person holds on to.
    #[must_use]
    pub fn string(&self) -> Option<usize> {
        self.held.or_else(|| {
            let pitch = self.pitch?;
            let off = |s: &TunerString| (pitch / s.hertz).log2().abs();
            let all = self.strings.iter().enumerate();
            all.min_by(|a, b| off(a.1).total_cmp(&off(b.1)))
                .map(|s| s.0)
        })
    }
    /// The note that is meant: "A2", or empty while it is quiet.
    #[must_use]
    pub fn note(&self) -> String {
        self.target().map_or(String::new(), |t| t.0)
    }
    /// How far the pitch is from it, in hundredths of a half tone.
    #[must_use]
    pub fn cents(&self) -> Option<i32> {
        self.off().map(|c| c.round() as i32)
    }
    /// Whether it sounds and is right.
    #[must_use]
    pub fn is_right(&self) -> bool {
        self.off().is_some_and(|c| c.abs() <= self.tolerance)
    }
    /// Whether it became right since the last call.
    pub fn take_right(&mut self) -> bool {
        std::mem::take(&mut self.reached)
    }
    card_methods!();

    /// The name and the pitch of the note that is meant.
    fn target(&self) -> Option<(String, f32)> {
        if let Some(string) = self.string() {
            let string = &self.strings[string];
            return Some((string.name.clone(), string.hertz));
        }
        let steps = (12. * (self.pitch? / self.concert).log2()).round();
        // Nine half tones above C of the fourth octave.
        let number = steps as i32 + 9;
        let note = &self.words.notes[number.rem_euclid(12) as usize];
        let name = format!("{note}{}", 4 + number.div_euclid(12));
        Some((name, self.concert * 2_f32.powf(steps / 12.)))
    }
    fn off(&self) -> Option<f32> {
        let (_, hertz) = self.target()?;
        Some(1200. * (self.pitch.filter(|_| self.known())? / hertz).log2())
    }
    fn known(&self) -> bool {
        self.card.state().has_value()
    }
    fn aims(&self) -> [f32; Self::EASES] {
        let off = self.off();
        [
            off.unwrap_or(-FAR).clamp(-FAR, FAR),
            f32::from(off.is_some()),
            f32::from(self.is_right()),
        ]
    }
    fn runs(&self) -> Option<f32> {
        let sounds = self.beat.lively && self.card.state().is_live() && self.pitch.is_some();
        // Stripes that stand still need no pictures.
        (sounds && !self.is_right()).then_some(33.)
    }
    fn pass(&mut self, seconds: f32) {
        let off = self.off().unwrap_or(0.).clamp(-FAR, FAR);
        self.beat.clock += seconds.min(0.1) * off / 18.;
    }
    fn act(&mut self, act: Act) {
        if let Act::Press(key) = act {
            let i = key - STRINGS;
            self.set_string((self.held != Some(i)).then_some(i));
        }
    }
    fn hint(&self) -> &str {
        match self.off() {
            None => &self.words.listen,
            Some(_) if self.is_right() => &self.words.hints[1],
            Some(off) => &self.words.hints[if off < 0. { 0 } else { 2 }],
        }
    }
    fn aloud(&self) -> String {
        match self.pitch {
            Some(_) => super::spoken([self.note().as_str(), self.hint()]),
            None => String::new(),
        }
    }
    fn summary(&self) -> String {
        super::spoken([self.name.as_str(), &self.note(), self.hint()])
    }

    fn arrange(&mut self, r: Rect, ctx: &UiContext<'_>) {
        let bar = if self.strings.is_empty() {
            0.
        } else {
            choices_height(r.width, self.strings.len(), ctx)
        };
        let wants = Wants {
            bar,
            ..Wants::default()
        };
        self.places = Story::arrange_with(&mut self.card, r, ctx, wants, false);
        self.controls.start();
        if self.places.bar.is_empty() {
            return;
        }
        for (i, string) in self.strings.iter().enumerate() {
            let place = choice_place(self.places.bar, self.strings.len(), i, ctx.theme);
            let deed = Deed::Toggle(self.held == Some(i));
            self.controls
                .add(STRINGS + i, place, &string.name, deed, self.usable());
        }
    }
    fn paint_parts(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>, seen: f32) {
        let t = ctx.theme;
        self.paint_dial(c, self.card.drawn(PICTURE), t, seen);
        let cents = self.cents().map(self.words.cents);
        let hint = self.hint();
        let note = self.note();
        let mut told = Told {
            name: hint.to_owned(),
            value: if note.is_empty() || !self.known() {
                "–".into()
            } else {
                note
            },
            short: hint.to_owned(),
            more: String::new(),
            detail: cents.unwrap_or_else(|| self.name.clone()),
        };
        if self.card.size() == GlanceSize::Medium && self.known() {
            // The note stands in the picture.
            told.value = hint.to_owned();
            told.name.clone_from(&told.detail);
        }
        paint_news(c, &self.card, &self.places, (&mut told, ""), t, seen);
        if !self.places.bar.is_empty() {
            let here = self.string();
            let strings = self.strings.iter().enumerate().map(|(i, string)| {
                let look = self.controls.look(self.id, STRINGS + i, ctx);
                (string.name.as_str(), here == Some(i), look)
            });
            choices(c, self.places.bar, strings, (self.usable(), seen), t);
        }
    }

    fn paint_dial(&self, c: &mut Canvas<'_>, r: Rect, t: &Theme, seen: f32) {
        let (p, s) = (&t.palette, t.spacing);
        let ink = Tones::new(t, &self.card);
        let (small, large) = (is_small(&self.card), self.card.size() == GlanceSize::Large);
        let [cents, loud, right] = self.now();
        let warm = ink.of(1, [0.64, 0.76], 0.17);
        let good = ink.of(5, [0.6, 0.78], 0.17);
        let tone = p.neutral_scale.step(7).mix(warm.mix(good, right), loud);
        // The stripes lie below the scale.
        let high = (r.height * if small { 0.17 } else { 0.15 }).round();
        let strip = Rect::new(r.x + s.s2, r.bottom() - high - s.s1, r.width - s.s4, high);
        let round = CornerRadii::all((high * 0.5).min(t.radii.control()));
        c.fill_rounded_rect(strip, round, super::home_parts::well(t));
        let rows = [(1., 0.5), (2., 0.5)];
        let row = strip.height / rows.len() as f32;
        for (i, (many, _)) in rows.into_iter().enumerate() {
            let step = strip.width / (6. * many);
            let shift = (self.beat.clock * step).rem_euclid(step * 2.);
            let mut x = strip.x - step * 2. + shift;
            while x < strip.right() {
                let (a, b) = (x.max(strip.x + 2.), (x + step).min(strip.right() - 2.));
                if b > a {
                    // They fade towards both ends.
                    let k = ((a + b) * 0.5 - strip.center().x).abs() / (strip.width * 0.5);
                    let y = strip.y + 2. + (row - 1.) * i as f32;
                    let bar = Rect::new(a, y, b - a, row - 3.);
                    let show = (1. - k * k) * (0.25 + 0.75 * loud);
                    c.fill_rounded_rect(bar, CornerRadii::all(2.), tone.with_alpha(show));
                }
                x += step * 2.;
            }
        }
        // The scale: a wide arc over it.
        let area = Rect::new(r.x, r.y, r.width, strip.y - r.y - s.s2);
        let reach = (area.height * 1.18).min(area.width * 0.62);
        let o = Point::new(area.center().x, area.y + s.s1 + reach);
        let span = 0.14;
        let turn = |cents: f32| cents / FAR * span;
        let wide = if small { 4. } else { 6. };
        super::home_parts::band(
            c,
            o,
            reach - wide * 0.5,
            wide,
            [turn(-FAR), turn(FAR)],
            super::home_parts::well(t),
        );
        let ends = [turn(-self.tolerance - 1.), turn(self.tolerance + 1.)];
        super::home_parts::band(c, o, reach - wide * 0.5, wide, ends, good);
        for i in -10..=10 {
            let cents = i as f32 * 5.;
            let main = i % 5 == 0;
            if small && !main {
                continue;
            }
            let long = if main { s.s2 } else { s.s1 };
            let far = reach - wide - s.s1;
            let color = if main { p.muted } else { p.border };
            c.draw_line(
                on_ring(o, far, turn(cents)),
                on_ring(o, far - long, turn(cents)),
                1.4,
                color,
            );
        }
        let near = reach * if small { 0.62 } else { 0.66 };
        let (a, b) = (
            on_ring(o, near, turn(cents)),
            on_ring(o, reach + 1., turn(cents)),
        );
        let needle = tone;
        c.draw_line(a, b, if small { 2.5 } else { 3.5 }, needle);
        c.fill_circle(b, if small { 3.5 } else { 5.5 }, needle);
        c.fill_circle(b, if small { 1.5 } else { 2.5 }, p.surface);
        if small {
            return;
        }
        let note = self.note();
        let shown = if note.is_empty() || !self.known() {
            "–"
        } else {
            &note
        };
        let size = t.type_scale.display * if large { 1.7 } else { 1.1 };
        let y = area.y + area.height * if large { 0.7 } else { 0.72 };
        let color = self.card.state().ink(t).mix(good, right).with_alpha(seen);
        label(
            c,
            Point::new(o.x, y),
            shown,
            (size, FontWeight::SemiBold),
            color,
        );
        if large {
            // Flat and sharp, where the needle goes for them.
            let font = (t.type_scale.heading, FontWeight::Regular);
            for (side, sign) in [(-1., "♭"), (1., "♯")] {
                let at = on_ring(o, reach * 0.8, turn(side * (FAR + 6.)));
                label(c, at, sign, font, p.muted.with_alpha(seen));
            }
        }
    }
}
live_card!(PitchTuner);
