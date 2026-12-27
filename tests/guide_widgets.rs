//! Messages, tours, steps, boards and compared pictures, as a person meets them.
mod kit;
use kit::*;
use rusty_gui::accessibility::{AccessibilityChange, AccessibilityTree, diff_trees};
use rusty_gui::{
    AccessAction, CompareSlider, GuidedTour, KanbanBoard, KanbanCard, KanbanColumn, KanbanMove,
    Step, Stepper, Toast, ToastEvent, ToastPlace, ToastStack, Tone, TourEnd, TourStep, prelude::*,
    scene::ImageData,
};
use std::sync::Arc;

fn press<T: Widget>(h: &mut Host<T>, k: Key) {
    h.dispatch(&key(k));
    h.layout();
}
fn tap<T: Widget>(h: &mut Host<T>, name: &str) {
    let to = at(h, name).center();
    click(h, to);
    h.layout();
}
fn has<T: Widget>(h: &mut Host<T>, name: &str) -> bool {
    find(&h.layout(), name).is_some()
}

// ----------------------------------------------------------------- ToastStack

type Window = ToastStack<Button>;
fn window(toasts: impl IntoIterator<Item = Toast>) -> Window {
    let mut stack = ToastStack::new(Button::new("Send"));
    toasts.into_iter().for_each(|t| stack.push(t));
    stack
}
fn three() -> [Toast; 3] {
    [
        Toast::new("First").with_id("1").with_tone(Tone::Success),
        Toast::new("Second")
            .with_id("2")
            .with_text("With a longer text that needs more than one line to be written out.")
            .with_tone(Tone::Danger),
        Toast::new("Third").with_id("3").with_action("Undo"),
    ]
}

#[test]
fn messages_pass_the_probe_in_every_setting() {
    for place in [
        ToastPlace::BottomRight,
        ToastPlace::BottomCenter,
        ToastPlace::TopRight,
        ToastPlace::TopCenter,
    ] {
        audit(520, 420, || {
            let mut stack = window(three()).with_place(place);
            stack.push(Toast::working("w", "Sending"));
            stack
        });
        for (dark, compact) in SETTINGS {
            let mut theme = theme(dark);
            theme.motion.reduced = true;
            let stack = window(three()).with_place(place);
            let mut h = Host::new(stack, theme, 520, 420, 2., compact);
            h.layout();
            h.dispatch(&key(Key::function(8)));
            let found = h.audit();
            assert!(found.is_empty(), "{place:?}: {found:#?}");
            if place == ToastPlace::BottomRight {
                evidence(&mut h, &format!("toasts-open-{dark}-{compact}"));
            }
        }
    }
}

/// They lay over the button that leads back, and over the field somebody was writing in.
#[test]
fn messages_leave_the_bars_of_a_page_alone() {
    for (place, compact) in [
        (ToastPlace::TopCenter, true),
        (ToastPlace::BottomRight, false),
    ] {
        let clear = Insets {
            top: 56.,
            bottom: 90.,
            ..Insets::ZERO
        };
        let stack = window(three()).with_place(place).with_clear(clear);
        let mut h = host(stack, 420, 600);
        h.compact = compact;
        h.layout();
        h.dispatch(&key(Key::function(8)));
        wait(&mut h, 600.);
        let shown = |h: &mut Host<Window>| {
            let page = h.layout();
            let rects = ["First", "Second", "Third"].map(|name| find(&page, name).unwrap().bounds);
            let top = rects.iter().map(|r| r.y).fold(f32::MAX, f32::min);
            (top, rects.iter().map(|r| r.bottom()).fold(0., f32::max))
        };
        let (top, bottom) = shown(&mut h);
        assert!(top >= 56. && bottom <= 510., "{place:?}: {top}..{bottom}");
        h.widget.set_clear(Insets::ZERO);
        wait(&mut h, 600.);
        let (top, bottom) = shown(&mut h);
        assert!(top < 56. || bottom > 510., "{place:?}: {top}..{bottom}");
    }
}

