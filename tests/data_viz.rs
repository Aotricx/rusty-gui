//! Pixel, input and layout coverage for telemetry and agent activity.
use rusty_gui::{
    widgets::{activity::*, data_viz::*},
    *,
};

fn context(t: &Theme) -> UiContext<'_> {
    UiContext {
        theme: t,
        compact: false,
        scale_factor: 2.,
        focused: None,
        focus_visible: true,
    }
}
fn key(key: Key) -> Event {
    Event::KeyDown {
        keypad: false,
        key,
        modifiers: Modifiers::default(),
    }
}
fn press(pos: Point) -> Event {
    Event::PointerDown {
        pos,
        button: MouseButton::Left,
        modifiers: Modifiers::default(),
    }
}
fn release(pos: Point) -> Event {
    Event::PointerUp {
        pos,
        button: MouseButton::Left,
        modifiers: Modifiers::default(),
    }
}
fn draw(w: &mut dyn Widget, ctx: &UiContext<'_>, width: u32, height: u32) -> Pixmap {
    let mut pix = Pixmap::new(width, height, 2.);
    w.layout(Rect::new(0., 0., width as f32, height as f32), ctx);
    let mut c = pix.canvas();
    c.clear(ctx.theme.palette.surface);
    w.paint(&mut c, ctx);
    pix
}
fn contains(p: &Pixmap, color: Color) -> bool {
    p.data
        .chunks_exact(4)
        .any(|v| v == [color.r, color.g, color.b, color.a])
}
fn readings() -> Vec<Option<f32>> {
    vec![Some(1.), Some(3.), None, Some(2.), Some(5.)]
}
fn tile() -> StatTile {
    StatTile::new("Throughput", "842 / min")
        .with_delta(3.8)
        .with_caption("Last hour")
        .with_sparkline(Sparkline::new(readings()).with_goal(4.))
}
fn grid() -> Heatmap {
    Heatmap::new(vec![
        vec![None, Some(0.), Some(0.25)],
        vec![Some(0.5), Some(0.75), Some(1.)],
    ])
}
fn strip() -> UptimeStrip {
    use UptimeStatus::*;
    UptimeStrip::new(vec![Up, Degraded, Down, None])
}
fn timeline() -> Timeline {
    Timeline::new(vec![
        TimelineEvent::new("Build", ActivityState::Done),
        TimelineEvent::new("Tests", ActivityState::Working),
    ])
    .with_now(1)
}
fn rail() -> ActivityRail {
    let mut steps: Vec<_> = (0..4)
        .map(|i| ActivityStep {
            id: i,
            verb: "Read".into(),
            object: format!("file-{i}"),
            state: ActivityState::Done,
            elapsed: "1s".into(),
            detail: Some(format!("Line {i}")),
            fold_key: Some("files".into()),
        })
        .collect();
    steps.push(
        ActivityStep::new(4, "Run", "tests", ActivityState::Working).with_detail("Checking output"),
    );
    ActivityRail::new(steps).with_footer("00:12", 2400, "$0.03")
}
fn card() -> AgentCard {
    AgentCard::new("Builder", ActivityState::Working)
        .with_progress(62)
        .with_activity("Running tests")
        .with_elapsed("00:12")
}
const STATES: [ActivityState; 6] = [
    ActivityState::Idle,
    ActivityState::Queued,
    ActivityState::Working,
    ActivityState::NeedsInput,
    ActivityState::Done,
    ActivityState::Failed,
];

