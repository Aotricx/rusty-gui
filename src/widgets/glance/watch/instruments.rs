use super::super::daily_parts::label;
use super::*;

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
impl Station {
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
        if self.signal == 0 {
            // A broken trace on the speaker cloth between stations.
            for i in 0..38 {
                let phase = i as f32 * 2.19 + mhz * 5.;
                let x = i as f32 * 1.7 - 54.;
                f.line(
                    (x, 62. - phase.sin() * 9.),
                    (x, 62. + phase.sin() * 9.),
                    0.85,
                    gold,
                );
            }
        }
        let a = (mhz - low) * TAU / 20.;
        f.line(
            (46. + a.sin() * 5., 63. - a.cos() * 5.),
            (46. + a.sin() * 10., 63. - a.cos() * 10.),
            2.,
            dark,
        );
    }
}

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
impl RadarScan {
    pub(super) fn lines(&self) -> [String; 3] {
        let rate = self.cells.iter().map(|c| c.rate).max().unwrap_or(0);
        [
            self.time.clone(),
            format!("Peak {rate} mm/h"),
            "10 km rings".into(),
        ]
    }
    pub(super) fn draw(&self, c: &mut Canvas<'_>, r: Rect, t: &Theme, card: &GlanceCard) {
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
impl Attitude {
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
        let mut f = field(c, fit(r, 106.));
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
        f.poly(&ground, earth.mix(gold, 0.25));
        // Concentric slices shade the rotating sphere. All edges terminate on
        // the same rim, even at the pitch limits.
        for i in 1..=8 {
            let k = i as f32 / 9.;
            let angle = arc * (1. - k);
            let band: [_; 40] = std::array::from_fn(|j| {
                let a = angle * (j as f32 * 2. / 39. - 1.);
                at(41. * a.sin(), 41. * a.cos())
            });
            f.poly(&band, earth.mix(dark, k * 0.64));
        }
        for i in 0..3 {
            let angle = (1. - arc / std::f32::consts::PI) * (i as f32 + 1.) * 0.57;
            let cap: [_; 32] = std::array::from_fn(|j| {
                let a = angle * (j as f32 * 2. / 31. - 1.) * std::f32::consts::FRAC_PI_2;
                at(41. * a.sin(), -41. * a.cos())
            });
            f.poly(&cap, white.with_alpha(0.08));
        }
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
impl Exposure {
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
        let mut f = field(c, fit(r, 94.));
        for (radius, col) in [
            (40., ink.steel(0.6)),
            (39., dark),
            (36., ink.steel(0.3)),
            (34., dark),
            (32., ink.steel(0.55)),
        ] {
            f.dot(0., 41., radius, col);
        }
        // The catch light follows the brushed rim.
        let ridges = if f.scale > 1.7 { 48 } else { 28 };
        let edge = ink.steel(0.95);
        let shadow = ink.steel(0.1);
        for i in 0..ridges {
            let a = i as f32 * TAU / ridges as f32;
            let (s, c) = a.sin_cos();
            f.line(
                (s * 40., 41. - c * 40.),
                (s * 41., 41. - c * 41.),
                1.5,
                shadow.mix(edge, 0.5 + c * 0.5),
            );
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
        let knurl = ink.steel(0.9);
        for notch in 0..ridges {
            let a = notch as f32 * TAU / ridges as f32 + self.aperture.max(1.).log2() * TAU * 0.5;
            let (s, c) = a.sin_cos();
            f.line(
                (s * 36., 41. - c * 36.),
                (s * 39., 41. - c * 39.),
                0.8,
                knurl,
            );
        }
        let a = self.aperture.max(1.).log2() * std::f32::consts::PI;
        let (sn, cs) = a.sin_cos();
        f.dot(sn * 37., 41. - cs * 37., 2.3, mint);
        f.dot(0., 3., 1.5, red);
        for i in -9..=9 {
            let x = i as f32 * 4.8;
            f.line(
                (x, 96.),
                (x, if i % 3 == 0 { 89. } else { 93. }),
                1.,
                t.palette.muted,
            );
        }
        let x = self.thirds.clamp(-9, 9) as f32 * 4.8;
        f.poly(
            &[(x - 4., 84.), (x + 4., 84.), (x, 91.)],
            if self.thirds == 0 { mint } else { red },
        );
    }
}

// Signed travel across twelve o'clock, shared by the two rotary controls.
fn turn(origin: Point, p: Point, previous: &mut Option<f32>) -> f32 {
    let angle = (p.y - origin.y).atan2(p.x - origin.x);
    let old = previous.replace(angle).unwrap_or(angle);
    let d = angle - old;
    d.sin().atan2(d.cos()) / TAU
}

#[derive(Default)]
struct Tuner {
    tuned: Option<(usize, f32)>,
    angle: Option<f32>,
}
face!(
    RadioDial,
    Station,
    Tuner,
    "FM receiver with a tuning knob and a draggable frequency needle."
);
impl RadioDial {
    fn station(&self) -> Station {
        let mut now = self.readings[self.index].clone();
        if let Some((_, frequency)) = self.state.tuned {
            let f = frequency.round() as u16;
            if f.abs_diff(now.tenths_mhz) > 1 {
                now.name = "Static".into();
                now.tenths_mhz = f;
                now.signal = 0;
            }
        }
        now
    }
    fn presets(&self) -> std::ops::Range<usize> {
        let n = self.readings.len().min(3);
        let start = self
            .index
            .saturating_sub(n / 2)
            .min(self.readings.len() - n);
        start..start + n
    }
}
impl Face for RadioDial {
    fn refresh(&mut self) {
        self.state = Tuner::default();
    }
    fn summary(&self) -> String {
        self.station().lines().join(", ")
    }
    fn arrange(&mut self, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        let s = t.spacing;
        let a = self.area;
        self.picture = if self.small() {
            top(a, a.height - s.s6)
        } else if self.large() {
            top(a, a.height - s.s8 * 3. - s.s4)
        } else {
            left(a, a.width * 0.64)
        };
        let r = self.picture;
        let h = t.control_heights.touch;
        let band = Rect::new(r.x, point(r, 0., 32.).y - h * 0.5, r.width, h);
        let knob = target(r, point(r, 46., 63.), (scale(r) * 30.).max(h));
        let both = !self.small() && r.height >= h * 2. + s.touch_gap;
        let y = if both {
            band.y.min(knob.y - s.touch_gap - h).max(r.y)
        } else {
            band.y
        };
        let band = Rect::new(r.center().x - scale(r) * 60., y, scale(r) * 120., h);
        let deed = Deed::Turn(
            [self.index as f64, 0., (self.readings.len() - 1) as f64, 1.],
            self.summary(),
        );
        self.controls.add(0, band, &self.name, deed.clone(), true);
        self.controls.grip(band);
        if both {
            self.controls.add(1, knob, "Tuning knob", deed, true);
            self.controls.grip(knob);
        }
        if self.large() {
            for (j, i) in self.presets().enumerate() {
                let r = column(bottom(a, h + s.s3), j, self.presets().len(), s.touch_gap);
                self.controls.add(
                    i + 2,
                    r,
                    self.readings[i].lines().join(", "),
                    Deed::Pick(i == self.index),
                    true,
                );
            }
        }
    }
    fn act(&mut self, a: Act) {
        let last = self.readings.len() - 1;
        let to = match a {
            Act::Drag(k, p) => {
                let mhz = self.readings[self.index].tenths_mhz as f32;
                let (_, f) = self.state.tuned.get_or_insert((self.index, mhz));
                if k == 1 {
                    *f += turn(self.controls.rect(1).center(), p, &mut self.state.angle) * 200.;
                } else {
                    *f = 980. + (p.x - self.picture.center().x) / scale(self.picture) / 0.54;
                }
                *f = f.clamp(880., 1080.);
                self.index = self
                    .readings
                    .iter()
                    .enumerate()
                    .min_by_key(|(_, st)| st.tenths_mhz.abs_diff(f.round() as u16))
                    .map_or(self.index, |(i, _)| i);
                return;
            }
            Act::Undo(_) => {
                if let Some((old, _)) = self.state.tuned {
                    self.index = old;
                }
                self.refresh();
                return;
            }
            Act::Drop(_) => self.index,
            Act::Step(_, by) => (self.index as f64 + by) as usize,
            Act::End(_, end) => {
                if end {
                    last
                } else {
                    0
                }
            }
            Act::Set(_, v) => v.round() as usize,
            Act::Press(k) => k - 2,
        }
        .min(last);
        let old = self.state.tuned.map_or(self.index, |(i, _)| i);
        self.refresh();
        self.index = to;
        if to != old {
            self.change = Some(to);
        }
    }
    fn paint_face(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        let s = t.spacing;
        let r = self.area;
        let station = self.station();
        let [freq, prog, signal] = station.lines();
        self.card.paint_picture(c, self.picture, None, t, |c, r| {
            station.draw(c, r, t, &self.card)
        });
        if self.small() {
            value(c, bottom(r, s.s6), &freq, t, 0.5);
            return;
        }
        if self.large() {
            let line = Rect::new(r.x, self.picture.bottom(), r.width, s.s8 + s.s3);
            title(c, left(line, r.width * 0.52), &freq, t, 0.);
            note(
                c,
                right(line, r.width * 0.48),
                if station.signal == 0 {
                    "Static"
                } else {
                    &signal
                },
                t,
                1.,
            );
            for (n, i) in self.presets().enumerate() {
                let key = column(
                    bottom(r, t.control_heights.touch + s.s3),
                    n,
                    self.presets().len(),
                    s.touch_gap,
                );
                tile(c, key, i == self.index && station.signal > 0, t);
                let [freq, name, _] = self.readings[i].lines();
                note(c, top(key, key.height * 0.5), &name, t, 0.5);
                value(c, bottom(key, key.height * 0.5), &freq, t, 0.5);
            }
        } else {
            let panel = right(r, r.width - self.picture.width);
            note(c, top(panel, r.height * 0.52), &prog, t, 0.5);
            value(c, panel, &freq, t, 0.5);
            note(c, bottom(panel, r.height * 0.52), &signal, t, 0.5);
        }
    }
}

#[derive(Default)]
struct Lens {
    histogram: Vec<u32>,
    angle: Option<f32>,
    start: Option<usize>,
    position: f32,
}
face!(
    ExposureMeter,
    Exposure,
    Lens,
    "Turn the aperture ring to change the iris, meter and camera settings."
);
impl ExposureMeter {
    /// Pixel counts from black to white for the metered image.
    #[must_use]
    pub fn with_histogram(mut self, bins: impl IntoIterator<Item = u32>) -> Self {
        self.state.histogram = bins.into_iter().collect();
        self
    }
    fn settings(&self, t: &Theme) -> Rect {
        let a = self.area;
        if self.large() {
            bottom(a, t.control_heights.touch + t.spacing.s3)
        } else {
            right(a, a.width - self.picture.width - t.spacing.s2)
        }
    }
}

impl Face for ExposureMeter {
    fn summary(&self) -> String {
        self.readings[self.index].lines().join(", ")
    }
    fn refresh(&mut self) {
        self.state.angle = None;
        self.state.start = None;
    }
    fn arrange(&mut self, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        let s = t.spacing;
        let a = self.area;
        self.picture = if self.small() {
            top(a, a.height - s.s6)
        } else if self.large() {
            left(top(a, a.height - s.s8 * 3.), a.width * 0.68)
        } else {
            left(a, a.width * 0.52)
        };
        let grid = fit(self.picture, 94.);
        let k = scale(grid);
        let center = point(grid, 0., 41.);
        let ring = target(self.picture, center, (k * 82.).max(t.control_heights.touch));
        self.controls.add(
            0,
            ring,
            "Aperture",
            Deed::Turn(
                [self.index as f64, 0., (self.readings.len() - 1) as f64, 1.],
                self.summary(),
            ),
            true,
        );
        self.controls.grip(ring);
        if self.large() {
            let pane = right(top(a, self.picture.height), a.width - self.picture.width);
            let n = self.readings.len().min(4);
            let start = self
                .index
                .saturating_sub(n / 2)
                .min(self.readings.len() - n);
            for i in start..start + n {
                let rect = row(pane, i - start, n, s.touch_gap);
                self.controls.add(
                    i + 1,
                    rect,
                    self.readings[i].lines()[0].clone(),
                    Deed::Pick(i == self.index),
                    true,
                );
            }
        }
    }
    fn act(&mut self, a: Act) {
        let last = self.readings.len() - 1;
        let to = match a {
            Act::Drag(_, p) => {
                if self.state.start.is_none() {
                    self.state.start = Some(self.index);
                    self.state.position = self.index as f32;
                }
                let delta = turn(self.controls.rect(0).center(), p, &mut self.state.angle);
                self.state.position = (self.state.position + 4. * delta).clamp(0., last as f32);
                self.index = self.state.position.round() as usize;
                return;
            }
            Act::Undo(_) => {
                self.index = self.state.start.unwrap_or(self.index);
                self.refresh();
                return;
            }
            Act::Drop(_) => self.index,
            Act::Step(_, n) => (self.index as f64 + n) as usize,
            Act::Set(_, v) => v.round() as usize,
            Act::End(_, end) => {
                if end {
                    last
                } else {
                    0
                }
            }
            Act::Press(k) => k - 1,
        }
        .min(last);
        if self.state.start.unwrap_or(self.index) != to {
            self.change = Some(to);
        }
        self.index = to;
        self.refresh();
    }
    fn paint_face(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        let s = t.spacing;
        let r = self.area;
        let item = &self.readings[self.index];
        self.card.paint_picture(c, self.picture, None, t, |c, r| {
            item.draw(c, r, t, &self.card)
        });
        let [f, speed, ev] = item.lines();
        if self.small() {
            value(c, bottom(r, s.s6), &f, t, 0.5);
            return;
        }
        let pane = self.settings(t);
        if !self.large() {
            note(c, top(pane, s.s8), "Aperture", t, 0.5);
            title(c, top(pane, pane.height - s.s8), &f, t, 0.5);
            note(c, bottom(pane, pane.height - s.s8), &speed, t, 0.5);
            tile(c, bottom(pane, s.s8), false, t);
            value(c, bottom(pane, s.s8), &ev, t, 0.5);
            return;
        }
        let stack = right(top(r, self.picture.height), r.width - self.picture.width);
        let n = self.readings.len().min(4);
        let start = self
            .index
            .saturating_sub(n / 2)
            .min(self.readings.len() - n);
        for i in start..start + n {
            let rect = row(stack, i - start, n, s.touch_gap);
            tile(c, rect, i == self.index, t);
            value(c, rect, &self.readings[i].lines()[0], t, 0.5);
        }
        let band = Rect::new(
            r.x,
            self.picture.bottom(),
            r.width,
            pane.y - self.picture.bottom(),
        );
        for (i, label) in [item.shutter.clone(), format!("ISO {}", item.iso), ev]
            .iter()
            .enumerate()
        {
            value(c, column(band, i, 3, s.s2), label, t, 0.5);
        }
        let pane = pane.inset(Insets::all(s.s1));
        let bins = &self.state.histogram;
        if bins.is_empty() {
            for (i, label) in ["Shutter", "Sensitivity", "Meter"].iter().enumerate() {
                note(c, column(pane, i, 3, s.s2), label, t, 0.5);
            }
        } else {
            let max = bins.iter().copied().max().unwrap_or(1).max(1);
            let ink = Tones::new(t, &self.card);
            for (i, count) in bins.iter().enumerate() {
                let h = pane.height * (*count as f32 / max as f32);
                c.fill_rect(
                    bottom(
                        column(
                            pane,
                            i,
                            bins.len(),
                            t.border_width().min(pane.width / bins.len() as f32 * 0.2),
                        ),
                        h,
                    ),
                    tone(ink, 0, if ink.dark { 0.72 } else { 0.5 }),
                );
            }
        }
    }
}
#[derive(Default)]
struct Replay {
    pose: Option<(i16, i16)>,
    start: Option<(Point, i16, i16)>,
    from: (f32, f32),
    remaining: f32,
}
face!(
    FlightHorizon,
    Attitude,
    Replay,
    "A flight log replay. Drag to explore bank and pitch without altering the recorded samples."
);
impl FlightHorizon {
    /// Display target in degrees (bank, pitch) including manual replay.
    pub fn attitude(&self) -> Option<(i16, i16)> {
        let sample = &self.readings[self.selected()?];
        Some(self.state.pose.unwrap_or((sample.bank, sample.pitch)))
    }
    fn current(&self) -> (f32, f32) {
        let (bank, pitch) = self.attitude().unwrap_or_default();
        let k = self.state.remaining / self.duration.max(1.);
        let lerp = |to: i16, from: f32| to as f32 + (from - to as f32) * k * k;
        (
            lerp(bank, self.state.from.0),
            lerp(pitch, self.state.from.1),
        )
    }
    fn move_to(&mut self, pair: (i16, i16)) {
        self.state.from = self.current();
        self.state.remaining = self.duration;
        self.state.pose = Some(pair);
    }
    fn panel(&self, t: &Theme) -> Rect {
        let r = self.area;
        if self.large() {
            bottom(r, t.control_heights.touch * 2. + t.spacing.touch_gap)
        } else {
            right(r, r.width - self.picture.width - t.spacing.s2)
        }
    }
}
impl Face for FlightHorizon {
    fn summary(&self) -> String {
        let mut item = self.readings[self.index].clone();
        (item.bank, item.pitch) = self.attitude().unwrap_or_default();
        format!("Replay, {}", item.lines().join(", "))
    }
    fn refresh(&mut self) {
        self.state = Replay::default();
    }
    fn settle(&mut self) {
        self.state.remaining = 0.;
    }
    fn moving(&self) -> bool {
        self.state.remaining > 0.
    }
    fn advance(&mut self, dt: f32) -> bool {
        self.state.remaining = (self.state.remaining - dt).max(0.);
        true
    }
    fn arrange(&mut self, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        let s = t.spacing;
        let r = self.area;
        self.picture = if self.small() {
            top(r, r.height - s.s6)
        } else if self.large() {
            top(r, r.height - self.panel(t).height - s.s8)
        } else {
            left(r, r.width * 0.52)
        };
        let (bank, pitch) = self.attitude().unwrap_or_default();
        let ball = target(
            self.picture,
            self.picture.center(),
            scale(fit(self.picture, 106.)) * 100.,
        );
        self.controls.add(
            0,
            ball,
            "Bank",
            Deed::Turn([bank as f64, -180., 180., 1.], format!("{bank}° bank")),
            true,
        );
        self.controls.grip(ball.inset(Insets::all(s.s3)));
        if self.small() {
            return;
        }
        let panel = self.panel(t);
        let h = t.control_heights.touch;
        let keys = bottom(panel, h);
        let pitch_key = if self.large() {
            left(top(panel, h), panel.width * 0.48)
        } else {
            top(panel, h)
        };
        self.controls.add(
            1,
            pitch_key,
            "Pitch",
            Deed::Turn([pitch as f64, -90., 90., 1.], format!("{pitch}° pitch")),
            true,
        );
        self.controls.add(
            2,
            if self.large() {
                right(top(panel, h), panel.width * 0.48)
            } else {
                column(keys, 0, 2, s.touch_gap)
            },
            "Recorded attitude",
            Deed::Press,
            true,
        );
        if self.readings.len() > 1 {
            if self.large() {
                let n = self.readings.len().min(4);
                let start = self
                    .index
                    .saturating_sub(n / 2)
                    .min(self.readings.len() - n);
                for i in start..start + n {
                    self.controls.add(
                        i + 3,
                        column(keys, i - start, n, s.touch_gap),
                        &self.readings[i].time,
                        Deed::Pick(i == self.index),
                        true,
                    );
                }
            } else {
                self.controls.add(
                    3,
                    column(keys, 1, 2, s.touch_gap),
                    "Next sample",
                    Deed::Press,
                    true,
                );
            }
        }
    }
    fn input(&mut self, e: &Event, ctx: &UiContext<'_>) -> bool {
        if ctx.is_focused(self.id) && self.controls.focused() == Some(0) {
            if let Event::KeyDown {
                key: Key::ArrowUp | Key::ArrowDown,
                ..
            } = e
            {
                self.act(Act::Step(
                    1,
                    if matches!(
                        e,
                        Event::KeyDown {
                            key: Key::ArrowUp,
                            ..
                        }
                    ) {
                        1.
                    } else {
                        -1.
                    },
                ));
                return true;
            }
        }
        false
    }
    fn act(&mut self, a: Act) {
        let (bank, pitch) = self.attitude().unwrap_or_default();
        let axis = |k: usize, v: i16| {
            if k == 0 {
                (v.clamp(-180, 180), pitch)
            } else {
                (bank, v.clamp(-90, 90))
            }
        };
        let target = match a {
            Act::Press(2) => {
                let item = &self.readings[self.index];
                (item.bank, item.pitch)
            }
            Act::Press(k) => {
                self.state.from = self.current();
                self.state.pose = None;
                self.index = if self.large() {
                    k - 3
                } else {
                    (self.index + 1) % self.readings.len()
                };
                self.change = Some(self.index);
                self.state.remaining = self.duration;
                return;
            }
            Act::Drag(k, p) => {
                let (origin, b, v) = *self.state.start.get_or_insert((p, bank, pitch));
                let scale = scale(fit(self.picture, 106.));
                if k == 0 {
                    (
                        (b as f32 + (p.x - origin.x) / scale * 1.8).clamp(-180., 180.) as i16,
                        (v as f32 + (origin.y - p.y) / scale).clamp(-90., 90.) as i16,
                    )
                } else {
                    axis(1, (v as f32 + (p.x - origin.x) / scale) as i16)
                }
            }
            Act::Drop(_) => {
                self.state.start = None;
                return;
            }
            Act::Undo(_) => {
                if let Some((_, b, p)) = self.state.start.take() {
                    (b, p)
                } else {
                    return;
                }
            }
            Act::Set(k, v) => axis(k, v.round() as i16),
            Act::Step(k, v) => axis(
                k,
                (if k == 0 { bank } else { pitch }).saturating_add(v as i16),
            ),
            Act::End(k, end) => axis(k, if end { 180 } else { -180 }),
        };
        self.move_to(target);
    }
    fn paint_face(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        let s = t.spacing;
        let r = self.area;
        let mut item = self.readings[self.index].clone();
        let (bank, pitch) = self.current();
        item.bank = bank.round() as i16;
        item.pitch = pitch.round() as i16;
        self.card.paint_picture(c, self.picture, None, t, |c, r| {
            item.draw(c, r, t, &self.card)
        });
        let angle = item.lines()[0].clone();
        if self.small() {
            value(c, bottom(r, s.s6), &angle, t, 0.5);
            return;
        }
        let panel = self.panel(t);
        if self.large() {
            let band = Rect::new(r.x, self.picture.bottom(), r.width, s.s8);
            note(c, left(band, r.width * 0.32), "REPLAY", t, 0.);
            value(
                c,
                Rect::new(band.x + r.width * 0.26, band.y, r.width * 0.48, band.height),
                &angle,
                t,
                0.5,
            );
            note(
                c,
                right(band, r.width * 0.32),
                &format!("{} ft", item.feet),
                t,
                1.,
            );
        } else {
            value(c, panel, &angle, t, 0.5);
        }
        for k in self.controls.keys_for_paint().filter(|k| *k != 0) {
            let key = self.controls.rect(k);
            let label = match k {
                1 => format!("Pitch {:+}°", item.pitch),
                2 => "Reset".into(),
                _ if self.large() => self.readings[k - 3].time.clone(),
                _ => "Next".into(),
            };
            tile(c, key, k == self.index + 3 && self.large(), t);
            note(c, key, &label, t, 0.5);
        }
    }
}
