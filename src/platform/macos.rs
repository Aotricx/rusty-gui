//! Zero-dependency native macOS windowing backend built directly on AppKit and CoreGraphics FFI.
//!
//! Opens a Retina-capable `NSWindow`, forwards pointer/keyboard/text events into any `Widget`,
//! and presents scenes or legacy widgets through Metal with CoreGraphics fallback.

#![allow(non_snake_case)]

// SAFETY, for each `unsafe` block here without a reason of its own: `objc_msgSend` is cast to the
// signature the framework declares for the selector; a receiver is nil, which answers zero, or an
// object that AppKit, an autorelease pool or an owner here keeps alive for the call; pointers
// passed in outlive the call. All of it runs on the main thread. The functions marked as usable
// from any thread only hand work to the main queue.

use super::frame_stats::{self, Frame, FrameStats, Presenter};
use super::motion::MotionPreference;
use super::pace;
use super::{HostInput, macos_accessibility, macos_input, macos_metal::MetalRenderer};
use crate::input::{Composition, CursorIcon, PointerInfo, PointerKind, editing_shortcut};
use crate::{
    WindowError, WindowId,
    renderer::{CpuRenderer, CpuSurface, PixelRect, Renderer, crop_rect, damage_pixel_rects},
    scene::{Damage, DamageTracker, Scene},
    window::{WindowAction, WindowCommandExecutor, WindowKind, WindowSettings, WindowState},
};
use std::cell::RefCell;
use std::collections::HashMap;
use std::ffi::{CStr, CString, c_char, c_void};
use std::ptr;
use std::rc::Rc;
use std::sync::Once;
use std::time::Instant;

use crate::event::{Event, Key, Modifiers, MouseButton, ScrollPhase};
use crate::geometry::{Insets, Point, Size};
use crate::paint::Pixmap;
use crate::platform::WindowConfig;
use crate::theme::ThemeMode;
use crate::widget::{UiContext, Widget};

pub(super) type Id = *mut c_void;
pub(super) type Sel = *mut c_void;
type Class = *mut c_void;
#[cfg(target_arch = "x86_64")]
pub(super) type Bool = i8;
#[cfg(target_arch = "aarch64")]
pub(super) type Bool = bool;

pub(super) const YES: Bool = true as Bool;
pub(super) const NO: Bool = false as Bool;

#[repr(C)]
#[derive(Clone, Copy)]
pub(super) struct NSPoint {
    pub(super) x: f64,
    pub(super) y: f64,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub(super) struct NSSize {
    pub(super) width: f64,
    pub(super) height: f64,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub(super) struct NSRect {
    pub(super) origin: NSPoint,
    pub(super) size: NSSize,
}

#[link(name = "objc")]
unsafe extern "C" {
    fn objc_getClass(name: *const c_char) -> Class;
    fn sel_registerName(name: *const c_char) -> Sel;
    fn objc_allocateClassPair(superclass: Class, name: *const c_char, extra_bytes: usize) -> Class;
    fn objc_registerClassPair(cls: Class);
    pub(super) fn class_addMethod(
        cls: Class,
        name: Sel,
        imp: *const c_void,
        types: *const c_char,
    ) -> Bool;
    pub(super) fn objc_msgSend();
    #[cfg(target_arch = "x86_64")]
    pub(super) fn objc_msgSend_stret();
    pub(super) fn pthread_main_np() -> i32;
}

#[link(name = "Foundation", kind = "framework")]
unsafe extern "C" {
    static NSRunLoopCommonModes: Id;
}

#[link(name = "AppKit", kind = "framework")]
unsafe extern "C" {
    static NSWorkspaceAccessibilityDisplayOptionsDidChangeNotification: Id;
}

#[link(name = "CoreGraphics", kind = "framework")]
unsafe extern "C" {
    fn CGColorSpaceCreateDeviceRGB() -> *mut c_void;
    fn CGColorSpaceRelease(space: *mut c_void);
    fn CGDataProviderCreateWithData(
        info: *mut c_void,
        data: *const c_void,
        size: usize,
        release_data: unsafe extern "C" fn(*mut c_void, *const c_void, usize),
    ) -> *mut c_void;
    fn CGDataProviderRelease(provider: *mut c_void);
    fn CGImageCreate(
        width: usize,
        height: usize,
        bits_per_component: usize,
        bits_per_pixel: usize,
        bytes_per_row: usize,
        space: *mut c_void,
        bitmap_info: u32,
        provider: *mut c_void,
        decode: *const f64,
        should_interpolate: bool,
        intent: i32,
    ) -> *mut c_void;
    fn CGImageRelease(image: *mut c_void);
    fn CGContextDrawImage(ctx: *mut c_void, rect: NSRect, image: *mut c_void);
    fn CGContextClearRect(ctx: *mut c_void, rect: NSRect);
}

pub use super::WindowContent;

/// Frame-to-frame presentation bookkeeping used to skip identical frames and re-render only
/// damaged regions on the CoreGraphics fallback.
#[derive(Default)]
struct PresentState {
    tracker: DamageTracker,
    pending: bool,
    quartz: bool,
    /// The window currently shows the last scene (so an identical scene needs no present).
    shown: bool,
    /// The CPU pixmap holds the last scene (false after a Metal frame or a resize).
    pixmap_current: bool,
}

pub(super) struct LiveState {
    pub(super) input: HostInput,
    /// The frame timer, when last fired, and its period.
    timer: Option<(Id, Instant, std::time::Duration)>,
    /// When a frame clock last fired. An `NSTimer` started later keeps its phase, so a redraw
    /// asked for between frames comes at the next one instead of a whole period from now.
    last_fire: Option<Instant>,
    /// An instant the frame clock's ideal schedule passes through. A timer always fires a little
    /// late, and restarting from that would add the lateness up.
    phase: Option<Instant>,
    /// Seconds by which the last tick of a slower animation came after its own time.
    late: f64,
    occluded: bool,
    preference: MotionPreference,
    pub(super) ime: Composition,
    pub(super) anchor: Option<std::ops::Range<usize>>,

    pub(super) window: WindowState,
    pub(super) widget: Option<Box<dyn Widget>>,
    pixmap: Pixmap,
    /// Repaints only what changed between widget frames.
    painter: crate::paint::FramePainter,
    metal: Option<MetalRenderer>,
    handle: Option<crate::platform::WindowHandle>,
    present: PresentState,
    pub(super) ax: macos_accessibility::AxState,
}

#[derive(Default)]
struct Host {
    // Only opted-in windows. The value records whether user close ordered the window out.
    hide_on_close: HashMap<WindowId, bool>,
    // Windows whose user close and application termination ask the widget first.
    close_guard: std::collections::BTreeSet<WindowId>,
    views: HashMap<usize, WindowId>,
    // Closing a window drops its state. Exiting the process must not: other thread-local state
    // the widgets use may already be gone, and a panic there aborts the exit.
    windows: std::mem::ManuallyDrop<HashMap<WindowId, Rc<RefCell<LiveState>>>>,
}

thread_local! {
    static HOST: RefCell<Host> = RefCell::new(Host::default());
    /// Frame instrumentation, present only when `RUSTY_GUI_FRAME_STATS` is set.
    static STATS: RefCell<Option<FrameStats>> =
        RefCell::new(frame_stats::enabled().then(FrameStats::new));
}

/// Runs `f` on the frame statistics when instrumentation is enabled.
fn with_stats(f: impl FnOnce(&mut FrameStats)) {
    STATS.with_borrow_mut(|s| {
        if let Some(s) = s {
            f(s);
        }
    });
}

fn register_view(view: Id, state: LiveState) {
    HOST.with_borrow_mut(|host| {
        let id = state.window.id;
        host.views.insert(view as usize, id);
        host.windows.insert(id, Rc::new(RefCell::new(state)));
    });
}

// Release the registry borrow before calling widgets or AppKit, which may reenter.
pub(super) fn live(view: Id) -> Option<Rc<RefCell<LiveState>>> {
    HOST.with_borrow(|host| host.windows.get(host.views.get(&(view as usize))?).cloned())
}

// NSWindow asks this only for a user close (including performClose:).
// A direct close or application termination retains AppKit's usual lifecycle.
extern "C" fn window_should_close(view: Id, _cmd: Sel, window: Id) -> Bool {
    let (hide, guarded) = HOST.with_borrow_mut(|h| {
        let Some(&id) = h.views.get(&(view as usize)) else {
            return (None, false);
        };
        let hide = h.hide_on_close.get_mut(&id).map(|hidden| *hidden = true);
        (hide, h.close_guard.contains(&id))
    });
    if hide.is_none() {
        if guarded {
            // The widget answers: it may confirm, then quit or close the window itself.
            request(view, super::dialogs::CLOSE_REQUESTED);
            return NO;
        }
        return YES;
    }
    unsafe { msg_void_id(window, sel("orderOut:"), ptr::null_mut()) };
    NO
}

/// Deliver a lifecycle request to `view` now, or on the next loop turn when a widget callback
/// holds its state (a synchronous close from inside an event).
pub(super) fn request(view: Id, id: &'static str) {
    let event = Event::MenuAction(id.into());
    let busy = live(view).is_some_and(|state| state.try_borrow().is_err());
    if busy {
        let address = view as usize;
        MacWindowExecutor::defer(move |_| {
            dispatch_live_event(address as Id, &event);
        });
    } else {
        dispatch_live_event(view, &event);
    }
}

/// The first guarded window's view, which answers application termination requests.
fn guarded_view() -> Option<Id> {
    HOST.with_borrow(|h| {
        let id = h.close_guard.iter().next()?;
        h.views
            .iter()
            .find_map(|(&view, window)| (window == id).then_some(view as Id))
    })
}

/// A live view for application-level menu commands when no window is key or main (the Dock).
pub(super) fn any_view() -> Option<Id> {
    guarded_view().or_else(|| HOST.with_borrow(|h| h.views.keys().min().map(|&v| v as Id)))
}

// NSApplicationTerminateReply: NSTerminateCancel = 0, NSTerminateNow = 1.
extern "C" fn app_should_terminate(_delegate: Id, _cmd: Sel, _app: Id) -> usize {
    match guarded_view() {
        Some(view) => {
            request(view, super::dialogs::QUIT_REQUESTED);
            0
        }
        None => 1,
    }
}

extern "C" fn app_reopen(_delegate: Id, _cmd: Sel, _app: Id, _visible: Bool) -> Bool {
    if show_hidden_window() { NO } else { YES }
}

/// `application:openURLs:` brings what a link in a browser, a mail or a terminal asked for.
extern "C" fn app_open_urls(_delegate: Id, _cmd: Sel, _app: Id, urls: Id) {
    for url in unsafe { super::macos_native::objects(urls) } {
        let text = unsafe { msg_id(url, sel("absoluteString")) };
        if let Some(address) = unsafe { super::macos_native::string(text) } {
            super::opened::deliver(address);
        }
    }
}

/// Has the application delegate open `address`, as the system does.
#[cfg(test)]
pub(super) fn open_for_test(address: &str) {
    register_objc_classes();
    unsafe {
        let pool = msg_id(cls("NSAutoreleasePool"), sel("new"));
        let one: unsafe extern "C" fn(Id, Sel, Id) -> Id =
            std::mem::transmute(objc_msgSend as *const c_void);
        let url = one(cls("NSURL"), sel("URLWithString:"), nsstring(address));
        let urls = one(cls("NSArray"), sel("arrayWithObject:"), url);
        let delegate = msg_id(cls("RustyGuiAppDelegate"), sel("new"));
        let two: unsafe extern "C" fn(Id, Sel, Id, Id) =
            std::mem::transmute(objc_msgSend as *const c_void);
        two(
            delegate,
            sel("application:openURLs:"),
            ptr::null_mut(),
            urls,
        );
        msg_void(delegate, sel("release"));
        msg_void(pool, sel("drain"));
    }
}

/// Shows the first window that closing only hid. An overlay panel can remain visible when the
/// primary window is hidden.
fn show_hidden_window() -> bool {
    let hidden = HOST.with_borrow(|h| {
        h.hide_on_close
            .iter()
            .filter_map(|(&id, &hidden)| hidden.then_some(id))
            .min()
    });
    hidden.is_some_and(|id| MacWindowExecutor.apply(id, WindowAction::Focus).is_ok())
}

/// Makes this the active application with its window showing, as a click on its Dock icon does.
/// Callable from any thread.
pub(super) fn bring_forward() {
    MacWindowExecutor::defer(|_| {
        show_hidden_window();
        // The main queue runs on the main thread, where AppKit may be used.
        unsafe {
            let app = msg_id(cls("NSApplication"), sel("sharedApplication"));
            msg_void_id(app, sel("unhide:"), ptr::null_mut());
            msg_void_bool(app, sel("activateIgnoringOtherApps:"), YES);
        }
    });
}

extern "C" fn window_will_close(view: Id, _cmd: Sel, _notice: Id) {
    if let Some(state) = live(view) {
        let active = state
            .try_borrow()
            .is_ok_and(|s| s.widget.is_some() && !s.input.blurred);
        if active {
            window_resigned(view, _cmd, _notice);
        }
        if let Ok(mut s) = state.try_borrow_mut() {
            s.stop_timer();
            if let Some(handle) = s.handle.take() {
                handle.close();
            }
        }
    }
    // The notification's object is the closing window (null for synthetic calls).
    if !_notice.is_null() {
        let window = unsafe { msg_id(_notice, sel("object")) };
        if !window.is_null() {
            super::macos_chrome::forget(window);
        }
    }
    let removed = HOST.with_borrow_mut(|host| {
        let id = host.views.remove(&(view as usize))?;
        host.hide_on_close.remove(&id);
        host.close_guard.remove(&id);
        host.windows.remove(&id)
    });
    drop(removed);
}

static REGISTER_CLASSES: Once = Once::new();

pub(super) fn sel(name: &str) -> Sel {
    let Ok(cstr) = CString::new(name) else {
        return ptr::null_mut();
    };
    unsafe { sel_registerName(cstr.as_ptr()) }
}

pub(super) fn cls(name: &str) -> Class {
    let Ok(cstr) = CString::new(name) else {
        return ptr::null_mut();
    };
    unsafe { objc_getClass(cstr.as_ptr()) }
}

pub(super) unsafe fn msg_id(obj: Id, s: Sel) -> Id {
    let f: unsafe extern "C" fn(Id, Sel) -> Id =
        unsafe { std::mem::transmute(objc_msgSend as *const c_void) };
    unsafe { f(obj, s) }
}

pub(super) unsafe fn msg_void(obj: Id, s: Sel) {
    let f: unsafe extern "C" fn(Id, Sel) =
        unsafe { std::mem::transmute(objc_msgSend as *const c_void) };
    unsafe { f(obj, s) }
}

pub(super) unsafe fn msg_void_id(obj: Id, s: Sel, a: Id) {
    let f: unsafe extern "C" fn(Id, Sel, Id) =
        unsafe { std::mem::transmute(objc_msgSend as *const c_void) };
    unsafe { f(obj, s, a) }
}

pub(super) unsafe fn msg_void_bool(obj: Id, s: Sel, a: Bool) {
    let f: unsafe extern "C" fn(Id, Sel, Bool) =
        unsafe { std::mem::transmute(objc_msgSend as *const c_void) };
    unsafe { f(obj, s, a) }
}

unsafe fn msg_bool_isize(obj: Id, s: Sel, a: isize) -> Bool {
    let f: unsafe extern "C" fn(Id, Sel, isize) -> Bool =
        unsafe { std::mem::transmute(objc_msgSend as *const c_void) };
    unsafe { f(obj, s, a) }
}

pub(super) unsafe fn msg_rect(obj: Id, s: Sel) -> NSRect {
    // A message to nil leaves an indirect result unwritten: a window on no screen has no screen.
    if obj.is_null() {
        return NSRect {
            origin: NSPoint { x: 0., y: 0. },
            size: NSSize {
                width: 0.,
                height: 0.,
            },
        };
    }
    // x86_64 returns the 32-byte CGRect indirectly. The typed call inserts
    // the hidden result pointer. arm64 uses the ordinary message entry point.
    #[cfg(target_arch = "x86_64")]
    let entry = objc_msgSend_stret as *const c_void;
    #[cfg(target_arch = "aarch64")]
    let entry = objc_msgSend as *const c_void;
    let f: unsafe extern "C" fn(Id, Sel) -> NSRect = unsafe { std::mem::transmute(entry) };
    unsafe { f(obj, s) }
}

pub(super) unsafe fn msg_point(obj: Id, s: Sel) -> NSPoint {
    let f: unsafe extern "C" fn(Id, Sel) -> NSPoint =
        unsafe { std::mem::transmute(objc_msgSend as *const c_void) };
    unsafe { f(obj, s) }
}

pub(super) unsafe fn msg_point_from_view(obj: Id, s: Sel, pt: NSPoint, from: Id) -> NSPoint {
    let f: unsafe extern "C" fn(Id, Sel, NSPoint, Id) -> NSPoint =
        unsafe { std::mem::transmute(objc_msgSend as *const c_void) };
    unsafe { f(obj, s, pt, from) }
}

unsafe fn msg_f64(obj: Id, s: Sel) -> f64 {
    let f: unsafe extern "C" fn(Id, Sel) -> f64 =
        unsafe { std::mem::transmute(objc_msgSend as *const c_void) };
    unsafe { f(obj, s) }
}

unsafe fn msg_u16(obj: Id, s: Sel) -> u16 {
    let f: unsafe extern "C" fn(Id, Sel) -> u16 =
        unsafe { std::mem::transmute(objc_msgSend as *const c_void) };
    unsafe { f(obj, s) }
}

pub(super) unsafe fn msg_usize(obj: Id, s: Sel) -> usize {
    let f: unsafe extern "C" fn(Id, Sel) -> usize =
        unsafe { std::mem::transmute(objc_msgSend as *const c_void) };
    unsafe { f(obj, s) }
}

/// An autoreleased `NSString`. Zero characters are left out: a C string would end at the first, and
/// AppKit ends the program when it gets nil for a title or an address, which a stranger may write.
pub(super) unsafe fn nsstring(s: &str) -> Id {
    let bytes: Vec<u8> = s.bytes().filter(|b| *b != 0).collect();
    let Ok(cstr) = CString::new(bytes) else {
        return ptr::null_mut();
    };
    let f: unsafe extern "C" fn(Class, Sel, *const c_char) -> Id =
        unsafe { std::mem::transmute(objc_msgSend as *const c_void) };
    unsafe { f(cls("NSString"), sel("stringWithUTF8String:"), cstr.as_ptr()) }
}

fn modifiers_from_flags(flags: usize) -> Modifiers {
    Modifiers {
        shift: (flags & (1 << 17)) != 0,
        ctrl: (flags & (1 << 18)) != 0,
        alt: (flags & (1 << 19)) != 0,
        meta: (flags & (1 << 20)) != 0,
    }
}

fn key_from_keycode(keycode: u16, first_char: Option<char>) -> Key {
    match keycode {
        51 => Key::Backspace,
        117 => Key::Delete,
        36 | 76 => Key::Enter,
        53 => Key::Escape,
        48 => Key::Tab,
        115 => Key::Home,
        116 => Key::PageUp,
        119 => Key::End,
        121 => Key::PageDown,
        123 => Key::ArrowLeft,
        124 => Key::ArrowRight,
        125 => Key::ArrowDown,
        126 => Key::ArrowUp,
        122 => Key::function(1),
        120 => Key::function(2),
        99 => Key::function(3),
        118 => Key::function(4),
        96 => Key::function(5),
        97 => Key::function(6),
        98 => Key::function(7),
        100 => Key::function(8),
        101 => Key::function(9),
        109 => Key::function(10),
        103 => Key::function(11),
        111 => Key::function(12),
        105 => Key::function(13),
        107 => Key::function(14),
        113 => Key::function(15),
        106 => Key::function(16),
        64 => Key::function(17),
        79 => Key::function(18),
        80 => Key::function(19),
        90 => Key::function(20),
        110 => Key::MENU,
        114 => Key::INSERT,
        _ => match first_char {
            Some(c) if !c.is_control() => Key::Character(c),
            _ => Key::Unknown,
        },
    }
}

/// Points of the screen for one point of the program in `view`. A panel has its place on the screen
/// for a reason, so it stays as it is.
pub(super) fn zoom_of(view: Id) -> f64 {
    let zoom = f64::from(super::zoom());
    if zoom == 1.0 {
        return zoom;
    }
    // SAFETY: isKindOfClass: takes a class and reads only.
    let panel = unsafe {
        let is: unsafe extern "C" fn(Id, Sel, Class) -> Bool =
            std::mem::transmute(objc_msgSend as *const c_void);
        let window = msg_id(view, sel("window"));
        !window.is_null() && is(window, sel("isKindOfClass:"), cls("NSPanel")) != NO
    };
    if panel { 1.0 } else { zoom }
}

unsafe fn event_point_in_view(view: Id, event: Id) -> Point {
    let win_pt = unsafe { msg_point(event, sel("locationInWindow")) };
    let local = unsafe {
        msg_point_from_view(view, sel("convertPoint:fromView:"), win_pt, ptr::null_mut())
    };
    let bounds = unsafe { msg_rect(view, sel("bounds")) };
    let zoom = zoom_of(view);
    Point::new(
        (local.x / zoom) as f32,
        ((bounds.size.height - local.y) / zoom) as f32,
    )
}

fn workspace() -> Id {
    // SAFETY: +sharedWorkspace returns a singleton object.
    unsafe { msg_id(cls("NSWorkspace"), sel("sharedWorkspace")) }
}

fn display_option(property: Sel) -> bool {
    // SAFETY: each of the workspace display options below returns a BOOL.
    unsafe {
        let get: unsafe extern "C" fn(Id, Sel) -> Bool =
            std::mem::transmute(objc_msgSend as *const c_void);
        get(workspace(), property) != NO
    }
}

pub(super) fn increase_contrast() -> bool {
    display_option(sel("accessibilityDisplayShouldIncreaseContrast"))
}

pub(super) fn reduce_transparency() -> bool {
    display_option(sel("accessibilityDisplayShouldReduceTransparency"))
}

fn reduce_motion() -> bool {
    display_option(sel("accessibilityDisplayShouldReduceMotion"))
}

fn observe_motion(delegate: Id, active: bool) {
    // SAFETY: NSWorkspace owns the notification center. The application keeps
    // the delegate alive until it is removed from the center on shutdown.
    unsafe {
        let center = msg_id(workspace(), sel("notificationCenter"));
        if active {
            let add: unsafe extern "C" fn(Id, Sel, Id, Sel, Id, Id) =
                std::mem::transmute(objc_msgSend as *const c_void);
            add(
                center,
                sel("addObserver:selector:name:object:"),
                delegate,
                sel("rustyMotion:"),
                NSWorkspaceAccessibilityDisplayOptionsDidChangeNotification,
                ptr::null_mut(),
            );
        } else {
            msg_void_id(center, sel("removeObserver:"), delegate);
        }
    }
}

extern "C" fn motion_changed(delegate: Id, selector: Sel, _notice: Id) {
    // NSNotificationCenter delivers on the posting thread. Window registries
    // and AppKit objects must only be used from our main run loop.
    if unsafe { pthread_main_np() } == 0 {
        unsafe {
            let enqueue: unsafe extern "C" fn(Id, Sel, Sel, Id, Bool) =
                std::mem::transmute(objc_msgSend as *const c_void);
            enqueue(
                delegate,
                sel("performSelectorOnMainThread:withObject:waitUntilDone:"),
                selector,
                ptr::null_mut(),
                NO,
            );
        }
        return;
    }
    let system = reduce_motion();
    let views = HOST.with_borrow(|host| host.views.keys().copied().collect::<Vec<_>>());
    for address in views {
        let view = address as Id;
        let Some(state) = live(view) else { continue };
        {
            let Ok(mut state) = state.try_borrow_mut() else {
                continue;
            };
            let LiveState {
                preference, window, ..
            } = &mut *state;
            preference.apply(&mut window.theme, system);
        }
        // A display notice can change transparency or contrast alone.
        dispatch_live_event(view, &Event::Tick { dt_ms: 0. });
        request_frame(view);
    }
}

/// Which clock drives frames. macOS 14 has display links, older systems only a run-loop timer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum FramePacing {
    /// `CADisplayLink` from the view, with drawables requested off the main thread.
    View,
    /// `NSTimer`, all that macOS 13 and older offer.
    Timer,
}

impl FramePacing {
    /// `RUSTY_GUI_FRAME_PACING=view|timer` runs an older system's path on a current one, so the
    /// fallbacks can be measured and tested without that hardware.
    pub(super) fn forced() -> Option<Self> {
        static FORCED: std::sync::OnceLock<Option<FramePacing>> = std::sync::OnceLock::new();
        *FORCED.get_or_init(|| {
            Self::parse(&std::env::var("RUSTY_GUI_FRAME_PACING").unwrap_or_default())
        })
    }

