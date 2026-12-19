//! Fixture for `tests/signals.rs`: installs the signal handlers, reports each signal it
//! receives on a reader thread and exits once it has seen `COUNT` of them (default 1).
//!
//! Usage: `signal_fixture [COUNT]`. Prints `IDLE` when a short timed wait found nothing,
//! `READY` once the handlers are installed, then `GOT <signal>` per signal.

use rusty_gui::platform::signals;
use std::time::Duration;

fn main() -> std::io::Result<()> {
    let count: usize = std::env::args()
        .nth(1)
        .and_then(|c| c.parse().ok())
        .unwrap_or(1);
    let signals = signals::install()?;
    if signals.recv_timeout(Duration::from_millis(100))?.is_none() {
        println!("IDLE");
    }
    println!("READY");
    let reader = std::thread::spawn(move || -> std::io::Result<()> {
        for _ in 0..count {
            println!("GOT {:?}", signals.recv()?);
        }
        Ok(())
    });
    reader
        .join()
        .map_err(|_| std::io::Error::other("reader thread panicked"))?
}
