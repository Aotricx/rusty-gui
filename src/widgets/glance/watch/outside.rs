use super::super::time_parts::fade;
use super::*;

/// The northern or southern lights across a sequence of forecasts.
pub type AuroraCard = WatchCard<AuroraForecast>;
/// An observation window at one site.
#[derive(Clone, Debug)]
pub struct AuroraForecast {
    /// Local time.
    pub time: String,
    /// Planetary K index in tenths.
    pub kp_tenths: u8,
    /// Forecast probability of seeing the lights in percent.
    pub chance: u8,
    /// Speed of the solar wind in km/s.
    pub wind: u16,
}

fn pine(f: &mut Field<'_, '_>, x: f32, y: f32, h: f32, color: Color) {
    f.poly(
        &[
            (x, y - h),
            (x + h * 0.17, y - h * 0.45),
            (x + h * 0.09, y - h * 0.48),
            (x + h * 0.23, y),
            (x - h * 0.23, y),
            (x - h * 0.09, y - h * 0.48),
            (x - h * 0.17, y - h * 0.45),
        ],
        color,
    );
}
impl WatchReading for AuroraForecast {
    const PLAYBACK: bool = true;
    fn lines(&self) -> [String; 3] {
        [
            format!("{}% chance", self.chance.min(100)),
            format!(
                "{} · Kp {:.1}",
                self.time,
                self.kp_tenths.min(90) as f32 / 10.
            ),
            format!("{} km/s", self.wind),
        ]
    }
    fn draw(&self, c: &mut Canvas<'_>, r: Rect, t: &Theme, card: &GlanceCard) {
        let ink = Tones::new(t, card);
        let night = tone(ink, 0, 0.23);
        let lilac = tone(ink, 6, 0.69);
        let mint = tone(ink, 2, 0.88);
        let green = tone(ink, 5, 0.84);
        fade(
            c,
            r,
            0.,
            &[(0., night), (0.7, lilac.mix(night, 0.3)), (1., night)],
        );
        let mut f = field(c, r);
        for i in 0..38 {
            f.dot(
                ((i * 73) % 196) as f32 - 98.,
                ((i * 37) % 57) as f32,
                if i % 7 == 0 { 0.88 } else { 0.42 },
                ink.white(),
            );
        }
        // Each fold of the curtain has a sharp lower edge and a diffuse upper edge.
        let activity = self.kp_tenths.min(90) as f32 / 90.;
        for j in 0..2 {
            let points: [_; 58] = std::array::from_fn(|i| {
                let x = i as f32 * 4. - 114.;
                let phase = x * 0.046 + activity * 4. + j as f32;
                (
                    x,
                    33. + j as f32 * 15. + phase.sin() * 10. + (phase * 2.6).cos() * 4. - x * 0.1,
                )
            });
            let color = if j == 0 { mint } else { green };
            for k in (0..6).rev() {
                let h = 2. + k as f32 * 6.;
                let mut strip = points.to_vec();
                strip.extend(
                    points
                        .iter()
                        .rev()
                        .map(|&(x, y)| (x + h * 0.26, y - h * (0.8 + 0.19 * (x * 0.15).sin()))),
                );
                f.poly(
                    &strip,
                    color.with_alpha(activity * (0.46 - k as f32 * 0.075)),
                );
            }
        }
        f.poly(
            &[
                (-150., 75.),
                (-75., 49.),
                (-46., 69.),
                (-29., 60.),
                (-5., 75.),
                (44., 49.),
                (62., 60.),
                (110., 38.),
                (150., 90.),
                (-150., 90.),
            ],
            night.mix(lilac, 0.27),
        );
        f.poly(
            &[(44., 49.), (28., 64.), (37., 60.), (41., 62.), (52., 54.)],
            lilac,
        );
        f.rect([-160., 76., 320., 60.], 0., night);
        for i in 0..7 {
            let y = 77. + i as f32 * 3.;
            let x = (i as f32 * 2.6).sin() * 6.;
            let w = 34. - 3. * i as f32;
            f.line((x - w, y), (x + w, y), 1.2, mint.with_alpha(activity * 0.5));
        }
        for side in [-1., 1.] {
            f.poly(
                &[
                    (side * 12., 104.),
                    (side * 117., 55.),
                    (side * 150., 130.),
                    (side * 13., 130.),
                ],
                ink.night(),
            );
            for i in 0..7 {
                pine(
                    &mut f,
                    side * (34. + i as f32 * 7.),
                    96. - i as f32 * 3.,
                    15. + (i * 13 % 21) as f32,
                    ink.night(),
                );
            }
        }
    }
}

