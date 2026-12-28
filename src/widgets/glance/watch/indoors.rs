use super::super::daily_parts::label;
use super::super::time_parts::fade;
use super::*;

/// A lift dispatch display for the cars in a building.
pub type ElevatorCard = WatchCard<LiftCar>;
/// Position of one elevator.
#[derive(Clone, Debug)]
pub struct LiftCar {
    /// Name of the car.
    pub name: String,
    /// Current landing.
    pub floor: i16,
    /// Next landing, if moving.
    pub next: Option<i16>,
    /// Percent of the doorway open.
    pub opening: u8,
}
impl WatchReading for LiftCar {
    fn lines(&self) -> [String; 3] {
        [
            format!("Floor {}", self.floor),
            self.next.map_or_else(
                || format!("{} · stopped", self.name),
                |n| format!("{} → {n}", self.name),
            ),
            format!("{}% open", self.opening.min(100)),
        ]
    }
    fn draw(&self, c: &mut Canvas<'_>, r: Rect, t: &Theme, card: &GlanceCard) {
        let ink = Tones::new(t, card);
        let (dark, white) = (ink.night(), ink.white());
        let glow = tone(ink, 2, 0.85);
        let mut f = field(c, r);
        f.rect([-44., 2., 88., 94.], 3., ink.steel(0.43));
        f.rect([-42., 4., 84., 91.], 2., ink.steel(0.92));
        f.rect([-36., 18., 72., 77.], 1., dark);
        f.rect([-34., 20., 68., 74.], 0., tone(ink, 1, 0.44));
        f.rect([-21., 25., 42., 57.], 0., tone(ink, 1, 0.69));
        f.poly(
            &[(-21., 82.), (21., 82.), (34., 94.), (-34., 94.)],
            ink.steel(0.7),
        );
        f.line((-22., 57.), (22., 57.), 1.5, white);
        f.line((-18., 23.), (18., 23.), 2., white);
        let gap = self.opening.min(100) as f32 * 0.33;
        let width = 33. - gap;
        for side in [-1., 1.] {
            if width <= 0. {
                break;
            }
            for i in 0..10 {
                let k = i as f32 / 10.;
                let x = side * (gap + width * k);
                f.rect(
                    [
                        x.min(x + side * width * 0.1) + side * 0.6,
                        20.,
                        width * 0.1 + 0.2,
                        74.,
                    ],
                    0.,
                    ink.steel(0.56 + 0.34 * (k * 5. + side).sin()),
                );
            }
        }
        if self.opening == 0 {
            f.line((0., 20.), (0., 94.), 1.6, dark);
        }
        f.rect([-15., 5., 30., 11.], 2., dark);
        if let Some(target) = self.next {
            let sign = if target > self.floor { 1. } else { -1. };
            f.line((-12., 10. + sign * 2.), (-9., 10. - sign * 2.), 1.2, glow);
            f.line((-9., 10. - sign * 2.), (-6., 10. + sign * 2.), 1.2, glow);
        }
        if f.scale > 1.37 && self.floor.unsigned_abs() < 100 {
            label(
                f.c,
                f.at(4., 10.5),
                &self.floor.to_string(),
                (t.type_scale.label, FontWeight::SemiBold),
                glow,
            );
        } else {
            f.line((1., 10.), (9., 10.), 1.5, glow);
        }
        f.rect([46., 43., 10., 23.], 2., ink.steel(0.34));
        for y in [50., 59.] {
            f.dot(51., y, 2.6, dark);
            f.dot(51., y, 1.4, glow);
        }
        f.line((-53., 96.), (53., 96.), 2., ink.steel(0.45));
    }
}

