//! Characters that show what agents are doing.
//!
//! - Live window: `./scripts/dev.sh preview companions`
//! - Pictures: `./scripts/dev.sh snapshot companions -- --snapshot .private/evidence/companions-dark.png`
//! - Every picture at once: `--all .private/evidence`
//!   Options: `--view states|species|sizes|bubbles|crew|peek|mood|reactions|celebration`,
//!   `--strip <state>|pet|wake|look|bubble|hand-off|duck|cover|react|burst|celebrate|mood` for
//!   eight moments of one movement, `--light`, `--compact`, `--reduced`, `--preset <n>`.
//! - Cost of one frame of each animated widget: `--release -- --cost`
use rusty_gui::platform::headless::HeadlessHost;
use rusty_gui::*;

/// A grid of widgets with a caption under each.
struct Sheet {
    id: WidgetId,
    /// Size of an empty stage; otherwise all there is.
    size: Option<Size>,
    columns: usize,
    cells: Vec<(String, Box<dyn Widget>)>,
    rects: Vec<Rect>,
}
impl Sheet {
    fn new(columns: usize, cells: Vec<(String, Box<dyn Widget>)>) -> Self {
        Self {
            id: WidgetId::next(),
            size: None,
            columns,
            rects: vec![Rect::ZERO; cells.len()],
            cells,
        }
    }
    /// Lets `ms` pass before the picture is taken.
    fn start(&mut self, ms: f32, theme: &Theme, compact: bool) {
        let ctx = UiContext {
            theme,
            focused: None,
            scale_factor: 2.,
            compact,
            focus_visible: false,
        };
        self.layout(Rect::new(0., 0., 400., 4_000.), &ctx);
        run_for(self, ms, &ctx);
    }
    fn sized(width: f32, height: f32) -> Self {
        Self {
            size: Some(Size::new(width, height)),
            ..Self::new(1, Vec::new())
        }
    }
}
impl Widget for Sheet {
    fn id(&self) -> WidgetId {
        self.id
    }
    fn wants_tick(&self) -> bool {
        self.cells.iter().any(|c| c.1.wants_tick())
    }
    fn measure(&self, c: Constraints, _: &UiContext<'_>) -> Size {
        c.constrain(self.size.unwrap_or(Size::new(c.max_width, c.max_height)))
    }
    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        let columns = if ctx.compact {
            if self.columns < 3 { 1 } else { 3 }
        } else {
            self.columns
        };
        let rows = self.cells.len().div_ceil(columns).max(1);
        let (w, h) = (r.width / columns as f32, r.height / rows as f32);
        let mut nodes = Vec::new();
        for (i, (_, cell)) in self.cells.iter_mut().enumerate() {
            let area = Rect::new(
                r.x + (i % columns) as f32 * w,
                r.y + (i / columns) as f32 * h,
                w,
                h - 20.,
            );
            let size = cell.measure(Constraints::loose(area.size()), ctx);
            self.rects[i] = Rect::new(
                area.center().x - size.width * 0.5,
                area.y + (area.height - size.height) * 0.5,
                size.width,
                size.height,
            );
            nodes.push(cell.layout(self.rects[i], ctx));
        }
        LayoutNode::new(self.id, "Companions", WidgetRole::Container, r).with_children(nodes)
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let t = ctx.theme;
        for ((name, cell), r) in self.cells.iter().zip(&self.rects) {
            cell.paint(c, ctx);
            if !name.is_empty() {
                let w = font::measure_text(name, t.type_scale.meta, FontWeight::Regular).width;
                c.draw_text(
                    name,
                    Point::new(r.center().x - w * 0.5, r.bottom() + t.spacing.s1),
                    t.type_scale.meta,
                    FontWeight::Regular,
                    t.palette.muted,
                );
            }
        }
    }
    fn handle_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        self.cells.iter_mut().fold(EventResponse::IGNORED, |r, c| {
            r.merge(c.1.handle_event(e, ctx))
        })
    }
}

const NAMES: [&str; 6] = ["Juniper", "Marlow", "Wisp", "Lumen", "Hazel", "Cobble"];

fn state_named(name: &str) -> Option<CompanionState> {
    CompanionState::ALL
        .into_iter()
        .find(|s| s.label().to_lowercase().starts_with(name))
}

fn run_for(w: &mut dyn Widget, ms: f32, ctx: &UiContext<'_>) {
    let mut left = ms;
    while left > 0. {
        let dt = left.min(1000. / 60.);
        w.handle_event(&Event::Tick { dt_ms: dt }, ctx);
        left -= dt;
    }
}

