//! The widget table of the builder's guide shows calls that exist.
use rusty_gui::prelude::*;

const GUIDE: &str = include_str!("../docs/AI-GUIDE.md");
const PAGE: &str = include_str!("../docs/site/widgets.md");

fn plain(code: &str) -> String {
    // A bar inside a table is written `\|`.
    let code = code.replace("\\|", "|");
    code.chars().filter(|c| !c.is_whitespace()).collect()
}

/// Compiles each call, and finds it in the guide as it stands here.
macro_rules! in_the_guide {
    ($($call:expr;)+) => {{
        let guide = plain(GUIDE);
        let mut missing = vec![];
        $(
            let _ = $call;
            if !guide.contains(&plain(stringify!($call))) {
                missing.push(stringify!($call));
            }
        )+
        assert!(missing.is_empty(), "The guide says it differently: {missing:#?}");
    }};
}

#[test]
fn the_calls_in_the_widget_table_compile() {
    let items = || vec![MenuItem::action("open", "Open")];
    let rows = || vec![ListRowItem::new("id", "Title")];
    let options = || ["One", "Two"];
    let theme = Theme::default_dark;
    let child = || Text::new("...");
    let page = child;
    in_the_guide! {
        IconButton::new(IconName::Plus, "Add");
        TextBox::new().with_placeholder("...").with_value("...").with_error(true);
        TextEditor::new().with_value("...");
        SearchField::new().with_placeholder("Search");
        DatePicker::new();
        Checkbox::new("Alerts").with_checked(true);
        Radio::new("Private").with_selected(true);
        Switch::new("Auto-save").with_checked(true);
        Slider::new(0.0, 100.0, 50.0).with_step(1.0);
        VerticalSlider::new(0.0, 100.0, 68.0);
        Tabs::new(vec![TabItem::new("id", "Label")]);
        DocumentTabs::new(vec![DocumentTab::new("id", "Index").with_dirty(true)]);
        MenuBar::new([("File", vec![MenuItem::action("open", "Open")])]);
        VirtualList::new(100_000, |row| format!("Row {row}"));
        DragList::new(vec![DragItem::new("id", "Title")]);
        DropZone::new("Drop files here");
        Rule::horizontal();
        TabBar::new([TabBarItem::new("Chats", IconName::Chat)]);
        Text::new("...");
        RichText::new([
            TextSpan::new("New: ").weight(FontWeight::Bold),
            TextSpan::new("Docs").link(7)
        ]);
        Card::new().with_title("...").with_subtitle("...").with_footer_text("...");
        List::new(vec![ListRowItem::new("id", "Title")]);
        Table::new(
            vec![TableColumn::new("pages", "Pages")],
            vec![TableRow::new("id", vec!["304".into()])]
        );
        Avatar::new("Ada Lovelace")
            .with_size(AvatarSize::Md)
            .with_status(AvatarStatus::Online);
        QrCode::new("https://example.com");
        Icon::new(IconName::Search);
        StatTile::new("Coverage", "84 km").with_delta(16.4);
        Bars::new(vec![0.4, 0.9]).with_label("Cores");
        ProgressBar::new(62.0, 100.0);
        Meter::new(0.62).with_label("Compute").with_value("62%");
        RingGauge::new(0.72).with_readout("72%");
        DualRing::new(0.88, 0.54);
        ProgressRing::new(None);
    }
    // These take something of the application, which the guide only names.
    let _ = ComboBox::new(options()).with_placeholder("Find a teammate");
    let _ = PickList::new(options()).with_placeholder("Choose");
    let _ = SegmentedControl::new(vec![
        SegmentOption::new("day", "Day"),
        SegmentOption::new("week", "Week"),
    ]);
    let _ = FormRow::new("Interface language", child()).with_description("...");
    let _ = ContextMenu::new(child(), items()).take_action();
    let _ = MenuButton::new("Actions", items()).take_activated();
    let _ = Scrollable::new(child());
    let _ = PaneGrid::new(child());
    let _ = SplitView::new(rows()).selected_index();
    let _ = Themer::new(child(), theme());
    let _ =
        WindowRoot::new(page()).on_event(|screen, _event| screen.set_theme(Theme::default_light()));
    let _ = Column::new()
        .push(child())
        .push_sized(child(), Sizing::fill());
    let _ = Grid::fitting(240.0).push(child());
}

