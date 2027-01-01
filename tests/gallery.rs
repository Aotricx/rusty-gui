//! Exercise the actual gallery, including the mapping between the fixed header and scrollable pages.
#[path = "../examples/gallery.rs"]
pub mod gallery;
use gallery::GalleryApp;
use rusty_gui::*;

type Host = rusty_gui::platform::headless::HeadlessHost<GalleryApp>;

fn mount(section: &str, mode: ThemeMode, compact: bool) -> Host {
    let app = GalleryApp::new(section, mode);
    let theme = app.active_theme.clone();
    Host::new(
        app,
        theme,
        if compact { 390 } else { 1200 },
        840,
        1.,
        compact,
    )
    .with_padding(Insets::all(0.))
}

fn find<'a>(node: &'a LayoutNode, label: &str) -> Option<&'a LayoutNode> {
    if node.label == label {
        Some(node)
    } else {
        node.children.iter().find_map(|n| find(n, label))
    }
}

fn bounds(host: &mut Host, label: &str) -> Rect {
    find(&host.layout(), label)
        .unwrap_or_else(|| panic!("Missing {label}"))
        .bounds
}

// Match the visible caption inside the navigation strip. Several pages
// contain controls with the same name as a tab (for example Calendar).
fn section_tab<'a>(root: &'a LayoutNode, route: &str) -> &'a LayoutNode {
    let (_, full, short) = gallery::SECTIONS
        .iter()
        .find(|&&(id, _, _)| id == route)
        .unwrap_or_else(|| panic!("Unknown section {route}"));
    find(root, "Tabs")
        .unwrap_or_else(|| panic!("Missing gallery navigation"))
        .children
        .iter()
        .find(|tab| tab.label == *full || tab.label == *short)
        .unwrap_or_else(|| panic!("Missing tab for {route}"))
}

fn press_tab(host: &mut Host, route: &str) {
    let root = host.layout();
    let strip = find(&root, "Tabs").unwrap().bounds;
    let page = section_tab(&root, route).bounds;
    if page.x < strip.x || page.right() > strip.right() {
        host.dispatch(&Event::Scroll {
            pos: strip.center(),
            delta_x: page.center().x - strip.center().x,
            delta_y: 0.,
            modifiers: Modifiers::default(),
        });
    }
    let pos = section_tab(&host.layout(), route).bounds.center();
    click_at(host, route, pos);
}

fn press(host: &mut Host, label: &str) {
    let pos = bounds(host, label).center();
    click_at(host, label, pos);
}

fn click_at(host: &mut Host, label: &str, pos: Point) {
    assert!(host.viewport().contains(pos), "{label} at {pos:?}");
    let button = MouseButton::Left;
    let modifiers = Modifiers::default();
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
    host.layout();
}

fn key(host: &mut Host, key: Key) {
    host.dispatch(&Event::KeyDown {
        keypad: false,
        key,
        modifiers: Modifiers::default(),
    });
    host.layout();
}

fn scroll(host: &mut Host, delta_y: f32) {
    host.dispatch(&Event::Scroll {
        pos: Point::new(4., 400.),
        delta_y,
        delta_x: 0.,
        modifiers: Modifiers::default(),
    });
    host.layout();
}

fn every_page_reflows_and_audits_at_both_scroll_limits(compact: bool) {
    for mode in [ThemeMode::Dark, ThemeMode::Light] {
        for (section, example) in [
            ("themes", "ThemeSelector"),
            ("controls", "Slider"),
            ("surfaces", "Table"),
            ("data", "ActivityRail"),
            ("overlays", "Open dialog"),
            ("composers", "Composer"),
            ("files", "ArtifactCard"),
            ("calendar", "Agenda"),
            ("email", "EmailView"),
            ("runs", "AgentRuns"),
            ("desktop", "DesktopView"),
            ("code", "ThreadSidebar"),
            ("browser", "FileBrowser"),
            ("characters", "Companion"),
            ("workbench", "ResponseCompare"),
            ("media", "PDF document"),
            ("voice", "Orb"),
            ("figures", "AnimatedNumber"),
            ("fields", "TagInput"),
            ("guides", "KanbanBoard"),
            ("agents", "Plan"),
            ("studio", "Availability"),
            ("charts", "SeriesChart"),
            ("scenes", "A day trip"),
            ("parts", "Map"),
            ("booking", "Map"),
            ("craft", "Pot on the wheel"),
            ("film", "Preview"),
            ("day", "Cards"),
        ] {
            let mut host = mount(section, mode, compact);
            if compact && matches!(section, "runs" | "desktop" | "browser" | "agents") {
                // This shorter example fits a tall phone. Exercise both
                // scroll limits on a shorter screen as well.
                host.height = 540;
            }
            let top = bounds(&mut host, example);
            let nav = bounds(&mut host, "Tabs");
            for delta in [0., 10000.] {
                scroll(&mut host, delta);
                let findings = host.audit();
                assert!(
                    findings.is_empty(),
                    "{section} {mode:?} {compact}: {findings:#?}"
                );
                // On a phone the page takes its header along.
                if !compact || delta == 0. {
                    assert_eq!(bounds(&mut host, "Tabs"), nav);
                }
            }
            let now = bounds(&mut host, example);
            if matches!(section, "booking" | "film" | "day") {
                // An app fits the window. Only its own pages scroll.
                assert_eq!(now.y, top.y);
            } else if compact {
                assert!(now.y < top.y, "{section}");
            }
        }
    }
}

#[test]
fn every_page_reflows_and_audits_at_both_scroll_limits_on_a_desktop() {
    every_page_reflows_and_audits_at_both_scroll_limits(false);
}

#[test]
fn every_page_reflows_and_audits_at_both_scroll_limits_on_a_phone() {
    every_page_reflows_and_audits_at_both_scroll_limits(true);
}

