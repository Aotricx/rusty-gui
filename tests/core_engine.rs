//! Core engine tests: typography metrics, 2D canvas, PNG encoding, layout probes, and layer stack.

use rusty_gui::font::{FontWeight, char_x_offset, hit_test_x, measure_text};
use rusty_gui::png::encode_png;
use rusty_gui::{
    Color, CornerRadii, FindingKind, Insets, LayerEntry, LayerKind, LayerStack, LayoutNode, Pixmap,
    Point, Rect, Theme, WidgetId, WidgetRole, audit_tree,
};

#[test]
fn font_metrics_and_hit_testing_are_monotonic() {
    let text = "Hello, Rusty GUI!";
    let size = 14.0;
    let total = measure_text(text, size, FontWeight::Regular);
    assert!(total.width > 40.0);
    assert!(total.height >= size);

    let mut prev = 0.0;
    for i in 1..=text.chars().count() {
        let x = char_x_offset(text, i, size, FontWeight::Regular);
        assert!(
            x > prev,
            "char offset must increase monotonically at index {i}"
        );
        prev = x;
    }

    assert_eq!(hit_test_x(text, -5.0, size, FontWeight::Regular), 0);
    assert_eq!(
        hit_test_x(text, total.width + 20.0, size, FontWeight::Regular),
        text.chars().count()
    );
    let mid_idx = 5;
    let mid_x = char_x_offset(text, mid_idx, size, FontWeight::Regular);
    assert_eq!(hit_test_x(text, mid_x, size, FontWeight::Regular), mid_idx);
}

#[test]
fn canvas_renders_and_encodes_valid_png() {
    let theme = Theme::default_dark();
    let mut pixmap = Pixmap::new(160, 80, 2.0);
    {
        let mut canvas = pixmap.canvas();
        canvas.clear(theme.palette.bg);
        let card = Rect::new(16.0, 16.0, 128.0, 48.0);
        canvas.draw_elevation_shadow(card, CornerRadii::all(12.0), 2, theme.mode);
        canvas.fill_rounded_rect(card, CornerRadii::all(12.0), theme.palette.surface);
        canvas.stroke_rounded_rect(card, CornerRadii::all(12.0), 1.0, theme.palette.border);
        canvas.draw_text(
            "Pure Rust",
            Point::new(28.0, 30.0),
            theme.type_scale.copy,
            FontWeight::Medium,
            theme.palette.text,
        );
    }

    // Center of card should be painted with surface or text, not empty transparent.
    let center = pixmap.pixel(160, 80);
    assert_eq!(center.a, 255);

    let png_bytes = encode_png(pixmap.width, pixmap.height, &pixmap.data);
    assert_eq!(&png_bytes[0..8], &[137, 80, 78, 71, 13, 10, 26, 10]);
    assert_eq!(&png_bytes[12..16], b"IHDR");
    assert_eq!(
        &png_bytes[png_bytes.len() - 8..png_bytes.len() - 4],
        b"IEND"
    );
}

#[test]
fn probe_catches_small_targets_overlaps_and_low_contrast() {
    let viewport = Rect::new(0.0, 0.0, 400.0, 200.0);
    let root = LayoutNode::new(
        WidgetId::from_raw(1),
        "Root",
        WidgetRole::Container,
        viewport,
    )
    .with_children(vec![
        LayoutNode::new(
            WidgetId::from_raw(2),
            "TinyButton",
            WidgetRole::Control,
            Rect::new(10.0, 10.0, 18.0, 18.0),
        )
        .with_contrast(Color::rgb(120, 120, 120), Color::rgb(110, 110, 110), false),
        LayoutNode::new(
            WidgetId::from_raw(3),
            "OverlappingControl",
            WidgetRole::Control,
            Rect::new(20.0, 14.0, 80.0, 32.0),
        ),
    ]);

    let findings = audit_tree(&root, viewport, false);
    assert!(
        findings
            .iter()
            .any(|f| f.kind == FindingKind::SmallHitTarget)
    );
    assert!(findings.iter().any(|f| f.kind == FindingKind::LowContrast));
    assert!(
        findings
            .iter()
            .any(|f| f.kind == FindingKind::SiblingOverlap)
    );
}

#[test]
fn probe_passes_for_clean_accessible_layout() {
    let theme = Theme::default_light();
    let viewport = Rect::new(0.0, 0.0, 400.0, 200.0);
    let field_bounds = Rect::new(24.0, 24.0, 240.0, 44.0);
    let pad = Insets::symmetric(12.0, 8.0);
    let root = LayoutNode::new(
        WidgetId::from_raw(1),
        "Root",
        WidgetRole::Container,
        viewport,
    )
    .with_children(vec![
        LayoutNode::new(
            WidgetId::from_raw(2),
            "CleanField",
            WidgetRole::Control,
            field_bounds,
        )
        .with_padding(pad)
        .with_content_bounds(field_bounds.inset(pad))
        .with_contrast(theme.palette.text, theme.palette.surface, false),
    ]);

    let findings = audit_tree(&root, viewport, true);
    assert!(
        findings.is_empty(),
        "expected clean audit, got: {findings:#?}"
    );
}

