//! A 3D printer at work: the thing grows layer by layer out of its own outline.
use super::home_parts::{
    Act, BUTTON, Controls, Deed, PICTURE, Story, Told, Wants, card_access, card_methods, tick,
};
use super::live_parts::{
    Beat, Field, Tones, button_room, eases, fault_mark, is_small, live_card, part, pressed,
    story_button,
};
use super::time_parts::fade;
use super::{GlanceCard, GlanceSize, GlanceState};
use crate::{AccessAction, prelude::*};
use std::f32::consts::TAU;

/// What a [`PrintJob`] makes.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum PrintShape {
    /// A vase with a twist.
    #[default]
    Vase,
    /// A pawn of a chess game.
    Pawn,
    /// A bowl on a foot.
    Bowl,
    /// Your own: half its width at even steps from the bottom to the top, 1 where it is widest.
    Outline(Vec<f32>),
}
impl PrintShape {
    /// Half its width at a height from 0 to 1, how tall it is and how much it is twisted.
    pub(super) fn wide(&self, k: f32) -> f32 {
        const VASE: &[f32] = &[
            0.52, 0.62, 0.76, 0.89, 0.97, 1., 0.98, 0.91, 0.8, 0.68, 0.57, 0.49, 0.46, 0.47, 0.53,
            0.62,
        ];
        const PAWN: &[f32] = &[
            1., 1., 0.97, 0.84, 0.74, 0.66, 0.5, 0.42, 0.37, 0.34, 0.32, 0.31, 0.33, 0.56, 0.58,
            0.38, 0.5, 0.58, 0.62, 0.62, 0.57, 0.47, 0.3, 0.06,
        ];
        const BOWL: &[f32] = &[
            0.42, 0.4, 0.3, 0.26, 0.4, 0.56, 0.69, 0.79, 0.86, 0.91, 0.95, 0.98, 1.,
        ];
        let line = match self {
            Self::Vase => VASE,
            Self::Pawn => PAWN,
            Self::Bowl => BOWL,
            Self::Outline(own) => own,
        };
        let at = k.clamp(0., 1.) * line.len().saturating_sub(1) as f32;
        let i = at as usize;
        let value = |i: usize| line.get(i.min(line.len().saturating_sub(1))).copied();
        let (a, b) = (value(i).unwrap_or(0.5), value(i + 1).unwrap_or(0.5));
        part(a + (b - a) * at.fract()).max(0.03)
    }
    pub(super) fn size(&self) -> (f32, f32, f32) {
        match self {
            Self::Vase => (19., 52., 0.5),
            Self::Pawn => (16., 52., 0.),
            Self::Bowl => (28., 34., 0.),
            Self::Outline(_) => (22., 50., 0.),
        }
    }
}

/// What the printer does.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum PrintStage {
    /// It is on and has nothing to do.
    #[default]
    Idle,
    /// The nozzle and the bed get hot.
    Heating,
    /// It prints.
    Printing,
    /// It waits.
    Paused,
    /// The thing can be taken off.
    Done,
    /// It cannot go on, in your words: "Filament ran out".
    Fault(String),
}

/// The words of a [`PrintJob`].
#[derive(Clone, Debug)]
pub struct PrintWords {
    /// While it is idle, heating, printing, paused and done.
    pub stages: [String; 5],
    /// Names of the button: to go on, and to wait.
    pub buttons: [String; 2],
    /// Below the facts: the layer, the nozzle and the bed.
    pub facts: [String; 3],
    /// The layer and how many there are: "Layer 142 of 220".
    pub layer: fn(u32, u32) -> String,
    /// The minutes that are left: "1 h 12 min".
    pub time: fn(u32) -> String,
}
impl Default for PrintWords {
    fn default() -> Self {
        Self {
            stages: ["Ready", "Heating", "Printing", "Paused", "Done"].map(Into::into),
            buttons: ["Continue", "Pause"].map(Into::into),
            facts: ["Layer", "Nozzle", "Bed"].map(Into::into),
            layer: |now, all| format!("Layer {now} of {all}"),
            time: |minutes| {
                super::time_parts::length(std::time::Duration::from_secs(u64::from(minutes) * 60))
            },
        }
    }
}

