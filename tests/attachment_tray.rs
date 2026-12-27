//! File identity and independent attachment commands.
mod message_support;
use message_support::*;
use rusty_gui::{AccessAction, platform::headless::HeadlessHost, prelude::*};

fn item(id: &str) -> AttachmentItem {
    AttachmentItem::new(id, "../report.pdf")
        .with_actions([AttachmentAction::Preview, AttachmentAction::Remove])
}

#[test]
fn duplicate_names_and_late_size_keep_the_right_file() {
    modes(|theme, width, compact| {
        let mut h = HeadlessHost::new(
            AttachmentTray::new([item("a"), item("b")]),
            theme,
            width,
            700,
            2.,
            compact,
        );
        assert!(h.audit().is_empty(), "{:?}", h.audit());
        let tree = h.accessibility_tree();
        let mut remove = tree.iter().filter(|n| n.label == "Remove report.pdf");
        let first = remove.next().unwrap().id;
        let second = remove.next().unwrap().id;
        activate(&mut h, "Preview report.pdf");
        assert_eq!(
            h.widget.take_event(),
            Some(AttachmentEvent::Preview("a".into()))
        );
        h.widget.set_items([item("b").with_size(8192), item("a")]);
        h.layout();
        assert!(
            h.accessibility_tree()
                .iter()
                .any(|n| n.description.as_deref() == Some("8192 bytes"))
        );
        h.perform_accessibility_action(second, &AccessAction::Press);
        assert_eq!(
            h.widget.take_event(),
            Some(AttachmentEvent::Remove("b".into()))
        );
        h.widget.set_items([item("a")]);
        h.layout();
        assert!(
            !h.perform_accessibility_action(second, &AccessAction::Press)
                .handled
        );
        h.press_key(Key::Enter);
        assert_eq!(
            h.widget.take_event(),
            Some(AttachmentEvent::Remove("a".into()))
        );
        assert!(h.accessibility_tree().find(first).is_some());
    })
}

#[test]
fn removal_is_separate_and_busy_tiles_are_inert() {
    modes(|theme, width, compact| {
        use AttachmentAction::*;
        let files = [
            item("a").with_actions([Preview, Save, Reveal, Remove]),
            item("b").with_busy(true),
            AttachmentItem::new("c", ""),
            AttachmentItem::new("d", format!("{}.txt", "é".repeat(80))).with_pending(true),
        ];
        let mut h = HeadlessHost::new(AttachmentTray::new(files), theme, width, 1000, 2., compact);
        assert!(h.audit().is_empty(), "{:?}", h.audit());
        let tree = h.accessibility_tree();
        let save = tree.find_by_name("Save report.pdf").unwrap().bounds;
        let open = tree.find_by_name("Preview report.pdf").unwrap().bounds;
        if compact {
            assert!(save.y >= open.bottom() + 8. || save.x >= open.right() + 8.);
        }
        for (label, event) in [
            ("Save report.pdf", AttachmentEvent::Save("a".into())),
            ("Reveal report.pdf", AttachmentEvent::Reveal("a".into())),
        ] {
            activate(&mut h, label);
            assert_eq!(h.widget.take_event(), Some(event));
        }
        activate(&mut h, "Remove report.pdf");
        assert_eq!(
            h.widget.take_event(),
            Some(AttachmentEvent::Remove("a".into()))
        );
        assert_eq!(h.widget.take_event(), None);
        h.widget.set_items([item("b").with_busy(true)]);
        h.layout();
        h.press_key(Key::Enter);
        assert_eq!(h.widget.take_event(), None);
        h.widget.set_items([]);
        assert!(h.audit().is_empty());
    })
}

#[test]
fn large_text_leaves_room_for_the_filename_next_to_its_preview() {
    let file = AttachmentItem::new("map", "מפה.pdf")
        .with_size(1234)
        .with_actions([AttachmentAction::Preview, AttachmentAction::Save]);
    let mut h = HeadlessHost::new(
        AttachmentTray::new([file]),
        Theme::default_light().with_text_scale(2.),
        320,
        400,
        2.,
        true,
    )
    .with_padding(Insets::all(24.));
    let tree = h.accessibility_tree();
    let preview = tree.find_by_name("Preview מפה.pdf").unwrap().bounds;
    let save = tree.find_by_name("Save מפה.pdf").unwrap().bounds;
    assert!(save.y >= preview.bottom() + h.theme.spacing.touch_gap);
    assert!(h.audit().is_empty());
    activate(&mut h, "Save מפה.pdf");
    assert_eq!(
        h.widget.take_event(),
        Some(AttachmentEvent::Save("map".into()))
    );
}
