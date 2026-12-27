//! Pages, pulls and rows that a finger moves, as on a phone.
#![allow(clippy::expect_used)]
#[path = "common/finger.rs"]
mod finger;
use finger::Finger;
use rusty_gui::{
    platform::{headless::HeadlessHost, portable::TouchFeel},
    *,
};

/// Lines of text, one of which is a button.
fn page(name: &str, lines: usize) -> Column {
    let mut all = Column::new().push(Button::new(format!("{name} button")));
    for n in 0..lines {
        all = all.push(Text::new(format!(
            "{name} {n} with more words than fit on half a line"
        )));
    }
    all
}
fn long(name: &str) -> Scrollable<Column> {
    Scrollable::new(page(name, 60))
}
fn found<W: Widget>(f: &Finger<W>, text: &str) -> Option<(f32, f32)> {
    let line = format!("{text} ");
    let is = |w: &&(String, f32, f32)| w.0 == text || w.0.starts_with(&line);
    f.words().iter().find(is).map(|w| (w.1, w.2))
}
fn x_of<W: Widget>(f: &Finger<W>, text: &str) -> Option<f32> {
    found(f, text).map(|p| p.0)
}
fn y_of<W: Widget>(f: &Finger<W>, text: &str) -> Option<f32> {
    found(f, text).map(|p| p.1)
}

fn three() -> Pager {
    Pager::new()
        .push("One", long("one"))
        .push("Two", long("two"))
        .push("Three", long("three"))
}

#[test]
fn a_swipe_goes_to_the_next_page_and_a_short_one_comes_back() {
    let mut f = Finger::new(three(), TouchFeel::Ios);
    f.down(300., 300.);
    f.drag(-60., 0., 10);
    // Both pages show while the finger holds them.
    let (one, two) = (x_of(&f, "one 1"), x_of(&f, "two 1"));
    assert!(one.expect("the old page") < 0. && two.expect("the new page") < 390.);
    f.wait(8);
    f.up();
    f.settle();
    assert_eq!(f.app.host.widget.page(), 0, "a short pull changes nothing");
    assert_eq!(x_of(&f, "two 1"), None);

    f.down(300., 300.);
    f.flick(-60., 0.);
    f.settle();
    assert_eq!(f.app.host.widget.take_change(), Some(1));
    f.down(300., 300.);
    f.pull(-250., 0.);
    f.settle();
    assert_eq!(f.app.host.widget.page(), 2, "a long slow pull goes on");
    // There is nothing after the last one. It gives way and comes back.
    f.down(300., 300.);
    f.drag(-200., 0., 20);
    let pulled = x_of(&f, "three 1").expect("the last page");
    assert!((-150.0..-20.).contains(&pulled), "{pulled}");
    f.up();
    f.settle();
    assert_eq!(f.app.host.widget.page(), 2);
}

#[test]
fn a_page_still_scrolls_up_and_down() {
    let mut f = Finger::new(three(), TouchFeel::Android);
    let before = y_of(&f, "one 9").expect("a line");
    f.down(200., 400.);
    f.pull(-20., -100.);
    f.settle();
    assert!(y_of(&f, "one 9").expect("a line") < before - 60.);
    assert_eq!(f.app.host.widget.position(), 0.);
}

#[test]
fn the_dots_of_a_pager_go_to_their_page() {
    let mut f = Finger::new(three(), TouchFeel::Ios);
    // Three places of 44 points in the middle of the lower edge.
    f.tap(390. / 2. + 44., 580.);
    f.settle();
    assert_eq!(f.app.host.widget.take_change(), Some(2));
    let key = |f: &mut Finger<Pager>, key| {
        f.app.host.dispatch(&Event::KeyDown {
            key,
            modifiers: Modifiers {
                ctrl: true,
                ..Modifiers::default()
            },
            keypad: false,
        })
    };
    key(&mut f, Key::PageUp);
    assert_eq!(
        f.app.host.widget.position(),
        1.,
        "at once from the keyboard"
    );
}

