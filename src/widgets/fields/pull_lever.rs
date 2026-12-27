//! A lever that acts when it is pulled all the way.
use super::path_slider::draw_way;
use crate::widgets::{Control, line_label};
use crate::{
    AccessAction, AccessRole, Canvas, Color, Constraints, CornerRadii, Event, EventResponse,
    FontWeight, Key, LayoutNode, MouseButton, Point, Rect, Semantics, Size, Theme, TouchPhase,
    UiContext, Widget, WidgetId, WidgetRole, font,
    input::CursorIcon,
    platform::{Haptic, haptic},
};

/// How far the arm leans to each side, in radians from straight up.
const LEAN: f32 = 1.05;
/// Pulled this far it acts.
pub(crate) const END: f32 = 0.985;
/// A held key pulls the lever in this many milliseconds.
pub(crate) const KEY_MS: f32 = 800.;

/// Where the parts of a lever are in a rectangle. Shared by the widget and the cards with one.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct LeverPlace {
    pivot: Point,
    arm: f32,
    grip: f32,
}
impl LeverPlace {
    /// As large as `r` allows, standing on its lower edge.
    pub fn new(r: Rect, t: &Theme) -> Self {
        let grip = (r.height * 0.14).clamp(t.spacing.s2, t.spacing.s4);
        let foot = grip * 0.9;
        let arm = (r.height - grip * 1.3 - foot).min((r.width * 0.5 - grip * 1.3) / LEAN.sin());
        Self {
            pivot: Point::new(r.center().x, r.bottom() - foot),
            arm: arm.max(1.),
            grip,
        }
    }
    fn on(&self, far: f32, pull: f32) -> Point {
        let (sin, cos) = (LEAN * (pull * 2. - 1.)).sin_cos();
        Point::new(
            self.pivot.x + sin * self.arm * far,
            self.pivot.y - cos * self.arm * far,
        )
    }
    /// The middle of the grip.
    pub fn grip(&self, pull: f32) -> Point {
        self.on(1., pull)
    }
    /// How far a pointer would have pulled the lever.
    pub fn pull(&self, p: Point) -> f32 {
        let lean = (p.x - self.pivot.x).atan2(self.pivot.y - p.y);
        ((lean / LEAN + 1.) * 0.5).clamp(-0.5, 1.5)
    }
    /// Whether a pointer takes the grip. `room` is the least size of a target.
    pub fn takes(&self, p: Point, pull: f32, room: f32) -> bool {
        let at = self.grip(pull);
        (p.x - at.x).hypot(p.y - at.y) <= (room * 0.5).max(self.grip * 1.4)
    }
    /// The base, the way of the grip with its end, the arm and the grip.
    pub fn paint(&self, c: &mut Canvas<'_>, pull: f32, look: LeverLook, t: &Theme) {
        let p = &t.palette;
        let way = |from: f32, to: f32| -> Vec<Point> {
            (0..=32)
                .map(|i| self.on(1., from + (to - from) * i as f32 / 32.))
                .collect()
        };
        let edge = t.border_width();
        let wide = self.grip * 0.9;
        draw_way(c, &way(0., 1.), wide, p.border.with_alpha(look.seen));
        draw_way(c, &way(0., 1.), wide - edge * 2., p.surface_sunken);
        if pull > 0.004 {
            let tone = p.surface_sunken.mix(look.tone, 0.55);
            draw_way(c, &way(0., pull), wide - edge * 2., tone);
        }
        // Arrows on the way that is left, and a ring where it acts.
        let ink = if look.usable { p.muted } else { p.border };
        for i in 1..4 {
            let k = i as f32 * 0.25 - 0.04;
            if k > pull + 0.12 {
                let (a, b) = (self.on(1., k), self.on(1., k + 0.03));
                let (dx, dy) = (b.x - a.x, b.y - a.y);
                let long = dx.hypot(dy).max(1e-3);
                let (dx, dy) = (dx / long * wide * 0.2, dy / long * wide * 0.2);
                for side in [-1., 1.] {
                    let back = Point::new(a.x - dx - dy * side, a.y - dy + dx * side);
                    let tip = Point::new(a.x + dx, a.y + dy);
                    c.draw_line(back, tip, t.input_border_width(), ink);
                }
            }
        }
        let end = self.on(1., 1.);
        c.fill_circle(end, self.grip * 1.18, look.tone.with_alpha(look.seen));
        let inner = self.grip * 1.18 - t.focus_width;
        c.fill_circle(end, inner, p.surface.with_alpha(look.seen));
        let grip = self.on(1., pull);
        // The base stands in front of the arm.
        let steel = |k: f32| p.neutral_scale.step(6).mix(p.neutral_scale.step(11), k);
        let (dx, dy) = (
            (grip.x - self.pivot.x) / self.arm,
            (grip.y - self.pivot.y) / self.arm,
        );
        let side = |o: Point, half: f32| {
            [
                Point::new(o.x - dy * half, o.y + dx * half),
                Point::new(o.x + dy * half, o.y - dx * half),
            ]
        };
        let (low, high) = (self.grip * 0.34, self.grip * 0.22);
        let [a, b] = side(self.pivot, low);
        let [d, e] = side(grip, high);
        c.fill_polygon(&[a, b, e, d], steel(0.35));
        c.draw_line(a, d, edge, steel(0.8));
        let foot = Rect::new(
            self.pivot.x - self.grip * 1.9,
            self.pivot.y - self.grip * 0.15,
            self.grip * 3.8,
            self.grip * 1.05,
        );
        let round = CornerRadii::all((self.grip * 0.4).min(t.radii.md));
        c.fill_circle(self.pivot, self.grip * 0.95, steel(0.12));
        c.fill_rounded_rect(foot, round, steel(0.12));
        c.fill_circle(self.pivot, self.grip * 0.42, steel(0.7));
        c.fill_circle(self.pivot, self.grip * 0.2, steel(0.));
        for x in [-1.45, 1.45] {
            let at = Point::new(self.pivot.x + x * self.grip, foot.center().y);
            c.fill_circle(at, (self.grip * 0.13).max(1.), steel(0.7));
        }
        // The grip, with light from above.
        let ball = Rect::new(
            grip.x - self.grip,
            grip.y - self.grip,
            self.grip * 2.,
            self.grip * 2.,
        );
        let round = CornerRadii::all(self.grip);
        if look.usable {
            c.draw_elevation_shadow(ball, round, 1 + u8::from(look.held), t.mode);
        }
        let tone = if look.usable { look.tone } else { p.muted };
        let (dark, white) = if t.mode == crate::theme::ThemeMode::Dark {
            (p.neutral_scale.step(1), p.neutral_scale.step(12))
        } else {
            (p.neutral_scale.step(12), p.neutral_scale.step(1))
        };
        c.fill_circle(grip, self.grip, tone.mix(dark, 0.26));
        c.fill_circle(
            Point::new(grip.x, grip.y - self.grip * 0.08),
            self.grip * 0.86,
            tone,
        );
        let light = Point::new(grip.x - self.grip * 0.3, grip.y - self.grip * 0.38);
        c.fill_circle(light, self.grip * 0.24, tone.mix(white, 0.6));
        if look.hover || look.held {
            c.stroke_rounded_rect(ball, round, t.focus_width, p.text);
        }
        if look.focus {
            c.draw_focus_ring(ball, round, t.focus_width, t.focus_offset, p.focus);
        }
    }
}
/// How a lever looks at the moment.
#[derive(Clone, Copy, Debug)]
pub(crate) struct LeverLook {
    pub tone: Color,
    pub usable: bool,
    pub hover: bool,
    pub held: bool,
    pub focus: bool,
    /// How much of it shows, from 0 to 1.
    pub seen: f32,
}

