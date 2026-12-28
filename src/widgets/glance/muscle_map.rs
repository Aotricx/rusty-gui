//! A body from both sides, with every muscle in the color of the work it did.
use super::daily_parts::sound;
use super::home_parts::{
    Act, Controls, Deed, PICTURE, Story, TITLE, Told, Wants, card_access, card_methods, shape,
    text, tick, warm,
};
use super::live_parts::{Beat, Tones, eases, live_card, paint_news, part};
use super::{GlanceCard, GlanceSize, GlanceState};
use crate::{AccessAction, font, prelude::*};

/// The muscles of a [`MuscleMap`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Muscle {
    /// The shoulders, from both sides.
    Shoulders,
    /// The chest.
    Chest,
    /// The front of the upper arms.
    Biceps,
    /// The back of the upper arms.
    Triceps,
    /// The forearms, from both sides.
    Forearms,
    /// The belly.
    Abs,
    /// The sides of the belly.
    Obliques,
    /// Between the shoulder blades.
    UpperBack,
    /// The wide muscles of the back.
    Lats,
    /// The lower back.
    LowerBack,
    /// The seat.
    Glutes,
    /// The front of the thighs.
    Quads,
    /// The back of the thighs.
    Hamstrings,
    /// The calves, from both sides.
    Calves,
}
impl Muscle {
    /// All of them, from the shoulders down.
    pub const ALL: [Self; 14] = [
        Self::Shoulders,
        Self::Chest,
        Self::Biceps,
        Self::Triceps,
        Self::Forearms,
        Self::Abs,
        Self::Obliques,
        Self::UpperBack,
        Self::Lats,
        Self::LowerBack,
        Self::Glutes,
        Self::Quads,
        Self::Hamstrings,
        Self::Calves,
    ];
}

/// The words of a [`MuscleMap`].
#[derive(Clone, Debug)]
pub struct MuscleWords {
    /// The names in the order of [`Muscle::ALL`].
    pub muscles: [String; 14],
    /// The load in words, from nothing to much.
    pub loads: [String; 4],
    /// What the picture is for a screen reader.
    pub map: String,
}
impl Default for MuscleWords {
    fn default() -> Self {
        Self {
            muscles: [
                "Shoulders",
                "Chest",
                "Biceps",
                "Triceps",
                "Forearms",
                "Abs",
                "Obliques",
                "Upper back",
                "Lats",
                "Lower back",
                "Glutes",
                "Quads",
                "Hamstrings",
                "Calves",
            ]
            .map(Into::into),
            loads: ["Rested", "Light", "Worked", "Hard"].map(Into::into),
            map: "Muscle".into(),
        }
    }
}

/// What each muscle did, on a body from the front and from the back. The app says the load from
/// 0 to 1; the card draws it and gives no advice.
///
/// ```
/// use rusty_gui::{Muscle, MuscleMap};
/// let mut week = MuscleMap::new("This week")
///     .with_load(Muscle::Quads, 0.9, "Yesterday")
///     .with_load(Muscle::Glutes, 0.6, "Yesterday");
/// week.add_load(Muscle::Quads, 0.3);
/// assert_eq!(week.load(Muscle::Quads), 1.);
/// ```
#[derive(Debug)]
pub struct MuscleMap {
    id: WidgetId,
    card: GlanceCard,
    controls: Controls,
    beat: Beat,
    /// The load of each muscle.
    ease: [Animated<f32>; Self::EASES],
    name: String,
    loads: [f32; 14],
    notes: [String; 14],
    shown: usize,
    before: Option<usize>,
    words: MuscleWords,
    places: Story,
}
const MAP: usize = 10;

