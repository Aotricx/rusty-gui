//! Containers and wrappers must pass input, ticks and accessibility actions through to the
//! widgets they host.
use rusty_gui::*;
use std::{cell::RefCell, rc::Rc};

#[derive(Default)]
struct Log {
    events: Vec<Event>,
    actions: usize,
}

struct Probe {
    id: WidgetId,
    log: Rc<RefCell<Log>>,
    bounds: Rect,
    animating: bool,
}

impl Probe {
    fn new() -> (Self, Rc<RefCell<Log>>) {
        let log = Rc::new(RefCell::new(Log::default()));
        let probe = Self {
            id: WidgetId::next(),
            log: log.clone(),
            bounds: Rect::ZERO,
            animating: false,
        };
        (probe, log)
    }
}

impl Widget for Probe {
    fn id(&self) -> WidgetId {
        self.id
    }
    fn measure(&self, c: Constraints, _: &UiContext<'_>) -> Size {
        c.constrain(Size::new(160., 48.))
    }
    fn layout(&mut self, r: Rect, _: &UiContext<'_>) -> LayoutNode {
        self.bounds = r;
        LayoutNode::new(self.id, "Probe", WidgetRole::Control, r)
    }
    fn paint(&self, _: &mut Canvas<'_>, _: &UiContext<'_>) {}
    fn handle_event(&mut self, e: &Event, _: &UiContext<'_>) -> EventResponse {
        self.log.borrow_mut().events.push(e.clone());
        match e {
            Event::PointerDown { pos, .. } if self.bounds.contains_half_open(*pos) => {
                EventResponse {
                    request_focus: true,
                    ..EventResponse::HANDLED_REPAINT
                }
            }
            _ => EventResponse::IGNORED,
        }
    }
    fn wants_tick(&self) -> bool {
        self.animating
    }
    fn handle_accessibility_action(
        &mut self,
        target: WidgetId,
        _: &AccessAction,
        _: &UiContext<'_>,
    ) -> EventResponse {
        if target != self.id {
            return EventResponse::IGNORED;
        }
        self.log.borrow_mut().actions += 1;
        EventResponse::HANDLED_REPAINT
    }
}

fn context(theme: &Theme) -> UiContext<'_> {
    UiContext {
        theme,
        focused: None,
        scale_factor: 1.,
        compact: false,
        focus_visible: true,
    }
}

fn view() -> Rect {
    Rect::new(0., 0., 640., 640.)
}

fn find(node: &LayoutNode, id: WidgetId) -> Option<Rect> {
    if node.id == id {
        return Some(node.bounds);
    }
    node.children.iter().find_map(|n| find(n, id))
}

fn press(pos: Point) -> Event {
    Event::PointerDown {
        pos,
        button: MouseButton::Left,
        modifiers: Modifiers::default(),
    }
}

#[test]
fn closed_and_passive_layers_leave_their_siblings_live() {
    let theme = Theme::default_dark();
    let c = context(&theme);
    type Build = fn(Probe) -> Box<dyn Widget>;
    let cases: [Build; 3] = [
        |probe| Box::new(Stack::new().push(probe).push(Dialog::new("Closed"))),
        |probe| Box::new(Column::new().push(probe).push(Tooltip::new("Hidden"))),
        |probe| {
            let desktop = DesktopView::new("Desktop", AgentPointer::new("Agent"));
            Box::new(Column::new().push(probe).push(desktop))
        },
    ];
    for build in cases {
        let (probe, log) = Probe::new();
        let id = probe.id;
        let mut tree = build(probe);
        let target = find(&tree.layout(view(), &c), id).unwrap().center();
        assert!(tree.handle_event(&press(target), &c).handled);
        assert_eq!(log.borrow().events.len(), 1);
    }
}

#[test]
fn context_menu_and_file_drop_reach_the_child_under_the_pointer() {
    let theme = Theme::default_dark();
    let c = context(&theme);
    let (first, first_log) = Probe::new();
    let (second, second_log) = Probe::new();
    let id = second.id;
    let mut column = Column::new().push(first).push(second);
    let pos = find(&column.layout(view(), &c), id).unwrap().center();
    let events = [
        Event::ContextMenu { pos },
        Event::FileDrop {
            phase: DragPhase::Drop,
            pos,
            payload: None,
        },
    ];
    for event in events {
        column.handle_event(&event, &c);
        assert_eq!(second_log.borrow().events.last(), Some(&event));
    }
    assert!(first_log.borrow().events.is_empty());
}

