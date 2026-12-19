//! X11 backend. Xlib is resolved only when opening a live window.

// Both desktop software backends use the same layout, input, and pixel pipeline.
// Win32 includes this file by path, with the Xlib-specific parts compiled out.

/// Swaps red and blue in complete RGBA pixels, preserving alpha. Any partial
/// pixel or excess destination bytes are left untouched.
pub fn rgba_to_bgra(src: &[u8], dst: &mut [u8]) {
    for (s, d) in src.chunks_exact(4).zip(dst.chunks_exact_mut(4)) {
        d.copy_from_slice(&[s[2], s[1], s[0], s[3]]);
    }
}

#[cfg(any(target_os = "linux", target_os = "windows"))]
pub(in crate::platform) mod desktop {
    use crate::{
        Event, Insets, Pixmap, Point, Rect, Size, UiContext, Widget, WidgetId, WindowConfig,
        input::{PointerInfo, PointerKind},
        platform::{HostInput, WindowHandle},
        renderer::{CpuSurface, PhysicalSize},
    };
    use std::time::Instant;

    pub(in crate::platform) const FRAME_MS: u32 = 16;
    pub(in crate::platform) const WHEEL_STEP: f32 = 40.;

    pub(in crate::platform) struct Host {
        widget: Box<dyn Widget>,
        config: WindowConfig,
        focus: Option<WidgetId>,
        pub(in crate::platform) input: HostInput,
        pub(in crate::platform) last_tick: Option<Instant>,
        pub(in crate::platform) dirty: bool,
        pixmap: Pixmap,
        bgra: Vec<u8>,
        handle: Option<WindowHandle>,
        native_pointer: Option<PointerInfo>,
        updates: crate::platform::WindowUpdates,
    }

    fn surface(width: u32, height: u32) -> Result<Pixmap, String> {
        CpuSurface::from_physical(PhysicalSize::new(width, height), 1.)
            .map(|s| s.pixmap)
            .map_err(|e| e.to_string())
    }