fn strip(what: &str, ctx: &UiContext<'_>) -> Sheet {
    let mut cells: Vec<(String, Box<dyn Widget>)> = Vec::new();
    for species in Species::ALL {
        for step in 0..8 {
            let mut w = Companion::new(NAMES[species as usize])
                .with_species(species)
                .with_caption(false);
            w.layout(Rect::new(0., 0., 96., 96.), ctx);
            let at = match what {
                "pet" => {
                    w.handle_event(
                        &Event::PointerDown {
                            pos: Point::new(48., 48.),
                            button: MouseButton::Left,
                            modifiers: Modifiers::default(),
                        },
                        ctx,
                    );
                    run_for(&mut w, 120., ctx);
                    w.handle_event(
                        &Event::PointerUp {
                            pos: Point::new(48., 48.),
                            button: MouseButton::Left,
                            modifiers: Modifiers::default(),
                        },
                        ctx,
                    );
                    step as f32 * 140.
                }
                "wake" => {
                    w = w.with_state(CompanionState::Asleep);
                    run_for(&mut w, 1_000., ctx);
                    w.set_state(CompanionState::Waiting);
                    step as f32 * 40.
                }
                "look" => {
                    let a = step as f32 / 8. * std::f32::consts::TAU;
                    w.look_at(Some(Point::new(48. + 200. * a.cos(), 48. + 200. * a.sin())));
                    w.layout(Rect::new(0., 0., 96., 96.), ctx);
                    400.
                }
                _ => {
                    w = w.with_state(state_named(what).unwrap_or_default());
                    step as f32 * 170.
                }
            };
            run_for(&mut w, at, ctx);
            cells.push((format!("{at:.0} ms"), Box::new(w)));
        }
    }
    Sheet::new(8, cells)
}

type Cell = (String, Box<dyn Widget>);

fn cell(name: &str, w: impl Widget + 'static) -> Cell {
    (name.to_owned(), Box::new(w))
}

/// The crew of the pictures, at work.
fn crew() -> CompanionCrew {
    CompanionCrew::new([
        CrewMember::new("plan", NAMES[0])
            .with_species(Species::Sprout)
            .with_state(CompanionState::Thinking)
            .with_status("Planning"),
        CrewMember::new("read", NAMES[1])
            .with_species(Species::Moth)
            .with_state(CompanionState::Listening),
        CrewMember::new("write", NAMES[2])
            .with_species(Species::Puff)
            .with_state(CompanionState::Working)
            .with_status("Writing tests"),
        CrewMember::new("check", NAMES[3])
            .with_species(Species::Glimmer)
            .with_state(CompanionState::Waiting),
        CrewMember::new("ship", NAMES[4])
            .with_species(Species::Tuft)
            .with_state(CompanionState::Asleep),
    ])
    .with_selected("write")
}

fn bubble(name: usize, state: CompanionState, text: &str) -> CompanionBubble {
    let mut b = CompanionBubble::new(
        Companion::new(NAMES[name])
            .with_species(Species::ALL[name])
            .with_state(state),
    );
    b.say(text);
    b
}

