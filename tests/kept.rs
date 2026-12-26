//! A wall of panels keeps what did not change, and nobody can tell from the picture.
use rusty_gui::scene::{Scene, SceneBuilder};
use rusty_gui::tree::reuse::{self, ModeGuard, ReuseMode};
use rusty_gui::*;
use std::{cell::Cell, rc::Rc};

mod common;
use common::Rng;

/// Text from outside the widget tree, as an answer that arrives from a server.
type Feed = Rc<Cell<u64>>;

struct News {
    id: WidgetId,
    bounds: Rect,
    feed: Feed,
}

impl Widget for News {
    fn id(&self) -> WidgetId {
        self.id
    }
    fn measure(&self, c: Constraints, _: &UiContext<'_>) -> Size {
        c.constrain(Size::new(200., 20.))
    }
    fn layout(&mut self, r: Rect, _: &UiContext<'_>) -> LayoutNode {
        self.bounds = r;
        let label = format!("News({})", self.feed.get());
        LayoutNode::new(self.id, label, WidgetRole::Text, r)
    }
    fn paint(&self, canvas: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        canvas.draw_text(
            &format!("{} new lines", self.feed.get()),
            Point::new(self.bounds.x, self.bounds.y),
            13.,
            FontWeight::Regular,
            ctx.theme.palette.text,
        );
    }
    fn handle_event(&mut self, _: &Event, _: &UiContext<'_>) -> EventResponse {
        EventResponse::IGNORED
    }
}

const PANELS: usize = 6;

/// What a window full of panels does: it lays all of them out for every frame, sends the pointer
/// to the panel below it and keys to the panel with the focus.
struct Wall {
    panels: Vec<Kept<Box<dyn Widget>>>,
    feeds: Vec<Feed>,
    rects: Vec<Rect>,
    held: Option<usize>,
    hover: Option<usize>,
    focus: Option<WidgetId>,
    visible: bool,
    dark: bool,
    compact: bool,
    size: Size,
    scroll: f32,
    /// Whether the panels keep anything.
    keeps: bool,
}

impl Wall {
    fn new(keeps: bool) -> Self {
        let feeds: Vec<Feed> = (0..PANELS).map(|_| Feed::default()).collect();
        let panels = feeds.iter().map(|feed| Self::panel(feed.clone())).collect();
        Self {
            panels,
            feeds,
            rects: vec![Rect::ZERO; PANELS],
            held: None,
            hover: None,
            focus: None,
            visible: false,
            dark: true,
            compact: false,
            size: Size::new(900., 700.),
            scroll: 0.,
            keeps,
        }
    }

    fn panel(feed: Feed) -> Kept<Box<dyn Widget>> {
        let text = "# Report\n\nWith **bold** words, a `path` and a [link](https://example.com).\n\n- one\n- two\n- three\n\n```rust\nfn main() {}\n```\n\nAnd a last line that is long enough to need more than one row here.";
        let column = Column::new()
            .push(News {
                id: WidgetId::next(),
                bounds: Rect::ZERO,
                feed,
            })
            .push(TextBox::new().with_label("Name"))
            .push(Button::new("Send"))
            .push(Switch::new("Loud"))
            .push(Slider::new(0., 10., 4.))
            .push_sized(
                Scrollable::new(MarkdownView::new(text)),
                rusty_gui::layout_engine::Sizing::fixed(250., 110.),
            );
        Kept::new(Box::new(column))
    }

    fn frame(&mut self) -> (Scene, Vec<LayoutNode>) {
        let _guard = ModeGuard::enter(ReuseMode {
            enabled: self.keeps,
            ..ReuseMode::default()
        });
        let theme = if self.dark {
            Theme::default_dark()
        } else {
            Theme::default_light()
        };
        let ctx = self.ctx(&theme);
        let (w, h) = (self.size.width / 3., 400.);
        let mut nodes = Vec::new();
        for (i, panel) in self.panels.iter_mut().enumerate() {
            let (column, row) = ((i % 3) as f32, (i / 3) as f32);
            self.rects[i] = Rect::new(column * w, row * h - self.scroll, w - 12., h - 12.);
            panel.set_revision(self.feeds[i].get());
            nodes.push(panel.layout(self.rects[i], &ctx));
        }
        let mut scene = SceneBuilder::new();
        let mut canvas = Canvas::record(&mut scene, self.size.width, self.size.height);
        for panel in &self.panels {
            panel.paint(&mut canvas, &ctx);
        }
        (scene.finish(), nodes)
    }

