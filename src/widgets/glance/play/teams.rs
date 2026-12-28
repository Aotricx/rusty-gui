use super::*;

// A timing or position update can arrive between press and release. Keep both
// the preview and the choice Escape should return to attached to the same number.
fn update<T>(b: &mut Play, old: &mut Vec<T>, next: Vec<T>, number: fn(&T) -> u16) {
    let remap = |index| {
        let id = old.get(index).map(number)?;
        next.iter().position(|item| number(item) == id)
    };
    if let Some(index) = remap(b.value) {
        b.value = index;
        b.start = b.start.map(|j| remap(j).unwrap_or_default());
        b.sent = b.sent.and_then(remap);
    } else {
        b.refresh(next.len());
        b.value = 0;
    }
    *old = next;
}

game!(ClimbingWall,"Trace an ordered route from hold to hold. The move identifies the chosen hold.",holds:Vec<XY>);
impl ClimbingWall {
    /// Route in climbing order. Coordinates are fractions from the upper left.
    pub fn new(holds: impl IntoIterator<Item = XY>) -> Self {
        Self {
            b: Play::new(),
            holds: holds.into_iter().collect(),
        }
    }
    /// Change the route and start at its first hold.
    pub fn set_route(&mut self, holds: impl IntoIterator<Item = XY>) {
        self.holds = holds.into_iter().collect();
        self.set_value(0);
    }
    fn route(&self, w: f32) -> impl Iterator<Item = XY> + '_ {
        self.holds
            .iter()
            .map(move |&(x, y)| ((part(x) * 2. - 1.) * (w - 10.), 9. + 82. * part(y)))
    }
}
impl Game for ClimbingWall {
    const NAME: &'static str = "Climbing route";
    const CAPTION: Caption = Caption::Right;
    fn count(&self) -> usize {
        self.holds.len()
    }
    fn hit(&self, p: XY, w: f32) -> usize {
        nearest(p, self.route(w))
    }
    fn read(&self) -> String {
        format!("Hold {}", self.value() + 1)
    }
    fn note(&self) -> String {
        format!("{} to top", self.count() - self.value() - 1)
    }
    fn draw(&self, f: &mut Field<'_, '_>, i: Tones<'_>, w: f32, large: bool) {
        f.rect([-w, 0., w * 2., 100.], 0., i.of(0, [0.39; 2], 0.05));
        for (x, y, u, v) in [
            (-w, 0., 0.2 * w, 26.),
            (w, 0., 0.4 * w, 58.),
            (-w, 100., -0.52 * w, 41.),
            (w, 100., -0.3 * w, 74.),
        ] {
            f.poly(&[(x, y), (u, v), (-x, y)], i.white().with_alpha(0.08));
            f.poly(&[(x, y), (u, v), (x, 100. - y)], i.night().with_alpha(0.14));
        }
        for col in -5..=5 {
            for row in 0..8 {
                f.dot(
                    col as f32 * 12.,
                    6. + 12.5 * row as f32,
                    0.65,
                    i.night().with_alpha(0.65),
                );
            }
        }
        let mut prev = None;
        for (j, p) in self.route(w).enumerate() {
            if let Some(q) = prev {
                f.line(
                    q,
                    p,
                    if j <= self.value() { 1.8 } else { 0.75 },
                    i.white()
                        .with_alpha(if j <= self.value() { 1. } else { 0.55 }),
                );
            }
            prev = Some(p);
        }
        for (j, (x, y)) in self.route(w).enumerate() {
            let a = (j as f32 * 3.8).sin() * 0.7;
            let rock = "M-6 1 Q-5 -4 -1 -4 L5 -3 Q8 0 4 3 L-3 4 Z";
            f.stamp(rock, (x + 0.6, y + 1.6), [a, 1.], i.night().with_alpha(0.7));
            f.stamp(rock, (x, y), [a, 1.], tone(i, 1, 0.72));
            f.stamp(
                "M-5 0 L-2 -3 L5 -3 L2 -1 Z",
                (x, y),
                [a, 1.],
                tone(i, 3, 0.9),
            );
            f.dot(x, y, 0.9, i.night());
            if j == self.value() {
                ring(f, (x, y), 8., 1.4, i.white());
            }
        }
        if large {
            for x in [-w + 5., w - 5.] {
                for j in 0..4 {
                    let y = 13. + 24. * j as f32;
                    ring(f, (x, y), 1.6, 0.7, i.white());
                    f.line((x, y + 1.), (x + 1., y + 5.), 0.9, i.steel(0.7));
                }
            }
        }
    }
    fn detail(&self, c: &mut Canvas<'_>, r: Rect, i: Tones<'_>) {
        let (x, y) = self.holds[self.value()];
        fact(
            c,
            section(r, 0., 0.33),
            i.t,
            "Height",
            &format!("{:.0}%", 100. - 100. * part(y)),
        );
        fact(
            c,
            section(r, 0.33, 0.66),
            i.t,
            "Line",
            if x < 0.4 {
                "Left"
            } else if x > 0.6 {
                "Right"
            } else {
                "Centre"
            },
        );
        let next = self.holds.get(self.value() + 1);
        fact(
            c,
            section(r, 0.66, 1.),
            i.t,
            "Next",
            next.map_or("Top", |&(u, _)| {
                if (x - u).abs() < 0.1 {
                    "Up"
                } else if u > x {
                    "Right"
                } else {
                    "Left"
                }
            }),
        );
    }
}