/// A thing that grows in a 3D printer, with the time until it is done.
///
/// ```
/// use rusty_gui::{PrintJob, PrintShape, PrintStage};
/// let mut job = PrintJob::new("Vase", 220)
///     .with_shape(PrintShape::Vase)
///     .with_stage(PrintStage::Printing)
///     .with_layer(142)
///     .with_left(48);
///
/// // When the printer reports:
/// job.set_layer(143);
/// job.set_heat("215°", "60°");
/// if let Some(on) = job.take_change() {
///     println!("{}", if on { "go on" } else { "wait" });
/// }
/// ```
#[derive(Debug)]
pub struct PrintJob {
    id: WidgetId,
    card: GlanceCard,
    controls: Controls,
    beat: Beat,
    /// How much of it stands there, and the heat of the nozzle.
    ease: [Animated<f32>; Self::EASES],
    name: String,
    shape: PrintShape,
    color: usize,
    stage: PrintStage,
    layer: u32,
    layers: u32,
    left: Option<u32>,
    heat: [String; 2],
    words: PrintWords,
    change: Option<bool>,
    places: Story,
}
impl PrintJob {
    pub(super) fn machine(&self) -> &str {
        &self.name
    }
    pub(super) fn profile(&self) -> &PrintShape {
        &self.shape
    }
    const EASES: usize = 2;
    /// What is printed, and of how many layers.
    pub fn new(name: impl Into<String>, layers: u32) -> Self {
        Self {
            id: WidgetId::next(),
            card: GlanceCard::new(),
            controls: Controls::default(),
            beat: Beat::default(),
            ease: eases(),
            name: name.into(),
            shape: PrintShape::default(),
            color: 2,
            stage: PrintStage::default(),
            layer: 0,
            layers: layers.max(1),
            left: None,
            heat: Default::default(),
            words: PrintWords::default(),
            change: None,
            places: Story::default(),
        }
    }
    /// What it looks like.
    #[must_use]
    pub fn with_shape(mut self, shape: PrintShape) -> Self {
        self.shape = shape;
        self
    }
    /// The color of the filament, by its number in
    /// [`data_color`](crate::theme_presets::data_color).
    #[must_use]
    pub fn with_color(mut self, index: usize) -> Self {
        self.color = index;
        self
    }
    /// What the printer does.
    #[must_use]
    pub fn with_stage(mut self, stage: PrintStage) -> Self {
        self.stage = stage;
        self
    }
    /// The layers that are done.
    #[must_use]
    pub fn with_layer(mut self, layer: u32) -> Self {
        self.set_layer(layer);
        self
    }
    /// Minutes until it is done.
    #[must_use]
    pub fn with_left(mut self, minutes: u32) -> Self {
        self.left = Some(minutes);
        self
    }
    /// The heat of the nozzle and the bed, in your words.
    #[must_use]
    pub fn with_heat(mut self, nozzle: impl Into<String>, bed: impl Into<String>) -> Self {
        self.set_heat(nozzle, bed);
        self
    }
    /// Your own words.
    #[must_use]
    pub fn with_words(mut self, words: PrintWords) -> Self {
        self.words = words;
        self
    }
    /// Says what the printer does.
    pub fn set_stage(&mut self, stage: PrintStage) {
        self.stage = stage;
    }
    /// The layers that are done.
    pub fn set_layer(&mut self, layer: u32) {
        self.layer = layer.min(self.layers);
    }
    /// Minutes until it is done, or `None` when nobody knows.
    pub fn set_left(&mut self, minutes: Option<u32>) {
        self.left = minutes;
    }
    /// The heat of the nozzle and the bed, in your words.
    pub fn set_heat(&mut self, nozzle: impl Into<String>, bed: impl Into<String>) {
        self.heat = [nozzle.into(), bed.into()];
    }
    /// What the printer does.
    #[must_use]
    pub fn stage(&self) -> &PrintStage {
        &self.stage
    }
    /// What a person wants since the last call: to go on, or to wait.
    pub fn take_change(&mut self) -> Option<bool> {
        self.change.take()
    }
    card_methods!();

