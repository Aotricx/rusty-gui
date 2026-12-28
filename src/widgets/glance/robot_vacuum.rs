//! A robot that cleans: the plan of the home, and the clean lanes it leaves behind.
use super::home_parts::{
    Act, BUTTON, Controls, Deed, PICTURE, Sign, Story, Told, Wants, card_access, card_methods,
    draw_sign, sign_disc, text, tick,
};
use super::live_parts::{
    Beat, Tones, button_room, eases, fault_mark, is_small, live_card, part, story_button,
};
use super::time_parts::chance;
use super::{GlanceCard, GlanceSize, GlanceState, draw_icon};
use crate::{AccessAction, font, prelude::*};
use std::f32::consts::TAU;

/// A room on the plan of a [`RobotVacuum`].
#[derive(Clone, Debug, PartialEq)]
pub struct CleanRoom {
    name: String,
    area: Rect,
}
impl CleanRoom {
    /// Its name and where it lies, in meters. All rooms have the same origin.
    pub fn new(name: impl Into<String>, area: Rect) -> Self {
        Self {
            name: name.into(),
            area,
        }
    }
}

/// What a [`RobotVacuum`] does.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum VacuumStage {
    /// It stands at its dock.
    #[default]
    Docked,
    /// It cleans.
    Cleaning,
    /// It waits where it is.
    Paused,
    /// It goes home.
    Returning,
    /// It needs help, in your words: "Stuck at the sofa".
    Fault(String),
}

/// What a person wants from the robot.
#[derive(Clone, Debug, PartialEq)]
pub enum VacuumChange {
    /// Clean these rooms, by their place in the list. All of them when none was chosen.
    Clean(Vec<usize>),
    /// Wait.
    Pause,
    /// Go on.
    GoOn,
    /// Go to the dock.
    GoHome,
}

/// The words of a [`RobotVacuum`].
#[derive(Clone, Debug)]
pub struct VacuumWords {
    /// At the dock, cleaning, paused and going home.
    pub stages: [String; 4],
    /// Names of the buttons: clean, pause, go on, go home.
    pub buttons: [String; 4],
    /// Below the facts: the area, the time and the battery.
    pub facts: [String; 3],
    /// An area in square meters: "24 m²".
    pub area: fn(f32) -> String,
    /// Minutes: "18 min".
    pub time: fn(u32) -> String,
}
impl Default for VacuumWords {
    fn default() -> Self {
        Self {
            stages: ["At the dock", "Cleaning", "Paused", "Going home"].map(Into::into),
            buttons: ["Clean", "Pause", "Go on", "Go home"].map(Into::into),
            facts: ["Cleaned", "Time", "Battery"].map(Into::into),
            area: |m| format!("{m:.0} m²"),
            time: |m| format!("{m} min"),
        }
    }
}

/// A robot vacuum on the plan of the home.
///
/// In the large layout a person presses the rooms that shall be cleaned.
///
/// ```
/// use rusty_gui::{CleanRoom, Point, Rect, RobotVacuum, VacuumStage};
/// let mut robot = RobotVacuum::new("Robot", [
///     CleanRoom::new("Kitchen", Rect::new(0., 0., 4., 3.)),
///     CleanRoom::new("Hall", Rect::new(0., 3., 4., 2.)),
/// ])
/// .with_doors([Point::new(2., 3.)])
/// .with_dock(Point::new(0.3, 4.7))
/// .with_battery(100.);
///
/// // While it works, for each place it reports:
/// robot.set_stage(VacuumStage::Cleaning);
/// robot.go_to(Point::new(0.5, 0.5));
/// robot.go_to(Point::new(3.5, 0.5));
/// robot.set_done(2.4, 3);
/// ```
#[derive(Debug)]
pub struct RobotVacuum {
    id: WidgetId,
    card: GlanceCard,
    controls: Controls,
    beat: Beat,
    /// Where it is, in meters.
    ease: [Animated<f32>; Self::EASES],
    name: String,
    rooms: Vec<CleanRoom>,
    doors: Vec<Point>,
    dock: Option<Point>,
    way: Vec<Point>,
    stage: VacuumStage,
    chosen: Vec<bool>,
    area: f32,
    minutes: u32,
    battery: Option<f32>,
    words: VacuumWords,
    change: Option<VacuumChange>,
    places: Story,
}
const HOME: usize = 4;
const ROOM: usize = 10;
/// Half the width of a clean lane, in meters.
const LANE: f32 = 0.17;

