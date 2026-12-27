//! Stock on hand. Use --matrix for both themes and widths.
mod widget_demo;
use rusty_gui::prelude::*;
fn main() -> Result<(), String> {
    widget_demo::show("Stock on hand", 464, |_| {
        SeriesChart::waterfall(
            "Stock on hand",
            350.,
            [
                ("Delivery", 280.),
                ("Orders", -145.),
                ("Returns", 70.),
                ("Dispatch", -340.),
                ("Restock", 245.),
            ],
        )
    })
}
