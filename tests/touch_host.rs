//! Touch input through `ApplicationHost`: taps click, long presses open menus, pans scroll
//! with calm inertia, pinch/rotate reach widgets, compact layouts get 44px touch targets.
#![allow(clippy::expect_used, clippy::panic)]
use rusty_gui::{
    core::{RedrawRequest, WindowId},
    error::LayoutError,
    event::{Event, MouseButton, TouchPhase},
    geometry::{Constraints, Point, Rect, Size},
    layout::{LayoutNode, WidgetRole},
    paint::Canvas,
    runtime::*,
    theme::Theme,
    tree::*,
    widget::UiContext,
};
use std::{any::TypeId, time::Duration};

struct Target {
    claim_long: bool,
}
impl DeclarativeWidget<&'static str> for Target {
    fn tag(&self) -> TypeId {
        TypeId::of::<Self>()
    }
    fn size(&self) -> Size {
        Size::new(20., 20.)
    }
    fn layout(
        &self,
        t: &mut Tree,
        _: Constraints,
        _: &UiContext,
    ) -> Result<LayoutNode, LayoutError> {
        Ok(LayoutNode::new(
            t.id(),
            "Target",
            WidgetRole::Control,
            Rect::from_origin_size(Point::ZERO, self.size()),
        ))
    }
    fn event(
        &self,
        _: &mut Tree,
        l: &LayoutNode,
        e: &Event,
        _: &UiContext,
        out: &mut dyn MessageSink<&'static str>,
    ) -> EventStatus {
        let inside = |p: &Point| l.bounds.contains_half_open(*p);
        let (msg, captured) = match e {
            Event::PointerUp {
                pos,
                button: MouseButton::Left,
                ..
            } if inside(pos) => ("click", true),
            Event::MultiClick { count: 2, pos, .. } if inside(pos) => ("double", true),
            Event::LongPress { .. } if self.claim_long => ("long", true),
            Event::ContextMenu { .. } => ("menu", true),
            Event::Scroll { .. } => ("scroll", true),
            Event::Magnify { .. } => ("magnify", true),
            Event::Rotate { .. } => ("rotate", true),
            _ => return EventStatus::Ignored,
        };
        out.emit(msg);
        if captured {
            EventStatus::Captured
        } else {
            EventStatus::Ignored
        }
    }
    fn draw(&self, _: &Tree, _: &LayoutNode, _: &mut Canvas, _: &UiContext) {}
}

#[derive(Default)]
struct App {
    log: Vec<&'static str>,
    claim_long: bool,
}
impl ReactiveApp for App {
    type Message = &'static str;
    fn new() -> (Self, Task<&'static str>) {
        (Self::default(), Task::none())
    }
    fn update(&mut self, m: &'static str) -> Task<&'static str> {
        if m == "claim" {
            self.claim_long = true;
        } else {
            self.log.push(m);
        }
        Task::none()
    }
}
impl Application for App {
    fn view(&self, _: WindowId) -> Element<'_, &'static str> {
        Element::new(Target {
            claim_long: self.claim_long,
        })
    }
}

struct Rig {
    h: ApplicationHost<App>,
}
fn rig(compact: bool, theme: Option<Theme>) -> Rig {
    let clock = FakeClock::new();
    let mut h = ApplicationHost::<App>::with_driver(
        WindowId(1),
        RuntimeDriver::with_fake_clock(clock.clone()),
    );
    if let Some(theme) = theme {
        h = h.with_theme(theme);
    }
    h.render(200, 200, 1., compact).expect("render");
    Rig { h }
}
impl Rig {
    fn touch(&mut self, id: u64, phase: TouchPhase, x: f32, y: f32) {
        self.h.dispatch(&Event::Touch {
            id,
            phase,
            pos: Point::new(x, y),
        });
    }
    fn wait(&mut self, ms: u64) {
        self.h.advance_time(Duration::from_millis(ms));
    }
    fn log(&self) -> Vec<&'static str> {
        self.h.app().log.clone()
    }
}

#[test]
fn tap_clicks_and_double_tap_multiclicks_existing_listeners() {
    let mut r = rig(false, None);
    r.touch(1, TouchPhase::Started, 10., 10.);
    r.wait(50);
    r.touch(1, TouchPhase::Ended, 10., 10.);
    assert_eq!(r.log(), ["click"]);
    r.wait(100);
    r.touch(1, TouchPhase::Started, 10., 10.);
    r.wait(40);
    r.touch(1, TouchPhase::Ended, 10., 10.);
    assert_eq!(r.log(), ["click", "double", "click"]);
}

