//! Popups in a scrolling form stay inside the window without being told where it ends.
use rusty_gui::platform::headless::HeadlessHost;
use rusty_gui::widgets::popover::Popover;
use rusty_gui::*;

const SIZE: (u32, u32) = (420, 420);

fn key(key: Key) -> Event {
    Event::KeyDown {
        keypad: false,
        key,
        modifiers: Modifiers::default(),
    }
}

fn click<W: Widget>(h: &mut HeadlessHost<W>, pos: Point) {
    let (button, modifiers) = (MouseButton::Left, Modifiers::default());
    h.dispatch(&Event::PointerDown {
        pos,
        button,
        modifiers,
    });
    h.dispatch(&Event::PointerUp {
        pos,
        button,
        modifiers,
    });
    h.layout();
}

fn find(node: &LayoutNode, test: &impl Fn(&LayoutNode) -> bool) -> Option<LayoutNode> {
    if test(node) {
        return Some(node.clone());
    }
    node.children.iter().find_map(|child| find(child, test))
}

/// A form of `above` rows, `control` and `below` rows in a scroll area, in all four modes.
fn in_form<W: Widget + 'static>(
    above: usize,
    below: usize,
    make: impl Fn() -> W,
    check: impl Fn(&mut HeadlessHost<Scrollable<Column>>, WidgetId, Rect),
) {
    for theme in [Theme::default_dark(), Theme::default_light()] {
        for compact in [false, true] {
            let control = make();
            let id = control.id();
            let mut form = Column::new();
            for i in 0..above {
                form = form.push(TextBox::new().with_label(format!("Above {i}")));
            }
            form = form.push(control);
            for i in 0..below {
                form = form.push(TextBox::new().with_label(format!("Below {i}")));
            }
            let mut h = HeadlessHost::new(
                Scrollable::new(form),
                theme.clone(),
                SIZE.0,
                SIZE.1,
                1.,
                compact,
            );
            let window = h.viewport();
            let bounds = find(&h.layout(), &|n| n.id == id).expect("control").bounds;
            assert!(window.contains(bounds.center()), "the row shows");
            click(&mut h, Point::new(bounds.x + 12., bounds.center().y));
            check(&mut h, id, bounds);
            let findings = h.audit();
            assert!(findings.is_empty(), "{findings:?}");
        }
    }
}

fn overlay<W: Widget>(h: &mut HeadlessHost<W>) -> Rect {
    let open = |n: &LayoutNode| n.role == WidgetRole::Overlay;
    find(&h.layout(), &open).expect("open").bounds
}

fn inside(window: Rect, popup: Rect) {
    assert!(
        popup.x >= window.x
            && popup.y >= window.y
            && popup.right() <= window.right()
            && popup.bottom() <= window.bottom(),
        "{popup:?} leaves {window:?}"
    );
}

/// `End` shows the last row, whole and clickable.
fn last_row_shows<W: Widget>(h: &mut HeadlessHost<W>, name: &str) {
    h.dispatch(&key(Key::End));
    let tree = h.accessibility_tree();
    let row = tree.find_by_name(name).expect("the last row");
    let menu = overlay(h);
    inside(menu, row.bounds);
}

fn options() -> Vec<String> {
    (1..=30).map(|i| format!("Option {i}")).collect()
}

#[test]
fn a_long_list_near_the_bottom_opens_upward_and_scrolls() {
    in_form(
        6,
        10,
        || PickList::new(options()),
        |h, _, row| {
            let menu = overlay(h);
            inside(h.viewport(), menu);
            assert!(menu.bottom() <= row.y, "opens where there is more room");
            assert!(menu.height > 3. * row.height, "and uses it");
            last_row_shows(h, "Option 30");
        },
    );
}

#[test]
fn a_long_list_near_the_top_opens_downward_and_scrolls() {
    in_form(
        0,
        10,
        || PickList::new(options()),
        |h, _, row| {
            let menu = overlay(h);
            inside(h.viewport(), menu);
            assert!(menu.y >= row.bottom());
            last_row_shows(h, "Option 30");
        },
    );
}

#[test]
fn a_menu_button_keeps_its_menu_in_the_window() {
    let make = || {
        let items = (1..=30).map(|i| MenuItem::action(format!("{i}"), format!("Action {i}")));
        MenuButton::new("Actions", items)
    };
    in_form(6, 10, make, |h, _, _| {
        inside(h.viewport(), overlay(h));
        last_row_shows(h, "Action 30");
    });
}

#[test]
fn a_combo_box_keeps_its_results_in_the_window() {
    in_form(
        6,
        10,
        || ComboBox::new(options()),
        |h, _, row| {
            let menu = overlay(h);
            inside(h.viewport(), menu);
            assert!(menu.bottom() <= row.y);
        },
    );
}

