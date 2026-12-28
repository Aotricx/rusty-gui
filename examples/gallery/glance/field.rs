//! Six everyday subjects. All sample readings live here.
use super::Make;
use rusty_gui::prelude::*;

pub fn swim() -> SwimSession {
    SwimSession::new(
        "Morning swim",
        [
            ("Freestyle", 16, 28, 17),
            ("Backstroke", 8, 34, 20),
            ("Butterfly", 4, 32, 13),
            ("Cool down", 6, 45, 19),
        ]
        .map(|(stroke, lengths, split_seconds, strokes)| SwimSet {
            lane: 4,
            stroke: stroke.into(),
            lengths,
            pool_metres: 25,
            split_seconds,
            strokes,
        }),
    )
}

pub fn garden() -> IrrigationPlan {
    IrrigationPlan::new(
        "Kitchen garden",
        [
            ("Herbs", "06:20", 12, 8),
            ("Tomatoes", "06:32", 20, 0),
            ("Beans", "06:52", 8, 0),
        ]
        .map(|(zone, start, minutes, elapsed)| WateringZone {
            zone: zone.into(),
            start: start.into(),
            minutes,
            elapsed,
        }),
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
            actual,
        }),
    );
    kiln.select(5);
    kiln
}

pub fn knit() -> KnitGuide {
    let mut guide = KnitGuide::new(
        "Winter cowl",
        [
            "...#...#...",
            "..###.###..",
            ".##.###.##.",
            "##...#...##",
            ".##.###.##.",
            "..###.###..",
            "...#...#...",
        ]
        .map(|pattern| KnitRow {
            contrast: pattern.chars().map(|c| c == '#').collect(),
        }),
    );
    guide.select(2);
    guide
}

pub fn word() -> DailyWord {
    DailyWord::new(
        "Italian",
        [StudyWord {
            word: "il faro".into(),
            meaning: "lighthouse".into(),
            example: "Vedo il faro.".into(),
            streak: 18,
        }],
    )
}

pub fn parking() -> ParkingSession {
    ParkingSession::new(
        "River garage",
        [ParkingSpot {
            bay: "B 24".into(),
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