/// Half of the outline from the front and from the back on a field of 100, from the middle to the
/// right. The other half is its mirror.
const OUTLINE: [&str; 2] = [
    "M0 1 C0 1 1.3 1 1.9 1.2 C2.5 1.4 3.2 1.8 3.6 2.4 C4 3 4.2 3.9 4.3 4.6 C4.4 5.3 4.2 6.2 4.3 \
     6.5 C4.4 6.8 4.8 6.2 4.9 6.5 C5 6.8 4.9 7.8 4.8 8.2 C4.7 8.6 4.3 8.5 4.1 8.9 C3.9 9.4 3.7 \
     10.3 3.5 10.9 C3.3 11.5 3 11.8 2.9 12.4 C2.8 13 2.8 13.9 3.1 14.6 C3.5 15.3 4.1 15.9 5 \
     16.4 C5.9 16.9 7.5 17.3 8.6 17.6 C9.7 17.9 10.9 17.8 11.8 18.2 C12.7 18.6 13.6 19.2 14.2 \
     20 C14.8 20.8 15.1 22 15.3 23.2 C15.6 24.4 15.4 25.8 15.7 27 C16 28.2 16.6 29.4 16.9 30.6 \
     C17.2 31.8 17.3 33.2 17.5 34.4 C17.7 35.6 17.8 36.7 18.2 37.8 C18.6 38.9 19.5 40 19.9 41.2 \
     C20.3 42.4 20.7 43.6 20.9 45 C21.2 46.4 21.2 48.4 21.4 49.4 C21.6 50.4 21.6 50.5 21.9 51 \
     C22.2 51.5 22.8 51.7 23.2 52.2 C23.6 52.7 24.1 53.4 24.4 54 C24.7 54.6 25.1 55.5 25.1 55.9 \
     C25.1 56.3 24.8 56.5 24.5 56.3 C24.2 56.2 23.6 55.2 23.4 55 C23.2 54.9 23.1 55 23.1 55.4 \
     C23.2 55.8 23.5 56.9 23.7 57.6 C23.9 58.3 24.1 59.2 24.1 59.6 C24.1 60 23.7 60.2 23.5 60 \
     C23.3 59.8 23.1 59 22.9 58.6 C22.7 58.2 22.4 57.4 22.4 57.4 C22.4 57.4 22.6 59 22.7 59.6 \
     C22.8 60.2 22.9 60.9 22.8 61.2 C22.7 61.5 22.3 61.6 22.1 61.4 C21.9 61.2 21.8 60.4 21.7 \
     59.8 C21.6 59.2 21.4 57.8 21.4 57.8 C21.4 57.8 21.5 59.4 21.5 60 C21.5 60.6 21.5 61.2 21.4 \
     61.4 C21.3 61.6 20.8 61.7 20.7 61.4 C20.6 61.1 20.6 60.2 20.5 59.6 C20.5 59 20.4 57.6 20.4 \
     57.6 C20.4 57.6 20.4 58.7 20.3 59.2 C20.2 59.7 20.2 60.2 20 60.4 C19.9 60.6 19.5 60.7 19.4 \
     60.2 C19.3 59.7 19.4 58.5 19.3 57.6 C19.2 56.7 18.9 55.6 18.9 54.6 C18.9 53.6 19.4 52.8 \
     19.2 51.6 C19 50.4 18.4 48.7 17.8 47.4 C17.2 46.1 16.2 45 15.6 43.8 C15 42.6 14.7 41.4 \
     14.3 40.2 C13.9 39 13.6 37.9 13.2 36.6 C12.8 35.3 12.3 33.8 12 32.6 C11.7 31.4 11.2 29.4 \
     11.2 29.4 C11.2 29.4 11.2 31.2 11 32.4 C10.9 33.6 10.6 35.1 10.3 36.4 C10 37.7 9.5 38.9 \
     9.3 40 C9.1 41.1 9 41.9 9 43 C9 44.1 9.1 45.2 9.4 46.4 C9.7 47.6 10.3 48.7 10.7 50 C11.1 \
     51.3 11.6 52.6 11.8 54 C12 55.4 12.1 56.8 12.1 58.4 C12.1 60 12.1 61.7 11.9 63.4 C11.7 \
     65.1 11.4 67 11.1 68.6 C10.8 70.2 10.3 71.9 10.1 73.2 C9.9 74.5 9.8 75.3 9.9 76.4 C10 77.5 \
     10.5 78.7 10.6 80 C10.7 81.3 10.8 82.6 10.6 84 C10.4 85.4 10 87.2 9.6 88.6 C9.3 90 8.7 \
     91.5 8.5 92.6 C8.3 93.7 8.2 94.3 8.3 95 C8.4 95.7 8.8 96 9.2 96.6 C9.6 97.2 10.5 98 10.6 \
     98.4 C10.7 98.9 10.5 99.1 10 99.3 C9.5 99.5 8.4 99.5 7.6 99.5 C6.8 99.5 5.7 99.6 5.2 99.2 \
     C4.7 98.9 4.8 98.1 4.7 97.4 C4.7 96.7 4.9 96 4.9 95 C4.9 94 4.9 92.7 4.8 91.4 C4.7 90.1 \
     4.4 88.7 4.2 87.4 C4 86.1 3.7 84.7 3.6 83.4 C3.5 82.1 3.6 80.9 3.7 79.8 C3.8 78.7 4.1 77.6 \
     4.2 76.6 C4.3 75.6 4.3 74.9 4.1 73.6 C4 72.3 3.7 70.8 3.3 69 C2.9 67.2 2.4 64.8 2 63 C1.6 \
     61.2 1.3 59.6 1 58.4 C0.7 57.2 0 55.8 0 55.8",
    "M0 1 C0 1 1.3 1 1.9 1.2 C2.5 1.4 3.2 1.8 3.6 2.4 C4 3 4.2 3.9 4.3 4.6 C4.4 5.3 4.2 6.2 4.3 \
     6.5 C4.4 6.8 4.8 6.2 4.9 6.5 C5 6.8 4.9 7.8 4.8 8.2 C4.7 8.6 4.3 8.5 4.1 8.9 C3.9 9.4 3.7 \
     10.3 3.5 10.9 C3.3 11.5 3 11.8 2.9 12.4 C2.8 13 2.8 13.9 3.1 14.6 C3.5 15.3 4.1 15.9 5 \
     16.4 C5.9 16.9 7.5 17.3 8.6 17.6 C9.7 17.9 10.9 17.8 11.8 18.2 C12.7 18.6 13.6 19.2 14.2 \
     20 C14.8 20.8 15.1 22 15.3 23.2 C15.6 24.4 15.4 25.8 15.7 27 C16 28.2 16.6 29.4 16.9 30.6 \
     C17.2 31.8 17.3 33.2 17.5 34.4 C17.7 35.6 17.8 36.7 18.2 37.8 C18.6 38.9 19.5 40 19.9 41.2 \
     C20.3 42.4 20.7 43.6 20.9 45 C21.2 46.4 21.2 48.4 21.4 49.4 C21.6 50.4 21.6 50.5 21.9 51 \
     C22.2 51.5 22.8 51.7 23.2 52.2 C23.6 52.7 24.1 53.4 24.4 54 C24.7 54.6 25.1 55.5 25.1 55.9 \
     C25.1 56.3 24.8 56.5 24.5 56.3 C24.2 56.2 23.6 55.2 23.4 55 C23.2 54.9 23.1 55 23.1 55.4 \
     C23.2 55.8 23.5 56.9 23.7 57.6 C23.9 58.3 24.1 59.2 24.1 59.6 C24.1 60 23.7 60.2 23.5 60 \
     C23.3 59.8 23.1 59 22.9 58.6 C22.7 58.2 22.4 57.4 22.4 57.4 C22.4 57.4 22.6 59 22.7 59.6 \
     C22.8 60.2 22.9 60.9 22.8 61.2 C22.7 61.5 22.3 61.6 22.1 61.4 C21.9 61.2 21.8 60.4 21.7 \
     59.8 C21.6 59.2 21.4 57.8 21.4 57.8 C21.4 57.8 21.5 59.4 21.5 60 C21.5 60.6 21.5 61.2 21.4 \
     61.4 C21.3 61.6 20.8 61.7 20.7 61.4 C20.6 61.1 20.6 60.2 20.5 59.6 C20.5 59 20.4 57.6 20.4 \
     57.6 C20.4 57.6 20.4 58.7 20.3 59.2 C20.2 59.7 20.2 60.2 20 60.4 C19.9 60.6 19.5 60.7 19.4 \
     60.2 C19.3 59.7 19.4 58.5 19.3 57.6 C19.2 56.7 18.9 55.6 18.9 54.6 C18.9 53.6 19.4 52.8 \
     19.2 51.6 C19 50.4 18.4 48.7 17.8 47.4 C17.2 46.1 16.2 45 15.6 43.8 C15 42.6 14.7 41.4 \
     14.3 40.2 C13.9 39 13.6 37.9 13.2 36.6 C12.8 35.3 12.3 33.8 12 32.6 C11.7 31.4 11.2 29.4 \
     11.2 29.4 C11.2 29.4 11.2 31.2 11 32.4 C10.9 33.6 10.6 35.1 10.3 36.4 C10 37.7 9.5 38.9 \
     9.3 40 C9.1 41.1 9 41.9 9 43 C9 44.1 9.1 45.2 9.4 46.4 C9.7 47.6 10.3 48.7 10.7 50 C11.1 \
     51.3 11.6 52.6 11.8 54 C12 55.4 12.1 56.8 12.1 58.4 C12.1 60 12.1 61.7 11.9 63.4 C11.7 \
     65.1 11.4 67 11.1 68.6 C10.8 70.2 10.3 71.9 10.1 73.2 C9.9 74.5 9.8 75.3 9.9 76.4 C10 77.5 \
     10.5 78.7 10.6 80 C10.7 81.3 10.8 82.6 10.6 84 C10.4 85.4 10 87.2 9.6 88.6 C9.3 90 8.7 \
     91.5 8.5 92.6 C8.3 93.7 8.3 94.4 8.3 95 C8.3 95.6 8.5 95.8 8.7 96.4 C8.9 97 9.4 97.9 9.4 \
     98.4 C9.4 98.9 9 99.1 8.6 99.3 C8.2 99.5 7.4 99.5 6.8 99.5 C6.2 99.5 5.4 99.6 5 99.2 C4.6 \
     98.9 4.6 98.1 4.6 97.4 C4.6 96.7 4.9 96 4.9 95 C4.9 94 4.9 92.7 4.8 91.4 C4.7 90.1 4.4 \
     88.7 4.2 87.4 C4 86.1 3.7 84.7 3.6 83.4 C3.5 82.1 3.6 80.9 3.7 79.8 C3.8 78.7 4.1 77.6 4.2 \
     76.6 C4.3 75.6 4.3 74.9 4.1 73.6 C4 72.3 3.6 70.4 3.3 69 C3 67.6 2.6 66.3 2.2 65 C1.8 63.7 \
     1.3 62.2 0.9 61.4 C0.5 60.6 0 60 0 60",
];
/// The muscles on it, each in as many pieces as one can see. What has no name is only relief.
const FRONT: [(Option<Muscle>, &str); 26] = [
    (
        None,
        "M0.7 18.4 C0.7 18.4 1.2 16.8 1.5 16 C1.8 15.2 2.5 13.6 2.5 13.6 C2.5 13.6 2.8 14.9 2.7 \
         15.6 C2.6 16.3 2.2 17 1.9 17.6 C1.6 18.2 0.7 19.2 0.7 19.2 C0.7 19.2 0.7 18.4 0.7 \
         18.4Z",
    ),
    (
        None,
        "M3.4 15.9 C3.4 15.9 4.3 16.7 5.2 17.1 C6.1 17.5 8.6 18.3 8.6 18.3 C8.6 18.3 6.8 18.7 \
         5.8 18.8 C4.8 18.9 2.4 18.9 2.4 18.9 C2.4 18.9 3.4 15.9 3.4 15.9Z",
    ),
    (
        Some(Muscle::Shoulders),
        "M9.6 19 C10.1 18.7 11.1 18.7 11.6 19 C12.1 19.3 12.3 19.8 12.3 20.6 C12.4 21.4 12.1 \
         22.6 11.9 23.6 C11.7 24.6 11 26.4 11 26.4 C11 26.4 10.4 24.6 10 23.6 C9.6 22.6 8.4 \
         20.6 8.4 20.6 C8.4 20.6 9.1 19.3 9.6 19Z",
    ),
    (
        Some(Muscle::Shoulders),
        "M12.6 19.4 C12.6 19.4 13.8 20.4 14.1 21.2 C14.5 22 14.6 23 14.7 24 C14.8 25 14.9 26.2 \
         14.7 27 C14.6 27.8 13.8 28.8 13.8 28.8 C13.8 28.8 12.5 27.7 12.2 27.2 C11.9 26.7 11.8 \
         26.5 11.9 25.8 C12 25.1 12.6 24.3 12.7 23.2 C12.8 22.1 12.6 19.4 12.6 19.4Z",
    ),
    (
        Some(Muscle::Chest),
        "M0.6 20.4 C1.1 19.8 2.3 19.6 3.4 19.5 C4.5 19.4 6.1 19.5 7 19.9 C7.9 20.3 8.4 21.4 8.8 \
         22 C9.2 22.7 9.5 23.8 9.5 23.8 C9.5 23.8 7.6 23.1 6.6 22.9 C5.6 22.7 4.4 22.7 3.4 22.7 \
         C2.4 22.7 0.6 23 0.6 23 C0.6 23 0.1 21 0.6 20.4Z",
    ),
    (
        Some(Muscle::Chest),
        "M0.6 23.6 C0.6 23.6 2.4 23.3 3.4 23.3 C4.4 23.3 5.6 23.3 6.6 23.5 C7.7 23.7 9.7 24.7 \
         9.7 24.7 C9.7 24.7 10.5 26.2 10.4 27 C10.3 27.8 9.7 28.8 9 29.4 C8.3 30 7.1 30.6 6 \
         30.8 C4.9 31 3.5 30.9 2.6 30.6 C1.7 30.3 0.9 30.2 0.6 29 C0.3 27.8 0.6 23.6 0.6 23.6Z",
    ),
    (
        Some(Muscle::Biceps),
        "M12.9 28.8 C13.2 28.7 13.9 29.1 14.4 29.6 C14.9 30.1 15.5 31.1 15.8 32 C16.1 32.9 16.3 \
         34.1 16.3 35 C16.3 35.9 15.9 37.4 15.9 37.4 C15.9 37.4 15 37.2 14.6 36.6 C14.2 36 13.8 \
         34.6 13.4 33.6 C13.1 32.6 12.6 31.2 12.5 30.4 C12.4 29.6 12.6 28.9 12.9 28.8Z",
    ),
    (
        Some(Muscle::Triceps),
        "M15.3 28.8 C15.3 28.8 16.1 30.3 16.4 31.2 C16.7 32.1 16.8 33.3 16.9 34.2 C17 35.1 17 \
         36.8 17 36.8 C17 36.8 16.8 35.3 16.6 34.4 C16.5 33.5 16.3 32.5 16.1 31.6 C15.9 30.7 \
         15.3 28.8 15.3 28.8Z",
    ),
    (
        Some(Muscle::Forearms),
        "M17.3 37.6 C17.3 37.6 18.4 39.4 18.8 40.4 C19.3 41.4 19.7 42.4 20 43.8 C20.3 45.2 20.7 \
         48.6 20.7 48.6 C20.7 48.6 19.8 46.6 19.3 45.6 C18.8 44.6 18.1 43.5 17.6 42.4 C17.2 \
         41.3 16.7 40 16.6 39.2 C16.6 38.4 17.3 37.6 17.3 37.6Z",
    ),
    (
        Some(Muscle::Forearms),
        "M15.1 39.4 C15.4 39.6 16.2 40.9 16.7 41.8 C17.3 42.7 17.9 43.7 18.4 44.8 C18.9 45.9 \
         19.5 47.2 19.9 48.2 C20.3 49.2 20.6 51 20.6 51 C20.6 51 20 51.1 19.6 50.4 C19.2 49.7 \
         18.6 47.8 18 46.6 C17.4 45.4 16.5 44.2 16 43.2 C15.5 42.2 15.1 41.4 14.9 40.8 C14.8 \
         40.2 14.8 39.2 15.1 39.4Z",
    ),
    (
        Some(Muscle::Abs),
        "M0.5 31.8 C0.5 31.8 2.2 32.2 3 32.2 C3.8 32.2 5 31.6 5.4 31.8 C5.9 32 5.7 32.8 5.7 \
         33.4 C5.7 34 5.9 34.9 5.4 35.2 C5 35.6 3.8 35.5 3 35.5 C2.2 35.5 0.5 35.4 0.5 35.4 \
         C0.5 35.4 0.5 31.8 0.5 31.8Z",
    ),
    (
        Some(Muscle::Abs),
        "M0.5 36 C0.5 36 2.2 36.1 3 36.1 C3.8 36.1 5 35.6 5.4 35.8 C5.8 36.1 5.6 37 5.6 37.6 \
         C5.6 38.2 5.7 39 5.3 39.3 C4.9 39.6 3.8 39.5 3 39.5 C2.2 39.5 0.5 39.3 0.5 39.3 C0.5 \
         39.3 0.5 36 0.5 36Z",
    ),
    (
        Some(Muscle::Abs),
        "M0.5 39.9 C0.5 39.9 2.2 40.1 3 40.1 C3.8 40.1 4.9 39.6 5.3 39.9 C5.7 40.2 5.4 41.2 5.4 \
         41.8 C5.4 42.4 5.6 43.1 5.2 43.4 C4.8 43.7 3.8 43.5 3 43.5 C2.2 43.5 0.5 43.4 0.5 43.4 \
         C0.5 43.4 0.5 39.9 0.5 39.9Z",
    ),
    (
        Some(Muscle::Abs),
        "M0.5 44 C0.5 44 2.2 44.1 3 44.1 C3.8 44.1 4.8 43.5 5.1 44 C5.4 44.5 5.2 45.9 5 47 C4.8 \
         48.1 4.3 49.4 3.8 50.4 C3.3 51.4 2.6 52.6 2 53.2 C1.5 53.8 0.5 54 0.5 54 C0.5 54 0.5 \
         44 0.5 44Z",
    ),
    (
        Some(Muscle::Obliques),
        "M6.2 32 C6.2 32 7.5 31.8 8.2 31.4 C8.9 31.1 10.3 29.9 10.3 29.9 C10.3 29.9 10.5 31.3 \
         10.2 31.8 C9.9 32.4 9.1 32.8 8.4 33.2 C7.8 33.6 6.3 34.2 6.3 34.2 C6.3 34.2 6.2 32 6.2 \
         32Z",
    ),
    (
        Some(Muscle::Obliques),
        "M6.2 34.9 C6.2 34.9 7.8 34.4 8.4 34 C9 33.6 10 32.7 10 32.7 C10 32.7 10.1 34.2 9.8 \
         34.8 C9.5 35.4 8.8 35.8 8.2 36.2 C7.6 36.6 6.1 37.2 6.1 37.2 C6.1 37.2 6.2 34.9 6.2 \
         34.9Z",
    ),
    (
        Some(Muscle::Obliques),
        "M6.1 37.9 C6.1 37.9 7.4 37.4 8 37 C8.6 36.6 9.6 35.7 9.6 35.7 C9.6 35.7 9.4 37.6 9.1 \
         38.2 C8.8 38.8 8.3 38.9 7.8 39.3 C7.3 39.7 5.9 40.3 5.9 40.3 C5.9 40.3 6.1 37.9 6.1 \
         37.9Z",
    ),
    (
        Some(Muscle::Obliques),
        "M5.9 41 C5.9 41 7.1 40.5 7.6 40.2 C8.1 39.9 8.7 39.3 8.7 39.3 C8.7 39.3 8.3 41.5 8.3 \
         42.6 C8.3 43.7 8.4 44.8 8.6 45.8 C8.8 46.8 9.5 48.4 9.5 48.4 C9.5 48.4 8.5 48.8 7.8 \
         49.2 C7.1 49.6 5.4 51 5.4 51 C5.4 51 5.5 48.2 5.6 47 C5.7 45.8 5.9 45 5.9 44 C6 43 5.9 \
         41 5.9 41Z",
    ),
    (
        None,
        "M9.9 49.6 C9.9 49.6 10.7 51.5 10.9 52.4 C11.1 53.3 11.3 55 11.3 55 C11.3 55 10.5 53.2 \
         9.8 52.6 C9.2 52 7.4 51.2 7.4 51.2 C7.4 51.2 9.9 49.6 9.9 49.6Z",
    ),
    (
        None,
        "M6.5 51.8 C6.5 51.8 6 53.8 5.6 55 C5.2 56.2 4.7 57.4 4.3 59 C3.9 60.6 3.1 64.4 3.1 \
         64.4 C3.1 64.4 2.4 61.9 2.1 60.6 C1.8 59.3 1.2 56.6 1.2 56.6 C1.2 56.6 2.7 55.4 3.6 \
         54.6 C4.5 53.8 6.5 51.8 6.5 51.8Z",
    ),
    (
        Some(Muscle::Quads),
        "M7.5 52 C7.5 52 8.7 54.1 9 55.6 C9.3 57.1 9.5 59.1 9.5 61 C9.5 62.9 9.2 65.2 8.9 67 \
         C8.6 68.8 7.8 72 7.8 72 C7.8 72 6.6 69.3 6.2 67.6 C5.8 65.9 5.4 63.8 5.3 62 C5.3 60.2 \
         5.5 58.3 5.9 56.6 C6.3 54.9 7.5 52 7.5 52Z",
    ),
    (
        Some(Muscle::Quads),
        "M8.9 53 C8.9 53 10.6 55 11 56.4 C11.5 57.8 11.6 59.7 11.6 61.6 C11.6 63.5 11.2 65.8 \
         10.9 67.6 C10.6 69.4 10.2 71.4 9.8 72.4 C9.4 73.4 8.5 73.8 8.5 73.8 C8.5 73.8 9.2 70 \
         9.5 68 C9.8 66 10 63.8 10.1 62 C10.2 60.2 10 58.5 9.8 57 C9.6 55.5 8.9 53 8.9 53Z",
    ),
    (
        Some(Muscle::Quads),
        "M4.8 59.6 C4.8 59.6 5 63 5.4 65 C5.8 67 7 70.1 7.2 71.6 C7.4 73.1 7.1 73.6 6.8 74 C6.5 \
         74.5 5.7 74.7 5.3 74.3 C4.9 73.9 4.7 73 4.4 71.6 C4.1 70.2 3.5 68 3.6 66 C3.7 64 4.8 \
         59.6 4.8 59.6Z",
    ),
    (
        None,
        "M7.1 75 C7.7 74.9 8.3 75.1 8.6 75.4 C8.9 75.7 9 76.5 8.8 77 C8.6 77.5 8 78.3 7.5 78.4 \
         C7 78.5 6.2 78.2 5.8 77.8 C5.4 77.4 5.1 76.7 5.3 76.2 C5.5 75.7 6.6 75.1 7.1 75Z",
    ),
    (
        Some(Muscle::Calves),
        "M7.9 79.4 C7.9 79.4 9.4 79.8 9.7 80.6 C10 81.4 10.1 82.7 10 84 C9.9 85.3 9.4 86.9 9 \
         88.4 C8.7 89.9 7.9 92.8 7.9 92.8 C7.9 92.8 7.7 89.6 7.7 88 C7.7 86.4 7.7 84.8 7.7 83.4 \
         C7.7 82 7.9 79.4 7.9 79.4Z",
    ),
    (
        Some(Muscle::Calves),
        "M4.8 78.8 C4.8 78.8 5.5 81 5.7 82.4 C5.9 83.8 6.1 85.4 6.1 87 C6.1 88.6 6 92 6 92 C6 \
         92 5.3 89.7 5 88.4 C4.7 87.1 4.3 85.2 4.2 84 C4.1 82.8 4.1 81.9 4.2 81 C4.3 80.1 4.8 \
         78.8 4.8 78.8Z",
    ),
];
/// The same from the back.
const BACK: [(Option<Muscle>, &str); 21] = [
    (
        Some(Muscle::UpperBack),
        "M0.5 12.6 C0.5 12.6 2.4 12.8 2.4 12.8 C2.4 12.8 2.3 14.3 2.7 15 C3.1 15.7 3.7 16.5 4.6 \
         17 C5.5 17.5 7.3 17.9 8.2 18.2 C9.1 18.5 10.2 18.8 10.2 18.8 C10.2 18.8 8.6 19.4 7.6 \
         19.6 C6.6 19.8 5.2 19.9 4 19.9 C2.8 19.9 0.5 19.7 0.5 19.7 C0.5 19.7 0.5 12.6 0.5 \
         12.6Z",
    ),
    (
        Some(Muscle::UpperBack),
        "M0.5 20.4 C0.5 20.4 2.9 20.6 4 20.6 C5.2 20.6 7.4 20.3 7.4 20.3 C7.4 20.3 5.8 22 5.2 \
         23 C4.6 24 4.1 25.1 3.6 26.4 C3.1 27.7 2.7 29.2 2.2 30.6 C1.7 32 0.5 35 0.5 35 C0.5 35 \
         0.5 20.4 0.5 20.4Z",
    ),
    (
        Some(Muscle::UpperBack),
        "M8.2 20.9 C8.2 20.9 9.3 21.9 9.8 22.6 C10.3 23.3 10.9 24.5 11 25.2 C11.1 25.9 10.6 \
         26.6 10.6 26.6 C10.6 26.6 8.6 26.6 7.6 26.6 C6.6 26.6 4.3 26.8 4.3 26.8 C4.3 26.8 5.2 \
         24.6 5.8 23.6 C6.5 22.6 8.2 20.9 8.2 20.9Z",
    ),
    (
        Some(Muscle::UpperBack),
        "M4 27.5 C4 27.5 6.3 27.3 7.4 27.3 C8.6 27.3 10.9 27.3 10.9 27.3 C10.9 27.3 11.4 28.6 \
         10.7 29 C10 29.4 8.3 29.4 7 29.6 C5.7 29.8 3.1 30 3.1 30 C3.1 30 4 27.5 4 27.5Z",
    ),
    (
        Some(Muscle::Shoulders),
        "M9.1 20.1 C9.1 20.1 10.8 19.3 11.4 19.4 C12 19.5 12.4 19.9 12.6 20.4 C12.8 20.9 12.8 \
         21.9 12.6 22.6 C12.5 23.3 11.7 24.8 11.7 24.8 C11.7 24.8 10.9 23.4 10.5 22.6 C10.1 \
         21.8 9.1 20.1 9.1 20.1Z",
    ),
    (
        Some(Muscle::Shoulders),
        "M13.2 19.8 C13.2 19.8 14.2 21.1 14.5 22 C14.8 22.9 15 24 15 25 C15 26 14.6 28.2 14.6 \
         28.2 C14.6 28.2 13.5 27.9 13 27.6 C12.6 27.3 11.9 26.2 11.9 26.2 C11.9 26.2 12.9 24.5 \
         13.1 23.4 C13.3 22.3 13.2 19.8 13.2 19.8Z",
    ),
    (
        Some(Muscle::Triceps),
        "M12.4 28.2 C12.4 28.2 13.3 29.2 13.6 30 C14 30.8 14.2 31.9 14.5 33 C14.8 34.1 15.3 \
         36.8 15.3 36.8 C15.3 36.8 14.6 37.2 14.2 36.6 C13.8 36 13.4 34.3 13 33.2 C12.7 32.1 \
         12.2 31 12.1 30.2 C12 29.4 12.4 28.2 12.4 28.2Z",
    ),
    (
        Some(Muscle::Triceps),
        "M13.5 28.6 C13.5 28.6 14.7 28.6 15.2 29.2 C15.7 29.8 16.3 31 16.6 32 C16.9 33 16.9 \
         34.2 16.9 35 C16.9 35.8 16.4 36.6 16.4 36.6 C16.4 36.6 15.6 34.9 15.3 34 C15 33.1 14.9 \
         32.1 14.6 31.2 C14.3 30.3 13.5 28.6 13.5 28.6Z",
    ),
    (
        Some(Muscle::Forearms),
        "M17.2 37.8 C17.2 37.8 18.3 39.6 18.8 40.6 C19.3 41.6 19.7 42.7 20 44 C20.3 45.3 20.7 \
         48.6 20.7 48.6 C20.7 48.6 19.7 46.8 19.2 45.8 C18.7 44.8 18 43.7 17.6 42.6 C17.2 41.5 \
         16.7 40.2 16.6 39.4 C16.5 38.6 17.2 37.8 17.2 37.8Z",
    ),
    (
        Some(Muscle::Forearms),
        "M15 38.6 C15.3 38.8 16 40.4 16.5 41.4 C17.1 42.4 17.7 43.7 18.3 44.8 C18.9 45.9 19.5 \
         47.2 19.9 48.2 C20.3 49.2 20.6 51 20.6 51 C20.6 51 20 51.1 19.6 50.4 C19.2 49.7 18.6 \
         47.8 18 46.6 C17.4 45.4 16.5 44.2 16 43.2 C15.5 42.2 15 41.2 14.8 40.4 C14.6 39.6 14.7 \
         38.4 15 38.6Z",
    ),
    (
        Some(Muscle::Lats),
        "M2.8 30.8 C2.8 30.8 5.5 30.5 6.8 30.3 C8.1 30.1 10.6 29.7 10.6 29.7 C10.6 29.7 10.7 \
         31.8 10.5 33 C10.3 34.2 10 35.7 9.6 37 C9.2 38.3 8.7 39.6 8.2 40.6 C7.7 41.6 6.5 43 \
         6.5 43 C6.5 43 5.2 41 4.4 39.6 C3.6 38.2 1.9 34.4 1.9 34.4 C1.9 34.4 2.8 30.8 2.8 \
         30.8Z",
    ),
    (
        Some(Muscle::LowerBack),
        "M0.5 36.2 C0.5 36.2 1.5 35.4 1.5 35.4 C1.5 35.4 3.1 38.4 3.8 39.8 C4.6 41.2 5.7 42.5 6 \
         43.8 C6.4 45.1 5.9 47.4 5.9 47.4 C5.9 47.4 4.1 47.7 3.2 48.2 C2.3 48.7 0.5 50.6 0.5 \
         50.6 C0.5 50.6 0.5 36.2 0.5 36.2Z",
    ),
    (
        Some(Muscle::Obliques),
        "M6.7 43.8 C6.7 43.8 8.6 40.9 8.6 40.9 C8.6 40.9 8.4 43 8.5 44 C8.6 45.1 9.3 46.7 9 \
         47.2 C8.7 47.7 6.6 47 6.6 47 C6.6 47 6.7 43.8 6.7 43.8Z",
    ),
    (
        Some(Muscle::Glutes),
        "M6 48 C6 48 8.6 47.6 9.4 48.2 C10.2 48.8 10.6 50.4 10.9 51.6 C11.3 52.8 11.5 55.4 11.5 \
         55.4 C11.5 55.4 10.3 53.1 9.6 52.2 C8.9 51.3 8.3 50.7 7.4 50.2 C6.5 49.7 4 49.2 4 49.2 \
         C4 49.2 6 48 6 48Z",
    ),
    (
        Some(Muscle::Glutes),
        "M0.5 51.4 C1 49.9 2.3 49.9 3.4 49.8 C4.5 49.7 5.9 50.1 7 50.7 C8.1 51.3 9.3 52.4 10 \
         53.4 C10.7 54.5 11.1 55.9 11 57 C10.9 58.1 10.1 59.3 9.2 60 C8.3 60.7 6.8 60.9 5.6 61 \
         C4.4 61.1 2.8 60.8 2 60.4 C1.2 60 0.8 60.1 0.5 58.6 C0.3 57.1 0 52.9 0.5 51.4Z",
    ),
    (
        Some(Muscle::Hamstrings),
        "M2.4 61.6 C2.4 61.6 4 61.8 4.6 61.8 C5.3 61.8 6.3 61.6 6.3 61.6 C6.3 61.6 6.8 64.4 6.9 \
         66 C7 67.6 7.1 69.4 6.9 71 C6.7 72.6 5.8 75.4 5.8 75.4 C5.8 75.4 5.1 73.7 4.8 72.4 \
         C4.5 71.1 4.2 69.4 3.8 67.6 C3.4 65.8 2.4 61.6 2.4 61.6Z",
    ),
    (
        Some(Muscle::Hamstrings),
        "M6.9 61.5 C6.9 61.5 8.5 61.3 9.2 60.9 C9.9 60.5 11.3 59.2 11.3 59.2 C11.3 59.2 11.5 \
         62.3 11.3 64 C11.2 65.7 10.7 67.5 10.4 69.4 C10.1 71.3 9.4 75.2 9.4 75.2 C9.4 75.2 8.5 \
         73.4 8.2 72 C7.9 70.6 7.7 68.8 7.5 67 C7.3 65.3 6.9 61.5 6.9 61.5Z",
    ),
    (
        Some(Muscle::Calves),
        "M6.6 77.2 C6.6 77.2 5.6 77 5.2 77.6 C4.8 78.2 4.4 79.4 4.3 80.6 C4.2 81.8 4.2 83.4 4.4 \
         84.6 C4.6 85.8 5.2 87.3 5.6 87.6 C6 87.9 6.4 87.3 6.6 86.4 C6.8 85.5 6.8 83.5 6.8 82 \
         C6.8 80.5 6.6 77.2 6.6 77.2Z",
    ),
    (
        Some(Muscle::Calves),
        "M7.3 77.2 C7.3 77.2 8.5 77.2 8.9 77.8 C9.4 78.4 9.9 79.8 10 81 C10.2 82.2 10 83.9 9.8 \
         85 C9.6 86.1 9 87.4 8.6 87.6 C8.2 87.8 7.8 87.1 7.6 86.2 C7.4 85.3 7.4 83.5 7.3 82 \
         C7.3 80.5 7.3 77.2 7.3 77.2Z",
    ),
    (
        Some(Muscle::Calves),
        "M5 88 C5 88 6.1 88.1 6.4 88.6 C6.7 89.1 6.8 90 6.8 91 C6.9 92 6.7 94.4 6.7 94.4 C6.7 \
         94.4 5.9 93.5 5.6 92.4 C5.3 91.3 5 88 5 88Z",
    ),
    (
        Some(Muscle::Calves),
        "M9.2 88.2 C9.2 88.2 8.1 88 7.8 88.4 C7.5 88.8 7.5 89.6 7.4 90.6 C7.3 91.6 7.3 94.4 7.3 \
         94.4 C7.3 94.4 8.1 93.2 8.4 92.2 C8.7 91.2 9.2 88.2 9.2 88.2Z",
    ),
];
/// How far the two bodies stand from the middle, on the field.
const ASIDE: f32 = 26.8;
/// How wide the field is with both.
const WIDE: f32 = 106.;

