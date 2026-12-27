//! Local defaults for new conversations. Sent questions keep their own model.
use super::{data::*, parts::*};
use rusty_gui::{prelude::*, untrusted::display_text};

pub(super) fn provider(model: &str) -> usize {
    usize::from(matches!(model, "beam" | "beacon"))
}
pub(super) fn provider_id(model: &str) -> &'static str {
    ["acme", "lighthouse"][provider(model)]
}

#[derive(Clone)]
pub struct Preferences {
    standard: usize,
    name: String,
    custom: bool,
}
impl Default for Preferences {
    fn default() -> Self {
        Self {
            standard: 1,
            name: String::new(),
            custom: false,
        }
    }
}
impl Preferences {
    pub(super) fn select_standard(&mut self, index: usize) {
        self.standard = index;
        self.custom = false;
    }
    pub fn default_model(&self) -> &str {
        if self.custom {
            &self.name
        } else {
            MODELS[self.standard].0
        }
    }
    pub fn routes(&self, current: &str) -> Vec<ModelRoute> {
        let mut choices: Vec<_> = MODELS
            .iter()
            .map(|&(key, name, _)| {
                ModelRoute::new(
                    provider_id(key),
                    super::providers::NAMES[provider(key)],
                    key,
                    name,
                )
            })
            .collect();
        // An older conversation can still use its model after a change of preference.
        for name in [self.name.as_str(), current] {
            if name.is_empty() || MODELS.iter().any(|m| m.0 == name) {
                continue;
            }
            let route = ModelRoute::new("acme", "Acme", name, name);
            if !choices.contains(&route) {
                choices.push(route);
            }
        }
        choices
    }
}
impl Data {
    fn save_models(&mut self, prefs: Preferences) {
        self.models = prefs;
        self.changed();
    }
}
pub struct Models {
    desk: Desk,
    columns: Shared<PageColumns>,
    standard: Shared<PickList>,
    field: Shared<TextBox>,
    row: Shared<FormRow<Shared<TextBox>>>,
    custom: Shared<Switch>,
    save: Shared<Button>,
}
impl Models {
    pub fn new(desk: Desk) -> (Self, impl Widget + 'static) {
        let s = space();
        let standard =
            shared(PickList::new(MODELS.map(|m| {
                format!("{} · {}", m.1, super::providers::NAMES[provider(m.0)])
            })));
        let field = shared(TextBox::new().with_placeholder("For example, Cedar"));
        let row = shared(
            FormRow::new("Model name", field.clone())
                .with_description("Also available in the model menu."),
        );
        let custom = shared(Switch::new(""));
        let save = main_button("Save model");
        let body = Column::new()
            .with_gap(s.s4)
            .push(SectionTitle::new("New conversations"))
            .push_sized(
                Text::new("Existing conversations keep their own model.").tone(Tone::Neutral),
                rest(),
            )
            .push_sized(FormRow::new("Standard model", standard.clone()), rest())
            .push_sized(Rule::horizontal(), rest())
            .push_sized(row.clone(), rest())
            .push_sized(
                FormRow::new("Use custom model", custom.clone())
                    .with_description("Start new conversations with this name."),
                rest(),
            )
            .push(save.clone());
        let columns = beyond(PageColumn::new(
            "Model settings",
            Scrollable::new(page(body, 680.)),
        ));
        (
            Self {
                desk,
                columns: columns.clone(),
                standard,
                field,
                row,
                custom,
                save,
            },
            columns,
        )
    }
}
impl Screen for Models {
    fn deep(&self) -> bool {
        true
    }
    fn refresh(&mut self) {}
    fn open(&mut self, _: &Target) {
        let data = self.desk.store.borrow();
        let prefs = &data.models;
        self.standard.borrow_mut().set_selected(prefs.standard);
        self.standard.borrow_mut().set_disabled(prefs.custom);
        self.field.borrow_mut().set_value(&prefs.name);
        self.row.borrow_mut().set_error("");
        self.custom.borrow_mut().set_checked(prefs.custom);
    }
    fn react(&mut self, root: &mut Root, _: &Event) {
        if went_back(&self.columns, &self.desk) {
            return;
        }
        let custom = self.custom.borrow().is_checked();
        self.standard.borrow_mut().set_disabled(custom);
        if !self.save.borrow_mut().was_clicked() {
            return;
        }
        let name = display_text(self.field.borrow().value().trim()).into_owned();
        let error = if name.is_empty() && custom {
            "Enter a model name."
        } else if MODELS.iter().any(|m| m.0.eq_ignore_ascii_case(&name)) {
            "Choose a name different from a standard model."
        } else {
            ""
        };
        self.row.borrow_mut().set_error(error);
        if !error.is_empty() {
            root.focus(self.field.id());
            root.repaint();
            return;
        }
        let standard = self.standard.borrow().selected().unwrap_or(1);
        self.desk.store.borrow_mut().save_models(Preferences {
            standard,
            name,
            custom,
        });
        self.desk.back();
        self.desk.say("Model saved", None);
    }
}
