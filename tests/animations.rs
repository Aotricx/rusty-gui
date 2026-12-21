//! Deterministic motion, clipping, focus, and layout contracts.
use rusty_gui::{
    animation::{AnimationTimeline, Keyframe, Spring, stagger_delay},
    prelude::*,
    widgets::animated::{Collapse, Crossfade, Fade, Slide, SlideDirection},
};

#[test]
fn interpolates_rgba_and_each_geometry_component() {
    let a = Color::rgba(50, 20, 10, 0);
    let b = Color::rgba(200, 90, 30, 255);
    assert_eq!(a.interpolate(b, 0.4), a.mix(b, 0.4));
    let r = Rect::new(-10., 20., 30., 40.);
    let q = Rect::new(6., 8., 4., 20.);
    assert_eq!(r.interpolate(q, 0.5), Rect::new(-2., 14., 17., 30.));
    assert_eq!(r.size().interpolate(q.size(), 0.5), Size::new(17., 30.));
    let radii = CornerRadii {
        top_left: 4.,
        top_right: 8.,
        bottom_left: 12.,
        bottom_right: 16.,
    };
    assert_eq!(
        CornerRadii::ZERO.interpolate(radii, 0.25),
        radii.scale(0.25)
    );
}

#[test]
fn spring_is_analytical_bounded_and_frame_rate_independent() {
    let m = Motion::default();
    for ratio in [0.2, 1., 1.01, 2.] {
        let mut spring = Spring::new(0.).with_damping_ratio(ratio);
        spring.set_target(1., &m);
        let mut split = spring;
        assert!(spring.advance(40., &m));
        for _ in 0..10 {
            split.advance(4., &m);
        }
        assert!((split.value() - spring.value()).abs() < 1e-6);
        assert!((split.velocity() - spring.velocity()).abs() < 1e-5);
        if ratio <= 1. {
            let t = 16. * 40. / m.slow_ms;
            assert!((spring.value() - (1. - (1. + t) * (-t).exp())).abs() < 1e-6);
        }
        let mut last = spring.value();
        for _ in 0..50 {
            spring.advance(4., &m);
            assert!((last..=1.).contains(&spring.value()));
            last = spring.value();
        }
        assert_eq!(
            (spring.value(), spring.velocity(), spring.active()),
            (1., 0., false)
        );
    }
}

#[test]
fn spring_retargets_without_kicking_or_crossing_the_new_goal() {
    let mut m = Motion::default();
    for ratio in [1., 1.7] {
        let mut s = Spring::new(0.).with_damping_ratio(ratio);
        s.set_target(1., &m);
        s.advance(16., &m);
        let state = (s.value(), s.velocity());
        assert!(state.1 > 0.);
        let near = state.0 + 0.001;
        s.set_target(near, &m);
        assert_eq!(state, (s.value(), s.velocity()));
        assert!(!s.advance(8., &m));
        assert_eq!(s.value(), near);
        s.set_target(1., &m);
        s.advance(16., &m);
        let v = s.velocity();
        s.set_target(0., &m);
        assert_eq!(s.velocity(), v);
        for _ in 0..60 {
            s.advance(4., &m);
            assert!((0.0..=1.).contains(&s.value()));
        }
        assert_eq!(s.value(), 0.);
        s.set_target(1., &m);
        m.reduced = true;
        assert!(!s.advance(0., &m));
        assert_eq!((s.value(), s.velocity()), (1., 0.));
        s.set_target(0., &m);
        assert_eq!(s.value(), 0.);
        m.reduced = false;
    }
}

