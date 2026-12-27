//! When everything happens, in seconds, and where every card lives. Picture and sound read the
//! same numbers. At 120 beats a minute a beat is 0.5 s, and a bar is 2 s.
use rusty_gui::GlanceSize::{self, Large, Medium, Small};

pub const ALARM: usize = 0;
pub const WEATHER: usize = 1;
pub const WAY: usize = 2;
pub const LOCK: usize = 3;
pub const WARMTH: usize = 4;
pub const RUN: usize = 5;
pub const MUSIC: usize = 6;
pub const SUMMER: usize = 7;

/// When the camera is at each of the eight.
pub const AT: [f32; 8] = [0., 4.5, 9., 13., 17., 21.5, 26., 30.5];
pub const BOARD: f32 = 35.5;
pub const NAME: f32 = 38.;
pub const LONG: f32 = 42.5;
/// When a card becomes medium, and large.
pub fn grows(i: usize) -> (f32, f32) {
    if i == ALARM {
        (0.75, 1.5)
    } else {
        (AT[i] + 0.5, AT[i] + 1.)
    }
}
/// When a card goes back to its place on the board.
pub fn goes(i: usize) -> f32 {
    AT.get(i + 1).copied().unwrap_or(BOARD) - 0.2
}

pub const STOP: f32 = 3.;
/// The finger goes through the hours of the day, and lets go.
pub const HOURS: (f32, f32) = (6.25, 7.75);
pub const HOURS_END: f32 = 8.4;
pub const ASK: f32 = 15.;
pub const LOCKED: f32 = 15.5;
pub const DIAL: (f32, f32) = (18.5, 20.);
pub const WARM: (f64, f64) = (18., 22.5);
pub const PLAY: f32 = 27.5;
/// The days run from here to the island.
pub const DAYS: (f32, f32) = (32., 34.25);
pub const DAY_COUNT: u32 = 43;
/// How many days are left at `t`. They run faster and faster, and the last ones slowly.
pub fn days(t: f32) -> u32 {
    let k = ((t - DAYS.0) / (DAYS.1 - DAYS.0)).clamp(0., 1.);
    let k = 0.35 * k + 0.65 * k * k * (3. - 2. * k);
    DAY_COUNT - (k * DAY_COUNT as f32 + 0.001) as u32
}
/// A heart that keeps the time of the music.
pub const HEART: f32 = 0.5;
/// Gold light and daylight for everybody on the board.
pub const WAVES: [f32; 2] = [37., 39.];

/// Light that spreads over the room, and everybody it reaches wears it.
#[derive(Debug, Clone, Copy)]
pub struct Mood {
    pub at: f32,
    pub from: usize,
    pub light: bool,
}
pub const MOODS: [Mood; 5] = [
    Mood {
        at: -9.,
        from: ALARM,
        light: false,
    },
    Mood {
        at: STOP,
        from: ALARM,
        light: true,
    },
    Mood {
        at: AT[RUN] + 0.5,
        from: RUN,
        light: false,
    },
    Mood {
        at: WAVES[0],
        from: SUMMER,
        light: true,
    },
    Mood {
        at: WAVES[1],
        from: RUN,
        light: false,
    },
];
/// How long a color needs until it is everywhere.
pub const OVER: f32 = 0.8;

