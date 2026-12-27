//! The example app from the cards for daily life: every place stands right, and what a person
//! does in one card reaches the others.
#[allow(dead_code)]
#[path = "../examples/gallery/day.rs"]
mod day;
#[allow(dead_code)]
#[path = "../examples/gallery/glance.rs"]
mod glance;
mod kit;
#[allow(dead_code)]
#[path = "../examples/gallery/stage.rs"]
mod stage;
use day::GoodDay;
use kit::*;
use rusty_gui::AccessAction;

const PHONE: (u32, u32) = (390, 844);
const DESK: (u32, u32) = (1160, 844);

/// The words of the first control that begin like this.
fn words(h: &mut Host<GoodDay>, start: &str) -> String {
    let tree = h.accessibility_tree();
    let node = tree.iter().find(|n| n.label.starts_with(start));
    node.unwrap_or_else(|| panic!("no {start}")).label.clone()
}
fn act(h: &mut Host<GoodDay>, start: &str, action: AccessAction) {
    let tree = h.accessibility_tree();
    let node = tree.iter().find(|n| n.label.starts_with(start));
    let id = node.unwrap_or_else(|| panic!("no {start}")).id;
    h.perform_accessibility_action(id, &action);
    h.layout();
}
fn shows(h: &mut Host<GoodDay>, title: &str) -> bool {
    h.accessibility_tree().iter().any(|n| n.label == title)
}

#[test]
fn every_place_passes_the_probe_in_every_setting() {
    std::thread::scope(|s| {
        for page in 0..5 {
            s.spawn(move || {
                for (w, h) in [(320, 640), PHONE, (760, 900), DESK] {
                    audit(w, h, || GoodDay::new().at_page(page));
                }
            });
        }
    });
}

#[test]
fn a_set_of_squats_is_felt_in_the_legs() {
    let mut h = host(GoodDay::new().at_page(2), DESK.0, DESK.1);
    let before = words(&mut h, "This week");
    // Two sets are taken back, and done again.
    for set in ["Set 1 of 5", "Set 2 of 5"] {
        act(&mut h, set, AccessAction::Press);
    }
    assert_ne!(before, words(&mut h, "This week"));
    for set in ["Set 1 of 5", "Set 2 of 5"] {
        act(&mut h, set, AccessAction::Press);
    }
    assert_eq!(before, words(&mut h, "This week"));
}

#[test]
fn a_longer_night_is_on_the_first_page_too() {
    for (w, high) in [PHONE, DESK] {
        let mut h = host(GoodDay::new(), w, high);
        let before = words(&mut h, "Weekdays");
        // The small card opens the place where the night can be changed.
        act(&mut h, "Weekdays", AccessAction::Press);
        assert!(shows(&mut h, "Sleep and health"));
        act(&mut h, "Up", AccessAction::Increment);
        act(&mut h, "Today", AccessAction::Press);
        assert!(shows(&mut h, "Good afternoon"));
        assert_ne!(before, words(&mut h, "Weekdays"));
    }
}

#[test]
fn the_shelf_comes_level_and_a_string_comes_in_tune() {
    let mut h = host(GoodDay::new().at_page(3), DESK.0, DESK.1);
    wait(&mut h, 12_000.);
    assert!(
        words(&mut h, "Shelf").ends_with("Level"),
        "{}",
        words(&mut h, "Shelf")
    );
    act(&mut h, "Music", AccessAction::Press);
    act(&mut h, "D3", AccessAction::Press);
    wait(&mut h, 6_000.);
    let said = words(&mut h, "Guitar");
    assert!(said.contains("In tune"), "{said}");
}
