use super::*;

instrument!(
    Microscope,
    "A microscope fine-focus exercise with three focal planes. Turn the graduated rim to focus the slide."
);
impl Microscope {
    /// Stage position from 0 to 100 micrometres.
    pub fn new(position: usize) -> Self {
        Self {
            bench: Bench::new(position, 0, 100),
        }
    }
    fn plane(&self) -> usize {
        ((self.value() + 12) / 25).clamp(1, 3) - 1
    }
}
// Approximate a defocused disc with concentric samples of its soft edge.
// Compositing outside in gives the centre its intended coverage even when
// the layers overlap. No offscreen image or per-pixel filter is needed.
fn specimen(f: &mut Field<'_, '_>, (x, y): (f32, f32), radius: f32, ink: Color, blur: f32) {
    if blur == 0. {
        f.dot(x, y, radius, ink);
        return;
    }
    let spread = blur * 3.;
    let opacity = 1. - 0.92 * blur;
    let mut previous = 0.;
    for (offset, weight) in [(1., 0.08), (0.55, 0.28), (0., 0.62), (-0.5, 0.9), (-1., 1.)] {
        let r = radius + offset * spread;
        if r <= 0. {
            break;
        }
        let cover = opacity * weight;
        f.dot(
            x,
            y,
            r,
            ink.with_alpha((cover - previous) / (1. - previous)),
        );
        previous = cover;
    }
}
impl Model for Microscope {
    const NAME: &'static str = "Fine focus";
    const PANEL: Panel = Panel::Right;
    fn gesture(&self) -> Gesture {
        Gesture::Wind(0., 50., 100.)
    }
    fn reading(&self) -> String {
        format!("{} µm", self.value())
    }
    fn caption(&self) -> String {
        let k = self.plane();
        if self.value().abs_diff((k + 1) * 25) > 4 {
            "Out of focus".into()
        } else {
            ["Spores", "Cells", "Fibres"][k].into()
        }
    }
    fn draw(&self, f: &mut Field<'_, '_>, i: Tones<'_>, large: bool) {
        let o = (0., 50.);
        let phase = self.value() as f32 * TAU / 100.;
        let metal = i.steel(0.55);
        f.dot(0., 50., 49., metal);
        f.dot(0., 50., 47., i.night());
        for k in 0..40 {
            let a = k as f32 * TAU / 40. + phase;
            f.line(
                point(o, if k % 5 == 0 { 41. } else { 44. }, a),
                point(o, 46., a),
                if k == 0 { 2. } else { 0.8 },
                if k == 0 { tone(i, 3, 0.9) } else { i.white() },
            );
        }
        let glass = i.of(2, [0.9, 0.36], 0.055);
        let cytoplasm = i.of(2, [0.79, 0.54], 0.09);
        let nucleus = i.of(6, [0.46, 0.78], 0.13);
        f.dot(0., 50., 39., glass);
        for k in [2, 1, 0] {
            let blur = (self.value().abs_diff((k + 1) * 25) as f32 / 15.).min(1.);
            let dye = i.of([6, 2, 0][k], [0.39, 0.82], 0.105);
            for j in 0..if k == 0 { 13 } else { 6 } {
                let a = 2.4 * j as f32 + k as f32;
                let (x, y) = point(
                    o,
                    if j == 0 {
                        2.
                    } else {
                        14. + (j * 7 % 15) as f32
                    },
                    a,
                );
                match k {
                    0 => {
                        specimen(f, (x, y), 2., dye, blur);
                        f.dot(
                            x - 0.4,
                            y - 0.5,
                            0.75,
                            i.white().with_alpha((1. - blur).powi(3)),
                        );
                    }
                    1 => {
                        specimen(f, (x, y), 8., dye, blur);
                        specimen(f, (x, y), 7., cytoplasm, blur);
                        specimen(f, (x + 1., y + 1.), 3., nucleus, blur);
                        let detail = (1. - blur).powi(3);
                        f.dot(x, y, 1., i.white().with_alpha(detail));
                        ring(f, (x - 3., y - 3.), 1.3, 0.6, dye.with_alpha(detail));
                    }
                    _ => {
                        f.line(
                            point((x, y), 9., a + PI / 2.),
                            point((x, y), 9., a - PI / 2.),
                            1.4 + 3. * blur,
                            dye.with_alpha(1. - 0.94 * blur),
                        );
                    }
                }
            }
        }
        if large {
            f.line((-12., 80.), (12., 80.), 1.4, i.t.palette.text);
            for x in [-12., 12.] {
                f.line((x, 78.), (x, 82.), 1.4, i.t.palette.text);
            }
        }
        f.poly(&[(50., 50.), (58., 46.), (58., 54.)], i.t.palette.text);
    }
    fn detail(&self, c: &mut Canvas<'_>, r: Rect, t: &Theme) {
        for j in 0..3 {
            let z = slice(r, j as f32 / 3., (j + 1) as f32 / 3.);
            let key = 25 * (j + 1);
            if self.value().abs_diff(key) <= 4 {
                c.fill_rounded_rect(z, CornerRadii::all(t.radii.md), t.palette.selected);
            }
            pair(
                c,
                z,
                ["Spores", "Cells", "Fibres"][j],
                &format!("{key} µm"),
                t,
            );
        }
    }
}

