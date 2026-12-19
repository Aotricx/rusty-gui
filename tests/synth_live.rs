//! Live macOS checks that leave the desktop as they found it: a pointer move onto the
//! current position and a clipboard round trip that restores the owner's text.
#![cfg(target_os = "macos")]
use rusty_gui::clipboard::{Clipboard, SystemClipboard};
use rusty_gui::platform::synth::{SystemInput, accessibility_trusted};
use std::ffi::c_void;

#[repr(C)]
struct CgPoint {
    x: f64,
    y: f64,
}

#[link(name = "CoreGraphics", kind = "framework")]
unsafe extern "C" {
    fn CGEventCreate(source: *mut c_void) -> *mut c_void;
    fn CGEventGetLocation(event: *mut c_void) -> CgPoint;
    fn CFRelease(object: *mut c_void);
}

fn pointer() -> (f64, f64) {
    unsafe {
        let event = CGEventCreate(std::ptr::null_mut());
        let at = CGEventGetLocation(event);
        CFRelease(event);
        (at.x, at.y)
    }
}

#[test]
fn pointer_moves_onto_its_own_position_and_clipboard_round_trips() {
    let mut clipboard = SystemClipboard::new();
    let saved = clipboard.read_text().unwrap();
    clipboard.write_text("rusty-gui synth live ✓").unwrap();
    assert_eq!(
        clipboard.read_text().unwrap().as_deref(),
        Some("rusty-gui synth live ✓")
    );
    match saved {
        Some(text) => clipboard.write_text(&text).unwrap(),
        None => clipboard.write_text("").unwrap(),
    }

    let trusted = accessibility_trusted();
    eprintln!("AXIsProcessTrusted = {trusted}");
    let Ok(mut input) = SystemInput::system() else {
        assert!(!trusted, "trusted but could not connect");
        return;
    };
    let (x, y) = pointer();
    input
        .move_to(rusty_gui::Point::new(x as f32, y as f32))
        .unwrap();
    std::thread::sleep(std::time::Duration::from_millis(50));
    let (nx, ny) = pointer();
    assert!(
        (nx - x).abs() < 1.0 && (ny - y).abs() < 1.0,
        "{x},{y} -> {nx},{ny}"
    );
    input.scroll(0, 0).unwrap();
}
