//! The machines of a rack with their lamps: which of them works, how hard, and what is wrong.
use super::home_parts::{
    Act, BUTTON, Controls, Deed, PICTURE, Story, Told, Wants, card_access, card_methods, sign_disc,
    tick,
};
use super::live_parts::{
    Beat, Field, Tones, button_room, choice_height, eases, fault_mark, is_small, live_card,
    paint_hill, paint_news, part, pressed, story_button,
};
use super::time_parts::{chance, fade};
use super::{GlanceCard, GlanceSize, GlanceState};
use crate::{AccessAction, prelude::*};

const UP: usize = 10;

/// What stands in a [`ServerRack`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum RackKind {
    /// A machine that computes.
    #[default]
    Server,
    /// Many disks. It is twice as high.
    Storage,
    /// Where all the cables meet.
    Switch,
    /// The battery for when the power fails.
    Power,
}
/// How a [`RackUnit`] is.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum RackState {
    /// It works.
    #[default]
    Running,
    /// It works, but somebody should look, in your words: "Disk almost full".
    Warning(String),
    /// It does not work, in your words: "No answer".
    Down(String),
    /// Somebody switched it off.
    Off,
}
/// One machine of a [`ServerRack`].
#[derive(Clone, Debug, PartialEq)]
pub struct RackUnit {
    kind: RackKind,
    name: String,
    state: RackState,
    load: f32,
    past: Vec<f32>,
    facts: Vec<(String, String)>,
}
impl RackUnit {
    /// What it is and its name.
    pub fn new(kind: RackKind, name: impl Into<String>) -> Self {
        Self {
            kind,
            name: name.into(),
            state: RackState::default(),
            load: 0.,
            past: Vec::new(),
            facts: Vec::new(),
        }
    }
    /// How hard it works, how full the disks are or how full the battery is, from 0 to 1.
    #[must_use]
    pub fn with_load(mut self, load: f32) -> Self {
        self.load = part(load);
        self
    }
    /// How it is.
    #[must_use]
    pub fn with_state(mut self, state: RackState) -> Self {
        self.state = state;
        self
    }
    /// How hard it worked, from the oldest to the newest, each from 0 to 1.
    #[must_use]
    pub fn with_past(mut self, past: impl IntoIterator<Item = f32>) -> Self {
        self.past = past.into_iter().map(part).collect();
        self
    }
    /// What else is known about it, with a word for each: "61 °C" and "Heat". Two have room.
    #[must_use]
    pub fn with_fact(mut self, value: impl Into<String>, word: impl Into<String>) -> Self {
        self.facts.push((value.into(), word.into()));
        self
    }
    fn high(&self) -> f32 {
        if self.kind == RackKind::Storage {
            2.
        } else {
            1.
        }
    }
    fn news(&self) -> &str {
        match &self.state {
            RackState::Warning(words) | RackState::Down(words) => words,
            _ => "",
        }
    }
    fn lives(&self) -> bool {
        matches!(self.state, RackState::Running | RackState::Warning(_))
    }
    /// The worse, the higher.
    fn trouble(&self) -> u8 {
        match self.state {
            RackState::Down(_) => 2,
            RackState::Warning(_) => 1,
            _ => 0,
        }
    }
}

/// The words of a [`ServerRack`].
#[derive(Clone, Debug)]
pub struct RackWords {
    /// While every machine works.
    pub well: String,
    /// The states of a machine: it works, it was switched off.
    pub states: [String; 2],
    /// Below the load of a server, of disks, of a switch and of a battery.
    pub loads: [String; 4],
    /// The curve of the load.
    pub past: String,
    /// The buttons that go to the machine above and below.
    pub steps: [String; 2],
    /// How many work of how many.
    pub count: fn(usize, usize) -> String,
}
impl Default for RackWords {
    fn default() -> Self {
        Self {
            well: "All running".into(),
            states: ["Running", "Off"].map(Into::into),
            loads: ["Load", "Used", "Traffic", "Charge"].map(Into::into),
            past: "Last hour".into(),
            steps: ["The one above", "The one below"].map(Into::into),
            count: |up, all| format!("{up} of {all}"),
        }
    }
}

