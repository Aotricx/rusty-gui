//! A lock from close up: the bolt crosses the gap into the frame of the door, or it does not.
use super::home_parts::{
    Act, BUTTON, Controls, Deed, PICTURE, Sign, Story, Told, Wants, band, card_access,
    card_methods, draw_sign, ink_on, light, paper, sign_disc, text, tick, warm, well,
};
use super::{GlanceCard, GlanceSize, GlanceState};
use crate::{AccessAction, font, prelude::*, theme_presets::data_color};
use std::f32::consts::TAU;

/// What a lock reported.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum LockState {
    /// The bolt is out.
    #[default]
    Locked,
    /// The bolt is in.
    Unlocked,
    /// It was asked to lock, and has not reported yet.
    Locking,
    /// It was asked to unlock, and has not reported yet.
    Unlocking,
    /// The bolt is stuck half way.
    Jammed,
}

/// What a person wants from a lock.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LockChange {
    /// Lock the door.
    Lock,
    /// Unlock the door. Comes after a deliberate hold.
    Unlock,
}

/// Something that happened at the door.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LockEntry {
    /// The minute of the day.
    pub minute: u16,
    /// What happened, such as "Ada unlocked".
    pub text: String,
}
impl LockEntry {
    /// Something that happened, and when.
    pub fn new(minute: u16, text: impl Into<String>) -> Self {
        Self {
            minute: minute.min(1439),
            text: text.into(),
        }
    }
}

/// The words on a [`DoorLock`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LockWords {
    /// One for each [`LockState`], in its order.
    pub states: [String; 5],
    /// The door stands open.
    pub open: String,
    /// Stands before the time since which it is like that.
    pub since: String,
    /// Names of the button: to lock, and to unlock.
    pub button: [String; 2],
    /// Says how to unlock.
    pub hold: String,
    /// Says to a screen reader, after the first press, how to unlock.
    pub again: String,
}
impl Default for LockWords {
    fn default() -> Self {
        Self {
            states: ["Locked", "Unlocked", "Locking…", "Unlocking…", "Jammed"].map(Into::into),
            open: "Open".into(),
            since: "Since".into(),
            button: ["Lock", "Unlock"].map(Into::into),
            hold: "Hold to unlock".into(),
            again: "Press again to unlock".into(),
        }
    }
}