impl RobotVacuum {
    const EASES: usize = 2;
    /// A robot at its dock, and the rooms it can go to.
    pub fn new(name: impl Into<String>, rooms: impl IntoIterator<Item = CleanRoom>) -> Self {
        let rooms: Vec<_> = rooms.into_iter().collect();
        Self {
            id: WidgetId::next(),
            card: GlanceCard::new(),
            controls: Controls::default(),
            beat: Beat::default(),
            ease: eases(),
            name: name.into(),
            chosen: vec![false; rooms.len()],
            rooms,
            doors: Vec::new(),
            dock: None,
            way: Vec::new(),
            stage: VacuumStage::default(),
            area: 0.,
            minutes: 0,
            battery: None,
            words: VacuumWords::default(),
            change: None,
            places: Story::default(),
        }
    }
    /// The middle of each door, in meters.
    #[must_use]
    pub fn with_doors(mut self, doors: impl IntoIterator<Item = Point>) -> Self {
        self.doors = doors.into_iter().collect();
        self
    }
    /// Where the dock stands, in meters.
    #[must_use]
    pub fn with_dock(mut self, dock: Point) -> Self {
        self.dock = Some(dock);
        self
    }
    /// The places it was at since it left the dock, in meters. The last one is where it is.
    #[must_use]
    pub fn with_way(mut self, way: impl IntoIterator<Item = Point>) -> Self {
        self.way = way
            .into_iter()
            .filter(|p| p.x.is_finite() && p.y.is_finite())
            .collect();
        self
    }
    /// What it does.
    #[must_use]
    pub fn with_stage(mut self, stage: VacuumStage) -> Self {
        self.set_stage(stage);
        self
    }
    /// Square meters and minutes since it left the dock.
    #[must_use]
    pub fn with_done(mut self, area: f32, minutes: u32) -> Self {
        self.set_done(area, minutes);
        self
    }
    /// Its battery in percent.
    #[must_use]
    pub fn with_battery(mut self, percent: f32) -> Self {
        self.set_battery(Some(percent));
        self
    }
    /// The rooms that are chosen at first, by their place in the list.
    #[must_use]
    pub fn with_chosen(mut self, rooms: impl IntoIterator<Item = usize>) -> Self {
        for room in rooms {
            if let Some(on) = self.chosen.get_mut(room) {
                *on = true;
            }
        }
        self
    }
    /// Your own words.
    #[must_use]
    pub fn with_words(mut self, words: VacuumWords) -> Self {
        self.words = words;
        self
    }
    /// It has come to a place, in meters.
    pub fn go_to(&mut self, place: Point) {
        if place.x.is_finite() && place.y.is_finite() {
            self.way.push(place);
        }
    }
    /// A new tour: the clean lanes of the last one go.
    pub fn clear_way(&mut self) {
        self.way.clear();
    }
    /// Says what it does.
    pub fn set_stage(&mut self, stage: VacuumStage) {
        self.stage = stage;
    }
    /// Square meters and minutes since it left the dock.
    pub fn set_done(&mut self, area: f32, minutes: u32) {
        self.area = if area.is_finite() { area.max(0.) } else { 0. };
        self.minutes = minutes;
    }
    /// Its battery in percent.
    pub fn set_battery(&mut self, percent: Option<f32>) {
        self.battery = percent.map(|p| part(p / 100.) * 100.);
    }
    /// What it does.
    #[must_use]
    pub fn stage(&self) -> &VacuumStage {
        &self.stage
    }
    /// The rooms a person chose, by their place in the list.
    #[must_use]
    pub fn chosen(&self) -> Vec<usize> {
        let on = self.chosen.iter().enumerate().filter(|(_, on)| **on);
        on.map(|(i, _)| i).collect()
    }
    /// What a person wants since the last call.
    pub fn take_change(&mut self) -> Option<VacuumChange> {
        self.change.take()
    }
    card_methods!();

