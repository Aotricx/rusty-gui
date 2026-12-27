//! Orders packed. Use --matrix for both themes and widths.
mod widget_demo;
use rusty_gui::prelude::*;
fn main() -> Result<(), String> {
    widget_demo::show("Orders packed", 464, |_| {
        BarChart::bullet(
            "Orders packed",
            [
                ("North", 92., 85.),
                ("Harbor", 63., 90.),
                ("Central", 108., 100.),
                ("East", 48., 80.),
                ("West", 78., 95.),
            ],
        )
    })
}
