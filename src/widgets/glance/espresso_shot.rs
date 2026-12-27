//! A shot of espresso: the cup fills under two streams, on the scale of the machine.
use super::home_parts::{
    Act, BUTTON, Controls, Deed, PICTURE, Story, Told, Wants, card_access, card_methods, tick,
};
use super::live_parts::{
    Beat, Field, Tones, button_room, choice_height, choice_place, choices, eases, fault_mark,
    is_small, live_card, part, steam, story_button,
};
use super::time_parts::fade;
use super::{GlanceCard, GlanceSize, GlanceState};
use crate::{AccessAction, prelude::*};

/// What a person may ask for on an [`EspressoShot`].
#[derive(Clone, Debug, PartialEq)]
pub struct ShotRecipe {
    name: String,
    grams: f32,
}
impl ShotRecipe {
    /// Its name, and how many grams of coffee come into the cup.
    pub fn new(name: impl Into<String>, grams: f32) -> Self {
        let grams = if grams.is_finite() { grams } else { 0. };
        Self {
            name: name.into(),
            grams: grams.max(1.),
        }
    }
}

/// What the machine does.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum EspressoStage {
    /// It is off.
    #[default]
    Off,
    /// It gets hot. The part that is done, from 0 to 1.
    Heating(f32),
    /// It is hot and waits.
    Ready,
    /// Coffee runs into the cup.
    Brewing,
    /// The cup is full.
    Done,
    /// Something is missing or wrong, in your words: "Fill the tank".
    Fault(String),
}

/// What a person wants from the machine.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EspressoChange {
    /// Switch it on.
    SwitchOn,
    /// Begin a shot, or end it now.
    Brew(bool),
    /// Take another recipe, by its place in the list.
    Recipe(usize),
}

/// The words of an [`EspressoShot`].
#[derive(Clone, Debug)]
pub struct EspressoWords {
    /// While it is off, heating, ready, brewing and done.
    pub stages: [String; 5],
    /// Names of the button: switch on, brew, stop.
    pub buttons: [String; 3],
    /// Below the facts: time, pressure and water.
    pub facts: [String; 3],
    /// Coffee in the cup: "24.6 g".
    pub grams: fn(f32) -> String,
    /// How much it shall be: "of 36 g".
    pub goal: fn(f32) -> String,
    /// The time of the shot in seconds: "18 s".
    pub time: fn(f32) -> String,
    /// The pressure: "9.1 bar".
    pub pressure: fn(f32) -> String,
}
impl Default for EspressoWords {
    fn default() -> Self {
        Self {
            stages: ["Off", "Heating", "Ready", "Brewing", "Enjoy"].map(Into::into),
            buttons: ["Switch on", "Brew", "Stop"].map(Into::into),
            facts: ["Time", "Pressure", "Water"].map(Into::into),
            grams: |g| format!("{g:.1} g"),
            goal: |g| format!("of {g:.0} g"),
            time: |s| format!("{s:.0} s"),
            pressure: |bar| format!("{bar:.1} bar"),
        }
    }
}

/// A shot of espresso, live: the weight in the cup, the time and the pressure.
///
/// ```
/// use rusty_gui::{EspressoShot, EspressoStage, ShotRecipe};
/// let mut shot = EspressoShot::new(
///     "Kitchen",
///     [ShotRecipe::new("Ristretto", 24.), ShotRecipe::new("Espresso", 36.)],
/// )
/// .with_recipe(1)
/// .with_stage(EspressoStage::Ready);
///
/// // Each time the scale and the pump report:
/// shot.set_stage(EspressoStage::Brewing);
/// shot.set_shot(18., 24.6);
/// shot.set_pressure(Some(9.1));
/// ```
#[derive(Debug)]
pub struct EspressoShot {
    id: WidgetId,
    card: GlanceCard,
    controls: Controls,
    beat: Beat,
    /// The coffee, the streams, the heat and the needle.
    ease: [Animated<f32>; Self::EASES],
    name: String,
    recipes: Vec<ShotRecipe>,
    recipe: usize,
    stage: EspressoStage,
    seconds: f32,
    grams: Option<f32>,
    pressure: Option<f32>,
    water: String,
    words: EspressoWords,
    change: Option<EspressoChange>,
    places: Story,
}
/// Where the recipes begin among the controls.
const RECIPE: usize = 10;
/// Recipes that have room.
const MOST: usize = 4;