/// Widgets of one phase each, eight in a row, for [`strip`].
fn moments(what: &str, ctx: &UiContext<'_>) -> Option<(Sheet, u32, u32)> {
    let mut cells: Vec<Cell> = Vec::new();
    let caption = |ms: f32| format!("{ms:.0} ms");
    let (columns, width, height) = match what {
        "bubble" => {
            for step in 0..8 {
                let mut w =
                    CompanionBubble::new(Companion::new(NAMES[0]).with_species(Species::Sprout))
                        .with_answers(["Yes, ship it", "Show me first"]);
                w.say("All tests pass. Shall I open the pull request now?");
                let area = Rect::new(0., 0., 300., 200.);
                w.layout(area, ctx);
                let at = step as f32 * 260.;
                run_for(&mut w, at, ctx);
                cells.push((caption(at), Box::new(w)));
            }
            (2, 760, 860)
        }
        "hand-off" => {
            for step in 0..8 {
                let mut w = crew();
                w.hand_off("plan", "write", "Test plan");
                w.layout(Rect::new(0., 0., 660., 200.), ctx);
                let at = step as f32 * 130.;
                run_for(&mut w, at, ctx);
                cells.push((caption(at), Box::new(w)));
            }
            (2, 1300, 860)
        }
        "duck" | "cover" => {
            for step in 0..8 {
                let mut w = CompanionPeek::new(
                    NAMES[4],
                    TextBox::new()
                        .with_label("Message")
                        .with_placeholder("Password"),
                )
                .with_species(Species::ALL[step % 2 * 4])
                .with_position(0.5);
                w.layout(Rect::new(0., 0., 200., 90.), ctx);
                if what == "duck" {
                    w.set_ducked(true);
                } else {
                    w.set_eyes_covered(true);
                }
                w.handle_event(&Event::Wake, ctx);
                let at = (step / 2) as f32 * 60.;
                run_for(&mut w, at, ctx);
                cells.push((caption(at), Box::new(w)));
            }
            (4, 960, 300)
        }
        "react" => {
            // The gesture each reaction makes when it is chosen.
            for kind in Reaction::ALL {
                for step in 0..8 {
                    let mut w = ReactionPicker::new([kind]).with_names(false);
                    let size = w.measure(Constraints::loose(Size::new(100., 60.)), ctx);
                    w.layout(Rect::new(0., 0., size.width, size.height), ctx);
                    let pos = Point::new(size.width * 0.5, size.height * 0.5);
                    for event in [
                        Event::PointerDown {
                            pos,
                            button: MouseButton::Left,
                            modifiers: Modifiers::default(),
                        },
                        Event::PointerUp {
                            pos,
                            button: MouseButton::Left,
                            modifiers: Modifiers::default(),
                        },
                    ] {
                        w.handle_event(&event, ctx);
                    }
                    let at = step as f32 * 66.;
                    run_for(&mut w, at, ctx);
                    cells.push((caption(at), Box::new(w)));
                }
            }
            (8, 720, 800)
        }
        "burst" => {
            for kind in Reaction::ALL {
                for step in 0..8 {
                    let mut w = ReactionBurst::new(Sheet::sized(110., 110.));
                    w.layout(Rect::new(0., 0., 110., 110.), ctx);
                    w.burst(kind, Point::new(55., 75.), 11);
                    let at = step as f32 * 120.;
                    run_for(&mut w, at, ctx);
                    cells.push((caption(at), Box::new(w)));
                }
            }
            (8, 1000, 1400)
        }
        "celebrate" => {
            for agent in [false, true] {
                for step in 0..8 {
                    let mut w = Celebration::new("Release is out")
                        .with_detail("All 214 checks passed")
                        .with_seed(4);
                    if agent {
                        w = w.with_agent(NAMES[4]);
                    }
                    w.layout(Rect::new(0., 0., 300., 260.), ctx);
                    let at = step as f32 * 210.;
                    run_for(&mut w, at, ctx);
                    cells.push((caption(at), Box::new(w)));
                }
            }
            (4, 1240, 1200)
        }
        "mood" => {
            for scale in [MoodScale::Confidence, MoodScale::Load] {
                for step in 0..8 {
                    let mut w = MoodMeter::new(scale, 0.05);
                    w.layout(Rect::new(0., 0., 220., 44.), ctx);
                    w.set_value(0.95);
                    let at = step as f32 * 34.;
                    run_for(&mut w, at, ctx);
                    cells.push((caption(at), Box::new(w)));
                }
            }
            (4, 1040, 360)
        }
        _ => return None,
    };
    Some((Sheet::new(columns, cells), width, height))
}

