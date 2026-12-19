//! Native Win32 window backend and platform-independent keyboard translation.

use crate::Key;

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
        // F1-F12 and Insert as the same private-use characters the macOS layer produces.
        0x2d => Key::Character('\u{f727}'),
        0x70..=0x7b => Key::Character(char::from_u32(0xf704 + (vk - 0x70)).unwrap_or('\u{f704}')),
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
pub use win32::run_window;
#[cfg(target_os = "windows")]
#[path = "windows_dialogs.rs"]
mod dialogs_impl;
#[cfg(target_os = "windows")]
pub(in crate::platform) use dialogs_impl::blocking_dialog;

#[cfg(target_os = "windows")]
#[allow(clashing_extern_declarations)] // the shared `platform::win32` helpers declare some of these with integer handles
mod win32 {
    use super::{
        Utf16Input, is_keypad_virtual_key,
        shared::desktop::{FRAME_MS, Host, WHEEL_STEP},
        translate_virtual_key,
    };
    use crate::{
        DragPhase, DropPayload, Event, Modifiers, MouseButton, Point, Widget, WindowConfig,
        input::{CursorIcon, PointerKind, committed_text},
        platform::{WindowChrome, WindowControl, WindowUpdates},
    };
    use std::cell::RefCell;
    use std::ffi::{OsString, c_void};
    use std::os::windows::ffi::OsStringExt;
    use std::ptr::{null, null_mut};

    type Handle = *mut c_void;

    #[repr(C)]
    #[derive(Default)]
    struct WinPoint {
        x: i32,
        y: i32,
    }

    #[repr(C)]
    #[derive(Default)]
    struct Rect {
        left: i32,
        top: i32,
        right: i32,
        bottom: i32,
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
        fn RegisterClassW(class: *const Class) -> u16;
        fn AdjustWindowRect(rect: *mut Rect, style: u32, menu: i32) -> i32;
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
        fn TranslateMessage(msg: *const Message) -> i32;
        fn DispatchMessageW(msg: *const Message) -> isize;
        fn DefWindowProcW(hwnd: Handle, id: u32, w: usize, l: isize) -> isize;
        fn PostQuitMessage(code: i32);
        fn GetMessageTime() -> i32;
        fn GetMessageExtraInfo() -> isize;
        fn PostMessageW(hwnd: Handle, id: u32, w: usize, l: isize) -> i32;
        fn InvalidateRect(hwnd: Handle, rect: *const Rect, erase: i32) -> i32;
        fn BeginPaint(hwnd: Handle, paint: *mut Paint) -> Handle;
        fn EndPaint(hwnd: Handle, paint: *const Paint) -> i32;
        fn SetTimer(hwnd: Handle, id: usize, interval: u32, proc: *const c_void) -> usize;
        fn KillTimer(hwnd: Handle, id: usize) -> i32;
        fn ScreenToClient(hwnd: Handle, point: *mut WinPoint) -> i32;
        fn GetKeyState(key: i32) -> i16;
        fn GetCapture() -> Handle;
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
        fn SendMessageW(hwnd: Handle, id: u32, w: usize, l: isize) -> isize;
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
    }

    #[link(name = "shell32")]
    unsafe extern "system" {
        fn DragAcceptFiles(hwnd: Handle, accept: i32);
        fn DragQueryFileW(drop: Handle, index: u32, path: *mut u16, len: u32) -> u32;
        fn DragQueryPoint(drop: Handle, pos: *mut WinPoint) -> i32;
        fn DragFinish(drop: Handle);
    }

