//! The title bar an app draws, in a real Windows window.
#![allow(clippy::unwrap_used, clippy::expect_used)]
#![cfg(windows)]

use rusty_gui::platform::{WindowChrome, WindowConfig, run_window};
use rusty_gui::prelude::*;
use std::sync::{
    atomic::{AtomicBool, Ordering},
    mpsc::{Sender, channel},
};

#[link(name = "user32")]
unsafe extern "system" {
    fn FindWindowW(class: *const u16, title: *const u16) -> *mut std::ffi::c_void;
    fn SendMessageW(window: *mut std::ffi::c_void, id: u32, w: usize, l: isize) -> isize;
    fn PostMessageW(window: *mut std::ffi::c_void, id: u32, w: usize, l: isize) -> i32;
    fn IsZoomed(window: *mut std::ffi::c_void) -> i32;
}

#[link(name = "dwmapi")]
unsafe extern "system" {
    fn DwmGetWindowAttribute(
        window: *mut std::ffi::c_void,
        id: u32,
        value: *mut std::ffi::c_void,
        size: u32,
    ) -> i32;
}

const WM_CLOSE: u32 = 0x10;
const WM_KEYDOWN: u32 = 0x100;
const WM_SYSCOMMAND: u32 = 0x112;
const SC_KEYMENU: usize = 0xf100;
const WM_LBUTTONUP: u32 = 0x202;
const WM_LBUTTONDBLCLK: u32 = 0x203;

/// Whether the letter X arrived.
static TYPED: AtomicBool = AtomicBool::new(false);

/// Tells when the window is on the screen.
struct Shown(WidgetId, Sender<()>);

impl Widget for Shown {
    fn id(&self) -> WidgetId {
        self.0
    }
    fn measure(&self, room: Constraints, _: &UiContext<'_>) -> Size {
        room.constrain(Size::new(400., 300.))
    }
    fn layout(&mut self, bounds: Rect, _: &UiContext<'_>) -> LayoutNode {
        LayoutNode::new(self.0, "Shown", WidgetRole::Container, bounds)
    }
    fn paint(&self, _: &mut Canvas<'_>, _: &UiContext<'_>) {
        let _ = self.1.send(());
    }
    fn handle_event(&mut self, event: &Event, _: &UiContext<'_>) -> EventResponse {
        if matches!(
            event,
            Event::KeyDown {
                key: Key::Character('x'),
                ..
            }
        ) {
            TYPED.store(true, Ordering::Relaxed);
        }
        EventResponse::IGNORED
    }
}

/// Two quick presses, by a mouse or by a finger that Windows turns into one. Nothing happened.
#[test]
fn a_double_click_on_the_title_bar_maximizes_the_window_and_puts_it_back() {
    let title = format!("title bar {}", std::process::id());
    let (shown, wait) = channel();
    let person = std::thread::spawn({
        let title: Vec<u16> = title.encode_utf16().chain([0]).collect();
        move || {
            wait.recv().expect("the window opens");
            // SAFETY: the title ends with a zero and the window lives until WM_CLOSE below.
            unsafe {
                let window = FindWindowW(std::ptr::null(), title.as_ptr());
                let mut seen = Vec::new();
                for y in [10, 10, 200] {
                    let place = (y << 16) | 100;
                    SendMessageW(window, WM_LBUTTONDBLCLK, 1, place);
                    SendMessageW(window, WM_LBUTTONUP, 0, place);
                    seen.push(IsZoomed(window) != 0);
                }
                SendMessageW(window, WM_CLOSE, 0, 0);
                seen
            }
        }
    });
    let mut config = WindowConfig::desktop(&title, 400, 300, Theme::default_dark());
    config.chrome = WindowChrome::custom(32.);
    run_window(config, Shown(WidgetId::next(), shown)).expect("the window runs");
    // Below the title bar a double click belongs to the app.
    assert_eq!(person.join().expect("clicked"), [true, false, false]);
}

/// Without them a white window had no visible end on a white page behind it. Windows 10 knows no
/// round corners and says so.
#[test]
fn a_window_with_its_own_title_bar_has_the_corners_and_shadow_of_windows_11() {
    let title = format!("corners {}", std::process::id());
    let (shown, wait) = channel();
    let person = std::thread::spawn({
        let title: Vec<u16> = title.encode_utf16().chain([0]).collect();
        move || {
            wait.recv().expect("the window opens");
            let mut corners = 0_u32;
            // SAFETY: the title ends with a zero, the window lives until WM_CLOSE, and
            // DWMWA_WINDOW_CORNER_PREFERENCE writes four bytes.
            unsafe {
                let window = FindWindowW(std::ptr::null(), title.as_ptr());
                let known = DwmGetWindowAttribute(window, 33, (&raw mut corners).cast(), 4) == 0;
                SendMessageW(window, WM_CLOSE, 0, 0);
                known.then_some(corners)
            }
        }
    });
    let mut config = WindowConfig::desktop(&title, 400, 300, Theme::default_light());
    config.chrome = WindowChrome::custom(32.);
    run_window(config, Shown(WidgetId::next(), shown)).expect("the window runs");
    // DWMWCP_ROUND.
    assert!(matches!(person.join().expect("asked"), None | Some(2)));
}

/// Windows waited for a letter of a menu bar that no window has, and the first letter or click after
/// a tap on Alt was lost.
#[test]
fn a_tap_on_alt_leaves_the_next_letter_to_the_field() {
    let title = format!("alt {}", std::process::id());
    let (shown, wait) = channel();
    let person = std::thread::spawn({
        let title: Vec<u16> = title.encode_utf16().chain([0]).collect();
        move || {
            wait.recv().expect("the window opens");
            // SAFETY: the title ends with a zero and the window lives until WM_CLOSE.
            unsafe {
                let window = FindWindowW(std::ptr::null(), title.as_ptr());
                PostMessageW(window, WM_SYSCOMMAND, SC_KEYMENU, 0);
                PostMessageW(window, WM_KEYDOWN, usize::from(b'X'), 1);
                PostMessageW(window, WM_CLOSE, 0, 0);
            }
        }
    });
    let mut config = WindowConfig::desktop(&title, 400, 300, Theme::default_dark());
    config.chrome = WindowChrome::custom(32.);
    run_window(config, Shown(WidgetId::next(), shown)).expect("the window runs");
    person.join().expect("tapped");
    assert!(TYPED.load(Ordering::Relaxed), "the letter was lost");
}