/// A pickup guide for a three-column parcel bank.
pub type ParcelLocker = WatchCard<LockerPickup>;
/// One pickup. No opening code is needed or displayed.
#[derive(Clone, Debug)]
pub struct LockerPickup {
    /// Bank name.
    pub bank: String,
    /// Column from the left, zero based.
    pub column: u8,
    /// Row from the top, zero based.
    pub row: u8,
    /// Time left to collect, in the app's words.
    pub until: String,
}
impl WatchReading for LockerPickup {
    fn lines(&self) -> [String; 3] {
        let slot = if self.row < 4 && self.column < 3 {
            format!("{}{}", char::from(b'A' + self.column), self.row + 1)
        } else {
            "—".into()
        };
        [slot, self.bank.clone(), self.until.clone()]
    }
    fn draw(&self, c: &mut Canvas<'_>, r: Rect, t: &Theme, card: &GlanceCard) {
        let ink = Tones::new(t, card);
        let (dark, white) = (ink.night(), ink.white());
        let (blue, light, gold) = (tone(ink, 0, 0.5), tone(ink, 0, 0.72), tone(ink, 1, 0.79));
        let mut f = field(c, r);
        f.rect([-56., 6., 112., 88.], 3., blue.mix(dark, 0.56));
        f.rect([-55., 5., 111., 5.], 2., light);
        f.rect([36., 16., 16., 34.], 2., ink.steel(0.85));
        f.rect([38., 19., 12., 15.], 1., dark);
        f.line((41., 23.), (47., 23.), 1., white);
        f.line((41., 26.), (45., 26.), 1., white);
        for i in 0..3 {
            for j in 0..3 {
                f.dot(40. + i as f32 * 4., 37. + j as f32 * 4., 1.1, dark);
            }
        }
        for i in 0..3 {
            for j in 0..4 {
                let (x, y) = (-53. + i as f32 * 29., 12. + j as f32 * 20.);
                if (i, j) == (self.column, self.row) {
                    f.rect([x, y, 28., 19.], 1., dark);
                    f.rect([x + 4., y + 5., 20., 13.], 0., gold);
                    f.rect([x + 12., y + 5., 4., 13.], 0., white.with_alpha(0.6));
                    f.poly(
                        &[(x, y), (x - 11., y - 3.), (x - 11., y + 23.), (x, y + 19.)],
                        light,
                    );
                    f.line((x - 9., y + 2.), (x - 9., y + 17.), 1., white);
                } else {
                    f.rect([x, y, 28., 19.], 1., blue.mix(light, 0.14 * j as f32));
                    f.line((x + 22., y + 9.), (x + 25., y + 9.), 1.5, dark);
                    f.rect([x + 2., y + 2., 5., 2.], 0., white);
                }
            }
        }
    }
}

/// A pair of dice on felt, with a history of reported throws.
pub type DiceTable = WatchCard<DiceThrow>;
/// One result in a tabletop game.
#[derive(Clone, Debug)]
pub struct DiceThrow {
    /// Player name.
    pub player: String,
    /// Round number.
    pub round: u32,
    /// Values of the two dice, each 1 to 6.
    pub dice: [u8; 2],
}
impl WatchReading for DiceThrow {
    fn lines(&self) -> [String; 3] {
        let value = if self.dice.iter().all(|d| (1..=6).contains(d)) {
            format!("Total {}", self.dice[0] + self.dice[1])
        } else {
            "—".into()
        };
        [value, self.player.clone(), format!("Round {}", self.round)]
    }
    fn draw(&self, c: &mut Canvas<'_>, r: Rect, t: &Theme, card: &GlanceCard) {
        let ink = Tones::new(t, card);
        let (dark, white) = (ink.night(), ink.white());
        let felt = tone(ink, 2, 0.43);
        let red = tone(ink, 7, 0.56);
        fade(
            c,
            r,
            0.,
            &[
                (0., felt.mix(dark, 0.42)),
                (0.6, felt),
                (1., felt.mix(dark, 0.3)),
            ],
        );
        let mut f = field(c, r);
        for (n, (x, y, face, pip)) in self
            .dice
            .into_iter()
            .zip([(-26., 39., white, dark), (23., 56., red, white)])
        {
            let rotate = if x < 0. { -0.24_f32 } else { 0.32 };
            let path = "M-15 -20 H15 Q20 -20 20 -15 V15 Q20 20 15 20 H-15 Q-20 20 -20 15 V-15 Q-20 -20 -15 -20Z";
            for (dy, color) in [
                (10., dark.with_alpha(0.33)),
                (7., face.mix(dark, 0.35)),
                (3., face.mix(dark, 0.23)),
                (0., face),
            ] {
                f.stamp(path, (x, y + dy), [rotate, 1.], color);
            }
            if !(1..=6).contains(&n) {
                continue;
            }
            let mut dot = |dx: f32, dy: f32| {
                let (s, c) = rotate.sin_cos();
                let (x, y) = (x + dx * c - dy * s, y + dx * s + dy * c);
                f.dot(x, y + 0.8, 3.35, white.with_alpha(0.55));
                f.dot(x, y, 3.2, pip);
            };
            if n % 2 == 1 {
                dot(0., 0.);
            }
            for side in [-10., 10.] {
                if n >= 2 {
                    dot(side, side);
                }
                if n >= 4 {
                    dot(side, -side);
                }
                if n == 6 {
                    dot(side, 0.);
                }
            }
        }
    }
}

