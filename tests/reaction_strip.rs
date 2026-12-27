//! Optimistic reaction changes and reconciliation.
mod message_support;
use message_support::*;
use rusty_gui::{AccessAction, AccessActionKind, platform::headless::HeadlessHost, prelude::*};

fn heart() -> ReactionItem {
    ReactionItem::new("heart", "♥", 1, false)
        .with_name("Love")
        .with_participants(["Ada Lovelace"])
}

#[test]
fn optimistic_toggle_and_rejection_preserve_focus_by_id() {
    modes(|theme, width, compact| {
        let star = || ReactionItem::new("star", "★", 5, true);
        let mut h = HeadlessHost::new(
            ReactionStrip::new([heart(), star()]),
            theme,
            width,
            420,
            2.,
            compact,
        );
        let tree = h.accessibility_tree();
        let button = tree.find_by_name("Love, 1").unwrap();
        assert!(button.actions.contains(&AccessActionKind::Press));
        assert_eq!(button.description.as_deref(), Some("Ada Lovelace"));
        activate(&mut h, "Love, 1");
        assert_eq!(h.widget.take_toggle(), Some(("heart".into(), true)));
        assert!(h.accessibility_tree().find_by_name("Love, 2").is_some());
        h.widget.set_counts([star(), heart()]);
        h.layout();
        h.press_key(Key::Enter);
        assert_eq!(h.widget.take_toggle(), Some(("heart".into(), true)));
        h.layout();
        h.perform_accessibility_action(button.id, &AccessAction::Press);
        assert_eq!(h.widget.take_toggle(), Some(("heart".into(), false)));
        h.widget.set_counts([]);
        h.layout();
        h.press_key(Key::Enter);
        assert_eq!(h.widget.take_toggle(), None);
        assert!(h.audit().is_empty());
    })
}

#[test]
fn wrapping_keeps_gaps_and_participants_are_readable_without_permission_to_toggle() {
    modes(|theme, width, compact| {
        let counts = (0..14).map(|i| {
            ReactionItem::new(i.to_string(), "✎", 1000 + i, i % 2 == 0)
                .with_name(format!("Pencil {i}"))
                .with_participants(["Ada Lovelace", "Grace Hopper"])
        });
        let mut h = HeadlessHost::new(ReactionStrip::new(counts), theme, width, 1100, 2., compact);
        assert!(h.audit().is_empty(), "{:?}", h.audit());
        let tree = h.accessibility_tree();
        let first = tree.find_by_name("Pencil 0, 1000").unwrap();
        let last = tree.find_by_name("Pencil 13, 1013").unwrap();
        assert!(last.bounds.y > first.bounds.y);
        if compact {
            assert!(last.bounds.y >= first.bounds.bottom() + 8.);
        }
        h.widget.set_read_only(true);
        activate(&mut h, "Pencil 0, 1000");
        h.press_key(Key::Enter);
        h.perform_accessibility_action(first.id, &AccessAction::Press);
        assert_eq!(h.widget.take_toggle(), None);
        assert!(
            !h.accessibility_tree()
                .find(first.id)
                .unwrap()
                .actions
                .contains(&AccessActionKind::Press)
        );
        if !compact {
            h.dispatch(&Event::PointerMove(first.bounds.center()));
            assert!(
                h.accessibility_tree()
                    .find_by_name("Ada Lovelace, Grace Hopper")
                    .is_some()
            );
        }
    })
}
