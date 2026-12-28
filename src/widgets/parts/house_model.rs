//! A house that is cut open, drawn from its rooms.
use super::{Act, Controls, Deed, Look, line_label, middle, part_access, plate, ring};
use crate::widgets::{draw_icon, glance::home_parts::of_hue, phone::Glide as Swipe};
use crate::{
    AccessAction, AccessRole, IconName, Semantics,
    animation::{Easing, Pace},
    font,
    prelude::*,
};
use std::f32::consts::{PI, TAU};

/// A piece of furniture. It stands with its back to the wall that is nearest.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Furniture {
    /// A bed with a pillow at the wall.
    Bed,
    /// A sofa with a back.
    Sofa,
    /// A table on one leg.
    Table,
    /// A counter with a hob.
    Kitchen,
    /// A tub with water.
    Bath,
    /// A plant in a pot.
    Plant,
    /// A shelf with books.
    Shelf,
    /// A rug on the floor.
    Rug,
    /// Stairs that go up from the wall.
    Stairs,
}

/// A place in a house in meters: how far from the west, how far from the north, how wide and how
/// deep.
pub type HousePlace = (f32, f32, f32, f32);

/// A room of a [`HouseFloor`].
#[derive(Clone, Debug)]
pub struct HouseRoom {
    id: String,
    name: String,
    place: HousePlace,
    level: f32,
    warmth: f32,
    things: Vec<(Furniture, HousePlace)>,
}
impl HouseRoom {
    /// A room with its walls. Rooms that share a wall touch each other.
    #[must_use]
    pub fn new(id: impl Into<String>, name: impl Into<String>, place: HousePlace) -> Self {
        Self {
            id: id.into(),
            name: name.into(),
            place,
            level: 0.,
            warmth: 0.8,
            things: Vec::new(),
        }
    }
    /// How bright the lamp is, from 0 to 1.
    #[must_use]
    pub fn with_light(mut self, level: f32) -> Self {
        self.level = part(level);
        self
    }
    /// From cold white at 0 to candle light at 1.
    #[must_use]
    pub fn with_warmth(mut self, warmth: f32) -> Self {
        self.warmth = part(warmth);
        self
    }
    /// Puts something into the room. The place counts from the corner of the house, like that of
    /// the room.
    #[must_use]
    pub fn with(mut self, thing: Furniture, place: HousePlace) -> Self {
        self.things.push((thing, place));
        self
    }
    /// Its id.
    #[must_use]
    pub fn id(&self) -> &str {
        &self.id
    }
    /// Its name.
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }
    /// How bright the lamp is, from 0 to 1.
    #[must_use]
    pub fn light(&self) -> f32 {
        self.level
    }
    fn middle(&self) -> (f32, f32) {
        let (x, y, w, d) = self.place;
        (x + w * 0.5, y + d * 0.5)
    }
}
/// A floor of a [`HouseModel`] with its rooms and doors.
#[derive(Clone, Debug)]
pub struct HouseFloor {
    name: String,
    short: String,
    rooms: Vec<HouseRoom>,
    doors: Vec<(f32, f32)>,
}
impl HouseFloor {
    /// A floor with its rooms.
    #[must_use]
    pub fn new(name: impl Into<String>, rooms: impl IntoIterator<Item = HouseRoom>) -> Self {
        Self {
            name: name.into(),
            short: String::new(),
            rooms: rooms.into_iter().collect(),
            doors: Vec::new(),
        }
    }
    /// One or two letters for the button that shows this floor. Without them the floors are
    /// counted from 1.
    #[must_use]
    pub fn with_short(mut self, short: impl Into<String>) -> Self {
        self.short = short.into();
        self
    }
    /// A door in the wall at this place.
    #[must_use]
    pub fn with_door(mut self, x: f32, y: f32) -> Self {
        self.doors.push((x, y));
        self
    }
}

/// What a person did with a [`HouseModel`].
#[derive(Clone, Debug, PartialEq)]
pub enum HouseEvent {
    /// The lamp of a room has another brightness now, from 0 to 1.
    Light(String, f32),
    /// Another floor shows now.
    Floor(usize),
}

/// The words of a [`HouseModel`], for other languages.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HouseWords {
    /// The name of the house for a screen reader.
    pub house: String,
    /// Read for the side it is seen from. `{}` stands for the degrees.
    pub turned: String,
    /// The name of the slider of a lamp. `{}` stands for the room.
    pub light: String,
    /// Shown for a lamp that is off.
    pub off: String,
    /// Read for the button that shows a floor. `{}` stands for its name.
    pub floor: String,
}
impl Default for HouseWords {
    fn default() -> Self {
        Self {
            house: "House".into(),
            turned: "Turned {} degrees".into(),
            light: "Light in {}".into(),
            off: "Off".into(),
            floor: "Floor: {}".into(),
        }
    }
}

const VIEW: usize = 0;
const DIM: usize = 1;
const SWITCH: usize = 2;
const FLOORS: usize = 16;
const ROOMS: usize = 256;
/// How high a floor, a cut wall in front and a wall inside are, in meters.
const STOREY: f32 = 2.5;
const LOW: f32 = 0.22;
const INNER: f32 = 0.95;
const WALL: f32 = 0.16;
/// How far one looks down on it.
const TILT: f32 = 0.92;

