//! A game of chess on the table: the board as it stands, and the clocks of both players.
use super::home_parts::{
    BUTTON, Controls, Deed, PICTURE, Story, Told, Wants, card_access, card_methods, smooth, text,
    tick, well,
};
use super::live_parts::{
    Beat, Field, Tones, button_room, choice_place, eases, live_card, pressed, story_button,
};
use super::time_parts::fade;
use super::{GlanceCard, GlanceSize, GlanceState};
use crate::{AccessAction, font, prelude::*};
use std::time::Duration;

const CLOCKS: usize = 10;
/// From here on a clock shows tenths and says so.
const LOW: Duration = Duration::from_secs(20);

/// One of the two players.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ChessSide {
    /// Who begins.
    #[default]
    White,
    /// Who answers.
    Black,
}
impl ChessSide {
    /// The other one.
    #[must_use]
    pub fn other(self) -> Self {
        match self {
            Self::White => Self::Black,
            Self::Black => Self::White,
        }
    }
}

/// What happened to a [`ChessClock`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChessEvent {
    /// This side has moved and pressed its clock. The other one runs.
    Pressed(ChessSide),
    /// Both clocks stand.
    Paused,
    /// The clock of the side that has to move goes on.
    Resumed,
    /// This side has no time left.
    TimeUp(ChessSide),
}

/// The words of a [`ChessClock`].
#[derive(Clone, Debug)]
pub struct ChessWords {
    /// Below the name of a player: they have to move, their clock stands, their time is up.
    pub stages: [String; 3],
    /// What pressing the clock of a player does, after their name.
    pub press: String,
    /// The names of the round button: to pause and to go on.
    pub pause: [String; 2],
    /// Said once when a player has less than twenty seconds.
    pub low: String,
}
impl Default for ChessWords {
    fn default() -> Self {
        Self {
            stages: ["to move", "Paused", "Time is up"].map(Into::into),
            press: "ends the move".into(),
            pause: ["Pause", "Go on"].map(Into::into),
            low: "less than 20 seconds".into(),
        }
    }
}

/// The board of a game and its clock, which counts by itself.
///
/// Give it every position as FEN, the short text all chess programs write. The last move glides
/// over the board. In the large layout each player has a clock to press, and
/// [`take_event`](Self::take_event) says what happened.
///
/// ```
/// use rusty_gui::{ChessClock, ChessEvent, ChessSide};
/// use std::time::Duration;
/// let mut clock = ChessClock::new(["Ada", "Lin"], Duration::from_secs(300))
///     .with_increment(Duration::from_secs(3));
/// clock.set_running(true);
/// // Ada moves her pawn and presses her clock.
/// clock.set_position("rnbqkbnr/pppppppp/8/8/4P3/8/PPPP1PPP/RNBQKBNR b", Some("e2e4"));
/// clock.press();
/// assert_eq!(clock.turn(), ChessSide::Black);
/// assert_eq!(clock.left(ChessSide::White), Duration::from_secs(303));
/// ```
#[derive(Debug)]
pub struct ChessClock {
    id: WidgetId,
    card: GlanceCard,
    controls: Controls,
    beat: Beat,
    /// How many moves have arrived on their field, and whose turn it is.
    ease: [Animated<f32>; Self::EASES],
    names: [String; 2],
    whole: Duration,
    left: [Duration; 2],
    more: Duration,
    turn: ChessSide,
    running: bool,
    fields: [Option<Piece>; 64],
    /// The last move, from one field to another.
    last: Option<[usize; 2]>,
    moves: u16,
    turned: bool,
    events: std::collections::VecDeque<ChessEvent>,
    words: ChessWords,
    places: Story,
}
const START: &str = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR";

