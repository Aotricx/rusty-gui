//! A virtualized file grid. Pass --list, --compact, --light or --snapshot PATH.
#[path = "gallery/file_collection.rs"]
mod demo;
#[path = "common/responsive.rs"]
mod responsive;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    demo::main()
}