/// A door lock in three sizes, seen from close up.
///
/// One press locks. To unlock, a person holds the button for a moment, with the pointer, a finger
/// or a key, so that nothing in a pocket opens the door. A screen reader presses twice.
///
/// The card says what was asked for with [`Self::take_change`] and then waits. It shows a new
/// state only after your app has reported it with [`Self::set_lock`].
///
/// ```
/// use rusty_gui::{DoorLock, LockState};
/// let mut door = DoorLock::new("Front door", LockState::Locked).with_since(22 * 60 + 42);
/// door.set_lock(LockState::Unlocked);
/// assert_eq!(door.lock(), LockState::Unlocked);
/// ```
#[derive(Debug)]
pub struct DoorLock {
    id: WidgetId,
    card: GlanceCard,
    controls: Controls,
    name: String,
    lock: LockState,
    open: bool,
    since: Option<u16>,
    log: Vec<LockEntry>,
    words: LockWords,
    hold_ms: f32,
    /// How much of the hold is done.
    held: f32,
    /// Milliseconds for which the way to unlock is still explained.
    hint: f32,
    /// A screen reader has pressed once.
    armed: bool,
    change: Option<LockChange>,
    /// How far the bolt is out.
    bolt: Animated<f32>,
    gap: Animated<f32>,
    spin: f32,
    lively: bool,
    shown: bool,
    places: Story,
}
impl DoorLock {
    /// A lock and what it reported last.
    pub fn new(name: impl Into<String>, lock: LockState) -> Self {
        let still = || Animated::new(0., Pace::Slow, Easing::EaseInOutCubic);
        Self {
            id: WidgetId::next(),
            card: GlanceCard::new(),
            controls: Controls::default(),
            name: name.into(),
            lock,
            open: false,
            since: None,
            log: Vec::new(),
            words: LockWords::default(),
            hold_ms: 900.,
            held: 0.,
            hint: 0.,
            armed: false,
            change: None,
            bolt: still(),
            gap: still(),
            spin: 0.,
            lively: true,
            shown: false,
            places: Story::default(),
        }
    }
    /// Whether the door stands open, for a lock that knows.
    #[must_use]
    pub fn with_open(mut self, open: bool) -> Self {
        self.open = open;
        self
    }
    /// The minute of the day since which it is like that.
    #[must_use]
    pub fn with_since(mut self, minute: u16) -> Self {
        self.set_since(Some(minute));
        self
    }
    /// What happened last, the newest first. Large has room for two.
    #[must_use]
    pub fn with_log(mut self, log: impl IntoIterator<Item = LockEntry>) -> Self {
        self.set_log(log);
        self
    }
    /// How long a person holds to unlock, in milliseconds. It is 900 without this, and at least
    /// 300, which a touch by accident does not reach.
    #[must_use]
    pub fn with_hold(mut self, ms: f32) -> Self {
        if ms.is_finite() {
            self.hold_ms = ms.max(300.);
        }
        self
    }
    /// Other words.
    #[must_use]
    pub fn with_words(mut self, words: LockWords) -> Self {
        self.words = words;
        self
    }
    /// What the lock reported last, or what it was asked for since.
    #[must_use]
    pub fn lock(&self) -> LockState {
        self.lock
    }
    /// Sets what the lock reports.
    pub fn set_lock(&mut self, lock: LockState) {
        if lock != self.lock {
            self.lock = lock;
            self.controls.let_go();
            self.held = 0.;
            self.hint = 0.;
            self.armed = false;
        }
    }
    /// Says whether the door stands open.
    pub fn set_open(&mut self, open: bool) {
        self.open = open;
    }
    /// Sets the minute of the day since which it is like that.
    pub fn set_since(&mut self, minute: Option<u16>) {
        self.since = minute.map(|m| m.min(1439));
    }
    /// Replaces what happened last, the newest first.
    pub fn set_log(&mut self, log: impl IntoIterator<Item = LockEntry>) {
        self.log = log.into_iter().take(2).collect();
    }
    /// What a person asked for since the last call.
    pub fn take_change(&mut self) -> Option<LockChange> {
        self.change.take()
    }
    card_methods!();