#[test]
fn a_message_goes_after_its_time_and_nothing_ticks_after_it() {
    let mut h = host(window([Toast::new("Saved").with_id("s")]), 520, 420);
    wait(&mut h, 4_000.);
    assert_eq!(h.widget.len(), 1);
    wait(&mut h, 1_600.);
    assert!(h.widget.is_empty() && !has(&mut h, "Saved"));
    assert!(!h.is_tick_armed());
    assert_eq!(h.widget.take_event(), None, "nobody closed it");
}

#[test]
fn a_waiting_message_costs_one_wake_and_not_sixty_a_second() {
    let mut h = host(window([Toast::new("Saved")]), 520, 420);
    wait(&mut h, 600.);
    let next = h.widget.tick_interval_ms();
    assert!(next.is_some_and(|ms| ms > 3_000.), "{next:?}");
    // One without an end needs nothing at all.
    let forever = Toast::new("Saved").with_lifetime(None);
    let mut h = host(window([forever]), 520, 420);
    wait(&mut h, 600.);
    assert!(!h.is_tick_armed());
}

#[test]
fn a_message_that_comes_back_from_behind_others_is_not_read_again() {
    let tree = |h: &mut Host<Window>| AccessibilityTree::from_layout(&h.layout(), None);
    let mut h = host(window(three()), 520, 420);
    h.widget.push(Toast::new("Fourth").with_id("4"));
    wait(&mut h, 600.);
    let before = tree(&mut h);
    h.widget.dismiss("4");
    wait(&mut h, 600.);
    let news = diff_trees(&before, &tree(&mut h));
    assert!(
        !news
            .iter()
            .any(|c| matches!(c, AccessibilityChange::Announcement { .. }))
    );
}

#[test]
fn pointing_at_messages_spreads_them_and_stops_the_time() {
    let mut h = host(window(three()), 520, 420);
    wait(&mut h, 600.);
    let front = at(&mut h, "Third");
    assert!(!has(&mut h, "Undo") || at(&mut h, "First").y < front.y);
    h.dispatch(&Event::PointerMove(front.center()));
    wait(&mut h, 20_000.);
    assert_eq!(h.widget.len(), 3);
    let (first, second) = (at(&mut h, "First"), at(&mut h, "Second"));
    assert!(first.bottom() <= second.y && second.bottom() <= front.y);
    // Between two of them the stack stays open.
    let gap = Point::new(front.center().x, front.y - 3.);
    h.dispatch(&Event::PointerMove(gap));
    wait(&mut h, 600.);
    assert_eq!(at(&mut h, "First"), first);
    h.dispatch(&Event::PointerMove(Point::new(30., 30.)));
    wait(&mut h, 12_000.);
    assert!(h.widget.is_empty());
}

#[test]
fn a_message_is_answered_closed_or_pulled_away() {
    let mut h = host(window(three()), 520, 420);
    wait(&mut h, 600.);
    tap(&mut h, "Undo");
    assert_eq!(h.widget.take_event(), Some(ToastEvent::Action("3".into())));
    wait(&mut h, 600.);
    tap(&mut h, "Close message");
    assert_eq!(h.widget.take_event(), Some(ToastEvent::Closed("2".into())));
    wait(&mut h, 600.);
    let last = at(&mut h, "First").center();
    drag(&mut h, last, Point::new(last.x + 20., last.y));
    wait(&mut h, 600.);
    assert_eq!(h.widget.len(), 1, "a little pull comes back");
    assert_eq!(at(&mut h, "First").center(), last);
    drag(&mut h, last, Point::new(last.x + 120., last.y));
    assert_eq!(h.widget.take_event(), Some(ToastEvent::Closed("1".into())));
    wait(&mut h, 600.);
    assert!(!h.is_tick_armed());
}

#[test]
fn messages_can_be_reached_from_the_keyboard() {
    let mut h = host(window(three()), 520, 420);
    press(&mut h, Key::function(8));
    press(&mut h, Key::ArrowUp);
    press(&mut h, Key::Delete);
    assert_eq!(h.widget.take_event(), Some(ToastEvent::Closed("2".into())));
    press(&mut h, Key::ArrowDown);
    press(&mut h, Key::Enter);
    assert_eq!(h.widget.take_event(), Some(ToastEvent::Action("3".into())));
    press(&mut h, Key::Escape);
    // The keys belong to the window again.
    tab(&mut h);
    press(&mut h, Key::Enter);
    h.dispatch(&key_up(Key::Enter));
    assert!(h.widget.child_mut().was_clicked());
}

