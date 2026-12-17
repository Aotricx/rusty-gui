//! Motion bounds, demand scheduling, and geometry tests.
use rusty_gui::{
    animation::{Easing, Pace},
    event::Event,
    geometry::Rect,
    probe::audit_tree,
    theme::Theme,
    widget::{UiContext, Widget},
    widgets::transition::Transition,
};

#[test]
fn curves_are_monotonic_and_bounded() {
    for curve in [Easing::Linear, Easing::EaseOutCubic, Easing::EaseInOutCubic] {
        let mut last = 0.;
        for i in -10..=1010 {
            let y = curve.sample(i as f32 / 1000.);
            assert!((last..=1.).contains(&y));
            last = y;
        }
        assert_eq!(last, 1.);
    }
}
#[test]
fn ticks_stop_at_landing_and_reduced_motion_is_immediate() {
    for mut theme in [Theme::default_light(), Theme::default_dark()] {
        for compact in [false, true] {
            for (pace, ms) in [(Pace::Fast, 120.), (Pace::Normal, 180.), (Pace::Slow, 240.)] {
                theme.motion.reduced = false;
                let ctx = UiContext {
                    theme: &theme,
                    focused: None,
                    scale_factor: 2.,
                    compact,
                    focus_visible: true,
                };
                let mut t = Transition::new(0.).pace(pace);
                let r = Rect::new(0., 0., 200., 48.);
                assert!(audit_tree(&t.layout(r, &ctx), r, compact).is_empty());
                assert!(t.set_target(1., &ctx).request_tick);
                let tick = Event::Tick { dt_ms: ms / 2. };
                assert!(t.handle_event(&tick, &ctx).request_tick);
                assert!(t.progress() > 0. && t.progress() < 1.);
                assert!(!t.handle_event(&tick, &ctx).request_tick);
                assert_eq!(t.progress(), 1.);
                assert!(!t.handle_event(&tick, &ctx).needs_repaint);
                theme.motion.reduced = true;
                let ctx = UiContext {
                    theme: &theme,
                    focused: None,
                    scale_factor: 2.,
                    compact,
                    focus_visible: true,
                };
                assert!(!t.set_target(0., &ctx).request_tick);
                assert_eq!(t.progress(), 0.);
            }
        }
    }
}

#[test]
fn host_drives_declarative_transition_to_idle() -> Result<(), rusty_gui::error::Error> {
    use rusty_gui::{
        core::{RedrawRequest, WindowId},
        runtime::*,
        tree::Element,
    };
    struct Meter(f32);
    impl ReactiveApp for Meter {
        type Message = f32;
        fn new() -> (Self, Task<f32>) {
            (Self(0.), Task::none())
        }
        fn update(&mut self, p: f32) -> Task<f32> {
            self.0 = p;
            Task::none()
        }
    }
    impl Application for Meter {
        fn view(&self, _: WindowId) -> Element<'_, f32> {
            Transition::element(self.0, Pace::Normal)
        }
    }
    let (driver, _) = RuntimeDriver::<Meter>::deterministic();
    let mut h = ApplicationHost::with_driver(WindowId(1), driver);
    h.render(200, 48, 2., false)?;
    h.sender().send(1.);
    assert!(h.dispatch(&Event::FocusGained).request_tick);
    h.render(200, 48, 2., false)?;
    assert_eq!(h.redraw_request(), RedrawRequest::NextFrame);
    h.advance_time(std::time::Duration::from_millis(180));
    h.render(200, 48, 2., false)?;
    assert_eq!(h.redraw_request(), RedrawRequest::None);
    assert_eq!(
        h.tree().state::<Transition>().map(Transition::progress),
        Some(1.)
    );
    Ok(())
}

#[test]
fn changing_pace_mid_flight_preserves_destination_and_sample() {
    let theme = Theme::default_dark();
    let ctx = UiContext {
        theme: &theme,
        focused: None,
        scale_factor: 2.,
        compact: false,
        focus_visible: false,
    };
    let mut bar = Transition::new(0.);
    bar.set_target(1., &ctx);
    bar.handle_event(&Event::Tick { dt_ms: 45. }, &ctx);
    let prior = bar.progress();
    let mut bar = bar.pace(Pace::Fast);
    assert_eq!(bar.progress(), prior);
    assert!(
        bar.handle_event(&Event::Tick { dt_ms: 60. }, &ctx)
            .request_tick
    );
    assert!(
        !bar.handle_event(&Event::Tick { dt_ms: 60. }, &ctx)
            .request_tick
    );
    assert_eq!(bar.progress(), 1.);
}
