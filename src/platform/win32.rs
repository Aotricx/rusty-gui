//! Shared Win32 plumbing for the tray and notification backends: a message-only window on
//! its own thread, and icon creation from RGBA pixels. Compiled on Windows only.

// Handles are pointer-sized integers here; the window backend declares some of the same
// functions with raw pointers. The ABI is identical.
#![allow(clashing_extern_declarations)]

use std::ffi::c_void;
use std::io;
use std::os::windows::ffi::OsStrExt;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::mpsc;
use std::thread::JoinHandle;

pub(crate) type Hwnd = isize;
pub(crate) type Hicon = isize;

/// Window procedure body: `(hwnd, message, wparam, lparam) -> Some(result)` when handled.
pub(crate) type Handler = Box<dyn FnMut(Hwnd, u32, usize, isize) -> Option<isize>>;

#[repr(C)]
struct WndClassExW {
    size: u32,
    style: u32,
    proc_: unsafe extern "system" fn(Hwnd, u32, usize, isize) -> isize,
    cls_extra: i32,
    wnd_extra: i32,
    instance: isize,
    icon: isize,
    cursor: isize,
    background: isize,
    menu_name: *const u16,
    class_name: *const u16,
    icon_small: isize,
}

#[repr(C)]
pub(crate) struct Point {
    pub x: i32,
    pub y: i32,
}

#[repr(C)]
struct Msg {
    hwnd: Hwnd,
    message: u32,
    wparam: usize,
    lparam: isize,
    time: u32,
    pt: Point,
    private: u32,
}

#[repr(C)]
struct BitmapInfoHeader {
    size: u32,
    width: i32,
    height: i32,
    planes: u16,
    bit_count: u16,
    compression: u32,
    size_image: u32,
    x_ppm: i32,
    y_ppm: i32,
    clr_used: u32,
    clr_important: u32,
}

#[repr(C)]
struct BitmapInfo {
    header: BitmapInfoHeader,
    colors: [u32; 1],
}

#[repr(C)]
struct IconInfo {
    is_icon: i32,
    x_hotspot: u32,
    y_hotspot: u32,
    mask: isize,
    color: isize,
}

#[link(name = "user32")]
unsafe extern "system" {
    fn RegisterClassExW(class: *const WndClassExW) -> u16;
    fn UnregisterClassW(name: *const u16, instance: isize) -> i32;
    fn CreateWindowExW(
        ex_style: u32,
        class: *const u16,
        title: *const u16,
        style: u32,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        parent: Hwnd,
        menu: isize,
        instance: isize,
        param: *const c_void,
    ) -> Hwnd;
    fn DestroyWindow(hwnd: Hwnd) -> i32;
    fn DefWindowProcW(hwnd: Hwnd, msg: u32, w: usize, l: isize) -> isize;
    fn GetMessageW(msg: *mut Msg, hwnd: Hwnd, min: u32, max: u32) -> i32;
    fn TranslateMessage(msg: *const Msg) -> i32;
    fn DispatchMessageW(msg: *const Msg) -> isize;
    fn PostMessageW(hwnd: Hwnd, msg: u32, w: usize, l: isize) -> i32;
    fn PostQuitMessage(code: i32);
    fn GetDC(hwnd: Hwnd) -> isize;
    fn ReleaseDC(hwnd: Hwnd, dc: isize) -> i32;
    fn CreateIconIndirect(info: *const IconInfo) -> Hicon;
    fn DestroyIcon(icon: Hicon) -> i32;
    fn GetSystemMetrics(index: i32) -> i32;
}

#[link(name = "gdi32")]
unsafe extern "system" {
    fn CreateDIBSection(
        dc: isize,
        info: *const BitmapInfo,
        usage: u32,
        bits: *mut *mut c_void,
        section: isize,
        offset: u32,
    ) -> isize;
    fn CreateBitmap(w: i32, h: i32, planes: u32, bits: u32, data: *const c_void) -> isize;
    fn DeleteObject(object: isize) -> i32;
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetModuleHandleW(name: *const u16) -> isize;
}

const WM_CLOSE: u32 = 0x0010;
const WM_DESTROY: u32 = 0x0002;
const HWND_MESSAGE: Hwnd = -3;

/// UTF-16, NUL-terminated.
pub(crate) fn wide(s: &str) -> Vec<u16> {
    std::ffi::OsStr::new(s)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect()
}

