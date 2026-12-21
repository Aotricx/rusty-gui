//! Script the real gallery through a native window. On macOS run
//! `RUSTY_GUI_FRAME_STATS=1 ./scripts/dev.sh preview frame_probe`.
//! Add `RUSTY_GUI_RENDERER=cpu` for the CoreGraphics fallback.
//! The final four unchanged scenes should log `skip` and zero damage.
//! Tick deltas are synthetic so each caret sample changes visible pixels.
pub mod gallery;
use gallery::GalleryApp;
use rusty_gui::*;

struct Drive {
    app: GalleryApp,
    frame: usize,
    button: Point,
    field: Point,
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
        if self.button != Point::ZERO {
            self.advance(ctx);
        }
        let root = self.app.layout(bounds, ctx);
        self.button = find(&root, "Save").unwrap_or_default();
        self.field = find(&root, "TextBox(Title)").unwrap_or_default();
        root
    }
    fn paint(&self, canvas: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        self.app.paint(canvas, ctx);
        #[cfg(target_os = "macos")]
        {
            let done = self.frame >= 124;
            platform::macos::MacWindowExecutor::defer(move |host| {
                for id in host.ids() {
                    let action = if done {
                        WindowAction::Close
                    } else {
                        WindowAction::RequestRedraw
                    };
                    let _ = host.apply(id, action);
                }
            });
        }
    }
    fn handle_event(&mut self, _event: &Event, _ctx: &UiContext<'_>) -> EventResponse {
        #[cfg(not(target_os = "macos"))]
        if matches!(_event, Event::Tick { .. }) && self.button != Point::ZERO {
            self.advance(_ctx);
        }
        EventResponse {
            request_tick: !cfg!(target_os = "macos") && self.frame < 124,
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
        match n {
            0..=39 => {
                if n == 0 {
                    eprintln!("phase hover");
                }
                send(Event::PointerMove(if n % 2 == 0 {
                    self.button
                } else {
                    Point::ZERO
                }));
                send(Event::Tick { dt_ms: 100. });
            }
            40..=79 => {
                if n == 40 {
                    eprintln!("phase caret");
                    let pos = self.field;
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
                send(Event::Tick { dt_ms: 530. });
            }
            80..=119 => {
                if n == 80 {
                    eprintln!("phase scroll");
                }
                send(Event::Scroll {
                    pos: self.button,
                    delta_x: 0.,
                    delta_y: if n % 20 < 10 { 4. } else { -4. },
                    modifiers: Modifiers::default(),
                });
            }
            120 => eprintln!("phase unchanged"),
            _ => {}
        }
    }
}

fn main() -> Result<(), String> {
    let app = GalleryApp::new("controls", ThemeMode::Dark);
    let config = WindowConfig::desktop("Gallery frame probe", 1200, 720, app.active_theme.clone());
    run_window(
        config,
        Drive {
            app,
            frame: 0,
            button: Point::ZERO,
            field: Point::ZERO,
        },
    )
}
