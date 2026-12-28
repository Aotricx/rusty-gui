//! What the cards for home and energy share: the controls inside one card, bands,
//! light and small signs.
use super::{GlanceCard, GlanceSize};
use crate::scene::ImageData;
use crate::widgets::reading_size;
use crate::{
    AccessAction, AccessRole, AccessValue, Animated, Canvas, Color, CornerRadii, Event,
    EventResponse, FontWeight, Insets, Key, LayoutNode, MouseButton, Point, Rect, Semantics, Theme,
    TouchPhase, UiContext, WidgetId, WidgetRole, color::Oklch, font, theme::ThemeMode,
    theme_presets::data_color,
};
use std::{
    cell::RefCell,
    collections::HashMap,
    f32::consts::TAU,
    hash::{DefaultHasher, Hash, Hasher},
    sync::Arc,
};

/// The size and the state every card of the home has, for a type with a `card`.
macro_rules! card_methods {
    () => {
        /// One layout for good. Otherwise the rectangle decides.
        #[must_use]
        pub fn with_size(mut self, size: GlanceSize) -> Self {
            self.set_size(Some(size));
            self
        }
        /// How far the readings can be trusted.
        #[must_use]
        pub fn with_state(mut self, state: GlanceState) -> Self {
            self.set_state(state);
            self
        }
        /// Chooses the layout, or lets the rectangle decide.
        pub fn set_size(&mut self, size: Option<GlanceSize>) {
            self.card.set_size(size);
        }
        /// Says how far the readings can be trusted. What is not connected takes no orders.
        pub fn set_state(&mut self, state: GlanceState) {
            self.card.set_state(state);
        }
        /// Whether a person can give orders. Not every card has some.
        #[allow(dead_code)]
        fn usable(&self) -> bool {
            matches!(self.card.state(), GlanceState::Live | GlanceState::Stale(_))
        }
        /// How much shows of what only this size has.
        fn seen(&self, t: &Theme) -> f32 {
            if t.motion.reduced {
                1.
            } else {
                self.card.arrival()
            }
        }
    };
}
/// What a card answers to a screen reader, when its controls know the target.
macro_rules! card_access {
    () => {
        fn handle_accessibility_action(
            &mut self,
            id: WidgetId,
            action: &AccessAction,
            _: &UiContext<'_>,
        ) -> EventResponse {
            let Some(act) = self.controls.access(id, action) else {
                return EventResponse::IGNORED;
            };
            if let Some(act) = act {
                self.act(act);
            }
            EventResponse {
                request_focus: true,
                request_tick: self.wants_tick(),
                ..EventResponse::HANDLED_REPAINT
            }
        }
    };
}
pub(in crate::widgets) use {card_access, card_methods};

/// What a control of a card does.
#[derive(Clone, Debug)]
pub(in crate::widgets) enum Deed {
    /// Acts once.
    Press,
    /// Is on or off.
    Toggle(bool),
    /// Acts when it was held for a while. The card counts the time.
    Hold,
    /// Acts when it was pulled all the way. The card moves it: a pointer drags it, a held key
    /// pulls it, and a screen reader presses it.
    Pull,
    /// One of a row, of which one is chosen. Tab reaches the row as a whole.
    Pick(bool),
    /// One of a field that is this many wide, such as the keys of an instrument. It acts at the
    /// touch, for every finger. Tab reaches the field as a whole, and the arrows go through it.
    Cell(usize),
    /// A value between two ends: now, least, most, step, and how it is said.
    Turn([f64; 4], String),
}

/// A control, where it was put last.
#[derive(Clone, Debug)]
struct Part {
    key: usize,
    rect: Rect,
    name: String,
    deed: Deed,
    /// A ring takes the pointer only between these distances from its center.
    ring: Option<(Point, f32, f32)>,
    enabled: bool,
    /// Which row it is chosen from.
    row: usize,
    /// Where it is drawn, when it can be pressed farther out than that.
    exact: Option<Rect>,
    /// Where a finger has it at once.
    grip: Option<Rect>,
    /// One of many things that lie around, and whether it is the chosen one. A finger only taps
    /// it, and Tab stops at one of them.
    among: Option<bool>,
}
impl Part {
    fn hit_exactly(&self, p: Point) -> bool {
        self.hit(p) && self.exact.is_none_or(|r| r.contains_half_open(p))
    }
    fn hit(&self, p: Point) -> bool {
        self.enabled
            && match self.ring {
                Some((o, near, far)) => {
                    let d = (p.x - o.x).hypot(p.y - o.y);
                    self.rect.contains_half_open(p) && (near..far).contains(&d)
                }
                None => self.rect.contains_half_open(p),
            }
    }
}

/// What a person did.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(in crate::widgets) enum Act {
    /// Pressed or chose it.
    Press(usize),
    /// Took hold of a value, or goes on moving it.
    Drag(usize, Point),
    /// Let go of it.
    Drop(usize),
    /// Gave up the drag. The value goes back.
    Undo(usize),
    /// Moved it by this many steps.
    Step(usize, f64),
    /// Moved it to the least or the most.
    End(usize, bool),
    /// Named a value.
    Set(usize, f64),
}

/// How a control looks at the moment.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(in crate::widgets) struct Look {
    pub hover: bool,
    pub press: bool,
    pub focus: bool,
}

/// What is at a point of a place, by number.
type Find = fn(Rect, Point) -> Option<usize>;

