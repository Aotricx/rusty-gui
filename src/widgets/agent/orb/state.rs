//! What an orb can be doing, how each state looks, and the way from one look to the next.
use crate::{
    Color, Theme,
    color::{Oklch, Oklch as Lch},
};

/// What the agent is doing right now.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum OrbState {
    /// Not connected: a dim, hollow ball.
    Offline,
    /// On the way to being connected: light runs round the rim.
    Connecting,
    /// Waiting. It breathes for a while and then rests.
    #[default]
    Idle,
    /// Receiving the user's voice: a crown of bars follows every band of the sound.
    Listening,
    /// Working on a reply: sparks circle a quickly swirling ball.
    Thinking,
    /// Talking: the ball swells with the voice and sends out rings.
    Speaking,
    /// Connected, with the microphone closed: gray and still, with a crossed-out microphone.
    Muted,
    /// Something went wrong: the danger color and an exclamation mark, still.
    Error,
}
impl OrbState {
    /// Every state, from not connected to failed.
    pub const ALL: [Self; 8] = [
        Self::Offline,
        Self::Connecting,
        Self::Idle,
        Self::Listening,
        Self::Thinking,
        Self::Speaking,
        Self::Muted,
        Self::Error,
    ];
    /// Short state word, also shown beneath the orb.
    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Self::Offline => "Offline",
            Self::Connecting => "Connecting",
            Self::Idle => "Idle",
            Self::Listening => "Listening",
            Self::Thinking => "Thinking",
            Self::Speaking => "Speaking",
            Self::Muted => "Muted",
            Self::Error => "Error",
        }
    }
    /// Whether it keeps moving for as long as it lasts.
    pub(super) fn is_lasting(self) -> bool {
        matches!(
            self,
            Self::Connecting | Self::Listening | Self::Thinking | Self::Speaking
        )
    }
    /// Whether its sign is always drawn, not only when movement cannot tell the state.
    pub(super) fn has_sign(self) -> bool {
        matches!(self, Self::Offline | Self::Muted | Self::Error)
    }
    /// Whether the sound level belongs to it.
    pub(super) fn hears(self) -> bool {
        matches!(self, Self::Listening | Self::Speaking)
    }
}

/// The colors of an orb.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum OrbTint {
    /// The accent of the theme.
    #[default]
    Accent,
    /// A series color of the theme, see [`data_color`](crate::data_color).
    Data(usize),
    /// Shades around a color of your own.
    Color(Color),
    /// From one color to another.
    Blend(Color, Color),
}

/// Four colors in light, not in display values: deep, middle, second and bright.
pub(super) type Colors = [[f32; 3]; 4];

fn light(l: f32, c: f32, h: f32) -> [f32; 3] {
    Color::from_oklch(Oklch::new(l, c, h)).to_linear_rgb()
}

/// How far the second color lies from hue `h` when none was asked for. Warm hues turn to pink and
/// the others to blue and violet, because the way through yellow-green looks like mud.
fn aside(h: f32) -> f32 {
    if h.rem_euclid(360.) < 100. { -45. } else { 50. }
}

/// The colors for `state`. States without a voice of their own lose the hue.
pub(super) fn colors(tint: OrbTint, state: OrbState, t: &Theme) -> Colors {
    let p = &t.palette;
    let (a, b) = match tint {
        OrbTint::Accent => (p.accent, None),
        OrbTint::Data(i) => (crate::data_color(t, i), None),
        OrbTint::Color(c) => (c, None),
        OrbTint::Blend(a, b) => (a, Some(b)),
    };
    let (a, b) = match state {
        OrbState::Error => (p.danger, None),
        _ => (a, b),
    };
    let Lch { l: _, c, h } = a.to_oklch();
    // A gray accent stays gray instead of taking the hue of its rounding error.
    let tone = if c < 0.02 { 0. } else { 1. };
    let keep = match state {
        OrbState::Offline | OrbState::Muted => 0.12,
        OrbState::Connecting => 0.8,
        _ => 1.,
    };
    let chroma = c.clamp(0.10, 0.19) * tone * keep;
    let (second_c, second_h) = match b.map(Color::to_oklch) {
        Some(b) if b.c >= 0.02 => (b.c.clamp(0.10, 0.19) * keep, b.h),
        Some(_) => (0., h),
        None if state == OrbState::Error => (chroma, h + 22.),
        None => (chroma, h + aside(h)),
    };
    // On a middle tone no ink reads well, so a ball with a sign is a little deeper.
    let deep = match state {
        OrbState::Muted | OrbState::Error => 0.86,
        _ => 1.,
    };
    [
        light(0.36, chroma, h + 0.45 * (second_h - h)),
        light(0.62 * deep, chroma * 1.05, h),
        light(0.74 * deep, second_c * 0.95, second_h),
        light(0.95, chroma * 0.22, h - 8.),
    ]
}

