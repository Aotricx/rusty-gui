//! Virtual widget measurement, scrolling and interaction.
use rusty_gui::{event::TouchPhase, platform::headless::HeadlessHost, *};
use std::{cell::Cell, rc::Rc};

fn wheel(y: f32) -> Event {
    Event::Scroll {
        pos: Point::new(90., 90.),
        delta_x: 0.,
        delta_y: y,
        modifiers: Modifiers::default(),
    }
}

#[test]
fn a_large_history_only_builds_a_window_and_exposes_real_positions() {
    let built = Rc::new(Cell::new(0));
    let calls = built.clone();
    let list = WidgetList::new(0..100_000, move |i| {
        calls.set(calls.get() + 1);
        Space::fixed(10., 48. + (i % 4) as f32 * 12.)
    })
    .with_label("Updates")
    .with_overscan(2);
    let mut host = HeadlessHost::new(list, Theme::default_dark(), 390, 260, 2., true)
        .with_padding(Insets::ZERO);
    host.layout();
    assert!(host.widget.scroll_to(&75_000, RowAlign::Start));
    let node = host.layout();
    assert_eq!(node.semantics.unwrap().name.as_deref(), Some("Updates"));
    assert_eq!(
        node.children[0].semantics.as_ref().unwrap().place,
        Some((75_001, 100_000))
    );
    assert!(built.get() < 30);
    assert!(host.dispatch(&wheel(10_000_000.)).handled);
    host.layout();
    assert_eq!(host.widget.visible_keys().last(), Some(&99_999));
    assert!(host.widget.at_end());
    assert!(host.widget.materialized_len() <= host.widget.visible_keys().len() + 2);
    host.widget.set_keys([]);
    assert!(host.layout().children.is_empty());
    assert_eq!(host.widget.materialized_len(), 0);
}

#[test]
fn measured_rows_keep_their_ids_and_inset_during_prepend_invalidation_and_wrap() {
    let picture = Rc::new(Cell::new(60.));
    let image = picture.clone();
    let list = WidgetList::new(10..100, move |i| -> Box<dyn Widget> {
        if *i == 19 {
            Box::new(Space::fixed(1., image.get()))
        } else {
            Box::new(Text::new(format!(
                "Entry {i} {}",
                "A long line of text. ".repeat(6)
            )))
        }
    });
    let mut h = HeadlessHost::new(list, Theme::default_light(), 640, 250, 2., false)
        .with_padding(Insets::ZERO);
    h.widget.scroll_to(&20, RowAlign::Start);
    h.layout();
    h.dispatch(&wheel(13.));
    let first = h.layout().children.remove(0);
    assert_eq!(first.bounds.y, -13.);
    for start in (0..10).rev() {
        h.widget.set_keys(start..100);
        assert_eq!(h.layout().children[0].children[0].id, first.children[0].id);
    }
    picture.set(800.);
    h.widget.invalidate(&19);
    assert_eq!(h.layout().children[0].bounds.y, -13.);
    h.width = 320;
    let row = h.layout().children.remove(0);
    assert_eq!(row.bounds.y, -13.);
    assert!(row.bounds.height > first.bounds.height);
    assert_eq!(h.widget.visible_keys()[0], 20);
}

fn finger<W: Widget>(h: &mut HeadlessHost<W>, start: Point, end: Point) {
    for (phase, pos) in [
        (TouchPhase::Started, start),
        (TouchPhase::Moved, end),
        (TouchPhase::Ended, end),
    ] {
        h.dispatch(&Event::Touch { id: 1, phase, pos });
        h.dispatch(&Event::Tick { dt_ms: 16. });
    }
    for _ in 0..5 {
        h.dispatch(&Event::Tick { dt_ms: 16. });
    }
}

#[test]
fn viewport_probes_and_touch_scroll() {
    for theme in [Theme::default_dark(), Theme::default_light()] {
        for (compact, width) in [(false, 800), (true, 320), (true, 390)] {
            let list = WidgetList::new(0..120, |i| {
                Text::new(format!("Note {i} {}", "Text ".repeat(i % 32)))
            });
            let mut h = HeadlessHost::new(list, theme.clone(), width, 280, 2., compact);
            let findings = h.audit();
            assert!(findings.is_empty(), "{findings:?}");
            finger(&mut h, Point::new(100., 210.), Point::new(100., 60.));
            h.layout();
            assert!(h.widget.visible_keys()[0] > 0);
            assert!(h.audit().is_empty());
            h.widget.scroll_to(&119, RowAlign::End);
            assert!(h.audit().is_empty());
            assert!(h.widget.at_end());
        }
    }
}
