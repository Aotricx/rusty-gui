//! Cross-thread wake demo. Opens a native window while a worker thread posts user events
//! through a `WindowHandle`. Pass `--smoke` to print `WAKE_OK` and exit once the final event
//! arrives on the UI thread, proving the native wake path works.
use rusty_gui::prelude::*;

struct Counter {
    id: WidgetId,
    bounds: Rect,
    events: usize,
    smoke: bool,
}

impl Widget for Counter {
    fn id(&self) -> WidgetId {
        self.id
    }
    fn measure(&self, c: Constraints, _: &UiContext<'_>) -> Size {
        c.constrain(Size::new(c.max_width, 48.0))
    }
    fn layout(&mut self, bounds: Rect, _: &UiContext<'_>) -> LayoutNode {
        self.bounds = bounds;
        LayoutNode::new(self.id, "Wake counter", WidgetRole::Text, bounds)
    }
    fn paint(&self, canvas: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let p = &ctx.theme.palette;
        canvas.draw_text(
            &format!("events from other threads: {}", self.events),
            Point::new(self.bounds.x, self.bounds.y),
            ctx.theme.type_scale.copy,
            FontWeight::Regular,
            p.text,
        );
    }
    fn handle_event(&mut self, event: &Event, _: &UiContext<'_>) -> EventResponse {
        if let Event::User(user) = event {
            self.events += 1;
            if self.smoke && user.tag == 99 {
                println!("WAKE_OK data={}", user.data);
                std::process::exit(0);
            }
            return EventResponse::HANDLED_REPAINT;
        }
        EventResponse::IGNORED
    }
}

fn main() -> Result<(), String> {
    let smoke = std::env::args().any(|a| a == "--smoke");
    let handle = WindowHandle::new();
    let worker = handle.clone();
    std::thread::spawn(move || {
        for tag in 1..=3 {
            std::thread::sleep(std::time::Duration::from_millis(150));
            worker.post_user_event(tag, "tick");
        }
        std::thread::sleep(std::time::Duration::from_millis(150));
        worker.post_user_event(99, "done");
    });
    let config =
        WindowConfig::desktop("Wake demo", 480, 160, Theme::default_dark()).with_handle(handle);
    run_window(
        config,
        Counter {
            id: WidgetId::next(),
            bounds: Rect::ZERO,
            events: 0,
            smoke,
        },
    )
}
