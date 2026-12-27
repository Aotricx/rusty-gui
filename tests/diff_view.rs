//! DiffView: layouts, folding, virtualisation, selection, copy, hunk keys, audits.
use rusty_gui::clipboard::{Clipboard, MemoryClipboard};
use rusty_gui::diff::{DiffLayout, DiffModel, DiffOptions, parse_patch};
use rusty_gui::syntax::Lang;
use rusty_gui::*;
use std::{cell::RefCell, ops::Range, rc::Rc};

#[derive(Clone, Default)]
struct Shared(Rc<RefCell<MemoryClipboard>>);
impl Clipboard for Shared {
    fn read_text(&mut self) -> Result<Option<String>, ClipboardError> {
        self.0.borrow_mut().read_text()
    }
    fn write_text(&mut self, t: &str) -> Result<(), ClipboardError> {
        self.0.borrow_mut().write_text(t)
    }
}

fn matrix(mut f: impl FnMut(&UiContext<'_>)) {
    for theme in [Theme::default_dark(), Theme::default_light()] {
        for compact in [false, true] {
            f(&UiContext {
                theme: &theme,
                compact,
                scale_factor: 2.,
                focused: None,
                focus_visible: true,
            });
        }
    }
}
fn key(k: Key, m: Modifiers) -> Event {
    Event::KeyDown {
        keypad: false,
        key: k,
        modifiers: m,
    }
}
fn down(p: Point) -> Event {
    Event::PointerDown {
        pos: p,
        button: MouseButton::Left,
        modifiers: Modifiers::default(),
    }
}
fn up(p: Point) -> Event {
    Event::PointerUp {
        pos: p,
        button: MouseButton::Left,
        modifiers: Modifiers::default(),
    }
}
fn sample() -> DiffModel {
    DiffModel::from_texts(
        "fn a() {\n    one();\n    two();\n}\n\nfn b() {}\n",
        "fn a() {\n    one();\n    three();\n}\n\nfn b() {}\nfn c() {}\n",
        DiffOptions::default(),
    )
}
fn big() -> DiffModel {
    let old: String = (0..100_000).map(|i| format!("let v{i} = {i};\n")).collect();
    let mut new = old.replace("let v500 = 500;", "let v500 = 501;");
    new = new.replace("let v90000 = 90000;", "let v90000 = 1;");
    DiffModel::from_texts(&old, &new, DiffOptions::default())
}
const R: Rect = Rect {
    x: 8.,
    y: 8.,
    width: 900.,
    height: 400.,
};

#[test]
fn four_mode_audit_and_layout_fallback() {
    matrix(|c| {
        let mut v = DiffView::new(sample()).with_language(Lang::Rust);
        let n = v.layout(R, c);
        assert!(
            audit_tree(&n, R, c.compact).is_empty(),
            "{:?}",
            audit_tree(&n, R, c.compact)
        );
        // Compact uses touch sizing, which always shows the single-column layout.
        let want = if c.compact {
            DiffLayout::Unified
        } else {
            DiffLayout::SideBySide
        };
        assert_eq!(v.effective_layout(), want);
        let mut px = Pixmap::new(940, 430, 2.);
        v.paint(&mut px.canvas(), c);
        let mut narrow = DiffView::new(sample());
        narrow.layout(Rect::new(0., 0., 400., 300.), c);
        assert_eq!(narrow.effective_layout(), DiffLayout::Unified);
    });
}

#[test]
fn unified_and_split_row_counts() {
    let c = &UiContext {
        theme: &Theme::default_dark(),
        compact: false,
        scale_factor: 1.,
        focused: None,
        focus_visible: false,
    };
    let mut v = DiffView::new(sample());
    v.layout(R, c);
    let split = v.row_count();
    v.set_layout(DiffLayout::Unified);
    v.layout(R, c);
    assert_eq!(v.effective_layout(), DiffLayout::Unified);
    assert!(v.row_count() > split);
    assert_eq!(v.hunk_count(), 2);
}

#[test]
fn only_a_window_of_a_huge_diff_is_painted_and_folds_keep_it_small() {
    let c = &UiContext {
        theme: &Theme::default_dark(),
        compact: false,
        scale_factor: 1.,
        focused: None,
        focus_visible: false,
    };
    let mut v = DiffView::new(big()).with_context(Some(3));
    v.layout(R, c);
    assert!(v.row_count() < 40);
    let mut full = DiffView::new(big());
    full.layout(R, c);
    assert!(full.row_count() >= 100_000);
    let mut px = Pixmap::new(940, 430, 1.);
    full.paint(&mut px.canvas(), c);
    assert!(full.painted_rows() <= 40, "{}", full.painted_rows());
    full.handle_event(
        &Event::Scroll {
            pos: Point::new(100., 100.),
            delta_x: 0.,
            delta_y: 1.0e6,
            modifiers: Modifiers::default(),
        },
        c,
    );
    full.layout(R, c);
    full.paint(&mut px.canvas(), c);
    assert!(full.painted_rows() <= 40);
    assert!(full.scroll_offset().y > 1000.);
}

#[test]
fn clicking_a_fold_reveals_its_lines() {
    let c = &UiContext {
        theme: &Theme::default_dark(),
        compact: false,
        scale_factor: 1.,
        focused: None,
        focus_visible: false,
    };
    let mut v = DiffView::new(big()).with_context(Some(3));
    v.layout(R, c);
    let before = v.row_count();
    // Row 0 is the first fold (the change at line 501 follows).
    let r = v.handle_event(&down(Point::new(200., R.y + 5.)), c);
    assert!(r.handled && r.needs_repaint);
    v.layout(R, c);
    assert!(v.row_count() > before + 300);
}

#[test]
fn hunk_keys_walk_changes_and_scroll() {
    let c = &UiContext {
        theme: &Theme::default_dark(),
        compact: false,
        scale_factor: 1.,
        focused: None,
        focus_visible: true,
    };
    let mut v = DiffView::new(big());
    let id = v.id();
    let c = &UiContext {
        focused: Some(id),
        ..*c
    };
    v.layout(R, c);
    let alt = Modifiers {
        alt: true,
        ..Modifiers::default()
    };
    assert_eq!(v.current_hunk(), None);
    v.handle_event(&key(Key::ArrowDown, alt), c);
    assert_eq!(v.current_hunk(), Some(0));
    assert!(v.scroll_offset().y > 5000.);
    v.handle_event(&key(Key::ArrowDown, alt), c);
    assert_eq!(v.current_hunk(), Some(1));
    assert!(v.scroll_offset().y > 1_500_000.);
    v.handle_event(&key(Key::ArrowDown, alt), c);
    assert_eq!(v.current_hunk(), Some(1));
    v.handle_event(&key(Key::ArrowUp, alt), c);
    assert_eq!(v.current_hunk(), Some(0));
    assert_eq!(v.next_hunk(), Some(1));
    assert_eq!(v.prev_hunk(), Some(0));
    v.handle_event(&key(Key::Home, Modifiers::default()), c);
    assert_eq!(v.scroll_offset().y, 0.);
}

#[test]
fn drag_selects_and_copy_writes_exact_text() {
    let c = &UiContext {
        theme: &Theme::default_dark(),
        compact: true,
        scale_factor: 1.,
        focused: None,
        focus_visible: false,
    };
    let clip = Shared::default();
    let mut v = DiffView::new(DiffModel::from_texts(
        "alpha\nbeta\n",
        "alpha\ngamma\n",
        DiffOptions::default(),
    ))
    .with_clipboard(clip.clone());
    let id = v.id();
    let c = &UiContext {
        focused: Some(id),
        ..*c
    };
    v.layout(R, c);
    assert_eq!(v.effective_layout(), DiffLayout::Unified);
    v.handle_event(&down(Point::new(R.x + 400., R.y + 1.)), c);
    v.handle_event(&Event::PointerMove(Point::new(R.x + 400., R.y + 300.)), c);
    v.handle_event(&up(Point::new(R.x + 400., R.y + 300.)), c);
    let text = v.selected_text().unwrap_or_default();
    assert!(text.contains("alpha") || text.is_empty() || text.contains("beta"));
    // Select-all then copy yields every unified line (old and new sides).
    let primary = Modifiers {
        meta: cfg!(target_os = "macos"),
        ctrl: !cfg!(target_os = "macos"),
        ..Modifiers::default()
    };
    v.handle_event(&key(Key::Character('a'), primary), c);
    v.handle_event(&key(Key::Character('c'), primary), c);
    let got = clip
        .0
        .borrow()
        .as_deref()
        .map(str::to_owned)
        .unwrap_or_default();
    assert_eq!(got, "alpha\nbeta\ngamma");
    v.handle_event(&key(Key::Escape, Modifiers::default()), c);
    assert!(v.selected_text().is_none());
}

#[test]
fn split_selection_stays_in_the_pane_it_started_in() {
    let c = &UiContext {
        theme: &Theme::default_dark(),
        compact: false,
        scale_factor: 1.,
        focused: None,
        focus_visible: false,
    };
    let mut v = DiffView::new(DiffModel::from_texts(
        "a1\nold\nz\n",
        "a1\nnew\nz\n",
        DiffOptions::default(),
    ));
    v.layout(R, c);
    assert_eq!(v.effective_layout(), DiffLayout::SideBySide);
    // Triple click in the left pane selects the old line only.
    let p = Point::new(R.x + 120., R.y + 12.);
    v.handle_event(
        &Event::MultiClick {
            pos: p,
            button: MouseButton::Left,
            count: 3,
            modifiers: Modifiers::default(),
        },
        c,
    );
    assert_eq!(v.selected_text().as_deref(), Some("a1"));
    let right = Point::new(R.x + 600., R.y + 12.);
    v.handle_event(
        &Event::MultiClick {
            pos: right,
            button: MouseButton::Left,
            count: 2,
            modifiers: Modifiers::default(),
        },
        c,
    );
    assert_eq!(v.selected_text().as_deref(), Some("a1"));
}

#[test]
fn patch_models_show_hunk_headers_and_cannot_expand() {
    let c = &UiContext {
        theme: &Theme::default_light(),
        compact: false,
        scale_factor: 1.,
        focused: None,
        focus_visible: false,
    };
    let files = parse_patch("--- a/x\n+++ b/x\n@@ -1,2 +1,2 @@\n a\n-b\n+c\n");
    let mut v = DiffView::new(DiffModel::from_patch(&files[0])).with_layout(DiffLayout::Unified);
    let n = v.layout(R, c);
    assert!(audit_tree(&n, R, false).is_empty());
    assert_eq!(v.row_count(), 4);
    let before = v.row_count();
    v.handle_event(&down(Point::new(200., R.y + 3.)), c);
    assert_eq!(v.row_count(), before);
}

#[test]
fn wrapping_makes_long_lines_taller_and_scrolls_sideways_only_when_off() {
    let c = &UiContext {
        theme: &Theme::default_dark(),
        compact: false,
        scale_factor: 1.,
        focused: None,
        focus_visible: false,
    };
    let long = format!("let x = \"{}\";\n", "word ".repeat(80));
    let mut v = DiffView::new(DiffModel::from_texts(
        "a\n",
        &format!("a\n{long}"),
        DiffOptions::default(),
    ))
    .with_layout(DiffLayout::Unified);
    v.layout(R, c);
    let mut px = Pixmap::new(940, 430, 1.);
    v.paint(&mut px.canvas(), c);
    v.handle_event(
        &Event::Scroll {
            pos: Point::new(100., 100.),
            delta_x: 500.,
            delta_y: 0.,
            modifiers: Modifiers::default(),
        },
        c,
    );
    assert_eq!(v.scroll_offset().x, 0.);
    v.set_wrap(false);
    v.layout(R, c);
    v.handle_event(
        &Event::Scroll {
            pos: Point::new(100., 100.),
            delta_x: 500.,
            delta_y: 0.,
            modifiers: Modifiers::default(),
        },
        c,
    );
    assert!(v.scroll_offset().x > 0.);
}

#[test]
fn a_diff_knows_its_height_at_a_width_before_it_was_laid_out_there() {
    let long = format!("let x = \"{}\";\n", "word ".repeat(80));
    let model = || DiffModel::from_texts("a\nold\n", &format!("a\n{long}"), DiffOptions::default());
    matrix(|c| {
        let mut seen = Vec::new();
        for wrap in [true, false] {
            // The same view goes from one width to the next, as in a window that is resized.
            let mut kept = DiffView::new(model());
            kept.set_wrap(wrap);
            for width in [340., 960., 520.] {
                let ask = Constraints::loose(Size::new(width, f32::INFINITY));
                let mut fresh = DiffView::new(model());
                fresh.set_wrap(wrap);
                let before = fresh.measure(ask, c);
                assert_eq!(kept.measure(ask, c), before);
                let r = Rect::new(0., 0., width, before.height);
                fresh.layout(r, c);
                kept.layout(r, c);
                assert_eq!(fresh.measure(ask, c), before, "{width} wrap {wrap}");
                seen.push(before.height);
                // Every line has its place, so nothing is left to scroll to.
                fresh.handle_event(
                    &Event::Scroll {
                        pos: Point::new(100., 20.),
                        delta_x: 0.,
                        delta_y: 500.,
                        modifiers: Modifiers::default(),
                    },
                    c,
                );
                assert_eq!(fresh.scroll_offset().y, 0.);
            }
        }
        assert!(seen[0] > seen[2] && seen[2] > seen[5], "{seen:?}");
    });
}

#[test]
fn idle_view_never_asks_for_ticks() {
    let c = &UiContext {
        theme: &Theme::default_dark(),
        compact: false,
        scale_factor: 1.,
        focused: None,
        focus_visible: false,
    };
    let mut v = DiffView::new(sample());
    v.layout(R, c);
    assert!(!v.wants_tick());
    let r = v.handle_event(&Event::PointerMove(Point::new(50., 50.)), c);
    assert!(!r.request_tick);
}

#[test]
fn a_huge_one_line_diff_paints_only_what_is_on_screen() {
    let theme = Theme::default_dark();
    let c = &UiContext {
        theme: &theme,
        compact: false,
        scale_factor: 1.,
        focused: None,
        focus_visible: false,
    };
    let old = "word\t".repeat(400_000);
    let new = format!("{old}end");
    for wrap in [true, false] {
        let mut v = DiffView::new(DiffModel::from_texts(&old, &new, DiffOptions::default()));
        v.set_wrap(wrap);
        v.layout(R, c);
        let mut px = Pixmap::new(940, 430, 1.);
        v.paint(&mut px.canvas(), c);
        let start = std::time::Instant::now();
        for _ in 0..20 {
            v.layout(R, c);
            v.paint(&mut px.canvas(), c);
        }
        assert!(
            start.elapsed().as_secs() < 20,
            "{wrap}: {:?}",
            start.elapsed()
        );
    }
}

#[test]
fn dragging_in_a_collapsed_view_does_not_panic() {
    let theme = Theme::default_dark();
    let c = &UiContext {
        theme: &theme,
        compact: false,
        scale_factor: 1.,
        focused: None,
        focus_visible: false,
    };
    let mut v = DiffView::new(sample());
    v.layout(R, c);
    let p = Point::new(R.x + 200., R.y + 10.);
    v.handle_event(&down(p), c);
    v.layout(Rect::new(R.x, R.y, R.width, 0.), c);
    v.handle_event(&Event::PointerMove(Point::new(p.x, p.y + 50.)), c);
    v.handle_event(&Event::Tick { dt_ms: 16. }, c);
    v.handle_event(&up(p), c);
}

#[test]
fn visible_rows_are_exposed_to_assistive_technology() {
    for theme in [Theme::default_dark(), Theme::default_light()] {
        for compact in [false, true] {
            let c = &UiContext {
                theme: &theme,
                compact,
                scale_factor: 2.,
                focused: None,
                focus_visible: true,
            };
            let mut v = DiffView::new(sample());
            let n = v.layout(R, c);
            assert!(
                audit_tree(&n, R, compact).is_empty(),
                "{:?}",
                audit_tree(&n, R, compact)
            );
            assert!(n.children.iter().any(|row| {
                let name = row.semantics.as_ref().and_then(|s| s.name.as_deref());
                name.is_some_and(|s| s.starts_with("Added line") && s.contains("fn c"))
            }));
        }
    }
}

// ---- keeping the reader's place across an update ---------------------------

const ROOMY: Rect = Rect {
    x: 0.,
    y: 0.,
    width: 900.,
    height: 400.,
};

/// A file whose lines all differ, except a blank line and a brace that repeat.
fn source(lines: Range<usize>) -> Vec<String> {
    lines
        .map(|i| match i % 5 {
            3 => "}".to_owned(),
            4 => String::new(),
            _ => format!("    let value_{i} = compute({i});"),
        })
        .collect()
}
fn text(lines: &[String]) -> String {
    lines.iter().map(|l| format!("{l}\n")).collect()
}
fn against(old: &[String], new: &[String]) -> DiffModel {
    DiffModel::from_texts(&text(old), &text(new), DiffOptions::default())
}
fn plain<'a>(theme: &'a Theme, compact: bool) -> UiContext<'a> {
    UiContext {
        theme,
        compact,
        scale_factor: 1.,
        focused: None,
        focus_visible: false,
    }
}
fn wheel(v: &mut DiffView, dy: f32, c: &UiContext<'_>) {
    v.handle_event(
        &Event::Scroll {
            pos: Point::new(100., 100.),
            delta_x: 0.,
            delta_y: dy,
            modifiers: Modifiers::default(),
        },
        c,
    );
}
/// The rows on screen: what each says after its number, and its distance from the top.
fn seen(v: &mut DiffView, c: &UiContext<'_>) -> Vec<(String, f32)> {
    v.layout(ROOMY, c)
        .children
        .iter()
        .map(|n| {
            let said = n.label.split_once(": ").map_or(n.label.as_str(), |s| s.1);
            (said.to_owned(), n.bounds.y)
        })
        .collect()
}
fn place_of(rows: &[(String, f32)], line: &str) -> f32 {
    rows.iter()
        .find(|(said, _)| said.contains(line))
        .unwrap_or_else(|| panic!("{line:?} is not on screen: {rows:?}"))
        .1
}