impl EspressoShot {
    const EASES: usize = 4;
    /// A machine that is off, with what it can make.
    pub fn new(name: impl Into<String>, recipes: impl IntoIterator<Item = ShotRecipe>) -> Self {
        Self {
            id: WidgetId::next(),
            card: GlanceCard::new(),
            controls: Controls::default(),
            beat: Beat::default(),
            ease: eases(),
            name: name.into(),
            recipes: recipes.into_iter().collect(),
            recipe: 0,
            stage: EspressoStage::Off,
            seconds: 0.,
            grams: Some(0.),
            pressure: None,
            water: String::new(),
            words: EspressoWords::default(),
            change: None,
            places: Story::default(),
        }
    }
    /// What the machine does.
    #[must_use]
    pub fn with_stage(mut self, stage: EspressoStage) -> Self {
        self.stage = stage;
        self
    }
    /// The recipe that is chosen, by its place in the list.
    #[must_use]
    pub fn with_recipe(mut self, index: usize) -> Self {
        self.set_recipe(index);
        self
    }
    /// Seconds since the pump started, and grams in the cup, or `None` without a scale.
    #[must_use]
    pub fn with_shot(mut self, seconds: f32, grams: impl Into<Option<f32>>) -> Self {
        self.set_shot(seconds, grams);
        self
    }
    /// The pressure in bar.
    #[must_use]
    pub fn with_pressure(mut self, bar: f32) -> Self {
        self.set_pressure(Some(bar));
        self
    }
    /// The temperature of the water, in your words.
    #[must_use]
    pub fn with_water(mut self, words: impl Into<String>) -> Self {
        self.set_water(words);
        self
    }
    /// Other words and formats.
    #[must_use]
    pub fn with_words(mut self, words: EspressoWords) -> Self {
        self.words = words;
        self
    }
    /// Says what the machine does.
    pub fn set_stage(&mut self, stage: EspressoStage) {
        self.stage = stage;
    }
    /// Chooses a recipe.
    pub fn set_recipe(&mut self, index: usize) {
        self.recipe = index.min(self.recipes.len().saturating_sub(1));
    }
    /// Seconds since the pump started, and grams in the cup, or `None` without a scale.
    pub fn set_shot(&mut self, seconds: f32, grams: impl Into<Option<f32>>) {
        let sound = |v: f32| if v.is_finite() { v.max(0.) } else { 0. };
        (self.seconds, self.grams) = (sound(seconds), grams.into().map(sound));
    }
    /// The pressure in bar, or `None` when the machine does not say.
    pub fn set_pressure(&mut self, bar: Option<f32>) {
        self.pressure = bar.filter(|b| b.is_finite()).map(|b| b.max(0.));
    }
    /// The temperature of the water, in your words.
    pub fn set_water(&mut self, words: impl Into<String>) {
        self.water = words.into();
    }
    /// What the machine does.
    #[must_use]
    pub fn stage(&self) -> &EspressoStage {
        &self.stage
    }
    /// The chosen recipe, by its place in the list.
    #[must_use]
    pub fn recipe(&self) -> usize {
        self.recipe
    }
    /// What a person wants since the last call.
    pub fn take_change(&mut self) -> Option<EspressoChange> {
        self.change.take()
    }
    card_methods!();