#[test]
fn a_long_title_goes_on_in_a_second_line() {
    let high = |title: &str| {
        let toast = Toast::new(title).with_action("Undo");
        let mut h = still(window([toast]), 520, 420);
        let high = at(&mut h, title).height;
        evidence(&mut h, "toast-long-title");
        high
    };
    let long = "Three conversations were moved to the archive";
    assert!(high(long) >= high("Archived") + 16.);
}

#[test]
fn on_a_phone_the_button_goes_below_a_long_message() {
    let place = |title: &str| {
        let mut theme = theme(true);
        theme.motion.reduced = true;
        let toast = Toast::new(title).with_action("Try it again");
        let mut h = Host::new(window([toast]), theme, 320, 420, 2., true);
        h.layout();
        h.dispatch(&nudge());
        let (all, button) = (at(&mut h, title), at(&mut h, "Try it again"));
        assert!(all.contains(button.center()), "{all:?} {button:?}");
        tap(&mut h, "Try it again");
        assert!(matches!(h.widget.take_event(), Some(ToastEvent::Action(_))));
        button.x - all.x
    };
    // One word fits beside the button in every system font.
    assert!(place("Sent") > 80.);
    assert!(place("The photo of the harbor was not sent") < 60.);
}

#[test]
fn a_swipe_to_the_side_closes_a_message_and_a_short_one_does_not() {
    let mut h = host(window([Toast::new("Saved").with_id("s")]), 520, 420);
    wait(&mut h, 600.);
    let place = at(&mut h, "Saved");
    let pos = place.center();
    let mut swipe = |far: f32| {
        for part in 0..4 {
            h.dispatch(&Event::Scroll {
                pos,
                delta_x: -far / 4.,
                delta_y: (part % 2) as f32,
                modifiers: Modifiers::default(),
            });
        }
        let phase = ScrollPhase::Ended;
        h.dispatch(&Event::ScrollPhase { pos, phase });
        let event = h.widget.take_event();
        wait(&mut h, 600.);
        let left = find(&h.layout(), "Saved").map(|n| n.bounds);
        (left, event)
    };
    assert_eq!(swipe(30.), (Some(place), None), "it goes back");
    assert_eq!(swipe(90.), (None, Some(ToastEvent::Closed("s".into()))));
}

#[test]
fn work_turns_into_its_result_in_the_same_place() {
    let mut h = host(window([Toast::working("up", "Sending")]), 520, 420);
    wait(&mut h, 30_000.);
    assert_eq!(h.widget.len(), 1);
    assert!(h.is_tick_armed(), "its sign turns");
    let place = at(&mut h, "Sending");
    h.widget.push(Toast::new("Sent").with_id("up"));
    assert_eq!(h.widget.len(), 1);
    wait(&mut h, 600.);
    assert_eq!(at(&mut h, "Sent"), place);
    wait(&mut h, 6_000.);
    assert!(h.widget.is_empty());
}

#[test]
fn what_lies_below_a_message_is_not_pressed() {
    let mut h = host(window([Toast::new("Saved").with_lifetime(None)]), 520, 100);
    wait(&mut h, 600.);
    let toast = at(&mut h, "Saved");
    click(&mut h, Point::new(toast.x + 60., toast.center().y));
    assert!(!h.widget.child_mut().was_clicked());
    click(&mut h, Point::new(30., 50.));
    assert!(h.widget.child_mut().was_clicked());
}

// ----------------------------------------------------------------- GuidedTour

fn tour() -> GuidedTour<Column> {
    let window = Column::new()
        .with_gap(200.)
        .push(Button::new("Export"))
        .push(Button::new("Share"));
    let mut tour = GuidedTour::new(
        window,
        [
            TourStep::new("Welcome", "Two things to know before you start."),
            TourStep::new("Export", "Saves the page as a file.").at("Export"),
            TourStep::new("Share it", "Sends a link. Try it now.")
                .at("Share")
                .with_open_target(true),
        ],
    );
    tour.start();
    tour
}