    fn context(
        config: &WindowConfig,
        focused: Option<WidgetId>,
        focus_visible: bool,
    ) -> UiContext<'_> {
        UiContext {
            focused,
            theme: &config.theme,
            compact: config.compact,
            focus_visible,
            scale_factor: 1.,
        }
    }

    impl Host {
        pub(in crate::platform) fn new(
            config: WindowConfig,
            widget: impl Widget + 'static,
        ) -> Result<Self, String> {
            let pixmap = surface(config.width, config.height)?;
            let handle = config.handle.clone();
            let mut host = Self {
                handle,
                native_pointer: None,
                focus: Some(widget.id()),
                widget: Box::new(widget),
                config,
                pixmap,
                bgra: Vec::new(),
                input: HostInput::default(),
                last_tick: None,
                dirty: true,
                updates: Default::default(),
            };
            host.dispatch(Event::Resize(host.size()));
            Ok(host)
        }

        fn size(&self) -> Size {
            Size::new(self.pixmap.width as f32, self.pixmap.height as f32)
        }

        pub(in crate::platform) fn resize(&mut self, w: u32, h: u32) -> Result<(), String> {
            if w > 0 && h > 0 && (w, h) != (self.pixmap.width, self.pixmap.height) {
                self.pixmap = surface(w, h)?;
                self.dirty = true;
                self.dispatch(Event::Resize(self.size()));
            }
            Ok(())
        }

        /// Records the native timestamp and device kind for pointer events that follow.
        pub(in crate::platform) fn set_pointer(&mut self, time_ms: u64, kind: PointerKind) {
            self.native_pointer = Some(PointerInfo::new(time_ms, kind));
        }

        pub(in crate::platform) fn dispatch(&mut self, event: Event) -> bool {
            if event.is_pointer() {
                self.input.pointer = self.native_pointer;
            }
            let ctx = context(&self.config, self.focus, self.input.focus_visible);
            let (response, focus) = self.input.dispatch(self.widget.as_mut(), &event, ctx);
            self.dirty |= response.needs_repaint || self.focus != focus;
            self.focus = focus;
            if self.input.armed {
                self.last_tick.get_or_insert_with(Instant::now);
            } else {
                self.last_tick = None;
            }
            response.handled
        }

        /// Cross-thread wake handle supplied through the window configuration.
        pub(in crate::platform) fn handle(&self) -> Option<&WindowHandle> {
            self.handle.as_ref()
        }

        /// Delivers work posted from other threads. Returns whether anything was pending.
        pub(in crate::platform) fn pump_wakes(&mut self) -> bool {
            let Some(handle) = self.handle.clone() else {
                return false;
            };
            let Some(redraw) = handle.drain(|event| {
                self.dispatch(event.clone());
            }) else {
                return false;
            };
            self.dirty |= redraw;
            let updates = handle.take_updates();
            if let Some(chrome) = updates.chrome {
                self.config.chrome = chrome;
                self.dirty = true;
            }
            self.updates.absorb(updates);
            true
        }

        /// Title, chrome and control requests posted through the window handle that the
        /// native window has not applied yet.
        pub(in crate::platform) fn take_updates(&mut self) -> crate::platform::WindowUpdates {
            std::mem::take(&mut self.updates)
        }

        /// The chrome currently in effect.
        #[cfg(target_os = "windows")]
        pub(in crate::platform) fn chrome(&self) -> crate::platform::WindowChrome {
            self.config.chrome
        }

        /// Whether an unhandled press at `pos` should start a window move.
        pub(in crate::platform) fn is_title_bar(&self, pos: Point) -> bool {
            self.config
                .chrome
                .in_title_bar(pos, self.pixmap.width as f32)
        }

        pub(in crate::platform) fn tick(&mut self) {
            if let Some(last) = self.last_tick {
                let now = Instant::now();
                let dt_ms = now.duration_since(last).as_secs_f32() * 1000.;
                self.last_tick = Some(now);
                self.dispatch(Event::Tick { dt_ms });
            }
        }

        pub(in crate::platform) fn paint(&mut self) -> (u32, u32, &mut [u8]) {
            let (w, h) = (self.pixmap.width, self.pixmap.height);
            let ctx = context(&self.config, self.focus, self.input.focus_visible);
            let bounds = Rect::new(0., 0., w as f32, h as f32);
            // A custom title bar owns the window edge, so the app lays out the full surface.
            let content = if self.config.chrome.is_custom() {
                bounds
            } else {
                bounds.inset(Insets::all(ctx.theme.spacing.s6))
            };
            self.widget.layout(content, &ctx);
            let mut canvas = self.pixmap.canvas();
            canvas.clear(ctx.theme.palette.bg);
            self.widget.paint(&mut canvas, &ctx);
            drop(canvas);
            if let Some(handle) = &self.handle {
                handle.publish_frame(&self.pixmap);
            }
            // Animations discovered during layout arm frames without another event.
            self.input.poll_wants_tick(self.widget.as_ref());
            if self.input.armed {
                self.last_tick.get_or_insert_with(Instant::now);
            }
            self.bgra.resize(self.pixmap.data.len(), 0);
            super::rgba_to_bgra(&self.pixmap.data, &mut self.bgra);
            self.dirty = false;
            (w, h, &mut self.bgra)
        }
    }

    #[test]
    fn native_host_tracks_focus_capture_and_frame_requests() -> Result<(), String> {
        use crate::{Key, MouseButton, Point, TextBox, Theme, audit_tree};

        for theme in [Theme::default_dark(), Theme::default_light()] {
            for compact in [false, true] {
                let mut config = WindowConfig::desktop("Example", 320, 120, theme.clone());
                config.compact = compact;
                let field = TextBox::new();
                let id = field.id();
                let mut host = Host::new(config, field)?;
                assert_eq!(host.focus, Some(id));
                assert!(!host.input.focus_visible);
                let ctx = context(&host.config, host.focus, false);
                let viewport = Rect::new(0., 0., 320., 120.);
                let node = host
                    .widget
                    .layout(viewport.inset(Insets::all(theme.spacing.s6)), &ctx);
                assert!(audit_tree(&node, viewport, compact).is_empty());
                assert_eq!(host.paint().2.len(), 320 * 120 * 4);
                assert!(!host.dirty);
                host.dispatch(Event::KeyDown {
                    keypad: false,
                    key: Key::Tab,
                    modifiers: Default::default(),
                });
                assert!(host.input.focus_visible && host.dirty);
                host.dispatch(Event::PointerDown {
                    pos: Point::new(60., 60.),
                    button: MouseButton::Left,
                    modifiers: Default::default(),
                });
                assert!(!host.input.focus_visible);
                assert_eq!(host.input.capture.captured(), Some(id));
                assert!(host.last_tick.is_some());
                host.tick();
                host.dispatch(Event::FocusLost);
                assert_eq!(host.input.capture.captured(), None);
                assert!(host.last_tick.is_none());
                assert_eq!(host.focus, None);
                host.tick();
                assert!(host.last_tick.is_none());
                host.dispatch(Event::FocusGained);
                assert_eq!(host.focus, Some(id));
                host.resize(400, 150)?;
                assert_eq!(host.paint().2.len(), 400 * 150 * 4);
            }
        }
        Ok(())
    }
}

#[cfg(not(target_os = "windows"))]
use crate::{Key, Modifiers, MouseButton, Point};

