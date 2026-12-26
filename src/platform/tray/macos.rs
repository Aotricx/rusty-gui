//! macOS menu-bar status item (`NSStatusItem`) with an unread badge.
//!
//! AppKit objects live on the main thread only: [`spawn`] must be called there, and calls
//! from other threads are forwarded to the main queue (which needs the AppKit run loop to
//! be running, as it is inside `run_window`).

// SAFETY, for each `unsafe` block here without a reason of its own: `objc_msgSend` is cast to the
// signature the framework declares for the selector; a receiver is nil, which answers zero, or an
// object that AppKit, an autorelease pool or an owner here keeps alive for the call; pointers
// passed in outlive the call. All of it runs on the main thread.

use super::{Backend, TrayConfig, TrayError, TrayEvent, TrayIcon, TraySnapshot, action_is_enabled};
use crate::platform::dialogs::NativeMenuItem;
use crate::platform::events::EventSink;
use crate::platform::macos::{
    Id, MacWindowExecutor, Sel, YES, class_addMethod, cls, msg_id, msg_usize, msg_void,
    msg_void_bool, msg_void_id, nsstring, pthread_main_np, sel,
};
use crate::platform::macos_native::build_menu_for;
use std::cell::{Cell, RefCell};
use std::ffi::{CStr, c_char, c_void};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, Once};

#[link(name = "objc")]
unsafe extern "C" {
    fn objc_getClass(name: *const c_char) -> Id;
    fn objc_allocateClassPair(superclass: Id, name: *const c_char, extra: usize) -> Id;
    fn objc_registerClassPair(class: Id);
    fn object_getClass(obj: Id) -> Id;
    fn objc_msgSend();
}

/// Logical height of the icon in the menu bar, in points.
const ICON_POINTS: f64 = 18.0;

struct Live {
    item: Id,
    menu: Id,
    menu_items: Vec<NativeMenuItem>,
    sink: EventSink<TrayEvent>,
}

thread_local! {
    static LIVE: RefCell<Option<Live>> = const { RefCell::new(None) };
    static IN_MENU: Cell<bool> = const { Cell::new(false) };
}

static EXISTS: AtomicBool = AtomicBool::new(false);
static REGISTER: Once = Once::new();

fn on_main(work: impl FnOnce() + Send + 'static) {
    // SAFETY: plain libc query.
    if unsafe { pthread_main_np() } != 0 {
        work();
    } else {
        MacWindowExecutor::defer(move |_| work());
    }
}

#[repr(C)]
#[derive(Clone, Copy)]
struct Size {
    width: f64,
    height: f64,
}

/// Builds an `NSImage` (retained, caller releases) from `icon`.
///
/// # Safety
/// Main thread, AppKit running.
pub(crate) unsafe fn status_image(icon: &TrayIcon, template: bool) -> Id {
    unsafe {
        let png = crate::png::encode_rgba(icon.width, icon.height, &icon.rgba);
        let make: unsafe extern "C" fn(Id, Sel, *const u8, usize) -> Id =
            std::mem::transmute(objc_msgSend as *const c_void);
        let data = make(
            cls("NSData"),
            sel("dataWithBytes:length:"),
            png.as_ptr(),
            png.len(),
        );
        let init: unsafe extern "C" fn(Id, Sel, Id) -> Id =
            std::mem::transmute(objc_msgSend as *const c_void);
        let image = init(
            msg_id(cls("NSImage"), sel("alloc")),
            sel("initWithData:"),
            data,
        );
        if image.is_null() {
            return image;
        }
        let set_size: unsafe extern "C" fn(Id, Sel, Size) =
            std::mem::transmute(objc_msgSend as *const c_void);
        set_size(
            image,
            sel("setSize:"),
            Size {
                width: ICON_POINTS * f64::from(icon.width) / f64::from(icon.height),
                height: ICON_POINTS,
            },
        );
        msg_void_bool(image, sel("setTemplate:"), template as _);
        image
    }
}

