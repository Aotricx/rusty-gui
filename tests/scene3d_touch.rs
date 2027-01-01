//! Fingers on a 3D view: one turns it, two move and zoom it, and a rest is a long press.
#![allow(clippy::expect_used)]
#[path = "common/finger.rs"]
mod finger;
use finger::Finger;
use rusty_gui::{input::CursorIcon, platform::portable::TouchFeel, widgets::scene3d::*, *};

/// Whether a browser has to leave its page alone.
fn held(f: &Finger<Desk>) -> bool {
    f.app.touch_info(0) as i32 & 64 != 0
}

/// A program around a view. It shows the pointer of its own tool, and has a menu for a held finger.
struct Desk {
    scene: Scene3d,
    rested: usize,
}
impl Widget for Desk {
    fn id(&self) -> WidgetId {
        self.scene.id()
    }
    fn measure(&self, c: Constraints, ctx: &UiContext<'_>) -> Size {
        self.scene.measure(c, ctx)
    }
    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        self.scene.layout(r, ctx)
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        self.scene.paint(c, ctx);
    }
    fn handle_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        if matches!(e, Event::LongPress { .. }) {
            self.rested += 1;
            return EventResponse::HANDLED_REPAINT;
        }
        let r = self.scene.handle_event(e, ctx);
        EventResponse {
            cursor: Some(CursorIcon::Default),
            ..r
        }
    }
}
fn desk(feel: TouchFeel) -> Finger<Desk> {
    let mesh = Mesh3d::new(
        vec![[-9., -9., 0.], [9., -9., 0.], [9., 9., 0.], [-9., 9., 0.]],
        vec![[0., 0., 1.]; 4],
        vec![[0, 1, 2], [0, 2, 3]],
        vec![7; 2],
        vec![],
    )
    .expect("a square");
    let mut scene = Scene3d::new("Part");
    scene.set_mesh(1, mesh);
    scene.set_view(View3d::Top);
    let mut f = Finger::new(Desk { scene, rested: 0 }, feel);
    f.app.frame();
    f
}
fn eye(f: &Finger<Desk>) -> ([[f64; 3]; 3], [f64; 3], f64) {
    let c = f.app.host.widget.scene.camera();
    (c.axes(), c.target, c.height)
}
/// Both fingers, from their places by these ways, in twelve steps.
fn two(f: &mut Finger<Desk>, from: [(f32, f32); 2], by: [(f32, f32); 2]) {
    for step in 1..=12_u8 {
        f.wait(1);
        for (id, (at, by)) in (1..).zip(from.into_iter().zip(by)) {
            let k = f32::from(step) / 12.;
            f.app.touch(id, 1, at.0 + by.0 * k, at.1 + by.1 * k, f.now);
        }
    }
    f.app.frame();
}
const PAIR: [(f32, f32); 2] = [(150., 300.), (240., 300.)];

#[test]
fn one_finger_turns_the_view_whatever_pointer_is_shown() {
    for feel in [TouchFeel::Ios, TouchFeel::Android] {
        let mut f = desk(feel);
        let (axes, _, height) = eye(&f);
        f.down(200., 300.);
        assert!(held(&f), "{feel:?}: the page stays still");
        f.drag(70., 30., 10);
        f.up();
        let (now, _, tall) = eye(&f);
        assert!(axes != now, "{feel:?} did not turn it");
        assert_eq!(height, tall);
    }
}
#[test]
fn two_fingers_zoom_and_move_the_view_and_not_the_page() {
    let mut f = desk(TouchFeel::Ios);
    let (axes, target, height) = eye(&f);
    f.app.touch(1, 0, PAIR[0].0, PAIR[0].1, f.now);
    f.app.touch(2, 0, PAIR[1].0, PAIR[1].1, f.now);
    assert!(held(&f), "a browser would zoom its page");
    two(&mut f, PAIR, [(-45., 0.), (45., 0.)]);
    let (_, _, near) = eye(&f);
    assert!(
        (near - height / 2.).abs() < height * 0.01,
        "twice as large: {near} of {height}"
    );
    two(&mut f, [(105., 300.), (285., 300.)], [(0., 60.), (0., 60.)]);
    let (same, moved, still) = eye(&f);
    assert_eq!(axes, same, "moving does not turn");
    assert!((still - near).abs() < near * 1e-4, "nor does it zoom");
    assert!(moved != target);
}
#[test]
fn a_second_finger_takes_over_from_one_that_turns() {
    let mut f = desk(TouchFeel::Ios);
    f.change(|d, _| {
        d.scene.select([Target3d {
            instance: 1,
            kind: Kind3d::Face,
            id: 7,
        }]);
        EventResponse::HANDLED_REPAINT
    });
    f.down(150., 300.);
    f.drag(0., 30., 6);
    let (axes, _, height) = eye(&f);
    f.app.touch(2, 0, 240., 330., f.now);
    two(
        &mut f,
        [(150., 330.), (240., 330.)],
        [(-45., 0.), (45., 0.)],
    );
    let (now, _, near) = eye(&f);
    assert_eq!(axes, now);
    assert!(near < height * 0.6);
    for id in [1, 2] {
        f.app.touch(id, 2, 200., 330., f.now);
    }
    assert_eq!(
        f.app.host.widget.scene.selection().count(),
        1,
        "what was selected stays"
    );
}
#[test]
fn a_late_second_finger_selects_nothing_and_clears_nothing() {
    let mut f = desk(TouchFeel::Ios);
    f.tap(195., 300.);
    assert_eq!(f.app.host.widget.scene.selection().count(), 1);
    // Long enough that the first finger counts as a press.
    f.down(150., 300.);
    f.wait(14);
    f.app.touch(2, 0, 240., 300., f.now);
    two(&mut f, PAIR, [(-20., 0.), (20., 0.)]);
    for id in [1, 2] {
        f.app.touch(id, 2, 200., 300., f.now);
    }
    assert_eq!(f.app.host.widget.scene.selection().count(), 1);
}
#[test]
fn a_finger_that_rests_still_opens_the_menu() {
    let mut f = desk(TouchFeel::Android);
    f.down(200., 300.);
    f.wait(60);
    f.up();
    assert_eq!(f.app.host.widget.rested, 1);
}
