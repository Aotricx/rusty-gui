use rusty_gui::SimpleDate;
pub fn date() -> SimpleDate {
    SimpleDate::new(2026, 4, 1).unwrap()
}
mod input;
pub use input::*;