/// A rack of machines whose lamps flicker as hard as they work.
///
/// The large layout shows one machine closer. It is the one in trouble, until a person goes to
/// another one.
///
/// ```
/// use rusty_gui::{RackKind, RackState, RackUnit, ServerRack};
/// let mut rack = ServerRack::new("Rack 4", [
///     RackUnit::new(RackKind::Switch, "Switch").with_load(0.2),
///     RackUnit::new(RackKind::Server, "web-1").with_load(0.42),
///     RackUnit::new(RackKind::Server, "web-2").with_state(RackState::Down("No answer".into())),
/// ]);
/// assert_eq!(rack.running(), 2);
/// assert_eq!(rack.shown(), 2);
/// rack.set_shown(Some(1));
/// ```
#[derive(Debug)]
pub struct ServerRack {
    id: WidgetId,
    card: GlanceCard,
    controls: Controls,
    beat: Beat,
    /// Where the light of the shown machine is, and how high it is.
    ease: [Animated<f32>; Self::EASES],
    name: String,
    units: Vec<RackUnit>,
    chosen: Option<usize>,
    words: RackWords,
    places: Story,
}
impl ServerRack {
    const EASES: usize = 2;
    /// What the rack is called, and its machines from the top down.
    pub fn new(name: impl Into<String>, units: impl IntoIterator<Item = RackUnit>) -> Self {
        Self {
            id: WidgetId::next(),
            card: GlanceCard::new(),
            controls: Controls::default(),
            beat: Beat::default(),
            ease: eases(),
            name: name.into(),
            units: units.into_iter().collect(),
            chosen: None,
            words: RackWords::default(),
            places: Story::default(),
        }
    }
    /// Your own words.
    #[must_use]
    pub fn with_words(mut self, words: RackWords) -> Self {
        self.words = words;
        self
    }
    /// The machines from the top down, with their new readings.
    pub fn set_units(&mut self, units: impl IntoIterator<Item = RackUnit>) {
        self.units = units.into_iter().collect();
    }
    /// Shows one machine closer, or again the one in trouble.
    pub fn set_shown(&mut self, unit: Option<usize>) {
        self.chosen = unit.filter(|i| *i < self.units.len());
    }
    /// The number of the machine that the large layout shows closer.
    #[must_use]
    pub fn shown(&self) -> usize {
        self.chosen
            .filter(|i| *i < self.units.len())
            .or(self.worst())
            .unwrap_or(0)
    }
    /// How many machines work.
    #[must_use]
    pub fn running(&self) -> usize {
        self.units.iter().filter(|u| u.lives()).count()
    }
    card_methods!();

    fn known(&self) -> bool {
        self.card.state().has_value() && !self.units.is_empty()
    }
    /// The machine that needs somebody the most.
    fn worst(&self) -> Option<usize> {
        let most = self.units.iter().map(RackUnit::trouble).max()?;
        let first = self.units.iter().position(|u| u.trouble() == most);
        first.filter(|_| most > 0)
    }
    /// Where a machine begins, counted in single heights from the top, and how high it is.
    fn place_of(&self, unit: usize) -> [f32; 2] {
        let above: f32 = self.units.iter().take(unit).map(RackUnit::high).sum();
        [above, self.units.get(unit).map_or(1., RackUnit::high)]
    }
    fn aims(&self) -> [f32; Self::EASES] {
        self.place_of(self.shown())
    }
    /// The lamps change a few times in a second, which is all that a lamp needs.
    fn runs(&self) -> Option<f32> {
        let lives = self.beat.lively && self.card.state().is_live();
        let works = |u: &RackUnit| u.lives() && u.kind != RackKind::Power && u.load > 0.;
        (lives && self.units.iter().any(works)).then_some(160.)
    }
    fn pass(&mut self, seconds: f32) {
        self.beat.clock += seconds.min(0.5);
    }
    fn act(&mut self, act: Act) {
        let at = self.shown();
        match pressed(act) {
            Some(UP) => self.chosen = Some(at.saturating_sub(1)),
            Some(BUTTON) => self.chosen = Some((at + 1).min(self.units.len().saturating_sub(1))),
            _ => {}
        }
    }
    /// What there is to say about the whole rack.
    fn status(&self) -> String {
        match self.worst().map(|i| &self.units[i]) {
            _ if !self.known() => String::new(),
            Some(unit) => format!("{}: {}", unit.name, unit.news()),
            None => self.words.well.clone(),
        }
    }
    fn state(&self, unit: &RackUnit) -> String {
        match &unit.state {
            RackState::Running => self.words.states[0].clone(),
            RackState::Off => self.words.states[1].clone(),
            RackState::Warning(words) | RackState::Down(words) => words.clone(),
        }
    }
    fn aloud(&self) -> String {
        let shown = self.chosen.and_then(|i| self.units.get(i));
        match shown {
            Some(unit) => format!("{} {}", unit.name, self.state(unit)),
            None if self.worst().is_some() => self.status(),
            None => String::new(),
        }
    }
    fn summary(&self) -> String {
        if !self.known() {
            return self.name.clone();
        }
        let count = (self.words.count)(self.running(), self.units.len());
        super::spoken([self.name.as_str(), &count, &self.status()])
    }