#[test]
fn a_route_can_open_a_section_in_a_named_preset() {
    for (index, preset) in BUILTIN_PRESETS.iter().enumerate() {
        for mode in [ThemeMode::Dark, ThemeMode::Light] {
            let app = GalleryApp::open(&format!("data@{}", preset.id), mode);
            let expected = Theme::generate(
                preset.name,
                preset.accent_hex,
                mode,
                preset.default_corners,
                Density::Comfortable,
            );
            assert_eq!(app.active_theme.palette, expected.palette, "{}", preset.id);
            assert_eq!(app.active_theme.radii, expected.radii, "{}", preset.id);
            assert_eq!(app.samples.selector.selection().preset_index, index);
            assert_eq!(app.samples.picker.hex(), preset.accent_hex);
            let theme = app.active_theme.clone();
            let mut host =
                Host::new(app, theme, 1200, 840, 1., false).with_padding(Insets::all(0.));
            // The header names the preset and the requested section is showing.
            assert!(find(&host.layout(), preset.name).is_some(), "{}", preset.id);
            assert!(find(&host.layout(), "Sparkline").is_some(), "{}", preset.id);
            assert!(host.audit().is_empty(), "{} {mode:?}", preset.id);
        }
    }
    // A bare section keeps the default preset. An unknown preset falls back to it.
    let default = ThemeSelection::default().build_theme();
    for route in ["data", "data@", "data@unknown"] {
        let app = GalleryApp::open(route, ThemeMode::Dark);
        assert_eq!(app.active_theme.palette, default.palette, "{route}");
        assert_eq!(app.active_theme.radii, default.radii, "{route}");
        assert_eq!(app.samples.selector.selection().preset_index, 0, "{route}");
    }
    // A missing or unknown section opens the controls, with or without a preset.
    for (route, preset) in [
        ("", "Lagoon"),
        ("unknown", "Lagoon"),
        ("unknown@ember", "Ember"),
    ] {
        let app = GalleryApp::open(route, ThemeMode::Dark);
        let theme = app.active_theme.clone();
        let mut host = Host::new(app, theme, 1200, 840, 1., false).with_padding(Insets::all(0.));
        assert!(find(&host.layout(), "Slider").is_some(), "{route}");
        assert!(find(&host.layout(), preset).is_some(), "{route}");
    }
}

#[test]
fn selector_picker_and_fixed_header_share_one_theme() {
    let mut h = mount("themes", ThemeMode::Dark, false);
    for (index, preset) in BUILTIN_PRESETS.iter().enumerate() {
        press(&mut h, preset.name);
        assert_eq!(h.widget.samples.selector.selection().preset_index, index);
        assert_eq!(h.widget.samples.picker.hex(), preset.accent_hex);
        assert!(h.audit().is_empty());
    }
    press(&mut h, "Square");
    press(&mut h, "Compact");
    press(&mut h, "Light");
    let selection = h.widget.samples.selector.selection();
    assert_eq!(
        (selection.mode, selection.corners, selection.density),
        (ThemeMode::Light, CornerStyle::Square, Density::Compact)
    );
    press(&mut h, "Saturation and brightness");
    let samples = &h.widget.samples;
    assert_eq!(
        samples.selector.selection().custom_accent,
        Some(samples.picker.hex())
    );
    assert_eq!(
        h.widget.active_theme.palette.accent,
        samples.selector.active_theme().palette.accent
    );
    press_tab(&mut h, "controls");
    press(&mut h, "Dark mode");
    assert_eq!(h.widget.active_theme.mode, ThemeMode::Dark);
    let image = h.render();
    assert_eq!(image.pixel(0, 0), h.widget.active_theme.palette.bg);
    press_tab(&mut h, "themes");
    press(&mut h, "Reset");
    assert_eq!(
        h.widget.samples.picker.hex(),
        BUILTIN_PRESETS[10].accent_hex
    );
}

#[test]
fn keyboard_navigation_and_live_progress() {
    let mut h = mount("themes", ThemeMode::Dark, false);
    press_tab(&mut h, "themes");
    key(&mut h, Key::ArrowRight);
    press(&mut h, "Slider");
    key(&mut h, Key::End);
    assert_eq!(h.widget.samples.progress.value(), 100.);
    press_tab(&mut h, "surfaces");
    press(&mut h, "Project");
    assert!(h.widget.samples.table.sort().is_some());
}

#[test]
fn overlays_capture_dismissal_and_guard_unsaved_changes() {
    let mut h = mount("overlays", ThemeMode::Dark, false);
    press(&mut h, "Actions");
    assert!(h.widget.samples.menu.is_open());
    key(&mut h, Key::Escape);
    assert!(!h.widget.samples.menu.is_open());
    press(&mut h, "Unsaved changes");
    press(&mut h, "Open dialog");
    assert!(h.widget.dialog.is_open());
    assert!(h.audit().is_empty());
    key(&mut h, Key::Escape);
    assert!(h.widget.dialog.is_guarding());
    key(&mut h, Key::ArrowRight);
    key(&mut h, Key::Enter);
    assert!(!h.widget.dialog.is_open());
    press(&mut h, "Open sheet");
    assert!(h.widget.sheet.is_open());
    assert!(h.audit().is_empty());
    key(&mut h, Key::Escape);
    assert!(!h.widget.sheet.is_open());
}

#[test]
fn opening_frame_has_complete_headings_and_balanced_status_rows() {
    let mut h = mount("surfaces", ThemeMode::Dark, false);
    for label in ["Card styles", "Project browser"] {
        let r = bounds(&mut h, label);
        assert!(r.y >= 840. || r.bottom() <= 840., "Clipped {label} {r:?}");
    }
    let mut h = mount("data", ThemeMode::Dark, false);
    let root = h.layout();
    let mut pills = Vec::new();
    fn collect(node: &LayoutNode, out: &mut Vec<Rect>) {
        if node.label == "StatusPill" {
            out.push(node.bounds);
        }
        for child in &node.children {
            collect(child, out);
        }
    }
    collect(&root, &mut pills);
    let last = pills.last().unwrap_or_else(|| panic!("No status samples"));
    assert_eq!(pills.iter().filter(|r| r.y == last.y).count(), 3);
}