/// Whether an X11 keysym is a keypad key (`KP_Space` through `KP_Equal`, including the
/// `KP_Home`..`KP_Delete` navigation keys and `KP_Enter`).
#[cfg(not(target_os = "windows"))]
#[must_use]
pub fn is_keypad_keysym(keysym: u32) -> bool {
    (0xff80..=0xffbd).contains(&keysym)
}

/// Private-use character for function key `index` (0 is F1), matching macOS `NSFunctionKey`.
#[cfg(not(target_os = "windows"))]
fn function_key_char(index: u32) -> char {
    char::from_u32(0xf704 + index).unwrap_or('\u{f704}')
}

/// Converts navigation, editing, keypad, Latin-1 and Unicode X11 key symbols.
#[cfg(not(target_os = "windows"))]
#[must_use]
pub fn translate_keysym(keysym: u32) -> Key {
    match keysym {
        0xff08 => Key::Backspace,
        0xffff | 0xff9f => Key::Delete,
        0xff0d | 0xff8d => Key::Enter,
        0xff1b => Key::Escape,
        0xff09 | 0xfe20 | 0xff89 => Key::Tab,
        0xff50 | 0xff95 => Key::Home,
        0xff57 | 0xff9c => Key::End,
        0xff55 | 0xff9a => Key::PageUp,
        0xff56 | 0xff9b => Key::PageDown,
        0xff51 | 0xff96 => Key::ArrowLeft,
        0xff52 | 0xff97 => Key::ArrowUp,
        0xff53 | 0xff98 => Key::ArrowRight,
        0xff54 | 0xff99 => Key::ArrowDown,
        // F1-F12 and Insert as the same private-use characters the macOS layer produces.
        0xffbe..=0xffc9 => Key::Character(function_key_char(keysym - 0xffbe)),
        0xff63 => Key::Character('\u{f727}'),
        0xff80 => Key::Character(' '),
        0xffbd => Key::Character('='),
        0xffaa..=0xffb9 => Key::Character((keysym as u8 - 0x80) as char),
        0x20..=0x7e | 0xa0..=0xff => Key::Character(keysym as u8 as char),
        0x01000000..=0x0110ffff => char::from_u32(keysym & 0xffffff)
            .filter(|c| !c.is_control())
            .map_or(Key::Unknown, Key::Character),
        _ => Key::Unknown,
    }
}

/// Maps Shift, Control, Mod1 (Alt) and Mod4 (Super) independently of lock/button masks.
#[cfg(not(target_os = "windows"))]
#[must_use]
pub fn translate_modifiers(state: u32) -> Modifiers {
    Modifiers {
        shift: state & 1 != 0,
        ctrl: state & 4 != 0,
        alt: state & 8 != 0,
        meta: state & 64 != 0,
    }
}

/// Updates the previous press and returns the click count. X server timestamps
/// wrap every 2^32 milliseconds. Allow 400 ms and four pixels of movement.
#[cfg(not(target_os = "windows"))]
#[must_use]
pub fn detect_multiclick(
    last: &mut Option<(u32, Point, MouseButton, u8)>,
    time: u32,
    pos: Point,
    button: MouseButton,
) -> u8 {
    let count = match *last {
        Some((t, p, b, n))
            if b == button
                && time.wrapping_sub(t) <= 400
                && (p.x - pos.x).hypot(p.y - pos.y) <= 4. =>
        {
            n.saturating_add(1)
        }
        _ => 1,
    };
    *last = Some((time, pos, button, count));
    count
}

#[cfg(target_os = "linux")]
pub use x11::run_window;

#[cfg(target_os = "linux")]
mod x11 {
    use super::{
        desktop::{FRAME_MS, Host, WHEEL_STEP},
        detect_multiclick, is_keypad_keysym, translate_keysym, translate_modifiers,
    };
    use crate::{
        Event, Key, MouseButton, Point, Widget, WindowConfig,
        input::{CursorIcon, PointerKind, committed_text},
        platform::WindowControl,
    };
    use std::ffi::{CString, c_char, c_int, c_long, c_ulong, c_void};
    use std::ptr::{null, null_mut};
    use std::time::Duration;

    type Handle = *mut c_void;
    type Xid = c_ulong;

    #[repr(C)]
    struct PollFd {
        fd: c_int,
        events: i16,
        revents: i16,
    }