    fn ctx<'a>(&self, theme: &'a Theme) -> UiContext<'a> {
        UiContext {
            theme,
            focused: self.focus,
            scale_factor: 2.,
            compact: self.compact,
            focus_visible: self.visible,
        }
    }

    fn send(&mut self, panel: usize, event: &Event) {
        let theme = if self.dark {
            Theme::default_dark()
        } else {
            Theme::default_light()
        };
        let ctx = self.ctx(&theme);
        let answer = self.panels[panel].handle_event(event, &ctx);
        if answer.request_focus {
            self.focus = Some(self.panels[panel].id());
        }
    }

    fn at(&self, pos: Point) -> Option<usize> {
        self.rects.iter().position(|r| r.contains_half_open(pos))
    }

    fn event(&mut self, event: &Event) {
        match event {
            Event::PointerMove(pos) => {
                let target = self.held.or_else(|| self.at(*pos));
                if let Some(old) = self.hover.filter(|old| Some(*old) != target) {
                    self.send(old, event);
                }
                self.hover = target;
                if let Some(panel) = target {
                    self.send(panel, event);
                }
            }
            Event::PointerDown { pos, .. } => {
                self.held = self.at(*pos);
                self.visible = false;
                self.focus = None;
                if let Some(panel) = self.held {
                    self.send(panel, event);
                }
            }
            Event::PointerUp { pos, .. } => {
                if let Some(panel) = self.held.take().or_else(|| self.at(*pos)) {
                    self.send(panel, event);
                }
            }
            Event::Scroll { pos, .. } => {
                if let Some(panel) = self.at(*pos) {
                    self.send(panel, event);
                }
            }
            Event::KeyDown { .. } | Event::TextInput(_) => {
                let focused = self.panels.iter().position(|p| Some(p.id()) == self.focus);
                if let Some(panel) = focused {
                    self.send(panel, event);
                }
            }
            _ => {
                for panel in 0..PANELS {
                    self.send(panel, event);
                }
            }
        }
    }
}

/// Every kind of thing that happens to a window, on both walls alike.
fn happen(rng: &mut Rng, walls: &mut [Wall; 2]) -> String {
    let (w, h) = (walls[0].size.width, walls[0].size.height);
    let pos = Point::new(rng.below(w as u32) as f32, rng.below(h as u32) as f32);
    let modifiers = Modifiers::default();
    let button = MouseButton::Left;
    let panel = rng.below(PANELS as u32) as usize;
    let mut events = Vec::new();
    let what = rng.below(16);
    match what {
        0..=2 => events.push(Event::PointerMove(pos)),
        3 | 4 => events.extend([
            Event::PointerMove(pos),
            Event::PointerDown {
                pos,
                button,
                modifiers,
            },
            Event::PointerUp {
                pos,
                button,
                modifiers,
            },
        ]),
        5 => events.push(Event::Scroll {
            pos,
            delta_x: 0.,
            delta_y: rng.below(90) as f32 - 45.,
            modifiers,
        }),
        6 | 7 => events.push(Event::Tick { dt_ms: 16. }),
        8 => events.push(Event::Tick { dt_ms: 600. }),
        9 => events.push(Event::KeyDown {
            keypad: false,
            key: [
                Key::Tab,
                Key::Character('a'),
                Key::ArrowLeft,
                Key::Enter,
                Key::Backspace,
            ][rng.below(5) as usize],
            modifiers,
        }),
        10 | 11 => walls
            .iter_mut()
            .for_each(|wall| wall.feeds[panel].set(wall.feeds[panel].get() + 1)),
        12 => walls
            .iter_mut()
            .for_each(|wall| wall.scroll = (wall.scroll + 37.) % 111.),
        13 => {
            let keyboard = rng.below(2) == 0;
            for wall in walls.iter_mut() {
                wall.focus = Some(wall.panels[panel].id());
                wall.visible = keyboard;
            }
        }
        14 => match rng.below(4) {
            0 => walls.iter_mut().for_each(|wall| wall.dark = !wall.dark),
            1 => walls
                .iter_mut()
                .for_each(|wall| wall.compact = !wall.compact),
            2 => walls.iter_mut().for_each(|wall| {
                wall.size.width = if wall.size.width == 900. { 1050. } else { 900. };
            }),
            _ => events.push(Event::FocusLost),
        },
        _ => {}
    }
    for wall in walls.iter_mut() {
        events.iter().for_each(|event| wall.event(event));
    }
    format!("{what} {events:?} panel {panel}")
}

/// The layout without the ids, which differ between two walls.
fn told(node: &LayoutNode, out: &mut String) {
    use std::fmt::Write;
    let _ = writeln!(
        out,
        "{} {:?} {:?} {:?} {:?} {:?}",
        node.label, node.bounds, node.content_bounds, node.contrast, node.semantics, node.role
    );
    node.children.iter().for_each(|child| told(child, out));
}