#[test]
fn drags_change_the_seed_before_pointer_release_and_hex_edits_sync_back() {
    let mut h = mount("themes", ThemeMode::Dark, false);
    let shade = bounds(&mut h, "Saturation and brightness");
    let button = MouseButton::Left;
    let modifiers = Modifiers::default();
    h.dispatch(&Event::PointerDown {
        pos: shade.center(),
        button,
        modifiers,
    });
    let first = h.widget.samples.picker.hex();
    let pos = Point::new(shade.x + 12., shade.y + 12.);
    h.dispatch(&Event::PointerMove(pos));
    assert_ne!(first, h.widget.samples.picker.hex());
    assert_eq!(
        h.widget.active_theme,
        h.widget.samples.selector.active_theme()
    );
    h.dispatch(&Event::PointerUp {
        pos,
        button,
        modifiers,
    });
    press(&mut h, "Reset");
    press(&mut h, "TextBox(Custom accent)");
    h.dispatch(&Event::TextInput("#f0448c".into()));
    assert_eq!(h.widget.samples.picker.hex(), "#f0448c");
}

#[test]
fn popups_and_document_actions_are_operable() {
    let mut h = mount("controls", ThemeMode::Dark, false);
    press(&mut h, "Close Map");
    assert!(find(&h.layout(), "Close Map").is_none());
    press(&mut h, "New document");
    assert!(find(&h.layout(), "Close Note 1").is_some());
    press(&mut h, "PickList");
    press(&mut h, "Research");
    assert!(find(&h.layout(), "Listbox").is_none());
    let date = find(&h.layout(), "DatePicker")
        .and_then(|n| find(n, "Calendar"))
        .unwrap_or_else(|| panic!("No calendar button"))
        .bounds;
    let pos = date.center();
    for event in [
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
        h.dispatch(&event);
    }
    assert!(find(&h.layout(), "Next month").is_some());
    assert!(h.audit().is_empty());
    key(&mut h, Key::Escape);
    assert!(find(&h.layout(), "Next month").is_none());
}

#[test]
fn activity_can_expand_stop_and_restart() {
    let mut h = mount("data", ThemeMode::Dark, false);
    let before = bounds(&mut h, "ActivityRail");
    press(&mut h, "Read 2 files");
    assert!(bounds(&mut h, "ActivityRail").height > before.height);
    press(&mut h, "Stop");
    assert!(find(&h.layout(), "Stop").is_none());
    press(&mut h, "AgentCard");
    assert!(find(&h.layout(), "Stop").is_some());
}

#[test]
fn menu_above_nonmodal_prompt_consumes_only_the_first_escape() {
    let mut h = mount("overlays", ThemeMode::Light, false);
    press(&mut h, "Request access");
    press(&mut h, "Actions");
    key(&mut h, Key::Escape);
    assert!(!h.widget.samples.menu.is_open());
    assert!(find(&h.layout(), "alertdialog").is_some());
    key(&mut h, Key::Escape);
    assert!(find(&h.layout(), "Declined").is_some());
}

#[test]
fn active_theme_reaches_every_page_and_window_gutter() {
    let mut h = mount("themes", ThemeMode::Dark, false);
    h.padding = Insets::all(h.theme.spacing.s6);
    press(&mut h, "Iris");
    press(&mut h, "Round");
    press(&mut h, "Compact");
    press(&mut h, "Light mode");
    for name in ["themes", "controls", "surfaces", "data", "overlays"] {
        press_tab(&mut h, name);
        for mode in [ThemeMode::Light, ThemeMode::Dark] {
            assert_eq!(h.widget.active_theme.mode, mode);
            let findings = h.audit();
            assert!(findings.is_empty(), "{name} {mode:?}: {findings:#?}");
            let palette = h.widget.active_theme.palette;
            assert_eq!(
                section_tab(&h.layout(), name)
                    .contrast
                    .map(|sample| sample.fg),
                Some(palette.accent_ink)
            );
            press(
                &mut h,
                if mode == ThemeMode::Dark {
                    "Light mode"
                } else {
                    "Dark mode"
                },
            );
        }
    }
    let bg = h.widget.active_theme.palette.bg;
    assert_ne!(bg, h.theme.palette.bg);
    let image = h.render();
    assert_eq!(image.pixel(0, 0), bg);
    assert_eq!(image.pixel(1199, 839), bg);
}

#[test]
fn desktop_chart_samples_fit_the_first_frame() {
    let mut h = mount("data", ThemeMode::Dark, false);
    // A wide system font puts the sections in two rows, which moves the page down by one.
    let tree = h.layout();
    let tabs = find(&tree, "Tabs").unwrap();
    let extra = tabs.bounds.height - tabs.children[0].bounds.height;
    for name in ["Sparkline", "Bars", "UptimeStrip", "Stop"] {
        assert!(bounds(&mut h, name).bottom() < 840. + extra, "{name}");
    }
    scroll(&mut h, 5000.);
    assert!(bounds(&mut h, "Heatmap").bottom() < 840.);
    assert!(bounds(&mut h, "Timeline").bottom() < 840.);
}

#[test]
fn compact_navigation_reveals_the_focused_control_and_preserves_input() {
    let mut h = mount("themes", ThemeMode::Light, true);
    h.height = 580;
    h.layout();
    key(&mut h, Key::Tab);
    key(&mut h, Key::Tab);
    key(&mut h, Key::Tab);
    for _ in 0..6 {
        key(&mut h, Key::Tab);
    }
    assert!(bounds(&mut h, "Reset").bottom() <= 580.);
    key(&mut h, Key::Tab);
    let shown = bounds(&mut h, "Continue");
    assert!(shown.bottom() <= 580., "{shown:?}");
    // The way back ends at the header, which had left.
    for _ in 0..9 {
        h.dispatch(&Event::KeyDown {
            keypad: false,
            key: Key::Tab,
            modifiers: Modifiers {
                shift: true,
                ..Modifiers::default()
            },
        });
        h.layout();
    }
    assert!(bounds(&mut h, "Tabs").y > 0.);
}