/// Asks for a decision that nobody makes by accident: publish, erase, open the gate.
///
/// The grip has to be pulled to the ring at the other end. Whoever lets go before is back at the
/// beginning and nothing happened, so no question comes after it. With the keyboard, Enter or
/// Space is held until it is through. A screen reader finds a button.
///
/// The lever stays down until you call [`set_thrown`](Self::set_thrown), for instance when the
/// work is done.
///
/// ```
/// use rusty_gui::PullLever;
/// let mut lever = PullLever::new("Publish the catalog")
///     .with_hint("Pull it all the way")
///     .with_done("Published");
///
/// // After an event or a tick:
/// if lever.take_pulled() {
///     println!("send it");
/// }
/// ```
#[derive(Debug)]
pub struct PullLever {
    control: Control,
    label: String,
    hint: String,
    done: String,
    danger: bool,
    pull: f32,
    /// Where the pointer took the grip, beside where the grip was.
    held: Option<f32>,
    finger: Option<u64>,
    /// Held down by a key.
    key: bool,
    /// That key has done its work and is still down.
    spent: bool,
    thrown: bool,
    pulled: bool,
    place: LeverPlace,
}
impl PullLever {
    /// A lever that does what `label` says.
    #[must_use]
    pub fn new(label: impl Into<String>) -> Self {
        Self {
            control: Control::new(),
            label: label.into(),
            hint: String::new(),
            done: String::new(),
            danger: false,
            pull: 0.,
            held: None,
            finger: None,
            key: false,
            spent: false,
            thrown: false,
            pulled: false,
            place: LeverPlace::default(),
        }
    }
    /// What to do, below the label.
    #[must_use]
    pub fn with_hint(mut self, hint: impl Into<String>) -> Self {
        self.hint = hint.into();
        self
    }
    /// What it says once it was pulled.
    #[must_use]
    pub fn with_done(mut self, done: impl Into<String>) -> Self {
        self.done = done.into();
        self
    }
    /// Whether it does something that cannot be taken back.
    #[must_use]
    pub fn with_danger(mut self, danger: bool) -> Self {
        self.danger = danger;
        self
    }
    /// Whether it is down, or up again and ready for the next time.
    #[must_use]
    pub fn with_thrown(mut self, thrown: bool) -> Self {
        self.set_thrown(thrown);
        self.pull = f32::from(thrown);
        self
    }
    /// The same later. Up again it goes back by itself.
    pub fn set_thrown(&mut self, thrown: bool) {
        self.thrown = thrown;
        self.let_go();
    }
    /// Whether it was pulled and stays down.
    #[must_use]
    pub fn is_thrown(&self) -> bool {
        self.thrown
    }
    /// How far it is pulled, from 0 to 1.
    #[must_use]
    pub fn pull(&self) -> f32 {
        self.pull
    }
    /// Whether it was pulled all the way since the last call.
    pub fn take_pulled(&mut self) -> bool {
        std::mem::take(&mut self.pulled)
    }
    control_accessors!();