/// A backglass and a miniature playfield for each player.
pub type PinballBoard = WatchCard<PinballScore>;
/// A player's score and progress in a game.
#[derive(Clone, Debug)]
pub struct PinballScore {
    /// Player name.
    pub player: String,
    /// Points scored.
    pub points: u32,
    /// Current ball.
    pub ball: u8,
    /// Which of the three bumpers are lit, left to right.
    pub lit: [bool; 3],
}
impl WatchReading for PinballScore {
    fn lines(&self) -> [String; 3] {
        [
            self.points.to_string(),
            self.player.clone(),
            format!("Ball {}", self.ball),
        ]
    }
    fn draw(&self, c: &mut Canvas<'_>, r: Rect, t: &Theme, card: &GlanceCard) {
        let ink = Tones::new(t, card);
        let (gold, pink, blue) = (tone(ink, 3, 0.9), tone(ink, 4, 0.74), tone(ink, 0, 0.78));
        let white = ink.white();
        let purple = tone(ink, 6, 0.36);
        let dark = ink.night();
        let mut f = field(c, r);
        f.rect([-67., 2., 134., 96.], 10., dark);
        f.rect([-65., 4., 130., 92.], 8., purple);
        f.rect([-62., 6., 124., 29.], 6., dark);
        // Seven segments per reel. The last digit sits against the same stop.
        let score = format!("{:07}", self.points);
        let advance = 112. / score.len() as f32;
        let segments = [
            ((-3., -9.), (3., -9.)),
            ((4., -8.), (4., -1.)),
            ((4., 1.), (4., 8.)),
            ((-3., 9.), (3., 9.)),
            ((-4., 1.), (-4., 8.)),
            ((-4., -8.), (-4., -1.)),
            ((-3., 0.), (3., 0.)),
        ];
        for (i, digit) in score.bytes().enumerate() {
            let x = -56. + advance * (i as f32 + 0.5);
            let mask = [63, 6, 91, 79, 102, 109, 125, 7, 127, 111][(digit - b'0') as usize];
            for (bit, &((a, b), (u, v))) in segments.iter().enumerate() {
                if mask & (1 << bit) != 0 {
                    f.line((x + a, 20. + b), (x + u, 20. + v), 2., gold);
                }
            }
        }
        for side in [-1., 1.] {
            let x = side * 59.;
            f.line((x, 43.), (x, 66.), 2., blue);
            f.line((x, 66.), (side * 37., 81.), 2., blue);
            for (width, color) in [(7., pink), (3., white)] {
                f.line((side * 31., 79.), (side * 9., 88.), width, color);
            }
        }
        for (i, color) in [pink, gold, blue].into_iter().enumerate() {
            let x = (i as f32 - 1.) * 34.;
            let y = if i == 1 { 59. } else { 53. };
            let lit = self.lit[i];
            f.dot(x, y, 13., dark);
            f.dot(x, y, 11., if lit { color } else { ink.steel(0.43) });
            f.dot(x, y, 8., purple);
            if lit {
                f.poly(
                    &[
                        (x, y - 7.),
                        (x + 1., y - 1.),
                        (x + 7., y),
                        (x + 1., y + 1.),
                        (x, y + 7.),
                        (x - 1., y + 1.),
                        (x - 7., y),
                        (x - 1., y - 1.),
                    ],
                    white,
                );
            }
        }
        f.dot(-17., 70., 5., ink.steel(0.5));
        f.dot(-18., 69., 3., white);
    }
}
