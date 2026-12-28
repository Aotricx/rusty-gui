use super::super::daily_parts::label;
use super::*;

/// A tabletop FM receiver. Slide between the stations the app can tune.
pub type RadioDial = WatchCard<Station>;
/// One entry in the tuning scale.
#[derive(Debug, Clone)]
pub struct Station {
    /// Frequency in tenths of a megahertz.
    pub tenths_mhz: u16,
    /// Station or program.
    pub name: String,
    /// Reception strength in percent.
    pub signal: u8,
}
impl WatchReading for Station {
    fn lines(&self) -> [String; 3] {
        [
            format!("{:.1} MHz", self.tenths_mhz as f32 / 10.),
            self.name.clone(),
            format!("{}% signal", self.signal.min(100)),
        ]
    }
    fn draw(&self, c: &mut Canvas<'_>, r: Rect, t: &Theme, card: &GlanceCard) {
        let ink = Tones::new(t, card);
        let (dark, white) = (ink.night(), ink.white());
        let (wood, gold, red) = (tone(ink, 1, 0.55), tone(ink, 3, 0.88), tone(ink, 7, 0.64));
        let mut f = field(c, r);
        // Walnut cabinet and a recessed, backlit glass frequency scale.
        f.rect([-70., 12., 140., 80.], 7., dark.with_alpha(0.3));
        f.rect([-70., 8., 140., 81.], 7., wood.mix(dark, 0.45));
        f.rect([-69., 8., 138., 78.], 6., wood);
        for i in 0..9 {
            let y = 11. + i as f32 * 9.;
            f.line((-64., y), (64., y), 1.4, dark.with_alpha(0.13));
        }
        f.rect([-65., 13., 130., 68.], 4., gold);
        f.rect([-64., 14., 128., 66.], 3., dark);
        f.rect([-60., 18., 120., 28.], 2., wood.mix(gold, 0.72));
        let mhz = self.tenths_mhz as f32 / 10.;
        let low = (mhz - 20.).max(0.).max(88_f32.min(mhz.floor()));
        for i in 0..=40 {
            let x = -54. + 2.7 * i as f32;
            f.line(
                (x, 42.),
                (
                    x,
                    if i % 10 == 0 {
                        33.
                    } else if i % 2 == 0 {
                        36.
                    } else {
                        39.
                    },
                ),
                0.7,
                dark,
            );
            if i % 10 == 0 && f.scale > 1.45 {
                label(
                    f.c,
                    f.at(x, 26.),
                    &format!("{:.0}", low + i as f32 / 2.),
                    (t.type_scale.label, FontWeight::Medium),
                    dark,
                );
            }
        }
        let x = (mhz - low - 10.) * 5.4;
        f.line((x, 18.), (x, 45.), 1.8, red);
        f.poly(&[(x - 3., 18.), (x + 3., 18.), (x, 22.)], red);
        f.poly(
            &[(-60., 18.), (-9., 18.), (-28., 46.), (-60., 46.)],
            white.with_alpha(0.19),
        );
        for i in 0..6 {
            let y = 52. + i as f32 * 4.;
            f.line((-55., y), (11., y), 1.8, ink.steel(0.65));
        }
        for i in 0..5 {
            f.rect(
                [
                    17. + i as f32 * 3.,
                    69. - i as f32 * 3.,
                    2.,
                    4. + i as f32 * 3.,
                ],
                0.4,
                if i * 20 < self.signal {
                    gold
                } else {
                    ink.steel(0.35)
                },
            );
        }
        for (radius, k) in [(14., 0.2), (13., 1.), (11., 0.4), (10., 0.8)] {
            f.dot(46., 63., radius, ink.steel(k));
        }
        let a = mhz * 0.45;
        f.line(
            (46. + a.sin() * 5., 63. - a.cos() * 5.),
            (46. + a.sin() * 10., 63. - a.cos() * 10.),
            2.,
            dark,
        );
    }
}

