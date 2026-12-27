//! Grouped results in caller order. Activate a row to inspect its key.
mod choices;
use rusty_gui::prelude::*;
fn page() -> WindowRoot<SuggestionList> {
    let mut list = SuggestionList::new(vec![]).with_own_focus(true);
    list.set_groups(vec![
        SuggestionGroup::new(
            "Recent documents",
            vec![
                Suggestion::new("coast", "Field guide")
                    .with_icon(IconName::File)
                    .with_detail("Coastal survey")
                    .with_status("Today"),
                Suggestion::new("forest", "Field guide")
                    .with_icon(IconName::File)
                    .with_detail("Woodland survey")
                    .with_status("Friday"),
            ],
        ),
        SuggestionGroup::new(
            "Folders",
            vec![
                Suggestion::new("notes", "Research notes")
                    .with_icon(IconName::Folder)
                    .with_detail("Ada Lovelace")
                    .with_status("18 files"),
                Suggestion::new("maps", "Island maps")
                    .with_icon(IconName::Folder)
                    .with_detail("Grace Hopper")
                    .with_status("7 files"),
            ],
        ),
    ]);
    list.set_active_key("forest");
    WindowRoot::new(list).on_event(|page, _| {
        if let Some(key) = page.child.take_choice() {
            page.show("details", Dialog::new("Selected result").with_body(key));
        }
    })
}
fn main() {
    choices::show("suggestion_list", "Results", (620, 404), 436, page, |_| {});
}
