//! Runs every gallery section (which exercises nearly every widget) inside a memoized `Lazy`
//! subtree with reuse verification on. Any widget that changes its layout or appearance
//! without reporting it (`needs_repaint`, a tick request, a captured event) is recorded as a
//! mismatch, because reuse would then show a stale frame.
#![allow(clippy::expect_used, clippy::unwrap_used, dead_code)]
#[path = "../examples/gallery.rs"]
pub mod gallery;
use gallery::GalleryApp;
use rusty_gui::{
    core::{Invalidation, WindowId},
    error::LayoutError,
    event::{Event, Key, Modifiers, MouseButton},
    geometry::{Constraints, Point, Rect, Size},
    layout::{LayoutNode, WidgetRole},
    paint::Canvas,
    runtime::{Application, ApplicationHost, FakeClock, ReactiveApp, RuntimeDriver, Task},
    theme::{Theme, ThemeMode},
    tree::{DeclarativeWidget, Element, EventStatus, MessageSink, Tree},
    widget::{UiContext, Widget},
    widgets::Lazy,
};
use std::{
    any::{Any, TypeId},
    cell::{Cell, RefCell},
    time::Duration,
};

thread_local! {
    static CONFIG: Cell<(&'static str, bool)> = const { Cell::new(("themes", true)) };
    static SIZE: Cell<(u32, u32)> = const { Cell::new((1200, 840)) };
}

struct Gal;
impl DeclarativeWidget<()> for Gal {
    fn tag(&self) -> TypeId {
        TypeId::of::<RefCell<GalleryApp>>()
    }
    fn state(&self) -> Box<dyn Any> {
        let (section, dark) = CONFIG.with(Cell::get);
        let mode = if dark {
            ThemeMode::Dark
        } else {
            ThemeMode::Light
        };
        Box::new(RefCell::new(GalleryApp::new(section, mode)))
    }
    fn size(&self) -> Size {
        Size::ZERO
    }
    fn layout(
        &self,
        t: &mut Tree,
        _: Constraints,
        ctx: &UiContext,
    ) -> Result<LayoutNode, LayoutError> {
        let (w, h) = SIZE.with(Cell::get);
        let id = t.id();
        let Some(cell) = t.state::<RefCell<GalleryApp>>() else {
            return Ok(LayoutNode::new(
                id,
                "missing",
                WidgetRole::Container,
                Rect::ZERO,
            ));
        };
        let node = cell
            .borrow_mut()
            .layout(Rect::new(0., 0., w as f32, h as f32), ctx);
        Ok(node)
    }
    fn event(
        &self,
        t: &mut Tree,
        l: &LayoutNode,
        e: &Event,
        ctx: &UiContext,
        _: &mut dyn MessageSink<()>,
    ) -> EventStatus {
        let Some(cell) = t.state::<RefCell<GalleryApp>>() else {
            return EventStatus::Ignored;
        };
        let response = {
            let mut app = cell.borrow_mut();
            app.layout(l.bounds, ctx);
            app.handle_event(e, ctx)
        };
        // Only what the widgets themselves report reaches the framework.
        if response.needs_repaint {
            t.mark_dirty(Invalidation::ALL);
        }
        t.request_tick(response.request_tick);
        if response.handled {
            EventStatus::Captured
        } else {
            EventStatus::Ignored
        }
    }
    fn draw(&self, t: &Tree, l: &LayoutNode, c: &mut Canvas, ctx: &UiContext) {
        if let Some(cell) = t.state::<RefCell<GalleryApp>>() {
            let mut app = cell.borrow_mut();
            app.layout(l.bounds, ctx);
            app.paint(c, ctx);
        }
    }
}

struct Wrapped(Lazy<u8, ()>);
impl ReactiveApp for Wrapped {
    type Message = ();
    fn new() -> (Self, Task<()>) {
        (Self(Lazy::default()), Task::none())
    }
    fn update(&mut self, _: ()) -> Task<()> {
        Task::none()
    }
    fn theme(&self, _: WindowId) -> Theme {
        if CONFIG.with(Cell::get).1 {
            Theme::default_dark()
        } else {
            Theme::default_light()
        }
    }
}
impl Application for Wrapped {
    fn view(&self, _: WindowId) -> Element<'_, ()> {
        self.0.view(0, || Element::new(Gal))
    }
}

fn centers(node: &LayoutNode, out: &mut Vec<Point>) {
    if node.interactive {
        out.push(node.bounds.center());
    }
    for c in &node.children {
        centers(c, out);
    }
}

