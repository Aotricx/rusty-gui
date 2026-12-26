//! Portable touch gesture recognizer.
//!
//! [`GestureRecognizer`] turns raw contacts ([`Event::Touch`]) into the events the rest of the
//! toolkit already understands, so existing widgets work unchanged under touch:
//!
//! | Contact pattern | Output |
//! |---|---|
//! | quick tap | `PointerDown` + `PointerUp` (left button) |
//! | second / third tap nearby | `PointerDown`, `MultiClick { count }`, `PointerUp` |
//! | hold in place past [`GestureConfig::long_press`] | [`Event::LongPress`] (claimable; the host falls back to `ContextMenu`) |
//! | moving on after a long press | `PointerMove`, then `PointerUp`: it carries what was taken |
//! | one-finger drag past the slop | [`Event::Scroll`] deltas, then inertial scroll after release |
//! | two-finger pinch / twist | [`Event::Magnify`] / [`Event::Rotate`] |
//!
//! For a host of your own. The windows of this crate, `HeadlessHost` and
//! [`ApplicationHost`](crate::runtime::ApplicationHost) recognize fingers themselves and also keep a
//! tap with the control that the finger came down on: give them [`Event::Touch`] and nothing else.
//!
//! The recognizer is a pure state machine over caller-supplied [`Instant`]s, so tests drive it
//! with a [`FakeClock`](crate::runtime::FakeClock) timeline and hosts decide when to call
//! [`GestureRecognizer::tick`] (see [`GestureRecognizer::needs_tick`]).
//!
//! A tap is resolved on release, so the synthesized press arrives with the release rather than
//! at first contact: a finger that turns out to be a pan or long press must never click.
//! Inertia is calm and bounce-free: an exponential decay with no overshoot, disabled entirely
//! under reduced motion.

use crate::event::{Event, Modifiers, MouseButton, TouchPhase};
use crate::geometry::Point;
use crate::runtime::Instant;
use std::collections::VecDeque;
use std::time::Duration;

/// Tunable recognition thresholds.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GestureConfig {
    /// Movement (logical px) a contact may drift before it stops being a tap / long press.
    pub slop: f32,
    /// Hold time that turns a stationary contact into a long press.
    pub long_press: Duration,
    /// Maximum gap between taps of a multi-tap.
    pub double_tap: Duration,
    /// Maximum distance between taps of a multi-tap.
    pub double_tap_slop: f32,
    /// Whether released pans keep scrolling with inertia (turn off for reduced motion).
    pub momentum: bool,
    /// Minimum release speed (px/s) that starts inertia.
    pub min_fling: f32,
    /// Speed (px/s) below which inertia stops.
    pub stop_speed: f32,
    /// Time constant of the exponential inertia decay.
    pub decay: Duration,
    /// Trailing window used to estimate release velocity.
    pub velocity_window: Duration,
}

impl GestureConfig {
    /// Thresholds for desktop (`compact = false`) or touch-first compact layouts, where
    /// fingers are less precise and tolerances grow.
    #[must_use]
    pub fn new(compact: bool) -> Self {
        Self {
            slop: if compact { 16. } else { 10. },
            long_press: Duration::from_millis(500),
            double_tap: Duration::from_millis(300),
            double_tap_slop: if compact { 44. } else { 24. },
            momentum: true,
            min_fling: 120.,
            stop_speed: 24.,
            decay: Duration::from_millis(300),
            velocity_window: Duration::from_millis(100),
        }
    }
}

impl Default for GestureConfig {
    fn default() -> Self {
        Self::new(false)
    }
}

