//! Context-aware key bindings. Run with `--snapshot path.png [--light]` for a 2× capture.
//!
//! Focus the card (click or Tab), then try the shortcuts. Labels are produced by reverse lookup
//! against the live focus path, so `Esc` is shown for "Clear selection" (Editor context) while
//! "Close panel" (Workspace context) reads `—` because the deeper Editor binding shadows it.
use rusty_gui::{
    core::WindowId,
    error::LayoutError,
    event::{Event, Key, Modifiers},
    font::{self, FontWeight},
    geometry::{Constraints, CornerRadii, Insets, Point, Rect, Size},
    input::{ActionId, KeyBindings, KeyContext, Os},
    layout::{LayoutNode, WidgetRole},
    paint::Canvas,
    platform::{WindowConfig, run_window},
    png, probe,
    runtime::{Application, ApplicationHost, ReactiveApp, Task},
    theme::Theme,
    tree::{DeclarativeWidget, Element, EventStatus, MessageSink, Tree},
    widget::UiContext,
    widgets::KeyScope,
};
use std::any::TypeId;

const WIDTH: u32 = 520;
const HEIGHT: u32 = 344;

const SAVE: ActionId = ActionId("file::save");
const SAVE_AS: ActionId = ActionId("file::save_as");
const WRAP: ActionId = ActionId("editor::toggle_wrap");
const CLEAR: ActionId = ActionId("editor::clear_selection");
const CLOSE: ActionId = ActionId("workspace::close_panel");
const ROWS: [(ActionId, &str); 5] = [
    (SAVE, "Save"),
    (SAVE_AS, "Save as…"),
    (WRAP, "Toggle word wrap"),
    (CLEAR, "Clear selection"),
    (CLOSE, "Close panel"),
];

fn bindings() -> Result<KeyBindings, rusty_gui::error::KeyBindingError> {
    let mut b = KeyBindings::new();
    b.bind("cmd-s", SAVE, Some("Workspace && os == macos"))?;
    b.bind("ctrl-s", SAVE, Some("Workspace && os != macos"))?;
    b.bind("cmd-k cmd-s", SAVE_AS, Some("Workspace && os == macos"))?;
    b.bind("ctrl-k ctrl-s", SAVE_AS, Some("Workspace && os != macos"))?;
    b.bind("alt-z", WRAP, Some("Workspace > Editor"))?;
    b.bind("escape", CLOSE, Some("Workspace"))?;
    b.bind("escape", CLEAR, Some("Editor"))?;
    Ok(b)
}

fn contexts() -> Vec<KeyContext> {
    ["Workspace", "Editor mode=full"]
        .iter()
        .filter_map(|s| KeyContext::parse(s).ok())
        .collect()
}

#[derive(Clone, Copy)]
enum Message {
    Triggered(&'static str),
}

struct Demo {
    bindings: KeyBindings,
    last: Option<&'static str>,
}

impl ReactiveApp for Demo {
    type Message = Message;
    fn new() -> (Self, Task<Message>) {
        (
            Self {
                bindings: bindings().unwrap_or_default(),
                last: None,
            },
            Task::none(),
        )
    }
    fn update(&mut self, Message::Triggered(label): Message) -> Task<Message> {
        self.last = Some(label);
        Task::none()
    }
}

impl Application for Demo {
    fn title(&self, _: WindowId) -> String {
        "Key bindings".into()
    }
    fn view(&self, _: WindowId) -> Element<'_, Message> {
        let board = Element::new(Board {
            bindings: &self.bindings,
            last: self.last,
        });
        let editor = KeyScope::new(board)
            .context(KeyContext::parse("Editor mode=full").unwrap_or_default())
            .on(WRAP, || Message::Triggered("Toggle word wrap"))
            .on(CLEAR, || Message::Triggered("Clear selection"));
        let workspace = KeyScope::new(Element::new(editor))
            .context(KeyContext::parse("Workspace").unwrap_or_default())
            .on(SAVE, || Message::Triggered("Save"))
            .on(SAVE_AS, || Message::Triggered("Save as…"))
            .on(CLOSE, || Message::Triggered("Close panel"));
        Element::new(workspace)
    }
}

struct Board<'a> {
    bindings: &'a KeyBindings,
    last: Option<&'static str>,
}

