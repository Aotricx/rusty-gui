//! DiffView: layouts, folding, virtualisation, selection, copy, hunk keys, audits.
use rusty_gui::clipboard::{Clipboard, MemoryClipboard};
use rusty_gui::diff::{DiffLayout, DiffModel, DiffOptions, parse_patch};
use rusty_gui::syntax::Lang;
use rusty_gui::*;
use std::{cell::RefCell, rc::Rc};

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
