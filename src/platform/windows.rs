//! Native Win32 window backend and platform-independent keyboard translation.

// SAFETY, for each `unsafe` block here without a reason of its own: a Win32 function is called with
// the signature of its header; handles are live or null, which it refuses with an error; out
// pointers and structures are live variables with their size set, and buffers are passed with their
// own length.

use crate::Key;
use crate::Modifiers;
use crate::input::{shortcut_character, us_character};

/// Converts a Win32 virtual key to a logical key. WM_CHAR supplies actual text.
#[must_use]
pub fn translate_virtual_key(vk: u32) -> Key {
    match vk {
        0x08 => Key::Backspace,
        0x09 => Key::Tab,
        0x0d => Key::Enter,
        0x1b => Key::Escape,
        0x21 => Key::PageUp,
        0x22 => Key::PageDown,
        0x23 => Key::End,
        0x24 => Key::Home,
        0x25 => Key::ArrowLeft,
        0x26 => Key::ArrowUp,
        0x27 => Key::ArrowRight,
        0x28 => Key::ArrowDown,
        0x2e => Key::Delete,
        0x2d => Key::INSERT,
        0x5d => Key::MENU,
        0x70..=0x87 => Key::function((vk - 0x6f) as u8),
        0x20 | 0x30..=0x39 | 0x41..=0x5a => Key::Character((vk as u8 as char).to_ascii_lowercase()),
        0x60..=0x69 => Key::Character((vk as u8 - 0x30) as char),
        0x6a => Key::Character('*'),
        0x6b => Key::Character('+'),
        0x6c => Key::Character(','),
        0x6d => Key::Character('-'),
        0x6e => Key::Character('.'),
        0x6f => Key::Character('/'),
        _ => Key::Unknown,
    }
}

/// Whether a key message came from the numeric keypad: `VK_NUMPAD0`..`VK_DIVIDE`, or Enter
/// with the extended-key bit (bit 24 of `lParam`) set.
#[must_use]
pub fn is_keypad_virtual_key(vk: u32, extended: bool) -> bool {
    matches!(vk, 0x60..=0x6f) || (vk == 0x0d && extended)
}

/// Punctuation keys, whose character depends on the keyboard layout.
fn is_oem_key(vk: u32) -> bool {
    matches!(vk, 0xba..=0xc0 | 0xdb..=0xdf | 0xe2)
}

/// The character of a punctuation key, given the layout's unshifted character for a virtual
/// key (`MapVirtualKeyW(vk, MAPVK_VK_TO_CHAR)`, whose top bit marks a dead key).
fn oem_character(vk: u32, unshifted: impl Fn(u32) -> u32) -> Option<char> {
    char::from_u32(unshifted(vk) & 0x7fff_ffff)
        .filter(|c| !c.is_control())
        .map(|c| c.to_ascii_lowercase())
}

/// Whether a virtual key has a character of its own that Shift changes: letters, digits and
/// punctuation, but not the numeric keypad.
fn is_character_key(vk: u32) -> bool {
    matches!(vk, 0x30..=0x39 | 0x41..=0x5a) || is_oem_key(vk)
}

/// The logical key of a character key. `plain` is its unshifted character and `shifted` what
/// the layout gives with Shift held or Caps Lock on, asked for only then. `scan` is the
/// scan code.
fn character_key(
    plain: Option<char>,
    shifted: impl FnOnce() -> Option<char>,
    scan: u32,
    capital: bool,
    modifiers: Modifiers,
) -> Key {
    let typed = if modifiers.shift || capital {
        shifted().or(plain)
    } else {
        plain
    };
    shortcut_character(typed, us_character(scan), modifiers).map_or(Key::Unknown, Key::Character)
}

/// Whether a key press with Ctrl and the right Alt key is AltGr typing text rather than a
/// shortcut. `produced` and `first` are what `ToUnicodeEx` returned for it: a negative count
/// is a dead key.
fn is_altgr_text(ctrl: bool, right_alt: bool, produced: i32, first: u16) -> bool {
    ctrl && right_alt && (produced < 0 || (produced > 0 && first >= 0x20 && first != 0x7f))
}

/// A window command queued from another thread.
type Deferred<T> = Box<dyn FnOnce(&mut T) + Send>;

/// Runs every callback, containing panics, which must not cross into the system's window
/// procedure. Returns whether one panicked.
fn run_isolated<T>(callbacks: Vec<Deferred<T>>, target: &mut T) -> bool {
    let mut panicked = false;
    for callback in callbacks {
        let run = std::panic::AssertUnwindSafe(|| callback(target));
        panicked |= std::panic::catch_unwind(run).is_err();
    }
    panicked
}

/// Per-window decoder for UTF-16 WM_CHAR messages.
#[derive(Default)]
pub struct Utf16Input(Option<u16>);

impl Utf16Input {
    /// Produces a complete Unicode scalar, discarding isolated surrogate halves.
    pub fn push(&mut self, unit: u16) -> Option<char> {
        let high = self.0.take();
        match unit {
            0xd800..=0xdbff => {
                self.0 = Some(unit);
                None
            }
            0xdc00..=0xdfff => char::decode_utf16([high?, unit]).next()?.ok(),
            _ => char::from_u32(unit.into()),
        }
    }
}

#[cfg(target_os = "windows")]
#[path = "linux.rs"]
mod shared;
#[cfg(target_os = "windows")]
pub use shared::rgba_to_bgra;
#[cfg(target_os = "windows")]
pub use win32::{Win32WindowExecutor, run_window, run_windows};
#[cfg(target_os = "windows")]
pub(super) use win32::{high_contrast, reduce_transparency};
#[cfg(target_os = "windows")]
#[path = "windows_dialogs.rs"]
mod dialogs_impl;
#[cfg(target_os = "windows")]
pub(in crate::platform) use dialogs_impl::blocking_dialog;
#[cfg(target_os = "windows")]
#[path = "windows_drop.rs"]
mod dropping;
#[cfg(target_os = "windows")]
#[path = "windows_typing.rs"]
mod typing;

#[cfg(target_os = "windows")]
#[allow(clashing_extern_declarations)] // the shared `platform::win32` helpers declare some of these with integer handles
mod win32 {
    use super::{
        Utf16Input, character_key, dropping, is_altgr_text, is_character_key,
        is_keypad_virtual_key, is_oem_key, oem_character, run_isolated,
        shared::desktop::{Host, WHEEL_STEP},
        translate_virtual_key, typing,
    };
    use crate::platform::windows_accessibility as ax;
    use crate::{
        DragPhase, DropPayload, Event, Modifiers, MouseButton, Pixmap, Point, TouchPhase, Widget,
        WindowConfig, WindowError, WindowId,
        input::{CursorIcon, PointerKind, committed_text},
        platform::{
            OUTSIDE, WindowChrome, WindowContent, WindowControl, WindowUpdates, windows_scale,
        },
        scene::Scene,
        window::{WindowAction, WindowCommandExecutor, WindowKind, WindowSettings},
    };
    use std::cell::{Cell, RefCell};
    use std::ffi::c_void;
    use std::ptr::{null, null_mut};

    type Handle = *mut c_void;

    #[repr(C)]
    #[derive(Default)]
    struct WinPoint {
        x: i32,
        y: i32,
    }

    #[repr(C)]
    #[derive(Default, Clone, Copy)]
    struct Rect {
        left: i32,
        top: i32,
        right: i32,
        bottom: i32,
    }

    /// `MINMAXINFO`
    #[repr(C)]
    struct MinMaxInfo {
        reserved: WinPoint,
        max_size: WinPoint,
        max_place: WinPoint,
        min_track: WinPoint,
        max_track: WinPoint,
    }

    /// `TRACKMOUSEEVENT`.
    #[repr(C)]
    struct TrackMouse {
        size: u32,
        flags: u32,
        hwnd: Handle,
        hover: u32,
    }
    #[repr(C)]
    // RGNDATAHEADER followed by a bounded buffer of RECT records.
    // Fall back to rcPaint when an unusually complex region does not fit.
    struct RegionData {
        size: u32,
        kind: u32,
        count: u32,
        bytes: u32,
        bounds: Rect,
        rects: [Rect; 64],
    }

    #[repr(C)]
    struct Class {
        style: u32,
        procedure: unsafe extern "system" fn(Handle, u32, usize, isize) -> isize,
        class_extra: i32,
        window_extra: i32,
        instance: Handle,
        icon: Handle,
        cursor: Handle,
        background: Handle,
        menu: *const u16,
        name: *const u16,
    }

    /// `POINTER_INFO` from `winuser.h` (the leading fields of every pointer record). Fields
    /// the code does not read exist only to keep the C layout.
    #[repr(C)]
    #[allow(dead_code)]
    struct PointerInfo {
        kind: u32,
        id: u32,
        frame: u32,
        flags: u32,
        source: Handle,
        target: Handle,
        pixel: WinPoint,
        himetric: WinPoint,
        pixel_raw: WinPoint,
        himetric_raw: WinPoint,
        time: u32,
        history: u32,
        input_data: i32,
        key_states: u32,
        performance: u64,
        button_change: u32,
    }

    #[repr(C)]
    struct Message {
        hwnd: Handle,
        id: u32,
        wparam: usize,
        lparam: isize,
        time: u32,
        point: WinPoint,
        private: u32,
    }

    #[repr(C)]
    struct Paint {
        dc: Handle,
        erase: i32,
        rect: Rect,
        restore: i32,
        update: i32,
        reserved: [u8; 32],
    }

