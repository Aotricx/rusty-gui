//! `ReactionPicker`: marks, counts, keyboard, names and stillness.
mod character_kit;
use character_kit::*;
use rusty_gui::*;

fn all() -> ReactionPicker {
    ReactionPicker::new(Reaction::ALL)
}
fn mine(w: &ReactionPicker, kind: Reaction) -> (u32, bool) {
    w.counts()
        .iter()
        .find(|c| c.reaction == kind)
        .map(|c| (c.count, c.mine))
        .expect("reaction")
}

#[test]
fn a_press_adds_and_a_second_one_takes_it_back() {
    let mut h = host(all().with_count(Reaction::Love, 3, false), 620, 80);
    let at = node(&mut h, "Love it").bounds.center();
    click(&mut h, at);
    let change = h.widget.take_change().expect("change");
    assert_eq!((change.reaction, change.added), (Reaction::Love, true));
    // Where a flourish should start.
    assert!(node(&mut h, "Love it").bounds.contains(change.at));
    assert_eq!(mine(&h.widget, Reaction::Love), (4, true));
    assert_eq!(value(&node(&mut h, "Love it")), "You and 3 more");
    let at = node(&mut h, "Love it").bounds.center();
    click(&mut h, at);
    assert!(!h.widget.take_change().expect("change").added);
    assert_eq!(mine(&h.widget, Reaction::Love), (3, false));
    assert!(h.widget.take_change().is_none());
}

#[test]
fn one_tab_stop_with_arrows_letters_and_enter() {
    let mut h = host(all(), 620, 80);
    h.layout();
    h.focused = Some(h.widget.id());
    press(&mut h, Key::ArrowRight);
    press(&mut h, Key::Enter);
    assert_eq!(
        h.widget.take_change().map(|c| c.reaction),
        Some(Reaction::ALL[1])
    );
    press(&mut h, Key::End);
    press(&mut h, Key::Character(' '));
    assert_eq!(
        h.widget.take_change().map(|c| c.reaction),
        Some(Reaction::Done)
    );
    press(&mut h, Key::Home);
    press(&mut h, Key::Character('g'));
    press(&mut h, Key::Enter);
    assert_eq!(
        h.widget.take_change().map(|c| c.reaction),
        Some(Reaction::Idea)
    );
}

#[test]
fn assistive_press_reacts_and_state_is_read() {
    let mut h = host(all(), 620, 80);
    let n = node(&mut h, "Hooray");
    assert_eq!(value(&n), "No one yet");
    h.perform_accessibility_action(n.id, &AccessAction::Press);
    let s = node(&mut h, "Hooray").semantics.expect("semantics");
    assert_eq!(s.states.pressed, Some(Toggled::True));
    assert_eq!(s.role, Some(AccessRole::Button));
}

#[test]
fn every_mark_is_distinct_at_bar_size() {
    let mut seen: Vec<Vec<u8>> = Vec::new();
    for kind in Reaction::ALL {
        let mut h = still(ReactionPicker::new([kind]).with_names(false), 60, 60);
        let image = pixels(&mut h);
        for other in &seen {
            let differing = other.iter().zip(&image).filter(|(a, b)| a != b).count();
            assert!(differing > 200, "{kind:?}: {differing}");
        }
        seen.push(image);
    }
}

#[test]
fn the_gesture_ends_and_reduced_motion_has_none() {
    let mut h = host(all(), 620, 80);
    let at = node(&mut h, "Agree").bounds.center();
    assert!(!h.is_tick_armed());
    click(&mut h, at);
    assert!(h.is_tick_armed());
    run(&mut h, 900.);
    assert!(!h.is_tick_armed());
    let mut h = still(all(), 620, 80);
    let at = node(&mut h, "Agree").bounds.center();
    click(&mut h, at);
    assert!(!h.is_tick_armed());
}

#[test]
fn audits_pass_everywhere() {
    audit_everywhere(&[200, 620], 500, || {
        all()
            .with_count(Reaction::Love, 3, true)
            .with_count(Reaction::Wow, u32::MAX, true)
    });
    audit_everywhere(&[320], 200, || {
        ReactionPicker::new(Reaction::COMMON).with_names(false)
    });
}

#[test]
fn hostile_input_is_bounded() {
    // Counts at the very end do not wrap.
    let mut h = host(all().with_count(Reaction::Love, u32::MAX, false), 620, 80);
    let at = node(&mut h, "Love it").bounds.center();
    click(&mut h, at);
    assert_eq!(mine(&h.widget, Reaction::Love).0, u32::MAX);
    abuse(all());
    abuse(ReactionPicker::new([]));
    // The same mark twice is one mark.
    assert_eq!(
        ReactionPicker::new([Reaction::Love, Reaction::Love])
            .counts()
            .len(),
        1
    );
}
