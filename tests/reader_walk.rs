//! What a screen reader says has to follow what a person sees: an arrow key that moves the marked
//! row, point or day moves the reader too, or changes what it says of the control.
#[path = "../examples/gallery.rs"]
pub mod gallery;
use gallery::{GalleryApp, SECTIONS};
use rusty_gui::platform::headless::HeadlessHost;
use rusty_gui::syntax::Lang;
use rusty_gui::widgets::*;
use rusty_gui::*;

/// Pages with something that moves by itself, so their picture says nothing about a key.
const MOVING: [&str; 3] = ["characters", "media", "voice"];

fn press<W: Widget>(h: &mut HeadlessHost<W>, key: Key) {
    h.dispatch(&Event::KeyDown {
        key,
        modifiers: Modifiers::default(),
        keypad: false,
    });
    wait(h);
}

fn wait<W: Widget>(h: &mut HeadlessHost<W>) {
    for _ in 0..3 {
        h.dispatch(&Event::Tick { dt_ms: 16. });
    }
    h.layout();
}

/// Whether the picture changes within two seconds without a key, as while a recording plays or a
/// heart beats.
fn moves<W: Widget>(h: &mut HeadlessHost<W>) -> bool {
    let before = h.render().data;
    (0..40).any(|_| {
        wait(h);
        before != h.render().data
    })
}

fn still() -> Theme {
    let mut theme = Theme::default_light();
    theme.motion.reduced = true;
    theme
}

/// The role and name of the control with the keyboard, and all a reader knows of it, with what
/// parts that speak by themselves say.
fn told<W: Widget>(h: &mut HeadlessHost<W>) -> (AccessRole, String, String) {
    let tree = h.accessibility_tree();
    let Some(n) = tree.focused() else {
        return (AccessRole::Group, String::new(), String::new());
    };
    let spoken: Vec<_> = tree
        .iter()
        .filter(|n| n.live != LivePoliteness::Off)
        .map(|n| (&n.label, &n.value))
        .collect();
    let all = format!(
        "{:?} {:?} {:?} {:?} {:?} {spoken:?}",
        n.id, n.label, n.value, n.states, n.text_selection
    );
    (n.access_role, n.label.clone(), all)
}

/// Goes through a page with Tab and presses the arrows on every control, as it is and opened with
/// Enter. Answers where the picture changed and the reader heard nothing, and how many it met.
fn walk(section: &'static str) -> (usize, Vec<String>) {
    let page = GalleryApp::new(section, ThemeMode::Light);
    let mut h = HeadlessHost::new(page, still(), 900, 1400, 1., false);
    h.layout();
    let mut silent = Vec::new();
    let mut seen = std::collections::HashSet::new();
    let mut visits = std::collections::HashMap::new();
    let mut again = 0;
    while again < 7 {
        press(&mut h, Key::Tab);
        let (role, name, all) = told(&mut h);
        let mine = SECTIONS.iter().any(|(_, a, b)| name == *a || name == *b);
        if role == AccessRole::Tab && mine || name.ends_with(" mode") {
            // The head of the gallery leads to another page.
            again += usize::from(!seen.insert(all));
            continue;
        }
        // A calendar stands on another day after each round, without an end.
        let id = all.split(' ').next().unwrap_or_default().to_owned();
        let visited = visits.entry(id).or_insert(0);
        *visited += 1;
        if !seen.insert(all) || *visited > 8 {
            again += 1;
            continue;
        }
        for open in [false, true] {
            if open {
                press(&mut h, Key::Enter);
            }
            for key in [Key::ArrowDown, Key::ArrowRight] {
                let (before, was) = (h.render().data, told(&mut h));
                press(&mut h, key);
                let (after, now) = (h.render().data, told(&mut h));
                // Past the last control the page itself has the keyboard.
                let scrolls = matches!(
                    now.0,
                    AccessRole::ScrollArea | AccessRole::Document | AccessRole::Group
                );
                if before != after && was.2 == now.2 && !scrolls && !moves(&mut h) {
                    silent.push(format!(
                        "{section}: {role:?} {name:?}, open {open}, {key:?} at {:?}",
                        was.1
                    ));
                }
            }
            if open {
                press(&mut h, Key::Escape);
            }
        }
    }
    (seen.len(), silent)
}