#[test]
fn meter_tracks_segments_parts_and_marker() {
    let t = Theme::default_dark();
    let ctx = context(&t);
    let p = &t.palette;
    let a = draw(&mut Meter::new(0.5), &ctx, 120, 24);
    assert_eq!(a.pixel(30, 24), load_tone(0.5, 0.75, 0.9, &t));
    assert_ne!(a.pixel(30, 24), a.pixel(180, 24));
    let b = draw(&mut Meter::new(1.).with_segments(4), &ctx, 120, 24);
    assert_ne!(b.pixel(60, 24), b.pixel(30, 24));
    let d = draw(
        &mut Meter::new(0.)
            .with_parts(vec![
                MeterPart {
                    fraction: 0.25,
                    color: p.success,
                },
                MeterPart {
                    fraction: 0.5,
                    color: p.danger,
                },
            ])
            .with_marker(0.5),
        &ctx,
        120,
        24,
    );
    assert_eq!(d.pixel(30, 24), p.success);
    assert_eq!(d.pixel(100, 24), p.danger);
    assert_eq!(d.pixel(120, 24), p.text);
    assert_eq!(d.pixel(123, 24), p.surface);
}
#[test]
fn meter_parts_leave_clear_gaps_at_share_boundaries() {
    for t in [Theme::default_dark(), Theme::default_light()] {
        for compact in [false, true] {
            let ctx = UiContext {
                compact,
                ..context(&t)
            };
            let p = &t.palette;
            let mut meter = Meter::new(1.).with_parts(
                [(0.4, p.success), (0.28, p.warning), (0.16, p.info)]
                    .map(|(fraction, color)| MeterPart { fraction, color })
                    .to_vec(),
            );
            let bounds = Rect::new(0., 0., 200., 24.);
            let findings = audit_tree(&meter.layout(bounds, &ctx), bounds, compact);
            assert!(findings.is_empty(), "{findings:#?}");
            let pix = draw(&mut meter, &ctx, 200, 24);
            let half_gap = (t.spacing.s1 * ctx.scale_factor * 0.5) as u32;
            for (x, left, right) in [
                (160, p.success, p.warning),
                (272, p.warning, p.info),
                (336, p.info, p.border_subtle),
            ] {
                for col in x - half_gap..x + half_gap {
                    assert_eq!(pix.pixel(col, 24), p.surface);
                }
                assert_eq!(pix.pixel(x - half_gap - 2, 24), left);
                assert_eq!(pix.pixel(x + half_gap + 1, 24), right);
            }
        }
    }
}
#[test]
fn meter_keeps_small_shares_and_does_not_double_existing_slot_gaps() {
    let t = Theme::default_dark();
    let ctx = context(&t);
    let p = &t.palette;
    let mut meter = Meter::new(0.).with_parts(
        [(0.48, p.success), (0.04, p.warning), (0.6, p.info)]
            .map(|(fraction, color)| MeterPart { fraction, color })
            .to_vec(),
    );
    let pix = draw(&mut meter, &ctx, 100, 24);
    assert_eq!(pix.pixel(100, 24), p.warning);
    assert!(!contains(&pix, p.border_subtle));

    let mut slots = Meter::new(0.).with_segments(2).with_parts(vec![MeterPart {
        fraction: 0.5,
        color: p.success,
    }]);
    let pix = draw(&mut slots, &ctx, 100, 24);
    assert_eq!(pix.pixel(97, 24), p.success);
    assert_eq!(pix.pixel(100, 24), p.surface);
    assert_eq!(pix.pixel(102, 24), p.border_subtle);
}
#[test]
fn bars_cross_both_thresholds() {
    let t = Theme::default_light();
    let ctx = context(&t);
    let p = &t.palette;
    let a = draw(
        &mut Bars::new(vec![0.3, 0.6, 0.8]).with_thresholds(0.6, 0.8),
        &ctx,
        120,
        48,
    );
    assert_eq!(a.pixel(40, 86), load_tone(0.3, 0.6, 0.8, &t));
    assert_eq!(a.pixel(120, 86), p.warning);
    assert_eq!(a.pixel(200, 86), p.danger);
    assert_ne!(a.pixel(40, 40), a.pixel(200, 40));
}
#[test]
fn gaps_goal_and_nearest_valid_scrub() {
    let t = Theme::default_light();
    let mut ctx = context(&t);
    let mut s = Sparkline::new(readings());
    let a = draw(&mut s, &ctx, 160, 64);
    assert!((0..128).all(|y| a.pixel(160, y) == t.palette.surface));
    s = s.with_goal(4.);
    let b = draw(&mut s, &ctx, 160, 64);
    assert_ne!(a.data, b.data);
    s.handle_event(&Event::PointerMove(Point::new(83., 20.)), &ctx);
    assert_eq!(s.hovered_index(), Some(3));
    assert_ne!(b.data, draw(&mut s, &ctx, 160, 64).data);
    s.handle_event(&Event::PointerMove(Point::new(-1., 20.)), &ctx);
    assert_eq!(s.hovered_index(), None);
    ctx.focused = Some(s.id());
    for (k, i) in [
        (Key::Home, 0),
        (Key::ArrowRight, 1),
        (Key::ArrowRight, 3),
        (Key::End, 4),
        (Key::ArrowLeft, 3),
    ] {
        s.handle_event(&key(k), &ctx);
        assert_eq!(s.hovered_index(), Some(i));
    }
}
#[test]
fn tile_reads_the_plot() {
    let t = Theme::default_dark();
    let ctx = context(&t);
    let mut a = tile();
    let before = draw(&mut a, &ctx, 256, 160);
    let node = a.layout(Rect::new(0., 0., 256., 160.), &ctx);
    let r = node.children.last().map(|n| n.bounds).unwrap_or_default();
    assert!(!r.is_empty());
    a.handle_event(
        &Event::PointerMove(Point::new(r.right() - 1., r.center().y)),
        &ctx,
    );
    assert_eq!(a.scrub_value(), Some(5.));
    assert_ne!(before.data, draw(&mut a, &ctx, 256, 160).data);
}
#[test]
fn gauges_show_partial_full_and_inner_arcs() {
    let t = Theme::default_dark();
    let ctx = context(&t);
    let empty = draw(&mut RingGauge::new(0.), &ctx, 112, 112);
    let half = draw(&mut RingGauge::new(0.5), &ctx, 112, 112);
    let full = draw(&mut RingGauge::new(1.), &ctx, 112, 112);
    assert_eq!(empty.pixel(8, 112), half.pixel(8, 112));
    assert_ne!(empty.pixel(215, 112), half.pixel(215, 112));
    assert_ne!(empty.pixel(8, 112), full.pixel(8, 112));
    let dual = draw(
        &mut DualRing::new(0.5, 0.75).with_readout("42"),
        &ctx,
        112,
        112,
    );
    assert_ne!(half.data, dual.data);
    assert!(contains(&dual, t.palette.text));
}
#[test]
fn quartiles_and_grid_navigation() {
    let t = Theme::default_dark();
    let mut ctx = context(&t);
    let mut g = grid();
    ctx.focused = Some(g.id());
    let n = g.layout(Rect::new(0., 0., 60., 60.), &ctx);
    assert_eq!(
        (0..3).map(|i| g.level(0, i)).collect::<Vec<_>>(),
        [None, Some(1), Some(2)]
    );
    assert_eq!(g.level(1, 0), Some(3));
    assert_eq!(g.level(1, 2), Some(4));
    for (k, pos) in [
        (Key::Home, (0, 0)),
        (Key::ArrowRight, (0, 1)),
        (Key::ArrowDown, (1, 1)),
        (Key::ArrowLeft, (1, 0)),
        (Key::End, (1, 2)),
        (Key::ArrowUp, (0, 2)),
    ] {
        g.handle_event(&key(k), &ctx);
        assert_eq!(g.active_cell(), Some(pos));
    }
    g.handle_event(&Event::PointerMove(n.bounds.center()), &ctx);
    assert!(g.active_cell().is_some());
}
#[test]
fn uptime_has_redundant_height_and_tone() {
    let t = Theme::default_dark();
    let a = draw(&mut strip(), &context(&t), 120, 48);
    let heights: Vec<_> = [30, 90, 150, 210]
        .map(|x| {
            (0..96)
                .filter(|y| a.pixel(x, *y) != t.palette.surface)
                .count()
        })
        .to_vec();
    assert!(heights.windows(2).all(|v| v[0] > v[1]), "{heights:?}");
    for color in [t.palette.success, t.palette.warning, t.palette.danger] {
        assert!(contains(&a, color));
    }
}
#[test]
fn now_line_and_reduced_motion() {
    let mut t = Theme::default_dark();
    let mut s = SkeletonText::new(3);
    let a = draw(&mut s, &context(&t), 160, 64);
    let tick = Event::Tick { dt_ms: 120. };
    assert!(s.handle_event(&tick, &context(&t)).needs_repaint);
    assert_ne!(a.data, draw(&mut s, &context(&t), 160, 64).data);
    assert!(contains(
        &draw(&mut timeline(), &context(&t), 192, 96),
        t.palette.accent_ink
    ));
    t.motion.reduced = true;
    for w in [
        &mut s as &mut dyn Widget,
        &mut Skeleton::new(),
        &mut ProgressRing::new(None),
    ] {
        let b = draw(w, &context(&t), 160, 64);
        assert!(!w.handle_event(&tick, &context(&t)).needs_repaint);
        assert_eq!(b.data, draw(w, &context(&t), 160, 64).data);
    }
}
#[test]
fn state_shapes_survive_removing_color() {
    let t = Theme::default_dark();
    let ctx = context(&t);
    let mut masks = std::collections::HashSet::new();
    for state in STATES {
        let a = draw(&mut StatusDot::new(state), &ctx, 24, 24);
        let mask: Vec<_> = (0..48)
            .flat_map(|y| (0..48).map(move |x| (x, y)))
            .map(|(x, y)| a.pixel(x, y) != t.palette.surface)
            .collect();
        assert!(masks.insert(mask));
        assert!(contains(
            &draw(&mut StatusPill::new(state), &ctx, 140, 32),
            t.palette.text
        ));
    }
}
#[test]
fn rotating_arc_and_determinate_progress() {
    let t = Theme::default_dark();
    let ctx = context(&t);
    let mut p = ProgressRing::new(None);
    let a = draw(&mut p, &ctx, 48, 48);
    p.handle_event(&Event::Tick { dt_ms: 120. }, &ctx);
    assert_ne!(a.data, draw(&mut p, &ctx, 48, 48).data);
    assert_ne!(
        draw(&mut ProgressRing::new(Some(0)), &ctx, 48, 48).data,
        draw(&mut ProgressRing::new(Some(100)), &ctx, 48, 48).data
    );
}
#[test]
fn folded_steps_details_and_stop() {
    let t = Theme::default_dark();
    let mut ctx = context(&t);
    let mut r = rail();
    ctx.focused = Some(r.id());
    let n = r.layout(Rect::new(0., 0., 320., 320.), &ctx);
    assert_eq!(r.row_count(), 2);
    assert_eq!(r.row_label(0).as_deref(), Some("Read 4 files"));
    r.handle_event(&key(Key::Enter), &ctx);
    assert!(r.is_expanded(0));
    r.handle_event(&key(Key::Character(' ')), &ctx);
    assert!(!r.is_expanded(0));
    for (k, i) in [
        (Key::ArrowDown, 1),
        (Key::ArrowUp, 0),
        (Key::End, 1),
        (Key::Home, 0),
    ] {
        r.handle_event(&key(k), &ctx);
        assert_eq!(r.selected_row(), Some(i));
    }
    let first = n.children[0].bounds.center();
    assert!(r.handle_event(&press(first), &ctx).request_focus);
    r.handle_event(&release(first), &ctx);
    assert!(r.is_expanded(0));
    let stop = r.stop_bounds().unwrap_or_default().center();
    r.handle_event(&press(stop), &ctx);
    r.handle_event(&release(first), &ctx);
    assert!(!r.take_stop_requested());
    r.handle_event(&press(stop), &ctx);
    r.handle_event(&release(stop), &ctx);
    assert!(r.take_stop_requested());
    assert!(!r.take_stop_requested());
}
#[test]
fn only_adjacent_completed_groups_fold() {
    let mut steps = Vec::new();
    for (id, state) in [
        ActivityState::Done,
        ActivityState::Working,
        ActivityState::Done,
        ActivityState::Done,
    ]
    .into_iter()
    .enumerate()
    {
        steps.push(ActivityStep::new(id as u64, "Read", "x", state).with_fold_key("files"));
    }
    let mut r = ActivityRail::new(steps);
    assert_eq!(r.row_count(), 3);
    let t = Theme::default_light();
    let mut ctx = context(&t);
    ctx.focused = Some(r.id());
    r.layout(Rect::new(0., 0., 300., 240.), &ctx);
    r.handle_event(&key(Key::End), &ctx);
    r.handle_event(&key(Key::ArrowDown), &ctx);
    r.handle_event(&key(Key::Enter), &ctx);
    assert!(r.take_stop_requested());
}
#[test]
fn open_card_press_and_cancel() {
    let t = Theme::default_light();
    let mut ctx = context(&t);
    let mut a = card();
    ctx.focused = Some(a.id());
    let p = Point::new(24., 24.);
    let idle = draw(&mut a, &ctx, 240, 112);
    a.handle_event(&Event::PointerMove(p), &ctx);
    assert!(a.is_hovered());
    a.handle_event(&press(p), &ctx);
    assert!(a.is_pressed());
    assert_ne!(idle.data, draw(&mut a, &ctx, 240, 112).data);
    a.handle_event(&release(p), &ctx);
    assert!(a.take_open_requested());
    a.handle_event(&key(Key::Enter), &ctx);
    assert!(a.take_open_requested());
    a.set_disabled(true);
    a.handle_event(&press(p), &ctx);
    a.handle_event(&release(p), &ctx);
    assert!(!a.take_open_requested());
}

