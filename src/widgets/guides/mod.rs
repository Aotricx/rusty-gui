//! Widgets that lead a person through work: short messages, a tour of the window, steps, a board
//! of cards, and two pictures to compare.

mod compare_slider;
mod guided_tour;
mod kanban_board;
mod stepper;
mod toast_stack;

pub use compare_slider::CompareSlider;
pub use guided_tour::{GuidedTour, TourEnd, TourStep};
pub use kanban_board::{KanbanBoard, KanbanCard, KanbanColumn, KanbanMove};
pub use stepper::{Step, Stepper};
pub use toast_stack::{Toast, ToastEvent, ToastPlace, ToastStack};

/// What words were wrapped for. Another size of the text or a font that came late wraps them anew.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Wrap {
    width: f32,
    copy: f32,
    label: f32,
    fonts: u64,
}
impl Wrap {
    fn new(width: f32, theme: &crate::Theme) -> Self {
        Self {
            width,
            copy: theme.type_scale.copy,
            label: theme.type_scale.label,
            fonts: crate::font::generation(),
        }
    }
}

/// A value on its way to another one: fast at first, calm at the end, never past it.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
struct Glide {
    at: f32,
    to: f32,
}
impl Glide {
    fn new(at: f32) -> Self {
        Self { at, to: at }
    }
    fn moving(self) -> bool {
        self.at != self.to
    }
    /// Goes on for `dt` milliseconds. `near` is a difference nobody sees.
    fn step(&mut self, dt: f32, near: f32, reduced: bool) -> bool {
        /// Two thirds of the way in this time; all of it within the 240 ms of slow motion.
        const PACE: f32 = 48.;
        if !self.moving() {
            return false;
        }
        self.at += (self.to - self.at) * (1. - (-dt / PACE).exp());
        if reduced || (self.to - self.at).abs() < near {
            self.at = self.to;
        }
        true
    }
}