instrument!(
    ElectronShells,
    "Neutral atoms of the first three periods. Sweep the nucleus sideways to add or remove a proton and an electron together."
);
const ELEMENTS: [(&str, &str); 18] = [
    ("H", "Hydrogen"),
    ("He", "Helium"),
    ("Li", "Lithium"),
    ("Be", "Beryllium"),
    ("B", "Boron"),
    ("C", "Carbon"),
    ("N", "Nitrogen"),
    ("O", "Oxygen"),
    ("F", "Fluorine"),
    ("Ne", "Neon"),
    ("Na", "Sodium"),
    ("Mg", "Magnesium"),
    ("Al", "Aluminium"),
    ("Si", "Silicon"),
    ("P", "Phosphorus"),
    ("S", "Sulfur"),
    ("Cl", "Chlorine"),
    ("Ar", "Argon"),
];
impl ElectronShells {
    /// Atomic number from hydrogen (1) through argon (18).
    pub fn new(z: usize) -> Self {
        Self {
            bench: Bench::new(z, 1, 18),
        }
    }
    /// Occupancy of K, L and M shells for the neutral atom.
    pub fn shells(&self) -> [usize; 3] {
        let n = self.value();
        [n.min(2), n.saturating_sub(2).min(8), n.saturating_sub(10)]
    }
}
impl Model for ElectronShells {
    const NAME: &'static str = "Atomic number";
    const PANEL: Panel = Panel::Atom;
    fn gesture(&self) -> Gesture {
        Gesture::Scrub(6.)
    }
    fn reading(&self) -> String {
        format!("{}  ·  {}", ELEMENTS[self.value() - 1].0, self.value())
    }
    fn caption(&self) -> String {
        let [a, b, c] = self.shells();
        format!("{}  {a}·{b}·{c}", ELEMENTS[self.value() - 1].1)
    }
    fn spoken_detail(&self) -> String {
        let [k, l, m] = self.shells();
        format!(
            "{}, K shell {k}, L shell {l}, M shell {m}",
            ELEMENTS[self.value() - 1].1
        )
    }
    fn draw(&self, f: &mut Field<'_, '_>, i: Tones<'_>, _large: bool) {
        let o = (0., 50.);
        let n = self.value();
        let radius = if n <= 2 {
            34.
        } else if n <= 10 {
            24.
        } else {
            19.
        };
        for (j, count) in self.shells().into_iter().enumerate() {
            if count == 0 {
                continue;
            }
            let r = radius + j as f32 * (radius - 6.);
            ring(f, o, r, 0.85, i.t.palette.muted);
            for k in 0..count {
                let (x, y) = point(o, r, TAU * k as f32 / count as f32 + j as f32 * 0.48);
                f.dot(x, y, 4.3, i.t.palette.surface);
                f.dot(x, y, 3.6, super::super::glance_color(i.t, [0, 2, 6][j]));
                f.dot(x - 0.7, y - 0.7, 1.25, i.white());
            }
        }
        for k in 0..n {
            let (x, y) = point(o, 2.52 * (k as f32).sqrt(), k as f32 * 2.4);
            f.dot(x, y, 3.5, tone(i, 7, 0.53));
            f.dot(x - 0.4, y - 0.6, 2.7, tone(i, 1, 0.77));
        }
        for sign in [-1., 1.] {
            let x = sign * 60.;
            for dy in [-4., 4.] {
                f.line((x, 50.), (x - sign * 4., 50. + dy), 1.5, i.t.palette.muted);
            }
        }
    }
    fn detail(&self, c: &mut Canvas<'_>, r: Rect, t: &Theme) {
        for (k, n) in self.shells().into_iter().enumerate() {
            let col = slice(r, k as f32 / 3., (k + 1) as f32 / 3.);
            note(
                c,
                band(col, 0., 0.5),
                &format!("{} shell · {n}", ["K", "L", "M"][k]),
                t,
                0.5,
            );
            let max = if k == 0 { 2 } else { 8 };
            let step = t.spacing.s2.min(col.width / 9.);
            for j in 0..max {
                let x = col.center().x + (j as f32 - (max - 1) as f32 * 0.5) * step;
                c.fill_circle(
                    Point::new(x, col.y + col.height * 0.72),
                    step * 0.36,
                    if j < n {
                        super::super::glance_color(t, [0, 2, 6][k])
                    } else {
                        t.palette.border
                    },
                );
            }
        }
    }
}

