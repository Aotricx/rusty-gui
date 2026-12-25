//! Behavior, accessibility and geometry-probe coverage for developer-artifact widgets.
use rusty_gui::platform::headless::HeadlessHost;
use rusty_gui::prelude::*;
use rusty_gui::widgets::agent::*;
use rusty_gui::widgets::{TableColumn, TableRow};
use rusty_gui::{AccessAction, AccessRole, accessibility::Toggled};
use std::{cell::RefCell, rc::Rc};

const W: u32 = 560;
const H: u32 = 520;

fn key(key: Key) -> Event {
    Event::KeyDown {
        keypad: false,
        key,
        modifiers: Modifiers::default(),
    }
}
fn key_up(key: Key) -> Event {
    Event::KeyUp {
        key,
        modifiers: Modifiers::default(),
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
fn host<T: Widget>(w: T, dark: bool, compact: bool) -> HeadlessHost<T> {
    let theme = if dark {
        Theme::default_dark()
    } else {
        Theme::default_light()
    };
    HeadlessHost::new(w, theme, W, H, 2., compact)
}
/// Asserts the probe is clean for all four theme × density configurations.
fn audit_all<T: Widget>(make: impl Fn() -> T) {
    for (dark, compact) in [(true, false), (true, true), (false, false), (false, true)] {
        let mut h = host(make(), dark, compact);
        let findings = h.audit();
        assert!(
            findings.is_empty(),
            "dark={dark} compact={compact}: {findings:#?}"
        );
    }
}
/// Focuses the widget with a pointer press on its first interactive node, then releases away.
fn focus<T: Widget>(h: &mut HeadlessHost<T>) {
    let root = h.layout();
    let p = Point::new(root.bounds.x + 120., root.bounds.y + 12.);
    h.dispatch(&down(p));
    h.dispatch(&up(Point::new(-5., -5.)));
}
/// Clipboard whose contents remain readable after it has been handed to a widget.
#[derive(Clone, Default)]
struct Shared(Rc<RefCell<String>>);
impl Clipboard for Shared {
    fn read_text(&mut self) -> Result<Option<String>, ClipboardError> {
        Ok(Some(self.0.borrow().clone()))
    }
    fn write_text(&mut self, text: &str) -> Result<(), ClipboardError> {
        *self.0.borrow_mut() = text.to_owned();
        Ok(())
    }
}
fn find_node<'a>(n: &'a LayoutNode, name: &str) -> Option<&'a LayoutNode> {
    if n.label == name || n.semantics.as_ref().and_then(|s| s.name.as_deref()) == Some(name) {
        return Some(n);
    }
    n.children.iter().find_map(|c| find_node(c, name))
}
fn center_of<T: Widget>(h: &mut HeadlessHost<T>, name: &str) -> Point {
    let root = h.layout();
    find_node(&root, name)
        .map(|n| n.bounds.center())
        .unwrap_or_else(|| panic!("no node named {name}"))
}
fn snapshot_differs<T: Widget>(h: &mut HeadlessHost<T>, before: &Pixmap) -> bool {
    h.render().data != before.data
}

// ===================================================================== FileTree

fn tree() -> FileTree {
    FileTree::new(vec![
        FileNode::folder(
            "src",
            vec![
                FileNode::file("main.rs").with_change(FileChange::Modified),
                FileNode::file("lib.rs").with_change(FileChange::Added),
                FileNode::folder("widgets", vec![FileNode::file("mod.rs")]),
            ],
        )
        .with_expanded(true),
        FileNode::lazy_folder("docs"),
        FileNode::file("Cargo.toml"),
        FileNode::file("old.txt").with_change(FileChange::Deleted),
    ])
}

#[test]
fn file_tree_probe_clean_in_all_configurations() {
    audit_all(tree);
}

#[test]
fn file_tree_goes_to_the_name_that_is_typed() {
    let mut h = host(tree(), true, false);
    focus(&mut h);
    for (typed, path) in [
        ("l", "src/lib.rs"),
        ("wid", "src/widgets"),
        ("old", "old.txt"),
    ] {
        for ch in typed.chars() {
            assert!(h.dispatch(&key(Key::Character(ch))).handled);
            assert!(h.dispatch(&key_up(Key::Character(ch))).request_tick);
        }
        assert_eq!(h.widget.selected_path().as_deref(), Some(path));
        h.dispatch(&Event::Tick { dt_ms: 1500. });
    }
    // A letter without a file is left to the shortcuts of the app.
    assert!(!h.dispatch(&key(Key::Character('x'))).handled);
}

#[test]
fn file_tree_arrow_keys_follow_aria_tree_model() {
    let mut h = host(tree(), true, false);
    focus(&mut h);
    assert_eq!(h.widget.selected_path().as_deref(), Some("src"));
    h.dispatch(&key(Key::ArrowDown));
    assert_eq!(h.widget.selected_path().as_deref(), Some("src/main.rs"));
    h.dispatch(&key(Key::End));
    assert_eq!(h.widget.selected_path().as_deref(), Some("old.txt"));
    h.dispatch(&key(Key::Home));
    // Left on an open folder collapses it, Right expands it, Right again enters it.
    h.dispatch(&key(Key::ArrowLeft));
    assert!(!h.widget.is_expanded("src"));
    assert_eq!(h.widget.row_count(), 4);
    h.dispatch(&key(Key::ArrowRight));
    assert!(h.widget.is_expanded("src"));
    h.dispatch(&key(Key::ArrowRight));
    assert_eq!(h.widget.selected_path().as_deref(), Some("src/main.rs"));
    // Left on a leaf moves to its parent.
    h.dispatch(&key(Key::ArrowLeft));
    assert_eq!(h.widget.selected_path().as_deref(), Some("src"));
}

#[test]
fn file_tree_enter_opens_files_and_toggles_folders() {
    let mut h = host(tree(), true, false);
    focus(&mut h);
    h.dispatch(&key(Key::ArrowDown));
    h.dispatch(&key(Key::Enter));
    assert_eq!(h.widget.take_activated().as_deref(), Some("src/main.rs"));
    assert_eq!(h.widget.take_activated(), None);
    h.dispatch(&key(Key::Home));
    h.dispatch(&key(Key::Enter));
    assert!(!h.widget.is_expanded("src"));
}

#[test]
fn file_tree_typeahead_and_expand_siblings() {
    let mut h = host(tree(), true, false);
    focus(&mut h);
    h.dispatch(&key(Key::Character('c')));
    assert_eq!(h.widget.selected_path().as_deref(), Some("Cargo.toml"));
    h.dispatch(&key(Key::Home));
    h.dispatch(&key(Key::Character('*')));
    assert!(h.widget.is_expanded("src"));
}

