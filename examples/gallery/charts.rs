//! Named measurements with accessible tables.
use rusty_gui::{SeriesChart, Widget};
type Sample = (&'static str, fn() -> Box<dyn Widget>);
pub const SAMPLES: &[Sample] = &[
    ("goals", || {
        Box::new(
            SeriesChart::goals(
                "Funds raised",
                [
                    ("North", 92300., Some(85000.)),
                    ("Harbor", 63000., Some(90000.)),
                    ("Central", 108000., Some(100000.)),
                    ("East", 48000., Some(80000.)),
                    ("West", 78000., None),
                ],
            )
            .with_format(|v| format!("€{:.1}k", v / 1000.))
            .most_behind_first(),
        )
    }),
    ("funnel", || {
        Box::new(SeriesChart::funnel(
            "Workshop signups",
            [
                ("Viewed", 1250),
                ("Started", 875),
                ("Applied", 635),
                ("Confirmed", 490),
                ("Attended", 432),
            ],
        ))
    }),
    ("periods", || {
        Box::new(SeriesChart::periods(
            "Trail visits",
            ["Spring", "Summer"],
            [
                ("Mill", 475., 870.),
                ("Summit", 760., 385.),
                ("Birch", 590., 624.),
                ("Falls", 1060., 875.),
                ("Ridge", 345., 950.),
            ],
        ))
    }),
];
