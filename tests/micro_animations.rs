//! Real 2x paint samples, driven by elapsed time rather than a wall clock.
use rusty_gui::*;

fn context(theme: &Theme) -> UiContext<'_> {
    UiContext {
        theme,
        compact: false,
        focused: None,
        focus_visible: false,
        scale_factor: 2.,
    }
}

fn render(w: &mut dyn Widget, ctx: &UiContext<'_>) -> Pixmap {
    let mut pix = Pixmap::new(240, 112, 2.);
    w.layout(Rect::new(0., 0., 240., 112.), ctx);
    let mut canvas = pix.canvas();
    canvas.clear(ctx.theme.palette.surface);
    w.paint(&mut canvas, ctx);
    pix
}

fn pointer(pos: Point, down: bool) -> Event {
    let button = MouseButton::Left;
    let modifiers = Modifiers::default();
    if down {
        Event::PointerDown {
            pos,
            button,
            modifiers,
        }
    } else {
        Event::PointerUp {
            pos,
            button,
            modifiers,
        }
    }
}
fn click(w: &mut dyn Widget, ctx: &UiContext<'_>, x: f32) -> EventResponse {
    let pos = Point::new(x, 56.);
    assert!(w.handle_event(&pointer(pos, true), ctx).request_focus);
    w.handle_event(&pointer(pos, false), ctx)
}
fn key(w: &mut dyn Widget, ctx: &UiContext<'_>, key: Key) {
    let ctx = UiContext {
        focused: Some(w.id()),
        ..*ctx
    };
    let r = w.handle_event(
        &Event::KeyDown {
            keypad: false,
            key,
            modifiers: Modifiers::default(),
        },
        &ctx,
    );
    assert!(r.handled && !r.request_tick);
}
fn tick(w: &mut dyn Widget, ctx: &UiContext<'_>, dt_ms: f32, active: bool) {
    let r = w.handle_event(&Event::Tick { dt_ms }, ctx);
    assert!(r.needs_repaint);
    assert_eq!(r.request_tick, active);
    if !active {
        idle(w, ctx);
    }
}
fn idle(w: &mut dyn Widget, ctx: &UiContext<'_>) {
    assert_eq!(
        w.handle_event(&Event::Tick { dt_ms: 16. }, ctx),
        EventResponse::IGNORED
    );
}

#[test]
fn switch_glides_and_crossfades_only_for_pointer_or_setter() {
    for reduced in [false, true] {
        let mut t = Theme::default_dark();
        t.motion.reduced = reduced;
        let ctx = context(&t);
        let p = &t.palette;
        let mut w = Switch::new("");
        idle(&mut w, &ctx);
        let initial = render(&mut w, &ctx);
        assert_eq!(initial.pixel(226, 112), p.muted);
        assert_eq!(click(&mut w, &ctx, 120.).request_tick, !reduced);
        assert!(w.is_checked() && w.is_on());
        if !reduced {
            tick(&mut w, &ctx, 60., true);
            let mid = render(&mut w, &ctx);
            let fill = p.surface_sunken.mix(p.accent, 0.5);
            assert_eq!(mid.pixel(218, 112), fill);
            assert_eq!(mid.pixel(262, 112), fill);
            assert_ne!(mid.pixel(240, 112), fill);
            tick(&mut w, &ctx, 60., false);
        }
        let on = render(&mut w, &ctx);
        assert_eq!(on.pixel(218, 112), p.accent);
        assert_eq!(on.pixel(254, 112), p.accent_text);
        key(&mut w, &ctx, Key::Enter);
        assert!(!w.is_on());
        assert_eq!(render(&mut w, &ctx).pixel(226, 112), p.muted);
        w.set_checked(true);
        if !reduced {
            tick(&mut w, &ctx, 120., false);
        }
        assert!(render(&mut w, &ctx).data == on.data);
        if reduced {
            // First event after the context-free setter repaints once without scheduling.
            tick(&mut w, &ctx, 0., false);
        }
        idle(&mut w, &ctx);
    }
}

fn segments() -> SegmentedControl {
    SegmentedControl::new(["A", "B", "C"].map(|s| SegmentOption::new(s, s)).into())
}
fn tabs(variant: TabsVariant) -> Tabs {
    Tabs::new(["A", "B", "C"].map(|s| TabItem::new(s, s)).into()).with_variant(variant)
}

