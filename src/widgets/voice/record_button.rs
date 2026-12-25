//! A round button to record or talk with.
use super::{clock, level, spoken};
use crate::{
    AccessAction, AccessRole, Canvas, Constraints, CornerRadii, Event, EventResponse, FontWeight,
    Key, LayoutNode, LivePoliteness, MouseButton, Point, Rect, Semantics, Size, UiContext, Widget,
    WidgetId, WidgetRole, font,
    input::CursorIcon,
    overlay::is_visible,
    widgets::{IconName, data_viz::arc, draw_icon, label},
};
use std::{collections::VecDeque, f32::consts::TAU, time::Duration};

/// How a [`RecordButton`] starts and stops.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum RecordMode {
    /// A short press starts, another one stops. Held longer, it records until it is let go.
    #[default]
    Either,
    /// Press to start and press again to stop.
    Toggle,
    /// It records only while it is held.
    Hold,
}

/// What happened to a [`RecordButton`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RecordEvent {
    /// Open the microphone now.
    Started,
    /// Keep the recording. It took this long.
    Stopped(Duration),
    /// Throw the recording away.
    Cancelled,
}

/// Held for longer than this, a press is meant to end with the release.
const HOLD_MS: f32 = 350.;
/// How far to the side a held press has to be drawn to throw the recording away.
const AWAY: f32 = 72.;