#[test]
fn a_slider_released_outside_a_scroll_viewport_keeps_its_value() {
    let theme = Theme::default_dark();
    let c = context(&theme);
    let mut view = Scrollable::new(Slider::new(0., 100., 0.));
    let r = Rect::new(20., 20., 200., 64.);
    let slider = view.layout(r, &c).children[0].bounds;
    let inside = Point::new(slider.center().x, slider.center().y);
    let outside = Point::new(slider.center().x + 40., r.bottom() + 80.);
    view.handle_event(&press(inside), &c);
    view.handle_event(&Event::PointerMove(outside), &c);
    let dragged = view.child.value();
    assert!(dragged > 50. && dragged < 100., "{dragged}");
    view.handle_event(
        &Event::PointerUp {
            pos: outside,
            button: MouseButton::Left,
            modifiers: Modifiers::default(),
        },
        &c,
    );
    assert_eq!(view.child.value(), dragged);
}

#[test]
fn programmatic_changes_ask_for_ticks_until_they_arrive() {
    let theme = Theme::default_dark();
    let c = context(&theme);
    let mut bar = ProgressBar::new(0., 100.);
    let mut meter = Meter::new(0.);
    let mut gauge = RingGauge::new(0.);
    let mut switch = Switch::new("Notify");
    let widgets: [&mut dyn Widget; 4] = [&mut bar, &mut meter, &mut gauge, &mut switch];
    for widget in widgets {
        widget.layout(view(), &c);
        assert!(!widget.wants_tick());
    }
    bar.set_value(80.);
    meter.set_fraction(0.8);
    gauge.set_fraction(0.8);
    switch.set_checked(true);
    let widgets: [&mut dyn Widget; 4] = [&mut bar, &mut meter, &mut gauge, &mut switch];
    for widget in widgets {
        widget.layout(view(), &c);
        assert!(widget.wants_tick());
        widget.handle_event(&Event::Tick { dt_ms: 1000. }, &c);
        assert!(!widget.wants_tick());
    }
}

#[test]
fn loaders_and_late_entrances_start_without_an_input_event() {
    let mut theme = Theme::default_dark();
    let calm = context(&theme);
    let mut skeleton = Skeleton::new();
    skeleton.layout(view(), &calm);
    assert!(!skeleton.wants_tick());
    theme.motion.lively = true;
    let c = context(&theme);
    let mut spinner = ProgressRing::new(None);
    skeleton.layout(view(), &c);
    spinner.layout(view(), &c);
    assert!(skeleton.wants_tick() && spinner.wants_tick());

    let mut dialog = Dialog::new("Rename");
    dialog.layout(view(), &c);
    assert!(!dialog.wants_tick());
    dialog.open();
    dialog.layout(view(), &c);
    assert!(dialog.wants_tick());

    let mut popover = Popover::new(Button::new("More"), Button::new("Copy"));
    popover.layout(Rect::new(40., 40., 120., 32.), &c);
    popover.set_open(true);
    popover.layout(Rect::new(40., 40., 120., 32.), &c);
    assert!(popover.wants_tick());
}

