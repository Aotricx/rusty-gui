//! Symbol search, activation and visible rows.
mod message_support;
use message_support::*;
use rusty_gui::{AccessAction, platform::headless::HeadlessHost, prelude::*};

fn grid() -> SymbolGrid {
    SymbolGrid::new([
        SymbolItem::new("pen", "✎", "Pencil", "Tools").with_aliases(["write"]),
        SymbolItem::new("dev", "👩‍💻", "Developer", "People").with_aliases(["write code"]),
        SymbolItem::new("star", "★", "Star", "Marks"),
    ])
}

#[test]
fn grouped_search_keeps_all_words_and_returns_a_single_joined_symbol() {
    modes(|theme, width, compact| {
        let mut h = HeadlessHost::new(grid(), theme, width, 420, 2., compact);
        h.widget.set_query("WRITE dev");
        h.widget.set_group(Some("Tools"));
        assert!(h.accessibility_tree().find_by_name("No matches").is_some());
        h.widget.set_group(Some("People"));
        assert!(h.audit().is_empty(), "{:?}", h.audit());
        activate(&mut h, "Developer");
        assert_eq!(h.widget.take_picked().as_deref(), Some("dev"));
        h.press_key(Key::Enter);
        assert_eq!(h.widget.take_picked().as_deref(), Some("dev"));
        h.widget.set_query("");
        h.widget.set_group(None);
        h.widget.set_recent(["star", "missing", "star", "pen"]);
        h.widget.show_recent();
        h.layout();
        h.press_key(Key::Home);
        h.press_key(Key::ArrowRight);
        h.press_key(Key::Enter);
        assert_eq!(h.widget.take_picked().as_deref(), Some("pen"));
        let id = h.accessibility_tree().find_by_name("Star").unwrap().id;
        h.perform_accessibility_action(id, &AccessAction::Press);
        assert_eq!(h.widget.take_picked().as_deref(), Some("star"));
    })
}

#[test]
fn typing_and_enter_pick_the_first_match_and_a_blank_catalog_says_so() {
    let mut h = HeadlessHost::new(grid(), Theme::default_light(), 390, 380, 2., true);
    h.press_key(Key::Tab);
    h.type_text("code");
    h.press_key(Key::Enter);
    assert_eq!(h.widget.take_picked().as_deref(), Some("dev"));
    let mut empty = HeadlessHost::new(
        SymbolGrid::new([]),
        Theme::default_dark(),
        320,
        400,
        2.,
        true,
    );
    assert!(
        empty
            .accessibility_tree()
            .find_by_name("No symbols")
            .is_some()
    );
}

#[test]
fn a_large_catalog_only_places_visible_cells_and_search_reaches_the_end() {
    let grid = SymbolGrid::new(
        (0..100_000).map(|i| SymbolItem::new(i.to_string(), "✎", format!("Pencil {i}"), "Tools")),
    );
    let mut h = HeadlessHost::new(
        Scrollable::new(grid),
        Theme::default_dark(),
        320,
        480,
        2.,
        true,
    );
    let tree = h.accessibility_tree();
    assert!(tree.iter().count() < 100);
    assert!(tree.find_by_name("Pencil 0").is_some());
    assert!(h.audit().is_empty(), "{:?}", h.audit());
    let ctx = UiContext {
        theme: &h.theme,
        focused: None,
        compact: true,
        scale_factor: 2.,
        focus_visible: false,
    };
    h.widget.scroll_by(0., f32::MAX, &ctx);
    assert!(
        h.accessibility_tree()
            .find_by_name("Pencil 99999")
            .is_some()
    );
    assert!(h.audit().is_empty(), "{:?}", h.audit());
    h.widget.child.set_query("99999");
    activate(&mut h, "Pencil 99999");
    assert_eq!(h.widget.child.take_picked().as_deref(), Some("99999"));
}

#[test]
fn moving_down_uses_the_current_column_count_and_shows_the_name() {
    let grid = SymbolGrid::new(
        (0..50).map(|i| SymbolItem::new(i.to_string(), "✎", format!("Pencil {i}"), "Tools")),
    );
    let mut h = HeadlessHost::new(grid, Theme::default_dark(), 320, 720, 2., false);
    let tree = h.accessibility_tree();
    let first = tree.find_by_name("Pencil 0").unwrap().bounds;
    let next = tree
        .iter()
        .find(|n| n.label.starts_with("Pencil") && n.bounds.y > first.y)
        .unwrap();
    activate(&mut h, "Pencil 0");
    h.press_key(Key::ArrowDown);
    assert!(h.audit().is_empty(), "{:?}", h.audit());
    let tree = h.accessibility_tree();
    assert!(
        tree.iter()
            .any(|n| n.access_role == rusty_gui::AccessRole::Tooltip && n.label == next.label)
    );
    h.press_key(Key::Enter);
    assert_eq!(h.widget.take_picked().as_deref(), Some("0"));
    assert_eq!(
        h.widget.take_picked().as_deref(),
        next.label.strip_prefix("Pencil ")
    );
}

#[test]
fn reordering_recent_symbols_keeps_the_keyboard_choice() {
    let mut symbols = grid();
    symbols.set_recent(["pen", "star"]);
    symbols.show_recent();
    let mut h = HeadlessHost::new(symbols, Theme::default_light(), 320, 380, 2., true);
    h.press_key(Key::Tab);
    h.press_key(Key::ArrowDown);
    h.press_key(Key::ArrowRight);
    h.widget.set_recent(["dev", "pen", "star"]);
    h.layout();
    h.press_key(Key::Enter);
    assert_eq!(h.widget.take_picked().as_deref(), Some("star"));
}
