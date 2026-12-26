#![allow(clippy::expect_used)]
//! Pure UI Automation mapping logic (compiles and runs on every OS).
use rusty_gui::accessibility::uia::*;
use rusty_gui::*;

fn leaf(id: u64, role: AccessRole, f: impl FnOnce(Semantics) -> Semantics) -> LayoutNode {
    let sem = f(Semantics::new(role).named(format!("n{id}")));
    LayoutNode::new(
        WidgetId::from_raw(id),
        format!("n{id}"),
        WidgetRole::Control,
        Rect::new(id as f32 * 10., 0., 10., 10.),
    )
    .with_semantics(sem)
}

fn tree_of(children: Vec<LayoutNode>, focused: Option<u64>) -> AccessibilityTree {
    let root = LayoutNode::new(
        WidgetId::from_raw(1000),
        "root",
        WidgetRole::Container,
        Rect::new(0., 0., 200., 100.),
    )
    .with_children(children);
    AccessibilityTree::from_layout(&root, focused.map(WidgetId::from_raw))
}

fn node(t: &AccessibilityTree, id: u64) -> &AccessibilityNode {
    t.find(WidgetId::from_raw(id)).expect("node")
}

#[test]
fn roles_map_to_control_types() {
    assert_eq!(control_type(AccessRole::Button), control_type::BUTTON);
    assert_eq!(control_type(AccessRole::Switch), control_type::BUTTON);
    assert_eq!(control_type(AccessRole::Checkbox), control_type::CHECK_BOX);
    assert_eq!(control_type(AccessRole::Slider), control_type::SLIDER);
    assert_eq!(control_type(AccessRole::Tab), control_type::TAB_ITEM);
    assert_eq!(control_type(AccessRole::TabList), control_type::TAB);
    assert_eq!(control_type(AccessRole::SearchBox), control_type::EDIT);
    assert_eq!(control_type(AccessRole::Heading(2)), control_type::TEXT);
    assert_eq!(control_type(AccessRole::Cell), control_type::CUSTOM);
    assert_eq!(localized_control_type(AccessRole::Switch), Some("switch"));
    assert_eq!(localized_control_type(AccessRole::Button), None);
}

#[test]
fn patterns_follow_semantics() {
    let t = tree_of(
        vec![
            leaf(1, AccessRole::Button, |s| s),
            leaf(2, AccessRole::Checkbox, |s| s.checked(true)),
            leaf(3, AccessRole::Slider, |s| s.with_range(5., 0., 10., 1.)),
            leaf(4, AccessRole::TextBox, |s| {
                s.with_text_value("hi")
                    .with_actions(&[AccessActionKind::Focus, AccessActionKind::SetValue])
            }),
            leaf(5, AccessRole::Tab, |s| s.selected(false)),
            leaf(6, AccessRole::ComboBox, |s| s.expanded(false)),
            leaf(7, AccessRole::Radio, |s| s.checked(false)),
        ],
        None,
    );
    assert!(patterns_for(node(&t, 1)).invoke);
    assert!(patterns_for(node(&t, 2)).toggle);
    assert!(!patterns_for(node(&t, 2)).invoke);
    assert!(patterns_for(node(&t, 3)).range_value);
    assert!(patterns_for(node(&t, 4)).value);
    assert!(patterns_for(node(&t, 5)).selection_item);
    assert!(patterns_for(node(&t, 6)).expand_collapse);
    let radio = patterns_for(node(&t, 7));
    assert!(radio.selection_item && !radio.toggle);
    assert_eq!(patterns_for(node(&t, 2)).ids(), vec![pattern::TOGGLE]);
}

#[test]
fn an_entry_of_a_sidebar_can_be_pressed_whether_it_is_chosen_or_not() {
    for on in [false, true] {
        let entry = leaf(1, AccessRole::Button, |s| s.selected(on));
        let t = tree_of(vec![entry], None);
        assert!(patterns_for(node(&t, 1)).invoke && patterns_for(node(&t, 1)).selection_item);
        assert_eq!(invoke_action(node(&t, 1)), Ok(AccessAction::Press));
    }
}

#[test]
fn properties() {
    let t = tree_of(
        vec![leaf(1, AccessRole::Checkbox, |s| {
            s.checked(Toggled::Mixed).described("help").disabled(true)
        })],
        Some(1),
    );
    let n = node(&t, 1);
    assert_eq!(
        property_value(n, property::NAME),
        Some(PropValue::Str("n1".into()))
    );
    assert_eq!(
        property_value(n, property::HELP_TEXT),
        Some(PropValue::Str("help".into()))
    );
    assert_eq!(
        property_value(n, property::IS_ENABLED),
        Some(PropValue::Bool(false))
    );
    assert_eq!(
        property_value(n, property::HAS_KEYBOARD_FOCUS),
        Some(PropValue::Bool(true))
    );
    assert_eq!(
        property_value(n, property::TOGGLE_STATE),
        Some(PropValue::I4(2))
    );
    assert_eq!(property_value(n, property::RANGE_VALUE_VALUE), None);
    assert_eq!(
        property_value(n, property::AUTOMATION_ID),
        Some(PropValue::Str("rusty-gui:0000000000000001".into()))
    );
}

