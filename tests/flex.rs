//! Flex, Container, Stack, Limits, and Responsive layout engine tests.

use rusty_gui::layout_engine::{
    Alignment, Axis, Breakpoint, ContainerChild, ContainerSpec, FlexItem, FlexSpec, Length, Limits,
    Sizing, StackLayer, StackSpec, is_compact_viewport, measure_container, measure_flex,
    nested_corner_radii, nested_radius_uniform, solve_container, solve_flex, solve_stack,
};
use rusty_gui::{
    Constraints, CornerRadii, FindingKind, Insets, LayoutError, LayoutNode, Point, Rect, Size,
    Theme, WidgetId, WidgetRole, audit_tree,
};

fn approx_eq(a: f32, b: f32) -> bool {
    (a - b).abs() <= 0.01
}

#[test]
fn limits_resolve_handles_fixed_shrink_fill_and_non_finite_safely() {
    let limits = Limits::loose(Size::new(800.0, 600.0)).pad(Insets::symmetric(20.0, 10.0));
    assert!(approx_eq(limits.max.width, 760.0));
    assert!(approx_eq(limits.max.height, 580.0));

    let fixed = limits.resolve(
        Length::Fixed(120.0),
        Length::Fixed(48.0),
        Size::new(30.0, 20.0),
    );
    assert!(approx_eq(fixed.width, 120.0));
    assert!(approx_eq(fixed.height, 48.0));

    let fill = limits.resolve(Length::Fill, Length::Shrink, Size::new(50.0, 32.0));
    assert!(approx_eq(fill.width, 760.0));
    assert!(approx_eq(fill.height, 32.0));

    // Unbounded axis with Fill falls back to finite intrinsic size rather than Infinity.
    let unbounded = Limits::NONE;
    let resolved = unbounded.resolve(Length::Fill, Length::Fill, Size::new(240.0, 120.0));
    assert!(resolved.width.is_finite() && approx_eq(resolved.width, 240.0));
    assert!(resolved.height.is_finite() && approx_eq(resolved.height, 120.0));

    // Non-finite intrinsic or fixed values clamp safely in resolve() and error in resolve_checked().
    let safe = limits.resolve(
        Length::Fixed(f32::NAN),
        Length::Shrink,
        Size::new(f32::INFINITY, f32::NAN),
    );
    assert!(safe.width.is_finite() && safe.height.is_finite());

    let err = limits.resolve_checked(
        Length::Fixed(f32::NAN),
        Length::Shrink,
        Size::new(10.0, 10.0),
    );
    assert!(matches!(err, Err(LayoutError::NonFiniteGeometry(_))));

    let bad_limits = Limits::new(Size::new(f32::INFINITY, 0.0), Size::new(100.0, 100.0));
    assert!(matches!(bad_limits, Err(LayoutError::NonFiniteGeometry(_))));
}

#[test]
fn flex_row_fill_portion_distributes_one_two_one() {
    let bounds = Rect::new(0.0, 0.0, 800.0, 100.0);
    let spec = FlexSpec {
        axis: Axis::Horizontal,
        spacing: 0.0,
        padding: Insets::ZERO,
        align_items: Alignment::Stretch,
    };
    let items = vec![
        FlexItem::new(WidgetId::from_raw(1), "Left", WidgetRole::Surface)
            .with_sizing(Sizing::new(Length::FillPortion(1), Length::Fill)),
        FlexItem::new(WidgetId::from_raw(2), "Center", WidgetRole::Surface)
            .with_sizing(Sizing::new(Length::FillPortion(2), Length::Fill)),
        FlexItem::new(WidgetId::from_raw(3), "Right", WidgetRole::Surface)
            .with_sizing(Sizing::new(Length::FillPortion(1), Length::Fill)),
    ];

    let out = solve_flex(WidgetId::from_raw(100), "Row121", &spec, bounds, &items)
        .expect("valid flex layout");

    assert_eq!(out.item_rects.len(), 3);
    assert!(approx_eq(out.item_rects[0].x, 0.0));
    assert!(approx_eq(out.item_rects[0].width, 200.0));
    assert!(approx_eq(out.item_rects[1].x, 200.0));
    assert!(approx_eq(out.item_rects[1].width, 400.0));
    assert!(approx_eq(out.item_rects[2].x, 600.0));
    assert!(approx_eq(out.item_rects[2].width, 200.0));
    assert!(approx_eq(out.item_rects[0].height, 100.0));
}

