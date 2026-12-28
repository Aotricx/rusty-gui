//! Drum pads of colored glass that light up when they are struck, and a loop of 16 steps.
use super::home_parts::{
    Act, BUTTON, Controls, Deed, Look, PICTURE, Story, Told, Wants, card_access, card_methods,
    ink_on, text, tick, word_button, word_width,
};
use super::live_parts::{Beat, Tones, button_room, eases, is_small, live_card, story_button};
use super::time_parts::fade;
use super::{GlanceCard, GlanceSize, GlanceState};
use crate::{AccessAction, prelude::*};

/// Steps of the loop.
pub const DRUM_STEPS: usize = 16;

/// One pad: its name, and its color as a number of
/// [`data_color`](crate::theme_presets::data_color).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DrumPad {
    name: String,
    color: usize,
    steps: [bool; DRUM_STEPS],
}
impl DrumPad {
    /// A pad, such as "Kick" in color 1.
    pub fn new(name: impl Into<String>, color: usize) -> Self {
        Self {
            name: name.into(),
            color,
            steps: [false; DRUM_STEPS],
        }
    }
    /// The steps of the loop at which it plays, from 0 to 15. Every fourth one is a beat.
    #[must_use]
    pub fn with_steps(mut self, steps: impl IntoIterator<Item = usize>) -> Self {
        for step in steps {
            if let Some(on) = self.steps.get_mut(step) {
                *on = true;
            }
        }
        self
    }
}

/// The words of a [`DrumPads`].
#[derive(Clone, Debug)]
pub struct DrumWords {
    /// While it is silent, plays, and takes what you play into the loop.
    pub stages: [String; 3],
    /// Names of the buttons: play, stop, record, clear.
    pub buttons: [String; 4],
    /// The speed: "96 BPM".
    pub tempo: fn(f32) -> String,
}
impl Default for DrumWords {
    fn default() -> Self {
        Self {
            stages: ["Ready", "Playing", "Recording"].map(Into::into),
            buttons: ["Play", "Stop", "Record", "Clear"].map(Into::into),
            tempo: |bpm| format!("{bpm:.0} BPM"),
        }
    }
}

/// Up to eight pads to play with the mouse, with every finger and with the keyboard.
///
/// The card makes no sound itself. Play your sample for each number of [`Self::take_hits`], for
/// those a person strikes and those of the loop. While it records, what is struck joins the loop
/// at the nearest step.
///
/// ```
/// use rusty_gui::{DrumPad, DrumPads};
/// let mut pads = DrumPads::new("Studio", [
///     DrumPad::new("Kick", 1).with_steps([0, 6, 8]),
///     DrumPad::new("Snare", 4).with_steps([4, 12]),
/// ])
/// .with_tempo(96.);
/// pads.hit(1); // From another instrument.
/// for pad in pads.take_hits() {
///     println!("play sample {pad}");
/// }
/// ```
#[derive(Debug)]
pub struct DrumPads {
    id: WidgetId,
    card: GlanceCard,
    controls: Controls,
    beat: Beat,
    /// The light of the table while it plays.
    ease: [Animated<f32>; Self::EASES],
    name: String,
    pads: Vec<DrumPad>,
    tempo: f32,
    /// Where the loop is, in steps.
    at: f64,
    playing: bool,
    recording: bool,
    /// A step that was played by hand a moment before its time.
    ahead: Option<(usize, usize)>,
    glow: [f32; MOST],
    hits: Vec<usize>,
    changed: bool,
    words: DrumWords,
    places: Story,
    /// Pads a finger finds beside each other in the picture.
    across: usize,
}
const MORE: usize = 4;
const PAD: usize = 10;
const MOST: usize = 8;
/// Seconds until the light of a pad is gone.
const FADE: f32 = 0.45;
/// From the edge of a pad to its name.
const NAME_IN: f32 = 7.;

