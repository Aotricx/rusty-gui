//! Pair system appearances and mark favorites independently of selection.
#[path = "gallery/theme_tile.rs"]
mod demo;
#[path = "common/responsive.rs"]
mod responsive;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    demo::main()
}
