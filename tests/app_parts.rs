//! The parts whole apps are made of, and a small booking app made from nothing else.
mod kit;
#[allow(dead_code)]
#[path = "../examples/gallery/parts.rs"]
mod parts;
#[allow(dead_code)]
#[path = "../examples/gallery/stage.rs"]
mod stage;
use kit::*;
use parts::{SAMPLES, Screen, booking::Booking, days, today};
use rusty_gui::{
    AccessAction, LayoutNode,
    locale::{self, Formats},
    prelude::*,
    scene::ImageData,
};
use std::{sync::Arc, time::Duration};

fn starts<'a>(n: &'a LayoutNode, name: &str) -> Option<&'a LayoutNode> {
    let said = n.semantics.as_ref().and_then(|s| s.name.as_deref());
    if said.unwrap_or(&n.label).starts_with(name) {
        return Some(n);
    }
    n.children.iter().find_map(|c| starts(c, name))
}
fn has<T: Widget>(h: &mut Host<T>, name: &str) -> bool {
    starts(&h.layout(), name).is_some()
}
/// The middle of what a name begins with.
fn on<T: Widget>(h: &mut Host<T>, name: &str) -> Point {
    let root = h.layout();
    let Some(node) = find(&root, name).or_else(|| starts(&root, name)) else {
        panic!("nothing is called {name}")
    };
    node.bounds.center()
}
fn tap<T: Widget>(h: &mut Host<T>, name: &str) {
    let at = on(h, name);
    click(h, at);
    h.layout();
}
fn press<T: Widget>(h: &mut Host<T>, k: Key) {
    h.dispatch(&key(k));
    h.layout();
}
fn say<T: Widget>(h: &mut Host<T>, text: &str) {
    h.dispatch(&Event::TextInput(text.into()));
    h.layout();
}
/// A finger that goes along these points.
fn finger<T: Widget>(h: &mut Host<T>, way: &[Point]) {
    let touch = |phase, pos| Event::Touch { id: 1, phase, pos };
    h.dispatch(&touch(TouchPhase::Started, way[0]));
    wait(h, 16.);
    for pos in way {
        h.dispatch(&touch(TouchPhase::Moved, *pos));
        wait(h, 16.);
    }
    h.dispatch(&touch(TouchPhase::Ended, way[way.len() - 1]));
    wait(h, 16.);
}
fn way(from: Point, x: f32, y: f32) -> Vec<Point> {
    let step = |i: i32| {
        let k = i as f32 / 8.;
        Point::new(from.x + x * k, from.y + y * k)
    };
    (0..=8).map(step).collect()
}
/// Time passes until nothing moves any more.
fn rests<T: Widget>(h: &mut Host<T>) {
    wait(h, 4000.);
    assert!(!h.widget.wants_tick(), "it still wants frames at rest");
}

#[test]
fn every_part_and_page_passes_the_probe_in_every_setting() {
    std::thread::scope(|s| {
        for samples in SAMPLES.chunks(5) {
            s.spawn(move || {
                for (_, make) in samples {
                    audit(360, 1500, make);
                    audit(900, 1000, make);
                }
            });
        }
    });
}

#[test]
fn parts_come_to_rest_and_want_no_frames() {
    let _here = locale::scoped(Formats::for_tag("en-US"));
    for (name, make) in SAMPLES {
        let mut h = host(make(), 700, 900);
        wait(&mut h, 4000.);
        assert!(!h.widget.wants_tick(), "{name} never rests");
    }
}

// -------------------------------------------------------------------- MapView

fn berlin() -> MapPlace {
    MapPlace::new(52.52, 13.405)
}
fn pinned() -> MapView {
    let at = |lat, lon| MapPlace::new(lat, lon);
    MapView::new(berlin(), 13.).with_pins([
        MapPin::new("a", at(52.52, 13.405), "Mill").with_text("$61"),
        MapPin::new("b", at(52.5203, 13.4054), "Loft").with_text("$72"),
        MapPin::new("c", at(52.51, 13.43), "Pier").with_text("$84"),
    ])
}