#[test]
fn file_tree_lazy_folder_requests_children_once_expanded() {
    let mut h = host(tree(), true, false);
    focus(&mut h);
    // Move to `docs` (row after the expanded src subtree).
    for _ in 0..4 {
        h.dispatch(&key(Key::ArrowDown));
    }
    assert_eq!(h.widget.selected_path().as_deref(), Some("docs"));
    h.dispatch(&key(Key::ArrowRight));
    assert_eq!(h.widget.take_load_requested().as_deref(), Some("docs"));
    h.widget
        .set_children("docs", vec![FileNode::file("guide.md")]);
    h.dispatch(&key(Key::ArrowRight));
    assert_eq!(h.widget.selected_path().as_deref(), Some("docs/guide.md"));
}

#[test]
fn file_tree_pointer_selects_activates_and_chevron_toggles() {
    let mut h = host(tree(), true, false);
    let ctx_theme = Theme::default_dark();
    let ctx = UiContext {
        theme: &ctx_theme,
        compact: false,
        scale_factor: 2.,
        focused: None,
        focus_visible: false,
    };
    h.layout();
    let row = h.widget.row_bounds(1, &ctx);
    let mid = row.center();
    h.dispatch(&down(mid));
    assert_eq!(h.widget.selected_path().as_deref(), Some("src/main.rs"));
    h.dispatch(&up(mid));
    assert_eq!(h.widget.take_activated().as_deref(), Some("src/main.rs"));
    // Chevron region of the folder row toggles on press.
    let folder = h.widget.row_bounds(0, &ctx);
    let chevron = Point::new(folder.x + 8. + 12., folder.center().y);
    h.dispatch(&down(chevron));
    assert!(!h.widget.is_expanded("src"));
}

#[test]
fn file_tree_exposes_tree_semantics_and_change_in_names() {
    let mut h = host(tree(), true, false);
    let root = h.layout();
    let sem = root.semantics.as_ref().expect("tree semantics");
    assert_eq!(sem.role, Some(AccessRole::Tree));
    let main = find_node(&root, "main.rs, modified").expect("change is part of the name");
    let s = main.semantics.as_ref().expect("row semantics");
    assert_eq!(s.role, Some(AccessRole::TreeItem));
    let src = &root.children[0];
    assert_eq!(
        src.semantics.as_ref().map(|s| s.states.expanded),
        Some(Some(true))
    );
    // Expand/Collapse assistive actions reuse the keyboard behavior.
    let id = src.id;
    h.perform_accessibility_action(id, &AccessAction::Collapse);
    assert!(!h.widget.is_expanded("src"));
    h.perform_accessibility_action(id, &AccessAction::Expand);
    assert!(h.widget.is_expanded("src"));
    let tree = h.accessibility_tree();
    assert!(tree.find_by_name("Cargo.toml").is_some());
}

#[test]
fn file_tree_change_badges_render_distinct_shapes() {
    let mut a = host(
        FileTree::new(vec![FileNode::file("a").with_change(FileChange::Added)]),
        true,
        false,
    );
    let mut m = host(
        FileTree::new(vec![FileNode::file("a").with_change(FileChange::Modified)]),
        true,
        false,
    );
    let mut d = host(
        FileTree::new(vec![FileNode::file("a").with_change(FileChange::Deleted)]),
        true,
        false,
    );
    let (pa, pm, pd) = (a.render(), m.render(), d.render());
    assert_ne!(pa.data, pm.data);
    assert_ne!(pm.data, pd.data);
    assert_ne!(pa.data, pd.data);
}

#[test]
fn file_tree_scrolls_long_lists_and_keeps_selection_visible() {
    let files: Vec<FileNode> = (0..60)
        .map(|i| FileNode::file(format!("file-{i:02}.rs")))
        .collect();
    let mut h = host(FileTree::new(files), true, false);
    focus(&mut h);
    let before = h.render();
    h.dispatch(&key(Key::End));
    assert_eq!(h.widget.selected_index(), 59);
    assert!(snapshot_differs(&mut h, &before));
    assert!(h.audit().is_empty());
}

/// Presses (and releases elsewhere) on the node named `name` so the widget holds focus there.
fn focus_node<T: Widget>(h: &mut HeadlessHost<T>, name: &str) {
    let p = center_of(h, name);
    h.dispatch(&down(p));
    h.dispatch(&up(Point::new(-5., -5.)));
}

// =================================================================== StackTrace

const JS_TRACE: &str = "TypeError: Cannot read properties of undefined (reading 'id')\n    at render (src/app.ts:42:13)\n    at update (node_modules/lib/index.js:10:5)\n    at flush (node_modules/lib/index.js:88:2)\n    at main (src/main.ts:7:1)";

fn trace() -> StackTrace {
    StackTrace::parse(JS_TRACE)
}

#[test]
fn stack_trace_parses_javascript_python_and_rust_traces() {
    let t = trace();
    assert_eq!(t.error(), "TypeError");
    assert!(t.message().starts_with("Cannot read properties"));
    assert_eq!(t.frames().len(), 4);
    assert_eq!(t.frames()[0].function, "render");
    assert_eq!(t.frames()[0].file, "src/app.ts");
    assert_eq!(
        (t.frames()[0].line, t.frames()[0].column),
        (Some(42), Some(13))
    );
    assert!(t.frames()[1].internal && t.frames()[2].internal && !t.frames()[3].internal);

    let py = StackTrace::parse(
        "ValueError: bad input\n  File \"app/main.py\", line 12, in run\n  File \"/usr/lib/site-packages/x.py\", line 3, in helper",
    );
    assert_eq!(py.frames().len(), 2);
    assert_eq!(py.frames()[0].location(), "app/main.py:12");
    assert!(py.frames()[1].internal);

    let rs = StackTrace::parse(
        "thread panicked: oops\n   0: demo::run\n             at src/main.rs:10:5\n   1: std::rt::lang_start\n             at /rustc/abc/library/std/src/rt.rs:1:1",
    );
    assert_eq!(rs.frames().len(), 2);
    assert_eq!(rs.frames()[0].function, "demo::run");
    assert_eq!(rs.frames()[0].location(), "src/main.rs:10:5");
    assert!(rs.frames()[1].internal);
}

#[test]
fn stack_trace_probe_clean_in_all_configurations() {
    audit_all(trace);
    audit_all(|| trace().with_internal_shown(true));
}

