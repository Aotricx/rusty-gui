//! Native window translation tests, including Win32 text input on non-Windows hosts.

#[allow(unused_imports)] // the files below name these from the root of their crate
use rusty_gui::{Key, Modifiers, input};
#[cfg(not(any(target_os = "linux", target_os = "windows")))]
use rusty_gui::{MouseButton, Pixmap, Point, Size};

#[cfg(target_os = "linux")]
use rusty_gui::platform::linux;
#[cfg(not(any(target_os = "linux", target_os = "windows")))]
#[path = "../src/platform/linux.rs"]
mod linux;
#[cfg(target_os = "windows")]
use rusty_gui::platform::windows;
#[cfg(not(target_os = "windows"))]
#[path = "../src/platform/windows.rs"]
mod windows;

#[test]
fn swaps_complete_pixels_only_and_preserves_alpha() {
    #[cfg(not(target_os = "windows"))]
    use linux::rgba_to_bgra;
    #[cfg(target_os = "windows")]
    use windows::rgba_to_bgra;
    let src = [1, 2, 3, 0, 4, 5, 6, 255, 7, 8, 9];
    let mut dst = [42; 12];
    rgba_to_bgra(&src, &mut dst);
    assert_eq!(dst, [3, 2, 1, 0, 6, 5, 4, 255, 42, 42, 42, 42]);
    let mut short = [42; 7];
    rgba_to_bgra(&src, &mut short);
    assert_eq!(short, [3, 2, 1, 0, 42, 42, 42]);
    rgba_to_bgra(&[], &mut short);
    assert_eq!(short[0], 3);
}

#[cfg(not(target_os = "windows"))]
#[test]
fn x11_keys_and_modifiers() {
    use linux::{translate_keysym, translate_modifiers};
    use rusty_gui::Modifiers;
    for (symbol, key) in [
        (0xff08, Key::Backspace),
        (0xffff, Key::Delete),
        (0xff0d, Key::Enter),
        (0xff8d, Key::Enter),
        (0xff1b, Key::Escape),
        (0xff09, Key::Tab),
        (0xfe20, Key::Tab),
        (0xff50, Key::Home),
        (0xff57, Key::End),
        (0xff55, Key::PageUp),
        (0xff56, Key::PageDown),
        (0xff51, Key::ArrowLeft),
        (0xff52, Key::ArrowUp),
        (0xff53, Key::ArrowRight),
        (0xff54, Key::ArrowDown),
        (0xffbe, Key::Character('\u{f704}')),
        (0xffc9, Key::Character('\u{f70f}')),
        (0xff63, Key::Character('\u{f727}')),
        (0xe9, Key::Character('é')),
        (0x0101f642, Key::Character('🙂')),
        (0x0100d800, Key::Unknown),
        (0xffe1, Key::Unknown),
        (0, Key::Unknown),
    ] {
        assert_eq!(translate_keysym(symbol), key);
    }
    let cyrillic = |symbol| (symbol == 0x6d3).then_some('с');
    let held = |ctrl, shift| Modifiers {
        ctrl,
        shift,
        ..Modifiers::default()
    };
    // The key with C on it (code 54) on a US and a Russian layout, and Caps Lock.
    for (symbol, code, modifiers, key) in [
        (0x43, 54, held(true, false), Key::Character('c')),
        (0x43, 54, held(false, true), Key::Character('C')),
        (0x6d3, 54, held(false, false), Key::Character('с')),
        (0x6d3, 54, held(true, false), Key::Character('c')),
        (0xffc2, 71, held(false, false), Key::Character('\u{f708}')),
        (0xffe1, 50, held(true, true), Key::Unknown),
    ] {
        assert_eq!(linux::x11_key(symbol, code, modifiers, cyrillic), key);
    }
    for c in b' '..=b'~' {
        assert_eq!(translate_keysym(c.into()), Key::Character(c as char));
    }
    for state in 0..=0x1ff {
        assert_eq!(
            translate_modifiers(state),
            Modifiers {
                shift: state & 1 != 0,
                ctrl: state & 4 != 0,
                alt: state & 8 != 0,
                meta: state & 64 != 0,
            }
        );
    }
}

#[cfg(not(target_os = "windows"))]
#[test]
fn clicks_require_same_button_nearby_and_recent_even_across_timestamp_wrap() {
    use linux::detect_multiclick;
    use rusty_gui::{
        MouseButton::{Left, Right},
        Point,
    };
    let mut last = None;
    let p = Point::new(10., 20.);
    assert_eq!(detect_multiclick(&mut last, u32::MAX - 30, p, Left), 1);
    assert_eq!(detect_multiclick(&mut last, 20, p, Left), 2);
    assert_eq!(
        detect_multiclick(&mut last, 100, Point::new(11., 21.), Left),
        3
    );
    assert_eq!(detect_multiclick(&mut last, 150, p, Right), 1);
    assert_eq!(detect_multiclick(&mut last, 190, Point::ZERO, Right), 1);
    assert_eq!(detect_multiclick(&mut last, 900, Point::ZERO, Right), 1);
}

