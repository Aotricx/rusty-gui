//! A tap at the right edge belongs to the control under the scroll bar's hit area; a drag that
//! starts there scrolls. Checked with a mouse and with a finger, in wide and compact layouts.

use rusty_gui::{
    Button, Constraints, Event, EventResponse, Insets, LayoutNode, Modifiers, MouseButton, Point,
    Rect, Size, Theme, UiContext, Widget, WidgetId,
    diff::{DiffModel, DiffOptions},
    event::TouchPhase,
    graph::Commit,
    input::{CursorIcon, GestureConfig, GestureRecognizer, PointerInfo, PointerKind},
    layout_engine::ScrollbarGeometry,
    platform::headless::HeadlessHost,
    syntax::Lang,
    widgets::{
        code_editor::CodeEditor,
        commit_graph::CommitGraph,
        diff_view::DiffView,
        list::{List, ListRowItem},
        rule::Space,
        scrollable::Scrollable,
        table::{Table, TableColumn, TableRow},
        text_editor::TextEditor,
    },
};

const W: u32 = 320;
const H: u32 = 200;

#[derive(Clone, Copy, PartialEq, Debug)]
enum By {
    Mouse,
    Finger,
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
fn double(pos: Point) -> Event {
    Event::MultiClick {
        pos,
        button: MouseButton::Left,
        count: 2,
        modifiers: Modifiers::default(),
    }
}
fn host<T: Widget>(widget: T, compact: bool) -> HeadlessHost<T> {
    let mut h = HeadlessHost::new(widget, Theme::default_dark(), W, H, 1., compact)
        .with_padding(Insets::ZERO);
    h.layout();
    h
}
/// Sends a finger's contact points as the platform would, `ms` apart.
fn finger<T: Widget>(h: &mut HeadlessHost<T>, points: &[Point]) {
    let mut hand = GestureRecognizer::new(GestureConfig::new(h.compact));
    let start = std::time::Instant::now();
    let last = points.len().saturating_sub(1);
    let steps = points.iter().enumerate().map(|(i, p)| match i {
        0 => (TouchPhase::Started, *p),
        _ => (TouchPhase::Moved, *p),
    });
    for (i, (phase, pos)) in steps.chain([(TouchPhase::Ended, points[last])]).enumerate() {
        let now = start + std::time::Duration::from_millis(i as u64 * 16);
        for e in hand.touch(1, phase, pos, now) {
            h.dispatch_pointer(&e, PointerInfo::new(i as u64 * 16, PointerKind::Touch));
        }
    }
}
fn tap<T: Widget>(h: &mut HeadlessHost<T>, by: By, pos: Point) {
    match by {
        By::Mouse => {
            h.dispatch(&Event::PointerMove(pos));
            h.dispatch(&down(pos));
            h.dispatch(&up(pos));
        }
        By::Finger => finger(h, &[pos]),
    }
}
/// Beside the painted line, inside the hit area.
fn beside(bar: &ScrollbarGeometry, y: f32) -> Point {
    Point::new(bar.track.right() - 14., y)
}
fn every(mut check: impl FnMut(By, bool)) {
    for compact in [false, true] {
        for by in [By::Mouse, By::Finger] {
            check(by, compact);
        }
    }
}

/// Buttons in rows, flush with the right edge.
struct Rows {
    id: WidgetId,
    buttons: Vec<Button>,
}
impl Rows {
    fn new() -> Self {
        Self {
            id: WidgetId::next(),
            buttons: (0..20).map(|i| Button::new(format!("Row {i}"))).collect(),
        }
    }
    fn clicked(&mut self) -> Vec<usize> {
        let hit = |(i, b): (usize, &mut Button)| b.was_clicked().then_some(i);
        self.buttons
            .iter_mut()
            .enumerate()
            .filter_map(hit)
            .collect()
    }
}
impl Widget for Rows {
    fn id(&self) -> WidgetId {
        self.id
    }
    fn measure(&self, l: Constraints, _: &UiContext<'_>) -> Size {
        l.constrain(Size::new(f32::from(W as u16), 20. * 52.))
    }
    fn layout(&mut self, r: Rect, c: &UiContext<'_>) -> LayoutNode {
        let nodes = self.buttons.iter_mut().enumerate().map(|(i, b)| {
            let y = r.y + i as f32 * 52.;
            b.layout(Rect::new(r.right() - 44., y, 44., 44.), c)
        });
        let nodes = nodes.collect();
        LayoutNode::new(self.id, "Rows", rusty_gui::WidgetRole::Container, r).with_children(nodes)
    }
    fn paint(&self, canvas: &mut rusty_gui::Canvas<'_>, c: &UiContext<'_>) {
        for b in &self.buttons {
            b.paint(canvas, c);
        }
    }
    fn handle_event(&mut self, e: &Event, c: &UiContext<'_>) -> EventResponse {
        let each = self.buttons.iter_mut().map(|b| b.handle_event(e, c));
        each.fold(EventResponse::IGNORED, EventResponse::merge)
    }
}

#[test]
fn a_button_at_the_edge_takes_a_tap_and_a_drag_from_it_scrolls() {
    every(|by, compact| {
        let mut h = host(Scrollable::new(Rows::new()), compact);
        let bar = h.widget.vertical_scrollbar().expect("a bar");
        // Over the thumb, and over the empty rail below it.
        for row in [0_usize, 3] {
            let at = beside(&bar, row as f32 * 52. + 22.);
            assert_eq!(bar.thumb.contains_half_open(at), row == 0);
            tap(&mut h, by, at);
            assert_eq!(h.widget.child.clicked(), [row], "{by:?} compact {compact}");
            assert_eq!(h.widget.state().offset_y, 0., "a tap does not scroll");
        }
        // A press that travels is the bar's, and the button under it is not pressed.
        let at = beside(&bar, 22.);
        h.dispatch(&down(at));
        h.dispatch(&Event::PointerMove(Point::new(at.x, at.y + 40.)));
        let mid = h.widget.state().offset_y;
        assert!(mid > 0., "the thumb follows before the release");
        h.dispatch(&Event::PointerMove(Point::new(at.x, at.y + 60.)));
        h.dispatch(&up(Point::new(at.x, at.y + 60.)));
        assert!(h.widget.state().offset_y > mid);
        assert!(h.widget.child.clicked().is_empty());
        // The drag is over: moving on changes nothing.
        let rest = h.widget.state().offset_y;
        h.dispatch(&Event::PointerMove(at));
        assert_eq!(h.widget.state().offset_y, rest);
    });
}

#[test]
fn a_finger_that_travels_from_the_edge_scrolls_and_presses_nothing() {
    let mut h = host(Scrollable::new(Rows::new()), true);
    let path = [150., 130., 110., 90.].map(|y| Point::new(W as f32 - 14., y));
    finger(&mut h, &path);
    assert!(h.widget.state().offset_y > 0.);
    assert!(h.widget.child.clicked().is_empty());
}

#[test]
fn a_hand_that_shakes_still_taps() {
    let mut h = host(Scrollable::new(Rows::new()), false);
    let at = Point::new(W as f32 - 14., 22.);
    h.dispatch(&down(at));
    h.dispatch(&Event::PointerMove(Point::new(at.x + 1., at.y + 2.)));
    h.dispatch(&up(Point::new(at.x + 1., at.y + 2.)));
    assert_eq!(h.widget.child.clicked(), [0]);
    assert_eq!(h.widget.state().offset_y, 0.);
}

#[test]
fn the_painted_line_is_the_bar_for_a_mouse_and_an_empty_rail_still_jumps() {
    // With a mouse the visible line works at once, as on every desktop.
    let mut h = host(Scrollable::new(Rows::new()), false);
    let line = Point::new(W as f32 - 4., 180.);
    h.dispatch(&down(line));
    assert!(h.widget.state().offset_y > 0., "the visible track jumps");
    h.dispatch(&double(line));
    h.dispatch(&up(line));
    assert!(h.widget.child.clicked().is_empty());
    // Where nothing lies under the hit area, a tap there moves to that place.
    every(|by, compact| {
        let mut h = host(Scrollable::new(Space::fixed(W as f32, 1000.)), compact);
        tap(&mut h, by, Point::new(W as f32 - 14., 180.));
        assert!(h.widget.state().offset_y > 0., "{by:?} compact {compact}");
    });
}

#[test]
fn losing_the_window_forgets_a_press_on_the_bar() {
    let mut h = host(Scrollable::new(Rows::new()), false);
    let at = Point::new(W as f32 - 14., 22.);
    h.dispatch(&down(at));
    h.dispatch(&Event::FocusLost);
    h.dispatch(&Event::PointerMove(Point::new(at.x, 150.)));
    h.dispatch(&up(at));
    assert_eq!(h.widget.state().offset_y, 0.);
    assert!(h.widget.child.clicked().is_empty());
}

#[test]
fn a_list_row_is_selected_at_its_right_edge() {
    every(|by, compact| {
        let rows = (0..30).map(|i| ListRowItem::new(format!("r{i}"), format!("Row {i}")));
        let mut h = host(Scrollable::new(List::new(rows.collect())), compact);
        let bar = h.widget.vertical_scrollbar().expect("a bar");
        tap(&mut h, by, beside(&bar, 120.));
        let row = h.widget.child.selected_index();
        assert!(row.is_some(), "{by:?} compact {compact}");
        assert_eq!(h.widget.state().offset_y, 0.);
        let at = beside(&bar, 10.);
        h.dispatch(&down(at));
        h.dispatch(&up(Point::new(at.x, 100.)));
        assert!(h.widget.state().offset_y > 0.);
        assert_eq!(
            h.widget.child.selected_index(),
            row,
            "a drag selects nothing"
        );
    });
}

#[test]
fn a_table_row_is_selected_at_its_right_edge() {
    every(|by, compact| {
        let columns = vec![TableColumn::new("a", "Name"), TableColumn::new("b", "Size")];
        let rows = (0..30).map(|i| {
            TableRow::new(
                format!("r{i}"),
                vec![format!("File {i}"), format!("{i} KB")],
            )
        });
        let mut h = host(
            Scrollable::new(Table::new(columns, rows.collect())),
            compact,
        );
        let bar = h.widget.vertical_scrollbar().expect("a bar");
        tap(&mut h, by, beside(&bar, 150.));
        let row = h.widget.child.selected_index();
        assert!(row.is_some(), "{by:?} compact {compact}");
        assert_eq!(h.widget.state().offset_y, 0.);
        let at = beside(&bar, 10.);
        h.dispatch(&down(at));
        h.dispatch(&up(Point::new(at.x, 100.)));
        assert!(h.widget.state().offset_y > 0.);
        assert_eq!(
            h.widget.child.selected_index(),
            row,
            "a drag selects nothing"
        );
    });
}

#[test]
fn a_text_editor_gets_the_caret_and_the_word_at_its_right_edge() {
    every(|by, compact| {
        let text = "words that wrap ".repeat(90);
        let editor = TextEditor::new().with_value(text);
        let view = Scrollable::new(editor).with_content_size(Size::new(W as f32, 1400.));
        let mut h = host(view, compact);
        let bar = h.widget.vertical_scrollbar().expect("a bar");
        let at = beside(&bar, 100.);
        tap(&mut h, by, at);
        assert_eq!(h.widget.state().offset_y, 0., "{by:?} compact {compact}");
        h.dispatch(&Event::TextInput("X".into()));
        let typed = h.widget.child.value().find('X');
        assert!(
            typed.is_some_and(|i| i > 0 && i + 1 < h.widget.child.value().len()),
            "typed where the tap was: {typed:?}"
        );
        // A double click reaches the text in its own order: press, count, release.
        for e in [down(at), double(at), up(at)] {
            h.dispatch(&e);
        }
        h.dispatch(&Event::TextInput("Y".into()));
        let after = h.widget.child.value();
        assert!(after.contains('Y') && after.len() < 90 * 16 + 1, "{after}");
        // A drag from the edge moves the page and selects nothing.
        let before = h.widget.child.value().to_owned();
        h.dispatch(&down(beside(&bar, 10.)));
        h.dispatch(&Event::PointerMove(beside(&bar, 60.)));
        h.dispatch(&up(beside(&bar, 90.)));
        assert!(h.widget.state().offset_y > 0.);
        assert_eq!(h.widget.child.value(), before);
    });
}

#[test]
fn a_code_editor_and_a_commit_graph_follow_the_same_rule() {
    every(|by, compact| {
        let code = "let value = 1; // a comment that reaches the edge of the view\n".repeat(80);
        let mut editor = CodeEditor::new(code, Lang::Rust);
        editor.set_wrap(true);
        let mut h = host(editor, compact);
        let at = Point::new(W as f32 - 16., 100.);
        tap(&mut h, by, at);
        assert_eq!(h.widget.scroll_offset().y, 0., "{by:?} compact {compact}");
        h.dispatch(&Event::TextInput("~".into()));
        let typed = h.widget.text().find('~');
        assert!(typed.is_some_and(|i| i > 0), "{typed:?}");
        h.dispatch(&down(Point::new(at.x, 12.)));
        h.dispatch(&Event::PointerMove(Point::new(at.x, 70.)));
        h.dispatch(&up(Point::new(at.x, 90.)));
        assert!(h.widget.scroll_offset().y > 0.);

        let commits = (0..60).map(|i| {
            let parent = format!("{:040x}", i + 1);
            Commit::new(format!("{i:040x}"), &[&parent], format!("Change {i}"))
        });
        let mut h = host(CommitGraph::new(commits.collect()), compact);
        tap(&mut h, by, Point::new(W as f32 - 16., 100.));
        assert_eq!(h.widget.scroll_offset().y, 0., "{by:?} compact {compact}");
        assert!(!h.widget.selected_ids().is_empty());
    });
}

/// Long lines, one of every thirty changed, so that folds and both bars are there.
fn diff() -> DiffView {
    let old: String = (0..400)
        .map(|i| format!("let value_{i} = {i}; // {}\n", "a long comment ".repeat(6)))
        .collect();
    let new: String = old
        .lines()
        .enumerate()
        .map(|(i, l)| {
            let changed = if i % 30 == 10 { " changed" } else { "" };
            format!("{l}{changed}\n")
        })
        .collect();
    let mut view = DiffView::new(DiffModel::from_texts(&old, &new, DiffOptions::default()));
    // Without wrapping, long lines bring the horizontal bar.
    view.set_wrap(false);
    view.set_context(Some(3));
    view
}
/// A row of the diff in view: its name, its middle and whether it is the current one.
fn rows(h: &mut HeadlessHost<DiffView>) -> Vec<(String, f32, bool)> {
    let row = |n: LayoutNode| {
        let current = n.semantics.as_ref()?.states.selected == Some(true);
        Some((n.label, n.bounds.center().y, current))
    };
    h.layout().children.into_iter().filter_map(row).collect()
}
/// How far the painted line and the hit area reach in from the right and bottom of the view,
/// which lies one pixel inside the widget.
fn reach(compact: bool) -> (f32, f32) {
    let t = Theme::default_dark();
    let rail = if compact {
        t.control_heights.touch
    } else {
        t.control_heights.xs
    };
    (t.spacing.s2, rail)
}
const EDGE: (f32, f32) = (W as f32 - 1., H as f32 - 1.);
/// Scrolls the first fold below the top of the view to stand at `y`.
fn fold_at(h: &mut HeadlessHost<DiffView>, y: f32) -> f32 {
    let fold = |(name, at, _): &(String, f32, bool)| name.contains("unchanged") && *at > y;
    for _ in 0..200 {
        if let Some((_, at, _)) = rows(h).into_iter().find(fold) {
            h.dispatch(&Event::Scroll {
                pos: Point::new(40., 40.),
                delta_x: 0.,
                delta_y: at - y,
                modifiers: Modifiers::default(),
            });
            let found = rows(h)
                .into_iter()
                .find(|(name, at, _)| name.contains("unchanged") && (at - y).abs() < 1.);
            assert!(found.is_some(), "the fold stands at {y}");
            return h.widget.scroll_offset().y;
        }
        h.dispatch(&Event::Scroll {
            pos: Point::new(40., 40.),
            delta_x: 0.,
            delta_y: 40.,
            modifiers: Modifiers::default(),
        });
    }
    panic!("no fold below {y}");
}

#[test]
fn a_fold_of_a_diff_opens_beside_and_under_both_bars() {
    every(|by, compact| {
        let (line, rail) = reach(compact);
        // A mouse on the painted line of a wide view works the bar; everything else is a tap.
        let line_is_bar = by == By::Mouse && !compact;
        let right = [
            EDGE.0 - rail - 0.5,
            EDGE.0 - rail + 0.5,
            EDGE.0 - line - 0.5,
            EDGE.0 - line + 0.5,
            EDGE.0 - 0.5,
        ];
        // Beside the vertical bar, over its thumb and over the empty rail below it.
        for (i, x) in right.into_iter().enumerate() {
            for y in [30., 110.] {
                let mut h = host(diff(), compact);
                let offset = fold_at(&mut h, y);
                let before = h.widget.row_count();
                tap(&mut h, by, Point::new(x, y));
                let what = format!("{by:?} compact {compact} x {x} y {y}");
                if line_is_bar && i >= 3 {
                    assert_eq!(h.widget.row_count(), before, "{what}");
                } else {
                    assert!(h.widget.row_count() > before, "{what}");
                    assert_eq!(h.widget.scroll_offset().y, offset, "{what}");
                }
            }
        }
        // The border around the view is neither a row nor a bar.
        let mut h = host(diff(), compact);
        let offset = fold_at(&mut h, 30.);
        let before = h.widget.row_count();
        for at in [
            Point::new(EDGE.0 + 0.5, 30.),
            Point::new(100., EDGE.1 + 0.5),
        ] {
            tap(&mut h, by, at);
            assert_eq!(h.widget.row_count(), before, "{by:?} {at:?}");
            assert_eq!(h.widget.scroll_offset(), Point::new(0., offset), "{at:?}");
        }
        // Under the horizontal bar.
        let under = [
            EDGE.1 - rail - 0.5,
            EDGE.1 - rail + 0.5,
            EDGE.1 - line - 0.5,
            EDGE.1 - line + 0.5,
            EDGE.1 - 0.5,
        ];
        for (i, y) in under.into_iter().enumerate() {
            let mut h = host(diff(), compact);
            // A row is at least 20 px high, so its middle may stand a little above the tap.
            let offset = fold_at(&mut h, y.min(EDGE.1 - 8.));
            let before = h.widget.row_count();
            tap(&mut h, by, Point::new(100., y));
            let what = format!("{by:?} compact {compact} y {y}");
            if line_is_bar && i >= 3 {
                assert_eq!(h.widget.row_count(), before, "{what}");
                assert!(h.widget.scroll_offset().x > 0., "{what}: the line moves");
            } else {
                assert!(h.widget.row_count() > before, "{what}");
                assert_eq!(h.widget.scroll_offset(), Point::new(0., offset), "{what}");
            }
        }
    });
}

#[test]
fn a_line_of_a_diff_takes_the_caret_and_the_word_under_both_bars() {
    every(|by, compact| {
        let (_, rail) = reach(compact);
        let beside = Point::new(EDGE.0 - rail * 0.5 - 2., 100.);
        let under = Point::new(100., EDGE.1 - rail * 0.5 - 2.);
        for at in [beside, under] {
            let what = format!("{by:?} compact {compact} {at:?}");
            let mut h = host(diff(), compact);
            h.widget.set_context(None);
            let line = |(_, y, _): &(String, f32, bool)| (y - at.y).abs() <= 10.;
            tap(&mut h, by, at);
            assert!(
                rows(&mut h).iter().any(|r| line(r) && r.2),
                "{what}: current"
            );
            assert_eq!(h.widget.scroll_offset(), Point::ZERO, "{what}");
            // A double click reaches the text in its own order: press, count, release.
            for e in [down(at), double(at), up(at)] {
                h.dispatch(&e);
            }
            assert!(
                h.widget.selected_text().is_some_and(|s| !s.is_empty()),
                "{what}: a word"
            );
        }
    });
}

#[test]
fn a_drag_from_either_bar_of_a_diff_scrolls_and_picks_nothing() {
    every(|by, compact| {
        let (_, rail) = reach(compact);
        // A mouse carries the thumb along; a finger carries the lines, the other way round.
        let (start, step) = match by {
            By::Mouse => (20., 20.),
            By::Finger => (100., -20.),
        };
        let beside = Point::new(EDGE.0 - rail * 0.5 - 2., start);
        let under = Point::new(start, EDGE.1 - rail * 0.5 - 2.);
        for (at, dx, dy) in [(beside, 0., step), (under, step, 0.)] {
            let what = format!("{by:?} compact {compact} {at:?}");
            let mut h = host(diff(), compact);
            fold_at(&mut h, 10.);
            let (before, offset) = (h.widget.row_count(), h.widget.scroll_offset());
            let path = [0., 1., 2., 3.].map(|n| Point::new(at.x + n * dx, at.y + n * dy));
            match by {
                By::Finger => finger(&mut h, &path),
                By::Mouse => {
                    h.dispatch(&down(path[0]));
                    for p in path {
                        h.dispatch(&Event::PointerMove(p));
                    }
                    h.dispatch(&up(path[3]));
                }
            }
            let now = h.widget.scroll_offset();
            if dx != 0. {
                assert!(now.x > offset.x && now.y == offset.y, "{what}: {now:?}");
            } else {
                assert!(now.y > offset.y && now.x == offset.x, "{what}: {now:?}");
            }
            assert_eq!(h.widget.row_count(), before, "{what}: nothing opens");
            assert_eq!(h.widget.selected_text(), None, "{what}");
        }
    });
}

/// On the painted line a mouse works the bar, so the pointer must not promise text or a row.
/// In a compact layout a press there belongs to the control below, and so does the pointer.
#[test]
fn the_pointer_over_a_painted_line_is_not_that_of_the_code_below() {
    fn cursor<T: Widget>(h: &mut HeadlessHost<T>, at: Point) -> Option<CursorIcon> {
        h.dispatch(&Event::PointerMove(at)).cursor
    }
    for compact in [false, true] {
        let below = |icon| compact.then_some(icon);
        let (text, hand) = (Some(CursorIcon::Text), Some(CursorIcon::Pointer));
        let (right, bottom) = (Point::new(EDGE.0 - 3., 60.), Point::new(100., EDGE.1 - 3.));
        let (_, rail) = reach(compact);
        let beside = Point::new(EDGE.0 - rail * 0.5, 60.);
        let above = Point::new(100., EDGE.1 - rail * 0.5);

        let mut h = host(diff(), compact);
        for (at, there) in [
            (right, false),
            (bottom, false),
            (beside, true),
            (above, true),
        ] {
            let want = if there { text } else { below(CursorIcon::Text) };
            assert_eq!(cursor(&mut h, at), want, "diff compact {compact} {at:?}");
        }
        fold_at(&mut h, 60.);
        assert_eq!(cursor(&mut h, beside), hand, "a fold, compact {compact}");
        assert_eq!(cursor(&mut h, right), below(CursorIcon::Pointer));

        let line = "let value = 1; // a comment that reaches the edge of the view\n";
        let mut editor = CodeEditor::new(line.repeat(80), Lang::Rust);
        editor.set_wrap(false);
        let mut h = host(editor, compact);
        // It learns its widest line, and with it the lower bar, as it paints.
        h.render();
        h.layout();
        for (at, there) in [
            (right, false),
            (bottom, false),
            (beside, true),
            (above, true),
        ] {
            let want = if there { text } else { below(CursorIcon::Text) };
            assert_eq!(cursor(&mut h, at), want, "code compact {compact} {at:?}");
        }

        let commits = (0..60).map(|i| {
            let parent = format!("{:040x}", i + 1);
            Commit::new(format!("{i:040x}"), &[&parent], format!("Change {i}"))
        });
        let mut h = host(CommitGraph::new(commits.collect()), compact);
        assert_eq!(cursor(&mut h, beside), hand, "graph, compact {compact}");
        assert_eq!(cursor(&mut h, right), below(CursorIcon::Pointer));
    }
}
