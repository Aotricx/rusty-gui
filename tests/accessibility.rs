//! Accessibility semantics: tree construction, diffing, action routing, probe lint, gallery audit.
#[path = "../examples/gallery.rs"]
pub mod gallery;
use gallery::GalleryApp;
use rusty_gui::platform::headless::HeadlessHost;
use rusty_gui::widgets::*;
use rusty_gui::*;

fn host<W: Widget>(w: W, compact: bool) -> HeadlessHost<W> {
    HeadlessHost::new(w, Theme::default_dark(), 600, 400, 1., compact)
}

fn key(k: Key) -> Event {
    Event::KeyDown {
        keypad: false,
        key: k,
        modifiers: Modifiers::default(),
    }
}

fn form() -> Column {
    Column::new()
        .push(Button::new("Save"))
        .push(Switch::new("Wi-Fi"))
        .push(Checkbox::new("Subscribe"))
        .push(Radio::new("Option A"))
        .push(Slider::new(0., 10., 4.).with_label("Volume"))
        .push(
            TextBox::new()
                .with_label("email")
                .with_value("a@example.com"),
        )
        .push(TextEditor::new().with_label("notes"))
        .push(SearchField::new())
        .push(ProgressBar::new(30., 100.).with_label("Upload"))
        .push(
            Tabs::new(vec![TabItem::new("one", "One"), TabItem::new("two", "Two")])
                .with_label("Pages"),
        )
}

// ---------- Tree construction ----------

#[test]
fn tree_reports_roles_states_and_values_from_real_widgets() {
    let mut h = host(form(), false);
    let tree = h.accessibility_tree();
    let role = |name: &str| {
        tree.find_by_name(name)
            .unwrap_or_else(|| panic!("{name}"))
            .clone()
    };
    assert_eq!(role("Save").access_role, AccessRole::Button);
    assert_eq!(role("Wi-Fi").access_role, AccessRole::Switch);
    assert_eq!(role("Wi-Fi").states.checked, Some(Toggled::False));
    assert_eq!(role("Subscribe").access_role, AccessRole::Checkbox);
    assert_eq!(role("Option A").access_role, AccessRole::Radio);
    let slider = role("Volume");
    assert_eq!(slider.access_role, AccessRole::Slider);
    assert!(matches!(
        slider.value,
        Some(AccessValue::Number { now, min, max, step, .. })
            if now == 4. && min == 0. && max == 10. && step == 1.
    ));
    assert!(slider.supports(AccessActionKind::Increment));
    assert!(slider.supports(AccessActionKind::Decrement));
    let email = role("email");
    assert_eq!(email.access_role, AccessRole::TextBox);
    assert_eq!(email.value, Some(AccessValue::Text("a@example.com".into())));
    assert_eq!(role("notes").access_role, AccessRole::MultilineTextBox);
    let search = role("Search");
    assert_eq!(search.access_role, AccessRole::SearchBox);
    assert!(search.supports(AccessActionKind::SetValue));
    assert_eq!(role("Upload").access_role, AccessRole::ProgressBar);
    assert_eq!(role("Pages").access_role, AccessRole::TabList);
    let one = role("One");
    assert_eq!(one.access_role, AccessRole::Tab);
    assert_eq!(one.states.selected, Some(true));
    assert_eq!(role("Two").states.selected, Some(false));
    // The text field wrapped by the search box is hidden to avoid a duplicate element.
    assert_eq!(
        tree.iter()
            .filter(|n| n.access_role == AccessRole::TextBox && n.label == "Search")
            .count(),
        0
    );
}

#[test]
fn disabled_and_untouched_widgets_have_sane_defaults() {
    let mut h = host(Button::new("Nope").with_disabled(true), false);
    let tree = h.accessibility_tree();
    assert!(tree.root.states.disabled);
    let plain = LayoutNode::new(
        WidgetId::from_raw(900),
        "Heading",
        WidgetRole::Text,
        Rect::new(0., 0., 10., 10.),
    );
    let t = AccessibilityTree::from_layout(&plain, None);
    assert_eq!(t.root.access_role, AccessRole::StaticText);
    assert!(t.root.actions.is_empty());
    let ctl = LayoutNode::new(
        WidgetId::from_raw(901),
        "Go",
        WidgetRole::Control,
        Rect::new(0., 0., 40., 40.),
    );
    let t = AccessibilityTree::from_layout(&ctl, Some(WidgetId::from_raw(901)));
    assert_eq!(t.root.access_role, AccessRole::Button);
    assert!(t.root.focused);
    assert!(t.root.supports(AccessActionKind::Press));
}

#[test]
fn duplicate_widget_ids_get_unique_derived_ids() {
    let id = WidgetId::from_raw(7);
    let r = Rect::new(0., 0., 100., 100.);
    let layout = LayoutNode::new(id, "List", WidgetRole::Container, r).with_children(vec![
        LayoutNode::new(id, "a", WidgetRole::Control, r),
        LayoutNode::new(id, "b", WidgetRole::Control, r),
    ]);
    let tree = AccessibilityTree::from_layout(&layout, None);
    let ids: Vec<_> = tree.iter().map(|n| n.id).collect();
    let mut unique = ids.clone();
    unique.sort_by_key(|i| i.raw());
    unique.dedup();
    assert_eq!(unique.len(), 3);
    // The interactive occurrence keeps the real id so actions reach the widget.
    assert_eq!(tree.find_by_name("a").map(|n| n.id), Some(id));
}

// ---------- Diff ----------

fn node(id: u64, name: &str) -> LayoutNode {
    LayoutNode::new(
        WidgetId::from_raw(id),
        name,
        WidgetRole::Control,
        Rect::new(0., 0., 40., 40.),
    )
}

fn root(children: Vec<LayoutNode>) -> LayoutNode {
    LayoutNode::new(
        WidgetId::from_raw(1),
        "root",
        WidgetRole::Container,
        Rect::new(0., 0., 200., 200.),
    )
    .with_children(children)
}

/// VoiceOver said "New task, button, group".
#[test]
fn a_button_is_read_without_its_own_words_again() {
    let words = |id, label: &str| {
        let mut n = node(id, label).with_interactive(false);
        n.semantics = Some(Semantics::new(AccessRole::StaticText));
        n
    };
    let mut button = node(2, "New task");
    button.semantics = Some(Semantics::new(AccessRole::Button).described(""));
    button.children = vec![words(3, "New task"), words(4, "3 are open")];
    let tree = AccessibilityTree::from_layout(&root(vec![button]), None);
    let button = &tree.root.children[0];
    let read: Vec<_> = button.children.iter().map(|n| n.label.as_str()).collect();
    assert_eq!(read, ["3 are open"], "only what its name does not say");
    assert_eq!(button.description, None, "an empty description is none");
}

#[test]
fn a_text_to_read_is_not_dimmed() {
    let mut text = node(2, "answer").with_interactive(false);
    text.semantics = Some(Semantics::new(AccessRole::Document).read_only(true));
    let tree = AccessibilityTree::from_layout(&root(vec![text]), None);
    assert!(!tree.root.children[0].states.disabled);
}

#[test]
fn what_stands_above_is_read_first_and_columns_stay_together() {
    let at = |id: u64, name: &str, x: f32, y: f32, w: f32| {
        let mut n = node(id, name);
        n.bounds = Rect::new(x, y, w, 20.);
        n
    };
    let mut menu = at(9, "menu", 50., 0., 100.);
    menu.role = WidgetRole::Overlay;
    menu.children = vec![
        at(10, "entry", 50., 30., 90.),
        at(11, "about", 50., 5., 90.),
    ];
    let page = root(vec![
        at(2, "side 1", 0., 0., 40.),
        at(3, "side 2", 0., 60., 40.),
        // The page was laid out from its rows to its title.
        at(4, "row 1", 50., 60., 60.),
        at(5, "end of row 1", 120., 60., 80.),
        at(6, "row 2", 50., 90., 150.),
        at(7, "words", 50., 30., 150.),
        at(8, "title", 50., 0., 150.),
        menu,
    ]);
    let tree = AccessibilityTree::from_layout(&page, None);
    let read: Vec<_> = tree
        .root
        .children
        .iter()
        .map(|n| n.label.as_str())
        .collect();
    let expected = [
        "side 1",
        "side 2",
        "title",
        "words",
        "row 1",
        "end of row 1",
        "row 2",
        "menu",
    ];
    assert_eq!(read, expected);
    let menu = tree.find_by_name("menu").map(|n| n.children.iter());
    let read: Vec<_> = menu
        .into_iter()
        .flatten()
        .map(|n| n.label.as_str())
        .collect();
    assert_eq!(read, ["about", "entry"]);

    // Rows that are scrolled out above stay below the title of their list.
    let mut rows = at(3, "rows", 0., 40., 200.);
    rows.bounds.height = 60.;
    rows.clip_policy = rusty_gui::ClipPolicy::ScrollViewport;
    let mut unseen = Semantics::new(AccessRole::Group);
    unseen.states.hidden = true;
    rows.semantics = Some(unseen);
    // A button that floats over them does not come between the row in view and the next one.
    let rows = rows.with_children(vec![
        at(4, "gone", 0., -80., 200.),
        at(5, "in", 0., 60., 200.),
        at(6, "next", 0., 120., 200.),
        at(7, "to the end", 80., 70., 40.),
    ]);
    let page = root(vec![at(2, "title", 0., 0., 200.), rows]);
    let tree = AccessibilityTree::from_layout(&page, None);
    let read: Vec<_> = tree.iter().map(|n| n.label.as_str()).collect();
    assert_eq!(read, ["root", "title", "gone", "in", "next", "to the end"]);
}