#[test]
fn win32_virtual_keys_are_logical_keys() {
    for (vk, key) in [
        (8, Key::Backspace),
        (9, Key::Tab),
        (13, Key::Enter),
        (27, Key::Escape),
        (32, Key::Character(' ')),
        (33, Key::PageUp),
        (34, Key::PageDown),
        (35, Key::End),
        (36, Key::Home),
        (37, Key::ArrowLeft),
        (38, Key::ArrowUp),
        (39, Key::ArrowRight),
        (40, Key::ArrowDown),
        (46, Key::Delete),
        (65, Key::Character('a')),
        (90, Key::Character('z')),
        (55, Key::Character('7')),
        (0x70, Key::function(1)),
        (0x7b, Key::function(12)),
        (0x87, Key::function(24)),
        (0x2d, Key::INSERT),
        (0x5d, Key::MENU),
        (0x88, Key::Unknown),
    ] {
        assert_eq!(windows::translate_virtual_key(vk), key);
    }
}

#[test]
fn wm_char_commits_whole_scalars_and_recovers_from_broken_pairs() {
    let mut text = windows::Utf16Input::default();
    assert_eq!(text.push(0xd83d), None);
    assert_eq!(text.push(0xde42), Some('🙂'));
    assert_eq!(text.push(0xde42), None);
    assert_eq!(text.push(0xd800), None);
    assert_eq!(text.push(0xe9), Some('é'));
    assert_eq!(text.push(0xd800), None);
    assert_eq!(text.push(0xd83d), None);
    assert_eq!(text.push(0xde42), Some('🙂'));
}

#[cfg(target_os = "linux")]
#[test]
fn headless_x11_explains_the_fallback() {
    use rusty_gui::{TextBox, Theme, WindowConfig, run_window};
    // Isolate DISPLAY from other tests without mutating process-wide environment.
    if std::env::var_os("DISPLAY").is_some() {
        let status = std::process::Command::new(std::env::current_exe().unwrap_or_default())
            .args(["--exact", "headless_x11_explains_the_fallback"])
            .env_remove("DISPLAY")
            .status();
        assert!(status.is_ok_and(|s| s.success()));
        return;
    }
    let config = WindowConfig::desktop("Example", 320, 200, Theme::default_dark());
    let result = run_window(config, TextBox::new());
    assert!(
        matches!(&result, Err(e) if e.contains("X11 display") && e.contains("XWayland")),
        "{result:?}"
    );
}

#[cfg(not(target_os = "windows"))]
#[test]
fn x11_keypad_keysyms_are_flagged() {
    use linux::is_keypad_keysym;
    // KP_Space, KP_Enter, KP_Home..KP_Delete, KP_Multiply..KP_9 and KP_Equal.
    for symbol in [
        0xff80, 0xff8d, 0xff95, 0xff9f, 0xffaa, 0xffb0, 0xffb9, 0xffbd,
    ] {
        assert!(is_keypad_keysym(symbol), "{symbol:#x}");
    }
    // Main-block characters, Return, arrows, Delete and F1 are not keypad keys.
    for symbol in [0x35, 0xff0d, 0xff51, 0xffff, 0xffbe, 0xff7f] {
        assert!(!is_keypad_keysym(symbol), "{symbol:#x}");
    }
}

#[test]
fn win32_keypad_virtual_keys_and_extended_enter() {
    for vk in 0x60..=0x6f {
        assert!(windows::is_keypad_virtual_key(vk, false), "{vk:#x}");
    }
    assert!(windows::is_keypad_virtual_key(0x0d, true));
    assert!(!windows::is_keypad_virtual_key(0x0d, false));
    for vk in [0x30, 0x39, 0x24, 0x26, 0x2e, 0x70] {
        assert!(!windows::is_keypad_virtual_key(vk, true), "{vk:#x}");
    }
    for (vk, c) in [
        (0x6a, '*'),
        (0x6b, '+'),
        (0x6d, '-'),
        (0x6e, '.'),
        (0x6f, '/'),
    ] {
        assert_eq!(windows::translate_virtual_key(vk), Key::Character(c));
    }
}

#[cfg(not(target_os = "windows"))]
#[test]
fn oversized_x11_windows_are_clamped_to_the_surface_limit() {
    assert_eq!(linux::clamp_surface(800, 600), (800, 600));
    assert_eq!(linux::clamp_surface(20_000, u32::MAX), (16_384, 16_384));
}
