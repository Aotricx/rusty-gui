//! Live reports in one scrollable column. Use --widget parcel to see one report.
#[path = "gallery/glance.rs"]
mod glance;
#[path = "gallery/sheet.rs"]
mod sheet;
fn main() -> Result<(), Box<dyn std::error::Error>> {
    sheet::run_wide(
        "Live reports",
        &glance::boards(glance::updates::SAMPLES),
        748,
    )
}