fn slide<W: Widget>(
    mut w: W,
    selected: impl Fn(&W) -> Option<&str>,
    underline: bool,
    reduced: bool,
) {
    let mut t = Theme::default_light();
    t.motion.reduced = reduced;
    let ctx = context(&t);
    let color = if underline {
        t.palette.accent_ink
    } else {
        t.palette.surface_control
    };
    let y = if underline { 222 } else { 40 };
    idle(&mut w, &ctx);
    assert_eq!(render(&mut w, &ctx).pixel(80, y), color);
    assert_eq!(click(&mut w, &ctx, 200.).request_tick, !reduced);
    assert_eq!(selected(&w), Some("C"));
    if !reduced {
        assert!(
            w.handle_event(&Event::PointerMove(Point::new(-1., -1.)), &ctx)
                .request_tick
        );
        tick(&mut w, &ctx, 90., true);
        let mid = render(&mut w, &ctx);
        assert_eq!(mid.pixel(240, y), color);
        assert_ne!(mid.pixel(80, y), color);
        assert_ne!(mid.pixel(400, y), color);
        tick(&mut w, &ctx, 90., false);
    }
    assert_eq!(render(&mut w, &ctx).pixel(400, y), color);
    click(&mut w, &ctx, 40.);
    for (k, x) in [(Key::ArrowRight, 240), (Key::End, 400), (Key::Home, 80)] {
        key(&mut w, &ctx, k);
        assert_eq!(render(&mut w, &ctx).pixel(x, y), color);
        idle(&mut w, &ctx);
    }
}
#[test]
fn segments_and_both_tab_styles_slide_under_fixed_captions() {
    for reduced in [false, true] {
        slide(segments(), SegmentedControl::selected, false, reduced);
        for variant in [TabsVariant::Pill, TabsVariant::Underline] {
            slide(
                tabs(variant),
                Tabs::selected,
                variant == TabsVariant::Underline,
                reduced,
            );
        }
    }
}

#[test]
fn wrapped_tab_indicators_slide_only_within_their_row() {
    for mut t in [Theme::default_light(), Theme::default_dark()] {
        for compact in [false, true] {
            for reduced in [false, true] {
                t.motion.reduced = reduced;
                let ctx = UiContext {
                    compact,
                    ..context(&t)
                };
                let mut w = Tabs::new(["A", "B", "C", "D", "E"].map(|s| TabItem::new(s, s)).into())
                    .with_columns(3);
                let view = Rect::new(0., 0., 240., 112.);
                let tree = w.layout(view, &ctx);
                assert!(probe::audit_tree(&tree, view, compact).is_empty());
                let press = |w: &mut Tabs, index| {
                    let p = w.tab_bounds(index).center();
                    w.handle_event(&pointer(p, true), &ctx);
                    w.handle_event(&pointer(p, false), &ctx).request_tick
                };
                assert_eq!(press(&mut w, 2), !reduced);
                // Interrupt a slide by switching to the shorter last row.
                assert!(!press(&mut w, 3));
                assert_eq!(render(&mut w, &ctx).pixel(120, 222), t.palette.accent_ink);
                assert_eq!(press(&mut w, 4), !reduced);
                if !reduced {
                    tick(&mut w, &ctx, 90., true);
                    let mid = render(&mut w, &ctx);
                    assert_eq!(mid.pixel(240, 222), t.palette.accent_ink);
                    assert_ne!(mid.pixel(430, 222), t.palette.accent_ink);
                    tick(&mut w, &ctx, 90., false);
                }
                assert_eq!(render(&mut w, &ctx).pixel(430, 222), t.palette.accent_ink);
                key(&mut w, &ctx, Key::ArrowLeft);
                assert_eq!(render(&mut w, &ctx).pixel(120, 222), t.palette.accent_ink);
            }
        }
    }
}