    fn parse(value: &str) -> Option<Self> {
        match value {
            "view" => Some(Self::View),
            "timer" => Some(Self::Timer),
            _ => None,
        }
    }
}

/// The refresh rate a reported `maximumFramesPerSecond` stands for. Missing or absurd values
/// (a virtual display can report zero) count as 60 Hz.
fn refresh_rate(reported: Option<usize>) -> f32 {
    reported
        .filter(|fps| (24..=1000).contains(fps))
        .map_or(60., |fps| fps as f32)
}

/// The refresh rate of the display `view`'s window is on.
fn view_refresh_rate(view: Id) -> f32 {
    unsafe {
        let window = msg_id(view, sel("window"));
        let mut screen = if window.is_null() {
            ptr::null_mut()
        } else {
            msg_id(window, sel("screen"))
        };
        if screen.is_null() {
            screen = msg_id(cls("NSScreen"), sel("mainScreen"));
        }
        // macOS 12 and later.
        let selector = sel("maximumFramesPerSecond");
        let supports: unsafe extern "C" fn(Id, Sel, Sel) -> Bool =
            std::mem::transmute(objc_msgSend as *const c_void);
        if screen.is_null() || supports(screen, sel("respondsToSelector:"), selector) == NO {
            return refresh_rate(None);
        }
        refresh_rate(Some(msg_usize(screen, selector)))
    }
}

/// Asks `link` for the display's full rate. A lower ceiling than the display's own makes the
/// system pick a divisor of it: 120 on a 144 Hz display runs at 72.
fn set_link_rate(link: Id, rate: f32) {
    #[repr(C)]
    struct RateRange(f32, f32, f32);
    unsafe {
        let set: unsafe extern "C" fn(Id, Sel, RateRange) =
            std::mem::transmute(objc_msgSend as *const c_void);
        set(
            link,
            sel("setPreferredFrameRateRange:"),
            RateRange(rate.min(30.), rate, rate),
        );
    }
}

// macOS 14+ synchronizes callbacks with the view's current display, including
// refresh-rate changes and suspension when the window is hidden.
fn display_link(view: Id) -> Id {
    unsafe {
        let selector = sel("displayLinkWithTarget:selector:");
        let supports: unsafe extern "C" fn(Id, Sel, Sel) -> Bool =
            std::mem::transmute(objc_msgSend as *const c_void);
        if FramePacing::forced() == Some(FramePacing::Timer)
            || supports(view, sel("respondsToSelector:"), selector) == NO
        {
            return ptr::null_mut();
        }
        let make: unsafe extern "C" fn(Id, Sel, Id, Sel) -> Id =
            std::mem::transmute(objc_msgSend as *const c_void);
        let link = make(view, selector, view, sel("rustyTick:"));
        if !link.is_null() {
            add_display_link(link);
        }
        link
    }
}

pub(super) unsafe fn add_display_link(link: Id) {
    unsafe {
        let add: unsafe extern "C" fn(Id, Sel, Id, Id) =
            std::mem::transmute(objc_msgSend as *const c_void);
        add(
            link,
            sel("addToRunLoop:forMode:"),
            msg_id(cls("NSRunLoop"), sel("mainRunLoop")),
            NSRunLoopCommonModes,
        );
    }
}

/// Where the widget is laid out: a custom title bar owns the window edge.
fn content_bounds(window: &WindowState) -> crate::Rect {
    if window.chrome.is_custom() {
        window.viewport
    } else {
        window.viewport.inset(Insets::all(window.theme.spacing.s6))
    }
}

impl LiveState {
    fn layout_widget(&mut self) {
        let LiveState {
            input,
            window,
            widget,
            ..
        } = self;
        if let Some(widget) = widget {
            let ctx = UiContext {
                theme: &window.theme,
                focused: window.focused,
                scale_factor: window.scale_factor,
                compact: window.compact,
                focus_visible: input.focus_visible,
            };
            let bounds = content_bounds(window);
            let layout = input.layout(widget.as_mut(), window.viewport, bounds, &ctx);
            window.layout = Some(layout);
            // Animations discovered during layout arm frames without another event.
            input.poll_wants_tick(widget.as_ref());
        }
    }

    /// The accessibility node with the keyboard. An inactive window has one too: it is what the
    /// window goes back to.
    pub(super) fn reading_focus(&self) -> Option<crate::WidgetId> {
        let window = &self.window;
        let ctx = UiContext {
            theme: &window.theme,
            focused: window
                .focused
                .or(self.input.restore.filter(|_| self.input.blurred)),
            scale_factor: window.scale_factor,
            compact: window.compact,
            focus_visible: self.input.focus_visible,
        };
        match (&self.widget, &window.layout) {
            (Some(widget), Some(layout)) => HostInput::reading_focus(widget.as_ref(), layout, &ctx),
            _ => ctx.focused,
        }
    }

    // The CPU backing may be stale after a direct Metal frame or hold only
    // the foreground. Repaint into a separate surface for one-off readback.
    fn snapshot(&self) -> Result<Pixmap, WindowError> {
        let Some(widget) = &self.widget else {
            return self.window.capture_scene();
        };
        let mut frame = self.window.capture_scene()?;
        let ctx = UiContext {
            theme: &self.window.theme,
            focused: self.window.focused,
            scale_factor: self.window.scale_factor,
            compact: self.window.compact,
            focus_visible: self.input.focus_visible,
        };
        let mut canvas = frame.canvas();
        if matches!(self.window.kind, WindowKind::Panel(_)) {
            canvas.clear(crate::Color::TRANSPARENT);
        }
        self.input
            .with_menu(widget.as_ref())
            .paint(&mut canvas, &ctx);
        Ok(frame)
    }

