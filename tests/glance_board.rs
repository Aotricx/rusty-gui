//! A person arranges cards on a board: by mouse, finger, keys and screen reader.
#[path = "common/finger.rs"]
mod finger;
use finger::Finger;
use rusty_gui::{
    AccessAction, LivePoliteness,
    platform::{headless::HeadlessHost, portable::TouchFeel},
    prelude::*,
};
use std::{cell::RefCell, rc::Rc};

type Host = HeadlessHost<Rc<RefCell<GlanceBoard>>>;

fn cards() -> [BoardCard; 5] {
    use GlanceSize::{Large, Small};
    let water = WaterDay::new(2000.);
    [
        BoardCard::new("water", "Water", water).with_size(Small),
        BoardCard::new("speed", "Speed", SpeedTrip::new(120.)).with_size(Small),
        BoardCard::new("compass", "Compass", CompassCard::new(312.)),
        BoardCard::new("lamp", "Lamp", RoomLight::new("Desk", 70.)).with_size(Large),
        BoardCard::new("heat", "Heating", Thermostat::new("Hall", 21.)).put_away(),
    ]
}
fn host(width: u32, compact: bool, editing: bool) -> Host {
    let mut board = GlanceBoard::new(cards());
    board.set_editing(editing);
    let theme = Theme::default_light();
    let mut h = HeadlessHost::new(shared(board), theme, width, 900, 1., compact)
        .with_padding(Insets::all(0.));
    h.layout();
    h
}
fn look(board: &GlanceBoard) -> String {
    let places = board.arrangement();
    let texts: Vec<_> = places.iter().map(ToString::to_string).collect();
    texts.join(", ")
}
fn now(h: &Host) -> String {
    look(&h.widget.borrow())
}
fn rect(h: &Host, key: &str) -> Rect {
    h.widget.borrow().card_rect(key).expect(key)
}
fn mouse(pos: Point, down: bool) -> Event {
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
}
fn pull(h: &mut Host, from: Point, to: Point) {
    h.dispatch(&Event::PointerMove(from));
    h.dispatch(&mouse(from, true));
    h.dispatch(&Event::PointerMove(Point::new(from.x + 6., from.y)));
    h.dispatch(&Event::PointerMove(to));
    h.layout();
}
fn corner(r: Rect) -> Point {
    Point::new(r.right() - 10., r.bottom() - 10.)
}
fn settle(h: &mut Host) {
    for _ in 0..60 {
        h.step_tick(16.);
        h.layout();
    }
}
const START: &str = "small water, small speed, medium compass, large lamp";

#[test]
fn a_board_passes_the_audit_on_every_width_and_when_it_is_empty() {
    for (dark, compact) in [(true, false), (true, true), (false, false), (false, true)] {
        for width in [320, 390, 700, 1100] {
            for editing in [false, true] {
                for full in [false, true] {
                    let mut board = GlanceBoard::new(cards());
                    if !full {
                        board.arrange(&[]);
                    }
                    board.set_editing(editing);
                    let theme = if dark {
                        Theme::default_dark()
                    } else {
                        Theme::default_light()
                    };
                    let mut h = HeadlessHost::new(board, theme, width, 1400, 1., compact)
                        .with_padding(Insets::all(8.));
                    let found = h.audit();
                    assert!(found.is_empty(), "{width} {editing} {full}: {found:#?}");
                    if width == 390 {
                        h.render();
                    }
                }
            }
        }
    }
}

#[test]
fn a_card_is_pulled_to_another_place_and_the_others_make_room() {
    let mut h = host(390, false, true);
    assert_eq!(now(&h), START);
    let (from, to) = (rect(&h, "water").center(), rect(&h, "speed").center());
    pull(&mut h, from, to);
    assert_eq!(
        h.widget.borrow_mut().take_change(),
        None,
        "not before it is let go"
    );
    h.dispatch(&mouse(to, false));
    let moved = "small speed, small water, medium compass, large lamp";
    assert_eq!(now(&h), moved);
    let change = h.widget.borrow_mut().take_change();
    assert_eq!(change, Some(BoardChange::Moved("water".into())));
    settle(&mut h);
    assert!(!h.is_tick_armed(), "it comes to rest");

    // The large card goes to the top, and back again with one step.
    let from = rect(&h, "lamp").center();
    let top = Point::new(from.x, from.y - rect(&h, "lamp").y);
    pull(&mut h, from, top);
    h.dispatch(&mouse(top, false));
    assert!(now(&h).starts_with("large lamp"));
    assert!(h.widget.borrow_mut().undo());
    assert_eq!(now(&h), moved);
    assert!(h.widget.borrow_mut().redo());
    assert!(now(&h).starts_with("large lamp"));

    // Escape, or a window that loses the keyboard, puts a pulled card back.
    let before = now(&h);
    let from = rect(&h, "water").center();
    pull(&mut h, from, Point::new(20., 20.));
    h.dispatch(&Event::FocusLost);
    assert_eq!(now(&h), before);
}

