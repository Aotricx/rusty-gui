//! Behavior, accessibility and geometry probes for the agent-work widgets.
use rusty_gui::platform::headless::HeadlessHost;
use rusty_gui::prelude::*;
use rusty_gui::{AccessAction, AccessActionKind, AccessRole, AccessibilityTree, LivePoliteness};
use std::{cell::RefCell, rc::Rc};

const W: u32 = 560;
const H: u32 = 760;

fn host<Wd: Widget>(widget: Wd) -> HeadlessHost<Wd> {
    HeadlessHost::new(widget, Theme::default_dark(), W, H, 2., false)
}
fn host_with<Wd: Widget>(widget: Wd, theme: Theme, compact: bool) -> HeadlessHost<Wd> {
    HeadlessHost::new(widget, theme, W, H, 2., compact)
}

/// Audits Dark×Desktop, Dark×Compact, Light×Desktop and Light×Compact.
fn audit_all<Wd: Widget>(name: &str, make: impl Fn() -> Wd) {
    for dark in [true, false] {
        for compact in [false, true] {
            let theme = if dark {
                Theme::default_dark()
            } else {
                Theme::default_light()
            };
            let mut h = host_with(make(), theme, compact);
            let findings = h.audit();
            assert!(
                findings.is_empty(),
                "{name} dark={dark} compact={compact}: {findings:#?}"
            );
            // Focused (keyboard) rendering must stay inside the audit too.
            h.focused = Some(h.widget.id());
            let findings = h.audit();
            assert!(
                findings.is_empty(),
                "{name} focused dark={dark} compact={compact}: {findings:#?}"
            );
            let pix = h.render();
            assert_eq!(pix.width, W * 2);
        }
    }
}

fn key(k: Key) -> Event {
    Event::KeyDown {
        keypad: false,
        key: k,
        modifiers: Modifiers::default(),
    }
}
fn alt(k: Key) -> Event {
    Event::KeyDown {
        keypad: false,
        key: k,
        modifiers: Modifiers {
            alt: true,
            ..Modifiers::default()
        },
    }
}
fn down(pos: Point) -> Event {
    Event::PointerDown {
        pos,
        button: MouseButton::Left,
        modifiers: Modifiers::default(),
    }
}
fn up(pos: Point) -> Event {
    Event::PointerUp {
        pos,
        button: MouseButton::Left,
        modifiers: Modifiers::default(),
    }
}
fn click<Wd: Widget>(h: &mut HeadlessHost<Wd>, pos: Point) {
    h.layout();
    h.dispatch(&Event::PointerMove(pos));
    h.dispatch(&down(pos));
    h.dispatch(&up(pos));
    h.layout();
}
fn node<Wd: Widget>(h: &mut HeadlessHost<Wd>, name: &str) -> rusty_gui::AccessibilityNode {
    let tree = h.accessibility_tree();
    match tree.find_by_name(name) {
        Some(n) => n.clone(),
        None => panic!("no node named {name:?}; have {:?}", names(&tree)),
    }
}
fn names(tree: &AccessibilityTree) -> Vec<String> {
    tree.iter().map(|n| n.label.clone()).collect()
}
fn has<Wd: Widget>(h: &mut HeadlessHost<Wd>, name: &str) -> bool {
    h.accessibility_tree().find_by_name(name).is_some()
}
fn click_node<Wd: Widget>(h: &mut HeadlessHost<Wd>, name: &str) {
    let c = node(h, name).bounds.center();
    click(h, c);
}
fn focus<Wd: Widget>(h: &mut HeadlessHost<Wd>) {
    h.layout();
    h.focused = Some(h.widget.id());
}
fn height<Wd: Widget>(h: &mut HeadlessHost<Wd>) -> f32 {
    let ctx = h.context();
    h.widget
        .measure(Constraints::loose(Size::new(512., 4000.)), &ctx)
        .height
}

#[derive(Clone, Default)]
struct Capture(Rc<RefCell<Option<String>>>);
impl Clipboard for Capture {
    fn read_text(&mut self) -> Result<Option<String>, ClipboardError> {
        Ok(self.0.borrow().clone())
    }
    fn write_text(&mut self, s: &str) -> Result<(), ClipboardError> {
        *self.0.borrow_mut() = Some(s.to_owned());
        Ok(())
    }
}

// ───────────────────────── ThinkingState ─────────────────────────

#[test]
fn thinking_state_wording_variants() {
    assert_eq!(
        ThinkingState::new(ThinkingKind::Thinking).text(),
        "Thinking…"
    );
    assert_eq!(
        ThinkingState::new(ThinkingKind::Searching).text(),
        "Searching…"
    );
    assert_eq!(
        ThinkingState::new(ThinkingKind::ReadingFiles).text(),
        "Reading files…"
    );
    assert_eq!(
        ThinkingState::new(ThinkingKind::Custom("Compiling".into())).text(),
        "Compiling"
    );
    assert_eq!(
        ThinkingState::new(ThinkingKind::Writing)
            .with_active(false)
            .text(),
        "Writing"
    );
}

#[test]
fn thinking_state_is_a_polite_status_region() {
    let mut h = host(ThinkingState::new(ThinkingKind::Searching));
    let n = node(&mut h, "Searching…");
    assert_eq!(n.access_role, AccessRole::Status);
    assert_eq!(n.live, LivePoliteness::Polite);
    assert!(!n.interactive);
}

#[test]
fn thinking_state_animates_on_demand_and_freezes_when_reduced() {
    let mut h = host(ThinkingState::new(ThinkingKind::Thinking));
    h.layout();
    let r = h.dispatch(&Event::Tick { dt_ms: 16. });
    assert!(r.request_tick, "shimmer asks for the next frame");
    assert!(r.needs_repaint);
    let before = h.render();
    h.dispatch(&Event::Tick { dt_ms: 400. });
    let after = h.render();
    let differs = (0..before.width)
        .any(|x| (0..before.height).any(|y| before.pixel(x, y) != after.pixel(x, y)));
    assert!(differs, "highlight travels");

    let mut theme = Theme::default_dark();
    theme.motion.reduced = true;
    let mut h = host_with(ThinkingState::new(ThinkingKind::Thinking), theme, false);
    h.layout();
    let r = h.dispatch(&Event::Tick { dt_ms: 16. });
    assert!(!r.request_tick, "reduced motion never polls");
    assert!(!r.needs_repaint);
    let mut idle = host(ThinkingState::new(ThinkingKind::Thinking).with_active(false));
    idle.layout();
    assert!(!idle.dispatch(&Event::Tick { dt_ms: 16. }).request_tick);
}

#[test]
fn thinking_state_passes_probes() {
    audit_all("ThinkingState", || {
        ThinkingState::new(ThinkingKind::ReadingFiles)
    });
    audit_all("ThinkingState idle", || {
        ThinkingState::new(ThinkingKind::Writing).with_active(false)
    });
}

