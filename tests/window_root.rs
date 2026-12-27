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
    // Nothing can be done at the text, so the keyboard passes it.
    assert_eq!(seen, ["Your name", "Say hello", "Your name", "Say hello"]);
}

#[test]
fn the_first_tab_in_a_window_reaches_a_control_without_a_window_root() {
    let page = Column::new().push(Text::new("Settings")).push(
        Row::new()
            .push(Button::new("Save"))
            .push(Button::new("Close")),
    );
    let mut host = HeadlessHost::new(page, Theme::default_dark(), 640, 480, 1., false);
    let mut seen = vec![];
    for shift in [false, false, true] {
        let modifiers = Modifiers {
            shift,
            ..Modifiers::default()
        };
        host.dispatch(&Event::KeyDown {
            keypad: false,
            key: Key::Tab,
            modifiers,
        });
        let tree = host.accessibility_tree();
        seen.push(tree.focused().map_or(String::new(), |n| n.label.clone()));
    }
    assert_eq!(seen, ["Save", "Close", "Save"]);
}

#[test]
fn text_is_a_stop_when_asked_and_a_long_page_of_it_scrolls_with_the_keys() {
    let page = Column::new()
        .push(Text::new("Your code is 4711").with_tab_stop(true))
        .push(Button::new("Done"));
    let screen = WindowRoot::new(page);
    let mut host = HeadlessHost::new(screen, Theme::default_dark(), 400, 200, 1., false);
    host.press_key(Key::Tab);
    assert_eq!(focus(&mut host), "Your code is 4711");

    let words = shared(Scrollable::new(Text::new("One line\n".repeat(200))));
    let page = Column::new().push_sized(words.clone(), Sizing::fill());
    let screen = WindowRoot::new(page.push(Button::new("Agree")));
    let mut host = HeadlessHost::new(screen, Theme::default_dark(), 400, 200, 1., false);
    host.press_key(Key::Tab);
    host.press_key(Key::PageDown);
    assert!(words.borrow().state().offset_y > 50.);
    host.press_key(Key::Tab);
    assert_eq!(focus(&mut host), "Agree");
}

#[test]
fn names_of_tabs_are_whole_on_a_phone() {
    let names = ["Books", "Loans", "Opening hours", "Settings"];
    for variant in [TabsVariant::Underline, TabsVariant::Pill] {
        let items = names.map(|name| TabItem::new(name, name)).to_vec();
        let tabs = shared(Tabs::new(items).with_variant(variant));
        let screen = WindowRoot::new(Column::new().push(tabs.clone()));
        let mut host = HeadlessHost::new(screen, Theme::default_dark(), 390, 400, 1., true);
        assert!(host.audit().is_empty(), "{:?}", host.audit());
        let size = host.theme.type_scale.label;
        let mut last = Rect::ZERO;
        for (i, name) in names.iter().enumerate() {
            let place = tabs.borrow().tab_bounds(i);
            let words = rusty_gui::font::measure_text(name, size, FontWeight::Medium).width;
            assert!(place.width >= words + 16., "{variant:?} {name} {place:?}");
            assert!(place.x >= last.right() || place.y >= last.bottom());
            last = place;
        }
    }
}

#[test]
fn a_short_name_in_a_narrow_strip_stays_wide_enough_to_press() {
    let names = ["Chats", "Assistant", "Tasks", "Calendar", "More"];
    for width in [300, 330, 360] {
        let items = names.map(|name| TabItem::new(name, name)).to_vec();
        let tabs = shared(Tabs::new(items).with_variant(TabsVariant::Pill));
        let screen = WindowRoot::new(Column::new().push(tabs.clone()));
        let mut host = HeadlessHost::new(screen, Theme::default_dark(), width, 400, 1., true);
        assert!(host.audit().is_empty(), "{width}: {:?}", host.audit());
        let last = tabs.borrow().tab_bounds(names.len() - 1);
        assert!(last.right() <= width as f32 + 0.5, "{width}: {last:?}");
    }
}