#[test]
fn a_map_says_which_pin_was_pressed_and_puts_close_ones_together() {
    let mut h = still(pinned(), 600, 400);
    assert!(!has(&mut h, "Mill"));
    tap(&mut h, "Pier");
    assert_eq!(
        h.widget.take_event(),
        Some(MapEvent::Chosen(Some("c".into())))
    );
    assert_eq!(h.widget.chosen(), Some("c"));
    let zoom = h.widget.zoom();
    tap(&mut h, "2 places close together");
    assert!(h.widget.zoom() > zoom, "it looks closer until they part");
    assert!(has(&mut h, "Mill") && has(&mut h, "Loft"));
    // Two flats in one house never part, so the app hears of them.
    let flat = |id: &str| MapPin::new(id, berlin(), id);
    let mut h = still(pinned().with_pins([flat("one"), flat("two")]), 600, 400);
    tap(&mut h, "2 places close together");
    let both = MapEvent::Together(vec!["one".into(), "two".into()]);
    assert_eq!(h.widget.take_event(), Some(both));
}

#[test]
fn a_pin_that_is_chosen_first_can_be_seen_above_a_pane() {
    let mut map = pinned();
    map.set_chosen(Some("c"));
    let pane = Text::new("Three houses");
    let sheet = PullUpSheet::new(map, pane).with_stops([SheetStop::Part(0.6)]);
    let mut h = still(sheet, 390, 700);
    let pin = at(&mut h, "Pier, $84");
    let edge = at(&mut h, "Pane").y;
    assert!(pin.y > 0. && pin.bottom() < edge, "{pin:?} above {edge}");
}

#[test]
fn a_map_is_moved_by_hand_wheel_keys_and_two_fingers() {
    let mut h = still(pinned(), 600, 400);
    let before = h.widget.center();
    drag(&mut h, Point::new(300., 300.), Point::new(200., 300.));
    assert!(
        h.widget.center().lon > before.lon,
        "the land follows the hand"
    );
    let zoom = h.widget.zoom();
    let wheel = Event::Scroll {
        pos: Point::new(300., 200.),
        delta_x: 0.,
        delta_y: -120.,
        modifiers: Modifiers::default(),
    };
    h.dispatch(&wheel);
    assert!(h.widget.zoom() != zoom);
    tab(&mut h);
    let (here, zoom) = (h.widget.center(), h.widget.zoom());
    press(&mut h, Key::ArrowUp);
    assert!(h.widget.center().lat > here.lat);
    press(&mut h, Key::Character('+'));
    assert!(h.widget.zoom() > zoom);
    let zoom = h.widget.zoom();
    let touch = |id, phase, x| Event::Touch {
        id,
        phase,
        pos: Point::new(x, 200.),
    };
    h.dispatch(&touch(1, TouchPhase::Started, 280.));
    h.dispatch(&touch(2, TouchPhase::Started, 320.));
    h.dispatch(&touch(1, TouchPhase::Moved, 200.));
    h.dispatch(&touch(2, TouchPhase::Moved, 400.));
    h.dispatch(&touch(1, TouchPhase::Ended, 200.));
    h.dispatch(&touch(2, TouchPhase::Ended, 400.));
    assert!(h.widget.zoom() > zoom + 1., "fingers apart look closer");
}

#[test]
fn a_page_scrolls_past_a_map_that_lies_in_it() {
    let page = |map: MapView| {
        let map = Screen(map, 300.);
        let list = Column::new().push(map).push(Screen(Text::new(""), 900.));
        HeadlessTouch::new(Scrollable::new(list))
    };
    let mut h = page(pinned().with_page_scrolling(true));
    let before = on(&mut h.0, "Zoom in").y;
    finger(&mut h.0, &way(Point::new(150., 200.), 0., -120.));
    assert!(on(&mut h.0, "Zoom in").y < before - 60.);
}
/// A window that is touched.
struct HeadlessTouch<T: Widget>(Host<T>);
impl<T: Widget> HeadlessTouch<T> {
    fn new(widget: T) -> Self {
        use rusty_gui::platform::headless::HeadlessHost;
        let mut h = HeadlessHost::new(widget, theme(true), 390, 600, 2., true);
        h.layout();
        Self(h)
    }
}

#[test]
fn a_map_asks_for_the_pictures_it_shows_and_for_missing_ones_again() {
    let mut h = still(MapView::new(berlin(), 10.).with_tiles(19), 300, 300);
    let tiles = h.widget.take_tiles();
    let middle = MapTile {
        zoom: 10,
        x: 550,
        y: 335,
    };
    assert!(tiles.contains(&middle), "{tiles:?}");
    assert!(tiles.len() <= 9, "only what can be seen");
    h.layout();
    assert!(h.widget.take_tiles().is_empty(), "nothing twice");
    let picture = Arc::new(ImageData::from_solid(256, 256, Color::BLACK));
    for tile in &tiles[1..] {
        h.widget.set_tile(*tile, picture.clone());
    }
    h.widget.fail_tile(tiles[0]);
    tap(&mut h, "Try again");
    assert_eq!(h.widget.take_tiles(), [tiles[0]]);
}