    fn arrange(&mut self, r: Rect, ctx: &UiContext<'_>) {
        let shown = self.shown();
        let has_past = self.units.iter().any(|u| u.past.len() > 1);
        let disc = ctx.theme.control_heights.md;
        let wants = Wants {
            bar: if has_past { choice_height(ctx) } else { 0. },
            beside: Some(disc),
            small_button: false,
        };
        self.places = Story::arrange(&mut self.card, r, ctx, wants);
        // Medium says how the whole rack is. There is nothing to choose.
        self.controls.start();
        if self.card.size() != GlanceSize::Large {
            self.places.button = Rect::ZERO;
            return;
        }
        let known = self.known();
        let [up, down] = &self.words.steps;
        let more = ((ctx.control_height() - disc) * 0.5).max(0.);
        let above = self.places.beside.inflate(more);
        self.controls
            .add(UP, above, up, Deed::Press, known && shown > 0);
        let below = button_room(&self.places, ctx);
        let more = shown + 1 < self.units.len();
        self.controls
            .add(BUTTON, below, down, Deed::Press, known && more);
    }
    fn paint_parts(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>, seen: f32) {
        let t = ctx.theme;
        let picture = self.card.drawn(PICTURE);
        self.card
            .paint_picture(c, picture, None, t, |c, r| self.paint_scene(c, r, t));
        let known = self.known();
        let large = self.card.size() == GlanceSize::Large;
        let status = self.status();
        let unit = self.units.get(self.shown()).filter(|_| known);
        let mut told = Told {
            name: match unit {
                Some(unit) if large => unit.name.clone(),
                _ => self.name.clone(),
            },
            value: if known {
                (self.words.count)(self.running(), self.units.len())
            } else {
                "–".into()
            },
            short: if known {
                status.clone()
            } else {
                self.name.clone()
            },
            more: String::new(),
            detail: unit.map_or(String::new(), |u| {
                format!("{}  ·  {}", self.name, self.state(u))
            }),
        };
        paint_news(c, &self.card, &self.places, (&mut told, &status), t, seen);
        let Some(unit) = unit.filter(|_| large) else {
            return;
        };
        let mut facts = Vec::new();
        let load = if unit.lives() {
            format!("{:.0} %", unit.load * 100.)
        } else {
            "–".into()
        };
        facts.push((load, self.words.loads[unit.kind as usize].as_str()));
        let more = unit.facts.iter().take(3 - facts.len());
        facts.extend(more.map(|(value, word)| (value.clone(), word.as_str())));
        self.places.paint_facts(c, &self.card, &facts, t, seen);
        let ink = Tones::new(t, &self.card);
        let tone = Self::lamp(unit, &ink, false);
        let past = (unit.past.as_slice(), 1.);
        paint_hill(c, self.places.bar, &self.words.past, past, tone, t, seen);
        let own = (&self.card, &self.controls, self.id);
        story_button(c, own, IconName::ChevronDown, None, ctx);
        if self.controls.has(UP) {
            let (look, on) = (
                self.controls.look(self.id, UP, ctx),
                self.controls.enabled(UP),
            );
            let width = t.input_border_width();
            sign_disc(c, self.places.beside, look, None, on, t, |c, r, ink| {
                let ink = ink.with_alpha(seen);
                crate::widgets::draw_icon(c, r, IconName::ChevronUp, width, ink);
            });
        }
    }
    /// The color of the lamp of a machine. On its dark front it is always bright.
    fn lamp(unit: &RackUnit, ink: &Tones<'_>, front: bool) -> Color {
        let of = |index: usize, [pale, dark]: [f32; 2], chroma: f32| {
            ink.of(index, [if front { dark } else { pale }, dark], chroma)
        };
        match unit.state {
            RackState::Running => of(5, [0.55, 0.8], 0.17),
            RackState::Warning(_) => of(3, [0.68, 0.84], 0.16),
            RackState::Down(_) => of(7, [0.58, 0.68], 0.21),
            RackState::Off => of(0, [0.6, 0.42], 0.01),
        }
    }

