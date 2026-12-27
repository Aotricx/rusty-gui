//! Named measurements with accessible tables.
#[path = "loan_report.rs"]
mod loan_report;
use rusty_gui::{SeriesChart, Widget, clipboard::SystemClipboard};
type Sample = (&'static str, fn() -> Box<dyn Widget>);
pub const SAMPLES: &[Sample] = &[
    ("loan-report", || {
        Box::new(loan_report::new(SystemClipboard::new()))
    }),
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
    ("trends", || {
        Box::new(
            SeriesChart::trends(
                "Hourly arrivals",
                [
                    (
                        "North",
                        vec![8., 12., 14., 7., 5., 13., 18., 22., 19., 13., 24., 31.],
                    ),
                    (
                        "South",
                        vec![12., 10., 4., 6., 13., 17., 21., 28., 25., 17., 14., 10.],
                    ),
                    (
                        "East",
                        vec![6., 12., 15., 12., 11., 20., 27., 28., 19., 10., 6., 14.],
                    ),
                    (
                        "West",
                        vec![23., 20., 17., 21., 16., 13., 12., 17., 16., 15., 13., 9.],
                    ),
                ],
            )
            .with_legend()
            .with_positions([
                "6 AM", "7 AM", "8 AM", "9 AM", "10 AM", "11 AM", "Noon", "1 PM", "2 PM", "3 PM",
                "4 PM", "5 PM",
            ]),
        )
    }),
    ("flows", || {
        Box::new(SeriesChart::flows(
            "Morning transfers",
            [
                ("River", "Market", 360.),
                ("River", "Park", 125.),
                ("Hill", "Market", 75.),
                ("Hill", "Park", 240.),
                ("Hill", "Port", 145.),
            ],
        ))
    }),
    ("box-plot", || {
        Box::new(SeriesChart::box_plot(
            "Queue time (min)",
            [
                ("Morning", vec![2., 3., 5., 6., 7., 10., 12., 14., 22.]),
                ("Lunch", vec![6., 10., 12., 14., 17., 19., 21., 22., 28.]),
                ("Afternoon", vec![1., 3., 5., 5., 6., 8., 10., 11., 15.]),
                ("Evening", vec![3., 6., 8., 10., 12., 16., 18., 19., 26.]),
            ],
        ))
    }),
    ("waterfall", || {
        Box::new(SeriesChart::waterfall(
            "Stock on hand",
            350.,
            [
                ("Delivery", 280.),
                ("Orders", -145.),
                ("Returns", 70.),
                ("Dispatch", -340.),
                ("Restock", 245.),
            ],
        ))
    }),
];
