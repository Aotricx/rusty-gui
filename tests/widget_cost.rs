//! Allocation work after the first layout, independent of the speed of the machine.
//! Keep the same page on screen and grow just the data behind it.
use rusty_gui::{platform::headless::HeadlessHost, prelude::*};
use std::{
    alloc::{GlobalAlloc, Layout, System},
    cell::Cell,
};

thread_local! {
    static BYTES: Cell<usize> = const { Cell::new(0) };
}

struct Counting;

// SAFETY: forward the original pointer, size and layout unchanged to System.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        BYTES.with(|b| b.set(b.get().wrapping_add(layout.size())));
        // SAFETY: the layout is the caller's.
        unsafe { System.alloc(layout) }
    }
    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        // SAFETY: the allocation came from System with this layout.
        unsafe { System.dealloc(ptr, layout) }
    }
}

#[global_allocator]
static ALLOCATOR: Counting = Counting;

fn bytes<T>(work: impl FnOnce() -> T) -> usize {
    let start = BYTES.with(Cell::get);
    let _ = work();
    BYTES.with(Cell::get).wrapping_sub(start)
}

fn host<W: Widget>(widget: W) -> HeadlessHost<W> {
    HeadlessHost::new(widget, Theme::default_dark(), 840, 560, 2., false).with_padding(Insets::ZERO)
}

fn same_page(work: impl Fn(usize) -> usize) {
    let small = work(256);
    let large = work(4096);
    eprintln!("256 rows {small} B, 4096 rows {large} B");
    // Allow changes in count labels and shaping buffers, but not even a
    // single extra vector of row indices for the offscreen data.
    assert!(large <= small + 8192, "{small} vs {large} bytes");
}

#[test]
fn evaluation_reuses_case_widths_and_scores_between_results() {
    same_page(|n| {
        let cases = (0..n)
            .map(|i| {
                EvalCase::new(i.to_string(), format!("Question {i}"))
                    .with_scores([EvalScore::new(0.9)])
            })
            .collect();
        let mut h = host(
            EvalBoard::new(["Atlas"])
                .with_cases(cases)
                .with_only_regressions(true),
        );
        h.layout();
        let work = bytes(|| h.layout());
        h.widget
            .set_score("5", 0, EvalScore::new(0.1).with_baseline(0.9));
        h.layout();
        assert_eq!(h.widget.visible_ids(), ["5"]);
        work
    });
}

#[test]
fn browsing_a_test_run_does_not_rewrap_or_copy_offscreen_failures() {
    same_page(|n| {
        let cases = (0..n)
            .map(|i| TestCase::failed(i.to_string(), 1., TestFailure::new("Missing file")))
            .collect();
        let mut h = host(TestResults::new(vec![TestSuite::new("Files", cases)]));
        let r = h.layout().bounds;
        h.focused = Some(h.widget.id());
        let work = bytes(|| {
            h.widget.measure(Constraints::tight(r.size()), &h.context());
            h.press_key(Key::End);
        });
        assert!(
            h.widget
                .selected_label()
                .unwrap()
                .contains(&(n - 1).to_string())
        );
        work
    });
}

#[test]
fn memory_search_reuses_matches_until_the_data_changes() {
    same_page(|n| {
        let rows = (0..n)
            .map(|i| MemoryEntry::new(i.to_string(), "Travel"))
            .collect();
        let mut h = host(MemoryList::new(rows).with_query("mail"));
        h.layout();
        let work = bytes(|| h.layout());
        h.widget.push(MemoryEntry::new("12", "Mail"));
        h.layout();
        assert_eq!(h.widget.visible_ids(), ["12"]);
        work
    });
}

#[test]
fn search_progress_keeps_the_ranking_until_sources_change() {
    same_page(|n| {
        let hits = (0..n)
            .map(|i| Passage::new(i.to_string(), "Book", "Page").with_score((i % 10) as f32 / 10.))
            .collect();
        let mut h = host(
            RetrievalView::new("page", hits)
                .with_filter(PassageUse::Read)
                .with_searching(true),
        );
        h.layout();
        h.dispatch(&Event::Tick { dt_ms: 16. });
        let work = bytes(|| h.layout());
        h.widget.set_use("2", PassageUse::Read);
        h.widget.set_use("9", PassageUse::Used(1));
        h.layout();
        assert_eq!(h.widget.visible_ids(), ["9", "2"]);
        work
    });
}

#[test]
fn moving_in_a_filtered_model_catalog_keeps_the_matches() {
    same_page(|n| {
        let routes = (0..n)
            .map(|i| ModelRoute::new("a", "Atlas", &i.to_string(), &format!("Model {i}")))
            .collect();
        let mut h = host(ModelPicker::new(routes));
        h.widget.set_viewport(h.viewport());
        h.click_on("Model").unwrap();
        h.type_text("mo");
        h.layout();
        let work = bytes(|| {
            h.press_key(Key::End);
            h.layout();
        });
        h.press_key(Key::Enter);
        assert_eq!(h.widget.take_changed().unwrap().model, (n - 1).to_string());
        work
    });
}

#[test]
fn memory_ticks_visit_only_pending_undo_rows() {
    let rows = (0..4096)
        .map(|i| MemoryEntry::new(i.to_string(), "Travel"))
        .collect();
    let mut h = host(MemoryList::new(rows));
    h.layout();
    let tick = Event::Tick { dt_ms: 16. };
    let idle = bytes(|| h.dispatch(&tick));
    h.widget.forget("1");
    h.layout();
    let waiting = bytes(|| h.dispatch(&tick));
    eprintln!("{idle} idle, {waiting} waiting");
    assert!(
        idle < 2048 && waiting < 2048,
        "{idle} idle, {waiting} waiting"
    );
    assert!(!h.dispatch(&Event::Tick { dt_ms: 8000. }).request_tick);
    assert_eq!(
        h.widget.take_event(),
        Some(MemoryEvent::Forgotten("1".into()))
    );
}

#[test]
fn moving_over_a_trace_does_not_rebuild_the_frame_list() {
    same_page(|n| {
        let frames = (0..n)
            .map(|_| StackFrame::new("run", "main.rs", Some(10), None))
            .collect();
        let mut h = host(StackTrace::new("Error", "Missing file", frames));
        let pos = h.layout().bounds.center();
        let work = bytes(|| h.dispatch(&Event::PointerMove(pos)));
        assert_eq!(h.widget.row_count(), n);
        work
    });
}

#[test]
fn reading_daily_spend_reuses_the_grouped_breakdown() {
    same_page(|n| {
        let mut meter = CostMeter::new("June", 100.).with_days(vec![1., 2.], 30);
        for i in 0..n {
            meter = meter.with_part(format!("Tool {i}"), 1.);
        }
        let mut h = host(meter);
        h.layout();
        let work = bytes(|| h.layout());
        assert_eq!(h.widget.spent(), 3.);
        let others = format!("{} others", n - 5);
        assert!(
            h.accessibility_tree()
                .iter()
                .any(|row| row.label.starts_with(&others))
        );
        h.widget = h.widget.with_part("Latest", 12.);
        assert!(
            h.accessibility_tree()
                .iter()
                .any(|row| row.label.starts_with("Latest"))
        );
        work
    });
}