#[test]
fn a_popover_keeps_its_content_in_the_window() {
    let make = || {
        let mut content = Column::new();
        for i in 0..3 {
            content = content.push(Button::new(format!("Choice {i}")));
        }
        Popover::new(Button::new("More"), content)
    };
    in_form(6, 10, make, |h, _, _| inside(h.viewport(), overlay(h)));
}

#[test]
fn a_calendar_opens_where_it_fits() {
    for theme in [Theme::default_dark(), Theme::default_light()] {
        let mut h = HeadlessHost::new(
            Column::new()
                .push(Space::fixed(10., 380.))
                .push(DatePicker::new())
                .push(Space::fixed(10., 10.)),
            theme,
            420,
            560,
            1.,
            false,
        );
        let toggle = h
            .accessibility_tree()
            .find_by_name("Show calendar")
            .expect("toggle")
            .bounds;
        click(&mut h, toggle.center());
        let calendar = overlay(&mut h);
        inside(h.viewport(), calendar);
        assert!(calendar.bottom() <= toggle.y);
    }
}

#[test]
fn a_window_with_no_room_beside_the_control_still_shows_a_list() {
    let mut h = HeadlessHost::new(
        PickList::new(options()),
        Theme::default_dark(),
        300,
        100,
        1.,
        false,
    );
    let row = h.layout().bounds;
    click(&mut h, row.center());
    let menu = overlay(&mut h);
    inside(h.viewport(), menu);
    last_row_shows(&mut h, "Option 30");
}

#[test]
fn bounds_the_application_sets_win_over_the_window() {
    let mut list = PickList::new(options());
    let limit = Rect::new(0., 0., 420., 200.);
    list.set_viewport(limit);
    let mut h =
        HeadlessHost::new(list, Theme::default_dark(), 420, 420, 1., false).with_padding(Insets {
            top: 24.,
            right: 24.,
            bottom: 360.,
            left: 24.,
        });
    let row = h.layout().bounds;
    click(&mut h, row.center());
    inside(limit, overlay(&mut h));
}

#[test]
fn the_window_is_known_only_while_a_host_works() {
    use rusty_gui::overlay::{window_viewport, with_window_viewport};
    assert_eq!(window_viewport(), None);
    let (outer, inner) = (Rect::new(0., 0., 9., 9.), Rect::new(1., 1., 2., 2.));
    with_window_viewport(outer, || {
        with_window_viewport(inner, || assert_eq!(window_viewport(), Some(inner)));
        assert_eq!(window_viewport(), Some(outer));
    });
    assert_eq!(window_viewport(), None);
}

#[test]
fn a_long_context_menu_scrolls_and_runs_the_command_it_shows() {
    let items = (1..=30).map(|i| MenuItem::action(format!("{i}"), format!("Action {i}")));
    let menu = ContextMenu::new(TextBox::new().with_label("Name"), items);
    let mut h = HeadlessHost::new(menu, Theme::default_dark(), 420, 420, 1., false);
    h.layout();
    h.dispatch(&Event::ContextMenu {
        pos: Point::new(60., 30.),
    });
    inside(h.viewport(), overlay(&mut h));
    last_row_shows(&mut h, "Action 30");
    h.dispatch(&key(Key::Enter));
    assert_eq!(h.widget.take_action().as_deref(), Some("30"));
}

#[test]
fn a_model_menu_near_the_bottom_opens_upward() {
    use rusty_gui::widgets::agent::{ModelOption, ModelSelector};
    let make = || {
        let model = |i| ModelOption::new(&format!("m{i}"), &format!("Model {i}"), "Acme");
        ModelSelector::new((1..=30).map(model).collect())
    };
    in_form(6, 10, make, |h, _, _| inside(h.viewport(), overlay(h)));
}

#[test]
fn a_model_picker_near_the_bottom_opens_upward() {
    let make = || {
        let route = |i| ModelRoute::new("acme", "Acme", &format!("m{i}"), &format!("Model {i}"));
        ModelPicker::new((1..=30).map(route).collect())
    };
    in_form(6, 10, make, |h, _, _| inside(h.viewport(), overlay(h)));
}

/// Cut off beats not opening at all, as long as the application set no bounds.
#[test]
fn a_window_too_short_for_a_popup_does_not_keep_it_shut() {
    let items = (1..=5).map(|i| MenuItem::action(format!("{i}"), format!("Action {i}")));
    let menu = MenuButton::new("Actions", items);
    let mut h = HeadlessHost::new(menu, Theme::default_dark(), 200, 40, 1., false)
        .with_padding(Insets::all(0.));
    let row = h.layout().bounds;
    click(&mut h, row.center());
    assert!(h.widget.is_open());
    let mut h = HeadlessHost::new(DatePicker::new(), Theme::default_dark(), 390, 44, 1., false)
        .with_padding(Insets::all(0.));
    h.layout();
    let toggle = h.accessibility_tree();
    let toggle = toggle.find_by_name("Show calendar").expect("toggle").bounds;
    click(&mut h, toggle.center());
    assert!(h.widget.is_open());
}