#[test]
fn diff_reports_created_removed_changed_and_focus() {
    let a = AccessibilityTree::from_layout(&root(vec![node(2, "A"), node(3, "B")]), None);
    let b = AccessibilityTree::from_layout(
        &root(vec![
            node(2, "A").with_semantics(
                Semantics::new(AccessRole::Checkbox)
                    .named("A")
                    .checked(true),
            ),
            node(4, "C"),
        ]),
        Some(WidgetId::from_raw(2)),
    );
    let changes = diff_trees(&a, &b);
    let two = WidgetId::from_raw(2);
    assert!(changes.contains(&AccessibilityChange::Created {
        id: WidgetId::from_raw(4),
        parent: Some(WidgetId::from_raw(1)),
    }));
    assert!(changes.contains(&AccessibilityChange::Removed {
        id: WidgetId::from_raw(3)
    }));
    assert!(changes.iter().any(|c| matches!(c,
        AccessibilityChange::Changed { id, changes }
            if *id == two && changes.contains(&NodeChange::Role) && changes.contains(&NodeChange::States))));
    assert!(changes.iter().any(|c| matches!(c,
        AccessibilityChange::Changed { id, changes }
            if *id == WidgetId::from_raw(1) && changes.contains(&NodeChange::Children))));
    assert!(changes.contains(&AccessibilityChange::FocusMoved {
        from: None,
        to: Some(two)
    }));
    assert!(diff_trees(&b, &b).is_empty());
}

