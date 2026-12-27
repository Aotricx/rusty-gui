//! New data arrives while a person looks at the old.
use rusty_gui::{platform::headless::HeadlessHost, prelude::*};

fn rows(ids: &[usize]) -> Vec<TableRow> {
    ids.iter()
        .map(|i| TableRow::new(format!("r{i}"), vec![format!("Row {i:03}")]))
        .collect()
}
fn items(ids: &[usize]) -> Vec<ListRowItem> {
    ids.iter()
        .map(|i| ListRowItem::new(format!("r{i}"), format!("Row {i:03}")))
        .collect()
}
fn host<W: Widget>(widget: W) -> HeadlessHost<W> {
    HeadlessHost::new(widget, Theme::default_dark(), 640, 300, 1., false)
}

#[test]
fn a_table_keeps_the_chosen_row_and_the_order() {
    let all: Vec<usize> = (0..100).collect();
    let columns = vec![TableColumn::new("name", "Name").with_sortable(true)];
    let mut host = host(Table::new(columns, rows(&all)));
    host.click_on("Name").unwrap();
    host.click_on("Name").unwrap();
    host.click_on("Row 098").unwrap();
    let table = &mut host.widget;
    table.set_rows(rows(&[5, 98, 7, 200]));
    let order: Vec<_> = table.rows().iter().map(|r| r.id.as_str()).collect();
    assert_eq!(order, ["r200", "r98", "r7", "r5"]);
    assert_eq!(table.selected_index(), Some(1));
    table.set_rows(rows(&[1, 2]));
    assert_eq!(table.selected_index(), None);
    assert!(host.audit().is_empty());
}

#[test]
fn a_list_keeps_the_chosen_row() {
    let mut list = host(List::new(items(&[1, 2, 3])));
    list.click_on("Row 003").unwrap();
    list.widget.set_items(items(&[9, 3]));
    assert_eq!(list.widget.selected_index(), Some(1));
    list.widget.set_items(vec![]);
    assert_eq!(list.widget.selected_index(), None);
    assert!(list.audit().is_empty());

    let mut split = host(SplitView::new(items(&[1, 2, 3])));
    split.click_on("Row 002").unwrap();
    split.widget.set_items(items(&[7, 8, 2]));
    assert_eq!(split.widget.selected_index(), Some(2));
}

#[test]
fn an_app_can_turn_to_a_page_itself() {
    let pages = vec![TabItem::new("books", "Books"), TabItem::new("add", "Add")];
    let mut tabs = Tabs::new(pages);
    assert!(tabs.set_selected("add"));
    assert_eq!(tabs.selected(), Some("add"));
    assert!(!tabs.take_changed(), "only a person's choice is news");
    assert!(!tabs.set_selected("nowhere"));
    assert_eq!(tabs.selected(), Some("add"));
}

#[test]
fn numbers_in_a_table_sort_as_numbers() {
    let cells = ["9", "10", "1,204", "-3", "2.5", "none", "100"];
    let rows = cells.map(|c| TableRow::new(c, vec![c.into()]));
    let columns = vec![TableColumn::new("days", "Days").with_sortable(true)];
    let mut host = host(Table::new(columns, rows.to_vec()));
    host.click_on("Days").unwrap();
    let order: Vec<_> = host.widget.rows().iter().map(|r| r.id.as_str()).collect();
    assert_eq!(order, ["-3", "2.5", "9", "10", "100", "1,204", "none"]);
}

#[test]
fn a_table_sorts_short_figures_by_their_worth_and_starts_in_a_chosen_order() {
    let rows = || {
        let rows = [
            ("a", "900", 900),
            ("b", "1.2M", 1_200_000),
            ("c", "34.5k", 34_500),
        ];
        rows.map(|(id, shown, worth)| TableRow::new(id, vec![shown.into()]).with_order(vec![worth]))
            .to_vec()
    };
    let columns = || vec![TableColumn::new("tokens", "Tokens").with_sortable(true)];
    let ids = |table: &Table| {
        table
            .rows()
            .iter()
            .map(|r| r.id.clone())
            .collect::<String>()
    };
    let mut host = host(Table::new(columns(), rows()));
    host.click_on("Tokens").unwrap();
    assert_eq!(ids(&host.widget), "acb");
    host.click_on("Tokens").unwrap();
    assert_eq!(ids(&host.widget), "bca");
    let again = Table::new(columns(), rows()).with_sort(host.widget.sort());
    assert_eq!(ids(&again), "bca");
}

/// Some rows bring their worth, others only what they show.
#[test]
fn rows_with_and_without_a_worth_sort_together() {
    let near = i64::MAX - 1;
    let sorted = [
        ("-0.5", None),
        ("nothing", Some(0)),
        ("$100", Some(100)),
        ("100.5", None),
        ("900", Some(900)),
        ("1000", None),
        ("1.2M", Some(1_200_000)),
        ("2M", Some(2_000_000)),
        ("3,000,000", None),
        ("almost", Some(near)),
        ("most", Some(i64::MAX)),
        ("1e30", None),
        ("a word", None),
        ("words", None),
    ];
    let wanted: Vec<_> = sorted.iter().map(|(shown, _)| *shown).collect();
    // The order must not depend on where the rows stood before.
    for step in [1, 5, 11] {
        let rows = (0..sorted.len()).map(|i| {
            let (shown, worth) = sorted[(i * step + 3) % sorted.len()];
            TableRow::new(shown, vec![shown.into()]).with_order(worth.into_iter().collect())
        });
        let columns = vec![TableColumn::new("cost", "Cost").with_sortable(true)];
        let mut host = host(Table::new(columns, rows.collect()));
        let order = |host: &HeadlessHost<Table>| -> Vec<String> {
            host.widget.rows().iter().map(|r| r.id.clone()).collect()
        };
        host.click_on("Cost").unwrap();
        assert_eq!(order(&host), wanted);
        host.click_on("Cost").unwrap();
        let mut down = order(&host);
        down.reverse();
        assert_eq!(down, wanted);
    }
}