#[test]
fn a_tour_passes_the_probe_at_every_stop() {
    for stop in 0..3 {
        for (dark, compact) in SETTINGS {
            let mut theme = theme(dark);
            theme.motion.reduced = true;
            let mut h = Host::new(tour(), theme, 420, 420, 2., compact);
            for _ in 0..stop {
                press(&mut h, Key::Enter);
            }
            let found = h.audit();
            assert!(found.is_empty(), "stop {stop}: {found:#?}");
            evidence(&mut h, &format!("tour-{stop}-{dark}-{compact}"));
        }
    }
}

#[test]
fn a_tour_goes_on_back_and_to_its_end() {
    let mut h = host(tour(), 420, 420);
    tap(&mut h, "Next");
    assert_eq!(h.widget.step(), Some(1));
    press(&mut h, Key::ArrowLeft);
    assert_eq!(h.widget.step(), Some(0));
    press(&mut h, Key::ArrowRight);
    press(&mut h, Key::Enter);
    assert_eq!(h.widget.step(), Some(2));
    tap(&mut h, "Done");
    assert_eq!(h.widget.step(), None);
    assert_eq!(h.widget.take_ended(), Some(TourEnd::Finished));
    wait(&mut h, 600.);
    assert!(!h.is_tick_armed());
    h.widget.start();
    h.layout();
    press(&mut h, Key::Escape);
    assert_eq!(h.widget.take_ended(), Some(TourEnd::Skipped(0)));
}

#[test]
fn a_tour_keeps_the_window_still_and_opens_only_what_it_shows() {
    let mut h = still(tour(), 420, 420);
    let clicked = |h: &mut Host<GuidedTour<Column>>, name: &str| {
        // A press beside it first: the ring of the keyboard goes with any press.
        click(h, Point::new(400., 400.));
        let before = h.render().data;
        let to = at(h, name).center();
        h.dispatch(&down(to));
        let pressed = h.render().data != before;
        h.dispatch(&up(to));
        pressed
    };
    press(&mut h, Key::Enter);
    assert!(!clicked(&mut h, "Share"), "in the dark");
    press(&mut h, Key::Enter);
    assert!(clicked(&mut h, "Share"), "in the light, and open");
}

/// A window with a field and a slider, and a tour that lets the person try them.
fn tried(at: &str) -> Host<GuidedTour<Column>> {
    let window = Column::new()
        .push(SearchField::new().with_placeholder("Search photos"))
        .push(Slider::new(0., 100., 50.).with_label("Size"));
    let step = TourStep::new("Try it", "Go on.")
        .at(at)
        .with_open_target(true);
    let last = TourStep::new("That is all", "Close this.");
    let mut h = still(GuidedTour::new(window, [step, last]), 520, 520);
    h.widget.start();
    h.layout();
    h
}
fn value(h: &mut Host<GuidedTour<Column>>, name: &str) -> String {
    let node = h.layout();
    let node = find(&node, name).and_then(|n| n.semantics.clone());
    format!("{:?}", node.map(|s| s.value))
}

#[test]
fn a_field_in_the_light_can_be_typed_in() {
    for keys in [false, true] {
        let mut h = tried("Search");
        if keys {
            // From Next over Skip, or back from the first button.
            press(&mut h, Key::Tab);
        } else {
            tap(&mut h, "Search");
        }
        h.dispatch(&Event::TextInput("lisbon".into()));
        assert!(value(&mut h, "Search").contains("lisbon"), "{keys}");
        assert_eq!(h.widget.step(), Some(0));
        // Tab goes back to the buttons, where Enter goes on.
        press(&mut h, Key::Tab);
        press(&mut h, Key::Tab);
        press(&mut h, Key::Enter);
        assert_eq!(h.widget.step(), Some(1));
    }
}

#[test]
fn a_handle_can_be_pulled_out_of_the_light_and_let_go() {
    let mut h = tried("Size");
    let from = at(&mut h, "Size").center();
    h.dispatch(&down(from));
    h.dispatch(&Event::PointerMove(Point::new(from.x + 30., from.y + 200.)));
    h.dispatch(&up(Point::new(from.x + 30., from.y + 200.)));
    let moved = value(&mut h, "Size");
    assert!(!moved.contains("50"), "{moved}");
    h.dispatch(&Event::PointerMove(from));
    assert_eq!(value(&mut h, "Size"), moved, "the handle was let go");
}