instrument!(
    GlassPrism,
    "A glass prism in air. Aim the incident beam between 35 and 75 degrees from the face normal."
);
impl GlassPrism {
    /// Angle of incidence in degrees.
    pub fn new(degrees: usize) -> Self {
        Self {
            bench: Bench::new(degrees, 35, 75),
        }
    }
    // Snell's law at each face of an equilateral prism.
    fn ray(&self, index: f32) -> (f32, f32) {
        let inside = ((self.value() as f32).to_radians().sin() / index).asin();
        (inside, (index * (PI / 3. - inside).sin()).asin())
    }
    /// Red and violet deviations, in degrees, for the model glass.
    pub fn deviation(&self) -> [f32; 2] {
        [1.51, 1.53].map(|index| self.value() as f32 + self.ray(index).1.to_degrees() - 60.)
    }
}
impl Model for GlassPrism {
    const NAME: &'static str = "Incidence";
    const PANEL: Panel = Panel::Spectrum;
    fn gesture(&self) -> Gesture {
        Gesture::Incidence
    }
    fn grip(&self, p: &Plan, t: &Theme) -> Option<Rect> {
        Some(p.grip(t, -58., 68., 32., 46.))
    }
    fn reading(&self) -> String {
        format!("{}°", self.value())
    }
    fn caption(&self) -> String {
        "Aim the beam".into()
    }
    fn spoken_detail(&self) -> String {
        let [red, violet] = self.deviation();
        format!("Red bend {red:.1}°, violet bend {violet:.1}°")
    }
    fn draw(&self, f: &mut Field<'_, '_>, i: Tones<'_>, large: bool) {
        let edge = i.white();
        let sky = tone(i, 0, 0.74);
        f.rect([-72., 0., 144., 100.], 0., i.night());
        let a = (-43., 87.);
        let b = (0., 12.52);
        let c = (43., 87.);
        f.poly(&[a, b, c], sky.with_alpha(0.32));
        f.poly(&[(-40., 85.), (-5., 34.), (14., 85.)], sky.with_alpha(0.19));
        for (p, q) in [(a, b), (b, c), (c, a)] {
            f.line(p, q, 1.4, sky);
        }
        let entry = (-21.5, 49.76);
        let aim = (self.value() as f32 - 30.).to_radians();
        for k in 0..=8 {
            let angle = PI - (5. + k as f32 * 5.).to_radians();
            f.line(
                point(entry, 42., angle),
                point(entry, if k % 2 == 0 { 39. } else { 40.5 }, angle),
                0.8,
                edge.with_alpha(0.6),
            );
        }
        let start = point(entry, 47., PI - aim);
        f.line(start, entry, 5., edge.with_alpha(0.16));
        f.line(start, entry, 1.7, edge);
        f.dot(start.0, start.1, 4., edge);
        f.dot(start.0, start.1, 2., sky);
        if large {
            for j in -6..=4 {
                let x = j as f32 * 4.;
                f.line(
                    point(entry, x, PI / 6.),
                    point(entry, x + 2., PI / 6.),
                    0.6,
                    edge,
                );
            }
        }
        for (j, hue) in [7, 1, 3, 5, 2, 0, 6].into_iter().enumerate() {
            let (inside, out) = self.ray(1.51 + j as f32 / 300.);
            let slope = PI / 6. - inside;
            let len = 43. / (slope.cos() - slope.sin() / 3f32.sqrt());
            let exit = point(entry, len, slope);
            f.line(entry, exit, 0.9, edge.with_alpha(0.5));
            // Fan out the seven rays for visibility while keeping the numerical readout physical.
            let tilt = out - PI / 6. + (j as f32 - 3.) * 0.065;
            let ink = tone(i, hue, 0.76);
            let length = ((69. - exit.0) / tilt.cos()).min((96. - exit.1) / tilt.sin().max(0.001));
            f.line(exit, point(exit, length, tilt), 2.1, ink);
        }
    }
    fn detail(&self, c: &mut Canvas<'_>, r: Rect, t: &Theme) {
        let [red, violet] = self.deviation();
        pair(c, slice(r, 0., 0.5), "Red bend", &format!("{red:.1}°"), t);
        pair(
            c,
            slice(r, 0.5, 1.),
            "Violet bend",
            &format!("{violet:.1}°"),
            t,
        );
    }
}