/// The controls of a card. The card draws them; this knows the pointer, the finger, the keyboard
/// and the screen reader.
#[derive(Debug, Default)]
pub(in crate::widgets) struct Controls {
    parts: Vec<Part>,
    ids: HashMap<usize, WidgetId>,
    focus: Option<usize>,
    hover: Option<usize>,
    /// How to find what is below the pointer within a control, and what it was last.
    within: Option<(Rect, Find)>,
    over: Option<usize>,
    press: Option<usize>,
    finger: Option<u64>,
    /// Held down by a key.
    held: Option<usize>,
    /// That key has done its work and is still down.
    spent: bool,
    /// The row that is being placed.
    row: usize,
}
impl Controls {
    /// Begins a new layout. What had the keyboard keeps it.
    pub fn start(&mut self) {
        self.parts.clear();
        self.within = None;
        self.row = 0;
    }
    /// What is chosen from here on belongs to another row.
    pub fn next_row(&mut self) {
        self.row += 1;
    }
    /// Places a control. Tab goes through them in this order.
    pub fn add(&mut self, key: usize, rect: Rect, name: impl Into<String>, deed: Deed, on: bool) {
        if rect.is_empty() {
            return;
        }
        self.ids.entry(key).or_insert_with(WidgetId::next);
        self.parts.push(Part {
            key,
            rect,
            name: name.into(),
            deed,
            ring: None,
            enabled: on,
            row: self.row,
            exact: None,
            grip: None,
            among: None,
        });
    }
    /// The last control is drawn only here. What is drawn under the pointer comes before what can
    /// also be pressed there.
    pub fn exact(&mut self, rect: Rect) {
        if let Some(part) = self.parts.last_mut() {
            part.exact = Some(rect);
        }
    }
    /// A finger that comes down here has the last control at once, also inside a page that scrolls.
    pub fn grip(&mut self, rect: Rect) {
        if let Some(part) = self.parts.last_mut() {
            part.grip = Some(rect);
        }
    }
    /// The last control is one of many things that lie around, such as the clips of a film.
    pub fn among(&mut self, chosen: bool) {
        if let Some(part) = self.parts.last_mut() {
            part.among = Some(chosen);
        }
    }
    /// The last control is a ring around `center` and lets go of what is inside and outside of it.
    pub fn ring(&mut self, center: Point, near: f32, far: f32) {
        if let Some(part) = self.parts.last_mut() {
            part.ring = Some((center, near, far));
        }
    }
    /// The control under a point.
    pub fn at(&self, p: Point) -> Option<usize> {
        let drawn = self.parts.iter().find(|x| x.hit_exactly(p));
        drawn
            .or_else(|| self.parts.iter().find(|x| x.hit(p)))
            .map(|x| x.key)
    }
    fn part(&self, key: usize) -> Option<&Part> {
        self.parts.iter().find(|p| p.key == key)
    }
    /// How `key` looks.
    pub fn look(&self, id: WidgetId, key: usize, ctx: &UiContext<'_>) -> Look {
        Look {
            hover: self.hover == Some(key) || self.press == Some(key),
            press: self.press == Some(key),
            focus: self.focus == Some(key) && ctx.is_focused(id) && ctx.focus_visible,
        }
    }
    /// Also tells what is below the pointer within a control at `place`.
    pub fn follow(&mut self, place: Rect, find: Find) {
        self.within = Some((place, find));
    }
    /// What [`Self::follow`] found below the pointer.
    pub fn over(&self) -> Option<usize> {
        self.hover.and(self.over)
    }
    /// The control the keyboard is on.
    pub fn focused(&self) -> Option<usize> {
        self.focus
    }
    /// Puts the keyboard on a control, or on none.
    pub fn set_focus(&mut self, key: Option<usize>) {
        self.focus = key;
    }
    /// The control that is held down, by whatever means.
    pub fn holding(&self) -> Option<usize> {
        let press = self.press.filter(|k| self.is_hold(*k));
        press.or(self.held)
    }
    /// The hold has done its work. Letting go does nothing more.
    pub fn let_go(&mut self) {
        self.press = None;
        self.spent |= self.held.take().is_some();
    }
    fn is_hold(&self, key: usize) -> bool {
        self.part(key).is_some_and(|p| matches!(p.deed, Deed::Hold))
    }
    fn is_held_by_key(&self, key: usize) -> bool {
        self.part(key)
            .is_some_and(|p| matches!(p.deed, Deed::Hold | Deed::Pull))
    }
    /// A pointer that leaves what it holds gives up.
    fn slips(&mut self, key: usize, pos: Point) -> bool {
        let slips = self.is_hold(key) && self.at(pos) != Some(key);
        if slips {
            self.press = None;
        }
        slips
    }
    /// Where `key` can be pressed.
    pub fn rect(&self, key: usize) -> Rect {
        self.part(key).map_or(Rect::ZERO, |p| p.rect)
    }
    /// Whether `key` is in this layout.
    pub fn has(&self, key: usize) -> bool {
        self.part(key).is_some()
    }
    /// Whether `key` is there and can be used.
    pub fn enabled(&self, key: usize) -> bool {
        self.part(key).is_some_and(|p| p.enabled)
    }
    /// Whether `key` is on or chosen.
    pub fn is_on(&self, key: usize) -> bool {
        self.part(key)
            .is_some_and(|p| matches!(p.deed, Deed::Toggle(true) | Deed::Pick(true)))
    }
    /// Leave the controls in place for painting but suspend all input.
    pub(super) fn deactivate(&mut self) {
        for part in &mut self.parts {
            part.enabled = false;
        }
        self.focus = None;
        self.press = None;
        self.held = None;
        self.finger = None;
        self.hover = None;
    }
    /// The keys in paint order, including controls reached only by pointer.
    pub(super) fn keys_for_paint(&self) -> impl Iterator<Item = usize> + '_ {
        self.parts.iter().map(|part| part.key)
    }
    /// The controls for the layout tree.
    pub fn nodes(&self) -> Vec<LayoutNode> {
        let row = |p: &&Part| matches!(p.deed, Deed::Pick(_));
        let mut place = (0, 0);
        self.parts
            .iter()
            .map(|p| {
                let role = match p.deed {
                    Deed::Press | Deed::Hold | Deed::Pull | Deed::Toggle(_) | Deed::Cell(_) => {
                        AccessRole::Button
                    }
                    Deed::Pick(_) => AccessRole::Radio,
                    Deed::Turn(..) => AccessRole::Slider,
                };
                let mut s = Semantics::new(role).named(&p.name).disabled(!p.enabled);
                match &p.deed {
                    Deed::Press | Deed::Hold | Deed::Pull | Deed::Cell(_) => {}
                    Deed::Toggle(on) => s = s.pressed(*on),
                    Deed::Pick(on) => {
                        place = if place.0 == p.row {
                            (p.row, place.1 + 1)
                        } else {
                            (p.row, 1)
                        };
                        let same = self.parts.iter().filter(row).filter(|x| x.row == p.row);
                        s = s.checked(*on).with_place(place.1, same.count());
                    }
                    Deed::Turn([now, min, max, step], text) => {
                        s = s.with_value(AccessValue::Number {
                            now: *now,
                            min: *min,
                            max: *max,
                            step: *step,
                            text: Some(text.clone()),
                        });
                    }
                }
                let node = LayoutNode::new(self.ids[&p.key], &p.name, WidgetRole::Control, p.rect)
                    .with_interactive(p.enabled)
                    .with_semantics(s);
                match (&p.deed, p.grip) {
                    (_, Some(grip)) => node.with_grip(grip),
                    (Deed::Pull, _) => node.with_grip(p.rect),
                    _ => node,
                }
            })
            .collect()
    }
    /// Where Tab stops: every control, but of a row only the chosen one.
    fn stops(&self) -> Vec<usize> {
        // Of a row it is the chosen one, or the first when none is.
        let pick = |p: &&Part| p.enabled && matches!(p.deed, Deed::Pick(_));
        let stop_of = |row: usize| {
            let row = || self.parts.iter().filter(pick).filter(move |p| p.row == row);
            let chosen = row().find(|p| matches!(p.deed, Deed::Pick(true)));
            chosen.or(row().next()).map(|p| p.key)
        };
        // Of a field it is the one the keyboard was on last.
        let cells = self
            .parts
            .iter()
            .filter(|p| matches!(p.deed, Deed::Cell(_)));
        let cells: Vec<_> = cells.map(|p| p.key).collect();
        let cell = self.focus.filter(|k| cells.contains(k));
        let cell = cell.or(cells.first().copied());
        // Of many things it is the chosen one, else the one the keyboard was on, else the first.
        let one_of = |row: usize| {
            let row = || {
                let all = self.parts.iter().filter(|p| p.enabled);
                all.filter(move |p| p.among.is_some() && p.row == row)
            };
            let chosen = row().find(|p| p.among == Some(true));
            let last = || row().find(|p| Some(p.key) == self.focus);
            chosen.or_else(last).or(row().next()).map(|p| p.key)
        };
        self.parts
            .iter()
            .filter(|p| {
                p.enabled
                    && match p.deed {
                        Deed::Pick(_) => stop_of(p.row) == Some(p.key),
                        Deed::Cell(_) => Some(p.key) == cell,
                        _ if p.among.is_some() => one_of(p.row) == Some(p.key),
                        _ => true,
                    }
            })
            .map(|p| p.key)
            .collect()
    }
    /// Goes through the controls with the keyboard, the pointer or a finger.
    pub fn event(
        &mut self,
        id: WidgetId,
        e: &Event,
        ctx: &UiContext<'_>,
    ) -> (EventResponse, Option<Act>) {
        const REPAINT: EventResponse = EventResponse::HANDLED_REPAINT;
        let none = (EventResponse::IGNORED, None);
        match *e {
            Event::FocusLost => {
                let act = self.press.take().or(self.held.take()).map(Act::Undo);
                self.spent = false;
                self.focus = None;
                self.hover = None;
                self.finger = None;
                let response = EventResponse {
                    needs_repaint: true,
                    ..EventResponse::IGNORED
                };
                (response, act)
            }
            Event::PointerMove(pos) => {
                if let Some(key) = self.press {
                    if self.is_cell(key) {
                        return self.slide(key, pos);
                    }
                    if self.slips(key, pos) {
                        return (REPAINT, Some(Act::Undo(key)));
                    }
                    return (REPAINT, self.dragged(key, pos));
                }
                let hover = self.at(pos);
                let within = self.within.filter(|_| hover.is_some());
                let over = within.and_then(|(place, find)| find(place, pos));
                let changed = hover != self.hover || over != self.over;
                (self.hover, self.over) = (hover, over);
                let response = EventResponse {
                    needs_repaint: changed,
                    cursor: hover.map(|_| crate::input::CursorIcon::Pointer),
                    ..EventResponse::IGNORED
                };
                (response, None)
            }
            Event::PointerDown {
                pos,
                button: MouseButton::Left,
                ..
            } => self.down(id, pos, ctx),
            // Every finger plays, also a second one.
            Event::Touch {
                id: finger,
                phase: TouchPhase::Started,
                pos,
            } if self.at(pos).is_some_and(|k| self.is_cell(k)) => {
                self.finger = Some(finger);
                self.down(id, pos, ctx)
            }
            // A finger on a value moves it instead of the page. Everything else stays a tap.
            Event::Touch {
                id: finger,
                phase: TouchPhase::Started,
                pos,
            } if self.finger.is_none()
                && self.at(pos).is_some_and(|k| {
                    self.part(k).is_some_and(|p| {
                        p.among != Some(false)
                            && p.grip.is_none_or(|g| g.contains_half_open(pos))
                            && matches!(p.deed, Deed::Turn(..) | Deed::Hold | Deed::Pull)
                    })
                }) =>
            {
                self.finger = Some(finger);
                self.down(id, pos, ctx)
            }
            Event::Touch {
                id: finger,
                phase,
                pos,
            } if self.finger == Some(finger) => {
                let Some(key) = self.press else {
                    self.finger = None;
                    return none;
                };
                match phase {
                    TouchPhase::Moved if self.is_cell(key) => self.slide(key, pos),
                    _ if self.is_cell(key) && phase != TouchPhase::Started => {
                        self.finger = None;
                        self.press = None;
                        self.hover = None;
                        (REPAINT, None)
                    }
                    _ if self.slips(key, pos) => (REPAINT, Some(Act::Undo(key))),
                    TouchPhase::Started | TouchPhase::Moved => (REPAINT, self.dragged(key, pos)),
                    TouchPhase::Ended => {
                        self.finger = None;
                        self.press = None;
                        (REPAINT, Some(Act::Drop(key)))
                    }
                    TouchPhase::Cancelled => {
                        self.finger = None;
                        self.press = None;
                        (REPAINT, Some(Act::Undo(key)))
                    }
                }
            }
            Event::PointerUp {
                pos,
                button: MouseButton::Left,
                ..
            } => {
                let Some(key) = self.press.take() else {
                    return none;
                };
                self.hover = self.at(pos);
                if self.is_cell(key) {
                    return (REPAINT, None);
                }
                let turned = self
                    .part(key)
                    .is_some_and(|p| matches!(p.deed, Deed::Turn(..) | Deed::Pull));
                // The touch host ends a press that became a scroll outside of the window.
                let act = if turned && pos == Point::new(-1., -1.) {
                    Some(Act::Undo(key))
                } else if turned || self.is_hold(key) {
                    Some(Act::Drop(key))
                } else {
                    (self.hover == Some(key)).then_some(Act::Press(key))
                };
                (REPAINT, act)
            }
            Event::KeyDown { key, modifiers, .. } => {
                if key == Key::Escape {
                    let held = self.press.take().or(self.held.take());
                    return held.map_or(none, |k| (REPAINT, Some(Act::Undo(k))));
                }
                let mine = ctx.is_focused(id);
                if key == Key::Tab {
                    if !mine && ctx.focused.is_some() {
                        return none;
                    }
                    return (self.tab(modifiers.shift), None);
                }
                if !mine {
                    return none;
                }
                if matches!(key, Key::Enter | Key::Character(' ')) {
                    // A key that stays down repeats itself.
                    if self.spent || self.held.is_some() {
                        return (REPAINT, None);
                    }
                    if let Some(at) = self.focus.filter(|k| self.is_held_by_key(*k)) {
                        if self.enabled(at) {
                            self.held = Some(at);
                            return (REPAINT, None);
                        }
                    }
                }
                if let Some(next) = self.neighbor(key) {
                    self.focus = Some(next);
                    return (REPAINT, None);
                }
                self.key(key).map_or(none, |act| {
                    if let Act::Press(k) = act {
                        self.focus = Some(k);
                    }
                    (REPAINT, Some(act))
                })
            }
            Event::KeyUp {
                key: Key::Enter | Key::Character(' '),
                ..
            } => {
                self.spent = false;
                self.held
                    .take()
                    .map_or(none, |k| (REPAINT, Some(Act::Drop(k))))
            }
            _ => none,
        }
    }
    fn down(
        &mut self,
        id: WidgetId,
        pos: Point,
        ctx: &UiContext<'_>,
    ) -> (EventResponse, Option<Act>) {
        let Some(key) = self.at(pos) else {
            let response = EventResponse {
                release_focus: ctx.is_focused(id),
                ..EventResponse::IGNORED
            };
            return (response, None);
        };
        self.press = Some(key);
        self.hover = Some(key);
        self.focus = Some(key);
        let response = EventResponse {
            request_focus: true,
            ..EventResponse::HANDLED_REPAINT
        };
        if self.is_cell(key) {
            return (response, Some(Act::Press(key)));
        }
        (response, self.dragged(key, pos))
    }
    fn is_cell(&self, key: usize) -> bool {
        self.part(key)
            .is_some_and(|p| matches!(p.deed, Deed::Cell(_)))
    }
    /// A finger that slides on to the next one plays that too.
    fn slide(&mut self, from: usize, pos: Point) -> (EventResponse, Option<Act>) {
        let next = self.at(pos).filter(|k| *k != from && self.is_cell(*k));
        if next.is_some() {
            (self.press, self.hover, self.focus) = (next, next, next);
        }
        (EventResponse::HANDLED_REPAINT, next.map(Act::Press))
    }
    /// Where an arrow goes in a field.
    fn neighbor(&self, key: Key) -> Option<usize> {
        let at = self.part(self.focus?)?;
        let Deed::Cell(wide) = at.deed else {
            return None;
        };
        let cells = self
            .parts
            .iter()
            .filter(|p| matches!(p.deed, Deed::Cell(_)));
        let cells: Vec<_> = cells.map(|p| p.key).collect();
        let i = cells.iter().position(|k| *k == at.key)?;
        let last = cells.len() - 1;
        let to = match key {
            Key::ArrowLeft => i.saturating_sub(1),
            Key::ArrowRight => (i + 1).min(last),
            Key::ArrowUp => i.checked_sub(wide).unwrap_or(i),
            Key::ArrowDown => Some(i + wide).filter(|n| *n <= last).unwrap_or(i),
            Key::Home => 0,
            Key::End => last,
            _ => return None,
        };
        cells.get(to).copied()
    }
    fn dragged(&self, key: usize, pos: Point) -> Option<Act> {
        let part = self.part(key)?;
        matches!(part.deed, Deed::Turn(..) | Deed::Pull).then_some(Act::Drag(key, pos))
    }
    fn tab(&mut self, back: bool) -> EventResponse {
        let stops = self.stops();
        let at = self
            .focus
            .and_then(|k| stops.iter().position(|stop| *stop == k));
        let next = match (at, back) {
            (None, false) => Some(0),
            (None, true) => stops.len().checked_sub(1),
            (Some(i), false) => Some(i + 1),
            (Some(i), true) => i.checked_sub(1),
        };
        self.focus = next.and_then(|i| stops.get(i).copied());
        if self.focus.is_some() {
            EventResponse {
                request_focus: true,
                ..EventResponse::HANDLED_REPAINT
            }
        } else {
            EventResponse {
                release_focus: true,
                needs_repaint: true,
                ..EventResponse::IGNORED
            }
        }
    }
    fn key(&self, key: Key) -> Option<Act> {
        let at = self.focus?;
        let part = self.part(at).filter(|p| p.enabled)?;
        match part.deed {
            Deed::Turn(..) => Some(match key {
                Key::ArrowUp | Key::ArrowRight => Act::Step(at, 1.),
                Key::ArrowDown | Key::ArrowLeft => Act::Step(at, -1.),
                Key::PageUp => Act::Step(at, 10.),
                Key::PageDown => Act::Step(at, -10.),
                Key::Home => Act::End(at, false),
                Key::End => Act::End(at, true),
                _ => return None,
            }),
            Deed::Pick(_) => {
                let row: Vec<_> = self
                    .parts
                    .iter()
                    .filter(|p| p.enabled && p.row == part.row && matches!(p.deed, Deed::Pick(_)))
                    .map(|p| p.key)
                    .collect();
                let i = row.iter().position(|k| *k == at)?;
                let i = match key {
                    Key::ArrowUp | Key::ArrowLeft => (i + row.len() - 1) % row.len(),
                    Key::ArrowDown | Key::ArrowRight => (i + 1) % row.len(),
                    Key::Home => 0,
                    Key::End => row.len() - 1,
                    Key::Enter | Key::Character(' ') => i,
                    _ => return None,
                };
                Some(Act::Press(row[i]))
            }
            _ => matches!(key, Key::Enter | Key::Character(' ')).then_some(Act::Press(at)),
        }
    }
    /// What a screen reader asks of one of the controls.
    pub fn access(&mut self, id: WidgetId, action: &AccessAction) -> Option<Option<Act>> {
        let part = self
            .parts
            .iter()
            .find(|p| p.enabled && self.ids.get(&p.key) == Some(&id))?;
        let key = part.key;
        let turns = matches!(part.deed, Deed::Turn(..));
        let act = match action {
            AccessAction::Focus => None,
            AccessAction::Press if !turns => Some(Act::Press(key)),
            AccessAction::Increment if turns => Some(Act::Step(key, 1.)),
            AccessAction::Decrement if turns => Some(Act::Step(key, -1.)),
            AccessAction::SetValueNumber(v) if turns && v.is_finite() => Some(Act::Set(key, *v)),
            _ => return None,
        };
        self.focus = Some(key);
        Some(act)
    }
}