#[test]
fn staged_files_open_previews_without_losing_the_draft() {
    let mut h = mount("composers", ThemeMode::Dark, false);
    press(&mut h, "Attach file");
    press(&mut h, "coast.png");
    bounds(&mut h, "Open coast.png");
    press_tab(&mut h, "composers");
    press(&mut h, "Remove coast.png");
    assert!(h.audit().is_empty());
}

#[test]
fn review_pill_exposes_each_action_and_returns_to_the_same_place() {
    for mode in [ThemeMode::Dark, ThemeMode::Light] {
        for compact in [false, true] {
            let mut h = mount("composers", mode, compact);
            scroll(&mut h, 10000.);
            let pill = bounds(&mut h, "Review request");
            press(&mut h, "Review request");
            assert!(h.audit().is_empty(), "{:?}", h.audit());
            assert!(find(&h.layout(), "Always allow").is_none());
            for name in ["Deny", "Approve"] {
                let button = bounds(&mut h, name);
                let tabs = find(&h.layout(), "Tabs").map_or(0., |n| n.bounds.bottom());
                assert!(button.bottom() < h.viewport().bottom() && button.y > tabs);
            }
            press(&mut h, "Approve");
            assert!(find(&h.layout(), "Approve").is_none());
            assert_eq!(bounds(&mut h, "Review request"), pill);
        }
    }
}
#[test]
fn lively_page_change_settles_without_idle_ticks_and_off_is_instant() {
    let mut h = mount("themes", ThemeMode::Dark, false);
    press(&mut h, "Lively");
    press_tab(&mut h, "calendar");
    assert!(h.is_tick_armed());
    h.step_tick(250.);
    assert!(!h.is_tick_armed());
    press_tab(&mut h, "themes");
    press(&mut h, "Off");
    press_tab(&mut h, "calendar");
    assert!(!h.is_tick_armed());
}

#[test]
#[ignore = "Two-times snapshots of interactive gallery states"]
fn inspect_gallery_interactions() {
    std::fs::create_dir_all(".private/evidence").unwrap();
    for (mode, label) in [(ThemeMode::Dark, "dark"), (ThemeMode::Light, "light")] {
        for (page, control) in [
            ("controls", "PickList"),
            ("composers", "Review request"),
            ("calendar", "Field review"),
            ("composers", "Attach file"),
        ] {
            let mut h = mount(page, mode, false);
            h.scale_factor = 2.;
            press(&mut h, control);
            if page == "controls" {
                let row = bounds(&mut h, "Research");
                h.dispatch(&Event::PointerMove(row.center()));
            }
            h.step_tick(250.);
            assert!(h.audit().is_empty(), "{:?}", h.audit());
            h.render_to_png(format!(
                ".private/evidence/{}-{label}.png",
                control.replace(' ', "-")
            ))
            .unwrap();
        }
    }
}

#[test]
#[ignore = "Two-times snapshots of tab highlights and the composer model menu"]
fn inspect_tab_and_model_spacing() {
    std::fs::create_dir_all(".private/evidence").unwrap();
    for (mode, label) in [(ThemeMode::Dark, "dark"), (ThemeMode::Light, "light")] {
        for (page, control) in [
            ("composers", "Model"),
            ("files", "Files"),
            ("controls", "Close Index"),
        ] {
            let mut h = mount("themes", mode, false);
            h.scale_factor = 2.;
            press(&mut h, "Iris");
            press(&mut h, "Circle");
            press_tab(&mut h, page);
            if control == "Model" {
                press(&mut h, control);
                assert!(find(&h.layout(), "Reasoning").is_some());
            } else {
                let pos = bounds(&mut h, control).center();
                h.dispatch(&Event::PointerMove(pos));
            }
            h.step_tick(250.);
            assert!(h.audit().is_empty(), "{:?}", h.audit());
            h.render_to_png(format!(".private/evidence/{page}-spacing-{label}.png"))
                .unwrap();
        }
    }
}

#[test]
fn search_open_tabs_and_teammates_without_changing_documents_on_dismiss() {
    for mode in [ThemeMode::Dark, ThemeMode::Light] {
        for compact in [false, true] {
            let mut h = mount("controls", mode, compact);
            if compact {
                let y = bounds(&mut h, "Documents").y;
                scroll(&mut h, y - 300.);
            }
            add_documents(&mut h, 9);
            assert!(find(&h.layout(), "Close Index").is_none());
            press(&mut h, "Search tabs");
            assert!(find(&h.layout(), "Listbox").is_some());
            assert!(h.audit().is_empty(), "{:?}", h.audit());
            h.dispatch(&Event::TextInput("inD".into()));
            key(&mut h, Key::Enter);
            assert!(find(&h.layout(), "Close Index").is_some());
            assert!(find(&h.layout(), "Listbox").is_none());
            key(&mut h, Key::ArrowDown);
            h.dispatch(&Event::TextInput("nonexistent".into()));
            assert!(find(&h.layout(), "No matches").is_some());
            key(&mut h, Key::Escape);
            assert!(find(&h.layout(), "Close Index").is_some());
            press(&mut h, "Search tabs");
            h.dispatch(&Event::TextInput("Note 9".into()));
            press(&mut h, "Note 9");
            assert!(find(&h.layout(), "Close Note 9").is_some());
            assert!(h.audit().is_empty(), "{:?}", h.audit());
            if compact {
                scroll(&mut h, 10000.);
            }
            press(&mut h, "ComboBox");
            h.dispatch(&Event::TextInput("Ada".into()));
            assert!(find(&h.layout(), "Ada Lovelace").is_some());
            assert!(h.audit().is_empty(), "{:?}", h.audit());
            key(&mut h, Key::Enter);
            assert!(find(&h.layout(), "Listbox").is_none());
        }
    }
}

fn add_documents(h: &mut Host, count: usize) {
    for _ in 0..count {
        let tree = h.layout();
        let strip = find(&tree, "Documents").unwrap_or_else(|| panic!("Missing document strip"));
        let pos = find(strip, "New document")
            .unwrap_or_else(|| panic!("Missing new document button"))
            .bounds
            .center();
        click_at(h, "New document", pos);
    }
}