#[test]
fn a_dialog_is_as_high_as_what_it_says() {
    let height = |dialog: Dialog| {
        let page = WindowRoot::new(Column::new().push(Button::new("Close")));
        let mut host = HeadlessHost::new(page, Theme::default_dark(), 640, 480, 1., false);
        host.widget.show("ask", dialog);
        host.dispatch(&Event::Wake);
        host.accessibility_tree()
            .find_by_name("Sure?")
            .map_or(0., |n| n.bounds.height)
    };
    let short = height(Dialog::new("Sure?"));
    assert!(short > 80. && short < 150., "{short}");
    assert!(height(Dialog::new("Sure?").with_body("Words\n".repeat(6))) > short + 60.);
    assert!(height(Dialog::new("Sure?").with_body_height(128.)) > short + 100.);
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
#[test]
fn work_over_time_goes_on_until_it_is_done() {
    let mut left = 3;
    let bar = shared(Text::new("0 of 3"));
    let words = bar.clone();
    let root = WindowRoot::new(bar).on_event(move |root, _| {
        if left > 0 {
            left -= 1;
            words.borrow_mut().set_text(format!("{} of 3", 3 - left));
            root.request_tick();
        }
    });
    let mut theme = Theme::default_dark();
    theme.motion.reduced = true;
    let mut host = HeadlessHost::new(root, theme, 300, 200, 1., false);
    host.layout();
    host.dispatch(&Event::Wake);
    let mut ticks = 0;
    while host.widget.wants_tick() {
        ticks += 1;
        host.dispatch(&Event::Tick { dt_ms: 16. });
    }
    assert_eq!(ticks, 3);
    assert!(host.accessibility_tree().find_by_name("3 of 3").is_some());
}
fn long_form() -> (Host<Column>, Shared<TextBox>) {
    let last = shared(TextBox::new().with_label("Last"));
    let mut form = Column::new();
    for i in 0..20 {
        form = form.push(TextBox::new().with_label(format!("Field {i}")));
    }
    let form = form.push(last.clone());
    let (save, field) = (last.clone(), last.clone());
    let mut asked = false;
    let mut form = Some(form);
    let root = WindowRoot::new(Column::new().push(Button::new("Edit"))).on_event(move |root, _| {
        if let Some(form) = form.take() {
            root.show("edit", Dialog::new("Event").with_form(form, None));
        }
        if root.take_answer("edit") == Some(DialogResult::Confirmed) && !asked {
            asked = true;
            root.focus(field.borrow().id());
        }
    });
    let host = HeadlessHost::new(root, Theme::default_light(), 390, 600, 1., true);
    (host, save)
}
#[test]
fn a_form_that_cannot_be_saved_goes_to_the_field_that_is_wrong() {
    let (mut host, last) = long_form();
    host.layout();
    host.dispatch(&Event::Wake);
    for _ in 0..30 {
        host.dispatch(&Event::Tick { dt_ms: 16. });
        host.layout();
    }
    assert!(host.audit().is_empty(), "{:#?}", host.audit());
    host.click_on("Confirm").unwrap();
    host.layout();
    host.type_text("now");
    assert_eq!(last.borrow().value(), "now");
    let tree = host.accessibility_tree();
    let seen = tree.find_by_name("Last").unwrap().bounds;
    assert!(seen.y > 0. && seen.bottom() < 600., "{seen:?}");
}

#[test]
fn a_dialog_filled_by_a_search_has_no_buttons_and_closes_by_escape() {
    for compact in [false, true] {
        for theme in [Theme::default_dark(), Theme::default_light()] {
            let find = shared(TextBox::new().with_label("Find"));
            let rows = (0..60).map(|i| ListRowItem::new(i.to_string(), format!("Result {i}")));
            let list = shared(List::new(rows.collect()).with_label("Results"));
            let body = Column::new()
                .push(find.clone())
                .push_sized(list.clone(), Sizing::fill());
            let mut body = Some(body);
            let first = find.borrow().id();
            let root = WindowRoot::new(Text::new("Page")).on_event(move |root, _| {
                if let Some(body) = body.take() {
                    root.show(
                        "find",
                        Dialog::new("Search").with_content(body, Some(first)),
                    );
                }
            });
            let (w, h) = if compact { (390, 700) } else { (1100, 800) };
            let mut host = HeadlessHost::new(root, theme, w, h, 1., compact);
            host.layout();
            host.dispatch(&Event::Wake);
            for _ in 0..30 {
                host.dispatch(&Event::Tick { dt_ms: 16. });
                host.layout();
            }
            let found = host.audit();
            assert!(found.is_empty(), "{found:#?}");
            let tree = host.accessibility_tree();
            assert!(
                tree.find_by_name("Confirm").is_none() && tree.find_by_name("Cancel").is_none()
            );
            host.type_text("bell");
            assert_eq!(find.borrow().value(), "bell");
            // Through the list and the cross, and round again.
            for _ in 0..3 {
                host.press_key(Key::Tab);
            }
            host.type_text("s");
            assert_eq!(find.borrow().value(), "bells");
            host.press_key(Key::Escape);
            if host.widget.is_dialog_open() {
                host.press_key(Key::Escape);
            }
            assert!(!host.widget.is_dialog_open());
        }
    }
}
#[test]
fn a_dialog_on_a_phone_is_pulled_down_by_its_head() {
    let mouse = |pos, down| {
        let (button, modifiers) = (MouseButton::Left, Modifiers::default());
        if down {
            Event::PointerDown {
                pos,
                button,
                modifiers,
            }
        } else {
            Event::PointerUp {
                pos,
                button,
                modifiers,
            }
        }
    };
    for form in [false, true] {
        let mut asked = false;
        let root = WindowRoot::new(Text::new("Page")).on_event(move |root, _| {
            if !std::mem::replace(&mut asked, true) {
                let dialog = Dialog::new("Event");
                root.show(
                    "edit",
                    if form {
                        dialog.with_form(TextBox::new().with_label("Name"), None)
                    } else {
                        dialog.with_body("Words")
                    },
                );
            }
            if root.take_answer("edit") == Some(DialogResult::Cancelled) {
                root.close_dialog();
            }
        });
        let mut host = HeadlessHost::new(root, Theme::default_dark(), 390, 700, 1., true);
        host.layout();
        host.dispatch(&Event::Wake);
        let rest = |host: &mut Host<Text>| {
            for _ in 0..40 {
                host.dispatch(&Event::Tick { dt_ms: 16. });
                host.layout();
            }
        };
        rest(&mut host);
        let head = |host: &mut Host<Text>| {
            let tree = host.accessibility_tree();
            tree.find_by_name("Event").unwrap().bounds
        };
        let at = Point::new(120., head(&mut host).y + 8.);
        host.dispatch(&mouse(at, true));
        host.dispatch(&Event::PointerMove(Point::new(120., at.y + 12.)));
        host.layout();
        host.dispatch(&mouse(Point::new(120., at.y + 12.), false));
        rest(&mut host);
        assert!(host.widget.is_dialog_open(), "a short pull goes back");
        host.dispatch(&mouse(at, true));
        for i in 1..12 {
            host.dispatch(&Event::PointerMove(Point::new(120., at.y + i as f32 * 20.)));
            host.layout();
        }
        host.dispatch(&mouse(Point::new(120., at.y + 240.), false));
        rest(&mut host);
        assert!(!host.widget.is_dialog_open(), "form {form}");
    }
}

#[test]
fn enter_alone_deletes_nothing() {
    for (danger, result) in [
        (true, DialogResult::Cancelled),
        (false, DialogResult::Confirmed),
    ] {
        let ask = shared(Button::new("Delete file"));
        let (asked, answer) = (ask.clone(), std::rc::Rc::new(std::cell::Cell::new(None)));
        let told = answer.clone();
        let root = WindowRoot::new(Column::new().push(ask)).on_event(move |root, _| {
            if asked.borrow_mut().was_clicked() {
                let dialog = Dialog::new("Delete the file?").with_actions("Keep", "Delete");
                root.show("ask", if danger { dialog.with_danger() } else { dialog });
            }
            if let Some(chosen) = root.take_answer("ask") {
                told.set(Some(chosen));
            }
        });
        let mut h = HeadlessHost::new(root, Theme::default_light(), 600, 400, 1., false);
        h.click_on("Delete file").unwrap();
        h.press_key(Key::Enter);
        assert_eq!(answer.get(), Some(result));
    }
}

#[test]
fn a_key_of_the_application_waits_until_nothing_else_took_it() {
    let field = shared(TextBox::new().with_label("Name"));
    let button = shared(Button::new("Save"));
    let page = Column::new().push(field.clone()).push(button.clone());
    let deleted = std::rc::Rc::new(std::cell::Cell::new(0));
    let count = deleted.clone();
    let root = WindowRoot::new(page).on_event(move |root, event| {
        if let Event::KeyDown {
            key: Key::Delete, ..
        } = event
        {
            count.set(count.get() + i32::from(!root.was_taken()));
        }
    });
    let mut host = HeadlessHost::new(root, Theme::default_dark(), 400, 300, 1., false);
    host.press_key(Key::Tab);
    // Also in an empty field there is nothing to delete behind it.
    host.press_key(Key::Delete);
    assert_eq!(deleted.get(), 0);
    host.press_key(Key::Tab);
    host.press_key(Key::Delete);
    assert_eq!(deleted.get(), 1);
}

#[test]
fn a_page_turns_and_opens_at_one_of_its_parts_from_outside() {
    let part = shared(Button::new("Far down"));
    let mut page = Column::new();
    for i in 0..30 {
        page = page.push(Text::new(format!("Line {i}")));
    }
    page = page.push(part.clone());
    for _ in 0..30 {
        page = page.push(Text::new("More"));
    }
    let mut host = HeadlessHost::new(
        Scrollable::new(page),
        Theme::default_dark(),
        400,
        300,
        1.,
        false,
    );
    host.layout();
    let offset = |host: &HeadlessHost<Scrollable<Column>>| host.widget.state().offset_y;
    let height = host.widget.state().viewport_size.height;
    host.widget.scroll_pages(0.5);
    host.layout();
    assert_eq!(offset(&host), height * 0.5);
    host.widget.scroll_pages(-3.);
    host.layout();
    assert_eq!(offset(&host), 0.);
    host.widget.scroll_to_widget(part.borrow().id());
    host.layout();
    let tree = host.accessibility_tree();
    let top = tree.find_by_name("Far down").map(|n| n.bounds.y);
    assert_eq!(top, Some(host.padding.top));
    // It stays there and does not come back to it.
    host.widget.scroll_pages(0.1);
    host.layout();
    assert!(offset(&host) > height);
}

/// The place of the control that a screen reader calls `name`.
fn place<W: Widget>(host: &mut HeadlessHost<W>, name: &str) -> Rect {
    let tree = host.accessibility_tree();
    let node = tree.iter().find(|n| n.label == name);
    node.unwrap_or_else(|| panic!("{name}")).bounds
}

#[test]
fn a_shortcut_is_one_line_and_leaves_typing_alone() {
    let field = shared(TextBox::new());
    let heard = shared(Text::new(""));
    let page = Column::new()
        .push(FormRow::new("Name", field.clone()))
        .push(Button::new("Save"))
        .push(heard.clone());
    let screen = WindowRoot::new(page).on_event(move |screen, event| {
        if event.is_key("secondary-f") {
            screen.focus(field.borrow().id());
        }
        if event.is_key("delete") && !screen.was_taken() {
            heard.borrow_mut().set_text("Deleted");
        }
    });
    let mut host = HeadlessHost::new(screen, Theme::default_dark(), 640, 300, 1., false);
    host.press_keys("secondary-f").unwrap();
    assert_eq!(focus(&mut host), "Name");
    host.type_text("Ada");
    host.press_keys("home").unwrap();
    host.press_keys("delete").unwrap();
    let said = |host: &mut Host<Column>| {
        let tree = host.accessibility_tree();
        tree.find_by_name("Deleted").is_some()
    };
    assert!(!said(&mut host), "the field took the key");
    host.press_keys("tab").unwrap();
    host.press_keys("delete").unwrap();
    assert!(said(&mut host));
    assert!(host.press_keys("secondary-nothing").is_err());
}

#[test]
fn a_row_that_fills_does_so_however_deep_it_stands_in_columns() {
    let row = Row::new()
        .push_sized(Checkbox::new("Walk"), Sizing::fill())
        .push(Button::new("Edit"));
    let list = shared(Column::new().push(row));
    let page = Column::new()
        .push(Text::new("Today"))
        .push(Container::new(Column::new().push(list)));
    let screen = WindowRoot::new(page);
    let mut host = HeadlessHost::new(screen, Theme::default_dark(), 640, 300, 1., false);
    assert_eq!(place(&mut host, "Edit").right(), 640. - 24.);
}

#[test]
fn a_page_longer_than_the_window_keeps_its_margin_and_its_bar_beside_it() {
    for (width, margin) in [(640, 24.), (390, 16.)] {
        let mut page = Column::new();
        for n in 0..40 {
            page = page.push_sized(Button::new(format!("Row {n}")), wide());
        }
        let screen = WindowRoot::scrolling(page);
        let mut host = HeadlessHost::new(screen, Theme::default_dark(), width, 400, 1., false);
        let right = width as f32;
        let first = place(&mut host, "Row 0");
        assert_eq!(
            (first.x, first.y, first.right()),
            (margin, margin, right - margin)
        );
        let bar = host.widget.child.vertical_scrollbar().unwrap();
        assert_eq!(bar.track.right(), right);
        assert_eq!(host.audit(), []);
        // What is far down is brought into view before it is clicked.
        host.click_on("Row 39").unwrap();
        let last = place(&mut host, "Row 39");
        assert!(last.bottom() <= 400., "{last:?}");
        host.dispatch(&Event::Scroll {
            pos: Point::new(100., 100.),
            delta_x: 0.,
            delta_y: 9999.,
            modifiers: Modifiers::default(),
        });
        assert_eq!(place(&mut host, "Row 39").bottom(), 400. - margin);
    }
}

fn wide() -> Sizing {
    Sizing::shrink().with_width(Length::Fill)
}

#[test]
fn what_hangs_over_the_edge_of_a_scroll_area_is_whole_until_it_is_scrolled_away() {
    /// Paints four pixels beyond its place, as a focus ring does.
    struct Ring(Space);
    impl Widget for Ring {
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
            let area = Rect::new(20., 20., 100., 400.).inflate(4.);
            canvas.fill_rect(area, ctx.theme.palette.danger);
        }
        fn handle_event(&mut self, _: &Event, _: &UiContext<'_>) -> EventResponse {
            EventResponse::IGNORED
        }
    }
    let area = Scrollable::new(Ring(Space::fixed(100., 400.)));
    let theme = Theme::default_dark();
    let mut host =
        HeadlessHost::new(area, theme.clone(), 140, 140, 1., false).with_padding(Insets::all(20.));
    let painted =
        |host: &mut HeadlessHost<_>, x, y| host.render().pixel(x, y) == theme.palette.danger;
    assert!(painted(&mut host, 17, 60) && painted(&mut host, 60, 17));
    assert!(
        !painted(&mut host, 60, 123),
        "there is more below, so it ends here"
    );
    host.widget.scroll_pages(1.);
    host.layout();
    assert!(!painted(&mut host, 60, 17));
}