#[test]
fn flex_row_mixes_fixed_shrink_and_weighted_fill_with_padding_and_spacing() {
    // Matches the exact worked example in docs/ARCHITECTURE.md Section 8.2:
    // Available 800, horizontal padding 32 (16 each), 3 gaps * 8 = 24,
    // Fixed 160, Intrinsic 104 => Remaining 480 => FillPortion(1)=160, FillPortion(2)=320.
    let bounds = Rect::new(0.0, 0.0, 800.0, 64.0);
    let spec = FlexSpec {
        axis: Axis::Horizontal,
        spacing: 8.0,
        padding: Insets::symmetric(16.0, 8.0),
        align_items: Alignment::Center,
    };
    let items = vec![
        FlexItem::new(WidgetId::from_raw(10), "Fixed", WidgetRole::Control)
            .with_sizing(Sizing::new(Length::Fixed(160.0), Length::Fixed(32.0))),
        FlexItem::new(WidgetId::from_raw(11), "Shrink", WidgetRole::Control)
            .with_sizing(Sizing::new(Length::Shrink, Length::Fixed(32.0)))
            .with_intrinsic(Size::new(104.0, 32.0)),
        FlexItem::new(WidgetId::from_raw(12), "Fill1", WidgetRole::Control)
            .with_sizing(Sizing::new(Length::FillPortion(1), Length::Fixed(32.0))),
        FlexItem::new(WidgetId::from_raw(13), "Fill2", WidgetRole::Control)
            .with_sizing(Sizing::new(Length::FillPortion(2), Length::Fixed(32.0))),
    ];

    let out = solve_flex(WidgetId::from_raw(101), "Toolbar", &spec, bounds, &items)
        .expect("valid mixed flex");

    assert!(approx_eq(out.item_rects[0].x, 16.0));
    assert!(approx_eq(out.item_rects[0].width, 160.0));
    assert!(approx_eq(out.item_rects[1].x, 184.0));
    assert!(approx_eq(out.item_rects[1].width, 104.0));
    assert!(approx_eq(out.item_rects[2].x, 296.0));
    assert!(approx_eq(out.item_rects[2].width, 160.0));
    assert!(approx_eq(out.item_rects[3].x, 464.0));
    assert!(approx_eq(out.item_rects[3].width, 320.0));
    assert!(approx_eq(out.item_rects[3].right(), 784.0));

    // Inner height is 48 (64 - 16), child height is 32 -> centered y = 8 + (48-32)/2 = 16.
    for rect in &out.item_rects {
        assert!(approx_eq(rect.y, 16.0));
        assert!(approx_eq(rect.height, 32.0));
    }

    let findings = audit_tree(&out.node, bounds, false);
    assert!(findings.is_empty(), "unexpected findings: {findings:#?}");
}

#[test]
fn flex_column_cross_axis_alignments_start_center_end_stretch() {
    let bounds = Rect::new(0.0, 0.0, 300.0, 200.0);

    for (align, expected_x, expected_w) in [
        (Alignment::Start, 0.0, 100.0),
        (Alignment::Center, 100.0, 100.0),
        (Alignment::End, 200.0, 100.0),
        (Alignment::Stretch, 0.0, 300.0),
    ] {
        let spec = FlexSpec {
            axis: Axis::Vertical,
            spacing: 8.0,
            padding: Insets::ZERO,
            align_items: align,
        };
        let items = vec![
            FlexItem::new(WidgetId::from_raw(20), "Item", WidgetRole::Surface)
                .with_sizing(Sizing::new(Length::Shrink, Length::Fixed(40.0)))
                .with_intrinsic(Size::new(100.0, 40.0)),
        ];
        let out = solve_flex(WidgetId::from_raw(102), "Col", &spec, bounds, &items)
            .expect("valid column");
        assert!(
            approx_eq(out.item_rects[0].x, expected_x),
            "align={align:?}: got x={}, expected {expected_x}",
            out.item_rects[0].x
        );
        assert!(
            approx_eq(out.item_rects[0].width, expected_w),
            "align={align:?}: got w={}, expected {expected_w}",
            out.item_rects[0].width
        );
    }
}