#[test]
#[ignore = "Two-times document overflow and dropdown snapshots"]
fn inspect_document_search() {
    std::fs::create_dir_all(".private/evidence").unwrap();
    for (mode, name) in [(ThemeMode::Dark, "dark"), (ThemeMode::Light, "light")] {
        for compact in [false, true] {
            let mut h = mount("controls", mode, compact);
            h.scale_factor = 2.;
            if compact {
                let y = bounds(&mut h, "Documents").y;
                scroll(&mut h, y - 300.);
            }
            add_documents(&mut h, 9);
            let pos = bounds(&mut h, "Documents").center();
            h.dispatch(&Event::Scroll {
                pos,
                delta_x: -1.,
                delta_y: 0.,
                modifiers: Modifiers::default(),
            });
            for stage in ["middle", "search"] {
                if stage == "search" {
                    press(&mut h, "Search tabs");
                    h.dispatch(&Event::TextInput("Note".into()));
                }
                assert!(h.audit().is_empty(), "{:?}", h.audit());
                h.render_to_png(format!(
                    ".private/evidence/tabs-{stage}-{name}-{compact}.png"
                ))
                .unwrap();
            }
        }
    }
}

fn every_page_audits_in_both_densities(width: u32, compact: bool) {
    let mut failures = vec![];
    for mode in [ThemeMode::Dark, ThemeMode::Light] {
        for density in [Density::Compact, Density::Comfortable] {
            for section in [
                "themes",
                "controls",
                "surfaces",
                "data",
                "overlays",
                "composers",
                "files",
                "calendar",
                "email",
                "runs",
                "code",
                "desktop",
                "browser",
                "characters",
                "workbench",
                "media",
                "voice",
                "figures",
                "fields",
                "guides",
                "agents",
                "studio",
                "charts",
                "scenes",
                "parts",
                "booking",
                "craft",
                "film",
                "day",
                "glance",
                "glance-body",
                "glance-home",
                "glance-time",
                "glance-free",
                "glance-work",
                "glance-daily",
                "glance-watch",
                "glance-science",
                "glance-music",
                "glance-play",
                "glance-field",
                "glance-worlds",
                "glance-updates",
                "glance-board",
            ] {
                let mut host = mount(section, mode, compact);
                host.width = width;
                host.widget.active_theme.spacing = Spacing::for_density(density);
                for delta in [0., 380., 10000.] {
                    scroll(&mut host, delta);
                    let findings = host.audit();
                    if !findings.is_empty() {
                        failures.push(format!(
                            "{mode:?} {width} {density:?} {section} {delta} {:?}",
                            findings[0]
                        ));
                    }
                }
            }
        }
    }
    assert!(
        failures.is_empty(),
        "{} failures\n{}",
        failures.len(),
        failures.join("\n")
    );
}

#[test]
fn gallery_audits_a_narrow_phone_in_both_densities() {
    every_page_audits_in_both_densities(320, true);
}

#[test]
fn gallery_audits_a_phone_in_both_densities() {
    every_page_audits_in_both_densities(390, true);
}

#[test]
fn gallery_audits_a_small_window_in_both_densities() {
    every_page_audits_in_both_densities(900, false);
}

#[test]
fn host_motion_override_is_reversible_even_during_modal_input() {
    let mut host = mount("overlays", ThemeMode::Light, false);
    press(&mut host, "Open dialog");
    assert!(host.widget.dialog.is_open());
    for reduced in [true, false] {
        host.theme.motion.reduced = reduced;
        host.dispatch(&Event::Tick { dt_ms: 16. });
        assert_eq!(host.widget.active_theme.motion.reduced, reduced);
    }
}

#[test]
fn loading_samples_only_animate_in_view() {
    let mut h = mount("themes", ThemeMode::Dark, false);
    press(&mut h, "Lively");
    press_tab(&mut h, "data");
    h.step_tick(250.);
    assert!(!h.is_tick_armed());
    let r = bounds(&mut h, "Skeleton");
    assert!(r.y >= h.viewport().bottom());
    scroll(&mut h, r.y - 250.);
    h.step_tick(20.);
    assert!(h.is_tick_armed());
    scroll(&mut h, -10000.);
    h.step_tick(20.);
    assert!(!h.is_tick_armed());
}

#[test]
fn startup_scrim_tracks_the_card_inside_its_border() {
    use rusty_gui::scene::Primitive;
    for mode in [ThemeMode::Light, ThemeMode::Dark] {
        for compact in [false, true] {
            for circle in [true, false] {
                let gallery = GalleryApp::launch("overlays", mode, circle, true);
                let theme = gallery.active_theme.clone();
                assert_eq!(theme.radii.circle, circle);
                assert_eq!(gallery.samples.selector.selection().build_theme(), theme);
                let mut h = Host::new(
                    gallery,
                    theme.clone(),
                    if compact { 390 } else { 1200 },
                    840,
                    2.,
                    compact,
                )
                .with_padding(Insets::ZERO);
                if compact {
                    scroll(&mut h, 10000.);
                }
                let findings = h.audit();
                assert!(findings.is_empty(), "{findings:?}");
                let cover = bounds(&mut h, "Overlay");
                let scene = h.record_scene();
                let quads = || {
                    scene
                        .commands
                        .iter()
                        .filter_map(|cmd| match &cmd.primitive {
                            Primitive::Quad(q) => Some(q),
                            _ => None,
                        })
                };
                let scrim = quads()
                    .find(|q| q.fill == theme.palette.scrim && q.bounds == cover)
                    .unwrap_or_else(|| {
                        panic!("Missing visible scrim in {mode:?} compact={compact}")
                    });
                let frame = quads()
                    .find(|q| {
                        q.border_width > 0. && q.bounds.inset(Insets::all(q.border_width)) == cover
                    })
                    .unwrap_or_else(|| panic!("Scrim does not sit just inside its card border"));
                assert_eq!(
                    scrim.radii,
                    frame.radii.inner(frame.border_width),
                    "{mode:?} compact={compact} circle={circle}"
                );
            }
        }
    }
}

