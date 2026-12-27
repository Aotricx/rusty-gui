//! Tags, a one-time code, numbers, stars, a price range, a place on a trail, a lever, a span of days and commands around the pointer.
//!
//! Run live, all of them or one:
//!   cargo run --release --example fields
//!   cargo run --release --example fields -- --widget date-range-picker
//!
//! Or render audited 2x PNG snapshots headlessly:
//!   cargo run --example fields -- --snapshot .private/evidence/fields-dark.png
//!   cargo run --example fields -- --compact --light \
//!       --snapshot .private/evidence/fields-phone-light.png

#[path = "gallery/fields.rs"]
mod fields;
#[path = "gallery/sheet.rs"]
mod sheet;
#[path = "gallery/stage.rs"]
mod stage;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    sheet::run("Fields", &fields::SAMPLES)
}
