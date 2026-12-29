use super::Make;
use rusty_gui::prelude::*;
pub const SAMPLES: &[(&str, Make)] = &[
    ("parcel", |size, state| {
        Box::new(
            ParcelRoute::new(ParcelScan {
                stops: ["West End", "Grove", "Riverside", "Hill", "Market"]
                    .map(String::from)
                    .into(),
                position: 2.45,
                time: "3:40 PM".into(),
                stage: ParcelStage::Transit,
            })
            .with_size(size)
            .with_state(state),
        )
    }),
    ("tide", |size, state| {
        Box::new(
            TideSurf::new(SurfReport {
                tide_m: vec![
                    0.7, 1.1, 1.7, 2.1, 2.2, 1.9, 1.3, 0.7, 0.4, 0.3, 0.5, 1., 1.6,
                ],
                now: 0.46,
                waves_m: 1.4,
                period_s: 11,
                wind: "NW 9 kn".into(),
                start_hour: 6,
                hours: 12,
                best: 2.0..4.0,
            })
            .with_size(size)
            .with_state(state),
        )
    }),
    ("golf", |size, state| {
        Box::new(
            GolfApproach::new(HoleReport {
                hole: 7,
                par: 4,
                yards: [94, 108, 123],
                wind: "NW 8 mph".into(),
                wind_from: 315.,
                shots: vec![(0.26, 0.42), (0.54, 0.55)],
            })
            .with_size(size)
            .with_state(state),
        )
    }),
    ("greenhouse", |size, state| {
        Box::new(
            Greenhouse::new(GreenhouseReport {
                celsius: 24.6,
                humidity: 67,
                soil: 39,
                lux: 14500,
                vents: 70,
            })
            .with_size(size)
            .with_state(state),
        )
    }),
    ("scale", |size, state| {
        Box::new(
            KitchenScale::new(ScaleReading::new(
                168.,
                vec![
                    ("Flour".into(), 250.),
                    ("Milk".into(), 140.),
                    ("Honey".into(), 20.),
                ],
                0,
            ))
            .with_size(size)
            .with_state(state),
        )
    }),
    ("farm", |size, state| {
        Box::new(
            PrinterFarm::new(vec![
                PrintJob::new("North", 120)
                    .with_stage(PrintStage::Printing)
                    .with_layer(97)
                    .with_color(0)
                    .with_left(18),
                PrintJob::new("East", 150)
                    .with_stage(PrintStage::Fault("Refill".into()))
                    .with_shape(PrintShape::Pawn)
                    .with_layer(65)
                    .with_color(1),
                PrintJob::new("West", 80)
                    .with_stage(PrintStage::Printing)
                    .with_layer(64)
                    .with_shape(PrintShape::Bowl)
                    .with_color(2)
                    .with_left(9),
            ])
            .with_size(size)
            .with_state(state),
        )
    }),
    ("kite", |size, state| {
        Box::new(
            KiteWind::new(WindReport {
                from: 315.,
                knots: 14.,
                gust: 19.,
                range: 10.0..=22.0,
            })
            .with_size(size)
            .with_state(state),
        )
    }),
    ("game", |size, state| {
        Box::new(
            ChessGame::new(GameReport::new(
                ChessClock::new(["White", "Black"], std::time::Duration::from_secs(300))
                    .with_position(
                        "r2q1rk1/pp3ppp/2pb1n2/3p4/3P4/2NB1N2/PP3PPP/R2Q1RK1 w",
                        Some("e7d6"),
                    )
                    .with_running(true)
                    .with_left(
                        std::time::Duration::from_secs(208),
                        std::time::Duration::from_secs(177),
                    ),
                0.7,
            ))
            .with_size(size)
            .with_state(state),
        )
    }),
];
