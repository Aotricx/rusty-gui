//! Run a single panel with --widget weather or all panels in a scrolling window.
//! Use --snapshot FILE with --light and/or --compact for audited pictures.
#[path = "gallery/scenes.rs"]
mod scenes;
#[path = "gallery/sheet.rs"]
mod sheet;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    sheet::run("Scenes", scenes::SAMPLES)
}
