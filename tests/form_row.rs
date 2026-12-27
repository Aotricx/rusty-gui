//! Labels of settings-style rows are elements of their own and name the control beside them.
use rusty_gui::platform::headless::HeadlessHost;
use rusty_gui::*;

const LABEL: &str = "Interface language";
const HINT: &str = "Menus and messages change after a restart.";

fn modes() -> [(Theme, bool); 4] {
    [
        (Theme::default_dark(), false),
        (Theme::default_dark(), true),
        (Theme::default_light(), false),
        (Theme::default_light(), true),
    ]
}

fn find(node: &LayoutNode, test: &impl Fn(&LayoutNode) -> bool) -> Option<LayoutNode> {
    if test(node) {
        return Some(node.clone());
    }
    node.children.iter().find_map(|child| find(child, test))
}

fn texts(node: &LayoutNode) -> Vec<String> {
    let mut out: Vec<_> = (node.role == WidgetRole::Text)
        .then(|| node.label.clone())
        .into_iter()
        .collect();
    out.extend(node.children.iter().flat_map(texts));
    out
}

fn host<W: Widget>(widget: W, mode: (Theme, bool), width: u32) -> HeadlessHost<W> {
    HeadlessHost::new(widget, mode.0, width, 420, 1., mode.1)
}

/// The accessible control `id` in a row, and the label element that names it.
fn labelled<W: Widget + 'static>(control: impl Fn() -> W) {
    for mode in modes() {
        let control = control();
        let id = control.id();
        let form = Column::new().push(FormRow::new(LABEL, control).with_description(HINT));
        let mut h = host(form, mode, 640);
        assert_eq!(texts(&h.layout())[..2], [LABEL, HINT], "both are laid out");
        let tree = h.accessibility_tree();
        let node = tree.find(id).expect("the control");
        assert_eq!(node.label, LABEL);
        assert_eq!(node.description.as_deref(), Some(HINT));
        let label = tree
            .find(node.labelled_by.expect("a label"))
            .expect("the label is in the tree");
        assert_eq!(label.label, LABEL);
        assert_eq!(label.access_role, AccessRole::StaticText);
        assert!(!label.interactive && label.bounds.width > 0.);
        let findings = h.audit();
        assert!(findings.is_empty(), "{findings:?}");
    }
}

#[test]
fn a_row_names_every_kind_of_control() {
    labelled(|| PickList::new(["English", "Deutsch"]));
    labelled(|| ComboBox::new(["English", "Deutsch"]));
    labelled(TextBox::new);
    labelled(TextEditor::new);
    labelled(|| Switch::new(""));
    labelled(|| Slider::new(0., 10., 5.));
    labelled(|| PickList::new(["English"]).with_disabled(true));
}

#[test]
fn a_button_keeps_its_own_name_and_is_described_by_the_label() {
    let button = Button::new("Rebuild");
    let id = button.id();
    let row = FormRow::new("Search index", button).with_description("Takes a minute.");
    let mut h = host(row, modes()[0].clone(), 640);
    let tree = h.accessibility_tree();
    let node = tree.find(id).expect("button");
    assert_eq!(node.label, "Rebuild");
    assert_eq!(
        node.description.as_deref(),
        Some("Search index. Takes a minute.")
    );
    assert!(tree.find_by_name("Search index").is_some());
}

#[test]
fn a_row_with_several_controls_is_a_named_group() {
    let row = Row::new()
        .push(Button::new("Import"))
        .push(Button::new("Export"));
    let row = FormRow::new("Key bindings", row).with_description("As a file.");
    let mut h = host(row, modes()[0].clone(), 640);
    let tree = h.accessibility_tree();
    let import = tree.find_by_name("Import").expect("button");
    assert_eq!(import.description, None);
    let group = tree
        .iter()
        .find(|n| n.access_role == AccessRole::Group && n.label == "Key bindings")
        .expect("group");
    assert!(group.find(import.id).is_some());
    assert!(group.labelled_by.is_some());
    assert_eq!(group.description.as_deref(), Some("As a file."));
    assert!(h.audit().is_empty());
}

#[test]
fn a_custom_form_can_label_the_nodes_it_lays_out() {
    let label = LayoutNode::new(
        WidgetId::next(),
        "Theme",
        WidgetRole::Text,
        Rect::new(0., 0., 80., 20.),
    );
    let mut list = PickList::new(["Dark", "Light"]);
    let theme = Theme::default_dark();
    let ctx = UiContext {
        theme: &theme,
        focused: None,
        scale_factor: 1.,
        compact: false,
        focus_visible: false,
    };
    let control = list
        .layout(Rect::new(100., 0., 200., 32.), &ctx)
        .labelled_by(&label);
    let root = LayoutNode::new(
        WidgetId::next(),
        "Form",
        WidgetRole::Container,
        Rect::new(0., 0., 300., 40.),
    )
    .with_children(vec![label.clone(), control]);
    let tree = AccessibilityTree::from_layout(&root, None);
    let node = tree.find(list.id()).expect("list");
    assert_eq!(
        (node.label.as_str(), node.labelled_by),
        ("Theme", Some(label.id))
    );
}

