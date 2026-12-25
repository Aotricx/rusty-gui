//! Hebrew, Arabic, Persian and Urdu in text, fields, Markdown, chat, code and a terminal.
//!
//! Run live, all of them or one:
//!   cargo run --release --example right_to_left
//!   cargo run --release --example right_to_left -- --widget fields
//!
//! Or render audited 2x PNG snapshots headlessly:
//!   cargo run --example right_to_left -- --snapshot .private/evidence/right-to-left-dark.png
//!   cargo run --example right_to_left -- --compact --light \
//!       --snapshot .private/evidence/right-to-left-phone-light.png

#[path = "gallery/languages.rs"]
mod languages;
#[path = "gallery/sheet.rs"]
mod sheet;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    sheet::run("Right to left", &languages::SAMPLES)
}
