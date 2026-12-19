//! Developer tools demo: the debug overlay and the element inspector over a small settings
//! page that has one deliberately undersized control for the probe to find.
//!
//! `--snapshot path.png [--light] [--overlay]` writes a 2× capture with the undersized control
//! inspected (and the debug overlay shown with `--overlay`); without it a live window opens. In the window press `Ctrl+Shift+I` to
//! toggle the inspector (hover/click to pick, arrow keys to walk the tree, `Esc` to leave) and
//! `Ctrl+Shift+D` for the debug overlay.
use rusty_gui::{
    AccessRole, Semantics,
    core::WindowId,
    error::LayoutError,
    event::{Event, Modifiers, MouseButton},
    geometry::{Constraints, CornerRadii, Point, Rect, Size},
    layout::{LayoutNode, WidgetRole},
    paint::Canvas,
    platform::{WindowConfig, run_window},
    png,
    runtime::{Application, ApplicationHost, ReactiveApp, Task},
    theme::Theme,
    tree::{DeclarativeWidget, Element, EventStatus, MessageSink, Tree},
    widget::{UiContext, Widget},
    widgets::{Button, Card, Lazy, Switch, Text, TextBox},
};
use std::{any::TypeId, cell::RefCell};

const WIDTH: u32 = 760;
const HEIGHT: u32 = 440;

/// Messages emitted by the demo page.
#[derive(Clone, Copy)]
pub enum Message {
    /// The save button was pressed.
    Saved,
}

/// The widgets this page is made of.
#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Heading,
    Save,
    Notify,
    Name,
    Summary,
}

enum Inner {
    Text(Text),
    Button(Button),
    Switch(Switch),
    TextBox(TextBox),
    Card(Card),
}

impl Inner {
    fn new(kind: Kind) -> Self {
        match kind {
            Kind::Heading => Self::Text(Text::new("Project settings")),
            Kind::Save => Self::Button(Button::new("Save changes")),
            Kind::Notify => Self::Switch(Switch::new("Notify me")),
            Kind::Name => Self::TextBox(TextBox::new().with_value("Ada").with_placeholder("Name")),
            Kind::Summary => Self::Card(
                Card::new()
                    .with_title("Summary")
                    .with_subtitle("Memoized in a Lazy subtree"),
            ),
        }
    }
    fn widget(&mut self) -> &mut dyn Widget {
        match self {
            Self::Text(w) => w,
            Self::Button(w) => w,
            Self::Switch(w) => w,
            Self::TextBox(w) => w,
            Self::Card(w) => w,
        }
    }
    fn view(&self) -> &dyn Widget {
        match self {
            Self::Text(w) => w,
            Self::Button(w) => w,
            Self::Switch(w) => w,
            Self::TextBox(w) => w,
            Self::Card(w) => w,
        }
    }
}

/// Adapts a direct `Widget` to the declarative tree.
struct Wrap(Kind);

