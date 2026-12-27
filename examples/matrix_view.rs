//! A virtual sheet and a separate, wrapping record reader.
#[path = "gallery/matrix_view.rs"]
mod demo;
#[path = "common/responsive.rs"]
mod responsive;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    demo::main()
}