#[test]
fn stack_trace_collapses_internal_runs_into_one_summary_row() {
    let t = trace();
    // render, "Show 2 internal frames", main
    assert_eq!(t.row_count(), 3);
    assert!(!t.internal_shown());
    let mut h = host(trace(), true, false);
    let root = h.layout();
    assert!(find_node(&root, "Show 2 internal frames").is_some());
    let p = center_of(&mut h, "Show 2 internal frames");
    h.dispatch(&down(p));
    h.dispatch(&up(p));
    assert!(h.widget.internal_shown());
    // 4 frames + the Hide control.
    assert_eq!(h.widget.row_count(), 5);
    assert!(h.audit().is_empty());
}

#[test]
fn stack_trace_keyboard_walks_frames_and_opens_locations() {
    let mut h = host(trace(), true, false);
    focus_node(&mut h, "Copy stack trace");
    h.dispatch(&key(Key::ArrowDown));
    h.dispatch(&key(Key::Enter));
    let f = h.widget.take_open_request().expect("frame link activates");
    assert_eq!(f.function, "render");
    assert_eq!((f.line, f.column), (Some(42), Some(13)));
    assert!(h.widget.take_open_request().is_none());
    // Down to the summary and expand with Space.
    h.dispatch(&key(Key::ArrowDown));
    h.dispatch(&key(Key::Character(' ')));
    assert!(h.widget.internal_shown());
    assert!(h.widget.take_open_request().is_none());
    h.dispatch(&key(Key::End));
    h.dispatch(&key(Key::Enter));
    assert!(!h.widget.internal_shown(), "Hide control collapses again");
}

#[test]
fn stack_trace_pointer_click_opens_frame_and_copy_writes_clipboard() {
    let clip = Shared::default();
    let mut h = host(trace().with_clipboard(clip.clone()), true, false);
    let p = center_of(&mut h, "render at src/app.ts:42:13");
    h.dispatch(&down(p));
    h.dispatch(&up(p));
    assert_eq!(
        h.widget.take_open_request().map(|f| f.file),
        Some("src/app.ts".to_owned())
    );
    let copy = center_of(&mut h, "Copy stack trace");
    h.dispatch(&down(copy));
    h.dispatch(&up(copy));
    assert!(h.widget.copied());
    assert!(clip.0.borrow().starts_with("TypeError: Cannot read"));
    assert!(clip.0.borrow().contains("at render (src/app.ts:42:13)"));
    assert!(h.widget.copied());
    h.step_tick(1600.);
    assert!(!h.widget.copied(), "confirmation expires");
}

#[test]
fn stack_trace_semantics_use_link_and_button_roles() {
    let mut h = host(trace(), true, false);
    let root = h.layout();
    let sem = root.semantics.as_ref().expect("semantics");
    assert_eq!(sem.role, Some(AccessRole::List));
    assert!(
        sem.name
            .as_deref()
            .unwrap_or_default()
            .contains("TypeError")
    );
    let link = find_node(&root, "render at src/app.ts:42:13").expect("frame link");
    assert_eq!(
        link.semantics.as_ref().and_then(|s| s.role),
        Some(AccessRole::Link)
    );
    let summary = find_node(&root, "Show 2 internal frames").expect("summary");
    assert_eq!(
        summary.semantics.as_ref().and_then(|s| s.role),
        Some(AccessRole::Button)
    );
    assert_eq!(
        summary.semantics.as_ref().map(|s| s.states.expanded),
        Some(Some(false))
    );
    h.perform_accessibility_action(summary.id, &AccessAction::Press);
    assert!(h.widget.internal_shown());
}

// ================================================================= TestResults

fn results() -> TestResults {
    TestResults::new(vec![
        TestSuite::new(
            "parser",
            vec![
                TestCase::passed("parses empty input", 3.),
                TestCase::failed(
                    "rejects trailing comma",
                    12.,
                    TestFailure::new("assertion failed: left == right")
                        .with_diff("Err(Trailing)", "Ok(())"),
                ),
                TestCase::skipped("handles unicode"),
            ],
        ),
        TestSuite::new(
            "layout",
            vec![
                TestCase::passed("centers text", 1250.),
                TestCase::passed("wraps lines", 8.),
            ],
        ),
    ])
}

#[test]
fn test_results_probe_clean_in_all_configurations() {
    audit_all(results);
    audit_all(|| {
        let mut r = results();
        r.set_filter(StatusFilter::Failed);
        r
    });
    audit_all(|| {
        let mut r = results();
        r.set_filter(StatusFilter::Skipped);
        r
    });
}

#[test]
fn test_results_summarizes_counts_and_duration() {
    let r = results();
    assert_eq!(r.counts(), (3, 1, 1));
    assert_eq!(r.summary(), "3 passed, 1 failed, 1 skipped");
    assert_eq!(format_duration(12.), "12 ms");
    assert_eq!(format_duration(1250.), "1.25 s");
    assert!((r.total_duration_ms() - 1273.).abs() < 0.01);
}

#[test]
fn test_results_filter_hides_other_statuses_and_empty_suites() {
    let mut r = results();
    // 2 suites + 5 tests + message/expected/actual detail rows for the failure.
    assert_eq!(r.row_count(), 2 + 5 + 3);
    r.set_filter(StatusFilter::Failed);
    assert_eq!(r.row_count(), 1 + 1 + 3);
    r.set_filter(StatusFilter::Skipped);
    assert_eq!(r.row_count(), 2);
    r.set_filter(StatusFilter::All);
    assert_eq!(r.row_count(), 10);
}

#[test]
fn test_results_keyboard_navigates_chips_rows_and_toggles() {
    let mut h = host(results(), true, false);
    focus_node(&mut h, "Show All 5");
    // Right moves across the chips, Enter applies the filter.
    h.dispatch(&key(Key::ArrowRight));
    h.dispatch(&key(Key::ArrowRight));
    h.dispatch(&key(Key::Enter));
    assert_eq!(h.widget.filter(), StatusFilter::Failed);
    h.dispatch(&key(Key::ArrowDown));
    assert_eq!(
        h.widget.selected_label().as_deref(),
        Some("parser, 3 tests")
    );
    h.dispatch(&key(Key::ArrowDown));
    assert_eq!(
        h.widget.selected_label().as_deref(),
        Some("rejects trailing comma, failed, 12 ms")
    );
    // Detail rows are skipped by navigation; Enter collapses them.
    h.dispatch(&key(Key::Enter));
    assert_eq!(h.widget.row_count(), 2);
    h.dispatch(&key(Key::ArrowRight));
    assert_eq!(h.widget.row_count(), 5);
    // Left on an open failure closes it; Left again jumps to the suite; Left collapses it.
    h.dispatch(&key(Key::ArrowLeft));
    assert_eq!(h.widget.row_count(), 2);
    h.dispatch(&key(Key::ArrowLeft));
    assert_eq!(
        h.widget.selected_label().as_deref(),
        Some("parser, 3 tests")
    );
    h.dispatch(&key(Key::ArrowLeft));
    assert!(!h.widget.is_suite_open("parser"));
    // Up from the first row lands back on the active filter chip.
    h.dispatch(&key(Key::ArrowUp));
    assert!(h.widget.selected_label().is_none());
    assert!(h.audit().is_empty());
}