#[test]
fn pulling_a_list_down_at_its_top_refreshes_it() {
    let mut f = Finger::new(PullToRefresh::new(long("row")), TouchFeel::Ios);
    let top = y_of(&f, "row 0").expect("the first row");
    f.down(200., 200.);
    f.pull(0., 60.);
    f.settle();
    assert!(!f.app.host.widget.take_request(), "too short");
    assert_eq!(y_of(&f, "row 0"), Some(top));

    f.down(200., 200.);
    f.drag(0., 250., 20);
    assert!(y_of(&f, "row 0").expect("the first row") > top + 80.);
    f.up();
    assert!(f.app.host.widget.take_request());
    assert!(!f.app.host.widget.take_request(), "once");
    f.wait(40);
    let open = y_of(&f, "row 0").expect("the first row") - top;
    assert!((40.0..60.).contains(&open), "room for the ring: {open}");
    f.app.frame();
    let before = f.app.data().to_vec();
    assert!(f.app.event(0, 0., 0., 100., 0., 0) & 6 == 6, "it goes on");
    f.app.frame();
    assert_ne!(f.app.data(), before, "the ring turns while it loads");
    f.change(|w, ctx| w.set_refreshing(false, ctx));
    f.settle();
    assert_eq!(y_of(&f, "row 0"), Some(top));

    // The same from an app that reacts after the event and has no context.
    for (refreshing, down) in [(true, true), (false, false)] {
        f.change(|w, _| {
            w.show_refreshing(refreshing);
            EventResponse::HANDLED_REPAINT
        });
        f.app.frame();
        f.wait(40);
        assert_eq!(f.app.host.widget.is_refreshing(), refreshing);
        assert_eq!(y_of(&f, "row 0") > Some(top), down);
    }
}

#[test]
fn a_pull_in_the_middle_of_a_list_only_scrolls() {
    let mut f = Finger::new(PullToRefresh::new(long("row")), TouchFeel::Android);
    f.down(200., 500.);
    f.pull(0., -300.);
    f.settle();
    f.down(200., 200.);
    f.pull(0., 150.);
    f.settle();
    assert!(!f.app.host.widget.is_refreshing());
    // Thrown at the top it does not refresh either, since no finger holds it.
    f.down(200., 200.);
    f.flick(0., 140.);
    f.settle();
    assert!(!f.app.host.widget.is_refreshing());
}

fn row() -> SwipeActions<Button> {
    SwipeActions::new(Button::new("A message"))
        .with_actions(
            SwipeSide::Trailing,
            [
                SwipeAction::new("Delete").with_tone(SwipeTone::Danger),
                SwipeAction::new("Archive"),
            ],
        )
        .with_actions(SwipeSide::Leading, [SwipeAction::new("Unread")])
}

#[test]
fn a_row_swiped_aside_shows_its_actions() {
    let mut f = Finger::new(row(), TouchFeel::Ios);
    f.down(300., 300.);
    f.pull(-100., 0.);
    f.settle();
    let archive = x_of(&f, "Archive").expect("the inner action");
    let delete = x_of(&f, "Delete").expect("the outer action");
    assert!(archive < delete);
    f.tap(archive + 5., 300.);
    f.settle();
    let row = &mut f.app.host.widget;
    assert_eq!(row.take_action(), Some((SwipeSide::Trailing, 1)));
    assert_eq!(row.open_side(), None);
    assert!(!row.child.was_clicked(), "the row itself was not meant");
    // A press on the open row only closes it.
    f.down(100., 300.);
    f.pull(90., 0.);
    f.settle();
    assert_eq!(f.app.host.widget.open_side(), Some(SwipeSide::Leading));
    f.tap(300., 300.);
    f.settle();
    let row = &mut f.app.host.widget;
    assert_eq!((row.open_side(), row.take_action()), (None, None));
    assert!(!row.child.was_clicked());
    f.tap(300., 300.);
    f.wait(8);
    assert!(f.app.host.widget.child.was_clicked());
}

#[test]
fn while_a_row_stands_open_a_tap_on_another_only_closes_it() {
    let (mut one, mut other) = (
        Finger::new(row(), TouchFeel::Android),
        Finger::new(row(), TouchFeel::Android),
    );
    one.down(300., 300.);
    one.pull(-120., 0.);
    one.settle();
    assert!(one.app.host.widget.open_side().is_some());
    other.tap(200., 300.);
    other.wait(8);
    assert!(!other.app.host.widget.child.was_clicked());
    one.app.resize(390., 700., 3., true);
    one.app.frame();
    one.settle();
    assert_eq!(one.app.host.widget.open_side(), None);
    other.tap(200., 300.);
    other.wait(8);
    assert!(other.app.host.widget.child.was_clicked());
}