#[test]
fn hover_reverses_and_press_is_immediate() {
    let inside = Point::new(120., 56.);
    for mut t in [Theme::default_light(), Theme::default_dark()] {
        for reduced in [false, true] {
            t.motion.reduced = reduced;
            let ctx = context(&t);
            for w in [
                &mut Button::new("Go") as &mut dyn Widget,
                &mut IconButton::new(IconName::Plus, "Add"),
                &mut Chip::new("All"),
            ] {
                let sample = |w: &mut dyn Widget| render(w, &ctx).pixel(32, 112);
                let rest = sample(w);
                idle(w, &ctx);
                let enter = Event::PointerMove(inside);
                let leave = Event::PointerMove(Point::new(-1., -1.));
                assert_eq!(w.handle_event(&enter, &ctx).request_tick, !reduced);
                let mid = if reduced {
                    None
                } else {
                    tick(w, &ctx, 60., true);
                    let mid = sample(w);
                    tick(w, &ctx, 60., false);
                    Some(mid)
                };
                let hover = sample(w);
                assert_ne!(hover, rest);
                if let Some(mid) = mid {
                    assert_eq!(mid, rest.mix(hover, 0.5));
                    assert_ne!(mid, hover);
                }
                assert_eq!(w.handle_event(&leave, &ctx).request_tick, !reduced);
                if !reduced {
                    tick(w, &ctx, 60., true);
                    assert_eq!(Some(sample(w)), mid);
                    tick(w, &ctx, 60., false);
                }
                assert_eq!(sample(w), rest);
                w.handle_event(&enter, &ctx);
                w.handle_event(&pointer(inside, true), &ctx);
                assert_eq!(sample(w), t.palette.press);
            }
        }
    }
}

fn fill<W: Widget>(new: impl Fn(f32) -> W, set: impl Fn(&mut W, f32)) {
    for reduced in [false, true] {
        let mut t = Theme::default_dark();
        t.motion.reduced = reduced;
        let ctx = context(&t);
        let mut w = new(0.);
        idle(&mut w, &ctx);
        let start = render(&mut w, &ctx);
        set(&mut w, 1.);
        if !reduced {
            assert!(render(&mut w, &ctx).data == start.data);
            tick(&mut w, &ctx, 90., true);
            assert!(render(&mut w, &ctx).data == render(&mut new(0.5), &ctx).data);
            set(&mut w, 1.);
            tick(&mut w, &ctx, 90., false);
        }
        assert!(render(&mut w, &ctx).data == render(&mut new(1.), &ctx).data);
        if reduced {
            assert!(
                !w.handle_event(&Event::Tick { dt_ms: 1. }, &ctx)
                    .request_tick
            );
        }
        idle(&mut w, &ctx);
    }
}
#[test]
fn linear_fills_match_settled_reference_frames() {
    fill(
        |f| ProgressBar::new(f * 10., 10.),
        |w, f| {
            w.set_value(f * 10.);
            assert_eq!(w.value(), f * 10.);
        },
    );
    fill(Meter::new, Meter::set_fraction);
}

fn gallery(t: &Theme, compact: bool) -> Pixmap {
    let ctx = UiContext {
        compact,
        ..context(t)
    };
    let mut progress = ProgressBar::new(2., 10.);
    let mut meter = Meter::new(0.2).with_segments(12);
    let mut ring = RingGauge::new(0.2).with_readout("CPU");
    let mut pair = DualRing::new(0.1, 0.8).with_readout("IO");
    progress.set_value(8.);
    meter.set_fraction(0.8);
    ring.set_fraction(0.8);
    pair.set_values(0.6, 0.4);
    let viewport = Rect::new(0., 0., 304., 728.);
    let mut root = LayoutNode::new(
        WidgetId::next(),
        "Controls",
        WidgetRole::Container,
        viewport,
    );
    let mut pix = Pixmap::new(viewport.width as u32, viewport.height as u32, 2.);
    let mut canvas = pix.canvas();
    canvas.clear(t.palette.surface);
    let mut y = 16.;
    let mut show = |w: &mut dyn Widget, select: bool, dt_ms: f32| {
        let size = w.measure(Constraints::loose(Size::new(272., 128.)), &ctx);
        let r = Rect::from_origin_size(Point::new(16., y), size);
        w.layout(r, &ctx);
        let pos = r.center();
        if select {
            w.handle_event(&pointer(pos, true), &ctx);
            w.handle_event(&pointer(pos, false), &ctx);
        } else {
            w.handle_event(&Event::PointerMove(pos), &ctx);
        }
        tick(w, &ctx, dt_ms, true);
        root.children.push(w.layout(r, &ctx));
        w.paint(&mut canvas, &ctx);
        y += size.height + 16.;
    };
    show(&mut Switch::new("Sync"), true, 60.);
    show(&mut segments(), true, 90.);
    show(&mut tabs(TabsVariant::Pill), true, 90.);
    show(&mut tabs(TabsVariant::Underline), true, 90.);
    show(&mut Button::new("Save"), false, 60.);
    show(&mut IconButton::new(IconName::Plus, "Add"), false, 60.);
    show(&mut Chip::new("All"), false, 60.);
    show(&mut progress, false, 90.);
    show(&mut meter, false, 90.);
    show(&mut ring, false, 90.);
    show(&mut pair, false, 90.);
    let findings = audit_tree(&root, viewport, compact);
    assert!(findings.is_empty(), "{findings:#?}");
    pix
}