#[test]
fn flex_redistributes_residual_space_when_fill_child_hits_max_constraint() {
    let bounds = Rect::new(0.0, 0.0, 600.0, 48.0);
    let spec = FlexSpec {
        axis: Axis::Horizontal,
        spacing: 0.0,
        padding: Insets::ZERO,
        align_items: Alignment::Stretch,
    };
    let items = vec![
        FlexItem::new(WidgetId::from_raw(30), "Capped", WidgetRole::Surface)
            .with_sizing(Sizing::fill())
            .with_max_size(Size::new(150.0, f32::INFINITY)),
        FlexItem::new(WidgetId::from_raw(31), "Flexible", WidgetRole::Surface)
            .with_sizing(Sizing::fill()),
    ];

    let out = solve_flex(WidgetId::from_raw(103), "Redist", &spec, bounds, &items)
        .expect("valid redistribution");
    assert!(approx_eq(out.item_rects[0].width, 150.0));
    assert!(approx_eq(out.item_rects[1].width, 450.0));
}

#[test]
fn container_max_width_centering_and_nested_corner_radii() {
    let viewport = Rect::new(0.0, 0.0, 1280.0, 720.0);
    let spec = ContainerSpec {
        padding: Insets::all(16.0),
        max_width: Some(800.0),
        max_height: None,
        align_x: Alignment::Center,
        align_y: Alignment::Start,
    };
    let child = ContainerChild::new(WidgetId::from_raw(40), "PageBody", WidgetRole::Surface)
        .with_sizing(Sizing::new(Length::Fill, Length::Fixed(400.0)));

    let out = solve_container(
        WidgetId::from_raw(104),
        "PageContainer",
        WidgetRole::Container,
        &spec,
        viewport,
        Some(&child),
    )
    .expect("valid container");

    // Inner width = 1248, capped to 800, centered -> x = 16 + (1248 - 800)/2 = 240.
    assert!(approx_eq(out.child_rect.width, 800.0));
    assert!(approx_eq(out.child_rect.x, 240.0));
    assert!(approx_eq(out.child_rect.y, 16.0));
    assert!(approx_eq(out.child_rect.height, 400.0));

    let findings = audit_tree(&out.node, viewport, false);
    assert!(findings.is_empty(), "unexpected findings: {findings:#?}");

    // Concentric nested radius rule: max(0, parent_r - inset).
    let parent_r = CornerRadii::all(16.0);
    let inner_r = nested_corner_radii(parent_r, Insets::all(4.0));
    assert_eq!(inner_r, CornerRadii::all(12.0));

    let clamped_r = nested_corner_radii(CornerRadii::all(6.0), Insets::all(12.0));
    assert_eq!(clamped_r, CornerRadii::ZERO);
}

#[test]
fn stack_allows_intentional_overlap_while_accidental_overlap_is_still_caught() {
    let viewport = Rect::new(0.0, 0.0, 400.0, 240.0);
    let spec = StackSpec {
        padding: Insets::all(12.0),
        align_x: Alignment::Start,
        align_y: Alignment::Start,
    };
    let layers = vec![
        StackLayer::new(WidgetId::from_raw(50), "Backdrop", WidgetRole::Surface)
            .with_sizing(Sizing::fill()),
        StackLayer::new(WidgetId::from_raw(51), "Badge", WidgetRole::Surface)
            .with_sizing(Sizing::fixed(72.0, 28.0))
            .with_align(Alignment::End, Alignment::Start)
            .with_inset(Insets::all(8.0)),
    ];

    let stack_out = solve_stack(
        WidgetId::from_raw(105),
        "CardStack",
        &spec,
        viewport,
        &layers,
    )
    .expect("valid stack");

    // Layers intentionally overlap within the same stack bounds.
    assert!(stack_out.layer_rects[0].overlaps(&stack_out.layer_rects[1], 1.0));
    assert!(approx_eq(
        stack_out.layer_rects[1].right(),
        400.0 - 12.0 - 8.0
    ));
    assert!(approx_eq(stack_out.layer_rects[1].y, 12.0 + 8.0));

    let findings = audit_tree(&stack_out.node, viewport, false);
    assert!(
        findings.is_empty(),
        "intentional stack overlap must pass probe: {findings:#?}"
    );

    // Accidental sibling overlap in a regular container (OverlapPolicy::Forbid) is still caught.
    let bad_tree = LayoutNode::new(
        WidgetId::from_raw(106),
        "BadContainer",
        WidgetRole::Container,
        viewport,
    )
    .with_children(vec![
        LayoutNode::new(
            WidgetId::from_raw(52),
            "SiblingA",
            WidgetRole::Surface,
            Rect::new(10.0, 10.0, 120.0, 60.0),
        ),
        LayoutNode::new(
            WidgetId::from_raw(53),
            "SiblingB",
            WidgetRole::Surface,
            Rect::new(80.0, 20.0, 120.0, 60.0),
        ),
    ]);
    let bad_findings = audit_tree(&bad_tree, viewport, false);
    assert!(
        bad_findings
            .iter()
            .any(|f| f.kind == FindingKind::SiblingOverlap),
        "accidental overlap must still be caught by probe"
    );
}