#[test]
fn swiping_a_row_all_the_way_takes_its_outer_action() {
    let mut f = Finger::new(row(), TouchFeel::Android);
    f.down(350., 300.);
    f.pull(-320., 0.);
    f.settle();
    let row = &mut f.app.host.widget;
    assert_eq!(row.take_action(), Some((SwipeSide::Trailing, 0)));
}

#[test]
fn a_tab_bar_says_what_was_chosen_even_when_it_is_shown_already() {
    let mut bar = bar();
    bar.set_badge(0, 3);
    let mut f = Finger::new(bar, TouchFeel::Ios);
    f.app.resize(390., 56., 3., true);
    f.app.frame();
    for why in ["the last place", "the same again, back to its top"] {
        f.tap(350., 30.);
        f.wait(8);
        assert_eq!(f.app.host.widget.take_choice(), Some(2), "{why}");
        assert_eq!(f.app.host.widget.selected(), 2);
    }
}

fn stack(feel: TouchFeel) -> Finger<PageStack> {
    let mut f = Finger::new(PageStack::new(long("list")), feel);
    assert!(!f.app.can_go_back(), "the first page leaves the app");
    f.change(|s, ctx| s.push("Letter", long("letter"), ctx));
    f.settle();
    assert_eq!(y_of(&f, "list 1"), None);
    assert!(y_of(&f, "letter 1").is_some() && f.app.can_go_back());
    f
}

#[test]
fn a_finger_from_the_left_edge_goes_back_on_an_iphone() {
    let mut f = stack(TouchFeel::Ios);
    f.down(5., 300.);
    f.drag(120., 0., 10);
    assert!(y_of(&f, "list 1").is_some(), "what lies below shows");
    f.wait(8);
    f.up();
    f.settle();
    assert_eq!(f.app.host.widget.depth(), 2, "let go too early");
    f.down(5., 300.);
    f.flick(120., 0.);
    f.settle();
    assert_eq!(f.app.host.widget.take_change(), Some(1));
    assert!(y_of(&f, "list 1").is_some() && y_of(&f, "letter 1").is_none());
    assert!(!f.app.can_go_back());
}

#[test]
fn the_back_gesture_of_android_closes_what_is_open_first() {
    let mut f = stack(TouchFeel::Android);
    let back = |f: &mut Finger<PageStack>, phase: f32, part| {
        let flags = f.app.event(35, 0., 0., phase, part, 0);
        f.app.frame();
        flags
    };
    back(&mut f, 0., 0.);
    back(&mut f, 1., 0.2);
    assert!(y_of(&f, "list 1").is_some());
    back(&mut f, 2., 0.);
    f.settle();
    assert_eq!(f.app.host.widget.depth(), 2);
    assert_eq!(back(&mut f, 3., 0.) & 1, 1);
    f.settle();
    assert_eq!(f.app.host.widget.depth(), 1);
    assert_eq!(back(&mut f, 3., 0.) & 1, 0, "and then the app");

    let mut sheet = Sheet::new("Share", SheetSide::Bottom);
    sheet.open();
    let mut f = Finger::new(sheet, TouchFeel::Android);
    assert!(f.app.can_go_back());
    assert_eq!(f.app.event(35, 0., 0., 3., 0., 0) & 1, 1);
    assert!(!f.app.host.widget.is_open());
}

#[test]
fn a_sheet_is_pulled_down_by_its_head() {
    for body in ["", "One line.", &"Many lines of it.\n".repeat(80)] {
        pulled_down(body);
    }
}

fn pulled_down(body: &str) {
    let mut sheet = Sheet::new("Share", SheetSide::Bottom).with_body(body);
    sheet.open();
    let mut f = Finger::new(sheet, TouchFeel::Ios);
    f.settle();
    let title = y_of(&f, "Share").expect("the title");
    f.down(150., title + 5.);
    f.drag(0., 40., 10);
    assert!((y_of(&f, "Share").expect("the title") - title - 40.).abs() < 12.);
    f.wait(8);
    f.up();
    f.settle();
    assert_eq!(
        y_of(&f, "Share"),
        Some(title),
        "too short, so it comes back"
    );
    f.down(150., title + 5.);
    f.pull(0., 250.);
    f.settle();
    let sheet = &mut f.app.host.widget;
    assert!(!sheet.is_open());
    assert_eq!(sheet.take_result(), Some(DialogResult::Cancelled));
}