#[test]
fn test_results_pointer_filters_and_opens_passing_tests() {
    let mut h = host(results(), true, false);
    let chip = center_of(&mut h, "Show Skipped 1");
    h.dispatch(&down(chip));
    h.dispatch(&up(chip));
    assert_eq!(h.widget.filter(), StatusFilter::Skipped);
    let all = center_of(&mut h, "Show All 5");
    h.dispatch(&down(all));
    h.dispatch(&up(all));
    let row = center_of(&mut h, "parses empty input, passed, 3 ms");
    h.dispatch(&down(row));
    h.dispatch(&up(row));
    assert_eq!(
        h.widget.take_open_request(),
        Some(("parser".to_owned(), "parses empty input".to_owned()))
    );
    // A suite header collapses on click.
    let suite = center_of(&mut h, "layout, 2 tests");
    h.dispatch(&down(suite));
    h.dispatch(&up(suite));
    assert!(!h.widget.is_suite_open("layout"));
}

#[test]
fn test_results_semantics_and_assistive_actions() {
    let mut h = host(results(), true, false);
    let root = h.layout();
    let sem = root.semantics.as_ref().expect("semantics");
    assert_eq!(sem.role, Some(AccessRole::Tree));
    assert_eq!(
        sem.description.as_deref(),
        Some("3 passed, 1 failed, 1 skipped")
    );
    let failed = find_node(&root, "rejects trailing comma, failed, 12 ms").expect("failed test");
    let s = failed.semantics.as_ref().expect("row semantics");
    assert_eq!(s.states.expanded, Some(true), "failure details start open");
    let chip = find_node(&root, "Show Failed 1").expect("chip");
    assert_eq!(
        chip.semantics.as_ref().map(|s| s.states.pressed),
        Some(Some(Toggled::False))
    );
    h.perform_accessibility_action(failed.id, &AccessAction::Collapse);
    assert_eq!(h.widget.row_count(), 7);
    h.perform_accessibility_action(chip.id, &AccessAction::Press);
    assert_eq!(h.widget.filter(), StatusFilter::Failed);
}

#[test]
fn test_results_status_glyphs_differ_without_color() {
    let one = |t: TestCase| {
        let mut h = host(
            TestResults::new(vec![TestSuite::new("s", vec![t])]),
            true,
            false,
        );
        h.render()
    };
    let a = one(TestCase::passed("t", 1.));
    let b = one(TestCase::failed("t", 1., TestFailure::new("")));
    let c = one(TestCase::skipped("t"));
    assert_ne!(a.data, b.data);
    assert_ne!(a.data, c.data);
    assert_ne!(b.data, c.data);
}

#[test]
fn test_results_wraps_long_failure_text_instead_of_cutting_it() {
    let words: Vec<String> = (0..60).map(|i| format!("word{i:02}")).collect();
    let results = TestResults::new(vec![TestSuite::new(
        "parser",
        vec![TestCase::failed(
            "long",
            1.,
            TestFailure::new(words.join(" ")).with_diff("Ok(())", "Err(Trailing)"),
        )],
    )]);
    let mut h = HeadlessHost::new(results, Theme::default_dark(), 360, 2000, 1.0, false);
    let root = h.layout();
    assert!(
        h.widget.row_count() > 2 + 3,
        "the message takes several rows"
    );
    let shown = root
        .children
        .iter()
        .map(|n| n.label.as_str())
        .collect::<Vec<_>>()
        .join(" ");
    for word in &words {
        assert!(shown.contains(word.as_str()), "{word} is missing");
    }
    assert!(h.audit().is_empty());
}

#[test]
fn control_nodes_stay_clear_of_row_indices() {
    let top = |id: WidgetId| id.raw() & u64::from(u32::MAX) > u64::from(u32::MAX - 16);
    let mut h = host(trace(), true, false);
    let copy = h.layout();
    assert!(top(find_node(&copy, "Copy stack trace").expect("copy").id));
    let mut h = host(results(), true, false);
    let root = h.layout();
    assert!(top(find_node(&root, "Show All 5").expect("chip").id));
}

#[test]
fn file_tree_star_queues_every_lazy_sibling_and_drops_hostile_names() {
    let mut h = host(
        FileTree::new(vec![
            FileNode::lazy_folder("a"),
            FileNode::lazy_folder("b"),
            FileNode::lazy_folder("c"),
            FileNode::lazy_folder("../up"),
            FileNode::file("a"),
        ]),
        true,
        false,
    );
    assert_eq!(h.widget.visible_paths(), ["a", "b", "c"]);
    h.layout();
    h.focused = Some(h.widget.id());
    h.dispatch(&key(Key::Character('*')));
    let loads: Vec<_> = std::iter::from_fn(|| h.widget.take_load_requested()).collect();
    assert_eq!(loads, ["a", "b", "c"]);
}

// ============================================================ ActivityIndicator

fn each_indicator(mut f: impl FnMut(IndicatorStyle)) {
    for s in [
        IndicatorStyle::Dots,
        IndicatorStyle::Bars,
        IndicatorStyle::Pulse,
        IndicatorStyle::Ring,
    ] {
        f(s);
    }
}
fn nudge() -> Event {
    Event::PointerMove(Point::new(1., 1.))
}

#[test]
fn indicator_probe_clean_for_every_style_and_size() {
    each_indicator(|s| {
        for size in [IndicatorSize::Sm, IndicatorSize::Md, IndicatorSize::Lg] {
            audit_all(|| {
                ActivityIndicator::new(s)
                    .with_size(size)
                    .with_label("Thinking")
                    .with_animation(true)
            });
        }
    });
}

#[test]
fn indicator_is_static_until_animation_is_opted_in() {
    each_indicator(|s| {
        let mut h = host(ActivityIndicator::new(s), true, false);
        h.dispatch(&nudge());
        assert!(!h.is_tick_armed(), "{s:?} must not poll by default");
        let mut a = host(ActivityIndicator::new(s).with_animation(true), true, false);
        a.dispatch(&nudge());
        assert!(a.is_tick_armed(), "{s:?} polls only after opting in");
    });
}

