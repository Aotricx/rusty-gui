//! Review edits to a shared document and retrieve the result without saving.
#[path = "common/responsive.rs"]
mod responsive;
use rusty_gui::prelude::*;
pub(crate) fn main() -> Result<(), Box<dyn std::error::Error>> {
    responsive::show("Review changes", (560, 440), |_, _| {
        WindowRoot::new(ConflictChoices::new(vec![
            ConflictPart::clean("Agenda for Friday"),
            ConflictPart::new(
                "time",
                "Meet in the library at ten.\n",
                "Meet in the garden after lunch.\n",
            )
            .with_labels("Your edit", "Ada Lovelace’s edit"),
            ConflictPart::clean("Bring the drawings for review."),
        ]))
    })
}
