//! When everything happens, in beats. Picture, sound and the drum card read the same numbers.

/// One beat at 128 a minute, in seconds.
pub const BEAT: f32 = 60. / 128.;
pub const BPM: f32 = 128.;
/// The second at which a beat is.
pub const fn at(beat: f32) -> f32 {
    beat * BEAT
}
/// The scenes, each from its beat to that of the next one.
pub const BURST: f32 = 0.;
pub const TUNNEL: f32 = 8.;
pub const SIZES: f32 = 16.;
pub const ROUND: f32 = 24.;
pub const HAND: f32 = 32.;
pub const LAMP: f32 = 44.;
pub const HEART: f32 = 52.;
pub const PRINT: f32 = 60.;
pub const WALL: f32 = 68.;
pub const END: f32 = 74.;
pub const LONG: f32 = 80.;

/// The finger starts the loop, and from here on the drum card gives the beat.
pub const PLAY: f32 = 4.;
/// Pads the finger strikes before that: beat, pad.
pub const STRIKES: [(f32, usize); 6] = [(0., 0), (1., 1), (2., 0), (2.5, 4), (3., 1), (3.5, 6)];
/// The loop of the drum card: name, color, and the sixteenths at which each pad plays.
pub const PADS: [(&str, usize, &[usize]); 8] = [
    ("Kick", 1, &[0, 4, 8, 12]),
    ("Clap", 6, &[4, 12]),
    ("Snare", 4, &[7, 15]),
    ("Rim", 0, &[3, 6, 11]),
    ("Hat", 2, &[2, 6, 10, 14]),
    ("Open", 5, &[14]),
    ("Tom", 3, &[13, 15]),
    ("Bell", 7, &[0, 3, 10]),
];
/// Small, medium, large.
pub const GROWS: [f32; 3] = [SIZES, SIZES + 2., SIZES + 4.];
/// Each time another card is in front.
pub const TURNS: [f32; 6] = [
    ROUND,
    ROUND + 1.,
    ROUND + 2.,
    ROUND + 3.,
    ROUND + 4.,
    ROUND + 6.,
];
/// The same finger on four cards.
pub const SWEEPS: [f32; 4] = [HAND, HAND + 3., HAND + 6., HAND + 9.];
/// The lamp fills the wall with day, and a tap brings the night.
pub const DAY: f32 = LAMP + 0.5;
pub const NIGHT: f32 = LAMP + 4.;
/// The last layer of the vase.
pub const DONE: f32 = WALL;
/// Light and dark run over the whole wall.
pub const WAVES: [f32; 2] = [WALL + 2., WALL + 4.];
/// The last hit. After it the camera goes back to where the film begins.
pub const LAST: f32 = END + 4.;

/// What is said, and when.
#[derive(Debug, Clone, Copy)]
pub struct Say {
    pub from: f32,
    pub to: f32,
    pub lines: &'static [&'static str],
}
const fn say(from: f32, to: f32, lines: &'static [&'static str]) -> Say {
    Say { from, to, lines }
}
pub const SAID: [Say; 15] = [
    say(0.3, 3.6, &["These are", "widgets."]),
    say(4., 7.2, &["Real ones."]),
    say(8.3, 10.8, &["42 cards."]),
    say(11., 13.6, &["All live."]),
    say(16., 17.6, &["Small."]),
    say(18., 19.6, &["Medium."]),
    say(20., 22.4, &["Large."]),
    say(24.2, 31.4, &["It all moves."]),
    say(32.2, 43.2, &["Touch it."]),
    say(DAY + 0.3, NIGHT - 0.3, &["Day."]),
    say(NIGHT + 0.2, HEART - 0.6, &["Night."]),
    say(HEART + 0.4, HEART + 3.6, &["Pure Rust."]),
    say(HEART + 4., PRINT - 0.4, &["No dependencies."]),
    say(PRINT + 0.6, WALL - 1.4, &["Free."]),
    say(END, 99., &["rusty-gui"]),
];
pub const ADDRESS: &str = "aotricx.dev/rusty-gui";