#[test]
fn a_wall_that_keeps_its_panels_looks_like_one_that_does_not() {
    let before = reuse::stats();
    for seed in 1..=6 {
        let mut rng = Rng(seed);
        let mut walls = [Wall::new(true), Wall::new(false)];
        let mut history = Vec::new();
        for step in 0..250 {
            history.push(happen(&mut rng, &mut walls));
            let [kept, fresh] = &mut walls;
            let ((a, nodes), (b, wanted)) = (kept.frame(), fresh.frame());
            let recent = &history[history.len().saturating_sub(4)..];
            for (node, wanted) in nodes.iter().zip(&wanted) {
                let (mut x, mut y) = (String::new(), String::new());
                told(node, &mut x);
                told(wanted, &mut y);
                assert_eq!(x, y, "seed {seed} step {step} after {recent:#?}");
            }
            assert_eq!(a, b, "seed {seed} step {step} after {recent:#?}");
        }
    }
    // Otherwise this compared nothing.
    let done = reuse::stats().since(before);
    assert!(
        done.layouts_reused > 5000 && done.paints_moved > 50,
        "{done:?}"
    );
}

#[test]
fn a_frame_makes_only_the_panel_that_changed() {
    let mut wall = Wall::new(true);
    let made = |wall: &mut Wall| {
        let before = reuse::stats();
        wall.frame();
        let now = reuse::stats().since(before);
        (now.layouts_computed, now.paints_recorded, now.paints_moved)
    };
    assert_eq!(made(&mut wall), (6, 6, 0), "the first frame");
    assert_eq!(made(&mut wall), (0, 0, 0), "nothing happened");
    wall.feeds[2].set(1);
    assert_eq!(made(&mut wall), (1, 1, 0), "one panel got news");
    wall.event(&Event::Tick { dt_ms: 16. });
    assert_eq!(made(&mut wall), (0, 0, 0), "a tick nobody needed");
    wall.panels[0].edit();
    assert_eq!(made(&mut wall), (1, 1, 0), "one panel was changed by hand");
    wall.scroll = 24.;
    assert_eq!(
        made(&mut wall),
        (3, 3, 3),
        "the upper ones moved, the lower ones had been cut off"
    );
    wall.dark = false;
    assert_eq!(made(&mut wall), (6, 6, 0), "another theme");
    wall.compact = true;
    assert_eq!(made(&mut wall), (6, 6, 0), "larger targets");
    wall.panels[1].invalidate();
    assert_eq!(made(&mut wall), (1, 1, 0), "asked to");
    assert_eq!(wall.panels[1].times_reused(), 0);
}

#[test]
fn a_moving_panel_is_made_for_every_frame_until_it_rests() {
    let mut wall = Wall::new(true);
    wall.focus = Some(wall.panels[0].id());
    wall.frame();
    fn find(node: &LayoutNode) -> Option<Point> {
        (node.label.contains("Loud") && node.interactive)
            .then(|| node.bounds.center())
            .or_else(|| node.children.iter().find_map(find))
    }
    let pos = find(&wall.frame().1[0]).expect("a switch");
    let (button, modifiers) = (MouseButton::Left, Modifiers::default());
    wall.event(&Event::PointerDown {
        pos,
        button,
        modifiers,
    });
    wall.event(&Event::PointerUp {
        pos,
        button,
        modifiers,
    });
    let mut frames = 0;
    while wall.panels[0].wants_tick() {
        wall.event(&Event::Tick { dt_ms: 16. });
        let before = reuse::stats();
        wall.frame();
        assert_eq!(reuse::stats().since(before).layouts_computed, 1);
        frames += 1;
        assert!(frames < 100, "it never rests");
    }
    assert!(frames > 2, "the switch did not move");
    wall.frame();
    let before = reuse::stats();
    wall.frame();
    assert_eq!(reuse::stats().since(before).layouts_computed, 0);
}

#[test]
fn verification_names_a_widget_that_changed_without_a_word() {
    let feed = Feed::default();
    let mut panel = Wall::panel(feed.clone());
    let theme = Theme::default_dark();
    let ctx = UiContext {
        theme: &theme,
        focused: None,
        scale_factor: 1.,
        compact: false,
        focus_visible: false,
    };
    let frame = |panel: &mut Kept<Box<dyn Widget>>| {
        panel.layout(Rect::new(0., 0., 300., 400.), &ctx);
        let mut scene = SceneBuilder::new();
        panel.paint(&mut Canvas::record(&mut scene, 300., 400.), &ctx);
    };
    let _guard = ModeGuard::enter(ReuseMode {
        verify: true,
        ..ReuseMode::default()
    });
    frame(&mut panel);
    frame(&mut panel);
    assert_eq!(reuse::take_mismatches(), []);
    feed.set(7);
    frame(&mut panel);
    let found = reuse::take_mismatches();
    assert_eq!(found.len(), 2, "its layout and its drawing: {found:?}");
    assert!(found[0].detail.contains("News(0)"), "{found:?}");
}

