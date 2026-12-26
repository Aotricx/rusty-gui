//! A window built from containers alone, as somebody writes it on the first day.
use rusty_gui::{AccessValue, platform::headless::HeadlessHost, prelude::*};

type Host<W> = HeadlessHost<WindowRoot<W>>;

fn form() -> (Host<Column>, Shared<TextBox>, Shared<Text>) {
    let name = shared(TextBox::new());
    let greet = shared(Button::new("Say hello"));
    let status = shared(Text::new("Nobody yet"));
    let page = Column::new()
        .push(FormRow::new("Your name", name.clone()))
        .push(greet.clone())
        .push(status.clone());
    let (field, line) = (name.clone(), status.clone());
    let screen = WindowRoot::new(page).on_event(move |screen, _| {
        if greet.borrow_mut().was_clicked() {
            line.borrow_mut()
                .set_text(format!("Hello, {}", field.borrow().value()));
            screen.show("sure", Dialog::new("Greet for good?"));
        }
        if screen.take_answer("sure") == Some(DialogResult::Confirmed) {
            line.borrow_mut().set_text("Greeted");
        }
    });
    let host = HeadlessHost::new(screen, Theme::default_dark(), 640, 480, 1., false);
    (host, name, status)
}

fn focus<W: Widget>(host: &mut Host<W>) -> String {
    let tree = host.accessibility_tree();
    tree.focused().map_or("nothing".into(), |n| n.label.clone())
}

#[test]
fn a_control_in_a_column_can_be_read_and_changed_from_outside() {
    let (mut host, name, status) = form();
    host.click_on("Your name").unwrap();
    host.type_text("Ada");
    assert_eq!(name.borrow().value(), "Ada");
    host.click_on("Say hello").unwrap();
    assert_eq!(status.borrow().display_text(), "Hello, Ada");
}

#[test]
fn tab_reaches_every_control_and_comes_round_again() {
    let (mut host, ..) = form();
    let mut seen = vec![];
    for _ in 0..4 {
        host.press_key(Key::Tab);
        seen.push(focus(&mut host));
    }
    // The text is a stop too: the keyboard can select and copy it.
    assert_eq!(seen, ["Your name", "Say hello", "Nobody yet", "Your name"]);
}

#[test]
fn an_open_dialog_has_the_keyboard_and_gives_it_back() {
    let (mut host, _, status) = form();
    host.press_key(Key::Tab);
    host.press_key(Key::Tab);
    host.press_key(Key::Enter);
    host.step_tick(1000.);
    let inside = ["Cancel", "Confirm", "Close"];
    for _ in 0..4 {
        let now = focus(&mut host);
        assert!(inside.contains(&now.as_str()), "{now}");
        host.press_key(Key::Tab);
    }
    let name = host.widget.child.id();
    host.press_key(Key::Escape);
    host.step_tick(1000.);
    assert!(!host.widget.is_dialog_open());
    assert_eq!(host.widget.child.id(), name);
    assert_eq!(focus(&mut host), "Say hello");

    host.press_key(Key::Enter);
    host.step_tick(1000.);
    host.click_on("Confirm").unwrap();
    assert_eq!(status.borrow().display_text(), "Greeted");
}

#[test]
fn a_dialog_dims_the_whole_window() {
    for theme in [Theme::default_dark(), Theme::default_light()] {
        let mut screen = WindowRoot::new(Column::new().push(Button::new("Save")));
        screen.set_theme(theme.clone());
        let mut host = HeadlessHost::new(screen, Theme::default_dark(), 900, 600, 1., false);
        let (corner, plain) = (Point::new(2., 2.), theme.palette.bg);
        host.render();
        assert_eq!(host.read_pixel(corner), Some(plain));
        host.widget.show("ask", Dialog::new("Sure?"));
        host.press_key(Key::Tab);
        host.step_tick(1000.);
        host.render();
        let (edge, inner) = (
            host.read_pixel(corner),
            host.read_pixel(Point::new(60., 500.)),
        );
        assert_ne!(edge, Some(plain));
        assert_eq!(edge, inner);
    }
}

#[test]
fn a_narrow_window_gets_targets_for_a_finger() {
    for (width, finger) in [(900, false), (600, false), (390, true)] {
        let screen = WindowRoot::new(Column::new().push(Button::new("Save")));
        let mut host = HeadlessHost::new(screen, Theme::default_dark(), width, 640, 1., false);
        assert!(host.audit().is_empty());
        let tree = host.accessibility_tree();
        let height = tree.find_by_name("Save").unwrap().bounds.height;
        assert_eq!(height >= 44., finger, "{width}: {height}");
    }
}

#[test]
fn news_from_another_thread_reach_the_screen() {
    let status = shared(Text::new("Loading"));
    let line = status.clone();
    let screen = WindowRoot::new(status).on_event(move |_, event| {
        if let Event::User(news) = event {
            line.borrow_mut().set_text(news.data.clone());
        }
    });
    let mut host = HeadlessHost::new(screen, Theme::default_dark(), 300, 200, 1., false);
    host.layout();
    let handle = host.handle();
    std::thread::spawn(move || handle.post_user_event(1, "Loaded"))
        .join()
        .unwrap();
    assert!(host.pump_wakes().unwrap().needs_repaint);
    host.layout();
    assert!(host.accessibility_tree().find_by_name("Loaded").is_some());
}

#[test]
fn what_is_not_there_cannot_be_clicked() {
    let (mut host, ..) = form();
    let error = host.click_on("Say goodbye").unwrap_err();
    assert!(error.contains("Say hello"), "{error}");
}

#[test]
fn tabs_can_show_pages_that_keep_what_was_typed() {
    let tabs = shared(Tabs::new(vec![
        TabItem::new("write", "Write"),
        TabItem::new("read", "Read"),
    ]));
    let pages = shared(
        Pages::new()
            .push("write", FormRow::new("Title", TextBox::new()))
            .push("read", Button::new("Print")),
    );
    let window = Column::new()
        .push(tabs.clone())
        .push_sized(pages.clone(), Sizing::fill());
    let shown = pages.clone();
    let screen = WindowRoot::new(window).on_event(move |_, _| {
        if tabs.borrow_mut().take_changed() {
            let tabs = tabs.borrow();
            pages.borrow_mut().show(tabs.selected().unwrap_or_default());
        }
    });
    let mut host = HeadlessHost::new(screen, Theme::default_dark(), 640, 480, 1., false);
    host.click_on("Title").unwrap();
    host.type_text("Emma");

    host.click_on("Read").unwrap();
    assert_eq!(shown.borrow().shown(), Some("read"));
    let tree = host.accessibility_tree();
    assert!(tree.find_by_name("Print").is_some() && tree.find_by_name("Title").is_none());
    assert_eq!(host.audit(), []);
    host.press_key(Key::Tab);
    assert_eq!(focus(&mut host), "Print");

    host.click_on("Write").unwrap();
    let tree = host.accessibility_tree();
    let typed = Some(AccessValue::Text("Emma".into()));
    assert!(tree.iter().any(|n| n.label == "Title" && n.value == typed));
    assert!(!shown.borrow_mut().show("nowhere"));
}
