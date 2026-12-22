//! Poses: the numbers a character is drawn from, and how each state moves them over time.
//!
//! A pose is a pure function of state, elapsed time and seed, so a test or a picture can ask for
//! any moment. Changing state blends from the pose on screen, whatever it was.
use super::ink::{chance, lerp};
use std::f32::consts::TAU;

/// What a [`Companion`](super::Companion) is doing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum CompanionState {
    /// Nothing to do. Breathes and blinks for a while, then stands still.
    #[default]
    Idle,
    /// Hearing you: a hand behind the ear and sound arriving.
    Listening,
    /// Working out an answer: looking up, hand on the chin, a thought in the air.
    Thinking,
    /// Busy at a small laptop.
    Working,
    /// Talking.
    Speaking,
    /// Needs you: waves, then keeps the hand raised.
    Waiting,
    /// Pleased with a result: three small hops, then a smile.
    Happy,
    /// Did not understand: tilted, one brow up.
    Confused,
    /// Sorry after a mistake: drooping, hands together.
    Sorry,
    /// Off duty.
    Asleep,
}
impl CompanionState {
    /// Every state, in a sensible order for a menu.
    pub const ALL: [Self; 10] = [
        Self::Idle,
        Self::Listening,
        Self::Thinking,
        Self::Working,
        Self::Speaking,
        Self::Waiting,
        Self::Happy,
        Self::Confused,
        Self::Sorry,
        Self::Asleep,
    ];
    /// Short words for the state, shown as the caption and read out as the value.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Idle => "Idle",
            Self::Listening => "Listening",
            Self::Thinking => "Thinking",
            Self::Working => "Working",
            Self::Speaking => "Talking",
            Self::Waiting => "Waiting for you",
            Self::Happy => "Happy",
            Self::Confused => "Confused",
            Self::Sorry => "Sorry",
            Self::Asleep => "Asleep",
        }
    }
    /// Whether the movement lasts as long as the state does. The others settle.
    #[must_use]
    pub const fn is_ongoing(self) -> bool {
        matches!(
            self,
            Self::Listening | Self::Thinking | Self::Working | Self::Speaking
        )
    }
}