#[test]
fn arrows_move_the_reader_with_the_picture() {
    let pages = SECTIONS.iter().filter(|(id, ..)| !MOVING.contains(id));
    let shelves = [
        "glance-body",
        "glance-home",
        "glance-time",
        "glance-free",
        "glance-work",
        "glance-daily",
        "glance-board",
    ];
    let pages: Vec<_> = pages
        .map(|&(id, ..)| id)
        .chain(shelves)
        .map(|id| std::thread::spawn(move || walk(id)))
        .collect();
    let mut met = 0;
    let mut silent = Vec::new();
    for page in pages {
        let (count, found) = page.join().expect("page");
        met += count;
        silent.extend(found);
    }
    assert!(met > 100, "{met} controls");
    assert!(silent.is_empty(), "silent:\n{}", silent.join("\n"));
}

/// An open list has a mark of its own beside the chosen row, and the reader follows the mark.
#[test]
fn an_open_pick_list_says_each_row_the_arrows_reach() {
    let list = PickList::new(["Bergen", "Seville", "Zagreb"]);
    let id = list.id();
    let mut h = HeadlessHost::new(list, still(), 400, 400, 1., false);
    h.layout();
    h.focused = Some(id);
    press(&mut h, Key::Enter);
    for (at, name) in [(2, "Seville"), (3, "Zagreb")] {
        press(&mut h, Key::ArrowDown);
        let tree = h.accessibility_tree();
        let row = tree.focused().expect("row");
        assert_eq!((row.label.as_str(), row.place), (name, Some((at, 3))));
    }
}

/// The ring of a code lies around one box of it. The reader hears the field and not the window.
#[test]
fn a_code_field_is_named_while_one_box_of_it_has_the_ring() {
    let form = Column::new()
        .push(TextBox::new().with_label("Name"))
        .push(CodeInput::new(6).with_label("Code"));
    let id = form.id();
    let mut h = HeadlessHost::new(form, still(), 500, 300, 1., false);
    h.layout();
    h.focused = Some(id);
    press(&mut h, Key::Tab);
    press(&mut h, Key::Tab);
    assert_eq!(told(&mut h).1, "Code");
}

/// Tab indents code, so without a mouse there has to be another way out.
#[test]
fn escape_and_tab_leave_a_code_editor() {
    let editor = CodeEditor::new("fn main() {}", Lang::Rust);
    let id = editor.id();
    let mut h = HeadlessHost::new(editor, still(), 500, 300, 1., false);
    h.layout();
    h.focused = Some(id);
    let tab = |h: &mut HeadlessHost<CodeEditor>, shift| {
        let modifiers = Modifiers {
            shift,
            ..Modifiers::default()
        };
        h.dispatch(&Event::KeyDown {
            key: Key::Tab,
            modifiers,
            keypad: false,
        })
    };
    assert!(tab(&mut h, false).handled, "it indents");
    let indented = h.widget.text().to_owned();
    for shift in [false, true] {
        press(&mut h, Key::Escape);
        assert!(!tab(&mut h, shift).handled, "it leaves");
        assert_eq!(h.widget.text(), indented);
    }
    assert!(tab(&mut h, false).handled, "only right after Escape");
    let tree = h.accessibility_tree();
    let said = tree.find(id).and_then(|n| n.description.clone());
    assert!(said.is_some_and(|text| text.contains("Escape")));
}

