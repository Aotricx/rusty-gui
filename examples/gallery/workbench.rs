//! Working samples of the widgets for people who work with models. `ai_workbench.rs` shows the
//! same ones. A script stands in for the model behind each of them.
use rusty_gui::{scene::ImageData, *};
use std::sync::{Arc, OnceLock};

/// Time since the last thing the person asked for, while the script has something left to do.
#[derive(Default)]
pub struct Script {
    pub ms: f32,
    pub running: bool,
    done: usize,
}
impl Script {
    fn start(&mut self) {
        *self = Self {
            running: true,
            ..Self::default()
        };
    }
    /// How many steps of `every` milliseconds came due since the last call, up to `of` in all.
    fn due(&mut self, every: f32, of: usize) -> std::ops::Range<usize> {
        let now = ((self.ms / every) as usize).min(of);
        let from = std::mem::replace(&mut self.done, now);
        if now == of {
            self.running = false;
        }
        from..now
    }
}

/// A widget with the script that answers it.
pub struct Live<W> {
    pub widget: W,
    pub script: Script,
    play: fn(&mut W, &mut Script) -> bool,
}
impl<W: Widget> Live<W> {
    pub(super) fn new(widget: W, play: fn(&mut W, &mut Script) -> bool) -> Self {
        Self {
            widget,
            script: Script::default(),
            play,
        }
    }
    fn running(mut self) -> Self {
        self.script.start();
        self
    }
    fn after(&mut self, mut r: EventResponse) -> EventResponse {
        r.needs_repaint |= (self.play)(&mut self.widget, &mut self.script);
        r.request_tick |= self.script.running;
        r
    }
}
impl<W: Widget> Widget for Live<W> {
    fn id(&self) -> WidgetId {
        self.widget.id()
    }
    fn measure(&self, c: Constraints, ctx: &UiContext<'_>) -> Size {
        self.widget.measure(c, ctx)
    }
    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        self.widget.layout(r, ctx)
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        self.widget.paint(c, ctx);
    }
    fn wants_tick(&self) -> bool {
        self.script.running || self.widget.wants_tick()
    }
    fn ime_cursor_rect(&self, ctx: &UiContext<'_>) -> Option<Rect> {
        self.widget.ime_cursor_rect(ctx)
    }
    fn handle_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        if let (Event::Tick { dt_ms }, true) = (e, self.script.running) {
            self.script.ms += dt_ms;
        }
        let r = self.widget.handle_event(e, ctx);
        self.after(r)
    }
    fn handle_accessibility_action(
        &mut self,
        id: WidgetId,
        action: &AccessAction,
        ctx: &UiContext<'_>,
    ) -> EventResponse {
        let r = self.widget.handle_accessibility_action(id, action, ctx);
        self.after(r)
    }
}

const LOCK: &str = "Take a lock around the token cache while it refreshes. The second caller waits a few milliseconds and then reads the fresh token.\n\nIt is the smallest change and keeps every caller as it is.";
const QUEUE: &str = "Send every refresh through a queue. The second caller waits a few milliseconds and then reads the fresh token.\n\nIt is easier to test, but every caller has to change.";