#[test]
fn an_updated_patch_keeps_the_line_being_read_where_it_was() {
    for layout in [DiffLayout::SideBySide, DiffLayout::Unified] {
        matrix(|c| {
            let old = source(0..600);
            let mut v = DiffView::new(against(&[], &[])).with_layout(layout);
            let mut new = old.clone();
            new[590] = "changed".into();
            v.show("src/a.rs", against(&old, &new));
            v.layout(ROOMY, c);
            wheel(&mut v, 6013., c);
            let before = seen(&mut v, c);
            let line = before
                .iter()
                .find(|r| r.0.contains("value_"))
                .map(|r| r.0.clone())
                .expect("a line with text");
            // The agent adds an import block far above, and edits something far below.
            for i in 0..37 {
                new.insert(4, format!("use crate::added_{i};"));
            }
            new.remove(500);
            v.show("src/a.rs", against(&old, &new));
            let after = seen(&mut v, c);
            let (was, is) = (place_of(&before, &line), place_of(&after, &line));
            assert!((was - is).abs() < 1., "{line} moved from {was} to {is}");
            let audit = audit_tree(&v.layout(ROOMY, c), ROOMY, c.compact);
            assert!(audit.is_empty(), "{audit:?}");
        });
    }
}

#[test]
fn when_the_line_is_gone_the_next_one_that_survived_holds_its_place() {
    let theme = Theme::default_dark();
    let c = &plain(&theme, false);
    let old = source(0..600);
    let mut v = DiffView::new(against(&[], &[]));
    v.show("a", against(&old, &old));
    v.layout(ROOMY, c);
    wheel(&mut v, 6000., c);
    let before = seen(&mut v, c);
    let gone: Vec<String> = before[..4].iter().map(|r| r.0.clone()).collect();
    let kept = before[4..]
        .iter()
        .find(|r| r.0.contains("value_"))
        .cloned()
        .expect("a line with text");
    let at = old
        .windows(4)
        .position(|w| w.iter().zip(&gone).all(|(a, b)| a.trim() == b.trim()))
        .expect("the first rows are lines of the file");
    let mut new = old.clone();
    new.drain(at..at + 4);
    // Both sides lose it, as when the change was committed.
    v.show("a", against(&new, &new));
    let after = seen(&mut v, c);
    assert!((place_of(&after, &kept.0) - kept.1).abs() < 1.);
}

