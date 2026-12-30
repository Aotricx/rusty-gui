//! Interaction and layout of table actions.
#[path = "common/hand.rs"]
mod hand;
use rusty_gui::{platform::headless::HeadlessHost, *};
#[test]
fn reveal_and_activate_by_key_after_sort_and_refresh() {
    for t in [Theme::default_light(), Theme::default_dark()] {
        for compact in [true, false] {
            let count = if compact && t.mode == ThemeMode::Dark {
                100_000
            } else {
                100
            };
            let rows = || {
                (0..count)
                    .map(|i| {
                        TableRow::new(i.to_string(), vec![format!("Entry {i}"), i.to_string()])
                    })
                    .collect()
            };
            let mut table = Table::new(
                vec![
                    TableColumn::new("id", "Entry"),
                    TableColumn::new("n", "Delay").with_sortable(true),
                ],
                rows(),
            )
            .with_sort(Some(TableSort {
                column: 1,
                direction: SortDirection::Desc,
            }));
            table.set_cell_hint("1", "n", "1.25 seconds", Tone::Warning);
            assert!(table.reveal_id("1"));
            table.set_rows(rows());
            assert_eq!(table.selected_index(), Some(count - 2));
            let mut h = HeadlessHost::new(
                table,
                t.clone(),
                if compact { 320 } else { 540 },
                360,
                2.,
                compact,
            );
            h.focused = Some(h.widget.id());
            assert!(h.audit().is_empty(), "{:?}", h.audit());
            let root = h.layout();
            let row = root
                .children
                .last()
                .unwrap()
                .children
                .iter()
                .find(|n| n.label == "1")
                .unwrap();
            let cell = row.children[1].semantics.as_ref().unwrap();
            assert!(cell.name.as_ref().unwrap().contains("Warning"));
            assert_eq!(cell.description.as_deref(), Some("1.25 seconds"));
            assert!(h.widget.take_activated_id().is_none());
            h.press_key(Key::Enter);
            assert_eq!(h.widget.take_activated_id().as_deref(), Some("1"));
            h.perform_accessibility_action(row.id, &AccessAction::Press);
            assert_eq!(h.widget.take_activated_id().as_deref(), Some("1"));
            let pos = row.bounds.center();
            let button = MouseButton::Left;
            let modifiers = Modifiers::default();
            h.dispatch(&Event::PointerDown {
                pos,
                button,
                modifiers,
            });
            h.dispatch(&Event::PointerUp {
                pos,
                button,
                modifiers,
            });
            assert_eq!(h.widget.take_activated_id().as_deref(), Some("1"));
            let mut finger = hand::Hand {
                host: h,
                at: Point::ZERO,
                now: 1000,
            };
            finger.tap(pos);
            let mut h = finger.host;
            assert_eq!(h.widget.take_activated_id().as_deref(), Some("1"));
            h.widget.set_rows(vec![]);
            assert!(!h.widget.reveal_id("1"));
            assert!(h.audit().is_empty());
        }
    }
}

#[test]
fn live_updates_do_not_pull_a_reader_back_to_an_offscreen_selection() {
    for compact in [true, false] {
        let rows = |value| {
            (0..100)
                .map(|i| TableRow::new(i.to_string(), vec![format!("{i} · {value}")]))
                .collect()
        };
        let table = Table::new(vec![TableColumn::new("n", "Reading")], rows(10));
        let mut host = HeadlessHost::new(table, Theme::default_light(), 390, 360, 2., compact);
        let body = |host: &mut HeadlessHost<Table>| host.layout().children.pop().unwrap();
        let first = body(&mut host).children[0].bounds.center();
        host.dispatch(&Event::PointerDown {
            pos: first,
            button: MouseButton::Left,
            modifiers: Modifiers::default(),
        });
        host.dispatch(&Event::PointerUp {
            pos: first,
            button: MouseButton::Left,
            modifiers: Modifiers::default(),
        });
        host.dispatch(&Event::Scroll {
            pos: first,
            delta_x: 0.,
            delta_y: 720.,
            modifiers: Modifiers::default(),
        });
        let reading = body(&mut host).children[0].label.clone();
        assert_ne!(reading, "0");
        host.widget.set_rows(rows(11));
        assert_eq!(host.widget.selected_index(), Some(0));
        assert_eq!(body(&mut host).children[0].label, reading);
    }
}
