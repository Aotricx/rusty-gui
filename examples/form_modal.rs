//! A reusable dialog. An empty name leaves the form open.
#[path = "gallery/form_modal.rs"]
mod demo;
#[path = "common/responsive.rs"]
mod responsive;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    demo::main()
}