impl DrumPads {
    const EASES: usize = 1;
    /// The name of the set and its pads.
    pub fn new(name: impl Into<String>, pads: impl IntoIterator<Item = DrumPad>) -> Self {
        Self {
            id: WidgetId::next(),
            card: GlanceCard::new(),
            controls: Controls::default(),
            beat: Beat::default(),
            ease: eases(),
            name: name.into(),
            pads: pads.into_iter().take(MOST).collect(),
            tempo: 100.,
            at: 0.,
            playing: false,
            recording: false,
            ahead: None,
            glow: [0.; MOST],
            hits: Vec::new(),
            changed: false,
            words: DrumWords::default(),
            places: Story::default(),
            across: MOST,
        }
    }
    /// Beats in a minute.
    #[must_use]
    pub fn with_tempo(mut self, bpm: f32) -> Self {
        self.set_tempo(bpm);
        self
    }
    /// Whether the loop plays.
    #[must_use]
    pub fn with_playing(mut self, on: bool) -> Self {
        self.set_playing(on);
        self
    }
    /// Your own words.
    #[must_use]
    pub fn with_words(mut self, words: DrumWords) -> Self {
        self.words = words;
        self
    }
    /// Beats in a minute, from 30 to 300.
    pub fn set_tempo(&mut self, bpm: f32) {
        if bpm.is_finite() {
            self.tempo = bpm.clamp(30., 300.);
        }
    }
    /// Plays the loop from its start, or stops it.
    pub fn set_playing(&mut self, on: bool) {
        if on && !self.playing {
            self.at = 0.;
            self.playing = true;
            self.play_step(0);
        }
        self.playing = on;
        self.recording &= on;
        self.ahead = None;
    }
    /// Whether what is struck joins the loop. It only does while the loop plays.
    pub fn set_recording(&mut self, on: bool) {
        self.recording = on && self.playing;
    }
    /// Whether the loop plays.
    #[must_use]
    pub fn is_playing(&self) -> bool {
        self.playing
    }
    /// Whether what is struck joins the loop.
    #[must_use]
    pub fn is_recording(&self) -> bool {
        self.recording
    }
    /// Strikes a pad, as a person would.
    pub fn hit(&mut self, pad: usize) {
        if pad >= self.pads.len() {
            return;
        }
        if self.recording {
            let step = self.at.round() as usize;
            let early = step as f64 > self.at;
            let step = step % DRUM_STEPS;
            self.pads[pad].steps[step] = true;
            self.ahead = early.then_some((pad, step));
            self.changed = true;
        }
        self.sound(pad);
    }
    /// The steps at which each pad plays, in the order of the pads.
    #[must_use]
    pub fn steps(&self, pad: usize) -> Option<[bool; DRUM_STEPS]> {
        self.pads.get(pad).map(|p| p.steps)
    }
    /// Empties the loop.
    pub fn clear(&mut self) {
        for pad in &mut self.pads {
            pad.steps = [false; DRUM_STEPS];
        }
        self.changed = true;
    }
    /// The pads that sounded since the last call, in order. Play a sample for each.
    pub fn take_hits(&mut self) -> Vec<usize> {
        std::mem::take(&mut self.hits)
    }
    /// Whether the loop is another one since the last call, so that you can save it.
    pub fn take_changed(&mut self) -> bool {
        std::mem::take(&mut self.changed)
    }
    card_methods!();