/// Puts `icon` on a status item's button (title cleared), or the title when there is none.
///
/// # Safety
/// Main thread; `button` must be a live `NSStatusBarButton`.
pub(crate) unsafe fn set_button_icon(button: Id, icon: Option<(&TrayIcon, bool)>, title: &str) {
    unsafe {
        let image = icon.map_or(std::ptr::null_mut(), |(i, t)| status_image(i, t));
        if image.is_null() {
            msg_void_id(button, sel("setImage:"), std::ptr::null_mut());
            msg_void_id(button, sel("setTitle:"), nsstring(title));
        } else {
            msg_void_id(button, sel("setImage:"), image);
            msg_void_id(button, sel("setTitle:"), nsstring(""));
            let pos: unsafe extern "C" fn(Id, Sel, isize) =
                std::mem::transmute(objc_msgSend as *const c_void);
            pos(button, sel("setImagePosition:"), 1); // NSImageOnly
            msg_void(image, sel("release"));
        }
    }
}

unsafe fn string_of(s: Id) -> Option<String> {
    if s.is_null() {
        return None;
    }
    let p = unsafe { msg_id(s, sel("UTF8String")) }.cast::<c_char>();
    if p.is_null() {
        return None;
    }
    // SAFETY: `UTF8String` ends with a zero byte and lives as long as `s`.
    Some(unsafe { CStr::from_ptr(p) }.to_string_lossy().into_owned())
}

extern "C" fn tray_click(_this: Id, _cmd: Sel, _sender: Id) {
    if IN_MENU.get() {
        return;
    }
    unsafe {
        let app = msg_id(cls("NSApplication"), sel("sharedApplication"));
        let event = msg_id(app, sel("currentEvent"));
        let (kind, flags) = if event.is_null() {
            (2, 0)
        } else {
            (
                msg_usize(event, sel("type")),
                msg_usize(event, sel("modifierFlags")),
            )
        };
        // Right button (NSEventTypeRightMouseUp) or control-click opens the menu.
        let right = kind == 4 || flags & (1 << 18) != 0;
        let live = LIVE.with_borrow(|l| l.as_ref().map(|l| (l.item, l.menu, l.sink.clone())));
        let Some((item, menu, sink)) = live else {
            return;
        };
        if right {
            if menu.is_null() {
                return;
            }
            IN_MENU.set(true);
            // Menu tracking runs the app's handlers, which may drop the tray and release
            // both objects before `performClick:` returns.
            msg_id(item, sel("retain"));
            msg_id(menu, sel("retain"));
            msg_void_id(item, sel("setMenu:"), menu);
            msg_void_id(
                msg_id(item, sel("button")),
                sel("performClick:"),
                std::ptr::null_mut(),
            );
            msg_void_id(item, sel("setMenu:"), std::ptr::null_mut());
            msg_void(menu, sel("release"));
            msg_void(item, sel("release"));
            IN_MENU.set(false);
        } else {
            sink(TrayEvent::Click);
        }
    }
}

extern "C" fn tray_menu(_this: Id, _cmd: Sel, sender: Id) {
    let id = unsafe { string_of(msg_id(sender, sel("representedObject"))) };
    let Some(id) = id else { return };
    let live = LIVE.with_borrow(|l| {
        l.as_ref()
            .map(|l| (action_is_enabled(&l.menu_items, &id), l.sink.clone()))
    });
    if let Some((true, sink)) = live {
        sink(TrayEvent::MenuItem(id));
    }
}

fn register_target() {
    REGISTER.call_once(|| unsafe {
        let class = objc_allocateClassPair(
            objc_getClass(c"NSObject".as_ptr()),
            c"RustyGuiTrayTarget".as_ptr(),
            0,
        );
        if class.is_null() {
            return;
        }
        objc_registerClassPair(class);
        // Class methods, so a menu item's weak target can never dangle.
        let meta = object_getClass(class);
        class_addMethod(
            meta,
            sel("rustyTrayClick:"),
            tray_click as *const c_void,
            c"v@:@".as_ptr(),
        );
        class_addMethod(
            meta,
            sel("rustyTrayMenu:"),
            tray_menu as *const c_void,
            c"v@:@".as_ptr(),
        );
    });
}

