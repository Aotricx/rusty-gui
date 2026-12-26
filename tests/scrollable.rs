//! Scrollable and Split pane layout engine tests.

use rusty_gui::layout_engine::{
    Axis, ScrollAxes, ScrollState, ScrollbarSpec, SplitSpec, solve_scrollable, solve_split,
    solve_split_rects,
};
use rusty_gui::{
    LayoutError, LayoutNode, Point, Rect, Size, Theme, WidgetId, WidgetRole, audit_tree,
};

fn approx_eq(a: f32, b: f32) -> bool {
    (a - b).abs() <= 0.01
}

#[test]
fn scroll_state_clamps_bounds_and_chains_wheel_remainder() {
    let mut inner = ScrollState::new(Size::new(300.0, 400.0), Size::new(300.0, 200.0));
    let mut outer = ScrollState::new(Size::new(300.0, 1000.0), Size::new(300.0, 300.0));

    // Clamp prevents negative or past-end offsets.
    inner.set_offset(-50.0, 999.0);
    assert!(approx_eq(inner.offset_x, 0.0));
    assert!(approx_eq(inner.offset_y, 200.0));

    // Reset to near bottom (160 / 200), then apply wheel delta +100.
    inner.set_offset(0.0, 160.0);
    let inner_outcome = inner.apply_wheel(0.0, 100.0, ScrollAxes::VERTICAL);
    assert!(approx_eq(inner.offset_y, 200.0));
    assert!(approx_eq(inner_outcome.consumed_y, 40.0));
    assert!(approx_eq(inner_outcome.remaining_y, 60.0));

    // Chain the unconsumed remainder to the outer scrollable.
    let outer_outcome = outer.apply_wheel(
        inner_outcome.remaining_x,
        inner_outcome.remaining_y,
        ScrollAxes::VERTICAL,
    );
    assert!(approx_eq(outer.offset_y, 60.0));
    assert!(approx_eq(outer_outcome.consumed_y, 60.0));
    assert!(approx_eq(outer_outcome.remaining_y, 0.0));

    // Scrolling up past top in inner chains remainder upward to outer.
    inner.set_offset(0.0, 10.0);
    let up_inner = inner.apply_wheel(0.0, -40.0, ScrollAxes::VERTICAL);
    assert!(approx_eq(inner.offset_y, 0.0));
    assert!(approx_eq(up_inner.consumed_y, -10.0));
    assert!(approx_eq(up_inner.remaining_y, -30.0));

    let up_outer = outer.apply_wheel(
        up_inner.remaining_x,
        up_inner.remaining_y,
        ScrollAxes::VERTICAL,
    );
    assert!(approx_eq(outer.offset_y, 30.0));
    assert!(approx_eq(up_outer.consumed_y, -30.0));
    assert!(approx_eq(up_outer.remaining_y, 0.0));
}

#[test]
fn scroll_to_rect_reveals_offscreen_target_without_moving_already_visible_target() {
    let mut state = ScrollState::new(Size::new(1200.0, 2000.0), Size::new(400.0, 300.0));

    // Already visible target does not move scroll offset.
    let visible = Rect::new(40.0, 50.0, 100.0, 32.0);
    assert!(!state.scroll_to_rect(visible, 8.0));
    assert!(approx_eq(state.offset_x, 0.0));
    assert!(approx_eq(state.offset_y, 0.0));

    // Target below viewport brings bottom + margin into view.
    let below = Rect::new(20.0, 620.0, 120.0, 40.0);
    assert!(state.scroll_to_rect(below, 8.0));
    // Need offset_y + 300 >= 660 + 8 => offset_y = 368.
    assert!(approx_eq(state.offset_y, 368.0));

    // Target above current viewport scrolls up to top - margin.
    let above = Rect::new(20.0, 100.0, 120.0, 40.0);
    assert!(state.scroll_to_rect(above, 8.0));
    assert!(approx_eq(state.offset_y, 92.0));

    // Target off to the right scrolls horizontally.
    let right = Rect::new(750.0, 110.0, 100.0, 32.0);
    assert!(state.scroll_to_rect(right, 8.0));
    // Need offset_x + 400 >= 850 + 8 => offset_x = 458.
    assert!(approx_eq(state.offset_x, 458.0));
}