#[test]
fn diff_announces_live_region_text_only_when_it_changes() {
    let live = |text: &str| {
        AccessibilityTree::from_layout(
            &root(vec![
                node(2, "Status").with_semantics(
                    Semantics::new(AccessRole::Status)
                        .named("Status")
                        .with_text_value(text)
                        .live(LivePoliteness::Polite),
                ),
            ]),
            None,
        )
    };
    let announcements = |a: &AccessibilityTree, b: &AccessibilityTree| {
        diff_trees(a, b)
            .into_iter()
            .filter_map(|c| match c {
                AccessibilityChange::Announcement {
                    text, politeness, ..
                } => Some((text, politeness)),
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    assert_eq!(
        announcements(&live("Saving"), &live("Saved")),
        vec![("Saved".to_string(), LivePoliteness::Polite)]
    );
    assert!(announcements(&live("Saved"), &live("Saved")).is_empty());
}

#[test]
fn news_brings_the_text_below_its_title() {
    let tree = |nodes| AccessibilityTree::from_layout(&root(nodes), None);
    let toast = Semantics::new(AccessRole::Status)
        .named("Not sent")
        .described("The server did not answer.")
        .live(LivePoliteness::Polite);
    let after = tree(vec![node(2, "Toast").with_semantics(toast)]);
    let said = diff_trees(&tree(vec![]), &after).into_iter().any(|c| {
        matches!(c, AccessibilityChange::Announcement { text, .. }
            if text == "Not sent. The server did not answer.")
    });
    assert!(said);
}

// ---------- Action routing ----------

#[test]
fn press_on_button_matches_click_and_keyboard() {
    let mut h = host(Button::new("Go"), false);
    let id = h.widget.id();
    h.layout();
    assert!(
        h.perform_accessibility_action(id, &AccessAction::Press)
            .handled
    );
    assert!(h.widget.was_clicked());
    // Same as keyboard activation of the focused button.
    h.focused = Some(id);
    h.dispatch(&key(Key::Enter));
    assert!(h.widget.was_clicked());
    // Disabled controls ignore actions.
    h.widget.set_disabled(true);
    assert!(
        !h.perform_accessibility_action(id, &AccessAction::Press)
            .handled
    );
    assert!(!h.widget.was_clicked());
}

#[test]
fn actions_route_through_containers_to_nested_widgets() {
    let mut h = host(form(), false);
    let tree = h.accessibility_tree();
    let id = |n: &str| tree.find_by_name(n).map(|n| n.id).unwrap();
    // Increment == ArrowUp, Decrement == ArrowDown, SetValue snaps.
    h.perform_accessibility_action(id("Volume"), &AccessAction::Increment);
    let value = |h: &mut HeadlessHost<Column>| match h
        .accessibility_tree()
        .find_by_name("Volume")
        .unwrap()
        .value
        .clone()
    {
        Some(AccessValue::Number { now, .. }) => now,
        other => panic!("{other:?}"),
    };
    assert_eq!(value(&mut h), 5.);
    h.perform_accessibility_action(id("Volume"), &AccessAction::Decrement);
    h.perform_accessibility_action(id("Volume"), &AccessAction::Decrement);
    assert_eq!(value(&mut h), 3.);
    h.perform_accessibility_action(id("Volume"), &AccessAction::SetValueNumber(9.2));
    assert_eq!(value(&mut h), 9.);
    // Switch and checkbox toggle on Press.
    h.perform_accessibility_action(id("Wi-Fi"), &AccessAction::Press);
    h.perform_accessibility_action(id("Subscribe"), &AccessAction::Press);
    let t = h.accessibility_tree();
    assert_eq!(
        t.find_by_name("Wi-Fi").unwrap().states.checked,
        Some(Toggled::True)
    );
    assert_eq!(
        t.find_by_name("Subscribe").unwrap().states.checked,
        Some(Toggled::True)
    );
    // Text value.
    h.perform_accessibility_action(
        id("email"),
        &AccessAction::SetValueText("b@example.com".into()),
    );
    assert_eq!(
        h.accessibility_tree().find_by_name("email").unwrap().value,
        Some(AccessValue::Text("b@example.com".into()))
    );
    // Search value + clear button.
    h.perform_accessibility_action(id("Search"), &AccessAction::SetValueText("rust".into()));
    let t = h.accessibility_tree();
    assert_eq!(
        t.find_by_name("Search").unwrap().value,
        Some(AccessValue::Text("rust".into()))
    );
    let clear = t.find_by_name("Clear search").unwrap().id;
    h.perform_accessibility_action(clear, &AccessAction::Press);
    assert_eq!(
        h.accessibility_tree().find_by_name("Search").unwrap().value,
        Some(AccessValue::Text(String::new()))
    );
    // Tabs: Press selects, like a click.
    h.perform_accessibility_action(id("Two"), &AccessAction::Press);
    let t = h.accessibility_tree();
    assert_eq!(t.find_by_name("Two").unwrap().states.selected, Some(true));
    assert_eq!(t.find_by_name("One").unwrap().states.selected, Some(false));
    // Focus moves keyboard focus; unknown ids are ignored.
    let r = h.perform_accessibility_action(id("Save"), &AccessAction::Focus);
    assert!(r.request_focus);
    assert!(
        !h.perform_accessibility_action(WidgetId::from_raw(u64::MAX), &AccessAction::Press)
            .handled
    );
}

#[test]
fn slider_actions_equal_keyboard_input() {
    let mk = || Slider::new(0., 10., 4.).with_step(2.);
    let mut a = host(mk(), false);
    let mut b = host(mk(), false);
    let (id, id_b) = (a.widget.id(), b.widget.id());
    a.layout();
    b.layout();
    b.focused = Some(id_b);
    for (action, k) in [
        (AccessAction::Increment, Key::ArrowUp),
        (AccessAction::Increment, Key::ArrowUp),
        (AccessAction::Decrement, Key::ArrowDown),
    ] {
        a.perform_accessibility_action(id, &action);
        b.dispatch(&key(k));
        assert_eq!(a.widget.value(), b.widget.value());
    }
    assert_eq!(a.widget.value(), 6.);
}

#[test]
fn vertical_slider_and_combo_box_expose_and_route_actions() {
    let mut h = host(VerticalSlider::new(0., 100., 50.).with_step(10.), false);
    let id = h.widget.id();
    h.layout();
    h.perform_accessibility_action(id, &AccessAction::Increment);
    assert_eq!(h.widget.value(), 60.);

    let mut h = host(PickList::new(["Oak", "Birch"]), false);
    let id = h.widget.id();
    let tree = h.accessibility_tree();
    assert_eq!(tree.root.access_role, AccessRole::ComboBox);
    assert_eq!(tree.root.states.expanded, Some(false));
    assert_eq!(tree.root.value, Some(AccessValue::Text("Oak".into())));
    h.perform_accessibility_action(id, &AccessAction::Expand);
    let tree = h.accessibility_tree();
    assert_eq!(tree.root.states.expanded, Some(true));
    assert!(tree.iter().any(|n| n.access_role == AccessRole::ListBox));
    assert_eq!(
        tree.iter()
            .filter(|n| n.access_role == AccessRole::ListBoxOption)
            .count(),
        2
    );
    h.perform_accessibility_action(id, &AccessAction::Collapse);
    assert_eq!(h.accessibility_tree().root.states.expanded, Some(false));
}

#[test]
fn pointer_fallback_presses_nodes_without_an_action_handler() {
    // List rows share the list's widget id; Press falls back to a pointer click at the row.
    let items = vec![
        ListRowItem::new("a", "Alpha"),
        ListRowItem::new("b", "Beta"),
    ];
    let mut h = host(List::new(items), false);
    let tree = h.accessibility_tree();
    let beta = tree.find_by_name("Beta").map(|n| n.id).unwrap();
    assert!(tree.find_by_name("Beta").unwrap().access_role == AccessRole::ListBoxOption);
    h.perform_accessibility_action(beta, &AccessAction::Press);
    assert_eq!(h.widget.selected_index(), Some(1));
}

// ---------- Probe lint ----------

#[test]
fn probe_flags_accessibility_mistakes() {
    let v = Rect::new(0., 0., 400., 400.);
    let b = Rect::new(10., 10., 100., 44.);
    let audit = |n: LayoutNode, compact| audit_tree(&n, v, compact);
    // Unnamed interactive control.
    let f = audit(
        LayoutNode::new(WidgetId::from_raw(1), "  ", WidgetRole::Control, b),
        false,
    );
    assert!(
        f.iter()
            .any(|f| f.kind == FindingKind::MissingAccessibleName)
    );
    // A semantics name satisfies the lint.
    let f = audit(
        LayoutNode::new(WidgetId::from_raw(1), "", WidgetRole::Control, b)
            .with_semantics(Semantics::new(AccessRole::Button).named("Close")),
        false,
    );
    assert!(f.is_empty(), "{f:?}");
    // Focusable container.
    let f = audit(
        LayoutNode::new(WidgetId::from_raw(2), "Panel", WidgetRole::Container, b)
            .with_interactive(true),
        false,
    );
    assert!(f.iter().any(|f| f.kind == FindingKind::FocusableContainer));
    // Slider with no / degenerate range.
    for sem in [
        Semantics::new(AccessRole::Slider).named("Vol"),
        Semantics::new(AccessRole::Slider)
            .named("Vol")
            .with_range(1., 5., 5., 1.),
        Semantics::new(AccessRole::Slider)
            .named("Vol")
            .with_text_value("loud"),
    ] {
        let f = audit(
            LayoutNode::new(WidgetId::from_raw(3), "Vol", WidgetRole::Control, b)
                .with_semantics(sem),
            false,
        );
        assert!(
            f.iter().any(|f| f.kind == FindingKind::SliderWithoutRange),
            "{f:?}"
        );
    }
    let f = audit(
        LayoutNode::new(WidgetId::from_raw(3), "Vol", WidgetRole::Control, b).with_semantics(
            Semantics::new(AccessRole::Slider)
                .named("Vol")
                .with_range(2., 0., 5., 1.),
        ),
        false,
    );
    assert!(f.is_empty(), "{f:?}");
}

#[test]
fn widgets_pass_the_accessibility_lint_in_all_configurations() {
    for theme in [Theme::default_dark(), Theme::default_light()] {
        for compact in [false, true] {
            let mut h = HeadlessHost::new(form(), theme.clone(), 640, 900, 1., compact);
            let findings = h.audit();
            assert!(findings.is_empty(), "{compact}: {findings:#?}");
        }
    }
}

// ---------- Gallery ----------

#[test]
fn gallery_has_zero_findings_and_named_interactive_nodes_everywhere() {
    for mode in [ThemeMode::Dark, ThemeMode::Light] {
        for compact in [false, true] {
            for section in ["themes", "controls", "surfaces", "data", "overlays"] {
                let app = GalleryApp::new(section, mode);
                let theme = app.active_theme.clone();
                let mut h = HeadlessHost::new(
                    app,
                    theme,
                    if compact { 390 } else { 1200 },
                    840,
                    1.,
                    compact,
                )
                .with_padding(Insets::all(0.));
                let findings = h.audit();
                assert!(
                    findings.is_empty(),
                    "{section} {mode:?} {compact}: {findings:#?}"
                );
                let tree = h.accessibility_tree();
                assert!(
                    tree.iter()
                        .all(|n| !n.interactive || !n.label.trim().is_empty())
                );
                // Every id in the snapshot is unique.
                let mut ids: Vec<_> = tree.iter().map(|n| n.id.raw()).collect();
                let len = ids.len();
                ids.sort_unstable();
                ids.dedup();
                assert_eq!(ids.len(), len, "{section}: duplicate ids");
            }
        }
    }
}

#[test]
fn gallery_actions_reach_nested_widgets() {
    let app = GalleryApp::new("themes", ThemeMode::Dark);
    let theme = app.active_theme.clone();
    let mut h = HeadlessHost::new(app, theme, 1200, 840, 1., false).with_padding(Insets::all(0.));
    let tree = h.accessibility_tree();
    let tabs = tree
        .iter()
        .filter(|n| n.access_role == AccessRole::Tab)
        .map(|n| (n.id, n.label.clone(), n.states.selected))
        .collect::<Vec<_>>();
    assert!(tabs.len() >= 5, "{tabs:?}");
    let (id, name, selected) = tabs.iter().find(|t| t.2 == Some(false)).cloned().unwrap();
    assert_eq!(selected, Some(false));
    h.perform_accessibility_action(id, &AccessAction::Press);
    let after = h.accessibility_tree();
    assert_eq!(
        after.find_by_name(&name).unwrap().states.selected,
        Some(true)
    );
}

// ---------- macOS adapter (pure layer) ----------

#[cfg(target_os = "macos")]
#[test]
fn macos_role_mapping_and_element_registry() {
    use rusty_gui::platform::macos_accessibility::{ElementRegistry, native_role, native_subrole};
    assert_eq!(native_role(AccessRole::Button), "AXButton");
    assert_eq!(native_role(AccessRole::Checkbox), "AXCheckBox");
    assert_eq!(native_role(AccessRole::Switch), "AXCheckBox");
    assert_eq!(native_subrole(AccessRole::Switch), Some("AXSwitch"));
    assert_eq!(native_role(AccessRole::Radio), "AXRadioButton");
    assert_eq!(native_role(AccessRole::Slider), "AXSlider");
    assert_eq!(native_role(AccessRole::TextBox), "AXTextField");
    assert_eq!(native_role(AccessRole::MultilineTextBox), "AXTextArea");
    assert_eq!(native_subrole(AccessRole::SearchBox), Some("AXSearchField"));
    assert_eq!(native_role(AccessRole::ComboBox), "AXComboBox");
    assert_eq!(native_role(AccessRole::Tab), "AXRadioButton");
    assert_eq!(native_subrole(AccessRole::Tab), Some("AXTabButton"));
    assert_eq!(native_role(AccessRole::TabList), "AXTabGroup");
    assert_eq!(native_role(AccessRole::Table), "AXTable");
    assert_eq!(native_role(AccessRole::Row), "AXRow");
    assert_eq!(native_role(AccessRole::Cell), "AXCell");
    assert_eq!(native_role(AccessRole::ProgressBar), "AXProgressIndicator");
    assert_eq!(
        native_subrole(AccessRole::Dialog),
        Some("AXApplicationDialog")
    );
    assert_eq!(
        native_subrole(AccessRole::AlertDialog),
        Some("AXApplicationDialog")
    );
    assert_eq!(native_role(AccessRole::Heading(2)), "AXHeading");
    assert_eq!(native_role(AccessRole::Group), "AXGroup");
    assert_eq!(native_role(AccessRole::StaticText), "AXStaticText");

    let mut h = host(form(), false);
    let tree = h.accessibility_tree();
    let mut reg = ElementRegistry::default();
    reg.rebuild(&tree);
    for n in tree.iter() {
        let slot = reg.slot(n.id).expect("registered");
        assert_eq!(reg.id(slot), Some(n.id));
    }
    assert_eq!(reg.id(usize::MAX), None);
    assert_eq!(reg.slot(WidgetId::from_raw(u64::MAX)), None);
    // Stable slots across rebuilds for surviving nodes.
    let before = tree.find_by_name("Save").map(|n| reg.slot(n.id)).unwrap();
    reg.rebuild(&tree);
    assert_eq!(reg.slot(tree.find_by_name("Save").unwrap().id), before);
}

// ---------- Declarative runtime host ----------

mod declarative {
    use super::*;
    use rusty_gui::{
        core::WindowId,
        error::LayoutError,
        geometry::{Constraints, Point, Size},
        runtime::*,
        tree::*,
    };
    use std::any::{Any, TypeId};

    struct Counter;
    impl DeclarativeWidget<u32> for Counter {
        fn tag(&self) -> TypeId {
            TypeId::of::<Self>()
        }
        fn state(&self) -> Box<dyn Any> {
            Box::new(())
        }
        fn size(&self) -> Size {
            Size::new(100., 50.)
        }
        fn layout(
            &self,
            t: &mut Tree,
            c: Constraints,
            _: &UiContext,
        ) -> Result<LayoutNode, LayoutError> {
            Ok(LayoutNode::new(
                t.id(),
                "Count",
                WidgetRole::Control,
                Rect::from_origin_size(Point::ZERO, c.constrain(self.size())),
            )
            .with_semantics(Semantics::new(AccessRole::Button).named("Count"))
            .with_interactive(true))
        }
        fn event(
            &self,
            _: &mut Tree,
            l: &LayoutNode,
            e: &Event,
            ctx: &UiContext,
            out: &mut dyn MessageSink<u32>,
        ) -> EventStatus {
            let activate = matches!(
                e,
                Event::PointerDown { .. }
                    | Event::KeyDown {
                        key: Key::Enter,
                        ..
                    }
            );
            let step = matches!(
                e,
                Event::KeyDown {
                    key: Key::ArrowUp,
                    ..
                }
            );
            if ctx.is_focused(l.id) && (activate || step) {
                out.emit(if step { 10 } else { 1 });
                return EventStatus::Captured;
            }
            EventStatus::Ignored
        }
        fn draw(&self, _: &Tree, _: &LayoutNode, _: &mut Canvas, _: &UiContext) {}
    }
    struct App(u32);
    impl ReactiveApp for App {
        type Message = u32;
        fn new() -> (Self, Task<u32>) {
            (Self(0), Task::none())
        }
        fn update(&mut self, v: u32) -> Task<u32> {
            self.0 += v;
            Task::none()
        }
        fn subscription(&self) -> Subscription<u32> {
            Subscription::none()
        }
    }
    impl Application for App {
        fn view(&self, _: WindowId) -> Element<'_, u32> {
            Element::new(Counter)
        }
    }

    #[test]
    fn application_host_routes_actions_as_pointer_and_keyboard_input() -> Result<(), Error> {
        let mut h = ApplicationHost::<App>::with_driver(
            WindowId(3),
            RuntimeDriver::with_fake_clock(FakeClock::new()),
        );
        h.render(100, 50, 1., false)?;
        let tree = h.accessibility_tree().expect("layout");
        let node = tree.find_by_name("Count").expect("node");
        assert_eq!(node.access_role, AccessRole::Button);
        let id = node.id;
        h.perform_accessibility_action(id, &AccessAction::Press);
        assert_eq!(h.app().0, 1);
        h.perform_accessibility_action(id, &AccessAction::Increment);
        assert_eq!(h.app().0, 11);
        assert!(
            h.perform_accessibility_action(id, &AccessAction::Focus)
                .request_focus
        );
        assert!(
            !h.perform_accessibility_action(WidgetId::from_raw(1 << 40), &AccessAction::Press)
                .handled
        );
        assert_eq!(h.app().0, 11);
        Ok(())
    }
}

// ---------- Overlays, menus, tables, scrolling ----------

#[test]
fn dialog_menu_tooltip_table_and_terminal_declare_semantics() {
    let layers = std::rc::Rc::new(std::cell::RefCell::new(LayerStack::new()));
    let mut dialog = Dialog::new("Delete file")
        .with_description("This cannot be undone.")
        .with_layers(layers.clone());
    dialog.open();
    let mut h = host(dialog, false);
    let tree = h.accessibility_tree();
    assert_eq!(tree.root.access_role, AccessRole::Dialog);
    assert_eq!(tree.root.label, "Delete file");
    assert_eq!(
        tree.root.description.as_deref(),
        Some("This cannot be undone.")
    );

    let mut prompt = PromptCard::new("Allow?", "Let it read notes.").with_layers(layers.clone());
    prompt.open();
    let tree = host(prompt, false).accessibility_tree();
    assert_eq!(tree.root.access_role, AccessRole::AlertDialog);

    let terminal = Terminal::new();
    let tree = host(terminal, false).accessibility_tree();
    assert_eq!(tree.root.access_role, AccessRole::Terminal);
    assert!(matches!(tree.root.value, Some(AccessValue::Text(_))));

    let tree = host(ProgressRing::new(Some(40)), false).accessibility_tree();
    assert_eq!(tree.root.access_role, AccessRole::ProgressBar);
    assert_eq!(
        tree.root
            .value
            .as_ref()
            .map(AccessValue::display)
            .as_deref(),
        Some("40%")
    );

    let bar = host(ProgressBar::new(25., 50.), false).accessibility_tree();
    assert_eq!(
        bar.root.value.as_ref().map(AccessValue::display).as_deref(),
        Some("50%")
    );
}

#[test]
fn scrollable_exposes_scroll_area_and_scrolls_descendants_into_view() {
    let mut col = Column::new();
    let mut last = None;
    for i in 0..30 {
        let b = Button::new(format!("Item {i}"));
        last = Some(b.id());
        col = col.push(b);
    }
    let mut h = HeadlessHost::new(
        Scrollable::new(col),
        Theme::default_dark(),
        300,
        200,
        1.,
        false,
    );
    let tree = h.accessibility_tree();
    assert_eq!(tree.root.access_role, AccessRole::ScrollArea);
    assert!(tree.root.supports(AccessActionKind::ScrollIntoView));
    let target = last.expect("last");
    let before = tree.find(target).expect("node").bounds.y;
    assert!(before > 200.);
    h.perform_accessibility_action(target, &AccessAction::ScrollIntoView);
    let after = h.accessibility_tree().find(target).expect("node").bounds.y;
    assert!(after < before && after < 200., "{before} -> {after}");
}

#[test]
fn actions_work_while_the_window_is_inactive() {
    // Assistive technology (Voice Control, Switch Control, automation) targets background
    // windows too, as native AppKit controls allow. A blurred window must still act.
    let mut h = host(Button::new("Go"), false);
    let id = h.widget.id();
    h.layout();
    h.dispatch(&Event::FocusLost);
    assert!(
        h.perform_accessibility_action(id, &AccessAction::Press)
            .handled
    );
    assert!(h.widget.was_clicked());
    // Ordinary input stays ignored while blurred.
    h.focused = Some(id);
    assert!(!h.dispatch(&key(Key::Enter)).handled);
}

#[cfg(target_os = "macos")]
#[test]
fn macos_elements_only_expose_declared_actions() {
    use rusty_gui::platform::macos_accessibility::{selector_action, selector_allowed};
    let text: &[AccessActionKind] = &[];
    let button = [AccessActionKind::Focus, AccessActionKind::Press];
    let slider = [
        AccessActionKind::Focus,
        AccessActionKind::Increment,
        AccessActionKind::Decrement,
        AccessActionKind::SetValue,
    ];
    for sel in [
        "accessibilityPerformPress",
        "accessibilityPerformIncrement",
        "accessibilityPerformDecrement",
        "accessibilityPerformShowMenu",
    ] {
        assert!(selector_action(sel).is_some());
        assert!(
            !selector_allowed(sel, text),
            "static text must not expose {sel}"
        );
    }
    assert!(selector_allowed("accessibilityPerformPress", &button));
    assert!(!selector_allowed("accessibilityPerformIncrement", &button));
    assert!(selector_allowed("accessibilityPerformIncrement", &slider));
    assert!(selector_allowed("setAccessibilityValue:", &slider));
    assert!(!selector_allowed("setAccessibilityValue:", &button));
    // Attributes are never gated.
    assert!(selector_allowed("accessibilityLabel", text));
    assert!(selector_action("accessibilityFrame").is_none());
}

fn gallery_host() -> HeadlessHost<GalleryApp> {
    let app = GalleryApp::new("themes", ThemeMode::Dark);
    let theme = app.active_theme.clone();
    HeadlessHost::new(app, theme, 1200, 840, 1., false).with_padding(Insets::all(0.))
}

fn press_first_unselected_tab(h: &mut HeadlessHost<GalleryApp>) {
    let tree = h.accessibility_tree();
    let id = tree
        .iter()
        .find(|n| n.access_role == AccessRole::Tab && n.states.selected == Some(false))
        .map(|n| n.id);
    let Some(id) = id else {
        panic!("gallery has an unselected tab");
    };
    h.perform_accessibility_action(id, &AccessAction::Press);
}

fn settle(h: &mut HeadlessHost<GalleryApp>) -> usize {
    let mut ticks = 0;
    while h.step_tick(16.).is_some() && ticks < 600 {
        ticks += 1;
    }
    ticks
}

#[test]
fn actions_in_an_inactive_window_finish_their_animations() {
    // The press starts the tab indicator slide; it must run to completion even though the
    // window is in the background, exactly like the same press in an active window.
    let mut active = gallery_host();
    press_first_unselected_tab(&mut active);
    assert!(settle(&mut active) > 0, "tab switch animates");

    let mut inactive = gallery_host();
    inactive.dispatch(&Event::FocusLost);
    press_first_unselected_tab(&mut inactive);
    assert!(settle(&mut inactive) > 0, "background window still ticks");
    assert!(!inactive.is_tick_armed(), "ticks stop once settled");
    assert!(
        active.render().data == inactive.render().data,
        "inactive window must end in the same state as the active one"
    );
}

#[test]
fn press_action_leaves_no_hover_behind() {
    // Assistive technology has no pointer: the synthesized click must not leave hover state.
    let mut h = gallery_host();
    press_first_unselected_tab(&mut h);
    settle(&mut h);
    let after_press = h.render();
    h.dispatch(&Event::PointerMove(Point::new(-1., -1.)));
    settle(&mut h);
    assert!(
        after_press.data == h.render().data,
        "press left a hover highlight"
    );
}

// ---------- Name quality probe ----------

fn probe_kinds(layout: &LayoutNode) -> Vec<FindingKind> {
    probe::audit_tree(layout, Rect::new(0., 0., 600., 400.), false)
        .into_iter()
        .map(|f| f.kind)
        .filter(|k| *k != FindingKind::SiblingOverlap)
        .collect()
}

fn control(name: &str, role: AccessRole) -> LayoutNode {
    LayoutNode::new(
        WidgetId::next(),
        name,
        WidgetRole::Control,
        Rect::new(0., 0., 100., 40.),
    )
    .with_semantics(Semantics::new(role).named(name))
}

#[test]
fn name_issue_classifies_generic_and_placeholder_names() {
    assert_eq!(
        name_issue("Slider", None, AccessRole::Slider),
        Some(NameIssue::Generic)
    );
    assert_eq!(
        name_issue("Color picker", None, AccessRole::Button),
        Some(NameIssue::Generic)
    );
    assert_eq!(
        name_issue("YYYY-MM-DD", None, AccessRole::TextBox),
        Some(NameIssue::PlaceholderOnly)
    );
    assert_eq!(
        name_issue("#rrggbb", None, AccessRole::TextBox),
        Some(NameIssue::PlaceholderOnly)
    );
    assert_eq!(
        name_issue(
            "Search projects",
            Some("search PROJECTS"),
            AccessRole::SearchBox
        ),
        Some(NameIssue::PlaceholderOnly)
    );
    assert_eq!(name_issue("Volume", None, AccessRole::Slider), None);
    assert_eq!(name_issue("Progress", None, AccessRole::StaticText), None);
    assert_eq!(name_issue("", None, AccessRole::Button), None);
    assert!(looks_like_format_hint("hh:mm"));
    assert!(!looks_like_format_hint("Hello"));
    assert!(!looks_like_format_hint("1-2"));
}

#[test]
fn probe_reports_generic_and_placeholder_only_names() {
    let root = LayoutNode::new(
        WidgetId::next(),
        "root",
        WidgetRole::Container,
        Rect::new(0., 0., 600., 400.),
    )
    .with_children(vec![
        control("PickList", AccessRole::ComboBox),
        control("Team", AccessRole::ComboBox),
        control("YYYY-MM-DD", AccessRole::TextBox),
        control("Email", AccessRole::TextBox).with_semantics(
            Semantics::new(AccessRole::TextBox)
                .named("Email")
                .with_placeholder("Email"),
        ),
    ]);
    let kinds = probe_kinds(&root);
    assert_eq!(
        kinds,
        vec![
            FindingKind::GenericAccessibleName,
            FindingKind::PlaceholderOnlyName,
            FindingKind::PlaceholderOnlyName,
        ]
    );
}

#[test]
fn unlabeled_widgets_get_fallback_names_that_the_probe_rejects() {
    // A bare TextBox with only a placeholder no longer takes the placeholder as its name.
    let mut h = host(TextBox::new().with_placeholder("name@example.com"), false);
    let tree = h.accessibility_tree();
    let node = tree.iter().find(|n| n.interactive).expect("textbox");
    assert_eq!(node.placeholder.as_deref(), Some("name@example.com"));
    assert_ne!(node.label, "name@example.com");
    let findings = h.audit();
    assert!(
        findings
            .iter()
            .any(|f| f.kind == FindingKind::GenericAccessibleName),
        "{findings:?}"
    );
    // Labeling it clears the finding.
    let mut h = host(
        TextBox::new()
            .with_label("Email")
            .with_placeholder("name@example.com"),
        false,
    );
    assert!(h.audit().is_empty());
}

#[test]
fn layout_only_wrappers_are_hidden_but_titled_groups_stay() {
    let r = Rect::new(0., 0., 100., 100.);
    let leaf = |name| control(name, AccessRole::Button);
    let layout = LayoutNode::new(WidgetId::next(), "Gallery", WidgetRole::Container, r)
        .with_children(vec![
            LayoutNode::new(WidgetId::next(), "Panel", WidgetRole::Surface, r)
                .with_children(vec![leaf("A")]),
            LayoutNode::new(WidgetId::next(), "Panel", WidgetRole::Surface, r)
                .with_semantics(Semantics::new(AccessRole::Group).named("Progress details"))
                .with_children(vec![leaf("B")]),
        ]);
    let tree = AccessibilityTree::from_layout(&layout, None);
    assert!(tree.find_by_name("Panel").is_none());
    let group = tree.find_by_name("Progress details").expect("titled group");
    assert_eq!(group.children.len(), 1);
    assert!(tree.find_by_name("A").is_some());
    assert_eq!(tree.root.label, "Gallery");
}

#[test]
fn widgets_expose_labels_and_placeholders_separately() {
    let mut h = host(
        Column::new()
            .push(
                SearchField::new()
                    .with_label("Search projects")
                    .with_placeholder("Type to filter"),
            )
            .push(PickList::new(["A", "B"]).with_label("Team"))
            .push(Slider::new(0., 10., 4.).with_label("Volume"))
            .push(DatePicker::new().with_label("Due date")),
        false,
    );
    let tree = h.accessibility_tree();
    let search = tree.find_by_name("Search projects").expect("search");
    assert_eq!(search.placeholder.as_deref(), Some("Type to filter"));
    assert!(tree.find_by_name("Team").is_some());
    assert!(tree.find_by_name("Due date").is_some());
    assert!(tree.find_by_name("Show calendar").is_some());
    assert!(h.audit().is_empty());
}

// ---------- Live regions ----------

fn live_of(layout: &LayoutNode) -> Vec<(String, LivePoliteness)> {
    AccessibilityTree::from_layout(layout, None)
        .iter()
        .filter(|n| n.live != LivePoliteness::Off)
        .map(|n| (n.label.clone(), n.live))
        .collect()
}

#[test]
fn status_widgets_declare_live_regions() {
    let mut h = host(
        Column::new()
            .push(Badge::new("In sync").with_live(LivePoliteness::Polite))
            .push(Badge::new("Static"))
            .push(Notice::new("Disk full", "Free space.").with_tone(Tone::Danger))
            .push(Notice::new("Saved", "All changes stored.").with_tone(Tone::Success))
            .push(Notice::new("Plain", "Neutral notice.")),
        false,
    );
    let layout = h.layout();
    let live = live_of(&layout);
    assert!(live.contains(&("In sync".to_owned(), LivePoliteness::Polite)));
    assert!(live.contains(&("Disk full".to_owned(), LivePoliteness::Assertive)));
    assert!(live.contains(&("Saved".to_owned(), LivePoliteness::Polite)));
    assert!(!live.iter().any(|(n, _)| n == "Static" || n == "Plain"));
    let tree = h.accessibility_tree();
    assert_eq!(
        tree.find_by_name("Disk full").map(|n| n.access_role),
        Some(AccessRole::Alert)
    );
}

#[test]
fn status_pill_announces() {
    let mut h = host(StatusPill::new(ActivityState::Working), false);
    let tree = h.accessibility_tree();
    let pill = tree.find_by_name("Working").expect("pill");
    assert_eq!(pill.access_role, AccessRole::Status);
    assert_eq!(pill.live, LivePoliteness::Polite);
}

// ---------- Table sort ----------

#[test]
fn table_headers_report_sort_state() {
    let table = Table::new(
        vec![
            TableColumn::new("a", "Name").with_sortable(true),
            TableColumn::new("b", "Note"),
        ],
        vec![
            TableRow::new("r1", vec!["x".into(), "1".into()]),
            TableRow::new("r2", vec!["y".into(), "2".into()]),
        ],
    )
    .with_label("Items");
    let mut h = host(table, false);
    let sort_of = |h: &mut HeadlessHost<Table>, name: &str| {
        h.accessibility_tree()
            .find_by_name(name)
            .and_then(|n| n.sort)
    };
    assert_eq!(sort_of(&mut h, "Name"), Some(AccessSort::None));
    assert_eq!(sort_of(&mut h, "Note"), None);
    let id = h
        .accessibility_tree()
        .find_by_name("Name")
        .map(|n| n.id)
        .expect("header");
    h.perform_accessibility_action(id, &AccessAction::Press);
    assert_eq!(sort_of(&mut h, "Name"), Some(AccessSort::Ascending));
    h.perform_accessibility_action(id, &AccessAction::Press);
    assert_eq!(sort_of(&mut h, "Name"), Some(AccessSort::Descending));
    assert!(h.accessibility_tree().find_by_name("Items").is_some());
}

// ---------- Context menus ----------

#[test]
fn context_menu_advertises_and_handles_show_menu() {
    let layers = std::rc::Rc::new(std::cell::RefCell::new(LayerStack::new()));
    let items = vec![
        MenuItem::action("cut", "Cut"),
        MenuItem::action("copy", "Copy"),
    ];
    let menu = ContextMenu::new(Button::new("Options"), items).with_layers(layers);
    let mut h = host(menu, false);
    let tree = h.accessibility_tree();
    let node = tree.find_by_name("Options").expect("child");
    assert!(node.supports(AccessActionKind::ShowMenu));
    let id = node.id;
    let resp = h.perform_accessibility_action(id, &AccessAction::ShowMenu);
    assert!(resp.handled || resp.needs_repaint);
    let tree = h.accessibility_tree();
    let popup = tree.find_by_name("Context menu").expect("menu");
    assert_eq!(popup.access_role, AccessRole::Menu);
    let names: Vec<_> = popup
        .children
        .iter()
        .filter(|c| c.access_role == AccessRole::MenuItem)
        .map(|c| c.label.clone())
        .collect();
    assert_eq!(names, vec!["Cut", "Copy"]);
}

#[test]
fn menu_button_opens_on_show_menu() {
    let mut h = host(
        MenuButton::new("Actions", [MenuItem::action("a", "Open")]),
        false,
    );
    let tree = h.accessibility_tree();
    let trigger = tree.find_by_name("Actions").expect("trigger");
    assert!(trigger.supports(AccessActionKind::ShowMenu));
    let id = trigger.id;
    h.perform_accessibility_action(id, &AccessAction::ShowMenu);
    assert!(h.accessibility_tree().find_by_name("Open").is_some());
}

// ---------- macOS adapter additions ----------

#[cfg(target_os = "macos")]
#[test]
fn macos_heading_sort_selection_and_token_guards() {
    use rusty_gui::platform::macos_accessibility::{
        ViewTokens, heading_level, native_sort_direction, role_description, selected_children,
    };
    assert_eq!(heading_level(AccessRole::Heading(2)), Some(2));
    assert_eq!(heading_level(AccessRole::Heading(9)), Some(6));
    assert_eq!(heading_level(AccessRole::Button), None);
    assert_eq!(native_sort_direction(AccessSort::Ascending), 1);
    assert_eq!(native_sort_direction(AccessSort::Descending), 2);
    assert_eq!(native_sort_direction(AccessSort::None), 0);
    assert_eq!(native_sort_direction(AccessSort::Other), 0);
    assert_eq!(
        role_description(AccessRole::Group, Some("gauge")).as_deref(),
        Some("gauge")
    );
    assert_eq!(
        role_description(AccessRole::Switch, None).as_deref(),
        Some("switch")
    );
    assert_eq!(role_description(AccessRole::Button, None), None);

    let mut h = host(form(), false);
    let tree = h.accessibility_tree();
    let tabs = tree.find_by_name("Pages").expect("tabs");
    let selected = selected_children(tabs);
    assert_eq!(selected.len(), 1);
    assert_eq!(selected[0], tabs.children[0].id);

    let mut tokens = ViewTokens::default();
    let a = tokens.register(0x1000);
    assert_eq!(tokens.resolve(a), Some(0x1000));
    tokens.unregister(a);
    assert_eq!(tokens.resolve(a), None);
    // A new window reusing the same view address gets a different token; the stale one stays dead.
    let b = tokens.register(0x1000);
    assert_ne!(a, b);
    assert_eq!(tokens.resolve(a), None);
    assert_eq!(tokens.resolve(b), Some(0x1000));
}

// ---------- Pressing through a click ----------

/// Counts the clicks on it and has no accessibility handling of its own.
struct Clicked {
    id: WidgetId,
    size: Size,
    bounds: Rect,
    name: &'static str,
    clicks: std::rc::Rc<std::cell::Cell<usize>>,
}

impl Clicked {
    fn new(name: &'static str, height: f32) -> (Self, std::rc::Rc<std::cell::Cell<usize>>) {
        let clicks = std::rc::Rc::default();
        let widget = Self {
            id: WidgetId::next(),
            size: Size::new(200., height),
            bounds: Rect::ZERO,
            name,
            clicks: std::rc::Rc::clone(&clicks),
        };
        (widget, clicks)
    }
}

impl Widget for Clicked {
    fn id(&self) -> WidgetId {
        self.id
    }
    fn measure(&self, _: Constraints, _: &UiContext<'_>) -> Size {
        self.size
    }
    fn layout(&mut self, r: Rect, _: &UiContext<'_>) -> LayoutNode {
        self.bounds = r;
        LayoutNode::new(self.id, self.name, WidgetRole::Control, r)
    }
    fn paint(&self, _: &mut Canvas<'_>, _: &UiContext<'_>) {}
    fn handle_event(&mut self, e: &Event, _: &UiContext<'_>) -> EventResponse {
        match e {
            Event::PointerDown { pos, .. } if self.bounds.contains_half_open(*pos) => {
                self.clicks.set(self.clicks.get() + 1);
                EventResponse::HANDLED_REPAINT
            }
            _ => EventResponse::IGNORED,
        }
    }
}

#[test]
fn pressing_a_scrolled_out_control_scrolls_to_it_and_presses_nothing_else() {
    for compact in [false, true] {
        let mut clicks = Vec::new();
        let mut column = Column::new();
        for name in ["one", "two", "three", "four", "five", "six"] {
            let (widget, count) = Clicked::new(name, 150.);
            column = column.push(widget);
            clicks.push(count);
        }
        let mut h = host(Scrollable::new(column), compact);
        let last = h.accessibility_tree().find_by_name("six").expect("six").id;
        assert!(
            h.perform_accessibility_action(last, &AccessAction::Press)
                .needs_repaint
        );
        let counts: Vec<usize> = clicks.iter().map(|c| c.get()).collect();
        assert_eq!(counts, [0, 0, 0, 0, 0, 1], "compact={compact}");
        // And back up to the first, which is now above the view.
        let first = h.accessibility_tree().find_by_name("one").expect("one").id;
        h.perform_accessibility_action(first, &AccessAction::Press);
        assert_eq!(clicks[0].get(), 1);
    }
}

/// A page that knows nothing of screen readers around something that scrolls.
struct Plain(Scrollable<Column>);

impl Widget for Plain {
    fn id(&self) -> WidgetId {
        self.0.id()
    }
    fn measure(&self, c: Constraints, ctx: &UiContext<'_>) -> Size {
        self.0.measure(c, ctx)
    }
    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        self.0.layout(r, ctx)
    }
    fn paint(&self, canvas: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        self.0.paint(canvas, ctx);
    }
    fn handle_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        self.0.handle_event(e, ctx)
    }
}