#[test]
fn indicator_animates_calmly_and_stops_when_inactive() {
    each_indicator(|s| {
        let mut h = host(ActivityIndicator::new(s).with_animation(true), true, false);
        let still = h.render();
        h.dispatch(&nudge());
        h.step_tick(300.);
        assert!(h.widget.phase() > 0.);
        assert_ne!(
            h.render().data,
            still.data,
            "{s:?} frame changes with phase"
        );
        h.widget.set_active(false);
        assert_eq!(h.widget.phase(), 0.);
        let r = h.dispatch(&Event::Tick { dt_ms: 16. });
        assert!(!r.request_tick, "stopped indicator releases the frame loop");
    });
}

#[test]
fn indicator_is_fully_static_under_reduced_motion() {
    each_indicator(|s| {
        let mut h = host(
            ActivityIndicator::new(s)
                .with_animation(true)
                .with_label("Working"),
            true,
            false,
        );
        h.theme.motion.reduced = true;
        let before = h.render();
        let r = h.dispatch(&nudge());
        assert!(!r.request_tick && !h.is_tick_armed());
        h.dispatch(&Event::Tick { dt_ms: 500. });
        assert_eq!(h.widget.phase(), 0.);
        assert_eq!(h.render().data, before.data);
    });
}

#[test]
fn indicator_announces_busy_state_without_a_live_region() {
    let mut h = host(
        ActivityIndicator::new(IndicatorStyle::Dots).with_label("Thinking"),
        true,
        false,
    );
    let root = h.layout();
    let sem = root.semantics.as_ref().expect("semantics");
    assert_eq!(sem.role, Some(AccessRole::ProgressBar));
    assert_eq!(sem.name.as_deref(), Some("Thinking"));
    assert_eq!(
        sem.value.as_ref().map(|v| v.display()).as_deref(),
        Some("Busy")
    );
    assert_eq!(sem.live, rusty_gui::accessibility::LivePoliteness::Off);
    h.widget.set_active(false);
    let root = h.layout();
    assert_eq!(
        root.semantics
            .as_ref()
            .and_then(|s| s.value.as_ref())
            .map(|v| v.display())
            .as_deref(),
        Some("Idle")
    );
}

#[test]
fn indicator_styles_and_sizes_render_differently() {
    let mut shots = Vec::new();
    each_indicator(|s| {
        let mut h = host(ActivityIndicator::new(s), true, false);
        shots.push(h.render().data);
    });
    for i in 0..shots.len() {
        for j in i + 1..shots.len() {
            assert_ne!(shots[i], shots[j]);
        }
    }
}

// ======================================================================== Orb

const STATES: [OrbState; 4] = [
    OrbState::Idle,
    OrbState::Listening,
    OrbState::Thinking,
    OrbState::Speaking,
];

#[test]
fn orb_probe_clean_for_every_state_and_size() {
    for st in STATES {
        for size in [OrbSize::Sm, OrbSize::Md, OrbSize::Lg] {
            audit_all(|| Orb::new().with_state(st).with_size(size));
        }
    }
}

#[test]
fn orb_level_is_clamped_and_nan_is_silence() {
    let mut o = Orb::new();
    o.set_level(3.);
    assert_eq!(o.level(), 1.);
    o.set_level(-1.);
    assert_eq!(o.level(), 0.);
    o.set_level(f32::NAN);
    assert_eq!(o.level(), 0.);
}

#[test]
fn orb_that_rests_is_still_and_active_states_request_frames() {
    let rested = Orb::new().with_rest_after(Some(std::time::Duration::ZERO));
    let mut idle = host(rested, true, false);
    idle.dispatch(&nudge());
    assert!(!idle.is_tick_armed(), "a resting orb costs no frames");
    for st in [OrbState::Listening, OrbState::Thinking, OrbState::Speaking] {
        let mut h = host(Orb::new().with_state(st), true, false);
        h.dispatch(&nudge());
        assert!(h.is_tick_armed(), "{st:?}");
    }
}

#[test]
fn orb_speaking_tracks_the_audio_level_with_smoothing() {
    let mut h = host(Orb::new().with_state(OrbState::Speaking), true, false);
    h.dispatch(&nudge());
    let quiet = h.render();
    h.widget.set_level(1.);
    assert_eq!(h.widget.displayed_level(), 0., "smoothing, not a jump");
    h.step_tick(60.);
    let mid = h.widget.displayed_level();
    assert!(mid > 0. && mid < 1.);
    for _ in 0..20 {
        h.step_tick(60.);
    }
    assert!(h.widget.displayed_level() > 0.95);
    assert_ne!(h.render().data, quiet.data);
}

#[test]
fn orb_reduced_motion_is_a_static_glyph_with_label() {
    for st in STATES {
        let mut h = host(Orb::new().with_state(st), true, false);
        h.theme.motion.reduced = true;
        let before = h.render();
        h.widget.set_level(1.);
        let r = h.dispatch(&nudge());
        assert!(!r.request_tick && !h.is_tick_armed(), "{st:?}");
        h.dispatch(&Event::Tick { dt_ms: 500. });
        assert_eq!(h.render().data, before.data, "{st:?} must not move");
    }
    // The state glyph and caption make every state distinct even when static.
    let shots: Vec<_> = STATES
        .iter()
        .map(|st| {
            let mut h = host(Orb::new().with_state(*st), true, false);
            h.theme.motion.reduced = true;
            h.render().data
        })
        .collect();
    for i in 0..4 {
        for j in i + 1..4 {
            assert_ne!(shots[i], shots[j]);
        }
    }
}

#[test]
fn orb_exposes_state_to_assistive_technology() {
    for st in STATES {
        let mut h = host(Orb::new().with_state(st), true, false);
        let root = h.layout();
        let name = root
            .semantics
            .as_ref()
            .and_then(|s| s.name.clone())
            .expect("name");
        assert_eq!(name, format!("Agent {}", st.label().to_lowercase()));
    }
    assert_eq!(OrbState::Thinking.label(), "Thinking");
}

// ================================================================ AgentAvatar

