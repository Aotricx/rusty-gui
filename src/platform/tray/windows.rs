//! Windows notification-area icon through `Shell_NotifyIconW`.
//!
//! A hidden message-only window on its own thread receives the icon's callback messages
//! (version 4: `NIN_SELECT` for the primary button, `WM_CONTEXTMENU` for the menu); state
//! changes from other threads are posted to it. Compile-checked from Linux; needs a
//! Windows desktop to run.

// Handles are pointer-sized integers here; the window backend declares some of the same
// functions with raw pointers. The ABI is identical.
#![allow(clashing_extern_declarations)]

use super::{Backend, TrayConfig, TrayError, TrayEvent, TraySnapshot, action_is_enabled};
use crate::platform::dialogs::NativeMenuItem;
use crate::platform::events::EventSink;
use crate::platform::win32::{
    Handler, Hicon, Hwnd, MessageWindow, Point, destroy_icon, fill_wide, icon_from_rgba, wide,
};
use std::ffi::c_void;
use std::sync::{Arc, Mutex};

const WM_APP_CALLBACK: u32 = 0x8001;
const WM_APP_APPLY: u32 = 0x8002;
const WM_CONTEXTMENU: usize = 0x007B;
const NIN_SELECT: usize = 0x0400;
const NIN_KEYSELECT: usize = 0x0401;
const NIM_ADD: u32 = 0;
const NIM_MODIFY: u32 = 1;
const NIM_DELETE: u32 = 2;
const NIM_SETVERSION: u32 = 4;
const NIF_MESSAGE: u32 = 1;
const NIF_ICON: u32 = 2;
const NIF_TIP: u32 = 4;
const NIF_SHOWTIP: u32 = 0x80;
const MF_GRAYED: u32 = 1;
const MF_CHECKED: u32 = 8;
const MF_POPUP: u32 = 0x10;
const MF_SEPARATOR: u32 = 0x800;
const TPM_RIGHTBUTTON: u32 = 2;
const TPM_RETURNCMD: u32 = 0x100;
const WM_NULL: u32 = 0;
const MENU_BASE: usize = 1000;

#[repr(C)]
pub(crate) struct Guid([u8; 16]);

#[repr(C)]
pub(crate) struct NotifyIconData {
    pub size: u32,
    pub hwnd: Hwnd,
    pub id: u32,
    pub flags: u32,
    pub callback: u32,
    pub icon: Hicon,
    pub tip: [u16; 128],
    pub state: u32,
    pub state_mask: u32,
    pub info: [u16; 256],
    pub version_or_timeout: u32,
    pub info_title: [u16; 64],
    pub info_flags: u32,
    pub guid: Guid,
    pub balloon_icon: Hicon,
}

impl NotifyIconData {
    pub(crate) fn new(hwnd: Hwnd, id: u32) -> Self {
        // SAFETY: the structure is plain data for which all-zero is the documented
        // "unset" state.
        let mut d: NotifyIconData = unsafe { std::mem::zeroed() };
        d.size = std::mem::size_of::<NotifyIconData>() as u32;
        d.hwnd = hwnd;
        d.id = id;
        d
    }
}

#[link(name = "shell32")]
unsafe extern "system" {
    pub(crate) fn Shell_NotifyIconW(message: u32, data: *mut NotifyIconData) -> i32;
}

#[link(name = "user32")]
unsafe extern "system" {
    fn CreatePopupMenu() -> isize;
    fn DestroyMenu(menu: isize) -> i32;
    fn AppendMenuW(menu: isize, flags: u32, id: usize, label: *const u16) -> i32;
    fn TrackPopupMenu(
        menu: isize,
        flags: u32,
        x: i32,
        y: i32,
        reserved: i32,
        hwnd: Hwnd,
        rect: *const c_void,
    ) -> i32;
    fn GetCursorPos(pt: *mut Point) -> i32;
    fn SetForegroundWindow(hwnd: Hwnd) -> i32;
    fn PostMessageW(hwnd: Hwnd, msg: u32, w: usize, l: isize) -> i32;
    fn RegisterWindowMessageW(name: *const u16) -> u32;
}

const ICON_ID: u32 = 1;

fn add_items(menu: isize, items: &[NativeMenuItem], next: &mut usize, actions: &mut Vec<String>) {
    for item in items {
        // SAFETY: `menu` is a live popup menu; labels are NUL-terminated buffers.
        unsafe {
            match item {
                NativeMenuItem::Separator => {
                    AppendMenuW(menu, MF_SEPARATOR, 0, std::ptr::null());
                }
                NativeMenuItem::Action {
                    id,
                    label,
                    enabled,
                    checked,
                    ..
                } => {
                    let mut flags = 0;
                    if !*enabled {
                        flags |= MF_GRAYED;
                    }
                    if *checked {
                        flags |= MF_CHECKED;
                    }
                    actions.push(id.clone());
                    AppendMenuW(menu, flags, MENU_BASE + *next, wide(label).as_ptr());
                    *next += 1;
                }
                NativeMenuItem::Submenu { label, items } => {
                    let sub = CreatePopupMenu();
                    add_items(sub, items, next, actions);
                    // The submenu handle is owned by (and destroyed with) its parent.
                    AppendMenuW(menu, MF_POPUP, sub as usize, wide(label).as_ptr());
                }
            }
        }
    }
}