#[test]
fn places_that_make_no_sense_do_no_harm() {
    let odd = MapPlace::new(f64::NAN, f64::INFINITY);
    let mut map = MapView::new(odd, f32::NAN).with_pins([MapPin::new("x", odd, "Nowhere")]);
    map.show_all([odd, odd]);
    let mut h = still(map, 300, 300);
    h.render();
    assert!(h.widget.center().lat.is_finite() && h.widget.zoom().is_finite());
    let far = MapPlace::new(48.8566, 2.3522).distance_to(MapPlace::new(51.5074, -0.1278));
    assert!((far - 343_500.).abs() < 1500., "{far}");
}

// ---------------------------------------------------------------- PullUpSheet

fn lifted() -> PullUpSheet {
    let rows = (0..60).fold(Column::new(), |c, i| c.push(Text::new(format!("Row {i}"))));
    PullUpSheet::new(Text::new("Behind"), Scrollable::new(rows)).with_stops([
        SheetStop::Height(120.),
        SheetStop::Part(0.5),
        SheetStop::Full,
    ])
}

#[test]
fn a_pane_is_pulled_up_by_finger_and_its_list_scrolls_when_it_is_open() {
    let mut h = HeadlessTouch::new(lifted()).0;
    let low = at(&mut h, "Pane").y;
    finger(&mut h, &way(Point::new(180., low + 40.), 0., -120.));
    wait(&mut h, 600.);
    assert_eq!(h.widget.stop(), 1);
    assert_eq!(h.widget.take_change(), Some(1));
    let half = at(&mut h, "Pane").y;
    finger(&mut h, &way(Point::new(180., half + 60.), 0., -260.));
    wait(&mut h, 600.);
    assert_eq!(h.widget.stop(), 2);
    let row = at(&mut h, "Row 9").y;
    finger(&mut h, &way(Point::new(180., 300.), 0., 60.));
    wait(&mut h, 600.);
    assert_eq!(h.widget.stop(), 2, "it stays open");
    assert!(at(&mut h, "Row 9").y > row + 40., "the list scrolls");
}

#[test]
fn a_pane_opens_with_the_keyboard_and_lies_beside_on_a_wide_window() {
    let mut h = still(lifted(), 390, 600);
    let grip = {
        let root = h.layout();
        let Some(node) = find(&root, "Height of the pane") else {
            panic!("no grip")
        };
        node.id
    };
    h.perform_accessibility_action(grip, &AccessAction::Focus);
    press(&mut h, Key::ArrowUp);
    assert_eq!(h.widget.stop(), 1);
    press(&mut h, Key::End);
    assert_eq!(h.widget.stop(), 2);
    press(&mut h, Key::Home);
    assert_eq!(h.widget.stop(), 0);
    let mut wide = still(lifted(), 1200, 700);
    wide.layout();
    assert!(wide.widget.is_beside());
    assert_eq!(
        at(&mut wide, "Pane").height,
        at(&mut wide, "PullUpSheet").height
    );
}

// --------------------------------------------------------- Shelf, PictureCard

fn shelf() -> Shelf {
    (0..8).fold(
        Shelf::new("Lamps")
            .with_action("Show all")
            .with_item_width(160.),
        |s, i| s.push(PictureCard::new(format!("Lamp {i}")).with_price("$9", "")),
    )
}

#[test]
fn a_shelf_goes_on_by_button_key_and_finger() {
    let mut h = still(shelf(), 500, 320);
    tap(&mut h, "Show all");
    assert!(h.widget.take_action());
    tap(&mut h, "Show more");
    wait(&mut h, 300.);
    let first = h.widget.first();
    assert!(first >= 2);
    assert_eq!(h.widget.take_change(), Some(first));
    tap(&mut h, "Go back");
    wait(&mut h, 300.);
    assert_eq!(h.widget.first(), 0);
    let mut h = HeadlessTouch::new(shelf()).0;
    finger(&mut h, &way(Point::new(300., 120.), -220., 0.));
    wait(&mut h, 1500.);
    assert!(h.widget.first() >= 1);
}