fn gallery(t: &Theme, compact: bool) -> Pixmap {
    let mut ctx = context(t);
    ctx.compact = compact;
    let width = if compact { 280. } else { 336. };
    let mut widgets: Vec<Box<dyn Widget>> = vec![
        Box::new(
            Meter::new(0.63)
                .with_segments(16)
                .with_marker(0.8)
                .with_label("Memory")
                .with_value("63%"),
        ),
        Box::new(Bars::new(vec![
            0.2, 0.45, 0.82, 0.62, 0.42, 0.95, 0.52, 0.44,
        ])),
        Box::new(Sparkline::new(readings()).with_goal(4.)),
        Box::new(tile()),
        Box::new(RingGauge::new(0.68)),
        Box::new(DualRing::new(0.8, 0.54).with_readout("54%")),
        Box::new(grid()),
        Box::new(strip()),
        Box::new(timeline()),
        Box::new(Skeleton::new()),
        Box::new(SkeletonText::new(3)),
        Box::new(StatusDot::new(ActivityState::Working)),
        Box::new(StatusPill::new(ActivityState::NeedsInput)),
        Box::new(ProgressRing::new(Some(65))),
        Box::new(rail()),
        Box::new(card()),
    ];
    widgets.extend(STATES.map(|s| Box::new(StatusPill::new(s)) as Box<dyn Widget>));
    let viewport = Rect::new(0., 0., 2. * width + 48., 920.);
    let mut pix = Pixmap::new(viewport.width as u32, viewport.height as u32, 2.);
    let mut canvas = pix.canvas();
    canvas.clear(t.palette.surface);
    let mut root = LayoutNode::new(WidgetId::next(), "Gallery", WidgetRole::Container, viewport);
    let mut x = 16.;
    let mut y = 16.;
    for (i, w) in widgets.iter_mut().enumerate() {
        if i == 9 {
            x += width + 16.;
            y = 16.;
        }
        ctx.focused = Some(w.id());
        if i == 14 && compact {
            w.handle_event(&key(Key::Enter), &ctx);
        }
        w.handle_event(&Event::Tick { dt_ms: 480. }, &ctx);
        let size = w.measure(Constraints::loose(Size::new(width, 320.)), &ctx);
        let r = Rect::from_origin_size(Point::new(x, y), size);
        root.children.push(w.layout(r, &ctx));
        let hover = if i == 3 {
            Point::new(r.right() - t.spacing.s6, r.bottom() - t.spacing.s6)
        } else {
            r.center()
        };
        w.handle_event(&Event::PointerMove(hover), &ctx);
        w.paint(&mut canvas, &ctx);
        y += size.height + 16.;
    }
    let findings = audit_tree(&root, viewport, compact);
    assert!(findings.is_empty(), "{findings:#?}");
    pix
}
#[test]
fn audited_gallery() {
    for t in [Theme::default_dark(), Theme::default_light()] {
        for compact in [false, true] {
            gallery(&t, compact);
        }
    }
}
#[test]
#[ignore = "manual 2x visual inspection"]
fn render_gallery() -> std::io::Result<()> {
    std::fs::create_dir_all(".private/evidence")?;
    for (name, t) in [
        ("dark", Theme::default_dark()),
        ("light", Theme::default_light()),
    ] {
        for compact in [false, true] {
            png::write_png(
                format!(".private/evidence/viz-{name}-{compact}.png"),
                &gallery(&t, compact),
            )?;
        }
    }
    Ok(())
}

