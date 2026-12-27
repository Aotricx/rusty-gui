//! Try resizing the window while tabbing between actions.
mod widget_demo;
use rusty_gui::prelude::*;
fn main() -> Result<(), String> {
    widget_demo::show("Invitation", 216, |_| {
        WrapRow::new()
            .push(Button::new("Accept").with_variant(ButtonVariant::Primary))
            .push(Button::new("Decline"))
            .push(Button::new("Suggest another time"))
            .push(Button::new("View calendar"))
    })
}