fn sheet(view: &str) -> (Sheet, u32, u32) {
    match view {
        "bubbles" => {
            let long = "I read the three reports you sent. Two of them agree on the cause: the \
                        cache is cleared too early. The third one was written before the fix, so \
                        I left it out. Do you want the short version for the team, or every step \
                        with its source?";
            (
                Sheet::new(
                    2,
                    vec![
                        cell(
                            "",
                            bubble(0, CompanionState::Waiting, "Shall I open the pull request?")
                                .with_answers(["Yes, ship it", "Show me first", "Not now"]),
                        ),
                        cell("", bubble(4, CompanionState::Happy, "Done!")),
                        cell(
                            "",
                            bubble(3, CompanionState::Speaking, long)
                                .with_answers(["Short version", "Every step"]),
                        ),
                        cell("", {
                            let mut b = CompanionBubble::new(
                                Companion::new(NAMES[1])
                                    .with_species(Species::Moth)
                                    .with_state(CompanionState::Thinking),
                            );
                            b.begin();
                            b
                        }),
                        cell(
                            "",
                            bubble(
                                5,
                                CompanionState::Sorry,
                                "I could not reach the server. Nothing was changed.",
                            )
                            .with_answers(["Try again"]),
                        ),
                        cell(
                            "",
                            bubble(
                                2,
                                CompanionState::Confused,
                                "Two files are called notes.md. Which one do you mean?",
                            )
                            .with_answers(["docs/notes.md", "src/notes.md"]),
                        ),
                    ],
                ),
                900,
                640,
            )
        }
        "crew" => (
            Sheet::new(
                1,
                vec![
                    cell("", crew()),
                    cell("", {
                        let mut w = crew();
                        w.hand_off("plan", "write", "Test plan");
                        w
                    }),
                    cell("", CompanionCrew::new([])),
                ],
            ),
            760,
            760,
        ),
        "peek" => (
            Sheet::new(
                2,
                Species::ALL
                    .into_iter()
                    .enumerate()
                    .map(|(i, species)| {
                        let states = [
                            CompanionState::Idle,
                            CompanionState::Thinking,
                            CompanionState::Happy,
                            CompanionState::Working,
                            CompanionState::Speaking,
                            CompanionState::Asleep,
                        ];
                        cell(
                            states[i].label(),
                            CompanionPeek::new(
                                NAMES[i],
                                TextBox::new()
                                    .with_label("Message")
                                    .with_placeholder("Message your agent"),
                            )
                            .with_species(species)
                            .with_state(states[i]),
                        )
                    })
                    .chain(Species::ALL.into_iter().enumerate().map(|(i, species)| {
                        cell(
                            "Not looking",
                            CompanionPeek::new(
                                NAMES[i],
                                TextBox::new()
                                    .with_label("Message")
                                    .with_placeholder("Password"),
                            )
                            .with_species(species)
                            .with_position(0.5)
                            .with_eyes_covered(true),
                        )
                    }))
                    .collect(),
            ),
            760,
            900,
        ),
        "mood" => (
            Sheet::new(
                2,
                (0..5)
                    .flat_map(|step| {
                        [MoodScale::Confidence, MoodScale::Load]
                            .map(|scale| cell("", MoodMeter::new(scale, step as f32 * 0.22 + 0.06)))
                    })
                    .chain([
                        cell(
                            "",
                            MoodMeter::new(MoodScale::Confidence, 0.72)
                                .with_reasons([
                                    MoodReason::up("Three sources agree"),
                                    MoodReason::down("The newest one is from last spring"),
                                ])
                                .with_open(true),
                        ),
                        cell(
                            "",
                            MoodMeter::new(MoodScale::Load, 0.93)
                                .with_reasons([MoodReason::up("Six tasks wait")]),
                        ),
                    ])
                    .collect(),
            ),
            760,
            900,
        ),
        "celebration" => (
            Sheet::new(
                2,
                vec![
                    cell(
                        "",
                        Celebration::new("Release is out")
                            .with_detail("All 214 checks passed")
                            .with_action("Open the notes")
                            .settled(),
                    ),
                    cell(
                        "",
                        Celebration::new("Inbox is empty")
                            .with_agent(NAMES[0])
                            .with_detail("48 messages sorted in four minutes")
                            .settled(),
                    ),
                ],
            ),
            800,
            420,
        ),
        "reactions" => (
            Sheet::new(
                1,
                vec![
                    cell("", ReactionPicker::new(Reaction::ALL).with_names(false)),
                    cell("", ReactionPicker::new(Reaction::ALL)),
                    cell(
                        "",
                        ReactionPicker::new(Reaction::ALL)
                            .with_count(Reaction::Love, 3, true)
                            .with_count(Reaction::Looking, 1, false)
                            .with_count(Reaction::Cheer, 1_204, false),
                    ),
                ],
            ),
            760,
            440,
        ),
        "species" => (
            Sheet::new(
                10,
                Species::ALL
                    .into_iter()
                    .flat_map(|species| {
                        CompanionState::ALL.map(|state| {
                            let w: Box<dyn Widget> = Box::new(
                                Companion::new(NAMES[species as usize])
                                    .with_species(species)
                                    .with_state(state),
                            );
                            (String::new(), w)
                        })
                    })
                    .collect(),
            ),
            1240,
            880,
        ),
        "sizes" => (
            Sheet::new(
                4,
                Species::ALL
                    .into_iter()
                    .flat_map(|species| {
                        [
                            CompanionSize::Xs,
                            CompanionSize::Sm,
                            CompanionSize::Md,
                            CompanionSize::Lg,
                        ]
                        .map(|size| {
                            let w: Box<dyn Widget> = Box::new(
                                Companion::new(NAMES[species as usize])
                                    .with_species(species)
                                    .with_size(size)
                                    .with_state(CompanionState::Thinking),
                            );
                            (String::new(), w)
                        })
                    })
                    .collect(),
            ),
            900,
            1400,
        ),
        _ => (
            Sheet::new(
                5,
                CompanionState::ALL
                    .into_iter()
                    .enumerate()
                    .map(|(i, state)| {
                        let w: Box<dyn Widget> = Box::new(
                            Companion::new(NAMES[i % 6])
                                .with_species(Species::ALL[i % 6])
                                .with_size(CompanionSize::Lg)
                                .with_state(state),
                        );
                        (String::new(), w)
                    })
                    .collect(),
            ),
            1000,
            480,
        ),
    }
}

