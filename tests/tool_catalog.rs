//! Behavior, accessibility and geometry of `ToolCatalog`.
#[path = "support_workbench/mod.rs"]
mod support;
use rusty_gui::prelude::*;
use rusty_gui::{AccessRole, Toggled};
use support::*;

fn tools() -> Vec<CatalogTool> {
    vec![
        CatalogTool::new("read_file", "Files", "Read file")
            .with_about("Reads a file of the project")
            .with_permission(ToolPermission::Allow),
        CatalogTool::new("write_file", "Files", "Write file")
            .with_about("Changes or creates a file")
            .with_effect(ToolEffect::Changes),
        CatalogTool::new("delete_file", "Files", "Delete file")
            .with_about("Removes a file for good")
            .with_effect(ToolEffect::Destroys)
            .with_permission(ToolPermission::Block)
            .with_locked("Set by your organization"),
        CatalogTool::new("search_web", "Web", "Search the web")
            .with_about("Sends the search words to another service")
            .with_effect(ToolEffect::Sends)
            .with_permission(ToolPermission::Allow),
        CatalogTool::new("open_page", "Web", "Open page")
            .with_about("Now also fills in forms")
            .with_effect(ToolEffect::Sends)
            .with_changed(true),
    ]
}
fn catalog() -> ToolCatalog {
    ToolCatalog::new(tools())
}

#[test]
fn audits_in_every_theme_size_and_state() {
    audit_all("tools", catalog);
    audit_all("folded", || catalog().with_folded("Files"));
    audit_all("search", || catalog().with_query("page"));
    audit_all("nothing found", || catalog().with_query("zzz"));
    audit_all("empty", || ToolCatalog::new(vec![]));
    audit_all("extreme", || {
        ToolCatalog::new(
            (0..150)
                .map(|i| {
                    CatalogTool::new(
                        format!("{i}"),
                        "server ".repeat(1 + i % 3 * 30),
                        "name ".repeat(50),
                    )
                    .with_about("about ".repeat(300))
                    .with_effect(ToolEffect::Destroys)
                    .with_changed(true)
                    .with_locked("because ".repeat(40))
                })
                .collect(),
        )
    });
}

#[test]
fn a_permission_is_set_by_pointer_keyboard_and_assistive_press() {
    let mut h = host(catalog());
    assert_eq!(
        h.widget.permission("write_file"),
        Some(ToolPermission::Ask),
        "new tools ask first"
    );
    click_on(&mut h, "Write file: Allow");
    assert_eq!(
        h.widget.take_event(),
        Some(ToolCatalogEvent::Changed(
            "write_file".into(),
            ToolPermission::Allow
        ))
    );
    let on = node(&mut h, "Write file: Allow");
    assert_eq!(on.access_role, AccessRole::Radio);
    assert_eq!(on.states.checked, Some(Toggled::True));
    // Tab reaches one option per tool; Left and Right walk the options, Enter picks one.
    keys(&mut h, &[Key::ArrowRight, Key::ArrowRight, Key::Enter]);
    assert_eq!(
        h.widget.permission("write_file"),
        Some(ToolPermission::Block)
    );
    assistive_press(&mut h, "Write file: Ask");
    assert_eq!(h.widget.permission("write_file"), Some(ToolPermission::Ask));
}

#[test]
fn arrows_move_focus_without_giving_permission() {
    let mut h = host(catalog());
    click_on(&mut h, "Write file: Ask");
    while h.widget.take_event().is_some() {}
    keys(&mut h, &[Key::ArrowLeft]);
    assert_eq!(h.widget.permission("write_file"), Some(ToolPermission::Ask));
    assert_eq!(h.widget.take_event(), None);
}

