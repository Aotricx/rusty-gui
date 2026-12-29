use super::*;
/// Spectator report with a position, last move, times and evaluation.
#[derive(Debug)]
pub struct GameReport {
    clock: ChessClock,
    score: f32,
    phase: f32,
}
impl GameReport {
    /// Uses a snapshot of the clock. Positive scores in pawns favor White.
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
            title: if self.clock.is_running() {
                format!("{player} to move")
            } else if [ChessSide::Black, ChessSide::White]
                .iter()
                .any(|&side| self.clock.left(side).is_zero())
            {
                "Time up".into()
            } else {
                "Paused".into()
            },
            value: score,
            note: self.clock.last_move(),
            facts: [("White", white), ("Black", black), ("", String::new())],
        }
    }
    fn caption(&self, c: &mut Canvas<'_>, panel: Panel, a: &Reading) {
        let Panel { r, size, ink } = panel;
        let t = ink.t;
        let s = t.spacing;
        let p = &t.palette;
        let f = t.type_scale;
        let small = size == GlanceSize::Small;
        let stacked = size == GlanceSize::Medium;
        let h = if small { s.s6 } else { s.s8 + s.s1 };
        let w = if stacked {
            r.width
        } else {
            (r.width - s.s1) * 0.5
        };
        let clocks = if stacked {
            row(r, r.height - 2. * h - s.s1, 2. * h + s.s1)
        } else {
            row(r, 0., h)
        };
        for (i, side) in [ChessSide::White, ChessSide::Black].into_iter().enumerate() {
            let box_r = if stacked {
                row(clocks, i as f32 * (h + s.s1), h)
            } else {
                col(clocks, i as f32 * (w + s.s1), w)
            };
            let on = ink.state.is_live() && self.clock.is_running() && self.clock.turn() == side;
            let bg = if on {
                p.accent.with_alpha(0.19)
            } else {
                ink.steel(0.5).with_alpha(0.16)
            };
            c.fill_rounded_rect(box_r, CornerRadii::all(t.radii.sm), bg);
            let piece = if small { s.s4 } else { s.s6 };
            let pawns = col(box_r, if small { s.s0_5 } else { s.s2 }, piece);
            c.fill_circle(pawns.center(), piece * 0.5, ink.of(0, [0.57; 2], 0.015));
            ChessClock::pawn(c, row(pawns, (h - piece) * 0.5, piece), side, ink);
            let left = pawns.right() - box_r.x;
            let right = if small { s.s2 } else { s.s5 };
            line(
                c,
                t,
                col(box_r, left, w - left - right),
                &a.facts[i].1,
                if small { f.copy } else { f.heading },
                p.text,
                0.5,
            );
            if on {
                let edge = if small { s.s1 } else { s.s3 };
                let d = if small { s.s1 } else { s.s1_5 };
                c.fill_rounded_rect(
                    Rect::new(
                        box_r.right() - edge - d * 0.5,
                        box_r.center().y - d * 0.5,
                        d,
                        d,
                    ),
                    CornerRadii::all(d * 0.5),
                    p.accent,
                );
            }
        }
        let text = if stacked {
            row(r, 0., r.height - clocks.height - s.s1)
        } else {
            row(r, h + s.s1, r.height - h - s.s1)
        };
        let status = panel.note(&a.title);
        if size == GlanceSize::Large {
            line(
                c,
                t,
                col(text, 0., text.width * 0.52),
                status,
                f.copy,
                p.muted,
                0.,
            );
            line(
                c,
                t,
                col(text, text.width * 0.52, text.width * 0.48),
                &a.value,
                f.heading,
                p.text,
                1.,
            );
        } else {
            let half = text.height * 0.5;
            let align = if small { 0.5 } else { 0. };
            line(c, t, row(text, 0., half), status, f.label, p.muted, align);
            line(
                c,
                t,
                row(text, half, half),
                &a.value,
                if small { f.copy } else { f.heading },
                p.text,
                align,
            );
        }
    }
    fn picture(
        &self,
        c: &mut Canvas<'_>,
        r: Rect,
        ink: Tones<'_>,
        now: [f32; 4],
        size: GlanceSize,
    ) {
        let t = ink.t;
        let s = t.spacing;
        let large = size == GlanceSize::Large;
        let inset = if large { s.s3 } else { s.s2 };
        let h = if large { s.s2 } else { s.s1 };
        let side = past_corner(r, t, inset + h * 0.5, h * 0.5 + s.s0_5) - h * 0.5;
        let side = side.max(inset);
        let bar = Rect::new(r.x + side, r.bottom() - inset - h, r.width - side * 2., h);
        let room = bar.y - r.y;
        let high = room.min(r.width / 1.42);
        let board = row(r, (room - high) * 0.5, high);
        self.clock
            .paint_board(c, r, ink, 1. - (now[0] - self.phase).abs(), Some(board));
        let radius = CornerRadii::all(h * 0.5);
        c.fill_rounded_rect(bar, radius, ink.night());
        c.fill_rounded_rect(col(bar, 0., bar.width * now[1]), radius, ink.white());
        let last = self.clock.last_move();
        if size != GlanceSize::Small && !last.is_empty() {
            label(
                c,
                t,
                Rect::new(r.x + s.s2, r.y + s.s2, s.s8 * 2., s.s5),
                &last,
            );
        }
    }
}