#[derive(Debug, Clone, Copy)]
struct Contact {
    id: u64,
    start: Point,
    pos: Point,
    since: Instant,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Mode {
    Idle,
    /// One finger down, undecided between tap / long press / pan.
    Pending,
    Panning,
    LongPressed,
    /// A held finger that moves: it carries what the long press took hold of.
    Dragging,
    /// Two fingers pinching / rotating.
    Multi,
    /// Gesture ended while fingers remain; wait for all to lift.
    Settling,
}

#[derive(Debug, Clone, Copy)]
struct Momentum {
    pos: Point,
    vx: f32,
    vy: f32,
    last: Instant,
}

#[derive(Debug, Clone, Copy)]
struct Tap {
    at: Instant,
    pos: Point,
    count: u8,
}

/// Stateful recognizer; tuned by [`GestureConfig`].
#[derive(Debug)]
pub struct GestureRecognizer {
    config: GestureConfig,
    reduced_motion: bool,
    contacts: Vec<Contact>,
    mode: Mode,
    suppress_tap: bool,
    samples: VecDeque<(Instant, Point)>,
    last_tap: Option<Tap>,
    momentum: Option<Momentum>,
    pinch: Option<(f32, f32)>,
}

impl Default for GestureRecognizer {
    fn default() -> Self {
        Self::new(GestureConfig::default())
    }
}

fn dist(a: Point, b: Point) -> f32 {
    (a.x - b.x).hypot(a.y - b.y)
}

fn wrap_angle(mut a: f32) -> f32 {
    use std::f32::consts::{PI, TAU};
    while a > PI {
        a -= TAU;
    }
    while a < -PI {
        a += TAU;
    }
    a
}

fn scroll(pos: Point, delta_x: f32, delta_y: f32) -> Event {
    Event::Scroll {
        pos,
        delta_x,
        delta_y,
        modifiers: Modifiers::default(),
    }
}

impl GestureRecognizer {
    /// Creates a recognizer with `config`.
    #[must_use]
    pub fn new(config: GestureConfig) -> Self {
        Self {
            config,
            reduced_motion: false,
            contacts: Vec::new(),
            mode: Mode::Idle,
            suppress_tap: false,
            samples: VecDeque::new(),
            last_tap: None,
            momentum: None,
            pinch: None,
        }
    }

    /// Current thresholds.
    #[must_use]
    pub fn config(&self) -> GestureConfig {
        self.config
    }

    /// Replaces the thresholds (e.g. when the compact flag changes). Takes effect for new
    /// contacts; a gesture in flight keeps its recognized state.
    pub fn set_config(&mut self, config: GestureConfig) {
        self.config = config;
    }

    /// Honors `theme.motion.reduced`: when set, released pans stop immediately instead of
    /// coasting, and any running inertia ends.
    pub fn set_reduced_motion(&mut self, reduced: bool) {
        self.reduced_motion = reduced;
        if reduced {
            self.momentum = None;
        }
    }

    /// Whether any contact is down.
    #[must_use]
    pub fn is_touching(&self) -> bool {
        !self.contacts.is_empty()
    }

    /// Whether inertial scrolling is running.
    #[must_use]
    pub fn is_coasting(&self) -> bool {
        self.momentum.is_some()
    }

    /// Whether the host must keep calling [`Self::tick`]: a contact may still become a long
    /// press, or inertia is running. Idle recognizers need no frames.
    #[must_use]
    pub fn needs_tick(&self) -> bool {
        self.mode == Mode::Pending || self.momentum.is_some()
    }

    /// When a stationary contact turns into a long press, if one is pending.
    #[must_use]
    pub fn next_deadline(&self) -> Option<Instant> {
        (self.mode == Mode::Pending)
            .then(|| self.contacts.first())
            .flatten()
            .map(|c| c.since + self.config.long_press)
    }

    /// Abandons every gesture in flight (focus loss, window close).
    pub fn cancel(&mut self) {
        self.contacts.clear();
        self.mode = Mode::Idle;
        self.momentum = None;
        self.samples.clear();
        self.pinch = None;
    }