game!(RaceCircuit,"Follow a car on a closed course. Moves select an entry in the feed.",cars:Vec<(u16,f32)>);
impl RaceCircuit {
    /// Each pair is a racing number and distance in laps including the fraction of this lap.
    pub fn new(cars: impl IntoIterator<Item = (u16, f32)>) -> Self {
        Self {
            b: Play::new(),
            cars: cars.into_iter().collect(),
        }
    }
    /// Accept a timing update, keeping the followed car even if the order changes.
    pub fn set_positions(&mut self, cars: impl IntoIterator<Item = (u16, f32)>) {
        update(
            &mut self.b,
            &mut self.cars,
            cars.into_iter().collect(),
            |entry| entry.0,
        );
    }
    fn at(&self) -> (u16, f32) {
        self.cars[self.value()]
    }
    fn rank(&self) -> usize {
        1 + self.cars.iter().filter(|a| a.1 > self.at().1).count()
    }
}
fn circuit(laps: f32, w: f32) -> XY {
    let a = part(laps.fract()) * TAU;
    (
        (w - 13.) * (a.sin() * 0.88 + (a * 3.).sin() * 0.09),
        50. + 32. * a.cos() + 8. * (a * 2.).sin() + 4. * (a * 3.).cos(),
    )
}
impl Game for RaceCircuit {
    const NAME: &'static str = "Follow car";
    const CAPTION: Caption = Caption::Above;
    fn count(&self) -> usize {
        self.cars.len()
    }
    fn hit(&self, p: XY, w: f32) -> usize {
        nearest(p, self.cars.iter().map(|a| circuit(a.1, w)))
    }
    fn read(&self) -> String {
        format!("Car {} · P{}", self.at().0, self.rank())
    }
    fn note(&self) -> String {
        format!("Lap {}", (self.at().1 as u32).saturating_add(1))
    }
    fn draw(&self, f: &mut Field<'_, '_>, i: Tones<'_>, w: f32, large: bool) {
        f.rect([-w, 0., 2. * w, 100.], 0., i.of(5, [0.46; 2], 0.08));
        for (x, y) in [(-0.9, 0.15), (-0.28, 0.66), (0.85, 0.83), (0.35, 0.34)] {
            for j in 0..7 {
                let (x, y) = polar((w * x, 100. * y), j as f32 * 1.4, j as f32 * 2.4);
                f.dot(x, y, 3., tone(i, 5, 0.35 + 0.03 * (j % 4) as f32));
            }
        }
        let track: Vec<_> = (0..=80).map(|j| circuit(j as f32 / 80., w)).collect();
        f.ribbon(&track, [16.; 2], i.white());
        for j in (0..80).step_by(2) {
            f.line(track[j], track[j + 1], 15.7, tone(i, 7, 0.62));
        }
        f.ribbon(&track, [12.; 2], i.of(0, [0.26; 2], 0.02));
        for j in (0..80).step_by(2) {
            f.line(track[j], track[j + 1], 0.5, i.white().with_alpha(0.6));
        }
        let start = track[0];
        let angle = (track[1].1 - start.1).atan2(track[1].0);
        for n in 0..6 {
            let p = polar(start, n as f32 * 2. - 5., angle + PI / 2.);
            for m in 0..2 {
                f.stamp(
                    "M-1 -1 L1 -1 L1 1 L-1 1 Z",
                    polar(p, m as f32 * 2., angle),
                    [angle, 1.],
                    if (n + m) % 2 == 0 {
                        i.white()
                    } else {
                        i.night()
                    },
                );
            }
        }
        if large {
            // Pit lane and team garages.
            f.ribbon(
                &[
                    (-w * 0.58, 66.),
                    (-w * 0.38, 54.),
                    (w * 0.38, 54.),
                    (w * 0.59, 66.),
                ],
                [4., 4.],
                i.night(),
            );
            for j in 0..9 {
                f.rect([-16. + 4. * j as f32, 48., 3., 5.], 0., tone(i, j, 0.78));
            }
            f.line((-18., 55.), (20., 55.), 1., i.white());
        }
        for (j, &(number, laps)) in self.cars.iter().enumerate() {
            let p = circuit(laps, w);
            let q = circuit(laps.fract() + 0.002, w);
            let a = (q.1 - p.1).atan2(q.0 - p.0);
            let color = tone(i, number as usize, 0.76);
            f.stamp(
                "M-5 -3 L-2 -3 L-2 -2 L2 -2 L2 -3 L4 -3 L4 3 L2 3 L2 2 L-2 2 L-2 3 L-5 3 Z",
                p,
                [a, 1.],
                i.night(),
            );
            f.stamp(
                "M-5 -3 L-4 -3 L-4 -1 L1 -2 L5 0 L1 2 L-4 1 L-4 3 L-5 3 Z",
                p,
                [a, 1.],
                color,
            );
            f.dot(p.0, p.1, 1., i.night());
            if j == self.value() {
                ring(f, p, 8.5, 1.4, i.white());
            }
        }
    }
    fn detail(&self, c: &mut Canvas<'_>, r: Rect, i: Tones<'_>) {
        let mut top = [None; 3];
        for &(n, d) in &self.cars {
            let mut entry = Some((n, d));
            for slot in &mut top {
                if slot.is_none_or(|(_, v)| entry.is_some_and(|(_, x)| x > v)) {
                    std::mem::swap(slot, &mut entry);
                }
            }
        }
        for (j, car) in top.into_iter().enumerate() {
            let r = section(r, j as f32 / 3., (j + 1) as f32 / 3.);
            if let Some((n, _)) = car {
                fact(c, r, i.t, &format!("P{}", j + 1), &format!("No. {n}"));
            }
        }
    }
}

