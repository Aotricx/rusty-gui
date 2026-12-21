//! Desktop menus, native settings and popup geometry.
use rusty_gui::{
    platform::{dialogs::*, headless::HeadlessHost},
    widgets::context_menu::{ContextMenu, MenuBar},
    *,
};
use std::{cell::RefCell, rc::Rc};

#[test]
fn desktop_models_and_unsupported_backends() {
    let dialog = FileDialog::new()
        .with_title("Open")
        .with_directory(".")
        .with_default_name("photo.png")
        .with_filter(FileFilter::new("Images", ["png", "jpg"]));
    assert_eq!(dialog.filters[0].extensions, ["png", "jpg"]);
    let menu = NativeMenu::new(
        "File",
        vec![
            NativeMenuItem::action("open", "Open"),
            NativeMenuItem::Separator,
            NativeMenuItem::Submenu {
                label: "Recent".into(),
                items: vec![],
            },
        ],
    );
    let bar = NativeMenuBar::new([menu.clone()]);
    let tray = TrayMenuConfig::new("Files", menu);
    assert_eq!(bar.menus[0], tray.menu);
    assert!(show_context_menu(WindowId(0), Point::ZERO, &tray.menu).is_err());
    // Linux and Windows now show real panels; never present them from tests.
    #[cfg(not(any(target_os = "macos", target_os = "linux", target_os = "windows")))]
    {
        assert_eq!(dialog.pick_file(), Ok(None));
        assert_eq!(dialog.pick_files(), Ok(None));
        assert_eq!(dialog.pick_folder(), Ok(None));
        assert_eq!(dialog.save_file(), Ok(None));
    }
    #[cfg(not(target_os = "macos"))]
    {
        assert!(install_menu_bar(&bar).is_err());
        assert!(install_tray(&tray).is_err());
    }
    #[cfg(target_os = "macos")]
    {
        // Test harness runs off the main thread. Never present modal UI.
        assert!(dialog.pick_file().is_err());
        assert!(install_menu_bar(&bar).is_err());
        assert!(install_tray(&tray).is_err());
    }
}
fn items() -> Vec<MenuItem> {
    vec![
        MenuItem::Action {
            id: "skip".into(),
            label: "Unavailable".into(),
            disabled: true,
            shortcut_hint: None,
            danger: false,
        },
        MenuItem::Separator,
        MenuItem::action("copy", "Copy"),
        MenuItem::Action {
            id: "remove".into(),
            label: "Remove".into(),
            disabled: false,
            shortcut_hint: Some("Alt+R".into()),
            danger: true,
        },
    ]
}
fn key(key: Key) -> Event {
    Event::KeyDown {
        keypad: false,
        key,
        modifiers: Modifiers::default(),
    }
}
#[test]
fn context_menu_layers_actions_and_geometry() {
    for theme in [Theme::default_dark(), Theme::default_light()] {
        for compact in [true, false] {
            let layers = Rc::new(RefCell::new(LayerStack::new()));
            let mut w = ContextMenu::new(Button::new("Options"), items())
                .with_icon("copy", IconName::Copy)
                .with_layers(layers.clone());
            w.set_viewport(Rect::new(0., 0., 350., 320.));
            let mut h = HeadlessHost::new(w, theme.clone(), 350, 320, 1., compact);
            let pos = Point::new(315., 280.);
            assert!(h.dispatch(&Event::ContextMenu { pos }).handled);
            assert!(h.widget.is_open());
            assert!(h.audit().is_empty(), "{:?}", h.audit());
            let top = WidgetId::next();
            layers.borrow_mut().push(LayerEntry {
                id: top,
                kind: LayerKind::Modal,
                inside_rects: vec![],
                dismiss_on_escape: true,
                dismiss_on_outside: true,
            });
            h.layout();
            assert!(!h.dispatch(&key(Key::Escape)).handled);
            assert!(h.widget.is_open());
            layers.borrow_mut().remove(top);
            assert!(h.dispatch(&key(Key::Enter)).handled);
            assert_eq!(h.widget.take_action().as_deref(), Some("copy"));
            assert_eq!(h.widget.take_action(), None);
            assert_eq!(layers.borrow().top_interactive(), None);
            h.dispatch(&Event::KeyDown {
                keypad: false,
                key: Key::Character('\u{f70d}'),
                modifiers: Modifiers {
                    shift: true,
                    ..Default::default()
                },
            });
            assert!(h.widget.is_open());
            h.dispatch(&key(Key::ArrowUp));
            h.dispatch(&key(Key::Enter));
            assert_eq!(h.widget.take_action().as_deref(), Some("remove"));
            h.dispatch(&Event::ContextMenu { pos });
            h.dispatch(&key(Key::Escape));
            assert!(!h.widget.is_open());
            h.dispatch(&Event::ContextMenu { pos });
            let click = |pos| Event::PointerDown {
                pos,
                button: MouseButton::Left,
                modifiers: Modifiers::default(),
            };
            let menu = h
                .layout()
                .children
                .into_iter()
                .find(|n| n.role == WidgetRole::Overlay)
                .unwrap();
            for i in [0, 2] {
                let pos = menu.children[i].bounds.center();
                h.dispatch(&click(pos));
                h.dispatch(&Event::PointerUp {
                    pos,
                    button: MouseButton::Left,
                    modifiers: Modifiers::default(),
                });
                assert_eq!(h.widget.is_open(), i == 0);
            }
            assert_eq!(h.widget.take_action().as_deref(), Some("copy"));
            h.dispatch(&Event::ContextMenu { pos });
            h.dispatch(&click(Point::new(1., 1.)));
            assert!(!h.widget.is_open());
        }
    }
}
#[test]
fn menu_bar_switches_and_skips_disabled_items() {
    for theme in [Theme::default_dark(), Theme::default_light()] {
        for compact in [true, false] {
            let mut w = MenuBar::new([
                ("File", items()),
                ("Edit", vec![MenuItem::action("undo", "Undo")]),
            ]);
            w.set_viewport(Rect::new(0., 0., 360., 360.));
            let ctx = UiContext {
                theme: &theme,
                focused: Some(w.id()),
                focus_visible: true,
                compact,
                scale_factor: 1.,
            };
            let bounds = Rect::new(16., 16., 320., ctx.control_height());
            let viewport = Rect::new(0., 0., 360., 360.);
            let pos = w.layout(bounds, &ctx).children[0].bounds.center();
            w.handle_event(
                &Event::PointerDown {
                    pos,
                    button: MouseButton::Left,
                    modifiers: Modifiers::default(),
                },
                &ctx,
            );
            assert!(w.is_open());
            assert!(audit_tree(&w.layout(bounds, &ctx), viewport, compact).is_empty());
            w.handle_event(&key(Key::ArrowRight), &ctx);
            w.handle_event(&key(Key::Enter), &ctx);
            assert_eq!(w.take_action().as_deref(), Some("undo"));
            w.handle_event(&key(Key::ArrowDown), &ctx);
            w.handle_event(&key(Key::ArrowLeft), &ctx);
            w.handle_event(&key(Key::Enter), &ctx);
            assert_eq!(w.take_action().as_deref(), Some("copy"));
        }
    }
}

