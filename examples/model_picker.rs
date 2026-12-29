//! Open the gallery's model picker with --snapshot FILE [--compact] [--light].
//! Without --snapshot, launch the interactive Composers page.
#[path = "gallery.rs"]
pub mod gallery;
use gallery::GalleryApp;
use rusty_gui::{platform::headless::HeadlessHost, *};

fn find<'a>(node: &'a LayoutNode, label: &str) -> Option<&'a LayoutNode> {
    if node.label == label {
        Some(node)
    } else {
        node.children.iter().find_map(|n| find(n, label))
    }
}

fn press<W: Widget>(host: &mut HeadlessHost<W>, label: &str) {
    let place = |host: &mut HeadlessHost<W>| {
        find(&host.layout(), label)
            .unwrap_or_else(|| panic!("Missing {label}"))
            .bounds
            .center()
    };
    // On a phone the composer is below the fold.
    let below = place(host).y - host.viewport().center().y;
    if below > 0. && !host.viewport().contains(place(host)) {
        host.dispatch(&Event::Scroll {
            pos: host.viewport().center(),
            delta_x: 0.,
            delta_y: below,
            modifiers: Modifiers::default(),
        });
    }
    let pos = place(host);
    assert!(host.viewport().contains(pos), "{label} at {pos:?}");
    let modifiers = Modifiers::default();
    let button = MouseButton::Left;
    host.dispatch(&Event::PointerDown {
        pos,
        modifiers,
        button,
    });
    host.dispatch(&Event::PointerUp {
        pos,
        modifiers,
        button,
    });
    assert!(host.audit().is_empty(), "{:?}", host.audit());
}

fn demo(mode: ThemeMode, width: u32, compact: bool) -> HeadlessHost<GalleryApp> {
    let app = GalleryApp::new("composers", mode);
    let theme = app.active_theme.clone();
    let mut host =
        HeadlessHost::new(app, theme, width, 840, 2., compact).with_padding(Insets::ZERO);
    for label in ["Model picker", "Atlas", "Atlas Pro"] {
        press(&mut host, label);
    }
    assert!(find(&host.layout(), "High").is_some());
    host
}
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    if let Some(i) = args.iter().position(|a| a == "--snapshot") {
        let path = args.get(i + 1).ok_or("Missing snapshot path")?;
        let compact = args.iter().any(|a| a == "--compact");
        let mode = if args.iter().any(|a| a == "--light") {
            ThemeMode::Light
        } else {
            ThemeMode::Dark
        };
        if args.iter().any(|a| a == "--accounts" || a == "--providers") {
            let mark =
                r##"<svg viewBox="0 0 24 24"><path fill="#d86930" d="M12 1L23 21H1Z"/></svg>"##;
            let mut picker = ModelPicker::new(vec![
                ModelRoute::new("auto", "Automatic", "", "Automatic")
                    .provider_only()
                    .with_symbol(IconName::Clock),
                ModelRoute::new("a", "Atlas", "s", "Atlas Small")
                    .with_icon(mark)
                    .with_accounts(
                        AccountStep::Last,
                        vec![
                            ModelAccount::new("one", "Studio", "Daily and weekly")
                                .usage(32)
                                .usage(78),
                            ModelAccount::new("two", "Home", "Personal").usage(21),
                            ModelAccount::new("three", "Travel", "").unavailable("Signed out"),
                        ],
                        "one",
                    ),
                ModelRoute::new("b", "Aurora", "", "Aurora")
                    .provider_only()
                    .unavailable("Offline"),
            ]);
            let width = if compact { 390 } else { 960 };
            picker.set_viewport(Rect::new(0., 0., width as f32, 600.));
            picker.set_selection("a", "s", "");
            let mut host = HeadlessHost::new(
                picker,
                Theme::dark_if(mode == ThemeMode::Dark),
                width,
                600,
                2.,
                compact,
            );
            press(&mut host, "Model picker");
            if args.iter().any(|a| a == "--accounts") {
                press(&mut host, "Atlas");
                press(&mut host, "Atlas Small");
            }
            host.render_to_png(path)?;
            return Ok(());
        }
        demo(mode, if compact { 390 } else { 1200 }, compact).render_to_png(path)?;
        Ok(())
    } else {
        gallery::run("composers")
    }
}

#[test]
fn gallery_stages_effort_and_commits_the_selected_route() {
    for mode in [ThemeMode::Dark, ThemeMode::Light] {
        for (width, compact) in [(1200, false), (390, true), (320, true)] {
            let mut h = demo(mode, width, compact);
            press(&mut h, "High");
            assert!(find(&h.layout(), "Listbox").is_none());
            press(&mut h, "Model picker");
            h.dispatch(&Event::KeyDown {
                key: Key::Escape,
                modifiers: Modifiers::default(),
                keypad: false,
            });
            let tree = h.layout();
            assert!(find(&tree, "Listbox").is_none());
            let selected = find(&tree, "Model picker")
                .and_then(|node| node.semantics.as_ref())
                .and_then(|s| s.value.as_ref());
            assert_eq!(
                selected,
                Some(&AccessValue::Text("Atlas Pro · High".into()))
            );
        }
    }
}
