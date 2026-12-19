//! Directional drag recognition for cards, rows and other bounded surfaces.
use super::GestureConfig;
use crate::{Event, Key, MouseButton, Point, Rect, TouchPhase};

/// Physical direction of a swipe.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SwipeDirection {
    /// Negative horizontal displacement.
    Left,
    /// Positive horizontal displacement.
    Right,
    /// Upward displacement when enabled with [`Swipe::with_up`].
    Up,
}

/// Result of feeding one input event to a [`Swipe`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SwipeEvent {
    /// A tap candidate, vertical pan or unrelated event. Continue normal routing.
    Ignored,
    /// A direction owns this gesture. Redraw using [`Swipe::offset`].
    Dragging,
    /// A previously claimed drag ended without a decision. Clear the preview.
    Cancelled,
    /// Release beyond the distance threshold. Delivered once per gesture.
    Committed(SwipeDirection),
}
#[derive(Debug, Clone, Copy)]
struct Contact {
    finger: Option<u64>,
    start: Point,
    slop: f32,
    threshold: f32,
    claimed: bool,
    vertical: bool,
}

/// Stateful, distance-based horizontal gesture for pointer and raw touch events.
///
/// Pass events for one surface in order, including release outside its bounds. The first
/// movement past the slop must be clearly directional. By default vertical gestures remain available
/// for scrolling. On [`SwipeEvent::Dragging`], cancel any child press and capture the rest
/// of the drag. Cancel the gesture if its target changes. Hosts translating raw contacts
/// to scrolling should feed this recognizer before that translation. Provide a visible
/// button and keyboard equivalent for any action.
#[derive(Debug, Default, Clone)]
pub struct Swipe {
    contact: Option<Contact>,
    offset: f32,
    up: bool,
    y: f32,
}
impl Swipe {
    /// Create an idle recognizer.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }
    /// Also recognize upward swipes. Downward pans remain available to scrollers.
    #[must_use]
    pub fn with_up(mut self, enabled: bool) -> Self {
        self.up = enabled;
        self
    }
    /// Current vertical displacement for an upward gesture. Zero otherwise.
    #[must_use]
    pub fn offset_y(&self) -> f32 {
        self.y
    }
    /// Current signed horizontal displacement in logical pixels. Zero while idle.
    #[must_use]
    pub fn offset(&self) -> f32 {
        self.offset
    }
    /// Decision a release at the last measured position would make.
    #[must_use]
    pub fn armed(&self) -> Option<SwipeDirection> {
        let c = self.contact?;
        if c.vertical {
            return (self.y <= -c.threshold).then_some(SwipeDirection::Up);
        }
        if !c.claimed || self.offset.abs() < c.threshold {
            return None;
        }
        Some(if self.offset > 0. {
            SwipeDirection::Right
        } else {
            SwipeDirection::Left
        })
    }
    /// Abandon the contact, clearing any drag preview.
    pub fn cancel(&mut self) -> SwipeEvent {
        self.offset = 0.;
        self.y = 0.;
        if self.contact.take().is_some_and(|c| c.claimed) {
            SwipeEvent::Cancelled
        } else {
            SwipeEvent::Ignored
        }
    }
    /// Handle one event. The release threshold is a quarter of the surface along the chosen axis,
    /// bounded to 48–120 logical pixels so narrow rows still require deliberate travel.
    pub fn event(&mut self, event: &Event, bounds: Rect) -> SwipeEvent {
        let (finger, phase, pos) = match *event {
            Event::PointerDown {
                button: MouseButton::Left,
                pos,
                ..
            } => (None, TouchPhase::Started, pos),
            Event::PointerMove(pos) => (None, TouchPhase::Moved, pos),
            Event::PointerUp {
                button: MouseButton::Left,
                pos,
                ..
            } => (None, TouchPhase::Ended, pos),
            Event::Touch { id, phase, pos } => (Some(id), phase, pos),
            Event::FocusLost
            | Event::KeyDown {
                key: Key::Escape, ..
            }
            | Event::PointerDown { .. }
            | Event::ContextMenu { .. }
            | Event::Scroll { .. } => return self.cancel(),
            _ => return SwipeEvent::Ignored,
        };
        if !pos.x.is_finite() || !pos.y.is_finite() {
            return self.cancel();
        }
        if phase == TouchPhase::Started {
            if self.contact.is_some() {
                return self.cancel();
            }
            if bounds.contains_half_open(pos) {
                self.contact = Some(Contact {
                    finger,
                    start: pos,
                    slop: GestureConfig::new(
                        finger.is_some()
                            || event.pointer_info().is_some_and(|p| p.kind.is_direct()),
                    )
                    .slop,
                    threshold: (bounds.width * 0.25).clamp(48., 120.),
                    claimed: false,
                    vertical: false,
                });
            }
            return SwipeEvent::Ignored;
        }
        let Some(c) = self.contact.as_mut().filter(|c| c.finger == finger) else {
            return SwipeEvent::Ignored;
        };
        if phase == TouchPhase::Cancelled {
            return self.cancel();
        }
        let dx = pos.x - c.start.x;
        let dy = pos.y - c.start.y;
        if !c.claimed {
            if dx.hypot(dy) < c.slop {
                if phase == TouchPhase::Ended {
                    self.cancel();
                }
                return SwipeEvent::Ignored;
            }
            if self.up && -dy >= dx.abs() * 1.5 {
                c.vertical = true;
                c.threshold = (bounds.height * 0.25).clamp(48., 120.);
            } else if dx.abs() < dy.abs() * 1.5 {
                return self.cancel();
            }
            c.claimed = true;
        }
        if c.vertical {
            if dx.abs() > c.threshold.max(-dy) {
                return self.cancel();
            }
            self.y = dy.min(0.);
        } else {
            if dy.abs() > c.threshold.max(dx.abs()) {
                return self.cancel();
            }
            self.offset = dx;
        }
        if phase == TouchPhase::Ended {
            let result = self
                .armed()
                .map_or(SwipeEvent::Cancelled, SwipeEvent::Committed);
            self.cancel();
            return result;
        }
        SwipeEvent::Dragging
    }
}