/// Takes `value` a frame nearer to `target`.
pub(in crate::widgets) fn tick(
    value: &mut Animated<f32>,
    target: f32,
    e: &Event,
    t: &Theme,
) -> EventResponse {
    let before = value.value();
    value.set_target(target, &t.motion);
    if let Event::Tick { dt_ms } = e {
        value.advance(*dt_ms, &t.motion);
    }
    EventResponse {
        needs_repaint: before != value.value(),
        request_tick: value.active(),
        ..EventResponse::IGNORED
    }
}

/// The hue between two data colors, bright enough for a large shape. `light` is its lightness
/// on a pale card; a dark one gets a little more.
fn between(t: &Theme, [a, b]: [usize; 2], k: f32, light: f32) -> Color {
    let hue = |i| data_color(t, i).to_oklch().h.rem_euclid(360.);
    let more = if t.mode == ThemeMode::Dark { 0.06 } else { 0. };
    let hue = hue(a) + (hue(b) - hue(a)) * k;
    Color::from_oklch(Oklch::new(light + more, 0.19, hue))
}
/// The color of a hue of its own, such as that of a picture.
pub(in crate::widgets) fn of_hue(t: &Theme, hue: f32, light: f32, chroma: f32) -> Color {
    let more = if t.mode == ThemeMode::Dark { 0.1 } else { 0. };
    Color::from_oklch(Oklch::new(light + more, chroma, hue.rem_euclid(360.)))
}
/// From good at 0 over amber to bad at 1.
pub(in crate::widgets) fn grade(t: &Theme, k: f32) -> Color {
    let k = k.clamp(0., 1.) * 2.;
    if k < 1. {
        between(t, [5, 3], k * 1.25, 0.67 + k * 0.1)
    } else {
        between(t, [1, 7], (k - 1.) * 1.1, 0.77 - k.powi(2) * 0.035)
    }
}
/// Warm light, from the amber of a candle at 0 to the red of a stove at 1.
pub(in crate::widgets) fn warm(t: &Theme, k: f32) -> Color {
    let k = k.clamp(0., 1.);
    if k < 0.5 {
        between(t, [3, 1], 0.6 + k * 0.96, 0.77 - k * 0.16)
    } else {
        between(t, [1, 7], (k - 0.5) * 1.5 + 0.12, 0.69 - (k - 0.5) * 0.1)
    }
}
/// Cool light, from deep blue at 0 to the color of shallow water at 1.
pub(in crate::widgets) fn cool(t: &Theme, k: f32) -> Color {
    let k = k.clamp(0., 1.);
    between(t, [0, 2], k * 0.8, 0.62 + k * 0.1)
}