#[test]
fn a_picture_card_opens_saves_and_turns_its_pictures() {
    let dot = || Arc::new(ImageData::from_solid(4, 3, Color::WHITE));
    let card = PictureCard::new("Pier House")
        .with_pictures([CardPicture::Ready(dot()), CardPicture::Ready(dot())])
        .with_saved(false);
    let mut h = still(card, 300, 400);
    // On the title. The dots lie on the lower end of the picture.
    click(&mut h, Point::new(60., 226.));
    assert!(h.widget.was_opened() && !h.widget.was_opened());
    tap(&mut h, "Save Pier House");
    assert_eq!(h.widget.take_saved(), Some(true));
    assert!(!h.widget.was_opened(), "the heart does not open it");
    finger(&mut h, &way(Point::new(220., 100.), -140., 0.));
    wait(&mut h, 600.);
    assert_eq!(h.widget.page(), 1);
    assert!(!h.widget.was_opened(), "a swipe does not open it");
}

// ----------------------------------------------------------------- SlotPicker

#[test]
fn a_time_is_chosen_with_a_day_and_kept_until_another_is_pressed() {
    let _here = locale::scoped(Formats::for_tag("en-US"));
    let mut h = still(SlotPicker::new(days(today(), 14)), 500, 420);
    assert!(h.widget.selected().is_none());
    tap(&mut h, "Thursday, March 11");
    assert_eq!(h.widget.day(), Some(today().add_days(3)));
    tap(&mut h, "9:00");
    assert_eq!(h.widget.selected(), Some((today().add_days(3), 540)));
    assert!(h.widget.take_change() && !h.widget.take_change());
    tap(&mut h, "Monday, March 8");
    assert_eq!(h.widget.selected(), Some((today().add_days(3), 540)));
    tap(&mut h, "9:00");
    assert!(!h.widget.take_change(), "a taken time cannot be chosen");
}

#[test]
fn days_are_walked_with_keys_beyond_what_can_be_seen() {
    let _here = locale::scoped(Formats::for_tag("en-US"));
    let mut h = still(SlotPicker::new(days(today(), 14)), 300, 460);
    tap(&mut h, "Monday, March 8");
    for _ in 0..8 {
        press(&mut h, Key::ArrowRight);
    }
    assert!(has(&mut h, "Tuesday, March 16"));
    press(&mut h, Key::Enter);
    assert_eq!(h.widget.day(), Some(today().add_days(8)));
}

#[test]
fn a_day_without_times_leads_to_the_next_and_a_late_one_is_asked_for_again() {
    let _here = locale::scoped(Formats::for_tag("en-US"));
    let mut h = still(SlotPicker::new(days(today(), 14)), 700, 420);
    tap(&mut h, "Sunday, March 14");
    tap(&mut h, "Go to ");
    assert_eq!(h.widget.day(), Some(today().add_days(7)));
    let late = today().add_days(9);
    h.widget.set_day(late);
    h.layout();
    assert_eq!(h.widget.take_load(), Some(late));
    assert_eq!(h.widget.take_load(), None);
    h.widget.set_failed(late);
    tap(&mut h, "Try again");
    assert_eq!(h.widget.take_load(), Some(late));
    h.widget.set_slots(late, [TimeSlot::new(8, 15)]);
    tap(&mut h, "8:15");
    assert_eq!(h.widget.selected(), Some((late, 495)));
}

#[test]
fn a_taken_time_can_be_waited_for_when_there_is_a_list() {
    let _here = locale::scoped(Formats::for_tag("en-US"));
    let day = SlotDay::new(
        today(),
        [TimeSlot::new(9, 0).with_full(true), TimeSlot::new(10, 0)],
    );
    let mut h = still(SlotPicker::new([day]).with_waiting_list(), 400, 300);
    tap(&mut h, "9:00");
    assert_eq!(h.widget.take_waiting(), Some((today(), 540, true)));
    tap(&mut h, "9:00");
    assert_eq!(h.widget.take_waiting(), Some((today(), 540, false)));
    assert!(h.widget.selected().is_none());
}

// -------------------------------------------------------------- VariantPicker

