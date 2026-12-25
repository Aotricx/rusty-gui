//! A reorderable project queue. Tab between menus, rows and the import target.
use rusty_gui::{
    platform::{dialogs::FileDialog, headless::HeadlessHost},
    widgets::{
        context_menu::{ContextMenu, MenuBar},
        drag_list::{DragItem, DragList, DropZone},
    },
    *,
};
use std::{cell::RefCell, rc::Rc};

pub(crate) struct Desktop {
    id: WidgetId,
    bar: MenuBar,
    list: ContextMenu<DragList>,
    zone: DropZone,
    focus: usize,
    bounds: Rect,
    pub(crate) status: String,
}
impl Desktop {
    pub(crate) fn new() -> Self {
        let layers = Rc::new(RefCell::new(LayerStack::new()));
        let bar = MenuBar::new([
            (
                "File",
                vec![
                    MenuItem::action("browse", "Import files…"),
                    MenuItem::Separator,
                    MenuItem::action("clear", "Clear message"),
                ],
            ),
            (
                "Arrange",
                vec![
                    MenuItem::action("up", "Move up"),
                    MenuItem::action("down", "Move down"),
                ],
            ),
            ("Help", vec![MenuItem::action("keys", "Keyboard shortcuts")]),
        ])
        .with_layers(layers.clone());
        // A headless host may have only a Latin TrueType face installed.
        let supported = |text: &'static str, alternative: &'static str| {
            if cfg!(target_os = "macos")
                || shape_run(text, 13., FontWeight::Medium)
                    .glyphs
                    .iter()
                    .all(|g| g.glyph_id != 0)
            {
                text
            } else {
                alternative
            }
        };
        let rows = DragList::new([
            DragItem::new("launch", supported("Launch notes 🚀", "Launch notes"))
                .with_subtitle("Product release")
                .with_badge("Draft"),
            DragItem::new("palette", supported("Color studies 🎨", "Color studies"))
                .with_subtitle("Design library")
                .with_badge("Review"),
            DragItem::new(
                "welcome",
                supported("Hello 世界", supported("Bonjour 😀", "Bonjour le monde")),
            )
            .with_subtitle("Localization")
            .with_badge("Ready"),
            DragItem::new("guide", "Getting started")
                .with_subtitle("Documentation")
                .with_badge("Draft"),
        ]);
        let list = ContextMenu::new(
            rows,
            [
                MenuItem::action("up", "Move up"),
                MenuItem::action("down", "Move down"),
                MenuItem::Separator,
                MenuItem::action("browse", "Import files…"),
            ],
        )
        .with_layers(layers)
        .with_icon("up", IconName::ArrowUp)
        .with_icon("down", IconName::ArrowDown)
        .with_icon("browse", IconName::Folder);
        Self {
            id: WidgetId::next(),
            bar,
            list,
            zone: DropZone::new("Drop files or text here, or click to browse").with_browse(true),
            focus: 1,
            bounds: Rect::ZERO,
            status: "Drag to reorder   ·   Alt + ↑ / ↓   ·   Right-click for actions".into(),
        }
    }
    fn child_ctx<'a>(&self, ctx: &UiContext<'a>) -> UiContext<'a> {
        UiContext {
            focused: ctx
                .is_focused(self.id)
                .then_some([self.bar.id(), self.list.id(), self.zone.id()][self.focus]),
            ..*ctx
        }
    }
    fn received(&mut self, payload: DropPayload) {
        self.status = match payload {
            DropPayload::Png(bytes) => format!("Received a PNG ({} bytes)", bytes.len()),
            DropPayload::Files(files) => format!("Received {} file(s)", files.len()),
            DropPayload::Picked(files) => format!("Received {} file(s)", files.len()),
            DropPayload::Text(text) => format!(
                "Received text  ·  {}",
                text.lines().next().unwrap_or_default()
            ),
        };
    }
}
impl Widget for Desktop {
    fn id(&self) -> WidgetId {
        self.id
    }
    fn measure(&self, c: Constraints, _: &UiContext<'_>) -> Size {
        c.constrain(Size::new(560., 516.))
    }
    fn layout(&mut self, bounds: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        self.bounds = bounds;
        let ctx = &self.child_ctx(ctx);
        let s = ctx.theme.spacing;
        self.bar.set_viewport(bounds);
        self.list.set_viewport(bounds);
        let mut node = LayoutNode::new(self.id, "Queue", WidgetRole::Container, bounds);
        let bar = Rect::new(bounds.x, bounds.y, bounds.width, ctx.control_height());
        node.children.push(self.bar.layout(bar, ctx));
        let y = bar.bottom() + s.s8 * 2.;
        let zone = Rect::new(
            bounds.x,
            bounds.bottom() - s.s8 * 3.,
            bounds.width,
            s.s8 * 2.,
        );
        let h = self
            .list
            .measure(
                Constraints::loose(Size::new(bounds.width, (zone.y - y - s.s4).max(0.))),
                ctx,
            )
            .height;
        node.children.push(
            self.list
                .layout(Rect::new(bounds.x, y, bounds.width, h), ctx),
        );
        node.children.push(self.zone.layout(zone, ctx));
        node
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let ctx = &self.child_ctx(ctx);
        let t = ctx.theme;
        let s = t.spacing;
        let r = self.bounds;
        c.push_clip(r);
        c.draw_text(
            "Project queue",
            Point::new(r.x, r.y + ctx.control_height() + s.s3),
            t.type_scale.display,
            FontWeight::SemiBold,
            t.palette.text,
        );
        c.draw_text(
            &self.status,
            Point::new(r.x, r.bottom() - s.s5),
            t.type_scale.label,
            FontWeight::Regular,
            t.palette.muted,
        );
        c.pop_clip();
        self.zone.paint(c, ctx);
        if self.list.is_open() {
            self.bar.paint(c, ctx);
            self.list.paint(c, ctx);
        } else {
            self.list.paint(c, ctx);
            self.bar.paint(c, ctx);
        }
    }
    fn handle_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        let child = &self.child_ctx(ctx);
        if let Event::KeyDown {
            key: Key::Tab,
            modifiers,
            ..
        } = e
        {
            self.bar.close();
            self.list.close();
            self.focus = (self.focus + if modifiers.shift { 2 } else { 1 }) % 3;
            return EventResponse {
                request_focus: true,
                ..EventResponse::HANDLED_REPAINT
            };
        }
        let mut r = EventResponse::IGNORED;
        let broadcast = matches!(
            e,
            Event::FocusLost | Event::FocusGained | Event::PointerMove(_) | Event::FileDrop { .. }
        );
        let only = if self.bar.is_open() {
            Some(0)
        } else if self.list.is_open() {
            Some(1)
        } else {
            None
        };
        for (i, w) in [
            &mut self.bar as &mut dyn Widget,
            &mut self.list,
            &mut self.zone,
        ]
        .into_iter()
        .enumerate()
        {
            if only.is_some_and(|v| v != i) && !matches!(e, Event::FocusLost) {
                continue;
            }
            let response = w.handle_event(e, child);
            if response.request_focus {
                self.focus = i;
            }
            r = r.merge(response);
            if r.handled && !broadcast {
                break;
            }
        }
        let action = if let Event::MenuAction(id) = e {
            r = EventResponse::HANDLED_REPAINT;
            Some(id.clone())
        } else {
            self.bar.take_action().or_else(|| self.list.take_action())
        };
        if self.zone.take_browse_requested() || action.as_deref() == Some("browse") {
            match FileDialog::new().with_title("Import files").pick_files() {
                Ok(Some(paths)) => self.received(DropPayload::Files(paths)),
                Ok(None) => self.status = "No files selected".into(),
                Err(message) => self.status = message,
            }
        }
        match action.as_deref() {
            Some(direction @ ("up" | "down")) => {
                let key = if direction == "up" {
                    Key::ArrowUp
                } else {
                    Key::ArrowDown
                };
                let local = UiContext {
                    focused: Some(self.list.id()),
                    ..*ctx
                };
                self.list.child.handle_event(
                    &Event::KeyDown {
                        keypad: false,
                        key,
                        modifiers: Modifiers {
                            alt: true,
                            ..Default::default()
                        },
                    },
                    &local,
                );
            }
            Some("clear") => self.status.clear(),
            Some("keys") => {
                self.status =
                    "Tab to switch controls   ·   Alt + ↑ / ↓ to move   ·   Shift + F10 for actions"
                        .into()
            }
            _ => {}
        }
        if let Some((a, b)) = self.list.child.take_reordered() {
            self.status = format!("Moved item {} to position {}", a + 1, b + 1);
        }
        if let Some(payload) = self.zone.take_dropped() {
            self.received(payload);
        }
        r
    }
}
fn main() -> Result<(), String> {
    let mut args = std::env::args().skip(1);
    let mut path = None;
    let mut menu = false;
    let mut theme = Theme::default_dark();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--snapshot" => path = Some(args.next().ok_or("Expected a PNG path")?),
            "--menu" => menu = true,
            "--native-menu" => {
                use rusty_gui::platform::dialogs::{
                    NativeMenu, NativeMenuBar, NativeMenuItem, install_menu_bar,
                };
                install_menu_bar(&NativeMenuBar::new([
                    NativeMenu::new(
                        "Queue",
                        [NativeMenuItem::action("keys", "Keyboard shortcuts")],
                    ),
                    NativeMenu::new(
                        "File",
                        [
                            NativeMenuItem::Action {
                                id: "browse".into(),
                                label: "Import files…".into(),
                                shortcut: Some("Cmd+O".into()),
                                checked: false,
                                enabled: true,
                            },
                            NativeMenuItem::Separator,
                            NativeMenuItem::action("clear", "Clear message"),
                        ],
                    ),
                ]))?;
            }
            "--light" => theme = Theme::default_light(),
            _ => return Err(format!("Unknown argument {arg}")),
        }
    }
    let widget = Desktop::new();
    if let Some(path) = path {
        let mut host = HeadlessHost::new(widget, theme, 560, 516, 2., false);
        if menu {
            host.focused = Some(host.widget.id());
            host.dispatch(&Event::KeyDown {
                keypad: false,
                key: Key::Character('\u{f70d}'),
                modifiers: Modifiers {
                    shift: true,
                    ..Default::default()
                },
            });
        }
        let errors = host.audit();
        if !errors.is_empty() {
            return Err(format!("{errors:?}"));
        }
        host.render_to_png(path).map_err(|e| e.to_string())?;
        Ok(())
    } else {
        run_window(
            WindowConfig::desktop("Project queue", 560, 516, theme),
            widget,
        )
    }
}
