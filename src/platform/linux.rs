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
        Canvas, Event, Insets, Rect, Size, UiContext, Widget, WidgetId, WindowConfig,
        platform::{HostInput, motion::MotionPreference},
        renderer::{DamagePresenter, PhysicalSize, PixelRect, rgba_to_bgra_rects},
        scene::SceneBuilder,
    };
    use std::time::Instant;

    pub(in crate::platform) const FRAME_MS: u32 = 16;
    pub(in crate::platform) const WHEEL_STEP: f32 = 40.;

    pub(in crate::platform) struct Host {
        widget: Box<dyn Widget>,
        config: WindowConfig,
        preference: MotionPreference,
        focus: Option<WidgetId>,
        pub(in crate::platform) input: HostInput,
        pub(in crate::platform) last_tick: Option<Instant>,
        pub(in crate::platform) dirty: bool,
        /// Scene-diffing CPU renderer: only damaged tiles are re-rasterized.
        presenter: DamagePresenter,
        bgra: Vec<u8>,
        /// Physical rectangles changed by the most recent [`Host::render`].
        rects: Vec<PixelRect>,
    }

    fn surface(width: u32, height: u32) -> Result<DamagePresenter, String> {
        DamagePresenter::new(PhysicalSize::new(width, height), 1.).map_err(|e| e.to_string())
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
            mut config: WindowConfig,
            widget: impl Widget + 'static,
            system_reduced: bool,
        ) -> Result<Self, String> {
            let preference = MotionPreference::new(&config.theme);
            preference.apply(&mut config.theme, system_reduced);
            let presenter = surface(config.width, config.height)?;
            let mut host = Self {
                focus: Some(widget.id()),
                widget: Box::new(widget),
                config,
                preference,
                presenter,
                bgra: Vec::new(),
                rects: Vec::new(),
                input: HostInput::default(),
                last_tick: None,
                dirty: true,
            };
            host.dispatch(Event::Resize(host.size()));
            Ok(host)
        }

        pub(in crate::platform) fn update_motion(&mut self, reduced: bool) {
            if self.preference.apply(&mut self.config.theme, reduced) {
                self.dirty = true;
                self.dispatch(Event::Tick { dt_ms: 0. });
            }
        }

        fn size(&self) -> Size {
            let size = self.presenter.surface().physical_size();
            Size::new(size.width as f32, size.height as f32)
        }

        /// Physical rectangles changed by the most recent [`Host::render`]. Empty means the
        /// frame is identical to the previous one and nothing needs presenting.
        pub(in crate::platform) fn damage_rects(&self) -> &[PixelRect] {
            &self.rects
        }

        pub(in crate::platform) fn resize(&mut self, w: u32, h: u32) -> Result<(), String> {
            let current = self.presenter.surface().physical_size();
            if w > 0 && h > 0 && (w, h) != (current.width, current.height) {
                self.presenter = surface(w, h)?;
                self.dirty = true;
                self.dispatch(Event::Resize(self.size()));
            }
            Ok(())
        }

        pub(in crate::platform) fn dispatch(&mut self, event: Event) -> bool {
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

        pub(in crate::platform) fn tick(&mut self) {
            if let Some(last) = self.last_tick {
                let now = Instant::now();
                let dt_ms = now.duration_since(last).as_secs_f32() * 1000.;
                self.last_tick = Some(now);
                self.dispatch(Event::Tick { dt_ms });
            }
        }

        /// Lays out the widget tree for the Windows UI Automation provider, returning the root
        /// node and the focused widget (`None` while the window is inactive).
        #[cfg(target_os = "windows")]
        pub(in crate::platform) fn accessibility_layout(
            &mut self,
        ) -> (crate::LayoutNode, Option<WidgetId>) {
            let ctx = context(&self.config, self.focus, self.input.focus_visible);
            let size = self.presenter.surface().physical_size();
            let bounds = Rect::new(0., 0., size.width as f32, size.height as f32);
            let root = self
                .widget
                .layout(bounds.inset(Insets::all(ctx.theme.spacing.s6)), &ctx);
            (root, self.focus.filter(|_| !self.input.blurred))
        }

        /// Performs an assistive-technology action exactly like the equivalent input.
        #[cfg(target_os = "windows")]
        pub(in crate::platform) fn perform_accessibility_action(
            &mut self,
            target: WidgetId,
            action: &crate::AccessAction,
            center: crate::Point,
        ) {
            let ctx = context(&self.config, self.focus, self.input.focus_visible);
            let (response, focus) =
                self.input
                    .perform_action(self.widget.as_mut(), target, action, center, ctx);
            self.dirty |= response.needs_repaint || self.focus != focus;
            self.focus = focus;
            if self.input.armed {
                self.last_tick.get_or_insert_with(Instant::now);
            } else {
                self.last_tick = None;
            }
        }

        /// Lays out, records the widget as a scene, re-renders only the damaged tiles and
        /// converts only the damaged rectangles to BGRA. See [`Host::damage_rects`].
        pub(in crate::platform) fn render(&mut self) -> Result<(), String> {
            let size = self.presenter.surface().physical_size();
            let ctx = context(&self.config, self.focus, self.input.focus_visible);
            let bounds = Rect::new(0., 0., size.width as f32, size.height as f32);
            self.widget
                .layout(bounds.inset(Insets::all(ctx.theme.spacing.s6)), &ctx);
            let mut recorder = SceneBuilder::with_background(ctx.theme.palette.bg);
            {
                let mut canvas = Canvas::record(&mut recorder, bounds.width, bounds.height);
                self.widget.paint(&mut canvas, &ctx);
            }
            let scene = recorder.finish();
            let frame = self.presenter.render(&scene).map_err(|e| e.to_string())?;
            let pixmap = &self.presenter.surface().pixmap;
            if self.bgra.len() != pixmap.data.len() {
                self.bgra.resize(pixmap.data.len(), 0);
                self.rects = vec![PixelRect {
                    x: 0,
                    y: 0,
                    width: size.width,
                    height: size.height,
                }];
            } else {
                self.rects = frame.rects;
            }
            rgba_to_bgra_rects(&pixmap.data, &mut self.bgra, size.width, &self.rects);
            self.dirty = false;
            Ok(())
        }

        /// BGRA pixels of the whole surface (valid after [`Host::render`]).
        pub(in crate::platform) fn pixels(&mut self) -> (u32, u32, &mut [u8]) {
            let size = self.presenter.surface().physical_size();
            (size.width, size.height, &mut self.bgra)
        }

        /// Renders and returns the full BGRA surface.
        #[cfg(test)]
        pub(in crate::platform) fn paint(&mut self) -> Result<(u32, u32, &mut [u8]), String> {
            self.render()?;
            Ok(self.pixels())
        }
    }

    // --- AT-SPI hook (Linux only; kept apart from the rendering code above) ---------------
    #[cfg(target_os = "linux")]
    impl Host {
        /// Window title, used to name the accessibility application.
        pub(in crate::platform) fn a11y_title(&self) -> String {
            self.config.title.clone()
        }

        /// Services the AT-SPI adapter: applies queued assistive-technology actions, then
        /// republishes the semantic tree when the UI changed. An error means the bus is gone
        /// and the adapter should be dropped.
        pub(in crate::platform) fn sync_accessibility(
            &mut self,
            adapter: &mut crate::platform::atspi::AtspiAdapter,
        ) -> Result<(), crate::platform::dbus::Error> {
            let actions = adapter.pump()?;
            let acted = !actions.is_empty();
            if acted {
                let layout = self.accessibility_layout();
                let tree = crate::AccessibilityTree::from_layout(&layout, self.focus);
                for (target, action) in actions {
                    let center = tree
                        .find(target)
                        .map_or_else(|| layout.bounds.center(), |n| n.bounds.center());
                    let ctx = context(&self.config, self.focus, self.input.focus_visible);
                    let (resp, focus) = self.input.perform_action(
                        self.widget.as_mut(),
                        target,
                        &action,
                        center,
                        ctx,
                    );
                    self.dirty |= resp.needs_repaint || self.focus != focus;
                    self.focus = focus;
                    if self.input.armed {
                        self.last_tick.get_or_insert_with(Instant::now);
                    } else {
                        self.last_tick = None;
                    }
                }
            }
            if self.dirty {
                let layout = self.accessibility_layout();
                adapter.update(&layout, self.focus)?;
            }
            Ok(())
        }

        fn accessibility_layout(&mut self) -> crate::LayoutNode {
            let size = self.presenter.surface().physical_size();
            let ctx = context(&self.config, self.focus, self.input.focus_visible);
            let bounds = Rect::new(0., 0., size.width as f32, size.height as f32);
            self.widget
                .layout(bounds.inset(Insets::all(ctx.theme.spacing.s6)), &ctx)
        }
    }

    #[test]
    fn native_host_tracks_focus_capture_and_frame_requests() -> Result<(), String> {
        use crate::{Key, MouseButton, Point, TextBox, Theme, audit_tree};

        for theme in [Theme::default_dark(), Theme::default_light()] {
            for compact in [false, true] {
                let mut config = WindowConfig::desktop("Example", 320, 120, theme.clone());
                config.compact = compact;
                let field = TextBox::new().with_label("Project name");
                let id = field.id();
                let mut host = Host::new(config, field, false)?;
                assert_eq!(host.focus, Some(id));
                assert!(!host.input.focus_visible);
                let ctx = context(&host.config, host.focus, false);
                let viewport = Rect::new(0., 0., 320., 120.);
                let node = host
                    .widget
                    .layout(viewport.inset(Insets::all(theme.spacing.s6)), &ctx);
                assert!(audit_tree(&node, viewport, compact).is_empty());
                assert_eq!(host.paint()?.2.len(), 320 * 120 * 4);
                // An unchanged frame reports no damage.
                host.render()?;
                assert!(host.damage_rects().is_empty());
                assert!(!host.dirty);
                host.dispatch(Event::KeyDown {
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
                assert_eq!(host.paint()?.2.len(), 400 * 150 * 4);
            }
        }
        Ok(())
    }
}

#[cfg(not(target_os = "windows"))]
use crate::{Key, Modifiers, MouseButton, Point};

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
        detect_multiclick, translate_keysym, translate_modifiers,
    };
    use crate::{
        Event, Key, MouseButton, Point, Widget, WindowConfig,
        input::{CursorIcon, committed_text},
        renderer::PixelRect,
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
    struct Expose {
        header: Header,
        x: i32,
        y: i32,
        width: i32,
        height: i32,
        count: i32,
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
    struct Property {
        header: Header,
        atom: Xid,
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
        header: Header,
        input: Input,
        expose: Expose,
        configure: Configure,
        client: Client,
        property: Property,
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
        XGetSelectionOwner(Handle,Xid) -> Xid;
        XGrabServer(Handle) -> i32;
        XUngrabServer(Handle) -> i32;
        XGetWindowProperty(Handle,Xid,Xid,c_long,c_long,i32,Xid,*mut Xid,*mut i32,*mut c_ulong,*mut c_ulong,*mut *mut u8) -> i32;
        XFree(Handle) -> i32;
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
        settings_selection: Xid,
        settings_property: Xid,
        manager_atom: Xid,
        manager: Xid,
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
                let selection =
                    CString::new(format!("_XSETTINGS_S{screen}")).map_err(|e| e.to_string())?;
                let mut window = Self {
                    display,
                    id: 0,
                    gc: null_mut(),
                    visual: (x.XDefaultVisual)(display, screen),
                    depth: (x.XDefaultDepth)(display, screen) as u32,
                    protocols: (x.XInternAtom)(display, c"WM_PROTOCOLS".as_ptr(), 0),
                    delete: (x.XInternAtom)(display, c"WM_DELETE_WINDOW".as_ptr(), 0),
                    settings_selection: (x.XInternAtom)(display, selection.as_ptr(), 0),
                    settings_property: (x.XInternAtom)(display, c"_XSETTINGS_SETTINGS".as_ptr(), 0),
                    manager_atom: (x.XInternAtom)(display, c"MANAGER".as_ptr(), 0),
                    manager: 0,
                    x,
                };
                let x = &window.x;
                let root = (x.XRootWindow)(display, screen);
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
                // ICCCM manager-selection announcements go to the root.
                (x.XSelectInput)(display, root, 1 << 17);
                window.gc = (x.XCreateGC)(display, id, 0, null_mut());
                if window.gc.is_null() {
                    return Err("Could not create X11 graphics context".into());
                }
                (x.XMapWindow)(display, id);
                Ok(window)
            }
        }

        fn reduced_motion(&mut self) -> bool {
            let x = &self.x;
            let d = self.display;
            let (mut actual, mut format, mut len, mut remaining, mut data) =
                (0, 0, 0, 0, null_mut());
            // SAFETY: keep the owner alive across subscription and bounded
            // property read. Release the server before parsing or dispatching.
            unsafe {
                (x.XGrabServer)(d);
                let owner = (x.XGetSelectionOwner)(d, self.settings_selection);
                if owner == 0 || owner == self.id {
                    self.manager = 0;
                    (x.XUngrabServer)(d);
                    (x.XFlush)(d);
                    return false;
                }
                if owner != self.manager {
                    (x.XSelectInput)(d, owner, (1 << 17) | (1 << 22)); // structure and property changes
                    self.manager = owner;
                }
                // XGetWindowProperty counts 32-bit units. Limit input to 256 KiB.
                let property = self.settings_property;
                let status = (x.XGetWindowProperty)(
                    d,
                    owner,
                    property,
                    0,
                    65536,
                    0,
                    property,
                    &mut actual,
                    &mut format,
                    &mut len,
                    &mut remaining,
                    &mut data,
                );
                (x.XUngrabServer)(d);
                (x.XFlush)(d);
                if data.is_null() {
                    return false;
                }
                let reduced = status == 0
                    && actual == property
                    && format == 8
                    && remaining == 0
                    && len <= 262144
                    && crate::platform::motion::xsettings_reduced(std::slice::from_raw_parts(
                        data,
                        len as usize,
                    ))
                    .unwrap_or(false);
                (x.XFree)(data.cast());
                reduced
            }
        }

        fn present(&self, host: &mut Host, exposed: &[Expose]) -> Result<(), String> {
            let mut rects = Vec::new();
            if host.dirty {
                host.render()?;
                rects.extend_from_slice(host.damage_rects());
            }
            // Exposure loses server pixels, never our backing store. Clamp
            // after processing the batch, which may also contain a resize.
            let (w, h, pixels) = host.pixels();
            for e in exposed {
                let x = e.x.max(0) as u32;
                let y = e.y.max(0) as u32;
                let right = (e.x.saturating_add(e.width).max(0) as u32).min(w);
                let bottom = (e.y.saturating_add(e.height).max(0) as u32).min(h);
                if x < right
                    && y < bottom
                    && !rects.iter().any(|r| {
                        r.x <= x && r.y <= y && r.x + r.width >= right && r.y + r.height >= bottom
                    })
                {
                    rects.push(PixelRect {
                        x,
                        y,
                        width: right - x,
                        height: bottom - y,
                    });
                }
            }
            if rects.is_empty() {
                return Ok(());
            }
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
                // Send only the damaged sub-rectangles of the full-size source image.
                for r in &rects {
                    (self.x.XPutImage)(
                        self.display,
                        self.id,
                        self.gc,
                        image,
                        r.x as i32,
                        r.y as i32,
                        r.x as i32,
                        r.y as i32,
                        r.width,
                        r.height,
                    );
                }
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
            let modifiers = translate_modifiers(input.state);
            if input.header.kind == KEY_RELEASE {
                host.dispatch(Event::KeyUp { key, modifiers });
            } else if !host.dispatch(Event::KeyDown { key, modifiers }) {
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
            let mut fds = [
                PollFd {
                    fd: unsafe { (self.x.XConnectionNumber)(self.display) },
                    events: 1, // POLLIN
                    revents: 0,
                },
                // AT-SPI bus socket; a negative fd is ignored by poll().
                PollFd {
                    fd: -1,
                    events: 0,
                    revents: 0,
                },
            ];
            let mut a11y = crate::platform::atspi::AtspiAdapter::connect(&host.a11y_title());
            'running: loop {
                let mut exposed = Vec::new();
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
                            EXPOSE if event.header.window == self.id => exposed.push(event.expose),
                            CONFIGURE if event.header.window == self.id => {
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
                                host.dispatch(Event::PointerMove(Point::new(
                                    event.input.x as f32,
                                    event.input.y as f32,
                                )));
                            }
                            BUTTON_PRESS | BUTTON_RELEASE => {
                                button(&mut host, event.input, &mut last)
                            }
                            KEY_PRESS | KEY_RELEASE => self.key(&mut host, event.input),
                            CLIENT_MESSAGE
                                if event.client.message_type == self.protocols
                                    && event.client.format == 32
                                    && event.client.data[0] as Xid == self.delete =>
                            {
                                break 'running;
                            }
                            CLIENT_MESSAGE
                                if event.client.message_type == self.manager_atom
                                    && event.client.format == 32
                                    && event.client.data[1] as Xid == self.settings_selection =>
                            {
                                host.update_motion(self.reduced_motion());
                            }
                            PROPERTY_NOTIFY | DESTROY
                                if event.header.window == self.manager
                                    && (event.kind == DESTROY
                                        || event.property.atom == self.settings_property) =>
                            {
                                host.update_motion(self.reduced_motion());
                            }
                            DESTROY if event.header.window == self.id => {
                                self.id = 0;
                                break 'running;
                            }
                            _ => {}
                        }
                    }
                }
                if host.last_tick.is_some_and(|t| t.elapsed() >= FRAME) {
                    host.tick();
                }
                if cursor != host.input.cursor {
                    cursor = host.input.cursor;
                    self.cursor(cursor);
                }
                if let Some(adapter) = a11y.as_mut() {
                    if host.sync_accessibility(adapter).is_err() {
                        a11y = None;
                    }
                }
                if host.dirty || !exposed.is_empty() {
                    self.present(&mut host, &exposed)?;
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
                let (a11y_fd, a11y_events) = a11y.as_ref().map_or((-1, 0), |a| {
                    (a.raw_fd(), if a.wants_write() { 1 | 4 } else { 1 })
                });
                fds[1].fd = a11y_fd;
                fds[1].events = a11y_events;
                if unsafe { poll(fds.as_mut_ptr().cast::<c_void>(), 2, timeout) } < 0 {
                    let error = std::io::Error::last_os_error();
                    if error.kind() != std::io::ErrorKind::Interrupted {
                        return Err(format!("X11 poll: {error}"));
                    }
                }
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
    const PROPERTY_NOTIFY: i32 = 28;
    const CLIENT_MESSAGE: i32 = 33;
    const FRAME: Duration = Duration::from_millis(FRAME_MS as u64);

    fn button(host: &mut Host, input: Input, last: &mut Option<(u32, Point, MouseButton, u8)>) {
        let pos = Point::new(input.x as f32, input.y as f32);
        let modifiers = translate_modifiers(input.state);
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
                return;
            }
            _ => return,
        };
        if pressed {
            let count = detect_multiclick(last, input.time as u32, pos, button);
            host.dispatch(Event::PointerDown {
                pos,
                button,
                modifiers,
            });
            if count > 1 {
                host.dispatch(Event::MultiClick {
                    pos,
                    button,
                    modifiers,
                    count,
                });
            }
            if button == MouseButton::Right {
                host.dispatch(Event::ContextMenu { pos });
            }
        } else {
            host.dispatch(Event::PointerUp {
                pos,
                button,
                modifiers,
            });
        }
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
        let reduced = window.reduced_motion();
        window.run(Host::new(config, widget, reduced)?)
    }
}