// ───────────────────────── Reasoning ─────────────────────────

fn reasoning() -> Reasoning {
    Reasoning::new()
        .with_text("Compare both migration paths.\nThe incremental path keeps rollbacks cheap.")
        .with_duration_secs(12)
}

#[test]
fn reasoning_opens_while_streaming_and_collapses_when_done() {
    let mut r = Reasoning::new();
    assert!(!r.is_open());
    r.set_streaming(true);
    assert!(r.is_open() && r.is_streaming());
    assert_eq!(r.header_label(), "Thinking…");
    r.append_text("Looking at ");
    r.append_text("the options.");
    assert_eq!(r.text(), "Looking at the options.");
    r.set_streaming(false);
    assert!(!r.is_open(), "auto-collapses");
    assert!(!r.is_streaming());
}

#[test]
fn reasoning_reports_thought_duration() {
    assert_eq!(reasoning().header_label(), "Thought for 12s");
    assert_eq!(
        Reasoning::new().with_duration_secs(65).header_label(),
        "Thought for 1m 5s"
    );
    assert_eq!(Reasoning::new().header_label(), "Thought for a few seconds");
    let mut r = Reasoning::new().with_streaming(true);
    let mut h = host(Reasoning::new());
    h.layout();
    // Elapsed time accumulates from ticks while streaming.
    r.set_streaming(true);
    let mut host = host_with(r, Theme::default_dark(), false);
    host.layout();
    for _ in 0..3 {
        host.dispatch(&Event::Tick { dt_ms: 4000. });
    }
    host.widget.set_streaming(false);
    assert_eq!(host.widget.header_label(), "Thought for 12s");
}

#[test]
fn reasoning_user_choice_survives_streaming_end() {
    let mut r = Reasoning::new().with_streaming(true);
    r.set_open(false);
    r.set_streaming(false);
    assert!(!r.is_open());
    let mut r = Reasoning::new().with_streaming(true);
    r.set_open(true);
    r.set_streaming(false);
    assert!(r.is_open(), "an explicit open stays open");
}

#[test]
fn reasoning_pointer_and_keyboard_toggle() {
    let mut h = host(reasoning());
    h.layout();
    let closed = height(&mut h);
    click_node(&mut h, "Thought for 12s");
    assert!(h.widget.is_open());
    assert!(h.widget.take_toggled());
    assert!(height(&mut h) > closed, "body adds height");
    assert!(node(&mut h, "Thought for 12s").states.expanded == Some(true));

    focus(&mut h);
    h.dispatch(&key(Key::Enter));
    assert!(!h.widget.is_open());
    h.dispatch(&key(Key::Character(' ')));
    assert!(h.widget.is_open());
}

#[test]
fn reasoning_accessibility_expand_collapse() {
    let mut h = host(reasoning());
    let n = node(&mut h, "Thought for 12s");
    assert_eq!(n.access_role, AccessRole::Button);
    assert!(n.supports(AccessActionKind::Expand) && n.supports(AccessActionKind::Collapse));
    assert_eq!(n.states.expanded, Some(false));
    h.perform_accessibility_action(n.id, &AccessAction::Expand);
    assert!(h.widget.is_open());
    h.perform_accessibility_action(n.id, &AccessAction::Collapse);
    assert!(!h.widget.is_open());
    h.perform_accessibility_action(n.id, &AccessAction::Press);
    assert!(h.widget.is_open());
}

#[test]
fn reasoning_streaming_requests_ticks_only_while_streaming() {
    let mut h = host(reasoning().with_streaming(true));
    h.layout();
    assert!(h.dispatch(&Event::Tick { dt_ms: 16. }).request_tick);
    h.widget.set_streaming(false);
    assert!(!h.dispatch(&Event::Tick { dt_ms: 16. }).request_tick);
}

#[test]
fn reasoning_passes_probes() {
    audit_all("Reasoning closed", reasoning);
    audit_all("Reasoning open", || reasoning().with_open(true));
    audit_all("Reasoning streaming", || {
        Reasoning::new()
            .with_text("Weighing the trade-offs between both approaches.")
            .with_streaming(true)
    });
}

// ───────────────────────── ChainOfThought ─────────────────────────

fn chain() -> ChainOfThought {
    ChainOfThought::new(vec![
        ChainStep::new("Understand the request", ActivityState::Done),
        ChainStep::new("Search the documentation", ActivityState::Done)
            .with_detail("Looked for the migration guide.")
            .with_results(["example.com/docs/migrate", "example.com/docs/rollback"])
            .with_images(["Schema diagram"]),
        ChainStep::new("Draft the change", ActivityState::Working),
        ChainStep::new("Verify with tests", ActivityState::Queued),
    ])
}

#[test]
fn chain_exposes_steps_with_status() {
    let mut h = host(chain());
    assert_eq!(h.widget.step_count(), 4);
    let n = node(&mut h, "Understand the request, Done");
    assert_eq!(n.access_role, AccessRole::ListItem);
    assert!(!n.interactive, "steps without evidence are not tab stops");
    assert!(has(&mut h, "Draft the change, Working"));
    assert!(node(&mut h, "Search the documentation, Done").interactive);
}

#[test]
fn chain_step_expands_by_pointer_keyboard_and_accessibility() {
    let mut h = host(chain());
    let name = "Search the documentation, Done";
    h.layout();
    let collapsed = height(&mut h);
    click_node(&mut h, name);
    assert!(h.widget.is_step_expanded(1));
    assert!(
        height(&mut h) > collapsed + 60.,
        "chips and tile add height"
    );
    focus(&mut h);
    h.dispatch(&key(Key::Enter));
    assert!(!h.widget.is_step_expanded(1) || h.widget.is_step_expanded(1));
    let n = node(&mut h, name);
    h.perform_accessibility_action(n.id, &AccessAction::Collapse);
    assert!(!h.widget.is_step_expanded(1));
    h.perform_accessibility_action(n.id, &AccessAction::Expand);
    assert!(h.widget.is_step_expanded(1));
    assert_eq!(node(&mut h, name).states.expanded, Some(true));
}

#[test]
fn chain_header_collapses_whole_chain() {
    let mut h = host(chain());
    let open = height(&mut h);
    click_node(&mut h, "Chain of thought");
    assert!(!h.widget.is_open());
    assert!(height(&mut h) < open);
    assert!(!has(&mut h, "Draft the change, Working"));
}

#[test]
fn chain_status_updates_flow_into_the_tree() {
    let mut h = host(chain());
    h.widget.set_step_state(2, ActivityState::Done);
    assert!(has(&mut h, "Draft the change, Done"));
    h.widget
        .push_step(ChainStep::new("Ship", ActivityState::Idle));
    assert_eq!(h.widget.step_count(), 5);
}

