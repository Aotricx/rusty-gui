//! File collection interaction, reflow, clipping and virtualized layout tests.
use rusty_gui::{platform::headless::HeadlessHost, scene::ImageData, *};
use std::sync::Arc;

fn entries(n: usize) -> Vec<FileItem> {
    let image = ImageData::new(4, 2, vec![255; 32]).map(Arc::new);
    (0..n)
        .map(|i| FileItem {
            name: format!("Workspace snapshot {i} — personal notes.png"),
            folder: i == 0,
            detail: "423 KB".into(),
            modified: "Mar 21, 2026".into(),
            thumbnail: if i % 3 == 1 { image.clone() } else { None },
        })
        .collect()
}
fn key(key: Key) -> Event {
    Event::KeyDown {
        keypad: false,
        key,
        modifiers: Modifiers::default(),
    }
}
fn click(h: &mut HeadlessHost<FileCollection>, from: Point, to: Point) {
    h.dispatch(&Event::PointerDown {
        pos: from,
        button: MouseButton::Left,
        modifiers: Modifiers::default(),
    });
    h.dispatch(&Event::PointerUp {
        pos: to,
        button: MouseButton::Left,
        modifiers: Modifiers::default(),
    });
}
fn host(compact: bool) -> HeadlessHost<FileCollection> {
    HeadlessHost::new(
        FileCollection::new(entries(33)),
        Theme::default_dark(),
        320,
        300,
        2.,
        compact,
    )
    .with_padding(Insets::ZERO)
}

#[test]
fn a_tap_opens_on_a_phone_and_a_double_click_on_a_computer() {
    for compact in [true, false] {
        let mut h = host(compact);
        let root = h.layout();
        let a = root.children[0].bounds;
        let b = root.children[1].bounds;
        click(&mut h, a.center(), b.center());
        assert_eq!(h.widget.selected(), None);
        let gap = Point::new(a.right(), a.center().y);
        click(&mut h, gap, gap);
        assert_eq!(h.widget.selected(), None);
        click(&mut h, b.center(), b.center());
        assert_eq!(h.widget.selected(), Some(1));
        assert_eq!(h.widget.take_opened(), compact.then_some(1));
        h.dispatch(&Event::MultiClick {
            pos: b.center(),
            button: MouseButton::Left,
            count: 2,
            modifiers: Modifiers::default(),
        });
        // On a phone the first tap opened it already.
        assert_eq!(h.widget.take_opened(), (!compact).then_some(1));
        assert_eq!(h.widget.take_opened(), None);
        h.widget.set_disabled(true);
        click(&mut h, a.center(), a.center());
        h.dispatch(&key(Key::Enter));
        assert_eq!(h.widget.selected(), Some(1));
        assert_eq!(h.widget.take_opened(), None);
    }
}

#[test]
fn keyboard_reveals_wraps_and_switches_modes() {
    let mut h = host(false);
    let root = h.layout();
    let pos = root.children[0].bounds.center();
    click(&mut h, pos, pos);
    h.dispatch(&key(Key::ArrowRight));
    h.dispatch(&key(Key::ArrowDown));
    let columns = root
        .children
        .iter()
        .take_while(|n| n.bounds.y == root.children[0].bounds.y)
        .count();
    assert_eq!(h.widget.selected(), Some(columns + 1));
    h.dispatch(&key(Key::End));
    h.dispatch(&key(Key::Character(' ')));
    assert_eq!(h.widget.take_opened(), Some(32));
    h.widget.set_layout(FileLayout::List);
    let n = h.layout();
    let end = n.children.last().unwrap();
    assert!(end.label.contains("snapshot 32 "));
    assert!(end.bounds.bottom() <= h.height as f32);
    h.dispatch(&key(Key::Home));
    h.dispatch(&key(Key::ArrowDown));
    h.dispatch(&key(Key::Enter));
    assert_eq!(h.widget.take_opened(), Some(1));
    h.widget.set_items(vec![]);
    h.widget.select(Some(8));
    assert_eq!(h.widget.selected(), None);
    assert!(h.audit().is_empty());
    assert!(!h.dispatch(&key(Key::End)).handled);
}

#[test]
fn virtualized_rows_keep_full_names_and_receive_assistive_actions() {
    let mut h = host(true);
    h.widget.set_items(entries(10_000));
    let n = h.layout();
    assert!(n.children.len() < 20);
    assert!(
        h.perform_accessibility_action(n.children[1].id, &AccessAction::Press)
            .handled
    );
    assert_eq!(h.widget.take_opened(), Some(1));
    let scroll = Event::Scroll {
        pos: n.bounds.center(),
        delta_x: 0.,
        delta_y: 146.,
        modifiers: Modifiers::default(),
    };
    assert!(h.dispatch(&scroll).handled);
    assert!(h.layout().children[0].label != n.children[0].label);
    h.widget.select(Some(9999));
    let tree = h.layout();
    assert!(
        tree.children
            .last()
            .unwrap()
            .label
            .contains("snapshot 9999 ")
    );
    assert!(!h.dispatch(&scroll).handled);
}