    #[repr(C)]
    #[derive(Default)]
    struct BitmapInfoHeader {
        size: u32,
        width: i32,
        height: i32,
        planes: u16,
        bits: u16,
        compression: u32,
        image_bytes: u32,
        x_ppm: i32,
        y_ppm: i32,
        colors: u32,
        important: u32,
    }

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetModuleHandleW(name: *const u16) -> Handle;
    }

    #[link(name = "user32")]
    unsafe extern "system" {
        fn SystemParametersInfoW(action: u32, ui: u32, data: *mut c_void, flags: u32) -> i32;
        fn RegisterClassW(class: *const Class) -> u16;
        fn AdjustWindowRectExForDpi(
            rect: *mut Rect,
            style: u32,
            menu: i32,
            ex_style: u32,
            dpi: u32,
        ) -> i32;
        fn CreateWindowExW(
            ex_style: u32,
            class: *const u16,
            title: *const u16,
            style: u32,
            x: i32,
            y: i32,
            width: i32,
            height: i32,
            parent: Handle,
            menu: Handle,
            instance: Handle,
            param: Handle,
        ) -> Handle;
        fn DestroyWindow(hwnd: Handle) -> i32;
        fn ShowWindow(hwnd: Handle, command: i32) -> i32;
        fn UpdateWindow(hwnd: Handle) -> i32;
        fn GetMessageW(msg: *mut Message, hwnd: Handle, min: u32, max: u32) -> i32;
        #[cfg(test)]
        fn PeekMessageW(msg: *mut Message, hwnd: Handle, min: u32, max: u32, flags: u32) -> i32;
        fn TranslateMessage(msg: *const Message) -> i32;
        fn DispatchMessageW(msg: *const Message) -> isize;
        fn DefWindowProcW(hwnd: Handle, id: u32, w: usize, l: isize) -> isize;
        fn PostQuitMessage(code: i32);
        fn GetUpdateRgn(hwnd: Handle, region: Handle, erase: i32) -> i32;
        fn GetMessageTime() -> i32;
        fn GetMessageExtraInfo() -> isize;
        fn PostMessageW(hwnd: Handle, id: u32, w: usize, l: isize) -> i32;
        fn GetDC(hwnd: Handle) -> Handle;
        fn ReleaseDC(hwnd: Handle, dc: Handle) -> i32;
        fn BeginPaint(hwnd: Handle, paint: *mut Paint) -> Handle;
        fn EndPaint(hwnd: Handle, paint: *const Paint) -> i32;
        fn SetTimer(hwnd: Handle, id: usize, interval: u32, proc: *const c_void) -> usize;
        fn KillTimer(hwnd: Handle, id: usize) -> i32;
        fn ScreenToClient(hwnd: Handle, point: *mut WinPoint) -> i32;
        fn GetKeyState(key: i32) -> i16;
        fn GetKeyboardState(state: *mut u8) -> i32;
        fn GetKeyboardLayout(thread: u32) -> Handle;
        fn ToUnicodeEx(
            vk: u32,
            scan: u32,
            state: *const u8,
            buffer: *mut u16,
            length: i32,
            flags: u32,
            layout: Handle,
        ) -> i32;
        fn MapVirtualKeyW(code: u32, kind: u32) -> u32;
        fn GetClientRect(hwnd: Handle, rect: *mut Rect) -> i32;
        fn GetPointerInfo(id: u32, info: *mut PointerInfo) -> i32;
        fn GetCapture() -> Handle;
        fn TrackMouseEvent(request: *mut TrackMouse) -> i32;
        fn SetCapture(hwnd: Handle) -> Handle;
        fn ReleaseCapture() -> i32;
        fn LoadCursorW(instance: Handle, name: *const u16) -> Handle;
        fn SetCursor(cursor: Handle) -> Handle;
        fn SetWindowTextW(hwnd: Handle, text: *const u16) -> i32;
        fn SetWindowLongPtrW(hwnd: Handle, index: i32, value: isize) -> isize;
        fn SetWindowPos(
            hwnd: Handle,
            after: Handle,
            x: i32,
            y: i32,
            width: i32,
            height: i32,
            flags: u32,
        ) -> i32;
        fn GetWindowRect(hwnd: Handle, rect: *mut Rect) -> i32;
        fn IsZoomed(hwnd: Handle) -> i32;
        fn IsIconic(hwnd: Handle) -> i32;
        fn IsWindowVisible(hwnd: Handle) -> i32;
        fn SendMessageW(hwnd: Handle, id: u32, w: usize, l: isize) -> isize;
        fn GetWindowLongPtrW(hwnd: Handle, index: i32) -> isize;
        fn SetForegroundWindow(hwnd: Handle) -> i32;
        fn UpdateLayeredWindow(
            hwnd: Handle,
            dst_dc: Handle,
            dst: *const WinPoint,
            size: *const Extent,
            src_dc: Handle,
            src: *const WinPoint,
            key: u32,
            blend: *const Blend,
            flags: u32,
        ) -> i32;
        fn MonitorFromWindow(hwnd: Handle, flags: u32) -> Handle;
        fn MonitorFromRect(rect: *const Rect, flags: u32) -> Handle;
        fn GetMonitorInfoW(monitor: Handle, info: *mut MonitorInfo) -> i32;
    }

    /// `SIZE`.
    #[repr(C)]
    struct Extent {
        cx: i32,
        cy: i32,
    }

    /// `BLENDFUNCTION`.
    #[repr(C)]
    struct Blend {
        op: u8,
        flags: u8,
        alpha: u8,
        format: u8,
    }

    /// `MONITORINFO`.
    #[repr(C)]
    #[derive(Default)]
    struct MonitorInfo {
        size: u32,
        monitor: Rect,
        work: Rect,
        flags: u32,
    }

    #[link(name = "dwmapi")]
    unsafe extern "system" {
        fn DwmSetWindowAttribute(
            hwnd: Handle,
            attribute: u32,
            value: *const c_void,
            size: u32,
        ) -> i32;
    }

    #[link(name = "gdi32")]
    unsafe extern "system" {
        fn CreateRectRgn(left: i32, top: i32, right: i32, bottom: i32) -> Handle;
        fn GetRegionData(region: Handle, length: u32, data: *mut RegionData) -> u32;
        fn StretchDIBits(
            dc: Handle,
            x: i32,
            y: i32,
            w: i32,
            h: i32,
            src_x: i32,
            src_y: i32,
            src_w: i32,
            src_h: i32,
            data: *const c_void,
            info: *const BitmapInfoHeader,
            usage: u32,
            operation: u32,
        ) -> i32;
        fn CreateCompatibleDC(dc: Handle) -> Handle;
        fn DeleteDC(dc: Handle) -> i32;
        fn CreateDIBSection(
            dc: Handle,
            info: *const BitmapInfoHeader,
            usage: u32,
            bits: *mut *mut c_void,
            section: Handle,
            offset: u32,
        ) -> Handle;
        fn SelectObject(dc: Handle, object: Handle) -> Handle;
        fn DeleteObject(object: Handle) -> i32;
    }

    const WM_GETOBJECT: u32 = 0x3d;
    const WM_DESTROY: u32 = 0x02;
    const WM_SIZE: u32 = 0x05;
    const WM_SETFOCUS: u32 = 0x07;
    const WM_KILLFOCUS: u32 = 0x08;
    const WM_CLOSE: u32 = 0x10;
    const WM_PAINT: u32 = 0x0f;
    const WM_NCCALCSIZE: u32 = 0x83;
    const WM_NCHITTEST: u32 = 0x84;
    const WM_GETMINMAXINFO: u32 = 0x24;
    const WM_NCPAINT: u32 = 0x85;
    const WM_NCACTIVATE: u32 = 0x86;
    const WM_NCLBUTTONDOWN: u32 = 0xa1;
    const WM_SETCURSOR: u32 = 0x20;
    const WM_KEYDOWN: u32 = 0x100;
    const WM_KEYUP: u32 = 0x101;
    const WM_CHAR: u32 = 0x102;
    const WM_SYSKEYDOWN: u32 = 0x104;
    const WM_SYSKEYUP: u32 = 0x105;
    const WM_SYSCOMMAND: u32 = 0x112;
    /// The menu bar by the keyboard. The number is the letter, or none for Alt or F10 alone.
    const SC_KEYMENU: usize = 0xf100;
    const WM_SETTINGCHANGE: u32 = 0x1a;
    const WM_TIMER: u32 = 0x113;

    /// Transparency effects under Settings > Accessibility > Visual effects.
    pub(in crate::platform) fn reduce_transparency() -> bool {
        let path = r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize";
        crate::platform::win32::person_setting(path, "EnableTransparency") == Some(0)
    }

    /// Whether a contrast theme is on.
    pub(in crate::platform) fn high_contrast() -> bool {
        #[repr(C)]
        struct HighContrast {
            size: u32,
            flags: u32,
            scheme: *mut u16,
        }
        const SPI_GETHIGHCONTRAST: u32 = 0x42;
        const ON: u32 = 1;
        let size = size_of::<HighContrast>() as u32;
        let mut found = HighContrast {
            size,
            flags: 0,
            scheme: null_mut(),
        };
        // SAFETY: SPI_GETHIGHCONTRAST fills the structure, whose size it is told twice. The name of
        // the scheme stays the system's.
        let ok =
            unsafe { SystemParametersInfoW(SPI_GETHIGHCONTRAST, size, (&raw mut found).cast(), 0) };
        ok != 0 && found.flags & ON != 0
    }

    fn reduced_motion() -> Option<bool> {
        const SPI_GETCLIENTAREAANIMATION: u32 = 0x1042;
        let mut enabled = 1i32;
        // SAFETY: SPI_GETCLIENTAREAANIMATION writes a single Win32 BOOL.
        let ok = unsafe {
            SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, (&raw mut enabled).cast(), 0)
        };
        (ok != 0).then_some(enabled == 0)
    }
    const WM_MOUSEMOVE: u32 = 0x200;
    const WM_LBUTTONDOWN: u32 = 0x201;
    const WM_LBUTTONUP: u32 = 0x202;
    const WM_LBUTTONDBLCLK: u32 = 0x203;
    const WM_RBUTTONDOWN: u32 = 0x204;
    const WM_RBUTTONUP: u32 = 0x205;
    const WM_RBUTTONDBLCLK: u32 = 0x206;
    const WM_MBUTTONDOWN: u32 = 0x207;
    const WM_MBUTTONUP: u32 = 0x208;
    const WM_MBUTTONDBLCLK: u32 = 0x209;
    const WM_XBUTTONUP: u32 = 0x20c;
    const WM_MOUSEWHEEL: u32 = 0x20a;
    const WM_MOUSEHWHEEL: u32 = 0x20e;
    const WM_DISPLAYCHANGE: u32 = 0x7e;
    const WM_DPICHANGED: u32 = 0x2e0;
    const WM_MOUSELEAVE: u32 = 0x2a3;
    /// Posted from any thread by `WindowHandle` notifiers (`WM_APP + 1`).
    const WM_WAKE: u32 = 0x8001;
    /// Posted by [`Win32WindowExecutor::defer`] (`WM_APP + 2`).
    const WM_DEFER: u32 = 0x8002;
    const WM_POINTERUPDATE: u32 = 0x245;
    const WM_POINTERDOWN: u32 = 0x246;
    const WM_POINTERUP: u32 = 0x247;
    const WM_POINTERCAPTURECHANGED: u32 = 0x24c;
    /// `POINTER_INPUT_TYPE` value of a finger contact.
    const PT_TOUCH: u32 = 2;
    /// `POINTER_FLAG_CANCELED`: the system took the finger away, as for a resting palm.
    const POINTER_CANCELED: u32 = 0x8000;
    const TIMER: usize = 1;
    /// `WS_POPUP`: no frame, caption or border.
    const STYLE_PANEL: u32 = 0x8000_0000;
    const GWL_STYLE: i32 = -16;
    const GWL_EXSTYLE: i32 = -20;
    const WS_EX_TOPMOST: u32 = 0x8;
    const WS_EX_TRANSPARENT: u32 = 0x20;
    const WS_EX_TOOLWINDOW: u32 = 0x80;
    const WS_EX_LAYERED: u32 = 0x8_0000;
    const WS_EX_NOACTIVATE: u32 = 0x0800_0000;
    /// `WS_OVERLAPPEDWINDOW`: the system frame and caption.
    const STYLE_NATIVE: u32 = 0x00cf0000;
    /// `WS_POPUP | WS_THICKFRAME | WS_SYSMENU | WS_MINIMIZEBOX | WS_MAXIMIZEBOX`: frameless
    /// (the client area is the whole window, see `WM_NCCALCSIZE`) but still resizable,
    /// snappable and minimizable.
    const STYLE_CUSTOM: u32 = 0x800f0000;
    /// Width of the invisible resize border of a frameless window, in pixels.
    const RESIZE_BORDER: f32 = 6.;

    fn style_for(chrome: &WindowChrome) -> u32 {
        if chrome.is_custom() {
            STYLE_CUSTOM
        } else {
            STYLE_NATIVE
        }
    }

    /// Gives a visible window the frame of `chrome`. It stays maximized, minimized or, behind a
    /// dialog, disabled.
    fn restyle(hwnd: Handle, chrome: &WindowChrome) {
        // WS_VISIBLE, then WS_MINIMIZE | WS_DISABLED | WS_MAXIMIZE.
        const VISIBLE: u32 = 0x1000_0000;
        const KEPT: u32 = 0x2900_0000;
        // SAFETY: plain calls on a window of this thread.
        unsafe {
            let kept = GetWindowLongPtrW(hwnd, GWL_STYLE) as u32 & KEPT;
            let style = style_for(chrome) | VISIBLE | kept;
            SetWindowLongPtrW(hwnd, GWL_STYLE, style as isize);
            // SWP_NOSIZE | NOMOVE | NOZORDER | NOACTIVATE | FRAMECHANGED.
            SetWindowPos(hwnd, null_mut(), 0, 0, 0, 0, 0x37);
        }
        round_corners(hwnd);
        tint_caption(hwnd, chrome);
    }

    /// Round corners with a thin edge and a shadow, as Windows 11 gives them to windows with its
    /// own title bar. A window that draws its title bar has to ask, or it ends in nothing on a
    /// background of its color. Windows drops them while it is maximized or snapped. Windows 10
    /// ignores this.
    fn round_corners(hwnd: Handle) {
        // WS_THICKFRAME without WS_CAPTION. A full screen and panels have neither, and Windows
        // adds bits of its own to a style.
        const FRAME: u32 = 0x00c4_0000;
        const RESIZABLE: u32 = 0x0004_0000;
        // SAFETY: plain calls on a window of this thread, the value outlives the call.
        unsafe {
            let drawn = GetWindowLongPtrW(hwnd, GWL_STYLE) as u32 & FRAME == RESIZABLE;
            // DWMWCP_ROUND or DWMWCP_DEFAULT.
            let corners: u32 = if drawn { 2 } else { 0 };
            // DWMWA_WINDOW_CORNER_PREFERENCE.
            DwmSetWindowAttribute(hwnd, 33, (&raw const corners).cast(), 4);
        }
    }

    /// Tints the system caption (`DWMWA_CAPTION_COLOR`, Windows 11). Older systems ignore it.
    fn tint_caption(hwnd: Handle, chrome: &WindowChrome) {
        // COLORREF is 0x00BBGGRR; 0xFFFFFFFF is DWMWA_COLOR_DEFAULT.
        let colorref: u32 = match chrome.title_bar_color {
            Some(c) if !chrome.is_custom() => {
                u32::from(c.b) << 16 | u32::from(c.g) << 8 | u32::from(c.r)
            }
            _ => 0xffff_ffff,
        };
        unsafe {
            DwmSetWindowAttribute(hwnd, 35, (&raw const colorref).cast(), 4);
        }
    }

    /// Message timestamp (ms since boot) and device kind of the mouse message being handled.
    /// Touch and pen input synthesize mouse messages tagged with the `0xFF515700` signature
    /// in the message extra info; bit `0x80` marks touch.
    fn message_pointer() -> (u64, PointerKind) {
        let (time, extra) = unsafe { (GetMessageTime(), GetMessageExtraInfo()) };
        let kind = if (extra as usize & 0xffff_ff00) == 0xff51_5700 {
            if extra as usize & 0x80 != 0 {
                PointerKind::Touch
            } else {
                PointerKind::Pen
            }
        } else {
            PointerKind::Mouse
        };
        (u64::from(time as u32), kind)
    }

    fn modifiers() -> Modifiers {
        let down = |key| unsafe { GetKeyState(key) < 0 };
        Modifiers {
            shift: down(0x10),
            ctrl: down(0x11),
            alt: down(0x12),
            meta: down(0x5b) || down(0x5c),
        }
    }

    /// Whether this key-down is AltGr (reported as Ctrl+Alt) typing a character, which
    /// `WM_CHAR` then commits.
    fn types_altgr_text(vk: u32, scan: u32) -> bool {
        let down = |key| unsafe { GetKeyState(key) < 0 };
        // VK_CONTROL and VK_RMENU.
        let (ctrl, right_alt) = (down(0x11), down(0xa5));
        if !(ctrl && right_alt) {
            return false;
        }
        let mut state = [0u8; 256];
        let mut units = [0u16; 8];
        let produced = unsafe {
            if GetKeyboardState(state.as_mut_ptr()) == 0 {
                return false;
            }
            // Flag 4 leaves the keyboard's dead-key state untouched.
            ToUnicodeEx(
                vk,
                scan,
                state.as_ptr(),
                units.as_mut_ptr(),
                units.len() as i32,
                4,
                GetKeyboardLayout(0),
            )
        };
        is_altgr_text(ctrl, right_alt, produced, units[0])
    }

    /// The character the layout gives a key with Shift and Caps Lock as they are, whatever
    /// Control and Alt say.
    fn shifted(vk: u32, scan: u32) -> Option<char> {
        let mut state = [0u8; 256];
        let mut units = [0u16; 8];
        let produced = unsafe {
            if GetKeyboardState(state.as_mut_ptr()) == 0 {
                return None;
            }
            // VK_CONTROL, VK_MENU and their left and right keys.
            for key in [0x11, 0x12, 0xa2, 0xa3, 0xa4, 0xa5] {
                state[key] = 0;
            }
            ToUnicodeEx(
                vk,
                scan,
                state.as_ptr(),
                units.as_mut_ptr(),
                units.len() as i32,
                4,
                GetKeyboardLayout(0),
            )
        };
        if produced == 0 {
            return None;
        }
        char::from_u32(units[0].into()).filter(|c| !c.is_control())
    }

    fn cursor(icon: CursorIcon) {
        let id = match icon {
            CursorIcon::Default => 32512,
            CursorIcon::Text => 32513,
            CursorIcon::Crosshair => 32515,
            CursorIcon::ResizeEW => 32644,
            CursorIcon::ResizeNS => 32645,
            CursorIcon::Grabbing => 32646,
            CursorIcon::NotAllowed => 32648,
            CursorIcon::Pointer | CursorIcon::Grab => 32649,
        };
        unsafe {
            SetCursor(LoadCursorW(null_mut(), id as *const u16));
        }
    }

    /// The largest size of a window is its screen without the task bar.
    fn maximize_into_work_area(hwnd: Handle, info: &mut MinMaxInfo) {
        let Ok(screen) = Win32WindowExecutor::monitor(hwnd) else {
            return;
        };
        let (all, work) = (&screen.monitor, &screen.work);
        info.max_place = WinPoint {
            x: work.left - all.left,
            y: work.top - all.top,
        };
        info.max_size = WinPoint {
            x: work.right - work.left,
            y: work.bottom - work.top,
        };
    }

    /// The smallest size of a window whose content is `min` points, with `scale` pixels each. With
    /// large text that can be more than the screen has: the window still fits on it then.
    fn keep_at_least(hwnd: Handle, min: crate::Size, scale: f32, info: &mut MinMaxInfo) {
        let mut rect = Rect {
            right: (min.width * scale).round() as i32,
            bottom: (min.height * scale).round() as i32,
            ..Default::default()
        };
        // SAFETY: a plain call, zero for a window that is gone.
        let style = unsafe { GetWindowLongPtrW(hwnd, GWL_STYLE) } as u32;
        if add_frame(&mut rect, style, windows_scale::physical(hwnd)).is_err() {
            return;
        }
        let (mut width, mut height) = (rect.right - rect.left, rect.bottom - rect.top);
        if let Ok(screen) = Win32WindowExecutor::monitor(hwnd) {
            width = width.min(screen.work.right - screen.work.left);
            height = height.min(screen.work.bottom - screen.work.top);
        }
        info.min_track.x = info.min_track.x.max(width);
        info.min_track.y = info.min_track.y.max(height);
    }

    /// `size` in the middle of the main screen without its task bar, and no larger than that.
    fn centered(size: Rect) -> Rect {
        const SPI_GETWORKAREA: u32 = 0x30;
        let mut area = Rect::default();
        // SAFETY: the call writes one rectangle.
        let ok = unsafe { SystemParametersInfoW(SPI_GETWORKAREA, 0, (&raw mut area).cast(), 0) };
        if ok == 0 { size } else { middle(size, area) }
    }

    fn middle(size: Rect, area: Rect) -> Rect {
        let (wide, high) = (area.right - area.left, area.bottom - area.top);
        let width = (size.right - size.left).min(wide);
        let height = (size.bottom - size.top).min(high);
        let left = area.left + (wide - width) / 2;
        let top = area.top + (high - height) / 2;
        Rect {
            left,
            top,
            right: left + width,
            bottom: top + height,
        }
    }

    /// A 32-bit top-down DIB section selected into a memory DC: the source of a layered
    /// window's per-pixel-alpha update.
    struct Surface {
        dc: Handle,
        bitmap: Handle,
        previous: Handle,
        bits: *mut u8,
        width: u32,
        height: u32,
    }

    impl Surface {
        fn new(width: u32, height: u32) -> Option<Self> {
            unsafe {
                let dc = CreateCompatibleDC(null_mut());
                if dc.is_null() {
                    return None;
                }
                let info = BitmapInfoHeader {
                    size: size_of::<BitmapInfoHeader>() as u32,
                    width: width as i32,
                    height: -(height as i32),
                    planes: 1,
                    bits: 32,
                    ..Default::default()
                };
                let mut bits: *mut c_void = null_mut();
                let bitmap = CreateDIBSection(dc, &info, 0, &mut bits, null_mut(), 0);
                if bitmap.is_null() || bits.is_null() {
                    DeleteDC(dc);
                    return None;
                }
                let previous = SelectObject(dc, bitmap);
                Some(Self {
                    dc,
                    bitmap,
                    previous,
                    bits: bits.cast(),
                    width,
                    height,
                })
            }
        }
    }

    impl Drop for Surface {
        fn drop(&mut self) {
            unsafe {
                SelectObject(self.dc, self.previous);
                DeleteObject(self.bitmap);
                DeleteDC(self.dc);
            }
        }
    }

    /// Copies the `rects` `(x, y, width, height)` of a `w` by `h` top-down BGRA frame to `dc`.
    ///
    /// # Safety
    /// `dc` must be a live device context and `data` a full `w * h * 4` frame.
    unsafe fn blit(dc: Handle, w: u32, h: u32, data: &[u8], rects: &[(u32, u32, u32, u32)]) {
        if data.len() != w as usize * h as usize * 4 {
            return;
        }
        for &(x, y, rw, rh) in rects {
            // GDI counts the source rows of a part from the bottom, also when the picture is
            // stored from the top. So the rows of the part are handed over as a picture of their
            // own: BI_RGB, DIB_RGB_COLORS, SRCCOPY.
            let Some(rows) = data.get(y as usize * w as usize * 4..) else {
                continue;
            };
            if rw == 0 || rh == 0 || y + rh > h {
                continue;
            }
            let info = BitmapInfoHeader {
                size: size_of::<BitmapInfoHeader>() as u32,
                width: w as i32,
                height: -(rh as i32),
                planes: 1,
                bits: 32,
                ..Default::default()
            };
            unsafe {
                StretchDIBits(
                    dc,
                    x as i32,
                    y as i32,
                    rw as i32,
                    rh as i32,
                    x as i32,
                    0,
                    rw as i32,
                    rh as i32,
                    rows.as_ptr().cast(),
                    &info,
                    0,
                    0x00cc0020,
                );
            }
        }
    }

    struct Window {
        id: WindowId,
        hwnd: Handle,
        host: Host,
        text: Utf16Input,
        /// Composed text and the caret.
        typing: typing::Typing,
        /// Period of the running frame timer in milliseconds; zero when none runs.
        timer: u32,
        /// The zoom it was last drawn with.
        zoom: f32,
        error: Option<String>,
        /// The smallest content the program allows, in points.
        min: Option<crate::Size>,
        /// Present only for panels, which are layered windows updated with per-pixel alpha.
        layered: Option<Surface>,
        /// Style and rectangle to restore when leaving fullscreen.
        windowed: Option<(isize, Rect)>,
        /// See [`Win32WindowExecutor::set_hide_on_close`].
        hide_on_close: bool,
        /// A user close asks the app first, as on the other desktops.
        guarded: bool,
        /// A widget took the pointer. The system takes it too, while a person drags an edge of
        /// the window, and that is not ours to give back.
        holds_pointer: bool,
        /// The finger that moves the window, which is the system's.
        moving: Option<u64>,
        takes_drops: bool,
        /// The widgets last heard that the pointer is inside.
        pointer_inside: bool,
        /// The system was asked for `WM_MOUSELEAVE`. It answers once.
        leave_asked: bool,
        /// Calls that dispatch messages, performed once the registry borrow has ended.
        actions: Vec<NativeAction>,
    }

    /// A Win32 request that re-enters the window procedure.
    enum NativeAction {
        /// Takes the window off the screen and the task bar without closing it.
        Hide,
        /// Runs the system's modal window move.
        MoveWindow,
        /// Moves the window to a place in its own pixels.
        Place(Rect),
        /// Title, chrome and control requests from the window handle.
        Apply(WindowUpdates),
    }

    // One blocking message pump per calling thread. Never hold an exclusive
    // reference across DefWindowProcW, which can dispatch nested messages.
    thread_local! {
        static WINDOWS: RefCell<Vec<Window>> = const { RefCell::new(Vec::new()) };
        /// Windows created and not yet destroyed on this thread.
        static LIVE: Cell<usize> = const { Cell::new(0) };
    }

    type Deferred = Box<dyn FnOnce(&mut Win32WindowExecutor) + Send>;
    static DEFERRED: std::sync::Mutex<Vec<Deferred>> = std::sync::Mutex::new(Vec::new());
    /// A live window of the running pump, which `defer` posts to (0 when none).
    static NOTIFY: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    thread_local! {
        /// Messages that arrived while the registry was borrowed, to be posted again.
        static POSTPONED: RefCell<Vec<(usize, u32, usize, isize)>> =
            const { RefCell::new(Vec::new()) };
    }

    fn postpone(hwnd: Handle, id: u32, w: usize, l: isize) {
        POSTPONED.with_borrow_mut(|messages| {
            messages.retain(|m| (m.0, m.1) != (hwnd as usize, id));
            messages.push((hwnd as usize, id, w, l));
        });
    }

    fn repost_postponed() {
        for (hwnd, id, w, l) in POSTPONED.take() {
            unsafe { PostMessageW(hwnd as Handle, id, w, l) };
        }
    }

    // A failed open or a stopped pump can drop a window before WM_DESTROY.
    // On normal close the system is already destroying it and detach clears hwnd.
    impl Drop for Window {
        fn drop(&mut self) {
            if !self.hwnd.is_null() {
                let hwnd = self.hwnd;
                self.detach();
                unsafe { DestroyWindow(hwnd) };
            }
        }
    }

    impl Window {
        fn detach(&mut self) {
            let hwnd = std::mem::replace(&mut self.hwnd, null_mut());
            if let Some(handle) = self.host.handle() {
                handle.close();
            }
            if self.takes_drops {
                dropping::stop(hwnd);
            }
            ax::shutdown(hwnd);
            if self.timer != 0 {
                unsafe { KillTimer(hwnd, TIMER) };
            }
        }

        /// Answers `WM_PAINT`: the system lost part of the window, so the exposed rectangle is
        /// sent again from the host's current frame.
        fn paint(&mut self) {
            unsafe {
                // BeginPaint validates the update region and returns only its
                // bounding box. Preserve disjoint dirty rectangles first so
                // distant edits do not force a window-sized staging copy.
                let mut update: RegionData = std::mem::zeroed();
                let region = CreateRectRgn(0, 0, 0, 0);
                let mut parts = None;
                if !region.is_null() {
                    const COMPLEX_REGION: i32 = 3;
                    if GetUpdateRgn(self.hwnd, region, 0) == COMPLEX_REGION
                        && GetRegionData(region, size_of::<RegionData>() as u32, &mut update) != 0
                    {
                        parts = update.rects.get(..update.count as usize);
                    }
                    DeleteObject(region);
                }
                let mut paint: Paint = std::mem::zeroed();
                let dc = BeginPaint(self.hwnd, &mut paint);
                if !dc.is_null() {
                    let (w, h, data) = self.host.pixels();
                    for r in parts.unwrap_or_else(|| std::slice::from_ref(&paint.rect)) {
                        let x = r.left.clamp(0, w as i32) as u32;
                        let y = r.top.clamp(0, h as i32) as u32;
                        let right = r.right.clamp(0, w as i32) as u32;
                        let bottom = r.bottom.clamp(0, h as i32) as u32;
                        if x < right && y < bottom {
                            blit(dc, w, h, data, &[(x, y, right - x, bottom - y)]);
                        }
                    }
                }
                EndPaint(self.hwnd, &paint);
            }
        }

        /// Paints a pending frame and sends only the rectangles it changed to the window.
        fn present(&mut self) {
            unsafe {
                let (w, h, rects, data) = self.host.paint_damage();
                if rects.is_empty() {
                    return;
                }
                let dc = GetDC(self.hwnd);
                if !dc.is_null() {
                    blit(dc, w, h, data, &rects);
                    ReleaseDC(self.hwnd, dc);
                }
            }
        }

        /// Pushes the host's premultiplied frame to a layered panel with `UpdateLayeredWindow`.
        fn present_layered(&mut self) {
            let (w, h, data) = self.host.paint();
            let stale = self
                .layered
                .as_ref()
                .is_none_or(|surface| (surface.width, surface.height) != (w, h));
            if stale {
                self.layered = Surface::new(w, h);
            }
            let Some(surface) = &self.layered else {
                self.error = Some("Could not allocate the panel surface".into());
                return;
            };
            let blend = Blend {
                op: 0, // AC_SRC_OVER
                flags: 0,
                alpha: 255,
                format: 1, // AC_SRC_ALPHA: premultiplied per-pixel alpha
            };
            let size = Extent {
                cx: w as i32,
                cy: h as i32,
            };
            let origin = WinPoint::default();
            // SAFETY: both pictures have `w * h` pixels of four bytes, and the surface is memory of
            // its own.
            unsafe {
                std::ptr::copy_nonoverlapping(data.as_ptr(), surface.bits, (w * h * 4) as usize);
                // ULW_ALPHA = 2; a null destination position keeps the window where it is.
                UpdateLayeredWindow(
                    self.hwnd,
                    null_mut(),
                    null(),
                    &size,
                    surface.dc,
                    &origin,
                    0,
                    &blend,
                    2,
                );
            }
        }

        /// Hit-test of the invisible resize border of a frameless window.
        fn border_hit(&self, l: isize) -> isize {
            const HTCLIENT: isize = 1;
            unsafe {
                if IsZoomed(self.hwnd) != 0 {
                    return HTCLIENT;
                }
                let mut r = Rect::default();
                if GetWindowRect(self.hwnd, &mut r) == 0 {
                    return HTCLIENT;
                }
                let (x, y) = (l as i16 as i32, (l >> 16) as i16 as i32);
                let border = (RESIZE_BORDER * self.host.scale()).round() as i32;
                let left = x < r.left + border;
                let right = x >= r.right - border;
                let top = y < r.top + border;
                let bottom = y >= r.bottom - border;
                match (left, right, top, bottom) {
                    (true, _, true, _) => 13,
                    (_, true, true, _) => 14,
                    (true, _, _, true) => 16,
                    (_, true, _, true) => 17,
                    (true, ..) => 10,
                    (_, true, ..) => 11,
                    (_, _, true, _) => 12,
                    (.., true) => 15,
                    _ => HTCLIENT,
                }
            }
        }
        /// Re-snapshots the UIA tree after layout; free until a UIA client first connects.
        fn refresh_accessibility(&mut self, force: bool) {
            if (force || ax::is_active(self.hwnd)) && !self.hwnd.is_null() {
                let (layout, focus) = self.host.accessibility_layout();
                ax::update(self.hwnd, &layout, focus);
            }
        }

        /// Performs actions queued by UIA pattern methods, then refreshes the snapshot.
        fn perform_accessibility_actions(&mut self) {
            for (target, action) in ax::take_actions(self.hwnd) {
                self.host.perform_accessibility_action(target, &action);
            }
            self.refresh_accessibility(false);
        }

        fn sync(&mut self) {
            // The program zoomed, or the person chose another text size: as many pixels as before, for fewer or more points. A screen with
            // other pixels tells the window itself.
            let zoom = windows_scale::zoom();
            if self.zoom != zoom {
                self.zoom = zoom;
                let scale = windows_scale::of(self.hwnd);
                if let Err(error) = self.host.set_scale_in_place(scale) {
                    self.error = Some(error);
                }
            }
            // SAFETY: plain questions about a window that lives as long as `self`.
            let unseen = unsafe {
                IsIconic(self.hwnd) != 0 || self.hide_on_close && IsWindowVisible(self.hwnd) == 0
            };
            self.host.set_unseen(unseen);
            unsafe {
                // Layout can discover animation work and change the tick period.
                let drawn = self.host.wants_frame();
                if drawn {
                    self.refresh_accessibility(false);
                    if matches!(self.host.kind(), WindowKind::Panel(_)) {
                        self.present_layered();
                    } else {
                        self.present();
                    }
                }
                if drawn && !self.host.input.blurred {
                    let caret = self.host.caret();
                    self.typing.follow(self.hwnd, caret);
                }
                let wanted = if self.host.input.armed {
                    self.host.tick_period().as_millis().max(1) as u32
                } else {
                    0
                };
                if wanted != self.timer {
                    if self.timer != 0 {
                        KillTimer(self.hwnd, TIMER);
                        self.timer = 0;
                    }
                    if wanted != 0 {
                        // SetTimer replaces an existing timer with the same id.
                        if SetTimer(self.hwnd, TIMER, wanted, null()) != 0 {
                            self.timer = wanted;
                        } else {
                            self.error = Some("Could not start Win32 frame timer".into());
                        }
                    }
                }
                let held = GetCapture() == self.hwnd;
                if self.host.input.capture.captured().is_some() {
                    if !held {
                        SetCapture(self.hwnd);
                    }
                    self.holds_pointer = true;
                } else if std::mem::take(&mut self.holds_pointer) && held {
                    ReleaseCapture();
                    // What was asked before the drag may have been dropped during it.
                    self.leave_asked = false;
                }
                // A drag goes on outside. Asking after it, with the pointer already outside,
                // is answered at once.
                if self.pointer_inside && !self.leave_asked && GetCapture() != self.hwnd {
                    let mut request = TrackMouse {
                        size: size_of::<TrackMouse>() as u32,
                        flags: 2, // TME_LEAVE
                        hwnd: self.hwnd,
                        hover: 0,
                    };
                    self.leave_asked = TrackMouseEvent(&mut request) != 0;
                }
            }
        }

        /// A place in pixels of the window as points.
        fn at(&self, x: i32, y: i32) -> Point {
            let scale = self.host.scale();
            Point::new(x as f32 / scale, y as f32 / scale)
        }

        /// The place a mouse message carries.
        fn point(&self, l: isize) -> Point {
            self.at(l as i16 as i32, (l >> 16) as i16 as i32)
        }

        /// Text that is being composed belongs to the field it was typed in.
        fn settle_typing(&mut self) {
            for event in self.typing.settle(self.hwnd) {
                self.host.dispatch(event);
            }
        }

        fn button(&mut self, id: u32, pos: Point) {
            let modifiers = modifiers();
            let button = match id {
                WM_LBUTTONDOWN..=WM_LBUTTONDBLCLK => MouseButton::Left,
                WM_RBUTTONDOWN..=WM_RBUTTONDBLCLK => MouseButton::Right,
                WM_MBUTTONDOWN..=WM_MBUTTONDBLCLK => MouseButton::Middle,
                _ => return,
            };
            if matches!(id, WM_LBUTTONUP | WM_RBUTTONUP | WM_MBUTTONUP) {
                self.host.dispatch(Event::PointerUp {
                    pos,
                    button,
                    modifiers,
                });
                return;
            }
            let mut handled = self.host.dispatch(Event::PointerDown {
                pos,
                button,
                modifiers,
            });
            if matches!(id, WM_LBUTTONDBLCLK | WM_RBUTTONDBLCLK | WM_MBUTTONDBLCLK) {
                handled |= self.host.dispatch(Event::MultiClick {
                    pos,
                    button,
                    modifiers,
                    count: 2,
                });
            }
            if button == MouseButton::Right {
                self.host.dispatch(Event::ContextMenu { pos });
            }
            // An unhandled press in a custom title bar band moves the window (HTCAPTION), a
            // second one soon after maximizes it or puts it back.
            if !handled && button == MouseButton::Left && self.host.is_title_bar(pos) {
                self.actions.push(if id == WM_LBUTTONDBLCLK {
                    NativeAction::Apply(WindowUpdates {
                        controls: vec![WindowControl::ToggleMaximize],
                        ..WindowUpdates::default()
                    })
                } else {
                    NativeAction::MoveWindow
                });
            }
        }

        /// Translates a `WM_POINTER*` message into a touch event. Only finger contacts are
        /// handled: mouse and pen pointers return `None`, so `DefWindowProc` keeps promoting
        /// them to the legacy `WM_MOUSE*` messages handled elsewhere. (`EnableMouseInPointer`
        /// is deliberately not called: it would route the mouse through this path too and
        /// change established mouse behavior.)
        ///
        /// A finger on the empty part of a title bar that the app draws is left to the system too.
        /// As a mouse it then moves the window, snaps it to an edge and maximizes it.
        fn touch(&mut self, id: u32, w: usize) -> Option<Event> {
            let pointer = u64::from((w & 0xffff) as u16);
            if self.moving == Some(pointer) {
                if matches!(id, WM_POINTERUP | WM_POINTERCAPTURECHANGED) {
                    self.moving = None;
                }
                return None;
            }
            if id == WM_POINTERCAPTURECHANGED {
                // The pointer is already gone, so there is no position to query. Unknown
                // identifiers (mouse, pen) are ignored by the gesture recognizer.
                return Some(Event::Touch {
                    id: pointer,
                    phase: TouchPhase::Cancelled,
                    pos: Point::new(0., 0.),
                });
            }
            let mut info: PointerInfo = unsafe { std::mem::zeroed() };
            if unsafe { GetPointerInfo(pointer as u32, &mut info) } == 0 || info.kind != PT_TOUCH {
                return None;
            }
            let mut p = WinPoint {
                x: info.pixel.x,
                y: info.pixel.y,
            };
            unsafe {
                ScreenToClient(self.hwnd, &mut p);
            }
            let pos = self.at(p.x, p.y);
            let phase = match id {
                _ if info.flags & POINTER_CANCELED != 0 => TouchPhase::Cancelled,
                WM_POINTERDOWN => TouchPhase::Started,
                WM_POINTERUP => TouchPhase::Ended,
                _ => TouchPhase::Moved,
            };
            if phase == TouchPhase::Started && self.host.is_window_at(pos) {
                self.moving = Some(pointer);
                return None;
            }
            self.host
                .set_pointer(u64::from(info.time), PointerKind::Touch);
            Some(Event::Touch {
                id: pointer,
                phase,
                pos,
            })
        }

        fn message(&mut self, id: u32, w: usize, l: isize) -> Option<isize> {
            let prev = self.host.input.cursor;
            let mut result = Some(0);
            if (WM_MOUSEMOVE..=WM_MOUSEHWHEEL).contains(&id) {
                let (time, kind) = message_pointer();
                self.host.set_pointer(time, kind);
            }
            if let Some(events) = self.typing.message(self.hwnd, id, l) {
                for event in events {
                    self.host.dispatch(event);
                }
                self.sync();
                return Some(0);
            }
            match id {
                WM_DESTROY => {
                    self.detach();
                    if !self.host.input.blurred {
                        self.host.dispatch(Event::FocusLost);
                    }
                    // The loop ends with its last window.
                    if LIVE.get() <= 1 {
                        unsafe { PostQuitMessage(0) };
                    }
                    LIVE.set(LIVE.get().saturating_sub(1));
                    return Some(0);
                }
                WM_WAKE => {
                    self.host.pump_wakes();
                    let mut updates = self.host.take_updates();
                    if self.host.kind() != WindowKind::Normal {
                        updates.chrome = None;
                    }
                    if !updates.is_empty() {
                        self.actions.push(NativeAction::Apply(updates));
                    }
                }
                WM_CLOSE if self.hide_on_close => {
                    self.actions.push(NativeAction::Hide);
                    return Some(0);
                }
                WM_CLOSE if self.guarded => {
                    self.host
                        .dispatch(Event::MenuAction(crate::CLOSE_REQUESTED.into()));
                }
                // No window has a menu bar, and Windows would keep the next letter or click for it.
                WM_SYSCOMMAND if w & 0xfff0 == SC_KEYMENU && l == 0 => return Some(0),
                WM_GETMINMAXINFO if self.min.is_some() || self.host.chrome().is_custom() => {
                    // SAFETY: with this message Windows passes its own structure, live until we
                    // return.
                    if let Some(info) = unsafe { (l as *mut MinMaxInfo).as_mut() } {
                        // Without a frame Windows would cover the task bar and push the edges out.
                        if self.host.chrome().is_custom() {
                            maximize_into_work_area(self.hwnd, info);
                        }
                        if let Some(min) = self.min {
                            keep_at_least(self.hwnd, min, self.host.scale(), info);
                        }
                    }
                    return Some(0);
                }
                WM_NCCALCSIZE if w != 0 && self.host.chrome().is_custom() => {
                    // The client area is the whole window: no system caption or border.
                    return Some(0);
                }
                // The system draws its old frame over the client area here, which is the whole
                // window.
                WM_NCPAINT if self.host.chrome().is_custom() => return Some(0),
                WM_NCACTIVATE if self.host.chrome().is_custom() => return Some(1),
                WM_NCHITTEST if self.host.chrome().is_custom() => {
                    return Some(self.border_hit(l));
                }
                WM_GETOBJECT if ax::is_root_request(l) => {
                    self.refresh_accessibility(true);
                    return Some(ax::get_object(self.hwnd, w, l));
                }
                ax::WM_AX_ACTION => self.perform_accessibility_actions(),
                WM_PAINT => {
                    self.paint();
                    self.refresh_accessibility(false);
                }
                WM_SIZE => {
                    if w != 1 {
                        // SIZE_MINIMIZED
                        if let Some(handle) = self.host.handle() {
                            handle.set_maximized(w == 2); // SIZE_MAXIMIZED
                        }
                        if let Err(error) =
                            self.host.resize(l as u16 as u32, (l >> 16) as u16 as u32)
                        {
                            self.error = Some(error);
                        }
                    }
                }
                WM_SETCURSOR if l as u16 == 1 => {
                    // HTCLIENT
                    cursor(prev);
                    return Some(1);
                }
                WM_SETTINGCHANGE => {
                    windows_scale::refresh_text_size();
                    // Transparency effects can change independently of motion.
                    self.host.dirty = true;
                    self.host.dispatch(Event::Tick { dt_ms: 0. });
                    if let Some(reduced) = reduced_motion() {
                        self.host.update_motion(reduced);
                    }
                    crate::locale::refresh();
                    // SPI_SETWORKAREA: the task bar came, went or moved.
                    if w == 0x2f {
                        self.host.dispatch(Event::ScreensChanged);
                    }
                    result = None;
                }
                WM_TIMER if w == TIMER && self.timer != 0 => self.host.tick(),
                WM_SETFOCUS => {
                    // The next frame puts the caret back.
                    self.host.dirty = true;
                    self.host.dispatch(Event::FocusGained);
                }
                WM_KILLFOCUS => {
                    self.text = Utf16Input::default();
                    self.settle_typing();
                    self.typing.leave();
                    self.host.dispatch(Event::FocusLost);
                }
                WM_MOUSEMOVE => {
                    self.pointer_inside = true;
                    self.host.dispatch(Event::PointerMove(self.point(l)));
                }
                WM_MOUSELEAVE => {
                    self.leave_asked = false;
                    if unsafe { GetCapture() } != self.hwnd {
                        self.pointer_inside = false;
                        self.host.dispatch(Event::PointerMove(OUTSIDE));
                    }
                }
                WM_LBUTTONDOWN..=WM_MBUTTONDBLCLK => {
                    if !matches!(id, WM_LBUTTONUP | WM_RBUTTONUP | WM_MBUTTONUP) {
                        self.settle_typing();
                    }
                    self.button(id, self.point(l));
                }
                // The side buttons of a mouse. Handled here, no command of the app follows it.
                WM_XBUTTONUP if matches!(w >> 16 & 0xffff, 1 | 2) => {
                    let forward = w >> 16 & 0xffff == 2;
                    let pos = self.point(l);
                    self.host.dispatch(Event::Navigate { pos, forward });
                    result = Some(1);
                }
                WM_MOUSEWHEEL | WM_MOUSEHWHEEL => {
                    let mut p = WinPoint {
                        x: l as i16 as i32,
                        y: (l >> 16) as i16 as i32,
                    };
                    unsafe {
                        ScreenToClient(self.hwnd, &mut p);
                    }
                    let step = (w >> 16) as i16 as f32 * WHEEL_STEP / 120.;
                    let (delta_x, delta_y) = if id == WM_MOUSEWHEEL {
                        (0., -step)
                    } else {
                        (step, 0.)
                    };
                    self.host.dispatch(Event::Scroll {
                        pos: self.at(p.x, p.y),
                        delta_x,
                        delta_y,
                        modifiers: modifiers(),
                    });
                }
                // The input method took the key and says what it means in messages of its own.
                WM_KEYDOWN if w as u32 == typing::VK_PROCESSKEY => return Some(0),
                WM_KEYDOWN | WM_SYSKEYDOWN
                    if types_altgr_text(w as u32, (l >> 16) as u32 & 0xff) =>
                {
                    // Unhandled, so the pump translates it and WM_CHAR commits the text.
                    return Some(0);
                }
                WM_KEYDOWN | WM_KEYUP | WM_SYSKEYDOWN | WM_SYSKEYUP => {
                    let vk = w as u32;
                    let modifiers = modifiers();
                    let key = if is_character_key(vk) {
                        let plain = if is_oem_key(vk) {
                            // MAPVK_VK_TO_CHAR = 2.
                            oem_character(vk, |vk| unsafe { MapVirtualKeyW(vk, 2) })
                        } else {
                            Some((vk as u8 as char).to_ascii_lowercase())
                        };
                        let scan = (l >> 16) as u32 & 0xff;
                        // VK_CAPITAL: the low bit says whether it is on.
                        let capital = unsafe { GetKeyState(0x14) } & 1 != 0;
                        character_key(plain, || shifted(vk, scan), scan, capital, modifiers)
                    } else {
                        translate_virtual_key(vk)
                    };
                    let keypad = is_keypad_virtual_key(w as u32, l & (1 << 24) != 0);
                    let event = if matches!(id, WM_KEYDOWN | WM_SYSKEYDOWN) {
                        Event::KeyDown {
                            key,
                            modifiers,
                            keypad,
                        }
                    } else {
                        Event::KeyUp { key, modifiers }
                    };
                    if self.host.dispatch(event) {
                        result = Some(1);
                    } else if matches!(id, WM_SYSKEYDOWN | WM_SYSKEYUP) {
                        result = None; // Preserve Alt+F4 and system menu behavior.
                    }
                }
                WM_CHAR => {
                    if let Some(c) = self.text.push(w as u16) {
                        let mut mods = modifiers();
                        // AltGr is reported as Ctrl+Alt on Windows.
                        if mods.alt {
                            mods.ctrl = false;
                        }
                        if let Some(text) = committed_text(mods, c.encode_utf8(&mut [0; 4])) {
                            self.host.dispatch(Event::TextInput(text));
                        }
                    }
                }
                WM_POINTERDOWN | WM_POINTERUPDATE | WM_POINTERUP | WM_POINTERCAPTURECHANGED => {
                    let event = self.touch(id, w)?;
                    self.host.dispatch(event);
                }
                WM_DPICHANGED => {
                    // The same points with other pixels, at the place the system suggests.
                    if let Err(error) = self
                        .host
                        .set_scale(windows_scale::factor((w & 0xffff) as u32))
                    {
                        self.error = Some(error);
                    }
                    if let Some(place) = unsafe { (l as *const Rect).as_ref() } {
                        self.actions.push(NativeAction::Place(*place));
                    }
                }
                WM_DISPLAYCHANGE => {
                    self.host.dispatch(Event::ScreensChanged);
                    result = None;
                }
                _ => return None,
            }
            if prev != self.host.input.cursor {
                cursor(self.host.input.cursor);
            }
            self.sync();
            result
        }
    }

    /// Applies title, chrome and control requests posted through the window handle. These
    /// calls send messages back to the window, so the registry must not be borrowed.
    fn apply_updates(hwnd: Handle, updates: WindowUpdates) {
        unsafe {
            if let Some(title) = updates.title {
                SetWindowTextW(hwnd, wide(&title).as_ptr());
            }
            if let Some(chrome) = updates.chrome {
                restyle(hwnd, &chrome);
            }
            for control in updates.controls {
                match control {
                    WindowControl::Close => {
                        PostMessageW(hwnd, WM_CLOSE, 0, 0);
                    }
                    WindowControl::Minimize => {
                        ShowWindow(hwnd, 6); // SW_MINIMIZE
                    }
                    WindowControl::ToggleMaximize => {
                        // SW_RESTORE when zoomed, SW_MAXIMIZE otherwise.
                        let command = if IsZoomed(hwnd) != 0 { 9 } else { 3 };
                        ShowWindow(hwnd, command);
                    }
                }
            }
        }
    }

    /// Gives the host the client size the window really has.
    fn follow_client_size(hwnd: Handle) {
        let mut rect = Rect::default();
        if unsafe { GetClientRect(hwnd, &mut rect) } == 0 {
            return;
        }
        WINDOWS.with(|slot| {
            let Ok(mut guard) = slot.try_borrow_mut() else {
                return;
            };
            let Some(window) = guard.iter_mut().find(|window| window.hwnd == hwnd) else {
                return;
            };
            let (width, height) = (rect.right.max(0) as u32, rect.bottom.max(0) as u32);
            let resize = std::panic::AssertUnwindSafe(|| {
                let resized = window.host.resize(width, height);
                window.sync();
                resized
            });
            match std::panic::catch_unwind(resize) {
                Ok(Ok(())) => {}
                Ok(Err(error)) => window.error = Some(error),
                Err(_) => window.error = Some("Widget panicked during a resize".into()),
            }
        });
    }

    fn perform(hwnd: Handle, actions: Vec<NativeAction>) {
        if actions.is_empty() {
            return;
        }
        for action in actions {
            match action {
                NativeAction::Hide => unsafe {
                    ShowWindow(hwnd, 0); // SW_HIDE
                },
                NativeAction::MoveWindow => unsafe {
                    ReleaseCapture();
                    SendMessageW(hwnd, WM_NCLBUTTONDOWN, 2, 0);
                    // Deliver anything queued while the move loop ran.
                    PostMessageW(hwnd, WM_WAKE, 0, 0);
                },
                NativeAction::Place(r) => unsafe {
                    // SWP_NOZORDER | SWP_NOACTIVATE
                    let (width, height) = (r.right - r.left, r.bottom - r.top);
                    SetWindowPos(hwnd, null_mut(), r.left, r.top, width, height, 0x14);
                },
                NativeAction::Apply(updates) => apply_updates(hwnd, updates),
            }
        }
        follow_client_size(hwnd);
    }

    /// An event of a drag from another program, at a place in pixels of the window.
    fn dragged(
        hwnd: Handle,
        phase: DragPhase,
        at: (i32, i32),
        payload: Option<DropPayload>,
    ) -> bool {
        WINDOWS.with(|slot| {
            // The person drags over a window that is busy in a message loop of its own.
            let Ok(mut guard) = slot.try_borrow_mut() else {
                return false;
            };
            let Some(window) = guard.iter_mut().find(|window| window.hwnd == hwnd) else {
                return false;
            };
            let pos = window.at(at.0, at.1);
            let taken = window.host.dispatch(Event::FileDrop {
                phase,
                pos,
                payload,
            });
            window.sync();
            taken
        })
    }

    unsafe extern "system" fn procedure(hwnd: Handle, id: u32, w: usize, l: isize) -> isize {
        // The text being composed is drawn by the content.
        let l = if id == typing::WM_IME_SETCONTEXT {
            l & !typing::OWN_WINDOW
        } else {
            l
        };
        if id == crate::platform::badge::windows::taskbar_button() {
            crate::platform::badge::windows::again();
        }
        // Both need the registry. DefWindowProc would destroy the window now, bypassing
        // the guard and reentering with WM_DESTROY while we still cannot borrow.
        if matches!(id, WM_DEFER | WM_CLOSE) && WINDOWS.with(|slot| slot.try_borrow_mut().is_err())
        {
            postpone(hwnd, id, w, l);
            return 0;
        }
        if id == WM_DEFER {
            // Run commands with no window borrowed: they open, move and close windows.
            let callbacks = match DEFERRED.lock() {
                Ok(mut queue) => std::mem::take(&mut *queue),
                Err(_) => Vec::new(),
            };
            if run_isolated(callbacks, &mut Win32WindowExecutor) {
                WINDOWS.with(|slot| {
                    if let Ok(mut windows) = slot.try_borrow_mut() {
                        if let Some(window) = windows.first_mut() {
                            window.error = Some("A deferred window command panicked".into());
                        }
                    }
                });
            }
            return 0;
        }
        // Creation messages arrive before the window is registered. User32 may also
        // reenter for cursor/capture changes or during a widget callback.
        let reply = WINDOWS.with(|slot| {
            let Ok(mut guard) = slot.try_borrow_mut() else {
                // A nested message loop inside a widget callback: these must not be lost.
                if matches!(id, WM_WAKE | WM_SIZE | WM_MOUSELEAVE) {
                    postpone(hwnd, id, w, l);
                }
                return None;
            };
            let window = guard.iter_mut().find(|window| window.hwnd == hwnd)?;
            let response =
                std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| window.message(id, w, l)));
            let response = match response {
                Ok(value) => value,
                Err(_) => {
                    window.error = Some("Widget panicked during Win32 message dispatch".into());
                    Some(0)
                }
            };
            Some((response, std::mem::take(&mut window.actions)))
        });
        let response = reply.and_then(|(response, actions)| {
            perform(hwnd, actions);
            repost_postponed();
            response
        });
        response.unwrap_or_else(|| unsafe { DefWindowProcW(hwnd, id, w, l) })
    }

    /// Keeps the window thread in a single-threaded COM apartment while UIA may call into it.
    struct ComApartment(bool);

    impl Drop for ComApartment {
        fn drop(&mut self) {
            if self.0 {
                ax::uninitialize_thread();
            }
        }
    }

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().filter(|u| *u != 0).chain([0]).collect()
    }

    /// Picks any live window for `defer` to post to, or 0 when none is left. Commands that found
    /// no window, or one that has closed since, are announced to the new one.
    fn refresh_notify() {
        let any = WINDOWS.with_borrow(|windows| {
            windows
                .iter()
                .find(|w| !w.hwnd.is_null())
                .map_or(0, |w| w.hwnd as usize)
        });
        NOTIFY.store(any, std::sync::atomic::Ordering::SeqCst);
        if any != 0 && DEFERRED.lock().is_ok_and(|queue| !queue.is_empty()) {
            unsafe { PostMessageW(any as Handle, WM_DEFER, 0, 0) };
        }
    }

    fn is_ours(hwnd: Handle) -> bool {
        WINDOWS.with_borrow(|windows| windows.iter().any(|w| w.hwnd == hwnd))
    }

    fn pump() -> Result<(), String> {
        loop {
            repost_postponed();
            if let Some(error) =
                WINDOWS.with_borrow_mut(|windows| windows.iter_mut().find_map(|w| w.error.take()))
            {
                return Err(error);
            }
            let removed = WINDOWS.with_borrow_mut(|windows| {
                let before = windows.len();
                windows.retain(|w| !w.hwnd.is_null());
                before != windows.len()
            });
            if removed {
                refresh_notify();
            }
            unsafe {
                let mut msg: Message = std::mem::zeroed();
                match GetMessageW(&mut msg, null_mut(), 0, 0) {
                    -1 => return Err(std::io::Error::last_os_error().to_string()),
                    0 => return Ok(()),
                    _ => {}
                }
                if matches!(msg.id, WM_KEYDOWN | WM_SYSKEYDOWN) && is_ours(msg.hwnd) {
                    // As on AppKit, a consumed key must not also commit text.
                    if DispatchMessageW(&msg) == 0 {
                        TranslateMessage(&msg);
                    }
                } else {
                    TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
            }
        }
    }

    fn win_error() -> WindowError {
        WindowError::CreationFailed(std::io::Error::last_os_error().to_string())
    }

    // Only a system caption has a non-client area. A custom title bar keeps
    // WS_THICKFRAME for resizing but WM_NCCALCSIZE gives the client every pixel.
    fn add_frame(rect: &mut Rect, style: u32, scale: f32) -> Result<(), WindowError> {
        const WS_CAPTION: u32 = 0x00c0_0000;
        if style & WS_CAPTION == WS_CAPTION {
            let dpi = (scale * 96.).round() as u32;
            if unsafe { AdjustWindowRectExForDpi(rect, style, 0, 0, dpi) } == 0 {
                return Err(win_error());
            }
        }
        Ok(())
    }

    /// Where the window's top-left must be so its client area starts at `at`.
    fn frame_origin(style: u32, at: Point) -> Result<(i32, i32), WindowError> {
        let mut rect = Rect::default();
        add_frame(&mut rect, style, windows_scale::scale())?;
        let (x, y) = (windows_scale::pixels(at.x), windows_scale::pixels(at.y));
        Ok((x.saturating_add(rect.left), y.saturating_add(rect.top)))
    }

    fn register_class(name: &[u16], instance: Handle) -> Result<(), String> {
        let class = Class {
            style: 8, // CS_DBLCLKS
            procedure,
            class_extra: 0,
            window_extra: 0,
            instance,
            icon: null_mut(),
            cursor: null_mut(),
            background: null_mut(),
            menu: null(),
            name: name.as_ptr(),
        };
        unsafe {
            if RegisterClassW(&class) == 0 {
                let error = std::io::Error::last_os_error();
                if error.raw_os_error() != Some(1410) {
                    // ERROR_CLASS_ALREADY_EXISTS
                    return Err(error.to_string());
                }
            }
        }
        Ok(())
    }

    /// Creates one window, shows it and registers it with the message pump.
    fn open_window(
        settings: WindowSettings,
        content: WindowContent,
    ) -> Result<WindowId, WindowError> {
        let fail = |message: String| WindowError::CreationFailed(message);
        let id = settings.id.unwrap_or_else(WindowId::next);
        let chrome = settings.chrome;
        let kind = settings.kind;
        let position = settings.position;
        let (width, height) = (
            windows_scale::pixels(settings.width as f32),
            windows_scale::pixels(settings.height as f32),
        );
        let title = wide(&settings.title);
        let name = wide("RustyGuiWindow");
        let (style, ex_style) = match kind {
            WindowKind::Normal => (style_for(&chrome), 0),
            WindowKind::Panel(panel) => (
                STYLE_PANEL,
                WS_EX_LAYERED
                    | WS_EX_TOPMOST
                    | WS_EX_TOOLWINDOW
                    | if panel.focusable { 0 } else { WS_EX_NOACTIVATE }
                    | if panel.click_through {
                        WS_EX_TRANSPARENT
                    } else {
                        0
                    },
            ),
        };
        let mut rect = Rect {
            right: width,
            bottom: height,
            ..Default::default()
        };
        // Panels have their place among the points of the desktop, other windows follow the pixels
        // of the screen they are on.
        let _places = if kind == WindowKind::Normal {
            windows_scale::Places::screen()
        } else {
            windows_scale::Places::desktop()
        };
        let min = settings.min_size.filter(|_| kind == WindowKind::Normal);
        let mut host = Host::with_content(settings, content).map_err(fail)?;
        host.set_scale(windows_scale::scale()).map_err(fail)?;
        host.update_motion(reduced_motion().unwrap_or(false));
        unsafe {
            let instance = GetModuleHandleW(null());
            register_class(&name, instance).map_err(fail)?;
            add_frame(&mut rect, style, windows_scale::scale())?;
            // The system places only windows with its own frame. Others land in the corner.
            if kind == WindowKind::Normal && chrome.is_custom() && position.is_none() {
                rect = centered(rect);
            }
            let (x, y) = match position {
                Some(at) if kind != WindowKind::Normal => frame_origin(0, at)?,
                _ if kind == WindowKind::Normal && chrome.is_custom() => (rect.left, rect.top),
                _ => (i32::MIN, i32::MIN),
            };
            let hwnd = CreateWindowExW(
                ex_style,
                name.as_ptr(),
                title.as_ptr(),
                style,
                x,
                y,
                rect.right - rect.left,
                rect.bottom - rect.top,
                null_mut(),
                null_mut(),
                instance,
                null_mut(),
            );
            if hwnd.is_null() {
                return Err(fail(format!(
                    "CreateWindowExW failed: {}. Use HeadlessHost for headless rendering.",
                    std::io::Error::last_os_error()
                )));
            }
            let mut window = Window {
                id,
                hwnd,
                host,
                timer: 0,
                moving: None,
                takes_drops: false,
                zoom: 1.,
                text: Utf16Input::default(),
                typing: typing::Typing::default(),
                error: None,
                min,
                layered: None,
                windowed: None,
                hide_on_close: false,
                guarded: false,
                holds_pointer: false,
                pointer_inside: false,
                leave_asked: false,
                actions: Vec::new(),
            };
            if kind == WindowKind::Normal {
                // It opened on a screen with other pixels than the main one.
                let scale = windows_scale::physical(hwnd);
                if scale != window.host.scale() {
                    window.host.set_scale(scale).map_err(fail)?;
                }
            }
            if let Some(handle) = window.host.handle() {
                // PostMessageW is thread-safe; the address stays valid until `close()`.
                let address = hwnd as usize;
                let failed = handle.clone();
                handle.bind_native(std::sync::Arc::new(move || {
                    // A full message queue drops the post; let the next request try again.
                    if PostMessageW(address as Handle, WM_WAKE, 0, 0) == 0 {
                        failed.notify_failed();
                    }
                }));
            }
            round_corners(hwnd);
            tint_caption(hwnd, &chrome);
            window.takes_drops = dropping::take(hwnd, std::rc::Rc::new(dragged));
            window.sync();
            WINDOWS.with_borrow_mut(|windows| windows.push(window));
            LIVE.set(LIVE.get() + 1);
            if let Some(at) = position.filter(|_| kind == WindowKind::Normal) {
                if let Err(error) = Win32WindowExecutor.apply(id, WindowAction::MoveTo(at)) {
                    let failed = WINDOWS.with_borrow_mut(|windows| {
                        let index = windows.iter().position(|window| window.hwnd == hwnd)?;
                        Some(windows.remove(index))
                    });
                    if failed.is_some() {
                        LIVE.set(LIVE.get().saturating_sub(1));
                    }
                    return Err(error);
                }
            }
            refresh_notify();
            if kind == WindowKind::Normal && chrome.is_custom() {
                // The frame was computed before the window was registered: compute it again.
                SetWindowPos(hwnd, null_mut(), 0, 0, 0, 0, 0x37);
                follow_client_size(hwnd);
            }
            let passive = matches!(kind, WindowKind::Panel(p) if !p.focusable);
            ShowWindow(hwnd, if passive { 4 } else { 5 }); // SW_SHOWNOACTIVATE / SW_SHOW
            if kind != WindowKind::Normal && !passive {
                // Opened by a click on a window that takes no focus, the program is still behind
                // another one. Without the keyboard the panel would never hear that it lost it.
                SetForegroundWindow(hwnd);
            }
            UpdateWindow(hwnd);
            if kind != WindowKind::Normal {
                // Layered windows get no WM_PAINT: draw the first frame now.
                WINDOWS.with_borrow_mut(|windows| {
                    if let Some(window) = windows.iter_mut().find(|w| w.hwnd == hwnd) {
                        window.present_layered();
                    }
                });
            }
        }
        Ok(id)
    }

    /// Runs commands against the windows of a running Win32 message pump. Obtain one inside
    /// the pump through [`Win32WindowExecutor::defer`].
    pub struct Win32WindowExecutor;

    impl Win32WindowExecutor {
        /// Schedules `callback` on the pump thread. Call from any thread while it runs.
        pub fn defer<F: FnOnce(&mut Self) + Send + 'static>(callback: F) {
            if let Ok(mut queue) = DEFERRED.lock() {
                queue.push(Box::new(callback));
            }
            let target = NOTIFY.load(std::sync::atomic::Ordering::SeqCst);
            if target != 0 {
                unsafe { PostMessageW(target as Handle, WM_DEFER, 0, 0) };
            }
        }

        /// IDs of the open windows, in opening order.
        pub fn ids(&self) -> Vec<WindowId> {
            WINDOWS.with_borrow(|windows| {
                windows
                    .iter()
                    .filter(|w| !w.hwnd.is_null())
                    .map(|w| w.id)
                    .collect()
            })
        }

        /// Opens a window showing `content`.
        pub fn open_content(
            &mut self,
            settings: WindowSettings,
            content: WindowContent,
        ) -> Result<WindowId, WindowError> {
            open_window(settings, content)
        }

        /// Sends [`crate::CLOSE_REQUESTED`] for a user close so the app can ask about unsaved work.
        /// Hide-on-close takes precedence. [`WindowAction::Close`] always closes.
        pub fn set_close_guard(&mut self, id: WindowId, enabled: bool) -> Result<(), WindowError> {
            Self::with(id, |window| window.guarded = enabled)
        }

        /// Keeps a window alive when the person closes it: it leaves the screen and the task bar
        /// and still receives wakes. [`WindowAction::Focus`] brings it back, and so does turning
        /// this off. An explicit [`WindowAction::Close`] still closes.
        pub fn set_hide_on_close(
            &mut self,
            id: WindowId,
            enabled: bool,
        ) -> Result<(), WindowError> {
            let hwnd = Self::hwnd(id)?;
            let before = Self::with(id, |window| {
                std::mem::replace(&mut window.hide_on_close, enabled)
            })?;
            if before && !enabled && unsafe { IsWindowVisible(hwnd) } == 0 {
                self.apply(id, WindowAction::Focus)?;
            }
            Ok(())
        }

        fn hwnd(id: WindowId) -> Result<Handle, WindowError> {
            WINDOWS
                .with_borrow(|windows| windows.iter().find(|w| w.id == id).map(|w| w.hwnd))
                .filter(|hwnd| !hwnd.is_null())
                .ok_or(WindowError::UnknownWindow(id.0))
        }

        /// Runs `body` on the window with the registry borrowed. Never call a Win32 function
        /// that dispatches messages from inside it.
        fn with<R>(id: WindowId, body: impl FnOnce(&mut Window) -> R) -> Result<R, WindowError> {
            WINDOWS
                .with_borrow_mut(|windows| windows.iter_mut().find(|w| w.id == id).map(body))
                .ok_or(WindowError::UnknownWindow(id.0))
        }
    }

    impl WindowCommandExecutor for Win32WindowExecutor {
        fn create(&mut self, settings: WindowSettings) -> Result<WindowId, WindowError> {
            let scene = Scene::empty(settings.theme.palette.bg);
            self.open_content(settings, WindowContent::Scene(scene))
        }

        fn screenshot(&mut self, id: WindowId) -> Result<Pixmap, WindowError> {
            Self::with(id, |window| window.host.frame())
        }

        fn apply(&mut self, id: WindowId, action: WindowAction) -> Result<(), WindowError> {
            let hwnd = Self::hwnd(id)?;
            let _places = windows_scale::Places::of(hwnd);
            const SWP_NOSIZE: u32 = 0x1;
            const SWP_NOMOVE: u32 = 0x2;
            const SWP_NOZORDER: u32 = 0x4;
            const SWP_NOACTIVATE: u32 = 0x10;
            unsafe {
                match action {
                    WindowAction::Close => {
                        Self::with(id, |window| {
                            window.hide_on_close = false;
                            window.guarded = false;
                        })?;
                        PostMessageW(hwnd, WM_CLOSE, 0, 0);
                    }
                    WindowAction::Resize(size) => {
                        let style = GetWindowLongPtrW(hwnd, GWL_STYLE) as u32;
                        let scale = Self::with(id, |window| window.host.scale())?;
                        let mut rect = Rect {
                            right: (size.width * scale).round() as i32,
                            bottom: (size.height * scale).round() as i32,
                            ..Default::default()
                        };
                        if style == 0 {
                            return Err(win_error());
                        }
                        add_frame(&mut rect, style, windows_scale::physical(hwnd))?;
                        if SetWindowPos(
                            hwnd,
                            null_mut(),
                            0,
                            0,
                            rect.right - rect.left,
                            rect.bottom - rect.top,
                            SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE,
                        ) == 0
                        {
                            return Err(win_error());
                        }
                    }
                    WindowAction::SetTitle(title) => {
                        SetWindowTextW(hwnd, wide(&title).as_ptr());
                    }
                    WindowAction::Focus => {
                        // SW_RESTORE would also make a maximized window small again.
                        ShowWindow(hwnd, if IsIconic(hwnd) != 0 { 9 } else { 5 }); // SW_SHOW
                        SetForegroundWindow(hwnd);
                    }
                    WindowAction::RequestRedraw => {
                        Self::with(id, |window| {
                            window.host.dirty = true;
                            window.sync();
                        })?;
                    }
                    WindowAction::SetFullscreen(on) => Self::fullscreen(id, hwnd, on)?,
                    WindowAction::SetChrome(chrome) => {
                        let normal = Self::with(id, |window| {
                            window.host.set_chrome(chrome);
                            window.host.kind() == WindowKind::Normal
                        })?;
                        if normal {
                            restyle(hwnd, &chrome);
                        }
                    }
                    WindowAction::Minimize => {
                        ShowWindow(hwnd, 6); // SW_MINIMIZE
                    }
                    WindowAction::Maximize => {
                        ShowWindow(hwnd, 3); // SW_MAXIMIZE
                    }
                    WindowAction::MoveTo(at) => {
                        let style = GetWindowLongPtrW(hwnd, GWL_STYLE) as u32;
                        if style == 0 {
                            return Err(win_error());
                        }
                        let _places = windows_scale::Places::desktop();
                        let (x, y) = frame_origin(style, at)?;
                        if SetWindowPos(
                            hwnd,
                            null_mut(),
                            x,
                            y,
                            0,
                            0,
                            SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
                        ) == 0
                        {
                            return Err(win_error());
                        }
                    }
                    WindowAction::SetClickThrough(through) => {
                        let style = Self::with(id, |window| match window.host.kind() {
                            WindowKind::Panel(mut panel) => {
                                panel.click_through = through;
                                window.host.set_kind(WindowKind::Panel(panel));
                                true
                            }
                            WindowKind::Normal => false,
                        })?;
                        if !style {
                            return Err(WindowError::CreationFailed(
                                "Only panel windows can be click-through".into(),
                            ));
                        }
                        let ex_style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32;
                        let ex_style = if through {
                            ex_style | WS_EX_TRANSPARENT
                        } else {
                            ex_style & !WS_EX_TRANSPARENT
                        };
                        SetWindowLongPtrW(hwnd, GWL_EXSTYLE, ex_style as isize);
                    }
                }
            }
            Ok(())
        }
    }

    impl Win32WindowExecutor {
        fn monitor(hwnd: Handle) -> Result<MonitorInfo, WindowError> {
            let mut info = MonitorInfo {
                size: size_of::<MonitorInfo>() as u32,
                ..Default::default()
            };
            // MONITOR_DEFAULTTONEAREST = 2.
            if unsafe { GetMonitorInfoW(MonitorFromWindow(hwnd, 2), &mut info) } == 0 {
                return Err(WindowError::CreationFailed(
                    std::io::Error::last_os_error().to_string(),
                ));
            }
            Ok(info)
        }

        /// Enters or leaves borderless fullscreen on the window's monitor, remembering the
        /// windowed style and rectangle.
        fn fullscreen(id: WindowId, hwnd: Handle, on: bool) -> Result<(), WindowError> {
            unsafe {
                if on {
                    let mut rect = Rect::default();
                    if GetWindowRect(hwnd, &mut rect) == 0 {
                        return Err(win_error());
                    }
                    let style = GetWindowLongPtrW(hwnd, GWL_STYLE);
                    if style == 0 {
                        return Err(win_error());
                    }
                    let info = Self::monitor(hwnd)?;
                    let first = Self::with(id, |window| {
                        let first = window.windowed.is_none();
                        if first {
                            window.windowed = Some((style, rect));
                        }
                        first
                    })?;
                    if first {
                        let full = (STYLE_PANEL | 0x1000_0000) as isize;
                        if SetWindowLongPtrW(hwnd, GWL_STYLE, full) == 0 {
                            let error = win_error();
                            Self::with(id, |window| window.windowed = None)?;
                            return Err(error);
                        }
                        round_corners(hwnd);
                        let m = info.monitor;
                        // SWP_FRAMECHANGED | SWP_NOZORDER | SWP_NOACTIVATE
                        if SetWindowPos(
                            hwnd,
                            null_mut(),
                            m.left,
                            m.top,
                            m.right - m.left,
                            m.bottom - m.top,
                            0x34,
                        ) == 0
                        {
                            let error = win_error();
                            Self::fullscreen(id, hwnd, false)?;
                            return Err(error);
                        }
                    }
                } else if let Some((style, mut rect)) = Self::with(id, |window| window.windowed)? {
                    // A screen may have gone away during sleep. Keep screen coordinates
                    // for SetWindowPos and only relocate a completely lost window.
                    if MonitorFromRect(&rect, 0).is_null() {
                        rect = middle(rect, Self::monitor(hwnd)?.work);
                    }
                    if SetWindowLongPtrW(hwnd, GWL_STYLE, style) == 0 {
                        return Err(win_error());
                    }
                    round_corners(hwnd);
                    if SetWindowPos(
                        hwnd,
                        null_mut(),
                        rect.left,
                        rect.top,
                        rect.right - rect.left,
                        rect.bottom - rect.top,
                        0x34,
                    ) == 0
                    {
                        return Err(win_error());
                    }
                    Self::with(id, |window| window.windowed = None)?;
                }
            }
            Ok(())
        }
    }

    /// Opens Win32 windows and pumps messages until the last one closes. Windows may be
    /// normal or layered overlay panels.
    pub fn run_windows(
        windows: impl IntoIterator<Item = (WindowSettings, WindowContent)>,
    ) -> Result<(), String> {
        if WINDOWS.with(|slot| slot.try_borrow().map_or(true, |state| !state.is_empty())) {
            return Err("Win32 windows are already running on this thread".into());
        }
        let mut windows = windows.into_iter().peekable();
        if windows.peek().is_none() {
            return Ok(());
        }
        let _apartment = ComApartment(ax::initialize_thread());
        let _teardown = Teardown;
        let mut executor = Win32WindowExecutor;
        for (settings, content) in windows {
            executor
                .open_content(settings, content)
                .map_err(|e| e.to_string())?;
        }
        pump()
    }

    /// Destroys every window and closes its handle however the pump ends: WM_DESTROY, a
    /// failed open, an external WM_QUIT or a pump error.
    struct Teardown;

    impl Drop for Teardown {
        fn drop(&mut self) {
            drop(WINDOWS.take());
            POSTPONED.take();
            LIVE.set(0);
            NOTIFY.store(0, std::sync::atomic::Ordering::SeqCst);
        }
    }

    /// Opens a native Win32 widget window and pumps messages until it closes.
    pub fn run_window<W: Widget + 'static>(config: WindowConfig, widget: W) -> Result<(), String> {
        run_windows([(
            WindowSettings::from(config),
            WindowContent::Widget(Box::new(widget)),
        )])
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        /// Only the changed parts of a frame are sent. They once landed upside down in the window:
        /// a second toolbar stood below the first.
        #[test]
        fn a_changed_part_lands_where_it_belongs() {
            let (w, h) = (5_u32, 7_u32);
            let frame: Vec<u8> = (0..w * h).flat_map(|i| [i as u8 + 1, 0, 0, 0]).collect();
            let surface = Surface::new(w, h).expect("a picture in memory");
            let parts = [(1, 1, 3, 2), (0, 5, 5, 2)];
            unsafe { blit(surface.dc, w, h, &frame, &parts) };
            // SAFETY: the surface holds `w * h` pixels until it is dropped.
            let shown = unsafe { std::slice::from_raw_parts(surface.bits, (w * h * 4) as usize) };
            for y in 0..h {
                for x in 0..w {
                    let sent = parts
                        .iter()
                        .any(|p| (p.0..p.0 + p.2).contains(&x) && (p.1..p.1 + p.3).contains(&y));
                    let at = (y * w + x) as usize;
                    assert_eq!(
                        shown[at * 4],
                        if sent { frame[at * 4] } else { 0 },
                        "{x},{y}"
                    );
                }
            }
        }

        // `defer` belongs to the whole program, so only one test does this at a time.
        static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());

        #[test]
        fn quitting_the_pump_disconnects_the_screen_reader() {
            let _one = ONE
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            let (send, answer) = std::sync::mpsc::channel();
            Win32WindowExecutor::defer(move |ex| {
                let hwnd = Win32WindowExecutor::hwnd(ex.ids()[0]).expect("open");
                // A UIA root request, then an external quit without WM_CLOSE.
                unsafe { SendMessageW(hwnd, WM_GETOBJECT, 0, -25) };
                let _ = send.send((hwnd as usize, ax::is_active(hwnd)));
                unsafe { PostQuitMessage(0) };
            });
            let empty = WindowContent::Widget(Box::new(crate::widgets::Text::new("")));
            run_windows([(WindowSettings::default(), empty)]).expect("a window");
            let (hwnd, active) = answer.try_recv().expect("reader");
            assert!(active && !ax::is_active(hwnd as Handle));
        }

        /// Opens a window, runs `ask` with it before the first message and closes it again.
        fn in_a_window(
            ask: impl FnOnce(&mut Win32WindowExecutor, WindowId) -> bool + Send + 'static,
        ) {
            in_this_window(WindowSettings::default(), ask);
        }

        fn in_this_window(
            window: WindowSettings,
            ask: impl FnOnce(&mut Win32WindowExecutor, WindowId) -> bool + Send + 'static,
        ) {
            let _one = ONE
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            let (send, answer) = std::sync::mpsc::channel();
            Win32WindowExecutor::defer(move |ex| {
                if let Some(id) = ex.ids().first().copied() {
                    let _ = send.send(ask(ex, id));
                    let _ = ex.apply(id, WindowAction::Close);
                }
            });
            let empty = crate::widgets::Text::new("");
            run_windows([(window, WindowContent::Widget(Box::new(empty)))]).expect("a window");
            assert_eq!(answer.try_recv(), Ok(true));
        }

        /// Closing the window ended the app's own part and left its panel on the screen, because
        /// the command that makes closing hide it had been given before there was a window.
        #[test]
        fn a_command_given_before_the_first_window_runs_with_it() {
            in_a_window(|ex, id| ex.set_hide_on_close(id, true).is_ok());
        }

        #[test]
        fn a_close_in_a_nested_loop_still_waits_for_unsaved_work() {
            in_a_window(|ex, id| {
                let hwnd = Win32WindowExecutor::hwnd(id).expect("open");
                ex.set_close_guard(id, true).expect("guard");
                // A modal operation in a widget pumps messages while the host is borrowed.
                WINDOWS.with_borrow_mut(|_| unsafe { SendMessageW(hwnd, WM_CLOSE, 0, 0) });
                let mut rect = Rect::default();
                if unsafe { GetClientRect(hwnd, &mut rect) } == 0 {
                    // The destroyed window can no longer end the test's message loop.
                    unsafe { PostQuitMessage(0) };
                    return false;
                }
                repost_postponed();
                let mut msg: Message = unsafe { std::mem::zeroed() };
                // PM_REMOVE. Check the close really reaches the guard, without blocking.
                if unsafe { PeekMessageW(&mut msg, hwnd, WM_CLOSE, WM_CLOSE, 1) } == 0 {
                    return false;
                }
                unsafe { DispatchMessageW(&msg) };
                Win32WindowExecutor::hwnd(id).is_ok()
            });
        }

        /// A maximized window covered the task bar, and its edges were outside of the screen.
        #[test]
        fn a_maximized_window_without_a_frame_leaves_the_task_bar_free() {
            in_a_window(|ex, id| {
                let hwnd = Win32WindowExecutor::hwnd(id).expect("open");
                let chrome = WindowChrome::custom(40.);
                ex.apply(id, WindowAction::SetChrome(chrome))
                    .expect("no frame");
                ex.apply(id, WindowAction::Maximize).expect("large");
                let (mut is, mut free) = (Rect::default(), Rect::default());
                unsafe {
                    GetWindowRect(hwnd, &mut is);
                    SystemParametersInfoW(0x30, 0, (&raw mut free).cast(), 0);
                }
                let sides = |r: &Rect| (r.left, r.top, r.right, r.bottom);
                assert_eq!(sides(&is), sides(&free));
                true
            });
        }

        /// The person pulled a window down to half of what its program named as the smallest.
        #[test]
        fn a_window_stays_as_large_as_its_program_needs() {
            for chrome in [WindowChrome::default(), WindowChrome::custom(40.)] {
                let own = chrome.is_custom();
                let window = WindowSettings {
                    width: 420,
                    height: 320,
                    min_size: Some(crate::Size::new(400., 300.)),
                    chrome,
                    ..WindowSettings::default()
                };
                in_this_window(window, move |_, id| {
                    let hwnd = Win32WindowExecutor::hwnd(id).expect("open");
                    // What pulling an edge ends in, and dropping the window at the left edge of the
                    // screen when half of the screen is less: it begins there and is wider.
                    let pull = || {
                        let mut is = Rect::default();
                        unsafe {
                            SetWindowPos(hwnd, null_mut(), 0, 0, 200, 200, 0x14);
                            GetWindowRect(hwnd, &mut is);
                        }
                        follow_client_size(hwnd);
                        let size = Win32WindowExecutor::with(id, |w| w.host.size()).expect("open");
                        assert_eq!((is.left, is.top), (0, 0));
                        assert!((size.width - 400.).abs() < 1., "{size:?}");
                        assert!((size.height - 300.).abs() < 1., "{size:?}");
                    };
                    pull();
                    if own {
                        // The same points on a screen with more pixels for each.
                        let scale =
                            Win32WindowExecutor::with(id, |w| w.host.scale()).expect("open") + 0.5;
                        let dots = (scale * 96.) as usize;
                        let place = Rect {
                            right: 900,
                            bottom: 700,
                            ..Default::default()
                        };
                        let place = &raw const place as isize;
                        unsafe { SendMessageW(hwnd, WM_DPICHANGED, dots << 16 | dots, place) };
                        pull();
                    }
                    true
                });
            }
        }

        /// With large text the smallest size can be more than the screen has.
        #[test]
        fn a_window_that_needs_more_than_the_screen_still_fits_on_it() {
            let window = WindowSettings {
                min_size: Some(crate::Size::new(20000., 20000.)),
                chrome: WindowChrome::custom(40.),
                ..WindowSettings::default()
            };
            in_this_window(window, |ex, id| {
                let hwnd = Win32WindowExecutor::hwnd(id).expect("open");
                ex.apply(id, WindowAction::Maximize).expect("large");
                let (mut is, mut free) = (Rect::default(), Rect::default());
                unsafe {
                    GetWindowRect(hwnd, &mut is);
                    SystemParametersInfoW(0x30, 0, (&raw mut free).cast(), 0);
                }
                let sides = |r: &Rect| (r.left, r.top, r.right, r.bottom);
                assert_eq!(sides(&is), sides(&free));
                true
            });
        }

        /// On a second screen with another scale everything was soft, because Windows stretched the
        /// picture.
        #[test]
        fn a_window_draws_with_the_pixels_of_the_screen_it_moves_to() {
            in_a_window(|ex, id| {
                // The suggested rectangle covers the whole window. With custom chrome that
                // is exactly the client area whose size we compare below.
                if ex
                    .apply(id, WindowAction::SetChrome(WindowChrome::custom(40.)))
                    .is_err()
                {
                    return false;
                }
                // A window stays smaller than the screen, which is small where nobody looks at it.
                let small = crate::Size::new(400., 300.);
                ex.apply(id, WindowAction::Resize(small)).expect("a size");
                let hwnd = Win32WindowExecutor::hwnd(id).expect("open");
                let look = || {
                    Win32WindowExecutor::with(id, |w| (w.host.scale(), w.host.size()))
                        .expect("open")
                };
                let (before, points) = look();
                assert!((points.width - small.width).abs() < 1.);
                assert!((points.height - small.height).abs() < 1.);
                let scale = before + 0.5;
                let place = Rect {
                    left: 10,
                    top: 10,
                    right: 10 + (points.width * scale).round() as i32,
                    bottom: 10 + (points.height * scale).round() as i32,
                };
                let dots = (scale * 96.) as usize;
                unsafe {
                    SendMessageW(
                        hwnd,
                        WM_DPICHANGED,
                        dots | dots << 16,
                        (&raw const place) as isize,
                    )
                };
                let (after, now) = look();
                assert_eq!(after, scale);
                (now.width - points.width).abs() < 1. && (now.height - points.height).abs() < 1.
            });
        }

        /// Dragging an edge did nothing: the system holds the pointer while it does that, and
        /// the first new size let go of it.
        #[test]
        fn a_new_size_leaves_the_pointer_to_who_holds_it() {
            in_a_window(|ex, id| {
                let hwnd = Win32WindowExecutor::hwnd(id).expect("open");
                unsafe { SetCapture(hwnd) };
                let size = crate::Size::new(500., 400.);
                ex.apply(id, WindowAction::Resize(size)).expect("a size");
                unsafe { GetCapture() == hwnd }
            });
        }

        /// A row stayed lit after the pointer had left the window.
        #[test]
        fn a_hover_ends_when_the_pointer_leaves_but_a_drag_goes_on() {
            in_a_window(|_, id| {
                let hwnd = Win32WindowExecutor::hwnd(id).expect("open");
                let inside_after = |id, l| {
                    unsafe { SendMessageW(hwnd, id, 0, l) };
                    WINDOWS.with_borrow(|all| {
                        all.iter()
                            .find(|w| w.hwnd == hwnd)
                            .is_some_and(|w| w.pointer_inside)
                    })
                };
                assert!(inside_after(WM_MOUSEMOVE, (10 << 16) | 10));
                unsafe { SetCapture(hwnd) };
                assert!(inside_after(WM_MOUSELEAVE, 0), "still dragging");
                unsafe { ReleaseCapture() };
                !inside_after(WM_MOUSELEAVE, 0)
            });
        }

        #[test]
        fn leaving_fullscreen_after_unplugging_a_monitor_restores_a_visible_window() {
            in_a_window(|ex, id| {
                let hwnd = Win32WindowExecutor::hwnd(id).expect("open");
                ex.apply(id, WindowAction::SetFullscreen(true))
                    .expect("full");
                // Simulate the saved monitor disappearing without changing the test desktop.
                Win32WindowExecutor::with(id, |window| {
                    let (_, rect) = window.windowed.as_mut().expect("saved position");
                    *rect = Rect {
                        left: 30000,
                        top: 30000,
                        right: 30500,
                        bottom: 30400,
                    };
                })
                .expect("open");
                ex.apply(id, WindowAction::SetFullscreen(false))
                    .expect("restore");
                !unsafe { MonitorFromWindow(hwnd, 0) }.is_null()
            });
        }

        #[test]
        fn a_window_without_a_place_opens_in_the_middle_and_fits() {
            let area = || Rect {
                left: 0,
                top: 40,
                right: 1000,
                bottom: 740,
            };
            let size = |right, bottom| Rect {
                right,
                bottom,
                ..Default::default()
            };
            let sides = |r: Rect| (r.left, r.top, r.right, r.bottom);
            assert_eq!(sides(middle(size(600, 500), area())), (200, 140, 800, 640));
            assert_eq!(sides(middle(size(1280, 800), area())), (0, 40, 1000, 740));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn punctuation_keys_take_the_layout_character() {
        let layout = |vk| match vk {
            0xdb => u32::from('['),
            0xbd => u32::from('-'),
            // A dead key: the top bit is set.
            0xdc => 0x8000_0000 | u32::from('^'),
            _ => 0,
        };
        for (vk, key) in [
            (0xdb, Some('[')),
            (0xbd, Some('-')),
            (0xdc, Some('^')),
            (0xbe, None),
        ] {
            assert!(is_oem_key(vk) && is_character_key(vk));
            assert_eq!(oem_character(vk, layout), key);
        }
        assert!(!is_oem_key(0x41));
        assert!(!is_character_key(0x60), "keypad");
    }

    #[test]
    fn a_character_key_reports_what_the_other_systems_report() {
        let none = Modifiers::default();
        let shift = Modifiers {
            shift: true,
            ..none
        };
        let ctrl = Modifiers { ctrl: true, ..none };
        let both = Modifiers {
            ctrl: true,
            ..shift
        };
        for (plain, shifted, scan, capital, held, want) in [
            ('/', '?', 53, false, none, '/'),
            ('/', '?', 53, false, shift, '?'),
            ('/', '?', 53, false, both, '?'),
            ('r', 'R', 19, false, shift, 'R'),
            ('r', 'R', 19, false, both, 'r'),
            ('r', 'R', 19, true, none, 'R'),
            ('r', 'R', 19, true, ctrl, 'r'),
            // The key right of P on a Russian layout.
            ('х', 'Х', 26, false, ctrl, '['),
        ] {
            assert_eq!(
                character_key(Some(plain), || Some(shifted), scan, capital, held),
                Key::Character(want),
                "{plain} {held:?} capital {capital}"
            );
        }
    }

    #[test]
    fn altgr_that_types_is_not_a_shortcut() {
        let at = u16::from(b'@');
        assert!(is_altgr_text(true, true, 1, at));
        assert!(is_altgr_text(true, true, -1, 0), "dead key");
        assert!(!is_altgr_text(true, true, 0, 0), "no character");
        assert!(!is_altgr_text(true, true, 1, 0x11), "control code");
        assert!(!is_altgr_text(true, false, 1, at), "left Alt");
        assert!(!is_altgr_text(false, true, 1, at));
    }

    #[test]
    fn a_panicking_callback_does_not_stop_the_others() {
        let callbacks: Vec<Deferred<u32>> = vec![
            Box::new(|n| *n += 1),
            Box::new(|_| std::panic::resume_unwind(Box::new(()))),
            Box::new(|n| *n += 1),
        ];
        let mut ran = 0;
        assert!(run_isolated(callbacks, &mut ran));
        assert_eq!(ran, 2);
    }
}