#[test]
fn every_wrapper_forwards_ticks_and_accessibility_actions() {
    let theme = Theme::default_dark();
    let c = context(&theme);
    type Wrap = fn(Probe) -> Box<dyn Widget>;
    let wrappers: [(&str, Wrap); 14] = [
        ("Column", |p| Box::new(Column::new().push(p))),
        ("Container", |p| Box::new(Container::new(p))),
        ("Responsive", |p| {
            let (other, _) = Probe::new();
            Box::new(Responsive::new(p, other))
        }),
        ("Scrollable", |p| Box::new(Scrollable::new(p))),
        ("MouseArea", |p| Box::new(MouseArea::new(p))),
        ("Opaque", |p| Box::new(Opaque::new(p))),
        ("Fade", |p| Box::new(Fade::new(p))),
        ("Slide", |p| Box::new(Slide::new(p, SlideDirection::Up))),
        ("Collapse", |p| Box::new(Collapse::new(p))),
        ("Crossfade", |p| {
            let (other, _) = Probe::new();
            Box::new(Crossfade::new(p, other))
        }),
        ("Popover", |p| {
            let mut popover = Popover::new(Button::new("Copy"), p);
            popover.set_open(true);
            Box::new(popover)
        }),
        ("AdaptivePanel", |p| Box::new(AdaptivePanel::new("Open", p))),
        ("PaneGrid", |p| Box::new(PaneGrid::new(p))),
        ("BalancedGrid", |p| {
            Box::new(BalancedGrid::new().with_cell("probe", Box::new(p)))
        }),
    ];
    for (name, wrap) in wrappers {
        let (mut probe, log) = Probe::new();
        probe.animating = true;
        let id = probe.id;
        let mut tree = wrap(probe);
        tree.layout(view(), &c);
        assert!(tree.wants_tick(), "{name} hides its child's animation");
        let response = tree.handle_accessibility_action(id, &AccessAction::Press, &c);
        assert!(response.handled, "{name} drops accessibility actions");
        assert_eq!(log.borrow().actions, 1, "{name}");
    }
}

#[test]
fn hidden_children_do_not_ask_for_ticks() {
    let theme = Theme::default_dark();
    let c = context(&theme);
    let animating = || {
        let (mut probe, _) = Probe::new();
        probe.animating = true;
        probe
    };
    let still = || Probe::new().0;
    let mut fade = Fade::new(animating()).with_visible(false);
    let mut blend = Crossfade::new(still(), animating());
    // The 640px view is compact, so the wide child is the hidden one.
    let mut responsive = Responsive::new(still(), animating());
    let widgets: [&mut dyn Widget; 3] = [&mut fade, &mut blend, &mut responsive];
    for widget in widgets {
        widget.layout(view(), &c);
        assert!(!widget.wants_tick());
    }
}

#[test]
fn the_child_focus_moves_away_from_is_told() {
    let theme = Theme::default_dark();
    type Build = fn(Probe, Probe) -> Box<dyn Widget>;
    let cases: [Build; 3] = [
        |a, b| Box::new(Column::new().push(a).push(b)),
        |a, b| {
            let mut grid = PaneGrid::new(a);
            let first = grid.first_pane();
            grid.split(first, rusty_gui::layout_engine::Axis::Horizontal, b);
            Box::new(grid)
        },
        |a, b| {
            Box::new(
                BalancedGrid::new()
                    .with_cell("a", Box::new(a))
                    .with_cell("b", Box::new(b)),
            )
        },
    ];
    for build in cases {
        let (first, first_log) = Probe::new();
        let (second, second_log) = Probe::new();
        let (a, b) = (first.id, second.id);
        let mut tree = build(first, second);
        let view = Rect::new(0., 0., 900., 640.);
        let c = UiContext {
            focused: Some(tree.id()),
            ..context(&theme)
        };
        let node = tree.layout(view, &c);
        let (a, b) = (find(&node, a).unwrap(), find(&node, b).unwrap());
        tree.handle_event(&press(a.center()), &c);
        tree.handle_event(&press(b.center()), &c);
        assert_eq!(first_log.borrow().events.last(), Some(&Event::FocusLost));
        assert!(!second_log.borrow().events.contains(&Event::FocusLost));
    }
}

#[test]
fn a_pane_the_pointer_leaves_gets_the_move() {
    let theme = Theme::default_dark();
    let c = context(&theme);
    let (first, first_log) = Probe::new();
    let (second, _) = Probe::new();
    let (a, b) = (first.id, second.id);
    let mut grid = PaneGrid::new(first);
    let pane = grid.first_pane();
    grid.split(pane, rusty_gui::layout_engine::Axis::Horizontal, second);
    let node = grid.layout(view(), &c);
    let (a, b) = (find(&node, a).unwrap(), find(&node, b).unwrap());
    grid.handle_event(&Event::PointerMove(a.center()), &c);
    grid.handle_event(&Event::PointerMove(b.center()), &c);
    assert_eq!(
        first_log.borrow().events.last(),
        Some(&Event::PointerMove(b.center()))
    );
}
