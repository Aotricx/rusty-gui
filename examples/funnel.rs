//! Workshop signups. Use --matrix for both themes and widths.
mod widget_demo;
use rusty_gui::prelude::*;
fn main() -> Result<(), String> {
    widget_demo::show("Workshop signups", 464, |_| {
        SeriesChart::funnel(
            "Workshop signups",
            [
                ("Viewed", 1250),
                ("Started", 875),
                ("Applied", 635),
                ("Confirmed", 490),
                ("Attended", 432),
            ],
        )
    })
}