#[test]
fn a_rewritten_file_falls_back_to_the_same_line_number_inside_the_new_end() {
    let theme = Theme::default_dark();
    let c = &plain(&theme, false);
    let mut v = DiffView::new(against(&[], &[]));
    let old = source(0..600);
    v.show("a", against(&old, &old));
    v.layout(ROOMY, c);
    wheel(&mut v, 6000., c);
    let number = |v: &mut DiffView| -> usize {
        let name = v.layout(ROOMY, c).children[0].label.clone();
        let digits = name.split(':').next().unwrap_or_default();
        digits
            .rsplit(' ')
            .next()
            .and_then(|n| n.parse().ok())
            .expect("a line number")
    };
    let was = number(&mut v);
    let other: Vec<String> = (0..600).map(|i| format!("other {i}")).collect();
    v.show("a", against(&other, &other));
    assert_eq!(number(&mut v), was);
    // A far shorter file shows its end rather than nothing.
    let short: Vec<String> = (0..40).map(|i| format!("short {i}")).collect();
    v.show("a", against(&short, &short));
    let rows = seen(&mut v, c);
    assert!(rows.iter().any(|r| r.0.contains("short 39")), "{rows:?}");
}

#[test]
fn a_repeated_line_is_told_apart_by_its_neighbours() {
    let theme = Theme::default_dark();
    let c = &plain(&theme, false);
    let old = source(0..600);
    let mut v = DiffView::new(against(&[], &[]));
    v.show("a", against(&old, &old));
    v.layout(ROOMY, c);
    // Bring one of the 120 identical braces to the top.
    let row = old
        .iter()
        .position(|l| l.contains("value_301"))
        .expect("line")
        + 2;
    let height = v.layout(ROOMY, c).children[1].bounds.y - v.layout(ROOMY, c).children[0].bounds.y;
    wheel(&mut v, row as f32 * height, c);
    let before = seen(&mut v, c);
    assert_eq!(before[0].0, "}");
    let mut new = source(1000..1010);
    new.extend(old.clone());
    v.show("a", against(&new, &new));
    let after = seen(&mut v, c);
    assert_eq!(before, after);
}

