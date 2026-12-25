//! Cross-thread wake, redraw and user-event delivery plus demand-driven `wants_tick` polling,
//! exercised through the headless host.

use rusty_gui::platform::headless::HeadlessHost;
use rusty_gui::prelude::*;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

/// Records every event it receives and optionally reports an animation after layout.
struct Probe {
    id: WidgetId,
    animating: bool,
    /// The cadence an animation needs, when slower than a display frame.
    slow_ms: Option<f32>,
    events: Vec<Event>,
    layouts: usize,
}

impl Probe {
    fn new() -> Self {
        Self {
            id: WidgetId::next(),
            animating: false,
            slow_ms: None,
            events: Vec::new(),
            layouts: 0,
        }
    }
}

impl Widget for Probe {
    fn id(&self) -> WidgetId {
        self.id
    }
    fn measure(&self, c: Constraints, _: &UiContext<'_>) -> Size {
        c.constrain(Size::new(80.0, 32.0))
    }
    fn layout(&mut self, bounds: Rect, _: &UiContext<'_>) -> LayoutNode {
        self.layouts += 1;
        LayoutNode::new(self.id, "Probe", WidgetRole::Surface, bounds)
    }
    fn paint(&self, _: &mut Canvas<'_>, _: &UiContext<'_>) {}
    fn handle_event(&mut self, event: &Event, _: &UiContext<'_>) -> EventResponse {
        self.events.push(event.clone());
        if matches!(event, Event::Tick { .. }) {
            // A tick that does not request another one: the animation is discovered by layout.
            return EventResponse::HANDLED_REPAINT;
        }
        EventResponse::IGNORED
    }
    fn wants_tick(&self) -> bool {
        self.animating
    }
    fn tick_interval_ms(&self) -> Option<f32> {
        self.slow_ms
    }
}

fn host() -> HeadlessHost<Probe> {
    HeadlessHost::new(Probe::new(), Theme::default_dark(), 200, 100, 1.0, false)
}

#[test]
fn wants_tick_defaults_to_false() {
    struct Plain(WidgetId);
    impl Widget for Plain {
        fn id(&self) -> WidgetId {
            self.0
        }
        fn measure(&self, c: Constraints, _: &UiContext<'_>) -> Size {
            c.constrain(Size::new(1.0, 1.0))
        }
        fn layout(&mut self, b: Rect, _: &UiContext<'_>) -> LayoutNode {
            LayoutNode::new(self.0, "Plain", WidgetRole::Surface, b)
        }
        fn paint(&self, _: &mut Canvas<'_>, _: &UiContext<'_>) {}
        fn handle_event(&mut self, _: &Event, _: &UiContext<'_>) -> EventResponse {
            EventResponse::IGNORED
        }
    }
    assert!(!Plain(WidgetId::next()).wants_tick());
}

#[test]
fn a_window_behind_others_hears_that_the_screens_changed() {
    let mut host = host();
    host.dispatch(&Event::FocusLost);
    host.widget.events.clear();
    host.dispatch(&Event::ScreensChanged);
    assert_eq!(host.widget.events, [Event::ScreensChanged]);
}

#[test]
fn a_slow_animation_asks_the_host_for_a_slower_tick() {
    let mut host = host();
    host.layout();
    assert_eq!(host.tick_interval_ms(), None);
    host.widget.animating = true;
    host.widget.slow_ms = Some(83.0);
    host.layout();
    assert_eq!(host.tick_interval_ms(), Some(83.0));
    // A faster animation joins in: the widget reports a display-rate tick again.
    host.widget.slow_ms = None;
    host.layout();
    assert_eq!(host.tick_interval_ms(), None);
}

#[test]
fn layout_arms_frames_for_an_animation_found_during_layout() {
    let mut host = host();
    host.layout();
    assert!(!host.is_tick_armed(), "idle widgets never arm frames");
    assert!(host.step_tick(16.0).is_none());

    host.widget.animating = true;
    host.layout();
    assert!(host.is_tick_armed(), "wants_tick arms after layout");
    let response = host.step_tick(16.0);
    assert!(response.is_some_and(|r| r.needs_repaint));
    assert!(
        host.widget
            .events
            .iter()
            .any(|e| matches!(e, Event::Tick { .. }))
    );
    // The tick did not request another frame, but the widget still animates: re-polling
    // after the next layout keeps frames flowing without any other event.
    host.layout();
    assert!(host.is_tick_armed());

    host.widget.animating = false;
    host.dispatch(&Event::Tick { dt_ms: 16.0 });
    host.layout();
    assert!(!host.is_tick_armed(), "frames stop once the animation ends");
}

#[test]
fn render_polls_wants_tick_too() {
    let mut host = host();
    host.widget.animating = true;
    let _ = host.render();
    assert!(host.is_tick_armed());
}

