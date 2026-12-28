//! Little worlds in three sizes. Run with --widget NAME or --snapshot FILE.
#[path = "gallery/glance.rs"]
mod glance;
#[path = "gallery/sheet.rs"]
mod sheet;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    sheet::run_wide(
        "Little worlds",
        &glance::boards(glance::worlds::SAMPLES),
        748,
    )
}