#[test]
fn local_control_and_code_pages_are_interactive() {
    for mode in [ThemeMode::Dark, ThemeMode::Light] {
        for compact in [false, true] {
            let mut h = mount("desktop", mode, compact);
            press(&mut h, "Next target");
            for _ in 0..5 {
                h.dispatch(&Event::Tick { dt_ms: 120. });
            }
            press(&mut h, "Pause");
            press(&mut h, "Resume");
            press(&mut h, "Take control");
            assert!(find(&h.layout(), "DesktopView").unwrap().interactive);
            press(&mut h, "DesktopView");
            press(&mut h, "Hand back");
            assert!(!find(&h.layout(), "DesktopView").unwrap().interactive);
            press(&mut h, "Stop");
            press(&mut h, "Restart");
            bounds(&mut h, "Take control");
            assert!(h.audit().is_empty());
            let mut h = mount("code", mode, compact);
            let before = find(&h.layout(), "ChangeReview").unwrap().id;
            let row = find(&h.layout(), "ThreadSidebar").unwrap().children[2].bounds;
            click_at(&mut h, "Review saved places", row.center());
            assert_ne!(find(&h.layout(), "ChangeReview").unwrap().id, before);
            let row = find(&h.layout(), "ThreadSidebar").unwrap().children[1].bounds;
            click_at(&mut h, "Refine map controls", row.center());
            assert_eq!(find(&h.layout(), "ChangeReview").unwrap().id, before);
            assert!(h.audit().is_empty());
        }
    }
}

#[test]
fn desktop_folder_labels_use_host_text_and_clear_pointer_badge() {
    for width in [320, 390, 1200] {
        let mut h = mount("desktop", ThemeMode::Dark, width < 500);
        h.width = width;

        let screen = bounds(&mut h, "DesktopView");
        for _ in 0..3 {
            let scene = h.record_scene();
            let text = |name: &str| {
                scene
                    .commands
                    .iter()
                    .find_map(|cmd| match &cmd.primitive {
                        scene::Primitive::TextRun(t) if t.text == name => {
                            Some(cmd.primitive.visual_bounds())
                        }
                        _ => None,
                    })
                    .unwrap_or_else(|| panic!("Missing native {name}"))
            };
            for name in ["Brief", "Maps", "Exports"] {
                let label = text(name);
                assert!(screen.contains(label.center()));
                assert!(!text("Nova").inflate(4.).overlaps(&label, 0.));
            }
            press(&mut h, "Next target");
            h.dispatch(&Event::Tick { dt_ms: 240. });
        }
    }
}

#[test]
fn desktop_tabs_use_one_row_when_short_labels_fit_and_keep_focus_on_resize() {
    for mode in [ThemeMode::Light, ThemeMode::Dark] {
        let mut host = mount("themes", mode, false);
        // Wide enough for the full names.
        host.width = 2800;
        press(&mut host, "Themes");
        for width in [1200, 1400, 2400] {
            host.width = width;
            let tree = host.layout();
            let tabs = find(&tree, "Tabs").unwrap();
            let t = &host.widget.active_theme;
            let s = t.spacing;
            let widest = gallery::SECTIONS
                .iter()
                .map(|(_, _, short)| {
                    font::measure_text(short, t.type_scale.copy, FontWeight::Medium).width
                })
                .fold(0., f32::max);
            let count = gallery::SECTIONS.len() as f32;
            let slot = (width as f32 - 2. * s.s8 + s.s1) / count - s.s1;
            let rows = tabs
                .children
                .iter()
                .filter(|tab| tab.bounds.x == tabs.children[0].bounds.x)
                .count();
            if widest + 2. * (s.s1 + s.s0_5) <= slot {
                assert_eq!(rows, 1, "unneeded second row at {width}");
            } else {
                assert!(width < 2400, "short labels fit in one row at {width}");
                assert_eq!(rows, 2, "two even rows at {width}");
            }
            assert!(host.audit().is_empty());
        }
        key(&mut host, Key::ArrowRight);
        bounds(&mut host, "Slider");
    }
}

#[test]
fn gallery_tabs_reserve_the_full_label_and_padding() {
    for (width, compact) in [
        (320, true),
        (390, true),
        (1040, false),
        (1200, false),
        (1360, true),
    ] {
        let mut h = mount("themes", ThemeMode::Light, compact);
        h.width = width;
        let tree = h.layout();
        let t = &h.widget.active_theme;
        let fs = if compact {
            t.type_scale.copy_lg
        } else {
            t.type_scale.copy
        };
        for item in &find(&tree, "Tabs").unwrap().children {
            let needed = font::measure_text(&item.label, fs, FontWeight::Medium).width
                + 2. * (t.spacing.s1 + t.spacing.s0_5);
            assert!(
                item.bounds.width >= needed,
                "{} at {width} needs {needed} got {}",
                item.label,
                item.bounds.width
            );
        }
    }
}

#[test]
fn browser_keeps_its_footer_above_the_fold() {
    for (compact, w, h) in [(true, 390, 840), (false, 1200, 840)] {
        let mut host = mount("browser", ThemeMode::Light, compact);
        host.width = w;
        host.height = h;
        let area = bounds(&mut host, "FileBrowser");
        assert!(area.bottom() <= host.viewport().bottom(), "{area:?}");
        assert!(bounds(&mut host, "Open").bottom() <= area.bottom());
        if !compact {
            let tree = host.layout();
            let sidebar = find(&tree, "FileTree").unwrap();
            assert!(sidebar.children.last().unwrap().bounds.bottom() <= sidebar.bounds.bottom());
        }
    }
}

#[test]
fn a_held_finger_opens_the_commands_of_the_card_below_it() {
    let mut host = mount("fields", ThemeMode::Dark, true);
    scroll(&mut host, 10000.);
    let pos = bounds(&mut host, "harbor-at-dusk.png").center();
    // What a host does with a finger that is held.
    let held = host.dispatch(&Event::LongPress { pos }).handled;
    let opened = held || host.dispatch(&Event::ContextMenu { pos }).handled;
    let root = host.layout();
    assert!(opened && find(&root, "Favorite").is_some(), "held {held}");
}

