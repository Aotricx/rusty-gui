//! Throughput benchmark for the terminal emulator. Run in release:
//! `cargo run --release --example terminal_bench`.
use rusty_gui::terminal::TerminalState;
use std::time::Instant;

fn run(name: &str, chunk: &[u8], repeat: usize, chunk_size: usize) {
    let mut term = TerminalState::new(120, 40);
    let mut data = Vec::with_capacity(chunk.len() * repeat);
    for _ in 0..repeat {
        data.extend_from_slice(chunk);
    }
    let start = Instant::now();
    for part in data.chunks(chunk_size) {
        term.feed_bytes(part);
    }
    let secs = start.elapsed().as_secs_f64();
    let mib = data.len() as f64 / (1024. * 1024.);
    println!(
        "{name:<28} {mib:>8.1} MiB in {secs:>6.3}s = {:>7.1} MiB/s (chunks of {chunk_size})",
        mib / secs
    );
    std::hint::black_box(term.line_text(0));
}

fn main() {
    let plain =
        b"The quick brown fox jumps over the lazy dog 0123456789 abcdefghijklmnopqrstuvwxyz\r\n";
    let sgr = "\x1b[1;32mok\x1b[0m \x1b[38;2;120;200;255mtruecolor\x1b[0m \x1b[48;5;236m bg \x1b[0m text text\r\n";
    let cjk = "日本語のテキスト 🙂 emoji ✨ wide cells ┌──┬──┐ │ a│ b │\r\n";
    let cursor = "\x1b[H\x1b[2K\x1b[1;5Hhello\x1b[10;20Hworld\x1b[K\x1b[3A\x1b[2C*";
    let scroll = "line of output that scrolls the region\r\n\x1b[3;30r\x1b[30;1H\n\x1b[r";
    for (name, bytes, repeat) in [
        ("plain ascii", plain.as_slice(), 200_000),
        ("sgr colours", sgr.as_bytes(), 200_000),
        ("cjk + emoji + boxes", cjk.as_bytes(), 100_000),
        ("cursor movement + erase", cursor.as_bytes(), 200_000),
        ("scroll regions", scroll.as_bytes(), 100_000),
    ] {
        run(name, bytes, repeat, 64 * 1024);
    }
    run("plain ascii, tiny reads", plain, 100_000, 16);
}