#[test]
fn agent_avatar_pattern_is_deterministic_symmetric_and_non_empty() {
    for seed in ["Ada Lovelace", "agent-7", "", "x", "Grace Hopper"] {
        let a = agent_avatar_pattern(seed);
        assert_eq!(a, agent_avatar_pattern(seed));
        assert!(a.iter().flatten().any(|v| *v != 0), "{seed:?}");
        for row in a {
            for x in 0..PATTERN_CELLS / 2 {
                assert_eq!(row[x], row[PATTERN_CELLS - 1 - x]);
            }
        }
        let (p, s) = agent_avatar_hues(seed);
        assert!(p < DATA_PALETTE_LEN && s < DATA_PALETTE_LEN && p != s);
    }
    assert_ne!(
        agent_avatar_pattern("Ada Lovelace"),
        agent_avatar_pattern("Grace Hopper")
    );
}

#[test]
fn agent_avatar_probe_clean_for_sizes_and_statuses() {
    let states = [
        None,
        Some(ActivityState::Idle),
        Some(ActivityState::Queued),
        Some(ActivityState::Working),
        Some(ActivityState::NeedsInput),
        Some(ActivityState::Done),
        Some(ActivityState::Failed),
    ];
    for size in [AvatarSize::Sm, AvatarSize::Md, AvatarSize::Lg] {
        for st in states {
            audit_all(|| {
                let a = AgentAvatar::new("Ada Lovelace").with_size(size);
                match st {
                    Some(s) => a.with_status(s),
                    None => a,
                }
            });
        }
    }
}

#[test]
fn agent_avatar_status_is_shape_coded_and_named() {
    let shot = |s: Option<ActivityState>| {
        let mut a = AgentAvatar::new("Ada Lovelace");
        a.set_status(s);
        host(a, true, false).render().data
    };
    let plain = shot(None);
    let done = shot(Some(ActivityState::Done));
    let failed = shot(Some(ActivityState::Failed));
    let waiting = shot(Some(ActivityState::NeedsInput));
    assert_ne!(plain, done);
    assert_ne!(done, failed);
    assert_ne!(done, waiting);
    let mut h = host(
        AgentAvatar::new("Ada Lovelace").with_status(ActivityState::NeedsInput),
        true,
        false,
    );
    let root = h.layout();
    assert_eq!(
        root.semantics
            .as_ref()
            .and_then(|s| s.name.clone())
            .as_deref(),
        Some("Ada Lovelace, needs input")
    );
    assert_eq!(
        root.semantics.as_ref().and_then(|s| s.role),
        Some(AccessRole::Image)
    );
}

#[test]
fn agent_avatar_same_seed_same_pixels_and_different_seed_differs() {
    let a = host(AgentAvatar::new("agent-1"), true, false).render().data;
    let b = host(AgentAvatar::new("agent-1"), true, false).render().data;
    let c = host(AgentAvatar::new("agent-2"), true, false).render().data;
    assert_eq!(a, b);
    assert_ne!(a, c);
}

// ================================================================ VoiceSession

fn voice() -> VoiceSession {
    let mut v = VoiceSession::new();
    v.push_caption("You", "What changed in the last build?");
    v.push_caption("Agent", "Two tests failed in the parser suite.");
    v.set_interim("You", "Can you open the first");
    v.set_level(0.6);
    v.set_elapsed("02:14");
    v
}

#[test]
fn voice_probe_clean_in_all_states_and_configurations() {
    audit_all(voice);
    for st in [OrbState::Thinking, OrbState::Speaking] {
        audit_all(|| {
            let mut v = voice();
            v.set_agent_state(st);
            v
        });
    }
    audit_all(|| voice().with_mode(TalkMode::PushToTalk));
    audit_all(|| {
        let mut v = voice();
        v.set_agent_state(OrbState::Speaking);
        v
    });
}

#[test]
fn voice_toggle_mode_starts_and_stops_with_click_and_keyboard() {
    let mut h = host(voice(), true, false);
    let mic = center_of(&mut h, "Start talking");
    h.dispatch(&down(mic));
    h.dispatch(&up(mic));
    assert!(h.widget.is_talking());
    assert_eq!(h.widget.orb_state(), OrbState::Listening);
    assert_eq!(h.widget.take_events(), vec![VoiceEvent::TalkStart]);
    // Keyboard: Space toggles while the mic is focused.
    h.dispatch(&key(Key::Character(' ')));
    h.dispatch(&key_up(Key::Character(' ')));
    assert!(!h.widget.is_talking());
    assert_eq!(h.widget.take_events(), vec![VoiceEvent::TalkEnd]);
    h.dispatch(&key(Key::Enter));
    h.dispatch(&key_up(Key::Enter));
    assert!(h.widget.is_talking());
}

#[test]
fn voice_push_to_talk_transmits_only_while_held() {
    let mut h = host(voice().with_mode(TalkMode::PushToTalk), true, false);
    let mic = center_of(&mut h, "Hold to talk");
    h.dispatch(&down(mic));
    assert!(h.widget.is_talking(), "press feedback is immediate");
    assert_eq!(h.widget.take_events(), vec![VoiceEvent::TalkStart]);
    h.dispatch(&up(Point::new(5., 5.)));
    assert!(!h.widget.is_talking(), "release anywhere ends capture");
    assert_eq!(h.widget.take_events(), vec![VoiceEvent::TalkEnd]);
    // Space held; auto-repeat does not restart; release ends.
    h.dispatch(&key(Key::Character(' ')));
    h.dispatch(&key(Key::Character(' ')));
    assert!(h.widget.is_talking());
    assert_eq!(h.widget.take_events(), vec![VoiceEvent::TalkStart]);
    h.dispatch(&key_up(Key::Character(' ')));
    assert!(!h.widget.is_talking());
    // Losing focus while held must not leave the microphone open.
    h.dispatch(&key(Key::Enter));
    assert!(h.widget.is_talking());
    h.dispatch(&Event::FocusLost);
    assert!(!h.widget.is_talking());
}

#[test]
fn voice_arrow_keys_reach_every_control_and_mute_blocks_the_mic() {
    let mut h = host(voice(), true, false);
    let mic = center_of(&mut h, "Start talking");
    h.dispatch(&down(mic));
    h.dispatch(&up(Point::new(-5., -5.)));
    assert_eq!(h.widget.focused_control(), 0);
    h.dispatch(&key(Key::ArrowRight));
    assert_eq!(h.widget.focused_control(), 1);
    h.dispatch(&key(Key::Enter));
    h.dispatch(&key_up(Key::Enter));
    assert!(h.widget.is_muted());
    assert_eq!(h.widget.take_events(), vec![VoiceEvent::Muted(true)]);
    assert_eq!(h.widget.orb_state(), OrbState::Muted, "the orb says so too");
    // Muted: the mic cannot start; the level meter reads empty.
    h.dispatch(&key(Key::Home));
    h.dispatch(&key(Key::Enter));
    h.dispatch(&key_up(Key::Enter));
    assert!(!h.widget.is_talking());
    h.dispatch(&key(Key::ArrowRight));
    h.dispatch(&key(Key::ArrowRight));
    h.dispatch(&key(Key::Enter));
    h.dispatch(&key_up(Key::Enter));
    assert_eq!(h.widget.mode(), TalkMode::PushToTalk);
    h.dispatch(&key(Key::End));
    h.dispatch(&key(Key::Enter));
    h.dispatch(&key_up(Key::Enter));
    assert!(h.widget.is_ended());
    assert!(h.widget.take_events().contains(&VoiceEvent::EndCall));
    assert_eq!(h.widget.orb_state(), OrbState::Idle);
    assert!(h.audit().is_empty());
}