    const WM_DESTROY: u32 = 0x02;
    const WM_SIZE: u32 = 0x05;
    const WM_SETFOCUS: u32 = 0x07;
    const WM_KILLFOCUS: u32 = 0x08;
    const WM_CLOSE: u32 = 0x10;
    const WM_PAINT: u32 = 0x0f;
    const WM_NCCALCSIZE: u32 = 0x83;
    const WM_NCHITTEST: u32 = 0x84;
    const WM_NCLBUTTONDOWN: u32 = 0xa1;
    const WM_SETCURSOR: u32 = 0x20;
    const WM_KEYDOWN: u32 = 0x100;
    const WM_KEYUP: u32 = 0x101;
    const WM_CHAR: u32 = 0x102;
    const WM_SYSKEYDOWN: u32 = 0x104;
    const WM_SYSKEYUP: u32 = 0x105;
    const WM_TIMER: u32 = 0x113;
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
    const WM_MOUSEWHEEL: u32 = 0x20a;
    const WM_MOUSEHWHEEL: u32 = 0x20e;
    const WM_DROPFILES: u32 = 0x233;
    /// Posted from any thread by `WindowHandle` notifiers (`WM_APP + 1`).
    const WM_WAKE: u32 = 0x8001;
    const TIMER: usize = 1;
    /// `WS_OVERLAPPEDWINDOW`: the system frame and caption.
    const STYLE_NATIVE: u32 = 0x00cf0000;
    /// `WS_POPUP | WS_THICKFRAME | WS_SYSMENU | WS_MINIMIZEBOX | WS_MAXIMIZEBOX`: frameless
    /// (the client area is the whole window, see `WM_NCCALCSIZE`) but still resizable,
    /// snappable and minimizable.
    const STYLE_CUSTOM: u32 = 0x800f0000;
    /// Width of the invisible resize border of a frameless window, in pixels.
    const RESIZE_BORDER: i32 = 6;

