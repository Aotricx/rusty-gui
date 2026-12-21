//! Zero-dependency native macOS windowing backend built directly on AppKit and CoreGraphics FFI.
//!
//! Opens a Retina-capable `NSWindow`, forwards pointer/keyboard/text events into any `Widget`,
//! and presents scenes or legacy widgets through Metal with CoreGraphics fallback.

#![allow(non_snake_case)]

use super::motion::MotionPreference;
use super::{HostInput, macos_accessibility, macos_input, macos_metal::MetalRenderer};
use crate::input::{Composition, CursorIcon, editing_shortcut};
use crate::{
    WindowError, WindowId,
    renderer::{CpuRenderer, CpuSurface, PixelRect, Renderer, crop_rect, damage_pixel_rects},
    scene::{Damage, DamageTracker, Scene},
    window::{WindowAction, WindowCommandExecutor, WindowSettings, WindowState},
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
}

/// Native window contents. Recorded scenes bypass legacy CPU widget painting.
pub enum WindowContent {
    /// Interactive widget with a software canvas.
    Widget(Box<dyn Widget>),
    /// Immutable display list rendered at the window's backing scale.
    Scene(Scene),
}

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
    timer: Option<(Id, Instant)>,
    preference: MotionPreference,
    pub(super) ime: Composition,
    pub(super) anchor: Option<std::ops::Range<usize>>,

    pub(super) window: WindowState,
    pub(super) widget: Option<Box<dyn Widget>>,
    pixmap: Pixmap,
    metal: Option<MetalRenderer>,
    present: PresentState,
    pub(super) ax: macos_accessibility::AxState,
}

#[derive(Default)]
struct Host {
    views: HashMap<usize, WindowId>,
    windows: HashMap<WindowId, Rc<RefCell<LiveState>>>,
}

