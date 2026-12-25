//! Messages, a tour of a window, steps, a board of cards and two pictures to compare.
//!
//! Run live, all of them or one:
//!   cargo run --release --example guides
//!   cargo run --release --example guides -- --widget kanban-board
//!
//! Or render audited 2x PNG snapshots headlessly:
//!   cargo run --example guides -- --snapshot .private/evidence/guides-dark.png
//!   cargo run --example guides -- --compact --light \
//!       --snapshot .private/evidence/guides-phone-light.png

#[path = "gallery/guides.rs"]
mod guides;
#[path = "gallery/sheet.rs"]
mod sheet;
#[path = "gallery/stage.rs"]
mod stage;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    sheet::run("Guides", &guides::SAMPLES)
}