pub fn compare() -> Live<ResponseCompare> {
    let widget = ResponseCompare::new(vec![
        ComparedAnswer::new("a", "Swift 3")
            .with_text(LOCK)
            .with_duration_ms(1800)
            .with_cost(0.0042),
        ComparedAnswer::new("b", "Atlas Large")
            .with_text(QUEUE)
            .with_duration_ms(6400)
            .with_cost(0.0213),
    ])
    .with_prompt("Two sessions refresh the same token at once. How do I fix it?");
    Live::new(widget, |w, script| {
        let mut changed = false;
        while let Some(event) = w.take_event() {
            changed = true;
            match event {
                CompareEvent::Retry(id) => {
                    w.set_state(&id, AnswerState::Waiting);
                    script.start();
                }
                CompareEvent::Stop(id) => w.set_state(&id, AnswerState::Stopped),
                CompareEvent::Voted(_) => {}
            }
        }
        if script.running {
            let words: Vec<&str> = QUEUE.split_inclusive(' ').collect();
            for i in script.due(70., words.len()) {
                w.set_state("b", AnswerState::Writing);
                w.push_text("b", words[i]);
                changed = true;
            }
            if !script.running {
                w.set_state("b", AnswerState::Done);
                w.set_usage("b", 6400, 0.0213);
            }
        }
        changed
    })
}
/// The second answer is being written.
pub fn compare_writing() -> Live<ResponseCompare> {
    let mut live = compare().running();
    live.widget.set_state("b", AnswerState::Waiting);
    live
}
pub fn compare_four() -> Live<ResponseCompare> {
    let mut live = compare();
    live.widget = ResponseCompare::new(vec![
        ComparedAnswer::new("a", "Swift 3")
            .with_text(LOCK)
            .with_duration_ms(1800)
            .with_cost(0.0042),
        ComparedAnswer::new("b", "Atlas Large")
            .with_text("Send every refresh through a queue. The second")
            .with_state(AnswerState::Writing),
        ComparedAnswer::new("c", "Pico")
            .with_state(AnswerState::Failed("The model is overloaded.".into())),
        ComparedAnswer::new("d", "Nova").with_state(AnswerState::Waiting),
    ]);
    live
}

pub fn tokens() -> TokenView {
    let t = ScoredToken::new;
    TokenView::new(vec![
        t("The", 0.97),
        t(" ferry", 0.93),
        t(" to", 0.99),
        t(" the", 0.96),
        t(" island", 0.88).with_alternatives([(" north", 0.07), (" harbor", 0.03)]),
        t(" leaves", 0.64).with_alternatives([
            (" departs", 0.27),
            (" runs", 0.05),
            (" sails", 0.02),
        ]),
        t(" at", 0.92),
        t(" 7", 0.31).with_alternatives([(" 8", 0.29), (" 6", 0.18), (" noon", 0.09)]),
        t(":", 0.95),
        t("40", 0.22).with_alternatives([("15", 0.21), ("30", 0.2), ("00", 0.16)]),
        t(" from", 0.71).with_alternatives([(" in", 0.14), (" every", 0.09)]),
        t(" the", 0.98),
        t(" old", 0.42).with_alternatives([(" north", 0.3), (" main", 0.17)]),
        t(" pier", 0.9).with_alternatives([(" harbor", 0.06)]),
        t(".", 0.96),
        t(" Bring", 0.55).with_alternatives([(" Tickets", 0.24), (" The", 0.11)]),
        t(" a", 0.81).with_alternatives([(" cash", 0.1)]),
        t(" warm", 0.37).with_alternatives([(" rain", 0.33), (" light", 0.12)]),
        t(" jacket", 0.94),
        t(",", 0.66).with_alternatives([(".", 0.3)]),
        t(" the", 0.52).with_alternatives([(" it", 0.31), (" as", 0.08)]),
        t(" crossing", 0.58).with_alternatives([(" deck", 0.24), (" wind", 0.1)]),
        t(" is", 0.79),
        t(" cold", 0.47).with_alternatives([(" windy", 0.38), (" rough", 0.08)]),
        t(" even", 0.61).with_alternatives([(" in", 0.28)]),
        t(" in", 0.99),
        t(" June", 0.44).with_alternatives([(" summer", 0.41), (" July", 0.1)]),
        t(".", 0.98),
    ])
    .with_branching(true)
}

pub fn template() -> PromptTemplate {
    PromptTemplate::new(
        "Write a {{tone}} reply to {{name}} about {{topic}} in at most {{words}} words. End with one question that helps {{name}} decide.",
    )
    .with_title("Reply to a guest")
    .with_variable(
        PromptVariable::new("tone")
            .with_label("Tone")
            .with_choices(["friendly", "formal", "short"])
            .with_value("friendly"),
    )
    .with_variable(
        PromptVariable::new("name")
            .with_label("Guest")
            .with_hint("The first name is enough")
            .with_value("Ada"),
    )
    .with_variable(
        PromptVariable::new("topic")
            .with_label("Topic")
            .with_hint("What the guest asked about")
            .with_max_chars(60),
    )
    .with_variable(
        PromptVariable::new("words")
            .with_label("Length")
            .with_number(20, 400)
            .with_value("120"),
    )
}

