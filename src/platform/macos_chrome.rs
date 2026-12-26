//! AppKit window chrome: full-size content view, transparent / tinted title bar, hidden title
//! text, repositioned traffic lights, window-control requests and window dragging.
//!
//! All functions run on the main thread with a live `NSWindow`.

// SAFETY, for each `unsafe` block here without a reason of its own: `objc_msgSend` is cast to the
// signature the framework declares for the selector; a receiver is nil, which answers zero, or an
// object that AppKit, an autorelease pool or an owner here keeps alive for the call; pointers
// passed in outlive the call. All of it runs on the main thread.

use std::cell::RefCell;
use std::collections::HashMap;
use std::ffi::c_void;

use super::chrome::{
    CIRCLE_EDGE, CIRCLE_HIT, ControlsSide, ControlsStyle, WindowChrome, WindowControl,
};
use super::macos::{
    Id, NO, NSPoint, NSRect, NSSize, Sel, YES, msg_id, msg_rect, msg_void_bool, msg_void_id,
    objc_msgSend, sel,
};
use crate::Color;

/// `NSWindowStyleMaskFullSizeContentView`.
const FULL_SIZE_CONTENT_VIEW: usize = 1 << 15;
/// `NSWindowTitleHidden`.
const TITLE_HIDDEN: isize = 1;
/// `NSWindowTitleVisible`.
const TITLE_VISIBLE: isize = 0;
/// `NSWindowCloseButton`, `NSWindowMiniaturizeButton`, `NSWindowZoomButton`.
const BUTTON_KINDS: [isize; 3] = [0, 1, 2];

thread_local! {
    /// The system's own button positions, captured before the first move so a window can
    /// return to the native title bar.
    static ORIGINAL: RefCell<HashMap<usize, [NSPoint; 3]>> = RefCell::new(HashMap::new());
}

unsafe fn button(window: Id, kind: isize) -> Id {
    let f: unsafe extern "C" fn(Id, Sel, isize) -> Id =
        unsafe { std::mem::transmute(objc_msgSend as *const c_void) };
    unsafe { f(window, sel("standardWindowButton:"), kind) }
}

unsafe fn set_frame_origin(view: Id, p: NSPoint) {
    let f: unsafe extern "C" fn(Id, Sel, NSPoint) =
        unsafe { std::mem::transmute(objc_msgSend as *const c_void) };
    unsafe { f(view, sel("setFrameOrigin:"), p) }
}

unsafe fn set_frame(view: Id, r: NSRect) {
    let f: unsafe extern "C" fn(Id, Sel, NSRect) =
        unsafe { std::mem::transmute(objc_msgSend as *const c_void) };
    unsafe { f(view, sel("setFrame:"), r) }
}

unsafe fn set_isize(obj: Id, name: &str, value: isize) {
    let f: unsafe extern "C" fn(Id, Sel, isize) =
        unsafe { std::mem::transmute(objc_msgSend as *const c_void) };
    unsafe { f(obj, sel(name), value) }
}

unsafe fn ns_color(c: Color) -> Id {
    let f: unsafe extern "C" fn(Id, Sel, f64, f64, f64, f64) -> Id =
        unsafe { std::mem::transmute(objc_msgSend as *const c_void) };
    unsafe {
        f(
            super::macos::cls("NSColor"),
            sel("colorWithSRGBRed:green:blue:alpha:"),
            f64::from(c.r) / 255.,
            f64::from(c.g) / 255.,
            f64::from(c.b) / 255.,
            f64::from(c.a) / 255.,
        )
    }
}

/// Whether the three system buttons should be hidden for `chrome`.
fn hide_system_buttons(chrome: &WindowChrome) -> bool {
    chrome.is_custom() && chrome.controls_style != ControlsStyle::Native
}