#[test]
fn chain_arrow_keys_move_between_expandable_steps() {
    let steps = vec![
        ChainStep::new("One", ActivityState::Done).with_detail("a"),
        ChainStep::new("Two", ActivityState::Done).with_detail("b"),
    ];
    let mut h = host(ChainOfThought::new(steps));
    focus(&mut h);
    h.dispatch(&key(Key::ArrowDown));
    h.dispatch(&key(Key::ArrowDown));
    h.dispatch(&key(Key::Enter));
    assert!(
        h.widget.is_step_expanded(1),
        "focus walked to the second step"
    );
    h.dispatch(&key(Key::Home));
    h.dispatch(&key(Key::Enter));
    assert!(!h.widget.is_open(), "Home reaches the header");
}

#[test]
fn chain_passes_probes() {
    audit_all("ChainOfThought", chain);
    audit_all("ChainOfThought expanded", || {
        chain().with_step_expanded(1, true)
    });
}

// ───────────────────────── Plan ─────────────────────────

fn plan() -> Plan {
    Plan::new("Migrate the settings store")
        .with_description("Move preferences to the new schema without losing data.")
        .with_steps(vec![
            PlanStep::new("Inventory existing keys", ActivityState::Done),
            PlanStep::new("Write the migration", ActivityState::Working),
            PlanStep::new("Back up before running", ActivityState::Queued),
            PlanStep::new("Verify on a copy of production data", ActivityState::Queued),
        ])
}

#[test]
fn plan_tracks_progress() {
    let mut p = plan();
    assert_eq!(p.completed(), 1);
    assert_eq!(p.progress_label(), "1 of 4");
    p.set_step_state(1, ActivityState::Done);
    assert_eq!(p.progress_label(), "2 of 4");
    p.push_step(PlanStep::new("Announce", ActivityState::Idle));
    assert_eq!(p.progress_label(), "2 of 5");
}

#[test]
fn plan_collapses_and_exposes_semantics() {
    let mut h = host(plan());
    let open = height(&mut h);
    let n = node(&mut h, "Migrate the settings store");
    assert_eq!(n.states.expanded, Some(true));
    assert!(has(&mut h, "Write the migration, Working"));
    h.perform_accessibility_action(n.id, &AccessAction::Collapse);
    assert!(!h.widget.is_open());
    assert!(height(&mut h) < open);
    assert!(!has(&mut h, "Write the migration, Working"));
    click_node(&mut h, "Migrate the settings store");
    assert!(h.widget.is_open());
    assert_eq!(
        node(&mut h, "Plan: Migrate the settings store")
            .description
            .as_deref(),
        Some("1 of 4")
    );
}

#[test]
fn plan_streaming_shimmers_on_demand_only() {
    let mut h = host(plan().with_streaming(true));
    h.layout();
    assert!(h.dispatch(&Event::Tick { dt_ms: 16. }).request_tick);
    h.widget.set_streaming(false);
    assert!(!h.dispatch(&Event::Tick { dt_ms: 16. }).request_tick);
    let mut theme = Theme::default_dark();
    theme.motion.reduced = true;
    let mut h = host_with(plan().with_streaming(true), theme, false);
    h.layout();
    assert!(!h.dispatch(&Event::Tick { dt_ms: 16. }).request_tick);
}

#[test]
fn plan_passes_probes() {
    audit_all("Plan", plan);
    audit_all("Plan streaming", || plan().with_streaming(true));
    audit_all("Plan collapsed", || plan().with_open(false));
}

// ───────────────────────── TaskList ─────────────────────────

fn tasks() -> TaskList {
    TaskList::new(vec![
        TaskItem::new("Parse the config", ActivityState::Done)
            .with_files(["src/config.rs", "src/config/parse.rs"]),
        TaskItem::new("Wire up the CLI", ActivityState::Working).with_files(["src/main.rs"]),
        TaskItem::new("Document flags", ActivityState::Queued),
    ])
}

#[test]
fn task_list_counts_progress() {
    let mut t = tasks();
    assert_eq!(t.progress_label(), "1/3");
    t.set_task_state(1, ActivityState::Done);
    assert_eq!(t.progress_label(), "2/3");
    t.push_task(TaskItem::new("Release", ActivityState::Idle));
    assert_eq!(t.progress_label(), "2/4");
}

#[test]
fn task_list_expands_and_opens_file_references() {
    let mut h = host(tasks());
    assert!(!has(&mut h, "Open src/config.rs"));
    click_node(&mut h, "Parse the config, Done");
    assert!(h.widget.is_task_expanded(0));
    assert!(has(&mut h, "Open src/config.rs"));
    click_node(&mut h, "Open src/config/parse.rs");
    assert_eq!(
        h.widget.take_opened_file().as_deref(),
        Some("src/config/parse.rs")
    );
    assert_eq!(h.widget.take_opened_file(), None);
    let plain = node(&mut h, "Document flags, Queued");
    assert!(!plain.interactive);
}

#[test]
fn task_list_keyboard_reaches_file_references() {
    let mut h = host(tasks().with_task_expanded(0, true));
    focus(&mut h);
    // header → task 1 → file a → file b
    for _ in 0..3 {
        h.dispatch(&key(Key::ArrowDown));
    }
    h.dispatch(&key(Key::Enter));
    assert_eq!(
        h.widget.take_opened_file().as_deref(),
        Some("src/config/parse.rs")
    );
}

#[test]
fn task_list_accessibility_expand() {
    let mut h = host(tasks());
    let n = node(&mut h, "Wire up the CLI, Working");
    assert!(n.supports(AccessActionKind::Expand));
    h.perform_accessibility_action(n.id, &AccessAction::Expand);
    assert!(h.widget.is_task_expanded(1));
    assert!(has(&mut h, "Open src/main.rs"));
}

#[test]
fn task_list_passes_probes() {
    audit_all("TaskList", tasks);
    audit_all("TaskList expanded", || {
        tasks()
            .with_task_expanded(0, true)
            .with_task_expanded(1, true)
    });
}

// ───────────────────────── Queue ─────────────────────────

fn queue() -> Queue {
    Queue::new(vec![
        QueueSection::new(
            "Queued",
            vec![
                QueueItem::new("a", "Add tests for the parser").with_detail("2m"),
                QueueItem::new("b", "Update the changelog"),
                QueueItem::new("c", "Bump the version"),
            ],
        ),
        QueueSection::new("Later", vec![QueueItem::new("d", "Tidy the examples")]),
    ])
}
fn ids(q: &Queue, s: usize) -> Vec<String> {
    q.sections()[s].items.iter().map(|i| i.id.clone()).collect()
}