    /// Whether the next deed is to unlock.
    fn unlocks(&self) -> bool {
        matches!(
            self.lock,
            LockState::Locked | LockState::Unlocking | LockState::Jammed
        )
    }
    fn is_busy(&self) -> bool {
        matches!(self.lock, LockState::Locking | LockState::Unlocking)
    }
    fn ask(&mut self, change: LockChange) {
        self.set_lock(match change {
            LockChange::Lock => LockState::Locking,
            LockChange::Unlock => LockState::Unlocking,
        });
        self.change = Some(change);
    }
    fn act(&mut self, act: Act) {
        match act {
            Act::Press(_) if !self.unlocks() => self.ask(LockChange::Lock),
            // Only a screen reader presses here. Everyone else holds.
            Act::Press(_) if self.armed => self.ask(LockChange::Unlock),
            Act::Press(_) => {
                self.armed = true;
                self.hint = HINT;
            }
            // Let go too early: say how it works.
            Act::Drop(_) if self.unlocks() => self.hint = HINT,
            _ => {}
        }
    }
    fn aims(&self) -> (f32, f32) {
        let bolt = match self.lock {
            LockState::Locked | LockState::Unlocking => 1.,
            LockState::Unlocked | LockState::Locking => 0.,
            LockState::Jammed => 0.45,
        };
        (bolt, f32::from(self.open))
    }
    fn status(&self) -> &str {
        if !self.card.state().has_value() {
            "–"
        } else if self.open {
            &self.words.open
        } else {
            &self.words.states[self.lock as usize]
        }
    }
    fn since(&self) -> Option<String> {
        let minute = self.since.filter(|_| !self.is_busy())?;
        let time = crate::locale::current().minutes(minute);
        Some(format!("{} {time}", self.words.since))
    }
    /// How to unlock, right after somebody tried.
    fn hint(&self) -> Option<&str> {
        (self.hint > 0.).then_some(if self.armed {
            &self.words.again
        } else {
            &self.words.hold
        })
    }
    /// Everything on the card in one sentence.
    fn summary(&self) -> String {
        let mut out = self.name.clone();
        let state = self.card.state();
        if state.has_value() {
            out += &format!(", {}", self.status());
            if let Some(since) = self.since() {
                out += &format!(", {since}");
            }
        }
        if let Some(words) = state.words() {
            out += &format!(", {words}");
        }
        crate::untrusted::display_text(&out).into_owned()
    }
    /// Green while the bolt is out, amber while it is in, red when it is stuck.
    fn color(&self, bolt: f32, t: &Theme) -> Color {
        let color = if self.lock == LockState::Jammed {
            warm(t, 1.)
        } else {
            warm(t, 0.2).mix(data_color(t, 5), bolt)
        };
        self.card.state().tint(color, t)
    }

    fn arrange(&mut self, r: Rect, ctx: &UiContext<'_>) {
        let wants = Wants {
            bar: ctx.control_height(),
            beside: None,
            small_button: true,
        };
        let p = Story::arrange(&mut self.card, r, ctx, wants);
        self.places = p;
        let can = self.usable() && !self.is_busy() && !(self.open && !self.unlocks());
        let unlocks = self.unlocks();
        let deed = if unlocks { Deed::Hold } else { Deed::Press };
        let name = if self.armed {
            &self.words.again
        } else {
            &self.words.button[usize::from(unlocks)]
        };
        let place = if p.bar.is_empty() {
            let room = ((ctx.control_height() - p.button.height) * 0.5).max(0.);
            p.button.inflate(room)
        } else {
            p.bar
        };
        self.controls.start();
        self.controls.add(BUTTON, place, name, deed, can);
    }