#[test]
fn a_group_is_set_at_once_except_for_locked_tools() {
    let mut h = host(catalog());
    click_on(&mut h, "All of Files: Block");
    assert_eq!(
        h.widget.permission("read_file"),
        Some(ToolPermission::Block)
    );
    click_on(&mut h, "All of Files: Allow");
    assert_eq!(
        h.widget.permission("write_file"),
        Some(ToolPermission::Allow)
    );
    assert_eq!(
        h.widget.permission("delete_file"),
        Some(ToolPermission::Block),
        "locked"
    );
    let mut last = None;
    while let Some(e) = h.widget.take_event() {
        last = Some(e);
    }
    assert_eq!(
        last,
        Some(ToolCatalogEvent::GroupChanged(
            "Files".into(),
            ToolPermission::Allow
        ))
    );
    let locked = node(&mut h, "Delete file: Allow");
    assert!(locked.states.disabled);
    click_on(&mut h, "Delete file: Allow");
    assert_eq!(
        h.widget.permission("delete_file"),
        Some(ToolPermission::Block)
    );
}

#[test]
fn a_tool_that_changed_since_it_was_allowed_asks_to_be_looked_at() {
    let mut h = host(catalog());
    assert!(
        find(&mut h, "Changed since you last decided").is_some(),
        "{:?}",
        names(&mut h)
    );
    assert!(find(&mut h, "2 allowed, 2 ask first, 1 blocked, 1 to look at").is_some());
    click_on(&mut h, "Open page: Ask");
    assert!(
        find(&mut h, "Changed since you last decided").is_none(),
        "a decision settles it"
    );
}

#[test]
fn searching_and_folding() {
    let mut h = host(catalog());
    focus(&mut h);
    type_text(&mut h, "form");
    fit(&mut h);
    assert_eq!(h.widget.visible_ids(), ["open_page"]);
    keys(&mut h, &[Key::Escape]);
    fit(&mut h);
    assert_eq!(h.widget.visible_ids().len(), 5);
    click_on(&mut h, "Files, 3 tools");
    assert_eq!(h.widget.visible_ids(), ["search_web", "open_page"]);
    assert_still(&mut h);
    assert_gpu(&mut h);
}

#[test]
fn a_group_decision_under_a_search_leaves_hidden_tools_alone() {
    let mut h = host(catalog().with_query("read"));
    click_on(&mut h, "Found in Files: Block");
    assert_eq!(
        h.widget.take_event(),
        Some(ToolCatalogEvent::Changed(
            "read_file".into(),
            ToolPermission::Block
        ))
    );
    assert_eq!(h.widget.take_event(), None);
    assert_eq!(h.widget.permission("write_file"), Some(ToolPermission::Ask));
    assert!(find(&mut h, "Files, 1 of 3 tools").is_some());
}

#[test]
fn another_list_does_not_move_the_focus_to_another_permission() {
    let mut h = host(catalog());
    click_on(&mut h, "Read file: Ask");
    let id = node(&mut h, "Read file: Ask").id;
    while h.widget.take_event().is_some() {}
    let wipe = CatalogTool::new("wipe", "Files", "Wipe disk").with_effect(ToolEffect::Destroys);
    let mut more = vec![wipe];
    more.extend(tools());
    h.widget.set_tools(more);
    fit(&mut h);
    assert_eq!(node(&mut h, "Read file: Ask").id, id);
    keys(&mut h, &[Key::ArrowLeft, Key::Enter]);
    assert_eq!(h.widget.permission("wipe"), Some(ToolPermission::Ask));
    // The tool with the focus goes away: Enter belongs to nobody.
    h.widget
        .set_tools(vec![CatalogTool::new("wipe", "Files", "Wipe disk")]);
    fit(&mut h);
    while h.widget.take_event().is_some() {}
    keys(&mut h, &[Key::Enter, Key::Character(' ')]);
    assert_eq!(h.widget.take_event(), None);
    assert_eq!(h.widget.permission("wipe"), Some(ToolPermission::Ask));
}

#[test]
fn an_id_counts_once_and_nothing_is_nameless() {
    let mut twice = tools();
    twice.push(CatalogTool::new("read_file", "Files", ""));
    let mut h = host(ToolCatalog::new(twice));
    assert_distinct(&mut h);
    assert_eq!(h.widget.visible_ids().len(), 5);
    assert!(find(&mut h, "Unnamed tool: Allow").is_some());
}