impl DeclarativeWidget<Message> for Wrap {
    fn tag(&self) -> TypeId {
        TypeId::of::<RefCell<Inner>>()
    }
    fn state(&self) -> Box<dyn std::any::Any> {
        Box::new(RefCell::new(Inner::new(self.0)))
    }
    fn size(&self) -> Size {
        Size::ZERO
    }
    fn layout(
        &self,
        t: &mut Tree,
        c: Constraints,
        ctx: &UiContext,
    ) -> Result<LayoutNode, LayoutError> {
        let count = t.children().len();
        let Some(cell) = t.state::<RefCell<Inner>>() else {
            return Err(LayoutError::TreeMismatch {
                expected: 1,
                actual: count,
            });
        };
        let mut inner = cell.borrow_mut();
        let size = inner
            .widget()
            .measure(Constraints::loose(Size::new(c.max_width, 400.)), ctx);
        Ok(inner
            .widget()
            .layout(Rect::from_origin_size(Point::ZERO, size), ctx))
    }
    fn event(
        &self,
        t: &mut Tree,
        l: &LayoutNode,
        e: &Event,
        ctx: &UiContext,
        out: &mut dyn MessageSink<Message>,
    ) -> EventStatus {
        let Some(cell) = t.state::<RefCell<Inner>>() else {
            return EventStatus::Ignored;
        };
        let (response, clicked) = {
            let mut inner = cell.borrow_mut();
            inner.widget().layout(l.bounds, ctx);
            let response = inner.widget().handle_event(e, ctx);
            let clicked = match &mut *inner {
                Inner::Button(b) => b.was_clicked(),
                _ => false,
            };
            (response, clicked)
        };
        if clicked {
            out.emit(Message::Saved);
        }
        if response.needs_repaint {
            t.mark_dirty(rusty_gui::core::Invalidation::PAINT);
        }
        t.request_tick(response.request_tick);
        if response.handled {
            EventStatus::Captured
        } else {
            EventStatus::Ignored
        }
    }
    fn draw(&self, t: &Tree, l: &LayoutNode, c: &mut Canvas, ctx: &UiContext) {
        if let Some(cell) = t.state::<RefCell<Inner>>() {
            let mut inner = cell.borrow_mut();
            inner.widget().layout(l.bounds, ctx);
            inner.view().paint(c, ctx);
        }
    }
}

/// An interactive square far below the minimum hit target: the probe reports it.
struct Tiny;

impl DeclarativeWidget<Message> for Tiny {
    fn tag(&self) -> TypeId {
        TypeId::of::<Tiny>()
    }
    fn size(&self) -> Size {
        Size::new(16., 16.)
    }
    fn layout(
        &self,
        t: &mut Tree,
        _: Constraints,
        _: &UiContext,
    ) -> Result<LayoutNode, LayoutError> {
        Ok(LayoutNode::new(
            t.id(),
            "Tiny toggle",
            WidgetRole::Control,
            Rect::new(0., 0., 16., 16.),
        )
        .with_semantics(Semantics::new(AccessRole::Button).named("Tiny toggle")))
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
        let p = &ctx.theme.palette;
        let r = CornerRadii::all(ctx.theme.radii.xs);
        c.fill_rounded_rect(l.bounds, r, p.surface_control);
        c.stroke_rounded_rect(l.bounds, r, 1., p.border_strong);
    }
}

/// Vertical page with padding between children.
struct Page<'a> {
    children: Vec<Element<'a, Message>>,
}

impl DeclarativeWidget<Message> for Page<'_> {
    fn tag(&self) -> TypeId {
        TypeId::of::<Page<'static>>()
    }
    fn children(&self) -> &[Element<'_, Message>] {
        &self.children
    }
    fn size(&self) -> Size {
        Size::ZERO
    }
    fn layout(
        &self,
        t: &mut Tree,
        c: Constraints,
        ctx: &UiContext,
    ) -> Result<LayoutNode, LayoutError> {
        let s = ctx.theme.spacing;
        let width = c.max_width - 2. * s.s4;
        let mut y = s.s4;
        let mut nodes = Vec::new();
        for (child, tree) in self.children.iter().zip(t.children_mut()) {
            let mut node = child.layout(tree, Constraints::loose(Size::new(width, 400.)), ctx)?;
            shift(&mut node, s.s4, y);
            y += node.bounds.height + s.s3;
            nodes.push(node);
        }
        let bounds = Rect::new(0., 0., c.max_width, c.max_height);
        Ok(
            LayoutNode::new(t.id(), "Settings page", WidgetRole::Container, bounds)
                .with_children(nodes),
        )
    }
    fn event(
        &self,
        t: &mut Tree,
        l: &LayoutNode,
        e: &Event,
        ctx: &UiContext,
        out: &mut dyn MessageSink<Message>,
    ) -> EventStatus {
        let mut captured = false;
        for ((child, tree), node) in self.children.iter().zip(t.children_mut()).zip(&l.children) {
            captured |= child.event(tree, node, e, ctx, out).is_captured();
        }
        if captured {
            EventStatus::Captured
        } else {
            EventStatus::Ignored
        }
    }
    fn draw(&self, t: &Tree, l: &LayoutNode, c: &mut Canvas, ctx: &UiContext) {
        for ((child, tree), node) in self.children.iter().zip(t.children()).zip(&l.children) {
            child.draw(tree, node, c, ctx);
        }
    }
}

