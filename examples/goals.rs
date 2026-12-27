//! Funds raised. Use --matrix for both themes and widths.
mod widget_demo;
use rusty_gui::prelude::*;
fn main() -> Result<(), String> {
    let state = std::env::args().find_map(|arg| match arg.as_str() {
        "--loading" => Some(SeriesState::Loading),
        "--empty" => Some(SeriesState::Empty("Try a wider date range.".into())),
        "--failed" => Some(SeriesState::Failed("Reconnect and try again.".into())),
        _ => None,
    });
    let height = if state.is_some() { 244 } else { 464 };
    widget_demo::show("Funds raised", height, |_| {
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
        .with_state(state.clone().unwrap_or_default())
    })
}
