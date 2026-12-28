use super::super::daily_parts::label;
use super::super::time_parts::fade;
use super::*;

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
impl LiftCar {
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
        let mut f = field(c, fit(r, 116.));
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

/// One pickup. Entry digits stay separate from the feed.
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
impl LockerPickup {
    fn lines(&self) -> [String; 3] {
        let slot = if self.row < 4 && self.column < 3 {
            format!("{}{}", char::from(b'A' + self.column), self.row + 1)
        } else {
            "—".into()
        };
        [slot, self.bank.clone(), self.until.clone()]
    }
    fn draw(&self, c: &mut Canvas<'_>, r: Rect, t: &Theme, card: &GlanceCard, open: bool) {
        let ink = Tones::new(t, card);
        let (dark, white) = (ink.night(), ink.white());
        let (blue, light, gold) = (tone(ink, 0, 0.5), tone(ink, 0, 0.72), tone(ink, 1, 0.79));
        let mut f = field(c, fit(r, 118.));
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
                if (i, j) == (self.column, self.row) && !open {
                    f.rect([x, y, 28., 19.], 1., gold);
                    f.rect([x + 10., y + 8., 8., 6.], 1., dark);
                    f.dot(x + 14., y + 8., 3., dark);
                    f.dot(x + 14., y + 8., 1.4, gold);
                } else if (i, j) == (self.column, self.row) {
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
impl DiceThrow {
    fn lines(&self) -> [String; 3] {
        let value = if self.dice.iter().all(|d| (1..=6).contains(d)) {
            format!("Total {}", self.dice[0] + self.dice[1])
        } else {
            "—".into()
        };
        [value, self.player.clone(), format!("Round {}", self.round)]
    }
    fn draw(&self, c: &mut Canvas<'_>, r: Rect, t: &Theme, card: &GlanceCard, turn: f32) {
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
        let inlay = r.inset(Insets::all(t.spacing.s2));
        c.stroke_rounded_rect(
            inlay,
            CornerRadii::all(t.radii.xxl).inner(t.spacing.s4),
            t.border_width(),
            white.with_alpha(0.28),
        );
        let mut f = field(c, r);
        for (n, (x, y, face, pip)) in self
            .dice
            .into_iter()
            .zip([(-26., 39., white, dark), (23., 56., red, white)])
        {
            let side = if x < 0. { -1. } else { 1. };
            let lift = (turn * TAU * 0.5).sin();
            let rotate = if x < 0. { -0.24_f32 } else { 0.32 } + turn * TAU * side;
            let n = if turn > 0. {
                1 + (n as u16 + (turn * 12.) as u16) % 6
            } else {
                n as u16
            };
            let (x, y) = (x + side * lift * 9., y - lift * (12. + side * 5.));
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
impl PinballScore {
    fn lines(&self) -> [String; 3] {
        [
            score(self.points),
            self.player.clone(),
            format!(
                "Ball {} · {} bonus",
                self.ball,
                self.lit.iter().filter(|v| **v).count()
            ),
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
        let score = score(self.points);
        let advance = 112.
            / score
                .chars()
                .map(|d| if d.is_ascii_digit() { 1.0 } else { 0.38 })
                .sum::<f32>()
                .max(7.);
        let mut edge = 56.;
        let segments = [
            ((-3., -9.), (3., -9.)),
            ((4., -8.), (4., -1.)),
            ((4., 1.), (4., 8.)),
            ((-3., 9.), (3., 9.)),
            ((-4., 1.), (-4., 8.)),
            ((-4., -8.), (-4., -1.)),
            ((-3., 0.), (3., 0.)),
        ];
        for digit in score.chars().rev() {
            if !digit.is_ascii_digit() {
                edge -= advance * 0.38;
                if !digit.is_whitespace() {
                    let x = edge + advance * 0.19;
                    f.dot(x, 28., 1.1, gold);
                    if digit == ',' {
                        f.line((x, 28.), (x - 0.9, 30.5), 1.3, gold);
                    }
                }
                continue;
            }
            let digit = digit as u8;
            let x = edge - advance * 0.5;
            edge -= advance;
            let mask = [63, 6, 91, 79, 102, 109, 125, 7, 127, 111][(digit - b'0') as usize];
            for (bit, &((a, b), (u, v))) in segments.iter().enumerate() {
                if mask & (1 << bit) != 0 {
                    f.line(
                        (x + a, 20. + b),
                        (x + u, 20. + v),
                        3.3,
                        gold.with_alpha(0.16),
                    );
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
        for i in 0..3 {
            let x = i as f32 * 8. - 8.;
            f.dot(x, 40., 3., dark);
            if self.ball as i32 > i {
                f.dot(x, 40., 4., gold.with_alpha(0.22));
                f.dot(x, 40., 2., gold);
            }
        }
        f.dot(-17., 70., 5., ink.steel(0.5));
        f.dot(-18., 69., 3., white);
    }
}

#[derive(Default)]
struct Throw {
    remaining: f32,
    history: Vec<DiceThrow>,
}
face!(
    DiceTable,
    DiceThrow,
    Throw,
    "Throw the caller's pair of dice by pressing or flicking across the felt."
);
impl DiceTable {
    /// Seed the score slip with the most recent rolls, newest first.
    #[must_use]
    pub fn with_history(mut self, rolls: impl IntoIterator<Item = DiceThrow>) -> Self {
        self.state.history = rolls.into_iter().take(3).collect();
        self
    }
}
impl Face for DiceTable {
    fn summary(&self) -> String {
        let roll = &self.readings[self.index];
        format!(
            "{}, {} and {}",
            roll.lines().join(", "),
            roll.dice[0],
            roll.dice[1]
        )
    }
    fn arrange(&mut self, ctx: &UiContext<'_>) {
        let r = self.area;
        let s = ctx.theme.spacing;
        self.picture = if self.small() {
            top(r, r.height - s.s6)
        } else if self.large() {
            top(r, r.height * 0.55)
        } else {
            left(r, r.width * 0.56)
        };
        self.controls
            .add(0, self.picture, "Throw dice", Deed::Pull, true);
        let grip = self.picture.inset(Insets::all(s.s4));
        self.controls.grip(grip);
    }
    fn act(&mut self, a: Act) {
        if matches!(a, Act::Drop(_) | Act::Press(_)) {
            self.state
                .history
                .insert(0, self.readings[self.index].clone());
            self.state.history.truncate(3);
            self.index = (self.index + 1) % self.readings.len();
            self.change = Some(self.index);
            self.state.remaining = self.duration;
        }
    }
    fn refresh(&mut self) {
        self.state = Throw::default();
    }
    fn moving(&self) -> bool {
        self.state.remaining > 0.
    }
    fn settle(&mut self) {
        self.state.remaining = 0.;
    }
    fn advance(&mut self, dt: f32) -> bool {
        self.state.remaining = (self.state.remaining - dt).max(0.);
        true
    }
    fn paint_face(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        let s = t.spacing;
        let item = &self.readings[self.index];
        let [sum, who, round] = item.lines();
        let turn = self.state.remaining / self.duration.max(1.);
        self.card.paint_picture(c, self.picture, None, t, |c, r| {
            item.draw(c, r, t, &self.card, turn)
        });
        let r = self.area;
        if self.small() {
            value(c, bottom(r, s.s6), &sum, t, 0.5);
            return;
        }
        if self.large() {
            let band = bottom(r, r.height - self.picture.height - s.s2);
            let line = top(band, s.s8);
            title(c, left(line, line.width * 0.42), &sum, t, 0.);
            note(
                c,
                right(line, line.width * 0.55),
                &format!("{who}  ·  {round}"),
                t,
                1.,
            );
            let tray = bottom(band, band.height - s.s8 - s.s2);
            if self.state.history.is_empty() {
                note(c, tray, "Tap or flick to throw", t, 0.5);
            }
            for (i, old) in self.state.history.iter().enumerate() {
                let seat = column(tray, i, self.state.history.len(), s.s2);
                tile(c, seat, false, t);
                note(c, top(seat, s.s6), &old.player, t, 0.5);
                let dice = Rect::new(seat.x, seat.y + s.s6, seat.width, seat.height - 2. * s.s6);
                let ink = Tones::new(t, &self.card);
                for (j, n) in old.dice.into_iter().enumerate() {
                    let d = dice.height.min(s.s6);
                    let mid = dice.center();
                    let x = mid.x + (j as f32 - 0.5) * (d + s.s1);
                    let face = Rect::new(x - d * 0.5, mid.y - d * 0.5, d, d);
                    let bg = if j == 0 {
                        ink.white()
                    } else {
                        tone(ink, 7, 0.52)
                    };
                    let fg = if j == 0 { ink.night() } else { ink.white() };
                    c.fill_rounded_rect(face, CornerRadii::all(t.radii.sm), bg);
                    for (x, y, min) in [
                        (-1., -1., 2),
                        (1., 1., 2),
                        (-1., 1., 4),
                        (1., -1., 4),
                        (-1., 0., 6),
                        (1., 0., 6),
                        (0., 0., 1),
                    ] {
                        if n >= min && (min != 1 || n % 2 == 1) {
                            c.fill_circle(
                                Point::new(face.center().x + d * x * 0.26, mid.y + d * y * 0.26),
                                d * 0.074,
                                fg,
                            );
                        }
                    }
                }
                note(c, bottom(seat, s.s6), &old.lines()[0], t, 0.5);
            }
        } else {
            let panel = right(r, r.width - self.picture.width - s.s2);
            note(c, top(panel, s.s8), &round, t, 0.5);
            title(c, panel, &sum, t, 0.5);
            value(c, bottom(panel, s.s8), &who, t, 0.5);
        }
    }
}

fn score(n: u32) -> String {
    crate::widgets::figures::write_number(n.into(), 0, crate::locale::current().separators)
}
#[derive(Default)]
struct Reels {
    from: u32,
    remaining: f32,
}
face!(
    PinballBoard,
    PinballScore,
    Reels,
    "A backglass with counting reels, ball lamps and a scoreboard for each player."
);
impl PinballBoard {
    fn displayed(&self) -> u32 {
        let n = self.readings[self.index].points;
        let k = (self.state.remaining / self.duration.max(1.)) as f64;
        (n as f64 + (self.state.from as f64 - n as f64) * k * k).round() as u32
    }
    fn players(&self) -> std::ops::Range<usize> {
        let page = if self.large() { 3 } else { 2 };
        let start = self.index / page * page;
        start..(start + page).min(self.readings.len())
    }
    fn scores(&self, t: &Theme) -> Rect {
        let r = self.area;
        if self.large() {
            bottom(r, t.spacing.s8 * 2.)
        } else {
            bottom(
                right(r, r.width - self.picture.width - t.spacing.s2),
                r.height - t.spacing.s8,
            )
        }
    }
}
impl Face for PinballBoard {
    fn summary(&self) -> String {
        self.readings[self.index].lines().join(", ")
    }
    fn refresh(&mut self) {
        if self.selected().is_some() {
            self.state.from = self.displayed();
            self.state.remaining = self.duration;
        }
    }
    fn moving(&self) -> bool {
        self.state.remaining > 0. && self.state.from != self.readings[self.index].points
    }
    fn settle(&mut self) {
        self.state.remaining = 0.;
    }
    fn advance(&mut self, dt: f32) -> bool {
        self.state.remaining = (self.state.remaining - dt).max(0.);
        true
    }
    fn arrange(&mut self, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        let r = self.area;
        self.picture = if self.small() {
            top(r, r.height - t.spacing.s6)
        } else if self.large() {
            top(r, r.height - 3. * t.spacing.s8 - t.spacing.s2)
        } else {
            left(r, r.width * 0.55)
        };
        if self.readings.len() > 1 {
            self.controls
                .add(0, self.picture, "Next player", Deed::Press, true);
        }
        if !self.small() {
            let pane = self.scores(t);
            for (n, i) in self.players().enumerate() {
                let player = &self.readings[i];
                let gap = t.spacing.touch_gap;
                let r = if self.large() {
                    column(pane, n, self.players().len(), gap)
                } else {
                    row(pane, n, self.players().len(), gap)
                };
                self.controls.add(
                    i + 1,
                    r,
                    player.lines().join(", "),
                    Deed::Pick(i == self.index),
                    true,
                );
            }
        }
    }
    fn act(&mut self, a: Act) {
        if let Act::Press(k) = a {
            let to = if k == 0 {
                (self.index + 1) % self.readings.len()
            } else {
                k - 1
            };
            if to != self.index {
                self.state.from = 0;
                self.state.remaining = self.duration;
                self.index = to;
                self.change = Some(to);
            }
        }
    }
    fn paint_face(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        let mut item = self.readings[self.index].clone();
        item.points = self.displayed();
        self.card.paint_picture(c, self.picture, None, t, |c, r| {
            item.draw(c, r, t, &self.card)
        });
        let r = self.area;
        if self.small() {
            value(c, bottom(r, t.spacing.s6), &score(item.points), t, 0.5);
            return;
        }
        let pane = self.scores(t);
        let heading = Rect::new(pane.x, pane.y - t.spacing.s8, pane.width, t.spacing.s8);
        note(c, heading, &item.lines()[2], t, 0.5);
        for (n, i) in self.players().enumerate() {
            let gap = t.spacing.touch_gap;
            let r = if self.large() {
                column(pane, n, self.players().len(), gap)
            } else {
                row(pane, n, self.players().len(), gap)
            };
            let player = &self.readings[i];
            tile(c, r, self.index == i, t);
            note(c, top(r, r.height * 0.45), &player.player, t, 0.5);
            value(
                c,
                bottom(r, r.height * 0.55),
                &score(if i == self.index {
                    item.points
                } else {
                    player.points
                }),
                t,
                0.5,
            );
        }
    }
}

#[derive(Default)]
struct Dispatch {
    floors: Vec<i16>,
    first_floor: usize,
    car_page: usize,
    request: Option<(usize, i16)>,
    lit: Option<(usize, i16)>,
    preview: bool,
    from: u8,
    remaining: f32,
}
face!(
    ElevatorCard,
    LiftCar,
    Dispatch,
    "Car indicators and landing buttons. Send floor requests to the host with take_floor."
);
impl ElevatorCard {
    /// Landings served by this bank, in panel order. Defaults to observed landings.
    #[must_use]
    pub fn with_floors(mut self, floors: impl IntoIterator<Item = i16>) -> Self {
        self.state.floors = floors.into_iter().collect();
        self
    }
    /// Simulate arrival locally for an interactive illustration without a controller.
    #[must_use]
    pub fn with_simulated_arrival(mut self) -> Self {
        self.state.preview = true;
        self
    }
    /// Selected car index and requested landing. Feed actual travel back through set_readings.
    pub fn take_floor(&mut self) -> Option<(usize, i16)> {
        self.state.request.take()
    }
    fn landings(&self) -> Vec<i16> {
        if !self.state.floors.is_empty() {
            return self.state.floors.clone();
        }
        let mut floors: Vec<_> = self
            .readings
            .iter()
            .flat_map(|car| [Some(car.floor), car.next])
            .flatten()
            .collect();
        floors.sort_unstable();
        floors.dedup();
        floors
    }
    fn cars(&self) -> std::ops::Range<usize> {
        let start = self.state.car_page * 3;
        start..(start + 3).min(self.readings.len())
    }
    fn capacity(&self) -> usize {
        if self.large() { 12 } else { 5 }
    }
    fn opening(&self) -> u8 {
        let target = self.readings[self.index].opening.min(100) as f32;
        let k = self.state.remaining / self.duration.max(1.);
        (target + (self.state.from as f32 - target) * k).round() as u8
    }
}
const NEXT_PANEL: usize = usize::MAX;
const NEXT_CAR: usize = usize::MAX - 1;
impl Face for ElevatorCard {
    fn summary(&self) -> String {
        let mut result = self.readings[self.index].lines().join(", ");
        if let Some((i, floor)) = self.state.lit {
            if i == self.index {
                result += &format!(", requested {floor}");
            }
        }
        result
    }
    fn refresh(&mut self) {
        if self.selected().is_some() {
            self.state.from = self.opening();
            self.state.remaining = self.duration;
        }
        self.state.lit = None;
        self.state.first_floor = 0;
    }
    fn moving(&self) -> bool {
        self.state.remaining > 0. && self.readings[self.index].opening.min(100) != self.state.from
    }
    fn settle(&mut self) {
        self.state.remaining = 0.;
    }
    fn advance(&mut self, dt: f32) -> bool {
        self.state.remaining = (self.state.remaining - dt).max(0.);
        true
    }
    fn arrange(&mut self, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        let s = t.spacing;
        let a = self.area;
        let h = t.control_heights.touch;
        if self.small() {
            self.picture = top(a, a.height - s.s6);
            if self.readings.len() > 1 {
                self.controls
                    .add(NEXT_CAR, self.picture, "Next car", Deed::Press, true);
            }
            return;
        }
        let rows = if self.large() { 3 } else { 1 };
        let panel = bottom(a, rows as f32 * (h + s.touch_gap) - s.touch_gap);
        self.picture = top(a, a.height - panel.height - s.touch_gap);
        self.state.car_page = self.index / 3;
        let count = self.cars().len() + usize::from(self.readings.len() > 3);
        for (j, i) in self.cars().enumerate() {
            let rect = column(self.picture, j, count, s.touch_gap);
            self.controls.add(
                i,
                rect,
                self.readings[i].lines().join(", "),
                Deed::Pick(i == self.index),
                true,
            );
        }
        if self.readings.len() > 3 {
            self.controls.add(
                NEXT_CAR,
                column(self.picture, count - 1, count, s.touch_gap),
                "More cars",
                Deed::Press,
                true,
            );
        }
        let floors = self.landings();
        let slots = self.capacity();
        let more = floors.len() > slots;
        let page = slots - usize::from(more);
        // Anchor the page to a landing when the available button count changes.
        let start = self.state.first_floor / page * page;
        let cols = slots.min(floors.len()).div_ceil(rows);
        for j in 0..slots {
            let rect = column(
                row(panel, j / cols, rows, s.touch_gap),
                j % cols,
                cols,
                s.touch_gap,
            );
            if j == page {
                self.controls
                    .add(NEXT_PANEL, rect, "More floors", Deed::Press, true);
            } else if let Some(floor) = floors.get(start + j) {
                self.controls.add(
                    self.readings.len() + start + j,
                    rect,
                    format!("Floor {floor}"),
                    Deed::Toggle(self.state.lit == Some((self.index, *floor))),
                    true,
                );
            }
        }
    }
    fn act(&mut self, a: Act) {
        if let Act::Press(k) = a {
            let floors = self.landings();
            if k == NEXT_PANEL {
                let per_page = self.capacity() - 1;
                self.state.first_floor = (self.state.first_floor / per_page + 1)
                    % floors.len().div_ceil(per_page)
                    * per_page;
            } else if k == NEXT_CAR || k < self.readings.len() {
                self.index = if k != NEXT_CAR {
                    k
                } else if self.small() {
                    (self.index + 1) % self.readings.len()
                } else {
                    ((self.index / 3 + 1) % self.readings.len().div_ceil(3)) * 3
                };
                self.change = Some(self.index);
                self.settle();
            } else if let Some(&floor) = floors.get(k - self.readings.len()) {
                self.state.request = Some((self.index, floor));
                self.state.lit = self.state.request;
                if self.state.preview {
                    let car = &mut self.readings[self.index];
                    car.floor = floor;
                    car.next = None;
                    car.opening = 100;
                    self.state.from = 0;
                    self.state.remaining = self.duration;
                }
            }
        }
    }
    fn paint_face(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        let s = t.spacing;
        let r = self.area;
        let floors = self.landings();
        if self.small() {
            let mut car = self.readings[self.index].clone();
            car.opening = self.opening();
            self.card.paint_picture(c, self.picture, None, t, |c, r| {
                car.draw(c, r, t, &self.card)
            });
            value(c, bottom(r, s.s6), &car.lines()[0], t, 0.5);
            return;
        }
        for k in self.controls.keys_for_paint() {
            let key = self.controls.rect(k);
            if k == NEXT_PANEL || k == NEXT_CAR {
                tile(c, key, false, t);
                value(c, key, "•••", t, 0.5);
            } else if k < self.readings.len() {
                let mut car = self.readings[k].clone();
                if k == self.index {
                    car.opening = self.opening();
                }
                tile(c, key, k == self.index, t);
                let mut scene = top(key, key.height - s.s6);
                if self.large() {
                    scene = bottom(scene, scene.height - s.s6);
                    let route = bottom(scene, s.s3);
                    scene = top(scene, scene.height - s.s4);
                    let rail = route.inset(Insets::all(s.s1));
                    let (lo, hi) = (
                        floors.iter().min().copied().unwrap_or_default(),
                        floors.iter().max().copied().unwrap_or_default(),
                    );
                    let progress = (car.floor as f32 - lo as f32) / (hi as f32 - lo as f32).max(1.);
                    let lamps = floors.len().min((rail.width / s.s1_5) as usize).max(1);
                    let lit = (progress.clamp(0., 1.) * (lamps - 1) as f32).round() as usize;
                    for j in 0..lamps {
                        let center = column(rail, j, lamps, 0.).center();
                        if j == lit {
                            c.fill_circle(center, s.s1, t.palette.text);
                        } else {
                            c.fill_circle(center, s.s0_5, t.palette.field_edge);
                        }
                    }
                }
                car.draw(c, scene.inset(Insets::all(s.s0_5)), t, &self.card);
                let text = if self.large() {
                    car.next.map_or_else(
                        || {
                            format!(
                                "{} · {}",
                                car.name,
                                if car.opening > 0 { "Open" } else { "Idle" }
                            )
                        },
                        |f| format!("{} → {f}", car.name),
                    )
                } else {
                    format!("{}  {}", car.name, car.floor)
                };
                note(c, bottom(key, s.s6), &text, t, 0.5);
                if self.large() {
                    value(c, top(key, s.s6), &car.lines()[0], t, 0.5);
                }
            } else {
                let floor = floors[k - self.readings.len()];
                let on = self.state.lit == Some((self.index, floor));
                let center = key.center();
                let radius = key.height * 0.5;
                c.fill_circle(center, radius, t.palette.field_edge);
                c.fill_circle(
                    center,
                    radius - t.input_border_width(),
                    if on {
                        t.palette.accent
                    } else {
                        t.palette.surface_sunken
                    },
                );
                text(
                    c,
                    t,
                    key,
                    &floor.to_string(),
                    (t.type_scale.copy_lg, FontWeight::SemiBold),
                    if on {
                        t.palette.accent_text
                    } else {
                        t.palette.text
                    },
                    0.5,
                );
            }
        }
    }
}

#[derive(Default)]
struct Pickup {
    entering: bool,
    digits: String,
    pending: Option<(usize, String)>,
    open: bool,
    sent: bool,
    demo: bool,
}
face!(
    ParcelLocker,
    LockerPickup,
    Pickup,
    "Select the highlighted door and enter a masked numeric pickup code."
);
const DOOR: usize = 10;
const ERASE: usize = 11;
const SEND: usize = 12;
const OTHER: usize = 13;
const CANCEL: usize = 14;
impl ParcelLocker {
    /// Let the host check the digits. A submission never opens a real door.
    pub fn take_code(&mut self) -> Option<(usize, String)> {
        self.state.pending.take()
    }
    /// Show the controller's answer. False allows another attempt.
    pub fn set_open(&mut self, open: bool) {
        self.refresh();
        self.state.open = open;
    }
    /// Whether the selected pickup is displayed as open.
    pub fn is_open(&self) -> bool {
        self.state.open
    }
    /// In an offline illustration only, show the parcel after any nonempty submission.
    /// This mode discards the digits instead of passing them to the host.
    #[must_use]
    pub fn with_simulated_pickup(mut self) -> Self {
        self.state.demo = true;
        self
    }
    fn door(&self, t: &Theme) -> Rect {
        let item = &self.readings[self.index];
        let grid = fit(self.picture, 118.);
        let center = point(
            grid,
            -39. + 29. * item.column as f32,
            21.5 + 20. * item.row as f32,
        );
        target(
            self.picture,
            center,
            t.control_heights.touch.max(scale(grid) * 24.),
        )
    }
    fn status(&self) -> &str {
        if self.state.open {
            "Open"
        } else if self.state.sent {
            "Sent"
        } else if self.state.entering {
            "Enter code"
        } else {
            "Tap door"
        }
    }
}
impl Face for ParcelLocker {
    fn summary(&self) -> String {
        let slot = self.readings[self.index].lines().join(", ");
        if self.state.entering {
            format!("{slot}, Enter code, {} digits", self.state.digits.len())
        } else {
            format!("{slot}, {}", self.status())
        }
    }
    fn refresh(&mut self) {
        self.state = Pickup {
            demo: self.state.demo,
            ..Default::default()
        };
    }
    fn settle(&mut self) {
        if !self.live() {
            self.refresh();
        }
    }
    fn arrange(&mut self, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        let s = t.spacing;
        let a = self.area;
        let h = t.control_heights.touch;
        let slot = &self.readings[self.index];
        self.picture = if self.small() {
            top(a, a.height - s.s6)
        } else if self.large() {
            top(a, a.height - s.s8 * 3.)
        } else {
            left(a, a.width * 0.6)
        };
        if !self.state.entering || self.small() {
            if slot.column < 3 && slot.row < 4 {
                self.controls.add(
                    DOOR,
                    self.door(t),
                    format!("Door {}", slot.lines()[0]),
                    Deed::Press,
                    true,
                );
            }
            if !self.small() && self.readings.len() > 1 {
                let line = if self.large() {
                    bottom(a, h)
                } else {
                    bottom(right(a, a.width - self.picture.width), h)
                };
                self.controls
                    .add(OTHER, line, "Next parcel", Deed::Press, true);
            }
            return;
        }
        let gap = s.touch_gap;
        if self.large() {
            let pane = bottom(a, h * 4. + gap * 3.);
            self.picture = left(top(a, a.height - pane.height - gap), a.width * 0.54);
            let meta = right(
                top(a, self.picture.height),
                a.width - self.picture.width - gap,
            );
            self.controls
                .add(CANCEL, bottom(meta, h), "Cancel", Deed::Press, true);
            for (j, k) in [1, 2, 3, 4, 5, 6, 7, 8, 9, ERASE, 0, SEND]
                .into_iter()
                .enumerate()
            {
                let key = column(row(pane, j / 3, 4, gap), j % 3, 3, gap);
                self.controls.add(k, key, key_name(k), Deed::Press, true);
            }
        } else {
            let h = h * 3. + gap * 2.;
            let pane = Rect::new(a.x, a.center().y - h / 2., a.width, h);
            self.controls.add(
                CANCEL,
                left(top(pane, t.control_heights.touch), a.width * 0.24),
                "Cancel",
                Deed::Press,
                true,
            );
            for j in 0..10 {
                let key = column(row(pane, 1 + j / 5, 3, gap), j % 5, 5, gap);
                self.controls
                    .add((j + 1) % 10, key, key_name((j + 1) % 10), Deed::Press, true);
            }
            for (i, k) in [ERASE, SEND].into_iter().enumerate() {
                self.controls.add(
                    k,
                    column(top(pane, t.control_heights.touch), i + 3, 5, gap),
                    key_name(k),
                    Deed::Press,
                    true,
                );
            }
        }
    }
    fn input(&mut self, e: &Event, ctx: &UiContext<'_>) -> bool {
        if !self.state.entering {
            return false;
        }
        match e {
            Event::FocusLost => {
                self.refresh();
                false
            }
            Event::KeyDown {
                key: Key::Escape, ..
            } => {
                self.act(Act::Press(CANCEL));
                true
            }
            Event::KeyDown {
                key: Key::Backspace,
                ..
            } if ctx.is_focused(self.id) => {
                self.act(Act::Press(ERASE));
                true
            }
            Event::KeyDown {
                key: Key::Enter, ..
            } if ctx.is_focused(self.id) && !ctx.focus_visible => {
                self.act(Act::Press(SEND));
                true
            }
            Event::TextInput(s) if ctx.is_focused(self.id) => {
                self.state
                    .digits
                    .extend(s.chars().filter(char::is_ascii_digit));
                true
            }
            _ => false,
        }
    }
    fn act(&mut self, a: Act) {
        if let Act::Press(k) = a {
            match k {
                DOOR => {
                    self.change = Some(self.index);
                    if self.state.open {
                        self.refresh();
                    } else if !self.small() && !self.state.sent {
                        self.state.entering = true;
                        self.controls.set_focus(Some(1));
                    }
                }
                CANCEL => {
                    self.refresh();
                    self.controls.set_focus(Some(DOOR));
                }
                OTHER => {
                    self.refresh();
                    self.index = (self.index + 1) % self.readings.len();
                    self.change = Some(self.index);
                }
                SEND if !self.state.digits.is_empty() => {
                    if self.state.demo {
                        self.set_open(true);
                    } else {
                        self.state.pending =
                            Some((self.index, std::mem::take(&mut self.state.digits)));
                        self.state.sent = true;
                        self.state.entering = false;
                    }
                    self.controls.set_focus(Some(DOOR));
                }
                ERASE => {
                    self.state.digits.pop();
                }
                0..=9 => self.state.digits.push(char::from(b'0' + k as u8)),
                _ => {}
            }
        }
    }
    fn paint_face(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        let s = t.spacing;
        let a = self.area;
        let h = t.control_heights.touch;
        let item = &self.readings[self.index];
        let [slot, bank, until] = item.lines();
        let entry = self.state.entering && !self.small();
        if !entry || self.large() {
            self.card.paint_picture(c, self.picture, None, t, |c, r| {
                item.draw(c, r, t, &self.card, self.state.open)
            });
        }
        if self.small() {
            value(c, bottom(a, s.s6), &format!("Door {slot}"), t, 0.5);
            return;
        }
        if entry {
            let digits = if self.state.digits.is_empty() {
                "Code".to_owned()
            } else {
                "•".repeat(self.state.digits.len().min(8))
            };
            let meta = if self.large() {
                let panel = right(
                    top(a, self.picture.height),
                    a.width - self.picture.width - s.touch_gap,
                );
                note(c, top(panel, s.s8), &format!("Door {slot}"), t, 0.5);
                top(panel, panel.height - s.s6)
            } else {
                Rect::new(
                    a.x + 0.24 * a.width,
                    self.controls.rect(CANCEL).y,
                    self.controls.rect(ERASE).x - a.x - 0.24 * a.width,
                    h,
                )
            };
            value(c, meta, &digits, t, 0.5);
            for k in self.controls.keys_for_paint() {
                let r = self.controls.rect(k);
                tile(c, r, false, t);
                if k <= 9 {
                    value(c, r, &key_name(k), t, 0.5);
                } else {
                    note(c, r, &key_name(k), t, 0.5);
                }
            }
            return;
        }
        let panel = if self.large() {
            bottom(a, a.height - self.picture.height)
        } else {
            right(a, a.width - self.picture.width)
        };
        let info = top(panel, panel.height - h);
        if self.large() {
            title(
                c,
                left(info, info.width * 0.45),
                &format!("Door {slot}"),
                t,
                0.,
            );
            value(c, right(info, info.width * 0.5), self.status(), t, 1.);
        } else {
            title(c, top(info, info.height * 0.5), &slot, t, 0.5);
            note(c, bottom(info, info.height * 0.5), self.status(), t, 0.5);
        }
        let line = bottom(panel, h);
        if self.controls.has(OTHER) {
            tile(c, line, false, t);
        }
        if self.large() {
            let pad = line.inset(Insets::all(s.s2));
            value(c, left(pad, pad.width * 0.55), &bank, t, 0.);
            note(c, right(pad, pad.width * 0.45), &until, t, 1.);
        } else {
            note(c, top(line, h * 0.5), &bank, t, 0.5);
            note(c, bottom(line, h * 0.5), &until, t, 0.5);
        }
    }
}
fn key_name(k: usize) -> String {
    match k {
        ERASE => "Erase".into(),
        SEND => "Send".into(),
        CANCEL => "Cancel".into(),
        _ => k.to_string(),
    }
}
