//! A rolling number, a dial, a year of activity and a frame of light around work in progress.
//!
//! Run live, all of them or one:
//!   cargo run --release --example figures
//!   cargo run --release --example figures -- --widget gauge
//!
//! Or render audited 2x PNG snapshots headlessly:
//!   cargo run --example figures -- --snapshot .private/evidence/figures-dark.png
//!   cargo run --example figures -- --compact --light \
//!       --snapshot .private/evidence/figures-phone-light.png

#[path = "gallery/figures.rs"]
mod figures;
#[path = "gallery/sheet.rs"]
mod sheet;
#[path = "gallery/stage.rs"]
mod stage;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    sheet::run("Figures", &figures::SAMPLES)
}