#[test]
fn timeline_handles_segment_easing_stagger_loop_and_instant_completion() {
    let mut m = Motion::default();
    let delay = stagger_delay(2, 10., 60.);
    assert_eq!(delay, 20.);
    assert_eq!(stagger_delay(usize::MAX, 10., 60.), 60.);
    let mut track = AnimationTimeline::new(0., Pace::Fast)
        .with_keyframe(Keyframe::new(1., 0., Easing::EaseOutCubic))
        .with_keyframe(Keyframe::new(0.5, 1., Easing::Linear))
        .with_delay(delay);
    assert_eq!(track.sample(-1.), 0.);
    assert_eq!(track.sample(0.25), 0.5);
    assert_eq!(track.sample(0.75), 0.125);
    assert!(track.advance(delay, &m));
    assert_eq!(track.value(), 0.);
    assert!(track.advance(60., &m));
    assert_eq!(track.value(), 1.);
    assert!(!track.advance(60., &m));
    assert_eq!(track.value(), 0.);
    let mut looping = track.with_loop(true);
    looping.restart(&m);
    assert!(looping.advance(delay + 3. * m.fast_ms + 30., &m));
    assert_eq!(looping.value(), 0.5);
    m.reduced = true;
    assert!(!looping.advance(0., &m));
    assert_eq!(looping.value(), 0.);
    looping.restart(&m);
    assert!(!looping.active());
    assert!(!looping.advance(1., &Motion::default()));
}

fn modes(mut check: impl FnMut(&UiContext)) {
    for theme in [Theme::default_dark(), Theme::default_light()] {
        for compact in [false, true] {
            check(&UiContext {
                theme: &theme,
                focused: None,
                scale_factor: 2.,
                compact,
                focus_visible: false,
            });
        }
    }
}
const AREA: Rect = Rect {
    x: 16.,
    y: 16.,
    width: 180.,
    height: 64.,
};
fn tick(dt_ms: f32) -> Event {
    Event::Tick { dt_ms }
}
fn press(pos: Point) -> Event {
    Event::PointerDown {
        pos,
        button: MouseButton::Left,
        modifiers: Modifiers::default(),
    }
}
fn enter() -> Event {
    Event::KeyDown {
        keypad: false,
        key: Key::Enter,
        modifiers: Modifiers::default(),
    }
}
fn audit(w: &mut dyn Widget, ctx: &UiContext) -> LayoutNode {
    let node = w.layout(AREA, ctx);
    let findings = audit_tree(&node, AREA, ctx.compact);
    assert!(findings.is_empty(), "{findings:?}");
    node
}
fn render(w: &dyn Widget, ctx: &UiContext) -> Pixmap {
    let mut pix = Pixmap::new(220, 100, 2.);
    w.paint(&mut pix.canvas(), ctx);
    pix
}

#[test]
fn fade_reverses_from_current_alpha_and_cancels_hidden_presses() {
    modes(|ctx| {
        let mut fade = Fade::new(Button::new("Open"))
            .with_visible(false)
            .pace(Pace::Fast);
        audit(&mut fade, ctx);
        assert!(!fade.handle_event(&press(AREA.center()), ctx).handled);
        assert!(fade.set_visible(true, ctx).request_tick);
        assert!(fade.handle_event(&tick(60.), ctx).request_tick);
        audit(&mut fade, ctx);
        let p = fade.progress();
        assert!(p > 0. && p < 1.);
        assert!(fade.handle_event(&press(AREA.center()), ctx).request_focus);
        assert!(fade.child.is_pressed());
        fade.set_visible(false, ctx);
        assert_eq!(fade.progress(), p);
        assert!(!fade.child.is_pressed());
        assert!(!fade.handle_event(&press(AREA.center()), ctx).handled);
        assert!(!fade.handle_event(&tick(120.), ctx).request_tick);
        assert!(render(&fade, ctx).data.iter().all(|v| *v == 0));
        assert_eq!(fade.handle_event(&tick(20.), ctx), EventResponse::IGNORED);
    });
}