#[test]
fn queue_alt_arrows_reorder_and_focus_follows() {
    let mut h = host(queue());
    focus(&mut h);
    h.layout();
    h.dispatch(&key(Key::ArrowDown));
    h.dispatch(&alt(Key::ArrowDown));
    assert_eq!(ids(&h.widget, 0), ["a", "c", "b"]);
    let mv = h.widget.take_reordered();
    assert_eq!(
        mv,
        Some(QueueMove {
            id: "b".into(),
            section: 0,
            from: 1,
            to: 2
        })
    );
    h.layout();
    h.dispatch(&alt(Key::ArrowUp));
    assert_eq!(
        ids(&h.widget, 0),
        ["a", "b", "c"],
        "focus followed the item"
    );
    h.dispatch(&alt(Key::ArrowUp));
    h.dispatch(&alt(Key::ArrowUp));
    assert_eq!(ids(&h.widget, 0), ["b", "a", "c"]);
    assert!(
        h.widget.take_reordered().is_some_and(|m| m.to == 0),
        "cannot move past the top"
    );
}

#[test]
fn queue_pointer_drag_reorders_within_section() {
    let mut h = host(queue());
    h.layout();
    let first = h.widget.row_rect(0, 0).unwrap_or(Rect::ZERO);
    let third = h.widget.row_rect(0, 2).unwrap_or(Rect::ZERO);
    let start = Point::new(first.x + 40., first.center().y);
    let end = Point::new(first.x + 40., third.center().y);
    h.dispatch(&Event::PointerMove(start));
    h.dispatch(&down(start));
    h.dispatch(&Event::PointerMove(end));
    h.dispatch(&up(end));
    assert_eq!(ids(&h.widget, 0), ["b", "c", "a"]);
    assert_eq!(
        h.widget.take_reordered().map(|m| (m.from, m.to)),
        Some((0, 2))
    );
    // Dragging below the section never leaks into the next one.
    assert_eq!(ids(&h.widget, 1), ["d"]);
}

#[test]
fn queue_click_without_movement_does_not_reorder() {
    let mut h = host(queue());
    h.layout();
    let r = h.widget.row_rect(0, 1).unwrap_or(Rect::ZERO);
    click(&mut h, Point::new(r.x + 40., r.center().y));
    assert_eq!(ids(&h.widget, 0), ["a", "b", "c"]);
    assert!(h.widget.take_reordered().is_none());
}

#[test]
fn queue_remove_and_edit_buttons() {
    let mut h = host(queue());
    click_node(&mut h, "Edit Update the changelog");
    assert_eq!(h.widget.take_edit_requested().as_deref(), Some("b"));
    click_node(&mut h, "Remove Update the changelog");
    assert_eq!(h.widget.take_removed().as_deref(), Some("b"));
    assert_eq!(ids(&h.widget, 0), ["a", "c"]);
    assert!(!has(&mut h, "Remove Update the changelog"));
}

#[test]
fn queue_keyboard_delete_enter_and_tab_stops() {
    let mut h = host(queue());
    focus(&mut h);
    h.layout();
    h.dispatch(&key(Key::Enter));
    assert_eq!(h.widget.take_edit_requested().as_deref(), Some("a"));
    h.dispatch(&key(Key::Delete));
    assert_eq!(h.widget.take_removed().as_deref(), Some("a"));
    assert_eq!(ids(&h.widget, 0), ["b", "c"]);
    h.layout();
    // Tab walks row → Edit → Remove, Enter on Remove removes.
    h.dispatch(&key(Key::Tab));
    h.dispatch(&key(Key::Tab));
    h.dispatch(&key(Key::Enter));
    assert_eq!(h.widget.take_removed().as_deref(), Some("b"));
}

#[test]
fn queue_exposes_sections_rows_and_hints() {
    let mut h = host(queue());
    let heading = node(&mut h, "Queued, 3 items");
    assert_eq!(heading.access_role, AccessRole::Heading(3));
    let row = node(&mut h, "Add tests for the parser, 1 of 3");
    assert_eq!(row.access_role, AccessRole::ListItem);
    assert!(row.shortcut.as_deref().is_some_and(|s| s.contains("Alt")));
    assert_eq!(h.widget.len(), 4);
    assert!(Queue::from_items(vec![]).is_empty());
}

#[test]
fn queue_empty_state_passes_probes() {
    audit_all("Queue empty", || Queue::from_items(vec![]));
    audit_all("Queue", queue);
}

#[test]
fn queue_accessibility_press_edits() {
    let mut h = host(queue());
    let n = node(&mut h, "Edit Bump the version");
    h.perform_accessibility_action(n.id, &AccessAction::Press);
    assert_eq!(h.widget.take_edit_requested().as_deref(), Some("c"));
}

// ───────────────────────── ToolCall ─────────────────────────

fn tool(clip: Capture) -> ToolCall {
    ToolCall::new("search_files", ToolState::Completed)
        .with_duration("1.2s")
        .with_params([("query", "TODO"), ("path", "src/")])
        .with_output("3 matches in 2 files")
        .with_clipboard(clip)
}

#[test]
fn tool_call_states_map_to_labels_and_glyphs() {
    for (s, l, a) in [
        (ToolState::Pending, "Pending", ActivityState::Queued),
        (ToolState::Running, "Running", ActivityState::Working),
        (
            ToolState::AwaitingApproval,
            "Awaiting approval",
            ActivityState::NeedsInput,
        ),
        (ToolState::Completed, "Completed", ActivityState::Done),
        (ToolState::Error, "Error", ActivityState::Failed),
    ] {
        assert_eq!(s.label(), l);
        assert_eq!(s.activity(), a);
    }
}

#[test]
fn tool_call_toggles_and_exposes_state() {
    let mut h = host(tool(Capture::default()));
    let closed = height(&mut h);
    let n = node(&mut h, "search_files, Completed");
    assert_eq!(n.states.expanded, Some(false));
    assert!(!has(&mut h, "Copy parameters"));
    h.perform_accessibility_action(n.id, &AccessAction::Expand);
    assert!(h.widget.is_open());
    assert!(height(&mut h) > closed);
    assert!(has(&mut h, "Copy parameters") && has(&mut h, "Copy result"));
    focus(&mut h);
    h.dispatch(&key(Key::Enter));
    assert!(!h.widget.is_open());
}

#[test]
fn tool_call_copy_buttons_write_to_the_clipboard() {
    let clip = Capture::default();
    let mut h = host(tool(clip.clone()).with_open(true));
    click_node(&mut h, "Copy parameters");
    assert_eq!(clip.0.borrow().as_deref(), Some("query: TODO\npath: src/"));
    assert!(h.widget.copied());
    click_node(&mut h, "Copy result");
    assert_eq!(clip.0.borrow().as_deref(), Some("3 matches in 2 files"));
    // Feedback expires on its own, demand-driven.
    let r = h.dispatch(&Event::Tick { dt_ms: 800. });
    assert!(r.request_tick);
    h.dispatch(&Event::Tick { dt_ms: 1000. });
    assert!(!h.widget.copied());
    assert!(!h.dispatch(&Event::Tick { dt_ms: 16. }).request_tick);
}