#[test]
fn scrollbar_thumb_stays_strictly_inside_track_and_viewport() {
    let viewport = Rect::new(20.0, 40.0, 300.0, 200.0);
    let mut state = ScrollState::new(Size::new(900.0, 1000.0), viewport.size());
    let spec = ScrollbarSpec::default();

    for &(ox, oy) in &[(0.0, 0.0), (300.0, 400.0), (600.0, 800.0)] {
        state.set_offset(ox, oy);
        let v = state
            .vertical_scrollbar(viewport, spec, true)
            .expect("vertical scrollbar visible");
        let h = state
            .horizontal_scrollbar(viewport, spec, true)
            .expect("horizontal scrollbar visible");

        // Track inside viewport; thumb inside track.
        assert!(v.track.x >= viewport.x && v.track.right() <= viewport.right());
        assert!(v.track.y >= viewport.y && v.track.bottom() <= viewport.bottom());
        assert!(v.thumb.x >= v.track.x && v.thumb.right() <= v.track.right());
        assert!(v.thumb.y >= v.track.y && v.thumb.bottom() <= v.track.bottom());

        assert!(h.track.x >= viewport.x && h.track.right() <= viewport.right());
        assert!(h.track.y >= viewport.y && h.track.bottom() <= viewport.bottom());
        assert!(h.thumb.x >= h.track.x && h.thumb.right() <= h.track.right());
        assert!(h.thumb.y >= h.track.y && h.thumb.bottom() <= h.track.bottom());

        // Vertical and horizontal tracks do not collide at the corner.
        assert!(!v.track.overlaps(&h.track, 0.5));
    }

    // Non-scrollable content hides scrollbar.
    let fits = ScrollState::new(Size::new(200.0, 150.0), viewport.size());
    assert!(fits.vertical_scrollbar(viewport, spec, false).is_none());
    assert!(fits.horizontal_scrollbar(viewport, spec, false).is_none());
}

#[test]
fn scrollable_emits_scroll_viewport_policy_and_passes_probe_with_offscreen_children() {
    let theme = Theme::default_dark();
    let root_viewport = Rect::new(0.0, 0.0, 400.0, 300.0);
    let scroll_bounds = Rect::new(20.0, 20.0, 360.0, 260.0);

    let mut state = ScrollState::new(Size::new(360.0, 800.0), scroll_bounds.size());
    state.set_offset(0.0, 120.0);

    // Build 10 rows in content-local coordinates (total height 520 > 260 viewport).
    let rows: Vec<LayoutNode> = (0..10)
        .map(|i| {
            LayoutNode::new(
                WidgetId::from_raw(500 + i as u64),
                format!("Row{i}"),
                WidgetRole::Control,
                Rect::new(0.0, i as f32 * 52.0, 340.0, 44.0),
            )
            .with_contrast(theme.palette.text, theme.palette.surface, false)
        })
        .collect();

    let out = solve_scrollable(
        WidgetId::from_raw(400),
        "ListScroll",
        scroll_bounds,
        &mut state,
        ScrollAxes::VERTICAL,
        ScrollbarSpec::default(),
        rows,
    )
    .expect("valid scrollable");

    // Row 0 is scrolled above viewport: y = 20 + 0 - 120 = -100.
    assert!(approx_eq(out.node.children[0].bounds.y, -100.0));
    // Row 9 is below viewport: y = 20 + 468 - 120 = 368.
    assert!(approx_eq(out.node.children[9].bounds.y, 368.0));

    // ClipPolicy::ScrollViewport allows clipped scrolled descendants to pass audit_tree.
    let findings_desktop = audit_tree(&out.node, root_viewport, false);
    assert!(
        findings_desktop.is_empty(),
        "desktop findings: {findings_desktop:#?}"
    );
    let findings_compact = audit_tree(&out.node, root_viewport, true);
    assert!(
        findings_compact.is_empty(),
        "compact findings: {findings_compact:#?}"
    );
}