#[test]
fn unclaimed_long_press_opens_the_context_menu_and_claimed_one_does_not() {
    let mut r = rig(false, None);
    r.touch(1, TouchPhase::Started, 10., 10.);
    assert_eq!(
        r.h.redraw_request(),
        RedrawRequest::NextFrame,
        "waiting to long-press"
    );
    r.wait(400);
    assert!(r.log().is_empty());
    r.wait(150);
    assert_eq!(r.log(), ["menu"]);
    r.touch(1, TouchPhase::Ended, 10., 10.);
    assert_eq!(
        r.log(),
        ["menu"],
        "release after a long press is not a click"
    );

    let mut r = rig(false, None);
    r.h.sender().send("claim");
    r.h.step();
    r.h.render(200, 200, 1., false).expect("render");
    r.touch(1, TouchPhase::Started, 10., 10.);
    r.wait(600);
    assert_eq!(r.log(), ["long"], "claimed: no fallback menu");
}

fn fling(r: &mut Rig) {
    r.touch(1, TouchPhase::Started, 100., 150.);
    let mut y = 150.;
    for _ in 0..6 {
        r.wait(16);
        y -= 16.;
        r.touch(1, TouchPhase::Moved, 100., y);
    }
    r.wait(16);
    r.touch(1, TouchPhase::Ended, 100., y);
}

#[test]
fn pan_scrolls_then_coasts_on_demand_and_goes_idle() {
    let mut r = rig(false, None);
    fling(&mut r);
    let panned = r.log().len();
    assert!(panned >= 6 && r.log().iter().all(|m| *m == "scroll"));
    assert_eq!(
        r.h.redraw_request(),
        RedrawRequest::NextFrame,
        "inertia wants frames"
    );
    for _ in 0..200 {
        r.wait(16);
    }
    assert!(r.log().len() > panned + 5, "coasted");
    let settled = r.log().len();
    r.wait(100);
    assert_eq!(r.log().len(), settled, "inertia ended");
    r.h.render(200, 200, 1., false).expect("render");
    assert_ne!(
        r.h.redraw_request(),
        RedrawRequest::NextFrame,
        "idle windows poll nothing"
    );
}

#[test]
fn reduced_motion_pan_has_no_inertia() {
    let mut theme = Theme::default_dark();
    theme.motion.reduced = true;
    let mut r = rig(false, Some(theme));
    fling(&mut r);
    let panned = r.log().len();
    for _ in 0..50 {
        r.wait(16);
    }
    assert_eq!(r.log().len(), panned);
}

#[test]
fn pinch_and_rotate_reach_the_widget_under_touch() {
    let mut r = rig(false, None);
    r.touch(1, TouchPhase::Started, 80., 100.);
    r.touch(2, TouchPhase::Started, 120., 100.);
    r.touch(2, TouchPhase::Moved, 140., 100.);
    r.touch(2, TouchPhase::Moved, 80., 140.);
    assert!(
        r.log().contains(&"magnify") && r.log().contains(&"rotate"),
        "{:?}",
        r.log()
    );
}

#[test]
fn compact_layouts_extend_the_hit_target_to_44px() {
    // The 20px target's touch zone is 44px square around its center (10, 10).
    let mut r = rig(true, None);
    r.touch(1, TouchPhase::Started, 30., 10.);
    r.wait(40);
    r.touch(1, TouchPhase::Ended, 30., 10.);
    assert_eq!(r.log(), ["click"]);
    let mut r = rig(true, None);
    r.touch(1, TouchPhase::Started, 40., 10.);
    r.wait(40);
    r.touch(1, TouchPhase::Ended, 40., 10.);
    assert!(r.log().is_empty(), "outside the 44px zone");
    // Desktop hosts keep exact geometry.
    let mut r = rig(false, None);
    r.touch(1, TouchPhase::Started, 30., 10.);
    r.wait(40);
    r.touch(1, TouchPhase::Ended, 30., 10.);
    assert!(r.log().is_empty());
}

#[test]
fn window_blur_cancels_a_gesture_in_flight() {
    let mut r = rig(false, None);
    r.touch(1, TouchPhase::Started, 10., 10.);
    r.h.dispatch(&Event::FocusLost);
    r.wait(700);
    assert!(r.log().is_empty());
}