    fn let_go(&mut self) {
        self.held = None;
        self.finger = None;
        self.key = false;
        self.control.pressed = false;
    }
    fn act(&mut self) {
        self.let_go();
        self.pull = 1.;
        self.thrown = true;
        self.pulled = true;
        haptic(Haptic::Success);
    }
    fn goal(&self) -> f32 {
        f32::from(self.thrown)
    }
    fn moves(&self) -> bool {
        self.key || (self.held.is_none() && self.pull != self.goal())
    }
    fn drag(&mut self, p: Point) {
        if let Some(off) = self.held {
            self.pull = (self.place.pull(p) - off).clamp(0., 1.);
            if self.pull >= END {
                self.act();
            }
        }
    }
    fn take(&mut self, p: Point, ctx: &UiContext<'_>) -> bool {
        let room = ctx.control_height();
        let can = !self.thrown && self.place.takes(p, self.pull, room);
        if can {
            self.held = Some(self.place.pull(p) - self.pull);
            self.control.pressed = true;
            haptic(Haptic::Pickup);
        }
        can
    }
    fn said(&self) -> &str {
        if self.thrown && !self.done.is_empty() {
            &self.done
        } else {
            &self.hint
        }
    }
    fn words(&self, t: &Theme) -> [f32; 2] {
        let line = |size: f32, words: &str| {
            if words.is_empty() {
                0.
            } else {
                font::line_height(size)
            }
        };
        let hint = if self.done.is_empty() {
            &self.hint
        } else {
            &self.done
        };
        let a = t.type_scale;
        [line(a.copy_lg, &self.label), line(a.copy, hint)]
    }
}
impl Widget for PullLever {
    fn id(&self) -> WidgetId {
        self.control.id
    }
    fn measure(&self, c: Constraints, ctx: &UiContext<'_>) -> Size {
        let (t, s) = (ctx.theme, ctx.theme.spacing);
        let [name, hint] = self.words(t);
        let a = t.type_scale;
        let wide = |words: &str, size: f32| {
            font::measure_text(words, size, FontWeight::SemiBold)
                .width
                .ceil()
                + s.s2
        };
        let words = wide(&self.label, a.copy_lg)
            .max(wide(&self.hint, a.copy))
            .max(wide(&self.done, a.copy));
        c.constrain(Size::new(
            words.max(s.s8 * 6.),
            s.s8 * 3.5 + s.s2 + name + hint,
        ))
    }
    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        let p = &ctx.theme.palette;
        self.control.bounds = r;
        let [name, hint] = self.words(ctx.theme);
        let high = (r.height - name - hint - ctx.theme.spacing.s2).max(1.);
        self.place = LeverPlace::new(Rect::new(r.x, r.y, r.width, high), ctx.theme);
        let on = !self.is_disabled();
        let says = Semantics::new(AccessRole::Button)
            .named(&self.label)
            .pressed(self.thrown)
            .disabled(!on);
        let mut said = Vec::new();
        if !self.said().is_empty() {
            let line = Rect::new(r.x, r.bottom() - hint, r.width, hint);
            let id = self.id().derived(0);
            said.push(LayoutNode::new(id, self.said(), WidgetRole::Text, line));
        }
        let (at, half) = (self.place.grip(self.pull), ctx.control_height() * 0.5);
        LayoutNode::new(self.id(), &self.label, WidgetRole::Control, r)
            .with_interactive(on)
            .with_grip(Rect::new(at.x - half, at.y - half, half * 2., half * 2.))
            .with_contrast(p.muted, p.surface, false)
            .with_semantics(says)
            .with_children(said)
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let (t, r) = (ctx.theme, self.control.bounds);
        let (p, a) = (&t.palette, t.type_scale);
        let on = !self.is_disabled();
        let tone = if self.danger { p.danger } else { p.accent };
        let look = LeverLook {
            tone,
            usable: on,
            hover: self.is_hovered(),
            held: self.held.is_some() || self.key,
            focus: ctx.is_focus_visible(self.id()),
            seen: 1.,
        };
        self.place.paint(c, self.pull, look, t);
        let [name, hint] = self.words(t);
        let ink = if on { p.text } else { p.muted };
        let line = Rect::new(r.x, r.bottom() - name - hint, r.width, name);
        line_label(
            c,
            line,
            &self.label,
            a.copy_lg,
            FontWeight::SemiBold,
            ink,
            true,
        );
        let line = Rect::new(r.x, r.bottom() - hint, r.width, hint);
        line_label(
            c,
            line,
            self.said(),
            a.copy,
            FontWeight::Regular,
            p.muted,
            true,
        );
    }
    fn wants_tick(&self) -> bool {
        self.moves()
    }
    fn handle_accessibility_action(
        &mut self,
        target: WidgetId,
        action: &AccessAction,
        _: &UiContext<'_>,
    ) -> EventResponse {
        if target != self.id() || self.is_disabled() {
            return EventResponse::IGNORED;
        }
        match action {
            AccessAction::Press if !self.thrown => {
                self.act();
                EventResponse::HANDLED_REPAINT
            }
            AccessAction::Focus => EventResponse {
                request_focus: true,
                ..EventResponse::HANDLED_REPAINT
            },
            _ => EventResponse::IGNORED,
        }
    }
    fn handle_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        if self.is_disabled() {
            self.let_go();
        }
        let mut response = if self.is_disabled() {
            EventResponse::IGNORED
        } else {
            self.touch(e, ctx)
        };
        if let Event::Tick { dt_ms } = e {
            let before = self.pull;
            if self.key {
                self.pull = (self.pull + dt_ms.max(0.) / KEY_MS).min(1.);
                if self.pull >= END {
                    self.act();
                    self.spent = true;
                }
            } else if self.held.is_none() && self.pull != self.goal() {
                if ctx.theme.motion.reduced {
                    self.pull = self.goal();
                } else {
                    let gone = 1. - (-dt_ms.max(0.) / 60.).exp();
                    self.pull += (self.goal() - self.pull) * gone;
                    if (self.pull - self.goal()).abs() < 0.004 {
                        self.pull = self.goal();
                    }
                }
            }
            response.needs_repaint |= self.pull != before;
        }
        response.request_tick |= self.moves();
        response
    }
}
impl PullLever {
    fn touch(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        const REPAINT: EventResponse = EventResponse::HANDLED_REPAINT;
        let taken = EventResponse {
            request_focus: true,
            ..REPAINT
        };
        match *e {
            Event::KeyDown {
                key: Key::Enter | Key::Character(' '),
                ..
            } if ctx.is_focused(self.id()) => {
                // A key that stays down repeats itself.
                self.key |= !self.spent && !self.thrown;
                REPAINT
            }
            Event::KeyUp {
                key: Key::Enter | Key::Character(' '),
                ..
            } if self.key || self.spent => {
                self.key = false;
                self.spent = false;
                REPAINT
            }
            Event::KeyDown {
                key: Key::Escape, ..
            } if self.held.is_some() || self.key => {
                self.let_go();
                REPAINT
            }
            Event::FocusLost => {
                self.let_go();
                self.spent = false;
                EventResponse {
                    needs_repaint: true,
                    ..EventResponse::IGNORED
                }
            }
            Event::PointerDown {
                pos,
                button: MouseButton::Left,
                ..
            } => {
                if self.take(pos, ctx) {
                    return taken;
                }
                let inside = self.control.bounds.contains_half_open(pos);
                let focused = ctx.is_focused(self.id());
                EventResponse {
                    release_focus: focused && !inside,
                    needs_repaint: focused && !inside,
                    ..EventResponse::IGNORED
                }
            }
            // A finger on the grip pulls the lever instead of the page.
            Event::Touch {
                id,
                phase: TouchPhase::Started,
                pos,
            } if self.finger.is_none() && self.take(pos, ctx) => {
                self.finger = Some(id);
                taken
            }
            Event::Touch { id, phase, pos } if self.finger == Some(id) => {
                match phase {
                    TouchPhase::Started | TouchPhase::Moved => self.drag(pos),
                    TouchPhase::Ended | TouchPhase::Cancelled => self.let_go(),
                }
                REPAINT
            }
            Event::PointerMove(pos) if self.held.is_some() => {
                self.drag(pos);
                REPAINT
            }
            Event::PointerMove(pos) => {
                let room = ctx.control_height();
                let over = !self.thrown
                    && self.control.bounds.contains_half_open(pos)
                    && self.place.takes(pos, self.pull, room);
                let changed = over != std::mem::replace(&mut self.control.hovered, over);
                EventResponse {
                    needs_repaint: changed,
                    cursor: over.then_some(CursorIcon::Pointer),
                    ..EventResponse::IGNORED
                }
            }
            Event::PointerUp {
                button: MouseButton::Left,
                ..
            } if self.held.is_some() => {
                self.let_go();
                REPAINT
            }
            _ => EventResponse::IGNORED,
        }
    }
}