#[test]
fn split_pane_clamps_min_sizes_and_divider_drags_cleanly() {
    let bounds = Rect::new(0.0, 0.0, 800.0, 500.0);
    let mut spec = SplitSpec {
        axis: Axis::Horizontal,
        ratio: 0.5,
        divider_thickness: 8.0,
        min_first: 200.0,
        min_second: 250.0,
    };

    let (first, divider, second) = solve_split_rects(&spec, bounds).expect("valid split");
    // Usable width = 792; ratio 0.5 -> first = 396, divider = 8, second = 396.
    assert!(approx_eq(first.width, 396.0));
    assert!(approx_eq(divider.x, 396.0));
    assert!(approx_eq(divider.width, 8.0));
    assert!(approx_eq(second.x, 404.0));
    assert!(approx_eq(second.width, 396.0));
    assert!(approx_eq(second.right(), 800.0));

    // Drag divider far left -> clamped to min_first (200).
    let clamped_left = spec
        .drag_to(bounds, Point::new(40.0, 250.0))
        .expect("drag left");
    assert!(clamped_left > 0.2 && clamped_left < 0.3);
    let (f_l, d_l, s_l) = solve_split_rects(&spec, bounds).expect("clamped left");
    assert!(approx_eq(f_l.width, 200.0));
    assert!(approx_eq(d_l.x, 200.0));
    assert!(approx_eq(s_l.width, 592.0));

    // Drag divider far right -> clamped so second >= min_second (250).
    spec.drag_to(bounds, Point::new(780.0, 250.0))
        .expect("drag right");
    let (f_r, _d_r, s_r) = solve_split_rects(&spec, bounds).expect("clamped right");
    assert!(approx_eq(s_r.width, 250.0));
    assert!(approx_eq(f_r.width, 542.0));

    // Emitted LayoutNode passes probe with zero findings.
    let split_out = solve_split(
        WidgetId::from_raw(600),
        "WorkspaceSplit",
        &spec,
        bounds,
        WidgetId::from_raw(601),
        WidgetId::from_raw(602),
        WidgetId::from_raw(603),
    )
    .expect("valid split node");
    let findings = audit_tree(&split_out.node, bounds, false);
    assert!(findings.is_empty(), "split findings: {findings:#?}");

    // Vertical split with tight bounds scales minimums proportionally without overlap.
    let tight_bounds = Rect::new(0.0, 0.0, 400.0, 108.0);
    let vert = SplitSpec {
        axis: Axis::Vertical,
        ratio: 0.5,
        divider_thickness: 8.0,
        min_first: 200.0,
        min_second: 200.0,
    };
    let (vf, vd, vs) = solve_split_rects(&vert, tight_bounds).expect("tight vertical split");
    assert!(approx_eq(vf.height, 50.0));
    assert!(approx_eq(vd.height, 8.0));
    assert!(approx_eq(vs.height, 50.0));
    assert!(!vf.overlaps(&vd, 0.1));
    assert!(!vd.overlaps(&vs, 0.1));

    // Non-finite ratio fails cleanly.
    let bad = SplitSpec {
        axis: Axis::Horizontal,
        ratio: f32::NAN,
        divider_thickness: 8.0,
        min_first: 100.0,
        min_second: 100.0,
    };
    assert!(matches!(
        solve_split_rects(&bad, bounds),
        Err(LayoutError::NonFiniteGeometry(_))
    ));
}

#[test]
fn scroll_oversized_target_coordinate_roundtrip_and_thumb_drag() {
    let viewport = Rect::new(30.0, 50.0, 200.0, 150.0);
    let mut state = ScrollState::new(Size::new(800.0, 900.0), viewport.size());

    // Target taller than viewport aligns its top with margin instead of hiding its start.
    let tall_target = Rect::new(10.0, 400.0, 100.0, 300.0);
    assert!(state.scroll_to_rect(tall_target, 10.0));
    assert!(approx_eq(state.offset_y, 390.0));

    // content_to_viewport and viewport_to_content are exact inverses.
    let origin = Point::new(viewport.x, viewport.y);
    let local = Rect::new(120.0, 450.0, 80.0, 32.0);
    let screen = state.content_to_viewport(origin, local);
    let back = state.viewport_to_content(origin, Point::new(screen.x, screen.y));
    assert!(approx_eq(back.x, local.x));
    assert!(approx_eq(back.y, local.y));

    // Dragging the vertical scrollbar thumb updates offset_y and clamps cleanly.
    state.set_offset(0.0, 0.0);
    let bar = state
        .vertical_scrollbar(viewport, ScrollbarSpec::default(), false)
        .expect("vbar");
    let full_travel = bar.track.height - bar.thumb.height;
    state.drag_vertical_thumb(bar.track, bar.thumb.height, full_travel * 0.5);
    assert!(approx_eq(state.offset_y, state.max_offset_y() * 0.5));
    state.drag_vertical_thumb(bar.track, bar.thumb.height, full_travel * 10.0);
    assert!(approx_eq(state.offset_y, state.max_offset_y()));
}

#[test]
fn split_drag_by_and_degenerate_zero_bounds() {
    let bounds = Rect::new(0.0, 0.0, 608.0, 400.0);
    let mut spec = SplitSpec::horizontal(0.5)
        .with_divider_thickness(8.0)
        .with_min_sizes(150.0, 150.0);

    let r1 = spec.drag_by(bounds, 60.0).expect("drag_by right");
    assert!(approx_eq(r1, 360.0 / 600.0));

    let r2 = spec.drag_by(bounds, -500.0).expect("drag_by clamp left");
    assert!(approx_eq(r2, 150.0 / 600.0));

    // Degenerate zero-sized bounds must not panic or produce NaN.
    let (f, d, s) = solve_split_rects(&spec, Rect::ZERO).expect("zero split");
    assert!(f.width.is_finite() && d.width.is_finite() && s.width.is_finite());
}

