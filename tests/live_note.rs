//! Reading, editing and switching modes on a single page.
#![allow(clippy::unwrap_used)]
#[path = "common/finger.rs"]
mod finger;
use rusty_gui::{
    platform::{headless::HeadlessHost, portable::TouchFeel},
    prelude::Sizing,
    *,
};
type Host = HeadlessHost<LiveNote>;
const NOTE: &str = "# Research\r\n\r\nRead [guide](https://example.com).\r\n\r\n- [ ] Review\r\n\r\nA|B\r\n-|-\r\n1|2\r\n\r\n:::keep　";
fn host(s: &str) -> Host {
    let mut h = HeadlessHost::new(
        LiveNote::new(SourceBlocks::parse(s)),
        Theme::default_dark(),
        390,
        600,
        2.,
        false,
    );
    h.layout();
    h
}
fn pointer(h: &mut Host, from: Point, to: Point) {
    let button = MouseButton::Left;
    let modifiers = Modifiers::default();
    h.dispatch(&Event::PointerDown {
        pos: from,
        button,
        modifiers,
    });
    h.dispatch(&Event::PointerMove(to));
    h.dispatch(&Event::PointerUp {
        pos: to,
        button,
        modifiers,
    });
    h.layout();
}
#[test]
fn selection_link_task_and_plain_click_are_distinct() {
    let mut h = host(NOTE);
    let r = h.layout().children[0].bounds;
    let at = Point::new(r.x + 10., r.center().y);
    pointer(&mut h, at, Point::new(at.x + 68., at.y));
    assert!(h.widget.selected_text().is_some());
    assert_eq!(h.widget.selection(), None);
    h.click_on("guide").unwrap();
    assert_eq!(
        h.widget.take_activated_link().as_deref(),
        Some("https://example.com")
    );
    h.click_on("Review").unwrap();
    assert_eq!(h.widget.source(), NOTE.replace("[ ]", "[x]"));
    assert_eq!(h.widget.take_edit().unwrap().text(), "x");
    assert_eq!(h.widget.selection(), None);
    pointer(&mut h, at, at);
    assert!(h.widget.selection().is_some());
    assert!(h.accessibility_tree().find_by_name("Edit block").is_some());
}
#[test]
fn raw_and_live_share_one_source_and_caret_next_to_a_table() {
    let mut h = host(NOTE);
    h.focused = Some(h.widget.id());
    let i = NOTE.find("1|2").unwrap() + 1;
    assert!(h.widget.activate_at(i));
    h.layout();
    h.type_text("0");
    assert_eq!(h.widget.take_edit().unwrap().range(), i..i);
    h.widget.set_mode(NoteMode::Raw);
    h.layout();
    assert_eq!(h.widget.selection(), Some(i + 1..i + 1));
    h.type_text("9");
    h.widget.set_mode(NoteMode::Live);
    assert_eq!(h.widget.selection(), Some(i + 2..i + 2));
    assert_eq!(h.widget.source(), NOTE.replace("1|2", "109|2"));
}
#[test]
fn reader_keeps_links_but_rejects_editing_including_assistive_actions() {
    let mut h = host(NOTE);
    h.widget.set_mode(NoteMode::Reader);
    let task = h.accessibility_tree().find_by_name("Review").unwrap().id;
    h.perform_accessibility_action(task, &AccessAction::Press);
    h.click_on("Review").unwrap();
    h.click_on("guide").unwrap();
    assert!(h.widget.take_activated_link().is_some());
    assert!(!h.widget.activate_at(0));
    h.press_key(Key::Enter);
    h.type_text("draft");
    assert_eq!(h.widget.source(), NOTE);
    assert!(h.widget.take_edit().is_none());
}
#[test]
fn a_tap_on_empty_space_appends_only_when_typing() {
    for text in ["", "One\r\n"] {
        let mut f = finger::Finger::new(LiveNote::new(SourceBlocks::parse(text)), TouchFeel::Ios);
        f.tap(60., 140.);
        f.wait(8);
        let h = &mut f.app.host;
        assert_eq!(h.widget.source(), text);
        assert_eq!(h.widget.selection(), Some(text.len()..text.len()));
        h.type_text("New");
        assert_eq!(
            h.widget.source(),
            if text.is_empty() {
                "New"
            } else {
                "One\r\n\r\nNew"
            }
        );
    }
}
#[test]
fn only_visible_rows_are_built_and_the_last_caret_is_revealed() {
    let mut h = host(&"- row\n".repeat(100_000));
    assert!(h.layout().children.len() < 50);
    h.focused = Some(h.widget.id());
    assert!(h.widget.activate_at(h.widget.source().len() - 1));
    h.layout();
    assert!(
        h.viewport()
            .contains(h.widget.ime_cursor_rect(&h.context()).unwrap().center())
    );
}
#[test]
fn reading_and_editing_fit_both_themes_and_both_target_sizes() {
    for theme in [Theme::default_light(), Theme::default_dark()] {
        for compact in [false, true] {
            let mut h = host(NOTE);
            h.theme = theme.clone();
            h.width = 320;
            h.compact = compact;
            for mode in [NoteMode::Reader, NoteMode::Live, NoteMode::Raw] {
                h.widget.set_mode(mode);
                if mode == NoteMode::Live {
                    let block = h.layout().children[0].id;
                    assert!(
                        h.perform_accessibility_action(block, &AccessAction::Press)
                            .handled
                    );
                }
                assert!(h.audit().is_empty(), "{:?}", h.audit());
            }
        }
    }
}

