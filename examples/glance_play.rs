//! Games and nights out on a single scrolling page.
#[path = "gallery/glance.rs"]
mod glance;
#[path = "gallery/sheet.rs"]
mod sheet;
use rusty_gui::prelude::*;

fn darts() -> DartBoard {
    let mut d = DartBoard::new(128);
    d.set_visit(128, [16, 8]);
    d.set_value(40);
    d
}
const GAMES: &[(&str, glance::Make)] = &[
    ("pool", |size, state| {
        Box::new(
            PoolTable::new(
                (0.21, 0.5),
                [
                    (3, 0.61, 0.5),
                    (8, 0.7, 0.4),
                    (10, 0.7, 0.6),
                    (1, 0.8, 0.27),
                    (13, 0.8, 0.5),
                    (6, 0.8, 0.73),
                    (4, 0.34, 0.78),
                ],
            )
            .with_size(size)
            .with_state(state),
        )
    }),
    ("darts", |size, state| {
        Box::new(darts().with_size(size).with_state(state))
    }),
    ("bowling", |size, state| {
        Box::new(
            BowlingLane::new([true, true, true, false, true, true, true, false, true, true])
                .with_size(size)
                .with_state(state),
        )
    }),
    ("climb", |size, state| {
        Box::new(
            ClimbingWall::new([
                (0.2, 0.94),
                (0.47, 0.84),
                (0.6, 0.67),
                (0.86, 0.54),
                (0.61, 0.43),
                (0.42, 0.34),
                (0.16, 0.19),
                (0.35, 0.03),
            ])
            .with_size(size)
            .with_state(state),
        )
    }),
    ("race", |size, state| {
        Box::new(
            RaceCircuit::new([(7, 4.36), (12, 4.22), (5, 4.04), (10, 3.86), (3, 3.63)])
                .with_size(size)
                .with_state(state),
        )
    }),
    ("pitch", |size, state| {
        Box::new(
            FootballPitch::new([
                (1, 0.06, 0.5),
                (2, 0.26, 0.1),
                (4, 0.22, 0.37),
                (5, 0.22, 0.63),
                (3, 0.26, 0.9),
                (6, 0.46, 0.5),
                (8, 0.58, 0.23),
                (10, 0.58, 0.77),
                (7, 0.82, 0.12),
                (9, 0.94, 0.5),
                (11, 0.82, 0.88),
            ])
            .with_size(size)
            .with_state(state),
        )
    }),
    ("claw", |size, state| {
        Box::new(
            PrizeClaw::new(["Bear", "Lynx", "Cub", "Cat"])
                .with_size(size)
                .with_state(state),
        )
    }),
    ("sky", |size, state| {
        Box::new(FireworkShow::new(5).with_size(size).with_state(state))
    }),
    ("lake", |size, state| {
        Box::new(
            FishingLake::new([1.0, 2.1, 4.8, 6.2, 5.8, 3.5, 5.2, 3.4, 1.8])
                .with_size(size)
                .with_state(state),
        )
    }),
    ("cellar", |size, state| {
        Box::new(
            WineCellar::new([
                ("Merlot", 2019, 4),
                ("Syrah", 2021, 3),
                ("Pinot", 2018, 1),
                ("Rose", 2022, 0),
                ("Riesling", 2020, 2),
                ("Gamay", 2023, 4),
                ("Malbec", 2021, 2),
                ("Chenin", 2022, 5),
                ("Shiraz", 2017, 7),
                ("Grenache", 2019, 0),
                ("Cava", 2023, 2),
                ("Verdejo", 2022, 4),
            ])
            .with_size(size)
            .with_state(state),
        )
    }),
];
fn main() -> Result<(), Box<dyn std::error::Error>> {
    sheet::run_wide("Play", &glance::boards(GAMES), 748)
}