/// The point of a circle at `turn`, clockwise from the top.
pub(in crate::widgets) fn on_ring(o: Point, r: f32, turn: f32) -> Point {
    let (sin, cos) = (TAU * turn).sin_cos();
    Point::new(o.x + sin * r, o.y - cos * r)
}

/// A band along a circle with round ends, in one piece, so that it may be translucent.
pub(in crate::widgets) fn band(
    c: &mut Canvas<'_>,
    o: Point,
    r: f32,
    width: f32,
    [from, to]: [f32; 2],
    color: Color,
) {
    if r <= 0. || width <= 0. || to < from {
        return;
    }
    let half = width * 0.5;
    let steps = ((to - from) * TAU * r / 2.5).ceil().clamp(1., 400.) as usize;
    let turn = |i: usize| from + (to - from) * i as f32 / steps as f32;
    let mut points = Vec::with_capacity(steps * 2 + 28);
    points.extend((0..=steps).map(|i| on_ring(o, r + half, turn(i))));
    let cap = |points: &mut Vec<Point>, at: f32, start: f32| {
        let middle = on_ring(o, r, at);
        points.extend((1..12).map(|i| on_ring(middle, half, start + i as f32 / 24.)));
    };
    cap(&mut points, to, to);
    points.extend((0..=steps).rev().map(|i| on_ring(o, r - half, turn(i))));
    cap(&mut points, from, from + 0.5);
    c.fill_polygon(&points, color);
}

/// A band whose color changes on the way. The colors have to be opaque. `round` says which of
/// the two ends is round.
pub(in crate::widgets) fn blended_band(
    c: &mut Canvas<'_>,
    o: Point,
    r: f32,
    width: f32,
    [from, to]: [f32; 2],
    round: [bool; 2],
    color: impl Fn(f32) -> Color,
) {
    if to <= from {
        return;
    }
    let parts = ((to - from) * TAU * r / 3.).ceil().clamp(1., 200.) as usize;
    for (end, round, k) in [(from, round[0], 0.), (to, round[1], 1.)] {
        if round {
            band(c, o, r, width, [end, end], color(k));
        }
    }
    let half = width * 0.5;
    let turn = |k: f32| from + (to - from) * k / parts as f32;
    for i in 0..parts {
        // Each part lies a little under the next, so that no joint shows.
        let (a, b) = (turn(i as f32), turn((i as f32 + 1.6).min(parts as f32)));
        let points = [
            on_ring(o, r + half, a),
            on_ring(o, r + half, b),
            on_ring(o, r - half, b),
            on_ring(o, r - half, a),
        ];
        c.fill_polygon(&points, color((i as f32 + 0.5) / parts as f32));
    }
}