/// Two controls that share one focus, as in a panel that hands the keyboard on by itself.
struct Pair {
    id: WidgetId,
    controls: [WidgetId; 2],
    bounds: Rect,
}

impl Pair {
    fn place(&self, at: usize) -> Rect {
        Rect::new(
            self.bounds.x + 10. + 60. * at as f32,
            self.bounds.y + 10.,
            40.,
            20.,
        )
    }
}

impl Widget for Pair {
    fn id(&self) -> WidgetId {
        self.id
    }
    fn measure(&self, c: Constraints, _: &UiContext<'_>) -> Size {
        c.constrain(Size::new(200., 40.))
    }
    fn layout(&mut self, r: Rect, _: &UiContext<'_>) -> LayoutNode {
        self.bounds = r;
        let control = |at: usize| {
            let (id, name) = (self.controls[at], ["Back", "Next"][at]);
            LayoutNode::new(id, name, WidgetRole::Control, self.place(at)).with_interactive(true)
        };
        LayoutNode::new(self.id, "Pair", WidgetRole::Container, r)
            .with_children(vec![control(0), control(1)])
    }
    fn paint(&self, canvas: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        if ctx.is_focus_visible(self.id) {
            canvas.mark_focus(self.place(1));
        }
        canvas.fill_rect(self.place(1), ctx.theme.palette.accent);
    }
    fn handle_event(&mut self, _: &Event, _: &UiContext<'_>) -> EventResponse {
        EventResponse::IGNORED
    }
}

#[test]
fn a_reader_still_knows_which_control_has_the_keyboard_when_the_drawing_is_kept() {
    let pair = Pair {
        id: WidgetId::next(),
        controls: [WidgetId::next(), WidgetId::next()],
        bounds: Rect::ZERO,
    };
    let next = pair.controls[1];
    let panel = Kept::new(pair);
    let id = panel.id();
    let mut h =
        platform::headless::HeadlessHost::new(panel, Theme::default_dark(), 300, 60, 1., false);
    h.focused = Some(id);
    // The ring shows from here on, so that the frames below are made from what was kept.
    h.dispatch(&Event::KeyDown {
        keypad: false,
        key: Key::Tab,
        modifiers: Modifiers::default(),
    });
    h.render();
    for frame in 0..3 {
        let tree = h.accessibility_tree();
        assert_eq!(tree.focused().map(|n| n.id), Some(next), "frame {frame}");
    }
    assert!(h.widget.times_reused() > 0, "nothing was kept");
}

#[test]
fn an_open_list_in_a_kept_panel_stays_in_the_window() {
    for theme in [Theme::default_dark(), Theme::default_light()] {
        for compact in [false, true] {
            let mut panel = Kept::new(PickList::new(["One", "Two", "Three"]));
            let ctx = UiContext {
                theme: &theme,
                focused: Some(panel.id()),
                scale_factor: 2.,
                compact,
                focus_visible: true,
            };
            let trigger = Rect::new(24., 270., 210., ctx.control_height());
            let large = Rect::new(0., 0., 390., 640.);
            let small = Rect::new(0., 0., 390., 360.);
            overlay::with_window_viewport(large, || {
                panel.layout(trigger, &ctx);
                panel.handle_event(
                    &Event::KeyDown {
                        key: Key::ArrowDown,
                        keypad: false,
                        modifiers: Modifiers::default(),
                    },
                    &ctx,
                );
                let open = panel.layout(trigger, &ctx);
                assert!(open.children[0].bounds.y > trigger.bottom());
            });
            // A software keyboard leaves the trigger in place but covers the menu.
            overlay::with_window_viewport(small, || {
                let open = panel.layout(trigger, &ctx);
                assert!(open.children[0].bounds.bottom() < trigger.y);
                assert!(probe::audit_tree(&open, small, compact).is_empty());
            });
        }
    }
}

#[test]
fn revealing_a_kept_waveform_resumes_its_animation() {
    let mut wave = Waveform::new();
    wave.set_level(0.7);
    let mut panel = Kept::new(wave);
    let theme = Theme::default_dark();
    let ctx = UiContext {
        theme: &theme,
        focused: None,
        scale_factor: 2.,
        compact: false,
        focus_visible: false,
    };
    let bounds = Rect::new(20., 90., 200., 48.);
    overlay::with_visible_area(Rect::new(0., 0., 320., 80.), || {
        panel.layout(bounds, &ctx);
        assert!(!panel.wants_tick());
    });
    overlay::with_visible_area(Rect::new(0., 0., 320., 200.), || {
        panel.layout(bounds, &ctx);
        assert!(panel.wants_tick());
    });
}