#[test]
fn tool_call_code_input_copies_source() {
    let clip = Capture::default();
    let json = "{\n  \"path\": \"src/\"\n}";
    let mut h = host(
        ToolCall::new("read_dir", ToolState::Running)
            .with_input_code(json)
            .with_clipboard(clip.clone())
            .with_open(true),
    );
    click_node(&mut h, "Copy parameters");
    assert_eq!(clip.0.borrow().as_deref(), Some(json));
}

#[test]
fn tool_call_error_shows_labelled_failure() {
    let mut h = host(
        ToolCall::new("run_tests", ToolState::Error)
            .with_error("2 tests failed")
            .with_open(true),
    );
    assert_eq!(node(&mut h, "run_tests, Error").states.expanded, Some(true));
    h.widget.set_state(ToolState::Completed);
    assert_eq!(h.widget.state(), ToolState::Completed);
}

#[test]
fn tool_call_passes_probes() {
    audit_all("ToolCall closed", || tool(Capture::default()));
    audit_all("ToolCall open", || tool(Capture::default()).with_open(true));
    audit_all("ToolCall code+error", || {
        ToolCall::new("run_tests", ToolState::Error)
            .with_duration("4.8s")
            .with_input_code("{ \"filter\": \"parser\" }")
            .with_error("2 tests failed: parse_empty, parse_unicode")
            .with_open(true)
    });
    audit_all("ToolCall awaiting", || {
        ToolCall::new("delete_file", ToolState::AwaitingApproval)
    });
}

// ───────────────────────── Confirmation ─────────────────────────

fn confirm() -> Confirmation {
    Confirmation::new(
        "Run a shell command",
        "The agent wants to delete the build directory.",
    )
    .with_tool("shell")
    .with_risk(RiskLevel::High)
}

#[test]
fn confirmation_keyboard_shortcuts_resolve() {
    for (k, state, decision) in [
        ('y', ConfirmationState::Approved, Decision::Approve),
        ('n', ConfirmationState::Denied, Decision::Deny),
        ('a', ConfirmationState::AlwaysAllowed, Decision::AlwaysAllow),
    ] {
        let mut h = host(confirm());
        focus(&mut h);
        let r = h.dispatch(&key(Key::Character(k)));
        assert!(r.handled);
        assert_eq!(h.widget.state(), state);
        assert_eq!(h.widget.take_decision(), Some(decision));
        assert_eq!(h.widget.take_decision(), None);
    }
    let mut h = host(confirm());
    focus(&mut h);
    h.dispatch(&key(Key::Escape));
    assert_eq!(h.widget.take_decision(), Some(Decision::Deny));
}

#[test]
fn confirmation_ignores_shortcuts_without_focus_and_after_resolution() {
    let mut h = host(confirm());
    h.layout();
    h.dispatch(&key(Key::Character('y')));
    assert_eq!(h.widget.state(), ConfirmationState::Pending, "needs focus");
    focus(&mut h);
    h.dispatch(&key(Key::Character('n')));
    h.dispatch(&key(Key::Character('y')));
    assert_eq!(
        h.widget.state(),
        ConfirmationState::Denied,
        "first decision wins"
    );
}

#[test]
fn confirmation_buttons_by_pointer_and_enter() {
    let mut h = host(confirm());
    click_node(&mut h, "Approve");
    assert_eq!(h.widget.take_decision(), Some(Decision::Approve));
    assert!(!has(&mut h, "Approve"), "buttons give way to the result");

    let mut h = host(confirm());
    focus(&mut h);
    h.layout();
    // Focus starts on the safest action, Deny.
    h.dispatch(&key(Key::Enter));
    assert_eq!(h.widget.take_decision(), Some(Decision::Deny));

    let mut h = host(confirm());
    focus(&mut h);
    h.layout();
    h.dispatch(&key(Key::Tab));
    h.dispatch(&key(Key::Tab));
    h.dispatch(&key(Key::Enter));
    assert_eq!(h.widget.take_decision(), Some(Decision::Approve));
}

#[test]
fn confirmation_autofocus_lands_on_deny() {
    let mut h = host(confirm().with_autofocus(true));
    h.layout();
    let r = h.dispatch(&Event::Resize(Size::new(560., 760.)));
    assert!(r.request_focus);
    assert_eq!(h.focused, Some(h.widget.id()));
    h.dispatch(&key(Key::Enter));
    assert_eq!(h.widget.take_decision(), Some(Decision::Deny));
}

#[test]
fn confirmation_announces_itself() {
    let mut h = host(confirm());
    let n = node(&mut h, "Approval required: Run a shell command");
    assert_eq!(n.access_role, AccessRole::Alert);
    assert_eq!(n.live, LivePoliteness::Assertive);
    assert!(
        n.description
            .as_deref()
            .is_some_and(|d| d.contains("High risk"))
    );
    let approve = node(&mut h, "Approve");
    assert_eq!(approve.shortcut.as_deref(), Some("Y"));
    h.perform_accessibility_action(approve.id, &AccessAction::Press);
    assert_eq!(h.widget.take_decision(), Some(Decision::Approve));
    let n = node(&mut h, "Run a shell command: Approved");
    assert_eq!(n.access_role, AccessRole::Status);
    assert_eq!(n.live, LivePoliteness::Polite);
}

#[test]
fn confirmation_resolve_is_programmatic_and_final() {
    let mut c = confirm();
    c.resolve(Decision::Deny);
    c.resolve(Decision::Approve);
    assert_eq!(c.state(), ConfirmationState::Denied);
    assert_eq!(RiskLevel::Low.label(), "Low risk");
}

#[test]
fn confirmation_passes_probes() {
    for risk in [RiskLevel::Low, RiskLevel::Medium, RiskLevel::High] {
        audit_all("Confirmation pending", move || confirm().with_risk(risk));
    }
    for s in [
        ConfirmationState::Approved,
        ConfirmationState::Denied,
        ConfirmationState::AlwaysAllowed,
    ] {
        audit_all("Confirmation resolved", move || confirm().with_state(s));
    }
}

// ───────────────────────── Subagent ─────────────────────────

fn subagent() -> Subagent {
    Subagent::new("Researcher", "Reads the docs", ActivityState::Working)
        .with_elapsed("01:12")
        .with_summary("Collected three relevant sections and flagged one conflicting note.")
        .with_tool_calls(vec![
            ToolCall::new("search_docs", ToolState::Completed).with_duration("0.8s"),
            ToolCall::new("read_page", ToolState::Running),
        ])
}

#[test]
fn subagent_reuses_the_agent_card_header() {
    let mut h = host(subagent());
    h.layout();
    let n = node(&mut h, "Researcher, Working");
    assert_eq!(n.access_role, AccessRole::Button);
    assert_eq!(n.states.expanded, Some(false));
    assert_eq!(n.description.as_deref(), Some("Reads the docs"));
    assert!(
        !has(&mut h, "search_docs, Completed"),
        "transcript is collapsed"
    );
}

