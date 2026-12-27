//! Operation status, accessible progress and command delivery.
mod message_support;
use message_support::*;
use rusty_gui::{
    AccessAction, AccessRole, LivePoliteness, platform::headless::HeadlessHost, prelude::*,
};

#[test]
fn losing_connection_keeps_progress_and_announces_state_without_announcing_ticks() {
    modes(|theme, width, compact| {
        let mut row = OperationRow::new("job", "Sending notes");
        row.set_state(OperationState::Working);
        row.set_progress(2, Some(5));
        row.set_actions([("cancel", "Cancel")]);
        let mut h = HeadlessHost::new(row, theme, width, 700, 2., compact);
        let status = |h: &mut HeadlessHost<OperationRow>| {
            let tree = h.accessibility_tree();
            let mut live = tree.iter().filter(|n| n.live == LivePoliteness::Polite);
            let node = live.next().unwrap();
            assert!(live.next().is_none());
            (node.id, node.label.clone())
        };
        let before = status(&mut h);
        h.widget.set_progress(3, Some(5));
        assert_eq!(status(&mut h), before);
        h.widget.set_state(OperationState::Paused);
        h.widget
            .set_detail("Offline. We’ll retry when the connection returns. ".repeat(3));
        h.widget
            .set_actions([("retry", "Try again"), ("discard", "Discard")]);
        let after = status(&mut h);
        assert_eq!(before.0, after.0);
        assert!(after.1.contains("Paused"));
        assert!(h.accessibility_tree().find_by_name("3 of 5").is_some());
        assert!(h.audit().is_empty(), "{:?}", h.audit());
        activate(&mut h, "Try again");
        h.press_key(Key::Enter);
        assert_eq!(h.widget.take_action(), Some(("job".into(), "retry".into())));
        assert_eq!(h.widget.take_action(), None);
        h.widget.set_pending(false);
        h.layout();
        h.press_key(Key::ArrowRight);
        h.press_key(Key::Enter);
        assert_eq!(
            h.widget.take_action(),
            Some(("job".into(), "discard".into()))
        );
    })
}

#[test]
fn zero_unknown_and_overrun_totals_and_custom_actions() {
    let mut row = OperationRow::new("batch", "Import");
    row.set_actions([("continue", "Continue")]);
    let mut h = HeadlessHost::new(row, Theme::default_light(), 320, 420, 2., true);
    for (done, total, label) in [
        (0, None, "0 done"),
        (0, Some(0), "0 of 0"),
        (8, Some(5), "5 of 5"),
    ] {
        h.widget.set_progress(done, total);
        let tree = h.accessibility_tree();
        assert!(tree.find_by_name(label).is_some());
        assert_eq!(
            tree.iter()
                .any(|n| n.access_role == AccessRole::ProgressBar),
            total.is_some_and(|n| n > 0)
        );
    }
    h.widget.set_state(OperationState::Partial);
    let id = h.accessibility_tree().find_by_name("Continue").unwrap().id;
    h.perform_accessibility_action(id, &AccessAction::Press);
    h.perform_accessibility_action(id, &AccessAction::Press);
    assert_eq!(
        h.widget.take_action(),
        Some(("batch".into(), "continue".into()))
    );
    assert_eq!(h.widget.take_action(), None);
    h.widget.set_actions([] as [(&str, &str); 0]);
    h.widget.set_detail("");
    assert!(h.audit().is_empty());
}