    fn sound(&mut self, pad: usize) {
        self.glow[pad] = 1.;
        // An app that never asks does not fill the memory.
        if self.hits.len() < 256 {
            self.hits.push(pad);
        }
    }
    fn play_step(&mut self, step: usize) {
        for pad in 0..self.pads.len() {
            let played = self.ahead == Some((pad, step));
            if self.pads[pad].steps[step] && !played {
                self.sound(pad);
            }
        }
        self.ahead = None;
    }
    fn is_empty(&self) -> bool {
        self.pads.iter().all(|p| p.steps.iter().all(|on| !on))
    }
    fn aims(&self) -> [f32; Self::EASES] {
        [f32::from(self.playing)]
    }
    fn runs(&self) -> Option<f32> {
        if self.playing {
            return Some(16.);
        }
        let lit = self.glow.iter().any(|g| *g > 0.);
        lit.then_some(if self.beat.lively { 16. } else { 160. })
    }
    fn pass(&mut self, seconds: f32) {
        for glow in &mut self.glow {
            *glow = (*glow - seconds / FADE).max(0.);
        }
        if !self.playing {
            return;
        }
        let before = self.at.floor() as usize;
        self.at += f64::from(seconds.min(2.)) * f64::from(self.tempo) / 15.;
        for step in before + 1..=self.at.floor() as usize {
            self.play_step(step % DRUM_STEPS);
        }
        self.at %= DRUM_STEPS as f64;
    }
    fn act(&mut self, act: Act) {
        match act {
            Act::Press(BUTTON) => {
                let on = !self.playing;
                self.set_playing(on);
            }
            Act::Press(MORE) if self.playing => self.recording = !self.recording,
            Act::Press(MORE) => self.clear(),
            Act::Press(key) => self.hit(key - PAD),
            _ => {}
        }
    }
    fn status(&self) -> &str {
        let [ready, playing, recording] = &self.words.stages;
        match (self.playing, self.recording) {
            (_, true) => recording,
            (true, _) => playing,
            _ => ready,
        }
    }
    fn aloud(&self) -> String {
        String::new()
    }
    fn summary(&self) -> String {
        if !self.card.state().has_value() {
            return self.name.clone();
        }
        let tempo = (self.words.tempo)(self.tempo);
        super::spoken([self.name.as_str(), self.status(), &tempo])
    }
    /// How many pads stand in a row and how many rows there are.
    fn field(&self) -> (usize, usize) {
        let count = self.pads.len();
        match self.card.size() {
            GlanceSize::Small => (count.clamp(1, 2), count.clamp(1, 4).div_ceil(2)),
            _ if count <= 4 => (count.clamp(1, 2), count.max(1).div_ceil(2)),
            _ => (count.div_ceil(2).min(self.across), 2),
        }
    }
    /// The part of the picture with the pads, and the one with the loop.
    fn halves(&self, r: Rect, t: &Theme) -> (Rect, Rect) {
        let edge = t.spacing.s1;
        if self.card.size() == GlanceSize::Large {
            let low = (self.pads.len() as f32 * 6. + t.spacing.s3).min(r.height * 0.3);
            let pads = Rect::new(
                r.x + edge,
                r.y + edge,
                r.width - edge * 2.,
                r.height - low - edge,
            );
            (pads, Rect::new(r.x, pads.bottom(), r.width, low))
        } else if is_small(&self.card) {
            // The whole picture is for the fingers.
            (r, Rect::ZERO)
        } else {
            (r.inset(Insets::all(edge)), Rect::ZERO)
        }
    }
    /// Where a pad can be struck. They touch each other, so that no strike falls between them.
    fn cell(&self, pads: Rect, i: usize) -> Rect {
        let (wide, high) = self.field();
        let (w, h) = (pads.width / wide as f32, pads.height / high as f32);
        let (x, y) = ((i % wide) as f32, (i / wide) as f32);
        Rect::new(pads.x + w * x, pads.y + h * y, w, h)
    }

    fn arrange(&mut self, r: Rect, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        let word = &self.words.buttons[if self.playing { 2 } else { 3 }];
        let [.., record, clear] = &self.words.buttons;
        let wide = word_width(false, record, t).max(word_width(false, clear, t));
        let wants = Wants {
            bar: 0.,
            beside: Some(wide),
            small_button: false,
        };
        self.places = Story::arrange_with(&mut self.card, r, ctx, wants, false);
        self.controls.start();
        let usable = self.usable();
        let (pads, _) = self.halves(self.places.place(PICTURE), t);
        let least = if ctx.compact {
            ctx.control_height()
        } else {
            24.
        };
        self.across = ((pads.width / least) as usize).max(1);
        let (wide, high) = self.field();
        for (i, pad) in self.pads.iter().enumerate().take(wide * high) {
            let cell = self.cell(pads, i);
            self.controls
                .add(PAD + i, cell, &pad.name, Deed::Cell(wide), usable);
        }
        if !self.places.beside.is_empty() {
            let more = ((ctx.control_height() - self.places.beside.height) * 0.5).max(0.);
            let place = self.places.beside.inflate(more);
            let deed = if self.playing {
                Deed::Toggle(self.recording)
            } else {
                Deed::Press
            };
            let on = usable && (self.playing || !self.is_empty());
            self.controls.add(MORE, place, word, deed, on);
        }
        let name = &self.words.buttons[usize::from(self.playing)];
        let place = button_room(&self.places, ctx);
        self.controls.add(BUTTON, place, name, Deed::Press, usable);
    }
    fn paint_parts(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>, seen: f32) {
        let t = ctx.theme;
        let picture = self.card.drawn(PICTURE);
        self.card
            .paint_picture(c, picture, None, t, |c, r| self.paint_pads(c, r, ctx, seen));
        let known = self.card.state().has_value();
        let tempo = (self.words.tempo)(self.tempo);
        let status = self.status().to_owned();
        let told = Told {
            name: self.name.clone(),
            value: if known { tempo.clone() } else { "–".into() },
            short: self.name.clone(),
            more: status.clone(),
            detail: format!("{status}  ·  {tempo}"),
        };
        self.places.paint(c, &self.card, &told, t, seen);
        if self.controls.has(MORE) {
            let look = self.controls.look(self.id, MORE, ctx);
            let can = self.controls.enabled(MORE);
            let words = &self.words.buttons[if self.playing { 2 } else { 3 }];
            let ink = Tones::new(t, &self.card);
            let tone = self.recording.then(|| ink.of(7, [0.62, 0.7], 0.18));
            let place = self.places.beside;
            word_button(c, place, (None, words), (look, tone), can, t, seen);
        }
        let icon = if self.playing {
            IconName::Stop
        } else {
            IconName::Play
        };
        let own = (&self.card, &self.controls, self.id);
        story_button(c, own, icon, None, ctx);
    }