    /// Feeds one contact transition at `now` and returns the synthesized events in order.
    pub fn touch(&mut self, id: u64, phase: TouchPhase, pos: Point, now: Instant) -> Vec<Event> {
        let mut out = self.tick(now);
        match phase {
            TouchPhase::Started => self.started(id, pos, now),
            TouchPhase::Moved => self.moved(id, pos, now, &mut out),
            TouchPhase::Ended => self.ended(id, pos, now, &mut out),
            TouchPhase::Cancelled => {
                let first = self.contacts.first().is_some_and(|c| c.id == id);
                if self.mode == Mode::Dragging && first {
                    // Let go nowhere: what was carried returns.
                    out.push(Event::PointerUp {
                        pos: Point::new(-1., -1.),
                        button: MouseButton::Left,
                        modifiers: Modifiers::default(),
                    });
                }
                self.contacts.retain(|c| c.id != id);
                self.mode = if self.contacts.is_empty() {
                    Mode::Idle
                } else {
                    Mode::Settling
                };
                self.pinch = None;
            }
        }
        out
    }

    /// Advances time: fires a due long press and steps inertia.
    pub fn tick(&mut self, now: Instant) -> Vec<Event> {
        let mut out = Vec::new();
        if self.mode == Mode::Pending {
            if let Some(c) = self.contacts.first().copied() {
                if now.saturating_duration_since(c.since) >= self.config.long_press {
                    self.mode = Mode::LongPressed;
                    out.push(Event::LongPress { pos: c.pos });
                }
            }
        }
        if let Some(m) = self.momentum {
            let dt = now.saturating_duration_since(m.last).as_secs_f32();
            if dt > 0. {
                let tau = self.config.decay.as_secs_f32().max(f32::EPSILON);
                let decay = (-dt / tau).exp();
                // Exact integral of v0 * e^(-t/tau) over dt: never overshoots.
                let travel = tau * (1. - decay);
                let (dx, dy) = (m.vx * travel, m.vy * travel);
                let (vx, vy) = (m.vx * decay, m.vy * decay);
                if dx != 0. || dy != 0. {
                    out.push(scroll(m.pos, dx, dy));
                }
                self.momentum = (vx.hypot(vy) >= self.config.stop_speed).then_some(Momentum {
                    vx,
                    vy,
                    last: now,
                    ..m
                });
            }
        }
        out
    }

    fn started(&mut self, id: u64, pos: Point, now: Instant) {
        if self.contacts.iter().any(|c| c.id == id) {
            return;
        }
        // Touching a coasting list stops it and must not also click what is underneath.
        let stopped = self.momentum.take().is_some();
        self.contacts.push(Contact {
            id,
            start: pos,
            pos,
            since: now,
        });
        match self.contacts.len() {
            1 => {
                self.mode = Mode::Pending;
                self.suppress_tap = stopped;
                self.samples.clear();
                self.samples.push_back((now, pos));
            }
            // Another finger does not take away what the first one carries.
            2 if self.mode != Mode::Dragging => {
                self.mode = Mode::Multi;
                self.pinch = self.pinch_state();
            }
            _ => {}
        }
    }

    fn pinch_state(&self) -> Option<(f32, f32)> {
        let (a, b) = (self.contacts.first()?, self.contacts.get(1)?);
        Some((
            dist(a.pos, b.pos),
            (b.pos.y - a.pos.y).atan2(b.pos.x - a.pos.x),
        ))
    }

    fn moved(&mut self, id: u64, pos: Point, now: Instant, out: &mut Vec<Event>) {
        let Some(index) = self.contacts.iter().position(|c| c.id == id) else {
            return;
        };
        let previous = self.contacts[index].pos;
        self.contacts[index].pos = pos;
        match self.mode {
            Mode::Pending if index == 0 => {
                let start = self.contacts[0].start;
                if dist(start, pos) > self.config.slop {
                    self.mode = Mode::Panning;
                    out.push(scroll(pos, start.x - pos.x, start.y - pos.y));
                    self.samples.push_back((now, pos));
                }
            }
            Mode::Panning if index == 0 => {
                if pos != previous {
                    out.push(scroll(pos, previous.x - pos.x, previous.y - pos.y));
                }
                self.samples.push_back((now, pos));
                while self.samples.front().is_some_and(|(t, _)| {
                    now.saturating_duration_since(*t) > self.config.velocity_window
                }) {
                    self.samples.pop_front();
                }
            }
            Mode::LongPressed if index == 0 => {
                if dist(self.contacts[0].start, pos) > self.config.slop {
                    self.mode = Mode::Dragging;
                    out.push(Event::PointerMove(pos));
                }
            }
            Mode::Dragging if index == 0 && pos != previous => out.push(Event::PointerMove(pos)),
            Mode::Multi if index < 2 => {
                let (Some((d0, a0)), Some((d1, a1))) = (self.pinch, self.pinch_state()) else {
                    return;
                };
                let center = Point::new(
                    (self.contacts[0].pos.x + self.contacts[1].pos.x) / 2.,
                    (self.contacts[0].pos.y + self.contacts[1].pos.y) / 2.,
                );
                if d0 > f32::EPSILON && (d1 - d0).abs() > f32::EPSILON {
                    out.push(Event::Magnify {
                        pos: center,
                        delta: d1 / d0 - 1.,
                    });
                }
                let turn = wrap_angle(a1 - a0);
                if turn != 0. {
                    out.push(Event::Rotate {
                        pos: center,
                        delta: turn,
                    });
                }
                self.pinch = Some((d1, a1));
            }
            _ => {}
        }
    }