thread_local! {
    static HOST: RefCell<Host> = RefCell::new(Host::default());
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
        }
    }
    let removed = HOST.with_borrow_mut(|host| {
        let id = host.views.remove(&(view as usize))?;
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

pub(super) unsafe fn nsstring(s: &str) -> Id {
    let Ok(cstr) = CString::new(s) else {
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
        109 => Key::Character('\u{f70d}'), // NSF10FunctionKey
        _ => match first_char {
            Some(c) if !c.is_control() => Key::Character(c),
            _ => Key::Unknown,
        },
    }
}

unsafe fn event_point_in_view(view: Id, event: Id) -> Point {
    let win_pt = unsafe { msg_point(event, sel("locationInWindow")) };
    let local = unsafe {
        msg_point_from_view(view, sel("convertPoint:fromView:"), win_pt, ptr::null_mut())
    };
    let bounds = unsafe { msg_rect(view, sel("bounds")) };
    Point::new(local.x as f32, (bounds.size.height - local.y) as f32)
}

fn workspace() -> Id {
    // SAFETY: +sharedWorkspace returns a singleton object.
    unsafe { msg_id(cls("NSWorkspace"), sel("sharedWorkspace")) }
}

fn reduce_motion() -> bool {
    // SAFETY: this property is a BOOL on both AppKit architectures.
    unsafe {
        let get: unsafe extern "C" fn(Id, Sel) -> Bool =
            std::mem::transmute(objc_msgSend as *const c_void);
        get(workspace(), sel("accessibilityDisplayShouldReduceMotion")) != NO
    }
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
        let changed = {
            let Ok(mut state) = state.try_borrow_mut() else {
                continue;
            };
            let LiveState {
                preference, window, ..
            } = &mut *state;
            preference.apply(&mut window.theme, system)
        };
        if changed {
            dispatch_live_event(view, &Event::Tick { dt_ms: 0. });
            request_frame(view);
        }
    }
}

// macOS 14+ synchronizes callbacks with the view's current display, including
// refresh-rate changes and suspension when the window is hidden.
fn display_link(view: Id) -> Id {
    unsafe {
        let selector = sel("displayLinkWithTarget:selector:");
        let supports: unsafe extern "C" fn(Id, Sel, Sel) -> Bool =
            std::mem::transmute(objc_msgSend as *const c_void);
        if supports(view, sel("respondsToSelector:"), selector) == NO {
            return ptr::null_mut();
        }
        let make: unsafe extern "C" fn(Id, Sel, Id, Sel) -> Id =
            std::mem::transmute(objc_msgSend as *const c_void);
        let link = make(view, selector, view, sel("rustyTick:"));
        if !link.is_null() {
            let add: unsafe extern "C" fn(Id, Sel, Id, Id) =
                std::mem::transmute(objc_msgSend as *const c_void);
            add(
                link,
                sel("addToRunLoop:forMode:"),
                msg_id(cls("NSRunLoop"), sel("mainRunLoop")),
                NSRunLoopCommonModes,
            );
        }
        link
    }
}

impl LiveState {
    fn stop_timer(&mut self) {
        if let Some((timer, _)) = self.timer.take() {
            unsafe {
                msg_void(timer, sel("invalidate"));
            }
        }
    }
    fn sync_timer(&mut self, view: Id) {
        if !self.input.armed && !self.present.pending {
            self.stop_timer();
            return;
        }
        if self.timer.is_some() {
            return;
        }
        let link = display_link(view);
        if !link.is_null() {
            self.timer = Some((link, Instant::now()));
            return;
        }
        unsafe {
            let schedule: unsafe extern "C" fn(Id, Sel, f64, Id, Sel, Id, Bool) -> Id =
                std::mem::transmute(objc_msgSend as *const c_void);
            let timer = schedule(
                cls("NSTimer"),
                sel("timerWithTimeInterval:target:selector:userInfo:repeats:"),
                1. / 60.,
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
                self.timer = Some((timer, Instant::now()));
            }
        }
    }
}

extern "C" fn tick(view: Id, _cmd: Sel, timer: Id) {
    let Some(state) = live(view) else { return };
    let dt_ms = {
        let Ok(mut s) = state.try_borrow_mut() else {
            return;
        };
        let Some((current, last)) = &mut s.timer else {
            return;
        };
        if timer != *current {
            return;
        }
        let now = Instant::now();
        let elapsed = now.duration_since(*last);
        *last = now;
        s.input.armed.then_some(elapsed.as_secs_f32() * 1000.)
    };
    if let Some(dt_ms) = dt_ms {
        dispatch_live_event(view, &Event::Tick { dt_ms });
    }
    if state.try_borrow().is_ok_and(|s| s.present.pending) {
        render_frame(view, None);
    }
    if let Ok(mut s) = state.try_borrow_mut() {
        s.sync_timer(view);
    }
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
        let ctx = UiContext {
            theme: &window.theme,
            focused: window.focused,
            scale_factor: window.scale_factor,
            compact: window.compact,
            focus_visible: input.focus_visible,
        };
        // A tray action or Finder drag can arrive while another app is key.
        // Deliver it without stealing focus or cancelling the pending focus restore.
        let (resp, focus) =
            if input.blurred && matches!(event, Event::FileDrop { .. } | Event::MenuAction(_)) {
                (widget.handle_event(event, &ctx), ctx.focused)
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
        let center = state
            .ax
            .center_of(target)
            .or_else(|| state.window.layout.as_ref().map(|l| l.bounds.center()));
        let Some(center) = center else { return false };
        let LiveState {
            input,
            window,
            widget,
            ..
        } = &mut *state;
        let Some(widget) = widget else { return false };
        let ctx = UiContext {
            theme: &window.theme,
            focused: window.focused,
            scale_factor: window.scale_factor,
            compact: window.compact,
            focus_visible: input.focus_visible,
        };
        let (resp, focus) = input.perform_action(widget.as_mut(), target, action, center, ctx);
        let focus_changed = focus != window.focused;
        window.focus(focus);
        state.sync_timer(view);
        (resp, focus_changed)
    };
    if resp.needs_repaint || focus_changed {
        request_frame(view);
    }
    resp.handled || resp.needs_repaint || resp.request_focus
}

extern "C" fn window_resigned(view: Id, _cmd: Sel, _notice: Id) {
    macos_input::cancel(view);
    dispatch_live_event(view, &Event::FocusLost);
}
extern "C" fn window_became_key(view: Id, _cmd: Sel, _notice: Id) {
    dispatch_live_event(view, &Event::FocusGained);
}
extern "C" fn backing_changed(view: Id, _cmd: Sel, _notice: Id) {
    unsafe {
        msg_void_bool(view, sel("setNeedsDisplay:"), YES);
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
    if std::mem::replace(&mut state.present.pending, true) {
        return;
    }
    // Pace submissions on the same display link as animations. Otherwise
    // rapid pointer or redraw requests can exhaust the drawable pool and
    // block the event loop in nextDrawable. A redraw alone never ticks a widget.
    if state.present.shown {
        state.sync_timer(view);
        if state.timer.is_some() {
            return;
        }
    }
    // Initial layout can precede attachment to a display.
    let id = state.window.id;
    MacWindowExecutor::defer(move |_| {
        if let Ok(view) = MacWindowExecutor::view(id) {
            render_frame(view, None);
        }
    });
}

fn invalidate_rect(view: Id, rect: NSRect) {
    unsafe {
        let invalidate: unsafe extern "C" fn(Id, Sel, NSRect) =
            std::mem::transmute(objc_msgSend as *const c_void);
        invalidate(view, sel("setNeedsDisplayInRect:"), rect);
    }
}

extern "C" fn view_draw_rect(this: Id, _cmd: Sel, dirty: NSRect) {
    render_frame(this, Some(dirty));
}

fn render_frame(this: Id, exposure: Option<NSRect>) {
    static TRACE: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    let start = TRACE
        .get_or_init(|| std::env::var_os("RUSTY_GUI_FRAME_STATS").is_some())
        .then(Instant::now);
    let bounds = unsafe { msg_rect(this, sel("bounds")) };
    let window = unsafe { msg_id(this, sel("window")) };
    let scale = if !window.is_null() {
        (unsafe { msg_f64(window, sel("backingScaleFactor")) } as f32).clamp(1.0, 4.0)
    } else {
        1.0
    };
    let logical_w = bounds.size.width.round().max(1.0) as u32;
    let logical_h = bounds.size.height.round().max(1.0) as u32;

    let Some(live) = live(this) else {
        return;
    };
    let Ok(mut state) = live.try_borrow_mut() else {
        return;
    };
    let size = Size::new(logical_w as f32, logical_h as f32);
    if state.window.viewport.size() != size || state.window.scale_factor != scale {
        state.window.resize(size, scale);
        state.pixmap = Pixmap::new(logical_w, logical_h, scale);
        state.present = PresentState::default();
        drop(state);
        dispatch_live_event(this, &Event::Resize(size));
        let Ok(updated) = live.try_borrow_mut() else {
            return;
        };
        state = updated;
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
    state.present.pending = false;
    let LiveState {
        input,
        window,
        widget,
        pixmap,
        metal,
        present,
        ax,
        ..
    } = &mut *state;
    let mut recorded = None;
    let mut ax_flush = false;
    if let Some(widget) = widget {
        let ctx = UiContext {
            theme: &window.theme,
            focused: window.focused,
            scale_factor: scale,
            compact: window.compact,
            focus_visible: input.focus_visible,
        };
        window.layout = Some(widget.layout(
            window.viewport.inset(Insets::all(window.theme.spacing.s6)),
            &ctx,
        ));
        // Record the widget as real primitives. Metal draws them directly; the CPU
        // fallback below replays the very same scene, so both paths stay identical.
        let mut recorder = crate::scene::SceneBuilder::with_background(window.theme.palette.bg);
        {
            let mut canvas = crate::Canvas::record(&mut recorder, size.width, size.height);
            widget.paint(&mut canvas, &ctx);
        }
        recorded = Some(recorder.finish());
        if let Some(layout) = window.layout.as_ref() {
            ax_flush = ax.update(layout, window.focused);
        }
    }
    if ax_flush {
        // Notifications post on the next run-loop turn, after this borrow ends.
        macos_accessibility::schedule_flush(this);
    }
    window.invalidation = crate::Invalidation::NONE;
    window.redraw = crate::RedrawRequest::None;
    // An explicit window scene takes precedence over the widget's recorded scene.
    let scene = window.scene.as_ref().or(recorded.as_ref());
    let mut damage = scene.map_or(Damage::Full, |scene| present.tracker.compute(scene));
    let physical = crate::renderer::PhysicalSize::new(pixmap.width, pixmap.height);
    let mut rects = damage_pixel_rects(&damage, scale, physical);
    let record_us = start.map_or(0, |t| t.elapsed().as_micros());
    // CPU wall time only. Metal rasterization is asynchronous and included
    // here only to the extent that submitting the frame blocks on the GPU.
    let report = |backend: &str, raster_us: u64, damage: &Damage| {
        if let Some(t) = start {
            let total = t.elapsed().as_micros();
            let present = total.saturating_sub(record_us + u128::from(raster_us));
            let area: u64 = damage_pixel_rects(damage, scale, physical)
                .iter()
                .map(PixelRect::area)
                .sum();
            eprintln!(
                "frame {backend} {}x{} dirty_px={area} record_us={record_us} raster_us={raster_us} present_us={present} total_us={total}",
                physical.width, physical.height
            );
        }
    };
    // Identical scene already on screen (layer contents persist): present nothing.
    if scene.is_some() && rects.is_empty() && present.shown {
        report("skip", 0, &damage);
        return;
    }
    present.shown = false;
    present.quartz = false;
    if let Some(renderer) = metal {
        if renderer.present(scene, pixmap, bounds, &rects) {
            present.shown = true;
            present.pixmap_current = false;
            report("metal", 0, &damage);
            return;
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
            if renderer.present(None, pixmap, bounds, &rects) {
                present.shown = true;
                report("upload", raster_us, &damage);
                return;
            }
        }
    }
    present.quartz = true;
    present.shown = true;
    if let Some(dirty) = exposure {
        draw_quartz(this, pixmap, bounds, dirty);
    } else {
        drop(state);
        for r in rects {
            invalidate_rect(this, quartz_rect(bounds, r, scale));
        }
        unsafe {
            msg_void(this, sel("displayIfNeeded"));
        }
    }
    report("quartz", raster_us, &damage);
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
                draw_quartz_rect(pixmap, bounds, r);
            }
            return;
        }
    }
    draw_quartz_rect(pixmap, bounds, dirty);
}

