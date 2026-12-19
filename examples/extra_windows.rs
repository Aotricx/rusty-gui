//! Extra windows: a transparent click-through overlay panel (the desktop symbiote's shelf and
//! the idle screen use this) beside a second, normal "mini" window.
//!
//! Live: `cargo run --release --example extra_windows` opens the main window, the mini
//! window and the overlay panel in one event loop (macOS). `--selftest` drives and inspects
//! them from another thread, then closes everything.
//! Audited 2x PNGs: `cargo run --example extra_windows -- --snapshot out.png [--light]
//! [--compact] [--panel]` renders the mini window, or with `--panel` the overlay on a checker.

use std::{env, process};

use rusty_gui::platform::headless::HeadlessHost;
use rusty_gui::prelude::*;

const MINI: (u32, u32) = (320, 180);
const PANEL: (u32, u32) = (360, 120);

/// The mini window: a heading and a primary action.
struct Mini {
    title: Text,
    open: Button,
}

impl Mini {
    fn new() -> Self {
        Self {
            title: Text::new("Mini window").weight(FontWeight::Bold),
            open: Button::new("Open assistant").with_variant(ButtonVariant::Primary),
        }
    }
}

impl Widget for Mini {
    fn id(&self) -> WidgetId {
        self.open.id()
    }
    fn measure(&self, c: Constraints, _: &UiContext<'_>) -> Size {
        c.constrain(Size::new(MINI.0 as f32, MINI.1 as f32))
    }
    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        let gap = ctx.theme.spacing.s3;
        let title_size = self.title.measure(Constraints::loose(r.size()), ctx);
        let title = self
            .title
            .layout(Rect::new(r.x, r.y, r.width, title_size.height), ctx);
        let button_size = self.open.measure(Constraints::loose(r.size()), ctx);
        let button = self.open.layout(
            Rect::new(
                r.x,
                r.y + title_size.height + gap,
                button_size.width,
                button_size.height,
            ),
            ctx,
        );
        LayoutNode::new(self.id(), "Mini", WidgetRole::Container, r)
            .with_children(vec![title, button])
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        self.title.paint(c, ctx);
        self.open.paint(c, ctx);
    }
    fn handle_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        self.title
            .handle_event(e, ctx)
            .merge(self.open.handle_event(e, ctx))
    }
}

/// The overlay: an opaque rounded shelf in the middle of an otherwise transparent window.
struct Shelf;

impl Shelf {
    fn deck(bounds: Rect, ctx: &UiContext<'_>) -> Rect {
        let inset = ctx.theme.spacing.s8;
        Rect::new(
            bounds.x + inset,
            bounds.y + bounds.height * 0.5,
            bounds.width - inset * 2.,
            ctx.theme.spacing.s6,
        )
    }
}

impl Widget for Shelf {
    fn id(&self) -> WidgetId {
        WidgetId::from_raw(0x5e1f)
    }
    fn measure(&self, c: Constraints, _: &UiContext<'_>) -> Size {
        c.constrain(Size::new(PANEL.0 as f32, PANEL.1 as f32))
    }
    fn layout(&mut self, r: Rect, _: &UiContext<'_>) -> LayoutNode {
        LayoutNode::new(self.id(), "Shelf", WidgetRole::Container, r)
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let deck = Self::deck(Rect::new(0., 0., PANEL.0 as f32, PANEL.1 as f32), ctx);
        let radius = ctx.theme.radii.md;
        c.fill_rounded_rect(
            deck,
            CornerRadii::all(radius),
            ctx.theme.palette.surface_raised,
        );
        c.stroke_rounded_rect(
            deck,
            CornerRadii::all(radius),
            1.,
            ctx.theme.palette.border_strong,
        );
    }
    fn handle_event(&mut self, _: &Event, _: &UiContext<'_>) -> EventResponse {
        EventResponse::default()
    }
}