    fn style_for(chrome: &WindowChrome) -> u32 {
        if chrome.is_custom() {
            STYLE_CUSTOM
        } else {
            STYLE_NATIVE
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

    fn point(l: isize) -> Point {
        Point::new(l as i16 as f32, (l >> 16) as i16 as f32)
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

    fn file_drop(handle: Handle) -> Event {
        let mut pos = WinPoint::default();
        let mut paths = Vec::new();
        unsafe {
            DragQueryPoint(handle, &mut pos);
            let count = DragQueryFileW(handle, u32::MAX, null_mut(), 0);
            for index in 0..count {
                let len = DragQueryFileW(handle, index, null_mut(), 0);
                let mut buffer = vec![0; len as usize + 1];
                let copied = DragQueryFileW(handle, index, buffer.as_mut_ptr(), len + 1);
                if copied > 0 {
                    paths.push(OsString::from_wide(&buffer[..copied as usize]).into());
                }
            }
            DragFinish(handle);
        }
        Event::FileDrop {
            phase: DragPhase::Drop,
            pos: Point::new(pos.x as f32, pos.y as f32),
            payload: Some(DropPayload::Files(paths)),
        }
    }

    struct Window {
        hwnd: Handle,
        host: Host,
        text: Utf16Input,
        timer: bool,
        error: Option<String>,
    }

    // One blocking message pump per calling thread. Never hold an exclusive
    // reference across DefWindowProcW, which can dispatch nested messages.
    thread_local! {
        static WINDOW: RefCell<Option<Window>> = const { RefCell::new(None) };
    }

    impl Window {
        fn paint(&mut self) {
            unsafe {
                let mut paint: Paint = std::mem::zeroed();
                let dc = BeginPaint(self.hwnd, &mut paint);
                if !dc.is_null() {
                    let (w, h, data) = self.host.paint();
                    let (w, h) = (w as i32, h as i32);
                    let info = BitmapInfoHeader {
                        size: size_of::<BitmapInfoHeader>() as u32,
                        width: w,
                        height: -h,
                        planes: 1,
                        bits: 32,
                        ..Default::default()
                    };
                    // BI_RGB, DIB_RGB_COLORS, SRCCOPY, top-down rows.
                    StretchDIBits(
                        dc,
                        0,
                        0,
                        w,
                        h,
                        0,
                        0,
                        w,
                        h,
                        data.as_ptr().cast(),
                        &info,
                        0,
                        0x00cc0020,
                    );
                }
                EndPaint(self.hwnd, &paint);
            }
        }

        /// Applies title, chrome and control requests posted through the window handle.
        fn apply(&mut self, updates: WindowUpdates) {
            unsafe {
                if let Some(title) = updates.title {
                    SetWindowTextW(self.hwnd, wide(&title).as_ptr());
                }
                if let Some(chrome) = updates.chrome {
                    // GWL_STYLE = -16; SWP_NOSIZE | NOMOVE | NOZORDER | NOACTIVATE | FRAMECHANGED.
                    SetWindowLongPtrW(self.hwnd, -16, (style_for(&chrome) | 0x10000000) as isize);
                    SetWindowPos(self.hwnd, null_mut(), 0, 0, 0, 0, 0x37);
                    tint_caption(self.hwnd, &chrome);
                }
                for control in updates.controls {
                    match control {
                        WindowControl::Close => {
                            PostMessageW(self.hwnd, WM_CLOSE, 0, 0);
                        }
                        WindowControl::Minimize => {
                            ShowWindow(self.hwnd, 6); // SW_MINIMIZE
                        }
                        WindowControl::ToggleMaximize => {
                            // SW_RESTORE when zoomed, SW_MAXIMIZE otherwise.
                            let command = if IsZoomed(self.hwnd) != 0 { 9 } else { 3 };
                            ShowWindow(self.hwnd, command);
                        }
                    }
                }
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
                let left = x < r.left + RESIZE_BORDER;
                let right = x >= r.right - RESIZE_BORDER;
                let top = y < r.top + RESIZE_BORDER;
                let bottom = y >= r.bottom - RESIZE_BORDER;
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

        fn sync(&mut self) {
            unsafe {
                if self.host.input.armed != self.timer {
                    if self.timer {
                        KillTimer(self.hwnd, TIMER);
                        self.timer = false;
                    } else {
                        self.timer = SetTimer(self.hwnd, TIMER, FRAME_MS, null()) != 0;
                        if !self.timer {
                            self.error = Some("Could not start Win32 frame timer".into());
                        }
                    }
                }
                if self.host.dirty {
                    InvalidateRect(self.hwnd, null(), 0);
                }
                let captured = GetCapture() == self.hwnd;
                if self.host.input.capture.captured().is_some() {
                    if !captured {
                        SetCapture(self.hwnd);
                    }
                } else if captured {
                    ReleaseCapture();
                }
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
            // An unhandled press in a custom title bar band moves the window (HTCAPTION).
            if !handled && id == WM_LBUTTONDOWN && self.host.is_title_bar(pos) {
                unsafe {
                    ReleaseCapture();
                    SendMessageW(self.hwnd, WM_NCLBUTTONDOWN, 2, 0);
                }
            }
        }

        fn message(&mut self, id: u32, w: usize, l: isize) -> Option<isize> {
            let prev = self.host.input.cursor;
            let mut result = Some(0);
            if (WM_MOUSEMOVE..=WM_MOUSEHWHEEL).contains(&id) {
                let (time, kind) = message_pointer();
                self.host.set_pointer(time, kind);
            }
            match id {
                WM_DESTROY => {
                    if let Some(handle) = self.host.handle() {
                        handle.close();
                    }
                    if !self.host.input.blurred {
                        self.host.dispatch(Event::FocusLost);
                    }
                    unsafe {
                        if self.timer {
                            KillTimer(self.hwnd, TIMER);
                        }
                        PostQuitMessage(0);
                    }
                    self.hwnd = null_mut();
                    return Some(0);
                }
                WM_WAKE => {
                    self.host.pump_wakes();
                    let updates = self.host.take_updates();
                    if !updates.is_empty() {
                        self.apply(updates);
                    }
                }
                WM_NCCALCSIZE if w != 0 && self.host.chrome().is_custom() => {
                    // The client area is the whole window: no system caption or border.
                    return Some(0);
                }
                WM_NCHITTEST if self.host.chrome().is_custom() => {
                    return Some(self.border_hit(l));
                }
                WM_PAINT => self.paint(),
                WM_SIZE => {
                    if w != 1 {
                        // SIZE_MINIMIZED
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
                WM_TIMER if w == TIMER && self.timer => self.host.tick(),
                WM_SETFOCUS => {
                    self.host.dispatch(Event::FocusGained);
                }
                WM_KILLFOCUS => {
                    self.text = Utf16Input::default();
                    self.host.dispatch(Event::FocusLost);
                }
                WM_MOUSEMOVE => {
                    self.host.dispatch(Event::PointerMove(point(l)));
                }
                WM_LBUTTONDOWN..=WM_MBUTTONDBLCLK => self.button(id, point(l)),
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
                        pos: Point::new(p.x as f32, p.y as f32),
                        delta_x,
                        delta_y,
                        modifiers: modifiers(),
                    });
                }
                WM_KEYDOWN | WM_KEYUP | WM_SYSKEYDOWN | WM_SYSKEYUP => {
                    let key = translate_virtual_key(w as u32);
                    let keypad = is_keypad_virtual_key(w as u32, l & (1 << 24) != 0);
                    let modifiers = modifiers();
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
                WM_DROPFILES => {
                    self.host.dispatch(file_drop(w as Handle));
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

    unsafe extern "system" fn procedure(hwnd: Handle, id: u32, w: usize, l: isize) -> isize {
        // Creation messages arrive before WINDOW is populated. User32 may also
        // reenter for cursor/capture changes or during a widget callback.
        let reply = WINDOW.with(|slot| {
            let mut guard = slot.try_borrow_mut().ok()?;
            let window = guard.as_mut().filter(|window| window.hwnd == hwnd)?;
            let response =
                std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| window.message(id, w, l)));
            match response {
                Ok(value) => value,
                Err(_) => {
                    window.error = Some("Widget panicked during Win32 message dispatch".into());
                    Some(0)
                }
            }
        });
        reply.unwrap_or_else(|| unsafe { DefWindowProcW(hwnd, id, w, l) })
    }

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().filter(|u| *u != 0).chain([0]).collect()
    }

    fn pump(hwnd: Handle) -> Result<(), String> {
        loop {
            if let Some(error) = WINDOW.with_borrow_mut(|slot| slot.as_mut()?.error.take()) {
                return Err(error);
            }
            unsafe {
                let mut msg: Message = std::mem::zeroed();
                match GetMessageW(&mut msg, null_mut(), 0, 0) {
                    -1 => return Err(std::io::Error::last_os_error().to_string()),
                    0 => return Ok(()),
                    _ => {}
                }
                if msg.hwnd == hwnd && msg.id == WM_KEYDOWN {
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

    /// Opens a native Win32 widget window and pumps messages until it closes.
    pub fn run_window<W: Widget + 'static>(config: WindowConfig, widget: W) -> Result<(), String> {
        if WINDOW.with(|slot| slot.try_borrow().map_or(true, |state| state.is_some())) {
            return Err("A Win32 window is already running on this thread".into());
        }
        let chrome = config.chrome;
        let style = style_for(&chrome);
        let name = wide("RustyGuiWindow");
        let title = wide(&config.title);
        let mut rect = Rect {
            right: config.width as i32,
            bottom: config.height as i32,
            ..Default::default()
        };
        let host = Host::new(config, widget)?;
        unsafe {
            let instance = GetModuleHandleW(null());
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
            if RegisterClassW(&class) == 0 {
                let error = std::io::Error::last_os_error();
                if error.raw_os_error() != Some(1410) {
                    // ERROR_CLASS_ALREADY_EXISTS
                    return Err(error.to_string());
                }
            }
            // A frameless window's client area is the whole window.
            if !chrome.is_custom() && AdjustWindowRect(&mut rect, style, 0) == 0 {
                return Err(std::io::Error::last_os_error().to_string());
            }
            let hwnd = CreateWindowExW(
                0,
                name.as_ptr(),
                title.as_ptr(),
                style,
                i32::MIN,
                i32::MIN,
                rect.right - rect.left,
                rect.bottom - rect.top,
                null_mut(),
                null_mut(),
                instance,
                null_mut(),
            );
            if hwnd.is_null() {
                return Err(format!(
                    "CreateWindowExW failed: {}. Use HeadlessHost for headless rendering.",
                    std::io::Error::last_os_error()
                ));
            }
            let mut window = Window {
                hwnd,
                host,
                timer: false,
                text: Utf16Input::default(),
                error: None,
            };
            if let Some(handle) = window.host.handle() {
                // PostMessageW is thread-safe; the address stays valid until `close()`.
                let address = hwnd as usize;
                handle.bind(std::sync::Arc::new(move || {
                    PostMessageW(address as Handle, WM_WAKE, 0, 0);
                }));
            }
            tint_caption(hwnd, &chrome);
            window.sync();
            WINDOW.set(Some(window));
            DragAcceptFiles(hwnd, 1);
            ShowWindow(hwnd, 5);
            UpdateWindow(hwnd);
            let result = pump(hwnd);
            // WM_DESTROY clears the handle. External WM_QUIT or pump errors
            // still require teardown, without posting another WM_QUIT.
            if let Some(window) = WINDOW.take() {
                if !window.hwnd.is_null() {
                    DestroyWindow(window.hwnd);
                }
            }
            result
        }
    }
}