    fn known(&self) -> bool {
        self.card.state().has_value()
    }
    pub(super) fn part(&self) -> f32 {
        match self.stage {
            PrintStage::Idle | PrintStage::Heating => 0.,
            PrintStage::Done => 1.,
            _ => self.layer as f32 / self.layers as f32,
        }
    }
    fn is_begun(&self) -> bool {
        !matches!(self.stage, PrintStage::Idle | PrintStage::Heating)
    }
    fn aims(&self) -> [f32; Self::EASES] {
        if !self.known() {
            return [0.; Self::EASES];
        }
        let hot = match self.stage {
            PrintStage::Printing => 1.,
            PrintStage::Heating => 0.8,
            PrintStage::Paused => 0.4,
            _ => 0.,
        };
        [self.part(), hot]
    }
    fn runs(&self) -> Option<f32> {
        let lives = self.beat.lively && self.card.state().is_live();
        (lives && self.stage == PrintStage::Printing).then_some(40.)
    }
    fn pass(&mut self, seconds: f32) {
        self.beat.clock += seconds.min(0.1);
    }
    fn act(&mut self, act: Act) {
        if pressed(act) == Some(BUTTON) {
            let on = self.stage != PrintStage::Printing;
            self.stage = if on {
                PrintStage::Printing
            } else {
                PrintStage::Paused
            };
            self.change = Some(on);
        }
    }
    fn status(&self) -> &str {
        let [idle, heating, printing, paused, done] = &self.words.stages;
        match &self.stage {
            PrintStage::Idle => idle,
            PrintStage::Heating => heating,
            PrintStage::Printing => printing,
            PrintStage::Paused => paused,
            PrintStage::Done => done,
            PrintStage::Fault(words) => words,
        }
    }
    fn percent(&self) -> String {
        format!("{:.0} %", self.part() * 100.)
    }
    fn time(&self) -> Option<String> {
        let runs = matches!(self.stage, PrintStage::Printing | PrintStage::Paused);
        self.left.filter(|_| runs).map(self.words.time)
    }
    pub(super) fn eta_or_status(&self) -> String {
        if self.known() && self.stage == PrintStage::Printing {
            self.time().unwrap_or_else(|| self.status().into())
        } else {
            self.status().into()
        }
    }
    fn value(&self) -> String {
        match &self.stage {
            _ if !self.known() => "–".into(),
            PrintStage::Printing | PrintStage::Paused => {
                self.time().unwrap_or_else(|| self.percent())
            }
            _ => self.status().into(),
        }
    }
    fn aloud(&self) -> String {
        match self.stage {
            PrintStage::Done | PrintStage::Fault(_) => {
                super::spoken([self.name.as_str(), self.status()])
            }
            _ => String::new(),
        }
    }
    pub(super) fn summary(&self) -> String {
        if !self.known() {
            return self.name.clone();
        }
        let begun = self.is_begun() && self.stage != PrintStage::Done;
        let percent = if begun { self.percent() } else { String::new() };
        let layer = if begun {
            (self.words.layer)(self.layer, self.layers)
        } else {
            String::new()
        };
        super::spoken([
            self.name.as_str(),
            self.status(),
            &self.time().unwrap_or_default(),
            &percent,
            &layer,
        ])
    }

