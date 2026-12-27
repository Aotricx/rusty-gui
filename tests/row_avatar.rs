//! Leading pictures belong to the row, including its keyboard and pointer actions.
use rusty_gui::{
    AccessAction, AccessRole, platform::headless::HeadlessHost, prelude::*, scene::ImageData,
};
use std::sync::Arc;

fn ada() -> Avatar {
    Avatar::new("Ada Lovelace")
        .with_size(AvatarSize::Sm)
        .with_status(AvatarStatus::Idle)
        .with_status_label("Away")
}

#[test]
fn excerpt_aligns_the_photo_and_speaks_presence_without_a_second_button() {
    for theme in [Theme::default_dark(), Theme::default_light()] {
        for (compact, w, d) in [(false, 640, 32.), (true, 320, 40.)] {
            let title = "Field notes ".repeat(22);
            let mut list = List::new(vec![
                ListRowItem::new("notes", &title)
                    .with_description("Grace shared a new chapter. ".repeat(20))
                    .with_meta("09:44"),
                ListRowItem::new("files", "Files").with_description("Shared files"),
            ])
            .with_excerpts(true)
            .with_actions();
            list.set_unread("notes", true);
            list.set_row_actions("notes", [ListAction::new("star", "Star", IconName::Star)]);
            list.set_row_icon("notes", IconName::File);
            let color = theme.palette.success;
            list.set_row_avatar(
                "notes",
                ada().with_image(Arc::new(ImageData::from_solid(60, 30, color))),
            );
            list.set_row_icon("files", IconName::Folder);
            let mut h = HeadlessHost::new(list, theme.clone(), w, 380, 2., compact);
            let tree = h.accessibility_tree();
            let photo = tree.find_by_name("Ada Lovelace, Away").unwrap();
            assert_eq!(photo.access_role, AccessRole::Image);
            assert!(!photo.interactive);
            let face = photo.bounds;
            assert_eq!(face.size(), Size::new(d, d));
            let layout = h.layout();
            let text = |i: usize| {
                layout.children[i]
                    .children
                    .iter()
                    .find(|n| n.role == WidgetRole::Text)
                    .unwrap()
                    .bounds
            };
            assert_eq!(face.y, text(0).y);
            assert_eq!(face.right() + theme.spacing.s2, text(0).x);
            assert_eq!(text(0).x, text(1).x);
            assert!(h.audit().is_empty(), "{:?}", h.audit());
            let pos = face.center();
            assert_eq!(
                h.render().pixel((pos.x * 2.) as u32, (pos.y * 2.) as u32),
                color
            );
            let button = MouseButton::Left;
            let modifiers = Modifiers::default();
            for e in [
                Event::PointerDown {
                    pos,
                    button,
                    modifiers,
                },
                Event::PointerUp {
                    pos,
                    button,
                    modifiers,
                },
            ] {
                if compact {
                    h.dispatch_pointer(&e, PointerInfo::new(1, PointerKind::Touch));
                } else {
                    h.dispatch(&e);
                }
            }
            assert!(h.widget.was_activated());
            assert!(h.widget.take_row_action().is_none());
            h.press_key(Key::Tab);
            h.press_key(Key::Enter);
            assert_eq!(
                h.widget.take_row_action(),
                Some(("notes".into(), "star".into()))
            );
        }
    }
}

#[test]
fn photos_follow_keys_and_leave_no_placeholder_after_replacement_or_removal() {
    let row = || ListRowItem::new("a", "");
    let mut list = List::new(vec![row()]).with_variant(ListVariant::Dense);
    list.set_row_avatar("a", ada());
    let mut h = HeadlessHost::new(list, Theme::default_dark(), 320, 220, 2., false);
    let mut rows = vec![ListRowItem::new("g", "Grace Hopper"), row()];
    h.widget.set_items(rows.clone());
    let tree = h.accessibility_tree();
    let bounds = tree.find_by_name("Ada Lovelace, Away").unwrap().bounds;
    assert_eq!(bounds.center().y, h.layout().children[1].bounds.center().y);
    assert_eq!(bounds.width, 32.);
    h.widget.set_row_icon("a", IconName::File);
    assert!(
        h.accessibility_tree()
            .find_by_name("Ada Lovelace, Away")
            .is_none()
    );
    h.widget.set_row_avatar("a", ada());
    h.widget.set_items(vec![]);
    assert!(h.audit().is_empty());
    rows.reverse();
    h.widget.set_items(rows);
    assert!(
        h.accessibility_tree()
            .find_by_name("Ada Lovelace, Away")
            .is_none()
    );
}

#[test]
fn people_results_keep_focus_and_match_the_selected_key_in_a_large_search() {
    let person = Suggestion::new("a", "Ada Lovelace")
        .with_icon(IconName::File)
        .with_avatar(ada())
        .with_detail("Research");
    let rows = (0..99_999)
        .map(|i| Suggestion::new(i.to_string(), "Match"))
        .chain([person.clone()])
        .collect();
    let mut view = SuggestionList::new(rows);
    view.set_active_key("a");
    let mut h = HeadlessHost::new(view, Theme::default_light(), 320, 176, 2., true);
    let tree = h.accessibility_tree();
    let face = tree.find_by_name("Ada Lovelace, Away").unwrap().bounds;
    let row = tree.find_by_name("Ada Lovelace").unwrap();
    assert_eq!(face.center().y, row.bounds.center().y);
    assert_eq!(face.width, 40.);
    assert!(h.layout().children.len() < 6);
    assert!(h.audit().is_empty(), "{:?}", h.audit());
    h.perform_accessibility_action(row.id, &AccessAction::Press);
    assert_eq!(h.widget.take_choice().as_deref(), Some("a"));
    assert_eq!(h.focused, None);
    h.widget.set_rows(vec![person.with_icon(IconName::File)]);
    assert!(
        h.accessibility_tree()
            .find_by_name("Ada Lovelace, Away")
            .is_none()
    );
}