pub fn memory() -> MemoryList {
    MemoryList::new(vec![
        MemoryEntry::new("style", "Prefers short answers with the result first")
            .with_source("You said so")
            .with_age("3 weeks ago")
            .with_excerpt("Please start with the answer, I read the rest when I need it.")
            .with_pinned(true),
        MemoryEntry::new("trip", "Travels to Lisbon from May 4 to May 11")
            .with_source("Chat about flights")
            .with_age("2 days ago")
            .with_excerpt("I land on the fourth and fly home on the eleventh."),
        MemoryEntry::new("food", "Does not eat shellfish")
            .with_source("Chat about dinner plans")
            .with_age("5 days ago")
            .with_excerpt("No shrimp or mussels for me, please."),
        MemoryEntry::new(
            "code",
            "The Atlas project is written in Rust and has no outside packages",
        )
        .with_source("Read in the project")
        .with_age("Yesterday"),
    ])
    .with_title("What the assistant remembers")
}

/// One of four pictures of a lighthouse, mixed once however often it is shown.
fn lighthouse(variant: usize) -> Option<Arc<ImageData>> {
    static MADE: [OnceLock<Option<Arc<ImageData>>>; 4] = [const { OnceLock::new() }; 4];
    MADE[variant % 4]
        .get_or_init(|| mix_lighthouse(variant % 4))
        .clone()
}

/// Mixes a scene pixel by pixel: sky, sun, sea, rock and the lighthouse with its beam.
fn mix_lighthouse(variant: usize) -> Option<Arc<ImageData>> {
    let (w, h) = (640_usize, 400_usize);
    // How much of a pixel lies inside an edge, from the distance in picture heights.
    let inside = |d: f32| (d * h as f32 + 0.5).clamp(0., 1.);
    let wide = w as f32 / h as f32;
    let hex = |s: &str| Color::from_hex(s).unwrap_or(Color::WHITE);
    let [top, low, sea, rock] = [
        ["#27315f", "#f2a07b", "#33507f", "#1d2338"],
        ["#0f1b3d", "#6d7fc0", "#1c3160", "#0c1226"],
        ["#5b3f77", "#ffc98a", "#6a4c86", "#2a1d3a"],
        ["#3f7f9c", "#f6e3b8", "#2f7f8f", "#23414a"],
    ][variant % 4]
        .map(hex);
    let lamp = hex("#fff3c9");
    let red_paint = hex("#b8483f");
    let left = variant % 2 == 1;
    // Where each column is and where its shore begins.
    let columns: Vec<(f32, f32)> = (0..w)
        .map(|i| {
            let x = (i as f32 + 0.5) / w as f32;
            let x = if left { 1. - x } else { x };
            let shore = 0.72 - (x - 0.55).max(0.).powf(0.6) * 0.32 + (x * 70.).sin() * 0.006;
            (x, shore)
        })
        .collect();
    let mut px = Vec::with_capacity(w * h * 4);
    for j in 0..h {
        let y = (j as f32 + 0.5) / h as f32;
        let sky = top.mix(low, (y / 0.62).powf(1.6).min(1.));
        let (drift, layer) = ((y * 31.).sin() * 0.7, (y * 46. + variant as f32).sin());
        let land = rock.mix(sea, ((y - 0.8) * 1.2).clamp(0., 0.3));
        for &(x, shore) in &columns {
            let mut c = sky;
            // Long clouds, brighter toward the horizon.
            if y < 0.6 {
                let cloud = (x * 9. + drift).sin() * layer;
                if cloud > 0.45 {
                    c = c.mix(lamp, (cloud - 0.45) * 0.5 * (y / 0.6));
                }
            }
            let sun = ((x - 0.3) * 1.6).hypot(y - 0.56);
            c = c.mix(lamp, (0.5 - sun * 1.9).clamp(0., 0.5));
            c = c.mix(lamp, inside(0.055 - sun));
            if y > 0.62 {
                c = sea.mix(low, ((0.74 - y) * 4.).clamp(0., 0.6));
                let wave = (y * y * 190. + (x * 22. + y * 40.).sin() * 0.8).sin();
                let soft = |from: f32| ((wave - from) * 9.).clamp(0., 1.);
                let path = inside((0.05 + (y - 0.62) * 0.7 - (x - 0.3).abs()) * 0.2);
                c = c.mix(low, 0.25 * soft(0.8) * (1. - path));
                c = c.mix(lamp, 0.55 * soft(0.66) * path);
            }
            let lamp_at = (0.735, 0.235);
            let (dx, dy) = (lamp_at.0 - x, y - lamp_at.1);
            if dx > 0. && dy.abs() < 0.012 + dx * 0.16 && y < 0.62 {
                let edge = 1. - dy.abs() / (0.012 + dx * 0.16);
                c = c.mix(lamp, edge * 0.55 * (1. - dx * 1.2).max(0.));
            }
            c = c.mix(land, inside((x - 0.55) * wide) * inside(y - shore));
            let across = (x - 0.735).abs();
            if across > 0.1 {
                // Far from the tower, whose widest part is half of that.
                px.extend_from_slice(&[c.r, c.g, c.b, 255]);
                continue;
            }
            let half = 0.022 + (y - 0.28).max(0.) * 0.035;
            // A box of the tower: how far up, how far down and how wide.
            let part = |from: f32, to: f32, half: f32| {
                inside(y - from) * inside(to - y) * inside((half - across) * wide)
            };
            if (0.27..0.61).contains(&y) {
                let band = (y - 0.28) / 0.064;
                let turn = inside((band.fract() - 0.5).abs() * 0.064 - 0.032 + 0.5 / h as f32);
                let even = band.max(0.) as usize % 2 == 0;
                let red = if even { 1. - turn } else { turn };
                let paint = lamp.mix(red_paint, red);
                let paint = paint.mix(
                    rock,
                    (0.1 + (x - 0.735 + half) / half * 0.22).clamp(0., 0.6),
                );
                c = c.mix(paint, part(0.28, 0.6, half));
            }
            c = c.mix(rock, part(0.262, 0.28, 0.032));
            c = c.mix(lamp, part(0.21, 0.262, 0.016));
            c = c.mix(rock, part(0.17, 0.21, (y - 0.17) * 0.6));
            px.extend_from_slice(&[c.r, c.g, c.b, 255]);
        }
    }
    ImageData::new(w as u32, h as u32, px).map(Arc::new)
}

