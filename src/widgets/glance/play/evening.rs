use super::*;

fn names(input: impl IntoIterator<Item = impl AsRef<str>>) -> Vec<String> {
    input
        .into_iter()
        .map(|s| crate::untrusted::display_text(s.as_ref()).into_owned())
        .collect()
}
fn column(x: f32, w: f32, count: usize) -> usize {
    (part((x / w + 1.) / 2.) * count as f32) as usize
}
fn centre(j: usize, w: f32, count: usize) -> f32 {
    w * ((2. * j as f32 + 1.) / count as f32 - 1.)
}
game!(PrizeClaw,"Move a claw above a row of prizes and release to drop it. The move identifies the bay.",prizes:Vec<String>);
impl PrizeClaw {
    /// Prizes from left to right.
    pub fn new(prizes: impl IntoIterator<Item = impl AsRef<str>>) -> Self {
        Self {
            b: Play::new(),
            prizes: names(prizes),
        }
    }
    /// Restock the machine.
    pub fn set_prizes(&mut self, prizes: impl IntoIterator<Item = impl AsRef<str>>) {
        self.prizes = names(prizes);
        self.b.refresh(self.count());
    }
}
fn plush(f: &mut Field<'_, '_>, i: Tones<'_>, j: usize, x: f32, y: f32, k: f32) {
    let color = tone(i, [1, 6, 2, 4, 3][j % 5], 0.77);
    for side in [-1., 1.] {
        let x = x + side * k * 7.;
        if j % 2 == 0 {
            f.dot(x, y - k * 7., k * 4.5, color);
            f.dot(x, y - k * 7., k * 2.5, tone(i, 4, 0.89));
        } else {
            f.poly(
                &[
                    (x - side * k * 5., y - 7. * k),
                    (x + side * 3. * k, y - 13. * k),
                    (x + side * 2. * k, y - 2. * k),
                ],
                color,
            );
        }
    }
    f.dot(x, y + 2. * k, 10. * k, i.night().with_alpha(0.6));
    f.dot(x, y, 10. * k, color);
    f.dot(x, y + 3. * k, 4. * k, i.white());
    for side in [-1., 1.] {
        f.dot(x + side * 4. * k, y - 2. * k, 1.3 * k, i.night());
    }
    f.dot(x, y + 2. * k, 1.6 * k, i.night());
}
impl Game for PrizeClaw {
    const NAME: &'static str = "Prize claw";
    const CAPTION: Caption = Caption::Left;
    const ANIMATE: bool = true;
    fn count(&self) -> usize {
        self.prizes.len()
    }
    fn hit(&self, p: XY, w: f32) -> usize {
        column(p.0, w, self.count())
    }
    fn read(&self) -> String {
        self.prizes[self.value()].clone()
    }
    fn note(&self) -> String {
        format!("Bay {} of {}", self.value() + 1, self.count())
    }
    fn draw(&self, f: &mut Field<'_, '_>, i: Tones<'_>, w: f32, large: bool) {
        f.rect([-w, 0., w * 2., 100.], 0., tone(i, 6, 0.33));
        for j in -4..=4 {
            let x = j as f32 * 33.;
            f.poly(
                &[(x, 0.), (x + 9., 0.), (x - 28., 100.), (x - 37., 100.)],
                i.white().with_alpha(0.06),
            );
        }
        let x = centre(self.value(), w, self.count());
        let k = (w / self.count() as f32 / 12.).min(1.25);
        f.poly(
            &[(x - 3., 16.), (x + 3., 16.), (x + 14., 86.), (x - 14., 86.)],
            i.white().with_alpha(0.16),
        );
        for j in 0..self.count() {
            plush(f, i, j, centre(j, w, self.count()), 74., k);
        }
        let y = 30. + (PI * self.b.progress).sin() * 32.;
        f.line((-w, 9.), (w, 9.), 3., i.steel(0.8));
        f.line((x, 9.), (x, y), 2., i.night());
        f.rect([x - 8., 5., 16., 9.], 0., tone(i, 1, 0.7));
        for side in [-1., 1.] {
            let path = [
                (x, y),
                (x + side * 11., y + 7.),
                (x + side * 12., y + 15.),
                (x + side * 6., y + 21.),
            ];
            f.ribbon(&path, [4., 0.8], i.white());
            f.dot(x + side * 11., y + 7., 1., i.night());
        }
        f.dot(x, y, 5., tone(i, 3, 0.83));
        f.dot(x, y, 2., i.night());
        f.rect([-w, 86., 2. * w, 14.], 0., tone(i, 4, 0.56));
        for j in -7..=7 {
            f.dot(j as f32 * 12., 92., 2., tone(i, 3, 0.9));
        }
        if large {
            for side in [-1., 1.] {
                f.line(
                    (side * (w - 2.), 0.),
                    (side * (w - 2.), 86.),
                    2.,
                    i.white().with_alpha(0.45),
                );
            }
        }
    }
    fn detail(&self, c: &mut Canvas<'_>, r: Rect, i: Tones<'_>) {
        let mut f = Field::new(c, r, 30.);
        let x = -r.width / 2. / f.scale + 14.;
        plush(&mut f, i, self.value(), x, 16., 1.);
        words(
            c,
            section(r, 0.22, 1.),
            i.t,
            "Release to drop the claw",
            i.t.type_scale.copy,
            0.,
        );
    }
}