impl ChessClock {
    const EASES: usize = 2;
    /// The names of who plays white and who plays black, and the time that each of them has.
    pub fn new(names: [&str; 2], time: Duration) -> Self {
        Self {
            id: WidgetId::next(),
            card: GlanceCard::new(),
            controls: Controls::default(),
            beat: Beat::default(),
            ease: eases(),
            names: names.map(Into::into),
            whole: time,
            left: [time; 2],
            more: Duration::ZERO,
            turn: ChessSide::White,
            running: false,
            fields: read(START).unwrap_or([None; 64]),
            last: None,
            moves: 0,
            turned: false,
            events: Default::default(),
            words: ChessWords::default(),
            places: Story::default(),
        }
    }
    /// The time that a player gets for each move.
    #[must_use]
    pub fn with_increment(mut self, time: Duration) -> Self {
        self.more = time;
        self
    }
    /// The position as FEN, and the last move as the two fields it went between: "e2e4".
    #[must_use]
    pub fn with_position(mut self, fen: &str, last: Option<&str>) -> Self {
        self.set_position(fen, last);
        self
    }
    /// The time that white and black have left.
    #[must_use]
    pub fn with_left(mut self, white: Duration, black: Duration) -> Self {
        self.left = [white, black];
        self
    }
    /// Lets the clock run.
    #[must_use]
    pub fn with_running(mut self, on: bool) -> Self {
        self.running = on;
        self
    }
    /// Black sits at the front.
    #[must_use]
    pub fn with_black_in_front(mut self, on: bool) -> Self {
        self.turned = on;
        self
    }
    /// Your own words.
    #[must_use]
    pub fn with_words(mut self, words: ChessWords) -> Self {
        self.words = words;
        self
    }
    /// The position as FEN with the last move. A text that is no position changes nothing.
    ///
    /// When the text says whose turn it is, a clock that stands takes it over. One that runs
    /// waits until the player presses it.
    pub fn set_position(&mut self, fen: &str, last: Option<&str>) {
        let Some(fields) = read(fen) else {
            return;
        };
        self.fields = fields;
        self.last = last.and_then(two_fields);
        self.moves = self.moves.wrapping_add(1) % 1024;
        if !self.running {
            match fen.split_whitespace().nth(1) {
                Some("w") => self.turn = ChessSide::White,
                Some("b") => self.turn = ChessSide::Black,
                _ => {}
            }
        }
    }
    /// The time a side has left, for example from the server of the game.
    pub fn set_left(&mut self, side: ChessSide, time: Duration) {
        self.left[side as usize] = time;
    }
    /// Lets the clock run or stand.
    pub fn set_running(&mut self, on: bool) {
        self.running = on;
    }
    /// The side that has to move presses its clock, and the other one's runs.
    pub fn press(&mut self) {
        if self.is_over() {
            return;
        }
        let side = self.turn;
        self.left[side as usize] += self.more;
        self.turn = side.other();
        self.running = true;
        self.events.push_back(ChessEvent::Pressed(side));
    }
    /// The side that has to move.
    #[must_use]
    pub fn turn(&self) -> ChessSide {
        self.turn
    }
    /// The time a side has left.
    #[must_use]
    pub fn left(&self, side: ChessSide) -> Duration {
        self.left[side as usize]
    }
    /// Whether a clock runs.
    #[must_use]
    pub fn is_running(&self) -> bool {
        self.running && !self.is_over()
    }
    /// What happened since the last call, one after the other.
    pub fn take_event(&mut self) -> Option<ChessEvent> {
        self.events.pop_front()
    }
    card_methods!();