#[test]
fn a_tour_scrolls_to_what_it_shows() {
    let mut page = Column::new();
    for i in 0..30 {
        page = page.push(Button::new(format!("Row {i}")));
    }
    let steps = [TourStep::new("Far below", "It was not in the window.").at("Row 27")];
    let mut tour = GuidedTour::new(Scrollable::new(page), steps);
    tour.start();
    let mut h = still(tour, 420, 420);
    let row = at(&mut h, "Row 27");
    assert!(row.y >= 24. && row.bottom() <= 396., "{row:?}");
}

// -------------------------------------------------------------------- Stepper

fn steps() -> Stepper {
    Stepper::new(["Cart", "Address", "Payment"].map(Step::new)).with_current(1)
}

#[test]
fn steps_pass_the_probe_in_every_setting() {
    audit(560, 120, steps);
    audit(220, 120, steps);
    audit(360, 300, || {
        let mut steps = Stepper::new([
            Step::new("One").with_text("Text"),
            Step::new("Two").with_text("Text"),
        ])
        .with_vertical(true)
        .with_current(1);
        steps.set_error(0, true);
        steps
    });
}

#[test]
fn steps_go_back_to_what_was_done_and_not_ahead() {
    let mut h = host(steps(), 560, 120);
    tap(&mut h, "Payment, to do");
    assert_eq!(h.widget.take_chosen(), None);
    tap(&mut h, "Cart, done");
    assert_eq!(h.widget.take_chosen(), Some(0));
    // What was reached before stays open.
    tab(&mut h);
    press(&mut h, Key::ArrowRight);
    press(&mut h, Key::ArrowRight);
    press(&mut h, Key::Enter);
    assert_eq!(h.widget.take_chosen(), Some(1));
    let mut h = host(steps().with_free_order(true), 560, 120);
    tap(&mut h, "Payment, to do");
    assert_eq!(h.widget.current(), 2);
}

#[test]
fn many_steps_on_a_phone_do_not_lie_on_each_other() {
    let make = || Stepper::new((1..=14).map(|i| Step::new(format!("Part {i}")))).with_current(6);
    audit(320, 120, make);
    let mut h = Host::new(make(), theme(true), 320, 120, 2., true);
    let steps = h.layout();
    let (a, b) = (at(&mut h, "Part 9, to do"), at(&mut h, "Part 10, to do"));
    h.render();
    // Between two of them the ground shows, at the height of the bars.
    let gap = Point::new((a.right() + b.x) * 0.5, a.y + 14.);
    let ground = h.read_pixel(Point::new(steps.bounds.x + 2., steps.bounds.y + 1.));
    assert_eq!(h.read_pixel(gap), ground);
}

#[test]
fn a_long_text_of_a_step_is_written_out() {
    let text =
        "The server did not know the key. Make a new one in your settings, then add it here.";
    let make = || {
        let step = Step::new("Connect the repository").with_text(text);
        Stepper::new([step, Step::new("First build")]).with_vertical(true)
    };
    audit(280, 300, make);
    let mut h = still(make(), 280, 300);
    let room = |wide| Constraints::loose(Size::new(wide, f32::INFINITY));
    let high = |h: &Host<Stepper>, wide| h.widget.measure(room(wide), &h.context()).height;
    assert!(high(&h, 240.) >= high(&h, 900.) + 28.);
    evidence(&mut h, "steps-long-text");
}

#[test]
fn the_line_of_steps_fills_and_rests() {
    let mut h = host(steps(), 560, 120);
    assert!(!h.is_tick_armed());
    h.widget.advance();
    h.widget.advance();
    assert!(h.widget.is_finished());
    let start = h.render();
    wait(&mut h, 40.);
    assert!(h.is_tick_armed());
    wait(&mut h, 900.);
    assert!(!h.is_tick_armed());
    assert!(h.render().data != start.data);
}

// ---------------------------------------------------------------- KanbanBoard

fn board() -> KanbanBoard {
    let card = |id: &str| KanbanCard::new(id, format!("Card {id}"));
    KanbanBoard::new([
        KanbanColumn::new("todo", "To do").with_cards([
            card("a").with_tag("Text", 1).with_note("Fri"),
            card("b").with_text("A few words more about it, long enough for a second line."),
            card("c"),
        ]),
        KanbanColumn::new("doing", "Doing")
            .with_limit(1)
            .with_cards([card("d"), card("e")]),
        KanbanColumn::new("done", "Done"),
    ])
}
fn ids(h: &Host<KanbanBoard>, column: &str) -> String {
    h.widget.cards(column).map(|c| c.id.as_str()).collect()
}