#[test]
fn a_real_patch_keeps_its_place_when_an_earlier_hunk_appears() {
    let theme = Theme::default_dark();
    let c = &plain(&theme, false);
    let hunk = |at: usize, shift: usize| {
        let mut s = format!("@@ -{at},30 +{},31 @@\n", at + shift);
        for i in 0..30 {
            s.push_str(&format!(" line {} of the file\n", at + i));
        }
        s.push_str(&format!("+added after {at}\n"));
        s
    };
    let patch = |hunks: &[(usize, usize)]| {
        let mut s = String::from("diff --git a/x b/x\n--- a/x\n+++ b/x\n");
        for &(at, shift) in hunks {
            s.push_str(&hunk(at, shift));
        }
        DiffModel::from_patch(&parse_patch(&s)[0])
    };
    let mut v = DiffView::new(patch(&[]));
    v.show("x", patch(&[(200, 0), (400, 1)]));
    v.layout(ROOMY, c);
    wheel(&mut v, 700., c);
    let before = seen(&mut v, c);
    let line = before[1].clone();
    v.show("x", patch(&[(20, 0), (200, 1), (400, 2)]));
    let after = seen(&mut v, c);
    assert!((place_of(&after, &line.0) - line.1).abs() < 1.);
}

#[test]
fn an_opened_fold_stays_open_around_the_line_being_read() {
    let theme = Theme::default_dark();
    let c = &plain(&theme, false);
    let old = source(0..600);
    let mut new = old.clone();
    new[10] = "one".into();
    new[590] = "two".into();
    let mut v = DiffView::new(against(&[], &[])).with_context(Some(3));
    v.show("a", against(&old, &new));
    let folded = v.layout(ROOMY, c);
    let fold = folded
        .children
        .iter()
        .find(|n| n.label.contains("5") && n.label.contains("unchanged"))
        .map(|n| n.bounds.center())
        .expect("the long fold");
    v.handle_event(&down(fold), c);
    v.handle_event(&up(fold), c);
    v.layout(ROOMY, c);
    wheel(&mut v, 5000., c);
    let before = seen(&mut v, c);
    let line = before
        .iter()
        .find(|r| r.0.contains("value_"))
        .cloned()
        .expect("line");
    new.insert(2, "added".into());
    v.show("a", against(&old, &new));
    let after = seen(&mut v, c);
    assert!((place_of(&after, &line.0) - line.1).abs() < 1.);
}