    fn paint_scene(&self, c: &mut Canvas<'_>, r: Rect, t: &Theme) {
        let n = &t.palette.neutral_scale;
        let dark = t.mode == ThemeMode::Dark;
        let state = self.card.state();
        let known = state.has_value();
        let (bolt, open) = if t.motion.reduced {
            self.aims()
        } else {
            (self.bolt.value(), self.gap.value())
        };
        let color = self.color(bolt, t);
        let u = r.height;
        let small = self.card.size() == GlanceSize::Small;
        // Painted wood on the left, the frame on the right, and the gap between them.
        let wood = n.step(if dark { 4 } else { 11 }).mix(cool_paint(t), 0.4);
        let wood = state.tint(wood, t);
        let edge = r.x + r.width * 0.7 - open * u * 0.17;
        let gap = u * (0.055 + open * 0.31);
        let frame_x = edge + gap;
        let frame = n.step(if dark { 8 } else { 2 });
        c.fill_rect(r, n.step(if dark { 1 } else { 12 }));
        if open > 0.01 {
            // Daylight comes in through the open door.
            // Less of it in the dark, where it would dazzle.
            let dim = if dark { 0.24 } else { 0. };
            let see = |color: Color| state.tint(color.mix(n.step(1), dim), t).with_alpha(open);
            let slit = Rect::new(edge, r.y, gap, r.height);
            c.push_clip(slit);
            c.fill_rect(slit, see(warm(t, 0.05).mix(paper(t), 0.55)));
            let sun = Point::new(frame_x - gap * 0.4, r.y + u * 0.36);
            let high = see(warm(t, 0.).mix(paper(t), 0.86));
            light(c, slit, 0., sun, Point::new(u * 0.5, u * 0.5), high, open);
            // A hill, a nearer one, and the path to the door.
            let green = data_color(t, 5);
            let hill = |x: f32, y: f32, size: f32| Point::new(edge + gap * x, r.y + u * (y + size));
            c.fill_circle(hill(0.9, 0.62, 0.7), u * 0.7, see(green.mix(paper(t), 0.5)));
            c.fill_circle(
                hill(0.1, 0.72, 0.6),
                u * 0.6,
                see(green.mix(paper(t), 0.12)),
            );
            c.pop_clip();
        }
        c.fill_rect(Rect::new(r.x, r.y, edge - r.x, r.height), wood);
        let shade = wood.mix(n.step(if dark { 1 } else { 12 }), 0.4);
        let shine = wood.mix(paper(t), if dark { 0.1 } else { 0.16 });
        // Boards.
        let board = u * 0.52;
        let mut x = edge - u * 0.86;
        while x > r.x {
            c.fill_rect(Rect::new(x, r.y, u * 0.012, r.height), shade);
            c.fill_rect(Rect::new(x + u * 0.012, r.y, u * 0.008, r.height), shine);
            x -= board;
        }
        c.fill_rect(Rect::new(edge - u * 0.014, r.y, u * 0.014, r.height), shine);
        c.fill_rect(
            Rect::new(frame_x, r.y, r.right() - frame_x, r.height),
            frame,
        );
        let step = frame_x + u * 0.36;
        if step + u * 0.15 < r.right() {
            let wall = n.step(if dark { 6 } else { 4 });
            c.fill_rect(Rect::new(step, r.y, r.right() - step, r.height), wall);
            c.fill_rect(
                Rect::new(step, r.y, u * 0.014, r.height),
                n.step(if dark { 4 } else { 6 }),
            );
        }
        c.fill_rect(
            Rect::new(frame_x, r.y, u * 0.014, r.height),
            frame.mix(paper(t), 0.4),
        );

        // The plate in the frame, with the hole for the bolt.
        let o = Point::new(edge - u * 0.42, r.y + u * if small { 0.5 } else { 0.42 });
        let door = Rect::new(r.x, r.y, edge - r.x, r.height);
        let radius = u * if small { 0.29 } else { 0.27 };
        if known {
            let reach = radius * 2.1;
            let bright = if dark { 0.5 } else { 0.62 };
            light(c, door, 0., o, Point::new(reach, reach), color, bright);
        }
        let thick = u * 0.15;
        let steel = n.step(if dark { 10 } else { 7 });
        let plate = Rect::new(frame_x, o.y - thick * 1.25, u * 0.24, thick * 2.5);
        let round = |v: f32| CornerRadii::all(u * v);
        c.fill_rounded_rect(plate, round(0.02), steel.mix(frame, 0.35));
        let hole = Rect::new(frame_x, o.y - thick * 0.62, u * 0.17, thick * 1.24);
        c.fill_rounded_rect(hole, round(0.014), n.step(if dark { 1 } else { 12 }));
        // The bolt comes out of the door.
        let far = (gap + u * 0.14) * bolt;
        if far > 0.5 && known {
            let rod = Rect::new(edge, o.y - thick * 0.5, far, thick);
            c.fill_rounded_rect(rod, round(0.018), steel.mix(paper(t), 0.35));
            let edge_light = Rect::new(
                rod.x,
                rod.y + thick * 0.14,
                rod.width - u * 0.02,
                thick * 0.16,
            );
            c.fill_rounded_rect(edge_light, round(0.01), paper(t).with_alpha(0.55));
            let tip = Rect::new(rod.right() - u * 0.05, rod.y, u * 0.05, thick);
            c.fill_rounded_rect(tip, round(0.018), color);
        }
        // The lock.
        let metal = n.step(if dark { 3 } else { 1 });
        let steel = n.step(if dark { 11 } else { 1 });
        let ring = u * 0.036;
        c.fill_circle(Point::new(o.x, o.y + u * 0.018), radius + ring, shade);
        c.fill_circle(o, radius + ring, metal);
        c.fill_circle(
            o,
            radius - ring * 0.2,
            metal.mix(n.step(if dark { 1 } else { 8 }), 0.14),
        );
        c.fill_circle(o, radius - ring * 0.9, metal);
        let track = metal.mix(color, if known { 0.3 } else { 0. });
        band(c, o, radius, ring, [0., 1.], track);
        if self.is_busy() && known {
            let turn = self.spin;
            band(c, o, radius, ring, [turn, turn + 0.28], color);
        } else if known {
            band(c, o, radius, ring, [0., 1.], color);
        }
        // While it is held, the color of the open door comes around.
        if self.held > 0. {
            band(c, o, radius, ring * 1.5, [0., self.held], self.color(0., t));
        }
        // The knob lies across when the bolt is out, and stands when it is in.
        let turn = 0.25 * bolt - self.held * 0.035;
        let (sin, cos) = (TAU * turn).sin_cos();
        let (long, half) = (radius * 0.6, radius * 0.17);
        let place = |x: f32, y: f32| Point::new(o.x + x * cos - y * sin, o.y + x * sin + y * cos);
        let below = metal.mix(n.step(if dark { 1 } else { 9 }), 0.3);
        let drop = u * 0.014;
        let bar = |c: &mut Canvas<'_>, dy: f32, wide: f32, color: Color| {
            let (a, b) = (place(0., -long + wide), place(0., long - wide));
            c.draw_line(
                Point::new(a.x, a.y + dy),
                Point::new(b.x, b.y + dy),
                wide * 2.,
                color,
            );
        };
        bar(c, drop, half, below);
        bar(
            c,
            0.,
            half,
            metal.mix(paper(t), if dark { 0.85 } else { 0.7 }),
        );
        bar(
            c,
            0.,
            half * 0.94,
            metal.mix(
                n.step(if dark { 11 } else { 5 }),
                if dark { 0.8 } else { 0.4 },
            ),
        );
        let mark = place(0., -long + half);
        let mark_color = match (known, dark) {
            (true, false) => color,
            (true, true) => color.mix(n.step(1), 0.45),
            _ => below,
        };
        c.fill_circle(mark, half * 0.42, mark_color);
        // The handle, where there is room for it.
        if !small {
            let rose = Point::new(o.x, r.y + u * 0.85);
            let to = Point::new(o.x - u * 0.4, rose.y);
            c.fill_circle(Point::new(rose.x, rose.y + drop), u * 0.075, shade);
            c.draw_line(
                Point::new(rose.x, rose.y + drop * 1.4),
                Point::new(to.x, to.y + drop * 1.4),
                u * 0.062,
                shade,
            );
            c.fill_circle(
                rose,
                u * 0.075,
                steel.mix(n.step(if dark { 1 } else { 8 }), 0.2),
            );
            c.draw_line(rose, to, u * 0.062, steel);
        }
    }

    fn paint_log(&self, c: &mut Canvas<'_>, t: &Theme, seen: f32) {
        let (r, a) = (self.places.facts, t.type_scale);
        if r.is_empty() || !self.card.state().has_value() {
            return;
        }
        let locale = crate::locale::current();
        let high = r.height * 0.5;
        let times: Vec<_> = self.log.iter().map(|e| locale.minutes(e.minute)).collect();
        let font = (a.copy, FontWeight::Regular);
        let width = |s: &String| font::measure_text(s, font.0, font.1).width.ceil();
        let wide = times.iter().map(width).fold(0., f32::max) + t.spacing.s3;
        for (i, (entry, time)) in self.log.iter().zip(&times).enumerate() {
            let row = Rect::new(r.x, r.y + high * i as f32, r.width, high);
            text(c, t, row, time, font, t.palette.muted.with_alpha(seen), 0.);
            let rest = Rect::new(row.x + wide, row.y, row.width - wide, high);
            text(
                c,
                t,
                rest,
                &entry.text,
                font,
                t.palette.text.with_alpha(seen),
                0.,
            );
        }
    }
    /// The button of Large. It fills up while it is held.
    fn paint_bar(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>, seen: f32) {
        let r = self.places.bar;
        if r.is_empty() {
            return;
        }
        let t = ctx.theme;
        let (p, s) = (&t.palette, t.spacing);
        let look = self.controls.look(self.id, BUTTON, ctx);
        let can = self.controls.enabled(BUTTON);
        let unlocks = self.unlocks();
        let round = CornerRadii::all(t.radii.control().max(t.radii.lg).min(r.height * 0.5));
        let soft = p.surface.mix(self.color(1., t), 0.3);
        let ground = match (can, unlocks) {
            (true, false) => soft,
            _ => well(t),
        };
        let ground = if look.hover && self.held <= 0. && can {
            ground.mix(p.text, 0.06)
        } else {
            ground
        };
        c.fill_rounded_rect(r, round, ground.with_alpha(seen));
        if self.held > 0. {
            let fill = p.surface.mix(self.color(0., t), 0.5);
            c.push_clip(Rect::new(r.x, r.y, r.width * self.held, r.height));
            c.fill_rounded_rect(r, round, fill.with_alpha(seen));
            c.pop_clip();
        }
        if look.focus {
            c.draw_focus_ring(r, round, t.focus_width, t.focus_offset, p.focus);
        }
        let words = match (self.is_busy(), unlocks) {
            (true, _) => self.words.states[self.lock as usize].as_str(),
            (_, true) => self.hint().unwrap_or(&self.words.hold),
            _ => &self.words.button[0],
        };
        let ink = if can { ink_on(ground, t) } else { p.muted };
        let ink = ink.with_alpha(seen);
        let font = (t.type_scale.copy, FontWeight::Medium);
        let width = font::measure_text(words, font.0, font.1).width.ceil() + 1.;
        let before = s.s4 + s.s1_5;
        let left = r.center().x - (before + width) * 0.5;
        // The sign shows what the button does.
        let sign = if unlocks { Sign::LockOpen } else { Sign::Lock };
        let place = Rect::new(left, r.center().y - s.s2, s.s4, s.s4);
        draw_sign(c, place, sign, t.input_border_width(), ink);
        let place = Rect::new(left + before, r.y, width, r.height);
        text(c, t, place, words, font, ink, 0.);
    }
    fn paint_disc(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        if self.places.button.is_empty() {
            return;
        }
        let t = ctx.theme;
        let r = self.card.drawn(BUTTON);
        let look = self.controls.look(self.id, BUTTON, ctx);
        let can = self.controls.enabled(BUTTON);
        let unlocks = self.unlocks();
        let sign = if unlocks { Sign::Lock } else { Sign::LockOpen };
        let tone = (can && self.card.state().has_value()).then(|| self.color(self.bolt.value(), t));
        sign_disc(c, r, look, tone, can, t, |c, r, ink| {
            draw_sign(c, r, sign, t.input_border_width() * 1.1, ink);
        });
        if self.held > 0. {
            let (o, wide) = (r.center(), t.spacing.s1);
            let radius = r.height * 0.5 + wide;
            let color = self.color(0., t);
            band(
                c,
                o,
                radius,
                wide,
                [0., 1.],
                t.palette.surface.mix(color, 0.3),
            );
            band(c, o, radius, wide, [0., self.held], color);
        }
    }
}
/// The paint of the door: a deep blue green.
fn cool_paint(t: &Theme) -> Color {
    super::home_parts::cool(t, 0.75)
}
/// Milliseconds for which the card says how to unlock.
const HINT: f32 = 2600.;

