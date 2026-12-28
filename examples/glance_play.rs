//! Games and nights out on a single scrolling page.
#[path = "gallery/glance.rs"]
mod glance;
#[path = "gallery/sheet.rs"]
mod sheet;
fn main() -> Result<(), Box<dyn std::error::Error>> {
    sheet::run_wide("Play", &glance::boards(glance::play::SAMPLES), 748)
}
