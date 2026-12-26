//! A window to try with VoiceOver, Narrator or Orca: a form, a table, a tree, a terminal and news
//! that is announced.
//!
//! Live window: `cargo run --example reader`. PNG: `cargo run --example reader -- --snapshot
//! out.png [--light] [--compact]`.
use rusty_gui::platform::headless::HeadlessHost;
use rusty_gui::prelude::*;
use rusty_gui::widgets::table::{Table, TableColumn, TableRow};
use rusty_gui::widgets::terminal::Terminal;

fn page() -> impl Widget {
    let columns = vec![
        TableColumn::new("city", "City"),
        TableColumn::new("rain", "Rain"),
        TableColumn::new("sun", "Sun"),
    ];
    let rows = [
        ("Bergen", "2250 mm", "1190 h"),
        ("Seville", "530 mm", "2920 h"),
        ("Zagreb", "860 mm", "1910 h"),
    ];
    let rows = rows
        .map(|(city, rain, sun)| TableRow::new(city, [city, rain, sun].map(String::from).into()));
    let tree = FileTree::new(vec![
        FileNode::folder(
            "src",
            vec![FileNode::file("main.rs"), FileNode::file("lib.rs")],
        ),
        FileNode::file("README.md"),
    ]);
    let mut shell = Terminal::new();
    shell.feed_bytes(b"$ ls\r\nCargo.toml  src\r\n$ ");
    let page = Column::new()
        .with_gap(16.)
        .push(
            Text::new("Weather notes")
                .weight(FontWeight::Bold)
                .with_font_size(20.),
        )
        .push(FormRow::new(
            "Name",
            TextBox::new().with_value("Ada Lovelace"),
        ))
        .push(FormRow::new(
            "Note",
            TextEditor::new().with_value("Rain first.\nSun later."),
        ))
        .push(FormRow::new("Hours", Slider::new(0., 12., 8.)))
        .push(FormRow::new(
            "Remind me",
            Switch::new("").with_checked(true),
        ))
        .push(FormRow::new(
            "Place",
            PickList::new(["Bergen", "Seville", "Zagreb"]),
        ))
        .push(Table::new(columns, rows.into()).with_label("Weather by city"))
        .push(Container::new(tree))
        .push(Container::new(shell));
    Scrollable::new(Container::new(page).with_padding(Insets::all(24.)))
}

fn main() -> Result<(), String> {
    let args: Vec<_> = std::env::args().collect();
    let has = |flag: &str| args.iter().any(|a| a == flag);
    let theme = if has("--light") {
        Theme::default_light()
    } else {
        Theme::default_dark()
    };
    let compact = has("--compact");
    let (width, height) = if compact { (390, 1100) } else { (640, 980) };
    if let Some(path) = args.iter().position(|a| a == "--snapshot") {
        let path = args.get(path + 1).ok_or("Missing PNG path")?;
        let mut host = HeadlessHost::new(page(), theme, width, height, 2., compact);
        host.layout();
        return host
            .render_to_png(path)
            .map(|_| ())
            .map_err(|e| e.to_string());
    }
    let mut config = WindowConfig::desktop("Weather notes", width, height, theme);
    config.compact = compact;
    run_window(config, page()).map_err(|e| e.to_string())
}