#[test]
fn the_corner_gives_a_card_three_sizes() {
    let mut h = host(390, false, true);
    let r = rect(&h, "water");
    let (from, wide) = (corner(r), Point::new(380., r.bottom()));
    pull(&mut h, from, wide);
    assert!(now(&h).contains("medium water"), "it shows at once");
    pull_on(&mut h, Point::new(380., 340.));
    h.dispatch(&mouse(Point::new(380., 340.), false));
    assert!(now(&h).starts_with("large water"), "{}", now(&h));
    let change = h.widget.borrow_mut().take_change();
    let large = BoardChange::Resized("water".into(), GlanceSize::Large);
    assert_eq!(change, Some(large));
    assert_eq!(h.widget.borrow_mut().take_change(), None, "one step");
    // A press without a pull takes the next size, which is small again.
    let at = corner(rect(&h, "water"));
    h.dispatch(&mouse(at, true));
    h.dispatch(&mouse(at, false));
    h.layout();
    assert!(now(&h).starts_with("small water"));
    let mut board = h.widget.borrow_mut();
    assert!(board.undo() && board.undo());
    assert_eq!(look(&board), START);
}
fn pull_on(h: &mut Host, to: Point) {
    h.dispatch(&Event::PointerMove(to));
    h.layout();
}

#[test]
fn a_card_goes_away_comes_back_and_keeps_its_values() {
    let mut h = host(390, true, true);
    h.click_on("Remove Water").unwrap();
    assert_eq!(now(&h), "small speed, medium compass, large lamp");
    let change = h.widget.borrow_mut().take_change();
    assert_eq!(change, Some(BoardChange::Removed("water".into())));
    let mut board = h.widget.borrow_mut();
    let away: Vec<_> = board.away().map(|c| c.1.to_owned()).collect();
    assert_eq!(away, ["Water", "Heating"]);
    assert!(board.undo());
    assert_eq!(look(&board), START);
    assert!(board.add("heat") && !board.add("heat") && !board.add("nothing"));
    assert!(look(&board).ends_with("medium heat"));
}

#[test]
fn an_arrangement_is_kept_as_text_and_survives_other_cards() {
    let text = "large heat\nsmall water\nmedium gone\nsmall water\nnonsense";
    let saved: Vec<_> = text.lines().filter_map(|l| l.parse().ok()).collect();
    assert_eq!(saved.len(), 4);
    let board = GlanceBoard::new(cards()).with_arrangement(&saved);
    assert_eq!(look(&board), "large heat, small water");
    assert!(!board.can_undo());
    assert_eq!(board.away().count(), 3);
}

#[test]
fn the_keyboard_arranges_without_a_mouse() {
    let mut h = host(390, false, true);
    h.press_key(Key::Tab);
    let say = |h: &mut Host| {
        h.layout();
        let tree = h.accessibility_tree();
        let news = tree.iter().find(|n| n.live == LivePoliteness::Assertive);
        news.map(|n| n.label.clone()).unwrap_or_default()
    };
    h.press_key(Key::Character(' '));
    assert_eq!(say(&mut h), "Water is lifted");
    h.press_key(Key::ArrowDown);
    // The compass fills the second row.
    assert_eq!(say(&mut h), "Water: row 3, column 1");
    h.press_key(Key::Escape);
    assert_eq!(now(&h), START);
    assert!(h.widget.borrow().is_editing(), "the first Escape puts back");

    h.press_key(Key::Character(' '));
    h.press_key(Key::ArrowRight);
    h.press_key(Key::Enter);
    assert!(now(&h).starts_with("small speed, small water"));
    h.press_key(Key::Character('+'));
    assert!(now(&h).contains("medium water"));
    h.press_key(Key::Character('-'));
    h.press_key(Key::Delete);
    assert!(!now(&h).contains("water"));
    assert_eq!(say(&mut h), "Water is off the board");
    let z = Event::KeyDown {
        key: Key::Character('z'),
        modifiers: Modifiers {
            meta: cfg!(target_os = "macos"),
            ctrl: !cfg!(target_os = "macos"),
            ..Modifiers::default()
        },
        keypad: false,
    };
    for _ in 0..4 {
        assert!(h.dispatch(&z).handled);
    }
    assert_eq!(now(&h), START);
    h.press_key(Key::Escape);
    assert!(!h.widget.borrow().is_editing());
}