/// Ski area with individual lift conditions.
pub type SkiArea = WatchCard<SkiLift>;
/// One gondola line.
#[derive(Clone, Debug)]
pub struct SkiLift {
    /// Name of the line.
    pub name: String,
    /// Snow depth at this lift in cm.
    pub snow: u16,
    /// Current wait in minutes, or None for a closed lift.
    pub wait: Option<u16>,
    /// Position along the ascent in percent.
    pub position: u8,
}
impl WatchReading for SkiLift {
    fn lines(&self) -> [String; 3] {
        [
            self.wait
                .map_or_else(|| "Closed".into(), |m| format!("{m} min")),
            format!("{} · {} cm", self.name, self.snow),
            format!("{}% up", self.position.min(100)),
        ]
    }
    fn draw(&self, c: &mut Canvas<'_>, r: Rect, t: &Theme, card: &GlanceCard) {
        let ink = Tones::new(t, card);
        let (ice, blue, red) = (tone(ink, 0, 0.88), tone(ink, 0, 0.62), tone(ink, 7, 0.6));
        let (white, night) = (ink.white(), tone(ink, 0, 0.28));
        fade(c, r, 0., &[(0., blue), (0.68, ice), (1., white)]);
        let mut f = field(c, r);
        f.dot(-43., 24., 13., tone(ink, 3, 0.95));
        f.poly(
            &[
                (-140., 90.),
                (-64., 41.),
                (-48., 55.),
                (-18., 22.),
                (19., 57.),
                (41., 34.),
                (110., 75.),
                (130., 130.),
                (-140., 130.),
            ],
            white,
        );
        f.poly(
            &[
                (-18., 22.),
                (-28., 51.),
                (-17., 43.),
                (-12., 53.),
                (-47., 79.),
                (-48., 55.),
            ],
            ice,
        );
        f.poly(&[(41., 34.), (27., 66.), (4., 74.)], ice);
        f.poly(
            &[(-140., 100.), (120., 52.), (150., 130.), (-140., 130.)],
            ice.mix(blue, 0.3),
        );
        for i in 0..19 {
            let x = i as f32 * 10. - 90.;
            let y = 86. - 0.19 * x;
            pine(
                &mut f,
                x,
                y,
                10. + (i * 7 % 21) as f32,
                night.mix(blue, 0.32),
            );
        }
        f.poly(
            &[(-140., 110.), (140., 58.), (140., 130.), (-140., 130.)],
            white,
        );
        f.line((-130., 63.), (130., -2.), 1.3, night);
        f.line((56., 17.), (56., 74.), 3., night);
        f.line((49., 17.), (63., 17.), 2., night);
        let x = self.position.min(100) as f32 - 50.;
        let y = 30.5 - x * 0.25;
        f.line((x, y), (x, y + 10.), 2., night);
        f.line((x - 4., y + 1.), (x + 4., y - 1.), 3., night);
        let cabin = if self.wait.is_some() {
            red
        } else {
            ink.steel(0.4)
        };
        f.rect([x - 15., y + 9., 30., 24.], 6., cabin);
        f.rect([x - 14., y + 12., 28., 13.], 3., night);
        f.poly(
            &[
                (x - 10., y + 12.),
                (x - 4., y + 12.),
                (x - 9., y + 25.),
                (x - 14., y + 25.),
            ],
            ice.with_alpha(0.45),
        );
        f.line((x, y + 12.), (x, y + 25.), 1.5, cabin);
        f.line((x - 10., y + 29.), (x + 10., y + 29.), 1., white);
    }
}

