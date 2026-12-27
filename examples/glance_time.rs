//! Cards about time and money, each in three sizes and once with an old reading.
//!
//! Run live, all of them or one with `--widget NAME`. `--snapshot FILE` with `--light`,
//! `--compact`, `--width N` and `--at MS` renders an audited 2x picture.
#[path = "gallery/glance.rs"]
mod glance;
#[path = "gallery/sheet.rs"]
mod sheet;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    // The board and a margin on both sides.
    let all = [glance::time::SAMPLES, glance::time::MOMENTS].concat();
    let one = std::env::args().any(|a| a == "--widget");
    let boards = glance::boards(if one { &all } else { glance::time::SAMPLES });
    sheet::run_wide("Glance", &boards, 748)
}