#[test]
fn a_list_of_controls_grows_and_shrinks_and_the_keyboard_stays_where_it_is() {
    let boxes: Vec<_> = ["Bread", "Milk", "Tea"]
        .map(|name| shared(Checkbox::new(name)))
        .into();
    let list = shared(Column::new());
    for check in &boxes {
        list.borrow_mut().add(check.clone());
    }
    let screen = WindowRoot::new(list.clone());
    let mut host = HeadlessHost::new(screen, Theme::default_dark(), 640, 300, 1., false);
    host.click_on("Milk").unwrap();
    assert_eq!(focus(&mut host), "Milk");
    assert!(list.borrow_mut().remove(0));
    list.borrow_mut().add(Checkbox::new("Salt"));
    host.press_keys("space").unwrap();
    assert!(
        !boxes[1].borrow().is_checked(),
        "checked by the click, cleared by the key"
    );
    host.press_keys("tab").unwrap();
    assert_eq!(focus(&mut host), "Tea");
    // The one with the keyboard goes: the next Tab starts over.
    assert!(list.borrow_mut().remove(1) && !list.borrow_mut().remove(9));
    host.press_keys("tab").unwrap();
    assert_eq!(focus(&mut host), "Milk");
    list.borrow_mut().clear();
    assert!(list.borrow().is_empty() && host.audit().is_empty());
}