/// A name in the tables is that of a function somewhere in the library.
#[test]
fn the_methods_in_the_tables_exist() {
    let mut source = String::new();
    let mut folders = vec![std::path::PathBuf::from("src")];
    while let Some(folder) = folders.pop() {
        for entry in std::fs::read_dir(folder).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                folders.push(path);
            } else if path.extension().is_some_and(|end| end == "rs") {
                source += &std::fs::read_to_string(path).unwrap();
            }
        }
    }
    let mut missing = vec![];
    let tables = GUIDE.lines().filter(|line| line.starts_with("| "));
    for code in tables.flat_map(|line| line.split('`').skip(1).step_by(2)) {
        for (at, _) in code.match_indices('(') {
            let word = |c: char| c.is_ascii_alphanumeric() || c == '_';
            let name = code[..at].rsplit(|c| !word(c)).next().unwrap_or("");
            let ours = !name.starts_with('_') && !["from_millis"].contains(&name);
            let function = name.starts_with(|c: char| c.is_ascii_lowercase()) && ours;
            if function && !source.contains(&format!("fn {name}")) {
                missing.push(format!("{name} in {code}"));
            }
        }
    }
    assert!(missing.is_empty(), "{missing:#?}");
}

/// Every widget has a named card on the Widgets page of the documentation. The page shows the
/// tables of the guide, so a widget needs a row there and its table a place on the page.
#[test]
fn every_widget_has_a_card_with_its_name() {
    let (mut group, mut table) = ("", false);
    let (mut names, mut faults) = (vec![], vec![]);
    let page = PAGE.replace('\r', ""); // A Windows checkout may end its lines with it.
    let picker = GUIDE
        .split("\n## ")
        .find(|part| part.contains("Widget Picker"));
    for line in picker.unwrap().lines() {
        if let Some(title) = line.strip_prefix("### ") {
            (group, table) = (title, false);
        } else if !line.starts_with('|') {
            table = false;
        } else if line.starts_with("| Need | ") {
            table = !line.starts_with("| Need | API");
            if table && !page.contains(&format!("```widgets\n{group}\n```")) {
                faults.push(format!("The Widgets page does not show `{group}`"));
            }
        } else if table
            && line.starts_with("| ")
            && !line.contains("| :--")
            && !line.contains("| ---")
        {
            let line = line.replace("\\|", "");
            let cell = line.split('|').nth(2).unwrap_or("");
            let mut named = false;
            for code in cell.split('`').skip(1).step_by(2) {
                named = true;
                names.extend(
                    code.split(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
                        .map(str::to_owned),
                );
            }
            if !named {
                faults.push(format!("No widget is named in {line}"));
            }
        }
    }
    // Catch omissions during ordinary cargo test, too. The docs build also checks
    // rustdoc's full list of implementations, including macro-generated widgets.
    let examples: std::collections::BTreeSet<_> = include_str!("../examples/finder/samples.rs")
        .split("!(")
        .skip(1)
        .filter_map(|args| args.trim_start().split_once(',').map(|(name, _)| name))
        .collect();
    let public = std::fs::read_to_string("src/lib.rs").unwrap();
    let public: Vec<_> = public
        .split(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
        .collect();
    let mut folders = vec![std::path::PathBuf::from("src/widgets")];
    while let Some(folder) = folders.pop() {
        for entry in std::fs::read_dir(folder).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                folders.push(path);
                continue;
            }
            for line in std::fs::read_to_string(&path).unwrap().lines() {
                let Some((start, rest)) = line.split_once(" Widget for ") else {
                    continue;
                };
                let end = rest.find(|c: char| !(c.is_ascii_alphanumeric() || c == '_'));
                let name = &rest[..end.unwrap_or(rest.len())];
                if start.starts_with("impl") && public.contains(&name) {
                    if !names.iter().any(|known| known == name) {
                        faults.push(format!("`{name}` has no row in docs/AI-GUIDE.md"));
                    }
                    if !examples.contains(name) {
                        faults.push(format!("Add `{name}` to examples/finder/samples.rs"));
                    }
                }
            }
        }
    }
    assert!(faults.is_empty(), "{faults:#?}");
}
