//! Live check of the native desktop services (tray, notifications, credential store).
//!
//! `cargo run --example desktop_services -- tray` puts a tray icon up for a few seconds,
//! sets and clears an unread badge, and prints every click. It touches the real desktop,
//! so it is never run by `cargo test`.

use rusty_gui::platform::dialogs::NativeMenuItem;
use rusty_gui::platform::events::channel_sink;
use rusty_gui::platform::tray::{Tray, TrayConfig, TrayEvent, TrayIcon};
use std::time::Duration;
#[cfg(target_os = "macos")]
use std::time::Instant;

/// A simple blue rounded-square logo.
fn logo() -> Result<TrayIcon, String> {
    let n = 64u32;
    let mut rgba = Vec::new();
    for y in 0..n {
        for x in 0..n {
            let (dx, dy) = (x.min(n - 1 - x) as f32, y.min(n - 1 - y) as f32);
            let inside = dx.min(dy) >= 3.0
                || (dx - 8.0).hypot(dy - 8.0) < 8.0
                || dx >= 8.0 && dy >= 3.0
                || dy >= 8.0 && dx >= 3.0;
            if inside {
                rgba.extend_from_slice(&[0x2a, 0x6f, 0xdb, 0xff]);
            } else {
                rgba.extend_from_slice(&[0, 0, 0, 0]);
            }
        }
    }
    TrayIcon::from_rgba(n, n, rgba).map_err(|e| e.to_string())
}

/// Runs the platform event loop for `secs` seconds so the OS can deliver callbacks.
fn pump(secs: f64) {
    #[cfg(target_os = "macos")]
    {
        #[link(name = "CoreFoundation", kind = "framework")]
        unsafe extern "C" {
            static kCFRunLoopDefaultMode: *const std::ffi::c_void;
            fn CFRunLoopRunInMode(mode: *const std::ffi::c_void, secs: f64, ret: u8) -> i32;
        }
        let end = Instant::now() + Duration::from_secs_f64(secs);
        while Instant::now() < end {
            // SAFETY: running the current thread's default run loop for a short slice.
            unsafe { CFRunLoopRunInMode(kCFRunLoopDefaultMode, 0.1, 0) };
        }
    }
    #[cfg(not(target_os = "macos"))]
    std::thread::sleep(Duration::from_secs_f64(secs));
}

fn tray_demo() -> Result<(), String> {
    let (sink, rx) = channel_sink::<TrayEvent>();
    let config = TrayConfig::new("com.example.rusty-gui-demo", "Rusty GUI demo", logo()?)
        .with_menu(vec![
            NativeMenuItem::action("open", "Open"),
            NativeMenuItem::Separator,
            NativeMenuItem::action("quit", "Quit"),
        ]);
    let tray = Tray::spawn(config, sink).map_err(|e| e.to_string())?;
    println!("tray up via {}", tray.backend_name());
    pump(1.5);
    tray.set_unread(3);
    println!("badge on (3 unread)");
    pump(6.0);
    tray.set_unread(0);
    println!("badge off");
    pump(1.5);
    while let Ok(ev) = rx.try_recv() {
        println!("event: {ev:?}");
    }
    drop(tray);
    pump(0.5);
    println!("tray removed");
    Ok(())
}

fn main() {
    let which = std::env::args().nth(1).unwrap_or_default();
    let result = match which.as_str() {
        "tray" => tray_demo(),
        _ => Err("usage: desktop_services tray".to_string()),
    };
    if let Err(e) = result {
        eprintln!("{e}");
        std::process::exit(1);
    }
}