    #[link(name = "dl")]
    unsafe extern "C" {
        fn dlopen(name: *const c_char, flags: c_int) -> Handle;
        fn dlsym(handle: Handle, symbol: *const c_char) -> Handle;
        fn dlclose(handle: Handle) -> c_int;
        fn poll(fds: *mut c_void, count: c_ulong, timeout: c_int) -> c_int;
        fn pipe(fds: *mut c_int) -> c_int;
        fn read(fd: c_int, buf: *mut c_void, count: usize) -> isize;
        fn write(fd: c_int, buf: *const c_void, count: usize) -> isize;
        fn close(fd: c_int) -> c_int;
        fn fcntl(fd: c_int, cmd: c_int, ...) -> c_int;
    }

    /// Non-blocking self-pipe whose write end any thread may poke to interrupt `poll`.
    struct WakePipe {
        read: c_int,
        write: c_int,
    }

    impl WakePipe {
        fn new() -> Result<Self, String> {
            let mut fds = [0 as c_int; 2];
            if unsafe { pipe(fds.as_mut_ptr()) } != 0 {
                return Err(format!("pipe: {}", std::io::Error::last_os_error()));
            }
            for fd in fds {
                // F_GETFL = 3, F_SETFL = 4, O_NONBLOCK = 0o4000 on Linux.
                unsafe {
                    let flags = fcntl(fd, 3, 0);
                    fcntl(fd, 4, flags | 0o4000);
                }
            }
            Ok(Self {
                read: fds[0],
                write: fds[1],
            })
        }
        fn poke(&self) {
            // A full pipe already guarantees a pending wake, so the result is irrelevant.
            let byte = 1u8;
            unsafe { write(self.write, (&byte as *const u8).cast(), 1) };
        }
        fn drain(&self) {
            let mut buf = [0u8; 64];
            while unsafe { read(self.read, buf.as_mut_ptr().cast(), buf.len()) } > 0 {}
        }
    }

    impl Drop for WakePipe {
        fn drop(&mut self) {
            unsafe {
                close(self.read);
                close(self.write);
            }
        }
    }

    // Only the prefix accessed by the presenter is needed. Xlib owns the header.
    #[repr(C)]
    struct Image {
        width: i32,
        height: i32,
        offset: i32,
        format: i32,
        data: *mut c_char,
        order: i32,
        unit: i32,
        bit_order: i32,
        pad: i32,
        depth: i32,
        stride: i32,
        bpp: i32,
        red: c_ulong,
        green: c_ulong,
        blue: c_ulong,
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct Header {
        kind: i32,
        serial: c_ulong,
        sent: i32,
        display: Handle,
        window: Xid,
    }