pub fn image() -> Live<ImageGeneration> {
    let widget = ImageGeneration::new("A lighthouse at dusk, seen from the water")
        .with_details("1536 by 960")
        .with_aspect(1.6)
        .with_steps(30)
        .with_pictures((0..4).filter_map(lighthouse).collect());
    Live::new(widget, |w, script| {
        let mut changed = false;
        while let Some(event) = w.take_event() {
            changed = true;
            match event {
                ImageGenerationEvent::Retry | ImageGenerationEvent::MoreLike(_) => {
                    w.set_state(ImageGenerationState::Drawing(0.));
                    script.start();
                }
                ImageGenerationEvent::Stop => {
                    w.set_state(ImageGenerationState::Stopped);
                    script.running = false;
                }
                ImageGenerationEvent::Selected(_) | ImageGenerationEvent::Use(_) => {}
            }
        }
        if script.running {
            for step in script.due(130., 30) {
                w.set_progress((step + 1) as f32 / 30.);
                changed = true;
            }
            if !script.running {
                w.finish((0..4).filter_map(lighthouse).collect());
            }
        }
        changed
    })
}
pub fn image_drawing() -> Live<ImageGeneration> {
    let mut live = image().running();
    live.widget.set_state(ImageGenerationState::Drawing(0.));
    live
}

