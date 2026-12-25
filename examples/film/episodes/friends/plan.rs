//! When everything happens, in seconds. Picture and sound read the same numbers.
//! At 120 beats a minute a beat is 0.5 s, and a bar is 2 s.
pub const HOOK: f32 = 0.75;
pub const CODE: f32 = 2.5;
pub const LISTEN: f32 = 4.5;
pub const THINK: f32 = 6.0;
pub const SPEAK: f32 = 7.5;
pub const BROUGHT: f32 = 9.25;
pub const NUMBER: f32 = 10.0;
pub const FRIENDS: f32 = 11.5;
pub const LIGHT: f32 = 17.0;
pub const DARK: f32 = 25.5;
pub const ALL: f32 = 32.0;
pub const END: f32 = 35.5;
pub const LONG: f32 = 38.5;

/// When each friend is met. The first two are met before, the last one after.
pub const MEET: [(usize, f32); 16] = [
    (2, 11.5),
    (3, 13.0),
    (4, 14.0),
    (5, 15.5),
    (6, 17.5),
    (7, 18.5),
    (8, 20.0),
    (9, 21.0),
    (10, 22.0),
    (11, 23.0),
    (12, 24.5),
    (13, 26.0),
    (14, 27.0),
    (15, 28.0),
    (16, 29.5),
    (17, 30.5),
];

/// The words the orb is made with.
pub const LINE: &str = "let me = Orb::new();";
/// When the letter `i` of [`LINE`] is typed.
pub fn typed(i: usize) -> f32 {
    CODE + 0.12 + i as f32 * 0.042
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Sound {
    Type,
    Press,
    Note,
    Drop,
    Fly,
    /// It gets light.
    Open,
    /// It gets dark.
    Close,
}
#[derive(Debug, Clone, Copy)]
pub struct Cue {
    pub at: f32,
    pub what: Sound,
    pub step: usize,
}
/// The digits of the code are typed at these times.
pub const DIGITS: [f32; 6] = [17.75, 17.875, 18., 18.125, 18.25, 18.375];
pub const TAG: &str = "rust";
pub fn letter(i: usize) -> f32 {
    18.85 + i as f32 * 0.09
}
pub const TAG_IN: f32 = 19.4;
pub const STARS: [f32; 5] = [20.25, 20.375, 20.5, 20.625, 20.75];
pub const STEPS: [f32; 4] = [22.2, 22.4, 22.6, 22.8];
pub const TOASTS: [f32; 3] = [29.7, 29.95, 30.2];
pub const TOUR: [f32; 2] = [31., 31.5];

pub fn cues() -> Vec<Cue> {
    let mut out = Vec::new();
    let mut add = |at, what, step| out.push(Cue { at, what, step });
    for (i, c) in LINE.chars().enumerate() {
        if c != ' ' {
            add(typed(i), Sound::Type, i);
        }
    }
    for (i, (_, at)) in MEET.iter().enumerate() {
        add(*at, Sound::Fly, i);
    }
    add(11.9, Sound::Press, 2);
    add(14.5, Sound::Press, 1);
    add(16.0, Sound::Press, 0);
    add(LIGHT, Sound::Open, 0);
    DIGITS.iter().enumerate().for_each(|(i, t)| add(*t, Sound::Type, i));
    add(18.5, Sound::Note, 4);
    (0..TAG.len()).for_each(|i| add(letter(i), Sound::Type, i));
    add(TAG_IN, Sound::Press, 3);
    STARS.iter().enumerate().for_each(|(i, t)| add(*t, Sound::Note, i));
    add(21.25, Sound::Press, 1);
    STEPS.iter().enumerate().for_each(|(i, t)| add(*t, Sound::Note, i + 1));
    add(23.35, Sound::Press, 0);
    add(24.1, Sound::Press, 2);
    add(24.85, Sound::Press, 1);
    add(DARK, Sound::Close, 0);
    add(28.35, Sound::Press, 0);
    add(29.0, Sound::Drop, 0);
    TOASTS.iter().enumerate().for_each(|(i, t)| add(*t, Sound::Note, i + 2));
    TOUR.iter().enumerate().for_each(|(i, t)| add(*t, Sound::Press, i + 1));
    out
}
