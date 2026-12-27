//! Trail visits. Use --matrix for both themes and widths.
mod widget_demo;
use rusty_gui::prelude::*;
fn main() -> Result<(), String> {
    widget_demo::show("Trail visits", 464, |_| {
        SeriesChart::periods(
            "Trail visits",
            ["Spring", "Summer"],
            [
                ("Mill", 475., 870.),
                ("Summit", 760., 385.),
                ("Birch", 590., 624.),
                ("Falls", 1060., 875.),
                ("Ridge", 345., 950.),
            ],
        )
    })
}