unsafe fn apply_main(state: &TraySnapshot) {
    unsafe {
        let pool = msg_id(cls("NSAutoreleasePool"), sel("new"));
        let Some((item, old_menu)) = LIVE.with_borrow(|l| l.as_ref().map(|l| (l.item, l.menu)))
        else {
            msg_void(pool, sel("drain"));
            return;
        };
        let button = msg_id(item, sel("button"));
        set_button_icon(button, Some((&state.icon, state.template)), &state.title);
        msg_void_id(button, sel("setToolTip:"), nsstring(&state.tooltip));
        let menu = if state.menu.is_empty() {
            std::ptr::null_mut()
        } else {
            let m = build_menu_for(
                &state.title,
                &state.menu,
                cls("RustyGuiTrayTarget"),
                sel("rustyTrayMenu:"),
            );
            msg_id(m, sel("retain"))
        };
        if !old_menu.is_null() {
            msg_void(old_menu, sel("release"));
        }
        LIVE.with_borrow_mut(|l| {
            if let Some(l) = l {
                l.menu = menu;
                l.menu_items = state.menu.clone();
            }
        });
        msg_void(pool, sel("drain"));
    }
}

pub(super) struct MacBackend {
    latest: Arc<Mutex<TraySnapshot>>,
}

pub(super) fn spawn(
    _config: &TrayConfig,
    state: &TraySnapshot,
    sink: EventSink<TrayEvent>,
) -> Result<Box<dyn Backend>, TrayError> {
    // SAFETY: plain libc query.
    if unsafe { pthread_main_np() } == 0 {
        return Err(TrayError::WrongThread("create the tray on the main thread"));
    }
    if EXISTS.swap(true, Ordering::SeqCst) {
        return Err(TrayError::AlreadyExists);
    }
    register_target();
    unsafe {
        let pool = msg_id(cls("NSAutoreleasePool"), sel("new"));
        let app = msg_id(cls("NSApplication"), sel("sharedApplication"));
        let bar = msg_id(cls("NSStatusBar"), sel("systemStatusBar"));
        let make: unsafe extern "C" fn(Id, Sel, f64) -> Id =
            std::mem::transmute(objc_msgSend as *const c_void);
        let item = if app.is_null() || bar.is_null() {
            std::ptr::null_mut()
        } else {
            make(bar, sel("statusItemWithLength:"), -1.0)
        };
        if item.is_null() {
            msg_void(pool, sel("drain"));
            EXISTS.store(false, Ordering::SeqCst);
            return Err(TrayError::Unavailable(
                "the menu bar is not available".into(),
            ));
        }
        msg_id(item, sel("retain"));
        let button = msg_id(item, sel("button"));
        msg_void_id(button, sel("setTarget:"), cls("RustyGuiTrayTarget"));
        msg_void_id(button, sel("setAction:"), sel("rustyTrayClick:"));
        // NSEventMaskLeftMouseUp | NSEventMaskRightMouseUp
        let send_on: unsafe extern "C" fn(Id, Sel, usize) -> usize =
            std::mem::transmute(objc_msgSend as *const c_void);
        send_on(button, sel("sendActionOn:"), (1 << 2) | (1 << 4));
        LIVE.with_borrow_mut(|l| {
            *l = Some(Live {
                item,
                menu: std::ptr::null_mut(),
                menu_items: Vec::new(),
                sink,
            });
        });
        apply_main(state);
        msg_void(pool, sel("drain"));
        let _ = YES;
    }
    Ok(Box::new(MacBackend {
        latest: Arc::new(Mutex::new(state.clone())),
    }))
}

impl Backend for MacBackend {
    fn apply(&self, state: &TraySnapshot) {
        *self.latest.lock().unwrap_or_else(|p| p.into_inner()) = state.clone();
        let latest = self.latest.clone();
        on_main(move || {
            let state = latest.lock().unwrap_or_else(|p| p.into_inner()).clone();
            // SAFETY: runs on the main thread.
            unsafe { apply_main(&state) };
        });
    }

    fn name(&self) -> &'static str {
        "macos"
    }
}

impl Drop for MacBackend {
    fn drop(&mut self) {
        on_main(|| unsafe {
            let live = LIVE.with_borrow_mut(Option::take);
            if let Some(l) = live {
                msg_void_id(
                    msg_id(cls("NSStatusBar"), sel("systemStatusBar")),
                    sel("removeStatusItem:"),
                    l.item,
                );
                msg_void(l.item, sel("release"));
                if !l.menu.is_null() {
                    msg_void(l.menu, sel("release"));
                }
            }
            EXISTS.store(false, Ordering::SeqCst);
        });
    }
}
