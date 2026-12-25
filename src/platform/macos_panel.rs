//! Overlay panels on AppKit: borderless, transparent, always-on-top `NSPanel`s that can pass
//! the pointer through, show on every Space, and be positioned in screen points.

// SAFETY, for each `unsafe` block here without a reason of its own: `objc_msgSend` is cast to the
// signature the framework declares for the selector; a receiver is nil, which answers zero, or an
// object that AppKit, an autorelease pool or an owner here keeps alive for the call; pointers
// passed in outlive the call. All of it runs on the main thread.

use super::macos::*;
use crate::{
    Point,
    window::{PanelStyle, WindowKind},
};
use std::ffi::c_char;
use std::sync::Once;

unsafe extern "C" {
    fn objc_allocateClassPair(superclass: Id, name: *const c_char, extra: usize) -> Id;
    fn objc_registerClassPair(class: Id);
}

/// `NSWindowStyleMaskNonactivatingPanel`: clicking the panel does not activate the app.
const NONACTIVATING: usize = 1 << 7;
/// `NSFloatingWindowLevel`.
const FLOATING_LEVEL: isize = 3;
/// `canJoinAllSpaces | stationary | ignoresCycle | fullScreenAuxiliary`.
const ALL_SPACES: usize = 1 | (1 << 4) | (1 << 6) | (1 << 8);
/// `ignoresCycle`: keep the panel out of Cmd-` cycling even on one Space.
const IGNORES_CYCLE: usize = 1 << 6;

extern "C" fn can_become_key(_this: Id, _cmd: Sel) -> Bool {
    YES
}
extern "C" fn cannot_become_key(_this: Id, _cmd: Sel) -> Bool {
    NO
}

/// The `NSPanel` subclass for a focusable or passive panel. A borderless panel only takes
/// the keyboard when it overrides `canBecomeKeyWindow`.
pub(super) fn class(focusable: bool) -> Id {
    static REGISTER: Once = Once::new();
    REGISTER.call_once(|| unsafe {
        let getter = if cfg!(target_arch = "aarch64") {
            c"B@:"
        } else {
            c"c@:"
        };
        for (name, imp) in [
            (
                c"RustyGuiFocusablePanel",
                can_become_key as extern "C" fn(Id, Sel) -> Bool,
            ),
            (c"RustyGuiPassivePanel", cannot_become_key),
        ] {
            let class = objc_allocateClassPair(cls("NSPanel"), name.as_ptr(), 0);
            if !class.is_null() {
                class_addMethod(
                    class,
                    sel("canBecomeKeyWindow"),
                    imp as *const std::ffi::c_void,
                    getter.as_ptr(),
                );
                objc_registerClassPair(class);
            }
        }
    });
    let name = if focusable {
        "RustyGuiFocusablePanel"
    } else {
        "RustyGuiPassivePanel"
    };
    cls(name)
}

// A passive panel never becomes key. Its first press still has to reach
// the view, even when another application owns the keyboard.
pub(super) fn takes_first_mouse(kind: WindowKind) -> bool {
    matches!(kind,WindowKind::Panel(style) if !style.click_through)
}

/// Interactive panels may opt into NSWindowStyleMaskResizable. Passive
/// overlays stay borderless and never expose draggable resize edges.
pub(super) fn style_mask(style: &PanelStyle, resizable: bool) -> usize {
    if !style.focusable {
        NONACTIVATING
    } else if resizable {
        8
    } else {
        0
    }
}

/// Height of the primary display, the reference for flipping y between top-left screen
/// points and AppKit's bottom-left coordinates.
fn primary_height() -> f64 {
    unsafe {
        let screens = msg_id(cls("NSScreen"), sel("screens"));
        let first = msg_id(screens, sel("firstObject"));
        if first.is_null() {
            return 0.0;
        }
        msg_rect(first, sel("frame")).size.height
    }
}

/// Converts a top-left screen point and content height to AppKit's bottom-left origin.
pub(super) fn cocoa_origin(at: Point, height: f64) -> NSPoint {
    NSPoint {
        x: f64::from(at.x),
        y: primary_height() - f64::from(at.y) - height,
    }
}

/// Applies panel behaviour to a freshly created window.
pub(super) unsafe fn configure(window: Id, style: &PanelStyle) {
    unsafe {
        msg_void_bool(window, sel("setOpaque:"), NO);
        let clear = msg_id(cls("NSColor"), sel("clearColor"));
        msg_void_id(window, sel("setBackgroundColor:"), clear);
        msg_void_bool(window, sel("setHasShadow:"), bool_value(style.shadow));
        msg_void_bool(window, sel("setHidesOnDeactivate:"), NO);
        msg_void_bool(window, sel("setFloatingPanel:"), YES);
        msg_void_bool(window, sel("setExcludedFromWindowsMenu:"), YES);
        let behavior: unsafe extern "C" fn(Id, Sel, usize) =
            std::mem::transmute(objc_msgSend as *const std::ffi::c_void);
        behavior(
            window,
            sel("setCollectionBehavior:"),
            if style.all_spaces {
                ALL_SPACES
            } else {
                IGNORES_CYCLE
            },
        );
        let level: unsafe extern "C" fn(Id, Sel, isize) =
            std::mem::transmute(objc_msgSend as *const std::ffi::c_void);
        level(window, sel("setLevel:"), FLOATING_LEVEL);
        set_click_through(window, style.click_through);
    }
}

fn bool_value(value: bool) -> Bool {
    if value { YES } else { NO }
}

/// Lets the pointer pass through the panel (or takes it again).
pub(super) unsafe fn set_click_through(window: Id, value: bool) {
    unsafe { msg_void_bool(window, sel("setIgnoresMouseEvents:"), bool_value(value)) };
}

/// `-[NSWindow contentRectForFrameRect:]` / `frameRectForContentRect:` (rect in, rect out;
/// x86_64 returns the 32-byte result indirectly).
unsafe fn rect_for(window: Id, name: &str, rect: NSRect) -> NSRect {
    #[cfg(target_arch = "x86_64")]
    let entry = objc_msgSend_stret as *const std::ffi::c_void;
    #[cfg(target_arch = "aarch64")]
    let entry = objc_msgSend as *const std::ffi::c_void;
    let f: unsafe extern "C" fn(Id, Sel, NSRect) -> NSRect = unsafe { std::mem::transmute(entry) };
    unsafe { f(window, sel(name), rect) }
}

/// Moves the content's top-left corner to `at`, in top-left screen points.
pub(super) unsafe fn move_to(window: Id, at: Point) {
    unsafe {
        let frame = msg_rect(window, sel("frame"));
        let content = rect_for(window, "contentRectForFrameRect:", frame);
        let target = NSRect {
            origin: cocoa_origin(at, content.size.height),
            size: content.size,
        };
        let framed = rect_for(window, "frameRectForContentRect:", target);
        let set: unsafe extern "C" fn(Id, Sel, NSRect, Bool) =
            std::mem::transmute(objc_msgSend as *const std::ffi::c_void);
        set(window, sel("setFrame:display:"), framed, YES);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn passive_clicks_and_resize_follow_panel_contract() {
        let mut style = PanelStyle::overlay();
        assert!(!takes_first_mouse(WindowKind::Panel(style)));
        style.click_through = false;
        assert!(takes_first_mouse(WindowKind::Panel(style)));
        assert!(!takes_first_mouse(WindowKind::Normal));
        assert_eq!(style_mask(&style, true), NONACTIVATING);
        style.focusable = true;
        assert_eq!(style_mask(&style, true), 8);
        assert_eq!(style_mask(&style, false), 0);
    }
}