#[test]
fn responsive_breakpoints_and_four_matrix_probe_audit() {
    assert_eq!(Breakpoint::from_width(390.0), Breakpoint::Compact);
    assert!(is_compact_viewport(390.0));
    assert_eq!(Breakpoint::from_width(767.9), Breakpoint::Compact);
    assert_eq!(Breakpoint::from_width(768.0), Breakpoint::Medium);
    assert!(!is_compact_viewport(768.0));
    assert_eq!(Breakpoint::from_width(1199.9), Breakpoint::Medium);
    assert_eq!(Breakpoint::from_width(1200.0), Breakpoint::Expanded);
    assert_eq!(Breakpoint::from_width(1440.0), Breakpoint::Expanded);

    // Verify composed flex layout passes probe across Dark/Light x Desktop/Compact.
    let themes = [Theme::default_dark(), Theme::default_light()];
    let viewports = [
        (Rect::new(0.0, 0.0, 1280.0, 720.0), false),
        (Rect::new(0.0, 0.0, 390.0, 844.0), true),
    ];

    for theme in &themes {
        for &(viewport, compact) in &viewports {
            let bp = Breakpoint::from_rect(viewport);
            assert_eq!(bp.is_compact(), compact);

            let control_h = if compact {
                theme.control_heights.touch
            } else {
                theme.control_heights.md
            };
            let gap = if compact {
                theme.spacing.s2.max(8.0)
            } else {
                theme.spacing.s3
            };
            let axis = if compact {
                Axis::Vertical
            } else {
                Axis::Horizontal
            };

            let spec = FlexSpec {
                axis,
                spacing: gap,
                padding: Insets::all(theme.spacing.s4),
                align_items: Alignment::Start,
            };

            let item_sizing = if compact {
                Sizing::new(Length::Fill, Length::Fixed(control_h))
            } else {
                Sizing::new(Length::FillPortion(1), Length::Fixed(control_h))
            };

            let items = vec![
                FlexItem::new(WidgetId::from_raw(60), "SaveButton", WidgetRole::Control)
                    .with_sizing(item_sizing)
                    .with_contrast(theme.palette.accent_text, theme.palette.accent, false),
                FlexItem::new(WidgetId::from_raw(61), "CancelButton", WidgetRole::Control)
                    .with_sizing(item_sizing)
                    .with_contrast(theme.palette.text, theme.palette.surface, false),
            ];

            let out = solve_flex(WidgetId::from_raw(107), "Actions", &spec, viewport, &items)
                .expect("valid responsive actions");
            let findings = audit_tree(&out.node, viewport, compact);
            assert!(
                findings.is_empty(),
                "mode={:?} compact={compact} findings={findings:#?}",
                theme.mode
            );
            // Sanity-check origin point helper used alongside bounds.
            assert!(viewport.contains(Point::new(out.item_rects[0].x, out.item_rects[0].y)));
        }
    }
}

#[test]
fn flex_min_constraint_redistribution_and_measurement() {
    let bounds = Rect::new(0.0, 0.0, 400.0, 48.0);
    let spec = FlexSpec::row().with_align_items(Alignment::Stretch);
    let items = vec![
        FlexItem::new(WidgetId::from_raw(70), "WideMin", WidgetRole::Surface)
            .with_sizing(Sizing::fill())
            .with_min_size(Size::new(300.0, 0.0)),
        FlexItem::new(WidgetId::from_raw(71), "Rest", WidgetRole::Surface)
            .with_sizing(Sizing::fill()),
    ];

    let out = solve_flex(WidgetId::from_raw(108), "MinRedist", &spec, bounds, &items)
        .expect("valid min redistribution");
    assert!(approx_eq(out.item_rects[0].width, 300.0));
    assert!(approx_eq(out.item_rects[1].width, 100.0));

    let measured = measure_flex(
        &FlexSpec::row()
            .with_spacing(8.0)
            .with_padding(Insets::symmetric(12.0, 6.0)),
        Limits::loose(Size::new(1000.0, 200.0)),
        &[
            FlexItem::new(WidgetId::from_raw(72), "A", WidgetRole::Surface)
                .with_sizing(Sizing::fixed(80.0, 32.0)),
            FlexItem::new(WidgetId::from_raw(73), "B", WidgetRole::Surface)
                .with_intrinsic(Size::new(60.0, 40.0)),
        ],
    )
    .expect("valid measure_flex");
    assert!(approx_eq(measured.width, 12.0 + 80.0 + 8.0 + 60.0 + 12.0));
    assert!(approx_eq(measured.height, 6.0 + 40.0 + 6.0));
}