#[test]
fn whatever_a_reader_goes_to_is_scrolled_into_view_as_a_whole() {
    let mut column = Column::new();
    for name in ["one", "two", "three", "four", "five", "six"] {
        column = column.push(Clicked::new(name, 150.).0);
    }
    let mut h = host(Plain(Scrollable::new(column)), false);
    for name in ["six", "two", "five", "one"] {
        let tree = h.accessibility_tree();
        let node = tree.find_by_name(name).expect(name);
        assert!(node.can_be_shown());
        h.perform_accessibility_action(node.id, &AccessAction::ScrollIntoView);
        let tree = h.accessibility_tree();
        let node = tree.find_by_name(name).expect(name);
        let view = node.viewport.expect("it scrolls");
        assert_eq!(node.bounds.intersection(&view), Some(node.bounds), "{name}");
        // It stays there when it is asked for once more.
        let again = h.perform_accessibility_action(node.id, &AccessAction::ScrollIntoView);
        assert!(again.handled && !again.needs_repaint, "{name}");
    }
}

/// A viewport that ignores the wheel, over a control that shares its point with a hidden row.
struct Stuck(Clicked, WidgetId);

impl Widget for Stuck {
    fn id(&self) -> WidgetId {
        self.1
    }
    fn measure(&self, c: Constraints, _: &UiContext<'_>) -> Size {
        Size::new(c.max_width, c.max_height)
    }
    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        let view = Rect::new(r.x, r.y, r.width, 50.);
        let below = Rect::new(r.x, r.y + 100., r.width, 40.);
        let row = LayoutNode::new(WidgetId::from_raw(77), "row", WidgetRole::Control, below);
        LayoutNode::new(self.1, "stuck", WidgetRole::Container, r).with_children(vec![
            LayoutNode::new(WidgetId::from_raw(78), "list", WidgetRole::Container, view)
                .with_clip_policy(ClipPolicy::ScrollViewport)
                .with_children(vec![row]),
            self.0.layout(below, ctx),
        ])
    }
    fn paint(&self, _: &mut Canvas<'_>, _: &UiContext<'_>) {}
    fn handle_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        self.0.handle_event(e, ctx)
    }
}

