//! Script the real gallery through a native window. On macOS run
//! `RUSTY_GUI_FRAME_STATS=1 ./scripts/dev.sh preview frame_probe`.
//! Add `RUSTY_GUI_RENDERER=cpu` for the CoreGraphics fallback, `RUSTY_GUI_FRAME_PACING=view` or
//! `timer` for the clocks of older macOS versions, and `RUSTY_GUI_BACKGROUND=1` to leave the
//! keyboard with whatever app is in front.
//! The final four unchanged scenes should log `skip` and zero damage.
//! Pass width and height in points, e.g. `1515 876` or `1920 1080 --fullscreen`.
pub mod gallery;
use gallery::GalleryApp;
use rusty_gui::*;

struct Drive {
    app: GalleryApp,
    #[cfg(target_os = "macos")]
    fullscreen: bool,
    #[cfg(target_os = "macos")]
    warmup: Option<std::time::Instant>,
    frame: usize,
    button: Point,
    field: Point,
    editor: Point,
}

fn find(node: &LayoutNode, label: &str) -> Option<Point> {
    if node.label == label {
        Some(node.bounds.center())
    } else {
        node.children.iter().find_map(|child| find(child, label))
    }
}

impl Widget for Drive {
    fn id(&self) -> WidgetId {
        self.app.id()
    }
    fn measure(&self, constraints: Constraints, ctx: &UiContext<'_>) -> Size {
        self.app.measure(constraints, ctx)
    }
    fn layout(&mut self, bounds: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        // RequestRedraw works in a background window too, where AppKit
        // disarms the interaction timer on blur.
        #[cfg(target_os = "macos")]
        if self.button != Point::ZERO && self.warmup.is_some_and(|t| t.elapsed().as_secs() >= 1) {
            self.advance(ctx);
        }
        let root = self.app.layout(bounds, ctx);
        self.button = find(&root, "Save").unwrap_or_default();
        self.field = find(&root, "TextBox(Title)").unwrap_or_default();
        self.editor = find(&root, "TextEditor(Note)").unwrap_or_default();
        #[cfg(target_os = "macos")]
        {
            let fullscreen = self.fullscreen && self.warmup.is_none();
            self.warmup.get_or_insert_with(std::time::Instant::now);
            let done = self.frame >= 405;
            platform::macos::MacWindowExecutor::defer(move |host| {
                for id in host.ids() {
                    if fullscreen {
                        let _ = host.apply(id, WindowAction::SetFullscreen(true));
                    }
                    let action = if done {
                        WindowAction::Close
                    } else {
                        WindowAction::RequestRedraw
                    };
                    let _ = host.apply(id, action);
                }
            });
        }
        root
    }
    fn paint(&self, canvas: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        self.app.paint(canvas, ctx);
    }
    fn handle_event(&mut self, _event: &Event, _ctx: &UiContext<'_>) -> EventResponse {
        #[cfg(not(target_os = "macos"))]
        if matches!(_event, Event::Tick { .. }) && self.button != Point::ZERO {
            self.advance(_ctx);
        }
        EventResponse {
            request_tick: !cfg!(target_os = "macos") && self.frame < 405,
            needs_repaint: !cfg!(target_os = "macos"),
            ..EventResponse::IGNORED
        }
    }
}
impl Drive {
    fn advance(&mut self, ctx: &UiContext<'_>) {
        let n = self.frame;
        self.frame += 1;
        let mut send = |e| self.app.handle_event(&e, ctx);
        if n % 100 == 0 && n < 300 || matches!(n, 301 | 401) {
            eprintln!(
                "phase {}",
                ["hover", "animation", "typing", "scroll", "unchanged"][n / 100]
            );
        }
        if n == 300 {
            eprintln!("phase setup");
        }
        match n {
            0..=199 => {
                let cycle = if n < 100 { 1 } else { 6 };
                if n % cycle == 0 {
                    send(Event::PointerMove(if (n / cycle) % 2 == 0 {
                        self.button
                    } else {
                        Point::ZERO
                    }));
                }
                send(Event::Tick {
                    dt_ms: if n < 100 { 100. } else { 15. },
                });
            }
            200..=300 => {
                if n == 200 || n == 300 {
                    let pos = if n == 200 { self.field } else { self.editor };
                    let button = MouseButton::Left;
                    let modifiers = Modifiers::default();
                    send(Event::PointerDown {
                        pos,
                        button,
                        modifiers,
                    });
                    send(Event::PointerUp {
                        pos,
                        button,
                        modifiers,
                    });
                }
                if n == 300 {
                    // The whole gallery fits at larger sizes. Scroll its editor instead.
                    send(Event::TextInput("Coastal survey observations\n".repeat(40)));
                } else {
                    send(Event::TextInput("a".into()));
                }
            }
            301..=400 => {
                send(Event::Scroll {
                    pos: self.editor,
                    delta_x: 0.,
                    delta_y: if (n - 1) % 20 < 10 { -4. } else { 4. },
                    modifiers: Modifiers::default(),
                });
            }
            _ => {}
        }
    }
}

fn main() -> Result<(), String> {
    let app = GalleryApp::new("controls", ThemeMode::Dark);
    let mut args = std::env::args().skip(1);
    let width = args.next().and_then(|s| s.parse().ok()).unwrap_or(1515);
    let height = args.next().and_then(|s| s.parse().ok()).unwrap_or(876);
    let config = WindowConfig::desktop(
        "Gallery frame probe",
        width,
        height,
        app.active_theme.clone(),
    );
    run_window(
        config,
        Drive {
            app,
            #[cfg(target_os = "macos")]
            fullscreen: args.any(|s| s == "--fullscreen"),
            #[cfg(target_os = "macos")]
            warmup: None,
            frame: 0,
            button: Point::ZERO,
            field: Point::ZERO,
            editor: Point::ZERO,
        },
    )
}