/// A long list has only the rows in view in the tree, but says how long it is.
#[test]
fn rows_say_their_place_and_level() {
    let files = FileNode::folder("src", vec![FileNode::file("main.rs")]).with_expanded(true);
    let tree = FileTree::new(vec![files, FileNode::file("README.md")]);
    let mut h = HeadlessHost::new(tree, still(), 400, 400, 1., false);
    let tree = h.accessibility_tree();
    let at = |name| {
        let row = tree.find_by_name(name).expect("row");
        (row.level, row.place)
    };
    assert_eq!(at("src"), (Some(1), Some((1, 3))));
    assert_eq!(at("main.rs"), (Some(2), Some((2, 3))));
    let long = VirtualList::new(5000, |i| format!("Row {i}"));
    let mut h = HeadlessHost::new(long, still(), 400, 400, 1., false);
    let tree = h.accessibility_tree();
    let row = tree.find_by_name("Row 3").expect("row");
    assert_eq!(row.place, Some((4, 5000)));
}

/// VoiceOver and Narrator said nothing of what a command printed.
#[test]
fn a_terminal_says_what_came_in_once_a_command_was_sent() {
    let mut h = HeadlessHost::new(Terminal::new(), Theme::default_dark(), 600, 200, 1., false);
    h.focused = Some(h.widget.id());
    h.widget.feed_bytes(b"$ ");
    let mut before = h.accessibility_tree();
    let mut said = |h: &mut HeadlessHost<Terminal>, bytes: &str| {
        h.widget.feed_bytes(bytes.as_bytes());
        let after = h.accessibility_tree();
        let news = diff_trees(&before, &after)
            .into_iter()
            .filter_map(|c| match c {
                AccessibilityChange::Announcement { text, .. } => Some(text),
                _ => None,
            });
        let news = news.collect::<Vec<_>>().join(" / ");
        before = after;
        news
    };
    let many: String = (1..60).map(|n| format!("line {n}\r\n")).collect();
    for (bytes, news) in [
        ("l", ""),
        ("s", ""),
        ("\r\nCargo.toml  src\r\n$ ", "Cargo.toml  src\n$"),
        ("make\r\n", "make"),
        ("Compiling", "Compiling"),
        (" atlas\r\n", "atlas"),
        ("10%", "10%"),
        ("\r20%", ""),
        ("\r\nDone\r\n$ ", "Done\n$"),
        ("cargo test", "cargo test"),
        ("\r\n", ""),
    ] {
        assert_eq!(said(&mut h, bytes), news, "after {bytes:?}");
    }
    // More than fits: what stands there now, and then only what is new.
    assert!(said(&mut h, &many).ends_with("line 58\nline 59"));
    assert_eq!(said(&mut h, "Ready\r\n$ "), "Ready\n$");
    // A program that has the screen for itself and draws it again.
    let bar = |n: usize| format!("\x1b[?1049h\x1b[2J\x1b[HTasks\r\nPID  COMMAND\r\n{n} cargo\r\n");
    said(&mut h, &bar(1));
    assert_eq!(said(&mut h, &bar(2)), "");
}

/// A program gives the keyboard a new place only when no control shows it any more.
#[test]
fn a_program_can_ask_which_control_has_the_keyboard() {
    let page = Column::new()
        .push(Button::new("Send"))
        .push(TextBox::new().with_label("Name"));
    let mut h = HeadlessHost::new(page, still(), 300, 200, 1., false);
    let asked = |h: &mut HeadlessHost<Column>| {
        let layout = h.layout();
        let id = rusty_gui::input::focused_control(&h.widget, &layout, &h.context())?;
        h.accessibility_tree().find(id).map(|n| n.label.clone())
    };
    h.focused = Some(h.widget.id());
    assert_eq!(asked(&mut h), None);
    press(&mut h, Key::Tab);
    assert_eq!(asked(&mut h).as_deref(), Some("Send"));
    press(&mut h, Key::Tab);
    assert_eq!(asked(&mut h).as_deref(), Some("Name"));
    // The page still has the keyboard, but nothing on it.
    h.widget = Column::new().push(Text::new("Sent"));
    h.focused = Some(h.widget.id());
    assert_eq!(asked(&mut h), None);
}