    fn known(&self) -> bool {
        self.card.state().has_value()
    }
    fn is_out(&self) -> bool {
        self.stage != VacuumStage::Docked
    }
    /// Where it stands, in meters.
    fn here(&self) -> Option<Point> {
        let out = self.way.last().copied().filter(|_| self.is_out());
        out.or(self.dock)
            .or_else(|| self.rooms.first().map(|r| r.area.center()))
    }
    fn aims(&self) -> [f32; Self::EASES] {
        self.here().map_or([0.; 2], |p| [p.x, p.y])
    }
    fn runs(&self) -> Option<f32> {
        let lives = self.beat.lively && self.card.state().is_live();
        (lives && self.stage == VacuumStage::Cleaning).then_some(50.)
    }
    fn pass(&mut self, seconds: f32) {
        self.beat.clock += seconds.min(0.1);
    }
    fn act(&mut self, act: Act) {
        let Act::Press(key) = act else {
            return;
        };
        let change = match key {
            BUTTON => match self.stage {
                VacuumStage::Docked => {
                    self.way.clear();
                    (VacuumStage::Cleaning, VacuumChange::Clean(self.chosen()))
                }
                VacuumStage::Cleaning | VacuumStage::Returning => {
                    (VacuumStage::Paused, VacuumChange::Pause)
                }
                _ => (VacuumStage::Cleaning, VacuumChange::GoOn),
            },
            HOME => (VacuumStage::Returning, VacuumChange::GoHome),
            key => {
                if let Some(on) = self.chosen.get_mut(key - ROOM) {
                    *on = !*on;
                }
                return;
            }
        };
        self.stage = change.0;
        self.change = Some(change.1);
    }
    fn button(&self) -> usize {
        match self.stage {
            VacuumStage::Docked => 0,
            VacuumStage::Cleaning | VacuumStage::Returning => 1,
            _ => 2,
        }
    }
    fn status(&self) -> &str {
        let [docked, cleaning, paused, home] = &self.words.stages;
        match &self.stage {
            VacuumStage::Docked => docked,
            VacuumStage::Cleaning => cleaning,
            VacuumStage::Paused => paused,
            VacuumStage::Returning => home,
            VacuumStage::Fault(words) => words,
        }
    }
    /// The room it is in.
    fn room(&self) -> Option<&str> {
        let at = self.here().filter(|_| self.is_out())?;
        let found = self.rooms.iter().find(|r| r.area.contains(at));
        found.map(|r| r.name.as_str())
    }
    fn charge(&self) -> Option<String> {
        self.battery.map(|b| format!("{b:.0} %"))
    }
    fn value(&self) -> String {
        match &self.stage {
            _ if !self.known() => "–".into(),
            VacuumStage::Docked => self.charge().unwrap_or_else(|| self.status().into()),
            VacuumStage::Fault(words) => words.clone(),
            _ => (self.words.area)(self.area),
        }
    }
    fn aloud(&self) -> String {
        match self.stage {
            VacuumStage::Fault(_) => super::spoken([self.name.as_str(), self.status()]),
            _ => String::new(),
        }
    }
    fn summary(&self) -> String {
        if !self.known() {
            return self.name.clone();
        }
        let out = self.is_out();
        let some = |s: String| if out { s } else { String::new() };
        let charge = self.charge();
        let charge = charge.map(|c| format!("{} {c}", self.words.facts[2]));
        super::spoken([
            self.name.as_str(),
            self.status(),
            self.room().unwrap_or_default(),
            &some((self.words.area)(self.area)),
            &some((self.words.time)(self.minutes)),
            &charge.unwrap_or_default(),
        ])
    }
    /// From meters to the picture.
    fn plan(&self, r: Rect, t: &Theme) -> Plan {
        let first = self
            .rooms
            .first()
            .map_or(Rect::new(0., 0., 1., 1.), |r| r.area);
        let all = self.rooms.iter().fold(first, |a, room| {
            let b = room.area;
            let (x, y) = (a.x.min(b.x), a.y.min(b.y));
            Rect::new(
                x,
                y,
                a.right().max(b.right()) - x,
                a.bottom().max(b.bottom()) - y,
            )
        });
        let room = r.inset(Insets::all(if is_small(&self.card) {
            t.spacing.s2
        } else {
            t.spacing.s4
        }));
        let scale = (room.width / all.width.max(0.1)).min(room.height / all.height.max(0.1));
        let o = Point::new(
            r.center().x - all.center().x * scale,
            r.center().y - all.center().y * scale,
        );
        Plan { o, scale }
    }

