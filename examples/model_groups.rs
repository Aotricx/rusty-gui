//! Refresh a provider's catalog with a manually entered model ID.
mod choices;
use rusty_gui::prelude::*;

fn groups(typed: &str) -> Vec<ModelGroup> {
    let mut local =
        vec![ModelOption::new("swift", "Swift", "On device").with_capabilities(&["Local"])];
    if !typed.is_empty() && typed != "swift" {
        local.push(ModelOption::new(typed, typed, "On device"))
    }
    vec![
        ModelGroup::new(
            "team",
            "Team",
            vec![
                ModelOption::new("swift", "Swift", "Team").with_capabilities(&["Tools"]),
                ModelOption::new("plus", "Atlas Plus", "Team")
                    .with_capabilities(&["Vision", "Tools"]),
            ],
        ),
        ModelGroup::new("local", "On device", local).with_custom("Enter model ID"),
    ]
}
fn page() -> WindowRoot<Pages> {
    let mut selector = ModelSelector::new(vec![]);
    selector.set_groups(groups(""));
    let selector = shared(selector);
    let input = shared(TextBox::new().with_label("ID").with_placeholder("Model ID"));
    let save = shared(Button::new("Use model").with_variant(ButtonVariant::Primary));
    let cancel = shared(Button::new("Cancel"));
    let wide = Sizing::new(Length::Fill, Length::Shrink);
    let pages = Pages::new()
        .push(
            "preset",
            Column::new()
                .push(SectionTitle::new("Choose a model"))
                .push_sized(selector.clone(), wide),
        )
        .push(
            "custom",
            Column::new()
                .push(SectionTitle::new("On device"))
                .push_sized(input.clone(), wide)
                .push(Row::new().push(cancel.clone()).push(save.clone())),
        );
    WindowRoot::new(pages).on_event(move |page, _| {
        let mut picker = selector.borrow_mut();
        if let Some(ModelChoice::Custom { .. }) = picker.take_choice() {
            page.child.show("custom");
        }
        if cancel.borrow_mut().was_clicked() {
            page.child.show("preset");
        }
        if save.borrow_mut().was_clicked() || input.borrow_mut().was_submitted() {
            let id = input.borrow().value().trim().to_owned();
            if !id.is_empty() {
                picker.set_groups(groups(&id));
                picker.select_route("local", &id);
                page.child.show("preset");
            }
        }
    })
}
fn main() {
    choices::show("model_groups", "Models", (520, 390), 472, page, |h| {
        assert!(h.click_on("Model").is_ok());
    });
}