#[test]
fn a_board_passes_the_probe_in_every_setting() {
    audit(760, 420, board);
    audit(390, 260, board);
}

#[test]
fn a_card_is_pulled_to_another_column() {
    let mut h = host(board(), 760, 420);
    let (from, to) = (at(&mut h, "Card a").center(), at(&mut h, "Card e").center());
    h.dispatch(&Event::PointerMove(from));
    h.dispatch(&down(from));
    h.dispatch(&Event::PointerMove(Point::new(from.x + 30., from.y)));
    h.dispatch(&Event::PointerMove(Point::new(to.x, to.y - 4.)));
    wait(&mut h, 400.);
    evidence(&mut h, "board-drag");
    assert_eq!(h.widget.take_move(), None, "not before it is let go");
    h.dispatch(&up(Point::new(to.x, to.y - 4.)));
    let moved = h.widget.take_move();
    let is = KanbanMove {
        card: "a".into(),
        from: "todo".into(),
        to: "doing".into(),
        index: 1,
    };
    assert_eq!(moved, Some(is));
    assert_eq!(
        (ids(&h, "todo"), ids(&h, "doing")),
        ("bc".into(), "dae".into())
    );
    wait(&mut h, 900.);
    assert!(!h.is_tick_armed());
    assert_eq!(h.widget.take_opened(), None, "a pull is no press");
    // Into the empty column.
    let to = at(&mut h, "Done, 0 cards");
    let from = at(&mut h, "Card b").center();
    drag(&mut h, from, Point::new(to.center().x, to.y + 80.));
    assert_eq!(ids(&h, "done"), "b");
}

#[test]
fn a_card_held_by_a_finger_lands_also_inside_a_page_that_scrolls() {
    let board = shared(board());
    let page = Column::new()
        .push_sized(Text::new("Plan"), Sizing::shrink())
        .push_sized(
            board.clone(),
            Sizing::new(Length::Fill, Length::Fixed(380.)),
        );
    let mut h = host(Scrollable::new(page), 760, 460);
    let (from, to) = (at(&mut h, "Card a").center(), at(&mut h, "Card e").center());
    assert!(h.dispatch(&Event::LongPress { pos: from }).handled);
    h.dispatch(&Event::PointerMove(Point::new(from.x + 30., from.y)));
    // On its way the finger also leaves the page for a moment.
    h.dispatch(&Event::PointerMove(Point::new(to.x, 470.)));
    h.dispatch(&Event::PointerMove(Point::new(to.x, to.y - 4.)));
    h.dispatch(&up(Point::new(to.x, to.y - 4.)));
    h.dispatch(&Event::PointerMove(Point::new(-1., -1.)));
    let moved = board.borrow_mut().take_move();
    assert_eq!(
        moved.map(|m| (m.card, m.to)),
        Some(("a".into(), "doing".into()))
    );
    // Nothing holds on to the board after that.
    let other = at(&mut h, "Card b").center();
    click(&mut h, other);
    assert_eq!(board.borrow_mut().take_opened().as_deref(), Some("b"));
}

#[test]
fn a_long_note_leaves_room_for_the_first_tag() {
    let picture = |color| {
        let card = KanbanCard::new("a", "Harbor").with_note("waits for an answer from Lisbon");
        let card = card.with_tag("Design", color).with_tag("Text", 2);
        let board = KanbanBoard::new([KanbanColumn::new("a", "To do").with_cards([card])]);
        still(board, 260, 200).render().data
    };
    assert_ne!(picture(1), picture(3), "the dot of the tag is there");
}

#[test]
fn a_press_opens_a_card() {
    let mut h = host(board(), 760, 420);
    tap(&mut h, "Card d");
    assert_eq!(h.widget.take_opened().as_deref(), Some("d"));
    assert_eq!(h.widget.take_move(), None);
}

