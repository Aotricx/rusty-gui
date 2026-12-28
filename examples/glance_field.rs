//! Field notes in three sizes. Run with --widget NAME or --snapshot FILE.
#[path = "gallery/glance.rs"]
mod glance;
#[path = "gallery/sheet.rs"]
mod sheet;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    sheet::run_wide("Field notes", &glance::boards(glance::field::SAMPLES), 748)
}