#[test]
fn geometry_and_contrast_across_modes() {
    for t in [Theme::default_dark(), Theme::default_light()] {
        for compact in [false, true] {
            gallery(&t, compact);
        }
    }
}

#[test]
#[ignore = "manual 2x midpoint inspection"]
fn render_midpoints() -> std::io::Result<()> {
    std::fs::create_dir_all(".private/evidence")?;
    for t in [Theme::default_dark(), Theme::default_light()] {
        for compact in [false, true] {
            png::write_png(
                format!(".private/evidence/motion-{:?}-{compact}.png", t.mode),
                &gallery(&t, compact),
            )?;
        }
    }
    Ok(())
}

#[test]
fn ring_fills_preserve_custom_labels_and_refresh_default_percentages() {
    fill(
        |f| RingGauge::new(f).with_readout("CPU"),
        RingGauge::set_fraction,
    );
    fill(
        |f| DualRing::new(f, 1. - f).with_readout("IO"),
        |w, f| w.set_values(f, 1. - f),
    );
    let t = Theme::default_light();
    let ctx = context(&t);
    let mut ring = RingGauge::new(0.);
    let mut pair = DualRing::new(0., 1.);
    ring.set_fraction(0.75);
    pair.set_values(0.75, 0.25);
    tick(&mut ring, &ctx, 180., false);
    tick(&mut pair, &ctx, 180., false);
    assert!(render(&mut ring, &ctx).data == render(&mut RingGauge::new(0.75), &ctx).data);
    assert!(render(&mut pair, &ctx).data == render(&mut DualRing::new(0.75, 0.25), &ctx).data);
}

#[test]
fn retarget_from_current_sample_and_reduce_in_flight() {
    let mut t = Theme::default_light();
    let ctx = context(&t);
    let mut w = Meter::new(0.);
    w.set_fraction(1.);
    tick(&mut w, &ctx, 90., true);
    w.set_fraction(0.);
    let half = render(&mut Meter::new(0.5), &ctx).data;
    let empty = render(&mut Meter::new(0.), &ctx).data;
    assert!(render(&mut w, &ctx).data == half, "it turns where it is");
    tick(&mut w, &ctx, 90., true);
    let on_its_way = render(&mut w, &ctx).data;
    assert!(on_its_way != half && on_its_way != empty);
    t.motion.reduced = true;
    let ctx = context(&t);
    tick(&mut w, &ctx, 1., false);
    assert!(render(&mut w, &ctx).data == render(&mut Meter::new(0.), &ctx).data);
}

#[test]
fn reduced_motion_applies_even_before_the_next_hover_tick() {
    let mut t = Theme::default_light();
    let ctx = context(&t);
    let mut button = Button::new("Go");
    render(&mut button, &ctx);
    let enter = Event::PointerMove(Point::new(120., 56.));
    button.handle_event(&enter, &ctx);
    tick(&mut button, &ctx, 60., true);
    t.motion.reduced = true;
    let ctx = context(&t);
    assert_eq!(render(&mut button, &ctx).pixel(32, 112), t.palette.hover);
    assert!(!button.handle_event(&enter, &ctx).request_tick);
    idle(&mut button, &ctx);
}

#[test]
fn a_disabled_choice_leaves_the_surface_behind_it_alone() {
    for t in [Theme::default_dark(), Theme::default_light()] {
        let ctx = context(&t);
        let choices: [Box<dyn Widget>; 3] = [
            Box::new(Switch::new("").with_disabled(true)),
            Box::new(Checkbox::new("").with_disabled(true)),
            Box::new(Radio::new("").with_disabled(true)),
        ];
        for mut choice in choices {
            let pix = render(choice.as_mut(), &ctx);
            assert_eq!(pix.pixel(40, 112), t.palette.surface);
        }
    }
}