/// What is said beside a card: the time of the day, and a few words.
#[derive(Debug, Clone, Copy)]
pub struct Say {
    pub at: f32,
    pub to: f32,
    pub clock: &'static str,
    /// Lines in a wide picture. A tall one has them in one or two.
    pub lines: &'static [&'static str],
}
const fn say(at: f32, to: f32, clock: &'static str, lines: &'static [&'static str]) -> Say {
    Say {
        at,
        to,
        clock,
        lines,
    }
}
pub const SAID: [Say; 9] = [
    say(-2., 4.3, "7:00 AM", &["Morning."]),
    say(4.7, 8.8, "7:20 AM", &["Rain tonight."]),
    say(9.2, 12.8, "8:05 AM", &["Off to work."]),
    say(13.2, LOCKED - 0.25, "8:40 AM", &["Did I lock", "the door?"]),
    say(LOCKED, 16.8, "8:40 AM", &["Now I did."]),
    say(17.2, 21.3, "5:30 PM", &["Warm it up."]),
    say(21.7, 25.8, "6:30 PM", &["Run."]),
    say(26.2, 30.3, "8:15 PM", &["Rest."]),
    say(30.7, 35.2, "10:00 PM", &["Soon."]),
];

/// A place on the board: column, row, and the size there.
pub type Home = (usize, usize, GlanceSize);
pub struct Board {
    pub columns: usize,
    pub rows: usize,
    /// The eight, in the order of the day.
    pub day: [Home; 8],
    /// Everybody else, by the name of the sample.
    pub others: &'static [(&'static str, Home)],
}
pub const WIDE: Board = Board {
    columns: 8,
    rows: 4,
    day: [
        (2, 0, Small),
        (0, 0, Medium),
        (3, 0, Large),
        (0, 1, Small),
        (5, 1, Medium),
        (7, 0, Small),
        (5, 0, Medium),
        (0, 2, Large),
    ],
    others: &[
        ("timers", (1, 1, Medium)),
        ("match", (7, 1, Small)),
        ("ticker", (2, 2, Small)),
        ("world-hours", (3, 2, Medium)),
        ("energy", (5, 2, Medium)),
        ("light", (7, 2, Small)),
        ("budget", (2, 3, Medium)),
        ("washer", (4, 3, Small)),
        ("flight", (5, 3, Medium)),
        ("activity", (7, 3, Small)),
    ],
};
pub const TALL: Board = Board {
    columns: 5,
    rows: 5,
    day: [
        (4, 0, Small),
        (2, 0, Medium),
        (0, 0, Large),
        (2, 1, Small),
        (3, 1, Medium),
        (0, 2, Small),
        (1, 2, Medium),
        (3, 2, Large),
    ],
    others: &[
        ("timers", (0, 3, Medium)),
        ("match", (2, 3, Small)),
        ("world-hours", (0, 4, Medium)),
        ("ticker", (2, 4, Small)),
        ("energy", (3, 4, Medium)),
    ],
};
/// How wide and high a card is on the board.
pub fn body(size: GlanceSize) -> (f32, f32) {
    match size {
        Small => (160., 170.),
        Medium => (340., 170.),
        Large => (340., 360.),
    }
}
/// When everybody else comes to the board, one after the other.
pub fn joins(n: usize) -> f32 {
    BOARD + 0.25 + n as f32 * 0.125
}

/// What is touched: card, when the finger comes, presses, moves to, lets go, and where in the
/// large card, from and to.
#[derive(Debug, Clone, Copy)]
pub struct Touch {
    pub card: usize,
    pub press: f32,
    pub drag: (f32, f32),
    pub free: f32,
    pub from: (f32, f32),
    pub to: (f32, f32),
}
const fn tap(card: usize, at: f32, x: f32, y: f32) -> Touch {
    Touch {
        card,
        press: at,
        drag: (at, at),
        free: at + 0.12,
        from: (x, y),
        to: (x, y),
    }
}
/// The dial goes along its arc, so only its ends are here.
pub const TOUCHES: [Touch; 5] = [
    tap(ALARM, STOP, 292., 330.),
    Touch {
        card: WEATHER,
        press: HOURS.0 - 0.1,
        drag: HOURS,
        free: HOURS_END,
        from: (20., 292.),
        to: (190., 292.),
    },
    tap(LOCK, ASK, 170., 328.),
    Touch {
        card: WARMTH,
        press: DIAL.0 - 0.1,
        drag: DIAL,
        free: DIAL.1 + 0.15,
        from: (0., 0.),
        to: (0., 0.),
    },
    tap(MUSIC, PLAY, 170., 322.),
];