#[test]
fn grid_list_theme_density_and_viewport_matrix() {
    for mode in [ThemeMode::Dark, ThemeMode::Light] {
        for density in [Density::Compact, Density::Comfortable] {
            let theme = ThemeSelection {
                mode,
                density,
                ..ThemeSelection::default()
            }
            .build_theme();
            for compact in [true, false] {
                for layout in [FileLayout::Grid, FileLayout::List] {
                    for width in [256, 320, 390, 480, 1000] {
                        let mut h = HeadlessHost::new(
                            FileCollection::new(entries(83)),
                            theme.clone(),
                            width,
                            260,
                            2.,
                            compact,
                        )
                        .with_padding(Insets::ZERO);
                        h.widget.set_layout(layout);
                        for i in [0, 42, 82] {
                            h.widget.select(Some(i));
                            let issues = h.audit();
                            assert!(issues.is_empty(), "{layout:?} {width}: {issues:?}");
                            let n = h.layout();
                            let selected = n
                                .children
                                .iter()
                                .find(|x| x.label.contains(&format!("snapshot {i} ")))
                                .unwrap();
                            assert!(selected.bounds.y >= 0. && selected.bounds.bottom() <= 260.);
                            for pair in n.children.windows(2) {
                                let (a, b) = (pair[0].bounds, pair[1].bounds);
                                assert!(
                                    b.x - a.right() >= theme.spacing.touch_gap - 0.001
                                        || b.y - a.bottom() >= theme.spacing.touch_gap - 0.001
                                );
                            }
                        }
                    }
                }
            }
        }
    }
}
fn files(names: &[&str]) -> Vec<FileItem> {
    let item = |name: &&str| FileItem {
        name: (*name).to_owned(),
        folder: false,
        detail: "4 KB".into(),
        modified: "Mar 21, 2026".into(),
        thumbnail: None,
    };
    names.iter().map(item).collect()
}
fn hold(files: Vec<FileItem>) -> HeadlessHost<FileCollection> {
    let theme = Theme::default_dark();
    let mut h = HeadlessHost::new(FileCollection::new(files), theme, 640, 300, 1., false);
    h.focused = Some(h.widget.id());
    h.layout();
    h
}

#[test]
fn typing_the_beginning_of_a_name_goes_to_it() {
    let mut h = hold(files(&[
        "Budget.xlsx",
        "Plan A.md",
        "Plan B.md",
        "Report.pdf",
        "Résumé.pdf",
    ]));
    let mut typed = |text: &str| {
        for ch in text.chars() {
            h.dispatch(&key(Key::Character(ch)));
        }
        let at = h.widget.selected();
        h.dispatch(&Event::Tick { dt_ms: 1500. });
        (at, h.widget.take_opened())
    };
    // A space inside a name belongs to it. Alone it opens, as before.
    assert_eq!(typed("plan b"), (Some(2), None));
    assert_eq!(typed("rés"), (Some(4), None));
    // The same letter goes from one to the next.
    assert_eq!(typed("pp"), (Some(2), None));
    assert_eq!(typed("x"), (Some(2), None));
    assert_eq!(typed(" "), (Some(2), Some(2)));
}

#[test]
fn a_mouse_pulls_the_scroll_bar_to_the_last_of_many_files() {
    let mut h = hold(entries(5000));
    let last = |h: &mut HeadlessHost<FileCollection>| {
        let node = h.layout();
        node.children.last().map(|n| n.label.clone())
    };
    let button = MouseButton::Left;
    let modifiers = Modifiers::default();
    let area = h.layout().bounds;
    let pos = Point::new(area.right() - 4., area.y + 8.);
    h.dispatch(&Event::PointerDown {
        pos,
        button,
        modifiers,
    });
    // The pointer may leave the bar on the way.
    let end = Point::new(pos.x - 200., pos.y + 600.);
    h.dispatch(&Event::PointerMove(end));
    assert!(last(&mut h).is_some_and(|name| name.contains(" 4999 ")));
    h.dispatch(&Event::PointerUp {
        pos: end,
        button,
        modifiers,
    });
    assert_eq!(h.widget.selected(), None);
    h.dispatch(&Event::PointerMove(pos));
    assert!(last(&mut h).is_some_and(|name| name.contains(" 4999 ")));
}

#[test]
fn a_file_that_is_added_does_not_move_what_is_looked_at() {
    let mut h = hold(entries(500));
    h.widget.select(Some(300));
    let seen = h.layout().children[0].bounds;
    let mut more = entries(500);
    more.push(files(&["Zebra.png"]).remove(0));
    h.widget.update_items(more);
    assert_eq!(h.layout().children[0].bounds, seen);
    assert_eq!(h.widget.selected(), Some(300));
    // Removed: nothing is selected instead of the wrong file.
    h.widget.update_items(entries(200));
    h.layout();
    assert_eq!(h.widget.selected(), None);
}