    // XKeyEvent and XButtonEvent have identical layouts. XMotionEvent has
    // the same prefix through state.
    #[repr(C)]
    #[derive(Clone, Copy)]
    struct Input {
        header: Header,
        root: Xid,
        child: Xid,
        time: c_ulong,
        x: i32,
        y: i32,
        root_x: i32,
        root_y: i32,
        state: u32,
        detail: u32,
        same_screen: i32,
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct Configure {
        header: Header,
        window: Xid,
        x: i32,
        y: i32,
        width: i32,
        height: i32,
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct Client {
        header: Header,
        message_type: Xid,
        format: i32,
        data: [c_long; 5],
    }

    #[repr(C)]
    union XEvent {
        kind: i32,
        input: Input,
        configure: Configure,
        client: Client,
        pad: [c_long; 24],
    }

    struct Library(Handle);
    impl Drop for Library {
        fn drop(&mut self) {
            unsafe {
                dlclose(self.0);
            }
        }
    }

    // Keep the library alive until after all display resources have been freed.
    macro_rules! xlib {
        ($($name:ident($($arg:ty),*) -> $ret:ty;)+) => {
            #[allow(non_snake_case)]
            struct Xlib {
                _library: Library,
                $($name: unsafe extern "C" fn($($arg),*) -> $ret,)+
            }

            impl Xlib {
                fn load() -> Result<Self, String> {
                    let handle = [c"libX11.so.6", c"libX11.so"].into_iter()
                        .map(|name| unsafe { dlopen(name.as_ptr(), 2) }) // RTLD_NOW
                        .find(|ptr| !ptr.is_null())
                        .ok_or("Cannot load libX11.so.6. Install the X11 runtime or use HeadlessHost.")?;
                    let library = Library(handle);
                    Ok(Self {
                        $($name: {
                            let name = concat!(stringify!($name), "\0");
                            let ptr = unsafe { dlsym(handle, name.as_ptr().cast()) };
                            if ptr.is_null() {
                                return Err(format!("X11 lacks {}. Use HeadlessHost.", stringify!($name)));
                            }
                            // POSIX dlsym returns a callable address for a function symbol.
                            unsafe { std::mem::transmute::<Handle, unsafe extern "C" fn($($arg),*) -> $ret>(ptr) }
                        },)+
                        _library: library,
                    })
                }
            }
        };
    }

    xlib! {
        XOpenDisplay(*const c_char) -> Handle;
        XCloseDisplay(Handle) -> i32;
        XDefaultScreen(Handle) -> i32;
        XRootWindow(Handle, i32) -> Xid;
        XDefaultVisual(Handle, i32) -> Handle;
        XDefaultDepth(Handle, i32) -> i32;
        XConnectionNumber(Handle) -> i32;
        XCreateSimpleWindow(Handle, Xid, i32, i32, u32, u32, u32, c_ulong, c_ulong) -> Xid;
        XDestroyWindow(Handle, Xid) -> i32;
        XStoreName(Handle, Xid, *const c_char) -> i32;
        XInternAtom(Handle, *const c_char, i32) -> Xid;
        XSetWMProtocols(Handle, Xid, *mut Xid, i32) -> i32;
        XSelectInput(Handle, Xid, c_long) -> i32;
        XMapWindow(Handle, Xid) -> i32;
        XCreateGC(Handle, Xid, c_ulong, Handle) -> Handle;
        XFreeGC(Handle, Handle) -> i32;
        XCreateImage(Handle, Handle, u32, i32, i32, *mut c_char, u32, u32, i32, i32) -> *mut Image;
        XPutImage(Handle, Xid, Handle, *mut Image, i32, i32, i32, i32, u32, u32) -> i32;
        XDestroyImage(*mut Image) -> i32;
        XFlush(Handle) -> i32;
        XPending(Handle) -> i32;
        XNextEvent(Handle, *mut XEvent) -> i32;
        XLookupString(*mut Input, *mut c_char, i32, *mut Xid, Handle) -> i32;
        XCreateFontCursor(Handle, u32) -> Xid;
        XDefineCursor(Handle, Xid, Xid) -> i32;
        XFreeCursor(Handle, Xid) -> i32;
        XChangeProperty(Handle, Xid, Xid, Xid, i32, i32, *const u8, i32) -> i32;
        XSendEvent(Handle, Xid, i32, c_long, *mut XEvent) -> i32;
        XUngrabPointer(Handle, c_ulong) -> i32;
        XIconifyWindow(Handle, Xid, i32) -> i32;
    }

    struct Window {
        x: Xlib,
        display: Handle,
        id: Xid,
        gc: Handle,
        visual: Handle,
        depth: u32,
        protocols: Xid,
        delete: Xid,
        screen: i32,
        root: Xid,
    }

    impl Drop for Window {
        fn drop(&mut self) {
            // Null/zero handles also cover partial initialization.
            unsafe {
                if !self.gc.is_null() {
                    (self.x.XFreeGC)(self.display, self.gc);
                }
                if self.id != 0 {
                    (self.x.XDestroyWindow)(self.display, self.id);
                }
                (self.x.XCloseDisplay)(self.display);
            }
        }
    }

    impl Window {
        fn open(config: &WindowConfig) -> Result<Self, String> {
            let title = CString::new(config.title.replace('\0', "")).map_err(|e| e.to_string())?;
            let x = Xlib::load()?;
            unsafe {
                let display = (x.XOpenDisplay)(null());
                if display.is_null() {
                    return Err("Cannot open X11 display. Check DISPLAY or use platform::headless::HeadlessHost.".into());
                }
                let screen = (x.XDefaultScreen)(display);
                let mut window = Self {
                    display,
                    id: 0,
                    gc: null_mut(),
                    visual: (x.XDefaultVisual)(display, screen),
                    depth: (x.XDefaultDepth)(display, screen) as u32,
                    protocols: (x.XInternAtom)(display, c"WM_PROTOCOLS".as_ptr(), 0),
                    delete: (x.XInternAtom)(display, c"WM_DELETE_WINDOW".as_ptr(), 0),
                    screen,
                    root: 0,
                    x,
                };
                let x = &window.x;
                let root = (x.XRootWindow)(display, screen);
                window.root = root;
                let x = &window.x;
                let id = (x.XCreateSimpleWindow)(
                    display,
                    root,
                    0,
                    0,
                    config.width,
                    config.height,
                    0,
                    0,
                    0,
                );
                if id == 0 {
                    return Err("Could not create X11 window".into());
                }
                window.id = id;
                (x.XStoreName)(display, id, title.as_ptr());
                (x.XSetWMProtocols)(display, id, &mut window.delete, 1);
                // Key/button press and release, motion, exposure, structure and focus.
                const MASK: c_long = 0xf | (1 << 6) | (1 << 15) | (1 << 17) | (1 << 21);
                (x.XSelectInput)(display, id, MASK);
                window.gc = (x.XCreateGC)(display, id, 0, null_mut());
                if window.gc.is_null() {
                    return Err("Could not create X11 graphics context".into());
                }
                window.decorate(config.chrome.is_custom());
                (window.x.XMapWindow)(display, id);
                Ok(window)
            }
        }

        fn atom(&self, name: &std::ffi::CStr) -> Xid {
            unsafe { (self.x.XInternAtom)(self.display, name.as_ptr(), 0) }
        }

        /// Shows or removes the window manager's decorations through `_MOTIF_WM_HINTS`
        /// (honoured by essentially every X11 window manager).
        fn decorate(&self, custom: bool) {
            // flags = MWM_HINTS_DECORATIONS, then functions, decorations, input mode, status.
            let hints: [c_long; 5] = [2, 0, if custom { 0 } else { 1 }, 0, 0];
            let property = self.atom(c"_MOTIF_WM_HINTS");
            unsafe {
                (self.x.XChangeProperty)(
                    self.display,
                    self.id,
                    property,
                    property,
                    32,
                    0, // PropModeReplace
                    hints.as_ptr().cast(),
                    5,
                );
            }
        }

        fn client_message(&self, target: Xid, kind: &std::ffi::CStr, data: [c_long; 5]) {
            let mut event = XEvent {
                client: Client {
                    header: Header {
                        kind: CLIENT_MESSAGE,
                        serial: 0,
                        sent: 1,
                        display: self.display,
                        window: self.id,
                    },
                    message_type: self.atom(kind),
                    format: 32,
                    data,
                },
            };
            // SubstructureNotify | SubstructureRedirect so the window manager receives it.
            const MASK: c_long = (1 << 19) | (1 << 20);
            unsafe {
                (self.x.XSendEvent)(self.display, target, 0, MASK, &mut event);
                (self.x.XFlush)(self.display);
            }
        }

        /// Starts a window-manager move that follows the pointer (`_NET_WM_MOVERESIZE`).
        fn begin_move(&self, root_x: i32, root_y: i32) {
            unsafe {
                (self.x.XUngrabPointer)(self.display, 0);
            }
            // Direction 8 = move, button 1, source indication 1 = normal application.
            self.client_message(
                self.root,
                c"_NET_WM_MOVERESIZE",
                [root_x as c_long, root_y as c_long, 8, 1, 1],
            );
        }

        /// Applies pending title, chrome and control requests. Returns `true` when the window
        /// should close.
        fn apply(&self, updates: crate::platform::WindowUpdates) -> bool {
            if let Some(title) = updates.title {
                if let Ok(title) = CString::new(title.replace('\0', "")) {
                    unsafe { (self.x.XStoreName)(self.display, self.id, title.as_ptr()) };
                }
            }
            if let Some(chrome) = updates.chrome {
                self.decorate(chrome.is_custom());
            }
            let mut close = false;
            for control in updates.controls {
                match control {
                    WindowControl::Close => close = true,
                    WindowControl::Minimize => unsafe {
                        (self.x.XIconifyWindow)(self.display, self.id, self.screen);
                    },
                    WindowControl::ToggleMaximize => {
                        let vertical = self.atom(c"_NET_WM_STATE_MAXIMIZED_VERT");
                        let horizontal = self.atom(c"_NET_WM_STATE_MAXIMIZED_HORZ");
                        // _NET_WM_STATE_TOGGLE = 2.
                        self.client_message(
                            self.root,
                            c"_NET_WM_STATE",
                            [2, vertical as c_long, horizontal as c_long, 1, 0],
                        );
                    }
                }
            }
            unsafe { (self.x.XFlush)(self.display) };
            close
        }

        fn present(&self, host: &mut Host) -> Result<(), String> {
            let (w, h, pixels) = host.paint();
            unsafe {
                // ZPixmap, 32-bit scanline padding. Ask Xlib for the native
                // layout before attaching Rust storage to the image.
                let image = (self.x.XCreateImage)(
                    self.display,
                    self.visual,
                    self.depth,
                    2,
                    0,
                    null_mut(),
                    w,
                    h,
                    32,
                    0,
                );
                if image.is_null() {
                    return Err("X11 could not allocate an image".into());
                }
                if (*image).bpp != 32
                    || (*image).stride != (w * 4) as i32
                    || ((*image).red, (*image).green, (*image).blue) != (0xff0000, 0xff00, 0xff)
                {
                    (self.x.XDestroyImage)(image);
                    return Err(
                        "X11 requires a 32-bit RGB ZPixmap visual. Use HeadlessHost.".into(),
                    );
                }
                (*image).order = 0; // BGRA bytes encode 0xAARRGGBB least significant byte first.
                (*image).data = pixels.as_mut_ptr().cast();
                (self.x.XPutImage)(self.display, self.id, self.gc, image, 0, 0, 0, 0, w, h);
                (*image).data = null_mut();
                (self.x.XDestroyImage)(image);
                (self.x.XFlush)(self.display);
            }
            Ok(())
        }

        fn cursor(&self, icon: CursorIcon) {
            let shape = match icon {
                CursorIcon::Default => 68, // XC_left_ptr
                CursorIcon::Text => 152,
                CursorIcon::Pointer => 60,
                CursorIcon::ResizeEW => 108,
                CursorIcon::ResizeNS => 116,
                CursorIcon::Grab => 58,
                CursorIcon::Grabbing => 52,
                CursorIcon::NotAllowed => 88,
                CursorIcon::Crosshair => 34,
            };
            unsafe {
                let cursor = (self.x.XCreateFontCursor)(self.display, shape);
                if cursor != 0 {
                    (self.x.XDefineCursor)(self.display, self.id, cursor);
                    (self.x.XFreeCursor)(self.display, cursor);
                }
            }
        }

        fn key(&self, host: &mut Host, mut input: Input) {
            let mut bytes = [0u8; 64];
            let mut symbol = 0;
            let n = unsafe {
                (self.x.XLookupString)(
                    &mut input,
                    bytes.as_mut_ptr().cast(),
                    bytes.len() as i32,
                    &mut symbol,
                    null_mut(),
                )
            };
            let key = translate_keysym(symbol as u32);
            let keypad = is_keypad_keysym(symbol as u32);
            let modifiers = translate_modifiers(input.state);
            if input.header.kind == KEY_RELEASE {
                host.dispatch(Event::KeyUp { key, modifiers });
            } else if !host.dispatch(Event::KeyDown {
                key,
                modifiers,
                keypad,
            }) {
                // Core XLookupString can return Latin-1 or no bytes for a Unicode keysym.
                let mut scalar = [0; 4];
                let text = match std::str::from_utf8(&bytes[..n as usize]) {
                    Ok(s) if !s.is_empty() => s,
                    _ => match key {
                        Key::Character(c) => c.encode_utf8(&mut scalar),
                        _ => return,
                    },
                };
                if let Some(text) = committed_text(modifiers, text) {
                    host.dispatch(Event::TextInput(text));
                }
            }
        }

        fn run(&mut self, mut host: Host) -> Result<(), String> {
            let mut last = None;
            let mut cursor = CursorIcon::Default;
            let wake = std::sync::Arc::new(WakePipe::new()?);
            if let Some(handle) = host.handle() {
                let notifier = std::sync::Arc::clone(&wake);
                handle.bind(std::sync::Arc::new(move || notifier.poke()));
            }
            let mut fds = [
                PollFd {
                    fd: unsafe { (self.x.XConnectionNumber)(self.display) },
                    events: 1, // POLLIN
                    revents: 0,
                },
                PollFd {
                    fd: wake.read,
                    events: 1,
                    revents: 0,
                },
            ];
            'running: loop {
                // Bound batches so sustained pointer traffic cannot starve frames.
                for _ in 0..64 {
                    let mut event = XEvent { pad: [0; 24] };
                    // XNextEvent initializes the union member selected by kind.
                    unsafe {
                        if (self.x.XPending)(self.display) == 0 {
                            break;
                        }
                        (self.x.XNextEvent)(self.display, &mut event);
                        match event.kind {
                            EXPOSE => host.dirty = true,
                            CONFIGURE => {
                                let e = event.configure;
                                if e.width > 0 && e.height > 0 {
                                    host.resize(e.width as u32, e.height as u32)?;
                                }
                            }
                            FOCUS_IN => {
                                host.dispatch(Event::FocusGained);
                            }
                            FOCUS_OUT => {
                                last = None;
                                host.dispatch(Event::FocusLost);
                            }
                            MOTION => {
                                host.set_pointer(server_ms(event.input.time), PointerKind::Mouse);
                                host.dispatch(Event::PointerMove(Point::new(
                                    event.input.x as f32,
                                    event.input.y as f32,
                                )));
                            }
                            BUTTON_PRESS | BUTTON_RELEASE => {
                                if let Some((x, y)) = button(&mut host, event.input, &mut last) {
                                    self.begin_move(x, y);
                                }
                            }
                            KEY_PRESS | KEY_RELEASE => self.key(&mut host, event.input),
                            CLIENT_MESSAGE
                                if event.client.message_type == self.protocols
                                    && event.client.format == 32
                                    && event.client.data[0] as Xid == self.delete =>
                            {
                                break 'running;
                            }
                            DESTROY => {
                                self.id = 0;
                                break 'running;
                            }
                            _ => {}
                        }
                    }
                }
                host.pump_wakes();
                let updates = host.take_updates();
                if !updates.is_empty() && self.apply(updates) {
                    break 'running;
                }
                if host.last_tick.is_some_and(|t| t.elapsed() >= FRAME) {
                    host.tick();
                }
                if cursor != host.input.cursor {
                    cursor = host.input.cursor;
                    self.cursor(cursor);
                }
                if host.dirty {
                    self.present(&mut host)?;
                }

                // Drawing can enqueue events in Xlib's userspace queue.
                if unsafe { (self.x.XPending)(self.display) } > 0 {
                    continue;
                }
                let timeout = host.last_tick.map_or(-1, |last| {
                    FRAME
                        .saturating_sub(last.elapsed())
                        .as_nanos()
                        .div_ceil(1_000_000) as i32
                });
                if unsafe { poll(fds.as_mut_ptr().cast::<c_void>(), 2, timeout) } < 0 {
                    let error = std::io::Error::last_os_error();
                    if error.kind() != std::io::ErrorKind::Interrupted {
                        return Err(format!("X11 poll: {error}"));
                    }
                }
                // Drain before the next `pump_wakes` so a poke racing with the drain is
                // never lost: queued work is always taken after the pipe is emptied.
                if fds[1].revents != 0 {
                    wake.drain();
                    fds[1].revents = 0;
                }
            }
            if let Some(handle) = host.handle() {
                handle.close();
            }
            if !host.input.blurred {
                host.dispatch(Event::FocusLost);
            }
            Ok(())
        }
    }

