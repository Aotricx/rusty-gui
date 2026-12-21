//! End-to-end disposable view, local state, input, and scheduling tests.
use rusty_gui::{
    core::{RedrawRequest, WindowId},
    error::LayoutError,
    event::{Event, Key, Modifiers, MouseButton},
    geometry::{Constraints, Point, Rect, Size},
    layout::{LayoutNode, WidgetRole},
    paint::Canvas,
    runtime::*,
    tree::*,
    widget::UiContext,
    widgets::{component::Component, lazy::Lazy, sensor::Sensor},
};
use std::{
    any::{Any, TypeId},
    cell::Cell,
    time::Duration,
};

struct Control;
impl DeclarativeWidget<u32> for Control {
    fn tag(&self) -> TypeId {
        TypeId::of::<Self>()
    }
    fn state(&self) -> Box<dyn Any> {
        Box::new(0u32)
    }
    fn size(&self) -> Size {
        Size::new(100., 50.)
    }
    fn layout(
        &self,
        t: &mut Tree,
        c: Constraints,
        _: &UiContext,
    ) -> Result<LayoutNode, LayoutError> {
        Ok(LayoutNode::new(
            t.id(),
            "Control",
            WidgetRole::Control,
            Rect::from_origin_size(Point::ZERO, c.constrain(self.size())),
        )
        .with_interactive(true))
    }
    fn event(
        &self,
        t: &mut Tree,
        l: &LayoutNode,
        e: &Event,
        ctx: &UiContext,
        out: &mut dyn MessageSink<u32>,
    ) -> EventStatus {
        if ctx.is_focused(l.id)
            && matches!(
                e,
                Event::PointerDown { .. }
                    | Event::KeyDown {
                        key: Key::Enter,
                        ..
                    }
            )
        {
            if let Some(n) = t.state_mut::<u32>() {
                *n += 1;
            }
            out.emit(1);
            return EventStatus::Captured;
        }
        EventStatus::Ignored
    }
    fn draw(&self, _: &Tree, l: &LayoutNode, c: &mut Canvas, ctx: &UiContext) {
        c.fill_rect(l.bounds, ctx.theme.palette.surface);
    }
}
struct App(u32);
impl ReactiveApp for App {
    type Message = u32;
    fn new() -> (Self, Task<u32>) {
        (Self(0), Task::none())
    }
    fn update(&mut self, v: u32) -> Task<u32> {
        self.0 += v;
        Task::none()
    }
    fn subscription(&self) -> Subscription<u32> {
        if self.0 == 2 {
            Subscription::every(SubscriptionId(1), Duration::from_millis(10), |_| 10)
        } else {
            Subscription::none()
        }
    }
}
impl Application for App {
    fn view(&self, _: WindowId) -> Element<'_, u32> {
        Element::new(Control).key("stable")
    }
}
fn key(key: Key) -> Event {
    Event::KeyDown {
        keypad: false,
        key,
        modifiers: Modifiers::default(),
    }
}
#[test]
fn a_refocused_window_gives_the_same_field_focus_back() -> Result<(), rusty_gui::error::Error> {
    let mut h = ApplicationHost::<App>::with_driver(
        WindowId(3),
        RuntimeDriver::with_fake_clock(FakeClock::new()),
    );
    h.render(100, 50, 1., false)?;
    assert!(h.dispatch(&key(Key::Tab)).request_focus);
    let field = h.focused();
    assert!(!h.dispatch(&Event::FocusLost).release_focus);
    assert_eq!(h.focused(), None);
    h.render(100, 50, 1., false)?;
    h.dispatch(&Event::FocusGained);
    assert_eq!(h.focused(), field);
    assert!(h.dispatch(&key(Key::Enter)).handled);
    Ok(())
}