fn main() {
    let args: Vec<String> = env::args().collect();
    let has = |flag: &str| args.iter().any(|a| a == flag);
    let theme = if has("--light") {
        Theme::default_light()
    } else {
        Theme::default_dark()
    };
    let compact = has("--compact");
    if let Some(i) = args.iter().position(|a| a == "--snapshot") {
        let Some(path) = args.get(i + 1) else {
            eprintln!("Missing PNG path");
            process::exit(2)
        };
        let result = if has("--panel") {
            snapshot_panel(path, theme, compact)
        } else {
            let mut host = HeadlessHost::new(Mini::new(), theme, MINI.0, MINI.1, 2., compact);
            let findings = host.audit();
            if !findings.is_empty() {
                eprintln!("{findings:#?}");
                process::exit(1);
            }
            host.render_to_png(path).map(|_| ())
        };
        if let Err(e) = result {
            eprintln!("{e}");
            process::exit(1);
        }
        return;
    }
    live(theme, compact, has("--selftest"));
}

/// Renders the overlay's transparent window over a checkerboard so the see-through area shows.
fn snapshot_panel(path: &str, theme: Theme, compact: bool) -> std::io::Result<()> {
    let mut frame = Pixmap::new(PANEL.0, PANEL.1, 2.);
    let ctx = UiContext {
        theme: &theme,
        focused: None,
        scale_factor: 2.,
        compact,
        focus_visible: false,
    };
    // A panel window is cleared to transparent, not to the theme background.
    Shelf.paint(&mut frame.canvas(), &ctx);
    let tile = 16 * frame.width / (PANEL.0 * 2);
    for y in 0..frame.height {
        for x in 0..frame.width {
            let i = ((y * frame.width + x) * 4) as usize;
            let a = u32::from(frame.data[i + 3]);
            let shade: u32 = if ((x / tile) + (y / tile)) % 2 == 0 {
                70
            } else {
                110
            };
            for k in 0..3 {
                let c = u32::from(frame.data[i + k]);
                frame.data[i + k] = ((c * a + shade * (255 - a)) / 255) as u8;
            }
            frame.data[i + 3] = 255;
        }
    }
    rusty_gui::png::write_png(path, &frame)
}

#[cfg(not(target_os = "macos"))]
fn live(_: Theme, _: bool, _: bool) {
    eprintln!("The multi-window live demo runs on macOS; use --snapshot elsewhere.");
    process::exit(2);
}

#[cfg(target_os = "macos")]
fn live(theme: Theme, compact: bool, selftest: bool) {
    use rusty_gui::platform::macos::{WindowContent, run_windows};
    use rusty_gui::window::{PanelStyle, WindowKind, WindowSettings};
    let mut main = WindowSettings::from(WindowConfig::desktop("Main", 420, 240, theme.clone()));
    main.compact = compact;
    let mut mini =
        WindowSettings::from(WindowConfig::desktop("Mini", MINI.0, MINI.1, theme.clone()));
    mini.position = Some(Point::new(560., 140.));
    mini.compact = compact;
    let mut panel = WindowSettings::from(WindowConfig::desktop("Overlay", PANEL.0, PANEL.1, theme));
    panel.kind = WindowKind::Panel(PanelStyle::overlay());
    panel.position = Some(Point::new(120., 420.));
    if selftest {
        std::thread::spawn(selftest_thread);
    }
    let result = run_windows([
        (main, WindowContent::Widget(Box::new(Mini::new()))),
        (mini, WindowContent::Widget(Box::new(Mini::new()))),
        (panel, WindowContent::Widget(Box::new(Shelf))),
    ]);
    if let Err(e) = result {
        eprintln!("{e}");
        process::exit(1);
    }
}