#[test]
fn nested_widgets_scroll_and_translate_pointer() {
    use rusty_gui::{widgets::scrollable::Scrollable, *};
    for t in [Theme::default_dark(), Theme::default_light()] {
        for compact in [false, true] {
            let inner =
                Scrollable::new(Button::new("Hit")).with_content_size(Size::new(240., 360.));
            let mut outer = Scrollable::new(inner)
                .with_content_size(Size::new(480., 300.))
                .with_axes(ScrollAxes::BOTH);
            let c = &UiContext {
                theme: &t,
                compact,
                focused: Some(outer.id()),
                scale_factor: 2.,
                focus_visible: true,
            };
            let v = Rect::new(8., 8., 240., 180.);
            assert!(audit_tree(&outer.layout(v, c), v, compact).is_empty());
            let pos = Point::new(40., 40.);
            outer.handle_event(
                &Event::Scroll {
                    pos,
                    delta_x: 30.,
                    delta_y: 90.,
                    modifiers: Modifiers::default(),
                },
                c,
            );
            assert_eq!(outer.child.state().offset_y, 60.);
            assert_eq!((outer.state().offset_x, outer.state().offset_y), (30., 30.));
            let n = outer.layout(v, c);
            assert_eq!(n.children[0].children[0].bounds.y, -82.);
            let mut p = Pixmap::new(280, 220, 1.);
            outer.paint(&mut p.canvas(), c);
            assert_eq!(p.pixel(1, 1), Color::TRANSPARENT);
            outer.handle_event(
                &Event::PointerDown {
                    pos,
                    button: MouseButton::Left,
                    modifiers: Modifiers::default(),
                },
                c,
            );
            outer.handle_event(
                &Event::PointerUp {
                    pos,
                    button: MouseButton::Left,
                    modifiers: Modifiers::default(),
                },
                c,
            );
            assert!(outer.child.child.was_clicked());
            let bar = outer.vertical_scrollbar().unwrap();
            let press = |pos| Event::PointerDown {
                pos,
                button: MouseButton::Left,
                modifiers: Modifiers::default(),
            };
            outer.handle_event(&press(bar.thumb.center()), c);
            outer.handle_event(&Event::PointerMove(Point::new(0., 500.)), c);
            assert_eq!(outer.state().offset_y, 120.);
            outer.handle_event(&Event::FocusLost, c);
            outer.handle_event(&press(Point::new(bar.track.x, bar.track.y)), c);
            assert_eq!(outer.state().offset_y, 120., "it may still be a tap");
            outer.handle_event(&Event::PointerMove(Point::new(bar.track.x, -20.)), c);
            assert_eq!(outer.state().offset_y, 0.);
            outer.handle_event(&Event::FocusLost, c);
            assert!(outer.scroll_to_rect(Rect::new(470., 290., 10., 10.), 0., c));
            assert_eq!(outer.state().offset_x, 240.);
            assert!(
                !outer
                    .handle_event(&press(Point::new(v.right(), v.y)), c)
                    .handled
            );
        }
    }
}

#[test]
fn horizontal_rail_and_keyboard_paging() {
    use rusty_gui::{
        widgets::{rule::Space, scrollable::Scrollable},
        *,
    };
    let mut view = Scrollable::new(Space::fixed(600., 500.)).with_axes(ScrollAxes::BOTH);
    let t = Theme::default_light();
    let c = &UiContext {
        theme: &t,
        compact: false,
        scale_factor: 2.,
        focused: Some(view.id()),
        focus_visible: true,
    };
    let r = Rect::new(20., 20., 240., 180.);
    view.layout(r, c);
    let bar = view.horizontal_scrollbar().unwrap();
    let pos = bar.thumb.center();
    view.handle_event(
        &Event::PointerDown {
            pos,
            button: MouseButton::Left,
            modifiers: Default::default(),
        },
        c,
    );
    view.handle_event(
        &Event::PointerUp {
            pos: Point::new(r.right(), pos.y),
            button: MouseButton::Left,
            modifiers: Default::default(),
        },
        c,
    );
    assert_eq!(view.state().offset_x, 360.);
    for (key, y) in [
        (Key::PageDown, 180.),
        (Key::PageUp, 0.),
        (Key::End, 320.),
        (Key::Home, 0.),
    ] {
        assert!(
            view.handle_event(
                &Event::KeyDown {
                    keypad: false,
                    key,
                    modifiers: Default::default()
                },
                c
            )
            .handled
        );
        assert_eq!(view.state().offset_y, y);
    }
}