#[test]
fn slide_uses_token_offsets_and_clips_paint_and_hits() {
    modes(|ctx| {
        for (direction, x, y) in [
            (SlideDirection::Up, 0., 1.),
            (SlideDirection::Down, 0., -1.),
            (SlideDirection::Left, 1., 0.),
            (SlideDirection::Right, -1., 0.),
        ] {
            let mut slide = Slide::new(Button::new("Open"), direction).with_visible(false);
            slide.set_visible(true, ctx);
            assert!(slide.handle_event(&tick(30.), ctx).request_tick);
            let node = audit(&mut slide, ctx);
            let b = node.children[0].bounds;
            let offset = (1. - slide.progress()) * ctx.theme.spacing.s4;
            assert!(offset > 0.);
            assert_eq!((b.x, b.y), (AREA.x + x * offset, AREA.y + y * offset));
            let outside = Point::new(
                AREA.center().x + x * AREA.width * 0.51,
                AREA.center().y + y * AREA.height * 0.52,
            );
            assert!(b.contains_half_open(outside));
            assert!(!slide.handle_event(&press(outside), ctx).handled);
            assert_eq!(
                render(&slide, ctx)
                    .pixel((outside.x * 2.) as u32, (outside.y * 2.) as u32)
                    .a,
                0
            );
            assert!(!slide.handle_event(&tick(150.), ctx).request_tick);
            assert_eq!(audit(&mut slide, ctx).children[0].bounds, AREA);
        }
    });
}

#[test]
fn collapse_reveals_full_size_child_and_only_visible_hits() {
    modes(|ctx| {
        let mut panel = Collapse::new(Button::new("Details")).with_expanded(false);
        let c = Constraints::loose(AREA.size());
        assert_eq!(panel.measure(c, ctx).height, 0.);
        assert_eq!(audit(&mut panel, ctx).bounds.height, 0.);
        assert!(panel.set_expanded(true, ctx).request_tick);
        assert!(panel.handle_event(&tick(45.), ctx).request_tick);
        let h = panel.measure(c, ctx).height;
        assert!(h > 0. && h < ctx.control_height());
        let node = audit(&mut panel, ctx);
        assert_eq!(node.bounds.height, h);
        assert_eq!(node.children[0].bounds.height, ctx.control_height());
        let outside = Point::new(AREA.center().x, AREA.y + h + 1.);
        assert!(!panel.handle_event(&press(outside), ctx).handled);
        assert_eq!(render(&panel, ctx).pixel(200, (outside.y * 2.) as u32).a, 0);
        assert!(!panel.handle_event(&tick(180.), ctx).request_tick);
        assert_eq!(panel.measure(c, ctx).height, ctx.control_height());
    });
}

#[test]
fn crossfade_routes_focus_keys_ime_and_pointer_only_to_active_child() {
    modes(|ctx| {
        let mut view = Crossfade::new(Button::new("First"), TextBox::new().with_label("Notes"));
        let ctx = &UiContext {
            focused: Some(view.id()),
            focus_visible: true,
            ..*ctx
        };
        audit(&mut view, ctx);
        assert!(view.handle_event(&enter(), ctx).handled);
        assert!(view.first.was_clicked());
        let keyboard = render(&view, ctx);
        let pointer = render(
            &view,
            &UiContext {
                focus_visible: false,
                ..*ctx
            },
        );
        assert_ne!(keyboard.pixel(26, 96), pointer.pixel(26, 96));
        assert!(view.toggle(ctx).request_tick);
        assert!(view.handle_event(&tick(90.), ctx).request_tick);
        audit(&mut view, ctx);
        assert!(view.handle_event(&press(AREA.center()), ctx).handled);
        assert!(!view.first.is_pressed());
        assert!(
            view.handle_event(&Event::TextInput("abc".into()), ctx)
                .handled
        );
        assert_eq!(view.second.value(), "abc");
        audit(&mut view, ctx);
        assert!(view.ime_cursor_rect(ctx).is_some());
        view.set_second(false, ctx);
        assert!(view.ime_cursor_rect(ctx).is_none());
        assert!(!view.handle_event(&tick(180.), ctx).request_tick);
        assert_eq!(view.handle_event(&tick(1.), ctx), EventResponse::IGNORED);
    });
}