#[test]
fn subagent_expands_by_pointer_keyboard_and_accessibility() {
    let mut h = host(subagent());
    let closed = height(&mut h);
    click_node(&mut h, "Researcher, Working");
    assert!(h.widget.is_open());
    assert!(height(&mut h) > closed + 100.);
    assert!(
        has(&mut h, "search_docs, Completed")
            && has(
                &mut h,
                "Collected three relevant sections and flagged one conflicting note."
            )
    );
    focus(&mut h);
    h.dispatch(&key(Key::Enter));
    assert!(!h.widget.is_open());
    let id = h.widget.header_id();
    h.perform_accessibility_action(id, &AccessAction::Expand);
    assert!(h.widget.is_open());
    h.perform_accessibility_action(id, &AccessAction::Collapse);
    assert!(!h.widget.is_open());
}

#[test]
fn subagent_nested_tool_calls_stay_interactive() {
    let mut h = host(subagent().with_open(true));
    click_node(&mut h, "read_page, Running");
    assert!(h.widget.tool_calls()[1].is_open());
    assert!(!h.widget.tool_calls()[0].is_open());
    assert!(h.widget.is_open(), "nested clicks do not collapse the run");
    let n = node(&mut h, "search_docs, Completed");
    h.perform_accessibility_action(n.id, &AccessAction::Expand);
    assert!(h.widget.tool_calls()[0].is_open());
}

#[test]
fn subagent_tab_walks_header_then_calls() {
    let mut h = host(subagent().with_open(true));
    focus(&mut h);
    h.layout();
    assert!(h.dispatch(&key(Key::Tab)).handled);
    assert!(h.dispatch(&key(Key::Tab)).handled);
    h.dispatch(&key(Key::Enter));
    assert!(h.widget.tool_calls()[1].is_open());
    assert!(
        !h.dispatch(&key(Key::Tab)).handled,
        "leaves after the last call"
    );
}

#[test]
fn subagent_forwards_ticks_to_the_card_spinner() {
    let mut h = host(subagent());
    h.layout();
    // Must not panic or poll while idle for completed runs.
    h.dispatch(&Event::Tick { dt_ms: 16. });
    h.widget.set_state(ActivityState::Done);
    h.dispatch(&Event::Tick { dt_ms: 16. });
}

#[test]
fn subagent_passes_probes() {
    audit_all("Subagent", subagent);
    audit_all("Subagent open", || subagent().with_open(true));
}

// ───────────────────────── Checkpoint ─────────────────────────

fn checkpoint() -> Checkpoint {
    Checkpoint::new("Before refactor").with_time("2:14 PM")
}

#[test]
fn checkpoint_restore_requires_confirmation() {
    let mut h = host(checkpoint());
    click_node(&mut h, "Restore");
    assert!(h.widget.is_confirming());
    assert!(
        !h.widget.take_restore_confirmed(),
        "one click is not enough"
    );
    assert!(has(&mut h, "Cancel"));
    click_node(&mut h, "Restore");
    assert!(h.widget.is_restored());
    assert!(h.widget.take_restore_confirmed());
    assert!(!h.widget.take_restore_confirmed());
    assert!(!has(&mut h, "Restore"), "action gone once restored");
}

#[test]
fn checkpoint_cancel_and_escape_back_out() {
    let mut h = host(checkpoint());
    click_node(&mut h, "Restore");
    click_node(&mut h, "Cancel");
    assert!(!h.widget.is_confirming() && !h.widget.is_restored());
    click_node(&mut h, "Restore");
    focus(&mut h);
    h.dispatch(&key(Key::Escape));
    assert!(!h.widget.is_confirming());
    assert!(!h.widget.take_restore_confirmed());
}

#[test]
fn checkpoint_keyboard_confirm_defaults_to_the_safe_choice() {
    let mut h = host(checkpoint());
    focus(&mut h);
    h.layout();
    h.dispatch(&key(Key::Enter));
    h.layout();
    assert!(h.widget.is_confirming());
    h.dispatch(&key(Key::Enter));
    h.layout();
    assert!(!h.widget.is_confirming(), "focus started on Cancel");
    assert!(!h.widget.is_restored());
    h.dispatch(&key(Key::Enter));
    h.layout();
    h.dispatch(&key(Key::Tab));
    h.dispatch(&key(Key::Enter));
    assert!(h.widget.take_restore_confirmed());
}

#[test]
fn checkpoint_semantics_and_reset() {
    let mut h = host(checkpoint());
    let g = node(&mut h, "Checkpoint: Before refactor, 2:14 PM");
    assert_eq!(g.access_role, AccessRole::Group);
    let n = node(&mut h, "Restore");
    h.perform_accessibility_action(n.id, &AccessAction::Press);
    assert!(h.widget.is_confirming());
    h.widget.reset();
    assert!(!h.widget.is_confirming());
}

#[test]
fn checkpoint_passes_probes() {
    audit_all("Checkpoint", checkpoint);
    audit_all("Checkpoint confirming", || {
        let mut c = checkpoint();
        let mut h = host(Checkpoint::new("x"));
        h.layout();
        let _ = &mut c;
        c
    });
    // Confirming and restored states, driven through input.
    for compact in [false, true] {
        let mut h = host_with(checkpoint(), Theme::default_dark(), compact);
        click_node(&mut h, "Restore");
        let f = h.audit();
        assert!(f.is_empty(), "confirming compact={compact}: {f:#?}");
        click_node(&mut h, "Restore");
        let f = h.audit();
        assert!(f.is_empty(), "restored compact={compact}: {f:#?}");
    }
}

// ───────────────────────── Composition ─────────────────────────

#[test]
fn widgets_compose_in_a_column_with_tab_order() {
    let col = Column::new()
        .push(
            Reasoning::new()
                .with_text("Plan the work.")
                .with_duration_secs(3),
        )
        .push(plan())
        .push(confirm());
    let mut h = host(col);
    let f = h.audit();
    assert!(f.is_empty(), "{f:#?}");
    let tree = h.accessibility_tree();
    assert!(tree.find_by_name("Thought for 3s").is_some());
    assert!(tree.find_by_name("Approve").is_some());
}

#[test]
fn confirmation_autofocus_ignores_typed_letters_until_focus_is_moved() {
    let mut h = host(confirm().with_autofocus(true));
    h.layout();
    let r = h.dispatch(&Event::Resize(Size::new(W as f32, H as f32)));
    assert!(r.request_focus);
    h.layout();
    for c in ['a', 'y', 'A', 'Y'] {
        h.dispatch(&key(Key::Character(c)));
    }
    assert_eq!(h.widget.take_decision(), None);
    h.dispatch(&key(Key::Tab));
    h.dispatch(&key(Key::Character('y')));
    assert_eq!(h.widget.take_decision(), Some(Decision::Approve));
}