impl Widget for DoorLock {
    fn id(&self) -> WidgetId {
        self.id
    }
    fn measure(&self, c: Constraints, _: &UiContext<'_>) -> Size {
        self.card.measure(c)
    }
    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        if !std::mem::replace(&mut self.shown, true) {
            let (bolt, gap) = self.aims();
            self.bolt.snap_to(bolt);
            self.gap.snap_to(gap);
        }
        self.lively = !ctx.theme.motion.reduced;
        self.arrange(r, ctx);
        let p = &ctx.theme.palette;
        let name = self.summary();
        LayoutNode::new(self.id, &name, WidgetRole::Surface, r)
            .with_semantics(Semantics::new(AccessRole::Group).named(&name))
            .with_contrast(p.muted, p.surface, false)
            .with_children(self.controls.nodes())
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        let seen = self.seen(t);
        self.card.paint_card(c, t);
        c.push_clip(self.card.open_area(c.current_clip(), t));
        let picture = self.card.drawn(PICTURE);
        self.card
            .paint_picture(c, picture, None, t, |c, r| self.paint_scene(c, r, t));
        let since = self.since();
        let hint = self.hint().map(str::to_owned);
        let status = self.status().to_owned();
        let told = Told {
            name: self.name.clone(),
            value: status.clone(),
            short: hint.clone().unwrap_or_else(|| self.name.clone()),
            more: hint.or_else(|| since.clone()).unwrap_or_default(),
            detail: match since {
                Some(since) => format!("{status}  ·  {since}"),
                None => status,
            },
        };
        self.places.paint(c, &self.card, &told, t, seen);
        self.paint_log(c, t, seen);
        self.paint_bar(c, ctx, seen);
        self.paint_disc(c, ctx);
        c.pop_clip();
    }
    fn wants_tick(&self) -> bool {
        let busy = self.is_busy() && self.lively && self.card.state().is_live();
        self.moves() || busy || self.hint > 0.
    }
    fn tick_interval_ms(&self) -> Option<f32> {
        (!self.moves() && !self.is_busy() && self.hint > 0.).then_some(200.)
    }
    fn handle_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        let (mut response, act) = self.controls.event(self.id, e, ctx);
        if let Some(act) = act {
            self.act(act);
        }
        if matches!(e, Event::FocusLost) && self.armed {
            self.armed = false;
            self.hint = 0.;
        }
        let motion = &ctx.theme.motion;
        self.lively = !motion.reduced;
        let holds = self.controls.holding().is_some();
        if let Event::Tick { dt_ms } = e {
            let dt = dt_ms.max(0.);
            response.needs_repaint |= self.card.advance(*dt_ms, motion);
            if holds {
                self.held = (self.held + dt / self.hold_ms).min(1.);
                response.needs_repaint = true;
                if self.held >= 1. {
                    self.ask(LockChange::Unlock);
                }
            } else if self.held > 0. {
                // It runs back faster than it came.
                self.held = (self.held - dt / 220.).max(0.);
                response.needs_repaint = true;
            }
            if self.hint > 0. {
                self.hint = (self.hint - dt).max(0.);
                if self.hint <= 0. {
                    self.armed = false;
                    response.needs_repaint = true;
                }
            }
            if self.is_busy() && self.lively {
                self.spin = (self.spin + dt / 1100.).fract();
                response.needs_repaint = true;
            }
        }
        let (bolt, gap) = self.aims();
        response = response
            .merge(tick(&mut self.bolt, bolt, e, ctx.theme))
            .merge(tick(&mut self.gap, gap, e, ctx.theme));
        response.request_tick |= self.wants_tick();
        response
    }
    card_access!();
}
impl DoorLock {
    /// Whether something is on its way to its place.
    fn moves(&self) -> bool {
        let (bolt, gap) = self.aims();
        self.card.is_moving()
            || self.controls.holding().is_some()
            || self.held > 0.
            || self.bolt.value() != bolt
            || self.gap.value() != gap
    }
}