#[test]
fn a_control_that_cannot_be_reached_is_not_clicked_through_its_cover() {
    let (approve, clicks) = Clicked::new("Approve", 40.);
    let mut h = host(Stuck(approve, WidgetId::next()), false);
    let row = h.accessibility_tree().find_by_name("row").expect("row").id;
    h.perform_accessibility_action(row, &AccessAction::Press);
    assert_eq!(clicks.get(), 0);
    let approve = h
        .accessibility_tree()
        .find_by_name("Approve")
        .expect("approve")
        .id;
    h.perform_accessibility_action(approve, &AccessAction::Press);
    assert_eq!(clicks.get(), 1);
}

/// A screen that keeps the focus of its two controls to itself, as the window sees only it.
struct Screen {
    id: WidgetId,
    ids: [WidgetId; 2],
    at: usize,
    dialog: bool,
    filled: bool,
}

impl Screen {
    fn new() -> Self {
        Self {
            id: WidgetId::next(),
            ids: [WidgetId::next(), WidgetId::next()],
            at: 0,
            dialog: false,
            filled: false,
        }
    }
    fn rect(i: usize) -> Rect {
        Rect::new(20., 20. + 60. * i as f32, 120., 40.)
    }
}

impl Widget for Screen {
    fn id(&self) -> WidgetId {
        self.id
    }
    fn measure(&self, c: Constraints, _: &UiContext<'_>) -> Size {
        Size::new(c.max_width, c.max_height)
    }
    fn layout(&mut self, r: Rect, _: &UiContext<'_>) -> LayoutNode {
        let button = |i: usize, name: &str| {
            LayoutNode::new(self.ids[i], name, WidgetRole::Control, Self::rect(i))
                .with_interactive(true)
        };
        let news = LayoutNode::new(WidgetId::from_raw(77), "news", WidgetRole::Text, r)
            .with_semantics(
                Semantics::new(AccessRole::Status)
                    .named("Saved")
                    .live(LivePoliteness::Polite),
            );
        let mut nodes = vec![button(0, "First"), button(1, "Second"), news];
        if self.dialog {
            let id = WidgetId::from_raw(78);
            let yes = LayoutNode::new(WidgetId::from_raw(79), "Yes", WidgetRole::Control, r)
                .with_interactive(true);
            nodes.push(
                LayoutNode::new(id, "Sure?", WidgetRole::Overlay, r)
                    .with_semantics(Semantics::new(AccessRole::Dialog).named("Sure?"))
                    .with_focus_trap()
                    .with_children(vec![yes]),
            );
        }
        LayoutNode::new(self.id, "Screen", WidgetRole::Container, r).with_children(nodes)
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        if !ctx.is_focus_visible(self.id) {
            return;
        }
        let (r, t) = (Self::rect(self.at), ctx.theme);
        if self.filled {
            c.mark_focus(r);
            c.fill_rect(r, t.palette.selected);
        } else {
            let radii = CornerRadii::all(4.);
            c.draw_focus_ring(r, radii, t.focus_width, t.focus_offset, t.palette.focus);
        }
    }
    fn handle_event(&mut self, _: &Event, _: &UiContext<'_>) -> EventResponse {
        EventResponse::IGNORED
    }
}