fn draw_quartz_rect(pixmap: &Pixmap, bounds: NSRect, dirty: NSRect) {
    let scale = f64::from(pixmap.scale_factor);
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
            CGContextDrawImage(cg_ctx, quartz_rect(bounds, r, pixmap.scale_factor), image);
            CGImageRelease(image);
        }
        CGDataProviderRelease(provider);
        CGColorSpaceRelease(color_space);
    }
}

unsafe extern "C" fn release_pixels(_: Id, data: *const c_void, len: usize) {
    let slice = ptr::slice_from_raw_parts_mut(data.cast_mut().cast::<u8>(), len);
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

extern "C" fn view_mouse_down(this: Id, _cmd: Sel, event: Id) {
    let pos = unsafe { event_point_in_view(this, event) };
    let mods = modifiers_from_flags(unsafe { msg_usize(event, sel("modifierFlags")) });
    let count = unsafe {
        let f: unsafe extern "C" fn(Id, Sel) -> isize =
            std::mem::transmute(objc_msgSend as *const c_void);
        f(event, sel("clickCount"))
    };
    for e in press_events(pos, mods, count).into_iter().flatten() {
        dispatch_live_event(this, &e);
    }
}

fn scroll_event(pos: Point, dx: f64, dy: f64, modifiers: Modifiers) -> Event {
    // AppKit already applies the user's scrolling preference. Like NSScrollView,
    // convert content motion to viewport offsets on both axes exactly once.
    Event::Scroll {
        pos,
        delta_x: -dx as f32,
        delta_y: -dy as f32,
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
    unsafe {
        let pos = event_point_in_view(this, event);
        let (before, after) = scroll_phase_edges(
            msg_usize(event, sel("phase")),
            msg_usize(event, sel("momentumPhase")),
        );
        if let Some(phase) = before {
            dispatch_live_event(this, &Event::ScrollPhase { pos, phase });
        }
        dispatch_live_event(
            this,
            &scroll_event(
                pos,
                msg_f64(event, sel("scrollingDeltaX")),
                msg_f64(event, sel("scrollingDeltaY")),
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
    let pos = unsafe { event_point_in_view(this, event) };
    let modifiers = modifiers_from_flags(unsafe { msg_usize(event, sel("modifierFlags")) });
    let button = match unsafe { msg_usize(event, sel("buttonNumber")) } {
        0 => MouseButton::Left,
        1 => MouseButton::Right,
        _ => MouseButton::Middle,
    };
    let e = if cmd == sel("rightMouseDown:") || cmd == sel("otherMouseDown:") {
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
}

extern "C" fn view_mouse_moved(this: Id, _cmd: Sel, event: Id) {
    let pos = unsafe { event_point_in_view(this, event) };
    dispatch_live_event(this, &Event::PointerMove(pos));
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

fn keystroke(event: Id) -> (Key, Modifiers) {
    let code = unsafe { msg_u16(event, sel("keyCode")) };
    let mods = modifiers_from_flags(unsafe { msg_usize(event, sel("modifierFlags")) });
    (
        key_from_keycode(
            code,
            event_text(event, "charactersIgnoringModifiers")
                .chars()
                .next(),
        ),
        mods,
    )
}

extern "C" fn view_key_down(this: Id, _cmd: Sel, event: Id) {
    let (key, modifiers) = keystroke(event);
    let marked = macos_input::has_mark(this);
    if marked && key == Key::Escape {
        macos_input::cancel(this);
        return;
    }
    // Candidate navigation and confirmation belong to the input method first.
    if (!marked || modifiers.meta || modifiers.ctrl)
        && dispatch_live_event(this, &Event::KeyDown { key, modifiers })
    {
        return;
    }
    if !modifiers.meta && !modifiers.ctrl {
        macos_input::interpret(this, event);
    }
}
extern "C" fn view_key_up(this: Id, _cmd: Sel, event: Id) {
    let (key, modifiers) = keystroke(event);
    dispatch_live_event(this, &Event::KeyUp { key, modifiers });
}

extern "C" fn app_should_terminate_after_last_window(_self: Id, _cmd: Sel, _app: Id) -> Bool {
    YES
}

// AppKit offers Command shortcuts to performKeyEquivalent: before keyDown:.
// Consume only editing shortcuts so other application/menu commands still work.
extern "C" fn view_key_equivalent(this: Id, _cmd: Sel, event: Id) -> Bool {
    let (key, modifiers) = keystroke(event);
    (editing_shortcut(key, modifiers)
        && dispatch_live_event(this, &Event::KeyDown { key, modifiers })) as Bool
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
                ("mouseDragged:", view_mouse_moved),
                ("scrollWheel:", view_scroll),
                ("magnifyWithEvent:", view_magnify),
                ("rotateWithEvent:", view_rotate),
                ("smartMagnifyWithEvent:", view_smart_magnify),
                ("keyDown:", view_key_down),
                ("keyUp:", view_key_up),
                ("rightMouseDragged:", view_mouse_moved),
                ("otherMouseDragged:", view_mouse_moved),
                ("rustyTick:", tick),
                ("windowDidBecomeKey:", window_became_key),
                ("windowDidResignKey:", window_resigned),
                ("windowDidChangeBackingProperties:", backing_changed),
                ("windowWillClose:", window_will_close),
            ] {
                class_addMethod(view, sel(name), method as *const c_void, c"v@:@".as_ptr());
            }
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
            objc_registerClassPair(delegate);
        }
    });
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
    let mut windows = windows.into_iter().peekable();
    if windows.peek().is_none() {
        return Ok(());
    }
    register_objc_classes();
    unsafe {
        let pool = msg_id(cls("NSAutoreleasePool"), sel("new"));
        let app = msg_id(cls("NSApplication"), sel("sharedApplication"));
        if app.is_null() {
            msg_void(pool, sel("drain"));
            return Err("Failed to initialize NSApplication".into());
        }
        let _ = msg_bool_isize(app, sel("setActivationPolicy:"), 0);
        let delegate = msg_id(cls("RustyGuiAppDelegate"), sel("new"));
        msg_void_id(app, sel("setDelegate:"), delegate);
        observe_motion(delegate, true);
        let result =
            windows.try_for_each(|(config, content)| open_window(config, content).map(|_| ()));
        if result.is_ok() {
            msg_void_bool(app, sel("activateIgnoringOtherApps:"), YES);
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

fn open_window(config: WindowSettings, content: WindowContent) -> Result<WindowId, String> {
    let theme_mode = config.theme.mode;
    let bg_color = config.theme.palette.bg;
    let min = config.min_size;
    let resizable = config.resizable;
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
        let rect = NSRect {
            origin: NSPoint { x: 120.0, y: 120.0 },
            size: NSSize {
                width: f64::from(size.width),
                height: f64::from(size.height),
            },
        };
        // Titled (1) | Closable (2) | Miniaturizable (4) | Resizable (8) = 15
        let style_mask: usize = 1 | 2 | 4 | if resizable { 8 } else { 0 };
        let window_alloc = msg_id(cls("NSWindow"), sel("alloc"));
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
                    width: min.width.into(),
                    height: min.height.into(),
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
        msg_void_bool(window, sel("setTitlebarAppearsTransparent:"), YES);

        msg_void(window, sel("center"));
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
        let metal = MetalRenderer::attach(view);
        register_view(
            view,
            LiveState {
                input: Default::default(),
                timer: None,
                ime: Default::default(),
                anchor: None,
                preference,
                window: state,
                widget,
                pixmap,
                metal,
                present: Default::default(),
                ax: Default::default(),
            },
        );
        msg_void_bool(window, sel("setReleasedWhenClosed:"), YES);
        msg_void_id(window, sel("setContentView:"), view);
        msg_void_id(window, sel("setDelegate:"), view);
        msg_void(view, sel("release"));
        let first: unsafe extern "C" fn(Id, Sel, Id) -> Bool =
            std::mem::transmute(objc_msgSend as *const c_void);
        first(window, sel("makeFirstResponder:"), view);
        dispatch_live_event(view, &Event::Resize(size));
        msg_void_id(window, sel("makeKeyAndOrderFront:"), ptr::null_mut());
        msg_void_bool(view, sel("setNeedsDisplay:"), YES);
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
    /// Open a new window with application-provided contents.
    pub fn open_content(
        &mut self,
        settings: WindowSettings,
        content: WindowContent,
    ) -> Result<WindowId, WindowError> {
        if self.ids().is_empty() {
            return Err(WindowError::CreationFailed(
                "No active AppKit host on this thread".into(),
            ));
        }
        open_window(settings, content).map_err(WindowError::CreationFailed)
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
        render_frame(view, None);
        unsafe {
            msg_void(view, sel("displayIfNeeded"));
        }
        let state = live(view).ok_or(WindowError::UnknownWindow(id.0))?;
        let s = state
            .try_borrow()
            .map_err(|_| WindowError::CreationFailed("Window is dispatching an event".into()))?;
        if s.widget.is_some() {
            Ok(s.pixmap.clone())
        } else {
            s.window.capture_scene()
        }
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
                            width: size.width.into(),
                            height: size.height.into(),
                        },
                    );
                    msg_void_bool(view, sel("setNeedsDisplay:"), YES);
                }
                WindowAction::RequestRedraw => request_frame(view),
                WindowAction::Focus => {
                    msg_void_id(window, sel("makeKeyAndOrderFront:"), ptr::null_mut())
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
                    ime: Default::default(),
                    anchor: None,
                    preference: MotionPreference::new(&crate::Theme::default_light()),
                    window: WindowState::new(WindowSettings::default()),
                    widget: None,
                    pixmap: Pixmap::new(1, 1, 1.),
                    metal: None,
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
            scroll_event(pos, 1.25, -3.75, modifiers),
            Event::Scroll {
                pos,
                delta_x: -1.25,
                delta_y: 3.75,
                modifiers
            }
        );
        assert_eq!(
            scroll_event(pos, -1.25, 3.75, modifiers),
            Event::Scroll {
                pos,
                delta_x: 1.25,
                delta_y: -3.75,
                modifiers
            }
        );
    }
}
