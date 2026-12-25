//! Ways of getting around that a finger expects: swiping between pages, going back from the edge,
//! pulling to refresh and swiping a row aside. A trackpad does the same with two fingers.
mod page_stack;
mod pager;
mod pull_to_refresh;
mod swipe_actions;
mod tab_bar;

pub use page_stack::PageStack;
pub use pager::Pager;
pub use pull_to_refresh::PullToRefresh;
pub use swipe_actions::{SwipeAction, SwipeActions, SwipeSide, SwipeTone};
pub use tab_bar::{TabBar, TabBarItem};

use crate::{Event, ScrollPhase};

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
struct Glide {
    turn: Turn,
    trail: f32,
}
impl Glide {
    fn mine(&self) -> bool {
        self.turn == Turn::Mine
    }
    /// Whether a movement can still become this widget's.
    fn open(&self) -> bool {
        self.turn == Turn::Open
    }
    /// Whether what arrives now is left over from a gesture that is done.
    fn tail(&self) -> bool {
        self.turn == Turn::Tail
    }
    fn take(&mut self) {
        self.turn = Turn::Mine;
        self.trail = 0.;
    }
    /// Gives the gesture back without ending it.
    fn reopen(&mut self) {
        self.turn = Turn::Open;
    }
    fn leave_inside(&mut self) {
        if self.turn == Turn::Open {
            self.turn = Turn::Inside;
        }
    }
    fn moved(&mut self, d: f32) {
        self.trail = self.trail * 0.4 + d * 0.6;
    }
    /// Follows the beginning and the end. When this widget held the gesture and it ended, returns
    /// the direction it was thrown in: -1, 0 or 1.
    fn phase(&mut self, event: &Event, held: bool) -> Option<f32> {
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

/// How far something shows to be pulled when the finger went `by`, both in parts of its size.
fn give(by: f32) -> f32 {
    by.signum() * (1. - 1. / (by.abs() * 0.55 + 1.))
}
/// The way of the finger that shows as `shown`.
fn taken(shown: f32) -> f32 {
    let shown = shown.clamp(-0.95, 0.95);
    shown / (1. - shown.abs()) / 0.55
}