struct Wnd {
    data: NotifyIconData,
    icon: Option<Hicon>,
    shared: Arc<Mutex<TraySnapshot>>,
    sink: EventSink<TrayEvent>,
    taskbar_created: u32,
}

impl Wnd {
    fn refresh(&mut self, message: u32) {
        let state = self
            .shared
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .clone();
        let new_icon = icon_from_rgba(&state.icon.rgba, state.icon.width, state.icon.height);
        self.data.flags = NIF_MESSAGE | NIF_ICON | NIF_TIP | NIF_SHOWTIP;
        self.data.callback = WM_APP_CALLBACK;
        self.data.icon = new_icon.unwrap_or(0);
        fill_wide(&mut self.data.tip, &state.tooltip);
        // SAFETY: `data` is a fully initialised NOTIFYICONDATAW with a live window.
        unsafe {
            Shell_NotifyIconW(message, &mut self.data);
            if message == NIM_ADD {
                self.data.version_or_timeout = 4;
                Shell_NotifyIconW(NIM_SETVERSION, &mut self.data);
            }
        }
        if let Some(old) = self.icon.take() {
            destroy_icon(old);
        }
        self.icon = new_icon;
    }

    fn popup(&self, hwnd: Hwnd) {
        let menu_items = self
            .shared
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .menu
            .clone();
        if menu_items.is_empty() {
            return;
        }
        let mut actions = Vec::new();
        // SAFETY: standard popup-menu sequence on the window's own thread; the menu is
        // destroyed before returning.
        let chosen = unsafe {
            let menu = CreatePopupMenu();
            add_items(menu, &menu_items, &mut 0, &mut actions);
            let mut pt = Point { x: 0, y: 0 };
            GetCursorPos(&mut pt);
            // Required so the menu closes when the user clicks elsewhere.
            SetForegroundWindow(hwnd);
            let cmd = TrackPopupMenu(
                menu,
                TPM_RETURNCMD | TPM_RIGHTBUTTON,
                pt.x,
                pt.y,
                0,
                hwnd,
                std::ptr::null(),
            );
            PostMessageW(hwnd, WM_NULL, 0, 0);
            DestroyMenu(menu);
            cmd
        };
        if chosen >= MENU_BASE as i32 {
            if let Some(id) = actions.get(chosen as usize - MENU_BASE) {
                if action_is_enabled(&menu_items, id) {
                    (self.sink)(TrayEvent::MenuItem(id.clone()));
                }
            }
        }
    }
}

pub(super) struct WinBackend {
    window: MessageWindow,
    shared: Arc<Mutex<TraySnapshot>>,
}

pub(super) fn spawn(
    config: &TrayConfig,
    state: &TraySnapshot,
    sink: EventSink<TrayEvent>,
) -> Result<Box<dyn Backend>, TrayError> {
    let _ = config;
    let shared = Arc::new(Mutex::new(state.clone()));
    let for_window = shared.clone();
    let window = MessageWindow::spawn("RustyGuiTray", move |hwnd| {
        // SAFETY: registering a message name; the buffer outlives the call.
        let taskbar_created = unsafe { RegisterWindowMessageW(wide("TaskbarCreated").as_ptr()) };
        let mut wnd = Wnd {
            data: NotifyIconData::new(hwnd, ICON_ID),
            icon: None,
            shared: for_window,
            sink,
            taskbar_created,
        };
        wnd.refresh(NIM_ADD);
        let handler: Handler = Box::new(move |hwnd, msg, w, l| {
            if msg == WM_APP_CALLBACK {
                match (l as usize) & 0xFFFF {
                    NIN_SELECT | NIN_KEYSELECT | 0x0202 => (wnd.sink)(TrayEvent::Click),
                    WM_CONTEXTMENU | 0x0205 => wnd.popup(hwnd),
                    _ => {}
                }
                let _ = w;
                return Some(0);
            }
            if msg == WM_APP_APPLY {
                wnd.refresh(NIM_MODIFY);
                return Some(0);
            }
            if msg == wnd.taskbar_created {
                // Explorer restarted: the icon is gone, add it again.
                wnd.refresh(NIM_ADD);
                return Some(0);
            }
            if msg == 0x0010 {
                // WM_CLOSE: remove the icon before the window dies.
                // SAFETY: valid NOTIFYICONDATAW for our window.
                unsafe { Shell_NotifyIconW(NIM_DELETE, &mut wnd.data) };
                if let Some(icon) = wnd.icon.take() {
                    destroy_icon(icon);
                }
            }
            None
        });
        Ok(handler)
    })
    .map_err(|e| TrayError::Os(e.to_string()))?;
    Ok(Box::new(WinBackend { window, shared }))
}

impl Backend for WinBackend {
    fn apply(&self, state: &TraySnapshot) {
        *self.shared.lock().unwrap_or_else(|p| p.into_inner()) = state.clone();
        self.window.post(WM_APP_APPLY, 0, 0);
    }

    fn name(&self) -> &'static str {
        "windows"
    }
}
