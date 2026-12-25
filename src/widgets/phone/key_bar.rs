use crate::{
    AccessAction, AccessRole, Canvas, ClipPolicy, Constraints, CornerRadii, Event, EventResponse,
    FontWeight, IconName, ImeEvent, Insets, Key, LayoutNode, Modifiers, MouseButton, Point, Rect,
    Semantics, Size, TouchPhase, UiContext, Widget, WidgetId, WidgetRole, font,
    overlay::safe_area,
    widgets::{icon::symbol, line_label},
};

/// How long a finger rests on a key until it repeats, and then between two times.
const WAIT_MS: f32 = 400.;
const REPEAT_MS: f32 = 60.;
/// Two taps within this time keep a modifier down.
const TWICE_MS: f32 = 350.;
/// How far a finger moves until it no longer means the key it came down on.
const SLOP: f32 = 10.;

#[derive(Clone, Debug, PartialEq)]
enum Does {
    Press(Key),
    Write(String),
    Ctrl,
    Alt,
}

/// One key of a [`KeyBar`].
#[derive(Clone, Debug)]
pub struct BarKey {
    id: WidgetId,
    does: Does,
    shown: String,
    icon: Option<IconName>,
    name: String,
}
impl BarKey {
    fn of(does: Does, shown: &str, icon: Option<IconName>, name: &str) -> Self {
        Self {
            id: WidgetId::next(),
            does,
            shown: shown.to_owned(),
            icon,
            name: name.to_owned(),
        }
    }
    /// A key that is pressed, with what stands on it and what a screen reader calls it.
    #[must_use]
    pub fn key(key: Key, shown: &str, name: &str) -> Self {
        let icon = match key {
            Key::ArrowLeft => Some(IconName::ChevronLeft),
            Key::ArrowRight => Some(IconName::ChevronRight),
            Key::ArrowUp => Some(IconName::ChevronUp),
            Key::ArrowDown => Some(IconName::ChevronDown),
            _ => None,
        };
        Self::of(Does::Press(key), shown, icon, name)
    }
    /// A key that writes `text`, such as a sign that is far away on the keyboard of a phone.
    #[must_use]
    pub fn text(text: &str, name: &str) -> Self {
        Self::of(Does::Write(text.to_owned()), text, None, name)
    }
    /// Ctrl. One tap holds it for the next key, two keep it down until the next tap.
    #[must_use]
    pub fn ctrl() -> Self {
        Self::of(Does::Ctrl, "Ctrl", None, "Control")
    }
    /// Alt, which works as [`Self::ctrl`] does.
    #[must_use]
    pub fn alt() -> Self {
        Self::of(Does::Alt, "Alt", None, "Alt")
    }
    fn repeats(&self) -> bool {
        use Key::{ArrowDown, ArrowLeft, ArrowRight, ArrowUp, Backspace, Delete};
        matches!(
            self.does,
            Does::Press(ArrowLeft | ArrowRight | ArrowUp | ArrowDown | Backspace | Delete)
        )
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Held {
    #[default]
    Up,
    Once,
    Down,
}

#[derive(Clone, Copy, Debug)]
struct Press {
    key: usize,
    /// The finger is still on it.
    on: bool,
    /// Counts down to the next repetition.
    next: f32,
    repeated: bool,
    from: Point,
    /// The row moves with the finger since it left the key.
    slides: bool,
}

/// The keys that the keyboard of a phone does not have, in a row above it.
///
/// Wrap what a person types into: a [`Terminal`](crate::Terminal) with [`Self::terminal`], or any
/// other widget with [`Self::new`]. A tap leaves the keyboard on the screen open. Arrows repeat
/// while they are held, the row scrolls sideways, and Ctrl and Alt hold for the next key, the ones
/// of the keyboard too. On a desktop, where `compact` is off, there is no row.
pub struct KeyBar<W> {
    /// What the keys go to.
    pub child: W,
    keys: Vec<BarKey>,
    places: Vec<Rect>,
    ctrl: Held,
    alt: Held,
    /// Time since the last tap on a modifier, for the second one.
    since: f32,
    press: Option<Press>,
    offset: f32,
    limit: f32,
    bar: Rect,
}

impl<W: Widget> KeyBar<W> {
    /// Puts `keys` below `child`.
    #[must_use]
    pub fn new(child: W, keys: impl IntoIterator<Item = BarKey>) -> Self {
        Self {
            child,
            keys: keys.into_iter().collect(),
            places: vec![],
            ctrl: Held::Up,
            alt: Held::Up,
            since: f32::MAX,
            press: None,
            offset: 0.,
            limit: 0.,
            bar: Rect::ZERO,
        }
    }
    /// The keys a shell and the programs in it ask for: Esc, Tab, Ctrl, the arrows, Alt, the signs
    /// of a path and a pipe, and the keys that go far.
    #[must_use]
    pub fn terminal(child: W) -> Self {
        Self::new(
            child,
            [
                BarKey::key(Key::Escape, "Esc", "Escape"),
                BarKey::key(Key::Tab, "Tab", "Tab"),
                BarKey::ctrl(),
                BarKey::key(Key::ArrowLeft, "", "Left"),
                BarKey::key(Key::ArrowUp, "", "Up"),
                BarKey::key(Key::ArrowDown, "", "Down"),
                BarKey::key(Key::ArrowRight, "", "Right"),
                BarKey::text("/", "Slash"),
                BarKey::text("-", "Dash"),
                BarKey::text("|", "Pipe"),
                BarKey::text("~", "Tilde"),
                BarKey::alt(),
                BarKey::key(Key::Home, "Home", "Home"),
                BarKey::key(Key::End, "End", "End"),
                BarKey::key(Key::PageUp, "PgUp", "Page up"),
                BarKey::key(Key::PageDown, "PgDn", "Page down"),
            ],
        )
    }
    /// Whether Ctrl and Alt hold for the next key.
    #[must_use]
    pub fn modifiers(&self) -> Modifiers {
        Modifiers {
            ctrl: self.ctrl != Held::Up,
            alt: self.alt != Held::Up,
            ..Modifiers::default()
        }
    }
    fn context<'a>(&self, ctx: &UiContext<'a>) -> UiContext<'a> {
        UiContext {
            focused: Some(self.child.id()),
            ..*ctx
        }
    }
    /// Lets go of what held for one key.
    fn spend(&mut self) {
        for held in [&mut self.ctrl, &mut self.alt] {
            if *held == Held::Once {
                *held = Held::Up;
            }
        }
    }
    fn send(&mut self, key: usize, ctx: &UiContext<'_>) -> EventResponse {
        let Some(does) = self.keys.get(key).map(|k| k.does.clone()) else {
            return EventResponse::IGNORED;
        };
        let sent = match does {
            Does::Ctrl | Does::Alt => {
                let twice = self.since <= TWICE_MS;
                self.since = 0.;
                let held = if does == Does::Ctrl {
                    &mut self.ctrl
                } else {
                    &mut self.alt
                };
                *held = match *held {
                    Held::Up => Held::Once,
                    Held::Once if twice => Held::Down,
                    _ => Held::Up,
                };
                EventResponse::HANDLED_REPAINT
            }
            Does::Press(key) => {
                let modifiers = self.modifiers();
                self.spend();
                let e = Event::KeyDown {
                    key,
                    modifiers,
                    keypad: false,
                };
                self.child.handle_event(&e, &self.context(ctx))
            }
            Does::Write(text) => self.write(&text, ctx),
        };
        EventResponse {
            request_focus: true,
            release_focus: false,
            ..EventResponse::HANDLED_REPAINT.merge(sent)
        }
    }
    /// Text that was typed, with the modifiers that hold.
    fn write(&mut self, text: &str, ctx: &UiContext<'_>) -> EventResponse {
        let modifiers = self.modifiers();
        let mut letters = text.chars();
        let one = letters.next().filter(|_| letters.next().is_none());
        let e = match one {
            Some(c) if modifiers != Modifiers::default() => Event::KeyDown {
                key: match c {
                    '\n' | '\r' => Key::Enter,
                    '\t' => Key::Tab,
                    c => Key::Character(c.to_ascii_lowercase()),
                },
                modifiers,
                keypad: false,
            },
            _ => Event::TextInput(text.to_owned()),
        };
        self.spend();
        EventResponse::HANDLED_REPAINT.merge(self.child.handle_event(&e, &self.context(ctx)))
    }
    fn hit(&self, p: Point) -> Option<usize> {
        if !self.bar.contains_half_open(p) {
            return None;
        }
        self.places.iter().position(|r| r.contains_half_open(p))
    }
    fn scroll(&mut self, d: f32) -> EventResponse {
        let to = (self.offset + d).clamp(0., self.limit);
        let moved = to != self.offset;
        self.offset = to;
        EventResponse {
            handled: moved,
            needs_repaint: moved,
            ..EventResponse::IGNORED
        }
    }
    fn down(&mut self, p: Point) -> EventResponse {
        self.press = self.hit(p).map(|key| Press {
            key,
            on: true,
            next: WAIT_MS,
            repeated: false,
            from: p,
            slides: false,
        });
        EventResponse {
            request_tick: true,
            ..EventResponse::HANDLED_REPAINT
        }
    }
    fn moved(&mut self, p: Point) -> EventResponse {
        let over = self.hit(p);
        let Some(press) = &mut self.press else {
            return EventResponse::IGNORED;
        };
        let was = press.on;
        press.on = over == Some(press.key) && !press.slides;
        EventResponse {
            handled: true,
            needs_repaint: was != press.on,
            request_tick: true,
            ..EventResponse::IGNORED
        }
    }
    fn up(&mut self, ctx: &UiContext<'_>) -> EventResponse {
        match self.press.take() {
            Some(p) if p.on && !p.repeated => self.send(p.key, ctx),
            Some(_) => EventResponse::HANDLED_REPAINT,
            None => EventResponse::IGNORED,
        }
    }
    /// A finger on a key that repeats is followed from its first touch on, as one that waits means
    /// the key again and not its name. Such a finger moves the row itself when it slides.
    fn finger(&mut self, phase: TouchPhase, p: Point, ctx: &UiContext<'_>) -> EventResponse {
        match phase {
            TouchPhase::Started => match self.hit(p) {
                Some(i) if self.keys[i].repeats() => self.down(p),
                _ => EventResponse::IGNORED,
            },
            TouchPhase::Moved => {
                let Some(press) = &mut self.press else {
                    return EventResponse::IGNORED;
                };
                let d = press.from.x - p.x;
                if press.slides || (d.abs() > SLOP && !press.repeated) {
                    press.slides = true;
                    press.on = false;
                    press.from = p;
                    self.scroll(d);
                    return EventResponse::HANDLED_REPAINT;
                }
                self.moved(p)
            }
            TouchPhase::Ended => self.up(ctx),
            TouchPhase::Cancelled => {
                let shown = self.press.take().is_some();
                EventResponse {
                    needs_repaint: shown,
                    ..EventResponse::IGNORED
                }
            }
        }
    }
    fn tick(&mut self, dt: f32, ctx: &UiContext<'_>) -> EventResponse {
        self.since += dt;
        let Some(press) = &mut self.press else {
            return EventResponse::IGNORED;
        };
        let key = press.key;
        let repeats = self.keys.get(key).is_some_and(BarKey::repeats);
        let mut due = false;
        if press.on && repeats {
            press.next -= dt;
            due = press.next <= 0.;
            if due {
                // A slow frame does not make up for the ones that were missed.
                press.next = REPEAT_MS;
                press.repeated = true;
            }
        }
        let sent = if due {
            self.send(key, ctx)
        } else {
            EventResponse::IGNORED
        };
        EventResponse {
            request_tick: repeats,
            ..sent
        }
    }
    fn high(ctx: &UiContext<'_>) -> f32 {
        if ctx.compact {
            ctx.theme.control_heights.touch + ctx.theme.spacing.s1
        } else {
            0.
        }
    }
}