/// Applies `chrome` to `window`: style mask, title visibility, title bar colour and traffic
/// lights. `theme_bg` is the window colour when the chrome has no tint.
///
/// # Safety
/// `window` must be a valid `NSWindow` and the caller must be on the main thread.
pub(super) unsafe fn apply(window: Id, chrome: &WindowChrome, theme_bg: Color) {
    unsafe {
        let mask = super::macos::msg_usize(window, sel("styleMask"));
        let wanted = if chrome.is_custom() {
            mask | FULL_SIZE_CONTENT_VIEW
        } else {
            mask & !FULL_SIZE_CONTENT_VIEW
        };
        if wanted != mask {
            let f: unsafe extern "C" fn(Id, Sel, usize) =
                std::mem::transmute(objc_msgSend as *const c_void);
            f(window, sel("setStyleMask:"), wanted);
        }
        msg_void_bool(window, sel("setTitlebarAppearsTransparent:"), YES);
        set_isize(
            window,
            "setTitleVisibility:",
            if chrome.show_title && !chrome.is_custom() {
                TITLE_VISIBLE
            } else {
                TITLE_HIDDEN
            },
        );
        // A native bar takes its colour from the window; a custom band is drawn by the app.
        let tint = if chrome.is_custom() {
            None
        } else {
            chrome.title_bar_color
        };
        let color = ns_color(tint.unwrap_or(theme_bg));
        if !color.is_null() {
            msg_void_id(window, sel("setBackgroundColor:"), color);
        }
        layout_controls(window, chrome);
    }
}

/// Positions (or hides) the system traffic lights for `chrome`. Call again after a resize or
/// full-screen transition, when AppKit lays its title bar out afresh.
///
/// # Safety
/// `window` must be a valid `NSWindow` and the caller must be on the main thread.
pub(super) unsafe fn layout_controls(window: Id, chrome: &WindowChrome) {
    unsafe {
        let buttons = BUTTON_KINDS.map(|k| button(window, k));
        if buttons.iter().any(|b| b.is_null()) {
            return;
        }
        let key = window as usize;
        ORIGINAL.with_borrow_mut(|map| {
            map.entry(key)
                .or_insert_with(|| buttons.map(|b| msg_rect(b, sel("frame")).origin));
        });
        let hidden = hide_system_buttons(chrome);
        for b in buttons {
            msg_void_bool(b, sel("setHidden:"), if hidden { YES } else { NO });
        }
        let titlebar = msg_id(buttons[0], sel("superview"));
        let container = if titlebar.is_null() {
            std::ptr::null_mut()
        } else {
            msg_id(titlebar, sel("superview"))
        };
        if chrome.is_custom() && !hidden {
            let frame = msg_rect(window, sel("frame"));
            let band = f64::from(chrome.title_bar_height * super::zoom());
            if !container.is_null() {
                set_frame(
                    container,
                    NSRect {
                        origin: NSPoint {
                            x: 0.,
                            y: frame.size.height - band,
                        },
                        size: NSSize {
                            width: frame.size.width,
                            height: band,
                        },
                    },
                );
            }
            let start = match chrome.controls_side {
                ControlsSide::Left => 0.,
                ControlsSide::Right => frame.size.width - f64::from(chrome.controls_width(false)),
            };
            for (i, b) in buttons.iter().enumerate() {
                let size = msg_rect(*b, sel("frame")).size;
                let x = start + f64::from(CIRCLE_EDGE) + f64::from(CIRCLE_HIT) * (i as f64 + 0.5)
                    - size.width * 0.5;
                set_frame_origin(
                    *b,
                    NSPoint {
                        x,
                        y: (band - size.height) * 0.5,
                    },
                );
            }
        } else if !chrome.is_custom() {
            // Back to the native bar: restore the original positions and container height.
            if let Some(origins) = ORIGINAL.with_borrow(|map| map.get(&key).copied()) {
                for (b, o) in buttons.iter().zip(origins) {
                    set_frame_origin(*b, o);
                }
            }
            if !container.is_null() {
                msg_void_bool(container, sel("setNeedsLayout:"), YES);
            }
        }
    }
}

/// Forgets the saved native positions of a closing window.
pub(super) fn forget(window: Id) {
    ORIGINAL.with_borrow_mut(|map| {
        map.remove(&(window as usize));
    });
}

/// Performs a custom title bar's request on `window`.
///
/// # Safety
/// `window` must be a valid `NSWindow` and the caller must be on the main thread.
pub(super) unsafe fn perform(window: Id, control: WindowControl) {
    unsafe {
        match control {
            WindowControl::Close => msg_void_id(window, sel("performClose:"), std::ptr::null_mut()),
            WindowControl::Minimize => {
                msg_void_id(window, sel("miniaturize:"), std::ptr::null_mut());
            }
            WindowControl::ToggleMaximize => {
                msg_void_id(window, sel("zoom:"), std::ptr::null_mut());
            }
        }
    }
}

/// Starts an interactive window move from the mouse-down `event`.
///
/// # Safety
/// `window` and `event` must be valid and the caller must be on the main thread.
pub(super) unsafe fn start_drag(window: Id, event: Id) {
    unsafe { msg_void_id(window, sel("performWindowDragWithEvent:"), event) }
}
