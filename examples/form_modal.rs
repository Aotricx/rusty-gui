//! A reusable dialog. An empty name leaves the form open.
#[path = "common/responsive.rs"]
mod responsive;
use rusty_gui::prelude::*;

pub(crate) fn main() -> Result<(), Box<dyn std::error::Error>> {
    responsive::show("Edit contact", (720, 460), |_, _| {
        let name = shared(TextBox::new().with_value("Ada Lovelace"));
        let layers = std::rc::Rc::new(std::cell::RefCell::new(LayerStack::default()));
        let access = shared(PickList::new(["Reader", "Editor"]).with_layers(layers.clone()));
        access.borrow_mut().set_selected(1);
        let open = shared(Button::new("Edit contact"));
        let dialog = move || {
            Dialog::new("Contact details")
                .with_actions("Cancel", "Save")
                .with_layers(layers.clone())
        };
        let field = name.clone();
        let picker = access.clone();
        let mut saved = (String::from("Ada Lovelace"), 1);
        let make = move || {
            dialog().with_form(
                Column::new()
                    .push(FormRow::new("Full name", field.clone()))
                    .push(FormRow::new("Access", picker.clone())),
                Some(field.id()),
            )
        };
        let mut screen = WindowRoot::new(Column::new().push(open.clone()));
        screen.show("contact", make());
        screen.on_event(move |screen, _| {
            if open.borrow_mut().was_clicked() {
                screen.show("contact", make());
            }
            let draft = (
                name.borrow().value().to_owned(),
                access.borrow().selected().unwrap_or_default(),
            );
            screen.set_dialog_dirty(draft != saved);
            if !draft.0.trim().is_empty() {
                name.borrow_mut().set_error(false);
            }
            match screen.take_answer("contact") {
                Some(DialogResult::Confirmed) if name.borrow().value().trim().is_empty() => {
                    name.borrow_mut().set_error(true)
                }
                Some(answer) => {
                    if answer == DialogResult::Confirmed {
                        saved = draft;
                    } else {
                        name.borrow_mut().set_value(saved.0.clone());
                        access.borrow_mut().set_selected(saved.1);
                    }
                    screen.close_dialog();
                }
                None => {}
            }
        })
    })
}