    fn stop_timer(&mut self) {
        if let Some((timer, _, _)) = self.timer.take() {
            unsafe {
                if self.metal.as_ref().and_then(MetalRenderer::display_link) == Some(timer) {
                    msg_void_bool(timer, sel("setPaused:"), YES);
                } else {
                    msg_void(timer, sel("invalidate"));
                }
            }
        }
    }
    fn sync_timer(&mut self, view: Id) {
        if self.occluded || (!self.input.armed && !self.present.pending) {
            self.stop_timer();
            return;
        }
        if self.present.pending {
            if let Some(renderer) = &mut self.metal {
                renderer.request_drawable(view);
            }
        }
        let fast = std::time::Duration::from_secs_f32(1. / 60.);
        let period = if self.present.pending {
            fast
        } else {
            self.input.tick_period()
        };
        if self.timer.as_ref().is_some_and(|(_, _, p)| *p == period) {
            return;
        }
        // A new cadence (a slow backdrop gives way to a faster animation) replaces the timer.
        let last = self.timer.as_ref().map(|(_, last, _)| *last);
        if last.is_none() {
            self.late = 0.;
        }
        let last = last.unwrap_or_else(Instant::now);
        self.stop_timer();
        // Animations run at the rate of the display, whichever clock drives them.
        let mut interval = period.as_secs_f64();
        if period <= fast {
            let rate = view_refresh_rate(view);
            with_stats(|stats| stats.display_rate(rate));
            interval = 1. / f64::from(rate);
            if let Some(link) = self.metal.as_ref().and_then(MetalRenderer::display_link) {
                set_link_rate(link, rate);
                self.timer = Some((link, last, period));
                unsafe {
                    msg_void_bool(link, sel("setPaused:"), NO);
                }
                return;
            }
            let link = display_link(view);
            if !link.is_null() {
                set_link_rate(link, rate);
                self.timer = Some((link, last, period));
                return;
            }
        }
        let delay = if period <= fast {
            let since = |t: Option<Instant>| t.map(|t| t.elapsed().as_secs_f64());
            let delay = next_fire(interval, since(self.phase), since(self.last_fire));
            if delay == 0. {
                self.phase = Some(Instant::now());
            }
            delay
        } else {
            pace::wait(interval, last.elapsed().as_secs_f64(), self.late)
        };
        unsafe {
            let date: unsafe extern "C" fn(Id, Sel, f64) -> Id =
                std::mem::transmute(objc_msgSend as *const c_void);
            let first = date(cls("NSDate"), sel("dateWithTimeIntervalSinceNow:"), delay);
            let init: unsafe extern "C" fn(Id, Sel, Id, f64, Id, Sel, Id, Bool) -> Id =
                std::mem::transmute(objc_msgSend as *const c_void);
            let timer = init(
                msg_id(cls("NSTimer"), sel("alloc")),
                sel("initWithFireDate:interval:target:selector:userInfo:repeats:"),
                first,
                interval,
                view,
                sel("rustyTick:"),
                ptr::null_mut(),
                YES,
            );
            if !timer.is_null() {
                // Common modes include mouse tracking during stationary edge drags.
                let add: unsafe extern "C" fn(Id, Sel, Id, Id) =
                    std::mem::transmute(objc_msgSend as *const c_void);
                add(
                    msg_id(cls("NSRunLoop"), sel("mainRunLoop")),
                    sel("addTimer:forMode:"),
                    timer,
                    NSRunLoopCommonModes,
                );
                // The run loop keeps it until `invalidate`.
                msg_void(timer, sel("release"));
                self.timer = Some((timer, last, period));
            }
        }
    }
}

/// Seconds until a clock of `interval` fires next, given the seconds since its schedule's anchor
/// and since it last fired. One that has been idle for a frame fires at once.
fn next_fire(interval: f64, phase: Option<f64>, fired: Option<f64>) -> f64 {
    match (phase, fired) {
        (Some(phase), Some(fired)) if fired < interval => interval - phase % interval,
        _ => 0.,
    }
}

extern "C" fn tick(view: Id, _cmd: Sel, timer: Id) {
    display_tick(view, timer, ptr::null_mut());
}

extern "C" fn metal_tick(view: Id, _cmd: Sel, timer: Id, update: Id) {
    display_tick(view, timer, update);
}

fn display_tick(view: Id, timer: Id, update: Id) {
    let Some(state) = live(view) else { return };
    let dt_ms = {
        let Ok(mut s) = state.try_borrow_mut() else {
            return;
        };
        if s.occluded || s.metal.as_ref().is_some_and(|m| !m.ready()) {
            return;
        }
        let wanted = s.input.tick_period();
        if s.timer
            .as_ref()
            .is_some_and(|(current, ..)| timer == *current)
        {
            s.last_fire = Some(Instant::now());
        }
        let late = s.late;
        let Some((current, last, period)) = &mut s.timer else {
            return;
        };
        if timer != *current {
            return;
        }
        let now = Instant::now();
        let elapsed = now.duration_since(*last);
        let (every, since) = (wanted.as_secs_f64(), elapsed.as_secs_f64());
        let too_soon = || {
            let frame = 1. / f64::from(view_refresh_rate(view));
            !pace::due(every, since, late, frame)
        };
        if wanted > *period && too_soon() {
            None
        } else {
            *last = now;
            // The rate of the display needs no schedule of ours.
            s.late = if every > 1. / 59. {
                pace::lateness(every, since, late)
            } else {
                0.
            };
            let elapsed = s.input.since_last_tick(elapsed.as_secs_f32() * 1000.);
            s.input.armed.then_some(elapsed)
        }
    };
    if let Some(dt_ms) = dt_ms {
        with_stats(FrameStats::tick);
        dispatch_live_event(view, &Event::Tick { dt_ms });
    }
    finish_tick(view, &state, update);
}

/// Without a `CAMetalDisplayLink` the drawable can arrive after the tick that needed it. Draw at
/// once then: waiting for the next tick would halve the frame rate.
pub(super) fn drawable_ready(view: Id) {
    if let Some(state) = live(view) {
        finish_tick(view, &state, ptr::null_mut());
    }
}

/// Draws the pending frame, if any, and settles the clock for the next one.
fn finish_tick(view: Id, state: &Rc<RefCell<LiveState>>, update: Id) {
    if state.try_borrow().is_ok_and(|s| s.present.pending) {
        render_frame(view, None, update);
    }
    if let Ok(mut s) = state.try_borrow_mut() {
        if let Some(metal) = &mut s.metal {
            metal.release_drawable();
        }
        s.sync_timer(view);
    }
}

thread_local! {
    /// Start of the scripted input run (`RUSTY_GUI_FRAME_DRIVE`), once begun.
    static DRIVE: RefCell<Option<Instant>> = const { RefCell::new(None) };
}

/// Starts the scripted input run when `RUSTY_GUI_FRAME_DRIVE=1` (with `RUSTY_GUI_FRAME_STATS`).
///
/// A measurement aid: it feeds the window synthetic events at 60 Hz (hover and resize at 120 Hz) through the same
/// dispatch path as native ones (4 s each of idle, hover, scroll, typing and live resize,
/// printing a `drive:` marker per phase) and exits the process at the end. It posts nothing
/// to the system, so it never touches other windows.
fn start_drive(view: Id) {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    let on = ON.get_or_init(|| std::env::var("RUSTY_GUI_FRAME_DRIVE").is_ok_and(|v| v == "1"));
    if !on || !frame_stats::enabled() || DRIVE.with_borrow(Option::is_some) {
        return;
    }
    DRIVE.with_borrow_mut(|d| *d = Some(Instant::now()));
    unsafe {
        let schedule: unsafe extern "C" fn(Id, Sel, f64, Id, Sel, Id, Bool) -> Id =
            std::mem::transmute(objc_msgSend as *const c_void);
        let timer = schedule(
            cls("NSTimer"),
            sel("timerWithTimeInterval:target:selector:userInfo:repeats:"),
            1. / 120.,
            view,
            sel("rustyDrive:"),
            ptr::null_mut(),
            YES,
        );
        let add: unsafe extern "C" fn(Id, Sel, Id, Id) =
            std::mem::transmute(objc_msgSend as *const c_void);
        add(
            msg_id(cls("NSRunLoop"), sel("mainRunLoop")),
            sel("addTimer:forMode:"),
            timer,
            NSRunLoopCommonModes,
        );
    }
}

unsafe extern "C" {
    fn _exit(code: i32) -> !;
}

/// Where the typing phase clicks first (`RUSTY_GUI_FRAME_DRIVE_CLICK=x,y`, default the search
/// field).
fn drive_click_point() -> Point {
    std::env::var("RUSTY_GUI_FRAME_DRIVE_CLICK")
        .ok()
        .and_then(|v| {
            let (x, y) = v.split_once(',')?;
            Some(Point::new(x.trim().parse().ok()?, y.trim().parse().ok()?))
        })
        .unwrap_or_else(|| Point::new(300.0, 64.0))
}

/// Where the press lands (`RUSTY_GUI_FRAME_DRIVE_PRESS=x,y`), by default where the pointer
/// went first. A composer that opens on hover has moved by then.
fn drive_press_point() -> Point {
    std::env::var("RUSTY_GUI_FRAME_DRIVE_PRESS")
        .ok()
        .and_then(|v| {
            let (x, y) = v.split_once(',')?;
            Some(Point::new(x.trim().parse().ok()?, y.trim().parse().ok()?))
        })
        .unwrap_or_else(drive_click_point)
}

/// Whether `window`'s edge is being dragged (or the scripted drive is resizing it), unless
/// `RUSTY_GUI_LIVE_RESIZE=full` asks for sharp frames throughout.
fn live_resize(window: Id) -> bool {
    static FULL: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    if *FULL.get_or_init(|| std::env::var("RUSTY_GUI_LIVE_RESIZE").is_ok_and(|v| v == "full")) {
        return false;
    }
    if DRIVE_RESIZING.get() {
        return true;
    }
    if window.is_null() {
        return false;
    }
    unsafe {
        let flag: unsafe extern "C" fn(Id, Sel) -> Bool =
            std::mem::transmute(objc_msgSend as *const c_void);
        flag(window, sel("inLiveResize")) != NO
    }
}

/// A float from the environment, for the drive script's knobs.
fn drive_env_f32(name: &str, default: f32) -> f32 {
    std::env::var(name)
        .ok()
        .and_then(|v| v.trim().parse().ok())
        .unwrap_or(default)
}

extern "C" fn drive(view: Id, _cmd: Sel, _timer: Id) {
    let Some(start) = DRIVE.with_borrow(|d| *d) else {
        return;
    };
    // `RUSTY_GUI_FRAME_DRIVE_WAIT` seconds without input first, for the frame after a rest.
    let t = start.elapsed().as_secs_f32() - drive_env_f32("RUSTY_GUI_FRAME_DRIVE_WAIT", 0.0);
    if t < 0.0 {
        return;
    }
    // Phases: idle, hover, scroll (4 s each), typing (`RUSTY_GUI_FRAME_DRIVE_TYPE_SECS`, default
    // 4 s), live resize (4 s).
    let type_secs = drive_env_f32("RUSTY_GUI_FRAME_DRIVE_TYPE_SECS", 4.0).max(1.0);
    let (phase, local) = if t < 12.0 {
        ((t / 4.0) as u32, t % 4.0)
    } else if t < 12.0 + type_secs {
        (3, t - 12.0)
    } else if t < 16.0 + type_secs {
        (4, t - 12.0 - type_secs)
    } else {
        (5, 0.0)
    };
    let step = (local * 60.0) as i32;
    let mods = Modifiers::default();
    let pos = |x: f32, y: f32| Point::new(x, y);
    DRIVE_RESIZING.set(phase == 4);
    let new_phase = DRIVE_PHASE.with(|p| p.replace(phase)) != phase;
    if new_phase && phase == 4 {
        // `RUSTY_GUI_FRAME_DRIVE_SHOT=path` saves the window as it stands after the typing phase.
        if let (Ok(path), Some(live)) = (std::env::var("RUSTY_GUI_FRAME_DRIVE_SHOT"), live(view)) {
            if let Ok(state) = live.try_borrow() {
                if let Ok(frame) = state.snapshot() {
                    let _ = crate::png::write_png(path, &frame);
                }
            }
        }
    }
    if step == 0 || new_phase {
        eprintln!(
            "drive: {}",
            ["idle", "hover", "scroll", "typing", "resize"]
                .get(phase as usize)
                .copied()
                .unwrap_or("done")
        );
    }
    // The timer runs at 120 Hz so the resize can run at a ProMotion rate; hover moves at that rate too and the
    // other phases keep their 60 Hz script.
    if DRIVE_CALLS.with(|c| c.replace(c.get() + 1)) % 2 == 1 && !matches!(phase, 1 | 4) {
        return;
    }
    match phase {
        1 => {
            // 120 events a second, sweeping the window at about 2000 px/s.
            let a = local * 120.0 * 0.05;
            dispatch_live_event(
                view,
                &Event::PointerMove(pos(
                    640.0 + 330.0 * a.sin(),
                    300.0 + 220.0 * (a * 1.7).cos(),
                )),
            );
        }
        2 => {
            dispatch_live_event(
                view,
                &Event::Scroll {
                    pos: pos(370.0, 290.0),
                    delta_x: 0.0,
                    delta_y: if (step / 10) % 2 == 0 { -10.0 } else { 10.0 },
                    modifiers: mods,
                },
            );
        }
        3 => {
            if local < 0.05 {
                // The pointer arrives first and a frame lays out before the press, as it does for
                // a person: the composer opens on hover.
                let at = drive_click_point();
                dispatch_live_event(view, &Event::PointerMove(at));
            }
            if local >= 0.3 && DRIVE_CLICKED.with(|c| !c.replace(true)) {
                // `RUSTY_GUI_FRAME_DRIVE_CLICK=x,y` picks the field to type into (default: the
                // search field).
                let at = drive_press_point();
                let moved = false;
                let down = dispatch_live_event(
                    view,
                    &Event::PointerDown {
                        pos: at,
                        button: MouseButton::Left,
                        modifiers: mods,
                    },
                );
                let up = dispatch_live_event(
                    view,
                    &Event::PointerUp {
                        pos: at,
                        button: MouseButton::Left,
                        modifiers: mods,
                    },
                );
                let focus = live(view).and_then(|l| l.try_borrow().ok().map(|s| s.window.focused));
                eprintln!("drive: click {at:?} moved {moved} down {down} up {up} focus {focus:?}");
            }
            // Keystrokes at `RUSTY_GUI_FRAME_DRIVE_KEY_HZ` (default 10, a fast human), as text
            // that wraps; the composer keeps growing so growth costs show up.
            let hz = drive_env_f32("RUSTY_GUI_FRAME_DRIVE_KEY_HZ", 10.0).max(0.5);
            let n = (local * hz) as u32;
            if DRIVE_KEYS.with(|k| k.replace(n)) != n && local > 0.6 {
                const TEXT: &[u8] = b"the quick brown fox jumps over a lazy dog ";
                let c = TEXT[(n as usize) % TEXT.len()] as char;
                let kd = dispatch_live_event(
                    view,
                    &Event::KeyDown {
                        key: Key::Character(c),
                        modifiers: mods,
                        keypad: false,
                    },
                );
                let handled = dispatch_live_event(view, &Event::TextInput(c.to_string())) || kd;
                eprintln!("drive: kd {kd}");
                let focus = live(view).and_then(|l| {
                    l.try_borrow()
                        .ok()
                        .map(|s| (s.window.focused, s.input.blurred))
                });
                eprintln!("drive: key {n} {c:?} handled {handled} focus/blurred {focus:?}");
            }
        }
        4 => unsafe {
            let window = msg_id(view, sel("window"));
            if !window.is_null() {
                let set: unsafe extern "C" fn(Id, Sel, NSSize) =
                    std::mem::transmute(objc_msgSend as *const c_void);
                let w = 980.0 + f64::from((step * 7) % 300);
                set(
                    window,
                    sel("setContentSize:"),
                    NSSize {
                        width: w,
                        height: 800.0,
                    },
                );
            }
        },
        p if p >= 5 => unsafe { _exit(0) },
        _ => {}
    }
}

thread_local! {
    /// A repaint was requested by a non-tick event since the last frame (stats level 2).
    static ASKED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// The last pointer move that asked for no repaint since the last frame (stats level 2).
    static QUIET_MOVE: std::cell::Cell<Option<Point>> = const { std::cell::Cell::new(None) };
    /// The scripted drive is in its resize phase, which counts as a live resize.
    static DRIVE_RESIZING: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    static DRIVE_CALLS: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
    static DRIVE_CLICKED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    static DRIVE_KEYS: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
    static DRIVE_PHASE: std::cell::Cell<u32> = const { std::cell::Cell::new(u32::MAX) };
}

fn set_cursor(icon: CursorIcon) {
    let name = match icon {
        CursorIcon::Default => "arrowCursor",
        CursorIcon::Text => "IBeamCursor",
        CursorIcon::Pointer => "pointingHandCursor",
        CursorIcon::ResizeEW => "resizeLeftRightCursor",
        CursorIcon::ResizeNS => "resizeUpDownCursor",
        CursorIcon::Grab => "openHandCursor",
        CursorIcon::Grabbing => "closedHandCursor",
        CursorIcon::NotAllowed => "operationNotAllowedCursor",
        CursorIcon::Crosshair => "crosshairCursor",
    };
    unsafe {
        msg_void(msg_id(cls("NSCursor"), sel(name)), sel("set"));
    }
}

pub(super) fn dispatch_live_event(view: Id, event: &Event) -> bool {
    if matches!(
        event,
        Event::PointerMove(_)
            | Event::PointerDown { .. }
            | Event::PointerUp { .. }
            | Event::Scroll { .. }
            | Event::KeyDown { .. }
            | Event::TextInput(_)
    ) {
        with_stats(|s| s.input(Instant::now()));
    }
    let Some(live) = live(view) else { return false };
    let (resp, changed, focus_changed) = {
        let Ok(mut state) = live.try_borrow_mut() else {
            return false;
        };
        let LiveState {
            input,
            window,
            widget,
            ..
        } = &mut *state;
        let Some(widget) = widget else { return false };
        let prev = input.cursor;
        if event.is_pointer() {
            input.pointer = NATIVE_POINTER.get();
        }
        let ctx = UiContext {
            theme: &window.theme,
            focused: window.focused,
            scale_factor: window.scale_factor,
            compact: window.compact,
            focus_visible: input.focus_visible,
        };
        // Opted-in background windows keep pumping application work while a companion
        // is key, even though ordinary keyboard and pointer input stays blocked.
        let background = matches!(event, Event::Wake | Event::User(_))
            && HOST.with_borrow(|h| h.hide_on_close.contains_key(&window.id));
        let (resp, focus) = if input.blurred && background {
            (
                input.in_window(|_| widget.handle_event(event, &ctx)),
                ctx.focused,
            )
        } else {
            input.dispatch(widget.as_mut(), event, ctx)
        };
        let focus_changed = focus != window.focused;
        window.focus(focus);
        let changed = (prev != input.cursor).then_some(input.cursor);
        state.sync_timer(view);
        (resp, changed, focus_changed)
    };
    if let Some(icon) = changed {
        set_cursor(icon);
    }
    if resp.needs_repaint || focus_changed {
        request_frame(view);
    }
    if (resp.needs_repaint || focus_changed) && !matches!(event, Event::Tick { .. }) {
        with_stats(FrameStats::repaint_requested);
    }
    if frame_stats::level() >= 2 && !matches!(event, Event::Tick { .. }) {
        // Instrumentation: a pointer move that asked for no repaint, and the pointer.
        if resp.needs_repaint || focus_changed {
            ASKED.set(true);
        } else if let Event::PointerMove(p) = event {
            QUIET_MOVE.set(Some(*p));
        }
    }
    resp.handled
}

/// Routes an accessibility action into the window's widget tree, mirroring
/// [`dispatch_live_event`]. Returns whether the widget handled the action.
pub(super) fn dispatch_live_action(
    view: Id,
    target: crate::WidgetId,
    action: &crate::AccessAction,
) -> bool {
    let Some(live) = live(view) else { return false };
    let (resp, focus_changed) = {
        let Ok(mut state) = live.try_borrow_mut() else {
            return false;
        };
        let LiveState {
            input,
            window,
            widget,
            ..
        } = &mut *state;
        let Some(widget) = widget else { return false };
        let bounds = content_bounds(window);
        let ctx = UiContext {
            theme: &window.theme,
            focused: window.focused,
            scale_factor: window.scale_factor,
            compact: window.compact,
            focus_visible: input.focus_visible,
        };
        let (resp, focus) = input.perform_action(widget.as_mut(), target, action, bounds, ctx);
        let focus_changed = focus != window.focused;
        window.focus(focus);
        // A covered window may not draw for a long time, and whoever acted reads back now.
        if state.ax.is_live() {
            state.layout_widget();
            let focused = state.reading_focus();
            let LiveState { ax, window, .. } = &mut *state;
            if window
                .layout
                .as_ref()
                .is_some_and(|layout| ax.update(layout, focused))
            {
                macos_accessibility::schedule_flush(view);
            }
        }
        state.sync_timer(view);
        (resp, focus_changed)
    };
    if resp.needs_repaint || focus_changed {
        request_frame(view);
    }
    resp.handled || resp.needs_repaint || resp.request_focus
}

extern "C" fn window_resigned(view: Id, _cmd: Sel, _notice: Id) {
    with_stats(|_| {
        eprintln!("frame-stats: window lost key status (input is ignored until it returns)")
    });
    macos_input::settle(view);
    dispatch_live_event(view, &Event::FocusLost);
}
extern "C" fn window_became_key(view: Id, _cmd: Sel, _notice: Id) {
    with_stats(|_| eprintln!("frame-stats: window became key"));
    window_resized(view, _cmd, _notice);
    dispatch_live_event(view, &Event::FocusGained);
}
extern "C" fn backing_changed(view: Id, _cmd: Sel, _notice: Id) {
    unsafe {
        msg_void_bool(view, sel("setNeedsDisplay:"), YES);
    }
}

extern "C" fn view_accepts_first_mouse(view: Id, _cmd: Sel, _event: Id) -> Bool {
    if live(view).is_some_and(|s| {
        s.try_borrow()
            .is_ok_and(|s| super::macos_panel::takes_first_mouse(s.window.kind))
    }) {
        YES
    } else {
        NO
    }
}

extern "C" fn view_accepts_first_responder(_self: Id, _cmd: Sel) -> Bool {
    YES
}

// Coalesce requests before recording. Metal can present directly; only
// Quartz needs an AppKit draw, and we know the dirty rectangles by then.
fn request_frame(view: Id) {
    let Some(state) = live(view) else { return };
    let Ok(mut state) = state.try_borrow_mut() else {
        return;
    };
    state.present.pending = true;
    state.sync_timer(view);
}

fn invalidate_rect(view: Id, rect: NSRect) {
    unsafe {
        let invalidate: unsafe extern "C" fn(Id, Sel, NSRect) =
            std::mem::transmute(objc_msgSend as *const c_void);
        invalidate(view, sel("setNeedsDisplayInRect:"), rect);
    }
}

extern "C" fn view_draw_rect(this: Id, _cmd: Sel, dirty: NSRect) {
    start_drive(this);
    render_frame(this, Some(dirty), ptr::null_mut());
}

/// While Metal shows the window, AppKit must not make a picture of its own for `drawRect:`. It
/// takes twice the memory of the window's pixels and nobody sees it.
extern "C" fn view_wants_update_layer(this: Id, _cmd: Sel) -> Bool {
    let metal = live(this).is_some_and(|s| {
        s.try_borrow()
            .is_ok_and(|s| s.metal.is_some() && !s.present.quartz)
    });
    if metal { YES } else { NO }
}

extern "C" fn view_update_layer(this: Id, _cmd: Sel) {
    start_drive(this);
    let bounds = unsafe {
        msg_void_id(
            msg_id(this, sel("layer")),
            sel("setContents:"),
            ptr::null_mut(),
        );
        msg_rect(this, sel("bounds"))
    };
    render_frame(this, Some(bounds), ptr::null_mut());
}

fn render_frame(this: Id, exposure: Option<NSRect>, update: Id) {
    static TRACE: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    let start = TRACE.get_or_init(frame_stats::enabled).then(Instant::now);
    let bounds = unsafe { msg_rect(this, sel("bounds")) };
    let window = unsafe { msg_id(this, sel("window")) };
    let backing = if !window.is_null() {
        (unsafe { msg_f64(window, sel("backingScaleFactor")) } as f32).clamp(1.0, 4.0)
    } else {
        1.0
    };
    // While the edge is being dragged every frame is a whole-window repaint, so the window
    // draws at one pixel per point of the screen (a quarter of the pixels at 2x) and Core Animation scales
    // it. The sharp frame follows the moment the drag ends.
    let zoom = zoom_of(this);
    let scale = zoom as f32
        * if backing > 1.0 && live_resize(window) {
            1.0
        } else {
            backing
        };
    let logical_w = (bounds.size.width / zoom).round().max(1.0) as u32;
    let logical_h = (bounds.size.height / zoom).round().max(1.0) as u32;

    let Some(live) = live(this) else {
        return;
    };
    let Ok(mut state) = live.try_borrow_mut() else {
        return;
    };
    let size = Size::new(logical_w as f32, logical_h as f32);
    if state.window.chrome.is_custom() && !window.is_null() {
        // AppKit re-lays out its title bar during display; restore the traffic lights.
        let chrome = state.window.chrome;
        unsafe { super::macos_chrome::layout_controls(window, &chrome) };
    }
    if state.window.viewport.size() != size || state.window.scale_factor != scale {
        state.window.resize(size, scale);
        state.pixmap = Pixmap::new(logical_w, logical_h, scale);
        state.painter.invalidate();
        state.present = PresentState::default();
        drop(state);
        dispatch_live_event(this, &Event::Resize(size));
        let Ok(updated) = live.try_borrow_mut() else {
            return;
        };
        state = updated;
    }
    if state.occluded {
        return;
    }
    if state.metal.as_ref().is_some_and(MetalRenderer::failed) {
        if let Some(metal) = state.metal.as_mut() {
            metal.invalidate();
        }
        state.present = PresentState::default();
        state.painter.invalidate();
    }
    if state.present.shown {
        if let Some(dirty) = exposure {
            if state.present.quartz {
                draw_quartz(this, &state.pixmap, bounds, dirty);
                return;
            }
        }
        if exposure.is_some() || !state.present.pending {
            return;
        }
    }
    let LiveState { metal, pixmap, .. } = &mut *state;
    if let Some(renderer) = metal {
        if renderer.configure(bounds, pixmap)
            || exposure.is_some()
            || !renderer.can_draw(this, update)
        {
            // Leave damage tracking untouched until we have both a drawable
            // and a free slot. Coalesce subsequent input into this request.
            state.present.pending = true;
            state.sync_timer(this);
            return;
        }
    }
    state.present.pending = false;
    let layout_start = Instant::now();
    state.layout_widget();
    if state.input.armed {
        state.sync_timer(this);
    }
    let reading_focus = state.ax.is_live().then(|| state.reading_focus()).flatten();
    let layout_ms = layout_start.elapsed().as_secs_f32() * 1000.0;
    let paint_start = Instant::now();
    let LiveState {
        input,
        window,
        widget,
        pixmap,
        painter,
        metal,
        handle,
        present,
        ax,
        ..
    } = &mut *state;
    let mut recorded = None;
    let mut foreground = crate::paint::FrameDamage::Full;
    // Some(false) still means the host must composite the previous backdrop.
    let mut backdrop_changed = None;
    let ctx = UiContext {
        theme: &window.theme,
        focused: window.focused,
        scale_factor: scale,
        compact: window.compact,
        focus_visible: input.focus_visible,
    };
    let panel = matches!(window.kind, WindowKind::Panel(_));
    let bg = if panel {
        crate::Color::TRANSPARENT
    } else {
        window.theme.palette.bg
    };
    // A menu for a misspelled word is the window's own and lies over the widgets.
    let shown = widget.as_ref().map(|w| input.with_menu(w.as_ref()));
    if let Some(widget) = &shown {
        let capturing = handle.as_ref().is_some_and(|h| h.frame_capture());
        let _device =
            crate::widgets::scene3d::native::window(metal.is_some() && !capturing && !panel);
        if !capturing && !panel && window.scene.is_none() {
            recorded = crate::paint::record_native(widget, &ctx, size, bg);
        }
        if recorded.is_none() && window.scene.is_none() {
            if !capturing && !panel {
                if let Some(renderer) = metal.as_mut() {
                    if let Some(frame) =
                        painter.paint_layered(pixmap, renderer, |canvas| widget.paint(canvas, &ctx))
                    {
                        foreground = frame.damage;
                        backdrop_changed = Some(frame.backdrop_changed);
                    }
                }
            }
            if backdrop_changed.is_none() {
                foreground = painter.paint(pixmap, bg, |canvas| widget.paint(canvas, &ctx));
                if let Some(handle) = handle {
                    if capturing
                        && (foreground != crate::paint::FrameDamage::None
                            || handle.last_frame_shared().is_none())
                    {
                        handle.publish_frame(pixmap);
                    }
                }
            }
        }
    }
    if let Some(layout) = window.layout.as_ref() {
        if ax.update(layout, reading_focus) {
            macos_accessibility::schedule_flush(this);
        }
    }
    window.invalidation = crate::Invalidation::NONE;
    window.redraw = crate::RedrawRequest::None;
    // An explicit window scene takes precedence over the widget's recorded scene.
    let recorded = recorded.map(std::sync::Arc::new);
    let scene = window.scene.as_ref().or(recorded.as_deref());
    let mut damage = if let Some(scene) = scene {
        painter.invalidate();
        match (&window.scene, &recorded) {
            (None, Some(owned)) => present.tracker.compute_shared(owned.clone()),
            _ => present.tracker.compute(scene),
        }
    } else {
        present.tracker.reset();
        match foreground {
            crate::paint::FrameDamage::None => Damage::None,
            crate::paint::FrameDamage::Regions(regions) => Damage::Regions(regions),
            crate::paint::FrameDamage::Full => Damage::Full,
        }
    };
    let physical = crate::renderer::PhysicalSize::new(pixmap.width, pixmap.height);
    let mut rects = damage_pixel_rects(&damage, scale, physical);
    let record_us = start.map_or(0, |t| t.elapsed().as_micros());
    // CPU wall time only. Metal rasterization is asynchronous and included
    // here only to the extent that submitting the frame blocks on the GPU.
    let report = |backend: &str,
                  raster_us: u64,
                  damage: &Damage,
                  times: super::macos_metal::PresentTimes| {
        if let Some(t) = start {
            let total = t.elapsed().as_micros();
            let present = total.saturating_sub(record_us + u128::from(raster_us));
            let area: u64 = damage_pixel_rects(damage, scale, physical)
                .iter()
                .map(PixelRect::area)
                .sum();
            eprintln!(
                "frame {backend} {}x{} dirty_px={area} record_us={record_us} raster_us={raster_us} present_us={present} total_us={total} acquire_us={} encode_us={} wait_us={} schedule_us={} commit_us={} blit_px={}",
                physical.width,
                physical.height,
                times.acquire,
                times.encode,
                times.wait,
                times.present,
                times.commit,
                times.pixels
            );
        }
    };
    let paint_ms = paint_start.elapsed().as_secs_f32() * 1000.0;
    let stats = if scene.is_some() {
        crate::paint::PaintReport {
            track_ms: paint_ms,
            full: matches!(damage, Damage::Full),
            damage_share: rects.iter().map(PixelRect::area).sum::<u64>() as f32
                / (physical.width as f32 * physical.height as f32),
            ..Default::default()
        }
    } else {
        painter.last_report()
    };
    if frame_stats::level() >= 2 {
        eprintln!("frame-stats damage {damage:?}");
        let asked = ASKED.replace(false);
        let quiet = QUIET_MOVE.take();
        if let (false, Some(p), true) = (asked, quiet, !damage.is_empty()) {
            eprintln!(
                "frame-stats late damage: pointer {p:?} moved without a repaint request, shown by a later frame: {damage:?}"
            );
        }
    }
    let present_start = Instant::now();
    let record = |presenter: Presenter| {
        let now = Instant::now();
        with_stats(|s| {
            let latency_ms = s.take_latency(now);
            let frame = Frame {
                layout_ms,
                paint_ms,
                present_ms: now.duration_since(present_start).as_secs_f32() * 1000.0,
                presenter,
                track_ms: stats.track_ms,
                repaint_ms: stats.repaint_ms,
                damage_share: stats.damage_share,
                full: stats.full,
                latency_ms,
            };
            s.frame(frame, now);
            if let Some(at) = stats.opaque_at {
                eprintln!("frame-stats full repaint: pixel-reading call at {at}");
            }
            if let Some(line) = s.report(now) {
                eprintln!("{line}");
            }
        });
    };
    // Identical scene already on screen (layer contents persist): present nothing.
    if rects.is_empty() && backdrop_changed != Some(true) && present.shown {
        report("skip", 0, &damage, Default::default());
        return;
    }
    present.shown = false;
    let was_quartz = std::mem::take(&mut present.quartz);
    if let Some(renderer) = metal {
        if renderer.present(scene, pixmap, update, &rects, backdrop_changed) {
            record(Presenter::Metal);
            present.shown = true;
            present.pixmap_current = false;
            if let Some(delay) = renderer.plan_rest(Instant::now()) {
                rest_after(delay, this);
            }
            if was_quartz {
                // Drops the picture AppKit kept for the window.
                unsafe { msg_void_bool(this, sel("setNeedsDisplay:"), YES) };
            }
            report("metal", 0, &damage, renderer.times);
            return;
        }
        if backdrop_changed.is_some() {
            // A foreground alone is not a valid Quartz fallback.
            if let Some(widget) = &shown {
                painter.paint(pixmap, bg, |canvas| widget.paint(canvas, &ctx));
                damage = Damage::Full;
                rects = damage_pixel_rects(&damage, scale, physical);
            }
        }
    }
    let mut raster_us = 0;
    if let Some(scene) = scene {
        // The pixmap is stale after a Metal frame: repaint it completely once.
        if !present.pixmap_current {
            damage = Damage::Full;
            rects = damage_pixel_rects(&damage, scale, physical);
        }
        let mut surface = CpuSurface {
            pixmap: std::mem::replace(pixmap, Pixmap::new(1, 1, 1.)),
        };
        let rendered = CpuRenderer::new().render(&mut surface, scene, &damage);
        *pixmap = surface.pixmap;
        if rendered.is_err() {
            // Unrenderable surface: retry in full next time.
            present.tracker.invalidate_all();
            present.pixmap_current = false;
            return;
        }
        raster_us = rendered.map_or(0, |stats| stats.raster_us);
        present.pixmap_current = true;
        // Unsupported scenes can still use Metal for a dirty RGBA upload.
        if let Some(renderer) = metal {
            if renderer.present(None, pixmap, update, &rects, None) {
                record(Presenter::Metal);
                present.shown = true;
                if let Some(delay) = renderer.plan_rest(Instant::now()) {
                    rest_after(delay, this);
                }
                report("upload", raster_us, &damage, renderer.times);
                return;
            }
        }
    }
    // An upload failure can expose an AppKit backing store that has not
    // received any of the previous Metal frames.
    if !was_quartz {
        damage = Damage::Full;
        rects = damage_pixel_rects(&damage, scale, physical);
    }
    present.quartz = true;
    present.shown = true;
    if let Some(dirty) = exposure {
        draw_quartz(this, pixmap, bounds, dirty);
    } else {
        drop(state);
        for r in rects {
            invalidate_rect(this, quartz_rect(bounds, r, scale / zoom as f32));
        }
        unsafe {
            msg_void(this, sel("displayIfNeeded"));
        }
    }
    record(Presenter::Cpu);
    report("quartz", raster_us, &damage, Default::default());
}

// The NSView is unflipped, while the backing pixels start at the top left.
fn quartz_rect(bounds: NSRect, r: PixelRect, scale: f32) -> NSRect {
    let scale = f64::from(scale);
    NSRect {
        origin: NSPoint {
            x: f64::from(r.x) / scale,
            y: bounds.size.height - f64::from(r.y + r.height) / scale,
        },
        size: NSSize {
            width: f64::from(r.width) / scale,
            height: f64::from(r.height) / scale,
        },
    }
}

fn draw_quartz(view: Id, pixmap: &Pixmap, bounds: NSRect, dirty: NSRect) {
    let scale = pixmap.scale_factor / zoom_of(view) as f32;
    // drawRect receives the bounding box. Ask for the actual invalid
    // rectangles while AppKit owns them, including any exposed regions.
    let mut rects: *const NSRect = ptr::null();
    let mut count: isize = 0;
    unsafe {
        let get: unsafe extern "C" fn(Id, Sel, *mut *const NSRect, *mut isize) =
            std::mem::transmute(objc_msgSend as *const c_void);
        get(
            view,
            sel("getRectsBeingDrawn:count:"),
            &mut rects,
            &mut count,
        );
        if !rects.is_null() && count > 0 {
            for &r in std::slice::from_raw_parts(rects, count as usize) {
                draw_quartz_rect(pixmap, bounds, r, scale);
            }
            return;
        }
    }
    draw_quartz_rect(pixmap, bounds, dirty, scale);
}

/// `per_point` counts the pixels for a point of the screen.
fn draw_quartz_rect(pixmap: &Pixmap, bounds: NSRect, dirty: NSRect, per_point: f32) {
    let scale = f64::from(per_point);
    let top = bounds.size.height - dirty.origin.y;
    let x = (dirty.origin.x * scale).floor() as u32;
    let y = ((top - dirty.size.height) * scale).floor() as u32;
    let right = (((dirty.origin.x + dirty.size.width) * scale).ceil() as u32).min(pixmap.width);
    let bottom = ((top * scale).ceil() as u32).min(pixmap.height);
    if x >= right || y >= bottom {
        return;
    }
    let r = PixelRect {
        x,
        y,
        width: right - x,
        height: bottom - y,
    };
    unsafe {
        let ns_ctx = msg_id(cls("NSGraphicsContext"), sel("currentContext"));
        let cg_ctx = msg_id(ns_ctx, sel("CGContext"));
        if cg_ctx.is_null() {
            return;
        }
        let color_space = CGColorSpaceCreateDeviceRGB();
        if color_space.is_null() {
            return;
        }
        // Quartz may defer consuming the image beyond drawRect. Transfer
        // the backing bytes to the provider until its final release.
        let mut bytes = Vec::with_capacity(r.area() as usize * 4);
        crop_rect(&pixmap.data, pixmap.width, &r, &mut bytes);
        let bytes = bytes.into_boxed_slice();
        let len = bytes.len();
        let data = Box::into_raw(bytes).cast::<c_void>();
        let provider = CGDataProviderCreateWithData(ptr::null_mut(), data, len, release_pixels);
        if provider.is_null() {
            release_pixels(ptr::null_mut(), data, len);
            CGColorSpaceRelease(color_space);
            return;
        }
        // kCGBitmapByteOrderDefault (0) | kCGImageAlphaLast (3) => RGBA8 non-premultiplied.
        let bitmap_info: u32 = 3;
        let image = CGImageCreate(
            r.width as usize,
            r.height as usize,
            8,
            32,
            (r.width as usize) * 4,
            color_space,
            bitmap_info,
            provider,
            ptr::null(),
            false,
            0,
        );
        if !image.is_null() {
            // Translucent panel pixels replace previous pixels in just this region.
            let dest = quartz_rect(bounds, r, per_point);
            CGContextClearRect(cg_ctx, dest);
            CGContextDrawImage(cg_ctx, dest, image);
            CGImageRelease(image);
        }
        CGDataProviderRelease(provider);
        CGColorSpaceRelease(color_space);
    }
}

unsafe extern "C" fn release_pixels(_: Id, data: *const c_void, len: usize) {
    let slice = ptr::slice_from_raw_parts_mut(data.cast_mut().cast::<u8>(), len);
    // SAFETY: CoreGraphics calls this once with the box given to the data provider and its length.
    unsafe {
        drop(Box::from_raw(slice));
    }
}

fn press_events(pos: Point, modifiers: Modifiers, count: isize) -> [Option<Event>; 2] {
    let button = MouseButton::Left;
    [
        Some(Event::PointerDown {
            pos,
            button,
            modifiers,
        }),
        (count >= 2).then_some(Event::MultiClick {
            pos,
            button,
            count: count.min(u8::MAX as isize) as u8,
            modifiers,
        }),
    ]
}

thread_local! {
    /// Timestamp and device kind of the native event whose handler is running.
    static NATIVE_POINTER: std::cell::Cell<Option<PointerInfo>> = const { std::cell::Cell::new(None) };
    /// The held left button was pressed with Control, the Mac's secondary click.
    static CONTROL_CLICK: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Reads the AppKit timestamp (seconds since boot) and mouse subtype (tablet point/proximity
/// are pens, touch is a finger) of a mouse-type `NSEvent`.
unsafe fn native_pointer_info(event: Id, has_subtype: bool) -> PointerInfo {
    unsafe {
        let ms = (msg_f64(event, sel("timestamp")) * 1000.0).max(0.0) as u64;
        let kind = if has_subtype {
            let f: unsafe extern "C" fn(Id, Sel) -> i16 =
                std::mem::transmute(objc_msgSend as *const c_void);
            match f(event, sel("subtype")) {
                1 | 2 => PointerKind::Pen,
                3 => PointerKind::Touch,
                _ => PointerKind::Mouse,
            }
        } else {
            PointerKind::Mouse
        };
        let info = PointerInfo::new(ms, kind);
        if kind == PointerKind::Pen {
            let f: unsafe extern "C" fn(Id, Sel) -> f32 =
                std::mem::transmute(objc_msgSend as *const c_void);
            return info.with_pressure(f(event, sel("pressure")));
        }
        info
    }
}

/// Publishes `info` to every pointer event dispatched while `body` runs.
fn with_native_pointer<R>(info: PointerInfo, body: impl FnOnce() -> R) -> R {
    let previous = NATIVE_POINTER.replace(Some(info));
    let result = body();
    NATIVE_POINTER.set(previous);
    result
}

extern "C" fn view_mouse_down(this: Id, _cmd: Sel, event: Id) {
    let info = unsafe { native_pointer_info(event, true) };
    with_native_pointer(info, || view_mouse_down_inner(this, event));
}

fn secondary_press(pos: Point, modifiers: Modifiers) -> [Event; 2] {
    let button = MouseButton::Right;
    [
        Event::PointerDown {
            pos,
            button,
            modifiers,
        },
        Event::ContextMenu { pos },
    ]
}

fn view_mouse_down_inner(this: Id, event: Id) {
    macos_input::settle(this);
    let pos = unsafe { event_point_in_view(this, event) };
    let mods = modifiers_from_flags(unsafe { msg_usize(event, sel("modifierFlags")) });
    let count = unsafe {
        let f: unsafe extern "C" fn(Id, Sel) -> isize =
            std::mem::transmute(objc_msgSend as *const c_void);
        f(event, sel("clickCount"))
    };
    CONTROL_CLICK.set(mods.ctrl);
    if mods.ctrl {
        for e in secondary_press(pos, mods) {
            dispatch_live_event(this, &e);
        }
        return;
    }
    let mut handled = false;
    for e in press_events(pos, mods, count).into_iter().flatten() {
        handled |= dispatch_live_event(this, &e);
    }
    // Unhandled presses in a custom title bar band move the window.
    if !handled && count == 1 {
        let in_band = live(this)
            .and_then(|s| {
                s.try_borrow()
                    .ok()
                    .map(|s| s.window.chrome.in_title_bar(pos, s.window.viewport.width))
            })
            .unwrap_or(false);
        let window = unsafe { msg_id(this, sel("window")) };
        if in_band && !window.is_null() {
            unsafe { super::macos_chrome::start_drag(window, event) };
        }
    }
}

/// Points one wheel line scrolls, as on the other platforms.
const WHEEL_STEP: f32 = 40.;

/// `precise` devices (trackpads, Magic Mouse) report points, a wheel reports lines.
fn scroll_event(pos: Point, dx: f64, dy: f64, precise: bool, modifiers: Modifiers) -> Event {
    let unit = if precise { 1. } else { WHEEL_STEP };
    // AppKit already applies the user's scrolling preference. Like NSScrollView,
    // convert content motion to viewport offsets on both axes exactly once.
    Event::Scroll {
        pos,
        delta_x: -dx as f32 * unit,
        delta_y: -dy as f32 * unit,
        modifiers,
    }
}

/// Maps an `NSEvent` scroll phase (`phase`, `momentumPhase`) to the edge event to send
/// `(before, after)` the matching [`Event::Scroll`] deltas.
fn scroll_phase_edges(phase: usize, momentum: usize) -> (Option<ScrollPhase>, Option<ScrollPhase>) {
    // NSEventPhaseBegan = 1, Changed = 4, Ended = 8, Cancelled = 16, MayBegin = 32.
    const BEGAN: usize = 1;
    const ENDED: usize = 8;
    const CANCELLED: usize = 16;
    if momentum & BEGAN != 0 {
        (Some(ScrollPhase::MomentumBegan), None)
    } else if momentum & (ENDED | CANCELLED) != 0 {
        (None, Some(ScrollPhase::MomentumEnded))
    } else if phase & BEGAN != 0 {
        (Some(ScrollPhase::Began), None)
    } else if phase & ENDED != 0 {
        (None, Some(ScrollPhase::Ended))
    } else if phase & CANCELLED != 0 {
        (None, Some(ScrollPhase::Cancelled))
    } else {
        (None, None)
    }
}

extern "C" fn view_scroll(this: Id, _cmd: Sel, event: Id) {
    let info = unsafe { native_pointer_info(event, false) };
    with_native_pointer(info, || view_scroll_inner(this, event));
}

fn view_scroll_inner(this: Id, event: Id) {
    unsafe {
        let pos = event_point_in_view(this, event);
        let (before, after) = scroll_phase_edges(
            msg_usize(event, sel("phase")),
            msg_usize(event, sel("momentumPhase")),
        );
        if let Some(phase) = before {
            dispatch_live_event(this, &Event::ScrollPhase { pos, phase });
        }
        let precise: unsafe extern "C" fn(Id, Sel) -> Bool =
            std::mem::transmute(objc_msgSend as *const c_void);
        dispatch_live_event(
            this,
            &scroll_event(
                pos,
                msg_f64(event, sel("scrollingDeltaX")) / zoom_of(this),
                msg_f64(event, sel("scrollingDeltaY")) / zoom_of(this),
                precise(event, sel("hasPreciseScrollingDeltas")) != NO,
                modifiers_from_flags(msg_usize(event, sel("modifierFlags"))),
            ),
        );
        if let Some(phase) = after {
            dispatch_live_event(this, &Event::ScrollPhase { pos, phase });
        }
    }
}

/// Trackpad pinch: `NSEvent.magnification` is already a relative scale change.
fn magnify_event(pos: Point, magnification: f64) -> Event {
    Event::Magnify {
        pos,
        delta: magnification as f32,
    }
}

/// Trackpad twist: `NSEvent.rotation` is counter-clockwise degrees; events are clockwise radians.
fn rotate_event(pos: Point, degrees: f32) -> Event {
    Event::Rotate {
        pos,
        delta: -degrees.to_radians(),
    }
}

extern "C" fn view_magnify(this: Id, _cmd: Sel, event: Id) {
    unsafe {
        let pos = event_point_in_view(this, event);
        dispatch_live_event(
            this,
            &magnify_event(pos, msg_f64(event, sel("magnification"))),
        );
    }
}

extern "C" fn view_rotate(this: Id, _cmd: Sel, event: Id) {
    unsafe {
        let pos = event_point_in_view(this, event);
        let rotation: unsafe extern "C" fn(Id, Sel) -> f32 =
            std::mem::transmute(objc_msgSend as *const c_void);
        dispatch_live_event(this, &rotate_event(pos, rotation(event, sel("rotation"))));
    }
}

extern "C" fn view_smart_magnify(this: Id, _cmd: Sel, event: Id) {
    let pos = unsafe { event_point_in_view(this, event) };
    dispatch_live_event(this, &Event::SmartMagnify { pos });
}

extern "C" fn view_button(this: Id, cmd: Sel, event: Id) {
    let info = unsafe { native_pointer_info(event, true) };
    with_native_pointer(info, || view_button_inner(this, cmd, event));
}

/// Whether a side button, by its `NSEvent.buttonNumber`, means Forward (else Back).
fn side_button(number: usize) -> Option<bool> {
    match number {
        3 => Some(false),
        4 => Some(true),
        _ => None,
    }
}

/// Drivers of some mice send this for the side buttons, as a sweep with three fingers does.
extern "C" fn view_swipe(this: Id, _cmd: Sel, event: Id) {
    let across = unsafe { msg_f64(event, sel("deltaX")) };
    if across != 0. {
        let pos = unsafe { event_point_in_view(this, event) };
        let forward = across < 0.;
        dispatch_live_event(this, &Event::Navigate { pos, forward });
    }
}

/// The button an `NSEvent.buttonNumber` stands for. [`side_button`] knows the ones after these,
/// which must not act as a middle click.
fn mouse_button(number: usize) -> Option<MouseButton> {
    match number {
        0 => Some(MouseButton::Left),
        1 => Some(MouseButton::Right),
        2 => Some(MouseButton::Middle),
        _ => None,
    }
}

/// Asks AppKit to say when the pointer leaves the content, also while another app is in front.
unsafe fn watch_pointer(view: Id) {
    unsafe {
        let init: unsafe extern "C" fn(Id, Sel, NSRect, usize, Id, Id) -> Id =
            std::mem::transmute(objc_msgSend as *const c_void);
        // Entered and exited, always active, and the visible part of the view whatever its size.
        let area = init(
            msg_id(cls("NSTrackingArea"), sel("alloc")),
            sel("initWithRect:options:owner:userInfo:"),
            msg_rect(view, sel("bounds")),
            0x01 | 0x80 | 0x200,
            view,
            ptr::null_mut(),
        );
        if !area.is_null() {
            msg_void_id(view, sel("addTrackingArea:"), area);
            msg_void(area, sel("release"));
        }
    }
}

extern "C" fn view_pointer_exited(this: Id, _cmd: Sel, _event: Id) {
    pointer_left(this);
}

/// Tells the widgets that the pointer is gone. A drag goes on outside, so while a button is down
/// this waits for its release.
fn pointer_left(view: Id) {
    if unsafe { msg_usize(cls("NSEvent"), sel("pressedMouseButtons")) } == 0 {
        dispatch_live_event(view, &Event::PointerMove(super::OUTSIDE));
    }
}

/// Whether a press at `at`, in screen coordinates, would go to something other than the content
/// of `view`: another window, a title bar or the desktop.
fn is_elsewhere(view: Id, at: NSPoint) -> bool {
    unsafe {
        let window = msg_id(view, sel("window"));
        if window.is_null() {
            return true;
        }
        let from_screen: unsafe extern "C" fn(Id, Sel, NSPoint) -> NSPoint =
            std::mem::transmute(objc_msgSend as *const c_void);
        let local = from_screen(window, sel("convertPointFromScreen:"), at);
        let local =
            msg_point_from_view(view, sel("convertPoint:fromView:"), local, ptr::null_mut());
        let size = msg_rect(view, sel("bounds")).size;
        if !(0. ..size.width).contains(&local.x) || !(0. ..size.height).contains(&local.y) {
            return true;
        }
        let top: unsafe extern "C" fn(Class, Sel, NSPoint, isize) -> isize =
            std::mem::transmute(objc_msgSend as *const c_void);
        top(
            cls("NSWindow"),
            sel("windowNumberAtPoint:belowWindowWithWindowNumber:"),
            at,
            0,
        ) != msg_usize(window, sel("windowNumber")) as isize
    }
}

/// After something that kept the exit from arriving, such as a menu: ends the hover if the
/// pointer is no longer over `view`.
pub(super) fn recheck_pointer(view: Id) {
    let address = view as usize;
    MacWindowExecutor::defer(move |_| {
        let view = address as Id;
        if live(view).is_none() {
            return;
        }
        let at = unsafe { msg_point(cls("NSEvent"), sel("mouseLocation")) };
        if is_elsewhere(view, at) {
            pointer_left(view);
        }
    });
}

fn view_button_inner(this: Id, cmd: Sel, event: Id) {
    let pos = unsafe { event_point_in_view(this, event) };
    let modifiers = modifiers_from_flags(unsafe { msg_usize(event, sel("modifierFlags")) });
    let number = unsafe { msg_usize(event, sel("buttonNumber")) };
    let Some(mut button) = mouse_button(number) else {
        if let Some(forward) = side_button(number).filter(|_| cmd == sel("otherMouseUp:")) {
            dispatch_live_event(this, &Event::Navigate { pos, forward });
        }
        return;
    };
    // The release of a Control-click belongs to the secondary press it became.
    if button == MouseButton::Left && CONTROL_CLICK.take() {
        button = MouseButton::Right;
    }
    let e = if cmd == sel("rightMouseDown:") || cmd == sel("otherMouseDown:") {
        macos_input::settle(this);
        Event::PointerDown {
            pos,
            button,
            modifiers,
        }
    } else {
        Event::PointerUp {
            pos,
            button,
            modifiers,
        }
    };
    dispatch_live_event(this, &e);
    if cmd == sel("rightMouseDown:") {
        dispatch_live_event(this, &Event::ContextMenu { pos });
    }
    if cmd == sel("mouseUp:") || cmd == sel("rightMouseUp:") || cmd == sel("otherMouseUp:") {
        // The exit of a drag that ended outside.
        recheck_pointer(this);
    }
}

extern "C" fn view_mouse_moved(this: Id, _cmd: Sel, event: Id) {
    let info = unsafe { native_pointer_info(event, true) };
    with_native_pointer(info, || {
        let pos = unsafe { event_point_in_view(this, event) };
        dispatch_live_event(this, &Event::PointerMove(pos));
    });
}

fn event_text(event: Id, name: &str) -> String {
    unsafe {
        let chars = msg_id(event, sel(name));
        let utf8 = msg_id(chars, sel("UTF8String")).cast::<c_char>();
        if utf8.is_null() {
            return String::new();
        }
        CStr::from_ptr(utf8).to_string_lossy().into_owned()
    }
}

/// Whether a macOS key code is on the numeric keypad.
fn is_keypad_keycode(code: u16) -> bool {
    matches!(
        code,
        65 | 67 | 69 | 71 | 75 | 76 | 78 | 81 | 82..=89 | 91 | 92
    )
}

fn keystroke(event: Id) -> (Key, Modifiers, bool) {
    let code = unsafe { msg_u16(event, sel("keyCode")) };
    let mods = modifiers_from_flags(unsafe { msg_usize(event, sel("modifierFlags")) });
    (
        key_from_keycode(
            code,
            crate::input::shortcut_character(
                event_text(event, "charactersIgnoringModifiers")
                    .chars()
                    .next(),
                crate::input::us_character_mac(code),
                mods,
            ),
        ),
        mods,
        is_keypad_keycode(code),
    )
}

extern "C" fn view_key_down(this: Id, _cmd: Sel, event: Id) {
    let (key, modifiers, keypad) = keystroke(event);
    let marked = macos_input::has_mark(this);
    if marked && key == Key::Escape {
        macos_input::cancel(this);
        return;
    }
    // Candidate navigation and confirmation belong to the input method first.
    if (!marked || modifiers.meta || modifiers.ctrl)
        && dispatch_live_event(
            this,
            &Event::KeyDown {
                key,
                modifiers,
                keypad,
            },
        )
    {
        return;
    }
    if !modifiers.meta && !modifiers.ctrl {
        macos_input::interpret(this, event);
    }
}
extern "C" fn view_key_up(this: Id, _cmd: Sel, event: Id) {
    let (key, modifiers, _) = keystroke(event);
    dispatch_live_event(this, &Event::KeyUp { key, modifiers });
}

extern "C" fn app_should_terminate_after_last_window(_self: Id, _cmd: Sel, _app: Id) -> Bool {
    // Closing a companion while its owner is ordered out must not quit the app.
    if HOST.with_borrow(|h| h.hide_on_close.values().any(|&hidden| hidden)) {
        NO
    } else {
        YES
    }
}

// AppKit offers Command shortcuts to performKeyEquivalent: before keyDown:.
// Consume only editing shortcuts so other application/menu commands still work.
extern "C" fn view_key_equivalent(this: Id, _cmd: Sel, event: Id) -> Bool {
    let (key, modifiers, keypad) = keystroke(event);
    (editing_shortcut(key, modifiers)
        && dispatch_live_event(
            this,
            &Event::KeyDown {
                key,
                modifiers,
                keypad,
            },
        )) as Bool
}

pub(super) fn register_objc_classes() {
    REGISTER_CLASSES.call_once(|| unsafe {
        let bool_arg = if cfg!(target_arch = "aarch64") {
            c"B@:@"
        } else {
            c"c@:@"
        };
        let view = objc_allocateClassPair(cls("NSView"), c"RustyGuiView".as_ptr(), 0);
        if !view.is_null() {
            let bool_getter = if cfg!(target_arch = "aarch64") {
                c"B@:"
            } else {
                c"c@:"
            };
            class_addMethod(
                view,
                sel("drawRect:"),
                view_draw_rect as *const c_void,
                c"v@:{CGRect={CGPoint=dd}{CGSize=dd}}".as_ptr(),
            );
            class_addMethod(
                view,
                sel("wantsUpdateLayer"),
                view_wants_update_layer as *const c_void,
                bool_getter.as_ptr(),
            );
            class_addMethod(
                view,
                sel("updateLayer"),
                view_update_layer as *const c_void,
                c"v@:".as_ptr(),
            );
            class_addMethod(
                view,
                sel("acceptsFirstMouse:"),
                view_accepts_first_mouse as *const c_void,
                bool_arg.as_ptr(),
            );
            class_addMethod(
                view,
                sel("acceptsFirstResponder"),
                view_accepts_first_responder as *const c_void,
                bool_getter.as_ptr(),
            );
            class_addMethod(
                view,
                sel("performKeyEquivalent:"),
                view_key_equivalent as *const c_void,
                bool_arg.as_ptr(),
            );
            for (name, method) in [
                ("mouseDown:", view_mouse_down as extern "C" fn(Id, Sel, Id)),
                ("mouseUp:", view_button),
                ("rightMouseDown:", view_button),
                ("rightMouseUp:", view_button),
                ("otherMouseDown:", view_button),
                ("otherMouseUp:", view_button),
                ("mouseMoved:", view_mouse_moved),
                ("mouseExited:", view_pointer_exited),
                ("mouseDragged:", view_mouse_moved),
                ("scrollWheel:", view_scroll),
                ("magnifyWithEvent:", view_magnify),
                ("rotateWithEvent:", view_rotate),
                ("smartMagnifyWithEvent:", view_smart_magnify),
                ("swipeWithEvent:", view_swipe),
                ("keyDown:", view_key_down),
                ("keyUp:", view_key_up),
                ("rightMouseDragged:", view_mouse_moved),
                ("otherMouseDragged:", view_mouse_moved),
                ("rustyTick:", tick),
                ("rustyDrive:", drive),
                ("windowDidBecomeKey:", window_became_key),
                ("windowDidResignKey:", window_resigned),
                ("windowDidChangeBackingProperties:", backing_changed),
                ("windowWillClose:", window_will_close),
                ("windowDidChangeOcclusionState:", visibility_changed),
                ("windowDidMiniaturize:", visibility_changed),
                ("windowDidDeminiaturize:", visibility_changed),
                ("windowDidResize:", window_resized),
                ("windowDidChangeScreen:", screen_changed),
                ("windowDidEndLiveResize:", live_resize_ended),
                ("windowDidExitFullScreen:", window_resized),
                ("windowDidEnterFullScreen:", window_resized),
            ] {
                class_addMethod(view, sel(name), method as *const c_void, c"v@:@".as_ptr());
            }
            class_addMethod(
                view,
                sel("metalDisplayLink:needsUpdate:"),
                metal_tick as *const c_void,
                c"v@:@@".as_ptr(),
            );
            class_addMethod(
                view,
                sel("windowShouldClose:"),
                window_should_close as *const c_void,
                bool_arg.as_ptr(),
            );
            super::macos_native::register(view, bool_arg);
            macos_input::register(view, bool_getter);
            macos_accessibility::register(view);
            objc_registerClassPair(view);
        }
        let delegate = objc_allocateClassPair(cls("NSObject"), c"RustyGuiAppDelegate".as_ptr(), 0);
        if !delegate.is_null() {
            class_addMethod(
                delegate,
                sel("rustyMotion:"),
                motion_changed as *const c_void,
                c"v@:@".as_ptr(),
            );
            class_addMethod(
                delegate,
                sel("applicationShouldTerminateAfterLastWindowClosed:"),
                app_should_terminate_after_last_window as *const c_void,
                bool_arg.as_ptr(),
            );
            class_addMethod(
                delegate,
                sel("applicationShouldTerminate:"),
                app_should_terminate as *const c_void,
                c"Q@:@".as_ptr(),
            );
            class_addMethod(
                delegate,
                sel("applicationDockMenu:"),
                super::macos_native::dock_menu as *const c_void,
                c"@@:@".as_ptr(),
            );
            let reopen = if cfg!(target_arch = "aarch64") {
                c"B@:@B"
            } else {
                c"c@:@c"
            };
            class_addMethod(
                delegate,
                sel("applicationShouldHandleReopen:hasVisibleWindows:"),
                app_reopen as *const c_void,
                reopen.as_ptr(),
            );
            class_addMethod(
                delegate,
                sel("application:openURLs:"),
                app_open_urls as *const c_void,
                c"v@:@@".as_ptr(),
            );
            objc_registerClassPair(delegate);
        }
    });
}

/// `RUSTY_GUI_BACKGROUND=1` shows windows without activating the app or taking the keyboard, for
/// measurements and screenshots on a desktop someone is using.
fn in_background() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::var("RUSTY_GUI_BACKGROUND").is_ok_and(|v| v == "1"))
}

/// Opens a live native macOS window hosting `widget` and enters the AppKit run loop.
pub fn run_window<W: Widget + 'static>(config: WindowConfig, widget: W) -> Result<(), String> {
    run_windows([(config.into(), WindowContent::Widget(Box::new(widget)))])
}