#[test]
fn heatmap_reveals_edges_and_resets_offset_after_resize() {
    let t = Theme::default_dark();
    let mut ctx = context(&t);
    let mut g = Heatmap::new(vec![vec![Some(1.); 10]; 10]);
    ctx.focused = Some(g.id());
    let small = Rect::new(0., 0., 42., 42.);
    g.layout(small, &ctx);
    g.handle_event(&key(Key::End), &ctx);
    g.handle_event(&Event::PointerMove(Point::new(36., 36.)), &ctx);
    assert_eq!(g.active_cell(), Some((9, 9)));
    g.layout(Rect::new(0., 0., 147., 147.), &ctx);
    g.handle_event(&Event::PointerMove(Point::new(6., 6.)), &ctx);
    assert_eq!(g.active_cell(), Some((0, 0)));
    g.layout(small, &ctx);
    g.handle_event(
        &Event::Scroll {
            modifiers: Modifiers::default(),
            pos: Point::new(6., 6.),
            delta_x: 15.,
            delta_y: 30.,
        },
        &ctx,
    );
    assert_eq!(g.active_cell(), Some((2, 1)));
}

#[test]
fn heatmap_shows_only_whole_columns() {
    let t = Theme::default_dark();
    let ctx = context(&t);
    let mut g = Heatmap::new(vec![vec![Some(1.); 40]; 3]);
    g.layout(Rect::new(0., 0., 257., 42.), &ctx);
    let mut widths = std::collections::BTreeMap::new();
    for x in 0..257 {
        g.handle_event(&Event::PointerMove(Point::new(x as f32, 20.)), &ctx);
        if let Some((_, column)) = g.active_cell() {
            *widths.entry(column).or_insert(0) += 1;
        }
    }
    assert!(widths.values().all(|&w| w >= 12), "{widths:?}");
}