#[test]
fn limits_width_height_shrink_and_constraints_roundtrip() {
    let base = Limits::loose(Size::new(500.0, 300.0))
        .shrink(Size::new(100.0, 50.0))
        .width(Length::Fixed(220.0))
        .height(Length::Fill);
    assert!(approx_eq(base.min.width, 220.0));
    assert!(approx_eq(base.max.width, 220.0));
    assert!(approx_eq(base.min.height, 250.0));
    assert!(approx_eq(base.max.height, 250.0));

    let c: Constraints = base.into();
    let rt = Limits::from_constraints(c).expect("constraints roundtrip");
    assert_eq!(base, rt);

    assert!(matches!(
        Length::fixed(-4.0),
        Err(LayoutError::NonFiniteGeometry(_))
    ));
    assert!(matches!(
        Length::fill_portion(0),
        Err(LayoutError::NonFiniteGeometry(_))
    ));
}

#[test]
fn container_all_alignments_narrow_clamp_and_measurement() {
    // Narrow viewport (390px) clamps max_width (800px) cleanly inside padding without overflow.
    let narrow = Rect::new(0.0, 0.0, 390.0, 200.0);
    let spec = ContainerSpec::new()
        .with_padding(Insets::all(16.0))
        .with_max_width(800.0)
        .with_alignment(Alignment::Center, Alignment::End);
    let child = ContainerChild::new(WidgetId::from_raw(80), "Body", WidgetRole::Surface)
        .with_sizing(Sizing::new(Length::Fill, Length::Fixed(60.0)));

    let out = solve_container(
        WidgetId::from_raw(109),
        "NarrowContainer",
        WidgetRole::Container,
        &spec,
        narrow,
        Some(&child),
    )
    .expect("valid narrow container");
    assert!(approx_eq(out.child_rect.x, 16.0));
    assert!(approx_eq(out.child_rect.width, 358.0));
    assert!(approx_eq(out.child_rect.bottom(), 200.0 - 16.0));

    let findings = audit_tree(&out.node, narrow, true);
    assert!(findings.is_empty(), "narrow findings: {findings:#?}");

    // Empty container and measure_container.
    let empty = solve_container(
        WidgetId::from_raw(110),
        "Empty",
        WidgetRole::Container,
        &spec,
        narrow,
        None,
    )
    .expect("empty container");
    assert!(empty.node.children.is_empty());

    let measured = measure_container(&spec, Limits::loose(Size::new(1000.0, 500.0)), Some(&child))
        .expect("measure container");
    assert!(approx_eq(measured.width, 832.0));
    assert!(approx_eq(measured.height, 92.0));

    assert_eq!(
        nested_radius_uniform(CornerRadii::all(12.0), 4.0),
        CornerRadii::all(8.0)
    );
}

#[test]
fn flex_resolves_the_larger_limit_violation_first() {
    let spec = FlexSpec {
        axis: Axis::Horizontal,
        spacing: 0.0,
        padding: Insets::ZERO,
        align_items: Alignment::Stretch,
    };
    let fill = |id: u64| {
        FlexItem::new(WidgetId::from_raw(id), "Item", WidgetRole::Surface)
            .with_sizing(Sizing::new(Length::Fill, Length::Fill))
    };
    let items = vec![
        fill(1).with_max_size(Size::new(10.0, f32::INFINITY)),
        fill(2).with_min_size(Size::new(110.0, 0.0)),
        fill(3),
    ];
    let bounds = Rect::new(0.0, 0.0, 300.0, 100.0);
    let out = solve_flex(WidgetId::from_raw(100), "Row", &spec, bounds, &items)
        .expect("valid flex layout");
    let widths: Vec<f32> = out.item_rects.iter().map(|r| r.width).collect();
    for (width, expected) in widths.iter().zip([10.0, 145.0, 145.0]) {
        assert!(approx_eq(*width, expected), "{widths:?}");
    }
}
