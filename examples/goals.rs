//! Funds raised. Use --matrix for both themes and widths.
mod widget_demo;
use rusty_gui::prelude::*;
fn main() -> Result<(), String> {
    widget_demo::show("Funds raised", 464, |_| {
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
        .most_behind_first()
    })
}