    fn is_over(&self) -> bool {
        self.left.iter().any(|l| l.is_zero())
    }
    /// Whose clock stands in the middle of the card: who has to move, or whose time is up.
    fn mine(&self) -> ChessSide {
        match self.left {
            [w, _] if w.is_zero() => ChessSide::White,
            [_, b] if b.is_zero() => ChessSide::Black,
            _ => self.turn,
        }
    }
    fn known(&self) -> bool {
        self.card.state().has_value()
    }
    fn aims(&self) -> [f32; Self::EASES] {
        [f32::from(self.moves), self.turn as usize as f32]
    }
    /// Until the time that is shown changes. A clock also counts for those who want no motion.
    fn runs(&self) -> Option<f32> {
        let on = self.is_running() && self.card.state().is_live();
        let left = self.left[self.turn as usize];
        let step = if left <= LOW { 100 } else { 1000 };
        on.then(|| (left.as_millis() as u64 % step) as f32 + 1.)
    }
    fn pass(&mut self, seconds: f32) {
        let side = self.turn;
        let left = &mut self.left[side as usize];
        *left = left.saturating_sub(Duration::from_secs_f32(seconds.max(0.)));
        if left.is_zero() {
            self.running = false;
            self.events.push_back(ChessEvent::TimeUp(side));
        }
    }
    fn act(&mut self, act: super::home_parts::Act) {
        match pressed(act) {
            Some(BUTTON) if !self.is_over() => {
                self.running = !self.running;
                self.events.push_back(if self.running {
                    ChessEvent::Resumed
                } else {
                    ChessEvent::Paused
                });
            }
            Some(key) if key == CLOCKS + self.turn as usize => self.press(),
            _ => {}
        }
    }
    pub(super) fn clock(&self, side: ChessSide) -> String {
        let left = self.left[side as usize];
        let (s, tenths) = (left.as_secs(), left.subsec_millis() / 100);
        match s {
            _ if left.is_zero() => "0:00".into(),
            0..20 => format!("0:{s:02}.{tenths}"),
            20..3600 => format!("{}:{:02}", s / 60, s % 60),
            _ => format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60),
        }
    }
    fn name(&self, side: ChessSide) -> &str {
        &self.names[side as usize]
    }
    /// What there is to say about a player.
    fn stage(&self) -> &str {
        let [turn, stands, up] = &self.words.stages;
        match () {
            () if self.is_over() => up,
            () if self.running => turn,
            () => stands,
        }
    }
    pub(super) fn last_move(&self) -> String {
        let field = |i: usize| {
            let file = b"abcdefgh"[i % 8] as char;
            format!("{file}{}", 8 - i / 8)
        };
        self.last
            .map(|[a, b]| format!("{}–{}", field(a), field(b)))
            .unwrap_or_default()
    }
    fn aloud(&self) -> String {
        let side = self.mine();
        match () {
            () if self.is_over() => format!("{} {}", self.name(side), self.stage()),
            () if self.running && self.left[side as usize] < LOW => {
                format!("{} {}", self.name(side), self.words.low)
            }
            () => String::new(),
        }
    }
    fn summary(&self) -> String {
        let [white, black] = &self.names;
        let who = format!("{white} – {black}");
        if !self.known() {
            return who;
        }
        let turn = format!("{} {}", self.name(self.mine()), self.stage());
        super::spoken([who.as_str(), &turn, &self.last_move()])
    }

    fn arrange(&mut self, r: Rect, ctx: &UiContext<'_>) {
        let wants = Wants {
            bar: ctx.control_height() + ctx.theme.spacing.s2,
            beside: Some(0.),
            small_button: false,
        };
        self.places = Story::arrange_with(&mut self.card, r, ctx, wants, false);
        self.controls.start();
        let on = self.usable() && !self.is_over();
        if !self.places.bar.is_empty() {
            for side in [ChessSide::White, ChessSide::Black] {
                let i = side as usize;
                let place = choice_place(self.places.bar, 2, i, ctx.theme);
                // The seconds are not in the name, which would be read out every time.
                let name = format!("{} {}", self.name(side), self.words.press);
                let on = on && side == self.turn;
                self.controls.add(CLOCKS + i, place, name, Deed::Press, on);
            }
        }
        let place = button_room(&self.places, ctx);
        let name = &self.words.pause[usize::from(!self.running)];
        self.controls.add(BUTTON, place, name, Deed::Press, on);
    }
    fn paint_parts(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>, seen: f32) {
        let t = ctx.theme;
        let picture = self.card.drawn(PICTURE);
        self.card
            .paint_picture(c, picture, None, t, |c, r| self.paint_scene(c, r, t));
        let known = self.known();
        let side = self.mine();
        let last = self.last_move();
        let other = side.other();
        let told = Told {
            name: match () {
                () if self.card.size() != GlanceSize::Large => self.name(side).into(),
                () if self.is_over() || !self.running => self.stage().into(),
                () => format!("{} {}", self.name(side), self.stage()),
            },
            value: if known {
                self.clock(side)
            } else {
                "–".into()
            },
            short: if self.is_over() {
                format!("{}  ·  {}", self.name(side), self.stage())
            } else {
                self.name(side).into()
            },
            more: if self.is_over() {
                self.stage().into()
            } else {
                format!("{}  {}", self.name(other), self.clock(other))
            },
            detail: match () {
                () if !known => String::new(),
                () if last.is_empty() || self.is_over() => {
                    let [white, black] = &self.names;
                    format!("{white} – {black}")
                }
                () => last,
            },
        };
        self.places.paint(c, &self.card, &told, t, seen);
        let own = (&self.card, &self.controls, self.id);
        let icon = if self.running && !self.is_over() {
            IconName::Pause
        } else {
            IconName::Play
        };
        story_button(c, own, icon, None, ctx);
        self.paint_clocks(c, ctx, seen);
    }
    /// The two clocks beside each other. The one that runs is filled.
    fn paint_clocks(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>, seen: f32) {
        let r = self.places.bar;
        if r.is_empty() {
            return;
        }
        let t = ctx.theme;
        let (p, s, a) = (&t.palette, t.spacing, t.type_scale);
        let ink = Tones::new(t, &self.card);
        let turn = self.now()[1];
        for side in [ChessSide::White, ChessSide::Black] {
            let i = side as usize;
            let place = choice_place(r, 2, i, t);
            let round = CornerRadii::all(t.radii.control());
            let on = 1. - (turn - i as f32).abs();
            let on = if self.known() { on } else { 0. };
            let look = self.controls.look(self.id, CLOCKS + i, ctx);
            let low = self.left[i] < LOW && self.known();
            let strong = if low {
                ink.of(7, [0.52, 0.66], 0.19)
            } else {
                p.text
            };
            let mut fill = well(t).mix(strong, on);
            if look.hover || look.press {
                fill = fill.mix(p.surface, if look.press { 0.22 } else { 0.12 });
            }
            c.fill_rounded_rect(place, round, fill.with_alpha(seen));
            if look.focus {
                c.draw_focus_ring(place, round, t.focus_width, t.focus_offset, p.focus);
            }
            let color = super::home_parts::ink_on(fill, t).with_alpha(seen);
            let inner = place.inset(Insets::symmetric(s.s3, 0.));
            let time = if self.known() {
                self.clock(side)
            } else {
                "–".into()
            };
            let wide = font::measure_text(&time, a.heading, FontWeight::SemiBold).width;
            let name = Rect::new(inner.x, inner.y, inner.width - wide - s.s2, inner.height);
            text(
                c,
                t,
                name,
                self.name(side),
                (a.copy, FontWeight::Medium),
                color,
                0.,
            );
            text(
                c,
                t,
                inner,
                &time,
                (a.heading, FontWeight::SemiBold),
                color,
                1.,
            );
            // The time that is left, as a line that gets shorter.
            let whole = self.whole.as_secs_f32().max(0.001);
            let k = (self.left[i].as_secs_f32() / whole).clamp(0., 1.);
            let line = Rect::new(inner.x, place.bottom() - s.s1 - 1., inner.width * k, s.s0_5);
            let round = CornerRadii::all(s.s0_5 * 0.5);
            c.fill_rounded_rect(line, round, color.with_alpha(0.55 * seen));
        }
    }

    fn paint_scene(&self, c: &mut Canvas<'_>, r: Rect, t: &Theme) {
        let ink = Tones::new(t, &self.card);
        let gone = f32::from(self.moves) - self.now()[0];
        let k = if (0.0..1.).contains(&gone) {
            1. - gone
        } else {
            1.
        };
        self.paint_board(c, r, ink, k, None);
    }
    pub(super) fn paint_board(
        &self,
        c: &mut Canvas<'_>,
        r: Rect,
        ink: Tones<'_>,
        k: f32,
        spectator: Option<Rect>,
    ) {
        let table = [
            (0., ink.of(1, [0.8, 0.2], 0.03)),
            (0.4, ink.of(1, [0.87, 0.27], 0.03)),
            (1., ink.of(1, [0.8, 0.21], 0.035)),
        ];
        fade(c, r, 0., &table);
        let mut f = Field::new(c, spectator.unwrap_or(r), 100.);
        // The shadow of the board, its edge, and the board.
        f.light((0., 91.), [82., 12.], ink.night(), 0.6);
        let corner = |x: f32, y: f32| see(x, y);
        let wood = ink.of(1, [0.5, 0.34], 0.06);
        let rim = 0.42;
        let (a, b, d, e) = (
            corner(-4. - rim, -rim),
            corner(4. + rim, -rim),
            corner(4. + rim, 8. + rim),
            corner(-4. - rim, 8. + rim),
        );
        let thick = 4.2;
        let front = [a, b, (b.0 - 0.6, b.1 + thick), (a.0 + 0.6, a.1 + thick)];
        f.poly(&front, wood.mix(ink.night(), 0.35));
        f.poly(&[a, b, d, e], wood);
        let pale = ink.of(3, [0.93, 0.74], 0.035);
        let deep = ink.of(1, [0.67, 0.47], 0.065);
        let glow = ink.of(3, [0.84, 0.76], 0.13);
        for i in 0..64 {
            let (x, y) = self.place_of(i);
            let quad = [
                corner(x - 4., y),
                corner(x - 3., y),
                corner(x - 3., y + 1.),
                corner(x - 4., y + 1.),
            ];
            let mut color = if (i / 8 + i % 8) % 2 == 0 { pale } else { deep };
            if self.last.is_some_and(|l| l.contains(&i)) && self.known() {
                color = color.mix(glow, 0.72);
            }
            f.poly(&quad, color);
        }
        if let Some([from, to]) = self.last.filter(|_| spectator.is_some() && self.known()) {
            let center = |square| {
                let (x, y) = self.place_of(square);
                see(x - 3.5, y + 0.5)
            };
            let a = center(from);
            let b = center(to);
            let mark = ink.of(0, [0.43, 0.39], 0.18);
            f.line(a, b, 3., ink.white());
            f.line(a, b, 1.7, mark);
            f.dot(a.0, a.1, 3.5, ink.white());
            f.dot(a.0, a.1, 2.5, mark);
            f.dot(b.0, b.1, 6., mark);
        }
        // What stands behind is drawn first.
        let mut pieces: Vec<_> = (0..64)
            .filter_map(|i| {
                let piece = self.fields[i]?;
                let (mut x, mut y) = self.place_of(i);
                let mut lift = 0.;
                if let Some([from, to]) = self.last.filter(|l| l[1] == i && k < 1.) {
                    let (a, b) = (self.place_of(from), self.place_of(to));
                    let k = smooth(k);
                    (x, y) = (a.0 + (b.0 - a.0) * k, a.1 + (b.1 - a.1) * k);
                    lift = (k * std::f32::consts::PI).sin() * 0.35;
                }
                Some((x - 3.5, y + 0.5, lift, piece))
            })
            .collect();
        pieces.sort_by(|a, b| b.1.total_cmp(&a.1));
        for (x, y, lift, piece) in pieces {
            let o = see(x, y);
            let one = 15.2 * NEAR / (NEAR + y);
            stand(&mut f, (o, one, lift), piece, self.turned, &ink);
        }
    }
    pub(super) fn pawn(c: &mut Canvas<'_>, r: Rect, side: ChessSide, ink: Tones<'_>) {
        let mut f = Field::new(c, r, 24.);
        stand(
            &mut f,
            ((0., 21.), 21., 0.),
            Piece {
                kind: Kind::Pawn,
                black: side == ChessSide::Black,
            },
            false,
            &ink,
        );
    }
    /// The left front corner of a field on the table: across and away from who looks.
    fn place_of(&self, field: usize) -> (f32, f32) {
        let (x, y) = ((field % 8) as f32, (7 - field / 8) as f32);
        if self.turned {
            (7. - x, 7. - y)
        } else {
            (x, y)
        }
    }
}
/// How far the front edge of the board is from the eye, in fields.
const NEAR: f32 = 17.;
/// Where a point of the table is in the picture: `x` across from the middle, `y` away.
fn see(x: f32, y: f32) -> (f32, f32) {
    let z = NEAR + y;
    (x * 15.2 * NEAR / z, -86.5 + 2975. / z)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Pawn,
    Rook,
    Knight,
    Bishop,
    Queen,
    King,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Piece {
    kind: Kind,
    black: bool,
}
/// The first part of a FEN, row by row from the far left.
fn read(fen: &str) -> Option<[Option<Piece>; 64]> {
    let mut fields = [None; 64];
    let board = fen.split_whitespace().next()?;
    let mut rows = 0;
    for (y, row) in board.split('/').enumerate() {
        let mut x = 0;
        for ch in row.chars() {
            if let Some(n) = ch.to_digit(10) {
                x += n as usize;
                continue;
            }
            let kind = match ch.to_ascii_lowercase() {
                'p' => Kind::Pawn,
                'r' => Kind::Rook,
                'n' => Kind::Knight,
                'b' => Kind::Bishop,
                'q' => Kind::Queen,
                'k' => Kind::King,
                _ => return None,
            };
            if x > 7 || y > 7 {
                return None;
            }
            let black = ch.is_ascii_lowercase();
            fields[y * 8 + x] = Some(Piece { kind, black });
            x += 1;
        }
        if x != 8 {
            return None;
        }
        rows += 1;
    }
    (rows == 8).then_some(fields)
}
/// Two fields such as "e2e4".
fn two_fields(words: &str) -> Option<[usize; 2]> {
    let b = words.as_bytes();
    let field = |i: usize| {
        let (file, rank) = (*b.get(i)?, *b.get(i + 1)?);
        let x = file
            .to_ascii_lowercase()
            .checked_sub(b'a')
            .filter(|x| *x < 8)?;
        let y = rank.checked_sub(b'1').filter(|y| *y < 8)?;
        Some((7 - usize::from(y)) * 8 + usize::from(x))
    };
    Some([field(0)?, field(2)?])
}

/// Half as wide at each height, both in fields, as it comes from the lathe.
type Turned = &'static [(f32, f32)];
const PAWN: Turned = &[
    (0.31, 0.),
    (0.31, 0.08),
    (0.25, 0.13),
    (0.2, 0.2),
    (0.12, 0.32),
    (0.1, 0.5),
    (0.19, 0.55),
    (0.19, 0.59),
    (0.1, 0.62),
];
const ROOK: Turned = &[
    (0.35, 0.),
    (0.35, 0.09),
    (0.28, 0.15),
    (0.22, 0.26),
    (0.19, 0.6),
    (0.21, 0.66),
    (0.28, 0.7),
    (0.28, 0.9),
];
const BISHOP: Turned = &[
    (0.34, 0.),
    (0.34, 0.09),
    (0.26, 0.15),
    (0.17, 0.3),
    (0.11, 0.62),
    (0.21, 0.67),
    (0.21, 0.71),
    (0.12, 0.74),
    (0.19, 0.86),
    (0.18, 0.96),
    (0.09, 1.1),
    (0.03, 1.14),
];
const QUEEN: Turned = &[
    (0.37, 0.),
    (0.37, 0.1),
    (0.29, 0.16),
    (0.19, 0.34),
    (0.12, 0.76),
    (0.24, 0.81),
    (0.24, 0.86),
    (0.13, 0.89),
    (0.25, 1.2),
];
const KING: Turned = &[
    (0.38, 0.),
    (0.38, 0.1),
    (0.3, 0.16),
    (0.2, 0.34),
    (0.14, 0.8),
    (0.26, 0.85),
    (0.26, 0.9),
    (0.15, 0.93),
    (0.25, 1.22),
    (0.21, 1.27),
];

/// A piece that stands at `o`, where a field is `one` wide.
fn stand(
    f: &mut Field<'_, '_>,
    (o, one, lift): ((f32, f32), f32, f32),
    piece: Piece,
    turned: bool,
    ink: &Tones<'_>,
) {
    let [body, shade, shine] = if piece.black {
        [
            ink.of(0, [0.36, 0.27], 0.028),
            ink.of(0, [0.24, 0.17], 0.025),
            ink.of(0, [0.56, 0.5], 0.03),
        ]
    } else {
        [
            ink.of(3, [0.965, 0.9], 0.022),
            ink.of(1, [0.79, 0.68], 0.045),
            ink.white(),
        ]
    };
    let edge = if piece.black {
        ink.of(0, [0.18, 0.12], 0.02)
    } else {
        ink.of(1, [0.56, 0.4], 0.05)
    };
    f.light(
        (o.0 + 0.16 * one, o.1 + 0.04 * one),
        [0.56 * one, 0.24 * one],
        ink.night(),
        0.75 - lift,
    );
    let foot = o.1 - lift * one;
    let at = |x: f32, y: f32| (o.0 + x * one, foot - y * one);
    // The bottom is round: seen from above its front lies lower than its middle.
    let bowl = |wide: f32| {
        (0..=8).map(move |n| {
            let turn = std::f32::consts::PI * n as f32 / 8.;
            (wide * turn.cos(), -0.34 * wide * turn.sin())
        })
    };
    let lathe = |f: &mut Field<'_, '_>, shape: Turned| {
        let wide = shape[0].0;
        let grow = 0.35 / one;
        let mut line: Vec<_> = bowl(wide + grow).map(|p| at(p.0, p.1 - grow)).collect();
        line.extend(shape.iter().map(|p| at(-p.0 - grow, p.1)));
        line.extend(shape.iter().rev().map(|p| at(p.0 + grow, p.1)));
        f.poly(&line, edge);
        let mut line: Vec<_> = bowl(wide).map(|p| at(p.0, p.1)).collect();
        line.extend(shape.iter().map(|p| at(-p.0, p.1)));
        line.extend(shape.iter().rev().map(|p| at(p.0, p.1)));
        f.poly(&line, body);
        let mut dark: Vec<_> = shape.iter().map(|p| at(p.0 * 0.22, p.1)).collect();
        dark.extend(shape.iter().rev().map(|p| at(p.0, p.1)));
        dark.extend(bowl(wide).take(4).map(|p| at(p.0, p.1)));
        f.poly(&dark, shade);
        let mut light: Vec<_> = shape.iter().map(|p| at(-p.0 * 0.68, p.1)).collect();
        light.extend(shape.iter().rev().map(|p| at(-p.0 * 0.42, p.1)));
        f.poly(&light, shine);
    };
    let ball = |f: &mut Field<'_, '_>, y: f32, size: f32| {
        let (x, y) = at(0., y);
        f.dot(x, y, size * one + 0.35, edge);
        f.dot(x, y, size * one, body);
        f.dot(
            x + size * 0.3 * one,
            y + size * 0.14 * one,
            size * 0.62 * one,
            shade,
        );
        f.dot(
            x - size * 0.12 * one,
            y - size * 0.06 * one,
            size * 0.68 * one,
            body,
        );
        f.dot(
            x - size * 0.38 * one,
            y - size * 0.36 * one,
            size * 0.24 * one,
            shine,
        );
    };
    match piece.kind {
        Kind::Pawn => {
            lathe(f, PAWN);
            ball(f, 0.75, 0.17);
        }
        Kind::Rook => {
            lathe(f, ROOK);
            for (x, color) in [(-0.29, body), (-0.075, body), (0.14, shade)] {
                let (x, y) = at(x, 1.);
                f.rect([x - 0.3, y - 0.3, 0.15 * one + 0.6, 0.14 * one], 0., edge);
                f.rect([x, y, 0.15 * one, 0.13 * one], 0., color);
            }
        }
        Kind::Bishop => {
            lathe(f, BISHOP);
            ball(f, 1.17, 0.055);
            f.line(at(0.02, 0.94), at(0.14, 1.04), 0.05 * one, edge);
        }
        Kind::Queen => {
            lathe(f, QUEEN);
            for x in [-0.25, -0.09, 0.09, 0.25] {
                let (x, y) = at(x, 1.25 + 0.03 * (1. - (x * 4.).abs()));
                f.dot(x, y, 0.065 * one + 0.3, edge);
                f.dot(x, y, 0.065 * one, if x > o.0 { shade } else { body });
            }
            ball(f, 1.3, 0.07);
        }
        Kind::King => {
            lathe(f, KING);
            for (wide, color) in [
                (0.13, edge),
                (0.075, if piece.black { shine } else { body }),
            ] {
                f.line(at(0., 1.26), at(0., 1.5), wide * one, color);
                f.line(at(-0.095, 1.41), at(0.095, 1.41), wide * one, color);
            }
        }
        Kind::Knight => {
            lathe(f, &ROOK[..4]);
            let to = if piece.black != turned { -1. } else { 1. };
            let shape = |points: &[(f32, f32)], grow: f32| -> Vec<(f32, f32)> {
                let middle = (0.02, 0.6);
                points
                    .iter()
                    .map(|p| {
                        let (dx, dy) = (p.0 - middle.0, p.1 - middle.1);
                        let long = dx.hypot(dy).max(0.01);
                        let k = 1. + grow / long;
                        at((middle.0 + dx * k) * to, middle.1 + dy * k)
                    })
                    .collect()
            };
            const HEAD: &[(f32, f32)] = &[
                (-0.25, 0.18),
                (-0.3, 0.42),
                (-0.27, 0.66),
                (-0.18, 0.88),
                (-0.06, 1.),
                (-0.04, 1.13),
                (0.04, 1.02),
                (0.14, 0.95),
                (0.24, 0.8),
                (0.36, 0.66),
                (0.35, 0.56),
                (0.27, 0.53),
                (0.12, 0.6),
                (0.06, 0.58),
                (0.16, 0.42),
                (0.23, 0.18),
            ];
            const MANE: &[(f32, f32)] = &[
                (-0.25, 0.18),
                (-0.3, 0.42),
                (-0.27, 0.66),
                (-0.18, 0.88),
                (-0.06, 1.),
                (-0.1, 0.82),
                (-0.17, 0.6),
                (-0.16, 0.4),
                (-0.09, 0.18),
            ];
            f.poly(&shape(HEAD, 0.35 / one), edge);
            f.poly(&shape(HEAD, 0.), body);
            f.poly(&shape(MANE, 0.), if to > 0. { shine } else { shade });
            let (x, y) = at(0.1 * to, 0.8);
            f.dot(x, y, 0.035 * one, edge);
        }
    }
}
live_card!(ChessClock);