#[test]
fn runtime_ids_are_stable_and_unique() {
    let a = runtime_id(WidgetId::from_raw(1));
    let b = runtime_id(WidgetId::from_raw((1 << 32) | 1));
    assert_eq!(a[0], UIA_APPEND_RUNTIME_ID);
    assert_eq!(a, runtime_id(WidgetId::from_raw(1)));
    assert_ne!(a, b);
}

#[test]
fn screen_conversion_roundtrips() {
    let r = bounds_to_screen(Rect::new(10., 20., 30., 40.), (100, 200), 2.);
    assert_eq!((r.left, r.top, r.width, r.height), (120., 240., 60., 80.));
    let p = screen_to_logical(120., 240., (100, 200), 2.);
    assert_eq!((p.x, p.y), (10., 20.));
}

#[test]
fn navigation_and_hit_testing() {
    let t = tree_of(
        vec![
            leaf(1, AccessRole::Button, |s| s),
            leaf(2, AccessRole::Button, |s| s),
        ],
        None,
    );
    let id = WidgetId::from_raw;
    let root = id(1000);
    assert_eq!(
        navigate(&t, root, NavigateDirection::FirstChild),
        Some(id(1))
    );
    assert_eq!(
        navigate(&t, root, NavigateDirection::LastChild),
        Some(id(2))
    );
    assert_eq!(
        navigate(&t, id(1), NavigateDirection::NextSibling),
        Some(id(2))
    );
    assert_eq!(navigate(&t, id(2), NavigateDirection::NextSibling), None);
    assert_eq!(
        navigate(&t, id(2), NavigateDirection::PreviousSibling),
        Some(id(1))
    );
    assert_eq!(navigate(&t, id(2), NavigateDirection::Parent), Some(root));
    assert_eq!(navigate(&t, root, NavigateDirection::Parent), None);
    assert_eq!(navigate(&t, id(99), NavigateDirection::Parent), None);
    assert_eq!(hit_test(&t, Point::new(25., 5.)), Some(id(2)));
    assert_eq!(hit_test(&t, Point::new(150., 50.)), Some(root));
    assert_eq!(hit_test(&t, Point::new(500., 500.)), None);
    assert_eq!(
        NavigateDirection::from_raw(3),
        Some(NavigateDirection::FirstChild)
    );
    assert_eq!(NavigateDirection::from_raw(9), None);
}

#[test]
fn pattern_actions() {
    let t = tree_of(
        vec![
            leaf(1, AccessRole::Button, |s| s),
            leaf(2, AccessRole::Button, |s| s.disabled(true)),
            leaf(3, AccessRole::Slider, |s| s.with_range(5., 0., 10., 2.)),
            leaf(4, AccessRole::ComboBox, |s| s.expanded(true)),
            leaf(5, AccessRole::Tab, |s| s.selected(true)),
            leaf(6, AccessRole::TextBox, |s| {
                s.with_text_value("x")
                    .with_actions(&[AccessActionKind::SetValue, AccessActionKind::Focus])
            }),
        ],
        None,
    );
    assert_eq!(invoke_action(node(&t, 1)), Ok(AccessAction::Press));
    assert_eq!(invoke_action(node(&t, 2)), Err(UiaError::ElementNotEnabled));
    assert_eq!(invoke_action(node(&t, 3)), Err(UiaError::NotSupported));
    assert_eq!(
        range_set_action(node(&t, 3), 50.),
        Ok(AccessAction::SetValueNumber(10.))
    );
    assert_eq!(
        range_set_action(node(&t, 3), f64::NAN),
        Err(UiaError::InvalidArg)
    );
    let r = range_info(node(&t, 3)).expect("range");
    assert_eq!((r.small_change, r.large_change), (2., 10.));
    assert_eq!(
        collapse_action(node(&t, 4)),
        Ok(Some(AccessAction::Collapse))
    );
    assert_eq!(expand_action(node(&t, 4)), Ok(None));
    assert_eq!(select_action(node(&t, 5)), Ok(None));
    assert_eq!(
        value_set_action(node(&t, 6), "y"),
        Ok(AccessAction::SetValueText("y".into()))
    );
    assert_eq!(
        value_set_action(node(&t, 1), "y"),
        Err(UiaError::NotSupported)
    );
    assert_eq!(focus_action(node(&t, 1)), Ok(AccessAction::Focus));
    assert_eq!(UiaError::ElementNotAvailable.hresult() as u32, 0x8004_0201);
}

