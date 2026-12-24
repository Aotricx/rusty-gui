//! Puts a video or sound into a file the player of macOS takes.
//!
//! `cargo run --example rewrap -- film.mkv film.mov`
use rusty_gui::media::{self, Decoders, Plan};
use std::fs::File;

fn main() {
    let paths: Vec<String> = std::env::args().skip(1).collect();
    let [from, to] = &paths[..] else {
        eprintln!("usage: rewrap <file> <new file.mov>");
        std::process::exit(2);
    };
    if let Err(e) = run(from, to) {
        eprintln!("{from}: {e}");
        std::process::exit(1);
    }
}

fn run(from: &str, to: &str) -> Result<(), media::MediaError> {
    let can = Decoders::of_this_computer();
    let mut file = File::open(from)?;
    if media::plan(&mut file, can)? == Plan::AsIs {
        println!("{from}: plays as it is");
        return Ok(());
    }
    let done = media::rewrap(&mut file, &mut File::create_new(to)?, can, &|| false)?;
    println!("{from}: written to {to}");
    for codec in done.left_out {
        println!("without its {codec} track");
    }
    Ok(())
}
