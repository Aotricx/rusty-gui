//! Windows capture with GDI: `BitBlt` of the screen device context for displays and regions,
//! `PrintWindow` with `PW_RENDERFULLCONTENT` for single windows (covered or composited ones
//! included), `EnumWindows` and `EnumDisplayMonitors` for the lists.
//!
//! Places are in points of the main screen, and [`DisplayInfo::scale`] is its number of pixels per
//! point. Pictures have all pixels.

#![allow(clashing_extern_declarations)]

// SAFETY, for each `unsafe` block here without a reason of its own: a Win32 function is called with
// the signature of its header; handles are live or null, which it refuses with an error; out
// pointers and structures are live variables with their size set, and buffers are passed with their
// own length.

use super::{CaptureError, CaptureTarget, DisplayInfo, WindowInfo};
use crate::geometry::Rect;
use crate::paint::Pixmap;
use crate::platform::windows_scale;
use std::ffi::c_void;

type Handle = isize;

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct RectI {
    left: i32,
    top: i32,
    right: i32,
    bottom: i32,
}

#[repr(C)]
struct MonitorInfoEx {
    size: u32,
    monitor: RectI,
    work: RectI,
    flags: u32,
    device: [u16; 32],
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

type WindowProc = unsafe extern "system" fn(Handle, isize) -> i32;
type MonitorProc = unsafe extern "system" fn(Handle, Handle, *mut RectI, isize) -> i32;

#[link(name = "user32")]
unsafe extern "system" {
    fn EnumWindows(proc_: WindowProc, lparam: isize) -> i32;
    fn EnumDisplayMonitors(
        dc: Handle,
        clip: *const RectI,
        proc_: MonitorProc,
        lparam: isize,
    ) -> i32;
    fn GetMonitorInfoW(monitor: Handle, info: *mut MonitorInfoEx) -> i32;
    fn GetWindowRect(hwnd: Handle, rect: *mut RectI) -> i32;
    fn GetWindowTextW(hwnd: Handle, text: *mut u16, max: i32) -> i32;
    fn GetWindowThreadProcessId(hwnd: Handle, pid: *mut u32) -> u32;
    fn IsWindowVisible(hwnd: Handle) -> i32;
    fn IsIconic(hwnd: Handle) -> i32;
    fn GetWindowLongW(hwnd: Handle, index: i32) -> i32;
    fn GetDC(hwnd: Handle) -> Handle;
    fn ReleaseDC(hwnd: Handle, dc: Handle) -> i32;
    fn PrintWindow(hwnd: Handle, dc: Handle, flags: u32) -> i32;
}

#[link(name = "gdi32")]
unsafe extern "system" {
    fn CreateCompatibleDC(dc: Handle) -> Handle;
    fn CreateCompatibleBitmap(dc: Handle, w: i32, h: i32) -> Handle;
    fn SelectObject(dc: Handle, object: Handle) -> Handle;
    fn BitBlt(
        dst: Handle,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        src: Handle,
        sx: i32,
        sy: i32,
        rop: u32,
    ) -> i32;
    fn GetDIBits(
        dc: Handle,
        bitmap: Handle,
        start: u32,
        lines: u32,
        bits: *mut c_void,
        info: *mut BitmapInfoHeader,
        usage: u32,
    ) -> i32;
    fn DeleteObject(object: Handle) -> i32;
    fn DeleteDC(dc: Handle) -> i32;
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn OpenProcess(access: u32, inherit: i32, pid: u32) -> *mut c_void;
    fn QueryFullProcessImageNameW(
        process: *mut c_void,
        flags: u32,
        name: *mut u16,
        size: *mut u32,
    ) -> i32;
    fn CloseHandle(handle: *mut c_void) -> i32;
}

const SRCCOPY_CAPTUREBLT: u32 = 0x00CC_0020 | 0x4000_0000;
const PW_RENDERFULLCONTENT: u32 = 2;
const GWL_EXSTYLE: i32 = -20;
const WS_EX_TOOLWINDOW: i32 = 0x80;
const PROCESS_QUERY_LIMITED_INFORMATION: u32 = 0x1000;
const MONITORINFOF_PRIMARY: u32 = 1;
const BITMAP_ERROR: &str = "GDI could not create the capture bitmap";

fn rect_of(r: RectI) -> Rect {
    let at = windows_scale::point(r.left, r.top);
    let end = windows_scale::point(r.right, r.bottom);
    Rect::new(at.x, at.y, end.x - at.x, end.y - at.y)
}

/// Every monitor, the part of it beside the taskbar, and whether it is the first one.
fn monitors() -> Vec<(RectI, RectI, bool)> {
    unsafe extern "system" fn collect(
        monitor: Handle,
        _: Handle,
        _: *mut RectI,
        out: isize,
    ) -> i32 {
        // SAFETY: `out` is the `Vec` passed below.
        let list = unsafe { &mut *(out as *mut Vec<(RectI, RectI, bool)>) };
        let mut info = MonitorInfoEx {
            size: std::mem::size_of::<MonitorInfoEx>() as u32,
            monitor: RectI::default(),
            work: RectI::default(),
            flags: 0,
            device: [0; 32],
        };
        if unsafe { GetMonitorInfoW(monitor, &raw mut info) } != 0 {
            let primary = info.flags & MONITORINFOF_PRIMARY != 0;
            list.push((info.monitor, info.work, primary));
        }
        1
    }
    let _places = windows_scale::Places::desktop();
    let mut list = Vec::new();
    unsafe {
        EnumDisplayMonitors(0, std::ptr::null(), collect, (&raw mut list) as isize);
    }
    list
}

/// The part of the screen at `bounds` beside the taskbar.
pub(super) fn work_area(bounds: Rect) -> Rect {
    monitors()
        .into_iter()
        .find(|(monitor, ..)| rect_of(*monitor) == bounds)
        .map_or(bounds, |(_, work, _)| rect_of(work))
}

pub(super) fn displays() -> Result<Vec<DisplayInfo>, CaptureError> {
    let list = monitors();
    if list.is_empty() {
        return Err(CaptureError::Unavailable("no monitors".into()));
    }
    let mut out: Vec<DisplayInfo> = list
        .into_iter()
        .enumerate()
        .map(|(n, (r, _, primary))| DisplayInfo {
            id: n as u32 + 1,
            name: format!("Display {}", n + 1),
            bounds: rect_of(r),
            scale: windows_scale::scale(),
            primary,
        })
        .collect();
    out.sort_by_key(|d| !d.primary);
    Ok(out)
}

fn owner_of(pid: u32) -> String {
    let process = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
    if process.is_null() {
        return String::new();
    }
    let mut name = vec![0_u16; 1024];
    let mut size = name.len() as u32;
    let ok = unsafe { QueryFullProcessImageNameW(process, 0, name.as_mut_ptr(), &raw mut size) };
    unsafe { CloseHandle(process) };
    if ok == 0 {
        return String::new();
    }
    let path = String::from_utf16_lossy(&name[..size as usize]);
    let file = path.rsplit(['\\', '/']).next().unwrap_or("");
    file.strip_suffix(".exe").unwrap_or(file).to_string()
}

pub(super) fn windows() -> Result<Vec<WindowInfo>, CaptureError> {
    unsafe extern "system" fn collect(hwnd: Handle, out: isize) -> i32 {
        // SAFETY: `out` is the `Vec` passed to EnumWindows below.
        let list = unsafe { &mut *(out as *mut Vec<WindowInfo>) };
        if unsafe { IsWindowVisible(hwnd) } == 0
            || unsafe { GetWindowLongW(hwnd, GWL_EXSTYLE) } & WS_EX_TOOLWINDOW != 0
        {
            return 1;
        }
        let mut rect = RectI::default();
        if unsafe { GetWindowRect(hwnd, &raw mut rect) } == 0 || rect.right <= rect.left {
            return 1;
        }
        let mut text = [0_u16; 512];
        let len = unsafe { GetWindowTextW(hwnd, text.as_mut_ptr(), text.len() as i32) };
        let mut pid = 0_u32;
        unsafe { GetWindowThreadProcessId(hwnd, &raw mut pid) };
        list.push(WindowInfo {
            id: hwnd as u64,
            title: String::from_utf16_lossy(&text[..len.max(0) as usize]),
            owner: owner_of(pid),
            owner_pid: pid,
            bounds: rect_of(rect),
            layer: 0,
            on_screen: unsafe { IsIconic(hwnd) } == 0,
        });
        1
    }
    let _places = windows_scale::Places::desktop();
    let mut list: Vec<WindowInfo> = Vec::new();
    // EnumWindows walks the top-level windows in z-order, front first.
    unsafe { EnumWindows(collect, (&raw mut list) as isize) };
    Ok(list)
}

/// Runs `draw` against a memory DC holding a `w`×`h` bitmap and reads the pixels back.
fn render(w: i32, h: i32, draw: impl FnOnce(Handle) -> bool) -> Result<Pixmap, CaptureError> {
    if w <= 0 || h <= 0 {
        return Err(CaptureError::NotFound);
    }
    unsafe {
        let screen = GetDC(0);
        let dc = CreateCompatibleDC(screen);
        let bitmap = CreateCompatibleBitmap(screen, w, h);
        if dc == 0 || bitmap == 0 {
            if bitmap != 0 {
                DeleteObject(bitmap);
            }
            if dc != 0 {
                DeleteDC(dc);
            }
            ReleaseDC(0, screen);
            return Err(CaptureError::Failed(BITMAP_ERROR.into()));
        }
        let old = SelectObject(dc, bitmap);
        let drew = draw(dc);
        let mut bgra = vec![0_u8; w as usize * h as usize * 4];
        let mut header = BitmapInfoHeader {
            size: std::mem::size_of::<BitmapInfoHeader>() as u32,
            width: w,
            height: -h, // top-down
            planes: 1,
            bit_count: 32,
            compression: 0,
            size_image: 0,
            x_ppm: 0,
            y_ppm: 0,
            clr_used: 0,
            clr_important: 0,
        };
        SelectObject(dc, old);
        let lines = GetDIBits(
            dc,
            bitmap,
            0,
            h as u32,
            bgra.as_mut_ptr().cast(),
            &raw mut header,
            0,
        );
        DeleteObject(bitmap);
        DeleteDC(dc);
        ReleaseDC(0, screen);
        if !drew || lines == 0 {
            return Err(CaptureError::Failed("GDI capture failed".into()));
        }
        let mut pixmap = Pixmap::with_physical_size(w as u32, h as u32, windows_scale::scale());
        for (dst, src) in pixmap.data.chunks_exact_mut(4).zip(bgra.chunks_exact(4)) {
            dst.copy_from_slice(&[src[2], src[1], src[0], 255]);
        }
        Ok(pixmap)
    }
}

pub(super) fn capture(target: &CaptureTarget) -> Result<Pixmap, CaptureError> {
    let _places = windows_scale::Places::desktop();
    match target {
        CaptureTarget::Display(id) => {
            let d = displays()?
                .into_iter()
                .find(|d| d.id == *id)
                .ok_or(CaptureError::NotFound)?;
            let [x, y, w, h] = [d.bounds.x, d.bounds.y, d.bounds.width, d.bounds.height]
                .map(windows_scale::pixels);
            render(w, h, |dc| unsafe {
                let screen = GetDC(0);
                let ok = BitBlt(dc, 0, 0, w, h, screen, x, y, SRCCOPY_CAPTUREBLT);
                ReleaseDC(0, screen);
                ok != 0
            })
        }
        CaptureTarget::Window(id) => {
            let hwnd = *id as Handle;
            let mut rect = RectI::default();
            if unsafe { GetWindowRect(hwnd, &raw mut rect) } == 0 {
                return Err(CaptureError::NotFound);
            }
            render(
                rect.right - rect.left,
                rect.bottom - rect.top,
                |dc| unsafe { PrintWindow(hwnd, dc, PW_RENDERFULLCONTENT) != 0 },
            )
        }
        _ => Err(CaptureError::Failed(
            "compose screens through capture_with".into(),
        )),
    }
}