/// A round button that records: tap it, or hold it and let go.
///
/// While it records, a ring follows the loudness given with [`Self::set_level`] and the time
/// counts beneath. Drawn aside while held, or with Escape, the recording is thrown away. With
/// [`Self::with_limit`] a second ring fills until the recording stops by itself.
///
/// The button opens no microphone. It tells you when to, with [`Self::take_event`].
///
/// ```
/// use rusty_gui::{RecordButton, RecordEvent};
/// use std::time::Duration;
/// let mut button = RecordButton::new().with_limit(Duration::from_secs(120));
/// button.set_level(0.4); // from every block of the microphone
/// while let Some(event) = button.take_event() {
///     match event {
///         RecordEvent::Started => { /* open the microphone */ }
///         RecordEvent::Stopped(length) => println!("{length:?} recorded"),
///         RecordEvent::Cancelled => { /* throw it away */ }
///     }
/// }
/// ```
#[derive(Debug)]
pub struct RecordButton {
    id: WidgetId,
    bounds: Rect,
    label: String,
    mode: RecordMode,
    limit: Option<Duration>,
    disabled: bool,
    caption: bool,
    recording: bool,
    /// Whether a key or the pointer holds it, for how long, and whether this press started it.
    held: Option<Held>,
    /// Drawn far enough aside to throw the recording away.
    away: bool,
    ms: f64,
    level: f32,
    shown: f32,
    hovered: bool,
    /// From the round button to the square one, and back.
    morph: f32,
    pulse: f32,
    motion: bool,
    visible: bool,
    events: VecDeque<RecordEvent>,
}
#[derive(Debug, Clone, Copy)]
struct Held {
    ms: f32,
    started: bool,
    from: Option<Point>,
}
impl Default for RecordButton {
    fn default() -> Self {
        Self::new()
    }
}
impl RecordButton {
    /// A button that takes a tap as well as a long press.
    #[must_use]
    pub fn new() -> Self {
        Self {
            id: WidgetId::next(),
            bounds: Rect::ZERO,
            label: "Record".into(),
            mode: RecordMode::Either,
            limit: None,
            disabled: false,
            caption: true,
            recording: false,
            held: None,
            away: false,
            ms: 0.,
            level: 0.,
            shown: 0.,
            hovered: false,
            morph: 0.,
            pulse: 0.,
            motion: true,
            visible: true,
            events: VecDeque::new(),
        }
    }
    /// Chooses how it starts and stops.
    #[must_use]
    pub fn with_mode(mut self, mode: RecordMode) -> Self {
        self.mode = mode;
        self
    }
    /// Names it for a screen reader, "Record" unless you say otherwise.
    #[must_use]
    pub fn with_label(mut self, label: impl Into<String>) -> Self {
        self.label = label.into();
        self
    }
    /// Stops by itself after this time, and shows how much is left.
    #[must_use]
    pub fn with_limit(mut self, limit: Duration) -> Self {
        self.limit = (!limit.is_zero()).then_some(limit);
        self
    }
    /// Shows or hides the time and the hint beneath the button.
    #[must_use]
    pub fn with_caption(mut self, caption: bool) -> Self {
        self.caption = caption;
        self
    }
    /// Feeds how loud the microphone is, `0.0..=1.0`.
    pub fn set_level(&mut self, now: f32) {
        self.level = level(now);
    }
    /// Turns it off, for example while no microphone is there. A recording is thrown away.
    pub fn set_disabled(&mut self, disabled: bool) {
        self.disabled = disabled;
        if disabled {
            self.cancel();
        }
    }
    /// Whether it records.
    #[must_use]
    pub fn is_recording(&self) -> bool {
        self.recording
    }
    /// How long it has been recording.
    #[must_use]
    pub fn elapsed(&self) -> Duration {
        Duration::from_secs_f64(self.ms / 1000.)
    }
    /// The next thing that happened.
    pub fn take_event(&mut self) -> Option<RecordEvent> {
        self.events.pop_front()
    }
    /// Starts to record, as a press would.
    pub fn start(&mut self) {
        if !self.recording && !self.disabled {
            self.recording = true;
            (self.ms, self.shown, self.level) = (0., 0., 0.);
            self.away = false;
            self.events.push_back(RecordEvent::Started);
        }
    }
    /// Stops and keeps the recording.
    pub fn stop(&mut self) {
        if std::mem::take(&mut self.recording) {
            self.held = None;
            self.away = false;
            self.events.push_back(RecordEvent::Stopped(self.elapsed()));
        }
    }
    /// Stops and throws the recording away.
    pub fn cancel(&mut self) {
        self.held = None;
        self.away = false;
        if std::mem::take(&mut self.recording) {
            self.events.push_back(RecordEvent::Cancelled);
        }
    }
    fn press(&mut self, from: Option<Point>) {
        if self.held.is_some() {
            return;
        }
        let started = !self.recording;
        self.held = Some(Held {
            ms: 0.,
            started,
            from,
        });
        self.away = false;
        self.start();
    }
    fn release(&mut self) {
        let Some(held) = self.held.take() else {
            return;
        };
        if self.away {
            self.cancel();
            return;
        }
        let stops = match self.mode {
            RecordMode::Toggle => !held.started,
            RecordMode::Hold => true,
            RecordMode::Either => !held.started || held.ms >= HOLD_MS,
        };
        if stops {
            self.stop();
        }
    }
    /// Whether letting go ends the recording that runs.
    fn is_holding(&self) -> bool {
        self.held.is_some_and(|h| match self.mode {
            RecordMode::Toggle => false,
            RecordMode::Hold => true,
            RecordMode::Either => h.started && h.ms >= HOLD_MS,
        })
    }
    fn is_active(&self) -> bool {
        let moving = self.motion && (self.shown > 0. || self.morph != f32::from(self.recording));
        // The time counts, seen or not: the limit has to hold.
        self.recording || (self.visible && moving)
    }
    fn hint(&self) -> &'static str {
        if self.disabled {
            "Not available"
        } else if self.away {
            "Let go to discard"
        } else if self.is_holding() {
            "Let go to stop"
        } else if self.recording {
            "Tap to stop"
        } else {
            match self.mode {
                RecordMode::Either => "Tap or hold",
                RecordMode::Toggle => "Tap to record",
                RecordMode::Hold => "Hold to record",
            }
        }
    }
    /// The button, inside the rings around it.
    fn disc(&self, ctx: &UiContext<'_>) -> Rect {
        let d = Self::core(ctx);
        let room = Self::ring(ctx);
        let x = self.bounds.center().x - d * 0.5;
        Rect::new(x, self.bounds.y + room, d, d)
    }
    fn core(ctx: &UiContext<'_>) -> f32 {
        ctx.theme.spacing.s8 * if ctx.compact { 2.25 } else { 1.75 }
    }
    fn ring(ctx: &UiContext<'_>) -> f32 {
        ctx.theme.spacing.s4
    }
    fn words(&self, ctx: &UiContext<'_>) -> (f32, f32) {
        let t = ctx.theme;
        (
            font::line_height(t.type_scale.copy),
            font::line_height(t.type_scale.meta),
        )
    }
}
impl Widget for RecordButton {
    fn id(&self) -> WidgetId {
        self.id
    }
    fn wants_tick(&self) -> bool {
        self.is_active()
    }
    fn measure(&self, c: Constraints, ctx: &UiContext<'_>) -> Size {
        let t = ctx.theme;
        let d = Self::core(ctx) + 2. * Self::ring(ctx);
        if !self.caption {
            return c.constrain(Size::new(d, d));
        }
        let hint = ["Let go to discard", "Hold to record"]
            .map(|w| font::measure_text(w, t.type_scale.meta, FontWeight::Regular).width)
            .into_iter()
            .fold(d, f32::max);
        let (time, line) = self.words(ctx);
        c.constrain(Size::new(hint.ceil(), d + t.spacing.s1 + time + line))
    }
    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        self.bounds = r;
        self.visible = is_visible(r);
        self.motion = !ctx.theme.motion.reduced;
        let p = &ctx.theme.palette;
        let name = if self.recording {
            "Stop recording"
        } else {
            self.label.as_str()
        };
        let mut semantics = Semantics::new(AccessRole::Button)
            .named(name)
            .disabled(self.disabled)
            .pressed(self.recording);
        if self.recording {
            semantics = semantics.with_text_value(spoken(self.elapsed()));
        }
        // Start and end are read out, the seconds are not.
        let state = LayoutNode::new(
            self.id.derived(1),
            "RecordState",
            WidgetRole::Text,
            Rect::new(r.x, self.disc(ctx).bottom(), r.width, 0.),
        )
        .with_semantics(
            Semantics::new(AccessRole::Status)
                .named(if self.recording {
                    "Recording"
                } else {
                    "Not recording"
                })
                .live(LivePoliteness::Polite),
        );
        LayoutNode::new(self.id, "RecordButton", WidgetRole::Control, r)
            .with_interactive(!self.disabled)
            .with_contrast(p.text, p.surface, false)
            .with_semantics(semantics)
            .with_children(vec![state])
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        let (p, s) = (&t.palette, t.spacing);
        let disc = self.disc(ctx);
        let center = disc.center();
        let r = disc.width * 0.5;
        let on = if self.motion {
            crate::Easing::EaseInOutCubic.sample(self.morph)
        } else {
            f32::from(self.recording)
        };
        let live = if self.away { p.muted } else { p.danger };
        if self.recording {
            // The voice pushes a soft ring out of the button.
            let loud = if self.motion { self.shown } else { self.level };
            let beat = if self.motion {
                0.5 - 0.5 * (TAU * self.pulse).cos()
            } else {
                0.
            };
            let room = Self::ring(ctx) - s.s1;
            for (k, a) in [(1., 0.16), (0.55, 0.22)] {
                let grow = s.s0_5 + (room - s.s0_5) * k * (0.12 * beat + 0.88 * loud);
                c.fill_circle(center, r + grow, live.with_alpha(a));
            }
        }
        let ground = if self.disabled {
            p.surface_sunken
        } else {
            p.surface_control
        };
        c.fill_circle(center, r, ground);
        let round = CornerRadii::all(r);
        c.stroke_rounded_rect(
            disc,
            round,
            t.border_width(),
            p.control_border(self.hovered),
        );
        if self.recording {
            if let Some(limit) = self.limit {
                let done = (self.ms / (limit.as_secs_f64() * 1000.)).min(1.) as f32;
                arc(c, disc, t.focus_width * 1.5, 0., done, live);
            }
        }
        // A red dot becomes a square, the sign every recorder uses.
        let small = r * 0.62;
        let side = r * (1.24 - 0.46 * on);
        let mark = Rect::new(center.x - side * 0.5, center.y - side * 0.5, side, side);
        let round = small + (t.radii.xs - small) * on;
        let ink = if self.disabled { p.border_strong } else { live };
        c.fill_rounded_rect(mark, CornerRadii::all(round.min(side * 0.5)), ink);
        if !self.recording && on < 1. {
            let d = r * 0.68;
            let place = Rect::new(center.x - d * 0.5, center.y - d * 0.5, d, d);
            let on_red = crate::widgets::agent::kit::ink_on(ink, t).with_alpha(1. - on);
            draw_icon(c, place, IconName::Microphone, t.focus_width, on_red);
        }
        if !self.disabled {
            if self.held.is_some() {
                c.fill_circle(center, r, p.text.with_alpha(0.10));
            } else if self.hovered {
                c.fill_circle(center, r, p.text.with_alpha(0.05));
            }
        }
        if ctx.is_focus_visible(self.id) {
            c.draw_focus_ring(
                disc,
                CornerRadii::all(r),
                t.focus_width,
                t.focus_offset,
                p.focus,
            );
        }
        if !self.caption {
            return;
        }
        let (time, line) = self.words(ctx);
        let top = disc.bottom() + Self::ring(ctx) + s.s1;
        let row = Rect::new(self.bounds.x, top, self.bounds.width, time);
        let ink = if self.recording { p.text } else { p.muted };
        let words = clock(self.elapsed());
        label(c, row, &words, t.type_scale.copy, ink, true);
        let row = Rect::new(self.bounds.x, top + time, self.bounds.width, line);
        crate::widgets::line_label(
            c,
            row,
            self.hint(),
            t.type_scale.meta,
            FontWeight::Regular,
            p.muted,
            true,
        );
    }
    fn handle_accessibility_action(
        &mut self,
        target: WidgetId,
        action: &AccessAction,
        ctx: &UiContext<'_>,
    ) -> EventResponse {
        // Nobody can hold a key through a screen reader: a press starts and stops.
        if target == self.id && matches!(action, AccessAction::Press) && !self.disabled {
            if self.recording {
                self.stop();
            } else {
                self.start();
            }
            return EventResponse {
                request_tick: true,
                ..EventResponse::HANDLED_REPAINT
            };
        }
        crate::widget::keyboard_action(self, target, action, ctx)
    }
    fn handle_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        self.motion = !ctx.theme.motion.reduced;
        let mut r = self.input(e, ctx);
        r.request_tick |= self.is_active();
        r
    }
}
impl RecordButton {
    fn input(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        if self.disabled {
            return EventResponse::IGNORED;
        }
        let disc = self.disc(ctx);
        let over = |p: Point| {
            let c = disc.center();
            (p.x - c.x).hypot(p.y - c.y) <= disc.width * 0.5
        };
        match e {
            Event::Tick { dt_ms } if dt_ms.is_finite() && *dt_ms > 0. => self.tick(*dt_ms, ctx),
            Event::PointerMove(pos) => {
                let (hovered, away) = (self.hovered, self.away);
                self.hovered = over(*pos);
                if let Some(from) = self.held.and_then(|h| h.from) {
                    self.away = self.is_holding() && (pos.x - from.x).abs() > AWAY;
                }
                EventResponse {
                    handled: self.held.is_some(),
                    needs_repaint: (hovered, away) != (self.hovered, self.away),
                    cursor: self.hovered.then_some(CursorIcon::Pointer),
                    ..EventResponse::IGNORED
                }
            }
            Event::PointerDown {
                pos,
                button: MouseButton::Left,
                ..
            } => {
                if !over(*pos) {
                    let focused = ctx.is_focused(self.id);
                    return EventResponse {
                        release_focus: focused,
                        needs_repaint: focused,
                        ..EventResponse::IGNORED
                    };
                }
                self.hovered = true;
                self.press(Some(*pos));
                EventResponse {
                    request_focus: true,
                    ..EventResponse::HANDLED_REPAINT
                }
            }
            Event::PointerUp {
                button: MouseButton::Left,
                ..
            } if self.held.is_some_and(|h| h.from.is_some()) => {
                self.release();
                EventResponse::HANDLED_REPAINT
            }
            Event::KeyDown {
                key: Key::Character(' ') | Key::Enter,
                ..
            } if ctx.is_focused(self.id) => {
                self.press(None);
                EventResponse::HANDLED_REPAINT
            }
            Event::KeyUp {
                key: Key::Character(' ') | Key::Enter,
                ..
            } if self.held.is_some_and(|h| h.from.is_none()) => {
                self.release();
                EventResponse::HANDLED_REPAINT
            }
            Event::KeyDown {
                key: Key::Escape, ..
            } if self.recording && ctx.is_focused(self.id) => {
                self.cancel();
                EventResponse::HANDLED_REPAINT
            }
            Event::FocusLost => {
                // The release may never arrive. What was held ends; what was tapped goes on.
                let holding = self.is_holding();
                self.held = None;
                self.hovered = false;
                self.away = false;
                if holding {
                    self.stop();
                }
                EventResponse {
                    needs_repaint: true,
                    ..EventResponse::IGNORED
                }
            }
            _ => EventResponse::IGNORED,
        }
    }
    fn tick(&mut self, dt: f32, ctx: &UiContext<'_>) -> EventResponse {
        let m = &ctx.theme.motion;
        let mut changed = false;
        if let Some(held) = &mut self.held {
            let before = held.ms;
            held.ms += dt;
            changed |= before < HOLD_MS && held.ms >= HOLD_MS;
        }
        if self.recording {
            let second = self.ms as u64 / 1000;
            self.ms += f64::from(dt);
            changed |= second != self.ms as u64 / 1000;
            let limit = self.limit.map(|l| l.as_secs_f64() * 1000.);
            if let Some(limit) = limit.filter(|l| self.ms >= *l) {
                self.ms = limit;
                self.stop();
                changed = true;
            }
        }
        if self.motion {
            let to = if self.recording { self.level } else { 0. };
            let share = if to > self.shown { 0.35 } else { 1.1 };
            self.shown += (to - self.shown) * (1. - (-dt / (m.fast_ms.max(1.) * share)).exp());
            if (to - self.shown).abs() < 0.003 {
                self.shown = to;
            }
            let step = dt / m.normal_ms.max(1.);
            let to = f32::from(self.recording);
            self.morph = if to > self.morph {
                (self.morph + step).min(to)
            } else {
                (self.morph - step).max(to)
            };
            self.pulse = (self.pulse + dt / 1600.).fract();
            changed = true;
        }
        EventResponse {
            needs_repaint: changed && self.visible,
            ..EventResponse::IGNORED
        }
    }
}