fn compact_scroll_over(section: &str, label: &str) {
    for mode in [ThemeMode::Light, ThemeMode::Dark] {
        for width in [320, 390] {
            let mut host = mount(section, mode, true);
            host.width = width;
            host.height = 540;
            let top = bounds(&mut host, label).y;
            scroll(&mut host, (top - 380.).max(0.));
            let before = bounds(&mut host, label);
            let pos = Point::new(before.center().x, before.y + 80.);
            assert!(host.viewport().contains(pos), "{label}: {before:?}");
            host.dispatch(&Event::Scroll {
                pos,
                delta_y: 48.,
                delta_x: 0.,
                modifiers: Modifiers::default(),
            });
            let after = bounds(&mut host, label);
            assert!(after.y < before.y, "{label} trapped the scroll at {width}");
            assert!(host.audit().is_empty(), "{:?}", host.audit());
        }
    }
}

#[test]
fn compact_theme_choices_scroll_with_the_page() {
    compact_scroll_over("themes", "ThemeSelector");
}

#[test]
fn compact_mail_scrolls_with_the_page() {
    compact_scroll_over("email", "MarkdownView");
}

#[test]
fn compact_station_rows_scroll_with_the_page() {
    compact_scroll_over("files", "Table");
}

#[test]
fn compact_grid_scrolls_with_the_short_page() {
    compact_scroll_over("browser", "FileCollection");
}

#[test]
fn tab_reaches_every_sample_of_every_page_and_shows_it() {
    fn name(node: &LayoutNode, id: WidgetId) -> Option<&str> {
        if node.id == id {
            return Some(&node.label);
        }
        node.children.iter().find_map(|n| name(n, id))
    }
    for compact in [false, true] {
        for (route, _, _) in gallery::SECTIONS {
            for shift in [false, true] {
                let mut host = mount(route, ThemeMode::Dark, compact);
                let mut seen = Vec::new();
                for _ in 0..200 {
                    let (focus, stops) = host.widget.stops();
                    if focus.is_some() && focus == seen.first().copied() && seen.len() > 1 {
                        break;
                    }
                    if stops.len() == seen.len() && !stops.is_empty() {
                        break;
                    }
                    // Tab is a letter in a text editor. With Control it leaves that, too.
                    let editor = focus.is_some_and(|id| {
                        name(&host.layout(), id).is_some_and(|n| n.starts_with("TextEditor"))
                    });
                    host.dispatch(&Event::KeyDown {
                        key: Key::Tab,
                        keypad: false,
                        modifiers: Modifiers {
                            shift,
                            ctrl: editor,
                            ..Modifiers::default()
                        },
                    });
                    host.layout();
                    let (focus, stops) = host.widget.stops();
                    let id = focus.unwrap_or_else(|| panic!("{route}: Tab went nowhere"));
                    let at = stops.iter().find(|stop| stop.0 == id).map(|stop| stop.1);
                    let at = at.unwrap_or_else(|| panic!("{route}: the focus is not on the page"));
                    assert!(
                        at.bottom() > 0. && at.y < 840.,
                        "{route}, compact {compact}: {at:?} is out of sight"
                    );
                    if !seen.contains(&id) {
                        seen.push(id);
                    }
                }
                let root = host.layout();
                let missed: Vec<_> = (host.widget.stops().1.iter())
                    .filter(|stop| !seen.contains(&stop.0))
                    .map(|stop| name(&root, stop.0))
                    .collect();
                assert!(
                    missed.is_empty(),
                    "{route}, compact {compact}, back {shift}: never at {missed:?}"
                );
            }
        }
    }
}
#[test]
fn compact_gallery_scrolls_one_row_of_full_names_and_opens_the_last_section() {
    for mode in [ThemeMode::Dark, ThemeMode::Light] {
        for width in [320, 390] {
            let mut h = mount("themes", mode, true);
            h.width = width;
            let root = h.layout();
            let tabs = find(&root, "Tabs").unwrap();
            assert_eq!(
                tabs.bounds.height,
                h.widget.active_theme.control_heights.touch
            );
            for &(route, full, _) in gallery::SECTIONS.iter() {
                let tab = section_tab(&root, route);
                assert_eq!(tab.label, full);
                assert_eq!(tab.bounds.y, tabs.bounds.y);
            }
            let last = gallery::SECTIONS.last().unwrap().0;
            press_tab(&mut h, last);
            let chosen = h.layout();
            let tab = section_tab(&chosen, last);
            assert!(tab.bounds.right() <= tabs.bounds.right() + 0.01);
            assert_eq!(
                tab.contrast.unwrap().fg,
                h.widget.active_theme.palette.accent_ink
            );
            key(&mut h, Key::Home);
            assert_eq!(section_tab(&h.layout(), "themes").bounds.x, tabs.bounds.x);
            assert!(h.audit().is_empty(), "{:?}", h.audit());
        }
    }
}

