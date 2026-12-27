//! Tools for making things: a film timeline, a mixing desk, a piano roll, a photo stage, color
//! wheels, a drawing pad, a flow of nodes, curves, a sticker maker and a potter's wheel.
//!
//! Run live, all of them or one:
//!   cargo run --release --example craft
//!   cargo run --release --example craft -- --widget pottery-wheel
//!
//! Or render audited 2x PNG snapshots headlessly:
//!   cargo run --example craft -- --snapshot .private/evidence/craft-dark.png
//!   cargo run --example craft -- --compact --light \
//!       --snapshot .private/evidence/craft-phone-light.png

#[path = "gallery/craft.rs"]
mod craft;
#[path = "gallery/sheet.rs"]
mod sheet;
#[path = "gallery/stage.rs"]
mod stage;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    // The film studio has room for everything at once on a desktop.
    let film = std::env::args().any(|a| a.starts_with("film-"));
    let wide = if film { 1160 } else { 760 };
    sheet::run_wide("Creative tools", &craft::SAMPLES, wide)
}