#[test]
fn layer_stack_dismisses_only_topmost_layer() {
    let mut stack = LayerStack::new();
    let dialog = WidgetId::from_raw(10);
    let select = WidgetId::from_raw(11);

    stack.push(LayerEntry {
        id: dialog,
        kind: LayerKind::Modal,
        inside_rects: vec![Rect::new(50.0, 50.0, 300.0, 200.0)],
        dismiss_on_escape: true,
        dismiss_on_outside: true,
    });
    stack.push(LayerEntry {
        id: select,
        kind: LayerKind::Popover,
        inside_rects: vec![Rect::new(80.0, 120.0, 160.0, 100.0)],
        dismiss_on_escape: true,
        dismiss_on_outside: true,
    });

    // Press inside dialog body but outside select closes only select.
    let (dismissed, consume) = stack.handle_pointer_down(Point::new(60.0, 60.0));
    assert_eq!(dismissed, Some(select));
    assert!(consume);

    // First Escape closes select; after removing it, second Escape closes dialog.
    assert_eq!(stack.handle_escape(), Some(select));
    stack.remove(select);
    assert_eq!(stack.handle_escape(), Some(dialog));
}

#[test]
fn layer_stack_nondismissible_top_modal_blocks_escape_from_reaching_lower_layers() {
    let mut stack = LayerStack::new();
    let lower_popover = WidgetId::from_raw(20);
    let blocking_modal = WidgetId::from_raw(21);

    stack.push(LayerEntry {
        id: lower_popover,
        kind: LayerKind::Popover,
        inside_rects: vec![Rect::new(10.0, 10.0, 100.0, 100.0)],
        dismiss_on_escape: true,
        dismiss_on_outside: true,
    });
    stack.push(LayerEntry {
        id: blocking_modal,
        kind: LayerKind::Modal,
        inside_rects: vec![Rect::new(40.0, 40.0, 200.0, 150.0)],
        dismiss_on_escape: false,
        dismiss_on_outside: false,
    });

    assert_eq!(
        stack.handle_escape(),
        None,
        "Escape must never bypass a non-dismissible top modal"
    );
}

#[test]
fn layer_stack_passive_tooltip_does_not_force_click_consumption() {
    let mut stack = LayerStack::new();
    let popover = WidgetId::from_raw(30);
    let tooltip = WidgetId::from_raw(31);

    stack.push(LayerEntry {
        id: popover,
        kind: LayerKind::Popover,
        inside_rects: vec![Rect::new(10.0, 10.0, 100.0, 100.0)],
        dismiss_on_escape: true,
        dismiss_on_outside: true,
    });
    stack.push(LayerEntry {
        id: tooltip,
        kind: LayerKind::Passive,
        inside_rects: vec![Rect::new(20.0, 20.0, 50.0, 20.0)],
        dismiss_on_escape: false,
        dismiss_on_outside: false,
    });

    let (dismissed, consume) = stack.handle_pointer_down(Point::new(300.0, 300.0));
    assert_eq!(dismissed, Some(popover));
    assert!(
        !consume,
        "A single popover plus a passive tooltip should not consume outside clicks"
    );
}

#[test]
fn probe_honors_intentional_stack_overlap_and_scroll_viewport_policies() {
    use rusty_gui::{ClipPolicy, OverlapPolicy};

    let viewport = Rect::new(0.0, 0.0, 400.0, 200.0);
    let stack = LayoutNode::new(
        WidgetId::from_raw(40),
        "Stack",
        WidgetRole::Container,
        Rect::new(0.0, 0.0, 200.0, 100.0),
    )
    .with_overlap_policy(OverlapPolicy::AllowIntentional)
    .with_children(vec![
        LayoutNode::new(
            WidgetId::from_raw(41),
            "LayerA",
            WidgetRole::Surface,
            Rect::new(0.0, 0.0, 200.0, 100.0),
        ),
        LayoutNode::new(
            WidgetId::from_raw(42),
            "LayerB",
            WidgetRole::Surface,
            Rect::new(10.0, 10.0, 180.0, 80.0),
        ),
    ]);

    let scroller = LayoutNode::new(
        WidgetId::from_raw(50),
        "Scroller",
        WidgetRole::Container,
        Rect::new(200.0, 0.0, 200.0, 100.0),
    )
    .with_clip_policy(ClipPolicy::ScrollViewport)
    .with_children(vec![LayoutNode::new(
        WidgetId::from_raw(51),
        "ScrolledRow",
        WidgetRole::Surface,
        Rect::new(200.0, 120.0, 200.0, 40.0),
    )]);

    let root = LayoutNode::new(
        WidgetId::from_raw(39),
        "Root",
        WidgetRole::Container,
        viewport,
    )
    .with_children(vec![stack, scroller]);

    let findings = audit_tree(&root, viewport, false);
    assert!(
        findings.is_empty(),
        "expected clean audit for intentional stack & scroll viewport, got: {findings:#?}"
    );
}