#[test]
fn selecting_a_rendered_paragraph_leaves_the_previous_editor() {
    let mut h = host("First line\n\nAnother paragraph");
    h.focused = Some(h.widget.id());
    h.widget.activate_at(0);
    h.type_text("New ");
    let row = h.layout().children[1].bounds;
    let p = Point::new(row.x + 10., row.center().y);
    pointer(&mut h, p, Point::new(p.x + 90., p.y));
    assert!(h.widget.selected_text().is_some());
    h.type_text("x");
    assert_eq!(h.widget.source(), "New First line\n\nAnother paragraph");
}

#[test]
fn composing_does_not_publish_temporary_bytes() {
    let mut h = host("a\r\n\r\n:::tail");
    h.focused = Some(h.widget.id());
    h.widget.activate_at(1);
    h.layout();
    h.dispatch(&Event::Ime(ImeEvent::Preedit {
        text: "e".into(),
        selection: None,
        replacement: None,
    }));
    assert!(h.widget.take_edit().is_none());
    assert!(!h.widget.format(FormatStyle::Bold));
    h.dispatch(&Event::Ime(ImeEvent::Commit {
        text: "é".into(),
        replacement: None,
    }));
    assert_eq!(h.widget.source(), "aé\r\n\r\n:::tail");
    assert_eq!(h.widget.take_edit().unwrap().text(), "é");
}

#[test]
fn removing_a_heading_marker_does_not_duplicate_the_merged_paragraph() {
    let mut h = host("Introduction\n# Second\n\nLast");
    h.focused = Some(h.widget.id());
    h.widget.activate_at(13);
    h.layout();
    h.press_key(Key::Delete);
    h.press_key(Key::Delete);
    assert_eq!(h.widget.source(), "Introduction\nSecond\n\nLast");
    assert_eq!(h.widget.selection(), Some(13..13));
    let tree = h.accessibility_tree();
    assert!(tree.find_by_name("Introduction Second").is_none());
    assert!(tree.find_by_name("Last").is_some());
}

