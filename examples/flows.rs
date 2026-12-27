//! Morning transfers. Use --matrix for both themes and widths.
mod widget_demo;
use rusty_gui::prelude::*;
fn main() -> Result<(), String> {
    widget_demo::show("Morning transfers", 590, |_| {
        SeriesChart::flows(
            "Morning transfers",
            [
                ("River", "Market", 360.),
                ("River", "Park", 125.),
                ("Hill", "Market", 75.),
                ("Hill", "Park", 240.),
                ("Hill", "Port", 145.),
            ],
        )
    })
}