#[test]
fn the_control_sits_beside_its_label_and_under_it_when_narrow() {
    for mode in modes() {
        let gap = mode.0.spacing.s2;
        for (width, beside) in [(640, true), (300, false)] {
            let field = TextBox::new();
            let id = field.id();
            let mut h = host(
                Column::new().push(FormRow::new(LABEL, field).with_description(HINT)),
                mode.clone(),
                width,
            );
            let root = h.layout();
            let control = find(&root, &|n| n.id == id).expect("control").bounds;
            let label = find(&root, &|n| n.label == LABEL).expect("label").bounds;
            let hint = find(&root, &|n| n.label == HINT).expect("hint").bounds;
            assert!(hint.y >= label.bottom());
            let (left, right) = (24., width as f32 - 24.);
            assert_eq!(label.x, left);
            if beside {
                assert!(control.x >= hint.right() + gap && control.x >= label.right() + gap);
                assert_eq!(control.right(), right);
                let middle = (label.y + hint.bottom()) * 0.5;
                assert!((control.center().y - middle).abs() <= 1.);
            } else {
                assert!(control.y >= hint.bottom() + gap * 0.5);
                assert_eq!((control.x, control.right()), (left, right));
            }
            assert!(h.audit().is_empty(), "{:?}", h.audit());
        }
    }
}

#[test]
fn a_long_label_wraps_instead_of_running_under_the_control() {
    let long = "Show a preview of every attachment before it is sent to the people in a chat";
    for mode in modes() {
        let switch = Switch::new("");
        let id = switch.id();
        let mut h = host(
            Column::new().push(FormRow::new(long, switch)),
            mode.clone(),
            300,
        );
        let root = h.layout();
        let label = find(&root, &|n| n.label == long).expect("label").bounds;
        let control = find(&root, &|n| n.id == id).expect("control").bounds;
        assert!(label.height > 30. && label.right() < control.x);
        assert!(h.audit().is_empty(), "{:?}", h.audit());
    }
}

#[test]
fn keyboard_and_assistive_input_reach_the_control() {
    let (first, second) = (TextBox::new(), TextBox::new());
    let ids = (first.id(), second.id());
    let form = Column::new()
        .push(FormRow::new("Name", first))
        .push(FormRow::new("City", second));
    let mut h = host(Scrollable::new(form), modes()[0].clone(), 640);
    h.layout();
    let bounds = h.accessibility_tree().find(ids.0).expect("name").bounds;
    let (button, modifiers) = (MouseButton::Left, Modifiers::default());
    let pos = bounds.center();
    for event in [
        Event::PointerDown {
            pos,
            button,
            modifiers,
        },
        Event::PointerUp {
            pos,
            button,
            modifiers,
        },
        Event::TextInput("Ada".into()),
        Event::KeyDown {
            key: Key::Tab,
            modifiers,
            keypad: false,
        },
        Event::TextInput("Turin".into()),
    ] {
        h.dispatch(&event);
        h.layout();
    }
    let value = |h: &mut HeadlessHost<_>, id| {
        let tree = h.accessibility_tree();
        let node = tree.find(id).expect("field");
        node.value.as_ref().expect("value").display()
    };
    assert_eq!(value(&mut h, ids.0), "Ada");
    assert_eq!(value(&mut h, ids.1), "Turin");
    assert!(h.accessibility_tree().find(ids.1).expect("city").focused);
    h.perform_accessibility_action(ids.0, &AccessAction::SetValueText("Grace".into()));
    assert_eq!(value(&mut h, ids.0), "Grace");
}

#[test]
fn a_menu_in_the_last_row_opens_inside_the_window() {
    for mode in modes() {
        let options: Vec<_> = (1..=40).map(|i| format!("Option {i}")).collect();
        let list = PickList::new(options);
        let id = list.id();
        let mut form = Column::new();
        for i in 0..5 {
            form = form.push(FormRow::new(format!("Setting {i}"), Switch::new("")));
        }
        form = form.push(FormRow::new("Last", list)).push(Text::new("End"));
        let mut h = host(Scrollable::new(form), mode, 640);
        h.layout();
        h.perform_accessibility_action(id, &AccessAction::Press);
        let menu = find(&h.layout(), &|n| n.role == WidgetRole::Overlay)
            .expect("open")
            .bounds;
        let window = h.viewport();
        assert!(menu.y >= window.y && menu.bottom() <= window.bottom());
        assert!(menu.height >= 120.);
        assert!(h.audit().is_empty(), "{:?}", h.audit());
    }
}

