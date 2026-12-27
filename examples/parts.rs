//! The parts whole apps are made of: a map, a pane to pull up, shelves, cards with pictures, times
//! to book, a basket, a card to pay with, words that follow a song, a house and a ticket.
//!
//! Run live, all of them or one:
//!   cargo run --release --example parts
//!   cargo run --release --example parts -- --widget map-view
//!
//! Or render audited 2x PNG snapshots headlessly:
//!   cargo run --example parts -- --snapshot .private/evidence/parts-dark.png
//!   cargo run --example parts -- --compact --light \
//!       --snapshot .private/evidence/parts-phone-light.png

#[path = "gallery/parts.rs"]
mod parts;
#[path = "gallery/sheet.rs"]
mod sheet;
#[path = "gallery/stage.rs"]
mod stage;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    sheet::run_wide("Parts of an app", &parts::SAMPLES, 760)
}