    fn goal(&self) -> f32 {
        self.recipes.get(self.recipe).map_or(36., |r| r.grams)
    }
    fn known(&self) -> bool {
        self.card.state().has_value()
    }
    fn has_shot(&self) -> bool {
        matches!(self.stage, EspressoStage::Brewing | EspressoStage::Done)
    }
    fn aims(&self) -> [f32; Self::EASES] {
        if !self.known() {
            return [0.; Self::EASES];
        }
        let brews = self.stage == EspressoStage::Brewing;
        let coffee = if self.has_shot() {
            // Without a scale the cup fills in the time a shot takes.
            let grams = self.grams.map(|g| g / self.goal());
            grams.unwrap_or((self.seconds / 28.).min(1.)).min(1.12)
        } else {
            0.
        };
        let heat = match self.stage {
            EspressoStage::Off | EspressoStage::Fault(_) => 0.,
            EspressoStage::Heating(k) => part(k),
            _ => 1.,
        };
        let needle = self.pressure.filter(|_| brews).unwrap_or(0.);
        [coffee, f32::from(brews), heat, part(needle / 12.)]
    }
    fn runs(&self) -> Option<f32> {
        let lives = self.beat.lively && self.card.state().is_live();
        (lives && self.stage == EspressoStage::Brewing).then_some(40.)
    }
    fn pass(&mut self, seconds: f32) {
        self.beat.clock += seconds.min(0.1);
    }
    fn act(&mut self, act: Act) {
        let Act::Press(key) = act else {
            return;
        };
        self.change = match key {
            BUTTON => match self.stage {
                EspressoStage::Off => Some(EspressoChange::SwitchOn),
                EspressoStage::Brewing => Some(EspressoChange::Brew(false)),
                EspressoStage::Ready | EspressoStage::Done => Some(EspressoChange::Brew(true)),
                _ => None,
            },
            key => {
                self.set_recipe(key - RECIPE);
                Some(EspressoChange::Recipe(self.recipe))
            }
        };
    }
    fn status(&self) -> &str {
        let [off, heating, ready, brewing, done] = &self.words.stages;
        match &self.stage {
            EspressoStage::Off => off,
            EspressoStage::Heating(_) => heating,
            EspressoStage::Ready => ready,
            EspressoStage::Brewing => brewing,
            EspressoStage::Done => done,
            EspressoStage::Fault(words) => words,
        }
    }
    /// The weight, or what it does when there is none.
    fn value(&self) -> String {
        match &self.stage {
            _ if !self.known() => "–".into(),
            _ if self.has_shot() => match self.grams {
                Some(grams) => (self.words.grams)(grams),
                None => (self.words.time)(self.seconds),
            },
            EspressoStage::Heating(k) => format!("{:.0} %", part(*k) * 100.),
            _ => self.status().into(),
        }
    }
    fn chosen(&self) -> &str {
        self.recipes.get(self.recipe).map_or("", |r| &r.name)
    }
    fn button(&self) -> usize {
        match self.stage {
            EspressoStage::Off => 0,
            EspressoStage::Brewing => 2,
            _ => 1,
        }
    }
    fn aloud(&self) -> String {
        match self.stage {
            EspressoStage::Ready | EspressoStage::Done | EspressoStage::Fault(_) => {
                self.status().into()
            }
            _ => String::new(),
        }
    }
    fn summary(&self) -> String {
        if !self.known() {
            return self.name.clone();
        }
        let shot = self.has_shot();
        let some = |yes: bool, words: String| if yes { words } else { String::new() };
        let value = self.value();
        let goal = match self.grams {
            Some(_) => format!("{value} {}", (self.words.goal)(self.goal())),
            None => String::new(),
        };
        super::spoken([
            self.name.as_str(),
            self.status(),
            self.chosen(),
            &some(shot, goal),
            &some(shot, (self.words.time)(self.seconds)),
            &self.water,
        ])
    }