/// A loop of local weather radar scans. The map is a range grid centred on the observer.
pub type WeatherRadar = WatchCard<RadarScan>;
/// A single scan of precipitation.
#[derive(Clone, Debug)]
pub struct RadarScan {
    /// Local time or offset of the scan.
    pub time: String,
    /// Echoes, far side first.
    pub cells: Vec<RainCell>,
}
/// A rain cell in kilometres relative to the observer.
#[derive(Clone, Copy, Debug)]
pub struct RainCell {
    /// Easting, negative to the west.
    pub east: i16,
    /// Northing, negative to the south.
    pub north: i16,
    /// Radius of the echo.
    pub radius: u16,
    /// Peak precipitation in millimetres per hour.
    pub rate: u16,
}
impl WatchReading for RadarScan {
    const PLAYBACK: bool = true;
    fn lines(&self) -> [String; 3] {
        let rate = self.cells.iter().map(|c| c.rate).max().unwrap_or(0);
        [
            self.time.clone(),
            format!("Peak {rate} mm/h"),
            "10 km rings".into(),
        ]
    }
    fn draw(&self, c: &mut Canvas<'_>, r: Rect, t: &Theme, card: &GlanceCard) {
        let ink = Tones::new(t, card);
        let navy = tone(ink, 0, 0.27);
        let white = ink.white();
        c.fill_rect(r, navy);
        let mut f = field(c, r);
        let grid = white.with_alpha(0.25);
        for i in -5..=5 {
            let x = i as f32 * 20.;
            f.line((x, -50.), (x, 150.), 0.4, grid);
            f.line((-120., x + 50.), (120., x + 50.), 0.4, grid);
        }
        let colors = [
            tone(ink, 2, 0.72),
            tone(ink, 5, 0.83),
            tone(ink, 3, 0.9),
            tone(ink, 1, 0.72),
            tone(ink, 7, 0.62),
        ];
        for cell in &self.cells {
            let x = 2. * cell.east as f32;
            let y = 50. - 2. * cell.north as f32;
            let radius = cell.radius as f32 * 2.;
            if cell.rate == 0 || radius == 0. {
                continue;
            }
            for (j, threshold) in [1, 3, 10, 20, 40].into_iter().enumerate() {
                if cell.rate < threshold {
                    break;
                }
                let size = radius * (1. - j as f32 * 0.17);
                let points: [_; 24] = std::array::from_fn(|i| {
                    let a = i as f32 * TAU / 24.;
                    let d = size * (0.89 + 0.11 * (a * 5. + x).sin() + 0.09 * (a * 7. + y).sin());
                    (x + d * a.cos(), y + d * a.sin() * 0.83)
                });
                f.poly(&points, colors[j]);
            }
        }
        for i in 1..=3 {
            let radius = i as f32 * 20.;
            let bounds = f.area(-radius, 50. - radius, 2. * radius, 2. * radius);
            f.c.stroke_rounded_rect(
                bounds,
                CornerRadii::all(bounds.width * 0.5),
                t.border_width(),
                white.with_alpha(0.58),
            );
        }
        f.dot(0., 50., 4., white);
        f.dot(0., 50., 2.6, navy);
    }
}

/// Artificial horizon for reviewing a flight log.
pub type FlightHorizon = WatchCard<Attitude>;
/// A sample from the flight instruments.
#[derive(Clone, Debug)]
pub struct Attitude {
    /// Recorded time.
    pub time: String,
    /// Bank angle in degrees, positive right wing down.
    pub bank: i16,
    /// Pitch angle in degrees, positive nose up.
    pub pitch: i16,
    /// Altitude in feet.
    pub feet: i32,
}
impl WatchReading for Attitude {
    const PLAYBACK: bool = true;
    fn lines(&self) -> [String; 3] {
        [
            format!("{}° bank", self.bank),
            format!("{:+}° pitch · {} ft", self.pitch, self.feet),
            self.time.clone(),
        ]
    }
    fn draw(&self, c: &mut Canvas<'_>, r: Rect, t: &Theme, card: &GlanceCard) {
        let ink = Tones::new(t, card);
        let (dark, white) = (ink.night(), ink.white());
        let (sky, earth, gold) = (tone(ink, 0, 0.63), tone(ink, 1, 0.5), tone(ink, 3, 0.9));
        let mut f = field(c, r);
        for (radius, col) in [
            (49., ink.steel(0.4)),
            (48., ink.steel(0.84)),
            (47., dark),
            (41., sky),
        ] {
            f.dot(0., 50., radius, col);
        }
        let (sin, cos) = (-(self.bank as f32).to_radians()).sin_cos();
        let at = |x: f32, y: f32| (x * cos - y * sin, 50. + x * sin + y * cos);
        // The chord moves with pitch. Trace the lower segment of the sphere back to it.
        let y = (self.pitch as f32).clamp(-41., 41.);
        let arc = (y / 41.).acos();
        let ground: [_; 48] = std::array::from_fn(|i| {
            let a = arc * (i as f32 * 2. / 47. - 1.);
            at(41. * a.sin(), 41. * a.cos())
        });
        f.poly(&ground, earth);
        f.line(ground[0], ground[47], 1.2, white);
        for i in -10..=10 {
            let dy = self.pitch as f32 + i as f32 * 5.;
            if i == 0 || dy.abs() > 32. {
                continue;
            }
            let w = if i % 2 == 0 { 10. } else { 5. };
            f.line(at(-w, dy), at(w, dy), 0.85, white);
        }
        for i in -6..=6 {
            let a = (i as f32 * 10.).to_radians();
            let radial = |r: f32| at(a.sin() * r, -a.cos() * r);
            f.line(
                radial(40.),
                radial(if i % 3 == 0 { 33. } else { 37. }),
                1.1,
                white,
            );
        }
        f.poly(&[(-3., 4.), (3., 4.), (0., 10.)], gold);
        for side in [-1., 1.] {
            let x = side * 15.;
            for (w, color) in [(4., dark), (2., gold)] {
                f.line((side * 31., 50.), (x, 50.), w, color);
                f.line((x, 50.), (x, 55.), w, color);
            }
        }
        f.dot(0., 50., 3., dark);
        f.dot(0., 50., 1.8, gold);
    }
}

