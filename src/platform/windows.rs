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
        0x20 | 0x30..=0x39 | 0x41..=0x5a => Key::Character((vk as u8 as char).to_ascii_lowercase()),
        0x60..=0x69 => Key::Character((vk as u8 - 0x30) as char),
        _ => Key::Unknown,
    }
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
mod win32 {
    use super::{
        Utf16Input,
        shared::desktop::{FRAME_MS, Host, WHEEL_STEP},
        translate_virtual_key,
    };
    use crate::platform::windows_accessibility as ax;
    use crate::{
        DragPhase, DropPayload, Event, Modifiers, MouseButton, Point, TouchPhase, Widget,
        WindowConfig,
        input::{CursorIcon, committed_text},
        renderer::{PixelRect, crop_rect},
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
        fn GetUpdateRgn(hwnd: Handle, region: Handle, erase: i32) -> i32;
        fn InvalidateRect(hwnd: Handle, rect: *const Rect, erase: i32) -> i32;
        fn BeginPaint(hwnd: Handle, paint: *mut Paint) -> Handle;
        fn EndPaint(hwnd: Handle, paint: *const Paint) -> i32;
        fn SetTimer(hwnd: Handle, id: usize, interval: u32, proc: *const c_void) -> usize;
        fn KillTimer(hwnd: Handle, id: usize) -> i32;
        fn ScreenToClient(hwnd: Handle, point: *mut WinPoint) -> i32;
        fn GetKeyState(key: i32) -> i16;
        fn GetPointerInfo(id: u32, info: *mut PointerInfo) -> i32;
        fn GetCapture() -> Handle;
        fn SetCapture(hwnd: Handle) -> Handle;
        fn ReleaseCapture() -> i32;
        fn LoadCursorW(instance: Handle, name: *const u16) -> Handle;
        fn SetCursor(cursor: Handle) -> Handle;
    }

    #[link(name = "gdi32")]
    unsafe extern "system" {
        fn CreateRectRgn(left: i32, top: i32, right: i32, bottom: i32) -> Handle;
        fn DeleteObject(object: Handle) -> i32;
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
    }

    #[link(name = "shell32")]
    unsafe extern "system" {
        fn DragAcceptFiles(hwnd: Handle, accept: i32);
        fn DragQueryFileW(drop: Handle, index: u32, path: *mut u16, len: u32) -> u32;
        fn DragQueryPoint(drop: Handle, pos: *mut WinPoint) -> i32;
        fn DragFinish(drop: Handle);
    }