#[test]
fn a_wrapped_line_keeps_the_part_that_was_at_the_top() {
    let theme = Theme::default_dark();
    let c = &plain(&theme, false);
    let mut old = source(0..200);
    old[100] = (0..900).map(|i| format!("word{i} ")).collect();
    let mut v = DiffView::new(against(&[], &[]));
    v.show("a", against(&old, &old));
    v.layout(ROOMY, c);
    // Into the middle of the tall line.
    let top = |v: &mut DiffView| v.layout(ROOMY, c).children[0].bounds;
    let height = v.layout(ROOMY, c).children[0].bounds.height;
    wheel(&mut v, height * 120., c);
    let before = top(&mut v);
    assert!(
        before.height > height * 30. && before.y < -height,
        "{before:?}"
    );
    let mut new = old.clone();
    new.insert(0, "first".into());
    v.show("a", against(&new, &new));
    let after = top(&mut v);
    assert!((before.y - after.y).abs() < 1., "{before:?} {after:?}");
}

#[test]
fn each_file_remembers_its_own_place_and_a_new_one_starts_at_the_top() {
    let theme = Theme::default_dark();
    let c = &plain(&theme, false);
    let (a, b) = (source(0..600), source(5000..5600));
    let mut v = DiffView::new(against(&[], &[]));
    v.show("a", against(&a, &a));
    v.layout(ROOMY, c);
    wheel(&mut v, 6000., c);
    let before = seen(&mut v, c);
    v.show("b", against(&b, &b));
    v.layout(ROOMY, c);
    assert_eq!(v.scroll_offset().y, 0.);
    v.show("a", against(&a, &a));
    assert_eq!(seen(&mut v, c), before);
    // `set_model` still starts over.
    v.set_model(against(&a, &a));
    v.layout(ROOMY, c);
    assert_eq!(v.scroll_offset().y, 0.);
}