game!(FootballPitch,"Select a shirt in a formation. The move is the player's index.",team:Vec<(u16,f32,f32)>);
impl FootballPitch {
    /// Shirt number and fractional coordinates from top left, attacking right.
    pub fn new(team: impl IntoIterator<Item = (u16, f32, f32)>) -> Self {
        Self {
            b: Play::new(),
            team: team.into_iter().collect(),
        }
    }
    /// Update the formation, tracking the selected shirt.
    pub fn set_team(&mut self, team: impl IntoIterator<Item = (u16, f32, f32)>) {
        update(
            &mut self.b,
            &mut self.team,
            team.into_iter().collect(),
            |entry| entry.0,
        );
    }
    fn shirts(&self, w: f32) -> impl Iterator<Item = XY> + '_ {
        self.team
            .iter()
            .map(move |&(_, x, y)| ((part(x) * 2. - 1.) * (w - 11.), 11. + part(y) * 78.))
    }
}
impl Game for FootballPitch {
    const NAME: &'static str = "Formation";
    const CAPTION: Caption = Caption::Below;
    fn count(&self) -> usize {
        self.team.len()
    }
    fn hit(&self, p: XY, w: f32) -> usize {
        nearest(p, self.shirts(w))
    }
    fn read(&self) -> String {
        format!("Shirt {}", self.team[self.value()].0)
    }
    fn note(&self) -> String {
        let x = self.team[self.value()].1;
        if x < 0.15 {
            "Goal area"
        } else if x < 0.35 {
            "Defence"
        } else if x < 0.67 {
            "Midfield"
        } else {
            "Attack"
        }
        .into()
    }
    fn draw(&self, f: &mut Field<'_, '_>, i: Tones<'_>, w: f32, large: bool) {
        for j in 0..10 {
            f.rect(
                [-w + j as f32 * w / 5., 0., w / 5. + 0.2, 100.],
                0.,
                i.of(5, [0.42 + 0.04 * (j % 2) as f32; 2], 0.11),
            );
        }
        let chalk = i.white().with_alpha(0.86);
        let edge = w - 5.;
        for side in [-1., 1.] {
            let x = edge * side;
            f.line((x, 5.), (x, 95.), 0.8, chalk);
            f.line(
                (-edge, 50. + 45. * side),
                (edge, 50. + 45. * side),
                0.8,
                chalk,
            );
            for (h, k) in [(24., 0.3), (11., 0.11)] {
                let u = x * (1. - k);
                for a in [-h, h] {
                    f.line((x, 50. + a), (u, 50. + a), 0.8, chalk);
                }
                f.line((u, 50. - h), (u, 50. + h), 0.8, chalk);
            }
            f.dot(x * 0.8, 50., 0.9, chalk);
        }
        f.line((0., 5.), (0., 95.), 0.8, chalk);
        ring(f, (0., 50.), 12., 0.8, chalk);
        f.dot(0., 50., 1., chalk);
        for (j, (x, y)) in self.shirts(w).enumerate() {
            let k = if large { 1.15 } else { 0.9 };
            let shirt =
                "M-3 -5 L-1 -5 Q0 -3 1 -5 L3 -5 L7 -2 L5 1 L4 0 L4 6 L-4 6 L-4 0 L-5 1 L-7 -2 Z";
            f.stamp(shirt, (x, y + 0.8), [0., k * 1.12], i.night());
            f.stamp(
                shirt,
                (x, y),
                [0., k],
                if j == self.value() {
                    tone(i, 3, 0.88)
                } else {
                    i.white()
                },
            );
            if j == self.value() {
                ring(f, (x, y), 9.5, 1.1, i.white());
            }
            if large {
                text(
                    f.c,
                    f.area(x - 5., y - 4., 10., 10.),
                    &self.team[j].0.to_string(),
                    (i.t.type_scale.label, FontWeight::SemiBold),
                    i.night(),
                    0.5,
                );
            } else {
                f.line((x, y - 2.), (x, y + 4.), 1.8, tone(i, 0, 0.45));
            }
        }
    }
    fn detail(&self, c: &mut Canvas<'_>, r: Rect, i: Tones<'_>) {
        let (_, x, y) = self.team[self.value()];
        fact(
            c,
            section(r, 0., 0.33),
            i.t,
            "On pitch",
            &self.count().to_string(),
        );
        fact(
            c,
            section(r, 0.33, 0.66),
            i.t,
            "Channel",
            if y < 0.33 {
                "Left"
            } else if y > 0.67 {
                "Right"
            } else {
                "Centre"
            },
        );
        fact(
            c,
            section(r, 0.66, 1.),
            i.t,
            "Upfield",
            &format!("{:.0}%", 100. * part(x)),
        );
    }
}
