//! File browser navigation, async replies and responsive geometry.
use rusty_gui::{platform::headless::HeadlessHost, *};

fn browser() -> FileBrowser {
    FileBrowser::new(
        "Workspace",
        vec![
            BrowserEntry::folder(
                "Projects",
                vec![
                    BrowserEntry::folder(
                        "Session with a very long name",
                        vec![BrowserEntry::file(
                            "note.txt",
                            "8 B",
                            FileContent::Text("Hello".into()),
                        )],
                    ),
                    BrowserEntry::file("Map.md", "20 B", FileContent::Markdown("# Survey".into())),
                ],
            ),
            BrowserEntry::lazy_folder("Inbox"),
            BrowserEntry::lazy_file("Readme.txt", "1 KB"),
        ],
    )
}
fn find<'a>(n: &'a LayoutNode, s: &str) -> Option<&'a LayoutNode> {
    if n.label == s {
        Some(n)
    } else {
        n.children.iter().find_map(|c| find(c, s))
    }
}
fn key(h: &mut HeadlessHost<FileBrowser>, key: Key) {
    h.dispatch(&Event::KeyDown {
        keypad: false,
        key,
        modifiers: Modifiers::default(),
    });
    h.layout();
}
fn click(h: &mut HeadlessHost<FileBrowser>, s: &str) {
    let p = find(&h.layout(), s)
        .unwrap_or_else(|| panic!("missing {s}"))
        .bounds
        .center();
    let button = MouseButton::Left;
    let modifiers = Modifiers::default();
    h.dispatch(&Event::PointerDown {
        pos: p,
        button,
        modifiers,
    });
    h.dispatch(&Event::PointerUp {
        pos: p,
        button,
        modifiers,
    });
    h.layout();
}
#[test]
fn browse_history_branching_search_and_preview() {
    let mut h = HeadlessHost::new(browser(), Theme::default_light(), 1050, 640, 2., false);
    assert!(h.widget.open("Workspace/Projects"));
    click(&mut h, "List view");
    click(&mut h, "Search");
    h.dispatch(&Event::TextInput("MAP".into()));
    assert_eq!(h.widget.visible_count(), 1);
    click(&mut h, "Clear search");
    assert_eq!(h.widget.visible_count(), 2);
    assert!(h.widget.open("Workspace/Projects/Map.md"));
    assert!(h.widget.previewing().is_some());
    click(&mut h, "Close preview");
    assert!(h.widget.previewing().is_none());
    click(&mut h, "Back");
    assert_eq!(h.widget.current_path(), "Workspace");
    click(&mut h, "Forward");
    assert_eq!(h.widget.current_path(), "Workspace/Projects");
    click(&mut h, "Up one folder");
    assert!(h.widget.open("Workspace/Inbox"));
    assert_eq!(
        h.widget.take_request(),
        Some(BrowserRequest::Folder("Workspace/Inbox".into()))
    );
    h.widget.supply_folder(
        "Workspace/Inbox",
        vec![BrowserEntry::lazy_file("Hello.txt", "16 B")],
    );
    assert_eq!(h.widget.visible_count(), 1);
    assert!(!h.widget.forward());
    assert!(h.widget.open("Workspace/Inbox/Hello.txt"));
    assert_eq!(
        h.widget.take_request(),
        Some(BrowserRequest::Preview("Workspace/Inbox/Hello.txt".into()))
    );
    h.widget.open("Workspace/Readme.txt");
    h.widget.supply_preview(
        "Workspace/Inbox/Hello.txt",
        FileContent::Text("late".into()),
    );
    assert_eq!(h.widget.previewing(), Some("Workspace/Readme.txt"));
    key(&mut h, Key::Escape);
    assert_eq!(h.widget.previewing(), None);
}
#[test]
fn folder_tree_and_browser_audit_at_breakpoints() {
    for mode in [ThemeMode::Dark, ThemeMode::Light] {
        for density in [Density::Compact, Density::Comfortable] {
            for (w, compact) in [
                (320, true),
                (390, true),
                (600, true),
                (900, false),
                (1200, false),
            ] {
                let t = ThemeSelection {
                    mode,
                    density,
                    corners: CornerStyle::Circle,
                    ..Default::default()
                }
                .build_theme();
                let mut h = HeadlessHost::new(browser(), t, w, 660, 2., compact)
                    .with_padding(Insets::all(12.));
                for path in [
                    "Workspace",
                    "Workspace/Projects/Session with a very long name",
                    "Workspace/Projects/Session with a very long name/note.txt",
                ] {
                    assert!(h.widget.open(path));
                    let problems = h.audit();
                    assert!(
                        problems.is_empty(),
                        "{w} {mode:?} {density:?} {path}: {problems:?}"
                    );
                    if w <= 390 {
                        click(&mut h, "Folders");
                        assert!(find(&h.layout(), "FileTree").is_some());
                        assert!(h.audit().is_empty());
                        click(&mut h, "Folders");
                    }
                }
            }
        }
    }
}

