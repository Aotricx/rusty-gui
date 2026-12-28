use super::super::time_parts::fade;
use super::*;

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
impl AuroraForecast {
    pub(super) fn lines(&self) -> [String; 3] {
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
    pub(super) fn draw(&self, c: &mut Canvas<'_>, r: Rect, t: &Theme, card: &GlanceCard) {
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
        for i in 0..if f.scale < 1.5 { 20 } else { 32 } {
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
            let points: [_; 39] = std::array::from_fn(|i| {
                let x = i as f32 * 6. - 114.;
                let phase = x * 0.046 + activity * 4. + j as f32;
                (
                    x,
                    33. + j as f32 * 15. + phase.sin() * 10. + (phase * 2.6).cos() * 4. - x * 0.1,
                )
            });
            let color = if j == 0 { mint } else { green };
            for k in (0..4).rev() {
                let h = 2. + k as f32 * 9.;
                let mut strip = points.to_vec();
                strip.extend(
                    points
                        .iter()
                        .rev()
                        .map(|&(x, y)| (x + h * 0.26, y - h * (0.8 + 0.19 * (x * 0.15).sin()))),
                );
                f.poly(
                    &strip,
                    color.with_alpha(activity * (0.57 - k as f32 * 0.15)),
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
impl SkiLift {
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
        let (ice, blue) = (tone(ink, 0, 0.88), tone(ink, 0, 0.62));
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
    }
    fn draw_cabin(&self, c: &mut Canvas<'_>, r: Rect, t: &Theme, card: &GlanceCard) {
        let ink = Tones::new(t, card);
        let (night, ice, red, white) = (
            tone(ink, 0, 0.28),
            tone(ink, 0, 0.88),
            tone(ink, 7, 0.6),
            ink.white(),
        );
        let mut f = field(c, r);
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
impl Approach {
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
    }
    fn draw_flag(&self, c: &mut Canvas<'_>, r: Rect, t: &Theme, card: &GlanceCard, lateral: f32) {
        let ink = Tones::new(t, card);
        let (white, dark) = (ink.white(), tone(ink, 2, 0.38));
        let mut f = field(c, r);
        let [front, pin, back] = self.yards;
        let depth = pin.saturating_sub(front) as f32 / back.saturating_sub(front).max(1) as f32;
        let y = 53. - depth.min(1.) * 26.;
        let x = lateral;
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
impl HiveCheck {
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
        for (i, (x, y, a)) in [(-31., 26., 0.5), (34., 74., -0.8), (-15., 76., 0.25)]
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

#[derive(Default)]
struct Cable {
    mountain: Still,
    position: Option<u8>,
    grab: Option<(f32, u8)>,
    change: Option<(usize, u8)>,
}
face!(
    SkiArea,
    SkiLift,
    Cable,
    "Lift status and waits, with a cabin you can move along its cable."
);
impl SkiArea {
    /// Last lift index and cable position (%) chosen on the picture.
    pub fn take_position(&mut self) -> Option<(usize, u8)> {
        self.state.change.take()
    }
    fn cabin(&self) -> SkiLift {
        let mut line = self.readings[self.index].clone();
        line.position = self.state.position.unwrap_or(line.position).min(100);
        line
    }
    fn lines_on_page(&self) -> std::ops::Range<usize> {
        let n = self.readings.len().min(3);
        let start = self
            .index
            .saturating_sub(n / 2)
            .min(self.readings.len() - n);
        start..start + n
    }
    fn wait_row(&self, i: usize, t: &Theme) -> Rect {
        let rows = self.lines_on_page();
        let pane = bottom(
            self.area,
            3. * t.control_heights.touch + 2. * t.spacing.touch_gap,
        );
        row(pane, i - rows.start, rows.len(), t.spacing.touch_gap)
    }
}
impl Face for SkiArea {
    fn refresh(&mut self) {
        self.state = Cable::default();
    }
    fn summary(&self) -> String {
        self.cabin().lines().join(", ")
    }
    fn arrange(&mut self, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        let s = t.spacing;
        let r = self.area;
        self.picture = if self.small() {
            top(r, r.height - s.s6)
        } else if self.large() {
            top(
                r,
                r.height - 3. * t.control_heights.touch - 2. * s.touch_gap - s.s8,
            )
        } else {
            left(r, r.width * 0.54)
        };
        let item = self.cabin();
        let x = item.position as f32 - 50.;
        let cab = target(
            self.picture,
            point(self.picture, x, 51.5 - x * 0.25),
            t.control_heights.touch.max(scale(self.picture) * 32.),
        );
        self.controls.add(
            0,
            cab,
            "Cabin",
            Deed::Turn(
                [item.position as f64, 0., 100., 1.],
                item.lines()[2].clone(),
            ),
            true,
        );
        self.controls.grip(cab);
        if self.large() {
            for i in self.lines_on_page() {
                let line = &self.readings[i];
                self.controls.add(
                    i + 1,
                    self.wait_row(i, t),
                    line.lines().join(", "),
                    Deed::Pick(i == self.index),
                    true,
                );
            }
        }
        if !self.small() && self.readings.len() > if self.large() { 3 } else { 1 } {
            let r = if self.large() {
                right(top(r, t.control_heights.touch), t.control_heights.touch)
            } else {
                bottom(
                    right(r, r.width - self.picture.width - s.s2),
                    t.control_heights.touch,
                )
            };
            self.controls
                .add(usize::MAX, r, "Next lift", Deed::Press, true);
        }
    }
    fn act(&mut self, a: Act) {
        let old = self.cabin().position;
        let next = match a {
            Act::Drag(_, p) => {
                let (x, v) = *self.state.grab.get_or_insert((p.x, old));
                self.state.position = Some(
                    (v as f32 + (p.x - x) / scale(self.picture))
                        .round()
                        .clamp(0., 100.) as u8,
                );
                return;
            }
            Act::Undo(_) => {
                self.state.position = self.state.grab.take().map(|(_, v)| v);
                return;
            }
            Act::Drop(_) => {
                self.state.grab = None;
                old
            }
            Act::Step(_, n) => (old as f64 + n) as u8,
            Act::Set(_, v) => v.round() as u8,
            Act::End(_, end) => {
                if end {
                    100
                } else {
                    0
                }
            }
            Act::Press(k) => {
                self.index = if k == usize::MAX {
                    (self.index + 1) % self.readings.len()
                } else {
                    k - 1
                };
                self.change = Some(self.index);
                self.refresh();
                return;
            }
        }
        .min(100);
        self.state.position = Some(next);
        self.state.change = Some((self.index, next));
    }
    fn paint_face(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        let s = t.spacing;
        let r = self.area;
        let item = self.cabin();
        self.card.paint_picture(c, self.picture, None, t, |c, r| {
            self.state
                .mountain
                .paint(c, r, t, &self.card, 0, |c| item.draw(c, r, t, &self.card));
            item.draw_cabin(c, r, t, &self.card);
        });
        let wait = item.lines()[0].clone();
        if self.small() {
            value(c, bottom(r, s.s6), &wait, t, 0.5);
            return;
        }
        let open = self.readings.iter().filter(|v| v.wait.is_some()).count();
        let count = format!("{open}/{} open", self.readings.len());
        if self.large() {
            let band = Rect::new(r.x, self.picture.bottom(), r.width, s.s8);
            value(c, left(band, r.width * 0.45), &count, t, 0.);
            note(
                c,
                right(band, r.width * 0.55),
                &format!("{}% up  ·  {} cm snow", item.position, item.snow),
                t,
                1.,
            );
            for i in self.lines_on_page() {
                let line = &self.readings[i];
                let rr = self.wait_row(i, t);
                tile(c, rr, i == self.index, t);
                let inner = rr.inset(Insets::all(s.s2));
                value(c, left(inner, inner.width * 0.43), &line.name, t, 0.);
                note(
                    c,
                    column(inner, 1, 3, 0.),
                    &format!("{} cm", line.snow),
                    t,
                    1.,
                );
                value(c, right(inner, inner.width * 0.32), &line.lines()[0], t, 1.);
            }
        } else {
            let info = right(r, r.width - self.picture.width - s.s2);
            note(c, top(info, s.s6), &count, t, 0.5);
            title(c, top(info, info.height - s.s8), &wait, t, 0.5);
            note(
                c,
                top(info, info.height + s.s3),
                &format!("{} cm snow", item.snow),
                t,
                0.5,
            );
            if !self.controls.has(usize::MAX) {
                value(c, bottom(info, s.s8), &item.name, t, 0.5);
            }
        }
        if self.controls.has(usize::MAX) {
            let btn = self.controls.rect(usize::MAX);
            tile(c, btn, false, t);
            value(
                c,
                btn,
                &if self.large() {
                    "›".into()
                } else {
                    format!("{}  ›", item.name)
                },
                t,
                0.5,
            );
        }
    }
}

#[derive(Default)]
struct Aim {
    course: Still,
    clubs: Vec<(String, u16)>,
    pin: Option<(f32, u16)>,
    start: Option<(f32, u16)>,
    change: Option<(usize, u16)>,
}
face!(
    GolfHole,
    Approach,
    Aim,
    "A draggable flag and a carry chart for the player's own bag."
);
impl GolfHole {
    /// Club names and normal carry in yards, in any order.
    #[must_use]
    pub fn with_clubs(mut self, bag: impl IntoIterator<Item = (impl Into<String>, u16)>) -> Self {
        self.state.clubs = bag.into_iter().map(|(name, d)| (name.into(), d)).collect();
        self
    }
    /// Last hole index and chosen carry in yards.
    pub fn take_target(&mut self) -> Option<(usize, u16)> {
        self.state.change.take()
    }
    fn pin(&self) -> (f32, u16) {
        self.state
            .pin
            .unwrap_or((6., self.readings[self.index].yards[1]))
    }
    fn club(&self) -> String {
        self.state
            .clubs
            .iter()
            .min_by_key(|(_, d)| d.abs_diff(self.pin().1))
            .map_or_else(|| "Target".into(), |(n, _)| n.clone())
    }
    fn yardages(&self, t: &Theme) -> Rect {
        bottom(self.area, t.control_heights.touch + t.spacing.s2)
    }
}
impl Face for GolfHole {
    fn refresh(&mut self) {
        self.state.pin = None;
        self.state.start = None;
        self.state.change = None;
    }
    fn summary(&self) -> String {
        let l = self.readings[self.index].lines();
        format!("{} yd, {}, {}, {}", self.pin().1, self.club(), l[1], l[2])
    }
    fn arrange(&mut self, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        let s = t.spacing;
        let r = self.area;
        self.picture = if self.small() {
            top(r, r.height - s.s6)
        } else if self.large() {
            top(r, r.height - self.yardages(t).height - s.s8 * 2.)
        } else {
            left(top(r, r.height - self.yardages(t).height), r.width * 0.49)
        };
        let [front, _, back] = self.readings[self.index].yards;
        let k = scale(self.picture);
        let hit = target(
            self.picture,
            point(self.picture, 3., 38.),
            (k * 68.).max(t.control_heights.touch),
        );
        self.controls.add(
            0,
            hit,
            "Target",
            Deed::Turn(
                [
                    self.pin().1 as f64,
                    front as f64,
                    back.max(front) as f64,
                    1.,
                ],
                self.summary(),
            ),
            true,
        );
        self.controls.grip(hit);
        if !self.small() && self.readings.len() > 1 {
            let btn = if self.large() {
                Rect::new(
                    r.x,
                    self.picture.bottom() + s.s2,
                    s.s8 * 3. + s.s4,
                    t.control_heights.touch,
                )
            } else {
                top(
                    right(r, r.width - self.picture.width - s.s2),
                    t.control_heights.touch,
                )
            };
            self.controls.add(1, btn, "Next hole", Deed::Press, true);
        }
    }
    fn act(&mut self, a: Act) {
        let [front, _, back] = self.readings[self.index].yards;
        let (x, old) = self.pin();
        let y = match a {
            Act::Drag(_, p) => {
                self.state.start.get_or_insert((x, old));
                let k = scale(self.picture);
                let d = ((point(self.picture, 0., 53.).y - p.y) / k / 26.).clamp(0., 1.);
                let lateral = ((p.x - self.picture.center().x) / k).clamp(-17., 23.);
                self.state.pin = Some((
                    lateral,
                    front + (d * back.saturating_sub(front) as f32).round() as u16,
                ));
                return;
            }
            Act::Undo(_) => {
                self.state.pin = self.state.start.take();
                return;
            }
            Act::Drop(_) => {
                self.state.start = None;
                old
            }
            Act::Step(_, by) => (old as f64 + by) as u16,
            Act::Set(_, v) => v.round() as u16,
            Act::End(_, end) => {
                if end {
                    back
                } else {
                    front
                }
            }
            Act::Press(_) => {
                self.index = (self.index + 1) % self.readings.len();
                self.change = Some(self.index);
                self.refresh();
                return;
            }
        }
        .clamp(front, back.max(front));
        self.state.pin = Some((x, y));
        self.state.change = Some((self.index, y));
    }
    fn paint_face(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        let s = t.spacing;
        let r = self.area;
        let mut item = self.readings[self.index].clone();
        let (x, yd) = self.pin();
        item.yards[1] = yd;
        self.card.paint_picture(c, self.picture, None, t, |c, r| {
            self.state
                .course
                .paint(c, r, t, &self.card, 0, |c| item.draw(c, r, t, &self.card));
            item.draw_flag(c, r, t, &self.card, x)
        });
        let dist = format!("{yd} yd");
        if self.small() {
            value(c, bottom(r, s.s6), &dist, t, 0.5);
            return;
        }
        let info = if self.large() {
            Rect::new(r.x, self.picture.bottom(), r.width, s.s8 * 2.)
        } else {
            right(
                top(r, self.picture.height),
                r.width - self.picture.width - s.s2,
            )
        };
        let hole = format!("Hole {}  ·  Par {}", item.hole, item.par);
        if self.controls.has(1) {
            let b = self.controls.rect(1);
            tile(c, b, false, t);
            note(c, b, &format!("{hole} ›"), t, 0.5);
        } else {
            note(c, top(info, s.s6), &hole, t, 0.5);
        }
        let line = if self.large() && self.controls.has(1) {
            right(info, info.width - self.controls.rect(1).width - s.s2)
        } else {
            bottom(info, info.height - t.control_heights.touch)
        };
        title(c, left(line, line.width * 0.55), &dist, t, 0.5);
        value(c, right(line, line.width * 0.45), &self.club(), t, 0.5);
        let [front, _, back] = item.yards;
        for (i, (name, d)) in [
            ("Front", front),
            ("Middle", front.midpoint(back)),
            ("Back", back),
        ]
        .iter()
        .enumerate()
        {
            let block = column(self.yardages(t), i, 3, s.s2);
            note(c, top(block, s.s5), name, t, 0.5);
            title(c, bottom(block, s.s8), &d.to_string(), t, 0.5);
        }
    }
}

#[derive(Default)]
struct Inspection {
    comb: Still,
    notes: Vec<Vec<String>>,
    frame: usize,
}
face!(
    BeeHive,
    HiveCheck,
    Inspection,
    "Inspect marked frames and compare coverage across colonies."
);
impl BeeHive {
    /// Optional observations, in frame order, one collection per colony.
    #[must_use]
    pub fn with_frames(
        mut self,
        notes: impl IntoIterator<Item = impl IntoIterator<Item = impl Into<String>>>,
    ) -> Self {
        self.state.notes = notes
            .into_iter()
            .map(|row| row.into_iter().map(Into::into).collect())
            .collect();
        self
    }
    /// Zero-based index of the frame being inspected.
    pub fn frame(&self) -> Option<usize> {
        self.selected()
            .and_then(|_| (self.count() > 0).then_some(self.state.frame))
    }
    fn count(&self) -> usize {
        self.readings[self.index].frames as usize
    }
    fn detail(&self) -> String {
        self.state
            .notes
            .get(self.index)
            .and_then(|row| row.get(self.state.frame))
            .cloned()
            .unwrap_or_else(|| "No note".into())
    }
    fn marked(&self) -> std::ops::Range<usize> {
        let n = if self.large() { 3 } else { 2 };
        let start = self.state.frame / n * n;
        start..(start + n).min(self.count())
    }
    fn marker(&self, i: usize, t: &Theme) -> Rect {
        let x = if self.large() {
            (i % 3) as f32 * 38. - 47.5
        } else {
            (i % 2) as f32 * 57. - 28.5
        };
        target(
            self.picture,
            point(self.picture, x, 50.),
            t.control_heights.touch,
        )
    }
}
impl Face for BeeHive {
    fn refresh(&mut self) {
        self.state.comb = Still::default();
        self.state.frame = 0;
    }
    fn summary(&self) -> String {
        let info = self.readings[self.index].lines().join(", ");
        if self.count() == 0 {
            return info;
        }
        format!("{info}, Frame {}, {}", self.state.frame + 1, self.detail())
    }
    fn arrange(&mut self, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        let s = t.spacing;
        let r = self.area;
        self.picture = if self.small() {
            top(r, r.height - s.s6)
        } else if self.large() {
            top(r, r.height * 0.56)
        } else {
            left(r, r.width * 0.55)
        };
        if self.small() {
            if self.count() > 0 {
                self.controls
                    .add(0, self.picture, "Next frame", Deed::Press, true);
            }
            return;
        }
        for i in self.marked() {
            self.controls.add(
                i + 2,
                self.marker(i, t),
                format!("Frame {}", i + 1),
                Deed::Pick(i == self.state.frame),
                true,
            );
        }
        let tray = if self.large() {
            bottom(r, t.control_heights.touch)
        } else {
            right(r, r.width - self.picture.width - s.s2)
        };
        if self.count() > 0 {
            self.controls.add(
                0,
                if self.large() {
                    right(tray, tray.width * 0.48)
                } else {
                    bottom(tray, t.control_heights.touch)
                },
                "Next frame",
                Deed::Press,
                true,
            );
        }
        if self.readings.len() > 1 {
            self.controls.add(
                1,
                if self.large() {
                    left(tray, tray.width * 0.48)
                } else {
                    top(tray, t.control_heights.touch)
                },
                "Next colony",
                Deed::Press,
                true,
            );
        }
    }
    fn act(&mut self, a: Act) {
        if let Act::Press(k) = a {
            match k {
                0 => self.state.frame = (self.state.frame + 1) % self.count().max(1),
                1 => {
                    self.index = (self.index + 1) % self.readings.len();
                    self.change = Some(self.index);
                    self.state.frame = 0;
                }
                _ => self.state.frame = k - 2,
            }
        }
    }
    fn paint_face(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        let s = t.spacing;
        let r = self.area;
        let item = &self.readings[self.index];
        self.card.paint_picture(c, self.picture, None, t, |c, r| {
            self.state.comb.paint(c, r, t, &self.card, self.index, |c| {
                item.draw(c, r, t, &self.card)
            });
        });
        let [honey, _, traffic] = item.lines();
        let detail = self.detail();
        if self.small() {
            value(
                c,
                bottom(r, s.s6),
                &format!("#{}  {detail}", self.state.frame + 1),
                t,
                0.5,
            );
            return;
        }
        for i in self.marked() {
            let marker = self.marker(i, t).inset(Insets::all(s.s2));
            let on = i == self.state.frame;
            let p = &t.palette;
            c.fill_circle(
                marker.center(),
                marker.width * 0.5,
                if on { p.accent } else { p.surface },
            );
            text(
                c,
                t,
                marker,
                &(i + 1).to_string(),
                (t.type_scale.copy, FontWeight::SemiBold),
                if on { p.accent_text } else { p.text },
                0.5,
            );
        }
        let panel = if self.large() {
            bottom(r, r.height - self.picture.height)
        } else {
            right(r, r.width - self.picture.width - s.s2)
        };
        if self.large() {
            let line = top(panel, s.s8);
            title(c, left(line, line.width * 0.48), &honey, t, 0.);
            note(c, right(line, line.width * 0.52), &traffic, t, 1.);
            let bars = Rect::new(line.x, line.bottom() + s.s1, line.width, s.s3);
            let n = self.count().min((bars.width / s.s2) as usize);
            for i in 0..n {
                let filled = i * self.count() < n * item.occupied as usize;
                c.fill_rounded_rect(
                    column(bars, i, n, s.s1),
                    CornerRadii::all(t.radii.sm),
                    if filled {
                        tone(Tones::new(t, &self.card), 1, 0.68)
                    } else {
                        t.palette.field_edge
                    },
                );
            }
            let label = Rect::new(bars.x, bars.bottom(), bars.width, s.s8);
            note(
                c,
                label,
                &format!("{} of {} frames occupied", item.occupied, item.frames),
                t,
                0.,
            );
            value(c, right(label, label.width * 0.38), &self.detail(), t, 1.);
        } else {
            value(c, top(panel, panel.height - s.s6), &honey, t, 0.5);
            note(
                c,
                bottom(panel, panel.height - s.s6),
                &self.detail(),
                t,
                0.5,
            );
        }
        let h = t.control_heights.touch;
        let tray = bottom(panel, h);
        let colony = if self.large() {
            left(tray, tray.width * 0.48)
        } else {
            top(panel, h)
        };
        let frame = if self.large() {
            right(tray, tray.width * 0.48)
        } else {
            tray
        };
        if self.controls.has(1) {
            tile(c, colony, false, t);
        }
        value(c, colony, &item.colony, t, 0.5);
        if self.count() > 0 {
            tile(c, frame, false, t);
            note(
                c,
                frame,
                &format!("Frame {} / {}  ›", self.state.frame + 1, item.frames),
                t,
                0.5,
            );
        }
    }
}