#[test]
fn the_control_with_the_focus_ring_has_the_keyboard() {
    let mut h = host(Screen::new(), false);
    h.focused = Some(h.widget.id);
    for filled in [false, true] {
        for (at, name) in [(0, "First"), (1, "Second")] {
            (h.widget.at, h.widget.filled) = (at, filled);
            let tree = h.accessibility_tree();
            assert_eq!(tree.focused().map(|n| n.label.as_str()), Some(name));
        }
    }
}

#[test]
fn an_open_dialog_hides_what_lies_behind_it_but_not_the_news() {
    let mut h = host(Screen::new(), false);
    let names = |h: &mut HeadlessHost<Screen>| {
        let tree = h.accessibility_tree();
        let mut names: Vec<String> = tree.iter().skip(1).map(|n| n.label.clone()).collect();
        names.sort();
        names
    };
    assert_eq!(names(&mut h), ["First", "Saved", "Second"]);
    h.widget.dialog = true;
    assert_eq!(names(&mut h), ["Saved", "Sure?", "Yes"]);
}

#[test]
fn a_node_that_becomes_live_is_announced() {
    let tree = |live| {
        let row = Semantics::new(AccessRole::Button).named("Open notes");
        let row = if live {
            row.live(LivePoliteness::Polite)
        } else {
            row
        };
        let node = LayoutNode::new(
            WidgetId::from_raw(5),
            "row",
            WidgetRole::Control,
            Rect::ZERO,
        )
        .with_semantics(row);
        AccessibilityTree::from_layout(&node, None)
    };
    let said = |a, b| {
        let changes = rusty_gui::accessibility::diff_trees(&tree(a), &tree(b));
        changes
            .iter()
            .filter(|c| matches!(c, AccessibilityChange::Announcement { .. }))
            .count()
    };
    assert_eq!((said(false, true), said(true, true)), (1, 0));
}

