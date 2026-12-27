//! Drag to reorder, or focus a place and use Alt with an arrow.
#[path = "gallery/nav_strip.rs"]
mod nav_strip;
#[path = "gallery/sheet.rs"]
mod sheet;
#[path = "gallery/stage.rs"]
mod stage;
fn main() -> Result<(), Box<dyn std::error::Error>> {
    sheet::run("Destinations", &[("nav-strip", nav_strip::sample)])
}