#[test]
fn focus_state_and_updates_survive_rebuilds_then_idle() -> Result<(), rusty_gui::error::Error> {
    let mut h = ApplicationHost::<App>::with_driver(
        WindowId(7),
        RuntimeDriver::with_fake_clock(FakeClock::new()),
    );
    let frame = h.render(100, 50, 2., false)?;
    assert_eq!(frame.width, 200);
    assert_eq!(frame.pixel(50, 50), h.theme().palette.surface);
    let id = h.tree().id();
    assert_eq!(h.redraw_request(), RedrawRequest::None);
    assert!(h.dispatch(&key(Key::Tab)).request_focus);
    assert!(h.dispatch(&key(Key::Enter)).handled);
    h.render(100, 50, 2., false)?;
    assert!(
        h.dispatch(&Event::PointerDown {
            pos: Point::new(20., 20.),
            button: MouseButton::Left,
            modifiers: Modifiers::default()
        })
        .handled
    );
    h.render(100, 50, 2., false)?;
    assert_eq!(h.tree().id(), id);
    assert_eq!(h.tree().state::<u32>(), Some(&2));
    assert_eq!(h.app().0, 2);
    assert!(matches!(h.redraw_request(), RedrawRequest::At(_)));
    h.advance_time(Duration::from_millis(10));
    assert_eq!(h.app().0, 12);
    h.submit_task(Task::perform(async { 3 }, |v| v).then(|v| Task::done(v + 1)));
    h.wait_and_step(Duration::from_secs(2));
    assert_eq!(h.app().0, 16);
    h.render(100, 50, 2., false)?;
    assert_eq!(h.redraw_request(), RedrawRequest::None);
    Ok(())
}
#[test]
fn lazy_component_and_sensor_keep_local_state() -> Result<(), rusty_gui::error::Error> {
    let builds = Cell::new(0);
    let lazy = Lazy::default();
    let build = || {
        builds.set(builds.get() + 1);
        Element::new(Control)
    };
    let _ = lazy.view(1, build);
    let child = lazy.view(1, build);
    assert_eq!(builds.get(), 1);
    let _ = lazy.view(2, build);
    assert_eq!(builds.get(), 2);
    let component = Component::new(0);
    let child = component.view(child, |sum, v| {
        *sum += v;
        Some(*sum + 10)
    });
    let changes = Cell::new(0);
    let sensor = Element::new(Sensor::new(child, Rect::new(0., 0., 100., 50.), |_| {
        changes.set(changes.get() + 1)
    }));
    let mut tree = Tree::new(&sensor);
    let ctx = UiContext {
        theme: &rusty_gui::theme::Theme::default_light(),
        focused: Some(tree.children()[0].id()),
        scale_factor: 1.,
        compact: false,
        focus_visible: true,
    };
    let c = Constraints::tight(Size::new(100., 50.));
    let layout = sensor.layout(&mut tree, c, &ctx)?;
    sensor.layout(&mut tree, c, &ctx)?;
    assert_eq!(changes.get(), 1);
    let mut out = vec![];
    for _ in 0..2 {
        sensor.event(&mut tree, &layout, &key(Key::Enter), &ctx, &mut out);
    }
    assert_eq!(out, [11, 12]);
    assert_eq!(component.read(|v| *v), 2);
    sensor.layout(&mut tree, Constraints::tight(Size::new(90., 50.)), &ctx)?;
    assert_eq!(changes.get(), 2);
    Ok(())
}

#[test]
fn sensor_tracks_viewport_entry_and_exit_once_per_change() -> Result<(), rusty_gui::error::Error> {
    let seen = std::cell::RefCell::new(Vec::new());
    let mut tree = Tree::empty();
    let ctx = UiContext {
        theme: &rusty_gui::theme::Theme::default_dark(),
        focused: None,
        scale_factor: 1.,
        compact: true,
        focus_visible: true,
    };
    for x in [100., 100., 50., 50., 120.] {
        let sensor = Element::new(Sensor::new(
            Element::new(Control),
            Rect::new(x, 0., 100., 50.),
            |state| seen.borrow_mut().push(state.visible),
        ));
        tree.reconcile(&sensor)?;
        let layout = sensor.layout(&mut tree, Constraints::tight(Size::new(100., 50.)), &ctx)?;
        assert!(rusty_gui::probe::audit_tree(&layout, layout.bounds, true).is_empty());
    }
    assert_eq!(*seen.borrow(), [false, true, false]);
    Ok(())
}

#[test]
fn local_only_component_update_invalidates_view_without_parent_output()
-> Result<(), rusty_gui::error::Error> {
    let local = Component::new(false);
    let child = local.view(Element::new(Control), |on, _| {
        *on = true;
        None::<()>
    });
    let mut tree = Tree::new(&child);
    let ctx = UiContext {
        theme: &rusty_gui::theme::Theme::default_dark(),
        focused: Some(tree.id()),
        scale_factor: 1.,
        compact: false,
        focus_visible: true,
    };
    let layout = child.layout(&mut tree, Constraints::tight(Size::new(100., 50.)), &ctx)?;
    tree.clear_dirty();
    let mut messages = Vec::new();
    child.event(&mut tree, &layout, &key(Key::Enter), &ctx, &mut messages);
    assert!(messages.is_empty());
    assert!(local.read(|on| *on));
    assert!(tree.dirty().view);
    Ok(())
}