struct BoardTag;

impl DeclarativeWidget<Message> for Board<'_> {
    fn tag(&self) -> TypeId {
        TypeId::of::<BoardTag>()
    }
    fn size(&self) -> Size {
        Size::new(WIDTH as f32, HEIGHT as f32)
    }
    fn layout(
        &self,
        t: &mut Tree,
        c: Constraints,
        ctx: &UiContext,
    ) -> Result<LayoutNode, LayoutError> {
        let area = Rect::from_origin_size(Point::ZERO, c.constrain(self.size()));
        let card = area.inset(Insets::all(ctx.theme.spacing.s4));
        Ok(LayoutNode::new(
            t.id(),
            "Key bindings",
            WidgetRole::Control,
            card,
        ))
    }
    fn event(
        &self,
        _: &mut Tree,
        _: &LayoutNode,
        _: &Event,
        _: &UiContext,
        _: &mut dyn MessageSink<Message>,
    ) -> EventStatus {
        EventStatus::Ignored
    }
    fn draw(&self, _: &Tree, l: &LayoutNode, c: &mut Canvas, ctx: &UiContext) {
        let theme = ctx.theme;
        let p = &theme.palette;
        let s = theme.spacing;
        let radii = CornerRadii::all(theme.radii.xl);
        c.fill_rounded_rect(l.bounds, radii, p.surface);
        c.stroke_rounded_rect(l.bounds, radii, theme.focus_width / 2., p.border_subtle);
        if ctx.is_focus_visible(l.id) {
            let ring = l
                .bounds
                .inflate(theme.focus_offset + theme.focus_width / 2.);
            c.stroke_rounded_rect(
                ring,
                radii.inner(-(theme.focus_offset + theme.focus_width / 2.)),
                theme.focus_width,
                p.focus,
            );
        }
        let body = l.bounds.inset(Insets::all(s.s5));
        let ts = theme.type_scale;
        c.draw_text(
            "Key bindings",
            Point::new(body.x, body.y),
            ts.heading,
            FontWeight::SemiBold,
            p.text,
        );
        let sub_y =
            body.y + font::measure_text("Key bindings", ts.heading, FontWeight::SemiBold).height;
        c.draw_text(
            "Focus path: Workspace › Editor",
            Point::new(body.x, sub_y + s.s1),
            ts.label,
            FontWeight::Regular,
            p.muted,
        );
        let stack = contexts();
        let row_h = if ctx.compact {
            theme.control_heights.touch
        } else {
            theme.control_heights.md
        };
        let mut y =
            sub_y + s.s1 + font::measure_text("X", ts.label, FontWeight::Regular).height + s.s3;
        for (action, label) in ROWS {
            let text_h = font::measure_text(label, ts.copy, FontWeight::Regular).height;
            c.draw_text(
                label,
                Point::new(body.x, y + (row_h - text_h) / 2.),
                ts.copy,
                FontWeight::Regular,
                p.text,
            );
            match self.bindings.shortcut_label(action, &stack) {
                Some(shortcut) => {
                    let w = font::measure_text(&shortcut, ts.label, FontWeight::Medium);
                    let chip = Rect::new(
                        body.right() - w.width - 2. * s.s2,
                        y + (row_h - (w.height + 2. * s.s1)) / 2.,
                        w.width + 2. * s.s2,
                        w.height + 2. * s.s1,
                    );
                    let chip_radii = CornerRadii::all(theme.radii.sm);
                    c.fill_rounded_rect(chip, chip_radii, p.surface_control);
                    c.stroke_rounded_rect(chip, chip_radii, theme.focus_width / 2., p.border);
                    c.draw_text(
                        &shortcut,
                        Point::new(chip.x + s.s2, chip.y + s.s1),
                        ts.label,
                        FontWeight::Medium,
                        p.text,
                    );
                }
                None => {
                    let w = font::measure_text("—", ts.copy, FontWeight::Regular);
                    c.draw_text(
                        "—",
                        Point::new(body.right() - w.width, y + (row_h - w.height) / 2.),
                        ts.copy,
                        FontWeight::Regular,
                        p.muted,
                    );
                }
            }
            y += row_h;
            c.fill_rect(Rect::new(body.x, y - 0.5, body.width, 1.), p.border_subtle);
        }
        let status = match self.last {
            Some(label) => format!("Last action: {label}"),
            None => "Last action: none yet".to_owned(),
        };
        c.draw_text(
            &status,
            Point::new(body.x, y + s.s3),
            ts.copy,
            FontWeight::Medium,
            p.text,
        );
        let hint = self
            .bindings
            .shortcut_label(SAVE_AS, &stack)
            .map_or_else(String::new, |k| format!("Try the two-key sequence {k}"));
        c.draw_text(
            &hint,
            Point::new(
                body.x,
                y + s.s3 + font::measure_text("X", ts.copy, FontWeight::Medium).height + s.s1,
            ),
            ts.label,
            FontWeight::Regular,
            p.muted,
        );
    }
}