#[test]
fn the_top_of_a_file_stays_the_top_when_lines_arrive_there() {
    let theme = Theme::default_dark();
    let c = &plain(&theme, false);
    let old = source(0..600);
    let mut v = DiffView::new(against(&[], &[]));
    v.show("a", against(&old, &old));
    v.layout(ROOMY, c);
    let mut new = old.clone();
    new.insert(0, "a new first line".into());
    v.show("a", against(&old, &new));
    let rows = seen(&mut v, c);
    assert_eq!(v.scroll_offset().y, 0.);
    assert!(rows[0].0.contains("a new first line"), "{rows:?}");
}

#[test]
fn a_saved_place_carries_over_to_a_view_built_from_scratch() {
    let theme = Theme::default_dark();
    let c = &plain(&theme, false);
    let old = source(0..600);
    let mut first = DiffView::new(against(&[], &[]));
    first.show("a", against(&old, &old));
    first.layout(ROOMY, c);
    wheel(&mut first, 6000., c);
    let before = seen(&mut first, c);
    let position = first.reading_position();

    let mut new = old.clone();
    new.insert(0, "first".into());
    // Not laid out yet, and in the other layout.
    let mut second = DiffView::new(against(&[], &[])).with_layout(DiffLayout::Unified);
    second.show("a", against(&new, &new));
    assert!(second.restore_position(&position));
    // Asking again before the first layout loses nothing.
    assert_eq!(second.reading_position(), position);
    assert_eq!(seen(&mut second, c), before);

    // A place in another file is not a place in this one.
    let mut other = DiffView::new(against(&[], &[]));
    other.show("b", against(&old, &old));
    assert!(!other.restore_position(&position));
    other.layout(ROOMY, c);
    assert_eq!(other.scroll_offset().y, 0.);
}