/// The picture that `make` paints for `key`. The same few come back in every frame, so the last ones
/// are kept: nothing is computed again, and a page or a graphics chip still has its copy.
pub(in crate::widgets) fn kept(
    key: impl Hash,
    make: impl FnOnce() -> Option<ImageData>,
) -> Option<Arc<ImageData>> {
    const MOST: usize = 128;
    type Known = Vec<(u64, Arc<ImageData>)>;
    thread_local!(static ALL: RefCell<Known> = const { RefCell::new(Vec::new()) });
    let mut hasher = DefaultHasher::new();
    key.hash(&mut hasher);
    let key = hasher.finish();
    let known = ALL.with_borrow_mut(|all| {
        let at = all.iter().position(|(k, _)| *k == key)?;
        // The one that was used last goes to the end.
        all[at..].rotate_left(1);
        all.last().map(|(_, image)| image.clone())
    });
    if known.is_some() {
        return known;
    }
    let image = Arc::new(make()?);
    ALL.with_borrow_mut(|all| {
        if all.len() >= MOST {
            all.remove(0);
        }
        all.push((key, image.clone()));
    });
    Some(image)
}

/// Soft light around `at`, cut off by the round corners of `card`.
pub(in crate::widgets) fn light(
    c: &mut Canvas<'_>,
    card: Rect,
    corner: f32,
    at: Point,
    reach: Point,
    color: Color,
    strength: f32,
) {
    const SIDE: u32 = 48;
    if strength <= 0.004 {
        return;
    }
    let image = kept(("light", color.r, color.g, color.b), || {
        let mut rgba = Vec::with_capacity((SIDE * SIDE * 4) as usize);
        for y in 0..SIDE {
            for x in 0..SIDE {
                let to = |v: u32| (v as f32 + 0.5) / SIDE as f32 * 2. - 1.;
                let near = (1. - to(x).hypot(to(y))).max(0.);
                let a = near * near * (3. - 2. * near) * 255.;
                rgba.extend([color.r, color.g, color.b, a.round() as u8]);
            }
        }
        ImageData::new(SIDE, SIDE, rgba)
    });
    if let Some(image) = image {
        let place = Rect::new(at.x - reach.x, at.y - reach.y, reach.x * 2., reach.y * 2.);
        let Some(seen) = place.intersection(&card) else {
            return;
        };
        // Only the corners the light reaches are round.
        let round = |x: bool, y: bool| if x && y { corner } else { 0. };
        let (l, t) = (seen.x <= card.x, seen.y <= card.y);
        let (r, b) = (seen.right() >= card.right(), seen.bottom() >= card.bottom());
        let radii = CornerRadii {
            top_left: round(l, t),
            top_right: round(r, t),
            bottom_right: round(r, b),
            bottom_left: round(l, b),
        };
        c.draw_shared_image(&image, place, seen, radii, strength);
    }
}

/// A small sign of its own, on a field of 24 by 24.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::widgets) enum Sign {
    Fan,
    Battery,
    Bolt,
    Lock,
    LockOpen,
    Play,
    Pause,
    Previous,
    Next,
    Heart,
    HeartFull,
    Note,
    Camera,
    Drop,
}
impl Sign {
    /// Closed shapes, and lines.
    const fn paths(self) -> (&'static str, &'static str) {
        match self {
            Self::Battery => (
                "",
                "M4.5 7H17.5A2 2 0 0 1 19.5 9V15A2 2 0 0 1 17.5 17H4.5A2 2 0 0 1 2.5 15V9A2 2 0 0 1 4.5 7ZM22 10.5V13.5M6.5 11V13M10 11V13",
            ),
            Self::Lock => (
                "",
                "M6.5 10.5H17.5A1.5 1.5 0 0 1 19 12V19A1.5 1.5 0 0 1 17.5 20.5H6.5A1.5 1.5 0 0 1 5 19V12A1.5 1.5 0 0 1 6.5 10.5ZM8 10.5V7.5A4 4 0 0 1 16 7.5V10.5M12 14.5V16.5",
            ),
            Self::LockOpen => (
                "",
                "M6.5 10.5H17.5A1.5 1.5 0 0 1 19 12V19A1.5 1.5 0 0 1 17.5 20.5H6.5A1.5 1.5 0 0 1 5 19V12A1.5 1.5 0 0 1 6.5 10.5ZM8 10.5V6.5A4 4 0 0 1 15.6 4.8M12 14.5V16.5",
            ),
            Self::Play => (
                "M7 5.4C7 4.2 8.3 3.5 9.3 4.2L19 10.8C19.9 11.4 19.9 12.6 19 13.2L9.3 19.8C8.3 20.5 7 19.8 7 18.6Z",
                "",
            ),
            Self::Pause => (
                "M7.4 4.5H8.6C9.4 4.5 10 5.1 10 5.9V18.1C10 18.9 9.4 19.5 8.6 19.5H7.4C6.6 19.5 6 18.9 6 18.1V5.9C6 5.1 6.6 4.5 7.4 4.5ZM15.4 4.5H16.6C17.4 4.5 18 5.1 18 5.9V18.1C18 18.9 17.4 19.5 16.6 19.5H15.4C14.6 19.5 14 18.9 14 18.1V5.9C14 5.1 14.6 4.5 15.4 4.5Z",
                "",
            ),
            Self::Next => (
                "M4.5 6.5C4.5 5.5 5.6 4.9 6.4 5.5L14.6 11C15.3 11.5 15.3 12.5 14.6 13L6.4 18.5C5.6 19.1 4.5 18.5 4.5 17.5ZM17.7 5.2H18.3C18.9 5.2 19.4 5.7 19.4 6.3V17.7C19.4 18.3 18.9 18.8 18.3 18.8H17.7C17.1 18.8 16.6 18.3 16.6 17.7V6.3C16.6 5.7 17.1 5.2 17.7 5.2Z",
                "",
            ),
            Self::Previous => (
                "M19.5 6.5C19.5 5.5 18.4 4.9 17.6 5.5L9.4 11C8.7 11.5 8.7 12.5 9.4 13L17.6 18.5C18.4 19.1 19.5 18.5 19.5 17.5ZM6.3 5.2H5.7C5.1 5.2 4.6 5.7 4.6 6.3V17.7C4.6 18.3 5.1 18.8 5.7 18.8H6.3C6.9 18.8 7.4 18.3 7.4 17.7V6.3C7.4 5.7 6.9 5.2 6.3 5.2Z",
                "",
            ),
            Self::Heart => ("", HEART),
            Self::HeartFull => (HEART, HEART),
            Self::Note => (
                "M9.5 17.5A3 2.6 0 1 1 3.5 17.5A3 2.6 0 1 1 9.5 17.5ZM19.5 15.5A3 2.6 0 1 1 13.5 15.5A3 2.6 0 1 1 19.5 15.5ZM7.7 6L19.5 3.5V6.8L7.7 9.3Z",
                "M8.6 17.5V6.5M18.6 15.5V4.5",
            ),
            Self::Camera => (
                "",
                "M4.5 6.5H13.5A2 2 0 0 1 15.5 8.5V15.5A2 2 0 0 1 13.5 17.5H4.5A2 2 0 0 1 2.5 15.5V8.5A2 2 0 0 1 4.5 6.5ZM15.5 10.8L21.5 7.5V16.5L15.5 13.2",
            ),
            Self::Drop => (
                "",
                "M12 3C15.5 7.4 18.5 11 18.5 14.6A6.5 6.5 0 0 1 5.5 14.6C5.5 11 8.5 7.4 12 3ZM9 15A3.2 3.2 0 0 0 11.6 18",
            ),
            Self::Bolt => ("", "M13 2.5L4.5 13.5H11L10 21.5L19.5 10H12.5Z"),
            Self::Fan => (
                "M11.2 9.9C9.2 7.2 9.6 2.6 13.4 2.2C16.6 1.9 18.2 4.9 16.8 7.2C15.8 8.8 13.9 9 13.1 9.9ZM14.2 12.4C17.6 12 21.3 14.6 19.8 18.1C18.4 21 15 20.9 13.8 18.6C12.9 16.9 13.6 15.1 13.3 14ZM10.6 13.7C9.2 16.8 5.1 18.8 2.8 15.7C1 13.1 2.8 10.2 5.4 10.2C7.3 10.3 8.5 11.9 9.6 12.1ZM12 10.4A1.6 1.6 0 1 1 12 13.6A1.6 1.6 0 1 1 12 10.4Z",
                "",
            ),
        }
    }
}
const HEART: &str = "M12 20C11.7 20 11.4 19.9 11.2 19.7C6.5 15.8 3.4 12.9 3.4 9.2C3.4 6.4 5.5 4.4 8.1 4.4C9.7 4.4 11.1 5.2 12 6.5C12.9 5.2 14.3 4.4 15.9 4.4C18.5 4.4 20.6 6.4 20.6 9.2C20.6 12.9 17.5 15.8 12.8 19.7C12.6 19.9 12.3 20 12 20Z";
/// Draws a sign in the middle of `r`.
pub(in crate::widgets) fn draw_sign(
    c: &mut Canvas<'_>,
    r: Rect,
    sign: Sign,
    width: f32,
    color: Color,
) {
    let (shapes, lines) = sign.paths();
    let scale = r.width.min(r.height) / 24.;
    let at = |p: &Point| {
        Point::new(
            r.center().x + (p.x - 12.) * scale,
            r.center().y + (p.y - 12.) * scale,
        )
    };
    let flat = 0.2 / scale.max(0.1);
    for line in crate::svg::parse_path_data(shapes).flatten(flat) {
        let points: Vec<_> = line.points.iter().map(at).collect();
        c.fill_polygon(&points, color);
    }
    for line in crate::svg::parse_path_data(lines).flatten(flat) {
        let mut points: Vec<_> = line.points.iter().map(at).collect();
        if line.closed {
            points.extend(points.first().copied());
        }
        for pair in points.windows(2) {
            c.draw_line(pair[0], pair[1], width, color);
        }
    }
}