macro_rules! pose {
    ($($(#[$note:meta])* $name:ident = $start:expr),* $(,)?) => {
        /// Every joint of a character. Lengths are hundredths of its box.
        #[derive(Clone, Copy, Debug, PartialEq)]
        pub(crate) struct Pose {
            $($(#[$note])* pub $name: f32,)*
            /// Phases of the small loops, `0..1`. They wrap, so a blend changes from one to the other halfway.
            pub beat: f32,
        }
        impl Default for Pose {
            fn default() -> Self {
                Self { $($name: $start,)* beat: 0. }
            }
        }
        impl Pose {
            /// Blends toward `to`.
            pub fn mix(&self, to: &Self, t: f32) -> Self {
                Self { $($name: lerp(self.$name, to.$name, t),)* beat: if t < 0.5 { self.beat } else { to.beat } }
            }
            /// Joints rounded to `1 / steps` of a unit, for telling whether a picture changed.
            pub fn each(&self, steps: f32, mut f: impl FnMut(i32)) {
                $(f((self.$name * steps).round() as i32);)*
                f((self.beat * 96.).round() as i32);
            }
        }
    };
}
pose! {
    /// Height above the ground.
    hop = 0.,
    /// Flattened (positive) or stretched (negative), keeping the volume.
    squash = 0.,
    /// Leaning clockwise, in radians.
    lean = 0.,
    /// Where the face points, `-1..1`.
    look_x = 0.,
    look_y = 0.,
    /// Lids: `0` closed, `1` open.
    open_l = 1.,
    open_r = 1.,
    /// A closed eye bends down (`-1`, asleep) or up (`1`, smiling).
    bend = 0.,
    /// Size of the eyes.
    wide = 1.,
    /// Brows: presence, then tilt (inner end up is positive) and height of each.
    brow = 0.,
    tilt_l = 0.,
    tilt_r = 0.,
    raise_l = 0.,
    raise_r = 0.,
    mouth_w = 1.,
    /// Smile (positive) or frown.
    smile = 0.6,
    mouth_open = 0.,
    /// Wavering line of an unsure mouth.
    waver = 0.,
    mouth_x = 0.,
    cheeks = 0.45,
    /// Leaves, ears, antennae: hanging (`-1`) to raised (`1`).
    lift = 0.3,
    sway = 0.,
    /// Lamp and other lights.
    glow = 0.,
    /// Hands, outward and down from the shoulders.
    hand_lx = 4.,
    hand_ly = 13.,
    hand_rx = 4.,
    hand_ry = 13.,
    /// Props, each growing from nothing.
    laptop = 0.,
    thought = 0.,
    alert = 0.,
    question = 0.,
    snooze = 0.,
    sound = 0.,
    sweat = 0.,
    sparkle = 0.,
    hearts = 0.,
}

/// How long a settling state keeps moving, in milliseconds.
pub(crate) const REST_AFTER_MS: f32 = 12_000.;
/// How long the loops take to fade out before they stop.
const FADE_MS: f32 = 1_600.;
/// Looping movement advances in steps of this length.
pub(crate) const FRAME_MS: f32 = 1000. / 30.;

fn wave(ms: f32, period: f32) -> f32 {
    (TAU * (ms / period).fract()).sin()
}

/// Lid opening at `ms`: one blink at a varying moment of every four seconds.
fn lids(ms: f32, seed: u64) -> f32 {
    const SLOT: f32 = 4_000.;
    const HALF: f32 = 90.;
    let slot = (ms / SLOT).floor().max(0.);
    let at = 700. + 2_600. * chance(seed, slot as u64);
    let d = ((ms - slot * SLOT) - at).abs();
    if d >= HALF { 1. } else { (d / HALF).powi(2) }
}

/// Whether `state` still moves `ms` after it began.
pub(crate) fn is_moving(state: CompanionState, ms: f32) -> bool {
    state.is_ongoing() || ms < REST_AFTER_MS
}

/// The pose of `state`, `ms` after it began.
pub(crate) fn pose_at(state: CompanionState, ms: f32, seed: u64, level: Option<f32>) -> Pose {
    use CompanionState as S;
    let ms = ms.max(0.);
    // Loops of a settling state fade before they stop, so nothing freezes halfway.
    let life = if state.is_ongoing() {
        1.
    } else {
        ((REST_AFTER_MS - ms) / FADE_MS).clamp(0., 1.)
    };
    let own = chance(seed, 99) * 900.;
    let breath = wave(ms + own, 3_600.) * life;
    let lid = if life > 0. { lids(ms, seed) } else { 1. };
    let mut p = Pose {
        squash: 0.012 * breath,
        sway: 0.18 * wave(ms + own, 5_200.) * life,
        open_l: lid,
        open_r: lid,
        ..Pose::default()
    };
    match state {
        S::Idle => {}
        S::Listening => {
            p.lean = 0.07;
            p.lift = 1.;
            p.wide = 1.08;
            p.smile = 0.4;
            p.mouth_w = 0.8;
            p.hand_rx = 1.;
            p.hand_ry = -19.;
            p.sound = 1.;
            p.beat = (ms / 1_500.).fract();
            p.look_x = 0.35;
            p.sway += 0.25 * level.unwrap_or(0.);
        }
        S::Thinking => {
            p.look_x = 0.62;
            p.look_y = -0.85;
            p.lift = 0.45;
            p.mouth_w = 0.55;
            p.mouth_x = 1.5;
            p.smile = -0.1;
            p.brow = 1.;
            p.raise_r = 2.;
            p.tilt_l = -0.05;
            p.hand_rx = -17.;
            p.hand_ry = 9.;
            p.thought = 1.;
            p.beat = (ms / 1_800.).fract();
            p.glow = 0.65 + 0.35 * wave(ms, 2_400.);
        }
        S::Working => {
            // Two short taps, one per hand.
            let tap = |shift: f32| 2.4 * (wave(ms, 620.) * shift).max(0.);
            p.laptop = 1.;
            p.look_y = 0.95;
            p.look_x = 0.28 * wave(ms, 3_100.);
            p.brow = 1.;
            p.tilt_l = -0.16;
            p.tilt_r = -0.16;
            p.smile = 0.25;
            p.mouth_w = 0.6;
            p.squash += 0.02;
            p.hand_lx = -6.;
            p.hand_rx = -6.;
            p.hand_ly = 15. - tap(1.);
            p.hand_ry = 15. - tap(-1.);
            p.lift = 0.4 + 0.08 * wave(ms, 1_240.);
        }
        S::Speaking => {
            let talk = match level {
                Some(level) => level,
                // Syllables: two rates that never line up, resting now and then.
                None => {
                    (0.5 + 0.35 * wave(ms, 340.) + 0.3 * wave(ms, 530.)).clamp(0., 1.)
                        * (0.55 + 0.45 * wave(ms, 2_900.)).clamp(0., 1.).sqrt()
                }
            };
            p.mouth_open = 0.12 + 0.62 * talk;
            p.smile = 0.7;
            p.mouth_w = 0.85;
            p.lift = 0.55;
            p.hand_rx = 7.;
            p.hand_ry = 4. + 3. * wave(ms, 1_900.);
            p.glow = 0.3 + 0.4 * talk;
        }
        S::Waiting => {
            // Three waves, then the hand stays up.
            let waving = if ms < 2_400. {
                (ms / 300.).min(1.) * ((2_400. - ms) / 400.).min(1.)
            } else {
                0.
            };
            p.hand_rx = 9. + 5. * wave(ms, 800.) * waving;
            p.hand_ry = -21.;
            p.alert = 1.;
            p.wide = 1.06;
            p.lift = 0.85;
            p.smile = 0.7;
            p.lean = 0.035;
            p.look_x = 0.15;
        }
        S::Happy => {
            const HOP: f32 = 520.;
            const HIGH: f32 = 6.5;
            if ms < HOP * 3. {
                let t = (ms / HOP).fract();
                p.hop = HIGH * 4. * t * (1. - t);
                // Stretched in the air, flat for a moment on the ground.
                p.squash = 0.10 * (1. - p.hop / HIGH).powi(3) - 0.02 * (p.hop / HIGH);
            }
            p.open_l = 0.;
            p.open_r = 0.;
            p.bend = 1.;
            p.mouth_open = 0.85;
            p.smile = 1.;
            p.mouth_w = 1.25;
            p.cheeks = 1.;
            p.lift = 1.;
            p.hand_lx = 9.;
            p.hand_ly = -17.;
            p.hand_rx = 9.;
            p.hand_ry = -17.;
            p.sparkle = 1.;
            p.beat = (ms.min(HOP * 6.) / (HOP * 3.)).fract();
            p.glow = 1.;
        }
        S::Confused => {
            p.lean = -0.10;
            p.brow = 1.;
            p.raise_l = 3.2;
            p.tilt_l = 0.12;
            p.tilt_r = -0.18;
            p.open_r *= 0.72;
            p.waver = 1.;
            p.smile = 0.;
            p.mouth_w = 0.95;
            p.question = 1.;
            p.lift = 0.05;
            p.sway += 0.35;
            p.hand_lx = 3.;
            p.hand_ly = -22. + 1.2 * wave(ms, 700.) * ((2_100. - ms) / 400.).clamp(0., 1.);
            p.look_x = -0.2;
            p.look_y = -0.2;
        }
        S::Sorry => {
            p.lift = -1.;
            p.look_y = 0.55;
            p.brow = 1.;
            p.tilt_l = 0.38;
            p.tilt_r = 0.38;
            p.smile = -0.75;
            p.mouth_w = 0.75;
            p.sweat = 1.;
            p.squash += 0.045;
            p.cheeks = 0.;
            p.hand_lx = -20.;
            p.hand_rx = -20.;
            p.hand_ly = 10.;
            p.hand_ry = 10.;
        }
        S::Asleep => {
            p.open_l = 0.;
            p.open_r = 0.;
            p.bend = -1.;
            p.squash = 0.10 + 0.022 * wave(ms + own, 4_400.) * life;
            p.lift = -0.55;
            p.smile = 0.15;
            p.mouth_w = 0.42;
            p.mouth_open = 0.16;
            p.cheeks = 0.85;
            p.lean = 0.05;
            p.look_y = 0.45;
            p.snooze = 1.;
            p.beat = (ms.min(REST_AFTER_MS) / 3_600.).fract();
            p.sway = 0.;
        }
    }
    p
}

/// The moment that says the most about a state, for a picture that does not move.
pub(crate) fn still_moment(state: CompanionState) -> f32 {
    use CompanionState as S;
    match state {
        S::Thinking => 1_190.,
        S::Working => 155.,
        S::Speaking => 100.,
        S::Listening => 900.,
        _ => REST_AFTER_MS,
    }
}

/// Pose while being petted; an awake character closes its eyes and leans in, a sleeping one peeks.
pub(crate) fn petted(base: &Pose, state: CompanionState, beat: f32) -> Pose {
    let mut p = *base;
    p.squash += 0.055;
    p.lift = 0.9;
    p.beat = beat;
    if state == CompanionState::Asleep {
        p.open_r = 0.62;
        p.look_y = 0.;
        p.smile = 0.5;
        p.snooze = 0.;
        return p;
    }
    p.open_l = 0.;
    p.open_r = 0.;
    p.bend = 1.;
    p.cheeks = 1.;
    p.smile = 1.;
    p.waver = 0.;
    p.mouth_w = 0.95;
    p.mouth_open = p.mouth_open.max(0.35);
    p.brow = 0.;
    p.hearts = 1.;
    p.thought = 0.;
    p.alert = 0.;
    p.question = 0.;
    p.sweat = 0.;
    p.sound = 0.;
    p.sparkle = 0.;
    p.look_x = 0.;
    p.look_y *= 0.4;
    p
}
