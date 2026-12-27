//! Ways of getting around that a finger expects: swiping between pages, going back from the edge,
//! pulling to refresh and swiping a row aside. A trackpad does the same with two fingers.
mod key_bar;
mod page_stack;
mod pager;
mod pull_to_refresh;
mod swipe_actions;
mod tab_bar;

pub use key_bar::{BarKey, KeyBar};
pub use page_stack::PageStack;
pub use pager::Pager;
pub use pull_to_refresh::PullToRefresh;
pub use swipe_actions::{SwipeAction, SwipeActions, SwipeSide, SwipeTone};
pub use tab_bar::{TabBar, TabBarItem};

use crate::{
    Event, EventResponse, Rect, ScrollPhase,
    platform::{Haptic, haptic},
};

/// Whose gesture it is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Turn {
    /// Nobody scrolls, or a wheel without beginning and end does.
    #[default]
    Rest,
    /// Begun, and not yet clear who takes it.
    Open,
    /// This widget follows it to its end.
    Mine,
    /// What is inside took it, and keeps it until the fingers leave.
    Inside,
    /// The fingers are gone, and the momentum they left is swallowed.
    Tail,
}

/// Follows a scroll gesture along one axis from its beginning to its end.
#[derive(Clone, Copy, Debug, Default)]
pub(in crate::widgets) struct Glide {
    turn: Turn,
    trail: f32,
}
impl Glide {
    pub(in crate::widgets) fn mine(&self) -> bool {
        self.turn == Turn::Mine
    }
    /// Whether a movement can still become this widget's.
    pub(in crate::widgets) fn open(&self) -> bool {
        self.turn == Turn::Open
    }
    /// Whether what arrives now is left over from a gesture that is done.
    pub(in crate::widgets) fn tail(&self) -> bool {
        self.turn == Turn::Tail
    }
    pub(in crate::widgets) fn take(&mut self) {
        self.turn = Turn::Mine;
        self.trail = 0.;
    }
    /// How far the last movements went on average.
    pub(in crate::widgets) fn speed(&self) -> f32 {
        self.trail
    }
    /// Gives the gesture back without ending it.
    pub(in crate::widgets) fn reopen(&mut self) {
        self.turn = Turn::Open;
    }
    pub(in crate::widgets) fn leave_inside(&mut self) {
        if self.turn == Turn::Open {
            self.turn = Turn::Inside;
        }
    }
    pub(in crate::widgets) fn moved(&mut self, d: f32) {
        self.trail = self.trail * 0.4 + d * 0.6;
    }
    /// Follows the beginning and the end. When this widget held the gesture and it ended, returns
    /// the direction it was thrown in: -1, 0 or 1.
    pub(in crate::widgets) fn phase(&mut self, event: &Event, held: bool) -> Option<f32> {
        let Event::ScrollPhase { phase, .. } = event else {
            return None;
        };
        let mine = self.mine();
        match phase {
            ScrollPhase::Began => {
                self.turn = if held { Turn::Mine } else { Turn::Open };
                self.trail = 0.;
                None
            }
            ScrollPhase::MomentumBegan => {
                self.turn = if mine { Turn::Tail } else { Turn::Inside };
                let thrown = self.trail.abs() >= 1.;
                mine.then_some(if thrown { self.trail.signum() } else { 0. })
            }
            ScrollPhase::Ended | ScrollPhase::Cancelled | ScrollPhase::MomentumEnded => {
                self.turn = Turn::Rest;
                mine.then_some(0.)
            }
        }
    }
}

/// How far fingers go sideways to turn a leaf.
const LEAF: f32 = 48.;

/// Turns one leaf of a calendar with each swipe to the side.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Leaf {
    glide: Glide,
    way: f32,
    turned: bool,
}
impl Leaf {
    /// Follows a swipe that begins in `area`. Returns `None` for what is not part of one, and
    /// otherwise how many leaves it turned: -1, 0 or 1.
    pub(crate) fn swipe(&mut self, e: &Event, area: Rect) -> Option<i32> {
        let mut by = 0.;
        match *e {
            Event::ScrollPhase { pos, .. } => {
                if area.contains_half_open(pos) || self.glide.mine() || self.glide.tail() {
                    by = self.glide.phase(e, false)?;
                }
            }
            Event::Scroll { .. } if self.glide.tail() => {}
            Event::Scroll {
                pos,
                delta_x,
                delta_y,
                ..
            } => {
                if !self.glide.mine() {
                    if !self.glide.open() || !area.contains_half_open(pos) {
                        return None;
                    }
                    if delta_y.abs() >= delta_x.abs() {
                        self.glide.leave_inside();
                        return None;
                    }
                    self.glide.take();
                    (self.way, self.turned) = (0., false);
                }
                self.glide.moved(delta_x);
                self.way += delta_x;
                if self.way.abs() >= LEAF {
                    by = self.way;
                }
            }
            _ => return None,
        }
        if by == 0. || std::mem::replace(&mut self.turned, true) {
            return Some(0);
        }
        haptic(Haptic::Selection);
        Some(by.signum() as i32)
    }
}

/// What a widget answers to a swipe that turned `by` leaves.
pub(crate) fn turned(by: i32) -> EventResponse {
    EventResponse {
        handled: true,
        needs_repaint: by != 0,
        ..EventResponse::IGNORED
    }
}

/// How far something shows to be pulled when the finger went `by`, both in parts of its size.
pub(in crate::widgets) fn give(by: f32) -> f32 {
    by.signum() * (1. - 1. / (by.abs() * 0.55 + 1.))
}
/// The way of the finger that shows as `shown`.
pub(in crate::widgets) fn taken(shown: f32) -> f32 {
    let shown = shown.clamp(-0.95, 0.95);
    shown / (1. - shown.abs()) / 0.55
}
