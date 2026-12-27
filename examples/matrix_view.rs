//! A virtual sheet and a separate, wrapping record reader.
#[path = "common/responsive.rs"]
mod responsive;
use rusty_gui::prelude::*;
const HEADINGS: [&str; 5] = ["Member", "Project", "Location", "Role", "Hours"];
fn cell(row: usize, col: usize) -> Option<String> {
    if row == 0 {
        return HEADINGS.get(col).map(|value| value.to_string());
    }
    Some(match col {
        0 => [
            "Ada Lovelace",
            "Grace Hopper",
            "Mary Jackson",
            "Katherine Johnson",
        ][row % 4]
            .into(),
        1 => ["Geometry", "Navigation", "Analysis"][row % 3].into(),
        2 => ["London", "Paris", "New York"][row % 3].into(),
        3 => ["Editor", "Reviewer"][row % 2].into(),
        _ => (row % 8 + 1).to_string(),
    })
}
pub(crate) fn main() -> Result<(), Box<dyn std::error::Error>> {
    responsive::show("Project hours", (808, 488), |theme, phone| {
        // Phones show the two identifying fields. One tap opens all five.
        let columns = if phone { 2 } else { HEADINGS.len() };
        let width = if phone {
            theme.spacing.s8 * 5. + theme.spacing.s3
        } else {
            152.
        };
        let sheet = shared(
            MatrixView::new((100_000, columns), cell)
                .with_label("Project hours")
                .with_header(true)
                .with_cell_size(Size::new(width, theme.control_heights.touch)),
        );
        let reader = shared(Text::new(""));
        let back = shared(Button::new("Back to table"));
        let mut table = Column::new();
        if phone {
            table = table.push(Text::new("Tap a row for all five fields."));
        }
        let pages = Pages::new()
            .push("table", table.push_sized(sheet.clone(), Sizing::fill()))
            .push(
                "reader",
                Column::new()
                    .push(back.clone())
                    .push_sized(Scrollable::new(reader.clone()), Sizing::fill()),
            );
        WindowRoot::new(pages).on_event(move |window, _| {
            if let Some((r, _)) = sheet.borrow_mut().take_selection() {
                let lines = HEADINGS
                    .iter()
                    .enumerate()
                    .map(|(i, label)| format!("{label}\n{}", cell(r, i).unwrap_or_default()))
                    .collect::<Vec<_>>();
                reader.borrow_mut().set_text(lines.join("\n\n"));
                window.child.show("reader");
            }
            if back.borrow_mut().was_clicked() {
                window.child.show("table");
            }
        })
    })
}
