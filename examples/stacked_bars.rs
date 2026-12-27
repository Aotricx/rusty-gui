//! A week's deliveries. Scrub or use the arrow keys to inspect each part.
mod widget_demo;
use rusty_gui::prelude::*;
fn main() -> Result<(), String> {
    widget_demo::show("Deliveries", 280, |_| {
        BarChart::grouped(
            ["Mon", "Tue", "Wed", "Thu", "Fri"],
            [
                ("Delivered", vec![8, 12, 14, 9, 10]),
                ("Failed", vec![2, 1, 3, 2, 0]),
            ],
        )
        .with_stacked(true)
        .with_label("Deliveries")
    })
}