    fn arrange(&mut self, r: Rect, ctx: &UiContext<'_>) {
        let bar = if self.recipes.len() > 1 {
            choice_height(ctx)
        } else {
            0.
        };
        let wants = Wants {
            bar,
            beside: Some(0.),
            small_button: false,
        };
        self.places = Story::arrange(&mut self.card, r, ctx, wants);
        let usable = self.usable();
        self.controls.start();
        let can = !matches!(
            self.stage,
            EspressoStage::Heating(_) | EspressoStage::Fault(_)
        );
        let name = &self.words.buttons[self.button()];
        let place = button_room(&self.places, ctx);
        self.controls
            .add(BUTTON, place, name, Deed::Press, usable && can);
        if !self.places.bar.is_empty() {
            let shown = self.recipes.len().min(MOST);
            let free = usable && self.stage != EspressoStage::Brewing;
            for (i, recipe) in self.recipes.iter().take(MOST).enumerate() {
                let place = choice_place(self.places.bar, shown, i, ctx.theme);
                let deed = Deed::Pick(i == self.recipe);
                self.controls
                    .add(RECIPE + i, place, &recipe.name, deed, free);
            }
        }
    }
    fn paint_parts(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>, seen: f32) {
        let t = ctx.theme;
        let picture = self.card.drawn(PICTURE);
        self.card
            .paint_picture(c, picture, None, t, |c, r| self.paint_scene(c, r, t));
        let (known, shot) = (self.known(), self.has_shot());
        let w = &self.words;
        let weighs = self.grams.is_some();
        let goal = match weighs {
            true => (w.goal)(self.goal()),
            false => self.chosen().to_owned(),
        };
        let time = (w.time)(self.seconds);
        let fault = matches!(self.stage, EspressoStage::Fault(_));
        let told = Told {
            name: self.name.clone(),
            value: self.value(),
            short: match &self.stage {
                _ if shot => goal.clone(),
                EspressoStage::Heating(_) => self.status().into(),
                EspressoStage::Ready => self.chosen().into(),
                _ => self.name.clone(),
            },
            more: match &self.stage {
                _ if shot && weighs => format!("{goal}, {time}"),
                _ if shot => goal.clone(),
                EspressoStage::Ready => self.chosen().into(),
                EspressoStage::Heating(_) => self.status().into(),
                _ => String::new(),
            },
            detail: match shot {
                true if weighs => format!("{}  ·  {} {goal}", self.status(), self.value()),
                true => format!("{}  ·  {goal}", self.status()),
                false => self.status().into(),
            },
        };
        self.places.paint(c, &self.card, &told, t, seen);
        let mut facts = Vec::new();
        let [time_word, pressure_word, water_word] = &w.facts;
        if known && !fault {
            if shot {
                facts.push((time, time_word.as_str()));
            }
            if let Some(bar) = self.pressure.filter(|_| shot) {
                facts.push(((w.pressure)(bar), pressure_word.as_str()));
            }
            if !self.water.is_empty() {
                facts.push((self.water.clone(), water_word.as_str()));
            }
        }
        self.places.paint_facts(c, &self.card, &facts, t, seen);
        if !self.places.bar.is_empty() {
            let rows = self.recipes.iter().take(MOST).enumerate();
            let rows: Vec<_> = rows
                .map(|(i, recipe)| {
                    let look = self.controls.look(self.id, RECIPE + i, ctx);
                    (recipe.name.as_str(), i == self.recipe, look)
                })
                .collect();
            let free = self.usable() && self.stage != EspressoStage::Brewing;
            let r = self.places.bar;
            choices(c, r, rows.into_iter(), (free, seen), t);
        }
        let brews = self.stage == EspressoStage::Brewing;
        let icon = if brews {
            IconName::Stop
        } else {
            IconName::Play
        };
        let tone = brews.then(|| Tones::new(t, &self.card).of(1, [0.66, 0.74], 0.15));
        let own = (&self.card, &self.controls, self.id);
        story_button(c, own, icon, tone, ctx);
    }