/// Open independently themed widgets and recorded scenes in one AppKit run loop.
/// Call once on the main thread. Each window releases its resources on close.
pub fn run_windows(
    windows: impl IntoIterator<Item = (WindowSettings, WindowContent)>,
) -> Result<(), String> {
    if unsafe { pthread_main_np() } == 0 {
        return Err("AppKit requires the main thread".into());
    }
    let windows: Vec<_> = windows.into_iter().collect();
    if windows.is_empty() {
        return Ok(());
    }
    // An app made only of passive panels never takes the focus from what the person is using.
    let activates = !in_background()
        && windows.iter().any(|(settings, _)| match settings.kind {
            WindowKind::Normal => true,
            WindowKind::Panel(style) => style.focusable,
        });
    register_objc_classes();
    unsafe {
        let pool = msg_id(cls("NSAutoreleasePool"), sel("new"));
        let app = msg_id(cls("NSApplication"), sel("sharedApplication"));
        if app.is_null() {
            msg_void(pool, sel("drain"));
            return Err("Failed to initialize NSApplication".into());
        }
        let policy = isize::from(in_background()); // Regular or accessory
        let _ = msg_bool_isize(app, sel("setActivationPolicy:"), policy);
        let delegate = msg_id(cls("RustyGuiAppDelegate"), sel("new"));
        msg_void_id(app, sel("setDelegate:"), delegate);
        observe_motion(delegate, true);
        let result = windows
            .into_iter()
            .try_for_each(|(config, content)| open_window(config, content, true).map(|_| ()));
        if result.is_ok() {
            if activates {
                msg_void_bool(app, sel("activateIgnoringOtherApps:"), YES);
            }
            msg_void(app, sel("run"));
        }
        let views = HOST.with_borrow(|host| host.views.keys().copied().collect::<Vec<_>>());
        for view in views {
            msg_void(msg_id(view as Id, sel("window")), sel("close"));
        }
        observe_motion(delegate, false);
        msg_void_id(app, sel("setDelegate:"), ptr::null_mut());
        msg_void(delegate, sel("release"));
        msg_void(pool, sel("drain"));
        result
    }
}

