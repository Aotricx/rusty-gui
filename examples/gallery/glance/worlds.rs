//! Elapsed minutes from the beginning of each observation session.
use super::*;

pub fn starter() -> StarterRise {
    StarterRise::new(
        480,
        [
            (0, 100, 21),
            (60, 105, 21),
            (120, 124, 22),
            (180, 151, 22),
            (240, 195, 23),
            (300, 232, 24),
            (360, 260, 24),
            (420, 253, 23),
            (480, 238, 23),
        ]
        .map(|(at, height, temperature)| {
            (
                at,
                StarterSample {
                    height,
                    temperature,
                },
            )
        }),
    )
}

pub const SAMPLES: &[(&str, Make)] = &[
    ("starter-rise", |s, v| {
        Box::new(starter().with_size(s).with_state(v))
    }),
    ("hearth", |s, v| {
        Box::new(
            Hearth::new(
                55,
                [
                    (0, 22, 0),
                    (5, 61, 10),
                    (10, 98, 23),
                    (20, 147, 34),
                    (25, 185, 42),
                    (35, 158, 35),
                    (45, 119, 18),
                    (55, 142, 32),
                ]
                .map(|(at, temperature, flame_cm)| {
                    (
                        at,
                        HearthSample {
                            temperature,
                            flame_cm,
                        },
                    )
                }),
            )
            .with_size(s)
            .with_state(v),
        )
    }),
    ("nest-box", |s, v| {
        Box::new(
            NestBox::new(
                5760,
                [
                    (0, 5, 0),
                    (1440, 5, 0),
                    (2880, 4, 1),
                    (4320, 3, 2),
                    (5760, 2, 3),
                ]
                .map(|(at, eggs, chicks)| (at, NestCheck { eggs, chicks })),
            )
            .with_size(s)
            .with_state(v),
        )
    }),
    ("fireflies", |s, v| {
        Box::new(
            Fireflies::new(
                24,
                [
                    (0, 0, 21),
                    (3, 3, 21),
                    (6, 8, 20),
                    (9, 6, 20),
                    (12, 15, 20),
                    (15, 19, 19),
                    (18, 26, 19),
                    (21, 21, 18),
                    (24, 24, 18),
                ]
                .map(|(at, flashes, temperature)| {
                    (
                        at,
                        FlashCount {
                            flashes,
                            temperature,
                        },
                    )
                }),
            )
            .with_size(s)
            .with_state(v),
        )
    }),
    ("volcano", |s, v| {
        Box::new(
            Volcano::new(
                80,
                [
                    (0, 240, 1),
                    (10, 320, 3),
                    (20, 470, 3),
                    (30, 280, 2),
                    (40, 390, 4),
                    (50, 710, 8),
                    (60, 590, 5),
                    (70, 920, 10),
                    (80, 840, 7),
                ]
                .map(|(at, metres, tremors)| (at, PlumeCheck { metres, tremors })),
            )
            .with_size(s)
            .with_state(v),
        )
    }),
    ("butterfly-house", |s, v| {
        Box::new(
            ButterflyHouse::new(
                360,
                [
                    (0, 0, 12),
                    (60, 1, 11),
                    (120, 3, 9),
                    (180, 6, 6),
                    (240, 6, 6),
                    (300, 7, 5),
                    (360, 9, 3),
                ]
                .map(|(at, adults, pupae)| (at, ButterflyCount { adults, pupae })),
            )
            .with_size(s)
            .with_state(v),
        )
    }),
];