fn parts(side: usize) -> &'static [(Option<Muscle>, &'static str)] {
    if side == 0 { &FRONT } else { &BACK }
}
/// How far a point is from a closed shape. Nothing when it is inside.
fn distance(line: &[Point], at: Point) -> f32 {
    let (mut inside, mut near) = (false, f32::MAX);
    let next = line.iter().cycle().skip(1);
    for (a, b) in line.iter().zip(next) {
        let (dx, dy) = (b.x - a.x, b.y - a.y);
        if (a.y > at.y) != (b.y > at.y) && at.x < a.x + (at.y - a.y) / dy * dx {
            inside = !inside;
        }
        let long = (dx * dx + dy * dy).max(1e-6);
        let k = (((at.x - a.x) * dx + (at.y - a.y) * dy) / long).clamp(0., 1.);
        near = near.min((a.x + dx * k - at.x).hypot(a.y + dy * k - at.y));
    }
    if inside { 0. } else { near }
}

impl MuscleMap {
    const EASES: usize = 14;
    /// A body that rested.
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            id: WidgetId::next(),
            card: GlanceCard::new(),
            controls: Controls::default(),
            beat: Beat::default(),
            ease: eases(),
            name: name.into(),
            loads: [0.; 14],
            notes: Default::default(),
            shown: 0,
            before: None,
            words: MuscleWords::default(),
            places: Story::default(),
        }
    }
    /// The load of a muscle from 0 to 1, and a note such as "2 days ago". The muscle with the
    /// most load is shown.
    #[must_use]
    pub fn with_load(mut self, muscle: Muscle, load: f32, note: impl Into<String>) -> Self {
        self.set_load(muscle, load, note);
        let most = |i: &usize| (self.loads[*i] * 1000.) as i32;
        self.shown = (0..14).rev().max_by_key(most).unwrap_or(0);
        self
    }
    /// Other words.
    #[must_use]
    pub fn with_words(mut self, words: MuscleWords) -> Self {
        self.words = words;
        self
    }
    /// The load of a muscle from 0 to 1, and a note such as "2 days ago".
    pub fn set_load(&mut self, muscle: Muscle, load: f32, note: impl Into<String>) {
        self.loads[muscle as usize] = part(load);
        self.notes[muscle as usize] = note.into();
    }
    /// More load, for example after a set.
    pub fn add_load(&mut self, muscle: Muscle, load: f32) {
        let i = muscle as usize;
        self.loads[i] = part(self.loads[i] + sound(load, 0.));
    }
    /// The load of a muscle.
    #[must_use]
    pub fn load(&self, muscle: Muscle) -> f32 {
        self.loads[muscle as usize]
    }
    /// The muscle that is shown.
    #[must_use]
    pub fn shown(&self) -> Muscle {
        Muscle::ALL[self.shown]
    }
    /// Shows another one.
    pub fn set_shown(&mut self, muscle: Muscle) {
        self.shown = muscle as usize;
    }
    card_methods!();

    fn known(&self) -> bool {
        self.card.state().has_value()
    }
    fn aims(&self) -> [f32; Self::EASES] {
        self.loads
    }
    fn runs(&self) -> Option<f32> {
        None
    }
    fn pass(&mut self, _: f32) {}
    fn aloud(&self) -> String {
        String::new()
    }
    fn act(&mut self, act: Act) {
        match act {
            Act::Drag(_, pos) => {
                self.before.get_or_insert(self.shown);
                if let Some(i) = self.muscle_at(pos) {
                    self.shown = i;
                }
            }
            Act::Drop(_) => self.before = None,
            Act::Undo(_) => self.shown = self.before.take().unwrap_or(self.shown),
            Act::Step(_, n) => self.shown = (self.shown as i32 + n as i32).rem_euclid(14) as usize,
            Act::End(_, most) => self.shown = if most { 13 } else { 0 },
            Act::Set(_, to) => self.shown = (to - 1.).clamp(0., 13.).round() as usize,
            Act::Press(_) => {}
        }
    }
    /// The scale of the picture, and the middle of each body.
    fn bodies(r: Rect) -> (f32, [Point; 2]) {
        let step = (r.height / 100.).min(r.width / WIDE);
        let y = r.y + (r.height - step * 100.) * 0.5;
        let at = |side: f32| Point::new(r.center().x + side * ASIDE * step, y);
        (step, [at(-1.), at(1.)])
    }
    /// The muscle under a point, or the nearest one beside it.
    fn muscle_at(&self, pos: Point) -> Option<usize> {
        let place = self.places.place(PICTURE);
        let (step, bodies) = Self::bodies(place);
        let side = usize::from(pos.x > place.center().x);
        let o = bodies[side];
        let at = Point::new(((pos.x - o.x) / step).abs(), (pos.y - o.y) / step);
        let all = parts(side).iter().filter_map(|(muscle, path)| {
            let far = |line: Vec<Point>| distance(&line, at);
            let far = shape(path, Point::new, 1.).into_iter().map(far);
            Some(((*muscle)? as usize, far.fold(f32::MAX, f32::min)))
        });
        let best = all.min_by(|a, b| a.1.total_cmp(&b.1))?;
        (best.1 < 5.).then_some(best.0)
    }
    fn load_words(&self, i: usize) -> &str {
        let step = match self.loads[i] {
            v if v < 0.08 => 0,
            v if v < 0.4 => 1,
            v if v < 0.75 => 2,
            _ => 3,
        };
        &self.words.loads[step]
    }
    fn detail(&self) -> String {
        let (load, note) = (self.load_words(self.shown), &self.notes[self.shown]);
        if note.is_empty() {
            load.to_owned()
        } else {
            format!("{load}  ·  {note}")
        }
    }
    fn summary(&self) -> String {
        if !self.known() {
            return self.name.clone();
        }
        let muscle = &self.words.muscles[self.shown];
        super::spoken([self.name.as_str(), muscle, self.load_words(self.shown)])
    }

    fn arrange(&mut self, r: Rect, ctx: &UiContext<'_>) {
        self.places = Story::arrange_with(&mut self.card, r, ctx, Wants::default(), false);
        self.controls.start();
        if self.card.size() == GlanceSize::Large && self.known() {
            let words = super::spoken([self.words.muscles[self.shown].as_str(), &self.detail()]);
            let deed = Deed::Turn([self.shown as f64 + 1., 1., 14., 1.], words);
            let place = self.places.place(PICTURE);
            self.controls.add(MAP, place, &self.words.map, deed, true);
            self.controls.follow();
        }
    }
    fn paint_parts(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>, seen: f32) {
        let t = ctx.theme;
        self.paint_body(c, self.card.drawn(PICTURE), ctx);
        let known = self.known();
        let muscle = &self.words.muscles[self.shown];
        let large = self.card.size() == GlanceSize::Large;
        let mut told = Told {
            name: if large && known {
                muscle.clone()
            } else {
                self.name.clone()
            },
            value: if known { muscle.clone() } else { "–".into() },
            short: self.load_words(self.shown).to_owned(),
            more: String::new(),
            detail: if known {
                self.detail()
            } else {
                self.name.clone()
            },
        };
        if known && self.card.size() == GlanceSize::Medium {
            told.name = self.load_words(self.shown).to_owned();
        }
        let news = &self.notes[self.shown];
        paint_news(c, &self.card, &self.places, (&mut told, news), t, seen);
        if large && known {
            self.paint_scale(c, &told.name, t, seen);
        }
    }

    /// The color of a load.
    fn tone(&self, load: f32, ink: &Tones<'_>) -> Color {
        let rested = ink
            .t
            .palette
            .neutral_scale
            .step(if ink.dark { 8 } else { 6 });
        if load <= 0.01 || !self.known() {
            return rested;
        }
        let hot = ink.state.tint(warm(ink.t, 0.1 + 0.9 * load), ink.t);
        rested.mix(hot, 0.35 + 0.65 * load)
    }
    /// What the colors mean, beside the name when there is room.
    fn paint_scale(&self, c: &mut Canvas<'_>, name: &str, t: &Theme, seen: f32) {
        let (ink, s) = (Tones::new(t, &self.card), t.spacing);
        let (size, weight) = (t.type_scale.label, FontWeight::Regular);
        let wide = |words: &str| font::measure_text(words, size, weight).width.ceil();
        let [least, .., most] = &self.words.loads;
        let (side, gap) = (s.s3, s.s0_5);
        let row = side * 4. + gap * 3.;
        let all = wide(least) + wide(most) + row + s.s2 * 2.;
        let title = self.card.drawn(TITLE);
        let taken = font::measure_text(name, t.type_scale.heading, FontWeight::SemiBold).width;
        if taken + s.s4 + all > title.width {
            return;
        }
        let mut x = title.right() - all;
        let muted = t.palette.muted.with_alpha(seen);
        for words in [Some(least), None, Some(most)] {
            if let Some(words) = words {
                let r = Rect::new(x, title.y, wide(words), title.height);
                text(c, t, r, words, (size, weight), muted, 0.);
                x = r.right() + s.s2;
                continue;
            }
            for load in [0., 0.25, 0.6, 1.] {
                let r = Rect::new(x, title.center().y - side * 0.5, side, side);
                let tone = self.tone(load, &ink).with_alpha(seen);
                c.fill_rounded_rect(r, CornerRadii::all(t.radii.sm.min(side * 0.25)), tone);
                x += side + gap;
            }
            x += s.s2 - gap;
        }
    }

    fn paint_body(&self, c: &mut Canvas<'_>, r: Rect, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        let p = &t.palette;
        let ink = Tones::new(t, &self.card);
        let (step, bodies) = Self::bodies(r);
        let loads = self.now();
        let neutral = |dark, pale| p.neutral_scale.step(if ink.dark { dark } else { pale });
        let (skin, relief) = (neutral(5, 3), neutral(6, 4));
        let look = self.controls.look(self.id, MAP, ctx);
        let marks = self.card.size() == GlanceSize::Large && self.known();
        let over = self.controls.over().and_then(|pos| self.muscle_at(pos));
        for (side, o) in bodies.into_iter().enumerate() {
            let at = |k: f32, p: &Point| Point::new(o.x + p.x * k * step, o.y + p.y * step);
            // One piece, without a seam in the middle.
            for half in shape(OUTLINE[side], Point::new, step) {
                let right = half.iter().map(|p| at(1., p));
                let left = half.iter().rev().map(|p| at(-1., p));
                let whole: Vec<_> = right.chain(left).collect();
                c.fill_polygon(&whole, skin);
            }
            let mut chosen = Vec::new();
            for (muscle, path) in parts(side) {
                let i = muscle.map(|m| m as usize);
                let mut tone = i.map_or(relief, |i| self.tone(loads[i], &ink));
                if marks && i.is_some() && i == over {
                    tone = tone.mix(p.text, 0.16);
                }
                for half in shape(path, Point::new, step) {
                    for k in [1., -1.] {
                        let part: Vec<_> = half.iter().map(|p| at(k, p)).collect();
                        c.fill_polygon(&part, tone);
                        if marks && i == Some(self.shown) {
                            chosen.push((part, tone));
                        }
                    }
                }
            }
            let (width, color) = if look.focus {
                (t.focus_width, p.focus)
            } else {
                (t.input_border_width(), p.text)
            };
            // One line around the whole muscle, and none between its pieces.
            let gap = 0.8 * step;
            for (width, color) in [(gap + width * 2., color), (gap, skin)] {
                for (part, _) in &chosen {
                    let around: Vec<_> = part.iter().chain(part.first()).copied().collect();
                    crate::widgets::fields::draw_way(c, &around, width, color);
                }
            }
            for (part, tone) in chosen {
                c.fill_polygon(&part, tone);
            }
        }
    }
}
live_card!(MuscleMap);
