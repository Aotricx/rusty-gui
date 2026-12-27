//! A details pane to the side (try --width 860) or below a document on a phone.
#[path = "gallery/pane_grid.rs"]
mod pane_grid;
#[path = "gallery/sheet.rs"]
mod sheet;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    sheet::run("Split panes", &[("pane-grid", pane_grid::sample)])
}