/// Routes cross-thread wakes to the main queue, where the window drains them. The notifier
/// only captures the window id, so it is `Send + Sync` and harmless after the window closes.
fn bind_wake(handle: &crate::platform::WindowHandle, id: WindowId) {
    handle.bind_native(std::sync::Arc::new(move || {
        MacWindowExecutor::defer(move |_| drain_wake(id));
    }));
}

/// Runs `callback` on the main queue a frame from now, for work that found its window busy.
fn retry_when_idle<F: FnOnce() + 'static>(callback: F) {
    run_after(std::time::Duration::from_millis(16), callback);
}

fn run_after<F: FnOnce() + 'static>(delay: std::time::Duration, callback: F) {
    unsafe extern "C" {
        static _dispatch_main_q: u8;
        fn dispatch_time(when: u64, delta: i64) -> u64;
        fn dispatch_after_f(when: u64, queue: Id, context: Id, work: extern "C" fn(Id));
    }
    extern "C" fn invoke<F: FnOnce()>(context: Id) {
        // dispatch_after_f calls the work function exactly once, on the main queue.
        // SAFETY: the box from `into_raw` below. The queue calls this function once.
        let f = unsafe { Box::from_raw(context.cast::<F>()) };
        f();
    }
    let delay = i64::try_from(delay.as_nanos()).unwrap_or(i64::MAX);
    unsafe {
        dispatch_after_f(
            dispatch_time(0, delay),
            ptr::addr_of!(_dispatch_main_q).cast_mut().cast(),
            Box::into_raw(Box::new(callback)).cast(),
            invoke::<F>,
        );
    }
}