#[test]
fn modal_blocks_context_trigger_and_shortcut() {
    let layers = Rc::new(RefCell::new(LayerStack::new()));
    let menu = ContextMenu::new(Button::new("Options"), items()).with_layers(layers.clone());
    let mut host = HeadlessHost::new(menu, Theme::default_dark(), 360, 300, 1., false);
    host.focused = Some(host.widget.id());
    let pos = host.layout().bounds.center();
    let id = WidgetId::next();
    layers.borrow_mut().push(LayerEntry {
        id,
        kind: LayerKind::Modal,
        inside_rects: vec![],
        dismiss_on_escape: true,
        dismiss_on_outside: true,
    });
    let shortcut = Event::KeyDown {
        keypad: false,
        key: Key::Character('r'),
        modifiers: Modifiers {
            alt: true,
            ..Default::default()
        },
    };
    host.dispatch(&Event::ContextMenu { pos });
    assert!(!host.widget.is_open());
    assert!(!host.dispatch(&shortcut).handled);
    layers.borrow_mut().remove(id);
    assert!(host.dispatch(&shortcut).handled);
    assert_eq!(host.widget.take_action().as_deref(), Some("remove"));
}

#[test]
fn standard_menu_roles_keep_their_ids_labels_and_shortcuts() {
    assert_eq!(MenuRole::ALL.len(), 15);
    for role in MenuRole::ALL {
        assert_eq!(MenuRole::from_id(role.id()), Some(role));
        assert!(role.id().starts_with("rusty.role."));
        let NativeMenuItem::Action {
            id,
            label,
            shortcut,
            enabled,
            checked,
        } = NativeMenuItem::role(role, "Symbiotes")
        else {
            panic!("A role is an action");
        };
        assert_eq!(id, role.id());
        assert_eq!(label, role.label("Symbiotes"));
        assert_eq!(shortcut.as_deref(), role.shortcut());
        assert!(enabled && !checked);
    }
    assert_eq!(MenuRole::from_id("open"), None);
    assert_eq!(MenuRole::About.label("Symbiotes"), "About Symbiotes");
    assert_eq!(MenuRole::Hide.label("Symbiotes"), "Hide Symbiotes");
    assert_eq!(MenuRole::HideOthers.label("Symbiotes"), "Hide Others");
    assert_eq!(MenuRole::ShowAll.label("Symbiotes"), "Show All");
    assert_eq!(MenuRole::BringAllToFront.label("x"), "Bring All to Front");
    assert_eq!(MenuRole::HideOthers.shortcut(), Some("Alt+Cmd+H"));
    assert_eq!(MenuRole::Redo.shortcut(), Some("Shift+Cmd+Z"));
    assert_eq!(
        MenuRole::PasteAndMatchStyle.shortcut(),
        Some("Alt+Shift+Cmd+V")
    );
    assert_eq!(MenuRole::Delete.shortcut(), None);
    assert_eq!(MenuRole::Zoom.shortcut(), None);
    // Edit roles reach the focused editor as the shortcut it already handles.
    let copy = MenuRole::Copy.key_event().expect("copy key");
    assert!(
        matches!(copy, Event::KeyDown { key: Key::Character('c'), modifiers, .. } if modifiers.meta && !modifiers.shift)
    );
    let redo = MenuRole::Redo.key_event().expect("redo key");
    assert!(
        matches!(redo, Event::KeyDown { key: Key::Character('z'), modifiers, .. } if modifiers.meta && modifiers.shift)
    );
    assert!(matches!(
        MenuRole::Delete.key_event(),
        Some(Event::KeyDown {
            key: Key::Delete,
            ..
        })
    ));
    assert!(MenuRole::About.key_event().is_none());
    assert!(MenuRole::Minimize.key_event().is_none());
}

#[test]
fn guarded_close_and_quit_requests_use_reserved_menu_actions() {
    assert_ne!(CLOSE_REQUESTED, QUIT_REQUESTED);
    assert!(MenuRole::from_id(CLOSE_REQUESTED).is_none());
    assert!(MenuRole::from_id(QUIT_REQUESTED).is_none());
    // Without a native application the dock menu cannot be installed.
    #[cfg(not(target_os = "macos"))]
    assert!(install_dock_menu(&NativeMenu::new("Dock", vec![])).is_err());
}
