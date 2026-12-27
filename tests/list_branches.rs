//! Rows that open to show others below them.
use rusty_gui::{platform::headless::HeadlessHost, prelude::*};

type Host = HeadlessHost<List>;
fn rows(open: bool) -> Vec<ListRowItem> {
    let mut rows = vec![ListRowItem::new("round", "Morning round (2)").branch(open)];
    if open {
        rows.push(ListRowItem::new("ada", "Ada").at_depth(1));
        rows.push(ListRowItem::new("grace", "Grace").at_depth(1));
    }
    rows.push(ListRowItem::new("plan", "Floor plan"));
    rows
}
fn host(open: bool, theme: Theme, compact: bool) -> Host {
    let list = List::new(rows(open))
        .with_label("Mails")
        .with_multiple(true)
        .with_letter_keys(true);
    let mut host = Host::new(list, theme, 390, 360, 2., compact);
    host.focused = Some(host.widget.id());
    host
}
fn chosen(host: &Host) -> Vec<&str> {
    host.widget.selected_ids()
}
fn tap(host: &mut Host, pos: Point) {
    let (button, modifiers) = (MouseButton::Left, Modifiers::default());
    host.dispatch(&Event::PointerDown {
        pos,
        button,
        modifiers,
    });
    host.dispatch(&Event::PointerUp {
        pos,
        button,
        modifiers,
    });
}
/// Does what an application does with the answer.
fn follow(host: &mut Host) -> Option<bool> {
    let (row, open) = host.widget.take_toggle()?;
    assert_eq!(row, "round");
    host.widget.set_items(rows(open));
    host.layout();
    Some(open)
}

#[test]
fn the_arrow_opens_a_row_without_choosing_it() {
    for compact in [false, true] {
        for theme in [Theme::default_dark(), Theme::default_light()] {
            let mut host = host(false, theme, compact);
            for open in [true, false] {
                let tree = host.accessibility_tree();
                let arrow = tree
                    .iter()
                    .find(|n| n.access_role == AccessRole::Button)
                    .unwrap();
                assert_eq!(arrow.states.expanded, Some(!open));
                let least = if compact { 44. } else { 24. };
                assert!(arrow.bounds.width >= least && arrow.bounds.height >= least);
                let at = arrow.bounds.center();
                tap(&mut host, at);
                assert_eq!(follow(&mut host), Some(open));
                assert!(host.audit().is_empty(), "{:?}", host.audit());
                assert!(chosen(&host).is_empty() && !host.widget.was_activated());
            }
        }
    }
}

#[test]
fn right_and_left_go_into_a_row_and_out_again() {
    let mut host = host(false, Theme::default_dark(), false);
    host.press_key(Key::Home);
    host.press_key(Key::ArrowRight);
    assert_eq!(follow(&mut host), Some(true));
    assert_eq!(chosen(&host), ["round"]);
    host.press_key(Key::ArrowRight);
    assert_eq!(chosen(&host), ["ada"]);
    host.press_key(Key::Character('j'));
    assert_eq!(chosen(&host), ["grace"]);
    host.press_key(Key::Character('k'));
    host.press_key(Key::ArrowDown);
    host.press_key(Key::ArrowLeft);
    assert_eq!(chosen(&host), ["round"]);
    host.press_key(Key::ArrowLeft);
    assert_eq!(follow(&mut host), Some(false));
    assert_eq!(chosen(&host), ["round"]);
}