    fn arrange(&mut self, r: Rect, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        let wants = Wants {
            bar: 0.,
            beside: Some(t.control_heights.md),
            small_button: false,
        };
        self.places = Story::arrange(&mut self.card, r, ctx, wants);
        self.controls.start();
        let usable = self.usable();
        if self.card.size() == GlanceSize::Large && self.rooms.len() > 1 {
            let plan = self.plan(self.places.place(PICTURE), t);
            let free = usable && self.stage == VacuumStage::Docked;
            let places = self.rooms.iter().map(|r| plan.rect(r.area)).collect();
            let picture = self.places.place(PICTURE);
            let places = in_reach(places, picture, ctx.control_height());
            for (i, (room, place)) in self.rooms.iter().zip(places).enumerate() {
                let deed = Deed::Toggle(self.chosen[i]);
                self.controls.add(ROOM + i, place, &room.name, deed, free);
            }
        }
        let [.., home] = &self.words.buttons;
        if !self.places.beside.is_empty() {
            let more = ((ctx.control_height() - self.places.beside.height) * 0.5).max(0.);
            let away = matches!(self.stage, VacuumStage::Cleaning | VacuumStage::Paused);
            let place = self.places.beside.inflate(more);
            self.controls
                .add(HOME, place, home, Deed::Press, usable && away);
        }
        let place = button_room(&self.places, ctx);
        let name = &self.words.buttons[self.button()];
        self.controls.add(BUTTON, place, name, Deed::Press, usable);
    }
    fn paint_parts(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>, seen: f32) {
        let t = ctx.theme;
        let picture = self.card.drawn(PICTURE);
        self.card
            .paint_picture(c, picture, None, t, |c, r| self.paint_plan(c, r, ctx, seen));
        let known = self.known();
        let out = self.is_out() && known;
        let status = self.status().to_owned();
        let room = self.room().filter(|_| known).unwrap_or_default();
        let picked: Vec<_> = self
            .chosen()
            .into_iter()
            .map(|i| self.rooms[i].name.as_str())
            .collect();
        let fault = matches!(self.stage, VacuumStage::Fault(_));
        let doing = if room.is_empty() || fault {
            status.clone()
        } else {
            format!("{status}  ·  {room}")
        };
        let told = Told {
            name: self.name.clone(),
            value: self.value(),
            short: if fault {
                self.name.clone()
            } else {
                status.clone()
            },
            more: if fault { room.to_owned() } else { status },
            detail: if !out && !picked.is_empty() {
                picked.join(", ")
            } else {
                doing
            },
        };
        self.places.paint(c, &self.card, &told, t, seen);
        let [area, time, battery] = &self.words.facts;
        let mut facts = Vec::new();
        if known {
            facts.push(((self.words.area)(self.area), area.as_str()));
            facts.push(((self.words.time)(self.minutes), time.as_str()));
            if let Some(charge) = self.charge() {
                facts.push((charge, battery.as_str()));
            }
        }
        self.places.paint_facts(c, &self.card, &facts, t, seen);
        if self.controls.has(HOME) {
            let look = self.controls.look(self.id, HOME, ctx);
            let can = self.controls.enabled(HOME);
            let going = self.stage == VacuumStage::Returning;
            let tone = going.then(|| self.tone(&Tones::new(t, &self.card)));
            sign_disc(c, self.places.beside, look, tone, can, t, |c, r, ink| {
                draw_icon(c, r, IconName::Home, t.input_border_width(), ink);
            });
        }
        let on = self.button() == 1;
        let icon = if on { IconName::Pause } else { IconName::Play };
        let busy = self.stage == VacuumStage::Cleaning;
        let tone = busy.then(|| self.tone(&Tones::new(t, &self.card)));
        let own = (&self.card, &self.controls, self.id);
        story_button(c, own, icon, tone, ctx);
    }
    fn tone(&self, ink: &Tones<'_>) -> Color {
        ink.of(5, [0.64, 0.74], 0.14)
    }