/// Lets a window that shows the same picture for a while give back its spare graphics memory.
fn rest_after(delay: std::time::Duration, view: Id) {
    run_after(delay, move || {
        let Some(state) = live(view) else { return };
        let Ok(mut state) = state.try_borrow_mut() else {
            rest_after(delay, view);
            return;
        };
        let again = state.metal.as_mut().and_then(|m| m.rest(Instant::now()));
        if let Some(again) = again {
            rest_after(again, view);
        }
    });
}

fn drain_wake(id: WindowId) {
    let Ok(view) = MacWindowExecutor::view(id) else {
        return;
    };
    let Some(state) = live(view) else { return };
    let (handle, busy) = match state.try_borrow() {
        Ok(s) => (s.handle.clone(), false),
        Err(_) => (None, true),
    };
    if busy {
        // The window is inside a widget callback that runs its own event loop, such as a file
        // dialog. Look again later: requeueing at once would spin until it closes.
        retry_when_idle(move || drain_wake(id));
        return;
    }
    let Some(handle) = handle else { return };
    let address = view as usize;
    let redraw = handle.drain(|event| {
        dispatch_live_event(address as Id, event);
    });
    let updates = handle.take_updates();
    if !updates.is_empty() {
        apply_updates(view, updates);
    }
    if redraw == Some(true) {
        request_frame(view);
    }
}

/// Applies title, chrome and control requests posted through the window's `WindowHandle`.
fn apply_updates(view: Id, updates: crate::platform::WindowUpdates) {
    let Some(state) = live(view) else { return };
    let window = unsafe { msg_id(view, sel("window")) };
    if window.is_null() {
        return;
    }
    if let Some(title) = updates.title {
        if let Ok(mut s) = state.try_borrow_mut() {
            s.window.title.clone_from(&title);
        }
        unsafe { msg_void_id(window, sel("setTitle:"), nsstring(&title)) };
    }
    if let Some(chrome) = updates.chrome {
        set_chrome(view, window, &state, chrome);
    }
    for control in updates.controls {
        unsafe { super::macos_chrome::perform(window, control) };
    }
}

fn set_chrome(
    view: Id,
    window: Id,
    state: &Rc<RefCell<LiveState>>,
    chrome: crate::platform::WindowChrome,
) {
    let bg = {
        let Ok(mut s) = state.try_borrow_mut() else {
            return;
        };
        s.window.chrome = chrome;
        s.window.theme.palette.bg
    };
    unsafe {
        super::macos_chrome::apply(window, &chrome, bg);
    }
    request_frame(view);
}

extern "C" fn visibility_changed(view: Id, _cmd: Sel, _notice: Id) {
    update_visibility(view);
}

