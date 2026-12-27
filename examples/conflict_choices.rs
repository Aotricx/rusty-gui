//! Review edits to a shared document and retrieve the result without saving.
#[path = "gallery/conflict_choices.rs"]
mod demo;
#[path = "common/responsive.rs"]
mod responsive;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    demo::main()
}