/// A house cut open like a doll's house. Turn it with a finger and the walls in front of you sink,
/// press a room and its lamp lights the floor, the walls and the furniture.
///
/// Draw your own house from rooms in meters, or let a person do so.
pub struct HouseModel {
    id: WidgetId,
    floors: Vec<HouseFloor>,
    floor: usize,
    chosen: Option<usize>,
    yaw: f32,
    aim: Option<f32>,
    spin: f32,
    drag: Option<Drag>,
    night: Option<f32>,
    rise: Animated<f32>,
    glow: Vec<Vec<f32>>,
    words: HouseWords,
    events: Vec<HouseEvent>,
    swipe: Swipe,
    controls: Controls,
    bounds: Rect,
    stage: Rect,
    bar: Rect,
    track: Rect,
    lively: bool,
}
#[derive(Clone, Copy, Debug)]
struct Drag {
    from: Point,
    last: Point,
    moved: bool,
}
impl std::fmt::Debug for HouseModel {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("HouseModel")
            .field("floors", &self.floors.len())
            .field("floor", &self.floor)
            .field("turned", &self.yaw.to_degrees())
            .finish_non_exhaustive()
    }
}
fn part(v: f32) -> f32 {
    if v.is_finite() { v.clamp(0., 1.) } else { 0. }
}
impl HouseModel {
    /// A house from its floors, the lowest one first. The lowest one shows.
    #[must_use]
    pub fn new(floors: impl IntoIterator<Item = HouseFloor>) -> Self {
        let mut floors: Vec<_> = floors.into_iter().collect();
        floors.truncate(FLOORS);
        for floor in &mut floors {
            floor.rooms.truncate(ROOMS);
            let sound = |p: HousePlace| {
                [p.0, p.1, p.2, p.3].iter().all(|v| v.is_finite()) && p.2 > 0. && p.3 > 0.
            };
            floor.rooms.retain(|r| sound(r.place));
            for room in &mut floor.rooms {
                room.things.retain(|t| sound(t.1));
            }
        }
        let glow = (floors.iter())
            .map(|f| f.rooms.iter().map(|r| r.level).collect())
            .collect();
        Self {
            id: WidgetId::next(),
            floors,
            floor: 0,
            chosen: None,
            yaw: 0.6,
            aim: None,
            spin: 0.,
            drag: None,
            night: None,
            rise: Animated::new(0., Pace::Slow, Easing::EaseOutCubic),
            glow,
            words: HouseWords::default(),
            events: Vec::new(),
            swipe: Swipe::default(),
            controls: Controls::default(),
            bounds: Rect::ZERO,
            stage: Rect::ZERO,
            bar: Rect::ZERO,
            track: Rect::ZERO,
            lively: true,
        }
    }
    /// The floor that shows.
    #[must_use]
    pub fn with_floor(mut self, floor: usize) -> Self {
        self.floor = floor.min(self.floors.len().saturating_sub(1));
        self.rise.snap_to(self.floor as f32);
        self
    }
    /// The side it is seen from, in degrees. At 0 the south is in front.
    #[must_use]
    pub fn with_turn(mut self, degrees: f32) -> Self {
        self.set_turn(degrees);
        self
    }
    /// How dark it is outside, from 0 at noon to 1 at night. Without it, a dark theme has night.
    #[must_use]
    pub fn with_night(mut self, night: f32) -> Self {
        self.night = Some(part(night));
        self
    }
    /// The room whose lamp the slider below sets.
    #[must_use]
    pub fn with_room(mut self, id: &str) -> Self {
        self.set_room(Some(id));
        self
    }
    /// The words in another language.
    #[must_use]
    pub fn with_words(mut self, words: HouseWords) -> Self {
        self.words = words;
        self
    }
    /// The floor that shows, counted from below.
    #[must_use]
    pub fn floor(&self) -> usize {
        self.floor
    }
    /// Shows another floor.
    pub fn set_floor(&mut self, floor: usize) {
        self.floor = floor.min(self.floors.len().saturating_sub(1));
        self.chosen = None;
    }
    /// The side it is seen from, in degrees from 0 to 360.
    #[must_use]
    pub fn turned(&self) -> f32 {
        self.yaw.to_degrees().rem_euclid(360.)
    }
    /// Turns it at once.
    pub fn set_turn(&mut self, degrees: f32) {
        if degrees.is_finite() {
            self.yaw = degrees.rem_euclid(360.).to_radians();
            (self.aim, self.spin) = (None, 0.);
        }
    }
    /// How dark it is outside, from 0 to 1.
    pub fn set_night(&mut self, night: f32) {
        self.night = Some(part(night));
    }
    /// The room whose lamp the slider sets, or none. A room on another floor shows that floor.
    pub fn set_room(&mut self, id: Option<&str>) {
        self.chosen = None;
        let Some(id) = id else { return };
        for (f, floor) in self.floors.iter().enumerate() {
            if let Some(i) = floor.rooms.iter().position(|r| r.id == id) {
                self.floor = f;
                self.chosen = Some(i);
                return;
            }
        }
    }
    /// The room that was pressed last.
    #[must_use]
    pub fn room(&self) -> Option<&HouseRoom> {
        self.floors.get(self.floor)?.rooms.get(self.chosen?)
    }
    /// The rooms of all floors, from below.
    pub fn rooms(&self) -> impl Iterator<Item = &HouseRoom> {
        self.floors.iter().flat_map(|f| &f.rooms)
    }
    /// The brightness of a lamp, such as when somebody used the switch at the wall.
    pub fn set_light(&mut self, id: &str, level: f32) {
        let mut rooms = self.floors.iter_mut().flat_map(|f| &mut f.rooms);
        if let Some(room) = rooms.find(|r| r.id == id) {
            room.level = part(level);
        }
    }
    /// The oldest thing a person did that was not read yet.
    pub fn take_event(&mut self) -> Option<HouseEvent> {
        (!self.events.is_empty()).then(|| self.events.remove(0))
    }
    fn light(&mut self, room: usize, level: f32) {
        let Some(own) = self
            .floors
            .get_mut(self.floor)
            .and_then(|f| f.rooms.get_mut(room))
        else {
            return;
        };
        let level = (part(level) * 100.).round() / 100.;
        if own.level != level {
            own.level = level;
            // Many steps of one slide are one change.
            let event = HouseEvent::Light(own.id.clone(), level);
            match self.events.last_mut() {
                Some(HouseEvent::Light(id, last)) if *id == own.id => *last = level,
                _ => self.events.push(event),
            }
        }
    }
    fn switch(&mut self, room: usize) {
        let Some(own) = self.floors.get(self.floor).and_then(|f| f.rooms.get(room)) else {
            return;
        };
        let level = if own.level > 0. { 0. } else { 0.8 };
        self.chosen = Some(room);
        self.light(room, level);
    }
    fn act(&mut self, act: Act, _: &UiContext<'_>) {
        match act {
            Act::Press(SWITCH) => {
                if let Some(room) = self.chosen {
                    self.switch(room);
                }
            }
            Act::Press(key) if key >= ROOMS => self.switch(key - ROOMS),
            Act::Press(key) if key >= FLOORS => {
                let floor = key - FLOORS;
                if floor != self.floor {
                    self.set_floor(floor);
                    self.events.push(HouseEvent::Floor(floor));
                }
            }
            Act::Drag(VIEW, pos) => {
                let drag = self.drag.get_or_insert(Drag {
                    from: pos,
                    last: pos,
                    moved: false,
                });
                let by = pos.x - drag.last.x;
                drag.last = pos;
                drag.moved |= (pos.x - drag.from.x).abs() > 4.;
                if drag.moved {
                    self.turn_by(by);
                }
            }
            Act::Drop(VIEW) => {
                if let Some(drag) = self.drag.take().filter(|d| !d.moved) {
                    self.spin = 0.;
                    if let Some(room) = self.room_at(drag.from) {
                        self.switch(room);
                    }
                }
            }
            Act::Undo(VIEW) => self.drag = None,
            Act::Step(VIEW, by) => {
                // Eighths of a turn, from wherever it stands.
                let eighth = TAU / 24.;
                let from = self.aim.unwrap_or(self.yaw);
                self.aim = Some(((from / eighth).round() + by as f32) * eighth);
                self.spin = 0.;
            }
            Act::End(VIEW, _) => self.aim = Some(0.),
            Act::Set(VIEW, degrees) => self.aim = Some((degrees as f32).to_radians()),
            Act::Drag(DIM, pos) => {
                if let Some(room) = self.chosen {
                    let k = ((pos.x - self.track.x) / self.track.width.max(1.)).clamp(0., 1.);
                    self.light(room, k);
                }
            }
            Act::Step(DIM, by) => self.dim(|now| now + by as f32 * 0.05),
            Act::End(DIM, top) => self.dim(|_| if top { 1. } else { 0. }),
            Act::Set(DIM, percent) => self.dim(|_| percent as f32 / 100.),
            _ => {}
        }
    }
    fn dim(&mut self, to: impl Fn(f32) -> f32) {
        if let Some((room, now)) = self.chosen.zip(self.room().map(|r| r.level)) {
            self.light(room, to(now));
        }
    }
    fn turn_by(&mut self, pixels: f32) {
        let by = pixels / self.stage.width.max(1.) * PI * 1.1;
        self.yaw = (self.yaw - by).rem_euclid(TAU);
        self.aim = None;
        self.spin = self.spin * 0.5 - by * 0.5;
    }
    fn room_at(&self, p: Point) -> Option<usize> {
        let floor = self.floors.get(self.floor)?;
        let (x, y) = self.view().ground(p);
        floor.rooms.iter().position(|r| {
            let (left, top, w, d) = r.place;
            (left..left + w).contains(&x) && (top..top + d).contains(&y)
        })
    }
    /// The walls of all floors together: west, north, east, south.
    fn extent(&self) -> [f32; 4] {
        let mut all = [f32::MAX, f32::MAX, f32::MIN, f32::MIN];
        for room in self.rooms() {
            let (x, y, w, d) = room.place;
            all = [
                all[0].min(x),
                all[1].min(y),
                all[2].max(x + w),
                all[3].max(y + d),
            ];
        }
        if all[0] > all[2] {
            [0., 0., 1., 1.]
        } else {
            all
        }
    }
    fn view(&self) -> View {
        let [x0, y0, x1, y1] = self.extent();
        let far = (x1 - x0).hypot(y1 - y0) + 0.8;
        let below = self.floors.len().saturating_sub(1) as f32 * STOREY;
        let (s, k) = TILT.sin_cos();
        let r = self.stage;
        // The same size from every side, and the lowest floor stays in the picture.
        let high = far * s + (STOREY + below) * k;
        let scale = (r.width / far).min(r.height / high);
        let (sin, cos) = self.yaw.sin_cos();
        let top = r.y + (r.height - high * scale) * 0.5 + STOREY * k * scale;
        View {
            pivot: ((x0 + x1) * 0.5, (y0 + y1) * 0.5),
            sin,
            cos,
            scale,
            o: Point::new(r.center().x, top + far * 0.5 * s * scale),
            up: k,
            deep: s,
            base: self.rise.value() * STOREY,
        }
    }
    fn dark(&self, t: &Theme) -> f32 {
        self.night.unwrap_or(match t.mode {
            ThemeMode::Dark => 0.86,
            ThemeMode::Light => 0.,
        })
    }
    fn is_still(&self) -> bool {
        let lit = self.floors.iter().zip(&self.glow);
        let lit = lit
            .flat_map(|(f, g)| f.rooms.iter().zip(g))
            .all(|(r, g)| r.level == *g);
        lit && self.aim.is_none()
            && (self.spin == 0. || self.drag.is_some() || self.swipe.mine())
            && self.rise.value() == self.floor as f32
    }
}