    fn paint_scene(&self, c: &mut Canvas<'_>, r: Rect, t: &Theme) {
        let ink = Tones::new(t, &self.card);
        // A dark hall with cold light, in a light app a little brighter.
        let hall = [
            (0., ink.of(0, [0.34, 0.15], 0.03)),
            (0.5, ink.of(0, [0.42, 0.2], 0.035)),
            (1., ink.of(0, [0.27, 0.12], 0.03)),
        ];
        fade(c, r, 0., &hall);
        let mut f = Field::new(c, r, 100.);
        let half = r.width / f.scale * 0.5;
        let small = is_small(&self.card);
        // Trays with cables above, and a floor that shines.
        let steel = ink.of(0, [0.5, 0.28], 0.02);
        f.rect([-half, 2.6, half * 2., 1.1], 0., steel);
        f.rect([-half, 6.4, half * 2., 1.1], 0., steel);
        for i in 0..5 {
            let color = ink.of([0, 3, 5, 7, 2][i], [0.62, 0.55], 0.12);
            f.rect([-half, 3.8 + 0.5 * i as f32, half * 2., 0.42], 0., color);
        }
        f.rect(
            [-half, 93., half * 2., 7.],
            0.,
            ink.of(0, [0.36, 0.17], 0.03),
        );
        let wide = 80.;
        for side in [-1., 1.] {
            self.neighbor(&mut f, side * (wide + 7.), wide, &ink);
        }
        let cold = ink.of(2, [0.8, 0.7], 0.09);
        f.light((0., 96.), [62., 14.], cold, 0.3);
        // The rack itself.
        let frame = ink.of(0, [0.2, 0.09], 0.012);
        f.rect([-wide * 0.5 - 3., 8.6, wide + 6., 86.4], 1.4, frame);
        f.rect(
            [-wide * 0.5 - 3., 8.6, wide + 6., 1.2],
            0.6,
            ink.of(0, [0.55, 0.32], 0.015),
        );
        f.rect(
            [-wide * 0.5, 11.6, wide, 80.6],
            0.4,
            ink.of(0, [0.13, 0.05], 0.01),
        );
        let rows: f32 = self.units.iter().map(RackUnit::high).sum();
        let one = 79.4 / rows.max(if small { 5. } else { 7. });
        let at = |i: usize| {
            let [above, high] = self.place_of(i);
            [
                -wide * 0.5 + 1.,
                12.2 + above * one,
                wide - 2.,
                high * one - 0.7,
            ]
        };
        // Plates where nothing stands.
        let mut y = 12.2 + rows * one;
        while y + one < 92.4 {
            f.rect(
                [-wide * 0.5 + 1., y, wide - 2., one - 0.7],
                0.6,
                ink.of(0, [0.24, 0.13], 0.012),
            );
            y += one;
        }
        let known = self.known();
        for (i, unit) in self.units.iter().enumerate() {
            self.unit(&mut f, at(i), (i as u32, unit), &ink);
        }
        if !known {
            return;
        }
        // The shown one is pulled out a little.
        if self.card.size() == GlanceSize::Large {
            let [above, high] = self.now();
            let shown = self.shown();
            let y = 12.2 + above * one;
            let place = [-wide * 0.5 - 2.6, y - 1., wide + 5.2, high * one + 1.3];
            f.light(
                (0., y + high * one + 1.),
                [wide * 0.56, 5.],
                ink.night(),
                0.8,
            );
            f.rect(place, 1.2, ink.of(0, [0.94, 0.88], 0.015));
            let [x, y, w, h] = place;
            let inner = [x + 0.8, y + 0.8, w - 1.6, h - 1.6];
            self.unit(&mut f, inner, (shown as u32, &self.units[shown]), &ink);
        }
        if let Some(i) = self.worst() {
            let [_, y, _, h] = at(i);
            let y = (y + h * 0.5).clamp(12., 88.);
            let side = (13. * f.scale).max(20.);
            let o = f.at(wide * 0.5 + 3., y);
            fault_mark(f.c, o, side, t);
        }
    }
    /// The next rack in the row. Its lamps belong to somebody else.
    fn neighbor(&self, f: &mut Field<'_, '_>, x: f32, wide: f32, ink: &Tones<'_>) {
        f.rect(
            [x - wide * 0.5 - 2.4, 9.6, wide + 4.8, 84.],
            1.2,
            ink.of(0, [0.24, 0.1], 0.014),
        );
        for i in 0..13_u32 {
            let y = 12.6 + 6.1 * i as f32;
            let front = ink.of(0, [0.3, 0.14], 0.014);
            f.rect([x - wide * 0.5, y, wide, 5.5], 0.4, front);
            let near = x - wide * 0.5 * x.signum();
            for n in 0..7_u32 {
                let id = i * 9 + n + if x < 0. { 300 } else { 0 };
                if chance(id, 3) > 0.45 {
                    let glow = ink.of([5, 2, 5, 3][id as usize % 4], [0.72, 0.6], 0.13);
                    let lamp = near + x.signum() * (3. + 3.2 * n as f32);
                    f.dot(lamp, y + 2.8, 0.6, glow.with_alpha(0.75));
                }
            }
        }
    }
    /// The front of one machine.
    fn unit(
        &self,
        f: &mut Field<'_, '_>,
        [x, y, w, h]: [f32; 4],
        (id, unit): (u32, &RackUnit),
        ink: &Tones<'_>,
    ) {
        let known = self.known();
        let on = known && unit.lives();
        let front = ink.of(0, [0.36, 0.23], 0.014);
        let edge = ink.of(0, [0.52, 0.36], 0.014);
        let deep = ink.of(0, [0.18, 0.09], 0.012);
        f.rect([x, y, w, h], 0.6, front);
        f.rect([x, y, w, 0.55], 0.3, edge);
        // The ears with their screws.
        for side in [x, x + w - 3.6] {
            f.rect([side, y, 3.6, h], 0.5, ink.of(0, [0.44, 0.29], 0.012));
            f.dot(side + 1.8, y + h * 0.5, 0.65, deep);
        }
        let (left, right) = (x + 5.4, x + w - 5.4);
        let middle = y + h * 0.5;
        // How often a lamp is on is how hard the machine works.
        let step = (self.beat.clock * 6.) as u32;
        let flickers = |n: u32, load: f32| {
            on && chance(step.wrapping_mul(31).wrapping_add(id * 57 + n), 9) < 0.12 + 0.8 * load
        };
        let off = ink.of(0, [0.3, 0.17], 0.01);
        let lamp = Self::lamp(unit, ink, true);
        let glow = |f: &mut Field<'_, '_>, x: f32, y: f32, size: f32, color: Color| {
            f.light((x, y), [size * 4., size * 3.4], color, 0.5);
            f.dot(x, y, size, color);
        };
        let state = (right - 1., middle);
        if known && unit.state != RackState::Off {
            glow(f, state.0, state.1, 1.1, lamp);
        } else {
            f.dot(state.0, state.1, 1.1, off);
        }
        let work = ink.of(2, [0.84, 0.82], 0.13);
        match unit.kind {
            RackKind::Server => {
                // Drives, a lamp on each, and the load as a row of bars.
                let each = 5.2;
                for n in 0..7_u32 {
                    let x = left + each * n as f32;
                    f.rect([x, y + 1.3, each - 0.8, h - 2.4], 0.4, deep);
                    f.rect([x + 0.6, y + h - 2.5, each - 2., 0.6], 0.2, edge);
                    let color = if flickers(n, unit.load) { work } else { off };
                    f.dot(x + 1.2, y + 2.5, 0.55, color);
                }
                let from = left + each * 7. + 2.;
                let bars = 10;
                let room = (right - 4. - from) / bars as f32;
                let load = if on { unit.load } else { 0. };
                for n in 0..bars {
                    let is_on = (n as f32) < load * bars as f32;
                    let color = match n {
                        _ if !is_on => off,
                        0..7 => ink.of(5, [0.78, 0.76], 0.15),
                        7..9 => ink.of(3, [0.84, 0.84], 0.15),
                        _ => ink.of(7, [0.68, 0.68], 0.19),
                    };
                    let x = from + room * n as f32;
                    f.rect([x, y + h * 0.28, room - 0.7, h * 0.44], 0.3, color);
                }
            }
            RackKind::Storage => {
                let (columns, rows) = (6, 2);
                let each = (right - 4. - left) / columns as f32;
                let high = (h - 1.6) / rows as f32;
                for n in 0..columns * rows {
                    let (cx, cy) = (n % columns, n / columns);
                    let x = left + each * cx as f32;
                    let y = y + 1.2 + high * cy as f32;
                    f.rect([x, y, each - 0.8, high - 0.8], 0.5, deep);
                    f.rect(
                        [x + 0.8, y + 0.8, each - 4.2, high - 2.4],
                        0.4,
                        ink.of(0, [0.3, 0.18], 0.01),
                    );
                    let color = if flickers(n as u32 + 20, unit.load * 0.6) {
                        work
                    } else {
                        off
                    };
                    f.dot(x + each - 2.2, y + 1.6, 0.6, color);
                    let color = if on {
                        ink.of(5, [0.74, 0.72], 0.14)
                    } else {
                        off
                    };
                    f.dot(x + each - 2.2, y + high - 2.4, 0.6, color);
                }
            }
            RackKind::Switch => {
                let ports = 16;
                let each = (right - 4. - left) / ports as f32;
                for n in 0..ports {
                    let x = left + each * n as f32;
                    let used = chance(n as u32, 17) > 0.2;
                    f.rect([x, y + h * 0.44, each - 0.6, h * 0.42], 0.2, deep);
                    let color = match (used && on, flickers(n as u32 + 40, unit.load)) {
                        (true, true) => ink.of(5, [0.82, 0.82], 0.18),
                        (true, false) => ink.of(5, [0.55, 0.45], 0.1),
                        _ => off,
                    };
                    f.rect([x + 0.3, y + h * 0.17, each - 1.2, h * 0.15], 0.2, color);
                    if used {
                        let cable = ink.of([0, 3, 2][n % 3], [0.66, 0.6], 0.12);
                        f.rect([x + 0.9, y + h * 0.54, each - 2.4, h * 0.32], 0.2, cable);
                    }
                }
            }
            RackKind::Power => {
                // A display with the charge, and slits for the air.
                let glass = [left, y + h * 0.18, 21., h * 0.64];
                f.rect(glass, 0.6, deep);
                let charge = if known { unit.load } else { 0. };
                let color = if on { lamp } else { off };
                for n in 0..6 {
                    let is_on = (n as f32) < charge * 6.;
                    let place = [left + 1.2 + 3.2 * n as f32, y + h * 0.32, 2.5, h * 0.36];
                    f.rect(place, 0.3, if is_on { color } else { off });
                }
                let mut x = left + 26.;
                while x < right - 5. {
                    f.rect([x, y + h * 0.22, 1.1, h * 0.56], 0.5, deep);
                    x += 2.6;
                }
            }
        }
    }
}
live_card!(ServerRack);
