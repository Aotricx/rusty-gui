//! Interactive session controls. Use --compact, --paused, --takeover, --light or --snapshot FILE.
use rusty_gui::{platform::headless::HeadlessHost, *};

/// A working session ready for the gallery's own focus and layout manager.
pub fn sample() -> ControlBar {
    ControlBar::new()
}

// As a standalone window there is only one focus group. Route Tab into it
// and cycle from the last button to the first (or vice versa).
struct Demo(ControlBar);

impl Widget for Demo {
    fn id(&self) -> WidgetId {
        self.0.id()
    }
    fn measure(&self, c: Constraints, ctx: &UiContext<'_>) -> Size {
        self.0.measure(c, ctx)
    }
    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        let size = self.measure(Constraints::loose(Size::new(r.width, r.height)), ctx);
        self.0.layout(
            Rect::new(r.x, r.center().y - size.height * 0.5, r.width, size.height),
            ctx,
        )
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        self.0.paint(c, ctx)
    }
    fn handle_event(&mut self, event: &Event, ctx: &UiContext<'_>) -> EventResponse {
        let mut response = self.0.handle_event(event, ctx);
        if let Event::KeyDown {
            key: Key::Tab,
            modifiers,
            ..
        } = event
        {
            if !response.handled && self.0.state() != ControlState::Ended {
                let key = if modifiers.shift { Key::End } else { Key::Home };
                response = self.0.handle_event(
                    &Event::KeyDown {
                        keypad: false,
                        key,
                        modifiers: *modifiers,
                    },
                    &UiContext {
                        focused: Some(self.id()),
                        ..*ctx
                    },
                );
                response.request_focus = true;
            }
        }
        let _ = self.0.take_action();
        response
    }
    fn handle_accessibility_action(
        &mut self,
        id: WidgetId,
        action: &AccessAction,
        ctx: &UiContext<'_>,
    ) -> EventResponse {
        let result = self.0.handle_accessibility_action(id, action, ctx);
        let _ = self.0.take_action();
        result
    }
}

#[allow(dead_code)]
fn main() -> Result<(), String> {
    let mut args = std::env::args().skip(1);
    let mut theme = Theme::default_dark();
    let mut snapshot = None;
    let mut compact = false;
    let mut bar = sample();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--light" => theme = Theme::default_light(),
            "--compact" => compact = true,
            "--snapshot" => snapshot = Some(args.next().ok_or("Missing snapshot path")?),
            "--paused" => bar.set_state(ControlState::Paused),
            "--takeover" => bar.set_state(ControlState::UserControl),
            _ => return Err(format!("Unknown argument {arg}")),
        }
    }
    let view = Demo(bar);
    let (width, height) = if compact { (320, 144) } else { (640, 96) };
    if let Some(path) = snapshot {
        let mut host = HeadlessHost::new(view, theme, width, height, 2., compact);
        let findings = host.audit();
        if !findings.is_empty() {
            return Err(format!("Failed layout audit {findings:#?}"));
        }
        host.render_to_png(path).map_err(|e| e.to_string())?;
        return Ok(());
    }
    let mut config = WindowConfig::desktop("Session controls", width, height, theme);
    config.compact = compact;
    run_window(config, view)
}
