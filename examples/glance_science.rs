//! A laboratory in one scrollable column. Use --widget crane to isolate a model.
#[path = "gallery/glance.rs"]
mod glance;
#[path = "gallery/sheet.rs"]
mod sheet;
fn main() -> Result<(), Box<dyn std::error::Error>> {
    sheet::run_wide(
        "Science and machines",
        &glance::boards(glance::science::SAMPLES),
        748,
    )
}
