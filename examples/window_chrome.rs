//! Custom title bar demo: `TitleBar`, window chrome and live title/colour setters.
//!
//! Live window: `cargo run --release --example window_chrome`.
//! Audited 2x PNG: `cargo run --example window_chrome -- --snapshot out.png [--light]
//! [--compact] [--left|--right] [--native|--circles|--glyphs] [--tint] [--selftest]
//! [--fine] [--maximized] [--scale 1.5]`.

use std::{env, process};

use rusty_gui::platform::headless::HeadlessHost;
use rusty_gui::prelude::*;

const WIDTH: u32 = 520;
const HEIGHT: u32 = 200;

/// A title bar above a small body that changes the window title and chrome.
struct Demo {
    bar: TitleBar,
    rename: Button,
    handle: WindowHandle,
    count: u32,
    body: Rect,
}

impl Demo {
    fn new(chrome: WindowChrome, handle: WindowHandle) -> Self {
        Self {
            bar: TitleBar::new("Symbiotes", chrome, handle.clone()),
            rename: Button::new("Rename window").with_variant(ButtonVariant::Primary),
            handle,
            count: 0,
            body: Rect::ZERO,
        }
    }
}

impl Widget for Demo {
    fn id(&self) -> WidgetId {
        self.bar.id()
    }
    fn measure(&self, c: Constraints, _: &UiContext<'_>) -> Size {
        c.constrain(Size::new(WIDTH as f32, HEIGHT as f32))
    }
    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        let band = self.bar.layout(r, ctx);
        let h = band.bounds.height;
        self.body = Rect::new(r.x, r.y + h, r.width, r.height - h);
        let size = self
            .rename
            .measure(Constraints::loose(self.body.size()), ctx);
        let at = Rect::new(
            self.body.x + ctx.theme.spacing.s6,
            self.body.y + ctx.theme.spacing.s6,
            size.width,
            size.height,
        );
        let button = self.rename.layout(at, ctx);
        LayoutNode::new(self.id(), "Demo", WidgetRole::Container, r)
            .with_children(vec![band, button])
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        self.bar.paint(c, ctx);
        self.rename.paint(c, ctx);
    }
    fn handle_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        let r = self
            .bar
            .handle_event(e, ctx)
            .merge(self.rename.handle_event(e, ctx));
        if self.rename.was_clicked() {
            self.count += 1;
            self.handle.set_title(format!("Symbiotes {}", self.count));
            self.bar.set_title(format!("Symbiotes {}", self.count));
        }
        r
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
    let mut chrome = WindowChrome::custom(if compact { 48. } else { 40. })
        .with_controls_style(if has("--native") {
            ControlsStyle::Native
        } else if has("--circles") {
            ControlsStyle::Circles
        } else {
            ControlsStyle::Glyphs
        })
        .with_controls_side(if has("--left") {
            ControlsSide::Left
        } else {
            ControlsSide::Right
        });
    if has("--fine") {
        chrome = chrome.with_fine_glyphs(true).with_desktop_habits(true);
    }
    if has("--tint") {
        chrome = chrome.with_title_bar_color(Some(theme.palette.accent));
    }
    let handle = WindowHandle::new();
    handle.set_maximized(has("--maximized"));
    let demo = Demo::new(chrome, handle.clone());
    if let Some(i) = args.iter().position(|a| a == "--snapshot") {
        let Some(path) = args.get(i + 1) else {
            eprintln!("Missing PNG path");
            process::exit(2)
        };
        let scale = args.iter().position(|a| a == "--scale");
        let scale = scale.and_then(|i| args.get(i + 1)?.parse().ok());
        let mut host = HeadlessHost::new(demo, theme, WIDTH, HEIGHT, scale.unwrap_or(2.), compact);
        host.padding = Insets::all(0.);
        let findings = host.audit();
        if !findings.is_empty() {
            eprintln!("{findings:#?}");
            process::exit(1);
        }
        if let Err(e) = host.render_to_png(path) {
            eprintln!("{e}");
            process::exit(1);
        }
    } else if let Err(e) = {
        if has("--selftest") {
            selftest(handle.clone(), chrome);
        }
        run_window(
            WindowConfig::desktop("Symbiotes", WIDTH, HEIGHT, theme)
                .with_chrome(chrome)
                .with_handle(handle),
            demo,
        )
    } {
        eprintln!("{e}");
        process::exit(1);
    }
}

/// Drives a live window from another thread: runtime chrome and title setters, frame readback,
/// and a close request. Prints what it observed; exits when the window closes.
fn selftest(handle: WindowHandle, chrome: WindowChrome) {
    std::thread::spawn(move || {
        let pause = || std::thread::sleep(std::time::Duration::from_millis(700));
        pause();
        handle.set_frame_capture(true);
        pause();
        match handle.last_frame() {
            Some(f) => println!(
                "frame {}x{} @{}x, pixel(2,2) = {:?}",
                f.width,
                f.height,
                f.scale_factor,
                handle.read_pixel(Point::new(2., 2.))
            ),
            None => println!("no frame captured"),
        }
        handle.set_title("Selftest title");
        handle.set_chrome(chrome.with_controls_side(ControlsSide::Left));
        pause();
        handle
            .set_chrome(WindowChrome::native().with_title_bar_color(Some(Color::rgb(30, 90, 160))));
        pause();
        handle.set_chrome(chrome.with_controls_style(ControlsStyle::Native));
        pause();
        println!("closing; title = {:?}", handle.title());
        handle.request_control(WindowControl::Close);
    });
}