/// A control assistive technology focuses in a scroll area gets the keys that follow.
#[test]
fn the_keyboard_follows_assistive_focus_into_a_scroll_area() {
    let switch = Switch::new("");
    let id = switch.id();
    let form = Column::new().push(FormRow::new("Alerts", switch));
    let mut h = host(Scrollable::new(form), modes()[0].clone(), 640);
    h.layout();
    h.perform_accessibility_action(id, &AccessAction::Focus);
    h.dispatch(&Event::KeyDown {
        key: Key::Character(' '),
        modifiers: Modifiers::default(),
        keypad: false,
    });
    h.dispatch(&Event::KeyUp {
        key: Key::Character(' '),
        modifiers: Modifiers::default(),
    });
    let tree = h.accessibility_tree();
    let states = tree.find(id).expect("switch").states;
    assert_eq!(states.checked, Some(Toggled::True));
}

#[test]
fn a_switch_without_text_ends_where_other_controls_do() {
    let switch = Switch::new("");
    let id = switch.id();
    let mut h = host(FormRow::new("Alerts", switch), modes()[0].clone(), 640);
    let bounds = h.accessibility_tree().find(id).expect("switch").bounds;
    // The track fills the control, so its edge is the row's edge.
    assert_eq!((bounds.right(), bounds.width), (616., 32.));
}

/// A menu's shadow is laid down once, so the corners it leaves open are no darker than below it.
#[test]
fn a_menu_in_a_scroll_area_has_a_single_shadow() {
    let list = PickList::new(["Dark", "Light", "System"]);
    let id = list.id();
    let mut form = Column::new().push(list);
    for _ in 0..20 {
        form = form.push(Text::new("Row"));
    }
    let mut h = HeadlessHost::new(
        Scrollable::new(form),
        Theme::default_light(),
        420,
        420,
        2.,
        false,
    );
    h.layout();
    h.perform_accessibility_action(id, &AccessAction::Press);
    let menu = find(&h.layout(), &|n| n.role == WidgetRole::Overlay)
        .expect("open")
        .bounds;
    let frame = h.render();
    let at = |y: f32| {
        let pixel = frame.read_logical(Point::new(menu.x + 0.6, menu.bottom() + y));
        pixel.expect("in the window").r
    };
    let (corner, below) = (at(-0.6), at(0.6));
    assert!(corner.abs_diff(below) <= 2, "{corner} beside {below}");
}

/// Clicks the label of the row, and says whether its control has the keyboard then.
fn click_label<W: Widget>(host: &mut HeadlessHost<FormRow<W>>) -> bool {
    let row = host.layout();
    let label = find(&row, &|n| n.role == WidgetRole::Text).expect("a label");
    let pos = label.bounds.center();
    let (button, modifiers) = (MouseButton::Left, Modifiers::default());
    for event in [
        Event::PointerMove(pos),
        Event::PointerDown {
            pos,
            button,
            modifiers,
        },
        Event::PointerUp {
            pos,
            button,
            modifiers,
        },
    ] {
        host.dispatch(&event);
    }
    host.accessibility_tree().focused().is_some()
}

#[test]
fn a_click_on_the_label_means_the_control() {
    for (theme, compact) in modes() {
        let mode = (theme, compact);
        let mut switch = host(FormRow::new(LABEL, Switch::new("")), mode.clone(), 480);
        assert!(click_label(&mut switch));
        assert!(switch.widget.control.is_checked());

        let mut field = host(FormRow::new(LABEL, TextBox::new()), mode.clone(), 480);
        assert!(click_label(&mut field));
        field.type_text("de");
        assert_eq!(field.widget.control.value(), "de");

        let mut button = host(FormRow::new(LABEL, Button::new("Delete all")), mode, 480);
        click_label(&mut button);
        assert!(!button.widget.control.was_clicked());
    }
}

#[test]
fn a_row_says_what_is_wrong_with_its_field() {
    const WRONG: &str = "A folder with this name exists.";
    for mode in modes() {
        for above in [false, true] {
            let field = TextBox::new().with_value("Press");
            let id = field.id();
            let row = FormRow::new("Name", field);
            let row = shared(if above { row.with_label_above() } else { row });
            let mut h = host(Column::new().push(row.clone()), mode.clone(), 640);
            let before = h.accessibility_tree().find(id).unwrap().bounds;
            row.borrow_mut().set_error(WRONG);
            let tree = h.accessibility_tree();
            let field = tree.find(id).unwrap();
            assert_eq!(
                (field.description.as_deref(), field.bounds),
                (Some(WRONG), before)
            );
            let wrong = tree.find_by_name(WRONG).unwrap();
            assert_eq!(wrong.access_role, AccessRole::Alert);
            assert!(wrong.bounds.y >= field.bounds.bottom());
            assert!(h.audit().is_empty(), "{:?}", h.audit());
            row.borrow_mut().set_error("");
            assert!(h.accessibility_tree().find_by_name(WRONG).is_none());
        }
    }
}