#[test]
fn what_is_sold_out_can_be_looked_at_and_offers_what_is_there() {
    let mut h = still(parts::tent(), 500, 520);
    assert!(h.widget.is_available());
    tap(&mut h, "1 person, sold out");
    assert_eq!(h.widget.selected(), [0, 0, 0]);
    assert!(!h.widget.is_available());
    assert!(h.widget.take_change());
    let other = {
        let root = h.layout();
        fn named<'a>(n: &'a LayoutNode, out: &mut Vec<&'a LayoutNode>) {
            let said = n.semantics.as_ref().and_then(|s| s.name.as_deref());
            if said.is_some_and(|s| s.matches(", ").count() == 2) {
                out.push(n);
            }
            n.children.iter().for_each(|c| named(c, out));
        }
        let mut all = Vec::new();
        named(&root, &mut all);
        all.first().map(|n| n.bounds.center())
    };
    let Some(other) = other else {
        panic!("nothing is offered instead")
    };
    click(&mut h, other);
    assert!(h.widget.is_available(), "{}", h.widget.selected_name());
    assert!(!h.widget.selected_name().is_empty());
}

#[test]
fn variants_are_chosen_with_the_arrow_keys() {
    let make = || {
        VariantPicker::new([
            VariantGroup::of("Size", ["S", "M", "L"]),
            VariantGroup::of("Cut", ["Slim", "Wide"]),
        ])
    };
    let mut h = still(make(), 400, 300);
    tap(&mut h, "S");
    press(&mut h, Key::ArrowRight);
    press(&mut h, Key::Enter);
    assert_eq!(h.widget.selected_name(), "M, Slim");
    let mut odd = still(VariantPicker::new([]), 300, 200);
    odd.render();
    odd.widget.set_selected(&[9, 9]);
    assert!(odd.widget.selected().is_empty());
}

// --------------------------------------------------------------------- Basket

#[test]
fn a_basket_counts_adds_up_and_takes_back_what_was_removed() {
    let mut h = still(parts::basket(), 420, 700);
    let total = 18900 + 2 * 3450 + 4 * 1200 + 490 - 1500;
    assert_eq!(h.widget.total(), total);
    tap(&mut h, "One more Camp lantern");
    let change = BasketChange::Count("lantern".into(), 3);
    assert_eq!(h.widget.take_change(), Some(change));
    assert_eq!(h.widget.total(), total + 3450);
    tap(&mut h, "One more Camp lantern");
    tap(&mut h, "Remove Ridge tent for two");
    assert_eq!(h.widget.count(), 8);
    assert!(has(&mut h, "Ridge tent for two removed"));
    evidence(&mut h, "basket-removed");
    while h.widget.take_change().is_some() {}
    tap(&mut h, "Undo");
    let back = BasketChange::Restored("tent".into());
    assert_eq!(h.widget.take_change(), Some(back));
    assert_eq!(h.widget.count(), 9);
    tap(&mut h, "Check out");
    assert!(h.widget.take_checkout());
}

#[test]
fn a_basket_keeps_to_its_most_and_adds_the_same_thing_once() {
    let mut h = still(parts::basket(), 420, 700);
    tap(&mut h, "One more Ridge tent");
    while h.widget.take_change().is_some() {}
    tap(&mut h, "One more Ridge tent");
    assert_eq!(h.widget.take_change(), None, "there are only two");
    h.widget
        .add(BasketItem::new("mug", "Enamel mug", 1200).with_count(2, 24));
    let mugs = h.widget.items().find(|i| i.id() == "mug");
    assert_eq!(mugs.map(BasketItem::count), Some(6));
    h.widget.clear();
    assert!(has(&mut h, "Your basket is empty."));
    tap(&mut h, "Look around");
    assert!(h.widget.take_start());
    assert_eq!(h.widget.count(), 0);
}

#[test]
fn the_total_rolls_and_then_rests() {
    let mut h = host(parts::basket(), 420, 700);
    rests(&mut h);
    tap(&mut h, "One more Camp lantern");
    assert!(h.widget.wants_tick());
    wait(&mut h, 80.);
    evidence(&mut h, "basket-rolls");
    rests(&mut h);
}

// --------------------------------------------------------------- PaymentField

fn typed(number: &str, date: &str, code: &str) -> Host<PaymentField> {
    let mut h = still(PaymentField::new().with_today(today()), 420, 520);
    let at = on(&mut h, "Card number");
    click(&mut h, Point::new(at.x, at.y));
    for text in [number, date, code] {
        for c in text.chars() {
            say(&mut h, &c.to_string());
        }
    }
    h
}