#[test]
fn reduced_motion_finishes_in_flight_and_idle_wrappers_forward_ime() {
    modes(|ctx| {
        let mut w = Fade::new(Slide::new(
            Collapse::new(TextBox::new().with_label("Notes")),
            SlideDirection::Up,
        ));
        let ctx = &UiContext {
            focused: Some(w.id()),
            ..*ctx
        };
        audit(&mut w, ctx);
        assert!(w.ime_cursor_rect(ctx).is_some());
        assert!(w.set_visible(false, ctx).release_focus);
        assert!(w.ime_cursor_rect(ctx).is_none());
        let mut theme = ctx.theme.clone();
        theme.motion.reduced = true;
        let reduced = &UiContext {
            theme: &theme,
            ..*ctx
        };
        assert!(!w.handle_event(&tick(0.), reduced).request_tick);
        assert_eq!(w.progress(), 0.);
        assert!(!w.child.set_visible(false, reduced).request_tick);
        assert_eq!(w.child.progress(), 0.);
        assert!(!w.child.child.set_expanded(false, reduced).request_tick);
        assert_eq!(w.child.child.progress(), 0.);
        let mut view = Crossfade::new(Button::new("A"), Button::new("B"));
        assert!(!view.toggle(reduced).request_tick);
        assert_eq!(view.progress(), 1.);
        assert_eq!(
            view.handle_event(&tick(1.), reduced),
            EventResponse::IGNORED
        );
    });
}

#[test]
fn constrained_expanded_panel_still_clips_oversized_content() {
    modes(|ctx| {
        let mut panel = Collapse::new(Button::new("Details"));
        let short = Rect {
            height: ctx.control_height() * 0.5,
            ..AREA
        };
        panel.layout(short, ctx);
        let outside = Point::new(short.center().x, short.bottom() + 2.);
        assert!(!panel.handle_event(&press(outside), ctx).handled);
        assert_eq!(render(&panel, ctx).pixel(200, (outside.y * 2.) as u32).a, 0);
    });
}

#[test]
fn frame_rate_independent_reversals_and_idle_lively_controls() {
    let mut t = Theme::default_dark();
    t.motion.lively = true;
    let mut a = Animated::new(0f32, Pace::Normal, Easing::EaseOutCubic);
    a.set_target(1., &t.motion);
    let mut b = a;
    for _ in 0..6 {
        a.advance(1000. / 60., &t.motion);
    }
    for _ in 0..12 {
        b.set_target(1., &t.motion);
        b.advance(1000. / 120., &t.motion);
    }
    assert!((a.value() - b.value()).abs() < 0.00001);
    let before = b.value();
    b.set_target(0., &t.motion);
    assert_eq!(b.value(), before);
    assert!(!b.advance(500., &t.motion));
    assert_eq!(b.value(), 0.);
    let mut h = rusty_gui::platform::headless::HeadlessHost::new(
        Button::new("Join"),
        t,
        240,
        88,
        2.,
        false,
    );
    let target = h.layout().bounds;
    assert!(
        h.dispatch(&Event::PointerMove(target.center()))
            .request_tick
    );
    assert!(h.dispatch(&Event::Tick { dt_ms: 40. }).request_tick);
    assert_eq!(h.layout().bounds, target);
    assert!(h.dispatch(&Event::PointerMove(Point::ZERO)).request_tick);
    assert!(!h.dispatch(&Event::Tick { dt_ms: 240. }).request_tick);
    h.theme.motion.reduced = true;
    assert!(
        !h.dispatch(&Event::PointerMove(target.center()))
            .request_tick
    );
}

#[test]
#[ignore = "Opt-in release measurement of the scalar tween engine, excluding layout and painting"]
fn measure_tween_batch() {
    use std::{hint::black_box, time::Instant};
    let motion = Theme::default_dark().motion;
    let mut batch = [Animated::new(0f32, Pace::Normal, Easing::EaseOutCubic); 1024];
    let frames = 3000;
    let start = Instant::now();
    for frame in 0..frames {
        let target = black_box(if frame / 15 % 2 == 0 { 1. } else { 0. });
        for tween in &mut batch {
            tween.set_target(target, &motion);
            tween.advance(1000. / 120., &motion);
        }
        black_box(&batch);
    }
    eprintln!(
        "Mean elapsed time per 1024 active scalar tweens {:?}",
        start.elapsed() / frames
    );
}