/// One number for each part of the picture. Every one glides to what the state asks for, so any
/// state can follow any other, also in the middle of a change.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Look {
    /// Size of the ball.
    pub scale: f32,
    /// How fast the inside flows.
    pub flow: f32,
    /// How strongly it is stirred.
    pub stir: f32,
    /// How even the color is. A sign needs calm ground.
    pub flat: f32,
    /// Light around the ball.
    pub glow: f32,
    /// How much of the ball is only an outline.
    pub hollow: f32,
    /// Breathing.
    pub breath: f32,
    /// The crown of bars.
    pub bars: f32,
    /// Rings that leave the ball.
    pub rings: f32,
    /// Sparks that circle it.
    pub sparks: f32,
    /// The light that runs round the rim.
    pub sweep: f32,
    /// The sign.
    pub sign: f32,
}
const PARTS: usize = 12;
impl Look {
    const NONE: Self = Self {
        scale: 1.,
        flow: 0.,
        stir: 0.,
        flat: 0.,
        glow: 0.,
        hollow: 0.,
        breath: 0.,
        bars: 0.,
        rings: 0.,
        sparks: 0.,
        sweep: 0.,
        sign: 0.,
    };
    /// What `state` looks like once every change is over. `rested` is an idle orb that has
    /// stopped breathing, `still` one that never moves.
    pub fn of(state: OrbState, rested: bool, still: bool) -> Self {
        let moves = f32::from(!still);
        let mut look = match state {
            OrbState::Offline => Self {
                scale: 0.84,
                flat: 0.9,
                hollow: 1.,
                ..Self::NONE
            },
            OrbState::Connecting => Self {
                scale: 0.86,
                flow: 0.6,
                stir: 0.3,
                flat: 0.35,
                glow: 0.2,
                sweep: 1.,
                ..Self::NONE
            },
            OrbState::Idle => Self {
                scale: 0.93,
                flow: if rested { 0. } else { 0.4 },
                stir: 0.35,
                glow: 0.5,
                breath: if rested { 0. } else { 1. },
                ..Self::NONE
            },
            OrbState::Listening => Self {
                scale: 0.86,
                flow: 0.8,
                stir: 0.5,
                glow: 0.35,
                bars: 1.,
                ..Self::NONE
            },
            OrbState::Thinking => Self {
                scale: 0.84,
                flow: 2.4,
                stir: 1.,
                glow: 0.6,
                sparks: 1.,
                ..Self::NONE
            },
            OrbState::Speaking => Self {
                scale: 0.96,
                flow: 1.5,
                stir: 0.85,
                glow: 0.9,
                rings: 1.,
                ..Self::NONE
            },
            OrbState::Muted => Self {
                scale: 0.88,
                flat: 0.85,
                ..Self::NONE
            },
            OrbState::Error => Self {
                scale: 0.9,
                flat: 0.75,
                glow: 0.45,
                ..Self::NONE
            },
        };
        look.flow *= moves;
        look.breath *= moves;
        if still || state.has_sign() {
            look.sign = 1.;
            look.flat = look.flat.max(0.7);
        }
        look
    }
    fn parts(&mut self) -> [&mut f32; PARTS] {
        [
            &mut self.scale,
            &mut self.flow,
            &mut self.stir,
            &mut self.flat,
            &mut self.glow,
            &mut self.hollow,
            &mut self.breath,
            &mut self.bars,
            &mut self.rings,
            &mut self.sparks,
            &mut self.sweep,
            &mut self.sign,
        ]
    }
    /// Glides toward `to` by the share `k` of what is left. Whether it is there.
    pub fn approach(&mut self, mut to: Self, k: f32) -> bool {
        let mut there = true;
        for (now, to) in self.parts().into_iter().zip(to.parts()) {
            there &= glide(now, *to, k);
        }
        there
    }
}

/// Moves `now` toward `to` by the share `k`, and all the way when nobody could tell.
pub(super) fn glide(now: &mut f32, to: f32, k: f32) -> bool {
    if (to - *now).abs() < 0.004 {
        *now = to;
    } else {
        *now += (to - *now) * k;
    }
    *now == to
}
