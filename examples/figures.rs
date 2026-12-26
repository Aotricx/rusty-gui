//! A rolling number, bars with names, a dial, a year of activity and a frame of light around work in progress.
//!
//! Run live, all of them or one:
//!   cargo run --release --example figures
//!   cargo run --release --example figures -- --widget gauge
//!
//! Or render audited 2x PNG snapshots headlessly:
//!   cargo run --example figures -- --snapshot .private/evidence/figures-dark.png
//!   cargo run --example figures -- --compact --light \
//!       --snapshot .private/evidence/figures-phone-light.png
//!
//! `--measure` prints how long a frame of each animated widget takes to paint.
use rusty_gui::{AnimatedNumber, GlowFrame, NumberSize, prelude::*};

#[path = "gallery/figures.rs"]
mod figures;
#[path = "gallery/sheet.rs"]
mod sheet;
#[path = "gallery/stage.rs"]
mod stage;

/// How long a frame of each takes.
fn measure() {
    let number = AnimatedNumber::new(48_209.5)
        .with_decimals(2)
        .with_size(NumberSize::Hero);
    sheet::time("number 8 digits", number, 420, 80, |n, ms| {
        n.set_value(48_209.5 + f64::from(ms) * 97.);
    });
    let card = Card::new()
        .with_title("Quarterly report")
        .with_subtitle("Reading 42 pages");
    let glow = GlowFrame::new(card).with_active(true);
    sheet::time("glow frame 420 x 90", glow, 420, 90, |_, _| {});
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    if std::env::args().any(|a| a == "--measure") {
        measure();
        return Ok(());
    }
    sheet::run("Figures", &figures::SAMPLES)
}
