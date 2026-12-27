//! Queue time. Use --matrix for both themes and widths.
mod widget_demo;
use rusty_gui::prelude::*;
fn main() -> Result<(), String> {
    widget_demo::show("Queue time", 398, |_| {
        SeriesChart::box_plot(
            "Queue time (min)",
            [
                ("Morning", vec![2., 3., 5., 6., 7., 10., 12., 14., 22.]),
                ("Lunch", vec![6., 10., 12., 14., 17., 19., 21., 22., 28.]),
                ("Afternoon", vec![1., 3., 5., 5., 6., 8., 10., 11., 15.]),
                ("Evening", vec![3., 6., 8., 10., 12., 16., 18., 19., 26.]),
            ],
        )
    })
}