fn press(host: &mut ApplicationHost<Demo>, key: Key, modifiers: Modifiers) {
    host.dispatch(&Event::KeyDown { key, modifiers });
}

fn main() -> Result<(), String> {
    let args: Vec<_> = std::env::args().collect();
    let theme = if args.iter().any(|v| v == "--light") {
        Theme::default_light()
    } else {
        Theme::default_dark()
    };
    let mut host = ApplicationHost::<Demo>::new(WindowId::next()).with_theme(theme.clone());
    host.set_keybindings(bindings().map_err(|e| e.to_string())?);
    if let Some(index) = args.iter().position(|v| v == "--snapshot") {
        let path = args.get(index + 1).ok_or("Missing PNG path")?;
        host.render(WIDTH, HEIGHT, 2., false)
            .map_err(|e| e.to_string())?;
        // Focus with the keyboard, then complete the two-key sequence.
        press(&mut host, Key::Tab, Modifiers::default());
        let mac = Os::current() == Os::MacOs;
        let primary = Modifiers {
            meta: mac,
            ctrl: !mac,
            ..Modifiers::default()
        };
        press(&mut host, Key::Character('k'), primary);
        press(&mut host, Key::Character('s'), primary);
        let frame = host
            .render(WIDTH, HEIGHT, 2., false)
            .map_err(|e| e.to_string())?;
        let layout = host.layout_node().ok_or("Missing layout")?;
        let findings = probe::audit_tree(
            layout,
            Rect::new(0., 0., WIDTH as f32, HEIGHT as f32),
            false,
        );
        if !findings.is_empty() {
            return Err(format!("{findings:?}"));
        }
        return png::write_png(path, &frame).map_err(|e| e.to_string());
    }
    run_window(
        WindowConfig::desktop(host.title(), WIDTH, HEIGHT, theme),
        host,
    )
}

#[cfg(test)]
#[allow(clippy::expect_used)]
mod tests {
    use super::*;
    use rusty_gui::runtime::{FakeClock, RuntimeDriver};

    #[test]
    fn demo_dispatches_sequences_and_audits_cleanly_in_every_configuration() {
        for theme in [Theme::default_dark(), Theme::default_light()] {
            for compact in [false, true] {
                let driver = RuntimeDriver::with_fake_clock(FakeClock::new());
                let mut host = ApplicationHost::<Demo>::with_driver(WindowId(1), driver)
                    .with_theme(theme.clone());
                host.set_keybindings(bindings().expect("bindings"));
                host.render(WIDTH, HEIGHT, 2., compact).expect("render");
                press(&mut host, Key::Tab, Modifiers::default());
                let mac = Os::current() == Os::MacOs;
                let primary = Modifiers {
                    meta: mac,
                    ctrl: !mac,
                    ..Modifiers::default()
                };
                press(&mut host, Key::Character('k'), primary);
                assert_eq!(host.app().last, None);
                press(&mut host, Key::Character('s'), primary);
                assert_eq!(host.app().last, Some("Save as…"));
                press(&mut host, Key::Escape, Modifiers::default());
                assert_eq!(host.app().last, Some("Clear selection"));
                host.render(WIDTH, HEIGHT, 2., compact).expect("render");
                let layout = host.layout_node().expect("layout");
                let viewport = Rect::new(0., 0., WIDTH as f32, HEIGHT as f32);
                assert!(probe::audit_tree(layout, viewport, compact).is_empty());
            }
        }
    }
}
