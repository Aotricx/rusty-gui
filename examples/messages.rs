//! Conversation controls. Use --widget NAME, --snapshot FILE, --compact or --light.
#[path = "gallery/messages.rs"]
mod messages;
#[path = "gallery/sheet.rs"]
mod sheet;
fn main() -> Result<(), Box<dyn std::error::Error>> {
    sheet::run("Messages", messages::SAMPLES)
}