fn shift(node: &mut LayoutNode, dx: f32, dy: f32) {
    node.bounds.x += dx;
    node.bounds.y += dy;
    if let Some(content) = &mut node.content_bounds {
        content.x += dx;
        content.y += dy;
    }
    for child in &mut node.children {
        shift(child, dx, dy);
    }
}

/// Demo application.
pub struct Demo {
    saved: u32,
    summary: Lazy<u32, Message>,
}

impl Demo {
    /// Number of times the save button was pressed.
    pub fn saved(&self) -> u32 {
        self.saved
    }
}

impl ReactiveApp for Demo {
    type Message = Message;
    fn new() -> (Self, Task<Message>) {
        (
            Self {
                saved: 0,
                summary: Lazy::default(),
            },
            Task::none(),
        )
    }
    fn update(&mut self, Message::Saved: Message) -> Task<Message> {
        self.saved += 1;
        Task::none()
    }
}

impl Application for Demo {
    fn title(&self, _: WindowId) -> String {
        "Inspector".into()
    }
    fn view(&self, _: WindowId) -> Element<'_, Message> {
        Element::new(Page {
            children: vec![
                Element::new(Wrap(Kind::Heading)),
                Element::new(Wrap(Kind::Save)),
                Element::new(Wrap(Kind::Notify)),
                Element::new(Wrap(Kind::Name)),
                self.summary
                    .view(self.saved, || Element::new(Wrap(Kind::Summary))),
                Element::new(Tiny),
            ],
        })
    }
}

fn host(theme: Theme) -> ApplicationHost<Demo> {
    let mut host = ApplicationHost::<Demo>::new(WindowId::next()).with_theme(theme);
    host.install_devtools_bindings();
    host
}

fn click(host: &mut ApplicationHost<Demo>, pos: Point) {
    let modifiers = Modifiers::default();
    let button = MouseButton::Left;
    host.dispatch(&Event::PointerMove(pos));
    host.dispatch(&Event::PointerDown {
        pos,
        button,
        modifiers,
    });
    host.dispatch(&Event::PointerUp {
        pos,
        button,
        modifiers,
    });
}

fn main() -> Result<(), String> {
    let args: Vec<_> = std::env::args().collect();
    let theme = if args.iter().any(|v| v == "--light") {
        Theme::default_light()
    } else {
        Theme::default_dark()
    };
    let mut host = host(theme.clone());
    if let Some(index) = args.iter().position(|v| v == "--snapshot") {
        let path = args.get(index + 1).ok_or("Missing PNG path")?;
        host.render(WIDTH, HEIGHT, 2., false)
            .map_err(|e| e.to_string())?;
        host.set_debug_overlay(args.iter().any(|v| v == "--overlay"));
        host.set_inspector(true);
        let tiny = host
            .layout_node()
            .and_then(|root| root.children.last())
            .map(|node| node.bounds.center())
            .ok_or("Missing layout")?;
        click(&mut host, tiny);
        host.render(WIDTH, HEIGHT, 2., false)
            .map_err(|e| e.to_string())?;
        let frame = host
            .render(WIDTH, HEIGHT, 2., false)
            .map_err(|e| e.to_string())?;
        return png::write_png(path, &frame).map_err(|e| e.to_string());
    }
    run_window(
        WindowConfig::desktop(host.title(), WIDTH, HEIGHT, theme),
        host,
    )
}
