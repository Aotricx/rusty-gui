//! Grid layout engine tests: fixed columns, auto-reflow, equal row heights, and probe audits.

use rusty_gui::layout_engine::{
    Breakpoint, GridColumns, GridItem, GridSpec, measure_grid, solve_grid,
};
use rusty_gui::{Insets, LayoutError, Rect, Size, Theme, WidgetId, WidgetRole, audit_tree};

fn approx_eq(a: f32, b: f32) -> bool {
    (a - b).abs() <= 0.01
}

#[test]
fn grid_fixed_columns_and_equal_row_heights() {
    let viewport = Rect::new(0.0, 0.0, 640.0, 400.0);
    let spec = GridSpec {
        columns: GridColumns::Fixed(3),
        column_gap: 16.0,
        row_gap: 12.0,
        padding: Insets::all(16.0),
        row_height: None,
        min_row_height: 44.0,
    };

    // Row 0 has items with heights 48, 96, 60 -> all 3 cells in row 0 must be 96px tall.
    // Row 1 has 2 items with heights 30, 36 -> below min_row_height 44 -> both must be 44px tall.
    let items = vec![
        GridItem::new(WidgetId::from_raw(1), "Card0", WidgetRole::Surface)
            .with_intrinsic(Size::new(100.0, 48.0)),
        GridItem::new(WidgetId::from_raw(2), "Card1", WidgetRole::Surface)
            .with_intrinsic(Size::new(100.0, 96.0)),
        GridItem::new(WidgetId::from_raw(3), "Card2", WidgetRole::Surface)
            .with_intrinsic(Size::new(100.0, 60.0)),
        GridItem::new(WidgetId::from_raw(4), "Card3", WidgetRole::Surface)
            .with_intrinsic(Size::new(100.0, 30.0)),
        GridItem::new(WidgetId::from_raw(5), "Card4", WidgetRole::Surface)
            .with_intrinsic(Size::new(100.0, 36.0)),
    ];

    let out = solve_grid(
        WidgetId::from_raw(200),
        "FixedGrid",
        &spec,
        viewport,
        &items,
    )
    .expect("valid fixed grid");

    assert_eq!(out.column_count, 3);
    assert_eq!(out.row_heights.len(), 2);
    assert!(approx_eq(out.row_heights[0], 96.0));
    assert!(approx_eq(out.row_heights[1], 44.0));

    // Inner width = 640 - 32 = 608; 2 gaps = 32; col_w = 576 / 3 = 192.
    for rect in &out.item_rects[0..3] {
        assert!(approx_eq(rect.width, 192.0));
        assert!(approx_eq(rect.height, 96.0));
        assert!(approx_eq(rect.y, 16.0));
    }
    assert!(approx_eq(out.item_rects[0].x, 16.0));
    assert!(approx_eq(out.item_rects[1].x, 16.0 + 192.0 + 16.0));
    assert!(approx_eq(out.item_rects[2].x, 16.0 + 2.0 * (192.0 + 16.0)));

    // Row 1 starts at 16 + 96 + 12 = 124.
    for rect in &out.item_rects[3..5] {
        assert!(approx_eq(rect.height, 44.0));
        assert!(approx_eq(rect.y, 124.0));
    }

    let measured = measure_grid(&spec, viewport.width, &items).expect("valid measure");
    assert!(approx_eq(measured.height, 16.0 + 96.0 + 12.0 + 44.0 + 16.0));

    let findings = audit_tree(&out.node, viewport, false);
    assert!(findings.is_empty(), "unexpected findings: {findings:#?}");
}