#[test]
fn card_digits_go_on_by_themselves_from_field_to_field() {
    let mut h = typed("4242424242424242", "0429", "123");
    assert!(h.widget.take_complete());
    evidence(&mut h, "payment-back");
    let Some(card) = h.widget.card() else {
        panic!("the card is complete")
    };
    assert_eq!((card.month, card.year), (4, 2029));
    assert_eq!((&*card.number, &*card.code), ("4242424242424242", "123"));
    let said = format!("{card:?} {:?}", h.widget);
    assert!(!said.contains("4242") && !said.contains("123"), "{said}");
    press(&mut h, Key::Enter);
    assert!(h.widget.take_submit());
    h.widget.clear();
    assert!(h.widget.card().is_none());
}

#[test]
fn a_wrong_card_says_what_is_wrong_and_goes_there() {
    for (number, date, code, why) in [
        ("4242424242424241", "0429", "123", "Check the number"),
        ("42424242", "", "", "Some digits are missing"),
        (
            "4242424242424242",
            "0127",
            "123",
            "This card is no longer good",
        ),
        ("4242424242424242", "0429", "1", "The code is on the back"),
    ] {
        let mut h = typed(number, date, code);
        assert!(h.widget.check().is_none(), "{number} {date} {code}");
        let said = h.accessibility_tree();
        let told = said.iter().any(|n| {
            let more = format!("{} {:?} {:?}", n.label, n.description, n.value);
            more.contains(why)
        });
        assert!(told, "{why} is said");
        wait(&mut h, 40.);
        assert!(!h.widget.wants_tick(), "it asks for the keyboard once");
        evidence(&mut h, &format!("payment-{}", why.len()));
    }
}

#[test]
fn a_pasted_number_and_a_long_code_are_understood() {
    // Four digits of a code, in groups of 4, 6 and 5.
    let mut h = still(PaymentField::new().with_today(today()), 420, 520);
    let at = on(&mut h, "Card number");
    click(&mut h, at);
    say(&mut h, " 3782-822463 10005 ");
    say(&mut h, "0429");
    say(&mut h, "1234");
    let Some(card) = h.widget.card() else {
        panic!("the card is complete")
    };
    assert_eq!((&*card.number, &*card.code), ("378282246310005", "1234"));
    let mut h = typed("42424", "", "");
    press(&mut h, Key::Backspace);
    say(&mut h, "424242424242");
    say(&mut h, "0429");
    say(&mut h, "123");
    assert!(h.widget.card().is_some_and(|c| c.number.len() == 16));
    // Back through the code into the date.
    for _ in 0..5 {
        press(&mut h, Key::Backspace);
    }
    say(&mut h, "8");
    say(&mut h, "123");
    assert_eq!(h.widget.card().map(|c| c.year), Some(2028));
}

// --------------------------------------------------------------- SyncedLyrics

fn sung(h: &Host<SyncedLyrics>) -> &str {
    let line = h.widget.current().and_then(|i| h.widget.lines().get(i));
    line.map_or("", LyricLine::text)
}

#[test]
fn lyrics_follow_the_song_and_a_line_takes_it_there() {
    let mut h = still(parts::lyrics(), 420, 460);
    assert_eq!(sung(&h), "over the harbor and home again");
    h.widget.set_position(Duration::from_secs(40));
    wait(&mut h, 600.);
    assert_eq!(sung(&h), "Every wave has a story told");
    let middle = at(&mut h, "Every wave has a story told").center().y;
    assert!((100. ..360.).contains(&middle), "{middle}");
    tap(&mut h, "every shore is a turning page");
    assert_eq!(h.widget.take_seek(), Some(Duration::from_millis(43200)));
}

#[test]
fn whoever_reads_ahead_is_left_alone_until_they_go_back() {
    let mut h = still(parts::lyrics(), 420, 460);
    assert!(!has(&mut h, "Back to the song"));
    h.dispatch(&Event::Scroll {
        pos: Point::new(200., 200.),
        delta_x: 0.,
        delta_y: 160.,
        modifiers: Modifiers::default(),
    });
    wait(&mut h, 300.);
    let before = at(&mut h, "every shore is a turning page").y;
    h.widget.set_position(Duration::from_secs(48));
    wait(&mut h, 600.);
    assert_eq!(at(&mut h, "every shore is a turning page").y, before);
    evidence(&mut h, "lyrics-ahead");
    tap(&mut h, "Back to the song");
    wait(&mut h, 600.);
    assert!(!has(&mut h, "Back to the song"));
}