/// Turns places of the house into places of the picture.
#[derive(Clone, Copy)]
struct View {
    pivot: (f32, f32),
    sin: f32,
    cos: f32,
    scale: f32,
    o: Point,
    up: f32,
    deep: f32,
    base: f32,
}
impl View {
    fn at(&self, x: f32, y: f32, z: f32) -> Point {
        let (dx, dy) = (x - self.pivot.0, y - self.pivot.1);
        let u = dx * self.cos - dy * self.sin;
        let v = dx * self.sin + dy * self.cos;
        let z = z - self.base;
        Point::new(
            self.o.x + u * self.scale,
            self.o.y + (v * self.deep - z * self.up) * self.scale,
        )
    }
    /// The place on the floor below a point of the picture.
    fn ground(&self, p: Point) -> (f32, f32) {
        let u = (p.x - self.o.x) / self.scale;
        let v = (p.y - self.o.y) / self.scale / self.deep;
        (
            self.pivot.0 + u * self.cos + v * self.sin,
            self.pivot.1 - u * self.sin + v * self.cos,
        )
    }
    /// How much a side that looks this way in the house looks at us, from -1 to 1.
    fn faces(&self, x: f32, y: f32) -> f32 {
        x * self.sin + y * self.cos
    }
}
/// A box that stands in the house: from and to in meters.
#[derive(Clone, Copy, Debug)]
struct Block {
    from: [f32; 3],
    to: [f32; 3],
    tone: Color,
    /// The room whose lamp lights it.
    room: Option<usize>,
    kind: Kind,
}
#[derive(Clone, Copy, Debug, PartialEq)]
enum Kind {
    Plain,
    /// A wall with a window in its middle, as high as the wall stands, and whether it is outside.
    Window(bool),
    Leaves,
    Water,
    Books,
}
/// Things that stand on the same ground, from below.
type Stack = Vec<Block>;
fn footprint(stack: &Stack) -> [f32; 4] {
    stack
        .iter()
        .fold([f32::MAX, f32::MAX, f32::MIN, f32::MIN], |a, b| {
            [
                a[0].min(b.from[0]),
                a[1].min(b.from[1]),
                a[2].max(b.to[0]),
                a[3].max(b.to[1]),
            ]
        })
}
/// Orders things from the back to the front. Things that stand apart along one side of the house
/// have a clear order as long as they do not reach into each other.
fn sorted(stacks: Vec<Stack>, view: &View) -> Vec<Stack> {
    let n = stacks.len();
    let feet: Vec<_> = stacks.iter().map(footprint).collect();
    let (toward_x, toward_y) = (view.sin >= 0., view.cos >= 0.);
    const NEAR: f32 = 1e-3;
    // Whether `a` hides behind `b`.
    let behind = |a: &[f32; 4], b: &[f32; 4]| {
        let x = match () {
            () if a[2] <= b[0] + NEAR => Some(toward_x),
            () if b[2] <= a[0] + NEAR => Some(!toward_x),
            () => None,
        };
        let y = match () {
            () if a[3] <= b[1] + NEAR => Some(toward_y),
            () if b[3] <= a[1] + NEAR => Some(!toward_y),
            () => None,
        };
        match (x, y) {
            (Some(x), Some(y)) => (x && y).then_some(true),
            (Some(k), None) | (None, Some(k)) => k.then_some(true),
            (None, None) => None,
        }
        .unwrap_or(false)
    };
    let mut before: Vec<Vec<usize>> = vec![Vec::new(); n];
    for a in 0..n {
        for b in 0..n {
            if a != b && behind(&feet[a], &feet[b]) {
                before[b].push(a);
            }
        }
    }
    let mut order = Vec::with_capacity(n);
    let mut state = vec![0_u8; n];
    for first in 0..n {
        let mut todo = vec![(first, 0)];
        while let Some((i, next)) = todo.pop() {
            if next == 0 {
                if state[i] != 0 {
                    continue;
                }
                state[i] = 1;
            }
            if let Some(&j) = before[i].get(next) {
                todo.push((i, next + 1));
                if state[j] == 0 {
                    todo.push((j, 0));
                }
            } else {
                order.push(i);
            }
        }
    }
    let mut stacks: Vec<_> = stacks.into_iter().map(Some).collect();
    order.into_iter().filter_map(|i| stacks[i].take()).collect()
}
/// A wall along one line of the plan, with the rooms on its two sides.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Piece {
    /// Whether it runs from the west to the east.
    flat: bool,
    line: f32,
    from: f32,
    to: f32,
    /// The room in the north or west of it, and the one in the south or east.
    sides: [Option<usize>; 2],
}
/// The walls of a floor, cut where rooms begin and end and where doors are.
fn pieces(floor: &HouseFloor) -> Vec<Piece> {
    const NEAR: f32 = 0.02;
    let mut out: Vec<Piece> = Vec::new();
    for flat in [true, false] {
        // For a wall from west to east: its line is the y of the plan.
        let turned = |p: HousePlace| if flat { p } else { (p.1, p.0, p.3, p.2) };
        let mut lines: Vec<f32> = Vec::new();
        for room in &floor.rooms {
            let (_, y, _, d) = turned(room.place);
            for line in [y, y + d] {
                if !lines.iter().any(|l| (l - line).abs() < NEAR) {
                    lines.push(line);
                }
            }
        }
        for line in lines {
            let mut cuts: Vec<f32> = Vec::new();
            for room in &floor.rooms {
                let (x, y, w, d) = turned(room.place);
                if (y - line).abs() < NEAR || (y + d - line).abs() < NEAR {
                    cuts.extend([x, x + w]);
                }
            }
            cuts.sort_by(f32::total_cmp);
            cuts.dedup_by(|a, b| (*a - *b).abs() < NEAR);
            for pair in cuts.windows(2) {
                let mid = (pair[0] + pair[1]) * 0.5;
                let beside = |far: bool| {
                    floor.rooms.iter().position(|r| {
                        let (x, y, w, d) = turned(r.place);
                        let edge = if far { y } else { y + d };
                        (edge - line).abs() < NEAR && x < mid && mid < x + w
                    })
                };
                let sides = [beside(false), beside(true)];
                if sides == [None, None] {
                    continue;
                }
                out.push(Piece {
                    flat,
                    line,
                    from: pair[0],
                    to: pair[1],
                    sides,
                });
            }
        }
    }
    out
}
impl Widget for HouseModel {
    fn id(&self) -> WidgetId {
        self.id
    }
    fn measure(&self, c: Constraints, ctx: &UiContext<'_>) -> Size {
        let s = ctx.theme.spacing;
        let wide = c.max_width.min(s.s8 * 24.);
        let high = (wide * 0.72).clamp(s.s8 * 7., s.s8 * 14.);
        let bar = ctx.control_height() + s.s3;
        c.constrain(Size::new(wide, high + bar))
    }
    fn fills_width(&self) -> bool {
        true
    }
    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        let (t, p, s) = (ctx.theme, &ctx.theme.palette, ctx.theme.spacing);
        self.bounds = r;
        self.lively = !t.motion.reduced;
        if !self.lively {
            self.rise.snap_to(self.floor as f32);
            self.spin = 0.;
            if let Some(to) = self.aim.take() {
                self.yaw = to.rem_euclid(TAU);
            }
            for (floor, glow) in self.floors.iter().zip(&mut self.glow) {
                for (room, glow) in floor.rooms.iter().zip(glow) {
                    *glow = room.level;
                }
            }
        }
        let side = ctx.control_height();
        self.bar = Rect::new(r.x, r.bottom() - side, r.width, side);
        self.stage = Rect::new(r.x, r.y, r.width, (r.height - side - s.s3).max(1.));
        self.controls.start();
        // The floors, the highest one on top.
        let many = self.floors.len();
        if many > 1 {
            for i in 0..many {
                let y = self.stage.y + (many - 1 - i) as f32 * (side + s.s1);
                let at = Rect::new(r.x, y, side, side);
                let name = self.words.floor.replace("{}", &self.floors[i].name);
                self.controls
                    .add(FLOORS + i, at, name, Deed::Pick(i == self.floor), true);
            }
        }
        let view = self.view();
        if let Some(floor) = self.floors.get(self.floor) {
            let mut taken: Vec<Rect> = (0..many).map(|i| self.controls.rect(FLOORS + i)).collect();
            for (i, room) in floor.rooms.iter().enumerate() {
                let (x, y) = room.middle();
                let o = view.at(x, y, view.base);
                let size = t.type_scale.label;
                let words = font::measure_text(&room.name, size, FontWeight::Medium).width;
                let high = side.min(t.control_heights.md);
                let full = Size::new((words + s.s5 * 2.).ceil().max(side), side.max(high));
                let put = |size: Size| {
                    let r = Rect::new(
                        o.x - size.width * 0.5,
                        o.y - size.height * 0.5,
                        size.width,
                        size.height,
                    );
                    let free = !taken.iter().any(|t| t.intersection(&r).is_some());
                    let inside = r.x >= self.stage.x
                        && r.right() <= self.stage.right()
                        && r.y >= self.stage.y
                        && r.bottom() <= self.stage.bottom();
                    (free && inside).then_some(r)
                };
                // A name without room becomes a dot, and a dot without room is the floor itself.
                let at = put(full).or_else(|| put(Size::new(side, side)));
                if let Some(at) = at {
                    taken.push(at);
                    let on = Deed::Toggle(room.level > 0.);
                    self.controls
                        .add(ROOMS + i, at, room.name.clone(), on, true);
                }
            }
        }
        let degrees = f64::from(self.turned()).round();
        let words = self.words.turned.replace("{}", &degrees.to_string());
        let turn = Deed::Turn([degrees, 0., 360., 15.], words);
        self.controls
            .add(VIEW, self.stage, self.words.house.clone(), turn, true);
        self.track = Rect::ZERO;
        if let Some(room) = self.room() {
            let (name, level) = (room.name.clone(), room.level);
            let switch = Rect::new(self.bar.x, self.bar.y, side, side);
            let size = t.type_scale.copy;
            let words = font::measure_text(&name, size, FontWeight::Medium)
                .width
                .ceil();
            let left = switch.right() + s.s2 + words.min(self.bar.width * 0.34) + s.s4;
            let value = s.s8 + s.s4;
            let x = left + s.s2;
            let width = (self.bar.right() - value - s.s2 - x).max(1.);
            self.track = Rect::new(x, self.bar.center().y, width, 0.);
            let percent = f64::from(level * 100.).round();
            let words = if level > 0. {
                format!("{percent}%")
            } else {
                self.words.off.clone()
            };
            let on = Deed::Toggle(level > 0.);
            self.controls.add(SWITCH, switch, name.clone(), on, true);
            let hold = Rect::new(left, self.bar.y, width + s.s2 * 2., side);
            let dim = Deed::Turn([percent, 0., 100., 5.], words);
            let label = self.words.light.replace("{}", &name);
            self.controls.add(DIM, hold, label, dim, true);
        }
        // The rooms and the floors lie on the house.
        let stage = self.stage;
        let (mut on, mut rest): (Vec<_>, Vec<_>) =
            (self.controls.nodes().into_iter()).partition(|n| stage.contains(n.bounds.center()));
        if let Some(i) = on.iter().position(|n| n.bounds == stage) {
            let mut view = on.remove(i);
            view.children = on;
            rest.insert(0, view.with_contrast(p.text, p.bg, false));
        }
        LayoutNode::new(self.id, "HouseModel", WidgetRole::Container, r)
            .with_semantics(Semantics::new(AccessRole::Group).named(&self.words.house))
            .with_children(rest)
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let (t, p, s) = (ctx.theme, &ctx.theme.palette, ctx.theme.spacing);
        c.push_clip(self.stage);
        self.paint_house(c, t);
        c.pop_clip();
        if self.controls.look(self.id, VIEW, ctx).focus {
            let look = self.controls.look(self.id, VIEW, ctx);
            let edge = Insets::all(t.focus_width + t.focus_offset);
            ring(
                c,
                self.stage.inset(edge),
                CornerRadii::all(t.radii.lg),
                look,
                t,
            );
        }
        self.paint_labels(c, ctx);
        for i in 0..self.floors.len() {
            let key = FLOORS + i;
            if !self.controls.has(key) {
                continue;
            }
            let r = self.controls.rect(key);
            let look = self.controls.look(self.id, key, ctx);
            let on = i == self.floor;
            let round = CornerRadii::all(t.radii.control());
            let fill = if on {
                p.accent_soft
            } else {
                plate(look, p.surface, t)
            };
            c.fill_rounded_rect(r, round, fill);
            let rim = if on {
                p.accent
            } else {
                p.control_border(look.hover)
            };
            c.stroke_rounded_rect(r, round, t.border_width(), rim);
            ring(c, r, round, look, t);
            let short = match self.floors[i].short.as_str() {
                "" => (i + 1).to_string(),
                short => short.to_owned(),
            };
            let ink = if on { p.accent_ink } else { p.text };
            let size = t.type_scale.copy;
            line_label(c, r, &short, size, FontWeight::SemiBold, ink, true);
        }
        let Some(room) = self
            .room()
            .filter(|_| !self.track.is_empty() || self.track.width > 0.)
        else {
            return;
        };
        let look = self.controls.look(self.id, SWITCH, ctx);
        let r = self.controls.rect(SWITCH);
        self.paint_bulb(c, r, room, look, t);
        let size = t.type_scale.copy;
        let x = r.right() + s.s2;
        let hold = self.controls.rect(DIM);
        let name = Rect::new(x, r.y, (hold.x - x - s.s2).max(0.), r.height);
        line_label(c, name, &room.name, size, FontWeight::Medium, p.text, false);
        let look = self.controls.look(self.id, DIM, ctx);
        let (a, y) = (self.track, self.track.y);
        let thick = s.s1;
        let rail = Rect::new(a.x, y - thick * 0.5, a.width, thick);
        let round = CornerRadii::all(thick * 0.5);
        c.fill_rounded_rect(rail, round, p.border_strong);
        let far = a.width * room.level;
        let done = Rect { width: far, ..rail };
        c.fill_rounded_rect(done, round, p.accent);
        let o = Point::new(a.x + far, y);
        let half = if look.press { s.s2 + 1. } else { s.s2 };
        c.fill_circle(o, half + t.border_width(), p.border_strong);
        c.fill_circle(o, half, p.surface_overlay);
        if look.focus {
            let at = Rect::new(o.x - half, o.y - half, half * 2., half * 2.);
            ring(c, at, CornerRadii::all(half), look, t);
        }
        let words = if room.level > 0. {
            format!("{}%", (room.level * 100.).round())
        } else {
            self.words.off.clone()
        };
        let at = Rect::new(
            hold.right(),
            r.y,
            (self.bar.right() - hold.right()).max(0.),
            r.height,
        );
        super::text(c, t, at, &words, (size, FontWeight::Medium), p.muted, 1.);
    }
    fn wants_tick(&self) -> bool {
        self.lively && !self.is_still()
    }
    fn handle_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        match *e {
            Event::Tick { dt_ms } => return self.tick(dt_ms, ctx),
            Event::ScrollPhase { pos, .. }
                if self.stage.contains_half_open(pos) || self.swipe.mine() || self.swipe.tail() =>
            {
                let mine = self.swipe.mine();
                self.swipe.phase(e, false);
                if mine && !self.swipe.mine() {
                    return EventResponse {
                        request_tick: self.wants_tick(),
                        ..EventResponse::HANDLED_REPAINT
                    };
                }
            }
            // Sideways over the house turns it. Up and down belongs to the page.
            Event::Scroll {
                pos,
                delta_x,
                delta_y,
                ..
            } if self.stage.contains_half_open(pos) || self.swipe.mine() => {
                if self.swipe.tail() {
                    return EventResponse {
                        handled: true,
                        ..EventResponse::IGNORED
                    };
                }
                if self.swipe.open() {
                    if delta_x.abs() > delta_y.abs() {
                        self.swipe.take();
                    } else {
                        self.swipe.leave_inside();
                    }
                }
                if self.swipe.mine() {
                    self.swipe.moved(delta_x);
                    self.turn_by(-delta_x);
                    return EventResponse::HANDLED_REPAINT;
                }
                return EventResponse::IGNORED;
            }
            _ => {}
        }
        let (mut response, act) = self.controls.event(self.id, e, ctx);
        if let Some(act) = act {
            self.act(act, ctx);
        }
        response.request_tick |= self.wants_tick();
        response
    }
    part_access!();
}
impl HouseModel {
    fn tick(&mut self, dt: f32, ctx: &UiContext<'_>) -> EventResponse {
        let motion = &ctx.theme.motion;
        let was = !self.is_still();
        let left = super::line::lag(dt, motion);
        if let Some(aim) = self.aim {
            let by = super::line::turn_between(self.yaw, aim);
            if by.abs() < 0.004 {
                self.yaw = aim.rem_euclid(TAU);
                self.aim = None;
            } else {
                self.yaw = (self.yaw + by * (1. - left)).rem_euclid(TAU);
            }
        } else if self.spin != 0. && self.drag.is_none() && !self.swipe.mine() {
            // What the finger gave it runs out softly.
            self.yaw = (self.yaw + self.spin * dt / 16.).rem_euclid(TAU);
            self.spin *= (-dt / 220.).exp();
            if self.spin.abs() < 0.0008 {
                self.spin = 0.;
            }
        }
        self.rise.set_target(self.floor as f32, motion);
        self.rise.advance(dt, motion);
        for (floor, glow) in self.floors.iter().zip(&mut self.glow) {
            for (room, glow) in floor.rooms.iter().zip(glow) {
                *glow = room.level + (*glow - room.level) * left;
                if (*glow - room.level).abs() < 0.01 {
                    *glow = room.level;
                }
            }
        }
        EventResponse {
            needs_repaint: was,
            request_tick: self.wants_tick(),
            ..EventResponse::IGNORED
        }
    }
    fn paint_house(&self, c: &mut Canvas<'_>, t: &Theme) {
        let view = self.view();
        let light = Light::new(self.dark(t), t);
        self.paint_ground(c, &view, &light);
        let top = self.rise.value();
        for i in 0..self.floors.len() {
            let above = top - i as f32;
            if above >= 1. {
                self.paint_closed(c, i, &view, &light);
            } else if above > -1. {
                // The next floor comes from above while the one below closes.
                let seen = (1. - above.abs()).clamp(0., 1.);
                if above > 0.02 {
                    self.paint_closed(c, i, &view, &light);
                }
                if seen > 0.98 {
                    self.paint_open(c, i, &view, &light);
                } else if above < 0. || above <= 0.02 {
                    let r = self.stage;
                    c.draw_with_opacity(r, seen, |c| self.paint_open(c, i, &view, &light));
                }
            }
        }
    }
    /// The grass around it.
    fn paint_ground(&self, c: &mut Canvas<'_>, view: &View, light: &Light) {
        let [x0, y0, x1, y1] = self.extent();
        let (w, d) = ((x1 - x0) * 0.5 + 0.7, (y1 - y0) * 0.5 + 0.7);
        let o = view.pivot;
        for (grow, k) in [(0.35, 0.5), (0., 1.)] {
            let (w, d) = (w + grow, d + grow);
            let edge: Vec<Point> = (0..64)
                .map(|i| {
                    let (s, k) = (i as f32 / 64. * TAU).sin_cos();
                    // Between a circle and a square.
                    let soft = |v: f32| v.signum() * v.abs().powf(0.45);
                    view.at(o.0 + soft(k) * w, o.1 + soft(s) * d, -0.05)
                })
                .collect();
            let tone = light.plain(light.grass, 0.96);
            c.fill_polygon(&edge, tone.with_alpha(k));
        }
        // The shadow of the walls falls to the north east.
        let long = 0.55 * light.day;
        if long > 0.05 {
            let shade: Vec<_> = [
                (x0, y0),
                (x0 + long, y0 - long * 0.5),
                (x1 + long, y0 - long * 0.5),
                (x1 + long, y1 - long * 0.5),
                (x1, y1),
            ]
            .map(|(x, y)| view.at(x, y, -0.04))
            .to_vec();
            c.fill_polygon(&shade, light.night.with_alpha(0.16));
        }
    }
    /// A floor below the open one: its walls from outside, with light in the windows.
    fn paint_closed(&self, c: &mut Canvas<'_>, floor: usize, view: &View, light: &Light) {
        let base = floor as f32 * STOREY;
        let own = &self.floors[floor];
        for piece in pieces(own) {
            let (north, room) = match piece.sides {
                [None, Some(room)] => (true, room),
                [Some(room), None] => (false, room),
                _ => continue,
            };
            let way = if north { -1. } else { 1. };
            let look = if piece.flat {
                view.faces(0., way)
            } else {
                view.faces(way, 0.)
            };
            if look <= 0. {
                continue;
            }
            let at = |along: f32, z: f32| {
                let line = piece.line + way * WALL * 0.5;
                if piece.flat {
                    view.at(along, line, base + z)
                } else {
                    view.at(line, along, base + z)
                }
            };
            let (a, b) = (piece.from - WALL * 0.5, piece.to + WALL * 0.5);
            let tone = light.plain(light.outside, 0.72 + 0.24 * look);
            let face = [at(a, 0.), at(b, 0.), at(b, STOREY), at(a, STOREY)];
            c.fill_polygon(&face, tone);
            let foot = [at(a, 0.), at(b, 0.), at(b, 0.3), at(a, 0.3)];
            c.fill_polygon(&foot, light.plain(light.stone, 0.7 + 0.2 * look));
            let level = self.glow[floor][room];
            let long = piece.to - piece.from;
            let count = (long / 2.2).floor().max(if long > 1.4 { 1. } else { 0. }) as usize;
            for n in 0..count {
                let mid = piece.from + long * (n as f32 + 0.5) / count as f32;
                let half = 0.5;
                let pane = |grow: f32| {
                    [
                        at(mid - half - grow, 0.85 - grow),
                        at(mid + half + grow, 0.85 - grow),
                        at(mid + half + grow, 1.95 + grow),
                        at(mid - half - grow, 1.95 + grow),
                    ]
                };
                c.fill_polygon(&pane(0.09), light.plain(light.frame, 0.95));
                let warm = light.lamp(own.rooms[room].warmth);
                c.fill_polygon(&pane(0.), light.glass.mix(warm, level.powf(0.5) * 0.95));
            }
        }
    }
    fn paint_open(&self, c: &mut Canvas<'_>, floor: usize, view: &View, light: &Light) {
        let own = &self.floors[floor];
        let base = floor as f32 * STOREY;
        let glow = &self.glow[floor];
        // The slab that everything stands on.
        for room in own.rooms.iter().filter(|_| floor == 0) {
            let (x, y, w, d) = room.place;
            let half = WALL * 0.5;
            let slab = Block {
                from: [x - half, y - half, base - 0.14],
                to: [x + w + half, y + d + half, base],
                tone: light.stone,
                room: None,
                kind: Kind::Plain,
            };
            self.paint_block(c, &slab, floor, view, light);
        }
        for (i, room) in own.rooms.iter().enumerate() {
            self.paint_floor(c, room, i, glow[i], (base, view), light);
        }
        let mut stacks = self.walls(floor, view, light);
        for (i, room) in own.rooms.iter().enumerate() {
            for (thing, place) in &room.things {
                if *thing != Furniture::Rug {
                    stacks.push(furnish(*thing, *place, room, i, base, light));
                }
            }
        }
        for stack in sorted(stacks, view) {
            for block in &stack {
                self.paint_block(c, block, floor, view, light);
            }
        }
    }
    /// The floor of a room, with boards, the rug and the light of its lamp in circles.
    fn paint_floor(
        &self,
        c: &mut Canvas<'_>,
        room: &HouseRoom,
        i: usize,
        glow: f32,
        (base, view): (f32, &View),
        light: &Light,
    ) {
        let (x, y, w, d) = room.place;
        let quad = |x: f32, y: f32, w: f32, d: f32| {
            [(x, y), (x + w, y), (x + w, y + d), (x, y + d)].map(|(x, y)| view.at(x, y, base))
        };
        let tiled = room
            .things
            .iter()
            .any(|(f, _)| matches!(f, Furniture::Bath | Furniture::Kitchen));
        let tone = if tiled { light.tile } else { light.wood };
        let tone = tone.mix(light.night, if i % 2 == 0 { 0. } else { 0.03 });
        c.fill_polygon(&quad(x, y, w, d), light.plain(tone, 0.92));
        let joint = light.night.with_alpha(0.07);
        let step = if tiled { 0.5 } else { 0.34 };
        let mut far = step;
        while far < d {
            let (a, b) = (view.at(x, y + far, base), view.at(x + w, y + far, base));
            c.draw_line(a, b, 1., joint);
            far += step;
        }
        far = step;
        while tiled && far < w {
            let (a, b) = (view.at(x + far, y, base), view.at(x + far, y + d, base));
            c.draw_line(a, b, 1., joint);
            far += step;
        }
        let rugs = room.things.iter().filter(|t| t.0 == Furniture::Rug);
        for (_, (x, y, w, d)) in rugs {
            let (x, y, w, d) = (*x, *y, *w, *d);
            c.fill_polygon(&quad(x, y, w, d), light.plain(light.rug, 0.95));
            let (g, e) = (0.12, 0.05);
            c.fill_polygon(
                &quad(x + g, y + g, w - g * 2., d - g * 2.),
                light.plain(light.linen, 0.9),
            );
            let g = g + e;
            c.fill_polygon(
                &quad(x + g, y + g, w - g * 2., d - g * 2.),
                light.plain(light.rug, 0.95),
            );
        }
        if glow <= 0.01 {
            return;
        }
        let warm = light.lamp(room.warmth);
        let o = room.middle();
        let reach = w.hypot(d) * 0.62;
        const RINGS: usize = 26;
        // By day a lamp hardly shows.
        let strong = glow.powf(0.7) * (0.25 + 0.75 * (1. - light.day));
        // The boards themselves in this light, so that wood stays wood.
        let warm = tone.mix(warm, 0.45);
        for ring in 0..RINGS {
            let r = reach * (1. - ring as f32 / RINGS as f32);
            let circle: Vec<_> = (0..40)
                .map(|n| {
                    let (s, k) = (n as f32 / 40. * TAU).sin_cos();
                    (o.0 + k * r, o.1 + s * r)
                })
                .collect();
            let cut = clipped(circle, room.place);
            let pool: Vec<_> = cut.iter().map(|(x, y)| view.at(*x, *y, base)).collect();
            if pool.len() > 2 {
                c.fill_polygon(&pool, warm.with_alpha(strong * 0.068));
            }
        }
    }
    /// The walls of a floor. Those between us and the rooms sink into the ground.
    fn walls(&self, floor: usize, view: &View, light: &Light) -> Vec<Stack> {
        let own = &self.floors[floor];
        let base = floor as f32 * STOREY;
        let mut posts: Vec<(f32, f32, f32, Option<usize>)> = Vec::new();
        let mut out = Vec::new();
        for piece in pieces(own) {
            let outer = piece.sides.iter().filter(|s| s.is_none()).count() == 1;
            let high = if outer {
                // It stands when it looks away from us.
                let way = if piece.sides[0].is_none() { -1. } else { 1. };
                let look = if piece.flat {
                    view.faces(0., way)
                } else {
                    view.faces(way, 0.)
                };
                let k = ((0.12 - look) / 0.3).clamp(0., 1.);
                LOW + (STOREY - 0.15 - LOW) * k * k * (3. - 2. * k)
            } else {
                INNER
            };
            let room = piece.sides[0].or(piece.sides[1]);
            let half = WALL * 0.5;
            let place = |a: f32, b: f32| {
                if piece.flat {
                    ([a, piece.line - half], [b, piece.line + half])
                } else {
                    ([piece.line - half, a], [piece.line + half, b])
                }
            };
            for end in [piece.from, piece.to] {
                let (x, y) = if piece.flat {
                    (end, piece.line)
                } else {
                    (piece.line, end)
                };
                match posts
                    .iter_mut()
                    .find(|p| (p.0 - x).abs() < 0.02 && (p.1 - y).abs() < 0.02)
                {
                    Some(post) => post.2 = post.2.max(high),
                    None => posts.push((x, y, high, room)),
                }
            }
            // A door leaves a gap.
            let mut parts = vec![(piece.from + half, piece.to - half)];
            for door in &own.doors {
                let (along, line) = if piece.flat {
                    (door.0, door.1)
                } else {
                    (door.1, door.0)
                };
                if (line - piece.line).abs() > 0.3 {
                    continue;
                }
                parts = (parts.into_iter())
                    .flat_map(|(a, b)| {
                        let (l, r) = (along - 0.45, along + 0.45);
                        if r <= a || l >= b {
                            vec![(a, b)]
                        } else {
                            vec![(a, l), (r, b)]
                        }
                    })
                    .filter(|(a, b)| b - a > 0.02)
                    .collect();
            }
            for (a, b) in parts {
                let ([x0, y0], [x1, y1]) = place(a, b);
                let kind = if outer && b - a > 1.3 {
                    Kind::Window(piece.flat)
                } else {
                    Kind::Plain
                };
                out.push(vec![Block {
                    from: [x0, y0, base],
                    to: [x1, y1, base + high],
                    tone: light.wall,
                    room: if outer { room } else { None },
                    kind,
                }]);
            }
        }
        for (x, y, high, _) in posts {
            let half = WALL * 0.5;
            out.push(vec![Block {
                from: [x - half, y - half, base],
                to: [x + half, y + half, base + high],
                tone: light.wall,
                room: None,
                kind: Kind::Plain,
            }]);
        }
        out
    }
    /// How much of its lamp reaches a place at a height.
    fn lit(&self, floor: usize, room: Option<usize>, x: f32, y: f32) -> (f32, f32) {
        let own = &self.floors[floor];
        let found = room.or_else(|| {
            own.rooms.iter().position(|r| {
                let (left, top, w, d) = r.place;
                (left - 0.1..=left + w + 0.1).contains(&x)
                    && (top - 0.1..=top + d + 0.1).contains(&y)
            })
        });
        let Some(i) = found else { return (0., 0.) };
        let room = &own.rooms[i];
        let (ox, oy) = room.middle();
        let far = (x - ox).hypot(y - oy) / (room.place.2.hypot(room.place.3) * 0.75);
        let level = self.glow[floor][i].powf(0.7) * (1. - far * 0.55).max(0.2);
        (level, room.warmth)
    }
    fn paint_block(&self, c: &mut Canvas<'_>, b: &Block, floor: usize, view: &View, light: &Light) {
        let ([x0, y0, z0], [x1, y1, z1]) = (b.from, b.to);
        let (mx, my) = ((x0 + x1) * 0.5, (y0 + y1) * 0.5);
        if b.kind == Kind::Leaves {
            let (level, warmth) = self.lit(floor, b.room, mx, my);
            for (dx, dy, dz, r) in [
                (-0.1, 0.05, 0.05, 0.2),
                (0.12, -0.06, 0.12, 0.19),
                (0., 0.02, 0.32, 0.2),
                (0.05, 0.1, 0.18, 0.17),
            ] {
                let o = view.at(mx + dx, my + dy, z0 + dz);
                let tone = b.tone.mix(light.paper, dz * 0.4);
                let tone = light.shade(tone, 0.85, level, warmth);
                c.fill_circle(o, r * view.scale, tone);
            }
            return;
        }
        // The two sides that look at us, then the top.
        type Side = ([f32; 2], [f32; 2], (f32, f32));
        let sides: [Side; 4] = [
            ([x0, y0], [x1, y0], (0., -1.)),
            ([x0, y1], [x1, y1], (0., 1.)),
            ([x0, y0], [x0, y1], (-1., 0.)),
            ([x1, y0], [x1, y1], (1., 0.)),
        ];
        for (a, d, (nx, ny)) in sides {
            let look = view.faces(nx, ny);
            if look <= 0.001 {
                continue;
            }
            let face = [
                view.at(a[0], a[1], z0),
                view.at(d[0], d[1], z0),
                view.at(d[0], d[1], z1),
                view.at(a[0], a[1], z1),
            ];
            // The side toward the west gets the most light, so that a corner always shows.
            let turn = nx * view.cos - ny * view.sin;
            let plain = 0.8 - turn * 0.12;
            let (cx, cy) = (
                (a[0] + d[0]) * 0.5 + nx * 0.2,
                (a[1] + d[1]) * 0.5 + ny * 0.2,
            );
            let (level, warmth) = self.lit(floor, None, cx, cy);
            c.fill_polygon(&face, light.shade(b.tone, plain, level, warmth));
            match b.kind {
                Kind::Window(flat) if flat == (ny != 0.) && z1 - z0 > 1.6 => {
                    let k = ((z1 - z0 - 1.6) / 0.7).clamp(0., 1.);
                    let long = (d[0] - a[0]).hypot(d[1] - a[1]);
                    let half = (0.62 / long).min(0.36);
                    let at = |u: f32, z: f32| {
                        let (x, y) = (a[0] + (d[0] - a[0]) * u, a[1] + (d[1] - a[1]) * u);
                        view.at(x, y, z0 + z)
                    };
                    let pane = |g: f32| {
                        let u = g / long;
                        [
                            at(0.5 - half - u, 0.85 - g),
                            at(0.5 + half + u, 0.85 - g),
                            at(0.5 + half + u, 1.85 + g),
                            at(0.5 - half - u, 1.85 + g),
                        ]
                    };
                    let frame = light.shade(light.frame, 0.95, level, warmth);
                    c.fill_polygon(&pane(0.07), frame.with_alpha(k));
                    c.fill_polygon(&pane(0.), light.glass.with_alpha(k));
                    let (a, b) = (at(0.5, 0.85), at(0.5, 1.85));
                    c.draw_line(a, b, 0.05 * view.scale, frame.with_alpha(k));
                }
                Kind::Books if z1 - z0 > 0.6 => {
                    let at = |u: f32, z: f32| {
                        let (x, y) = (a[0] + (d[0] - a[0]) * u, a[1] + (d[1] - a[1]) * u);
                        view.at(x, y, z0 + z)
                    };
                    let long = (d[0] - a[0]).hypot(d[1] - a[1]);
                    if long < 0.6 {
                        continue;
                    }
                    for row in 0..2 {
                        let z = 0.08 + row as f32 * 0.56;
                        let count = (long / 0.13) as usize;
                        for n in 0..count {
                            let u = (n as f32 + 0.6) / (count as f32 + 0.6);
                            let tall = 0.3 + ((n * 7 + row * 5) % 4) as f32 * 0.04;
                            let w = 0.045 / long;
                            let book = [
                                at(u - w, z),
                                at(u + w, z),
                                at(u + w, z + tall),
                                at(u - w, z + tall),
                            ];
                            let tone = light.books[(n * 3 + row) % light.books.len()];
                            c.fill_polygon(&book, light.shade(tone, plain, level, warmth));
                        }
                    }
                }
                _ => {}
            }
        }
        let top = |g: f32| {
            [
                view.at(x0 + g, y0 + g, z1),
                view.at(x1 - g, y0 + g, z1),
                view.at(x1 - g, y1 - g, z1),
                view.at(x0 + g, y1 - g, z1),
            ]
        };
        let (level, warmth) = self.lit(floor, b.room, mx, my);
        // A wall is cut, and its cut is bright so that the plan is easy to read.
        let tone = if b.tone == light.wall {
            light.shade(light.paper, 1.04, level * 0.35, warmth)
        } else {
            light.shade(b.tone, 1., level, warmth)
        };
        c.fill_polygon(&top(0.), tone);
        if b.kind == Kind::Water {
            c.fill_polygon(&top(0.09), light.shade(light.water, 0.95, level, warmth));
        }
    }
    fn paint_labels(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let (t, p, s) = (ctx.theme, &ctx.theme.palette, ctx.theme.spacing);
        let Some(floor) = self.floors.get(self.floor) else {
            return;
        };
        // They wait until the floor has arrived.
        let away = (self.rise.value() - self.floor as f32).abs();
        if away > 0.15 {
            return;
        }
        for (i, room) in floor.rooms.iter().enumerate() {
            let key = ROOMS + i;
            if !self.controls.has(key) {
                continue;
            }
            let r = self.controls.rect(key);
            let look = self.controls.look(self.id, key, ctx);
            let high = t.control_heights.xs;
            let y = r.center().y - high * 0.5;
            let named = r.width > r.height + 1.;
            let r = if named {
                Rect::new(r.x, y, r.width, high)
            } else {
                middle(r, high)
            };
            let round = CornerRadii::all(high * 0.5);
            c.draw_elevation_shadow(r, round, 1, t.mode);
            c.fill_rounded_rect(r, round, plate(look, p.surface_overlay, t));
            let on = self.chosen == Some(i);
            let (w, rim) = if on {
                (t.focus_width * 0.75, p.accent)
            } else {
                (t.border_width(), p.border)
            };
            c.stroke_rounded_rect(r, round, w, rim);
            ring(c, r, round, look, t);
            let dot = if named {
                Point::new(r.x + s.s3, r.center().y)
            } else {
                r.center()
            };
            // The dot is a lamp: full when it is on, a ring when it is off.
            if room.level > 0. {
                let glow = of_hue(t, 82., 0.78, 0.15);
                c.fill_circle(dot, s.s1, glow);
                c.stroke_rounded_rect(
                    Rect::new(dot.x - s.s1, dot.y - s.s1, s.s2, s.s2),
                    CornerRadii::all(s.s1),
                    1.,
                    p.text.with_alpha(0.35),
                );
            } else {
                let at = Rect::new(dot.x - s.s1, dot.y - s.s1, s.s2, s.s2);
                c.stroke_rounded_rect(at, CornerRadii::all(s.s1), t.focus_width * 0.75, p.muted);
            }
            if named {
                let x = r.x + s.s5;
                let at = Rect::new(x, r.y, (r.right() - x - s.s2).max(0.), high);
                let size = t.type_scale.label;
                line_label(c, at, &room.name, size, FontWeight::Medium, p.text, false);
            }
        }
    }
    fn paint_bulb(&self, c: &mut Canvas<'_>, r: Rect, room: &HouseRoom, look: Look, t: &Theme) {
        let p = &t.palette;
        let round = CornerRadii::all(t.radii.control());
        let on = room.level > 0.;
        let fill = if on {
            p.accent_soft
        } else {
            plate(look, p.surface_control, t)
        };
        c.fill_rounded_rect(r, round, fill);
        let rim = if on {
            p.accent
        } else {
            p.control_border(look.hover)
        };
        c.stroke_rounded_rect(r, round, t.border_width(), rim);
        ring(c, r, round, look, t);
        let ink = if on { p.accent_ink } else { p.muted };
        let at = middle(r, t.spacing.s4 + t.spacing.s0_5);
        draw_icon(c, at, IconName::Sun, t.focus_width * 0.75, ink);
    }
}
/// The tones of the house by day and by night.
struct Light {
    day: f32,
    night: Color,
    paper: Color,
    grass: Color,
    stone: Color,
    outside: Color,
    wall: Color,
    wood: Color,
    tile: Color,
    frame: Color,
    linen: Color,
    cloth: Color,
    rug: Color,
    oak: Color,
    leaf: Color,
    pot: Color,
    water: Color,
    glass: Color,
    metal: Color,
    books: [Color; 4],
}
impl Light {
    fn new(night: f32, t: &Theme) -> Self {
        let n = &t.palette.neutral_scale;
        let (light, dark) = match t.mode {
            ThemeMode::Light => (n.step(1), n.step(12)),
            ThemeMode::Dark => (n.step(12), n.step(1)),
        };
        // The same house in both modes: only the hour is different.
        let tone = |l: f32, chroma: f32, hue: f32| {
            Color::from_oklch(crate::color::Oklch::new(l, chroma, hue))
        };
        Self {
            day: 1. - night,
            night: dark.mix(tone(0.25, 0.06, 268.), 0.7),
            paper: light,
            grass: tone(0.78, 0.09, 138.),
            stone: tone(0.74, 0.015, 80.),
            outside: tone(0.9, 0.035, 72.),
            wall: tone(0.93, 0.02, 82.),
            wood: tone(0.8, 0.07, 68.),
            tile: tone(0.88, 0.02, 220.),
            frame: tone(0.97, 0.006, 90.),
            linen: tone(0.95, 0.012, 80.),
            cloth: tone(0.62, 0.09, 238.),
            rug: tone(0.66, 0.11, 32.),
            oak: tone(0.62, 0.085, 56.),
            leaf: tone(0.58, 0.12, 146.),
            pot: tone(0.66, 0.11, 42.),
            water: tone(0.78, 0.08, 222.),
            glass: tone(0.86, 0.06, 232.).mix(tone(0.28, 0.06, 266.), night),
            metal: tone(0.4, 0.01, 250.),
            books: [
                tone(0.58, 0.13, 28.),
                tone(0.75, 0.12, 84.),
                tone(0.52, 0.08, 236.),
                tone(0.6, 0.09, 160.),
            ],
        }
    }
    fn lamp(&self, warmth: f32) -> Color {
        let tone = |l: f32, chroma: f32, hue: f32| {
            Color::from_oklch(crate::color::Oklch::new(l, chroma, hue))
        };
        tone(0.96, 0.03, 220.).mix(tone(0.9, 0.12, 80.), warmth)
    }
    /// A side that gets `k` of the light of the sky.
    fn plain(&self, tone: Color, k: f32) -> Color {
        self.shade(tone, k, 0., 0.)
    }
    /// The same with a lamp in the room.
    fn shade(&self, tone: Color, k: f32, level: f32, warmth: f32) -> Color {
        let sky = 0.3 + 0.7 * self.day;
        let dark = tone.mix(self.night, (1. - sky * k).clamp(0., 1.));
        let warm = tone.mix(self.lamp(warmth), 0.36);
        let warm = warm.mix(self.night, ((1. - k) * 0.7).clamp(0., 1.));
        dark.mix(warm, level * (0.25 + 0.72 * (1. - self.day)))
    }
}
/// A convex shape cut at the walls of a room.
fn clipped(shape: Vec<(f32, f32)>, (x, y, w, d): HousePlace) -> Vec<(f32, f32)> {
    let sides: [(f32, f32, f32); 4] = [
        (1., 0., -x),
        (-1., 0., x + w),
        (0., 1., -y),
        (0., -1., y + d),
    ];
    sides.iter().fold(shape, |shape, (a, b, far)| {
        let inside = |p: (f32, f32)| p.0 * a + p.1 * b + far;
        let mut out = Vec::with_capacity(shape.len() + 1);
        for i in 0..shape.len() {
            let (p, q) = (shape[i], shape[(i + 1) % shape.len()]);
            let (u, v) = (inside(p), inside(q));
            if u >= 0. {
                out.push(p);
            }
            if (u >= 0.) != (v >= 0.) {
                let k = u / (u - v);
                out.push((p.0 + (q.0 - p.0) * k, p.1 + (q.1 - p.1) * k));
            }
        }
        out
    })
}
/// A piece of furniture as boxes, with its back at the nearest wall of the room.
fn furnish(
    thing: Furniture,
    (x, y, w, d): HousePlace,
    room: &HouseRoom,
    i: usize,
    base: f32,
    light: &Light,
) -> Stack {
    let (rx, ry, rw, rd) = room.place;
    let gaps = [y - ry, rx + rw - x - w, ry + rd - y - d, x - rx];
    let long = w >= d;
    // Beds go into the room, sofas and counters along the wall.
    let deep = matches!(thing, Furniture::Bed | Furniture::Stairs);
    let fits = |side: usize| (side % 2 == 0) == (long != deep) || (w - d).abs() < 0.2;
    let mut back = if long == deep { 3 } else { 0 };
    for side in 0..4 {
        if fits(side) && (!fits(back) || gaps[side] < gaps[back]) {
            back = side;
        }
    }
    // A box counted from the back wall: how far along, how far into the room.
    let block = |(a0, b0, z0): (f32, f32, f32), (a1, b1, z1): (f32, f32, f32), tone, kind| {
        let (x0, y0, x1, y1) = match back {
            0 => (x + w * a0, y + d * b0, x + w * a1, y + d * b1),
            1 => (x + w * (1. - b1), y + d * a0, x + w * (1. - b0), y + d * a1),
            2 => (x + w * a0, y + d * (1. - b1), x + w * a1, y + d * (1. - b0)),
            _ => (x + w * b0, y + d * a0, x + w * b1, y + d * a1),
        };
        Block {
            from: [x0, y0, base + z0],
            to: [x1, y1, base + z1],
            tone,
            room: Some(i),
            kind,
        }
    };
    use Kind::*;
    let l = light;
    match thing {
        Furniture::Bed => vec![
            block((0., 0., 0.), (1., 1., 0.3), l.oak, Plain),
            block((0.03, 0.03, 0.3), (0.97, 0.98, 0.42), l.linen, Plain),
            block((0.1, 0.06, 0.42), (0.9, 0.26, 0.54), l.paper, Plain),
            block((0.02, 0.36, 0.42), (0.98, 0.99, 0.5), l.cloth, Plain),
        ],
        Furniture::Sofa => vec![
            block(
                (0., 0., 0.),
                (1., 1., 0.34),
                l.cloth.mix(l.night, 0.12),
                Plain,
            ),
            block(
                (0.08, 0.3, 0.34),
                (0.92, 0.98, 0.44),
                l.cloth.mix(l.paper, 0.18),
                Plain,
            ),
            block((0., 0., 0.34), (1., 0.28, 0.78), l.cloth, Plain),
        ],
        Furniture::Table => vec![
            block((0.4, 0.4, 0.), (0.6, 0.6, 0.66), l.metal, Plain),
            block((0., 0., 0.66), (1., 1., 0.74), l.oak, Plain),
        ],
        Furniture::Kitchen => vec![
            block((0., 0., 0.), (1., 1., 0.84), l.linen, Plain),
            block((0., 0., 0.84), (1., 1., 0.9), l.oak, Plain),
            block((0.62, 0.16, 0.9), (0.86, 0.84, 0.915), l.metal, Plain),
        ],
        Furniture::Bath => vec![block((0., 0., 0.), (1., 1., 0.55), l.paper, Water)],
        Furniture::Plant => vec![
            block((0.25, 0.25, 0.), (0.75, 0.75, 0.32), l.pot, Plain),
            block((0.1, 0.1, 0.42), (0.9, 0.9, 1.), l.leaf, Leaves),
        ],
        Furniture::Shelf => vec![block((0., 0., 0.), (1., 1., 1.25), l.oak, Books)],
        Furniture::Rug => Vec::new(),
        Furniture::Stairs => {
            const STEPS: usize = 8;
            let step = |n: usize| {
                let (a, b) = (n as f32 / STEPS as f32, (n + 1) as f32 / STEPS as f32);
                let high = (STEPS - n) as f32 * 0.26;
                let tone = if n % 2 == 0 {
                    l.oak
                } else {
                    l.oak.mix(l.paper, 0.12)
                };
                block((0., a, 0.), (1., b, high), tone, Plain)
            };
            (0..STEPS).map(step).collect()
        }
    }
}