#[test]
fn voice_muting_while_talking_stops_capture() {
    let mut v = voice();
    v.set_level(0.9);
    let mut h = host(v, true, false);
    let mic = center_of(&mut h, "Start talking");
    h.dispatch(&down(mic));
    h.dispatch(&up(mic));
    h.widget.take_events();
    let mute = center_of(&mut h, "Mute");
    h.dispatch(&down(mute));
    h.dispatch(&up(mute));
    assert!(!h.widget.is_talking());
    assert_eq!(
        h.widget.take_events(),
        vec![VoiceEvent::TalkEnd, VoiceEvent::Muted(true)]
    );
}

#[test]
fn voice_meter_and_captions_follow_inputs() {
    let mut v = VoiceSession::new();
    v.set_level(0.5);
    assert_eq!(v.lit_segments(), 8);
    v.set_level(2.);
    assert_eq!(v.lit_segments(), 16);
    v.set_level(f32::NAN);
    assert_eq!(v.lit_segments(), 0);
    for i in 0..5 {
        v.push_caption("Agent", format!("line {i}"));
    }
    assert_eq!(v.captions().len(), 3);
    assert_eq!(v.captions()[2].text, "line 4");
    v.set_interim("You", "hel");
    v.set_interim("You", "hello");
    assert_eq!(v.captions().iter().filter(|c| c.interim).count(), 1);
    v.push_caption("You", "hello there");
    assert!(v.captions().iter().all(|c| !c.interim));
}

#[test]
fn voice_reduced_motion_is_static_and_active_states_tick() {
    let mut h = host(voice(), true, false);
    h.dispatch(&nudge());
    for _ in 0..500 {
        h.step_tick(33.);
    }
    assert!(!h.is_tick_armed(), "an idle agent rests after a while");
    h.widget.set_agent_state(OrbState::Speaking);
    h.dispatch(&nudge());
    assert!(h.is_tick_armed());
    let mut r = host(voice(), true, false);
    r.theme.motion.reduced = true;
    r.widget.set_agent_state(OrbState::Speaking);
    let before = r.render();
    r.dispatch(&nudge());
    assert!(!r.is_tick_armed());
    r.dispatch(&Event::Tick { dt_ms: 400. });
    assert_eq!(r.render().data, before.data);
}

#[test]
fn voice_semantics_expose_toggle_state_and_meter_value() {
    let mut h = host(voice(), true, false);
    let root = h.layout();
    let sem = root.semantics.as_ref().expect("semantics");
    assert_eq!(sem.role, Some(AccessRole::Toolbar));
    assert!(
        sem.description
            .as_deref()
            .unwrap_or_default()
            .contains("02:14")
    );
    let mic = find_node(&root, "Start talking").expect("mic");
    assert_eq!(
        mic.semantics.as_ref().map(|s| s.states.pressed),
        Some(Some(Toggled::False))
    );
    let meter = find_node(&root, "Input level").expect("meter");
    assert_eq!(
        meter
            .semantics
            .as_ref()
            .and_then(|s| s.value.as_ref())
            .map(|v| v.display())
            .as_deref(),
        Some("60")
    );
    let captions = root
        .children
        .iter()
        .find(|c| c.label.starts_with("Captions: "))
        .expect("captions node");
    assert!(captions.label.contains("Two tests failed"));
    // Assistive Press toggles capture even in push-to-talk mode.
    let mut p = host(voice().with_mode(TalkMode::PushToTalk), true, false);
    let root = p.layout();
    let mic = find_node(&root, "Hold to talk").expect("mic").id;
    p.perform_accessibility_action(mic, &AccessAction::Press);
    assert!(p.widget.is_talking());
    let root = p.layout();
    let mic = find_node(&root, "Release to send").expect("mic");
    assert_eq!(
        mic.semantics.as_ref().map(|s| s.states.pressed),
        Some(Some(Toggled::True))
    );
}

#[test]
fn voice_mic_uses_the_accent_only_while_transmitting() {
    let mut idle = host(voice(), true, false);
    let mut live = host(voice(), true, false);
    let mic = center_of(&mut live, "Start talking");
    live.dispatch(&down(mic));
    live.dispatch(&up(mic));
    assert_ne!(idle.render().data, live.render().data);
}

// ================================================================ ArtifactCard

const SNIPPET: &str = "fn main() {\n    println!(\"hello\");\n}\n";

fn code_card() -> ArtifactCard {
    ArtifactCard::code("src/main.rs", Language::Rust, SNIPPET).with_preview_height(160.)
}
fn table_card() -> ArtifactCard {
    ArtifactCard::table(
        "Results",
        vec![
            TableColumn::new("name", "Name"),
            TableColumn::new("score", "Score"),
        ],
        vec![
            TableRow::new("1", vec!["Ada Lovelace".into(), "98".into()]),
            TableRow::new("2", vec!["Grace Hopper".into(), "97".into()]),
        ],
    )
    .with_preview_height(160.)
}
fn md_card() -> ArtifactCard {
    ArtifactCard::markdown("Release notes", "# Notes\n\n- one\n- two\n\nSee `main.rs`.")
        .with_preview_height(160.)
}

#[test]
fn artifact_card_probe_clean_for_every_kind() {
    audit_all(code_card);
    audit_all(table_card);
    audit_all(md_card);
    audit_all(|| {
        ArtifactCard::text("notes.txt", "plain words\nsecond line").with_preview_height(120.)
    });
}

#[test]
fn artifact_card_actions_depend_on_kind() {
    assert_eq!(
        code_card().actions(),
        [ArtifactAction::Open, ArtifactAction::Download]
    );
    assert_eq!(
        table_card().actions(),
        [
            ArtifactAction::Open,
            ArtifactAction::Copy,
            ArtifactAction::Download
        ]
    );
    assert_eq!(code_card().kind(), ArtifactKind::Code);
    assert_eq!(ArtifactKind::Markdown.label(), "Markdown");
    assert_eq!(code_card().copy_text(), SNIPPET);
    assert_eq!(
        table_card().copy_text(),
        "Name\tScore\nAda Lovelace\t98\nGrace Hopper\t97"
    );
}

