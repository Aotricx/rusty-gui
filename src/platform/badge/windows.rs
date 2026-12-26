//! A disc with the count over the app's button in the taskbar (`ITaskbarList3`).
use super::{Backend, overlay};
use crate::platform::pictures::com::{self, Guid};
use crate::platform::win32::{Hicon, Hwnd, destroy_icon, icon_from_rgba, small_icon_size, wide};
use std::ffi::c_void;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Mutex, OnceLock, PoisonError};

const CLSID_TASKBAR_LIST: Guid = Guid(
    0x56fd_f344,
    0xfd6d,
    0x11d0,
    [0x95, 0x8a, 0x00, 0x60, 0x97, 0xc9, 0xa0, 0x90],
);
const IID_TASKBAR_LIST_3: Guid = Guid(
    0xea1a_fb91,
    0x9e28,
    0x4b86,
    [0x90, 0xe9, 0x9e, 0x9f, 0x8a, 0x5e, 0xef, 0xaf],
);
/// Places in the table of `ITaskbarList3`.
const HR_INIT: usize = 3;
const SET_OVERLAY_ICON: usize = 18;
const GW_OWNER: u32 = 4;

#[link(name = "user32")]
unsafe extern "system" {
    fn RegisterWindowMessageW(name: *const u16) -> u32;
    fn EnumWindows(each: unsafe extern "system" fn(Hwnd, isize) -> i32, data: isize) -> i32;
    fn GetWindowThreadProcessId(hwnd: Hwnd, process: *mut u32) -> u32;
    fn IsWindowVisible(hwnd: Hwnd) -> i32;
    fn GetWindow(hwnd: Hwnd, which: u32) -> Hwnd;
}

/// What the icon shows. A window that opens later gets it as well, see [`again`].
static COUNT: AtomicUsize = AtomicUsize::new(0);

pub(super) struct Taskbar;

impl Backend for Taskbar {
    fn show(&self, count: usize) {
        COUNT.store(count, Ordering::Release);
        tell();
    }
}

/// The message a window gets when the taskbar has made a button for it, also after the taskbar
/// started anew.
pub(crate) fn taskbar_button() -> u32 {
    static MESSAGE: OnceLock<u32> = OnceLock::new();
    // SAFETY: a name that ends with a zero, read during the call.
    *MESSAGE
        .get_or_init(|| unsafe { RegisterWindowMessageW(wide("TaskbarButtonCreated").as_ptr()) })
}

/// Shows the count on a new button.
pub(crate) fn again() {
    if COUNT.load(Ordering::Acquire) > 0 {
        tell();
    }
}

/// The taskbar is another program and may answer late.
fn tell() {
    static ONE: Mutex<()> = Mutex::new(());
    let _ = std::thread::Builder::new()
        .name("app-badge".into())
        .spawn(|| {
            let _one = ONE.lock().unwrap_or_else(PoisonError::into_inner);
            let _com = com::Scope::enter();
            apply(COUNT.load(Ordering::Acquire));
        });
}

unsafe extern "system" fn collect(hwnd: Hwnd, list: isize) -> i32 {
    // SAFETY: `list` is the vector of `own_windows`, which waits for this. The rest are queries.
    unsafe {
        let mut process = 0;
        GetWindowThreadProcessId(hwnd, &mut process);
        if process == std::process::id()
            && IsWindowVisible(hwnd) != 0
            && GetWindow(hwnd, GW_OWNER) == 0
        {
            (*(list as *mut Vec<Hwnd>)).push(hwnd);
        }
    }
    1
}

fn own_windows() -> Vec<Hwnd> {
    let mut list: Vec<Hwnd> = Vec::new();
    // SAFETY: `collect` uses the vector only during this call.
    unsafe { EnumWindows(collect, (&raw mut list) as isize) };
    list
}

fn apply(count: usize) {
    // SAFETY: the class and interface of `shobjidl_core.h`, used by the places in its table.
    unsafe {
        let Ok(taskbar) = com::create(&CLSID_TASKBAR_LIST, &IID_TASKBAR_LIST_3) else {
            return;
        };
        let init: unsafe extern "system" fn(*mut c_void) -> i32 = taskbar.method(HR_INIT);
        if init(taskbar.0) < 0 {
            return;
        }
        let set: unsafe extern "system" fn(*mut c_void, Hwnd, Hicon, *const u16) -> i32 =
            taskbar.method(SET_OVERLAY_ICON);
        let size = small_icon_size();
        let icon = (count > 0)
            .then(|| icon_from_rgba(&overlay(count, size), size, size))
            .flatten();
        let said = wide(&count.to_string());
        for window in own_windows() {
            set(taskbar.0, window, icon.unwrap_or(0), said.as_ptr());
        }
        // The taskbar keeps a copy.
        if let Some(icon) = icon {
            destroy_icon(icon);
        }
    }
}