#[test]
fn the_keyboard_row_follows_its_line() {
    let theme = Theme::default_dark();
    let c = plain(&theme, false);
    let old = source(0..600);
    let mut v = DiffView::new(against(&[], &[]));
    v.show("a", against(&old, &old));
    let c = &UiContext {
        focused: Some(v.id()),
        ..c
    };
    v.layout(ROOMY, c);
    for _ in 0..70 {
        v.handle_event(&key(Key::ArrowDown, Modifiers::default()), c);
    }
    let selected = |v: &mut DiffView| {
        v.layout(ROOMY, c)
            .children
            .iter()
            .find(|n| n.semantics.as_ref().and_then(|s| s.states.selected) == Some(true))
            .and_then(|n| n.label.split_once(": ").map(|s| s.1.to_owned()))
    };
    let was = selected(&mut v).expect("a current row");
    let mut new = old.clone();
    new.splice(0..0, source(2000..2009));
    v.show("a", against(&new, &new));
    assert_eq!(selected(&mut v), Some(was));
}

#[test]
fn a_view_as_tall_as_it_asks_for_shows_every_line_and_does_not_scroll() {
    let theme = Theme::default_light();
    for compact in [false, true] {
        let c = plain(&theme, compact);
        let mut v = DiffView::new(sample());
        v.layout(Rect::new(0., 0., 360., 600.), &c);
        let any = Constraints::loose(Size::new(360., f32::INFINITY));
        let tall = v.measure(any, &c).height;
        v.layout(Rect::new(0., 0., 360., tall), &c);
        wheel(&mut v, 200., &c);
        assert_eq!(v.scroll_offset().y, 0., "compact {compact}");
    }
}