#[test]
fn a_playing_song_moves_on_by_itself_and_a_stopped_one_rests() {
    let mut h = host(parts::lyrics(), 420, 460);
    h.widget.set_playing(true);
    wait(&mut h, 5000.);
    assert_eq!(sung(&h), "Every wave has a story told");
    h.widget.set_playing(false);
    rests(&mut h);
}

#[test]
fn lyric_files_of_all_kinds_are_read() {
    let file = "\u{feff}[ti:Tide]\r\n[offset:+500]\r\n[00:10.50][00:30]Twice\r\n[00:20.123]Once\r\nno time\r\n[99999999999999:00]far\r\n";
    let lines = LyricLine::from_lrc(file);
    let texts: Vec<_> = lines.iter().map(LyricLine::text).take(3).collect();
    assert_eq!(texts, ["Twice", "Once", "Twice"]);
    assert_eq!(lines[0].at(), Duration::from_secs(10));
    assert!(LyricLine::from_lrc("").is_empty());
}

// ----------------------------------------------------------------- HouseModel

#[test]
fn a_room_lights_up_where_it_is_pressed_and_dims_below() {
    let mut h = still(parts::house(), 520, 460);
    tap(&mut h, "Hall");
    let event = h.widget.take_event();
    assert!(
        matches!(&event, Some(HouseEvent::Light(id, level)) if id == "hall" && *level > 0.),
        "{event:?}"
    );
    assert_eq!(h.widget.room().map(HouseRoom::id), Some("hall"));
    let dim = at(&mut h, "Light in Hall");
    click(&mut h, Point::new(dim.x + dim.width * 0.25, dim.center().y));
    let level = h.widget.room().map_or(0., HouseRoom::light);
    assert!((0.1..0.4).contains(&level), "{level}");
    tap(&mut h, "Hall");
    assert_eq!(h.widget.room().map(HouseRoom::light), Some(0.));
}

#[test]
fn a_house_is_turned_by_hand_keys_and_reader() {
    let mut h = host(parts::house(), 520, 460);
    let from = h.widget.turned();
    let below = at(&mut h, "Light in Living room");
    let low = Point::new(below.x + 60., below.y - 24.);
    drag(&mut h, low, Point::new(low.x + 160., low.y));
    assert!(h.widget.take_event().is_none(), "turning presses no lamp");
    wait(&mut h, 60.);
    evidence(&mut h, "house-turned");
    rests(&mut h);
    assert!((h.widget.turned() - from).abs() > 10.);
    let root = h.layout();
    let own = h.widget.id();
    fn turns(n: &LayoutNode, own: WidgetId) -> Option<WidgetId> {
        let is = n.label == "House" && n.id != own;
        is.then_some(n.id)
            .or_else(|| n.children.iter().find_map(|c| turns(c, own)))
    }
    let Some(view) = turns(&root, own) else {
        panic!("no house")
    };
    h.perform_accessibility_action(view, &AccessAction::SetValueNumber(90.));
    rests(&mut h);
    assert!((h.widget.turned() - 90.).abs() < 1.);
    press(&mut h, Key::ArrowRight);
    rests(&mut h);
    assert!((h.widget.turned() - 90.).abs() > 10.);
}

#[test]
fn another_floor_is_a_press_away() {
    let mut h = host(parts::house(), 520, 460);
    tap(&mut h, "Floor: Upper floor");
    assert_eq!(h.widget.take_event(), Some(HouseEvent::Floor(1)));
    wait(&mut h, 90.);
    evidence(&mut h, "house-floor");
    rests(&mut h);
    assert_eq!(h.widget.floor(), 1);
    assert!(has(&mut h, "Bedroom"));
    // A house without anything in it, and rooms without a size.
    let mut empty = still(HouseModel::new([]), 300, 300);
    empty.render();
    let odd = HouseRoom::new("x", "X", (0., 0., f32::NAN, -1.));
    let mut odd = still(HouseModel::new([HouseFloor::new("0", [odd])]), 300, 300);
    odd.render();
}

// ----------------------------------------------------------------- TearTicket