#[test]
fn large_rail_scroll_keeps_footer_and_exposes_collapsed_and_expanded_history() {
    let t = Theme::default_light();
    let mut ctx = context(&t);
    let mut r = ActivityRail::new(
        (0..10000)
            .map(|i| ActivityStep::new(i, "Read", i.to_string(), ActivityState::Done))
            .collect(),
    );
    ctx.focused = Some(r.id());
    let rect = Rect::new(0., 0., 300., 152.);
    let initial = r.layout(rect, &ctx);
    assert!(r.stop_bounds().is_none());
    let wheel = Event::Scroll {
        modifiers: Modifiers::default(),
        pos: Point::new(10., 10.),
        delta_x: 0.,
        delta_y: 36.,
    };
    r.handle_event(&wheel, &ctx);
    let after = r.layout(rect, &ctx);
    assert_eq!(after.children[0].id, initial.children[1].id);
    r.handle_event(&key(Key::End), &ctx);
    assert!(
        r.layout(rect, &ctx)
            .children
            .iter()
            .any(|n| n.label == "Read 9999")
    );
    let mut folded = ActivityRail::new(
        (0..10000)
            .map(|i| {
                ActivityStep::new(i, "Read", i.to_string(), ActivityState::Done)
                    .with_fold_key("files")
            })
            .collect(),
    )
    .with_active(true);
    ctx.focused = Some(folded.id());
    folded.layout(rect, &ctx);
    let stop = folded.stop_bounds();
    folded.handle_event(&key(Key::Enter), &ctx);
    let first = draw(&mut folded, &ctx, 300, 152);
    assert!(folded.handle_event(&key(Key::PageDown), &ctx).handled);
    assert_ne!(first.data, draw(&mut folded, &ctx, 300, 152).data);
    assert_eq!(folded.stop_bounds(), stop);
    folded.handle_event(&key(Key::PageUp), &ctx);
    assert_eq!(first.data, draw(&mut folded, &ctx, 300, 152).data);
}
#[test]
fn shimmer_moves_across_block() {
    let t = Theme::default_dark();
    let ctx = context(&t);
    let mut s = Skeleton::new();
    s.handle_event(&Event::Tick { dt_ms: 480. }, &ctx);
    let a = draw(&mut s, &ctx, 180, 32);
    assert_ne!(a.pixel(80, 32), a.pixel(280, 32));
}

