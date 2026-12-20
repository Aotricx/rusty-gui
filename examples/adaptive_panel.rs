//! Interactive adaptive panel sample with --light and --snapshot FILE options.
#[path = "gallery.rs"]
pub mod gallery;
fn main() -> Result<(), Box<dyn std::error::Error>> {
    gallery::run("composers")
}
