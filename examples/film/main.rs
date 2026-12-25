//! Films about Rusty GUI, drawn by Rusty GUI: real widgets under a camera, with sound made here.
//!
//! `scripts/film/README.md` says how to make one. In short:
//!   cargo run --release --example film -- friends --look 4x5 --still 2.5 --out still.png
//!   cargo run --release --example film -- friends --look 16x9 --strip 0.5 --out strip.png
//!   cargo run --release --example film -- friends --look 4x5 --out film.mp4
mod episodes;
mod kit;
mod make;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    make::run()
}