#[test]
fn grid_auto_reflow_adapts_between_desktop_1280_and_compact_390() {
    let spec = GridSpec {
        columns: GridColumns::AutoReflow {
            min_column_width: 280.0,
            max_columns: None,
        },
        column_gap: 16.0,
        row_gap: 16.0,
        padding: Insets::all(16.0),
        row_height: Some(80.0),
        min_row_height: 44.0,
    };

    let themes = [Theme::default_dark(), Theme::default_light()];
    let viewports = [
        (Rect::new(0.0, 0.0, 1280.0, 720.0), false, 4usize),
        (Rect::new(0.0, 0.0, 390.0, 844.0), true, 1usize),
    ];

    for theme in &themes {
        for &(viewport, compact, expected_cols) in &viewports {
            assert_eq!(Breakpoint::from_rect(viewport).is_compact(), compact);

            let items: Vec<GridItem> = (0..6)
                .map(|i| {
                    GridItem::new(
                        WidgetId::from_raw(300 + i as u64),
                        format!("Tile{i}"),
                        WidgetRole::Control,
                    )
                    .with_intrinsic(Size::new(280.0, 80.0))
                    .with_contrast(
                        theme.palette.text,
                        theme.palette.surface,
                        false,
                    )
                })
                .collect();

            let out = solve_grid(
                WidgetId::from_raw(201),
                "ReflowGrid",
                &spec,
                viewport,
                &items,
            )
            .expect("valid auto-reflow grid");

            assert_eq!(
                out.column_count, expected_cols,
                "viewport width={} expected {expected_cols} columns, got {}",
                viewport.width, out.column_count
            );

            // All cells must stay within the viewport and pass probe with zero findings.
            let findings = audit_tree(&out.node, viewport, compact);
            assert!(
                findings.is_empty(),
                "mode={:?} compact={compact} findings={findings:#?}",
                theme.mode
            );
        }
    }
}

#[test]
fn grid_rejects_non_finite_parameters() {
    let bad_spec = GridSpec {
        columns: GridColumns::AutoReflow {
            min_column_width: f32::NAN,
            max_columns: None,
        },
        column_gap: 12.0,
        row_gap: 12.0,
        padding: Insets::ZERO,
        row_height: None,
        min_row_height: 0.0,
    };
    let err = solve_grid(
        WidgetId::from_raw(202),
        "BadGrid",
        &bad_spec,
        Rect::new(0.0, 0.0, 400.0, 400.0),
        &[],
    );
    assert!(matches!(err, Err(LayoutError::NonFiniteGeometry(_))));
}

#[test]
fn grid_col_span_max_columns_and_empty_grid() {
    let viewport = Rect::new(0.0, 0.0, 900.0, 400.0);
    let spec = GridSpec {
        columns: GridColumns::AutoReflow {
            min_column_width: 150.0,
            max_columns: Some(3),
        },
        column_gap: 12.0,
        row_gap: 12.0,
        padding: Insets::all(16.0),
        row_height: None,
        min_row_height: 44.0,
    };

    // Header spans all 3 columns; next 3 items fill row 1.
    let items = vec![
        GridItem::new(WidgetId::from_raw(401), "Header", WidgetRole::Surface)
            .with_col_span(3)
            .with_intrinsic(Size::new(400.0, 56.0)),
        GridItem::new(WidgetId::from_raw(402), "CellA", WidgetRole::Control)
            .with_intrinsic(Size::new(100.0, 44.0)),
        GridItem::new(WidgetId::from_raw(403), "CellB", WidgetRole::Control)
            .with_intrinsic(Size::new(100.0, 64.0)),
        GridItem::new(WidgetId::from_raw(404), "CellC", WidgetRole::Control)
            .with_intrinsic(Size::new(100.0, 48.0)),
    ];

    let out = solve_grid(WidgetId::from_raw(203), "SpanGrid", &spec, viewport, &items)
        .expect("valid span grid");

    assert_eq!(out.column_count, 3);
    assert_eq!(out.row_heights.len(), 2);
    assert!(approx_eq(out.item_rects[0].width, 900.0 - 32.0));
    assert!(approx_eq(out.item_rects[0].height, 56.0));
    assert!(approx_eq(out.row_heights[1], 64.0));
    assert!(approx_eq(out.item_rects[3].right(), 900.0 - 16.0));

    let findings = audit_tree(&out.node, viewport, false);
    assert!(findings.is_empty(), "span grid findings: {findings:#?}");

    let empty =
        solve_grid(WidgetId::from_raw(204), "EmptyGrid", &spec, viewport, &[]).expect("empty grid");
    assert!(empty.item_rects.is_empty());
    assert!(empty.row_heights.is_empty());
}