fn update_visibility(view: Id) {
    let Some(live) = live(view) else { return };
    let hidden = unsafe {
        let window = msg_id(view, sel("window"));
        let flag: unsafe extern "C" fn(Id, Sel) -> Bool =
            std::mem::transmute(objc_msgSend as *const c_void);
        flag(window, sel("isMiniaturized")) != NO
            || msg_usize(window, sel("occlusionState")) & 2 == 0
    };
    let Ok(mut state) = live.try_borrow_mut() else {
        // A dialog opened from a widget holds the window. Its state would stay wrong otherwise.
        retry_when_idle(move || update_visibility(view));
        return;
    };
    if state.occluded != hidden {
        with_stats(|_| eprintln!("frame-stats occluded={hidden}"));
        state.occluded = hidden;
        if let Some(renderer) = &mut state.metal {
            renderer.invalidate();
        }
        state.present = PresentState {
            pending: true,
            ..Default::default()
        };
        state.painter.invalidate();
        state.sync_timer(view);
        drop(state);
        if hidden {
            pointer_left(view);
        }
    }
}

/// Restarts a running clock so it follows the new display's refresh rate.
extern "C" fn screen_changed(view: Id, _cmd: Sel, _notice: Id) {
    let Some(live) = live(view) else { return };
    let Ok(mut state) = live.try_borrow_mut() else {
        return;
    };
    if state.timer.is_some() {
        state.stop_timer();
        state.sync_timer(view);
    }
}

extern "C" fn window_resized(view: Id, _cmd: Sel, _notice: Id) {
    let Some(state) = live(view) else { return };
    let window = unsafe { msg_id(view, sel("window")) };
    let chrome = state.try_borrow().map(|s| s.window.chrome);
    if let (false, Ok(chrome)) = (window.is_null(), chrome) {
        if chrome.is_custom() {
            unsafe { super::macos_chrome::layout_controls(window, &chrome) };
        }
    }
}

extern "C" fn live_resize_ended(view: Id, cmd: Sel, notice: Id) {
    window_resized(view, cmd, notice);
    unsafe {
        msg_void_bool(view, sel("setNeedsDisplay:"), YES);
    }
}

fn open_window(
    config: WindowSettings,
    content: WindowContent,
    focus: bool,
) -> Result<WindowId, String> {
    // Every window has one, so a late fallback font can repaint it.
    let config_handle = Some(config.handle.clone().unwrap_or_default());
    let theme_mode = config.theme.mode;
    let bg_color = config.theme.palette.bg;
    let min = config.min_size;
    let resizable = config.resizable;
    let chrome = config.chrome;
    let kind = config.kind;
    let position = config.position;
    let zoom = match kind {
        WindowKind::Normal => super::zoom(),
        WindowKind::Panel(_) => 1.0,
    };
    let preference = MotionPreference::new(&config.theme);
    let mut state = WindowState::new(config);
    preference.apply(&mut state.theme, reduce_motion());
    let id = state.id;
    let size = state.viewport.size();
    let pixmap = crate::renderer::CpuSurface::from_physical(
        crate::renderer::PhysicalSize::new(size.width as u32, size.height as u32),
        1.,
    )
    .map_err(|err| err.to_string())?
    .pixmap;
    let widget = match content {
        WindowContent::Widget(w) => {
            state.focus(Some(w.id()));
            Some(w)
        }
        WindowContent::Scene(scene) => {
            state.scene = Some(scene);
            None
        }
    };
    unsafe {
        let origin = position.map_or(NSPoint { x: 120.0, y: 120.0 }, |at| {
            super::macos_panel::cocoa_origin(at, f64::from(size.height * zoom))
        });
        let rect = NSRect {
            origin,
            size: NSSize {
                width: f64::from(size.width * zoom),
                height: f64::from(size.height * zoom),
            },
        };
        // Titled (1) | Closable (2) | Miniaturizable (4) | Resizable (8) = 15
        let (class, style_mask) = match kind {
            WindowKind::Normal => (cls("NSWindow"), 1 | 2 | 4 | if resizable { 8 } else { 0 }),
            WindowKind::Panel(style) => (
                super::macos_panel::class(style.focusable),
                super::macos_panel::style_mask(&style, resizable),
            ),
        };
        let window_alloc = msg_id(class, sel("alloc"));
        let init_win: unsafe extern "C" fn(Id, Sel, NSRect, usize, usize, Bool) -> Id =
            std::mem::transmute(objc_msgSend as *const c_void);
        let window = init_win(
            window_alloc,
            sel("initWithContentRect:styleMask:backing:defer:"),
            rect,
            style_mask,
            2, // NSBackingStoreBuffered
            NO,
        );
        if window.is_null() {
            return Err("Failed to create NSWindow".to_string());
        }

        if let Some(min) = min {
            let f: unsafe extern "C" fn(Id, Sel, NSSize) =
                std::mem::transmute(objc_msgSend as *const c_void);
            f(
                window,
                sel("setContentMinSize:"),
                NSSize {
                    width: super::zoom::least(min.width, zoom).into(),
                    height: super::zoom::least(min.height, zoom).into(),
                },
            );
        }
        let title = nsstring(&state.title.replace('\0', ""));
        msg_void_id(window, sel("setTitle:"), title);

        // Match native macOS window appearance & seamless titlebar color to the active theme.
        let appearance_name = match theme_mode {
            ThemeMode::Dark => nsstring("NSAppearanceNameDarkAqua"),
            ThemeMode::Light => nsstring("NSAppearanceNameAqua"),
        };
        let get_appearance: unsafe extern "C" fn(Class, Sel, Id) -> Id =
            std::mem::transmute(objc_msgSend as *const c_void);
        let appearance = get_appearance(
            cls("NSAppearance"),
            sel("appearanceNamed:"),
            appearance_name,
        );
        if !appearance.is_null() {
            msg_void_id(window, sel("setAppearance:"), appearance);
        }
        let make_color: unsafe extern "C" fn(Class, Sel, f64, f64, f64, f64) -> Id =
            std::mem::transmute(objc_msgSend as *const c_void);
        let ns_bg = make_color(
            cls("NSColor"),
            sel("colorWithSRGBRed:green:blue:alpha:"),
            f64::from(bg_color.r) / 255.0,
            f64::from(bg_color.g) / 255.0,
            f64::from(bg_color.b) / 255.0,
            1.0,
        );
        if !ns_bg.is_null() {
            msg_void_id(window, sel("setBackgroundColor:"), ns_bg);
        }
        match kind {
            WindowKind::Normal => {
                msg_void_bool(window, sel("setTitlebarAppearsTransparent:"), YES);
                super::macos_chrome::apply(window, &chrome, bg_color);
            }
            WindowKind::Panel(style) => super::macos_panel::configure(window, &style),
        }
        if position.is_none() {
            msg_void(window, sel("center"));
        }
        msg_void_bool(window, sel("setAcceptsMouseMovedEvents:"), YES);

        let view_alloc = msg_id(cls("RustyGuiView"), sel("alloc"));
        let init_view: unsafe extern "C" fn(Id, Sel, NSRect) -> Id =
            std::mem::transmute(objc_msgSend as *const c_void);
        let view = init_view(
            view_alloc,
            sel("initWithFrame:"),
            NSRect {
                origin: NSPoint { x: 0.0, y: 0.0 },
                size: rect.size,
            },
        );
        if view.is_null() {
            msg_void(window, sel("release"));
            return Err("Failed to create NSView".into());
        }
        super::macos_native::accept_drops(view);
        watch_pointer(view);
        let metal = MetalRenderer::attach(view);
        register_view(
            view,
            LiveState {
                input: Default::default(),
                timer: None,
                last_fire: None,
                phase: None,
                late: 0.,
                occluded: false,
                ime: Default::default(),
                anchor: None,
                preference,
                window: state,
                widget,
                pixmap,
                painter: crate::paint::FramePainter::new(),
                metal,
                handle: config_handle.clone(),
                present: Default::default(),
                ax: Default::default(),
            },
        );
        if let Some(handle) = config_handle {
            bind_wake(&handle, id);
        }
        msg_void_bool(window, sel("setReleasedWhenClosed:"), YES);
        msg_void_id(window, sel("setContentView:"), view);
        msg_void_id(window, sel("setDelegate:"), view);
        msg_void(view, sel("release"));
        let first: unsafe extern "C" fn(Id, Sel, Id) -> Bool =
            std::mem::transmute(objc_msgSend as *const c_void);
        first(window, sel("makeFirstResponder:"), view);
        dispatch_live_event(view, &Event::Resize(size));
        match kind {
            WindowKind::Panel(style) if !focus || !style.focusable => {
                msg_void(window, sel("orderFrontRegardless"));
            }
            _ if in_background() => msg_void(window, sel("orderFrontRegardless")),
            _ => msg_void_id(window, sel("makeKeyAndOrderFront:"), ptr::null_mut()),
        }
        msg_void_bool(view, sel("setNeedsDisplay:"), YES);
        // AppKit lays the traffic lights out once the window is on screen; move them after.
        if kind == WindowKind::Normal {
            super::macos_chrome::layout_controls(window, &chrome);
        }
    }
    Ok(id)
}

/// Runs commands synchronously on the main thread of a running AppKit host.
/// Open creates a blank scene with the requested background. Use open_content for a widget.
pub struct MacWindowExecutor;

impl MacWindowExecutor {
    /// Schedule commands on the main queue after the current widget callback returns.
    /// Call while the AppKit event loop is running, including from a worker thread.
    pub fn defer<F: FnOnce(&mut Self) + Send + 'static>(callback: F) {
        unsafe extern "C" {
            static _dispatch_main_q: u8;
            fn dispatch_async_f(queue: Id, context: Id, work: extern "C" fn(Id));
        }
        extern "C" fn invoke<F: FnOnce(&mut MacWindowExecutor)>(context: Id) {
            // dispatch_async_f calls the work function exactly once on the queue.
            // SAFETY: the box from `into_raw` below. The queue calls this function once.
            let f = unsafe { Box::from_raw(context.cast::<F>()) };
            f(&mut MacWindowExecutor);
        }
        unsafe {
            dispatch_async_f(
                ptr::addr_of!(_dispatch_main_q).cast_mut().cast(),
                Box::into_raw(Box::new(callback)).cast(),
                invoke::<F>,
            );
        }
    }
    /// IDs of windows currently owned by this event loop, in opening order.
    pub fn ids(&self) -> Vec<WindowId> {
        HOST.with_borrow(|h| {
            let mut ids: Vec<_> = h.windows.keys().copied().collect();
            ids.sort_unstable();
            ids
        })
    }
    /// Keep a window alive on user close, including the close button and performClose:.
    /// The window continues receiving wake and user events when inactive. Focus or a
    /// Dock reopen brings it back. Disabling this policy also restores a hidden window.
    /// Explicit [`WindowAction::Close`] and application Quit still close normally.
    pub fn set_hide_on_close(&mut self, id: WindowId, enabled: bool) -> Result<(), WindowError> {
        Self::view(id)?;
        let restore = HOST.with_borrow_mut(|h| {
            if enabled {
                h.hide_on_close.entry(id).or_insert(false);
                false
            } else {
                h.hide_on_close.remove(&id) == Some(true)
            }
        });
        if restore {
            self.apply(id, WindowAction::Focus)?;
        }
        Ok(())
    }

    /// Ask before a user close (the close button, performClose:) or application termination
    /// (the Dock's Quit, logout, `terminate:`) ends this window. The window receives
    /// [`crate::Event::MenuAction`] with [`super::dialogs::CLOSE_REQUESTED`] or
    /// [`super::dialogs::QUIT_REQUESTED`] instead, and decides itself. Hide-on-close takes
    /// precedence for the close button. Explicit [`WindowAction::Close`] still closes.
    pub fn set_close_guard(&mut self, id: WindowId, enabled: bool) -> Result<(), WindowError> {
        Self::view(id)?;
        HOST.with_borrow_mut(|h| {
            if enabled {
                h.close_guard.insert(id);
            } else {
                h.close_guard.remove(&id);
            }
        });
        Ok(())
    }

    /// Whether [`Self::set_close_guard`] is on for `id`.
    #[must_use]
    pub fn close_guarded(id: WindowId) -> bool {
        HOST.with_borrow(|h| h.close_guard.contains(&id))
    }

    /// Request the same close AppKit performs when the user clicks the close button.
    pub fn perform_close(&mut self, id: WindowId) -> Result<(), WindowError> {
        let view = Self::view(id)?;
        if live(view).is_some_and(|s| s.try_borrow_mut().is_err()) {
            // Called from inside this window's own widget: closing needs its state.
            retry_when_idle(move || {
                let _ = MacWindowExecutor.perform_close(id);
            });
            return Ok(());
        }
        unsafe {
            msg_void_id(
                msg_id(view, sel("window")),
                sel("performClose:"),
                ptr::null_mut(),
            )
        };
        Ok(())
    }

    /// Whether AppKit has this window ordered on screen, even if another window covers it.
    pub fn is_visible(&self, id: WindowId) -> Result<bool, WindowError> {
        let view = Self::view(id)?;
        unsafe {
            let flag: unsafe extern "C" fn(Id, Sel) -> Bool =
                std::mem::transmute(objc_msgSend as *const c_void);
            Ok(flag(msg_id(view, sel("window")), sel("isVisible")) != NO)
        }
    }

    /// Open a new window with application-provided contents.
    pub fn open_content(
        &mut self,
        settings: WindowSettings,
        content: WindowContent,
    ) -> Result<WindowId, WindowError> {
        self.open_with_focus(settings, content, true)
    }

    /// Show a panel without making it the key window. A focusable panel
    /// still accepts a later [`WindowAction::Focus`], for instance once
    /// the drag that opened a preview has actually dropped its payload.
    pub fn open_inactive_panel(
        &mut self,
        settings: WindowSettings,
        content: WindowContent,
    ) -> Result<WindowId, WindowError> {
        if !matches!(settings.kind, WindowKind::Panel(_)) {
            return Err(WindowError::CreationFailed("Expected a panel".into()));
        }
        self.open_with_focus(settings, content, false)
    }
    fn open_with_focus(
        &mut self,
        settings: WindowSettings,
        content: WindowContent,
        focus: bool,
    ) -> Result<WindowId, WindowError> {
        if self.ids().is_empty() {
            return Err(WindowError::CreationFailed(
                "No active AppKit host on this thread".into(),
            ));
        }
        open_window(settings, content, focus).map_err(WindowError::CreationFailed)
    }

    pub(super) fn view(id: WindowId) -> Result<Id, WindowError> {
        HOST.with_borrow(|host| {
            host.views
                .iter()
                .find_map(|(&v, &key)| (key == id).then_some(v as Id))
        })
        .ok_or(WindowError::UnknownWindow(id.0))
    }
}