impl<W: Widget> Widget for KeyBar<W> {
    fn id(&self) -> WidgetId {
        self.child.id()
    }
    fn wants_tick(&self) -> bool {
        self.press.is_some() || self.child.wants_tick()
    }
    fn measure(&self, c: Constraints, ctx: &UiContext<'_>) -> Size {
        let high = Self::high(ctx);
        let inner = Constraints {
            min_height: (c.min_height - high).max(0.),
            max_height: (c.max_height - high).max(0.),
            ..c
        };
        let child = self.child.measure(inner, ctx);
        c.constrain(Size::new(child.width, child.height + high))
    }
    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        let high = Self::high(ctx).min(r.height);
        let above = Rect::new(r.x, r.y, r.width, r.height - high);
        self.bar = Rect::new(r.x, above.bottom(), r.width, high);
        let mut all = vec![self.child.layout(above, ctx)];
        self.places.clear();
        if high > 0. {
            let (t, safe) = (ctx.theme, safe_area());
            let (s, p) = (t.spacing, &t.palette);
            // What stands at the edge of the window keeps clear of its round corners.
            let start = s.s2 + (safe.left - r.x).max(0.);
            let mut x = start;
            let mut widths = Vec::with_capacity(self.keys.len());
            for key in &self.keys {
                let words = font::measure_text(&key.shown, t.type_scale.copy, FontWeight::Medium);
                let w = (words.width.ceil() + s.s2 * 2.).max(t.control_heights.touch);
                widths.push((x, w));
                x += w + s.touch_gap;
            }
            let end = x - s.touch_gap + s.s2 + safe.right;
            self.limit = (end - r.width).max(0.);
            self.offset = self.offset.min(self.limit);
            let y = self.bar.y + s.s1;
            let mut row = LayoutNode::new(
                self.child.id().derived(1),
                "KeyBar",
                WidgetRole::Container,
                self.bar,
            )
            .with_clip_policy(ClipPolicy::ScrollViewport)
            .with_semantics(Semantics::new(AccessRole::Toolbar).named("Keys"));
            for (key, (x, w)) in self.keys.iter().zip(widths) {
                let place = Rect::new(r.x + x - self.offset, y, w, high - s.s1);
                self.places.push(place);
                let held = match key.does {
                    Does::Ctrl => Some(self.ctrl != Held::Up),
                    Does::Alt => Some(self.alt != Held::Up),
                    _ => None,
                };
                let mut button = Semantics::new(AccessRole::Button).named(key.name.as_str());
                if let Some(held) = held {
                    button = button.pressed(held);
                }
                row.children.push(
                    LayoutNode::new(key.id, "Key", WidgetRole::Control, place)
                        .with_semantics(button)
                        .with_contrast(p.text, p.surface_control, false),
                );
            }
            all.push(row);
        }
        LayoutNode::new(self.id(), "KeyBarArea", WidgetRole::Container, r).with_children(all)
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        self.child.paint(c, ctx);
        if self.bar.is_empty() {
            return;
        }
        let t = ctx.theme;
        let (s, p) = (t.spacing, &t.palette);
        c.push_clip(self.bar);
        c.fill_rect(self.bar, p.surface);
        let line = Rect::new(self.bar.x, self.bar.y, self.bar.width, t.border_width());
        c.fill_rect(line, p.border_subtle);
        let round = CornerRadii::all(t.radii.sm);
        for (i, (key, place)) in self.keys.iter().zip(&self.places).enumerate() {
            let held = match key.does {
                Does::Ctrl => self.ctrl,
                Does::Alt => self.alt,
                _ => Held::Up,
            };
            let cap = place.inset(Insets::symmetric(0., s.s1));
            let down = self.press.is_some_and(|p| p.key == i && p.on);
            let (fill, ink) = match held {
                _ if down => (p.press, p.text),
                Held::Up => (p.surface_control, p.text),
                _ => (p.selected, p.text),
            };
            c.fill_rounded_rect(cap, round, fill);
            let (weight, edge) = if held == Held::Up {
                (t.border_width(), p.control_border(false))
            } else {
                (t.input_border_width(), p.text)
            };
            c.stroke_rounded_rect(cap, round, weight, edge);
            if let Some(icon) = key.icon {
                let (d, at) = (s.s4, cap.center());
                let r = Rect::new(at.x - d * 0.5, at.y - d * 0.5, d, d);
                symbol(c, r, icon, ink, ctx);
            } else {
                let size = t.type_scale.copy;
                line_label(c, cap, &key.shown, size, FontWeight::Medium, ink, true);
            }
            if held == Held::Down {
                // It stays down, which a line says without a color.
                let w = cap.width * 0.5;
                let y = cap.bottom() - s.s1;
                let bar = Rect::new(cap.center().x - w * 0.5, y, w, s.s0_5);
                c.fill_rect(bar, p.text);
            }
        }
        c.pop_clip();
    }
    fn ime_cursor_rect(&self, ctx: &UiContext<'_>) -> Option<Rect> {
        self.child.ime_cursor_rect(ctx)
    }
    fn handle_accessibility_action(
        &mut self,
        target: WidgetId,
        action: &AccessAction,
        ctx: &UiContext<'_>,
    ) -> EventResponse {
        match self.keys.iter().position(|k| k.id == target) {
            Some(i) if matches!(action, AccessAction::Press) => self.send(i, ctx),
            Some(_) => EventResponse::IGNORED,
            None => self.child.handle_accessibility_action(target, action, ctx),
        }
    }
    fn handle_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        let held = self.modifiers() != Modifiers::default();
        let typing = ctx.is_focused(self.child.id());
        let response = match e {
            Event::Tick { dt_ms } => {
                let own = self.tick(*dt_ms, ctx);
                return own.merge(self.child.handle_event(e, ctx));
            }
            Event::Touch { phase, pos, .. } if !self.bar.is_empty() => {
                self.finger(*phase, *pos, ctx)
            }
            Event::PointerDown {
                pos,
                button: MouseButton::Left,
                ..
            } if self.bar.contains_half_open(*pos) => return self.down(*pos),
            Event::PointerMove(pos) if self.press.is_some() => return self.moved(*pos),
            Event::PointerUp { .. } if self.press.is_some() => return self.up(ctx),
            Event::Scroll { pos, delta_x, .. } if self.bar.contains_half_open(*pos) => {
                return self.scroll(*delta_x);
            }
            Event::FocusLost => {
                self.press = None;
                self.spend();
                EventResponse::IGNORED
            }
            Event::TextInput(text) | Event::Ime(ImeEvent::Commit { text, .. })
                if held && typing =>
            {
                return self.write(text, ctx);
            }
            Event::KeyDown {
                key,
                modifiers,
                keypad,
            } if held && typing => {
                let own = self.modifiers();
                self.spend();
                let e = Event::KeyDown {
                    key: *key,
                    modifiers: Modifiers {
                        ctrl: modifiers.ctrl || own.ctrl,
                        alt: modifiers.alt || own.alt,
                        ..*modifiers
                    },
                    keypad: *keypad,
                };
                return EventResponse::HANDLED_REPAINT.merge(self.child.handle_event(&e, ctx));
            }
            _ => EventResponse::IGNORED,
        };
        if response.handled {
            return response;
        }
        if e.pointer_position()
            .is_some_and(|p| self.bar.contains_half_open(p))
            && !matches!(e, Event::PointerMove(_))
        {
            return response;
        }
        response.merge(self.child.handle_event(e, ctx))
    }
}