#[test]
fn a_screen_reader_moves_resizes_and_removes() {
    let mut h = host(390, false, true);
    let mut act = |name: &str, action| {
        let tree = h.accessibility_tree();
        let id = tree.find_by_name(name).expect(name).id;
        assert!(h.perform_accessibility_action(id, &action).handled);
        h.layout();
        now(&h)
    };
    assert!(act("Water", AccessAction::Increment).starts_with("small speed, small water"));
    assert!(act("Size of Water", AccessAction::Increment).contains("medium water"));
    assert!(!act("Remove Water", AccessAction::Press).contains("water"));
}

#[test]
fn cards_work_as_always_until_they_are_arranged() {
    let mut h = host(390, false, false);
    let tree = h.accessibility_tree();
    assert!(tree.find_by_name("Remove Water").is_none());
    let from = rect(&h, "speed").center();
    pull(&mut h, from, Point::new(20., 500.));
    h.dispatch(&mouse(Point::new(20., 500.), false));
    assert_eq!(now(&h), START);
    let light = |h: &mut Host| h.accessibility_tree().iter().count();
    assert!(light(&mut h) > 5, "the controls of the cards are there");
}

/// The board under a line of text, in a page with more room below.
fn page() -> (Rc<RefCell<GlanceBoard>>, Finger<impl Widget>) {
    let board = shared(GlanceBoard::new(cards()));
    board.borrow_mut().add("heat");
    while board.borrow_mut().take_change().is_some() {}
    let fill = |h| Sizing::new(Length::Fill, h);
    let page = Column::new()
        .push_sized(Text::new("Home"), Sizing::shrink())
        .push_sized(board.clone(), fill(Length::Shrink));
    (board, Finger::new(Scrollable::new(page), TouchFeel::Ios))
}

#[test]
fn a_finger_that_holds_a_card_begins_to_arrange_and_the_page_scrolls_along() {
    let (board, mut f) = page();
    let at = |key: &str| board.borrow().card_rect(key).expect(key);
    // A swipe scrolls the page and changes nothing.
    let top = at("speed").y;
    f.down(at("compass").center().x, at("compass").center().y);
    f.pull(0., -80.);
    f.settle();
    assert!(at("speed").y < top - 40.);
    assert!(!board.borrow().is_editing());
    f.down(200., 300.);
    f.pull(0., 300.);
    f.settle();

    let r = at("speed");
    f.down(r.center().x, r.y + 14.);
    f.wait(40);
    assert!(board.borrow().is_editing());
    // To the lower edge, where the page goes on until the last card is there.
    f.drag(0., 590. - f.at.1, 20);
    f.wait(200);
    f.up();
    f.settle();
    let arranged = look(&board.borrow());
    assert!(arranged.ends_with("small speed"), "{arranged}");
    assert!(at("speed").bottom() <= 601., "one sees where it went");

    // While arranging, a swipe still scrolls and the corner pulls at once.
    let before = at("speed").y;
    f.down(100., 200.);
    f.pull(0., 120.);
    f.settle();
    assert!(at("speed").y > before + 60.);
    f.down(100., 400.);
    f.pull(0., -300.);
    f.settle();
    let r = at("speed");
    f.down(r.right() - 12., r.bottom() - 12.);
    f.drag(200., 0., 12);
    f.wait(8);
    f.up();
    assert!(look(&board.borrow()).ends_with("medium speed"));
}