/// One line of text at the left, in the middle or at the right of `r`, as high as `r` allows.
pub(in crate::widgets) fn text(
    c: &mut Canvas<'_>,
    t: &Theme,
    r: Rect,
    words: &str,
    (size, weight): (f32, FontWeight),
    ink: Color,
    side: f32,
) {
    let size = crate::widgets::caption_size([(words, r.width)], size, weight, t);
    text_at(c, r, words, (size, weight), ink, side);
}
/// [`text`] in exactly this size.
pub(in crate::widgets) fn text_at(
    c: &mut Canvas<'_>,
    r: Rect,
    words: &str,
    (size, weight): (f32, FontWeight),
    ink: Color,
    side: f32,
) {
    let words = crate::untrusted::display_text(words);
    let width = font::measure_text(&words, size, weight).width.ceil();
    let free = (r.width - width).max(0.);
    let r = Rect::new(r.x + free * side, r.y, r.width.min(width + 1.), r.height);
    crate::widgets::line_label(c, r, &words, size, weight, ink, false);
}

/// The lightest neutral color of either mode: paper, or a lit wall.
pub(in crate::widgets) fn paper(t: &Theme) -> Color {
    let p = &t.palette;
    match t.mode {
        ThemeMode::Dark => p.neutral_scale.step(12),
        ThemeMode::Light => p.neutral_scale.step(1),
    }
}
/// The one of the two inks that reads better on `ground`.
pub(in crate::widgets) fn ink_on(ground: Color, t: &Theme) -> Color {
    let (a, b) = (
        t.palette.neutral_scale.step(1),
        t.palette.neutral_scale.step(12),
    );
    if a.contrast_ratio(ground) > b.contrast_ratio(ground) {
        a
    } else {
        b
    }
}
/// How far along `r` a pointer is, from 0 to 1. Both ends can be reached.
pub(in crate::widgets) fn along(r: Rect, x: f32) -> f64 {
    let end = r.height * 0.5;
    f64::from(((x - r.x - end) / (r.width - end * 2.).max(1.)).clamp(0., 1.))
}

/// The quiet fill of a button or a track, which shows on a card of either mode.
pub(in crate::widgets) fn well(t: &Theme) -> Color {
    match t.mode {
        ThemeMode::Dark => t.palette.surface_sunken,
        ThemeMode::Light => t.palette.neutral_scale.step(3),
    }
}