pub fn evals() -> EvalBoard {
    let score = |v: f32, spread: f32, before: f32| {
        EvalScore::new(v)
            .with_interval(v - spread, (v + spread).min(1.))
            .with_baseline(before)
    };
    EvalBoard::new(["Swift 3", "Atlas Large"])
        .with_title("Support answers, June build")
        .with_cases(vec![
            EvalCase::new("refund", "Explains the refund rule")
                .with_group("Billing")
                .with_scores([score(0.93, 0.04, 0.9), score(0.97, 0.03, 0.95)]),
            EvalCase::new("invoice", "Finds the right invoice")
                .with_group("Billing")
                .with_question("Which invoice covers the May extension?")
                .with_scores([score(0.58, 0.08, 0.81), score(0.91, 0.05, 0.9)])
                .with_output(0, "Invoice 1042 covers the whole of May.")
                .with_output(1, "Invoice 1047, issued on May 20, covers the extension."),
            EvalCase::new("tone", "Stays polite with an angry guest")
                .with_group("Conversation")
                .with_scores([score(0.88, 0.05, 0.86), score(0.9, 0.04, 0.89)]),
            EvalCase::new("unsure", "Says so when it does not know")
                .with_group("Conversation")
                .with_scores([score(0.71, 0.09, 0.52), score(0.84, 0.06, 0.83)]),
            EvalCase::new("long", "Keeps the thread in a long chat")
                .with_group("Conversation")
                .with_scores([score(0.64, 0.12, 0.66), EvalScore::running()]),
        ])
        .with_open("invoice")
}

pub fn handoffs() -> Live<HandoffGraph> {
    use ActivityState::{Done, Queued, Working};
    let widget = HandoffGraph::new(
        vec![
            HandoffAgent::new("plan", "Planner")
                .with_task("Splits the work")
                .with_state(Done),
            HandoffAgent::new("build", "Builder")
                .with_task("Adds the lock")
                .with_state(Working),
            HandoffAgent::new("docs", "Writer")
                .with_task("Updates the guide")
                .with_state(Working),
            HandoffAgent::new("review", "Reviewer")
                .with_task("Waits for the patch")
                .with_state(Queued),
        ],
        vec![
            Handoff::new("plan", "build", "Lock plan").with_state(HandoffState::Accepted),
            Handoff::new("plan", "docs", "Outline").with_state(HandoffState::Accepted),
            Handoff::new("build", "review", "Patch").with_state(HandoffState::Passing),
            Handoff::new("docs", "review", "Guide text").with_state(HandoffState::Waiting),
        ],
    )
    .with_title("Fix the refresh race");
    Live::new(widget, |w, script| {
        let steps = script.due(4000., 4);
        let changed = !steps.is_empty();
        for step in steps {
            match step {
                0 => {
                    w.set_handoff_state("build", "review", HandoffState::Accepted);
                    w.set_agent("build", Done, "Added the lock");
                    w.set_agent("review", Working, "Reads the patch");
                }
                1 => {
                    w.push_handoff(Handoff::new("review", "build", "One missing test"));
                    w.set_agent("build", Working, "Adds a test");
                    w.set_agent("review", Queued, "Waits for the test");
                }
                2 => {
                    w.set_handoff_state("review", "build", HandoffState::Accepted);
                    w.set_handoff_state("docs", "review", HandoffState::Passing);
                    w.set_agent("docs", Done, "Updated the guide");
                }
                _ => {
                    w.set_handoff_state("docs", "review", HandoffState::Accepted);
                    w.set_agent("build", Done, "Added the test");
                    w.set_agent("review", Done, "Approved");
                }
            }
        }
        changed
    })
    .running()
}

/// Pictures of a small order page, as a tool that works on a screen returns them. Their text is
/// part of the picture: a browser build has no font to paint one with.
const SHOP: [&[u8]; 5] = [
    include_bytes!("shop/start.png"),
    include_bytes!("shop/orders.png"),
    include_bytes!("shop/typed.png"),
    include_bytes!("shop/found.png"),
    include_bytes!("shop/refunded.png"),
];
fn order_page(step: usize) -> Option<Arc<ImageData>> {
    static READ: [OnceLock<Option<Arc<ImageData>>>; 5] = [const { OnceLock::new() }; 5];
    READ.get(step)?
        .get_or_init(|| decode_image(SHOP[step]).ok().map(Arc::new))
        .clone()
}