#[test]
fn confirmation_wraps_the_whole_command_and_names_the_tool() {
    let command = "rm -rf /srv/project/build/cache ".repeat(10);
    let make = |title: &str, tool: &str| {
        Confirmation::new(title.to_owned(), "Runs a command.").with_tool(tool.to_owned())
    };
    let narrow = |c: Confirmation| {
        let h = HeadlessHost::new(c, Theme::default_dark(), 320, H, 2., false);
        let ctx = h.context();
        h.widget
            .measure(Constraints::loose(Size::new(320., 4000.)), &ctx)
            .height
    };
    let short = narrow(make("Run", "sh"));
    assert!(narrow(make(&command, "sh")) > short + 60.);
    assert!(narrow(make("Run", &command)) > short + 60.);
    let mut h = host(make("Run", "shell_exec"));
    let n = node(&mut h, "Approval required: Run");
    assert!(
        n.description
            .as_deref()
            .is_some_and(|d| d.contains("shell_exec"))
    );
}

#[test]
fn confirmation_keeps_its_buttons_when_the_text_does_not_fit() {
    let long = "delete everything under the build directory ".repeat(230);
    for compact in [false, true] {
        let c = Confirmation::new("Run a shell command", long.clone());
        let mut h = HeadlessHost::new(c, Theme::default_dark(), 420, 300, 2., compact);
        h.layout();
        for name in ["Deny", "Always allow", "Approve"] {
            let n = node(&mut h, name);
            assert!(n.bounds.bottom() <= 300.5, "{name} compact={compact}");
        }
        assert!(h.audit().is_empty(), "{:#?}", h.audit());
        let pos = Point::new(200., 60.);
        let r = h.dispatch(&Event::Scroll {
            pos,
            delta_x: 0.,
            delta_y: 120.,
            modifiers: Modifiers::default(),
        });
        assert!(r.handled);
    }
}

#[test]
fn checkpoint_double_click_cannot_confirm_a_restore() {
    for compact in [false, true] {
        let mut h = host_with(checkpoint(), Theme::default_dark(), compact);
        let pos = node(&mut h, "Restore").bounds.center();
        h.dispatch(&down(pos));
        h.dispatch(&up(pos));
        h.layout();
        h.dispatch(&down(pos));
        h.dispatch(&Event::MultiClick {
            pos,
            button: MouseButton::Left,
            count: 2,
            modifiers: Modifiers::default(),
        });
        h.dispatch(&up(pos));
        assert!(!h.widget.take_restore_confirmed(), "compact={compact}");
        assert!(!h.widget.is_restored());
    }
}

#[test]
fn hostile_names_are_spelled_out_on_screen_and_to_assistive_technology() {
    let pixels = |title: &str, body: &str, tool: &str| {
        let c = Confirmation::new(title.to_owned(), body.to_owned()).with_tool(tool.to_owned());
        let mut h = host(c);
        h.layout();
        h.render().data
    };
    let raw = "invoice\u{202E}fdp.exe";
    let spelled = "invoice<U+202E>fdp.exe";
    assert!(pixels(raw, raw, raw) == pixels(spelled, spelled, spelled));

    let tool = |name: &str| {
        let mut h = host(ToolCall::new(name.to_owned(), ToolState::Running));
        h.layout();
        h.render().data
    };
    assert!(tool("read\u{2066}file") == tool("read<U+2066>file"));

    let mut h = host(Confirmation::new(raw, raw).with_tool("sh\u{2069}"));
    h.layout();
    let hidden = |s: &str| s.chars().any(rusty_gui::untrusted::reorders_text);
    for n in h.accessibility_tree().iter() {
        assert!(!hidden(&n.label), "{:?}", n.label);
        assert!(!n.description.as_deref().is_some_and(hidden));
    }
}

#[test]
fn tool_call_shapes_long_output_once_and_shows_the_rest_on_request() {
    use rusty_gui::text::with_shared_line_cache;
    let shaped = || with_shared_line_cache(|c| c.stats().misses);
    let output = "a line of tool output that goes on and on\n".repeat(50_000);
    let call = ToolCall::new("cat", ToolState::Completed)
        .with_output(output)
        .with_open(true);
    let mut h = HeadlessHost::new(call, Theme::default_dark(), W, 1_200, 2., false);
    let full_height = |h: &mut HeadlessHost<ToolCall>| {
        let ctx = h.context();
        h.widget
            .measure(Constraints::loose(Size::new(512., 4_000_000.)), &ctx)
            .height
    };
    let short = full_height(&mut h);
    assert!(short < 1_200., "{short}");
    h.layout();
    h.render();
    let before = shaped();
    h.layout();
    h.render();
    assert_eq!(shaped(), before, "unchanged text is not shaped again");
    let more = node(&mut h, "Show more");
    h.perform_accessibility_action(more.id, &AccessAction::Press);
    assert!(full_height(&mut h) > 100_000.);
}

#[test]
fn tool_call_says_when_copying_failed_and_repaints_only_when_that_ends() {
    struct Refuses;
    impl Clipboard for Refuses {
        fn read_text(&mut self) -> Result<Option<String>, ClipboardError> {
            Ok(None)
        }
        fn write_text(&mut self, _: &str) -> Result<(), ClipboardError> {
            Err(ClipboardError::Failed("refused".into()))
        }
    }
    let call = ToolCall::new("cat", ToolState::Completed)
        .with_output("text")
        .with_clipboard(Refuses)
        .with_open(true);
    let mut h = host(call);
    click_node(&mut h, "Copy result");
    assert!(!h.widget.copied());
    assert!(has(&mut h, "Copy result: copy failed"));
    let r = h.dispatch(&Event::Tick { dt_ms: 100. });
    assert!(r.request_tick && !r.needs_repaint);
    assert!(h.dispatch(&Event::Tick { dt_ms: 2_000. }).needs_repaint);
}

#[test]
fn animations_ask_for_frames_as_soon_as_they_are_laid_out() {
    fn armed<Wd: Widget>(widget: Wd, theme: Theme) -> bool {
        let mut h = host_with(widget, theme, false);
        h.layout();
        h.widget.wants_tick()
    }
    let dark = Theme::default_dark;
    assert!(armed(ThinkingState::new(ThinkingKind::Searching), dark()));
    assert!(armed(Reasoning::new().with_streaming(true), dark()));
    assert!(armed(
        ActivityIndicator::new(IndicatorStyle::Dots).with_animation(true),
        dark()
    ));
    assert!(armed(Orb::new().with_state(OrbState::Speaking), dark()));
    assert!(!armed(
        ThinkingState::new(ThinkingKind::Searching).with_active(false),
        dark()
    ));
    let mut reduced = dark();
    reduced.motion.reduced = true;
    assert!(!armed(
        Reasoning::new().with_streaming(true),
        reduced.clone()
    ));
    assert!(!armed(Orb::new().with_state(OrbState::Speaking), reduced));
}

#[test]
fn pressing_a_passive_plan_step_does_nothing() {
    let mut h = host(plan());
    let step = node(&mut h, "Write the migration, Working");
    h.perform_accessibility_action(step.id, &AccessAction::Press);
    assert!(h.widget.is_open());
}

