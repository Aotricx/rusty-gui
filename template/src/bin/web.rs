//! `cargo run --bin web -- --serve` builds the app for browsers and shows it on this computer.
fn main() -> Result<(), String> {
    rusty_gui::platform::web::main(env!("CARGO_MANIFEST_DIR"), "Tasks")
}