/// The disc of a round button with its sign.
pub(in crate::widgets) fn round_button(
    c: &mut Canvas<'_>,
    r: Rect,
    look: Look,
    enabled: bool,
    t: &Theme,
    sign: impl FnOnce(&mut Canvas<'_>, Rect, Color),
) {
    let p = &t.palette;
    let fill = match look {
        Look { press: true, .. } => p.press,
        Look { hover: true, .. } => p.hover,
        _ => well(t),
    };
    let radius = CornerRadii::all(r.height * 0.5);
    c.fill_rounded_rect(r, radius, fill);
    if t.mode == ThemeMode::Dark {
        c.stroke_rounded_rect(r, radius, t.border_width(), p.border_subtle);
    }
    if look.focus {
        c.draw_focus_ring(r, radius, t.focus_width, t.focus_offset, p.focus);
    }
    let side = t.spacing.s4;
    let o = r.center();
    let ink = if enabled {
        p.text
    } else {
        p.muted.mix(p.surface, 0.5)
    };
    sign(
        c,
        Rect::new(o.x - side * 0.5, o.y - side * 0.5, side, side),
        ink,
    );
}

/// A button with words, and with a sign before them if it has one. `tone` fills it while what it
/// stands for is on.
pub(in crate::widgets) fn word_button(
    c: &mut Canvas<'_>,
    r: Rect,
    (sign, words): (Option<Sign>, &str),
    (look, tone): (Look, Option<Color>),
    usable: bool,
    t: &Theme,
    seen: f32,
) {
    let (p, s) = (&t.palette, t.spacing);
    let round = CornerRadii::all(t.radii.control().min(r.height * 0.5));
    let fill = match look {
        Look { press: true, .. } => p.press,
        Look { hover: true, .. } => p.hover,
        _ => tone.unwrap_or_else(|| well(t)),
    };
    c.fill_rounded_rect(r, round, fill.with_alpha(seen));
    if look.focus {
        c.draw_focus_ring(r, round, t.focus_width, t.focus_offset, p.focus);
    }
    let ink = match (usable, tone) {
        (false, _) => p.muted,
        (_, Some(_)) => ink_on(fill, t),
        _ => p.text,
    };
    let ink = ink.with_alpha(seen);
    let font = (t.type_scale.copy, FontWeight::Medium);
    let width = font::measure_text(words, font.0, font.1).width.ceil() + 1.;
    let before = if sign.is_some() { s.s4 + s.s1_5 } else { 0. };
    let left = r.center().x - (before + width) * 0.5;
    if let Some(sign) = sign {
        let place = Rect::new(left, r.center().y - s.s2, s.s4, s.s4);
        draw_sign(c, place, sign, t.input_border_width(), ink);
    }
    let place = Rect::new(left + before, r.y, width, r.height);
    text(c, t, place, words, font, ink, 0.);
}
/// How wide a [`word_button`] wants to be.
pub(in crate::widgets) fn word_width(sign: bool, words: &str, t: &Theme) -> f32 {
    let s = t.spacing;
    let before = if sign { s.s4 + s.s1_5 } else { 0. };
    let font = (t.type_scale.copy, FontWeight::Medium);
    before + font::measure_text(words, font.0, font.1).width.ceil() + s.s6
}
/// A round button that stands on a picture or beside a title. While what it stands for is on, it
/// is filled with `tone`.
pub(in crate::widgets) fn sign_disc(
    c: &mut Canvas<'_>,
    r: Rect,
    look: Look,
    tone: Option<Color>,
    usable: bool,
    t: &Theme,
    sign: impl FnOnce(&mut Canvas<'_>, Rect, Color),
) {
    let p = &t.palette;
    let round = CornerRadii::all(r.height * 0.5);
    let fill = match (tone, look) {
        (Some(tone), Look { hover: true, .. }) => tone.mix(ink_on(tone, t), 0.12),
        (Some(tone), _) => tone,
        (_, Look { press: true, .. }) => p.press,
        (_, Look { hover: true, .. }) => p.hover,
        _ => p.surface,
    };
    c.draw_elevation_shadow(r, round, 1, t.mode);
    c.fill_rounded_rect(r, round, fill);
    if tone.is_none() {
        c.stroke_rounded_rect(r, round, t.border_width(), p.border);
    }
    if look.focus {
        c.draw_focus_ring(r, round, t.focus_width, t.focus_offset, p.focus);
    }
    let ink = match (tone, usable) {
        (Some(tone), _) => ink_on(tone, t),
        (_, true) => p.text,
        _ => p.muted.mix(p.surface, 0.4),
    };
    let (o, side) = (r.center(), t.spacing.s4);
    let place = Rect::new(o.x - side * 0.5, o.y - side * 0.5, side, side);
    sign(c, place, ink);
}
/// The closed shapes of a path, put in their place by `at`. `scale` is that of the place.
pub(in crate::widgets) fn shape(
    path: &str,
    at: impl Fn(f32, f32) -> Point,
    scale: f32,
) -> Vec<Vec<Point>> {
    crate::svg::parse_path_data(path)
        .flatten(0.15 / scale.max(0.1))
        .iter()
        .map(|line| line.points.iter().map(|p| at(p.x, p.y)).collect())
        .collect()
}

/// Drops of light with a tail along a path. The tail says where they come from, also when they
/// stand still. `gap` is from one to the next, and the color goes from the cable to the light.
pub(in crate::widgets) fn run_along(
    c: &mut Canvas<'_>,
    path: &[Point],
    run: f32,
    [gap, tail, width]: [f32; 3],
    [from, to]: [Color; 2],
) {
    let length = |pair: &[Point]| (pair[1].x - pair[0].x).hypot(pair[1].y - pair[0].y);
    let whole: f32 = path.windows(2).map(length).sum();
    let at = |mut far: f32| {
        for pair in path.windows(2) {
            let long = length(pair);
            if far <= long && long > 0. {
                let k = far / long;
                return Point::new(
                    pair[0].x + (pair[1].x - pair[0].x) * k,
                    pair[0].y + (pair[1].y - pair[0].y) * k,
                );
            }
            far -= long;
        }
        path[path.len() - 1]
    };
    let mut head = run.rem_euclid(gap) + gap * 0.5 - gap;
    while head < whole + tail {
        const PARTS: usize = 12;
        let mut last = None;
        for i in 0..=PARTS {
            let k = i as f32 / PARTS as f32;
            let far = head - tail * (1. - k);
            if !(0. ..=whole).contains(&far) {
                last = None;
                continue;
            }
            let next = at(far);
            if let Some(before) = last {
                c.draw_line(before, next, width, from.mix(to, k * k));
            }
            last = Some(next);
        }
        if (0. ..=whole).contains(&head) {
            c.fill_circle(at(head), width * 0.76, to);
        }
        head += gap;
    }
}
/// Slow at 0 and at 1.
pub(in crate::widgets) fn smooth(t: f32) -> f32 {
    let t = t.clamp(0., 1.);
    t * t * (3. - 2. * t)
}

/// Parts of a [`Story`] in its card.
pub(in crate::widgets) const PICTURE: usize = 0;
pub(in crate::widgets) const TITLE: usize = 1;
pub(in crate::widgets) const DETAIL: usize = 2;
pub(in crate::widgets) const BUTTON: usize = 3;

/// The layout of a card about one device: a picture, how far it is, facts and one round button.
#[derive(Clone, Copy, Debug, Default)]
pub(in crate::widgets) struct Story {
    /// Where the picture and the two lines go, by their number.
    places: [Rect; 3],
    clock: Option<crate::TypeScale>,
    /// The third line of Medium.
    pub more: Rect,
    /// Three columns in Large.
    pub facts: Rect,
    /// A control over the whole width in Large.
    pub bar: Rect,
    /// The round button, in Medium and Large.
    pub button: Rect,
    /// Room to the left of the button in Large, for a second one.
    pub beside: Rect,
}
/// What a [`Story`] has besides its words.
#[derive(Clone, Copy, Debug, Default)]
pub(in crate::widgets) struct Wants {
    /// Height of the control over the whole width in Large.
    pub bar: f32,
    /// In Large: the round button, and how wide a second one beside it is.
    pub beside: Option<f32>,
    /// The round button in Small too.
    pub small_button: bool,
}
/// The words of a [`Story`]. Each layout takes what it has room for.
#[derive(Clone, Debug, Default)]
pub(in crate::widgets) struct Told {
    /// What the device is called.
    pub name: String,
    /// How far it is.
    pub value: String,
    /// Below the value in Small.
    pub short: String,
    /// The third line of Medium.
    pub more: String,
    /// Below the name in Large.
    pub detail: String,
}
/// Keep the reading when the name beside it is too long.
pub(super) fn timed_line(
    name: &str,
    time: &str,
    size: f32,
    width: f32,
    line: impl Fn(&str) -> String,
) -> String {
    let weight = FontWeight::Regular;
    let room = width - font::measure_text(&line(""), size, weight).width;
    let mut trimmed = String::new();
    let place = Rect::new(0., 0., room, font::line_height(size));
    let (name, _) = crate::widgets::fitted_label(place, name, size, weight, &mut trimmed);
    if name.is_empty() {
        time.into()
    } else {
        line(name)
    }
}

impl Story {
    /// Gives every part its place.
    pub fn arrange(card: &mut GlanceCard, r: Rect, ctx: &UiContext<'_>, wants: Wants) -> Self {
        Self::arrange_with(card, r, ctx, wants, true)
    }
    /// The same. Without `facts` the picture of Large takes their room.
    pub fn arrange_with(
        card: &mut GlanceCard,
        r: Rect,
        ctx: &UiContext<'_>,
        wants: Wants,
        facts: bool,
    ) -> Self {
        Self::layout(card, r, ctx, wants, facts, false)
    }
    /// A time has to fit in full, even in the fixed height of a home screen card.
    pub fn timed(
        card: &mut GlanceCard,
        r: Rect,
        ctx: &UiContext<'_>,
        wants: Wants,
        facts: bool,
    ) -> Self {
        Self::layout(card, r, ctx, wants, facts, true)
    }
    fn layout(
        card: &mut GlanceCard,
        r: Rect,
        ctx: &UiContext<'_>,
        wants: Wants,
        facts: bool,
        timed: bool,
    ) -> Self {
        let Wants {
            bar,
            beside,
            small_button,
        } = wants;
        let t = ctx.theme;
        let (s, mut a) = (t.spacing, t.type_scale);
        let size = card.begin(r, ctx);
        let margin = GlanceCard::margin(t);
        let (area, inner) = (r.inset(Insets::all(margin)), card.content(t));
        let small = size == GlanceSize::Small;
        let mut p = Self::default();
        if timed {
            // Leave half of a large dial for the picture and its handles. A medium
            // card has three lines down the side and no room to grow vertically.
            let line = font::line_height;
            let factor = match size {
                GlanceSize::Medium => {
                    (inner.height - 2. * s.s0_5) / (line(a.display) + 2. * line(a.copy))
                }
                GlanceSize::Large if facts => {
                    (inner.height * 0.5 - s.s3 - s.s0_5)
                        / (line(a.heading) + line(a.copy) + line(a.copy_lg) + line(a.meta))
                }
                _ => 1.,
            };
            if factor < 1. {
                for size in [
                    &mut a.display,
                    &mut a.heading,
                    &mut a.copy,
                    &mut a.copy_lg,
                    &mut a.meta,
                ] {
                    *size = (*size * factor)
                        .floor()
                        .max(crate::TypeScale::default().meta);
                }
            }
            p.clock = Some(a);
        }
        let disc = t.control_heights.md;
        let first = font::line_height(match size {
            GlanceSize::Small => a.copy_lg,
            GlanceSize::Medium => a.display,
            GlanceSize::Large => a.heading,
        });
        let second = font::line_height(if small { a.meta } else { a.copy });
        let words = first + s.s0_5 + second;
        let (picture, y, mut wide);
        match size {
            GlanceSize::Small => {
                y = inner.bottom() - words;
                wide = inner.width - if small_button { disc + s.s2 } else { 0. };
                picture = Rect::new(area.x, area.y, area.width, y - s.s2 - area.y);
                if small_button {
                    let y = y + (words - disc) * 0.5;
                    p.button = Rect::new(inner.right() - disc, y, disc, disc);
                }
            }
            GlanceSize::Medium => {
                let left = (area.width * 0.39).round();
                picture = Rect::new(area.x + left, area.y, area.width - left, area.height);
                y = inner.y;
                wide = picture.x - s.s3 - inner.x;
                p.more = Rect::new(inner.x, y + words + s.s0_5, wide, second);
                p.button = Rect::new(inner.x, inner.bottom() - disc, disc, disc);
            }
            GlanceSize::Large => {
                let mut bottom = inner.bottom();
                if bar > 0. {
                    p.bar = Rect::new(inner.x, bottom - bar, inner.width, bar);
                    bottom = p.bar.y - s.s4;
                }
                if facts {
                    let high = font::line_height(a.copy_lg) + font::line_height(a.meta);
                    p.facts = Rect::new(inner.x, bottom - high, inner.width, high);
                    bottom = p.facts.y - s.s3;
                }
                y = bottom - words;
                wide = inner.width - beside.map_or(0., |_| disc + s.s3);
                picture = Rect::new(area.x, area.y, area.width, y - s.s3 - area.y);
                let beside = beside.unwrap_or(-1.);
                if beside >= 0. {
                    p.button =
                        Rect::new(inner.right() - disc, y + (words - disc) * 0.5, disc, disc);
                }
                if beside > 0. {
                    let gap = if ctx.compact { s.s4 } else { s.s2 };
                    p.beside = Rect::new(
                        p.button.x - gap - beside,
                        p.button.y,
                        beside,
                        p.button.height,
                    );
                    wide -= beside + gap;
                }
            }
        }
        let title = Rect::new(inner.x, y, wide, first);
        let detail = Rect::new(inner.x, y + first + s.s0_5, wide, second);
        p.places = [picture, title, detail];
        for (key, place) in p.places.into_iter().enumerate() {
            card.part(key, place, ctx);
        }
        if !p.button.is_empty() {
            card.part(BUTTON, p.button, ctx);
        }
        p
    }
    /// Type that fits the height of this card.
    pub fn sizes(&self, t: &Theme) -> crate::TypeScale {
        self.clock.unwrap_or(t.type_scale)
    }
    /// Where [`PICTURE`], [`TITLE`] or [`DETAIL`] goes.
    pub fn place(&self, key: usize) -> Rect {
        self.places[key]
    }
    /// The words of the layout that is shown.
    pub fn paint(&self, c: &mut Canvas<'_>, card: &GlanceCard, told: &Told, t: &Theme, seen: f32) {
        let (p, a) = (&t.palette, self.sizes(t));
        let ink = card.state().ink(t);
        let (first, font, ink, second, size) = match card.size() {
            GlanceSize::Small => (&told.value, a.copy_lg, ink, &told.short, a.meta),
            GlanceSize::Medium => (&told.value, a.display, ink, &told.name, a.copy),
            GlanceSize::Large => (&told.name, a.heading, p.text, &told.detail, a.copy),
        };
        let place = card.drawn(TITLE);
        // Long words are smaller, and not cut.
        let wide = font::measure_text(first, font, FontWeight::SemiBold).width;
        let font = if wide > place.width {
            font.min(a.heading)
        } else {
            font
        };
        let font = if self.clock.is_some() && card.size() != GlanceSize::Large && wide > place.width
        {
            reading_size(first, font, FontWeight::SemiBold, place.width)
        } else {
            font
        };
        text(c, t, place, first, (font, FontWeight::SemiBold), ink, 0.);
        let detail = card.drawn(DETAIL);
        let size = if self.clock.is_some() && card.state().words().is_none() {
            reading_size(second, size, FontWeight::Regular, detail.width)
        } else {
            size
        };
        card.paint_detail(c, detail, second, size, p.muted, t);
        if !self.more.is_empty() && card.state().has_value() {
            let size = if self.clock.is_some() {
                reading_size(&told.more, a.copy, FontWeight::Regular, self.more.width)
            } else {
                a.copy
            };
            let font = (size, FontWeight::Regular);
            // It travels with the line above it.
            let y = card.drawn(DETAIL).bottom() + t.spacing.s0_5;
            let place = Rect::new(self.more.x, y, self.more.width, self.more.height);
            text(c, t, place, &told.more, font, p.muted.with_alpha(seen), 0.);
        }
    }
    /// Up to three values with a word below each.
    pub fn paint_facts(
        &self,
        c: &mut Canvas<'_>,
        card: &GlanceCard,
        facts: &[(String, &str)],
        t: &Theme,
        seen: f32,
    ) {
        let (r, a) = (self.facts, self.sizes(t));
        if r.is_empty() {
            return;
        }
        let ink = card.state().ink(t).with_alpha(seen);
        let muted = t.palette.muted.with_alpha(seen);
        let step = (r.width + t.spacing.s3) / facts.len().clamp(3, 4) as f32;
        let high = font::line_height(a.copy_lg);
        let mut size = a.copy_lg;
        if self.clock.is_some() {
            for (value, _) in facts {
                size = reading_size(value, size, FontWeight::SemiBold, step - t.spacing.s3);
            }
        }
        for (i, (value, word)) in facts.iter().take(4).enumerate() {
            let cell = Rect::new(r.x + step * i as f32, r.y, step - t.spacing.s3, high);
            text(c, t, cell, value, (size, FontWeight::SemiBold), ink, 0.);
            let below = Rect::new(cell.x, cell.bottom(), cell.width, r.height - high);
            text(c, t, below, word, (a.meta, FontWeight::Regular), muted, 0.);
        }
    }
}
