//! Prints what the system services see on this machine: metrics, idle time, permission
//! status and keep-awake. Read-only (it holds a keep-awake for the duration of the run).
use rusty_gui::platform::metrics::Sampler;
use rusty_gui::platform::permissions::{self, Permission};
use rusty_gui::platform::{idle, power::KeepAwake};
use std::time::Duration;

fn main() {
    let mut sampler = Sampler::new();
    sampler.machine();
    std::thread::sleep(Duration::from_millis(1000));
    let machine = sampler.machine();
    println!("{machine:#?}");
    let mut top = sampler.processes();
    std::thread::sleep(Duration::from_millis(500));
    top = sampler
        .processes()
        .into_iter()
        .chain(top.drain(..0))
        .collect();
    top.sort_by(|a, b| {
        b.cpu_percent
            .partial_cmp(&a.cpu_percent)
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    for p in top.iter().take(5) {
        println!(
            "pid {} {:?} cpu {:?} rss {:?}",
            p.pid, p.name, p.cpu_percent, p.rss_bytes
        );
    }
    println!("processes: {}", top.len());
    println!("idle: {:?}", idle::idle_time());
    for p in [
        Permission::ScreenRecording,
        Permission::Accessibility,
        Permission::Microphone,
        Permission::FullDiskAccess,
    ] {
        println!(
            "{p}: {:?} ({:?})",
            permissions::status(&p),
            permissions::settings_url(&p)
        );
    }
    match KeepAwake::acquire("Rusty GUI system_services example") {
        Ok(hold) => println!("keep-awake held via {:?}", hold.mechanism()),
        Err(e) => println!("keep-awake: {e}"),
    }
}