    fn paint_pads(&self, c: &mut Canvas<'_>, r: Rect, ctx: &UiContext<'_>, seen: f32) {
        let t = ctx.theme;
        let ink = Tones::new(t, &self.card);
        let table = [
            (0., ink.of(6, [0.88, 0.17], 0.02)),
            (1., ink.of(6, [0.8, 0.11], 0.025)),
        ];
        fade(c, r, 0., &table);
        let (pads, lower) = self.halves(r, t);
        let (wide, high) = self.field();
        let gap = if is_small(&self.card) { 4. } else { 3. };
        let shown = self.pads.iter().take(wide * high).enumerate();
        // The light of a struck pad falls on the table and on the pads around it.
        for (i, pad) in shown.clone() {
            let glow = self.glow[i];
            if glow > 0. {
                let cell = self.cell(pads, i);
                let color = ink.of(pad.color, [0.74, 0.72], 0.18);
                let reach = Point::new(cell.width * 1.5, cell.height * 1.5);
                super::home_parts::light(c, r, 0., cell.center(), reach, color, glow);
            }
        }
        // Names that would be cut are left out, all of them.
        let room = self.cell(pads, 0).width - gap * 2. - NAME_IN * 2.;
        let size = t.type_scale.meta;
        let fits = |pad: &DrumPad| {
            crate::font::measure_text(&pad.name, size, FontWeight::Medium).width <= room
        };
        let named = !is_small(&self.card) && shown.clone().all(|(_, pad)| fits(pad));
        for (i, pad) in shown {
            let cell = self.cell(pads, i);
            let look = self.controls.look(self.id, PAD + i, ctx);
            self.paint_pad(
                c,
                cell.inset(Insets::all(gap)),
                (pad, i, named),
                look,
                &ink,
                seen,
            );
        }
        self.paint_loop(c, lower, &ink, seen);
    }
    fn paint_pad(
        &self,
        c: &mut Canvas<'_>,
        r: Rect,
        (pad, i, named): (&DrumPad, usize, bool),
        look: Look,
        ink: &Tones<'_>,
        seen: f32,
    ) {
        let t = ink.t;
        let glow = self.glow[i];
        // It gives way under the finger.
        let r = if look.press {
            Rect::new(r.x + 1., r.y + 1.5, r.width - 2., r.height - 2.)
        } else {
            r
        };
        let corner = (r.width.min(r.height) * 0.2).min(t.radii.lg);
        let round = CornerRadii::all(corner);
        let rest = ink.of(pad.color, [0.8, 0.42], 0.1);
        let lit = ink.of(pad.color, [0.86, 0.82], 0.17);
        let fill = rest.mix(lit, glow);
        let below = Rect::new(r.x, r.y + 2.5, r.width, r.height);
        c.fill_rounded_rect(below, round, rest.mix(ink.night(), 0.45));
        c.fill_rounded_rect(r, round, fill);
        // Glass: light at the upper edge, and a softer field inside.
        let inner = r.inset(Insets::all(corner * 0.42));
        let soft = CornerRadii::all(corner * 0.6);
        let white = ink.white();
        c.fill_rounded_rect(
            inner,
            soft,
            white.with_alpha(if ink.dark { 0.07 } else { 0.24 }),
        );
        if glow > 0. {
            c.push_clip(r);
            let reach = Point::new(r.width * 0.75, r.height * 0.75);
            super::home_parts::light(c, r, corner, r.center(), reach, white, glow * 0.75);
            c.pop_clip();
        } else if look.hover {
            c.fill_rounded_rect(r, round, white.with_alpha(0.08));
        }
        let edge = white.with_alpha(if ink.dark { 0.26 } else { 0.8 } + 0.2 * glow);
        let line = Point::new(r.x + corner, r.y + 0.8);
        c.draw_line(line, Point::new(r.right() - corner, r.y + 0.8), 1.2, edge);
        if look.focus {
            c.draw_focus_ring(r, round, t.focus_width, 0., t.palette.focus);
        }
        if !named {
            return;
        }
        let ground = fill.mix(white, if ink.dark { 0.07 } else { 0.24 } + 0.4 * glow);
        let words = ink_on(ground, t).with_alpha(seen);
        let size = t.type_scale.meta;
        let high = crate::font::line_height(size);
        let pad_in = (corner * 0.42 + 3.).min(NAME_IN);
        let row = Rect::new(
            r.x + pad_in,
            r.bottom() - pad_in - high,
            r.width - pad_in * 2.,
            high,
        );
        text(c, t, row, &pad.name, (size, FontWeight::Medium), words, 0.);
    }
    /// The loop as rows of dots, one for each pad, with a light that goes along.
    fn paint_loop(&self, c: &mut Canvas<'_>, r: Rect, ink: &Tones<'_>, seen: f32) {
        if r.is_empty() || self.pads.is_empty() {
            return;
        }
        let field = r.inset(Insets::symmetric(ink.t.spacing.s3, ink.t.spacing.s1_5));
        let step = field.width / DRUM_STEPS as f32;
        let row = field.height / self.pads.len() as f32;
        let now = (self.at.floor() as usize) % DRUM_STEPS;
        for beat in (0..DRUM_STEPS).step_by(8) {
            // Every other beat lies on a lighter ground.
            let x = field.x + step * beat as f32;
            let place = Rect::new(x, field.y - 2., step * 4., field.height + 4.);
            let ground = ink.white().with_alpha(if ink.dark { 0.05 } else { 0.34 });
            c.fill_rounded_rect(place, CornerRadii::all(3.), ground);
        }
        if self.playing {
            let x = field.x + step * now as f32;
            let place = Rect::new(x, field.y - 2., step, field.height + 4.);
            let color = if self.recording {
                ink.of(7, [0.62, 0.7], 0.18)
            } else {
                ink.white()
            };
            let deep = if ink.dark || self.recording { 0.3 } else { 0.8 };
            c.fill_rounded_rect(place, CornerRadii::all(3.), color.with_alpha(deep));
        }
        let dot = (row * 0.42).min(2.6);
        for (n, pad) in self.pads.iter().enumerate() {
            let color = ink.of(pad.color, [0.6, 0.76], 0.17).with_alpha(seen);
            let empty = ink.night().mix(ink.white(), 0.5).with_alpha(0.28 * seen);
            for (i, on) in pad.steps.iter().enumerate() {
                let o = Point::new(
                    field.x + step * (i as f32 + 0.5),
                    field.y + row * (n as f32 + 0.5),
                );
                if *on {
                    let grow = if self.playing && i == now { 1.4 } else { 1. };
                    let half = step * 0.3;
                    let place = Rect::new(o.x - half, o.y - dot * grow, half * 2., dot * 2. * grow);
                    c.fill_rounded_rect(place, CornerRadii::all(dot * grow), color);
                } else {
                    c.fill_circle(o, dot * 0.36, empty);
                }
            }
        }
    }
}
live_card!(DrumPads);