/// What the command line asked for.
#[derive(Clone, Default)]
struct Options {
    view: String,
    strip: Option<String>,
    light: bool,
    compact: bool,
    reduced: bool,
    preset: usize,
}
impl Options {
    fn theme(&self) -> Theme {
        ThemeSelection {
            preset_index: self.preset,
            mode: if self.light {
                ThemeMode::Light
            } else {
                ThemeMode::Dark
            },
            reduced_motion: self.reduced,
            ..ThemeSelection::default()
        }
        .build_theme()
    }
    fn root(&self, theme: &Theme) -> (Sheet, u32, u32) {
        let (root, width, height) = match &self.strip {
            Some(what) => {
                let ctx = UiContext {
                    theme,
                    focused: None,
                    scale_factor: 2.,
                    compact: self.compact,
                    focus_visible: false,
                };
                moments(what, &ctx).unwrap_or_else(|| (strip(what, &ctx), 960, 780))
            }
            None => sheet(&self.view),
        };
        let tall = if self.compact && root.columns < 3 {
            height * 4
        } else {
            height
        };
        (root, if self.compact { 390 } else { width }, tall)
    }
    fn snapshot(&self, path: &str) -> std::io::Result<()> {
        let theme = self.theme();
        let (mut root, width, height) = self.root(&theme);
        if self.strip.is_none() {
            // Far enough in that everything has been said.
            root.start(400., &theme, self.compact);
            if self.view == "bubbles" {
                root.start(5_000., &theme, self.compact);
            }
        }
        let mut host = HeadlessHost::new(root, theme, width, height, 2., self.compact)
            .with_padding(Insets::all(16.));
        let findings = host.audit();
        assert!(findings.is_empty(), "{findings:#?}");
        host.render_to_png(path).map(|_| ())
    }
}

/// Time of one frame of `w` in its busiest second: event, layout and drawing at 2x, without the
/// window's own work. Prints the middle and the 95th percentile.
fn cost(name: &str, size: Size, mut w: impl Widget) {
    let theme = Theme::default_dark();
    let ctx = UiContext {
        theme: &theme,
        focused: None,
        scale_factor: 2.,
        compact: false,
        focus_visible: false,
    };
    let area = Rect::new(0., 0., size.width, size.height);
    w.layout(area, &ctx);
    let mut times = Vec::new();
    for _ in 0..54 {
        let start = std::time::Instant::now();
        let r = w.handle_event(&Event::Tick { dt_ms: 1000. / 60. }, &ctx);
        if r.needs_repaint {
            w.layout(area, &ctx);
            let mut scene = scene::SceneBuilder::new();
            let mut canvas = Canvas::record_scaled(&mut scene, size.width, size.height, 2.);
            w.paint(&mut canvas, &ctx);
            times.push(start.elapsed().as_secs_f32() * 1000.);
        }
    }
    times.sort_by(f32::total_cmp);
    let at = |part: f32| times.get((times.len() as f32 * part) as usize).copied();
    println!(
        "{name:<28} {:>4.0}x{:<4.0} {:>3} frames   middle {:.2} ms   95% {:.2} ms",
        size.width,
        size.height,
        times.len(),
        at(0.5).unwrap_or_default(),
        at(0.95).unwrap_or_default()
    );
}
fn costs() {
    for size in [CompanionSize::Sm, CompanionSize::Md, CompanionSize::Lg] {
        let w = Companion::new(NAMES[1])
            .with_species(Species::Moth)
            .with_size(size)
            .with_caption(false)
            .with_state(CompanionState::Thinking);
        let side = [32., 48., 96., 160.][size as usize];
        cost("Companion", Size::new(side, side), w);
    }
    cost(
        "CompanionBubble",
        Size::new(420., 160.),
        bubble(0, CompanionState::Speaking, &"All tests pass. ".repeat(8)),
    );
    let mut five = crew();
    five.hand_off("plan", "write", "Test plan");
    cost("CompanionCrew, five", Size::new(660., 200.), five);
    cost(
        "CompanionPeek",
        Size::new(320., 90.),
        CompanionPeek::new(NAMES[0], TextBox::new().with_label("Message"))
            .with_state(CompanionState::Thinking),
    );
    let mut stage = ReactionBurst::new(Sheet::sized(160., 160.));
    stage.burst(Reaction::Cheer, Point::new(80., 110.), 3);
    cost("ReactionBurst, one", Size::new(160., 160.), stage);
    let mut stage = ReactionBurst::new(Sheet::sized(160., 160.));
    for n in 0..6 {
        stage.burst(Reaction::ALL[n], Point::new(80., 110.), n as u64);
    }
    cost("ReactionBurst, six", Size::new(160., 160.), stage);
    cost(
        "Celebration",
        Size::new(384., 260.),
        Celebration::new("Release is out"),
    );
    cost(
        "Celebration with agent",
        Size::new(384., 260.),
        Celebration::new("Release is out").with_agent(NAMES[4]),
    );
    let mut meter = MoodMeter::new(MoodScale::Confidence, 0.);
    meter.set_value(1.);
    cost("MoodMeter", Size::new(240., 44.), meter);
}