#[test]
fn changes_map_to_events() {
    let before = tree_of(
        vec![
            leaf(1, AccessRole::Checkbox, |s| s.checked(false)),
            leaf(2, AccessRole::Slider, |s| s.with_range(1., 0., 10., 1.)),
            leaf(3, AccessRole::Status, |s| {
                s.live(LivePoliteness::Polite).with_text_value("a")
            }),
        ],
        Some(1),
    );
    let after = tree_of(
        vec![
            leaf(1, AccessRole::Checkbox, |s| s.checked(true)),
            leaf(2, AccessRole::Slider, |s| s.with_range(4., 0., 10., 1.)),
            leaf(3, AccessRole::Status, |s| {
                s.live(LivePoliteness::Polite).with_text_value("b")
            }),
            leaf(4, AccessRole::Button, |s| s),
        ],
        Some(2),
    );
    let events = events_for(&before, &after);
    let id = WidgetId::from_raw;
    assert!(events.contains(&UiaEvent::PropertyChanged {
        id: id(1),
        property: property::TOGGLE_STATE,
        value: PropValue::I4(1)
    }));
    assert!(events.contains(&UiaEvent::PropertyChanged {
        id: id(2),
        property: property::RANGE_VALUE_VALUE,
        value: PropValue::R8(4.)
    }));
    assert!(events.contains(&UiaEvent::FocusChanged { id: id(2) }));
    assert!(events.contains(&UiaEvent::StructureChanged {
        id: id(1000),
        kind: StructureChange::ChildrenInvalidated
    }));
    assert!(events.contains(&UiaEvent::LiveRegionChanged { id: id(3) }));
    assert!(
        events
            .iter()
            .any(|e| matches!(e, UiaEvent::Notification { text, .. } if text == "b"))
    );
    assert!(events_for(&after, &after).is_empty());
}

/// Narrator was silent about what a command printed. Lines that follow at once wait for the ones
/// before, and the whole screen is not read again.
#[test]
fn a_terminal_tells_what_a_program_printed() {
    let screen = |text: &str| {
        let shown = leaf(1, AccessRole::Terminal, |s| {
            s.with_text_value(text)
                .with_text_selection(text.len()..text.len())
        });
        tree_of(vec![shown], Some(1))
    };
    let events = events_for(&screen("$ ls"), &screen("$ ls\nsrc\n$ "));
    assert!(events.contains(&UiaEvent::Notification {
        id: WidgetId::from_raw(1),
        text: "src\n$".into(),
        processing: NotificationProcessing::All,
    }));
    assert!(
        !events
            .iter()
            .any(|e| matches!(e, UiaEvent::LiveRegionChanged { .. }))
    );
}

/// Narrator says "3 of 5000", the level in a tree, and jumps between headings by their level.
#[test]
fn place_and_level_are_handed_on() {
    let t = tree_of(
        vec![
            leaf(2, AccessRole::TreeItem, |s| {
                s.with_level(2).with_place(3, 5000)
            }),
            leaf(3, AccessRole::Heading(2), |s| s),
        ],
        None,
    );
    let row = |id| property_value(node(&t, 2), id);
    assert_eq!(row(property::LEVEL), Some(PropValue::I4(2)));
    assert_eq!(row(property::POSITION_IN_SET), Some(PropValue::I4(3)));
    assert_eq!(row(property::SIZE_OF_SET), Some(PropValue::I4(5000)));
    assert_eq!(row(property::HEADING_LEVEL), None);
    let heading = property_value(node(&t, 3), property::HEADING_LEVEL);
    assert_eq!(heading, Some(PropValue::I4(80052)));
}

/// Narrator said nothing when the arrows moved the caret, and no column with a cell.
#[test]
fn text_and_tables_are_offered_piece_by_piece() {
    let field = |text: &str, caret: usize| {
        let field = leaf(1, AccessRole::MultilineTextBox, |s| {
            s.with_text_value(text).with_text_selection(caret..caret)
        });
        tree_of(vec![field], Some(1))
    };
    let id = WidgetId::from_raw(1);
    let moved = events_for(&field("Rain", 4), &field("Rain", 3));
    assert_eq!(moved, [UiaEvent::TextSelectionChanged { id }]);
    let typed = events_for(&field("Rain", 4), &field("Rains", 5));
    assert!(typed.contains(&UiaEvent::TextChanged { id }));
    for (role, pattern) in [
        (AccessRole::Terminal, pattern::TEXT),
        (AccessRole::Table, pattern::TABLE),
        (AccessRole::Table, pattern::GRID),
        (AccessRole::Cell, pattern::GRID_ITEM),
    ] {
        let node = tree_of(vec![leaf(2, role, |s| s)], None);
        let offered = patterns_for(&node.root.children[0]);
        assert!(offered.contains(pattern), "{role:?} {pattern}");
    }
    // The words of a secret are nobody's.
    let secret = leaf(3, AccessRole::TextBox, |s| {
        s.with_text_value("....")
            .with_text_selection(4..4)
            .protected(true)
    });
    let secret = tree_of(vec![secret], None);
    assert!(!patterns_for(&secret.root.children[0]).contains(pattern::TEXT));
}