#[test]
fn day_trip_holds_the_seats_and_cover_when_switching_plans() -> Result<(), String> {
    for mode in [ThemeMode::Dark, ThemeMode::Light] {
        for compact in [true, false] {
            let mut h = mount("inline/scenes", mode, compact);
            h.theme.motion.reduced = true;
            h.height = if compact { 600 } else { 710 };
            assert!(find(&h.layout(), "A day trip").is_some());
            assert!(bounds(&mut h, "Plan").y < 150.);
            let check = |h: &mut Host| {
                let findings = h.audit();
                assert!(findings.is_empty(), "{findings:?}");
            };
            let has = |h: &mut Host, part: &str| {
                h.accessibility_tree()
                    .iter()
                    .any(|n| n.label.contains(part))
            };
            check(&mut h);
            assert!(has(&mut h, "Gull Sound"));
            press(&mut h, "Plan");
            key(&mut h, Key::Tab);
            key(&mut h, Key::Home);
            press(&mut h, "Shore");
            check(&mut h);
            assert!(has(&mut h, "Rising"));
            key(&mut h, Key::ArrowRight);
            check(&mut h);
            assert!(has(&mut h, "Coach 4"));
            scroll(&mut h, 200.);
            press(&mut h, "Best 2 together");
            assert!(has(&mut h, "7A, 7B"));
            scroll(&mut h, 10000.);
            check(&mut h);
            h.click_on("Play")?;
            assert!(h.is_tick_armed());
            for _ in 0..9 {
                h.step_tick(1000.);
            }
            assert!(has(&mut h, "The salt marsh"));
            h.click_on("Pause")?;
            assert!(!h.is_tick_armed());
            scroll(&mut h, -10000.);
            press(&mut h, "Photo");
            check(&mut h);
            scroll(&mut h, 200.);
            press(&mut h, "Orchid");
            scroll(&mut h, -10000.);
            press(&mut h, "Plan");
            assert!(has(&mut h, "Orchid cover"));
            assert!(has(&mut h, "7A, 7B"));
            assert!(!h.is_tick_armed());
        }
    }
    Ok(())
}

/// The glance cards stand on shelves. Each keeps what was done with its cards, and a guide
/// about one shelf shows that one alone.
#[test]
fn the_glance_cards_are_chosen_by_travel_body_and_home() {
    let mut h = mount("glance", ThemeMode::Dark, false);
    let first = |h: &mut Host| {
        let page = find(&h.layout(), "Examples").expect("page").clone();
        page.children.last().expect("cards").id
    };
    let travel = first(&mut h);
    press(&mut h, "Body");
    let body = first(&mut h);
    assert_ne!(travel, body);
    press(&mut h, "Travel");
    assert_eq!(first(&mut h), travel);
    press(&mut h, "Body");
    assert_eq!(first(&mut h), body);

    let mut whole = mount("glance-home", ThemeMode::Dark, true);
    let root = whole.layout();
    assert!(find(&root, "Tabs").is_some());
    let mut alone = mount("inline/glance-home", ThemeMode::Dark, true);
    let root = alone.layout();
    assert!(find(&root, "Tabs").is_none() && find(&root, "Travel").is_none());
}

/// A guide on a phone shows the first samples of a section as high as they are, so that the page is
/// the only thing that scrolls and no card is cut.
#[test]
fn a_demo_on_a_phone_is_as_high_as_its_samples() {
    let shelves = [
        "glance-body",
        "glance-home",
        "glance-time",
        "glance-free",
        "glance-work",
        "glance-daily",
        "glance-watch",
        "glance-science",
        "glance-music",
        "glance-play",
        "glance-field",
        "glance-worlds",
        "glance-updates",
        "glance-board",
    ];
    let mut faults = Vec::new();
    for route in gallery::SECTIONS
        .map(|(id, ..)| id)
        .into_iter()
        .chain(shelves)
    {
        for width in [320, 356, 398] {
            let app = GalleryApp::new(&format!("fit/{route}"), ThemeMode::Light);
            let theme = app.active_theme.clone();
            let mut h = Host::new(app, theme, width, 320, 1., true).with_padding(Insets::all(0.));
            let height = |h: &Host| {
                let room = Constraints::loose(Size::new(width as f32, f32::INFINITY));
                h.widget.measure(room, &h.context()).height
            };
            for _ in 0..3 {
                gallery::settle(&mut h);
                h.height = height(&h) as u32;
            }
            let mut fault = |what: &str| faults.push(format!("{route} at {width}: {what}"));
            let page = find(&h.layout(), "Examples").expect("page").clone();
            if h.height as f32 != height(&h) || !(200..=2000).contains(&h.height) {
                fault(&format!("{} and then {}", h.height, height(&h)));
            }
            if page.children.last().expect("samples").bounds.bottom() > h.height as f32 {
                fault("cut");
            }
            scroll(&mut h, 200.);
            let after = find(&h.layout(), "Examples").expect("page").children[0].bounds;
            if after.y != page.children[0].bounds.y {
                fault("scrolls");
            }
            if let Some(found) = h.audit().first() {
                fault(&format!("{found:?}"));
            }
        }
    }
    assert!(faults.is_empty(), "{}", faults.join("\n"));
}

#[test]
fn the_last_glance_shelves_open_on_a_phone_and_a_desktop() {
    for (width, compact) in [(320, true), (1220, false)] {
        let mut h = mount("glance-science", ThemeMode::Dark, compact);
        h.width = width;
        gallery::settle(&mut h);
        for (tab, control) in [
            ("Science", "Orbital day"),
            ("Music", "Cycle filter source"),
            ("Games", "Cue direction"),
            ("Field notes", "Swim set"),
            ("Little worlds", "Sourdough history"),
        ] {
            let mut r = bounds(&mut h, tab);
            if r.right() > width as f32 {
                let middle = width as f32 / 2.;
                h.dispatch(&Event::Scroll {
                    pos: Point::new(middle, r.center().y),
                    delta_x: r.center().x - middle,
                    delta_y: 0.,
                    modifiers: Modifiers::default(),
                });
                r = bounds(&mut h, tab);
            }
            assert!(
                r.x >= 0. && r.right() <= width as f32,
                "{tab} at {width}: {r:?}"
            );
            press(&mut h, tab);
            gallery::settle(&mut h);
            assert!(
                h.accessibility_tree()
                    .iter()
                    .any(|n| n.label.contains(control)),
                "{tab} at {width}"
            );
        }
    }
}

#[test]
fn returning_from_another_app_keeps_the_3d_view_inside_the_gallery() {
    let mut host = mount("scene3d", ThemeMode::Dark, false);
    let before = bounds(&mut host, "Perforated plate");
    press_tab(&mut host, "booking");
    host.layout();
    press_tab(&mut host, "scene3d");
    let after = bounds(&mut host, "Perforated plate");
    assert!(before.height.is_finite() && before.height > 0.);
    assert_eq!(after, before);
}