/// Inspects the three live windows from another thread, then closes them (and so the app).
#[cfg(target_os = "macos")]
fn selftest_thread() {
    use rusty_gui::platform::capture::{CaptureTarget, ScreenSource, SystemScreen};
    use rusty_gui::platform::macos::MacWindowExecutor;
    use rusty_gui::window::WindowCommandExecutor;
    use std::sync::mpsc;
    use std::time::Duration;

    let pause = || std::thread::sleep(Duration::from_millis(900));
    pause();
    let (tx, rx) = mpsc::channel();
    MacWindowExecutor::defer(move |exec| {
        let _ = tx.send(exec.ids());
    });
    let ids = rx.recv_timeout(Duration::from_secs(5)).unwrap_or_default();
    println!("windows: {}", ids.len());
    let screen = SystemScreen;
    let pid = std::process::id();
    let listed = screen.windows().unwrap_or_default();
    let ours: Vec<_> = listed.iter().filter(|w| w.owner_pid == pid).collect();
    for w in &ours {
        println!(
            "  window {} layer {} bounds {:?} on_screen {}",
            w.id, w.layer, w.bounds, w.on_screen
        );
    }
    let floating = ours.iter().find(|w| w.layer == 3);
    println!("floating panel found: {}", floating.is_some());
    if let Some(panel) = floating {
        match screen.capture(&CaptureTarget::Window(panel.id)) {
            Ok(p) => {
                let at = |x: u32, y: u32| p.data[((y * p.width + x) * 4 + 3) as usize];
                let (cx, cy) = (p.width / 2, p.height / 2 + p.height / 8);
                println!(
                    "panel pixels {}x{}: corner alpha {}, deck alpha {}",
                    p.width,
                    p.height,
                    at(2, 2),
                    at(cx, cy)
                );
                if let Err(e) = rusty_gui::png::write_png(
                    ".private/evidence/extra-windows-panel-capture.png",
                    &p,
                ) {
                    eprintln!("could not write evidence: {e}");
                }
            }
            Err(e) => println!("panel capture failed: {e:?}"),
        }
    }
    println!(
        "panel click-through before: {}",
        appkit::panel_ignores_mouse()
    );
    MacWindowExecutor::defer(|exec| {
        let Some(&panel) = exec.ids().last() else {
            return;
        };
        let _ = exec.apply(
            panel,
            rusty_gui::window::WindowAction::SetClickThrough(false),
        );
        let _ = exec.apply(
            panel,
            rusty_gui::window::WindowAction::MoveTo(Point::new(200., 500.)),
        );
    });
    pause();
    println!(
        "panel click-through after: {}",
        appkit::panel_ignores_mouse()
    );
    let moved = screen
        .windows()
        .unwrap_or_default()
        .into_iter()
        .find(|w| w.owner_pid == pid && w.layer == 3);
    println!("panel moved to: {:?}", moved.map(|w| w.bounds));
    MacWindowExecutor::defer(|exec| {
        for id in exec.ids() {
            let _ = exec.apply(id, rusty_gui::window::WindowAction::Close);
        }
    });
}

/// Minimal AppKit reads for the self-test: the app's last window is the panel.
#[cfg(target_os = "macos")]
mod appkit {
    use std::ffi::{CString, c_char, c_void};
    use std::sync::mpsc;
    use std::time::Duration;
    #[link(name = "objc")]
    unsafe extern "C" {
        fn objc_getClass(name: *const c_char) -> *mut c_void;
        fn sel_registerName(name: *const c_char) -> *mut c_void;
        fn objc_msgSend();
    }
    #[link(name = "AppKit", kind = "framework")]
    unsafe extern "C" {}
    fn sel(name: &str) -> *mut c_void {
        let c = CString::new(name).unwrap_or_default();
        unsafe { sel_registerName(c.as_ptr()) }
    }
    /// Reads `ignoresMouseEvents` of the app's panel window on the main thread.
    pub fn panel_ignores_mouse() -> bool {
        let (tx, rx) = mpsc::channel();
        rusty_gui::platform::macos::MacWindowExecutor::defer(move |_| {
            let value = unsafe {
                let send_id: unsafe extern "C" fn(*mut c_void, *mut c_void) -> *mut c_void =
                    std::mem::transmute(objc_msgSend as *const c_void);
                let send_at: unsafe extern "C" fn(*mut c_void, *mut c_void, usize) -> *mut c_void =
                    std::mem::transmute(objc_msgSend as *const c_void);
                let send_count: unsafe extern "C" fn(*mut c_void, *mut c_void) -> usize =
                    std::mem::transmute(objc_msgSend as *const c_void);
                let send_bool: unsafe extern "C" fn(*mut c_void, *mut c_void) -> bool =
                    std::mem::transmute(objc_msgSend as *const c_void);
                let app = send_id(
                    objc_getClass(c"NSApplication".as_ptr()),
                    sel("sharedApplication"),
                );
                let windows = send_id(app, sel("windows"));
                let count = send_count(windows, sel("count"));
                let mut found = false;
                for i in 0..count {
                    let window = send_at(windows, sel("objectAtIndex:"), i);
                    if send_bool(window, sel("isFloatingPanel")) {
                        found = send_bool(window, sel("ignoresMouseEvents"));
                    }
                }
                found
            };
            let _ = tx.send(value);
        });
        rx.recv_timeout(Duration::from_secs(5)).unwrap_or(false)
    }
}