    fn paint_scene(&self, c: &mut Canvas<'_>, r: Rect, t: &Theme) {
        let ink = Tones::new(t, &self.card);
        let [coffee, flow, heat, needle] = self.now();
        let small = is_small(&self.card);
        let clock = self.beat.clock;
        // A warm wall, and the counter.
        let wall = [
            (0., ink.of(1, [0.83, 0.2], 0.045)),
            (0.8, ink.of(1, [0.94, 0.3], 0.03)),
            (1., ink.of(1, [0.9, 0.25], 0.03)),
        ];
        fade(c, r, 0., &wall);
        let mut f = Field::new(c, r, 100.);
        let wide = r.width / f.scale;
        let half = wide * 0.5;
        let glow = ink.of(1, [0.8, 0.7], 0.15);
        let strength = 0.35 + 0.45 * heat;
        f.light((0., 44.), [62., 52.], glow, strength);
        // The front of the machine, polished, with a shadow below.
        let front = [
            (0., ink.steel(0.72)),
            (0.45, ink.steel(0.98)),
            (0.55, ink.steel(0.6)),
            (1., ink.steel(0.36)),
        ];
        let panel = f.area(-half, 0., wide, 25.);
        fade(f.c, panel, 0., &front);
        let shade = f.area(-half, 25., wide, 9.);
        let night = ink.night();
        let under = [(0., night.with_alpha(0.28)), (1., night.with_alpha(0.))];
        fade(f.c, shade, 0., &under);
        // A line of light says how hot it is.
        f.rect([-half, 24., wide, 1.6], 0., ink.steel(0.3).mix(night, 0.4));
        if heat > 0. {
            let lamp = ink.of(1, [0.72, 0.78], 0.18);
            f.rect([-half, 24., wide * heat, 1.6], 0., lamp);
        }
        if !small || half > 66. {
            self.gauge(&mut f, (-half * 0.66, 12.2), needle, &ink);
            for i in 0..2 {
                let x = half * 0.6 + i as f32 * 11.;
                f.dot(x, 12.2, 3.9, ink.steel(0.3));
                let on = heat >= 1. && i == 1 || flow > 0.5 && i == 0;
                let lamp = if on {
                    ink.of(5, [0.7, 0.8], 0.17)
                } else {
                    ink.steel(0.86)
                };
                f.dot(x, 12.2, 2.9, lamp);
            }
        }
        // The group, and the handle that holds the coffee.
        f.rect([-15., 20., 30., 10.], 2., ink.steel(0.24));
        f.rect([-13.5, 20., 9., 9.], 1.5, ink.steel(0.62));
        f.rect([-17., 28., 34., 5.5], 2., ink.steel(0.42));
        let wood = ink.of(1, [0.46, 0.44], 0.075);
        f.fill(
            "M15 33.4L25 33.6C30 32.4 44 31.6 53 33C56.5 33.8 56.5 39 53 39.8C44 41.2 30 40.4 25 39.2L15 39.4Z",
            wood,
        );
        f.fill(
            "M25 34.4C31 33.4 44 32.8 52.6 34C44 34.6 31 35 25 35.6Z",
            wood.mix(ink.white(), 0.28),
        );
        f.rect([14., 33.4, 11., 6.], 1., ink.steel(0.3));
        f.fill(
            "M-15.5 32.5H15.5L14.4 40.6C14.2 42 13 43 11.6 43H-11.6C-13 43 -14.2 42 -14.4 40.6Z",
            ink.steel(0.5),
        );
        f.fill(
            "M-12.6 32.5H-7L-6.8 43H-11C-12 42.6 -12.4 41.6 -12.4 40.6Z",
            ink.steel(0.86),
        );
        f.fill(
            "M-7.6 42.6H7.6L6.4 45.4H3.4L4.6 49H2.2L1 45.4H-1L-2.2 49H-4.6L-3.4 45.4H-6.4Z",
            ink.steel(0.3),
        );
        // The scale, with its light.
        let tray = ink.night().mix(ink.steel(0.5), 0.2);
        let table = f.area(-half, 91., wide, 9.);
        let wood_top = [
            (0., ink.of(1, [0.74, 0.36], 0.06)),
            (1., ink.of(1, [0.66, 0.28], 0.06)),
        ];
        fade(f.c, table, 0., &wood_top);
        f.light((0., 92.5), [40., 5.], night, 0.55);
        f.rect([-27., 87.2, 54., 5.4], 1.8, tray);
        f.rect([-27., 87.2, 54., 1.2], 0.6, ink.steel(0.62));
        let lit = part(coffee);
        f.rect([-10., 89.7, 20., 1.3], 0.6, tray.mix(ink.steel(1.), 0.2));
        if lit > 0. {
            f.rect(
                [-10., 89.7, 20. * lit, 1.3],
                0.6,
                ink.of(1, [0.8, 0.8], 0.16),
            );
        }
        self.cup(&mut f, [coffee, flow], clock, &ink);
        let warm = self.stage == EspressoStage::Done && self.known();
        if warm || flow > 0. {
            let air = ink.white().with_alpha(if ink.dark { 0.34 } else { 0.75 });
            for x in [-14.5, 13.] {
                let high = if warm { 20. } else { 13. };
                steam(&mut f, (x, 58.), high, clock + x * 0.26, air);
            }
        }
        if matches!(self.stage, EspressoStage::Fault(_)) && self.known() {
            let o = f.at(0., 70.);
            let side = 22. * f.scale;
            fault_mark(c, o, side.max(24.), t);
        }
    }
    /// A round dial for the pressure, from 0 to 12 bar.
    fn gauge(&self, f: &mut Field<'_, '_>, (x, y): (f32, f32), needle: f32, ink: &Tones<'_>) {
        f.dot(x, y, 9.6, ink.steel(0.22));
        f.dot(x, y, 8.6, ink.white());
        let turn = |k: f32, far: f32| {
            let (sin, cos) = ((k - 0.5) * 4.4_f32).sin_cos();
            (x + sin * far, y - cos * far)
        };
        for i in 0..24 {
            let k = i as f32 / 24.;
            // The pressure that makes good coffee.
            let good = (0.66..0.83).contains(&k);
            let color = if good {
                ink.of(5, [0.62, 0.62], 0.16)
            } else {
                ink.steel(0.5).mix(ink.white(), 0.45)
            };
            f.line(turn(k, 6.9), turn(k + 1. / 24., 6.9), 1.4, color);
        }
        let hand = ink.of(7, [0.56, 0.56], 0.19);
        f.line(turn(needle, -1.6), turn(needle, 6.4), 1.1, hand);
        f.dot(x, y, 1.5, ink.steel(0.2));
    }
    /// A glass with coffee in it, and the two streams above.
    fn cup(&self, f: &mut Field<'_, '_>, [coffee, flow]: [f32; 2], clock: f32, ink: &Tones<'_>) {
        const TOP: f32 = 59.;
        const FOOT: f32 = 87.2;
        /// The bottom of the coffee, above thick glass.
        const LOW: f32 = 83.4;
        let side = |y: f32| 11.4 + (FOOT - y) / (FOOT - TOP) * 5.;
        let glass = ink.white();
        let air = if ink.dark { 0.16 } else { 0.42 };
        // The handle.
        let ring: Vec<_> = (0..=20)
            .map(|i| {
                let turn = i as f32 / 20. * std::f32::consts::PI;
                (14.4 + turn.sin() * 9., 71.4 - turn.cos() * 7.)
            })
            .collect();
        f.ribbon(&ring, [2.6, 2.4], glass.with_alpha(air + 0.24));
        let body = [
            (-side(TOP), TOP),
            (side(TOP), TOP),
            (side(84.), 84.),
            (side(FOOT) - 2.4, FOOT),
            (-side(FOOT) + 2.4, FOOT),
            (-side(84.), 84.),
        ];
        f.poly(&body, glass.with_alpha(air));
        let level = LOW - (LOW - TOP - 4.) * (coffee / 1.12);
        let brown = ink.of(1, [0.3, 0.27], 0.06);
        let crema = ink.of(1, [0.69, 0.67], 0.115);
        // The streams, thinner on their way down.
        if flow > 0.02 {
            for x in [-3.4_f32, 3.4] {
                let line: Vec<_> = (0..=14)
                    .map(|i| {
                        let k = i as f32 / 14.;
                        let sway = (k * 7. - clock * 9. + x).sin() * 0.28 * k;
                        let end = if coffee > 0.02 { level } else { LOW };
                        (x * (1. - 0.28 * k) + sway, 48.4 + (end - 48.4) * k)
                    })
                    .collect();
                f.ribbon(&line, [2.1 * flow, 1.1 * flow], crema.mix(brown, 0.38));
                f.ribbon(&line, [0.7 * flow, 0.4 * flow], crema.mix(glass, 0.25));
            }
        }
        if coffee > 0.01 {
            let wall = 1.3;
            let at = |y: f32| side(y) - wall;
            let foam = (0.8 + 2.6 * coffee.min(1.)).min(LOW - level);
            f.poly(
                &[
                    (-at(level), level),
                    (at(level), level),
                    (at(LOW), LOW),
                    (-at(LOW), LOW),
                ],
                brown,
            );
            // Light falls through it at one side.
            let x = at(level) * 0.4;
            f.poly(
                &[
                    (x, level),
                    (at(level), level),
                    (at(LOW), LOW),
                    (at(LOW) * 0.5, LOW),
                ],
                crema.mix(brown, 0.76),
            );
            let edge: Vec<_> = (0..=20)
                .map(|i| {
                    let k = i as f32 / 20.;
                    let x = -1. + 2. * k;
                    let wave = (x * 7. + clock * 3.).sin() * 0.35 * flow;
                    (x * at(level + foam), level + foam + wave + x.abs() * 0.4)
                })
                .collect();
            let mut top = vec![(at(level), level), (-at(level), level)];
            top.extend(edge);
            f.poly(&top, crema);
            f.line(
                (-at(level), level),
                (at(level), level),
                0.8,
                crema.mix(glass, 0.35),
            );
            for (x, y, size) in [(-7., 0.7, 0.5), (2.5, 0.5, 0.6), (8., 0.8, 0.4)] {
                f.dot(x, level + foam * y, size, crema.mix(brown, 0.3));
            }
        }
        // How much it shall be: a fine mark on the glass.
        let mark = LOW - (LOW - TOP - 4.) / 1.12;
        let mark_ink = ink.night().with_alpha(if ink.dark { 0.7 } else { 0.45 });
        let mark_ink = if coffee * 1.02 >= 1. { glass } else { mark_ink };
        let from = side(mark);
        f.line((-from + 0.4, mark), (-from + 4.6, mark), 0.8, mark_ink);
        // Edges and light on the glass.
        let edge = glass.with_alpha(if ink.dark { 0.5 } else { 0.95 });
        f.line((-side(TOP), TOP), (-side(84.), 84.), 0.9, edge);
        f.line((side(TOP), TOP), (side(84.), 84.), 0.9, edge);
        f.line((-side(TOP), TOP), (side(TOP), TOP), 0.9, edge);
        f.poly(
            &[
                (-side(63.) + 3., 63.),
                (-side(63.) + 5.4, 63.),
                (-side(80.) + 4.6, 80.),
                (-side(80.) + 3., 80.),
            ],
            glass.with_alpha(0.34),
        );
    }
}
live_card!(EspressoShot);
