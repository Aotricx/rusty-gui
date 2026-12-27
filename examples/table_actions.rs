//! Select an entry for precise time.
mod widget_demo;
use rusty_gui::prelude::*;
fn main() -> Result<(), String> {
    widget_demo::show("Response time", 340, |_| {
        let mut table = Table::new(
            vec![
                TableColumn::new("name", "Service").with_sortable(true),
                TableColumn::new("time", "Response").with_align(ColumnAlign::End),
            ],
            [("Search", "35 ms"), ("Calendar", "1 s"), ("Mail", "80 ms")]
                .into_iter()
                .map(|(name, time)| TableRow::new(name, vec![name.into(), time.into()]))
                .collect(),
        );
        table.set_cell_hint("Calendar", "time", "1.25 seconds", Tone::Warning);
        table.reveal_id("Calendar");
        table
    })
}