    fn ended(&mut self, id: u64, pos: Point, now: Instant, out: &mut Vec<Event>) {
        let Some(index) = self.contacts.iter().position(|c| c.id == id) else {
            return;
        };
        self.contacts[index].pos = pos;
        self.contacts.remove(index);
        match self.mode {
            Mode::Pending if self.contacts.is_empty() => {
                if !std::mem::take(&mut self.suppress_tap) {
                    self.tap(pos, now, out);
                }
            }
            Mode::Dragging if index > 0 => return,
            Mode::Dragging => out.push(Event::PointerUp {
                pos,
                button: MouseButton::Left,
                modifiers: Modifiers::default(),
            }),
            Mode::Panning if self.contacts.is_empty() => {
                let release = self.release_velocity(now);
                if let Some((vx, vy)) = release {
                    self.momentum = Some(Momentum {
                        pos,
                        vx,
                        vy,
                        last: now,
                    });
                }
            }
            _ => {}
        }
        self.pinch = None;
        self.mode = if self.contacts.is_empty() {
            Mode::Idle
        } else {
            Mode::Settling
        };
    }

    /// Scroll-space release velocity (px/s), when it qualifies for inertia.
    fn release_velocity(&mut self, now: Instant) -> Option<(f32, f32)> {
        if !self.config.momentum || self.reduced_motion {
            return None;
        }
        let window = self.config.velocity_window;
        let recent: Vec<_> = self
            .samples
            .iter()
            .filter(|(t, _)| now.saturating_duration_since(*t) <= window)
            .copied()
            .collect();
        let ((t0, p0), (t1, p1)) = (*recent.first()?, *recent.last()?);
        // A finger held still before lifting does not fling.
        if now.saturating_duration_since(t1) > window / 2 {
            return None;
        }
        let dt = t1.saturating_duration_since(t0).as_secs_f32();
        if dt <= f32::EPSILON {
            return None;
        }
        // Content follows the finger, so scroll deltas oppose finger motion.
        let (vx, vy) = ((p0.x - p1.x) / dt, (p0.y - p1.y) / dt);
        (vx.hypot(vy) >= self.config.min_fling).then_some((vx, vy))
    }

    fn tap(&mut self, pos: Point, now: Instant, out: &mut Vec<Event>) {
        let count = match self.last_tap {
            Some(last)
                if last.count < 3
                    && now.saturating_duration_since(last.at) <= self.config.double_tap
                    && dist(last.pos, pos) <= self.config.double_tap_slop =>
            {
                last.count + 1
            }
            _ => 1,
        };
        self.last_tap = Some(Tap {
            at: now,
            pos,
            count,
        });
        let (button, modifiers) = (MouseButton::Left, Modifiers::default());
        out.push(Event::PointerDown {
            pos,
            button,
            modifiers,
        });
        if count >= 2 {
            out.push(Event::MultiClick {
                pos,
                button,
                count,
                modifiers,
            });
        }
        out.push(Event::PointerUp {
            pos,
            button,
            modifiers,
        });
    }
}
