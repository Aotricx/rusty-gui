//! Open a document, star it or archive it without changing the selected row.
mod choices;
use rusty_gui::prelude::*;

fn page() -> WindowRoot<ActionList> {
    let mut rows = vec![
        ListRowItem::new("guide", "Field guide")
            .with_description(
                "Ada Lovelace shared a new chapter on the birds of the northern coastline.",
            )
            .with_meta("09:44")
            .with_badge("New"),
        ListRowItem::new("tide", "Tide charts")
            .with_description(
                "Review the survey dates and the best times to reach the outer islands.",
            )
            .with_meta("08:15")
            .with_selected(true),
        ListRowItem::new("map", "Reef maps")
            .with_description(
                "The revised charts include new depth readings from the eastern channel.",
            )
            .with_meta("Friday")
            .with_badge("Draft"),
    ];
    let mut list = List::new(rows.clone())
        .with_label("Documents")
        .with_excerpts(true)
        .with_variant(ListVariant::Plain)
        .with_multiple(true)
        .with_actions();
    for (row, (name, status)) in rows.iter().zip([
        ("Ada Lovelace", AvatarStatus::Online),
        ("Grace Hopper", AvatarStatus::Busy),
        ("Annie Easley", AvatarStatus::Idle),
    ]) {
        list.set_row_avatar(&row.id, Avatar::new(name).with_status(status));
        list.set_row_actions(
            &row.id,
            [
                ListAction::new("star", "Star", IconName::Star),
                ListAction::new("archive", "Archive", IconName::Archive),
            ],
        );
    }
    list.set_unread("guide", true);
    WindowRoot::new(list).on_event(move |page, _| {
        if let Some((key, action)) = page.child.take_row_action() {
            if action == "archive" {
                rows.retain(|r| r.id != key);
            } else if let Some(row) = rows.iter_mut().find(|r| r.id == key) {
                row.badge = if row.badge.as_deref() == Some("Starred") {
                    None
                } else {
                    Some("Starred".into())
                };
            }
            page.child.set_items(rows.clone());
        }
        if page.child.was_activated() {
            if let Some(row) = page.child.selected_index().and_then(|i| rows.get(i)) {
                page.child.set_unread(&row.id, false);
                page.show(
                    "document",
                    Dialog::new(&row.title)
                        .with_body(row.description.as_deref().unwrap_or_default()),
                );
            }
        }
    })
}
fn main() {
    choices::show("list_actions", "Documents", (620, 272), 380, page, |h| {
        let tree = h.accessibility_tree();
        let Some(first) = tree.find_by_name("Field guide") else {
            panic!("Missing document")
        };
        let pos = first.bounds.center();
        if h.compact {
            h.dispatch(&Event::LongPress { pos });
            assert!(h.click_on("Tide charts").is_ok());
        } else {
            let button = MouseButton::Left;
            let modifiers = Modifiers {
                meta: cfg!(target_os = "macos"),
                ctrl: !cfg!(target_os = "macos"),
                ..Default::default()
            };
            h.dispatch(&Event::PointerDown {
                pos,
                button,
                modifiers,
            });
            h.dispatch(&Event::PointerUp {
                pos,
                button,
                modifiers,
            });
        }
        assert_eq!(h.widget.child.selected_ids(), ["guide", "tide"]);
    });
}