    fn arrange(&mut self, r: Rect, ctx: &UiContext<'_>) {
        let wants = Wants {
            bar: 0.,
            beside: Some(0.),
            small_button: false,
        };
        self.places = Story::arrange(&mut self.card, r, ctx, wants);
        self.controls.start();
        let can = matches!(
            self.stage,
            PrintStage::Printing | PrintStage::Paused | PrintStage::Fault(_)
        );
        let name = &self.words.buttons[usize::from(self.stage == PrintStage::Printing)];
        let place = button_room(&self.places, ctx);
        let on = can && self.usable();
        self.controls.add(BUTTON, place, name, Deed::Press, on);
    }
    fn paint_parts(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>, seen: f32) {
        let t = ctx.theme;
        let picture = self.card.drawn(PICTURE);
        self.card
            .paint_picture(c, picture, None, t, |c, r| self.paint_scene(c, r, t));
        let known = self.known();
        let runs = matches!(self.stage, PrintStage::Printing | PrintStage::Paused);
        let begun = self.is_begun() && self.stage != PrintStage::Done;
        let layer = (self.words.layer)(self.layer, self.layers);
        let status = self.status();
        let told = Told {
            name: self.name.clone(),
            value: self.value(),
            short: match self.stage {
                PrintStage::Paused => status.into(),
                PrintStage::Printing => format!("{}  ·  {}", self.name, self.percent()),
                _ => self.name.clone(),
            },
            more: match self.stage {
                PrintStage::Paused => status.into(),
                _ if begun => super::that_fits(
                    vec![layer, self.percent()],
                    self.places.more.width,
                    t.type_scale.copy,
                    FontWeight::Regular,
                ),
                _ => String::new(),
            },
            detail: match self.time() {
                Some(time) if runs && known => format!("{status}  ·  {time}"),
                _ => status.into(),
            },
        };
        self.places.paint(c, &self.card, &told, t, seen);
        let mut facts = Vec::new();
        if known {
            let count = format!("{} / {}", self.layer, self.layers);
            let [layer, nozzle, bed] = &self.words.facts;
            if self.is_begun() {
                facts.push((count, layer.as_str()));
            }
            for (value, word) in self.heat.iter().zip([nozzle, bed]) {
                if !value.is_empty() {
                    facts.push((value.clone(), word.as_str()));
                }
            }
        }
        self.places.paint_facts(c, &self.card, &facts, t, seen);
        let on = self.stage == PrintStage::Printing;
        let icon = if on { IconName::Pause } else { IconName::Play };
        let tone = on.then(|| self.tone(&Tones::new(t, &self.card)));
        let own = (&self.card, &self.controls, self.id);
        story_button(c, own, icon, tone, ctx);
    }
    pub(super) fn tone(&self, ink: &Tones<'_>) -> Color {
        ink.of(self.color, [0.68, 0.74], 0.14)
    }