fn run_section(section: &'static str, dark: bool, compact: bool) -> (Vec<String>, u64) {
    CONFIG.with(|c| c.set((section, dark)));
    let (w, h) = if compact { (390, 840) } else { (1200, 840) };
    SIZE.with(|s| s.set((w, h)));
    let mut host = ApplicationHost::<Wrapped>::with_driver(
        WindowId::next(),
        RuntimeDriver::with_fake_clock(FakeClock::new()),
    );
    host.set_reuse_verification(true);
    let mods = Modifiers::default();
    let mut offenders = Vec::new();
    let mut check = |host: &mut ApplicationHost<Wrapped>, what: &str| {
        host.scene(w, h, 1., compact).expect("scene");
        for m in host.take_reuse_mismatches() {
            offenders.push(format!(
                "section {section} dark={dark} compact={compact} after {what}: {:?} `{}`: {}",
                m.kind,
                m.label,
                m.detail.chars().take(160).collect::<String>()
            ));
        }
    };
    check(&mut host, "mount");
    check(&mut host, "idle");
    let key = |host: &mut ApplicationHost<Wrapped>, key: Key| {
        host.dispatch(&Event::KeyDown {
            keypad: false,
            key,
            modifiers: mods,
        });
    };
    for _ in 0..14 {
        key(&mut host, Key::Tab);
        check(&mut host, "tab");
        for k in [
            Key::ArrowRight,
            Key::ArrowDown,
            Key::Enter,
            Key::Character(' '),
            Key::Escape,
        ] {
            key(&mut host, k);
            check(&mut host, &format!("{k:?}"));
        }
        host.advance_time(Duration::from_millis(60));
        check(&mut host, "advance");
    }
    let mut points = Vec::new();
    if let Some(l) = host.layout_node() {
        centers(l, &mut points);
    }
    // A strip that scrolls has tabs beyond the window, where nobody can press.
    points.retain(|p| (0. ..w as f32).contains(&p.x) && (0. ..h as f32).contains(&p.y));
    // Forty over the whole page. The first forty would nearly all be tabs of the gallery.
    let all = points.len().max(40);
    let points: Vec<_> = (0..40)
        .filter_map(|i| points.get(i * all / 40).copied())
        .collect();
    for p in points {
        host.dispatch(&Event::PointerMove(p));
        check(&mut host, &format!("hover {p:?}"));
        host.dispatch(&Event::PointerDown {
            pos: p,
            button: MouseButton::Left,
            modifiers: mods,
        });
        check(&mut host, "press");
        host.dispatch(&Event::PointerUp {
            pos: p,
            button: MouseButton::Left,
            modifiers: mods,
        });
        check(&mut host, "release");
        host.advance_time(Duration::from_millis(200));
        check(&mut host, "settle");
    }
    for y in (0..h).step_by(97) {
        host.dispatch(&Event::Scroll {
            pos: Point::new(w as f32 / 2., y as f32),
            delta_x: 0.,
            delta_y: -40.,
            modifiers: mods,
        });
        check(&mut host, "scroll");
    }
    (offenders, host.reuse_stats().verified)
}

fn assert_no_silent_change(section: &'static str) {
    let mut offenders = Vec::new();
    for (dark, compact) in [(true, false), (false, true)] {
        let (found, checks) = run_section(section, dark, compact);
        // The system's player on macOS and Windows moves the page on almost every frame once the
        // keys start it, and the characters never stand still, so little of them is kept and
        // compared. The exact number follows the fonts of the system; ten prove that it compared.
        let least = if matches!(section, "media" | "characters") {
            1
        } else {
            10
        };
        assert!(
            checks >= least,
            "verification ran only {checks}x for section {section}"
        );
        offenders.extend(found);
    }
    offenders.sort();
    offenders.dedup();
    assert!(
        offenders.is_empty(),
        "{} offender(s):\n{}",
        offenders.len(),
        offenders.join("\n")
    );
}

/// The page of the glance cards opens on the first of its eight shelves.
#[test]
fn the_other_shelves_of_glance() {
    assert_no_silent_change("glance-body");
    assert_no_silent_change("glance-home");
    assert_no_silent_change("glance-time");
    assert_no_silent_change("glance-free");
    assert_no_silent_change("glance-work");
    assert_no_silent_change("glance-daily");
    assert_no_silent_change("glance-board");
}

/// One test for each section, so that they run beside each other.
macro_rules! sections_free_of_silent_appearance_changes {
    ($($section:ident)*) => {
        $(#[test]
        fn $section() {
            assert_no_silent_change(stringify!($section));
        })*

        #[test]
        fn a_new_gallery_section_is_checked_too() {
            // These two move all the time, so nothing of them is ever kept for a later frame.
            let mut known = vec!["voice", "figures"];
            known.extend([$(stringify!($section)),*]);
            for (route, _, _) in gallery::SECTIONS {
                assert!(known.contains(&route), "{route} has no test here");
            }
        }
    };
}
sections_free_of_silent_appearance_changes! {
    themes controls surfaces data overlays composers files calendar email runs desktop code
    browser characters workbench media fields guides
    studio agents charts scenes scene3d glance parts booking craft film day desks
}
