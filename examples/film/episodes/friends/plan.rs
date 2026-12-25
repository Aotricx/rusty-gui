//! When everything happens, in seconds. Picture and sound read the same numbers.
//! At 120 beats a minute a beat is 0.5 s, and a bar is 2 s.
pub const HOOK: f32 = 0.75;
pub const CODE: f32 = 2.0;
pub const LISTEN: f32 = 3.5;
pub const THINK: f32 = 4.5;
pub const SPEAK: f32 = 5.5;
pub const BROUGHT: f32 = 6.75;
pub const NUMBER: f32 = 7.5;
pub const FRIENDS: f32 = 9.0;
pub const ALL: f32 = 24.0;
pub const END: f32 = 28.0;
pub const LONG: f32 = 31.0;

/// Friends that are met together, and how they stand: rows in a tall frame, rows in a wide one.
pub struct Chapter {
    pub at: f32,
    pub tall: &'static [&'static [usize]],
    pub wide: &'static [&'static [usize]],
}
const fn one(at: f32, rows: &'static [&'static [usize]]) -> Chapter {
    Chapter {
        at,
        tall: rows,
        wide: rows,
    }
}
pub const CHAPTERS: [Chapter; 9] = [
    one(FRIENDS, &[&[5]]),
    one(10.75, &[&[12]]),
    Chapter {
        at: 12.5,
        tall: &[&[2, 3], &[1], &[4]],
        wide: &[&[2, 1, 3], &[4]],
    },
    one(15.0, &[&[10], &[6]]),
    Chapter {
        at: 16.5,
        tall: &[&[7], &[8], &[9]],
        wide: &[&[7], &[8, 9]],
    },
    Chapter {
        at: 18.5,
        tall: &[&[15], &[16]],
        wide: &[&[15, 16]],
    },
    one(20.5, &[&[11]]),
    Chapter {
        at: 21.5,
        tall: &[&[13], &[14]],
        wide: &[&[13, 14]],
    },
    one(22.75, &[&[17]]),
];
/// The chapter a friend is in. The first and the last friend are in none.
pub fn chapter(friend: usize) -> Option<usize> {
    CHAPTERS
        .iter()
        .position(|c| c.tall.iter().any(|r| r.contains(&friend)))
}

pub const WIPE: (f32, f32) = (9.35, 10.0);
pub const DIAL: (f32, f32) = (11.0, 11.6);
pub const RECORD: (f32, f32) = (12.7, 14.0);
pub const PLAY: f32 = 14.4;
/// The digits of the code are typed at these times.
pub const DIGITS: [f32; 4] = [15.25, 15.375, 15.5, 15.75];
pub const TAG: &str = "rust";
pub fn letter(i: usize) -> f32 {
    16.6 + i as f32 * 0.075
}
pub const TAG_IN: f32 = 17.0;
pub const STARS: [f32; 5] = [17.125, 17.25, 17.375, 17.4375, 17.5];
pub const RANGE: (f32, f32) = (17.65, 17.95);
pub const CARRY: (f32, f32) = (18.75, 19.25);
pub const TOASTS: [f32; 3] = [19.3, 19.42, 19.55];
pub const DAYS: (f32, f32) = (20.75, 21.15);
pub const TOUR: [f32; 2] = [23.0, 23.5];
/// The last four beats: everybody together.
pub const PULSES: [f32; 4] = [26.0, 26.5, 27.0, 27.5];

/// A color the whole room takes on. It spreads from a friend, and everybody it reaches wears it.
#[derive(Debug, Clone, Copy)]
pub struct Mood {
    pub at: f32,
    /// Where it begins: a friend, and how far beside its middle in its widths. `None` is the orb.
    pub from: Option<(usize, f32)>,
    /// One of Rusty GUI's own themes.
    pub theme: &'static str,
    pub light: bool,
    /// How fast it spreads, and when it is everywhere.
    pub fast: f32,
    pub over: f32,
}
const fn mood(at: f32, from: usize, side: f32, theme: &'static str, light: bool) -> Mood {
    Mood {
        at,
        from: Some((from, side)),
        theme,
        light,
        fast: 1.,
        over: 0.7,
    }
}
const fn pulse(at: f32, theme: &'static str) -> Mood {
    Mood {
        at,
        from: None,
        theme,
        light: false,
        fast: 1.3,
        over: 0.5,
    }
}
pub const MOODS: [Mood; 10] = [
    Mood {
        at: -9.,
        from: None,
        theme: "lagoon",
        light: false,
        fast: 1.,
        over: 0.,
    },
    mood(WIPE.1 - 0.08, 5, 0.5, "lagoon", true),
    mood(DIAL.1, 12, 0., "iris", false),
    mood(DIGITS[3], 6, 0.4, "honey", false),
    mood(CARRY.1, 15, 0.25, "ocean", true),
    Mood {
        fast: 1.4,
        over: 0.4,
        ..mood(TOUR[1], 17, 0.2, "lagoon", false)
    },
    pulse(PULSES[0], "iris"),
    pulse(PULSES[1], "ocean"),
    pulse(PULSES[2], "honey"),
    pulse(PULSES[3], "lagoon"),
];
/// Whether most of the room is light at `t`.
pub fn is_day(t: f32) -> bool {
    MOODS
        .iter()
        .rev()
        .find(|m| m.at <= t)
        .is_some_and(|m| m.light)
}

/// The words the orb is made with.
pub const LINE: &str = "let me = Orb::new();";
/// When the letter `i` of [`LINE`] is typed.
pub fn typed(i: usize) -> f32 {
    CODE + 0.08 + i as f32 * 0.036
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
    /// Everybody at once.
    Pulse,
}
#[derive(Debug, Clone, Copy)]
pub struct Cue {
    pub at: f32,
    pub what: Sound,
    pub step: usize,
}

pub fn cues() -> Vec<Cue> {
    let mut out = Vec::new();
    let mut add = |at, what, step| out.push(Cue { at, what, step });
    for (i, c) in LINE.chars().enumerate() {
        if c != ' ' {
            add(typed(i), Sound::Type, i);
        }
    }
    CHAPTERS
        .iter()
        .enumerate()
        .for_each(|(i, c)| add(c.at, Sound::Fly, i));
    for m in &MOODS[1..] {
        let what = match (m.from, m.light) {
            (None, _) => Sound::Pulse,
            // Gold is dark too, but it opens the room.
            _ if m.light || m.theme == "honey" => Sound::Open,
            _ => Sound::Close,
        };
        add(m.at, what, 0);
    }
    for (at, step) in [
        (WIPE.0, 0),
        (DIAL.0, 1),
        (DIAL.1, 2),
        (RECORD.0, 2),
        (RECORD.1, 0),
        (PLAY, 1),
        (TAG_IN, 3),
        (RANGE.0, 1),
        (CARRY.0, 0),
        (DAYS.0, 0),
        (DAYS.1, 2),
        (TOUR[0], 1),
        (TOUR[1], 3),
    ] {
        add(at, Sound::Press, step);
    }
    DIGITS
        .iter()
        .enumerate()
        .for_each(|(i, t)| add(*t, Sound::Note, i));
    (0..TAG.len()).for_each(|i| add(letter(i), Sound::Type, i));
    STARS
        .iter()
        .enumerate()
        .for_each(|(i, t)| add(*t, Sound::Note, i));
    add(CARRY.1, Sound::Drop, 0);
    TOASTS
        .iter()
        .enumerate()
        .for_each(|(i, t)| add(*t, Sound::Note, i + 2));
    out
}