/// Approach view for the holes of a round.
pub type GolfHole = WatchCard<Approach>;
/// Distances to the front, pin and back of one green.
#[derive(Clone, Debug)]
pub struct Approach {
    /// Hole number.
    pub hole: u16,
    /// Par for the hole.
    pub par: u8,
    /// Front edge, flag and back edge in yards.
    pub yards: [u16; 3],
}
impl WatchReading for Approach {
    fn lines(&self) -> [String; 3] {
        let [front, pin, back] = self.yards;
        [
            format!("{pin} yd"),
            format!("Hole {} · Par {}", self.hole, self.par),
            format!("{front}–{back} yd"),
        ]
    }
    fn draw(&self, c: &mut Canvas<'_>, r: Rect, t: &Theme, card: &GlanceCard) {
        let ink = Tones::new(t, card);
        let turf = tone(ink, 5, 0.68);
        let dark = tone(ink, 2, 0.38);
        let sand = tone(ink, 3, 0.91);
        let white = ink.white();
        fade(c, r, 0., &[(0., dark), (1., turf)]);
        let mut f = field(c, r);
        f.fill(
            "M-63 128 Q-20 74 -38 54 C-82 -5 35 -14 46 29 C63 76 -8 74 29 135Z",
            turf,
        );
        for i in 0..5 {
            let x = -23. + i as f32 * 3.;
            let y = 70. + i as f32 * 10.;
            f.line((x - 11., y), (x + 17., y - 6.), 5., white.with_alpha(0.11));
        }
        for (x, y) in [
            (-63., 36.),
            (-54., 22.),
            (55., 71.),
            (64., 61.),
            (46., 85.),
            (-55., 77.),
        ] {
            f.dot(x + 2., y + 4., 9., dark.with_alpha(0.57));
            f.dot(x, y, 9., dark);
            f.dot(x - 2., y - 2., 6., turf.mix(dark, 0.55));
        }
        f.fill(
            "M-31 31 C-20 5 46 13 37 34 Q34 60 5 60 C-14 57 -42 55 -31 31Z",
            turf.mix(sand, 0.36),
        );
        f.fill("M-46 43 C-37 35 -33 55 -19 57 C-6 62 -22 74 -37 63 Q-52 55 -46 43Z M30 64 C22 56 44 46 44 55 Q45 70 30 64Z",sand);
        let [front, pin, back] = self.yards;
        let depth = pin.saturating_sub(front) as f32 / back.saturating_sub(front).max(1) as f32;
        let y = 53. - depth.min(1.) * 26.;
        let x = 6.;
        f.line((-14., 92.), (x, y), 0.9, white);
        f.dot(-14., 92., 3., white);
        f.dot(x, y, 3., dark);
        f.line((x, y), (x, y - 24.), 1.3, ink.night());
        f.poly(
            &[(x, y - 25.), (x + 17., y - 20.), (x, y - 15.)],
            tone(ink, 7, 0.61),
        );
    }
}

/// A beekeeper's inspection of a hive.
pub type BeeHive = WatchCard<HiveCheck>;
/// One colony at the last inspection.
#[derive(Clone, Debug)]
pub struct HiveCheck {
    /// Colony name.
    pub colony: String,
    /// Honey weight in kilograms.
    pub honey: f32,
    /// Number of frames covered by bees.
    pub occupied: u16,
    /// Frames in this hive.
    pub frames: u16,
    /// Bees observed entering in a minute.
    pub traffic: u16,
}
impl WatchReading for HiveCheck {
    fn lines(&self) -> [String; 3] {
        [
            format!("{:.1} kg", self.honey),
            format!("{} · {}/{}", self.colony, self.occupied, self.frames),
            format!("{} bees/min", self.traffic),
        ]
    }
    fn draw(&self, c: &mut Canvas<'_>, r: Rect, t: &Theme, card: &GlanceCard) {
        let ink = Tones::new(t, card);
        let (gold, amber, dark) = (tone(ink, 3, 0.89), tone(ink, 1, 0.63), tone(ink, 1, 0.31));
        let white = ink.white();
        let mut f = field(c, r);
        // A cutaway of the frame, with capped cells in proportion to coverage.
        let coverage = (self.occupied as f32 / self.frames.max(1) as f32).min(1.);
        for j in 0..5 {
            for i in 0..6 - j % 2 {
                let x = (i as f32 - 2.5 + (j % 2) as f32 * 0.5) * 19.;
                let y = 17. + j as f32 * 16.5;
                let hex = |radius: f32| -> [_; 6] {
                    std::array::from_fn(|k| {
                        let a = k as f32 * TAU / 6.;
                        (x + radius * a.sin(), y + radius * a.cos())
                    })
                };
                let full = (i * 5 + j * 7) % 29;
                let wax = if (full as f32) < coverage * 29. {
                    gold.mix(amber, (full % 4) as f32 * 0.14)
                } else {
                    dark.mix(amber, 0.24)
                };
                f.poly(&hex(11.1), amber);
                f.poly(&hex(9.5), wax);
                f.line((x - 6., y - 3.), (x, y - 6.), 1.7, white.with_alpha(0.44));
            }
        }
        for (i, (x, y, a)) in [(-31., 32., 0.5), (34., 64., -0.8), (-15., 76., 0.25)]
            .into_iter()
            .enumerate()
        {
            if self.traffic as usize <= i * 12 {
                break;
            }
            for side in [-1., 1.] {
                f.stamp(
                    "M0 0 C-26 -19 -28 14 0 6Z",
                    (x, y),
                    [a + side * 0.85, 1.],
                    white.with_alpha(0.88),
                );
            }
            f.stamp(
                "M-10 0 Q-6 -12 6 -6 Q17 0 6 6 Q-6 12 -10 0Z",
                (x, y),
                [a, 1.],
                dark,
            );
            for k in [-3., 3.] {
                f.stamp(
                    "M-2 -6 Q2 0 -2 6 L2 6 Q6 0 2 -6Z",
                    (x + k * a.cos(), y + k * a.sin()),
                    [a, 1.],
                    gold,
                );
            }
            f.dot(x + 10. * a.cos(), y + 10. * a.sin(), 4.7, ink.night());
        }
    }
}
