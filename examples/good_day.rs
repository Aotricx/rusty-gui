//! An app for a day, made from the cards for daily life: mood and sleep, health, training, the
//! home and music. A set of squats that is ticked off is felt in the legs of the body, and a
//! night that is pulled longer is longer on the first page too.
//!
//! Run live, or one of its places:
//!   cargo run --release --example good_day
//!   cargo run --release --example good_day -- --widget training
//!
//! Or render an audited 2x picture headlessly:
//!   cargo run --example good_day -- --widget body --snapshot .private/evidence/body.png
//!
//! The cards draw the data that they are given. They do not measure and do not diagnose.
#[path = "gallery/day.rs"]
mod day;
#[path = "gallery/glance.rs"]
mod glance;
#[path = "gallery/sheet.rs"]
mod sheet;
#[allow(dead_code)]
#[path = "gallery/stage.rs"]
mod stage;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    // Without a name it opens at the first place.
    let one = std::env::args().any(|a| a == "--widget");
    let places = if one {
        &day::SAMPLES[..]
    } else {
        &day::APP[..]
    };
    sheet::run_wide("Good day", places, 1160)
}