    fn paint_plan(&self, c: &mut Canvas<'_>, r: Rect, ctx: &UiContext<'_>, seen: f32) {
        let t = ctx.theme;
        let ink = Tones::new(t, &self.card);
        let [x, y] = self.now();
        let small = is_small(&self.card);
        let large = self.card.size() == GlanceSize::Large;
        let plan = self.plan(r, t);
        let k = plan.scale;
        c.fill_rect(r, ink.of(0, [0.9, 0.17], 0.012));
        let wall = ink.of(0, [0.99, 0.42], 0.008);
        let thick = (0.13 * k).clamp(2., 7.);
        // The house stands a little above the ground.
        for room in &self.rooms {
            let place = plan.rect(room.area).inflate(thick);
            let shade = Rect::new(place.x, place.y + 3., place.width, place.height + 2.);
            let dark = ink.night().with_alpha(0.12);
            c.fill_rounded_rect(shade.inflate(2.), CornerRadii::all(4.), dark);
        }
        for room in &self.rooms {
            let place = plan.rect(room.area).inflate(thick * 0.5);
            c.fill_rounded_rect(place, CornerRadii::all(2.), wall);
        }
        let floor = ink.of(1, [0.8, 0.31], 0.035);
        for (i, room) in self.rooms.iter().enumerate() {
            let place = plan.rect(room.area).inset(Insets::all(thick * 0.5));
            c.fill_rect(place, floor);
            c.push_clip(place);
            // Boards of wood.
            let board = 0.42 * k;
            let mut line = place.y + board;
            let seam = floor.mix(ink.night(), 0.09);
            let mut row = 0;
            while line < place.bottom() + board {
                let (a, b) = (Point::new(place.x, line), Point::new(place.right(), line));
                c.draw_line(a, b, 0.7, seam);
                let cut = place.x + place.width * chance(row, i as u32 + 3);
                let (a, b) = (Point::new(cut, line - board), Point::new(cut, line));
                c.draw_line(a, b, 0.7, seam);
                line += board;
                row += 1;
            }
            // Dust, until somebody comes.
            let count = (room.area.width * room.area.height * 7.).min(160.) as u32;
            let dust = floor.mix(ink.night(), 0.36);
            for n in 0..count {
                let at = |of| chance(n + i as u32 * 97, of);
                let p = Point::new(
                    place.x + place.width * at(1),
                    place.y + place.height * at(2),
                );
                c.fill_circle(p, 0.5 + 0.7 * at(3), dust);
            }
            c.pop_clip();
        }
        for door in &self.doors {
            let o = plan.at(*door);
            // It opens the wall that is next to it.
            let near = |a: f32, b: f32| (a - b).abs() < 0.2;
            let upright = self.rooms.iter().any(|r| {
                let r = r.area;
                (near(r.x, door.x) || near(r.right(), door.x))
                    && door.y > r.y + 0.2
                    && door.y < r.bottom() - 0.2
            });
            let (wide, high) = if upright {
                (thick * 1.4, 0.8 * k)
            } else {
                (0.8 * k, thick * 1.4)
            };
            let gap = Rect::new(o.x - wide * 0.5, o.y - high * 0.5, wide, high);
            c.fill_rect(gap, floor);
        }
        let here = Point::new(x, y);
        if self.known() {
            self.paint_way(c, &plan, here, &ink);
        }
        if let Some(dock) = self.dock {
            let o = plan.at(dock);
            let side = (0.36 * k).max(9.);
            let place = Rect::new(o.x - side * 0.5, o.y - side * 0.5, side, side);
            c.fill_rounded_rect(place, CornerRadii::all(side * 0.24), ink.steel(0.25));
            draw_sign(
                c,
                place.inset(Insets::all(side * 0.16)),
                Sign::Bolt,
                1.,
                ink.white(),
            );
        }
        for (i, room) in self.rooms.iter().enumerate().filter(|_| large) {
            let place = plan.rect(room.area);
            let look = self.controls.look(self.id, ROOM + i, ctx);
            let on = self.chosen[i];
            let field = place.inset(Insets::all(thick * 0.5));
            let accent = t.palette.accent;
            if on || look.hover {
                let deep = if on { 0.26 } else { 0.1 };
                c.fill_rect(field, accent.with_alpha(deep));
            }
            if on {
                c.stroke_rounded_rect(field, CornerRadii::all(2.), 2., accent);
            }
            if look.focus {
                let round = CornerRadii::all(3.);
                c.draw_focus_ring(field, round, t.focus_width, 0., t.palette.focus);
            }
            // The name on a plate, so that it can be read on every floor.
            let size = t.type_scale.meta;
            let weight = FontWeight::Medium;
            let wide = font::measure_text(&room.name, size, weight).width.ceil() + 1.;
            let high = font::line_height(size) + 2.;
            let sign = if on { high } else { 0. };
            let plate = Rect::new(
                field.x + 5.,
                field.y + 5.,
                (wide + 10. + sign).min(field.width - 10.),
                high,
            );
            if plate.width < 20. || plate.bottom() > field.bottom() {
                continue;
            }
            let round = CornerRadii::all(high * 0.5);
            let ground = if on { accent } else { t.palette.surface };
            c.fill_rounded_rect(
                plate,
                round,
                ground.with_alpha(seen * if on { 1. } else { 0.88 }),
            );
            let words = if on {
                super::home_parts::ink_on(accent, t)
            } else {
                t.palette.text
            };
            if on {
                let mark = Rect::new(plate.x + 3., plate.y + 3., high - 6., high - 6.);
                draw_icon(c, mark, IconName::Check, t.input_border_width(), words);
            }
            let row = Rect::new(plate.x + 5. + sign * 0.8, plate.y, wide, high);
            text(
                c,
                t,
                row,
                &room.name,
                (size, weight),
                words.with_alpha(seen),
                0.,
            );
        }
        self.paint_robot(
            c,
            plan.at(here),
            (0.2 * k).max(if small { 6.5 } else { 8. }),
            &ink,
            t,
        );
    }
    /// The clean lanes: the floor shines where it was.
    fn paint_way(&self, c: &mut Canvas<'_>, plan: &Plan, here: Point, ink: &Tones<'_>) {
        if self.way.is_empty() {
            return;
        }
        let clean = ink.of(1, [0.93, 0.47], 0.045);
        let shine = clean.mix(ink.white(), 0.45);
        let mut way = self.way.clone();
        if let Some(last) = way.last_mut().filter(|_| self.is_out()) {
            *last = here;
        }
        let points: Vec<_> = way.iter().map(|p| plan.at(*p)).collect();
        let half = LANE * plan.scale;
        for p in &points {
            c.fill_circle(*p, half, clean);
        }
        for pair in points.windows(2) {
            c.draw_line(pair[0], pair[1], half * 2., clean);
        }
        for pair in points.windows(2) {
            c.draw_line(pair[0], pair[1], (half * 0.16).max(0.7), shine);
        }
    }
    fn paint_robot(&self, c: &mut Canvas<'_>, o: Point, radius: f32, ink: &Tones<'_>, t: &Theme) {
        if !self.known() {
            return;
        }
        let head = match self.way.windows(2).last().filter(|_| self.is_out()) {
            Some(pair) if pair[0] != pair[1] => {
                (pair[1].y - pair[0].y).atan2(pair[1].x - pair[0].x)
            }
            _ => -TAU / 4.,
        };
        let on = |turn: f32, far: f32| {
            let (sin, cos) = (head + turn).sin_cos();
            Point::new(o.x + cos * far, o.y + sin * far)
        };
        let color = self.tone(ink);
        if self.stage == VacuumStage::Cleaning {
            // It looks ahead.
            let fan = [
                o,
                on(-0.5, radius * 3.6),
                on(-0.2, radius * 4.),
                on(0.2, radius * 4.),
                on(0.5, radius * 3.6),
            ];
            c.fill_polygon(&fan, color.with_alpha(0.16));
            let fan = [
                o,
                on(-0.42, radius * 2.5),
                on(0., radius * 2.8),
                on(0.42, radius * 2.5),
            ];
            c.fill_polygon(&fan, color.with_alpha(0.2));
        }
        // Its brush turns at the side.
        for i in 0..3 {
            let turn = self.beat.clock * 9. + i as f32 * TAU / 3.;
            let from = on(0.85, radius * 0.9);
            let (sin, cos) = turn.sin_cos();
            let to = Point::new(from.x + cos * radius * 0.5, from.y + sin * radius * 0.5);
            c.draw_line(from, to, (radius * 0.1).max(0.8), ink.steel(0.3));
        }
        let shade = ink.night().with_alpha(0.28);
        c.fill_circle(Point::new(o.x, o.y + radius * 0.14), radius * 1.1, shade);
        c.fill_circle(o, radius, ink.steel(0.3));
        c.fill_circle(o, radius * 0.9, ink.white());
        let front = [
            on(-0.8, radius * 0.72),
            on(-0.4, radius * 0.8),
            on(0., radius * 0.83),
            on(0.4, radius * 0.8),
            on(0.8, radius * 0.72),
        ];
        for pair in front.windows(2) {
            c.draw_line(pair[0], pair[1], (radius * 0.14).max(1.), ink.steel(0.4));
        }
        c.fill_circle(o, radius * 0.4, ink.steel(0.62));
        let lamp = match self.stage {
            VacuumStage::Fault(_) => ink.of(1, [0.68, 0.76], 0.17),
            _ => color,
        };
        c.fill_circle(o, radius * 0.26, lamp);
        if matches!(self.stage, VacuumStage::Fault(_)) {
            let mark = Point::new(o.x + radius * 1.2, o.y - radius * 1.2);
            fault_mark(c, mark, 20., t);
        }
    }
}
/// How meters become pixels.
struct Plan {
    o: Point,
    scale: f32,
}
impl Plan {
    fn at(&self, p: Point) -> Point {
        Point::new(self.o.x + p.x * self.scale, self.o.y + p.y * self.scale)
    }
    fn rect(&self, r: Rect) -> Rect {
        let at = self.at(Point::new(r.x, r.y));
        Rect::new(at.x, at.y, r.width * self.scale, r.height * self.scale)
    }
}
live_card!(RobotVacuum);