game!(FireworkShow,"Launch a shell from a station on the waterfront. The move is its zero-based station.",stations:usize);
impl FireworkShow {
    /// Number of launch stations across the waterfront.
    pub fn new(stations: usize) -> Self {
        let mut b = Play::new();
        b.value = stations / 2;
        Self { b, stations }
    }
    /// Change the available launch sites.
    pub fn set_stations(&mut self, n: usize) {
        self.stations = n;
        self.b.refresh(n);
    }
}
fn burst(f: &mut Field<'_, '_>, o: XY, r: f32, color: Color, i: Tones<'_>, rays: usize) {
    for j in 0..rays {
        let a = TAU * j as f32 / rays as f32;
        let radius = r * if j % 2 == 0 { 1. } else { 0.72 };
        let tip = polar(o, radius, a);
        f.line(polar(o, 0.24 * radius, a), tip, 0.85, color);
        f.dot(tip.0, tip.1, 1., i.white());
        let (x, y) = polar(o, radius * 1.16, a);
        f.dot(x, y + 1.5, 0.65, color);
    }
    f.dot(o.0, o.1, 2., i.white());
}
impl Game for FireworkShow {
    const NAME: &'static str = "Fireworks";
    const CAPTION: Caption = Caption::Above;
    const ANIMATE: bool = true;
    fn count(&self) -> usize {
        self.stations
    }
    fn hit(&self, p: XY, w: f32) -> usize {
        column(p.0, w, self.count())
    }
    fn read(&self) -> String {
        format!("Pier {}", self.value() + 1)
    }
    fn note(&self) -> String {
        ["Gold willow", "Pink star", "Blue star"][self.value() % 3].into()
    }
    fn draw(&self, f: &mut Field<'_, '_>, i: Tones<'_>, w: f32, large: bool) {
        let night = tone(i, 0, 0.21);
        f.rect([-w, 0., w * 2., 100.], 0., night);
        f.rect([-w, 79., w * 2., 21.], 0., tone(i, 0, 0.31));
        for j in -15i32..=15 {
            let x = 10. * j as f32;
            let y = 58. + (j * 7).rem_euclid(16) as f32;
            f.rect([x, y, 10., 79. - y], 0., i.night());
            if j % 4 == 0 {
                f.line((x + 5., y - 7.), (x + 5., y), 0.8, i.night());
                f.dot(x + 5., y - 7., 0.76, tone(i, 7, 0.7));
            }
            if j % 3 != 0 {
                for k in 0..2 {
                    f.rect(
                        [x + 2. + 4. * k as f32, y + 3., 1.5, 2.],
                        0.,
                        tone(i, 3, 0.85),
                    );
                }
            }
        }
        let x = centre(self.value(), w, self.count());
        let u = x * (w - 24.) / w;
        let color = tone(i, [3, 4, 0][self.value() % 3], 0.81);
        if large || w > 94. {
            burst(f, (-w * 0.64, 42.), 12., tone(i, 2, 0.76), i, 12);
            burst(f, (w * 0.61, 23.), 14., tone(i, 4, 0.8), i, 14);
        }
        let y = 78. - 46. * (self.b.progress * 3.).min(1.);
        f.ribbon(&[(x, 78.), (u, y)], [0.3, 1.6], color);
        burst(
            f,
            (u, y),
            23. * part((self.b.progress - 0.33) * 1.5),
            color,
            i,
            24,
        );
        for j in -5..=5 {
            let v = j as f32 * w / 6.;
            f.line((v, 80.), (v + 4., 80.), 0.65, i.white().with_alpha(0.55));
            f.line(
                (v + 2., 85.),
                (v + 7., 85.),
                0.7,
                tone(i, 3, 0.85).with_alpha(0.38),
            );
        }
        for j in 0..7 {
            let len = 14. - j as f32 * 1.6;
            let x = x + (j as f32 * 5.).sin() * 4.;
            let y = 81. + j as f32 * 2.7;
            f.line(
                (x - len, y),
                (x + len, y),
                1.2,
                color.with_alpha(0.78 - j as f32 * 0.08),
            );
        }
    }
    fn detail(&self, c: &mut Canvas<'_>, r: Rect, i: Tones<'_>) {
        let mut f = Field::new(c, r, 30.);
        let w = r.width / 2. / f.scale;
        for j in 0..3 {
            let x = centre(j, w, 3);
            burst(
                &mut f,
                (x, 15.),
                8.,
                tone(i, [3, 4, 0][j], if i.dark { 0.8 } else { 0.54 }),
                i,
                12,
            );
            if j == self.value() % 3 {
                ring(&mut f, (x, 15.), 13., 1., i.t.palette.text);
            }
        }
    }
}