#[test]
fn a_finger_on_the_head_of_a_sheet_does_not_scroll_the_page_behind() {
    let mut sheet = Sheet::new("Share", SheetSide::Bottom);
    sheet.open();
    let page = long("page");
    let mut f = Finger::new(Stack::new().push(page).push(sheet), TouchFeel::Ios);
    f.settle();
    let (title, line) = (y_of(&f, "Share").expect("the title"), y_of(&f, "page 1"));
    f.down(150., title + 5.);
    f.drag(0., -60., 10);
    f.drag(0., 100., 10);
    assert!(y_of(&f, "Share").expect("the title") > title + 25.);
    assert_eq!(y_of(&f, "page 1"), line);
}

fn bar() -> TabBar {
    TabBar::new([
        TabBarItem::new("Chats", IconName::Chat),
        TabBarItem::new("Pictures", IconName::Picture),
        TabBarItem::new("Settings", IconName::Settings),
    ])
}

/// Every new widget in the four configurations, at rest and half way.
#[test]
fn nothing_overlaps_or_gets_too_small() {
    for dark in [true, false] {
        for compact in [true, false] {
            let theme = if dark {
                Theme::default_dark()
            } else {
                Theme::default_light()
            };
            let ctx = UiContext {
                theme: &theme,
                focused: None,
                scale_factor: 2.,
                compact,
                focus_visible: false,
            };
            let mut stack = PageStack::new(page("list", 5));
            stack.push("Letter", page("letter", 5), &ctx);
            stack.handle_event(&Event::Tick { dt_ms: 1000. }, &ctx);
            let mut open = row();
            open.open(SwipeSide::Trailing, &ctx);
            open.handle_event(&Event::Tick { dt_ms: 1000. }, &ctx);
            let mut busy = PullToRefresh::new(long("row"));
            busy.set_refreshing(true, &ctx);
            busy.handle_event(&Event::Tick { dt_ms: 1000. }, &ctx);
            let all: [(&str, Box<dyn Widget>, f32); 6] = [
                ("pager", Box::new(three()), 500.),
                ("stack", Box::new(stack), 500.),
                ("row", Box::new(open), 60.),
                ("pull", Box::new(busy), 500.),
                ("bar", Box::new(bar()), 56.),
                ("rail", Box::new(bar()), 800.),
            ];
            for (name, mut widget, height) in all {
                let area = Rect::new(0., 0., 390., height);
                let node = widget.layout(area, &ctx);
                let found = probe::audit_tree(&node, area, compact);
                assert!(found.is_empty(), "{name} {dark} {compact}: {found:#?}");
            }
        }
    }
}

#[test]
fn a_swipe_over_a_calendar_shows_the_month_beside_it() {
    let june = SimpleDate::new(2026, 6, 18).expect("a day");
    let calendar = Calendar::new().with_date(june);
    let mut f = Finger::new(calendar, TouchFeel::Ios);
    for (dx, month) in [(-120., 7), (120., 6), (120., 5)] {
        f.down(200., 300.);
        f.drag(dx, 4., 8);
        f.up();
        f.wait(40);
        assert_eq!(f.app.host.widget.cursor().month, month);
        assert_eq!(f.app.host.widget.date(), june, "a swipe takes no day");
    }
    let picker = DateRangePicker::new().with_range(DateRange::new(june, june));
    let mut f = Finger::new(picker, TouchFeel::Android);
    assert!(found(&f, "June 2026").is_some());
    f.down(200., 200.);
    f.drag(-120., 4., 8);
    f.up();
    f.wait(40);
    f.app.frame();
    assert!(found(&f, "July 2026").is_some());
}

#[test]
fn a_grid_gets_more_columns_when_a_phone_is_turned() {
    let mut grid = Grid::fitting(160.).with_gap(12.);
    for n in 0..6 {
        grid = grid.push(Text::new(format!("cell {n}")));
    }
    let mut host = HeadlessHost::new(grid, Theme::default_light(), 390, 844, 1., true);
    let columns = |host: &mut HeadlessHost<Grid>| {
        let cells = &host.layout().children;
        let top = cells[0].bounds.y;
        cells.iter().filter(|c| c.bounds.y == top).count()
    };
    host.dispatch(&Event::Resize(Size::new(390., 844.)));
    assert_eq!(columns(&mut host), 2);
    host.width = 844;
    host.dispatch(&Event::Resize(Size::new(844., 390.)));
    assert_eq!(columns(&mut host), 4);
}
