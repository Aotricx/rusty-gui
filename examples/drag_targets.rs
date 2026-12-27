//! Drag the drawings into Studio and hold to see the folders inside.
#[path = "gallery/drag_targets.rs"]
mod drag_targets;
#[path = "gallery/sheet.rs"]
mod sheet;
fn main() -> Result<(), Box<dyn std::error::Error>> {
    sheet::run("Filing", &[("drag-targets", drag_targets::sample)])
}
