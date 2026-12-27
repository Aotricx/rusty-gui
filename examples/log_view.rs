//! Follow a stream, then inspect or request a copy of one full record.
#[path = "gallery/log_view.rs"]
mod demo;
#[path = "common/responsive.rs"]
mod responsive;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    demo::main()
}
