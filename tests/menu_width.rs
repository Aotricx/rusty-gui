//! Menus are as wide as their icon column, longest label, shortcut and padding together.

#![allow(clippy::unwrap_used)]

use rusty_gui::widgets::context_menu::{ContextMenu, MenuBar};
use rusty_gui::{platform::headless::HeadlessHost, scene::Primitive, *};

/// Labels of many widths: one unlucky fraction of a pixel is enough to cut a word.
const LABELS: [&str; 9] = [
    "Open in system browser",
    "Copy",
    "Copy link address",
    "Move to the archive folder",
    "Always open links from this site in a private window",
    "Reveal in the file manager",
    "WWWWWWWWWWWWWWWWWWWWWWWW",
    "iiiiiiiiiiiiiiiiiiiiiiiiiiiiiiiiiiiiiiiiiiiiiiii",
    "Ångström, Δεδομένα",
];

fn themes() -> [Theme; 4] {
    let dense = |mut theme: Theme| {
        theme.spacing = Spacing::for_density(Density::Compact);
        theme
    };
    [
        Theme::default_dark(),
        Theme::default_light(),
        dense(Theme::default_dark()),
        dense(Theme::default_light()),
    ]
}

fn modes(mut test: impl FnMut(&Theme, bool)) {
    for theme in themes() {
        for compact in [false, true] {
            test(&theme, compact);
        }
    }
}

fn item(label: &str, hint: Option<&str>, danger: bool, disabled: bool) -> MenuItem {
    MenuItem::Action {
        id: label.into(),
        label: label.into(),
        shortcut_hint: hint.map(Into::into),
        danger,
        disabled,
    }
}

/// A run of text on screen: what it says and the space it takes.
fn runs<W: Widget>(host: &mut HeadlessHost<W>) -> Vec<(String, Rect)> {
    let scene = host.record_scene();
    scene
        .commands
        .iter()
        .filter_map(|cmd| match &cmd.primitive {
            Primitive::TextRun(t) => {
                let size = font::measure_text(&t.text, t.font_size, t.weight);
                Some((
                    t.text.to_string(),
                    Rect::new(t.origin.x, t.origin.y, size.width, size.height),
                ))
            }
            _ => None,
        })
        .collect()
}

fn overlay<W: Widget>(host: &mut HeadlessHost<W>) -> LayoutNode {
    host.layout()
        .children
        .into_iter()
        .find(|n| n.role == WidgetRole::Overlay)
        .unwrap()
}

/// Every label is whole, clear of the icon column and its shortcut, and inside the padding.
fn check<W: Widget>(
    host: &mut HeadlessHost<W>,
    items: &[MenuItem],
    icons: bool,
    theme: &Theme,
    what: &str,
) {
    assert!(host.audit().is_empty(), "{what}: {:?}", host.audit());
    let menu = overlay(host);
    let runs = runs(host);
    let s = theme.spacing;
    for (row, item) in menu.children.iter().zip(items) {
        let MenuItem::Action {
            label,
            shortcut_hint,
            ..
        } = item
        else {
            continue;
        };
        let inside = |text: &str| {
            runs.iter()
                .find(|(t, r)| t == text && row.bounds.contains(r.center()))
                .map(|(_, r)| *r)
        };
        let shown = inside(label).unwrap_or_else(|| {
            panic!("{what}: {label:?} is cut: {runs:?}");
        });
        let column = if icons { s.s6 } else { 0. };
        let slack = 0.01;
        assert!(shown.x + slack >= row.bounds.x + s.s3 + column, "{what}");
        assert!(shown.right() <= row.bounds.right() - s.s3 + slack, "{what}");
        if let Some(hint) = shortcut_hint {
            let hint = inside(hint).unwrap_or_else(|| panic!("{what}: no shortcut on {label:?}"));
            assert!(shown.right() + s.s3 <= hint.x + slack, "{what}: {label:?}");
            assert!(hint.right() <= row.bounds.right() - s.s3 + slack, "{what}");
        }
    }
}

fn open_context(
    items: &[MenuItem],
    icons: &[&str],
    theme: &Theme,
    compact: bool,
) -> HeadlessHost<ContextMenu<Button>> {
    let mut menu = ContextMenu::new(Button::new("Options"), items.to_vec());
    for id in icons {
        menu = menu.with_icon(*id, IconName::Link);
    }
    menu.set_viewport(Rect::new(0., 0., 900., 700.));
    let mut host = HeadlessHost::new(menu, theme.clone(), 900, 700, 2., compact);
    let pos = host.layout().bounds.center();
    assert!(host.dispatch(&Event::ContextMenu { pos }).handled);
    host
}