#[test]
fn a_card_moves_by_keyboard_alone_and_escape_puts_it_back() {
    let mut h = host(board(), 760, 420);
    tab(&mut h);
    press(&mut h, Key::ArrowDown);
    press(&mut h, Key::Character(' '));
    press(&mut h, Key::ArrowRight);
    press(&mut h, Key::ArrowRight);
    assert_eq!(ids(&h, "done"), "b");
    assert!(has(&mut h, "Card b goes to Done, 1 of 1"));
    press(&mut h, Key::Escape);
    assert_eq!(
        (ids(&h, "todo"), ids(&h, "done")),
        ("abc".into(), "".into())
    );
    assert_eq!(h.widget.take_move(), None);
    press(&mut h, Key::Character(' '));
    press(&mut h, Key::ArrowUp);
    press(&mut h, Key::Character(' '));
    assert_eq!(ids(&h, "todo"), "bac");
    assert_eq!(h.widget.take_move().map(|m| m.index), Some(0));
}

#[test]
fn a_held_finger_lifts_a_card_and_a_quick_one_scrolls() {
    let mut h = Host::new(board(), theme(true), 390, 260, 2., true);
    let from = at(&mut h, "Card a").center();
    let swipe = Event::Scroll {
        pos: from,
        delta_x: 180.,
        delta_y: 0.,
        modifiers: Modifiers::default(),
    };
    h.dispatch(&swipe);
    assert!(at(&mut h, "Doing, 2 cards").x < 200.);
    assert_eq!(ids(&h, "todo"), "abc");
    let from = at(&mut h, "Card d").center();
    h.dispatch(&Event::LongPress { pos: from });
    h.dispatch(&Event::PointerMove(Point::new(from.x, from.y + 60.)));
    h.dispatch(&up(Point::new(from.x, from.y + 60.)));
    assert_eq!(ids(&h, "doing"), "ed");
}

#[test]
fn an_app_can_put_a_card_back_where_it_was() {
    let mut h = host(board(), 760, 420);
    let card = h.widget.remove_card("b");
    assert!(card.is_some_and(|card| h.widget.insert_card("todo", 1, card)));
    assert_eq!(ids(&h, "todo"), "abc");
}

#[test]
fn a_card_that_goes_while_it_is_pulled_does_no_harm() {
    let mut h = host(board(), 760, 420);
    let from = at(&mut h, "Card a").center();
    h.dispatch(&down(from));
    h.dispatch(&Event::PointerMove(Point::new(from.x + 300., from.y)));
    assert!(h.widget.remove_card("a").is_some());
    h.layout();
    h.dispatch(&up(from));
    h.render();
    assert_eq!(
        (ids(&h, "todo"), ids(&h, "doing")),
        ("bc".into(), "de".into())
    );
    assert!(h.audit().is_empty());
}

// -------------------------------------------------------------- CompareSlider

fn compare() -> CompareSlider {
    let plain = |tone: u8| {
        let data = [tone, tone, tone, 255].repeat(400 * 200);
        match ImageData::new(400, 200, data) {
            Some(data) => Arc::new(data),
            None => panic!("no picture"),
        }
    };
    CompareSlider::new(plain(40), plain(220)).with_labels("Raw", "Edited")
}

#[test]
fn compared_pictures_pass_the_probe_in_every_setting() {
    audit(448, 260, compare);
    audit(200, 260, compare);
}

#[test]
fn the_line_between_two_pictures_follows_hand_keys_and_reader() {
    let mut h = host(compare(), 448, 260);
    let r = h.layout().bounds;
    let on = |x: f32| Point::new(r.x + r.width * x, r.center().y);
    drag(&mut h, on(0.5), on(0.8));
    assert!((h.widget.position() - 0.8).abs() < 0.01);
    click(&mut h, on(0.2));
    wait(&mut h, 900.);
    assert!(!h.is_tick_armed());
    assert!((h.widget.position() - 0.2).abs() < 0.01);
    press(&mut h, Key::ArrowRight);
    assert!((h.widget.position() - 0.25).abs() < 0.01);
    press(&mut h, Key::End);
    assert_eq!(h.widget.position(), 1.);
    let id = h.widget.id();
    h.perform_accessibility_action(id, &AccessAction::SetValueNumber(40.));
    assert!((h.widget.position() - 0.4).abs() < 0.01);
}