#[test]
fn short_card_preserves_separate_status_and_progress_slots() {
    let t = Theme::default_light();
    let ctx = context(&t);
    let r = Rect::new(0., 0., 240., 84.);
    let mut a = card();
    let node = a.layout(r, &ctx);
    assert!(audit_tree(&node, r, false).is_empty());
}

#[test]
fn lively_loading_arms_ticks_until_stopped_or_reduced() {
    for mut t in [Theme::default_dark(), Theme::default_light()] {
        t.motion.lively = true;
        let mut reduced = t.clone();
        reduced.motion.reduced = true;
        let resize = Event::Resize(Size::new(320., 120.));
        let move_event = Event::PointerMove(Point::new(-1., -1.));
        for compact in [false, true] {
            let ctx = UiContext {
                compact,
                ..context(&t)
            };
            let quiet = UiContext {
                compact,
                ..context(&reduced)
            };
            let mut spinner = ProgressRing::new(None);
            for loading in [
                &mut spinner as &mut dyn Widget,
                &mut SkeletonText::new(3),
                &mut Skeleton::new(),
                &mut AgentCard::new("Import", ActivityState::Working),
            ] {
                let r = Rect::new(0., 0., 320., 120.);
                let node = loading.layout(r, &ctx);
                assert!(probe::audit_tree(&node, r, compact).is_empty());
                assert!(loading.handle_event(&resize, &ctx).request_tick);
                assert!(loading.handle_event(&move_event, &ctx).request_tick);
                let tick = loading.handle_event(&Event::Tick { dt_ms: 16. }, &ctx);
                assert!(tick.needs_repaint && tick.request_tick);
                assert!(
                    !loading
                        .handle_event(&Event::Tick { dt_ms: 0. }, &quiet)
                        .request_tick
                );
                assert!(!loading.handle_event(&Event::FocusLost, &ctx).request_tick);
            }
            spinner.set_progress(Some(60));
            assert!(!spinner.handle_event(&resize, &ctx).request_tick);
            assert!(
                !SkeletonText::new(0)
                    .handle_event(&resize, &ctx)
                    .request_tick
            );
        }
    }
}