#[test]
fn every_label_fits_beside_its_icon_and_shortcut() {
    modes(|theme, compact| {
        for label in LABELS {
            for hint in [None, Some("Shift+Cmd+B")] {
                for icon in [true, false] {
                    let items = [item(label, hint, false, false)];
                    let icons: &[&str] = if icon { &[label] } else { &[] };
                    let mut host = open_context(&items, icons, theme, compact);
                    let what = format!("{label:?} {hint:?} icon {icon} compact {compact}");
                    check(&mut host, &items, icon, theme, &what);
                }
            }
        }
    });
}

#[test]
fn state_marks_reserve_the_same_column_as_icons() {
    modes(|theme, compact| {
        for (danger, disabled) in [(true, false), (false, true)] {
            let items = [
                item("Open in system browser", Some("Cmd+O"), false, false),
                MenuItem::Separator,
                item("Delete this conversation", None, danger, disabled),
            ];
            let mut host = open_context(&items, &[], theme, compact);
            check(&mut host, &items, true, theme, "marks");
        }
    });
}

#[test]
fn an_icon_column_is_only_as_wide_as_the_icons_need() {
    modes(|theme, compact| {
        let items = [item(LABELS[4], None, false, false)];
        let width = |icons: &[&str]| {
            overlay(&mut open_context(&items, icons, theme, compact))
                .bounds
                .width
        };
        assert_eq!(width(&[LABELS[4]]) - width(&[]), theme.spacing.s6);
    });
}

#[test]
fn menu_bar_lists_and_menu_buttons_fit_their_labels_too() {
    modes(|theme, compact| {
        let items: Vec<_> = LABELS
            .iter()
            .enumerate()
            .map(|(i, l)| item(l, (i % 2 == 0).then_some("Cmd+K"), i == 3, false))
            .collect();
        let mut bar = MenuBar::new([("File", items.clone())]);
        bar.set_viewport(Rect::new(0., 0., 900., 700.));
        let mut host = HeadlessHost::new(bar, theme.clone(), 900, 700, 2., compact);
        host.focused = Some(host.widget.id());
        let enter = Event::KeyDown {
            keypad: false,
            key: Key::Enter,
            modifiers: Modifiers::default(),
        };
        assert!(host.dispatch(&enter).handled);
        check(&mut host, &items, true, theme, "menu bar");

        let mut button = MenuButton::new("Actions", items.clone());
        button.set_viewport(Rect::new(0., 0., 900., 700.));
        let mut host = HeadlessHost::new(button, theme.clone(), 900, 700, 2., compact);
        host.focused = Some(host.widget.id());
        let down = Event::KeyDown {
            keypad: false,
            key: Key::ArrowDown,
            modifiers: Modifiers::default(),
        };
        assert!(host.dispatch(&down).handled);
        host.step_tick(300.);
        check(&mut host, &items, false, theme, "menu button");
    });
}

#[test]
fn a_menu_wider_than_the_window_shortens_the_label_and_keeps_its_name() {
    modes(|theme, compact| {
        let items = [item(LABELS[4], Some("Cmd+B"), false, false)];
        let menu = ContextMenu::new(Button::new("Options"), items.to_vec())
            .with_icon(LABELS[4], IconName::Link);
        let mut host = HeadlessHost::new(menu, theme.clone(), 240, 320, 2., compact);
        host.widget.set_viewport(Rect::new(0., 0., 240., 320.));
        let pos = host.layout().bounds.center();
        assert!(host.dispatch(&Event::ContextMenu { pos }).handled);
        assert!(host.audit().is_empty(), "{:?}", host.audit());
        let menu = overlay(&mut host);
        assert!(menu.bounds.right() <= 240.);
        assert_eq!(menu.children[0].label, LABELS[4]);
        assert!(runs(&mut host).iter().any(|(t, _)| t.ends_with('…')));
    });
}

#[test]
#[ignore = "writes 2x visual checks in the private evidence directory"]
fn inspect_menus() -> std::io::Result<()> {
    std::fs::create_dir_all(".private/evidence")?;
    for (name, theme) in [
        ("light", Theme::default_light()),
        ("dark", Theme::default_dark()),
    ] {
        for compact in [false, true] {
            let items = [
                item("Open in system browser", None, false, false),
                item("Copy link address", Some("Shift+Cmd+C"), false, false),
                item("Save link as", None, false, true),
                MenuItem::Separator,
                item("Remove this link from the page", None, true, false),
            ];
            let icons = ["Open in system browser", "Copy link address"];
            let mut host = open_context(&items, &icons, &theme, compact);
            for _ in 0..3 {
                host.step_tick(300.);
            }
            let mode = if compact { "compact" } else { "desktop" };
            host.render_to_png(format!(".private/evidence/menu-{name}-{mode}.png"))?;
        }
    }
    Ok(())
}