pub fn steps() -> Live<ComputerSteps> {
    let shot = |action, page| {
        let step = ComputerStep::new(action);
        match order_page(page) {
            Some(image) => step.with_image(image),
            None => step,
        }
    };
    let widget = ComputerSteps::new(vec![
        shot(StepAction::Open("shop.example.com".into()), 0)
            .with_note("Start at the shop's own page."),
        shot(StepAction::Click("Orders".into()), 0).at(0.63, 0.052),
        shot(StepAction::Click("Search orders".into()), 1).at(0.2, 0.29),
        shot(StepAction::Type("A-1042".into()), 2)
            .with_note("The order number from the guest's message."),
        shot(StepAction::Press("Enter".into()), 3),
        shot(StepAction::Click("Refund".into()), 3)
            .at(0.877, 0.432)
            .with_note("You approved this refund."),
        shot(StepAction::Look, 4).with_note("The shop shows the order as refunded."),
    ])
    .with_title("Refund order A-1042");
    Live::new(widget, |w, _| {
        let mut changed = false;
        while let Some(event) = w.take_event() {
            if event == ComputerStepsEvent::Stop {
                w.set_running(false);
            }
            changed = true;
        }
        changed
    })
}
pub fn steps_live() -> Live<ComputerSteps> {
    let mut live = steps();
    live.widget.set_running(true);
    live.widget.select(5);
    live
}

pub fn retrieval() -> RetrievalView {
    let mut found = vec![
        Passage::new(
            "policy",
            "Refund policy",
            "A refund is paid within five working days to the card the order was paid with. Refund requests need the order number.",
        )
        .with_place("Section 2")
        .with_score(0.94)
        .with_use(PassageUse::Used(1)),
        Passage::new(
            "handbook",
            "Order handbook",
            "An order older than ninety days is refunded by hand. Ask a person at the desk to do it.",
        )
        .with_place("Page 14")
        .with_score(0.83)
        .with_use(PassageUse::Used(2)),
        Passage::new("old", "Refund policy, 2023", "A refund is paid within ten working days.")
            .with_place("Section 2")
            .with_score(0.88)
            .with_use(PassageUse::Read)
            .with_reason("Not used: a newer version of the same policy was found."),
        Passage::new("card", "Payments", "Card payments settle over night.")
            .with_score(0.61)
            .with_use(PassageUse::Read)
            .with_reason("Not used: it does not mention refunds."),
        Passage::new("gift", "Gift cards", "A gift card order cannot be paid out in cash.")
            .with_score(0.57)
            .with_use(PassageUse::Used(3)),
    ];
    for i in 0..19 {
        let score = 0.52 - i as f32 * 0.021;
        found.push(
            Passage::new(
                format!("p{i}"),
                format!("Help page {}", i + 1),
                "Opening hours and contact.",
            )
            .with_score(score),
        );
    }
    RetrievalView::new("How long does the refund for my order take?", found)
}

pub fn cost() -> Live<CostMeter> {
    let days = vec![
        1.8, 2.6, 3.1, 0.4, 0.2, 3.4, 3.9, 2.8, 4.4, 3.2, 0.6, 0.3, 4.1, 5.2, 4.6, 5.9,
    ];
    let widget = CostMeter::new("Spend in June", 75.)
        .with_days(days, 30)
        .with_day_labels((1..=30).map(|d| format!("Jun {d}")).collect())
        .with_part("Atlas Large", 28.1)
        .with_part("Swift 3", 11.9)
        .with_part("Web search", 4.8)
        .with_part("Pictures", 1.7);
    Live::new(widget, |w, script| {
        let mut changed = false;
        while let Some(event) = w.take_event() {
            changed = true;
            if event == CostEvent::ChangeLimit {
                // Each press offers the next plan.
                script.done = (script.done + 1) % 3;
                w.set_limit([75., 120., 40.][script.done]);
            }
        }
        changed
    })
}