    const KEY_PRESS: i32 = 2;
    const KEY_RELEASE: i32 = 3;
    const BUTTON_PRESS: i32 = 4;
    const BUTTON_RELEASE: i32 = 5;
    const MOTION: i32 = 6;
    const FOCUS_IN: i32 = 9;
    const FOCUS_OUT: i32 = 10;
    const EXPOSE: i32 = 12;
    const DESTROY: i32 = 17;
    const CONFIGURE: i32 = 22;
    const CLIENT_MESSAGE: i32 = 33;
    /// X server timestamp (milliseconds) widened to 64 bits.
    #[allow(clippy::unnecessary_cast)]
    fn server_ms(time: c_ulong) -> u64 {
        time as u64
    }

    const FRAME: Duration = Duration::from_millis(FRAME_MS as u64);

    /// Dispatches a button event. Returns the root-window pointer position when an unhandled
    /// left press landed in a custom title bar and the window should start moving.
    fn button(
        host: &mut Host,
        input: Input,
        last: &mut Option<(u32, Point, MouseButton, u8)>,
    ) -> Option<(i32, i32)> {
        let pos = Point::new(input.x as f32, input.y as f32);
        let modifiers = translate_modifiers(input.state);
        host.set_pointer(server_ms(input.time), PointerKind::Mouse);
        let pressed = input.header.kind == BUTTON_PRESS;
        let button = match input.detail {
            1 => MouseButton::Left,
            2 => MouseButton::Middle,
            3 => MouseButton::Right,
            4..=7 if pressed => {
                let (delta_x, delta_y) = match input.detail {
                    4 => (0., -WHEEL_STEP),
                    5 => (0., WHEEL_STEP),
                    6 => (-WHEEL_STEP, 0.),
                    _ => (WHEEL_STEP, 0.),
                };
                host.dispatch(Event::Scroll {
                    pos,
                    modifiers,
                    delta_x,
                    delta_y,
                });
                return None;
            }
            _ => return None,
        };
        if pressed {
            let count = detect_multiclick(last, input.time as u32, pos, button);
            let mut handled = host.dispatch(Event::PointerDown {
                pos,
                button,
                modifiers,
            });
            if count > 1 {
                handled |= host.dispatch(Event::MultiClick {
                    pos,
                    button,
                    modifiers,
                    count,
                });
            }
            if button == MouseButton::Right {
                host.dispatch(Event::ContextMenu { pos });
            }
            if !handled && button == MouseButton::Left && count == 1 && host.is_title_bar(pos) {
                return Some((input.root_x, input.root_y));
            }
        } else {
            host.dispatch(Event::PointerUp {
                pos,
                button,
                modifiers,
            });
        }
        None
    }

    /// Opens an X11 window, blocking until closed. Requires the X11 runtime and a display.
    pub fn run_window<W: Widget + 'static>(config: WindowConfig, widget: W) -> Result<(), String> {
        if config.width == 0
            || config.height == 0
            || config.width > u16::MAX.into()
            || config.height > u16::MAX.into()
        {
            return Err("Invalid X11 window dimensions".into());
        }
        let mut window = Window::open(&config)?;
        window.run(Host::new(config, widget)?)
    }
}
