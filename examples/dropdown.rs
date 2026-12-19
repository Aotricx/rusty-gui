//! Layer-aware dropdown inside a scrolling form.
//!
//! Live window: `cargo run --release --example dropdown`.
//! Audited 2x PNG with the popup open: `cargo run --example dropdown -- --snapshot out.png
//! [--light] [--compact]`.

use std::{cell::RefCell, env, process, rc::Rc};

use rusty_gui::platform::headless::HeadlessHost;
use rusty_gui::prelude::*;

const WIDTH: u32 = 280;
const HEIGHT: u32 = 300;

fn form(layers: &Rc<RefCell<LayerStack>>) -> impl Widget + use<> {
    let window = Rect::new(0., 0., WIDTH as f32, HEIGHT as f32);
    let mut role = PickList::new(["Designer", "Engineer", "Product manager", "Researcher"])
        .with_placeholder("Choose a role")
        .with_layers(layers.clone());
    role.set_viewport(window);
    let mut team = PickList::new(["Platform", "Growth", "Design systems", "Security"])
        .with_layers(layers.clone());
    team.set_viewport(window);
    let mut column = Column::new()
        .with_gap(12.)
        .push(role)
        .push(team)
        .push(Button::new("Save").with_variant(ButtonVariant::Primary))
        .push(Button::new("Cancel"));
    for i in 0..6 {
        column =
            column.push(Button::new(format!("Extra row {i}")).with_variant(ButtonVariant::Ghost));
    }
    Container::new(Scrollable::new(column)).with_padding(Insets::all(16.))
}

fn main() {
    let args: Vec<_> = env::args().collect();
    let theme = if args.iter().any(|a| a == "--light") {
        Theme::default_light()
    } else {
        Theme::default_dark()
    };
    let compact = args.iter().any(|a| a == "--compact");
    let layers = Rc::new(RefCell::new(LayerStack::new()));
    let demo = form(&layers);
    if let Some(i) = args.iter().position(|a| a == "--snapshot") {
        let Some(path) = args.get(i + 1) else {
            eprintln!("Missing PNG path");
            process::exit(2)
        };
        let mut host = HeadlessHost::new(demo, theme, WIDTH, HEIGHT, 2., compact);
        host.padding = Insets::all(0.);
        let trigger = host.layout().bounds;
        let first = find_first(&host.layout(), "PickList").unwrap_or(trigger);
        let pos = first.center();
        for ev in [
            Event::PointerDown {
                pos,
                button: MouseButton::Left,
                modifiers: Modifiers::default(),
            },
            Event::PointerUp {
                pos,
                button: MouseButton::Left,
                modifiers: Modifiers::default(),
            },
        ] {
            host.dispatch(&ev);
        }
        host.dispatch(&Event::KeyDown {
            keypad: false,
            key: Key::ArrowDown,
            modifiers: Modifiers::default(),
        });
        let findings = host.audit();
        if !findings.is_empty() {
            eprintln!("{findings:#?}");
            process::exit(1);
        }
        if let Err(e) = host.render_to_png(path) {
            eprintln!("{e}");
            process::exit(1);
        }
    } else if let Err(e) = run_window(
        WindowConfig::desktop("Dropdown", WIDTH, HEIGHT, theme),
        demo,
    ) {
        eprintln!("{e}");
        process::exit(1);
    }
}

fn find_first(node: &LayoutNode, name: &str) -> Option<Rect> {
    if node.label == name {
        Some(node.bounds)
    } else {
        node.children.iter().find_map(|n| find_first(n, name))
    }
}