#[test]
fn streamed_steps_keep_scroll_selection_expansion_and_ids() {
    let step = |id: u64| {
        ActivityStep::new(id, "Read", format!("file-{id}"), ActivityState::Done).with_detail("Line")
    };
    let mut steps: Vec<_> = (0..20).map(step).collect();
    let mut r = ActivityRail::new(steps.clone()).with_active(true);
    let t = Theme::default_dark();
    let mut ctx = context(&t);
    ctx.focused = Some(r.id());
    let area = Rect::new(0., 0., 300., 240.);
    r.layout(area, &ctx);
    for _ in 0..12 {
        r.handle_event(&key(Key::ArrowDown), &ctx);
    }
    r.handle_event(&key(Key::Enter), &ctx);
    let before = r.layout(area, &ctx);
    steps.push(step(20));
    r.set_steps(steps);
    let after = r.layout(area, &ctx);
    assert_eq!(r.row_count(), 21);
    assert_eq!(r.selected_row(), Some(12));
    assert!(r.is_expanded(12));
    assert_eq!(before.children.len(), after.children.len());
    for (a, b) in before.children.iter().zip(&after.children) {
        if a.label != "Stop" {
            assert_eq!((a.id, a.bounds), (b.id, b.bounds));
        }
    }
}

#[test]
fn heatmap_trackpad_motion_depends_on_distance_instead_of_event_count() {
    let t = Theme::default_dark();
    let ctx = context(&t);
    let mut grid = Heatmap::new(vec![vec![Some(1.); 12]; 12]);
    grid.layout(Rect::new(0., 0., 42., 42.), &ctx);
    let pos = Point::new(6., 6.);
    grid.handle_event(&Event::PointerMove(pos), &ctx);
    let drag = Event::Scroll {
        pos,
        delta_x: 3.,
        delta_y: 6.,
        modifiers: Modifiers::default(),
    };
    for _ in 0..5 {
        assert!(grid.handle_event(&drag, &ctx).handled);
    }
    assert_eq!(grid.active_cell(), Some((2, 1)));
}

#[test]
fn refreshing_a_trend_keeps_the_keyboard_on_the_same_slot_until_it_disappears() {
    let theme = Theme::default_dark();
    let mut ctx = context(&theme);
    let mut plot = Sparkline::new(vec![Some(2.), Some(4.)]);
    ctx.focused = Some(plot.id());
    plot.handle_event(&key(Key::End), &ctx);
    plot.set_values(vec![Some(3.), Some(5.), Some(7.)]);
    assert_eq!(plot.scrub_value(), Some(5.));
    plot.handle_event(&key(Key::ArrowRight), &ctx);
    assert_eq!(plot.scrub_value(), Some(7.));
    plot.set_values(vec![Some(5.), Some(7.), Some(f32::NAN)]);
    assert_eq!(plot.hovered_index(), None);
    plot.handle_event(&key(Key::End), &ctx);
    assert_eq!(plot.scrub_value(), Some(7.));
    plot.set_values(Vec::new());
    assert_eq!(plot.scrub_value(), None);
}
