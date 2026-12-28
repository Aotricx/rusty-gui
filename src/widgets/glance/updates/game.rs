use super::*;
/// Spectator report with a position, last move, times and evaluation.
#[derive(Debug)]
pub struct GameReport {
    clock: ChessClock,
    score: f32,
    phase: f32,
}
impl GameReport {
    /// Uses a snapshot of the clock. Positive scores in pawns favour White.
    pub fn new(clock: ChessClock, score: f32) -> Self {
        Self {
            clock,
            score,
            phase: 0.,
        }
    }
}
report!(
    ChessGame,
    GameReport,
    "Follow a chess game from caller-supplied positions and evaluations."
);
impl Feed for GameReport {
    const NAME: &'static str = "Chess";
    fn replace(&mut self, mut data: Self) {
        let changed = self.clock.last_move() != data.clock.last_move();
        data.phase = if changed { 1. - self.phase } else { self.phase };
        *self = data;
    }
    fn targets(&self) -> [f32; 4] {
        [self.phase, part(0.5 + self.score / 12.), 0., 0.]
    }
    fn reading(&self) -> Reading {
        let white = self.clock.clock(ChessSide::White);
        let black = self.clock.clock(ChessSide::Black);
        let player = if self.clock.turn() == ChessSide::White {
            "White"
        } else {
            "Black"
        };
        let score = if self.score == 0. {
            "Even".into()
        } else {
            format!(
                "{} +{:.1}",
                if self.score > 0. { "White" } else { "Black" },
                self.score.abs()
            )
        };
        Reading {
            title: format!("{player} to move"),
            value: format!("{white} · {black}"),
            note: score,
            facts: [
                ("White", white),
                ("Last move", self.clock.last_move()),
                ("Black", black),
            ],
        }
    }
    fn picture(
        &self,
        c: &mut Canvas<'_>,
        mut r: Rect,
        ink: Tones<'_>,
        now: [f32; 4],
        _: GlanceSize,
    ) {
        let s = ink.t.spacing;
        let bar = Rect::new(r.x, r.bottom() - s.s1, r.width, s.s1);
        c.fill_rect(bar, ink.steel(0.4));
        c.fill_rect(
            Rect::new(bar.x, bar.y, bar.width * now[1], bar.height),
            ink.of(0, [0.47, 0.78], 0.15),
        );
        r.height -= s.s2;
        let high = r.height.min(r.width / 1.4);
        r.y += (r.height - high) * 0.5;
        r.height = high;
        self.clock
            .paint_board(c, r, ink, 1. - (now[0] - self.phase).abs());
    }
}