#[test]
fn a_ticket_tears_only_when_it_is_pulled_all_the_way() {
    let mut h = host(parts::ticket(), 600, 260);
    let stub = at(&mut h, "Tear off the stub");
    let top = Point::new(stub.center().x, stub.y + 20.);
    drag(&mut h, top, Point::new(top.x + 10., top.y + 60.));
    assert!(!h.widget.take_torn());
    rests(&mut h);
    assert_eq!(h.widget.state(), &TicketState::Ready, "it closes again");
    h.dispatch(&down(top));
    for i in 1..=5 {
        h.dispatch(&Event::PointerMove(Point::new(
            top.x + 14.,
            top.y + i as f32 * 20.,
        )));
        h.layout();
    }
    evidence(&mut h, "ticket-half");
    h.dispatch(&Event::PointerMove(Point::new(top.x + 60., top.y + 220.)));
    assert!(h.widget.take_torn(), "it comes off in the hand");
    wait(&mut h, 200.);
    evidence(&mut h, "ticket-falls");
    h.widget
        .set_state(TicketState::Used("Checked at 9:32".into()));
    rests(&mut h);
    evidence(&mut h, "ticket-used");
    assert!(!has(&mut h, "Tear off the stub"));
    assert!(!h.widget.take_torn());
}

#[test]
fn a_ticket_tears_with_enter_and_stops_with_escape() {
    let mut h = host(parts::ticket(), 600, 260);
    press(&mut h, Key::Tab);
    press(&mut h, Key::Enter);
    wait(&mut h, 300.);
    press(&mut h, Key::Escape);
    rests(&mut h);
    assert!(!h.widget.take_torn());
    press(&mut h, Key::Enter);
    wait(&mut h, 1100.);
    assert!(h.widget.take_torn());
}

#[test]
fn a_finger_tears_a_ticket_inside_a_page_that_scrolls() {
    let page = Column::new()
        .push(parts::ticket())
        .push(Screen(Text::new(""), 900.));
    let mut h = HeadlessTouch::new(Scrollable::new(page)).0;
    let stub = at(&mut h, "Tear off the stub");
    let from = Point::new(stub.x + 24., stub.y + 12.);
    finger(&mut h, &way(from, stub.width - 30., 16.));
    wait(&mut h, 900.);
    assert!(!has(&mut h, "Tear off the stub"), "it is torn");
    let old = parts::ticket().with_state(TicketState::Over("Yesterday".into()));
    let mut h = still(old, 600, 260);
    assert!(!has(&mut h, "Tear off the stub"), "nothing to tear");
}

// ------------------------------------------------------------- the whole app

/// From the map to the open door with nothing but presses.
fn books(w: u32, compact: bool) {
    use rusty_gui::platform::headless::HeadlessHost;
    let _here = locale::scoped(Formats::for_tag("en-US"));
    let mut light = theme(false);
    light.motion.reduced = true;
    let app = Screen(Booking::new(), 800.);
    let mut h = HeadlessHost::new(app, light, w, 800, 2., compact);
    h.layout();
    tap(&mut h, "Pier House, Two rooms");
    wait(&mut h, 300.);
    assert!(has(&mut h, "When do you arrive?"));
    tap(&mut h, "11:00");
    tap(&mut h, "Book Mon, Mar 8");
    wait(&mut h, 300.);
    tap(&mut h, "One less Breakfast");
    assert!(has(&mut h, "Pay $108.50"));
    tap(&mut h, "Pay $108.50");
    assert!(has(&mut h, "Pay $108.50"), "no card, no booking");
    // The keyboard is where the first thing is missing.
    wait(&mut h, 40.);
    for text in ["4242424242424242", "0429", "123"] {
        say(&mut h, text);
    }
    tap(&mut h, "Pay $108.50");
    wait(&mut h, 300.);
    assert!(has(&mut h, "See you by the water"));
    let stub = at(&mut h, "Tear off the stub");
    let from = Point::new(stub.x + 30., stub.y + 20.);
    drag(&mut h, from, Point::new(from.x + 400., from.y + 400.));
    wait(&mut h, 300.);
    assert!(!has(&mut h, "Tear off the stub"));
    evidence(&mut h, &format!("booking-done-{w}"));
    tap(&mut h, "Done");
    wait(&mut h, 300.);
    assert!(has(&mut h, "Close to the water"));
}
#[test]
fn a_house_is_booked_on_a_phone() {
    books(390, true);
}
#[test]
fn a_house_is_booked_on_a_desktop() {
    books(900, false);
}