impl WindowCommandExecutor for MacWindowExecutor {
    fn create(&mut self, settings: WindowSettings) -> Result<WindowId, WindowError> {
        let scene = Scene::empty(settings.theme.palette.bg);
        self.open_content(settings, WindowContent::Scene(scene))
    }
    fn screenshot(&mut self, id: WindowId) -> Result<Pixmap, WindowError> {
        let view = Self::view(id)?;
        // A CPU snapshot needs current geometry even while occluded or
        // waiting for a display update. Never consume the pending frame.
        unsafe {
            msg_void(view, sel("displayIfNeeded"));
        }
        let state = live(view).ok_or(WindowError::UnknownWindow(id.0))?;
        let mut s = state
            .try_borrow_mut()
            .map_err(|_| WindowError::CreationFailed("Window is dispatching an event".into()))?;
        if s.present.pending || !s.present.shown {
            s.layout_widget();
        }
        s.snapshot()
    }
    fn apply(&mut self, id: WindowId, action: WindowAction) -> Result<(), WindowError> {
        let view = Self::view(id)?;
        let state = live(view).ok_or(WindowError::UnknownWindow(id.0))?;
        // AppKit can synchronously notify the delegate, especially during close and focus.
        {
            let mut s = state.try_borrow_mut().map_err(|_| {
                WindowError::CreationFailed("Window is dispatching an event".into())
            })?;
            if let WindowAction::SetTitle(title) = &action {
                s.window.title.clone_from(title);
            }
        }
        unsafe {
            let window = msg_id(view, sel("window"));
            let flag: unsafe extern "C" fn(Id, Sel) -> Bool =
                std::mem::transmute(objc_msgSend as *const c_void);
            match action {
                WindowAction::Close => msg_void(window, sel("close")),
                WindowAction::SetTitle(title) => {
                    msg_void_id(window, sel("setTitle:"), nsstring(&title))
                }
                WindowAction::Resize(size) => {
                    let resize: unsafe extern "C" fn(Id, Sel, NSSize) =
                        std::mem::transmute(objc_msgSend as *const c_void);
                    resize(
                        window,
                        sel("setContentSize:"),
                        NSSize {
                            width: f64::from(size.width) * zoom_of(view),
                            height: f64::from(size.height) * zoom_of(view),
                        },
                    );
                    msg_void_bool(view, sel("setNeedsDisplay:"), YES);
                }
                WindowAction::RequestRedraw => request_frame(view),
                WindowAction::Focus => {
                    let hidden = HOST.with_borrow_mut(|h| {
                        h.hide_on_close.get_mut(&id).is_some_and(std::mem::take)
                    });
                    if hidden {
                        let app = msg_id(cls("NSApplication"), sel("sharedApplication"));
                        msg_void_bool(app, sel("activateIgnoringOtherApps:"), YES);
                    }
                    msg_void_id(window, sel("makeKeyAndOrderFront:"), ptr::null_mut())
                }
                WindowAction::SetChrome(chrome) => set_chrome(view, window, &state, chrome),
                WindowAction::MoveTo(point) => super::macos_panel::move_to(window, point),
                WindowAction::SetClickThrough(value) => {
                    let mut s = state.try_borrow_mut().map_err(|_| {
                        WindowError::CreationFailed("Window is dispatching an event".into())
                    })?;
                    let WindowKind::Panel(style) = &mut s.window.kind else {
                        return Err(WindowError::CreationFailed(
                            "Only panel windows can be click-through".into(),
                        ));
                    };
                    style.click_through = value;
                    super::macos_panel::set_click_through(window, value);
                }
                WindowAction::Minimize => msg_void_id(window, sel("miniaturize:"), ptr::null_mut()),
                WindowAction::Maximize => {
                    if flag(window, sel("isZoomed")) == NO {
                        msg_void_id(window, sel("zoom:"), ptr::null_mut());
                    }
                }
                WindowAction::SetFullscreen(value) => {
                    let fullscreen = msg_usize(window, sel("styleMask")) & (1 << 14) != 0;
                    if value != fullscreen {
                        msg_void_id(window, sel("toggleFullScreen:"), ptr::null_mut());
                    }
                }
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::input::committed_text;

    /// A title from a stranger may hold a zero character. AppKit got nil for it and ended the
    /// program.
    #[test]
    fn a_text_with_a_zero_character_still_reaches_appkit() {
        // SAFETY: plain Foundation objects, read before their pool is drained.
        unsafe {
            let pool = msg_id(cls("NSAutoreleasePool"), sel("new"));
            let text = nsstring("a\0b\0");
            assert!(!text.is_null());
            assert_eq!(msg_usize(text, sel("length")), 2);
            msg_void(pool, sel("drain"));
        }
    }

    #[test]
    fn a_window_on_no_screen_has_an_empty_one() {
        // SAFETY: a message to nil.
        let frame = unsafe { msg_rect(ptr::null_mut(), sel("frame")) };
        assert_eq!((frame.origin.x, frame.size.width), (0., 0.));
    }

    #[test]
    fn frame_clock_follows_the_display_rate_on_every_pacing_path() {
        assert_eq!(refresh_rate(Some(120)), 120.);
        // A 144 Hz display must not be capped at 120, which it can only divide down to 72.
        assert_eq!(refresh_rate(Some(144)), 144.);
        for missing in [None, Some(0), Some(usize::MAX)] {
            assert_eq!(refresh_rate(missing), 60.);
        }
        assert_eq!(FramePacing::parse("view"), Some(FramePacing::View));
        assert_eq!(FramePacing::parse("timer"), Some(FramePacing::Timer));
        assert_eq!(FramePacing::parse(""), None);
    }

    #[test]
    fn keypad_keys_are_recognised_by_key_code() {
        // 0-9, decimal, multiply, plus, divide, minus, equals and Enter.
        for code in [
            82, 83, 84, 85, 86, 87, 88, 89, 91, 92, 65, 67, 69, 75, 78, 81, 76,
        ] {
            assert!(is_keypad_keycode(code), "keycode {code}");
        }
        // The main-block digits, Return, arrows and F-keys are not keypad keys.
        for code in [18, 19, 29, 36, 24, 27, 123, 126, 122] {
            assert!(!is_keypad_keycode(code), "keycode {code}");
        }
    }

    #[test]
    fn shortcuts_use_unmodified_characters_and_option_commits_text() {
        let cmd = modifiers_from_flags(1 << 20);
        for c in ['a', 'c', 'v', 'x', 'z'] {
            assert_eq!(key_from_keycode(0, Some(c)), Key::Character(c));
            assert_eq!(committed_text(cmd, "a"), None);
        }
        assert_eq!(key_from_keycode(123, Some('x')), Key::ArrowLeft);
        assert_eq!(
            committed_text(modifiers_from_flags(1 << 19), "ø"),
            Some("ø".into())
        );
        assert_eq!(committed_text(modifiers_from_flags(1 << 18), "a"), None);
        assert_eq!(committed_text(Modifiers::default(), "\u{f702}"), None);
        assert_eq!(
            committed_text(modifiers_from_flags(1 << 17), "A"),
            Some("A".into())
        );
    }

    #[test]
    fn a_wheel_notch_scrolls_lines_and_a_trackpad_points() {
        let delta = |precise| match scroll_event(Point::ZERO, 0., 1., precise, Modifiers::default())
        {
            Event::Scroll { delta_y, .. } => delta_y,
            _ => f32::NAN,
        };
        assert_eq!(delta(false), -WHEEL_STEP);
        assert_eq!(delta(true), -1.);
    }

    #[test]
    fn side_buttons_are_not_middle_clicks_and_control_click_is_secondary() {
        let buttons = [
            Some(MouseButton::Left),
            Some(MouseButton::Right),
            Some(MouseButton::Middle),
            None,
            None,
        ];
        for (number, button) in buttons.into_iter().enumerate() {
            assert_eq!(mouse_button(number), button, "button {number}");
        }
        assert_eq!(
            [2, 3, 4, 5].map(side_button),
            [None, Some(false), Some(true), None]
        );
        assert!(matches!(
            secondary_press(Point::ZERO, Modifiers::default()),
            [
                Event::PointerDown {
                    button: MouseButton::Right,
                    ..
                },
                Event::ContextMenu { .. }
            ]
        ));
    }

    #[test]
    fn a_restarted_timer_keeps_the_frame_phase() {
        let period = 0.01;
        // The third tick came 2 ms late and a restart 1 ms later still aims for the fourth.
        let delay = next_fire(period, Some(0.033), Some(0.001));
        assert!((delay - 0.007).abs() < 1e-9, "{delay}");
        // Idle for longer than a frame, or never started: draw right away.
        assert_eq!(next_fire(period, Some(5.), Some(5.)), 0.);
        assert_eq!(next_fire(period, None, None), 0.);
    }

    #[test]
    fn press_precedes_multi_click() {
        let events = press_events(Point::ZERO, Modifiers::default(), 3);
        assert!(matches!(events[0], Some(Event::PointerDown { .. })));
        assert!(matches!(
            events[1],
            Some(Event::MultiClick { count: 3, .. })
        ));
        assert!(press_events(Point::ZERO, Modifiers::default(), 1)[1].is_none());
    }

    #[test]
    fn routing_is_per_view_and_close_releases_only_its_own_state() {
        let mut tokens = [0u8; 2];
        let views = [
            tokens.as_mut_ptr().cast(),
            tokens.as_mut_ptr().wrapping_add(1).cast(),
        ];
        for view in views {
            register_view(
                view,
                LiveState {
                    input: Default::default(),
                    timer: None,
                    last_fire: None,
                    phase: None,
                    late: 0.,
                    occluded: false,
                    ime: Default::default(),
                    anchor: None,
                    preference: MotionPreference::new(&crate::Theme::default_light()),
                    window: WindowState::new(WindowSettings::default()),
                    widget: None,
                    pixmap: Pixmap::new(1, 1, 1.),
                    painter: crate::paint::FramePainter::new(),
                    metal: None,
                    handle: None,
                    present: Default::default(),
                    ax: Default::default(),
                },
            );
        }
        let a = live(views[0]).unwrap_or_else(|| panic!("missing first view"));
        let b = live(views[1]).unwrap_or_else(|| panic!("missing second view"));
        assert_ne!(a.borrow().window.id, b.borrow().window.id);
        let weak = Rc::downgrade(&a);
        drop(a);
        window_will_close(views[0], ptr::null_mut(), ptr::null_mut());
        assert!(weak.upgrade().is_none());
        assert!(live(views[0]).is_none());
        assert!(live(views[1]).is_some());
        window_will_close(views[1], ptr::null_mut(), ptr::null_mut());
        assert!(HOST.with_borrow(|h| h.views.is_empty() && h.windows.is_empty()));
    }

    /// An app may end the process from inside an event, while its windows are still open.
    #[test]
    fn exiting_with_an_open_window_does_not_tear_down_its_widgets() {
        const CHILD: &str = "RUSTY_GUI_EXIT_CHILD";
        thread_local! {
            static STATE: RefCell<Vec<u8>> = const { RefCell::new(Vec::new()) };
        }
        /// Uses thread-local state while it is dropped, as real widget trees do.
        struct Tree(crate::WidgetId);
        impl Drop for Tree {
            fn drop(&mut self) {
                STATE.with_borrow_mut(|s| s.push(1));
            }
        }
        impl crate::Widget for Tree {
            fn id(&self) -> crate::WidgetId {
                self.0
            }
            fn measure(&self, _: crate::Constraints, _: &UiContext<'_>) -> Size {
                Size::ZERO
            }
            fn layout(&mut self, r: crate::Rect, _: &UiContext<'_>) -> crate::LayoutNode {
                crate::LayoutNode::new(self.0, "Tree", crate::WidgetRole::Container, r)
            }
            fn paint(&self, _: &mut crate::Canvas<'_>, _: &UiContext<'_>) {}
            fn handle_event(&mut self, _: &Event, _: &UiContext<'_>) -> crate::EventResponse {
                crate::EventResponse::IGNORED
            }
        }
        if std::env::var_os(CHILD).is_some() {
            let mut token = 0u8;
            register_view(
                (&mut token as *mut u8).cast(),
                LiveState {
                    input: Default::default(),
                    timer: None,
                    last_fire: None,
                    phase: None,
                    late: 0.,
                    occluded: false,
                    ime: Default::default(),
                    anchor: None,
                    preference: MotionPreference::new(&crate::Theme::default_light()),
                    window: WindowState::new(WindowSettings::default()),
                    widget: Some(Box::new(Tree(crate::WidgetId::next()))),
                    pixmap: Pixmap::new(1, 1, 1.),
                    painter: crate::paint::FramePainter::new(),
                    metal: None,
                    handle: None,
                    present: Default::default(),
                    ax: Default::default(),
                },
            );
            // Registered after the windows, so it is destroyed before them.
            STATE.with_borrow_mut(|s| s.push(0));
            std::process::exit(7);
        }
        let out = std::env::current_exe()
            .and_then(|exe| {
                std::process::Command::new(exe)
                    .args(["--exact", "--test-threads=1"])
                    .arg("platform::macos::tests::exiting_with_an_open_window_does_not_tear_down_its_widgets")
                    .env(CHILD, "1")
                    .output()
            })
            .unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(
            out.status.code(),
            Some(7),
            "{:?} {}",
            out.status,
            String::from_utf8_lossy(&out.stderr)
        );
    }

    #[test]
    fn guarded_windows_answer_close_and_termination_themselves() {
        struct Recorder(crate::WidgetId, Rc<RefCell<Vec<String>>>);
        impl crate::Widget for Recorder {
            fn id(&self) -> crate::WidgetId {
                self.0
            }
            fn measure(&self, _: crate::Constraints, _: &UiContext<'_>) -> Size {
                Size::ZERO
            }
            fn layout(&mut self, r: crate::Rect, _: &UiContext<'_>) -> crate::LayoutNode {
                crate::LayoutNode::new(self.0, "Recorder", crate::WidgetRole::Container, r)
            }
            fn paint(&self, _: &mut crate::Canvas<'_>, _: &UiContext<'_>) {}
            fn handle_event(&mut self, event: &Event, _: &UiContext<'_>) -> crate::EventResponse {
                if let Event::MenuAction(id) = event {
                    self.1.borrow_mut().push(id.clone());
                }
                crate::EventResponse::IGNORED
            }
        }
        let mut token = 0u8;
        let view: Id = (&mut token as *mut u8).cast();
        let seen = Rc::new(RefCell::new(Vec::new()));
        register_view(
            view,
            LiveState {
                input: Default::default(),
                timer: None,
                last_fire: None,
                phase: None,
                late: 0.,
                occluded: false,
                ime: Default::default(),
                anchor: None,
                preference: MotionPreference::new(&crate::Theme::default_light()),
                window: WindowState::new(WindowSettings::default()),
                widget: Some(Box::new(Recorder(crate::WidgetId::next(), seen.clone()))),
                pixmap: Pixmap::new(1, 1, 1.),
                painter: crate::paint::FramePainter::new(),
                metal: None,
                handle: None,
                present: Default::default(),
                ax: Default::default(),
            },
        );
        // A Dock Quit arrives while another application is active.
        if let Some(state) = live(view) {
            state.borrow_mut().input.blurred = true;
        }
        let id = HOST.with_borrow(|h| h.views[&(view as usize)]);
        // Unguarded: AppKit closes and terminates as usual.
        assert_eq!(
            window_should_close(view, ptr::null_mut(), ptr::null_mut()),
            YES
        );
        assert_eq!(
            app_should_terminate(ptr::null_mut(), ptr::null_mut(), ptr::null_mut()),
            1
        );
        assert!(seen.borrow().is_empty());
        HOST.with_borrow_mut(|h| h.close_guard.insert(id));
        assert!(MacWindowExecutor::close_guarded(id));
        assert_eq!(
            window_should_close(view, ptr::null_mut(), ptr::null_mut()),
            NO
        );
        assert_eq!(
            app_should_terminate(ptr::null_mut(), ptr::null_mut(), ptr::null_mut()),
            0
        );
        assert_eq!(
            *seen.borrow(),
            [
                super::super::dialogs::CLOSE_REQUESTED,
                super::super::dialogs::QUIT_REQUESTED
            ]
        );
        assert_eq!(any_view(), Some(view));
        window_will_close(view, ptr::null_mut(), ptr::null_mut());
        assert!(!MacWindowExecutor::close_guarded(id));
        assert_eq!(
            app_should_terminate(ptr::null_mut(), ptr::null_mut(), ptr::null_mut()),
            1
        );
    }

    #[test]
    fn trackpad_gestures_map_to_neutral_events() {
        let pos = Point::new(3., 4.);
        assert_eq!(
            magnify_event(pos, 0.25),
            Event::Magnify { pos, delta: 0.25 }
        );
        // AppKit rotates counter-clockwise in degrees; events are clockwise radians.
        match rotate_event(pos, 90.) {
            Event::Rotate { delta, .. } => {
                assert!((delta + std::f32::consts::FRAC_PI_2).abs() < 1e-6);
            }
            other => panic!("unexpected {other:?}"),
        }
    }

    #[test]
    fn scroll_phases_report_gesture_and_momentum_edges() {
        assert_eq!(scroll_phase_edges(1, 0), (Some(ScrollPhase::Began), None));
        assert_eq!(scroll_phase_edges(4, 0), (None, None));
        assert_eq!(scroll_phase_edges(8, 0), (None, Some(ScrollPhase::Ended)));
        assert_eq!(
            scroll_phase_edges(16, 0),
            (None, Some(ScrollPhase::Cancelled))
        );
        assert_eq!(
            scroll_phase_edges(0, 1),
            (Some(ScrollPhase::MomentumBegan), None)
        );
        assert_eq!(scroll_phase_edges(0, 4), (None, None));
        assert_eq!(
            scroll_phase_edges(0, 8),
            (None, Some(ScrollPhase::MomentumEnded))
        );
        assert_eq!(
            scroll_phase_edges(0, 0),
            (None, None),
            "wheel mice have no phase"
        );
    }

    #[test]
    fn trackpad_matches_native_viewport_offsets_on_both_axes() {
        let pos = Point::new(10., 18.);
        let modifiers = modifiers_from_flags(1 << 17);
        assert_eq!(
            scroll_event(pos, 1.25, -3.75, true, modifiers),
            Event::Scroll {
                pos,
                delta_x: -1.25,
                delta_y: 3.75,
                modifiers
            }
        );
        assert_eq!(
            scroll_event(pos, -1.25, 3.75, true, modifiers),
            Event::Scroll {
                pos,
                delta_x: 1.25,
                delta_y: -3.75,
                modifiers
            }
        );
    }
}