/// A page can open with its first field focused. What is typed then goes to that field.
#[test]
fn focused_content_receives_typing_before_any_press() {
    use rusty_gui::{Event, TextBox, platform::headless::HeadlessHost, widgets::Scrollable};
    let theme = Theme::default_light();
    for focused in [false, true] {
        let mut view = Scrollable::new(TextBox::new());
        if focused {
            view.focus_content();
        }
        let mut h = HeadlessHost::new(view, theme.clone(), 240, 80, 1., false);
        h.layout();
        h.focused = Some(rusty_gui::Widget::id(&h.widget));
        h.layout();
        let typed = h.dispatch(&Event::TextInput("Mira".into())).handled;
        assert_eq!(typed, focused);
    }
}

#[test]
fn a_page_goes_on_scrolling_where_what_lies_in_it_ends() {
    use rusty_gui::{
        CodeEditor, Column, CommitGraph, Constraints, DiffView, DragItem, DragList, Event,
        Modifiers, Scrollable, Text, UiContext, Widget,
        diff::{DiffModel, DiffOptions},
        graph::Commit,
        layout_engine::Sizing,
        syntax::Lang,
    };
    let lines = |n: usize| (0..n).map(|i| format!("line {i}\n")).collect::<String>();
    let commit = |i: usize| Commit::new(format!("{i:040x}"), &[], format!("change {i}"));
    let item = |i: usize| DragItem::new(i.to_string(), format!("Item {i}"));
    let model = |n| DiffModel::from_texts(&lines(n), &lines(n + 1), DiffOptions::default());
    // Each one with little and with more than fits in its box.
    let boxes: Vec<(&str, Box<dyn Widget>)> = vec![
        (
            "short code",
            Box::new(CodeEditor::new(lines(2), Lang::Rust)),
        ),
        (
            "long code",
            Box::new(CodeEditor::new(lines(90), Lang::Rust)),
        ),
        ("short diff", Box::new(DiffView::new(model(2)))),
        ("long diff", Box::new(DiffView::new(model(90)))),
        (
            "few commits",
            Box::new(CommitGraph::new((0..2).map(commit).collect())),
        ),
        (
            "many commits",
            Box::new(CommitGraph::new((0..90).map(commit).collect())),
        ),
        ("short order", Box::new(DragList::new((0..2).map(item)))),
        ("long order", Box::new(DragList::new((0..40).map(item)))),
    ];
    let theme = Theme::default_dark();
    let ctx = UiContext {
        theme: &theme,
        focused: None,
        scale_factor: 1.,
        compact: false,
        focus_visible: false,
    };
    for (name, inside) in boxes {
        let after = Text::new(lines(80));
        let tall = after
            .measure(Constraints::loose(Size::new(400., f32::INFINITY)), &ctx)
            .height;
        let mut page = Scrollable::new(
            Column::new()
                .push_sized(inside, Sizing::fixed(400., 300.))
                .push_sized(after, Sizing::fixed(400., tall)),
        );
        page.layout(Rect::new(0., 0., 420., 320.), &ctx);
        for _ in 0..100 {
            page.handle_event(
                &Event::Scroll {
                    pos: Point::new(200., 150.),
                    delta_x: 0.,
                    delta_y: 60.,
                    modifiers: Modifiers::default(),
                },
                &ctx,
            );
            page.layout(Rect::new(0., 0., 420., 320.), &ctx);
        }
        assert!(page.state().offset_y > 100., "{name} holds the page");
    }
}

#[test]
fn tab_reveals_the_whole_button_above_the_home_indicator() {
    use rusty_gui::{platform::portable::PortableHost, *};
    let buttons = (0..10).fold(Column::new(), |page, i| {
        page.push(Button::new(format!("Button {i}")))
    });
    let mut app = PortableHost::new(Scrollable::new(buttons), Theme::default_dark()).edge_to_edge();
    app.resize(390., 360., 2., true);
    app.insets(
        Insets {
            bottom: 34.,
            ..Insets::ZERO
        },
        0.,
    );
    app.host.focused = Some(app.host.widget.id());
    app.frame();
    for i in 0..10 {
        app.host.dispatch(&Event::KeyDown {
            key: Key::Tab,
            modifiers: Modifiers::default(),
            keypad: false,
        });
        let layout = app.host.layout();
        let button = &layout.children[0].children[i];
        assert!(button.bounds.bottom() <= 326., "{i}: {:?}", button.bounds);
    }
}