game!(FishingLake,"Cast at a depth sounding. The move identifies the selected sounding.",depths:Vec<f32>);
impl FishingLake {
    /// Equally spaced soundings in metres, from left to right.
    pub fn new(depths: impl IntoIterator<Item = f32>) -> Self {
        let mut g = Self {
            b: Play::new(),
            depths: vec![],
        };
        g.set_depths(depths);
        g
    }
    /// Replace the underwater profile.
    pub fn set_depths(&mut self, depths: impl IntoIterator<Item = f32>) {
        self.depths = depths
            .into_iter()
            .map(|d| if d.is_finite() { d.max(0.) } else { 0. })
            .collect();
        self.b.refresh(self.count());
    }
    fn deepest(&self) -> f32 {
        self.depths.iter().copied().fold(0., f32::max)
    }
}
impl Game for FishingLake {
    const NAME: &'static str = "Casting spot";
    const CAPTION: Caption = Caption::Below;
    fn count(&self) -> usize {
        self.depths.len()
    }
    fn hit(&self, p: XY, w: f32) -> usize {
        column(p.0, w, self.count())
    }
    fn read(&self) -> String {
        format!("{:.1} m", self.depths[self.value()])
    }
    fn note(&self) -> String {
        format!("Spot {} of {}", self.value() + 1, self.count())
    }
    fn draw(&self, f: &mut Field<'_, '_>, i: Tones<'_>, w: f32, large: bool) {
        f.rect([-w, 0., 2. * w, 100.], 0., tone(i, 1, 0.84));
        f.dot(0.49 * w, 18., 10., tone(i, 3, 0.95));
        f.poly(
            &[
                (-w, 13.),
                (-0.4 * w, 32.),
                (0., 21.),
                (0.4 * w, 36.),
                (w, 19.),
                (w, 48.),
                (-w, 48.),
            ],
            i.of(6, [0.51; 2], 0.09),
        );
        for j in -18..=18 {
            let x = j as f32 * 9.;
            let y = 29. + (x * 0.4).sin() * 6.;
            f.poly(&[(x - 8., 42.), (x, y), (x + 8., 42.)], tone(i, 2, 0.31));
        }
        f.rect([-w, 41., 2. * w, 59.], 0., tone(i, 2, 0.52));
        for j in 0..4 {
            f.rect(
                [-w, 51. + j as f32 * 10., 2. * w, 10.],
                0.,
                i.night().with_alpha(0.08 * (j + 1) as f32),
            );
        }
        for x in [-0.74 * w, 0.14 * w, 0.48 * w] {
            f.poly(
                &[(x, 41.), (x + 8., 41.), (x - 13., 96.), (x - 27., 96.)],
                i.white().with_alpha(0.075),
            );
        }
        let max = self.deepest().max(f32::EPSILON);
        let mut bed = vec![(-w, 100.), (-w, 50.)];
        for (j, d) in self.depths.iter().enumerate() {
            bed.push((centre(j, w, self.count()), 54. + 40. * (*d / max)));
        }
        bed.extend([(w, 50.), (w, 100.)]);
        f.poly(&bed, tone(i, 2, 0.25));
        f.ribbon(&bed, [1., 1.], tone(i, 2, 0.66));
        for j in 0..7 {
            let x = w * 0.8 * (j as f32 * 7.3).cos();
            let y = 44. + (j % 3) as f32 * 3.;
            f.line((x - 6., y), (x + 6., y), 0.8, i.white().with_alpha(0.55));
        }
        let x = centre(self.value(), w, self.count());
        let boat = if x > 0. { -0.53 * w } else { 0.53 * w };
        f.stamp(
            "M-18 0 L18 0 L11 7 L-11 7 Z",
            (boat, 35.),
            [0., 1.],
            tone(i, 7, 0.52),
        );
        f.line((boat - 17., 36.), (boat + 17., 36.), 1.6, i.white());
        f.dot(boat, 26., 3., i.night());
        f.line((boat, 30.), (boat, 35.), 5., i.night());
        let tip = (boat - boat.signum() * 22., 14.);
        f.line((boat, 33.), tip, 1.4, i.night());
        f.line(tip, (x, 43.), 0.8, i.white());
        f.line(
            (x, 43.),
            (x, 50. + 40. * (self.depths[self.value()] / max)),
            0.6,
            i.white(),
        );
        f.dot(x, 42., 3.6, i.white());
        f.dot(x, 40., 3., tone(i, 7, 0.58));
        if large {
            let y = 50. + 40. * (self.depths[self.value()] / max);
            f.stamp(
                "M0 -2 L0 0 Q0 5 -3 3 L-4 1 L-2 2 Q-1 3 -1 0 Z",
                (x, y),
                [0., 1.],
                i.white(),
            );
            for side in [-1., 1.] {
                for j in 0..5 {
                    let x = side * (w - 5. - j as f32 * 3.);
                    f.ribbon(
                        &[
                            (x, 86.),
                            (x + side * 2., 76.),
                            (x - side * 3., 65. + j as f32 * 3.),
                        ],
                        [2., 0.3],
                        tone(i, 5, 0.57),
                    );
                }
            }
        }
    }
    fn detail(&self, c: &mut Canvas<'_>, r: Rect, i: Tones<'_>) {
        fact(
            c,
            section(r, 0., 0.33),
            i.t,
            "Shallows",
            &format!(
                "{:.1} m",
                self.depths.iter().copied().fold(f32::INFINITY, f32::min)
            ),
        );
        fact(
            c,
            section(r, 0.33, 0.66),
            i.t,
            "Deepest",
            &format!("{:.1} m", self.deepest()),
        );
        fact(
            c,
            section(r, 0.66, 1.),
            i.t,
            "Soundings",
            &self.count().to_string(),
        );
    }
}
game!(WineCellar,"Choose a wine from the rack. A move is the index of a lot, including empty lots.",lots:Vec<(String,u16,u32)>);
impl WineCellar {
    /// Supply name, vintage and number of bottles per lot in shelf order.
    pub fn new<S: AsRef<str>>(lots: impl IntoIterator<Item = (S, u16, u32)>) -> Self {
        let mut g = Self {
            b: Play::new(),
            lots: vec![],
        };
        g.set_lots(lots);
        g
    }
    /// Refresh stock and vintage labels.
    pub fn set_lots<S: AsRef<str>>(&mut self, lots: impl IntoIterator<Item = (S, u16, u32)>) {
        self.lots = lots
            .into_iter()
            .map(|(s, y, n)| {
                (
                    crate::untrusted::display_text(s.as_ref()).into_owned(),
                    y,
                    n,
                )
            })
            .collect();
        self.b.refresh(self.count());
    }
    fn grid(&self, w: f32) -> (usize, usize, f32) {
        let cols = ((self.count() as f32 * w / 50.).sqrt().round() as usize)
            .max(1)
            .min(self.count());
        let rows = self.count().div_ceil(cols);
        (cols, rows, (2. * w / cols as f32).min(100. / rows as f32))
    }
    fn rack(&self, w: f32) -> impl Iterator<Item = XY> + '_ {
        let (cols, rows, d) = self.grid(w);
        (0..self.count()).map(move |j| {
            (
                (j % cols) as f32 * d - (cols - 1) as f32 * d / 2.,
                50. + (j / cols) as f32 * d - (rows - 1) as f32 * d / 2.,
            )
        })
    }
}
impl Game for WineCellar {
    const NAME: &'static str = "Cellar";
    const CAPTION: Caption = Caption::Rack;
    fn count(&self) -> usize {
        self.lots.len()
    }
    fn hit(&self, p: XY, w: f32) -> usize {
        nearest(p, self.rack(w))
    }
    fn read(&self) -> String {
        self.lots[self.value()].0.clone()
    }
    fn note(&self) -> String {
        let (_, year, count) = &self.lots[self.value()];
        format!("{year} · {count} left")
    }
    fn draw(&self, f: &mut Field<'_, '_>, i: Tones<'_>, w: f32, large: bool) {
        let (_, rows, d) = self.grid(w);
        f.rect([-w, 0., 2. * w, 100.], 0., tone(i, 1, 0.27));
        for j in 0..=rows {
            let y = 50. + (j as f32 - rows as f32 / 2.) * d;
            f.line((-w, y), (w, y), d * 0.1, tone(i, 1, 0.55));
            f.line((-w, y), (w, y), d * 0.025, tone(i, 1, 0.75));
        }
        for (j, (x, y)) in self.rack(w).enumerate() {
            let r = d * 0.4;
            f.dot(x, y, r, i.night());
            if self.lots[j].2 > 0 {
                f.dot(x, y, r * 0.9, tone(i, 5, 0.33));
                f.dot(x, y, r * 0.73, i.night());
                f.dot(
                    x - r * 0.5,
                    y - r * 0.46,
                    r * 0.1,
                    i.white().with_alpha(0.65),
                );
                f.dot(x, y, r * 0.47, tone(i, [7, 3, 4, 1][j % 4], 0.56));
                f.dot(x, y, r * 0.32, tone(i, 1, 0.81));
                if large {
                    f.line(
                        (x - r * 0.15, y),
                        (x + r * 0.15, y),
                        r * 0.08,
                        tone(i, 1, 0.41),
                    );
                }
            }
            if j == self.value() {
                ring(f, (x, y), r * 1.05, r * 0.1, i.white());
            }
        }
    }
    fn detail(&self, c: &mut Canvas<'_>, r: Rect, i: Tones<'_>) {
        let total: u64 = self.lots.iter().map(|a| u64::from(a.2)).sum();
        let (_, year, _) = self.lots[self.value()];
        let display = row(r, 0., 0.63);
        let mut f = Field::new(c, display, 100.);
        let foil = tone(i, [7, 3, 4, 1][self.value() % 4], 0.62);
        f.fill("M-5 6 L5 6 L5 30 C5 42 16 39 16 52 L16 92 Q16 97 11 97 L-11 97 Q-16 97 -16 92 L-16 52 C-16 39 -5 42 -5 30 Z",tone(i,5,0.35));
        f.rect([-5., 5., 10., 18.], 0., foil);
        f.rect([-6., 7., 12., 3.], 0., tone(i, 3, 0.87));
        f.rect([-16., 55., 32., 27.], 0., tone(i, 3, 0.94));
        f.dot(0., 66., 6., foil);
        f.line((-9., 76.), (9., 76.), 1., i.night());
        f.line((-12., 49.), (-12., 90.), 2., i.white().with_alpha(0.28));
        fact(c, row(r, 0.64, 0.81), i.t, "Vintage", &year.to_string());
        fact(c, row(r, 0.83, 1.), i.t, "All bottles", &total.to_string());
    }
}