/// Aperture and shutter choices for a light reading.
pub type ExposureMeter = WatchCard<Exposure>;
/// A camera setting and its deviation from the metered exposure.
#[derive(Clone, Debug)]
pub struct Exposure {
    /// Aperture as a positive f-number.
    pub aperture: f32,
    /// Camera's shutter speed label.
    pub shutter: String,
    /// Sensor sensitivity.
    pub iso: u32,
    /// Difference from the metered exposure in thirds of a stop.
    pub thirds: i16,
}
impl WatchReading for Exposure {
    fn lines(&self) -> [String; 3] {
        [
            format!("f/{}", self.aperture),
            format!("{} · ISO {}", self.shutter, self.iso),
            format!("{:+.1} EV", self.thirds as f32 / 3.),
        ]
    }
    fn draw(&self, c: &mut Canvas<'_>, r: Rect, t: &Theme, card: &GlanceCard) {
        let ink = Tones::new(t, card);
        let dark = ink.night();
        let (mint, red) = (tone(ink, 2, 0.78), tone(ink, 7, 0.65));
        let mut f = field(c, r);
        for (radius, col) in [
            (40., ink.steel(0.6)),
            (39., dark),
            (36., ink.steel(0.3)),
            (34., dark),
            (32., ink.steel(0.55)),
        ] {
            f.dot(0., 41., radius, col);
        }
        let hole = (32. / self.aperture.max(1.)).clamp(2., 27.);
        for i in 0..9 {
            let a = i as f32 * TAU / 9.;
            let point = |r: f32, angle: f32| (r * angle.cos(), 41. + r * angle.sin());
            let b = a + TAU / 9.;
            let twist = 0.6 + hole * 0.011;
            f.poly(
                &[
                    point(hole, a),
                    point(32., a + twist),
                    point(32., b + twist),
                    point(hole, b),
                ],
                ink.steel(if ink.dark {
                    0.58 + 0.24 * a.sin()
                } else {
                    0.25 + 0.19 * a.sin()
                }),
            );
            f.line(point(hole, a), point(32., a + twist), 0.65, dark);
        }
        f.dot(0., 41., hole, dark);
        f.dot(
            -hole * 0.3,
            41. - hole * 0.5,
            hole * 0.17,
            mint.with_alpha(0.55),
        );
        f.dot(0., 3., 1.5, red);
        for i in -9..=9 {
            let x = i as f32 * 6.;
            f.line(
                (x, 96.),
                (x, if i % 3 == 0 { 89. } else { 93. }),
                1.,
                t.palette.muted,
            );
        }
        let x = self.thirds.clamp(-9, 9) as f32 * 6.;
        f.poly(
            &[(x - 4., 84.), (x + 4., 84.), (x, 91.)],
            if self.thirds == 0 { mint } else { red },
        );
    }
}