/// A number the person set, from their part of the registry.
pub(crate) fn person_setting(path: &str, name: &str) -> Option<u32> {
    #[link(name = "advapi32")]
    unsafe extern "system" {
        fn RegGetValueW(
            key: isize,
            sub: *const u16,
            value: *const u16,
            flags: u32,
            kind: *mut u32,
            data: *mut c_void,
            size: *mut u32,
        ) -> i32;
    }
    const HKCU: isize = 0x8000_0001u32 as i32 as isize;
    const RRF_RT_REG_DWORD: u32 = 0x10;
    let (path, name) = (wide(path), wide(name));
    let mut found = 0u32;
    let mut size = size_of::<u32>() as u32;
    // SAFETY: both wide strings are terminated and the DWORD output is four bytes.
    let status = unsafe {
        RegGetValueW(
            HKCU,
            path.as_ptr(),
            name.as_ptr(),
            RRF_RT_REG_DWORD,
            std::ptr::null_mut(),
            (&raw mut found).cast(),
            &mut size,
        )
    };
    (status == 0).then_some(found)
}

/// Copies `s` into a fixed UTF-16 field, truncating and NUL-terminating.
pub(crate) fn fill_wide(dst: &mut [u16], s: &str) {
    let w: Vec<u16> = s.encode_utf16().collect();
    let n = w.len().min(dst.len().saturating_sub(1));
    dst[..n].copy_from_slice(&w[..n]);
    dst[n] = 0;
}

thread_local! {
    static HANDLER: std::cell::RefCell<Option<Handler>> = const { std::cell::RefCell::new(None) };
}

unsafe extern "system" fn proc_(hwnd: Hwnd, msg: u32, w: usize, l: isize) -> isize {
    let handled = HANDLER.with(|h| match h.try_borrow_mut() {
        Ok(mut slot) => slot.as_mut().and_then(|f| f(hwnd, msg, w, l)),
        Err(_) => None, // re-entered while handling: fall through to the default
    });
    match msg {
        WM_CLOSE => {
            // SAFETY: destroying our own window on its own thread.
            unsafe { DestroyWindow(hwnd) };
            0
        }
        WM_DESTROY => {
            // SAFETY: ends this thread's message loop.
            unsafe { PostQuitMessage(0) };
            0
        }
        _ => match handled {
            Some(r) => r,
            // SAFETY: forwarding unhandled messages with their original arguments.
            None => unsafe { DefWindowProcW(hwnd, msg, w, l) },
        },
    }
}

/// A hidden message-only window running its own message loop on a dedicated thread.
pub(crate) struct MessageWindow {
    hwnd: Hwnd,
    thread: Option<JoinHandle<()>>,
}

static SEQ: AtomicU32 = AtomicU32::new(0);

impl MessageWindow {
    /// Creates the window and builds its handler *on the window thread* with `make`,
    /// returning only once that has succeeded or failed.
    pub(crate) fn spawn(
        name: &str,
        make: impl FnOnce(Hwnd) -> Result<Handler, String> + Send + 'static,
    ) -> io::Result<Self> {
        let class = format!(
            "{name}-{}-{}",
            std::process::id(),
            SEQ.fetch_add(1, Ordering::Relaxed)
        );
        let (tx, rx) = mpsc::channel::<Result<Hwnd, String>>();
        let thread = std::thread::Builder::new()
            .name("rusty-gui-win32".into())
            .spawn(move || {
                let class_w = wide(&class);
                // SAFETY: standard window class / window creation on this thread; every
                // pointer refers to buffers alive for the calls.
                unsafe {
                    let instance = GetModuleHandleW(std::ptr::null());
                    let wc = WndClassExW {
                        size: std::mem::size_of::<WndClassExW>() as u32,
                        style: 0,
                        proc_,
                        cls_extra: 0,
                        wnd_extra: 0,
                        instance,
                        icon: 0,
                        cursor: 0,
                        background: 0,
                        menu_name: std::ptr::null(),
                        class_name: class_w.as_ptr(),
                        icon_small: 0,
                    };
                    if RegisterClassExW(&wc) == 0 {
                        let _ = tx.send(Err("RegisterClassExW failed".into()));
                        return;
                    }
                    let hwnd = CreateWindowExW(
                        0,
                        class_w.as_ptr(),
                        std::ptr::null(),
                        0,
                        0,
                        0,
                        0,
                        0,
                        HWND_MESSAGE,
                        0,
                        instance,
                        std::ptr::null(),
                    );
                    if hwnd == 0 {
                        UnregisterClassW(class_w.as_ptr(), instance);
                        let _ = tx.send(Err("CreateWindowExW failed".into()));
                        return;
                    }
                    match make(hwnd) {
                        Ok(handler) => HANDLER.with(|h| *h.borrow_mut() = Some(handler)),
                        Err(e) => {
                            DestroyWindow(hwnd);
                            UnregisterClassW(class_w.as_ptr(), instance);
                            let _ = tx.send(Err(e));
                            return;
                        }
                    }
                    let _ = tx.send(Ok(hwnd));
                    let mut msg: Msg = std::mem::zeroed();
                    while GetMessageW(&mut msg, 0, 0, 0) > 0 {
                        TranslateMessage(&msg);
                        DispatchMessageW(&msg);
                    }
                    HANDLER.with(|h| *h.borrow_mut() = None);
                    UnregisterClassW(class_w.as_ptr(), instance);
                }
            })?;
        match rx.recv() {
            Ok(Ok(hwnd)) => Ok(Self {
                hwnd,
                thread: Some(thread),
            }),
            Ok(Err(e)) => {
                let _ = thread.join();
                Err(io::Error::other(e))
            }
            Err(_) => Err(io::Error::other("the window thread died during start-up")),
        }
    }

