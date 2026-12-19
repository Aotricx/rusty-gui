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
        .push(ProgressBar::new(30., 100.))
        .push(Tabs::new(vec![
            TabItem::new("one", "One"),
            TabItem::new("two", "Two"),
        ]))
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
    assert_eq!(role("Progress").access_role, AccessRole::ProgressBar);
    assert_eq!(role("Tabs").access_role, AccessRole::TabList);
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
