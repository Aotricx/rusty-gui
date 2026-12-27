//! Run A day trip by default, or one panel with --widget weather.
//! Use --snapshot FILE with --light and/or --compact for audited pictures.
#[path = "gallery/scenes.rs"]
mod scenes;
#[path = "gallery/sheet.rs"]
mod sheet;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    if std::env::args().any(|arg| arg == "--widget") {
        sheet::run("Scenes", scenes::WIDGETS)
    } else {
        sheet::run("A day trip", scenes::SAMPLES)
    }
}