    /// Posts a message to the window from any thread.
    pub(crate) fn post(&self, msg: u32, w: usize, l: isize) {
        // SAFETY: PostMessageW is thread-safe; a dead window just fails.
        unsafe { PostMessageW(self.hwnd, msg, w, l) };
    }
}

impl Drop for MessageWindow {
    fn drop(&mut self) {
        // The handler sees WM_CLOSE first (to delete its notify icon), then the window dies.
        self.post(WM_CLOSE, 0, 0);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

/// Averages `rgba` (w x h) down to `tw` x `th`. Upscaling repeats pixels.
fn resize(rgba: &[u8], w: u32, h: u32, tw: u32, th: u32) -> Vec<u8> {
    let mut out = vec![0u8; tw as usize * th as usize * 4];
    for ty in 0..th {
        for tx in 0..tw {
            let (x0, x1) = (
                tx * w / tw,
                ((tx + 1) * w).div_ceil(tw).max(tx * w / tw + 1).min(w),
            );
            let (y0, y1) = (
                ty * h / th,
                ((ty + 1) * h).div_ceil(th).max(ty * h / th + 1).min(h),
            );
            let (mut acc, mut alpha_sum, mut n) = ([0f32; 3], 0f32, 0f32);
            for y in y0..y1 {
                for x in x0..x1 {
                    let i = ((y * w + x) * 4) as usize;
                    let a = f32::from(rgba[i + 3]);
                    for c in 0..3 {
                        acc[c] += f32::from(rgba[i + c]) * a;
                    }
                    alpha_sum += a;
                    n += 1.0;
                }
            }
            let o = ((ty * tw + tx) * 4) as usize;
            if alpha_sum > 0.0 {
                for c in 0..3 {
                    out[o + c] = (acc[c] / alpha_sum).round() as u8;
                }
            }
            out[o + 3] = (alpha_sum / n).round() as u8;
        }
    }
    out
}

/// The notification-area icon size for this DPI (`SM_CXSMICON`).
pub(crate) fn small_icon_size() -> u32 {
    // SAFETY: plain metric query.
    let v = unsafe { GetSystemMetrics(49) };
    if v > 0 { v as u32 } else { 16 }
}

/// Creates an `HICON` (straight-alpha 32-bit) from RGBA, scaled to the tray size.
/// The caller owns it and must pass it to [`destroy_icon`].
pub(crate) fn icon_from_rgba(rgba: &[u8], w: u32, h: u32) -> Option<Hicon> {
    let size = small_icon_size();
    let scaled;
    let (pixels, w, h) = if (w, h) == (size, size) {
        (rgba, w, h)
    } else {
        scaled = resize(rgba, w, h, size, size);
        (scaled.as_slice(), size, size)
    };
    let info = BitmapInfo {
        header: BitmapInfoHeader {
            size: std::mem::size_of::<BitmapInfoHeader>() as u32,
            width: w as i32,
            height: -(h as i32),
            planes: 1,
            bit_count: 32,
            compression: 0,
            size_image: 0,
            x_ppm: 0,
            y_ppm: 0,
            clr_used: 0,
            clr_important: 0,
        },
        colors: [0],
    };
    // SAFETY: the DIB section's pixel buffer is `w * h * 4` bytes, written within bounds;
    // all GDI handles created here are released before returning.
    unsafe {
        let dc = GetDC(0);
        let mut bits: *mut c_void = std::ptr::null_mut();
        let color = CreateDIBSection(dc, &info, 0, &mut bits, 0, 0);
        ReleaseDC(0, dc);
        if color == 0 || bits.is_null() {
            return None;
        }
        let dst = std::slice::from_raw_parts_mut(bits.cast::<u8>(), pixels.len());
        for (d, s) in dst.chunks_exact_mut(4).zip(pixels.chunks_exact(4)) {
            d.copy_from_slice(&[s[2], s[1], s[0], s[3]]);
        }
        let mask = CreateBitmap(w as i32, h as i32, 1, 1, std::ptr::null());
        let icon = CreateIconIndirect(&IconInfo {
            is_icon: 1,
            x_hotspot: 0,
            y_hotspot: 0,
            mask,
            color,
        });
        DeleteObject(color);
        DeleteObject(mask);
        (icon != 0).then_some(icon)
    }
}

/// Releases an icon from [`icon_from_rgba`].
pub(crate) fn destroy_icon(icon: Hicon) {
    // SAFETY: the icon was created by `icon_from_rgba` and is destroyed once.
    unsafe { DestroyIcon(icon) };
}