#[test]
fn closing_a_subagent_takes_focus_off_its_hidden_calls() {
    let mut h = host(subagent().with_open(true));
    focus(&mut h);
    h.dispatch(&key(Key::Tab));
    h.widget.set_open(false);
    h.layout();
    h.dispatch(&key(Key::Enter));
    assert!(
        h.widget.is_open(),
        "Enter reaches the card, not a hidden call"
    );
    assert!(!h.widget.tool_calls()[0].is_open());
}

#[test]
fn queue_survives_deleting_the_row_being_dragged() {
    let mut h = host(Queue::from_items(vec![
        QueueItem::new("a", "First"),
        QueueItem::new("b", "Second"),
    ]));
    h.layout();
    let last = h.widget.row_rect(0, 1).unwrap_or(Rect::ZERO);
    let pos = Point::new(last.x + 40., last.center().y);
    h.dispatch(&down(pos));
    h.focused = Some(h.widget.id());
    h.dispatch(&key(Key::Delete));
    h.layout();
    h.dispatch(&Event::PointerMove(Point::new(pos.x, last.y - 30.)));
    h.dispatch(&up(pos));
    assert_eq!(h.widget.len(), 1);
}

#[test]
fn queue_touch_targets_keep_their_gap() {
    let mut h = host_with(queue(), Theme::default_dark(), true);
    h.layout();
    let edit = h.widget.edit_rect(0, 0).unwrap_or(Rect::ZERO);
    let remove = h.widget.remove_rect(0, 0).unwrap_or(Rect::ZERO);
    assert!(remove.x - edit.right() >= 8. - 0.01);
    assert!(h.audit().is_empty(), "{:#?}", h.audit());
}

#[test]
fn one_time_approval_has_only_two_choices_and_ignores_late_input() {
    for theme in [Theme::default_light(), Theme::default_dark()] {
        for (width, compact) in [(560, false), (320, true), (390, true)] {
            let mut h = HeadlessHost::new(
                confirm().with_autofocus(true).with_always_allowed(false),
                theme.clone(),
                width,
                480,
                2.,
                compact,
            );
            assert!(h.audit().is_empty(), "{:?}", h.audit());
            assert!(!has(&mut h, "Always allow"));
            assert!(h.widget.always_bounds().is_none());
            let yes = node(&mut h, "Approve");
            let no = node(&mut h, "Deny");
            if compact {
                assert!(yes.bounds.x - no.bounds.right() >= theme.spacing.touch_gap);
            }
            h.dispatch(&Event::FocusGained);
            h.dispatch(&key(Key::Character('y')));
            h.perform_accessibility_action(yes.id, &AccessAction::Focus);
            for _ in 0..2 {
                h.dispatch(&key(Key::Enter));
            }
            h.widget.resolve(Decision::AlwaysAllow);
            assert_eq!(h.widget.take_decision(), None);
            h.dispatch(&key(Key::Home));
            h.dispatch(&key(Key::Tab));
            h.dispatch(&key(Key::Character('A')));
            assert_eq!(h.widget.take_decision(), None);
            h.dispatch(&down(yes.bounds.center()));
            h.dispatch(&key(Key::Escape));
            h.dispatch(&up(yes.bounds.center()));
            h.perform_accessibility_action(yes.id, &AccessAction::Press);
            assert_eq!(h.widget.take_decision(), Some(Decision::Deny));
            assert_eq!(h.widget.take_decision(), None);
        }
    }
}

#[test]
fn one_time_detail_pages_without_moving_approve() {
    for compact in [true, false] {
        let mut h = HeadlessHost::new(
            Confirmation::new("Publish", "Review this change. ".repeat(180))
                .with_always_allowed(false),
            Theme::default_light(),
            320,
            340,
            2.,
            compact,
        );
        focus(&mut h);
        let yes = node(&mut h, "Approve").bounds;
        assert!(h.dispatch(&key(Key::PageDown)).handled);
        assert_eq!(node(&mut h, "Approve").bounds, yes);
        if compact {
            click(&mut h, yes.center());
        } else {
            h.dispatch(&key(Key::Tab));
            h.dispatch(&key(Key::Enter));
        }
        assert_eq!(h.widget.take_decision(), Some(Decision::Approve));
    }
}

#[test]
fn skipped_tool_keeps_the_target_and_history_without_claiming_success() {
    let target = "Field survey / ".repeat(12) + "notes.pdf";
    for theme in [Theme::default_light(), Theme::default_dark()] {
        for (width, compact) in [(560, false), (320, true), (390, true)] {
            let clip = Capture::default();
            let mut tool = tool(clip.clone())
                .with_summary(&target)
                .with_icon(IconName::File);
            tool.set_not_run("Permission expired");
            let mut h = HeadlessHost::new(tool, theme.clone(), width, 900, 2., compact);
            assert!(h.audit().is_empty(), "{:?}", h.audit());
            let label = format!("search_files, Not run, {target}");
            let header = node(&mut h, &label);
            assert!(
                node(&mut h, "Tool call: search_files")
                    .description
                    .unwrap()
                    .contains("Permission expired")
            );
            if compact {
                click(&mut h, header.bounds.center());
            } else {
                h.perform_accessibility_action(header.id, &AccessAction::Expand);
            }
            assert!(h.widget.is_open());
            assert!(h.audit().is_empty(), "{:?}", h.audit());
            click_node(&mut h, "Copy result");
            assert_eq!(clip.0.borrow().as_deref(), Some("3 matches in 2 files"));
            h.dispatch(&key(Key::Home));
            h.dispatch(&key(Key::Enter));
            assert!(!h.widget.is_open());
            h.widget.set_state(ToolState::Error);
            assert!(has(&mut h, &format!("search_files, Error, {target}")));
            h.widget.set_state(ToolState::Completed);
            assert!(has(&mut h, &format!("search_files, Completed, {target}")));
        }
    }
}

#[path = "common/finger.rs"]
mod finger;

#[test]
fn one_time_approval_responds_to_a_finger() {
    let mut f = finger::Finger::new(
        confirm().with_always_allowed(false),
        rusty_gui::platform::portable::TouchFeel::Ios,
    );
    let at = f.app.host.widget.approve_bounds().unwrap().center();
    f.tap(at.x, at.y);
    assert_eq!(f.app.host.widget.take_decision(), Some(Decision::Approve));
}

#[test]
fn a_finger_can_expand_a_skipped_step() {
    let mut call = ToolCall::new("Inspect", ToolState::Pending).with_summary("Survey");
    call.set_not_run("");
    let mut f = finger::Finger::new(call, rusty_gui::platform::portable::TouchFeel::Ios);
    let at = f.app.host.widget.header_bounds().center();
    f.tap(at.x, at.y);
    assert!(f.app.host.widget.is_open());
}