#[test]
fn tab_goes_into_a_scrolled_page_and_brings_its_control_into_view() {
    let mut column = Column::new();
    for i in 0..12 {
        column = column.push(Button::new(format!("Item {i}")));
    }
    let page = Scrollable::new(column);
    let mut h = HeadlessHost::new(page, Theme::default_dark(), 300, 120, 1., false);
    h.focused = Some(h.widget.id());
    for i in 0..12 {
        h.dispatch(&key(Key::Tab));
        let tree = h.accessibility_tree();
        let at = tree.focused().expect("a control has the keyboard");
        assert_eq!(at.label, format!("Item {i}"));
        let (top, end) = (at.bounds.y, at.bounds.bottom());
        assert!(top >= 0. && end <= 120., "Item {i} is at {top}..{end}");
    }
}

#[test]
fn a_theme_for_more_contrast_has_clear_words_and_lines() {
    for theme in [Theme::default_dark(), Theme::default_light()] {
        let p = theme.with_more_contrast().palette;
        for ground in [p.bg, p.surface, p.surface_raised, p.surface_overlay] {
            for word in [p.text, p.muted, p.accent_ink, p.danger, p.warning] {
                assert!(word.contrast_ratio(ground) >= 7.);
            }
            for line in [p.border, p.border_subtle, p.field_edge, p.focus] {
                assert!(line.contrast_ratio(ground) >= 3.);
            }
        }
    }
}