#[test]
fn a_card_that_is_put_away_stands_below_and_comes_in_by_press_pull_and_key() {
    let mut h = host(390, false, false);
    let tree = h.accessibility_tree();
    assert!(
        tree.find_by_name("Add Heating").is_none(),
        "only to arrange"
    );
    h.widget.borrow_mut().set_editing(true);
    h.layout();
    h.click_on("Add Heating").unwrap();
    assert!(now(&h).ends_with("large lamp, medium heat"));
    let change = h.widget.borrow_mut().take_change();
    assert_eq!(change, Some(BoardChange::Added("heat".into())));
    settle(&mut h);
    assert!(!h.is_tick_armed());

    // One that goes away stands below at once, and a pull puts it where one wants it.
    h.click_on("Remove Water").unwrap();
    let tree = h.accessibility_tree();
    let shelf = tree.find_by_name("Add Water").expect("on the shelf").bounds;
    let lowest = rect(&h, "heat").bottom();
    assert!(shelf.y > lowest);
    let first = rect(&h, "speed");
    let hold = Point::new(shelf.x + 40., shelf.y + 40.);
    let to = Point::new(first.x + 40., first.y + 40.);
    pull(&mut h, hold, to);
    assert!(
        now(&h).starts_with("small water, small speed"),
        "{}",
        now(&h)
    );
    // Escape puts it back to where it was.
    h.press_key(Key::Escape);
    assert!(h.widget.borrow().is_editing());
    h.dispatch(&mouse(to, false));
    assert!(!now(&h).contains("water"));
    h.layout();
    pull(&mut h, hold, to);
    h.dispatch(&mouse(to, false));
    assert!(
        now(&h).starts_with("small water, small speed"),
        "{}",
        now(&h)
    );
    assert!(h.widget.borrow_mut().undo());
    assert!(!now(&h).contains("water"));

    // The arrow keys go on from the last card to the shelf.
    h.press_key(Key::End);
    h.press_key(Key::Enter);
    assert!(now(&h).ends_with("small water"));
    let mut board = GlanceBoard::new(cards()).with_shelf(false);
    board.set_editing(true);
    let theme = Theme::default_light();
    let mut h = HeadlessHost::new(board, theme, 390, 900, 1., false);
    assert!(h.accessibility_tree().find_by_name("Add Heating").is_none());
}

#[test]
fn the_page_follows_the_keyboard_to_a_card_below() {
    let board = shared(GlanceBoard::new(cards()));
    board.borrow_mut().set_editing(true);
    let shrink = Sizing::new(Length::Fill, Length::Shrink);
    let page = Column::new().push_sized(board.clone(), shrink);
    let theme = Theme::default_light();
    let mut h = HeadlessHost::new(Scrollable::new(page), theme, 390, 500, 1., false);
    h.press_key(Key::Tab);
    h.press_key(Key::End);
    for _ in 0..60 {
        h.step_tick(16.);
    }
    let tree = h.accessibility_tree();
    let last = tree
        .find_by_name("Add Heating")
        .expect("on the shelf")
        .bounds;
    assert!(last.bottom() <= 500. && last.y >= 0., "{last:?}");
}

#[test]
fn a_finger_brings_a_card_in_and_a_swipe_over_it_only_scrolls() {
    let (board, mut f) = page();
    board.borrow_mut().remove("heat");
    board.borrow_mut().remove("water");
    board.borrow_mut().set_editing(true);
    f.settle();
    let top = |key: &str| board.borrow().card_rect(key).expect(key).y;
    // To the end of the page, where the shelf is, and twice over it.
    for _ in 0..3 {
        let before = top("lamp");
        f.down(100., 560.);
        f.pull(0., -260.);
        f.settle();
        assert!(top("lamp") <= before);
    }
    assert_eq!(board.borrow().away().count(), 2, "nothing came in");
    let shelf = |key: &str| {
        let board = board.borrow();
        let last = board.card_rect("lamp").expect("lamp");
        let small = board.card_rect("speed").expect("speed").width;
        // Water comes first on the shelf, the heating beside it.
        let x = if key == "water" { 0. } else { small + 12. };
        Point::new(last.x + x + 60., last.bottom() + 120.)
    };
    let at = shelf("heat");
    f.down(at.x, at.y);
    f.up();
    f.settle();
    assert!(look(&board.borrow()).ends_with("medium heat"));
}