#[test]
fn artifact_card_pointer_and_keyboard_trigger_actions() {
    let clip = Shared::default();
    let mut h = host(table_card().with_clipboard(clip.clone()), true, false);
    let open = center_of(&mut h, "Open Results");
    h.dispatch(&down(open));
    h.dispatch(&up(open));
    assert_eq!(h.widget.take_actions(), vec![ArtifactAction::Open]);
    // Arrow to Copy and press Space.
    h.dispatch(&key(Key::ArrowRight));
    h.dispatch(&key(Key::Character(' ')));
    assert_eq!(h.widget.take_actions(), vec![ArtifactAction::Copy]);
    assert!(h.widget.copied());
    assert_eq!(
        *clip.0.borrow(),
        "Name\tScore\nAda Lovelace\t98\nGrace Hopper\t97"
    );
    h.dispatch(&key(Key::End));
    h.dispatch(&key(Key::Enter));
    assert_eq!(h.widget.take_actions(), vec![ArtifactAction::Download]);
    // Confirmation clears after a tick.
    h.step_tick(1600.);
    assert!(!h.widget.copied());
}

#[test]
fn artifact_card_preview_receives_keyboard_only_after_arrow_down_and_escape_returns() {
    let mut h = host(code_card(), true, false);
    let open = center_of(&mut h, "Open src/main.rs");
    h.dispatch(&down(open));
    h.dispatch(&up(Point::new(-5., -5.)));
    assert!(!h.widget.preview_has_focus());
    h.dispatch(&key(Key::ArrowDown));
    assert!(h.widget.preview_has_focus());
    h.dispatch(&key(Key::Escape));
    assert!(!h.widget.preview_has_focus());
    // Clicking inside the preview focuses it.
    let c = h.widget.preview_bounds().center();
    h.layout();
    let c2 = h.widget.preview_bounds().center();
    assert_eq!(c, c2);
    h.dispatch(&down(c2));
    assert!(h.widget.preview_has_focus());
    assert!(h.audit().is_empty());
}

#[test]
fn artifact_card_embeds_existing_preview_widgets() {
    let mut h = host(md_card(), true, false);
    let root = h.layout();
    // Preview node is the last child and sits inside the card.
    let preview = root.children.last().expect("preview node");
    assert!(root.bounds.inflate(1.).contains(preview.bounds.center()));
    assert!(preview.bounds.width > 100.);
    let mut t = host(table_card(), true, false);
    let root = t.layout();
    assert!(root.children.len() >= 4, "3 actions + embedded table");
}

#[test]
fn artifact_card_semantics_name_the_artifact_and_buttons() {
    let mut h = host(table_card(), true, false);
    let root = h.layout();
    let sem = root.semantics.as_ref().expect("semantics");
    assert_eq!(sem.role, Some(AccessRole::Toolbar));
    assert_eq!(sem.name.as_deref(), Some("Table artifact: Results"));
    let dl = find_node(&root, "Download Results").expect("download button");
    assert_eq!(
        dl.semantics.as_ref().and_then(|s| s.role),
        Some(AccessRole::Button)
    );
    h.perform_accessibility_action(dl.id, &AccessAction::Press);
    assert_eq!(h.widget.take_actions(), vec![ArtifactAction::Download]);
}

#[test]
fn artifact_card_kinds_render_distinct_badges() {
    let shots: Vec<_> = [code_card(), table_card(), md_card()]
        .into_iter()
        .map(|c| host(c, true, false).render().data)
        .collect();
    assert_ne!(shots[0], shots[1]);
    assert_ne!(shots[1], shots[2]);
}

#[test]
fn image_attachment_offers_binary_actions_and_alt_text() {
    for t in [Theme::default_dark(), Theme::default_light()] {
        for compact in [false, true] {
            let data = rusty_gui::scene::ImageData::from_solid(24, 18, t.palette.text);
            let card = ArtifactCard::image(
                "map.png",
                rusty_gui::Image::new(data.into()).with_alt("Harbor"),
            );
            assert_eq!(
                card.actions(),
                [ArtifactAction::Open, ArtifactAction::Download]
            );
            let mut h = HeadlessHost::new(card, t.clone(), 390, 420, 2., compact);
            assert!(h.audit().is_empty(), "{:?}", h.audit());
            let pos = h.widget.action_bounds(ArtifactAction::Open).center();
            h.dispatch(&down(pos));
            h.dispatch(&up(pos));
            assert_eq!(h.widget.take_actions(), [ArtifactAction::Open]);
        }
    }
}

#[test]
fn voice_controls_fit_demo_and_phone_panels() {
    for theme in [Theme::default_light(), Theme::default_dark()] {
        for compact in [false, true] {
            for width in [320, 390, 424, 560] {
                let mut h = HeadlessHost::new(
                    voice().with_mode(TalkMode::PushToTalk),
                    theme.clone(),
                    width,
                    H,
                    2.,
                    compact,
                )
                .with_padding(Insets::all(0.));
                let findings = h.audit();
                assert!(
                    findings.is_empty(),
                    "{width} compact={compact}: {findings:#?}"
                );
                let mic = h.widget.control_bounds(0);
                let end = h.widget.control_bounds(3);
                assert!(end.right() <= width as f32 - theme.spacing.s4 + 0.01);
                assert_eq!(mic.y < end.y, width <= 424);
                h.dispatch(&down(mic.center()));
                assert!(h.widget.is_talking());
                h.dispatch(&up(mic.center()));
                h.dispatch(&key(Key::End));
                h.dispatch(&key(Key::Enter));
                assert!(h.widget.is_ended());
            }
        }
    }
}

#[test]
fn voice_push_to_talk_closes_the_microphone_after_arrows_while_held() {
    let mut h = host(voice().with_mode(TalkMode::PushToTalk), true, false);
    h.layout();
    h.focused = Some(h.widget.id());
    h.dispatch(&key(Key::Character(' ')));
    assert!(h.widget.is_talking());
    for k in [Key::ArrowRight, Key::End, Key::ArrowLeft] {
        h.dispatch(&key(k));
    }
    h.dispatch(&key_up(Key::Character(' ')));
    assert!(!h.widget.is_talking());
    assert_eq!(
        h.widget.take_events(),
        vec![VoiceEvent::TalkStart, VoiceEvent::TalkEnd]
    );
}