#[test]
fn undo_and_redo_keep_the_insertion_point_among_repeated_letters() {
    let mut h = host("book");
    h.focused = Some(h.widget.id());
    h.widget.activate_at(1);
    h.layout();
    h.type_text("o");
    assert_eq!(h.widget.selection(), Some(2..2));
    assert!(h.widget.undo());
    assert_eq!(h.widget.selection(), Some(1..1));
    assert!(h.widget.redo());
    h.type_text("!");
    assert_eq!(h.widget.source(), "bo!ook");
}
#[test]
fn a_search_marks_its_place_and_leaves_the_keyboard_where_it_is() {
    let far = format!(
        "{NOTE}\n\n{}The lamps come on Thursday.\n",
        "More words.\n\n".repeat(80)
    );
    let mut h = host(&far);
    let at = far.find("lamps").unwrap();
    assert!(h.widget.select_bytes(at..at + 5));
    h.layout();
    assert_eq!(h.widget.selected_text(), Some("lamps"));
    assert_eq!(h.widget.source(), far);
    let shown = h.layout();
    let shown = shown
        .children
        .iter()
        .any(|n| n.label.contains("Edit block"));
    assert!(shown, "the page goes there");
    // A page to read goes there as well, and marks nothing.
    h.widget.set_mode(NoteMode::Reader);
    assert!(h.widget.select_bytes(at..at + 5));
    let page = h.layout();
    assert!(page.children.iter().any(|n| {
        n.label.contains("lamps")
            || n.semantics
                .as_ref()
                .is_some_and(|s| format!("{s:?}").contains("lamps"))
    }));
    assert!(!h.widget.select_bytes(far.len()..far.len() + 1));
}
#[test]
fn tab_reaches_a_page_without_links_and_an_empty_one() {
    for source in ["", "Only words.\n\nAnd more of them."] {
        let note = shared(LiveNote::new(SourceBlocks::parse(source)));
        let page = Column::new()
            .push(Button::new("Delete"))
            .push_sized(note.clone(), Sizing::fill());
        let root = WindowRoot::new(page);
        let mut h = HeadlessHost::new(root, Theme::default_light(), 390, 600, 2., true);
        h.layout();
        h.press_key(Key::Tab);
        h.press_key(Key::Tab);
        assert!(h.audit().is_empty(), "{:#?}", h.audit());
        h.press_key(Key::Enter);
        h.type_text("New ");
        assert_eq!(note.borrow().source(), format!("New {source}"));
    }
}

#[test]
fn a_block_chosen_after_a_slash_replaces_the_slash_and_is_undone_at_once() {
    let note = shared(LiveNote::new(SourceBlocks::parse("Tides\n\nFerry\n")));
    let field = Completion::new(note.clone());
    let mut h = HeadlessHost::new(field, Theme::default_dark(), 640, 480, 2., false);
    h.focused = Some(h.widget.id());
    note.borrow_mut().activate_at(12);
    h.layout();
    h.press_key(Key::Enter);
    h.type_text("/tab");
    let range = note.borrow().leading_query('/').unwrap();
    assert_eq!(&note.borrow().source()[range.clone()], "/tab");
    let token = h.widget.begin(range).unwrap();
    assert!(
        h.widget
            .supply(token, vec![CompletionItem::new("table", "Table")])
    );
    h.layout();
    assert!(h.widget.overlay_bounds().is_some());
    h.press_key(Key::Enter);
    let chosen = h.widget.take_intent().unwrap();
    let table = "| Time | Boat |\n| --- | --- |\n";
    let typed = note.borrow().source().to_owned();
    assert!(
        note.borrow_mut()
            .insert_block(chosen.range.clone(), table, 2..6)
    );
    h.layout();
    // The line above would have become a part of the table.
    assert!(
        note.borrow()
            .source()
            .contains(&format!("Ferry\n\n{table}"))
    );
    h.type_text("Hour");
    assert!(note.borrow().source().contains("| Hour | Boat |"));
    while note.borrow().source() != typed {
        assert!(note.borrow_mut().undo());
    }
    // The answer to an older question changes nothing.
    assert!(!h.widget.supply(token, vec![CompletionItem::new("a", "A")]));
}

#[test]
fn a_slash_asks_for_a_block_only_at_the_beginning_of_a_line() {
    for (text, asks) in [
        ("/", true),
        ("Tides\n/li", true),
        ("and/or", false),
        ("```\n/bin", false),
        ("    /four", false),
    ] {
        let mut note = LiveNote::new(SourceBlocks::parse(text));
        assert!(note.activate_at(text.len()));
        assert_eq!(note.leading_query('/').is_some(), asks, "{text}");
    }
}