#[test]
fn containers_and_wrappers_forward_wants_tick() {
    let mut animating = Probe::new();
    animating.animating = true;
    let inner = Row::new().push(Probe::new()).push(animating);
    let wrapped = Themer::new(Container::new(inner), Theme::default_light());
    assert!(wrapped.wants_tick());
    let idle = Column::new().push(Probe::new());
    assert!(!idle.wants_tick());
}

#[test]
fn handle_wakes_and_records_requests_without_a_window() {
    let mut host = host();
    let handle = host.handle();
    assert_eq!(handle.wake_count(), 0);
    assert!(
        host.pump_wakes().is_none(),
        "nothing pending, nothing delivered"
    );

    let waker = handle.waker();
    waker();
    waker();
    assert_eq!(handle.wake_count(), 2);
    let response = host.pump_wakes();
    assert!(response.is_some_and(|r| r.needs_repaint));
    // Wakes coalesce into a single `Event::Wake`.
    let wakes = host
        .widget
        .events
        .iter()
        .filter(|e| matches!(e, Event::Wake))
        .count();
    assert_eq!(wakes, 1);
    assert!(host.pump_wakes().is_none());
}

#[test]
fn wake_from_another_thread_delivers_user_events_in_order() {
    let mut host = host();
    let handle = host.handle();
    let sender = handle.clone();
    let worker = std::thread::spawn(move || {
        for tag in 0..5u64 {
            assert!(sender.post_user_event(tag, format!("payload-{tag}")));
        }
    });
    worker.join().expect("worker thread");
    assert!(host.pump_wakes().is_some());
    let users: Vec<_> = host
        .widget
        .events
        .iter()
        .filter_map(|e| match e {
            Event::User(u) => Some((u.tag, u.data.clone())),
            _ => None,
        })
        .collect();
    assert_eq!(
        users,
        (0..5u64)
            .map(|t| (t, format!("payload-{t}")))
            .collect::<Vec<_>>()
    );
}

#[test]
fn redraw_request_repaints_without_an_event() {
    let mut host = host();
    let handle = host.handle();
    handle.request_redraw();
    let response = host.pump_wakes();
    assert!(response.is_some_and(|r| r.needs_repaint));
    assert!(host.widget.events.is_empty());
}

#[test]
fn closing_the_host_closes_the_handle() {
    let mut host = host();
    let handle = host.handle();
    assert!(handle.is_open());
    host.close();
    assert!(!handle.is_open());
    assert!(!handle.post_user_event(1, "late"));
    let before = handle.wake_count();
    handle.wake();
    assert_eq!(handle.wake_count(), before, "closed handles ignore wakes");
}

#[test]
fn unbound_handles_queue_until_a_window_binds_them() {
    let handle = WindowHandle::new();
    assert!(handle.post_user_event(7, "early"));
    let hits = Arc::new(AtomicUsize::new(0));
    let seen = Arc::clone(&hits);
    handle.bind(Arc::new(move || {
        seen.fetch_add(1, Ordering::SeqCst);
    }));
    assert_eq!(
        hits.load(Ordering::SeqCst),
        1,
        "binding flushes queued work"
    );
    handle.wake();
    handle.wake();
    assert_eq!(hits.load(Ordering::SeqCst), 1, "coalesced until drained");
    let mut delivered = Vec::new();
    let redraw = handle.drain(|e| delivered.push(e.clone()));
    assert_eq!(redraw, Some(true));
    assert_eq!(delivered.len(), 2, "user event plus one coalesced wake");
    handle.wake();
    assert_eq!(hits.load(Ordering::SeqCst), 2, "next wake notifies again");
}

#[test]
fn config_installs_a_waker() {
    let slot: Arc<std::sync::Mutex<Option<Waker>>> = Default::default();
    let sink = Arc::clone(&slot);
    let config = WindowConfig::desktop("Wake", 100, 100, Theme::default_dark())
        .with_waker_installer(move |waker| {
            if let Ok(mut guard) = sink.lock() {
                *guard = Some(waker);
            }
        });
    let handle = config.handle.clone().expect("handle installed");
    let waker = slot
        .lock()
        .ok()
        .and_then(|g| g.clone())
        .expect("installer received a waker");
    waker();
    assert_eq!(handle.wake_count(), 1);
    let explicit = WindowHandle::new();
    let config = WindowConfig::desktop("Wake", 100, 100, Theme::default_dark())
        .with_handle(explicit.clone());
    config.handle.expect("handle").wake();
    assert_eq!(explicit.wake_count(), 1);
}

#[test]
fn wake_is_cheap_under_contention() {
    let handle = WindowHandle::new();
    handle.bind(Arc::new(|| {}));
    let threads: Vec<_> = (0..4)
        .map(|_| {
            let h = handle.clone();
            std::thread::spawn(move || {
                for _ in 0..1000 {
                    h.wake();
                }
            })
        })
        .collect();
    for t in threads {
        t.join().expect("join");
    }
    assert_eq!(handle.wake_count(), 4000);
    let mut n = 0;
    handle.drain(|_| n += 1);
    assert_eq!(n, 1);
    let _ = Duration::from_millis(0);
}