/// Two rows of the same choices, such as "Today, Week", sound alike without a name of their own.
#[test]
fn a_segmented_control_says_what_is_chosen_on_it() {
    let options = vec![
        SegmentOption::new("here", "Local"),
        SegmentOption::new("there", "Remote"),
    ];
    let choice = SegmentedControl::new(options).with_label("Where it runs");
    let tree = host(choice, false).accessibility_tree();
    let group = tree
        .iter()
        .find(|n| n.access_role == AccessRole::RadioGroup);
    assert_eq!(group.map(|n| n.label.as_str()), Some("Where it runs"));
}

#[test]
fn only_a_control_is_disabled_when_it_takes_no_input() {
    use rusty_gui::accessibility::AccessibilityTree;
    use rusty_gui::{AccessRole, LayoutNode, Semantics, WidgetRole};
    for (role, disabled) in [(AccessRole::Group, false), (AccessRole::Button, true)] {
        let area = Rect::new(0., 0., 80., 40.);
        let node = LayoutNode::new(WidgetId::next(), "Pages", WidgetRole::Control, area)
            .with_semantics(Semantics::new(role))
            .with_interactive(false);
        let tree = AccessibilityTree::from_layout(&node, None);
        assert_eq!(tree.root.states.disabled, disabled, "{role:?}");
    }
}

#[test]
fn a_page_can_request_solid_panels_and_restore_the_system_choice() {
    let system = platform::reduced_transparency();
    platform::page_asks_for_reduced_transparency(true);
    let solid = platform::reduced_transparency();
    platform::page_asks_for_reduced_transparency(false);
    assert!(solid);
    assert_eq!(platform::reduced_transparency(), system);
}

/// VoiceOver read every field and button as "collapsed", because each answered that it was not
/// open, and tables and trees as empty, because nothing told their rows.
#[cfg(target_os = "macos")]
#[test]
fn macos_offers_only_what_a_node_has() {
    use rusty_gui::platform::macos_accessibility::selector_applies;
    let node = |semantics: Semantics| {
        let mut root = LayoutNode::new(
            WidgetId::next(),
            "node",
            WidgetRole::Control,
            Rect::new(0., 0., 40., 40.),
        );
        root = root.with_semantics(semantics);
        AccessibilityTree::from_layout(&root, None).root
    };
    let open = "isAccessibilityExpanded";
    let shown = "isAccessibilityDisclosed";
    let button = node(Semantics::new(AccessRole::Button).named("Save"));
    let menu = node(
        Semantics::new(AccessRole::Button)
            .named("More")
            .expanded(false),
    );
    let file = node(Semantics::new(AccessRole::TreeItem).named("main.rs"));
    let folder = node(
        Semantics::new(AccessRole::TreeItem)
            .named("src")
            .expanded(false),
    );
    let table = node(Semantics::new(AccessRole::Table).named("Weather"));
    for (node, selector, applies) in [
        (&button, open, false),
        (&menu, open, true),
        (&file, shown, false),
        (&folder, shown, true),
        (&folder, open, false),
        (&button, "accessibilityRows", false),
        (&table, "accessibilityRows", true),
        (&table, "accessibilityColumns", true),
        (&button, "accessibilityMaxValue", false),
        (&button, "accessibilityLabel", true),
    ] {
        assert_eq!(
            selector_applies(selector, node),
            applies,
            "{selector} of {}",
            node.label
        );
    }
}

#[cfg(target_os = "macos")]
#[test]
fn macos_counts_the_whole_list_when_only_five_rows_are_in_view() {
    use AccessRole as R;
    use rusty_gui::platform::macos_accessibility::{
        row_count, row_index, selector_applies, set_attributes,
    };
    for (group, item, rows) in [
        (R::ListBox, R::ListBoxOption, true),
        (R::List, R::ListItem, true),
        (R::Tree, R::TreeItem, true),
        (R::Table, R::Row, true),
        (R::TabList, R::Tab, false),
        (R::Menu, R::MenuItem, false),
    ] {
        let list = root(
            (3..=7)
                .map(|i| {
                    node(i as u64, "Place").with_semantics(Semantics::new(item).with_place(i, 100))
                })
                .collect(),
        )
        .with_semantics(Semantics::new(group));
        let tree = AccessibilityTree::from_layout(&list, None);
        let first = &tree.root.children[0];
        assert_eq!(selector_applies("accessibilityRowCount", &tree.root), rows);
        assert_eq!(selector_applies("accessibilityIndex", first), rows);
        if rows {
            assert_eq!(row_count(&tree.root), 100);
            assert_eq!(row_index(first, &tree), Some(2));
        }
        assert_eq!(
            set_attributes(first),
            Some([("AXARIAPosInSet", 3), ("AXARIASetSize", 100)])
        );
        assert_eq!(set_attributes(&tree.root), None);
    }
}

#[cfg(target_os = "macos")]
#[test]
fn macos_counts_options_inside_a_group_without_counting_its_heading() {
    use rusty_gui::platform::macos_accessibility::{row_count, row_index, set_attributes};
    let group = node(2, "Cities")
        .with_semantics(Semantics::new(AccessRole::Group))
        .with_children(vec![
            node(3, "Spain").with_semantics(Semantics::new(AccessRole::Heading(2))),
            node(4, "Madrid").with_semantics(Semantics::new(AccessRole::ListBoxOption)),
            node(5, "Seville").with_semantics(Semantics::new(AccessRole::ListBoxOption)),
        ]);
    let list = root(vec![group]).with_semantics(Semantics::new(AccessRole::ListBox));
    let tree = AccessibilityTree::from_layout(&list, None);
    let last = tree.find_by_name("Seville").unwrap();
    assert_eq!(row_count(&tree.root), 2);
    assert_eq!(row_index(last, &tree), Some(1));
    assert_eq!(set_attributes(last), None);
}

/// VoiceOver said the option from before after another was chosen in a pick list, as it asks a
/// combo box for a text field.
#[cfg(target_os = "macos")]
#[test]
fn a_pick_list_is_a_pop_up_button_on_the_mac() {
    use rusty_gui::platform::macos_accessibility::node_role;
    let role = |semantics: Semantics| {
        let bounds = Rect::new(0., 0., 40., 40.);
        let node = LayoutNode::new(WidgetId::next(), "node", WidgetRole::Control, bounds)
            .with_semantics(semantics);
        node_role(&AccessibilityTree::from_layout(&node, None).root)
    };
    let place = || Semantics::new(AccessRole::ComboBox).with_text_value("Bergen");
    assert_eq!(role(place()), "AXPopUpButton");
    assert_eq!(role(place().with_text_selection(0..6)), "AXComboBox");
}