/// Rooms too small for a finger get a strip of a larger one beside them, or of the free ground.
fn in_reach(mut rooms: Vec<Rect>, area: Rect, least: f32) -> Vec<Rect> {
    let turned = |r: Rect| Rect::new(r.y, r.x, r.height, r.width);
    for around in [area, turned(area)] {
        for i in 0..rooms.len() {
            let (room, less) = (rooms[i], least - rooms[i].height);
            if less <= 0. {
                continue;
            }
            for y in [room.y - less, room.bottom()] {
                let strip = Rect::new(room.x, y, room.width, less);
                if y < around.y || strip.bottom() > around.bottom() {
                    continue;
                }
                let above = y < room.y;
                // What is left of each room when it gives this strip away.
                let left: Vec<_> = rooms
                    .iter()
                    .enumerate()
                    .map(|(n, r)| {
                        let beside = r.right() <= strip.x + 0.1 || r.x >= strip.right() - 0.1;
                        let apart = r.bottom() <= strip.y || r.y >= strip.bottom();
                        if n == i || beside || apart {
                            *r
                        } else if above {
                            Rect::new(r.x, r.y, r.width, strip.y - r.y)
                        } else {
                            let y = strip.bottom();
                            Rect::new(r.x, y, r.width, r.bottom() - y)
                        }
                    })
                    .collect();
                if left
                    .iter()
                    .zip(&rooms)
                    .all(|(a, b)| a == b || a.height >= least)
                {
                    rooms = left;
                    rooms[i] = Rect::new(room.x, room.y.min(y), room.width, least);
                    break;
                }
            }
        }
        rooms = rooms.into_iter().map(turned).collect();
    }
    rooms
}
