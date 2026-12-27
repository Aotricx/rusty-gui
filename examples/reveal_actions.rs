//! Confirm a request, then hover or Tab into the row to reveal the commands again.
#[path = "gallery/reveal_actions.rs"]
mod reveal_actions;
#[path = "gallery/sheet.rs"]
mod sheet;
#[path = "gallery/stage.rs"]
mod stage;
fn main() -> Result<(), Box<dyn std::error::Error>> {
    sheet::run(
        "Row commands",
        &[("reveal-actions", reveal_actions::sample)],
    )
}