/// Every picture of this example, drawn at the same time.
fn all(folder: &str) -> std::io::Result<()> {
    let mut jobs = Vec::new();
    for light in [false, true] {
        let mode = if light { "light" } else { "dark" };
        for view in [
            "states",
            "species",
            "sizes",
            "bubbles",
            "crew",
            "peek",
            "mood",
            "reactions",
            "celebration",
        ] {
            let options = Options {
                view: view.into(),
                light,
                ..Options::default()
            };
            jobs.push((
                format!("{folder}/companions-{view}-{mode}.png"),
                options.clone(),
            ));
            if !matches!(view, "states" | "species" | "sizes") {
                let options = Options {
                    compact: true,
                    ..options
                };
                jobs.push((
                    format!("{folder}/companions-{view}-{mode}-phone.png"),
                    options,
                ));
            }
        }
    }
    for what in [
        "listening",
        "thinking",
        "working",
        "talking",
        "waiting",
        "happy",
        "asleep",
        "pet",
        "wake",
        "look",
        "bubble",
        "hand-off",
        "duck",
        "cover",
        "react",
        "burst",
        "celebrate",
        "mood",
    ] {
        let options = Options {
            strip: Some(what.into()),
            light: true,
            ..Options::default()
        };
        jobs.push((format!("{folder}/companions-strip-{what}.png"), options));
    }
    std::thread::scope(|scope| {
        let threads: Vec<_> = jobs
            .iter()
            .map(|(path, options)| scope.spawn(move || options.snapshot(path)))
            .collect();
        threads.into_iter().try_for_each(|t| {
            t.join()
                .unwrap_or_else(|_| Err(std::io::Error::other("failed")))
        })
    })
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args().skip(1);
    let mut options = Options {
        view: "states".into(),
        ..Options::default()
    };
    let mut snapshot = None;
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--snapshot" => snapshot = Some(args.next().ok_or("Missing PNG path")?),
            "--all" => return Ok(all(&args.next().ok_or("Missing folder")?)?),
            "--cost" => {
                costs();
                return Ok(());
            }
            "--view" => options.view = args.next().ok_or("Missing view")?,
            "--strip" => options.strip = Some(args.next().ok_or("Missing movement")?),
            "--light" => options.light = true,
            "--compact" => options.compact = true,
            "--reduced" => options.reduced = true,
            "--preset" => options.preset = args.next().ok_or("Missing preset")?.parse()?,
            _ => return Err(format!("Unknown argument {arg}").into()),
        }
    }
    match snapshot {
        Some(path) => options.snapshot(&path)?,
        None => {
            let theme = options.theme();
            let (root, width, height) = options.root(&theme);
            run_window(
                WindowConfig::desktop("Companions", width, height, theme),
                root,
            )?;
        }
    }
    Ok(())
}
