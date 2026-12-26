//! What lights up, opens or waits under the pointer ends when the pointer leaves the window.
//! Every host says so with a move to a place outside.
use rusty_gui::platform::headless::HeadlessHost;
use rusty_gui::widgets::{
    fields::{CommandDial, DialItem},
    figures::{ActivityCalendar, BarChart},
    tooltip::Tooltip,
};
use rusty_gui::*;

const SIZE: (u32, u32) = (480, 360);
const OUTSIDE: Event = Event::PointerMove(Point { x: -1., y: -1. });

/// Draws the frames a window would draw. Returns whether one of them had something new.
fn settle<W: Widget>(host: &mut HeadlessHost<W>) -> bool {
    let mut repaint = false;
    for _ in 0..100 {
        host.layout();
        match host.step_tick(16.) {
            Some(response) => repaint |= response.needs_repaint,
            None => break,
        }
    }
    repaint
}

fn files() -> FileCollection {
    let file = |i| FileItem {
        name: format!("Report {i}.pdf"),
        folder: false,
        detail: "423 KB".into(),
        modified: "Mar 21, 2026".into(),
        thumbnail: None,
    };
    FileCollection::new((0..12).map(file).collect())
}

fn dial() -> CommandDial<Card> {
    let items = [
        DialItem::new("copy", "Copy", IconName::Copy),
        DialItem::new("share", "Share", IconName::ExternalLink),
        DialItem::new("info", "Info", IconName::Info),
    ];
    let mut dial = CommandDial::new(Card::new().with_title("Photo"), items);
    dial.open_at(Point::new(240., 180.));
    dial
}

fn year() -> ActivityCalendar {
    let end = SimpleDate::new(2026, 3, 21).expect("a date");
    ActivityCalendar::new(end, (0..200).map(|i| i % 7))
}

/// Moves over the whole window. Whatever shows then is gone, in a new frame, after leaving.
fn goes_dark<W: Widget>(name: &str, make: impl Fn() -> W) {
    let mut host = HeadlessHost::new(make(), Theme::default_dark(), SIZE.0, SIZE.1, 1., false);
    settle(&mut host);
    let before = host.render().data;
    let mut lit = 0;
    for y in (4..SIZE.1).step_by(60) {
        for x in (4..SIZE.0).step_by(76) {
            host.dispatch(&Event::PointerMove(Point::new(x as f32, y as f32)));
            settle(&mut host);
            if host.render().data == before {
                continue;
            }
            lit += 1;
            let mut repaint = host.dispatch(&OUTSIDE).needs_repaint;
            repaint |= settle(&mut host);
            assert!(repaint, "{name}: no new frame after {x},{y}");
            assert!(host.render().data == before, "{name} at {x},{y}");
        }
    }
    assert!(lit > 0, "{name}: nothing to light");
}

#[test]
fn what_the_pointer_lit_goes_dark_when_it_leaves_the_window() {
    goes_dark("button", || Button::new("Save"));
    goes_dark("tooltip", || Tooltip::new("Settings"));
    goes_dark("file grid", files);
    goes_dark("command dial", dial);
    goes_dark("chart", year);
    goes_dark("bar chart", || BarChart::new([("May", 4), ("June", 7)]));
}

#[test]
fn a_message_goes_on_counting_down_when_the_pointer_leaves_the_window() {
    let mut stack = ToastStack::new(Button::new("Send"));
    stack.push(Toast::new("Saved").with_lifetime(Some(2000.)));
    let mut host = HeadlessHost::new(stack, Theme::default_dark(), SIZE.0, SIZE.1, 1., false);
    let wait = |host: &mut HeadlessHost<ToastStack<Button>>| {
        for _ in 0..50 {
            host.layout();
            host.step_tick(100.);
        }
    };
    host.layout();
    host.dispatch(&Event::Tick { dt_ms: 400. });
    let root = host.layout();
    let tree = host.accessibility_tree();
    let toast = tree.find_by_name("Saved").expect("message").bounds.center();
    assert!(root.bounds.contains(toast));
    host.dispatch(&Event::PointerMove(toast));
    wait(&mut host);
    assert_eq!(host.widget.len(), 1, "it waits while someone reads it");
    host.dispatch(&OUTSIDE);
    wait(&mut host);
    assert!(host.widget.is_empty());
}