#[test]
fn keyed_context_uses_the_hit_item_after_scrolling_and_survives_rename() {
    for theme in [Theme::default_dark(), Theme::default_light()] {
        for compact in [false, true] {
            for layout in [FileLayout::Grid, FileLayout::List] {
                let mut view = FileCollection::new(vec![]);
                view.set_layout(layout);
                let count =
                    if compact && layout == FileLayout::Grid && theme.mode == ThemeMode::Dark {
                        100_000
                    } else {
                        512
                    };
                view.set_keyed(
                    entries(count)
                        .into_iter()
                        .enumerate()
                        .map(|(i, f)| (i.to_string(), f)),
                );
                view.select(Some(0));
                let mut h = HeadlessHost::new(
                    view,
                    theme.clone(),
                    if compact { 320 } else { 680 },
                    448,
                    1.,
                    compact,
                );
                assert!(h.audit().is_empty(), "{:?}", h.audit());
                h.dispatch(&Event::Scroll {
                    pos: h.viewport().center(),
                    delta_x: 0.,
                    delta_y: 1820.,
                    modifiers: Default::default(),
                });
                let layout = h.layout();
                let row = &layout.children[1];
                let p = row.bounds.center();
                let target = h.widget.item_at(p).unwrap();
                assert_ne!(target.index, 0);
                assert_eq!(
                    h.widget.bounds_for(target.key.as_deref().unwrap()),
                    Some(target.bounds)
                );
                assert_eq!(h.widget.item_at(Point::new(row.bounds.right(), p.y)), None);
                assert_eq!(h.widget.item_at(Point::new(p.x, layout.bounds.y)), None);
                h.dispatch(&Event::PointerDown {
                    pos: p,
                    button: MouseButton::Right,
                    modifiers: Default::default(),
                });
                assert_eq!(h.widget.take_context(), Some(target.clone()));
                h.dispatch(&Event::ContextMenu { pos: p });
                assert!(
                    h.widget.take_context().is_none(),
                    "one request per native click"
                );
                assert_eq!(h.widget.take_opened(), None);
                let key = target.key.unwrap();
                let mut files = entries(2);
                files[1].name = "Revised notes.md".into();
                h.widget.set_keyed([
                    ("other".into(), files[0].clone()),
                    (key.clone(), files[1].clone()),
                ]);
                let tree = h.accessibility_tree();
                assert_eq!(h.widget.selected_key(), Some(key.as_str()));
                assert_eq!(h.widget.selected(), Some(1));
                let renamed = tree.find_by_name("Revised notes.md").unwrap();
                assert_eq!(renamed.id, row.id);
                h.press_key(Key::MENU);
                assert_eq!(h.widget.take_context().unwrap().bounds, renamed.bounds);
                h.perform_accessibility_action(renamed.id, &AccessAction::ShowMenu);
                assert_eq!(h.widget.take_context().unwrap().index, 1);
                h.dispatch(&Event::LongPress {
                    pos: renamed.bounds.center(),
                });
                assert_eq!(h.widget.take_context().unwrap().index, 1);
                assert_eq!(h.widget.take_opened(), None);
                h.widget.set_items(vec![]);
                assert_eq!(h.widget.selected_key(), None);
                assert!(h.audit().is_empty());
            }
        }
    }
}

#[test]
fn a_keyed_refresh_does_not_pull_the_reader_back_to_an_offscreen_selection() {
    let mut h = host(false);
    let folder = || {
        entries(200)
            .into_iter()
            .enumerate()
            .map(|(i, file)| (i.to_string(), file))
    };
    h.widget.set_keyed(folder());
    let p = h.layout().children[0].bounds.center();
    click(&mut h, p, p);
    h.dispatch(&Event::Scroll {
        pos: p,
        delta_x: 0.,
        delta_y: 1800.,
        modifiers: Default::default(),
    });
    let visible = h.layout().children[1].id;
    assert!(h.widget.bounds_for("0").is_none());
    h.widget.set_keyed(folder());
    assert_eq!(h.layout().children[1].id, visible);
    assert_eq!(h.widget.selected_key(), Some("0"));
}

#[test]
fn a_large_text_phone_list_distinguishes_numbered_files() {
    let render = |number| {
        let mut files = FileCollection::new(vec![]);
        files.set_layout(FileLayout::List);
        files.set_keyed([(
            "log",
            FileItem {
                name: format!("Log {number}"),
                folder: false,
                modified: "Today".into(),
                detail: "2 KB".into(),
                thumbnail: None,
            },
        )]);
        let mut h = HeadlessHost::new(
            files,
            Theme::default_light().with_text_scale(2.),
            320,
            240,
            2.,
            true,
        );
        assert!(h.audit().is_empty());
        h.render().data
    };
    assert!(render(99998) != render(99999));
}