#[test]
fn a_line_that_waits_for_its_words_is_read_once_it_has_some() {
    let status = shared(Text::new(""));
    let page = Column::new().push(Button::new("Save")).push(status.clone());
    let screen = WindowRoot::new(page);
    let mut host = HeadlessHost::new(screen, Theme::default_dark(), 640, 300, 1., false);
    let heard = |host: &mut Host<Column>| -> Vec<String> {
        let tree = host.accessibility_tree();
        let spoken = tree
            .iter()
            .filter(|n| n.access_role == AccessRole::Document);
        spoken.map(|n| n.label.clone()).collect()
    };
    assert_eq!(heard(&mut host), [""; 0]);
    status.borrow_mut().set_text("Saved.");
    assert_eq!(heard(&mut host), ["Saved."]);
}

#[test]
fn a_button_and_a_line_follow_a_value_without_code_in_the_app() {
    let water = shared(Checkbox::new("Water the plants"));
    let start = shared(Button::new(""));
    let (one, two) = (water.clone(), water.clone());
    let page = Column::new()
        .push(water)
        .push(follow(start.clone(), move |button| {
            let done = one.borrow().is_checked();
            let words = if done { "All done" } else { "Start" };
            button.borrow_mut().set_label(words);
        }))
        .push(follow(Text::new(""), move |line| {
            line.set_text(if two.borrow().is_checked() {
                "1 of 1"
            } else {
                ""
            });
        }));
    let screen = WindowRoot::new(page);
    let mut host = HeadlessHost::new(screen, Theme::default_dark(), 640, 300, 1., false);
    let place = |h: &mut Host<Column>, name: &str| {
        let tree = h.accessibility_tree();
        let found = tree.iter().find(|n| n.label == name).map(|n| n.bounds);
        found
    };
    let narrow = place(&mut host, "Start").unwrap();
    assert!(place(&mut host, "1 of 1").is_none());
    host.click_on("Water the plants").unwrap();
    let wide = place(&mut host, "All done").unwrap();
    assert!(wide.width > narrow.width, "it has room for the new words");
    assert!(place(&mut host, "1 of 1").is_some());
    host.click_on("All done").unwrap();
    assert!(start.borrow_mut().was_clicked());
    assert!(host.audit().is_empty());
}