#[test]
fn loading_failure_can_be_retried_and_tree_tracks_directory() {
    let mut h = HeadlessHost::new(
        FileBrowser::lazy("Project"),
        Theme::default_dark(),
        1024,
        680,
        2.,
        false,
    );
    assert_eq!(
        h.widget.take_request(),
        Some(BrowserRequest::Folder("Project".into()))
    );
    h.widget.fail_folder("Project", "Could not read folder");
    assert!(find(&h.layout(), "Could not read folder").is_some());
    h.widget.open("Project");
    assert_eq!(
        h.widget.take_request(),
        Some(BrowserRequest::Folder("Project".into()))
    );
    h.widget.supply_folder(
        "Project",
        vec![BrowserEntry::folder(
            "Design",
            vec![BrowserEntry::file("Map.png", "10 KB", FileContent::Unknown)],
        )],
    );
    assert!(h.widget.open("Project/Design"));
    assert_eq!(find(&h.layout(), "FileTree").unwrap().children.len(), 3);
}

#[test]
fn hostile_and_repeated_names_never_reach_a_request() {
    let hostile = ["../..", "a/b", "a\\b", "..", ".", "", "line\nbreak"];
    let mut h = HeadlessHost::new(
        FileBrowser::lazy("Project"),
        Theme::default_dark(),
        1024,
        680,
        2.,
        false,
    );
    h.widget.take_request();
    let mut entries: Vec<_> = hostile
        .iter()
        .map(|name| BrowserEntry::lazy_file(*name, "1 B"))
        .collect();
    entries.extend(hostile.iter().map(|name| BrowserEntry::lazy_folder(*name)));
    entries.push(BrowserEntry::lazy_file("ok.txt", "1 B"));
    entries.push(BrowserEntry::lazy_file("ok.txt", "2 B"));
    h.widget.supply_folder("Project", entries);
    assert_eq!(h.widget.visible_count(), 1);
    for name in hostile {
        assert!(!h.widget.open(&format!("Project/{name}")), "{name:?}");
    }
    assert_eq!(h.widget.take_request(), None);
}
#[test]
fn a_disguised_name_is_listed_with_the_disguise_spelled_out() {
    let entries = vec![BrowserEntry::lazy_file("invoice\u{202E}fdp.exe", "1 B")];
    let mut h = HeadlessHost::new(
        FileBrowser::new("Project", entries),
        Theme::default_dark(),
        1024,
        680,
        2.,
        false,
    );
    assert_eq!(h.widget.visible_count(), 1);
    let tree = h.accessibility_tree();
    assert!(
        format!("{tree:?}").contains("invoice<U+202E>fdp.exe"),
        "{tree:#?}"
    );
}
#[test]
fn a_root_name_is_reduced_to_one_component() {
    let h = FileBrowser::new("../secret/Project", vec![]);
    assert_eq!(h.current_path(), "Project");
}
#[test]
fn a_failed_load_elsewhere_and_a_failed_preview_say_why() {
    let mut h = HeadlessHost::new(browser(), Theme::default_dark(), 1050, 640, 2., false);
    assert!(h.widget.open("Workspace/Inbox"));
    h.widget.take_request();
    assert!(h.widget.open("Workspace/Projects"));
    h.widget.fail_folder("Workspace/Inbox", "Permission denied");
    assert!(find(&h.layout(), "Workspace/Inbox: Permission denied").is_some());
    assert!(find(&h.layout(), "Inbox, failed to load: Permission denied").is_some());
    assert!(h.audit().is_empty());

    assert!(h.widget.open("Workspace/Readme.txt"));
    h.widget.take_request();
    let loading = h.render().data;
    h.widget
        .fail_preview("Workspace/Readme.txt", "Could not read file");
    assert!(h.render().data != loading);
}
#[test]
fn word_movement_keys_in_search_keep_the_folder() {
    let mut h = HeadlessHost::new(browser(), Theme::default_dark(), 1050, 640, 2., false);
    assert!(h.widget.open("Workspace/Projects"));
    click(&mut h, "Search");
    h.dispatch(&Event::TextInput("two words".into()));
    for (key, modifiers) in [
        (
            Key::ArrowLeft,
            Modifiers {
                alt: true,
                ..Default::default()
            },
        ),
        (
            Key::ArrowRight,
            Modifiers {
                alt: true,
                ..Default::default()
            },
        ),
    ] {
        h.dispatch(&Event::KeyDown {
            keypad: false,
            key,
            modifiers,
        });
        assert_eq!(h.widget.current_path(), "Workspace/Projects");
    }
}
#[test]
fn files_are_listed_as_people_count_and_going_back_returns_to_the_folder() {
    let mut names: Vec<BrowserEntry> = (1..=300)
        .rev()
        .map(|n| BrowserEntry::lazy_folder(format!("Week {n}")))
        .collect();
    names.push(BrowserEntry::lazy_file("scan 010.png", ""));
    names.push(BrowserEntry::lazy_file("Scan 9.png", ""));
    let mut h = HeadlessHost::new(
        FileBrowser::new("Home", names),
        Theme::default_dark(),
        1000,
        640,
        1.,
        false,
    );
    h.focused = Some(h.widget.id());
    let shown = |h: &mut HeadlessHost<FileBrowser>| {
        fn all(n: &LayoutNode, out: &mut Vec<(String, bool)>) {
            if let Some(file) = &n.semantics {
                if file.role == Some(AccessRole::ListBoxOption) {
                    out.push((n.label.clone(), file.states.selected == Some(true)));
                }
            }
            n.children.iter().for_each(|c| all(c, out));
        }
        let mut out = Vec::new();
        all(&h.layout(), &mut out);
        out
    };
    // The beginning of a name goes to it. The clock goes on after the key is let go.
    key(&mut h, Key::Character('s'));
    let up = h.dispatch(&Event::KeyUp {
        key: Key::Character('s'),
        modifiers: Modifiers::default(),
    });
    assert!(up.request_tick && h.widget.wants_tick());
    h.dispatch(&Event::Tick { dt_ms: 1500. });
    assert!(!h.widget.wants_tick());
    assert!(shown(&mut h).contains(&("Scan 9.png".into(), true)));
    key(&mut h, Key::Home);
    let first: Vec<String> = shown(&mut h).into_iter().map(|x| x.0).take(3).collect();
    assert_eq!(first, ["Week 1", "Week 2", "Week 3"]);
    // The tree beside the list has the same order.
    let tree = h.layout();
    let y = |name| find(&tree, name).map(|n| n.bounds.y);
    assert!(y("Week 1") < y("Week 2"), "{:?}", y("Week 2"));
    key(&mut h, Key::End);
    let end = shown(&mut h);
    assert_eq!(end[end.len() - 2].0, "Scan 9.png");
    assert_eq!(end[end.len() - 1].0, "scan 010.png");

    assert!(h.widget.open("Home/Week 250"));
    h.layout();
    assert!(h.widget.back());
    assert!(shown(&mut h).contains(&("Week 250".into(), true)));
    // Its content arrives late. The list stays where it is.
    h.widget.supply_folder("Home/Week 250", vec![]);
    assert!(shown(&mut h).contains(&("Week 250".into(), true)));
}
#[test]
fn the_back_gesture_of_a_phone_walks_out_of_folders_before_it_leaves() {
    use rusty_gui::platform::portable::PortableHost;
    let mut h = PortableHost::new(browser(), Theme::default_dark());
    h.resize(390., 844., 3., true);
    h.frame();
    assert!(!h.can_go_back(), "nothing was opened yet");
    assert!(h.host.widget.open("Workspace/Projects"));
    assert!(h.host.widget.open("Workspace/Projects/Map.md"));
    h.host.layout();
    for (path, file) in [("Workspace/Projects", true), ("Workspace", false)] {
        assert_eq!(h.host.widget.previewing().is_some(), file);
        assert!(h.can_go_back());
        assert!(h.go_back(BackPhase::Done).handled);
        h.host.layout();
        assert_eq!(h.host.widget.current_path(), path);
    }
    assert!(!h.can_go_back(), "the app itself is next");
}
