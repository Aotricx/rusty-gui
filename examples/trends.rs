//! Hourly arrivals. Use --matrix for both themes and widths.
mod widget_demo;
use rusty_gui::prelude::*;
fn main() -> Result<(), String> {
    widget_demo::show("Hourly arrivals", 398, |_| {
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
        ])
    })
}