pub fn catalog() -> ToolCatalog {
    let tool = CatalogTool::new;
    ToolCatalog::new(vec![
        tool("read", "Files", "Read file")
            .with_about("Reads a file of this project.")
            .with_permission(ToolPermission::Allow),
        tool("write", "Files", "Write file")
            .with_about("Creates a file or replaces what is in it.")
            .with_effect(ToolEffect::Changes),
        tool("delete", "Files", "Delete file")
            .with_about("Removes a file from the disk.")
            .with_effect(ToolEffect::Destroys)
            .with_permission(ToolPermission::Block)
            .with_locked("Set by your organization"),
        tool("search", "Web", "Search the web")
            .with_about("Sends the search words to a search service.")
            .with_effect(ToolEffect::Sends)
            .with_permission(ToolPermission::Allow),
        tool("form", "Web", "Open page")
            .with_about("Opens a page. Can now also fill in and send forms.")
            .with_effect(ToolEffect::Sends)
            .with_changed(true),
    ])
    .with_title("Tools for this chat")
}

/// Every sample by the name the example takes, in the order the gallery shows them.
#[allow(clippy::type_complexity)]
pub const SAMPLES: [(&str, fn() -> Box<dyn Widget>); 16] = [
    ("response-compare", || Box::new(compare())),
    ("token-view", || Box::new(tokens())),
    ("prompt-template", || Box::new(template())),
    ("computer-steps", || Box::new(steps())),
    ("confidence-gap", || {
        Box::new(
            MoodMeter::unknown(MoodScale::Confidence)
                .with_reasons([
                    MoodReason::down("The second survey is still in progress."),
                    MoodReason::up("All three stations reported today."),
                ])
                .with_open(true),
        )
    }),
    ("sentence-trail", || {
        Box::new(
            RetrievalView::new(
                "Where did the birds nest?",
                vec![
                    Passage::new(
                        "a",
                        "Shore log",
                        "We counted twelve nests above the tide line.",
                    )
                    .with_score(0.91)
                    .with_use(PassageUse::Used(1)),
                    Passage::new("b", "Forest log", "No nests this year.")
                        .with_use(PassageUse::Used(2)),
                ],
            )
            .with_claim("Twelve nests were found on the upper beach. [1]", [1]),
        )
    }),
    ("cost-meter", || Box::new(cost())),
    ("quota-window", || {
        let mut meter = QuotaWindow::new("Daily allowance").with_unit("actions");
        meter.set_usage(40, Some(50));
        meter.set_reset("in 3 hours · 16:00", ResetState::Current);
        Box::new(meter)
    }),
    ("retrieval-view", || Box::new(retrieval())),
    ("image-generation", || Box::new(image())),
    ("handoff-graph", || Box::new(handoffs())),
    ("eval-board", || Box::new(evals())),
    ("memory-list", || Box::new(memory())),
    ("answer-memory", || {
        let list = MemoryList::new(vec![
            MemoryEntry::new("slope", "Avoid steep paths")
                .with_source("Walking notes")
                .with_age("last spring")
                .with_excerpt("While my ankle heals, can we stay on level ground?"),
            MemoryEntry::new("water", "Prefer walks by the water")
                .with_source("Trip plans")
                .with_age("yesterday"),
            MemoryEntry::new("lunch", "Pack lunch for two"),
            MemoryEntry::new("train", "Take the early train"),
        ])
        .with_title("Why this route?")
        .with_answer(
            "Follow the flat towpath beside the river and skip the ridge.",
            ["slope", "water"],
        )
        .with_open("slope");
        Box::new(Live::new(list, |list, _| {
            match list.take_retry_without().as_deref() {
                Some("slope") => list.set_answer(
                    "Climb to the ridge for the view, then return along the river.",
                    ["water"],
                ),
                Some("water") => list.set_answer("Cross the meadow on the level path.", ["slope"]),
                _ => return false,
            }
            true
        }))
    }),
    ("tool-call", || {
        let mut call = ToolCall::new("Share", ToolState::Pending)
            .with_summary("North shore survey.pdf")
            .with_icon(IconName::File)
            .with_params([("Access", "Read only")]);
        call.set_not_run("The request expired.");
        Box::new(call)
    }),
    ("tool-catalog", || Box::new(catalog())),
];
