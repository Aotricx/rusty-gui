//! Six everyday subjects. All sample readings live here.
use super::Make;
use rusty_gui::prelude::*;

pub fn swim() -> SwimSession {
    SwimSession::new(
        "Morning swim",
        [
            ("Freestyle", 16, 28, 17, 10, 62, 0),
            ("Backstroke", 8, 34, 20, 8, 0, 1),
            ("Butterfly", 4, 26, 13, 4, 0, 2),
            ("Cool down", 6, 45, 19, 0, 0, 3),
        ]
        .map(
            |(stroke, lengths, split_seconds, strokes, completed, lap_percent, style)| SwimSet {
                completed,
                lap_percent,
                style,
                lane: 4,
                stroke: stroke.into(),
                lengths,
                pool_metres: 25,
                split_seconds,
                strokes,
            },
        ),
    )
}

pub fn garden() -> IrrigationPlan {
    IrrigationPlan::new(
        "Kitchen garden",
        [
            (
                "Herbs",
                "06:20",
                12,
                8,
                68,
                (0.26, 0.31),
                vec![(0., 0.), (0.54, 0.), (0.54, 0.40), (0.38, 0.60), (0., 0.60)],
            ),
            (
                "Tomatoes",
                "06:32",
                20,
                0,
                27,
                (0.78, 0.36),
                vec![(0.58, 0.), (1., 0.), (1., 0.76), (0.58, 0.76)],
            ),
            (
                "Beans",
                "06:52",
                8,
                0,
                43,
                (0.27, 0.82),
                vec![
                    (0., 0.64),
                    (0.40, 0.64),
                    (0.54, 0.47),
                    (0.54, 0.80),
                    (1., 0.80),
                    (1., 1.),
                    (0., 1.),
                ],
            ),
        ]
        .map(
            |(zone, start, minutes, elapsed, wetness, (x, y), outline)| WateringZone {
                zone: zone.into(),
                start: start.into(),
                minutes,
                elapsed,
                wetness,
                running: elapsed > 0,
                outline: outline.into_iter().map(|(x, y)| Point::new(x, y)).collect(),
                label: Point::new(x, y),
            },
        ),
    )
}

pub fn kiln() -> KilnCurve {
    let mut kiln = KilnCurve::new(
        "Stoneware",
        [
            (0, 20, 20),
            (60, 180, 167),
            (120, 290, 282),
            (210, 600, 516),
            (240, 600, 594),
            (330, 980, 912),
            (390, 1220, 1186),
            (420, 1220, 1218),
            (480, 860, 940),
            (600, 400, 522),
        ]
        .map(|(minute, target, actual)| KilnSample {
            minute,
            target,
            actual: (minute <= 330).then_some(actual),
            phase: match minute {
                0..=209 => "Warm up",
                210..=239 => "Hold",
                240..=389 => "Fire",
                390..=419 => "Soak",
                _ => "Cool",
            }
            .into(),
        }),
    );
    kiln.select(5);
    kiln
}

pub fn knit() -> KnitGuide {
    let mut guide = KnitGuide::new(
        "Winter cowl",
        [
            "..#.....#...",
            ".###...###..",
            ".##..#.##..#",
            "##..####..##",
            ".##..#.##..#",
            ".###...###..",
            "..#.....#...",
        ]
        .map(|pattern| KnitRow {
            worked: 1,
            repeat: Some(6),
            contrast: pattern.chars().map(|c| c == '#').collect(),
        }),
    );
    guide.select(2);
    guide
}

pub fn word() -> DailyWord {
    DailyWord::new(
        "Italian",
        [
            ("il faro", "/ˈfa.ro/", "lighthouse", "Vedo il faro.", "Fri"),
            ("il mare", "/ˈma.re/", "sea", "Il mare è calmo.", "Thu"),
            ("la vela", "/ˈve.la/", "sail", "Alza la vela.", "Wed"),
            (
                "il porto",
                "/ˈpɔr.to/",
                "harbour",
                "Entriamo in porto.",
                "Tue",
            ),
            ("la nave", "/ˈna.ve/", "ship", "La nave arriva.", "Mon"),
        ]
        .map(|(word, sound, meaning, example, day)| StudyWord {
            word: word.into(),
            sound: sound.into(),
            day: day.into(),
            meaning: meaning.into(),
            example: example.into(),
            streak: 18,
        }),
    )
}

pub fn parking() -> ParkingSession {
    ParkingSession::new(
        "River garage",
        [ParkingSpot {
            bay: "B 24".into(),
            duration: 90,
            price: Some("$3.60".into()),
            plan: Some(ParkingPlan {
                bays: (0..8)
                    .flat_map(|i| {
                        [0.08, 0.68].map(move |y| Rect::new(0.06 + i as f32 * 0.11, y, 0.10, 0.24))
                    })
                    .collect(),
                stairs: Point::new(0.13, 0.51),
                route: vec![
                    Point::new(0.28, 0.51),
                    Point::new(0.77, 0.51),
                    Point::new(0.77, 0.20),
                ],
            }),
            until: "17:45".into(),
            minutes_left: 42,
            metres: 280,
            bearing: 58,
            landmark: "East stairs".into(),
        }],
    )
}

pub const SAMPLES: &[(&str, Make)] = &[
    ("swim-session", |s, v| {
        Box::new(swim().with_size(s).with_state(v))
    }),
    ("irrigation-plan", |s, v| {
        Box::new(garden().with_size(s).with_state(v))
    }),
    ("kiln-curve", |s, v| {
        Box::new(kiln().with_size(s).with_state(v))
    }),
    ("knit-guide", |s, v| {
        Box::new(knit().with_size(s).with_state(v))
    }),
    ("daily-word", |s, v| {
        Box::new(word().with_size(s).with_state(v))
    }),
    ("parking-session", |s, v| {
        Box::new(parking().with_size(s).with_state(v))
    }),
];
