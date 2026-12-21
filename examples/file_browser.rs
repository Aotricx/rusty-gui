//! Browse a sample workspace or pass `--folder PATH` for read-only local files.
//! Accepts `--snapshot PATH`, `--light`, and `--compact`.
//! Local mode lists ordinary files and folders with portable UTF-8 names,
//! excluding symlinks. It previews UTF-8 text, source and Markdown up to
//! 64 KiB and PNG, BMP and PPM up to 8 MiB. PNG expansion stops at 8 Mi pixels.
//! The browser never edits files. Only an explicit snapshot saves a PNG.
#[path = "gallery/browser.rs"]
mod browser;
#[path = "file_browser/local.rs"]
mod local;
use rusty_gui::{platform::headless::HeadlessHost, *};

use std::path::PathBuf;

struct App {
    browser: FileBrowser,
    worker: Option<local::Worker>,
}
impl App {
    fn sample(theme: &Theme) -> Self {
        Self {
            browser: browser::sample(theme),
            worker: None,
        }
    }
    fn pump(&mut self, reply: EventResponse) -> EventResponse {
        if let Some(worker) = &mut self.worker {
            return reply.merge(worker.poll(&mut self.browser));
        }
        reply
    }
}
impl Widget for App {
    fn id(&self) -> WidgetId {
        self.browser.id()
    }
    fn measure(&self, c: Constraints, ctx: &UiContext<'_>) -> Size {
        self.browser.measure(c, ctx)
    }
    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        self.browser.layout(r, ctx)
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        self.browser.paint(c, ctx)
    }
    fn ime_cursor_rect(&self, ctx: &UiContext<'_>) -> Option<Rect> {
        self.browser.ime_cursor_rect(ctx)
    }
    fn handle_accessibility_action(
        &mut self,
        id: WidgetId,
        a: &AccessAction,
        ctx: &UiContext<'_>,
    ) -> EventResponse {
        let reply = self.browser.handle_accessibility_action(id, a, ctx);
        self.pump(reply)
    }
    fn handle_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        let mut reply = self.browser.handle_event(e, ctx);
        if let Event::KeyDown {
            key: Key::Tab,
            modifiers,
            ..
        } = e
        {
            if !reply.handled {
                self.browser.focus_edge(modifiers.shift);
                reply.request_focus = true;
                reply.release_focus = false;
                reply.handled = true;
                reply.needs_repaint = true;
            }
        }
        self.pump(reply)
    }
}
fn main() -> Result<(), String> {
    let mut args = std::env::args_os().skip(1);
    let mut theme = Theme::default_dark();
    let mut folder = None;
    let mut snapshot = None;
    let mut compact = false;
    while let Some(option) = args.next() {
        match option.to_str() {
            Some("--folder") => {
                folder = Some(PathBuf::from(args.next().ok_or("Missing folder path")?))
            }
            Some("--snapshot") => {
                snapshot = Some(PathBuf::from(args.next().ok_or("Missing snapshot path")?))
            }
            Some("--compact") => compact = true,
            Some("--light") => theme = Theme::default_light(),
            _ => return Err("Use --folder PATH, --snapshot PATH, --compact or --light".into()),
        }
    }
    let mut app = if let Some(path) = folder {
        let (browser, worker) = local::Worker::start(&path).map_err(|e| e.to_string())?;
        App {
            browser,
            worker: Some(worker),
        }
    } else {
        App::sample(&theme)
    };
    let (width, height) = if compact { (390, 760) } else { (1060, 700) };
    if let Some(path) = snapshot {
        if let Some(worker) = &mut app.worker {
            worker.finish(&mut app.browser).map_err(|e| e.to_string())?;
        }
        let pad = theme.spacing.s3;
        let mut host = HeadlessHost::new(app, theme, width, height, 2., compact)
            .with_padding(Insets::all(pad));
        let issues = host.audit();
        if !issues.is_empty() {
            return Err(format!("Layout findings {issues:?}"));
        }
        host.render_to_png(path).map_err(|e| e.to_string())?;
        return Ok(());
    }
    let mut config = WindowConfig::desktop("File browser", width, height, theme);
    config.compact = compact;
    run_window(config, app)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn shift_tab_starts_at_the_last_enabled_group() {
        let theme = Theme::default_light();
        let mut host = HeadlessHost::new(App::sample(&theme), theme, 1080, 720, 2., false);
        host.layout();
        for key in [Key::Tab, Key::Home, Key::Enter] {
            host.dispatch(&Event::KeyDown {
                keypad: false,
                key,
                modifiers: Modifiers {
                    shift: key == Key::Tab,
                    ..Modifiers::default()
                },
            });
            host.layout();
        }
        assert_eq!(host.widget.browser.current_path(), "Workspace/Atlas/Design");
    }
    #[test]
    fn standalone_tab_enters_and_keeps_cycling() {
        for theme in [Theme::default_dark(), Theme::default_light()] {
            for (width, compact) in [(390, true), (1080, false)] {
                let app = App::sample(&theme);
                let mut host = HeadlessHost::new(app, theme.clone(), width, 720, 2., compact)
                    .with_padding(Insets::all(theme.spacing.s3));
                let findings = host.audit();
                assert!(findings.is_empty(), "{findings:?}");
                for _ in 0..16 {
                    let r = host.dispatch(&Event::KeyDown {
                        keypad: false,
                        key: Key::Tab,
                        modifiers: Modifiers::default(),
                    });
                    assert!(r.handled);
                    assert_eq!(host.focused, Some(host.widget.id()));
                    host.layout();
                }
            }
        }
    }
}