    const WM_GETOBJECT: u32 = 0x3d;
    const WM_DESTROY: u32 = 0x02;
    const WM_SIZE: u32 = 0x05;
    const WM_SETFOCUS: u32 = 0x07;
    const WM_KILLFOCUS: u32 = 0x08;
    const WM_PAINT: u32 = 0x0f;
    const WM_SETCURSOR: u32 = 0x20;
    const WM_KEYDOWN: u32 = 0x100;
    const WM_KEYUP: u32 = 0x101;
    const WM_CHAR: u32 = 0x102;
    const WM_SYSKEYDOWN: u32 = 0x104;
    const WM_SYSKEYUP: u32 = 0x105;
    const WM_SETTINGCHANGE: u32 = 0x1a;
    const WM_TIMER: u32 = 0x113;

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
    const WM_MOUSEWHEEL: u32 = 0x20a;
    const WM_MOUSEHWHEEL: u32 = 0x20e;
    const WM_DROPFILES: u32 = 0x233;
    const WM_POINTERUPDATE: u32 = 0x245;
    const WM_POINTERDOWN: u32 = 0x246;
    const WM_POINTERUP: u32 = 0x247;
    const WM_POINTERCAPTURECHANGED: u32 = 0x24c;
    /// `POINTER_INPUT_TYPE` value of a finger contact.
    const PT_TOUCH: u32 = 2;
    const TIMER: usize = 1;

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
        /// Reused staging buffer for the damaged sub-rectangle handed to GDI.
        scratch: Vec<u8>,
    }

    // One blocking message pump per calling thread. Never hold an exclusive
    // reference across DefWindowProcW, which can dispatch nested messages.
    thread_local! {
        static WINDOW: RefCell<Option<Window>> = const { RefCell::new(None) };
    }

    impl Window {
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
                    // Normally rendered in `sync`; this only covers state changed since.
                    if self.host.dirty {
                        if let Err(error) = self.host.render() {
                            self.error = Some(error);
                        }
                    }
                    let (w, h, data) = self.host.pixels();
                    for rect in parts.unwrap_or_else(|| std::slice::from_ref(&paint.rect)) {
                        let x0 = rect.left.clamp(0, w as i32) as u32;
                        let y0 = rect.top.clamp(0, h as i32) as u32;
                        let x1 = rect.right.clamp(0, w as i32) as u32;
                        let y1 = rect.bottom.clamp(0, h as i32) as u32;
                        if x0 < x1 && y0 < y1 {
                            let area = PixelRect {
                                x: x0,
                                y: y0,
                                width: x1 - x0,
                                height: y1 - y0,
                            };
                            let full = area.width == w && area.height == h;
                            let pixels: *const c_void = if full {
                                data.as_ptr().cast()
                            } else {
                                // Tightly packed copy: no ambiguity about DIB source origin.
                                crop_rect(data, w, &area, &mut self.scratch);
                                self.scratch.as_ptr().cast()
                            };
                            let info = BitmapInfoHeader {
                                size: size_of::<BitmapInfoHeader>() as u32,
                                width: area.width as i32,
                                height: -(area.height as i32),
                                planes: 1,
                                bits: 32,
                                ..Default::default()
                            };
                            // BI_RGB, DIB_RGB_COLORS, SRCCOPY, top-down rows.
                            StretchDIBits(
                                dc,
                                area.x as i32,
                                area.y as i32,
                                area.width as i32,
                                area.height as i32,
                                0,
                                0,
                                area.width as i32,
                                area.height as i32,
                                pixels,
                                &info,
                                0,
                                0x00cc0020,
                            );
                        }
                    }
                }
                EndPaint(self.hwnd, &paint);
            }
        }

        /// Re-snapshots the UIA tree after layout; free until a UIA client first connects.
        fn refresh_accessibility(&mut self, force: bool) {
            if (force || ax::is_active()) && !self.hwnd.is_null() {
                let (layout, focus) = self.host.accessibility_layout();
                ax::update(self.hwnd, &layout, focus);
            }
        }

        /// Performs actions queued by UIA pattern methods, then refreshes the snapshot.
        fn perform_accessibility_actions(&mut self) {
            for (target, action, center) in ax::take_actions() {
                self.host
                    .perform_accessibility_action(target, &action, center);
            }
            self.refresh_accessibility(false);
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
                    // Re-render only damaged tiles now, then invalidate just those rectangles
                    // so WM_PAINT blits sub-rectangles instead of the whole client area.
                    match self.host.render() {
                        Ok(()) => {
                            for r in self.host.damage_rects() {
                                let rect = Rect {
                                    left: r.x as i32,
                                    top: r.y as i32,
                                    right: (r.x + r.width) as i32,
                                    bottom: (r.y + r.height) as i32,
                                };
                                InvalidateRect(self.hwnd, &rect, 0);
                            }
                        }
                        Err(error) => self.error = Some(error),
                    }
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
            self.host.dispatch(Event::PointerDown {
                pos,
                button,
                modifiers,
            });
            if matches!(id, WM_LBUTTONDBLCLK | WM_RBUTTONDBLCLK | WM_MBUTTONDBLCLK) {
                self.host.dispatch(Event::MultiClick {
                    pos,
                    button,
                    modifiers,
                    count: 2,
                });
            }
            if button == MouseButton::Right {
                self.host.dispatch(Event::ContextMenu { pos });
            }
        }

        /// Translates a `WM_POINTER*` message into a touch event. Only finger contacts are
        /// handled: mouse and pen pointers return `None`, so `DefWindowProc` keeps promoting
        /// them to the legacy `WM_MOUSE*` messages handled elsewhere. (`EnableMouseInPointer`
        /// is deliberately not called: it would route the mouse through this path too and
        /// change established mouse behavior.)
        fn touch(&self, id: u32, w: usize) -> Option<Event> {
            let pointer = u64::from((w & 0xffff) as u16);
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
            let phase = match id {
                WM_POINTERDOWN => TouchPhase::Started,
                WM_POINTERUP => TouchPhase::Ended,
                _ => TouchPhase::Moved,
            };
            Some(Event::Touch {
                id: pointer,
                phase,
                pos: Point::new(p.x as f32, p.y as f32),
            })
        }

        fn message(&mut self, id: u32, w: usize, l: isize) -> Option<isize> {
            let prev = self.host.input.cursor;
            let mut result = Some(0);
            match id {
                WM_DESTROY => {
                    ax::shutdown(self.hwnd);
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
                    if let Some(reduced) = reduced_motion() {
                        self.host.update_motion(reduced);
                    }
                    result = None;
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
                    let modifiers = modifiers();
                    let event = if matches!(id, WM_KEYDOWN | WM_SYSKEYDOWN) {
                        Event::KeyDown { key, modifiers }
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
        const STYLE: u32 = 0x00cf0000; // WS_OVERLAPPEDWINDOW
        let name = wide("RustyGuiWindow");
        let title = wide(&config.title);
        let mut rect = Rect {
            right: config.width as i32,
            bottom: config.height as i32,
            ..Default::default()
        };
        let host = Host::new(config, widget, reduced_motion().unwrap_or(false))?;
        let _apartment = ComApartment(ax::initialize_thread());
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
            if AdjustWindowRect(&mut rect, STYLE, 0) == 0 {
                return Err(std::io::Error::last_os_error().to_string());
            }
            let hwnd = CreateWindowExW(
                0,
                name.as_ptr(),
                title.as_ptr(),
                STYLE,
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
                scratch: Vec::new(),
            };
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
