//! Keyboard, pointer, accessibility and layout checks through real hosts.
use rusty_gui::{platform::headless::HeadlessHost, *};
fn host<W: Widget>(w: W) -> HeadlessHost<W> {
    let mut h = HeadlessHost::new(w, Theme::default_dark(), 900, 640, 2., false);
    h.layout();
    h
}
fn audit<W: Widget>(make: impl Fn() -> W) {
    for dark in [true, false] {
        for width in [320, 390, 900, 1440] {
            for density in [Density::Compact, Density::Comfortable] {
                let mut t = if dark {
                    Theme::default_dark()
                } else {
                    Theme::default_light()
                };
                t.spacing = Spacing::for_density(density);
                t.motion.reduced = true;
                let mut h = HeadlessHost::new(make(), t, width, 740, 2., width < 600);
                h.press_key(Key::Tab);
                assert!(h.audit().is_empty(), "{:?}", h.audit());
                assert!(!h.widget.wants_tick());
            }
        }
    }
}
fn point<W: Widget>(h: &mut HeadlessHost<W>, name: &str) -> Point {
    h.accessibility_tree()
        .find_by_name(name)
        .unwrap_or_else(|| panic!("Missing {name}"))
        .bounds
        .center()
}
fn drag<W: Widget>(h: &mut HeadlessHost<W>, a: Point, b: Point) {
    let button = MouseButton::Left;
    let modifiers = Modifiers::default();
    h.dispatch(&Event::PointerDown {
        pos: a,
        button,
        modifiers,
    });
    h.dispatch(&Event::PointerMove(b));
    h.layout();
    h.dispatch(&Event::PointerUp {
        pos: b,
        button,
        modifiers,
    });
    h.layout();
}
#[test]
fn dragging_down_the_checkbox_column_only_selects() {
    let mut h = host(DataGrid::new(["Send"], [["true"], ["false"]]).with_kinds([CellKind::Check]));
    let a = point(&mut h, "Send · true");
    let b = point(&mut h, "Send · false");
    drag(&mut h, a, b);
    assert_eq!(h.widget.rows()[1][0], "false");
    assert_eq!(h.widget.tsv(), "true\nfalse");
}
#[test]
fn filtering_to_no_rows_can_be_cleared_from_the_same_menu() {
    let mut h = host(grid());
    h.click_on("Team options").unwrap();
    h.click_on("Filter").unwrap();
    h.type_text("Central");
    h.press_key(Key::Enter);
    assert_eq!(h.widget.visible_rows(), 0);
    h.click_on("Team options").unwrap();
    h.click_on("Clear filter").unwrap();
    assert_eq!(h.widget.visible_rows(), 3);
}
#[test]
fn field_menu_does_not_leave_a_hidden_dimension_in_the_copied_range() {
    let mut h = host(grid());
    h.click_on("Team options").unwrap();
    h.click_on("Hide column").unwrap();
    h.press_keys("shift-end").unwrap();
    assert_eq!(h.widget.tsv(), "A\t12");
    h.click_on("Order options").unwrap();
    h.click_on("Show all").unwrap();
    assert_eq!(h.widget.columns(), [0, 1, 2]);
}
#[test]
fn the_phone_list_has_a_general_record_name() {
    let mut h = HeadlessHost::new(grid(), Theme::default_dark(), 390, 720, 2., true);
    h.layout();
    assert!(h.accessibility_tree().find_by_name("Records").is_some())
}
#[test]
fn a_phone_user_can_group_by_a_detail_field_without_a_keyboard() {
    let mut h = HeadlessHost::new(grid(), Theme::default_light(), 390, 740, 2., true);
    h.layout();
    h.click_on("A").unwrap();
    h.click_on("Team options").unwrap();
    h.click_on("Group rows").unwrap();
    h.click_on("Fold North").unwrap();
    assert_eq!(h.widget.visible_rows(), 1)
}
#[test]
fn a_phone_editor_offers_apply_and_cancel_in_place_of_paging() {
    let mut h = HeadlessHost::new(grid(), Theme::default_light(), 390, 740, 2., true);
    h.layout();
    h.click_on("A").unwrap();
    h.click_on("Order").unwrap();
    h.type_text("C");
    assert!(h.audit().is_empty());
    assert!(h.accessibility_tree().find_by_name("Next page").is_none());
    h.click_on("Cancel edit").unwrap();
    assert_eq!(h.widget.rows()[0][0], "A");
    h.click_on("Order").unwrap();
    h.type_text("D");
    h.click_on("Apply edit").unwrap();
    assert_eq!(h.widget.rows()[0][0], "D");
}
fn grid() -> DataGrid {
    DataGrid::new(
        ["Order", "Team", "Units"],
        [
            ["A", "North", "12"],
            ["B", "East", "7"],
            ["C", "North", "10"],
        ],
    )
    .with_kinds([CellKind::Text, CellKind::Text, CellKind::Number])
}
#[test]
fn grid_range_copies_and_totals_visible_cells() {
    audit(grid);
    let mut h = host(grid());
    let a = point(&mut h, "Team · North");
    let b = point(&mut h, "Units · 7");
    drag(&mut h, a, b);
    assert_eq!(h.widget.tsv(), "North\t12\nEast\t7");
    assert_eq!(h.widget.statistics(), (2, 19.));
}
#[test]
fn grouped_edits_respect_source_order_and_tab_commits() {
    let mut h = host(
        DataGrid::new(
            ["ID", "Team", "Rank"],
            (0..100_000).map(|i| [i.to_string(), (i % 2).to_string(), "B".into()]),
        )
        .grouped_by(1),
    );
    h.press_key(Key::Tab);
    h.press_key(Key::ArrowDown);
    h.press_key(Key::End);
    h.press_key(Key::Enter);
    h.type_text("A");
    h.press_key(Key::Tab);
    assert_eq!(h.widget.take_edit(), Some((2, 2)));
    assert_eq!(h.widget.rows()[2][2], "A");
}
#[test]
fn column_drag_changes_display_order_without_rewriting_rows() {
    let mut h = host(grid());
    let a = point(&mut h, "Sort Team");
    let b = point(&mut h, "Sort Units");
    drag(&mut h, a, b);
    assert_eq!(h.widget.columns(), [0, 2, 1]);
}
#[test]
fn numeric_sort_and_fold_remove_hidden_rows_from_navigation() {
    let mut h = host(grid());
    h.click_on("Sort Units").unwrap();
    h.press_key(Key::Home);
    assert_eq!(h.widget.tsv(), "B");
    h.click_on("Team options").unwrap();
    h.click_on("Group rows").unwrap();
    h.click_on("Fold North").unwrap();
    assert_eq!(h.widget.visible_rows(), 1);
}
fn project() -> GanttPlanner {
    GanttPlanner::new([
        PlanTask::new("Build", 0, 4),
        PlanTask::new("Ship", 4, 2).after(0),
    ])
    .unwrap()
}
#[test]
fn moving_a_task_announces_its_new_date_without_reading_each_follower() {
    let mut h = host(project().with_calendar(SimpleDate::new(2027, 4, 1).unwrap(), 0));
    h.press_key(Key::Tab);
    let before = h.accessibility_tree();
    h.press_key(Key::ArrowRight);
    let after = h.accessibility_tree();
    assert_eq!(h.widget.tasks()[1].start, 5);
    let mut spoken = diff_trees(&before, &after)
        .into_iter()
        .filter_map(|change| match change {
            AccessibilityChange::Announcement { text, .. } => Some(text),
            _ => None,
        });
    let message = spoken.next().expect("the new start date");
    assert!(message.contains("Build") && message.contains("2027-04-02"));
    assert!(spoken.next().is_none());
}
#[test]
fn snapped_drag_moves_followers_before_release_and_escape_reverts() {
    audit(project);
    let mut h = host(project());
    let pos = point(&mut h, "Move Build");
    h.dispatch(&Event::PointerDown {
        pos,
        button: MouseButton::Left,
        modifiers: Modifiers::default(),
    });
    h.dispatch(&Event::PointerMove(Point::new(pos.x + 90., pos.y)));
    assert!(h.widget.tasks()[1].start > 4);
    assert_eq!(h.widget.tasks()[0].start + 4, h.widget.tasks()[1].start);
    h.press_key(Key::Escape);
    assert_eq!(h.widget.tasks()[1].start, 4)
}
#[test]
fn a_finish_handle_changes_duration_and_updates_the_critical_path() {
    let mut h = host(project());
    let a = point(&mut h, "Finish Build");
    drag(&mut h, a, Point::new(a.x + 72., a.y));
    assert_eq!(h.widget.take_edits(), [0, 1]);
    assert!(h.widget.tasks()[0].days > 4);
    assert!(h.widget.critical(1));
    h.press_keys("ctrl-z").unwrap();
    assert_eq!(h.widget.tasks()[0].days, 4);
}
#[test]
fn linking_independent_tasks_and_rejecting_a_cycle() {
    let mut h =
        host(GanttPlanner::new([PlanTask::new("Cut", 0, 4), PlanTask::new("Pack", 1, 3)]).unwrap());
    let a = point(&mut h, "Link Cut");
    let b = point(&mut h, "Move Pack");
    drag(&mut h, a, b);
    assert_eq!(h.widget.tasks()[1].start, 4);
    assert!(
        GanttPlanner::new([
            PlanTask::new("A", 0, 1).after(1),
            PlanTask::new("B", 1, 1).after(0)
        ])
        .is_err()
    )
}
#[test]
fn readers_know_which_branches_are_expanded() {
    let mut h = host(tree());
    let tree = h.accessibility_tree();
    let branch = tree
        .iter()
        .find(|n| n.label.starts_with("Collapse a/b"))
        .unwrap();
    assert_eq!(branch.states.expanded, Some(true));
    assert_eq!(branch.access_role, AccessRole::TreeItem)
}
fn tree() -> JsonInspector {
    JsonInspector::parse(r#"{"a/b":[{"~name":"café"}],"live":true}"#).unwrap()
}
#[test]
fn tree_search_opens_folded_ancestors_and_copies_a_pointer() {
    audit(tree);
    let mut h = host(tree());
    h.click_on("Search JSON").unwrap();
    h.type_text("CAFÉ");
    h.press_key(Key::Enter);
    assert_eq!(h.widget.pointer().as_deref(), Some("/a~1b/0/~0name"));
    assert_eq!(h.widget.selected_json().as_deref(), Some("\"café\""));
    h.click_on("Root").unwrap();
    assert_eq!(h.widget.pointer().as_deref(), Some(""));
}
#[test]
fn array_pieces_expand_without_losing_search_matches() {
    let mut h = host(
        JsonInspector::parse(&format!(
            "[{}]",
            (0..10000)
                .map(|v| v.to_string())
                .collect::<Vec<_>>()
                .join(",")
        ))
        .unwrap(),
    );
    assert!(h.widget.visible_count() < 200);
    h.click_on("Search JSON").unwrap();
    h.type_text("9271");
    h.press_key(Key::Enter);
    assert_eq!(h.widget.pointer().as_deref(), Some("/9271"));
}
#[test]
fn live_updates_keep_the_cursor_and_mark_only_new_values() {
    let mut h = host(tree());
    h.click_on("Search JSON").unwrap();
    h.type_text("live");
    h.press_key(Key::Enter);
    h.widget.update(r#"{"live":false}"#).unwrap();
    assert!(h.widget.selected_changed());
    assert_eq!(h.widget.selected_json().as_deref(), Some("false"));
    assert!(h.widget.update("[").is_err());
    assert_eq!(h.widget.selected_json().as_deref(), Some("false"));
}
fn budget() -> FormulaSheet {
    FormulaSheet::new([
        ["Qty", "Rate", "Total"],
        ["3", "5", "=A2*B2"],
        ["4", "7", ""],
        ["", "", ""],
    ])
}
#[test]
fn filling_a_formula_shifts_relative_references_and_undo_restores_the_range() {
    audit(budget);
    let mut h = host(budget());
    h.click_on("C2 · 15").unwrap();
    let from = point(&mut h, "Fill selection");
    let to = point(&mut h, "C3 · Blank");
    drag(&mut h, from, to);
    assert_eq!(h.widget.result(2, 2), "28");
    h.press_keys("ctrl-z").unwrap();
    assert_eq!(h.widget.take_edits(), [(2, 2)]);
    assert_eq!(h.widget.rows()[2][2], "");
}
#[test]
fn pasted_ranges_recalculate_and_undo_together() {
    let mut h = host(budget());
    h.click_on("A2 · 3").unwrap();
    h.widget.paste("8\t7\r\n12\t6");
    assert_eq!(h.widget.result(1, 2), "56");
    assert_eq!(h.widget.tsv(), "8\t7\n12\t6");
    h.press_keys("ctrl-z").unwrap();
    assert_eq!(h.widget.result(1, 2), "15");
}
#[test]
fn formula_completion_ranges_and_cycles() {
    let mut h = host(budget());
    h.click_on("A4 · Blank").unwrap();
    h.press_key(Key::Enter);
    h.type_text("=su");
    h.press_key(Key::Tab);
    h.type_text("A1:A3)");
    h.press_key(Key::Enter);
    assert_eq!(h.widget.result(3, 0), "7");
    h.widget.paste("=A4");
    assert_eq!(h.widget.result(3, 0), "#CYCLE")
}
#[test]
fn currency_and_absolute_references_survive_a_fill() {
    let mut h = host(FormulaSheet::new([["3", "2", "=$A$1*B1"], ["8", "4", ""]]));
    h.click_on("C1 · 6").unwrap();
    h.click_on("Number format").unwrap();
    h.click_on("Currency").unwrap();
    let a = point(&mut h, "Fill selection");
    let b = point(&mut h, "C2 · Blank");
    drag(&mut h, a, b);
    assert_eq!(h.widget.result(1, 2), "$12.00");
}
#[test]
fn holding_a_shift_in_a_scrolling_phone_page_moves_it_to_a_free_person() {
    use rusty_gui::prelude::{Length, Sizing};
    let roster = shared(rota());
    let page = Column::new().push_sized(
        roster.clone(),
        Sizing::new(Length::Fill, Length::Fixed(640.)),
    );
    let mut h = HeadlessHost::new(
        Scrollable::new(page),
        Theme::default_light(),
        390,
        540,
        2.,
        true,
    );
    h.layout();
    let a = point(&mut h, "Ada · Mon · Desk");
    let b = point(&mut h, "Jo · Mon · Free");
    h.dispatch(&Event::LongPress { pos: a });
    h.dispatch(&Event::PointerMove(b));
    h.dispatch(&Event::PointerUp {
        pos: b,
        button: MouseButton::Left,
        modifiers: Modifiers::default(),
    });
    assert_eq!(roster.borrow_mut().take_edits(), [(2, 0), (1, 0)]);
    assert_eq!(roster.borrow().hours(1), 16.);
}

#[test]
fn a_screen_reader_can_read_shift_times() {
    let mut h = host(rota());
    let tree = h.accessibility_tree();
    let slot = tree.find_by_name("Ada · Mon · Desk").unwrap();
    assert!(
        slot.description
            .as_ref()
            .is_some_and(|s| s.contains("08:00"))
    )
}
fn rota() -> ShiftBoard {
    ShiftBoard::new(
        ["Ada", "Jo"],
        ["Mon", "Tue"],
        [["08:00-16:00 Desk", ""], ["", "06:00-14:00 Shop"]],
    )
}
#[test]
fn assigning_an_open_shift_updates_hours_and_rest_warnings() {
    audit(rota);
    let mut h = host(rota().with_open(["17:00-23:00 Desk", ""]));
    let a = point(&mut h, "Open · Mon · Desk");
    let b = point(&mut h, "Jo · Mon · Free");
    drag(&mut h, a, b);
    assert_eq!(h.widget.hours(1), 14.);
    assert!(h.widget.warning(1, 1).is_some());
}
#[test]
fn conflicting_drop_keeps_both_assignments() {
    let mut h = host(rota());
    let a = point(&mut h, "Ada · Mon · Desk");
    let b = point(&mut h, "Jo · Tue · Shop");
    drag(&mut h, a, b);
    assert_eq!(h.widget.hours(0), 8.);
    assert_eq!(h.widget.hours(1), 8.)
}
#[test]
fn resizing_a_shift_snaps_to_half_hour_and_undo_restores_it() {
    let mut h = host(rota());
    let a = point(&mut h, "Extend Ada Mon");
    drag(&mut h, a, Point::new(a.x + 24., a.y));
    assert!(h.widget.hours(0) > 8.);
    h.press_keys("ctrl-z").unwrap();
    assert_eq!(h.widget.hours(0), 8.)
}
#[test]
fn overnight_work_blocks_an_overlapping_assignment_even_on_a_free_day() {
    let mut h = host(
        ShiftBoard::new(["Kai"], ["Sat", "Sun"], [["22:00-07:00 Events", ""]])
            .with_open(["", "06:30-10:00 Cafe"]),
    );
    h.click_on("Open · Sun · Cafe").unwrap();
    h.click_on("Kai · Sun · Free").unwrap();
    assert_eq!(h.widget.hours(0), 9.);
    assert_eq!(h.widget.open_shifts()[1], "06:30-10:00 Cafe")
}
fn sales() -> PivotTable {
    PivotTable::from_records(
        ["Team", "Region", "Item", "Sales"],
        [
            ["Art", "East", "Pen", "3"],
            ["Art", "West", "Ink", "7"],
            ["Ops", "East", "Pen", "2"],
        ],
    )
}
#[test]
fn moving_a_dimension_builds_foldable_subtotals() {
    audit(sales);
    let mut h = host(sales());
    let a = point(&mut h, "Field Item");
    let b = point(&mut h, "Rows");
    drag(&mut h, a, b);
    assert_eq!(h.widget.axes(), &[vec![0, 2], vec![1], vec![3], vec![]]);
    let n = h.widget.visible_count();
    h.click_on("Fold Art").unwrap();
    assert!(h.widget.visible_count() < n);
}
#[test]
fn drill_down_uses_the_actual_intersection() {
    let mut h = host(sales());
    h.click_on("Art · East · 3").unwrap();
    assert_eq!(h.widget.drill_indices(), [0]);
    h.press_key(Key::Escape);
    assert!(h.widget.drill_indices().is_empty());
}
#[test]
fn sorting_by_a_measure_orders_groups_by_their_subtotals() {
    let mut h = host(sales());
    h.click_on("Sort East").unwrap();
    assert_eq!(h.widget.first_label(), Some("Art"));
    h.click_on("Sort East").unwrap();
    assert_eq!(h.widget.first_label(), Some("Ops"));
}
#[test]
fn values_have_independent_subtotals_and_drill_records() {
    let mut h = host(PivotTable::from_records(
        ["Group", "Zone", "Units", "Sales"],
        [
            ["A", "East", "2", "16"],
            ["A", "East", "3", ""],
            ["B", "West", "4", "24"],
        ],
    ));
    let a = point(&mut h, "Field Units");
    let b = point(&mut h, "Values");
    drag(&mut h, a, b);
    h.click_on("A · East · Units · 5").unwrap();
    assert_eq!(h.widget.drill_indices(), [0, 1]);
    h.press_key(Key::Escape);
    h.click_on("A · East · Sales · 16").unwrap();
    assert_eq!(h.widget.drill_indices(), [0]);
}

#[test]
fn column_menu_leaves_the_header_exposed_and_offers_only_available_actions() {
    let mut h = host(grid().frozen(0));
    let anchor = h
        .accessibility_tree()
        .find_by_name("Team options")
        .unwrap()
        .bounds;
    h.click_on("Team options").unwrap();
    let tree = h.accessibility_tree();
    assert!(tree.find_by_name("Ascending").unwrap().bounds.y > anchor.bottom());
    assert!(tree.find_by_name("Unfreeze").is_none());
    assert!(h.audit().is_empty());
}
#[test]
fn an_empty_slot_cannot_be_cleared_or_moved() {
    let mut h = host(rota());
    h.click_on("Shift actions").unwrap();
    let tree = h.accessibility_tree();
    for name in ["Undo change", "Clear shift", "Move shift"] {
        assert!(tree.find_by_name(name).is_none(), "{name}")
    }
}
#[test]
fn filtering_to_an_empty_grid_offers_a_direct_way_back() {
    let mut h = host(grid());
    h.click_on("Team options").unwrap();
    h.click_on("Filter").unwrap();
    h.type_text("West");
    h.press_key(Key::Enter);
    h.click_on("Clear filter").unwrap();
    assert_eq!(h.widget.visible_rows(), 3)
}
#[test]
fn records_display_grouped_numbers_and_calendar_dates_but_copy_raw_values() {
    let mut h = host(
        DataGrid::new(["Paid", "Due"], [["-12345.67", "2027-04-01"]])
            .with_kinds([CellKind::Number, CellKind::Date]),
    );
    let a = point(&mut h, "Paid · -12,345.67");
    let b = point(&mut h, "Due · 1 Apr 2027");
    drag(&mut h, a, b);
    assert_eq!(h.widget.tsv(), "-12345.67\t2027-04-01");
}
#[test]
fn sheet_rounds_only_the_display_and_respects_a_chosen_format() {
    let mut h = host(FormulaSheet::new([["106.875", "=A1*8", "0.5"]]));
    assert_eq!(h.widget.result(0, 0), "106.88");
    assert_eq!(h.widget.result(0, 1), "855");
    h.click_on("C1 · 0.5").unwrap();
    h.click_on("Number format").unwrap();
    h.click_on("Percent").unwrap();
    assert_eq!(h.widget.result(0, 2), "50.0%")
}
#[test]
fn row_totals_drill_across_columns_and_can_be_hidden() {
    let mut h = host(PivotTable::new([
        ("Art", "East", 1160.),
        ("Art", "West", 90.),
        ("Ops", "West", 3.),
    ]));
    h.click_on("Art · Total · 1,250").unwrap();
    assert_eq!(h.widget.drill_indices(), [0, 1]);
    h.press_key(Key::Escape);
    h.click_on("Pivot settings").unwrap();
    h.click_on("Hide row totals").unwrap();
    assert!(
        h.accessibility_tree()
            .find_by_name("Art · Total · 1,250")
            .is_none()
    );
}
#[test]
fn an_updated_json_field_also_announces_the_previous_value() {
    let mut h = host(JsonInspector::parse(r#"{"qty":48}"#).unwrap());
    h.widget.update(r#"{"qty":49}"#).unwrap();
    h.layout();
    let tree = h.accessibility_tree();
    let row = tree.find_by_name("qty · 49").unwrap();
    assert!(
        row.description
            .as_deref()
            .is_some_and(|s| s.contains("was 48"))
    )
}

#[test]
fn category_colors_remain_distinct_after_sorting() {
    let mut h = host(
        DataGrid::new(["Status"], [["Ready"], ["Packing"], ["Review"]])
            .with_kinds([CellKind::Status])
            .with_status_color("Ready", 2),
    );
    let colors = |h: &mut HeadlessHost<DataGrid>| {
        let scene = h.record_scene();
        ["Ready", "Packing", "Review"].map(|name| {
            scene
                .commands
                .iter()
                .find_map(|cmd| match &cmd.primitive {
                    scene::Primitive::TextRun(run) if run.text == name => Some(run.color),
                    _ => None,
                })
                .unwrap()
        })
    };
    let before = colors(&mut h);
    assert_ne!(before[0], before[1]);
    assert_ne!(before[0], before[2]);
    assert_ne!(before[1], before[2]);
    h.click_on("Sort Status").unwrap();
    assert_eq!(colors(&mut h), before);
}
#[test]
fn role_colors_follow_source_order_unless_the_caller_assigns_a_slot() {
    let mut h = host(
        rota()
            .with_open(["Gallery", "Cafe"])
            .with_role_color("Cafe", 5),
    );
    let scene = h.record_scene();
    let t = Theme::default_dark();
    for (name, index) in [
        ("Ada · Mon · Desk", 0),
        ("Jo · Tue · Shop", 1),
        ("Open · Mon · Gallery", 2),
        ("Open · Tue · Cafe", 5),
    ] {
        let pos = point(&mut h, name);
        assert!(scene.commands.iter().any(|cmd|matches!(&cmd.primitive,scene::Primitive::Quad(q)
            if q.bounds.contains_half_open(pos)&&q.fill==t.palette.surface.mix(data_color(&t,index),0.16))),"{name}")
    }
}
#[test]
fn caller_number_formats_win_without_rewriting_source_values() {
    let fmt = |n: f64| format!("€{n:.3}");
    let mut h = host(
        DataGrid::new(["Price"], [["1234.125"]])
            .with_kinds([CellKind::Number])
            .with_number_formatter(fmt),
    );
    point(&mut h, "Price · €1234.125");
    assert_eq!(h.widget.tsv(), "1234.125");
    let sheet = FormulaSheet::new([["1234.125"]]).with_number_formatter(fmt);
    assert_eq!(sheet.result(0, 0), "€1234.125");
    let mut p = host(PivotTable::new([("A", "B", 1234.125)]).with_number_formatter(fmt));
    point(&mut p, "A · Total · €1234.125");
}
#[test]
fn totals_weight_average_by_record_and_avoid_duplicate_total_columns() {
    let mut h = host(
        PivotTable::new([("A", "East", 3.), ("A", "East", 6.), ("A", "West", 12.)])
            .with_row_totals(false),
    );
    assert_eq!(h.widget.aggregate("A", "Total"), None);
    for tool in ["Show row totals", "Average"] {
        h.click_on("Pivot settings").unwrap();
        h.click_on(tool).unwrap();
    }
    assert_eq!(h.widget.aggregate("A", "Total"), Some(7.));
    h.widget.assign(1, 3);
    h.layout();
    assert_eq!(
        h.accessibility_tree()
            .iter()
            .filter(|n| n.label == "Sort Total")
            .count(),
        1
    );
}
#[test]
fn a_bottom_field_opens_the_menu_above_it() {
    let mut h = HeadlessHost::new(
        DataGrid::new((1..=12).map(|i| i.to_string()), [["Order"; 12]]),
        Theme::default_light(),
        390,
        740,
        2.,
        true,
    );
    h.layout();
    h.click_on("Order").unwrap();
    let trigger = h
        .accessibility_tree()
        .find_by_name("9 options")
        .unwrap()
        .bounds;
    h.click_on("9 options").unwrap();
    assert!(
        h.accessibility_tree()
            .find_by_name("Hide column")
            .unwrap()
            .bounds
            .bottom()
            < trigger.y
    );
    assert!(h.audit().is_empty());
}

#[test]
fn removing_the_column_field_keeps_comparison_bars_for_the_remaining_measure() {
    let mut h = host(PivotTable::new([
        ("Art", "East", 12.),
        ("Books", "West", 18.),
    ]));
    h.widget.assign(1, 3);
    h.layout();
    let cell = h
        .accessibility_tree()
        .find_by_name("Art · Total · 12")
        .unwrap()
        .bounds;
    let blue = data_color(&Theme::default_dark(), 0);
    assert!(h.record_scene().commands.iter().any(|cmd| {
        matches!(&cmd.primitive, scene::Primitive::Quad(q)
            if cell.contains_half_open(q.bounds.center()) && q.fill == blue)
    }));
}

#[test]
fn entering_a_shift_leaves_the_next_days_hours_visible() {
    let mut h = host(ShiftBoard::new(
        ["Jo"],
        ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"],
        [["", "08:00-16:00 Desk", "", "", "", "", ""]],
    ));
    let neighbor = h
        .accessibility_tree()
        .find_by_name("Jo · Tue · Desk")
        .unwrap()
        .bounds;
    h.click_on("Jo · Mon · Free").unwrap();
    let edit = h
        .accessibility_tree()
        .find_by_name("Hours and role")
        .unwrap()
        .bounds;
    assert!(edit.intersection(&neighbor).is_none());
    h.type_text("09:00-14:00 Gallery");
    h.press_key(Key::Enter);
    assert_eq!(h.widget.hours(0), 13.);
}