    fn paint_scene(&self, c: &mut Canvas<'_>, r: Rect, t: &Theme) {
        let ink = Tones::new(t, &self.card);
        let [done, hot] = self.now();
        let clock = self.beat.clock;
        let small = is_small(&self.card);
        let back = [
            (0., ink.of(0, [0.88, 0.15], 0.018)),
            (0.8, ink.of(0, [0.95, 0.24], 0.012)),
            (1., ink.of(0, [0.9, 0.2], 0.014)),
        ];
        fade(c, r, 0., &back);
        let color = self.tone(&ink);
        let mut f = Field::new(c, r, 100.);
        let half = r.width / f.scale * 0.5;
        let begun = self.is_begun() && self.known();
        // Light in the chamber falls on what grows there.
        f.light(
            (0., 50.),
            [60., 56.],
            ink.white(),
            if ink.dark { 0.14 } else { 0.8 },
        );
        f.light((0., 84.), [54., 26.], color, 0.4 * done.max(0.3 * hot));
        let frame = ink.steel(0.14);
        let edge = ink.steel(0.34);
        // Two posts with their screws, and the beam above.
        let post = (half - 9.).min(64.);
        for side in [-1., 1.] {
            let x = side * post - 3.;
            f.rect([x, 0., 6., 100.], 0., frame);
            f.rect([x + 1., 0., 1., 100.], 0., edge);
            let screw = side * (post - 8.);
            f.rect([screw - 0.9, 8., 1.8, 82.], 0., ink.steel(0.72));
            for i in 0..27 {
                let y = 9. + i as f32 * 3.;
                f.line(
                    (screw - 0.9, y + 0.6),
                    (screw + 0.9, y - 0.4),
                    0.5,
                    ink.steel(0.4),
                );
            }
        }
        f.rect([-post - 3., 0., post * 2. + 6., 6.], 0., frame);
        f.rect([-post - 3., 5., post * 2. + 6., 1.], 0., edge);
        // The bed, warm from below.
        const BED: f32 = 86.;
        f.light((0., BED + 3.), [50., 6.], ink.night(), 0.5);
        f.rect([-39., BED, 78., 3.6], 1., ink.steel(0.2));
        f.rect([-39., BED, 78., 1.], 0.5, ink.steel(0.75));
        if hot > 0. {
            let warm = ink.of(1, [0.72, 0.72], 0.17);
            f.rect(
                [-37., BED + 3.6, 74., 0.9],
                0.4,
                warm.with_alpha(0.85 * hot),
            );
        }
        f.rect([-24., BED + 4.5, 48., 4.], 1., ink.steel(0.3));
        f.rect([-half, 97., half * 2., 3.], 0., frame);

        let (wide, high, twist) = self.shape.size();
        let mut rows = if small { 26 } else { 40 };
        rows = rows.min(self.layers as usize).max(1);
        let step = high / rows as f32;
        // What is still to come: only its outline.
        let known = self.known() && self.stage != PrintStage::Idle;
        if known && done < 1. {
            let to = |k: f32, side: f32| (side * wide * self.shape.wide(k), BED - high * k);
            let faint = color.with_alpha(if ink.dark { 0.5 } else { 0.7 });
            let shape: Vec<_> = (0..=40)
                .map(|i| to(done + (1. - done) * i as f32 / 40., 1.))
                .chain(
                    (0..=40)
                        .rev()
                        .map(|i| to(done + (1. - done) * i as f32 / 40., -1.)),
                )
                .collect();
            f.poly(&shape, color.with_alpha(0.1));
            for i in 0..rows {
                let (a, b) = (i as f32 / rows as f32, (i as f32 + 0.5) / rows as f32);
                if a >= done {
                    for side in [-1., 1.] {
                        f.line(to(a, side), to(b, side), 0.5, faint);
                    }
                }
            }
        }
        // The layers. Each one is a flat ring of plastic with light from the left.
        let shade = color.mix(ink.night(), 0.42);
        let shine = color.mix(ink.white(), 0.5);
        let grown = done * rows as f32;
        for i in 0..rows {
            if !begun || i as f32 >= grown {
                break;
            }
            let k = (i as f32 + 0.5) / rows as f32;
            let w = wide * self.shape.wide(k);
            let tall = step * (grown - i as f32).min(1.);
            let y = BED - i as f32 * step - tall;
            let line = [-w, y, w * 2., tall + 0.12];
            f.rect(line, step * 0.5, color);
            // Around the body it gets darker to the right.
            for n in 0..6 {
                let from = 0.25 + 0.125 * n as f32;
                let x = w * from;
                f.rect(
                    [x, y, w - x, tall + 0.12],
                    step * 0.5,
                    shade.with_alpha(0.16),
                );
            }
            f.rect(
                [-w * 0.72, y, w * 0.26, tall],
                step * 0.4,
                shine.with_alpha(0.55),
            );
            f.line(
                (-w * 0.96, y + tall),
                (w * 0.96, y + tall),
                0.32,
                shade.with_alpha(0.5),
            );
            if twist > 0. {
                for n in 0..9 {
                    let angle = TAU * (n as f32 / 9. + twist * k);
                    let (sin, cos) = angle.sin_cos();
                    if cos > 0.05 {
                        let (x, wide) = (sin * w, w * 0.1 * cos + 0.2);
                        let dark = shade.with_alpha(0.42 * cos);
                        f.rect([x - wide * 0.5, y, wide, tall + 0.1], 0., dark);
                    }
                }
            }
        }
        // The head goes along the layer that is made now.
        let top = BED - high * done;
        let at = self.shape.wide(done.max(0.01)) * wide * 0.92;
        let swing = |clock: f32| {
            let k = (clock * 0.62).rem_euclid(1.);
            if k < 0.5 { k * 4. - 1. } else { 3. - k * 4. }
        };
        let prints = self.stage == PrintStage::Printing && self.known();
        let x = match () {
            () if prints => at * swing(clock + 0.16),
            () if self.stage == PrintStage::Paused => 0.,
            () => -post + 21.,
        };
        let y = if self.stage == PrintStage::Done || !begun {
            BED - high - 6.
        } else {
            top
        };
        let y = y.max(28.);
        let lift = if prints { 0.3 } else { 5. };
        let y = if begun { y - lift } else { y };
        let rail = y - 15.;
        f.rect(
            [-post + 3., rail, post * 2. - 6., 3.4],
            0.6,
            ink.steel(0.46),
        );
        f.rect(
            [-post + 3., rail, post * 2. - 6., 0.9],
            0.4,
            ink.steel(0.85),
        );
        // The filament comes from the spool above.
        let spool = (half.min(60.) * 0.62, 14.);
        let line: Vec<_> = (0..=16)
            .map(|i| {
                let k = i as f32 / 16.;
                super::live_parts::bend(
                    (spool.0 - 8., spool.1),
                    (x + 4., (rail - 26.).clamp(2., 6.)),
                    (x, rail - 2.),
                    k,
                )
            })
            .collect();
        let out = matches!(self.stage, PrintStage::Fault(_)) && self.known();
        if !out {
            f.ribbon(&line, [0.9, 0.9], color);
        }
        f.dot(spool.0, spool.1, 10.6, ink.steel(0.2));
        if !out {
            f.dot(spool.0, spool.1, 9., color.mix(shade, 0.25));
            for i in 0..4 {
                let radius = 8.6 - i as f32 * 1.1;
                let o = f.at(spool.0, spool.1);
                let (radius, wide) = (radius * f.scale, 0.35 * f.scale);
                let ring = color.mix(shade, 0.7);
                super::home_parts::band(f.c, o, radius, wide, [0., 1.], ring);
            }
        }
        f.dot(spool.0, spool.1, 4.2, ink.steel(0.42));
        f.dot(spool.0, spool.1, 1.6, ink.steel(0.1));
        f.rect([x - 6.5, rail - 3.4, 13., 10.6], 1.8, ink.steel(0.16));
        f.rect([x - 6.5, rail - 3.4, 13., 1.4], 0.7, ink.steel(0.5));
        f.dot(x, rail + 2., 2.9, ink.steel(0.42));
        for i in 0..4 {
            let turn = clock * 7. * f32::from(prints) + i as f32 * TAU / 4.;
            let to = (x + turn.cos() * 2.4, rail + 2. + turn.sin() * 2.4);
            f.line((x, rail + 2.), to, 0.7, ink.steel(0.12));
        }
        f.rect([x - 3.4, rail + 7., 6.8, 2.8], 0.4, ink.steel(0.6));
        let brass = ink.of(3, [0.74, 0.7], 0.12);
        f.poly(
            &[
                (x - 2.6, rail + 9.8),
                (x + 2.6, rail + 9.8),
                (x + 0.8, y),
                (x - 0.8, y),
            ],
            brass,
        );
        if hot > 0. {
            let fire = ink.of(1, [0.76, 0.8], 0.17);
            f.light((x, y), [13., 10.], fire, 0.85 * hot);
            f.dot(x, y + 0.1, 0.9, fire.mix(ink.white(), 0.5).with_alpha(hot));
        }
        if out {
            let o = f.at(0., (top + 6.).min(66.));
            let side = 20. * f.scale;
            fault_mark(f.c, o, side.max(24.), t);
        }
    }
}
live_card!(PrintJob);
