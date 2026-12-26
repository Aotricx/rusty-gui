//! Reuse of unchanged `Lazy` subtrees: targeted behaviour tests plus a seeded, randomized
//! differential test (candidate with reuse vs. reference without reuse and with a forced full
//! refresh every frame).
//!
//! Replay a failure with `SEED=<n> cargo test --test frame_reuse randomized`; widen the sweep
//! with `ITERATIONS=<seeds>` (and `STEPS=<events per seed>`).
#![allow(clippy::expect_used, clippy::unwrap_used)]
use rusty_gui::{
    core::{Invalidation, WindowId},
    error::LayoutError,
    event::{Event, Key, Modifiers, MouseButton},
    geometry::{Constraints, Point, Rect, Size},
    layout::{LayoutNode, WidgetRole},
    paint::Canvas,
    renderer::{CpuRenderer, CpuSurface, Renderer},
    runtime::{Application, ApplicationHost, FakeClock, ReactiveApp, RuntimeDriver, Task},
    scene::Damage,
    theme::Theme,
    tree::{DeclarativeWidget, Element, EventStatus, MessageSink, Tree},
    widget::{UiContext, Widget, WidgetId},
    widgets::{Button, Card, Component, Lazy, Scrollable, Switch, Text, TextBox},
};
use std::{
    any::{Any, TypeId},
    cell::{Cell, RefCell},
    time::Duration,
};

// ───────────────────────────── in-file PRNG ─────────────────────────────

struct Rng(u64);
impl Rng {
    fn new(seed: u64) -> Self {
        Self(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1)
    }
    fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n.max(1) as u64) as usize
    }
    fn chance(&mut self, percent: usize) -> bool {
        self.below(100) < percent
    }
    fn range(&mut self, lo: u32, hi: u32) -> u32 {
        lo + self.below((hi - lo + 1) as usize) as u32
    }
}

// ───────────────────────── generated declarative app ─────────────────────────

#[derive(Debug, Clone)]
enum Msg {
    Click(usize),
    Bump(usize),
    Dark(bool),
    Grow(usize),
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Kind {
    Button,
    Text,
    Switch,
    TextBox,
    Card,
    Scroll,
}

enum Spec {
    Leaf {
        kind: Kind,
        idx: usize,
    },
    Stack {
        id: usize,
        row: bool,
        kids: Vec<Spec>,
    },
    Lazy {
        id: usize,
        reads: Vec<usize>,
        body: Box<Spec>,
    },
}

fn generate(
    rng: &mut Rng,
    depth: u32,
    leaves: &mut usize,
    lazies: &mut usize,
    stacks: &mut usize,
) -> Spec {
    let roll = rng.below(100);
    if depth >= 3 || roll < 35 {
        let kind = [
            Kind::Button,
            Kind::Text,
            Kind::Switch,
            Kind::TextBox,
            Kind::Card,
            Kind::Scroll,
        ][rng.below(6)];
        *leaves += 1;
        return Spec::Leaf {
            kind,
            idx: *leaves - 1,
        };
    }
    if roll < 65 {
        let id = *lazies;
        *lazies += 1;
        let first = *leaves;
        let body = generate(rng, depth + 1, leaves, lazies, stacks);
        return Spec::Lazy {
            id,
            reads: (first..*leaves).collect(),
            body: Box::new(body),
        };
    }
    let n = 2 + rng.below(3);
    let row = depth > 0 && rng.chance(30);
    let id = *stacks;
    *stacks += 1;
    Spec::Stack {
        id,
        row,
        kids: (0..n)
            .map(|_| generate(rng, depth + 1, leaves, lazies, stacks))
            .collect(),
    }
}

thread_local! {
    static SEED: Cell<u64> = const { Cell::new(1) };
}

struct App {
    spec: Spec,
    vals: Vec<u32>,
    gaps: Vec<u32>,
    lazies: Vec<Lazy<Vec<u32>, Msg>>,
    dark: bool,
}

impl App {
    fn build(&self, spec: &Spec) -> Element<'static, Msg> {
        match spec {
            Spec::Leaf { kind, idx } => Element::new(Leaf {
                kind: *kind,
                idx: *idx,
                text: format!("Count {}", self.vals[*idx]),
            }),
            Spec::Stack { id, row, kids } => {
                // A spacer above every child: growing it moves everything below (and the
                // `Lazy` subtrees among it) without touching their descriptions.
                let mut children = Vec::new();
                for kid in kids {
                    children.push(Element::new(Gap(self.gaps[*id] as f32 * 6.)));
                    children.push(self.build(kid));
                }
                Element::new(Stack {
                    row: *row,
                    children,
                })
            }
            Spec::Lazy { id, reads, body } => {
                let key = reads.iter().map(|i| self.vals[*i]).collect();
                self.lazies[*id].view(key, || self.build(body))
            }
        }
    }
}

impl ReactiveApp for App {
    type Message = Msg;
    fn new() -> (Self, Task<Msg>) {
        let mut rng = Rng::new(SEED.with(Cell::get));
        let (mut leaves, mut lazies, mut stacks) = (0, 0, 1);
        let n = 3 + rng.below(3);
        let kids = (0..n)
            .map(|_| generate(&mut rng, 1, &mut leaves, &mut lazies, &mut stacks))
            .collect();
        let app = Self {
            spec: Spec::Stack {
                id: 0,
                row: false,
                kids,
            },
            vals: vec![0; leaves],
            gaps: vec![0; stacks],
            lazies: (0..lazies).map(|_| Lazy::default()).collect(),
            dark: true,
        };
        (app, Task::none())
    }
    fn update(&mut self, msg: Msg) -> Task<Msg> {
        match msg {
            Msg::Click(i) | Msg::Bump(i) => self.vals[i] += 1,
            Msg::Dark(dark) => self.dark = dark,
            Msg::Grow(i) => {
                let gap = &mut self.gaps[i];
                *gap = (*gap + 1) % 4;
            }
        }
        Task::none()
    }
    fn theme(&self, _: WindowId) -> Theme {
        if self.dark {
            Theme::default_dark()
        } else {
            Theme::default_light()
        }
    }
}
impl Application for App {
    fn view(&self, _: WindowId) -> Element<'_, Msg> {
        self.build(&self.spec)
    }
}

fn translate(node: &mut LayoutNode, dx: f32, dy: f32) {
    node.bounds.x += dx;
    node.bounds.y += dy;
    if let Some(content) = &mut node.content_bounds {
        content.x += dx;
        content.y += dy;
    }
    for child in &mut node.children {
        translate(child, dx, dy);
    }
}

/// Fixed-height, non-interactive spacer.
struct Gap(f32);
impl DeclarativeWidget<Msg> for Gap {
    fn tag(&self) -> TypeId {
        TypeId::of::<u8>()
    }
    fn size(&self) -> Size {
        Size::new(8., self.0)
    }
    fn layout(
        &self,
        t: &mut Tree,
        _: Constraints,
        _: &UiContext,
    ) -> Result<LayoutNode, LayoutError> {
        Ok(LayoutNode::new(
            t.id(),
            "Gap",
            WidgetRole::Container,
            Rect::new(0., 0., 8., self.0),
        ))
    }
    fn event(
        &self,
        _: &mut Tree,
        _: &LayoutNode,
        _: &Event,
        _: &UiContext,
        _: &mut dyn MessageSink<Msg>,
    ) -> EventStatus {
        EventStatus::Ignored
    }
    fn draw(&self, _: &Tree, _: &LayoutNode, _: &mut Canvas, _: &UiContext) {}
}

struct StackTag;
struct Stack<'a> {
    row: bool,
    children: Vec<Element<'a, Msg>>,
}
impl DeclarativeWidget<Msg> for Stack<'_> {
    fn tag(&self) -> TypeId {
        TypeId::of::<StackTag>()
    }
    fn children(&self) -> &[Element<'_, Msg>] {
        &self.children
    }
    fn size(&self) -> Size {
        Size::ZERO
    }
    fn layout(
        &self,
        t: &mut Tree,
        c: Constraints,
        ctx: &UiContext,
    ) -> Result<LayoutNode, LayoutError> {
        let id = t.id();
        let width = c.max_width.min(4000.);
        let gap = ctx.theme.spacing.s2;
        let n = self.children.len().max(1) as f32;
        let (mut x, mut y, mut w, mut h) = (0., 0., 0f32, 0f32);
        let mut nodes = Vec::new();
        for (child, tree) in self.children.iter().zip(t.children_mut()) {
            if self.row {
                let mut node =
                    child.layout(tree, Constraints::loose(Size::new(width / n, 400.)), ctx)?;
                translate(&mut node, x, 0.);
                x += node.bounds.width + gap;
                w = x;
                h = h.max(node.bounds.height);
                nodes.push(node);
            } else {
                let mut node =
                    child.layout(tree, Constraints::loose(Size::new(width, 400.)), ctx)?;
                translate(&mut node, 0., y);
                y += node.bounds.height + gap;
                w = w.max(node.bounds.width);
                h = y;
                nodes.push(node);
            }
        }
        let bounds = Rect::new(0., 0., w.max(width * f32::from(!self.row)), h);
        Ok(LayoutNode::new(id, "Stack", WidgetRole::Container, bounds).with_children(nodes))
    }
    fn event(
        &self,
        t: &mut Tree,
        l: &LayoutNode,
        e: &Event,
        ctx: &UiContext,
        out: &mut dyn MessageSink<Msg>,
    ) -> EventStatus {
        let mut captured = false;
        for ((child, tree), node) in self.children.iter().zip(t.children_mut()).zip(&l.children) {
            captured |= child.event(tree, node, e, ctx, out).is_captured();
        }
        if captured {
            EventStatus::Captured
        } else {
            EventStatus::Ignored
        }
    }
    fn draw(&self, t: &Tree, l: &LayoutNode, c: &mut Canvas, ctx: &UiContext) {
        for ((child, tree), node) in self.children.iter().zip(t.children()).zip(&l.children) {
            child.draw(tree, node, c, ctx);
        }
    }
    fn operate(&self, t: &mut Tree, l: &LayoutNode, op: &mut dyn rusty_gui::tree::WidgetOperation) {
        for ((child, tree), node) in self.children.iter().zip(t.children_mut()).zip(&l.children) {
            child.operate(tree, node, op);
        }
    }
}

enum W {
    Button(Button),
    Switch(Switch),
    TextBox(TextBox),
    Card(Card),
    Scroll(Scrollable<Card>),
    Text(Text),
}
impl W {
    fn new(kind: Kind, text: &str) -> Self {
        match kind {
            Kind::Button => Self::Button(Button::new("Press")),
            Kind::Switch => Self::Switch(Switch::new("Notify")),
            Kind::TextBox => {
                Self::TextBox(TextBox::new().with_value("Ada").with_placeholder("Name"))
            }
            Kind::Card => Self::Card(Card::new().with_title("Card").with_subtitle("Subtitle")),
            Kind::Scroll => Self::Scroll(
                Scrollable::new(
                    Card::new()
                        .with_title("Scrolling")
                        .with_footer_text("Footer"),
                )
                .with_content_size(Size::new(400., 300.)),
            ),
            Kind::Text => Self::Text(Text::new(text).with_tab_stop(true)),
        }
    }
    fn widget(&mut self) -> &mut dyn Widget {
        match self {
            Self::Button(w) => w,
            Self::Switch(w) => w,
            Self::TextBox(w) => w,
            Self::Card(w) => w,
            Self::Scroll(w) => w,
            Self::Text(w) => w,
        }
    }
    fn view(&self) -> &dyn Widget {
        match self {
            Self::Button(w) => w,
            Self::Switch(w) => w,
            Self::TextBox(w) => w,
            Self::Card(w) => w,
            Self::Scroll(w) => w,
            Self::Text(w) => w,
        }
    }
}
struct LeafState {
    w: W,
    text: String,
}
struct Leaf {
    kind: Kind,
    idx: usize,
    text: String,
}
impl DeclarativeWidget<Msg> for Leaf {
    fn tag(&self) -> TypeId {
        TypeId::of::<RefCell<LeafState>>()
    }
    fn state(&self) -> Box<dyn Any> {
        Box::new(RefCell::new(LeafState {
            w: W::new(self.kind, &self.text),
            text: self.text.clone(),
        }))
    }
    fn size(&self) -> Size {
        Size::ZERO
    }
    fn layout(
        &self,
        t: &mut Tree,
        c: Constraints,
        ctx: &UiContext,
    ) -> Result<LayoutNode, LayoutError> {
        let count = t.children().len();
        let Some(cell) = t.state::<RefCell<LeafState>>() else {
            return Err(LayoutError::TreeMismatch {
                expected: 1,
                actual: count,
            });
        };
        let mut st = cell.borrow_mut();
        if self.kind == Kind::Text && st.text != self.text {
            st.w = W::new(self.kind, &self.text);
            st.text = self.text.clone();
        }
        let size = if self.kind == Kind::Scroll {
            c.constrain(Size::new(c.max_width.min(220.), 90.))
        } else {
            st.w.widget()
                .measure(Constraints::loose(Size::new(c.max_width, 400.)), ctx)
        };
        Ok(st
            .w
            .widget()
            .layout(Rect::from_origin_size(Point::ZERO, size), ctx))
    }
    fn event(
        &self,
        t: &mut Tree,
        l: &LayoutNode,
        e: &Event,
        ctx: &UiContext,
        out: &mut dyn MessageSink<Msg>,
    ) -> EventStatus {
        let Some(cell) = t.state::<RefCell<LeafState>>() else {
            return EventStatus::Ignored;
        };
        let (response, clicked) = {
            let mut st = cell.borrow_mut();
            st.w.widget().layout(l.bounds, ctx);
            let response = st.w.widget().handle_event(e, ctx);
            let clicked = match &mut st.w {
                W::Button(b) => b.was_clicked(),
                _ => false,
            };
            (response, clicked)
        };
        if clicked {
            out.emit(Msg::Click(self.idx));
        }
        if response.needs_repaint {
            // Scrolling moves the content's layout nodes; everything else only repaints.
            t.mark_dirty(if self.kind == Kind::Scroll {
                Invalidation::ALL
            } else {
                Invalidation::PAINT
            });
        }
        t.request_tick(response.request_tick);
        if response.handled {
            EventStatus::Captured
        } else {
            EventStatus::Ignored
        }
    }
    fn draw(&self, t: &Tree, l: &LayoutNode, c: &mut Canvas, ctx: &UiContext) {
        if let Some(cell) = t.state::<RefCell<LeafState>>() {
            let mut st = cell.borrow_mut();
            st.w.widget().layout(l.bounds, ctx);
            st.w.view().paint(c, ctx);
        }
    }
}

// ───────────────────────────── differential driver ─────────────────────────────

fn host(seed: u64, reuse: bool) -> ApplicationHost<App> {
    SEED.with(|s| s.set(seed));
    let mut h = ApplicationHost::with_driver(
        WindowId::next(),
        RuntimeDriver::with_fake_clock(FakeClock::new()),
    );
    h.set_frame_reuse(reuse);
    h
}

fn shape(node: &LayoutNode, out: &mut String) {
    use std::fmt::Write;
    let _ = write!(
        out,
        "({} {:?} {:?} {:?} {:?} i{} {:?} {:?} {:?} {:?}",
        node.label,
        node.role,
        node.bounds,
        node.content_bounds,
        node.padding,
        node.interactive,
        node.contrast,
        node.semantics,
        node.overlap_policy,
        node.clip_policy
    );
    for child in &node.children {
        shape(child, out);
    }
    out.push(')');
}
fn focus_order(node: &LayoutNode, focused: Option<WidgetId>, out: &mut Vec<bool>) {
    if node.interactive {
        out.push(focused == Some(node.id));
    }
    for child in &node.children {
        focus_order(child, focused, out);
    }
}
fn interactive_centers(node: &LayoutNode, out: &mut Vec<Point>) {
    if node.interactive {
        out.push(node.bounds.center());
    }
    for child in &node.children {
        interactive_centers(child, out);
    }
}

#[derive(Clone, Copy, PartialEq)]
struct View {
    w: u32,
    h: u32,
    scale: f32,
    compact: bool,
}

fn pixels(h: &mut ApplicationHost<App>, v: View) -> Vec<u8> {
    let scene = h.scene(v.w, v.h, v.scale, v.compact).expect("scene");
    let mut surface = CpuSurface::new(v.w, v.h, v.scale);
    CpuRenderer::new()
        .render(&mut surface, &scene, &Damage::Full)
        .expect("render");
    surface.pixmap.data
}

/// Reference hosts with reuse off: `full` is force-refreshed before every comparison (the
/// ground truth for pixels), `plain` is never refreshed and so follows exactly the host's
/// own invalidation policy (the baseline for layout data such as contrast samples).
struct Pair {
    full: ApplicationHost<App>,
    plain: ApplicationHost<App>,
}
impl Pair {
    fn dispatch(&mut self, event: &Event) {
        self.full.dispatch(event);
        self.plain.dispatch(event);
    }
    fn send(&mut self, msg: Msg) {
        self.full.sender().send(msg.clone());
        self.plain.sender().send(msg);
        self.full.step();
        self.plain.step();
    }
    fn advance_time(&mut self, d: Duration) {
        self.full.advance_time(d);
        self.plain.advance_time(d);
    }
}

fn both(cand: &mut ApplicationHost<App>, refr: &mut Pair, event: &Event) {
    cand.dispatch(event);
    refr.dispatch(event);
}

fn run_seed(seed: u64, steps: usize, verify: bool) -> rusty_gui::tree::ReuseStats {
    let mut cand = host(seed, true);
    cand.set_reuse_verification(verify);
    let mut refr = Pair {
        full: host(seed, false),
        plain: host(seed, false),
    };
    let mut rng = Rng::new(seed ^ 0xABCD_EF01);
    let mut v = View {
        w: 320,
        h: 400,
        scale: 1.,
        compact: false,
    };
    let mods = Modifiers::default();
    let shift = Modifiers {
        shift: true,
        ..Modifiers::default()
    };
    let mut log: Vec<String> = Vec::new();
    for step in 0..steps {
        let action = rng.below(27);
        let desc;
        match action {
            0..=3 => {
                let p = Point::new(
                    rng.below(v.w as usize) as f32,
                    rng.below(v.h as usize) as f32,
                );
                desc = format!("move {p:?}");
                both(&mut cand, &mut refr, &Event::PointerMove(p));
            }
            4..=7 => {
                let mut centers = Vec::new();
                if let Some(l) = cand.layout_node() {
                    interactive_centers(l, &mut centers);
                }
                let p = if !centers.is_empty() && rng.chance(75) {
                    centers[rng.below(centers.len())]
                } else {
                    Point::new(
                        rng.below(v.w as usize) as f32,
                        rng.below(v.h as usize) as f32,
                    )
                };
                desc = format!("click {p:?}");
                both(&mut cand, &mut refr, &Event::PointerMove(p));
                both(
                    &mut cand,
                    &mut refr,
                    &Event::PointerDown {
                        pos: p,
                        button: MouseButton::Left,
                        modifiers: mods,
                    },
                );
                both(
                    &mut cand,
                    &mut refr,
                    &Event::PointerUp {
                        pos: p,
                        button: MouseButton::Left,
                        modifiers: mods,
                    },
                );
            }
            8 | 9 => {
                desc = "tab".into();
                both(
                    &mut cand,
                    &mut refr,
                    &Event::KeyDown {
                        keypad: false,
                        key: Key::Tab,
                        modifiers: mods,
                    },
                );
            }
            10 => {
                desc = "shift-tab".into();
                both(
                    &mut cand,
                    &mut refr,
                    &Event::KeyDown {
                        keypad: false,
                        key: Key::Tab,
                        modifiers: shift,
                    },
                );
            }
            11 => {
                let key = [
                    Key::Enter,
                    Key::Character(' '),
                    Key::ArrowLeft,
                    Key::Backspace,
                ][rng.below(4)];
                desc = format!("key {key:?}");
                both(
                    &mut cand,
                    &mut refr,
                    &Event::KeyDown {
                        keypad: false,
                        key,
                        modifiers: mods,
                    },
                );
                both(
                    &mut cand,
                    &mut refr,
                    &Event::KeyUp {
                        key,
                        modifiers: mods,
                    },
                );
            }
            12 => {
                desc = "text".into();
                both(&mut cand, &mut refr, &Event::TextInput("x".into()));
            }
            13 | 14 => {
                let p = Point::new(
                    rng.below(v.w as usize) as f32,
                    rng.below(v.h as usize) as f32,
                );
                let dy = rng.range(1, 90) as f32 - 30.;
                desc = format!("scroll {p:?} {dy}");
                both(
                    &mut cand,
                    &mut refr,
                    &Event::Scroll {
                        pos: p,
                        delta_x: 0.,
                        delta_y: dy,
                        modifiers: mods,
                    },
                );
            }
            15 => {
                v.w = rng.range(240, 400);
                v.h = rng.range(200, 420);
                desc = format!("resize {}x{}", v.w, v.h);
            }
            16 => {
                let dark = rng.chance(50);
                desc = format!("theme dark={dark}");
                cand.sender().send(Msg::Dark(dark));
                refr.send(Msg::Dark(dark));
                cand.step();
            }
            17..=19 => {
                let ms = rng.range(8, 400) as u64;
                desc = format!("advance {ms}ms");
                for _ in 0..1 + rng.below(3) {
                    cand.advance_time(Duration::from_millis(ms));
                    refr.advance_time(Duration::from_millis(ms));
                }
            }
            20 | 21 => {
                let n = cand.app().vals.len();
                let i = rng.below(n);
                desc = format!("bump {i}");
                cand.sender().send(Msg::Bump(i));
                refr.send(Msg::Bump(i));
                cand.step();
            }
            22 => {
                v.compact = !v.compact;
                desc = format!("compact {}", v.compact);
            }
            23 => {
                v.scale = if v.scale == 1. { 2. } else { 1. };
                desc = format!("scale {}", v.scale);
            }
            _ => {
                let i = rng.below(cand.app().gaps.len());
                desc = format!("grow {i}");
                cand.sender().send(Msg::Grow(i));
                refr.send(Msg::Grow(i));
                cand.step();
            }
        }
        log.push(format!("{step}: {desc}"));
        if rng.chance(75) {
            let a = pixels(&mut cand, v);
            // The reference first renders under the same host policy (paint-only changes keep
            // the previous layout, contrast samples included), exactly like the candidate.
            let _ = pixels(&mut refr.plain, v);
            let viewport = Rect::new(0., 0., v.w as f32, v.h as f32);
            let audit = |h: &ApplicationHost<App>| {
                format!(
                    "{:?}",
                    rusty_gui::probe::audit_tree(
                        h.layout_node().expect("layout"),
                        viewport,
                        v.compact
                    )
                )
            };
            let (audit_cand, audit_refr) = (audit(&cand), audit(&refr.plain));
            let (mut sa, mut sb) = (String::new(), String::new());
            shape(cand.layout_node().expect("layout"), &mut sa);
            shape(refr.plain.layout_node().expect("layout"), &mut sb);
            refr.full.refresh();
            let b = pixels(&mut refr.full, v);
            let context = || {
                format!(
                    "seed {seed} step {step} ({desc}); last events: {:?}",
                    &log[log.len().saturating_sub(6)..]
                )
            };
            if sa != sb {
                let at = sa
                    .bytes()
                    .zip(sb.bytes())
                    .position(|(x, y)| x != y)
                    .unwrap_or(0);
                let from = at.saturating_sub(120);
                panic!(
                    "layout trees differ at {at}: {}\ncand ...{}\nref  ...{}",
                    context(),
                    &sa[from..(at + 120).min(sa.len())],
                    &sb[from..(at + 120).min(sb.len())]
                );
            }
            assert_eq!(
                audit_cand,
                audit_refr,
                "probe findings differ: {}",
                context()
            );
            if verify {
                let found = cand.take_reuse_mismatches();
                assert!(found.is_empty(), "verification: {found:#?}\n{}", context());
            }
            let (mut fa, mut fb) = (Vec::new(), Vec::new());
            focus_order(cand.layout_node().expect("layout"), cand.focused(), &mut fa);
            focus_order(
                refr.full.layout_node().expect("layout"),
                refr.full.focused(),
                &mut fb,
            );
            assert!(
                fa == fb,
                "focus order differs: {}\n{fa:?}\n{fb:?}",
                context()
            );
            assert!(
                a == b,
                "pixels differ at byte {:?}: {}",
                a.iter().zip(&b).position(|(x, y)| x != y),
                context()
            );
            assert_eq!(
                cand.redraw_request() == rusty_gui::core::RedrawRequest::None,
                refr.full.redraw_request() == rusty_gui::core::RedrawRequest::None,
                "{}",
                context()
            );
        }
    }
    cand.reuse_stats()
}

/// Runs every seed, several beside each other, and adds up what was reused.
fn run_seeds(seeds: &[u64], steps: usize, verify: bool) -> rusty_gui::tree::ReuseStats {
    let run = |seeds: &[u64]| {
        seeds
            .iter()
            .fold(rusty_gui::tree::ReuseStats::default(), |total, seed| {
                total.plus(run_seed(*seed, steps, verify))
            })
    };
    std::thread::scope(|scope| {
        let parts: Vec<_> = seeds
            .chunks(seeds.len().div_ceil(4).max(1))
            .map(|part| scope.spawn(|| run(part)))
            .collect();
        parts
            .into_iter()
            .map(|part| part.join().expect("a seed failed, see above"))
            .fold(rusty_gui::tree::ReuseStats::default(), |total, part| {
                total.plus(part)
            })
    })
}

#[test]
fn randomized_reuse_matches_full_refresh() {
    let steps: usize = std::env::var("STEPS")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(40);
    let seeds: Vec<u64> = match std::env::var("SEED").ok().and_then(|v| v.parse().ok()) {
        Some(seed) => vec![seed],
        None => {
            let n: u64 = std::env::var("ITERATIONS")
                .ok()
                .and_then(|v| v.parse().ok())
                .unwrap_or(10);
            (1..=n).map(|i| i * 7919).collect()
        }
    };
    let total = run_seeds(&seeds, steps, false);
    eprintln!("randomized reuse totals: {total:?}");
    assert!(
        total.paints_reused > 0,
        "the generator never exercised paint reuse: {total:?}"
    );
    assert!(
        total.layouts_reused > 0,
        "the generator never exercised layout reuse: {total:?}"
    );
    assert!(
        total.reconciles_skipped > 0,
        "the generator never skipped a reconcile: {total:?}"
    );
    assert!(
        total.paints_moved > 0,
        "the generator never moved a reused fragment: {total:?}"
    );
    assert!(
        total.registrations_spliced > 0,
        "the generator never spliced focus registrations: {total:?}"
    );
}

/// Same sweep with reuse verification on: every reused product is recomputed and compared.
#[test]
fn randomized_verification_reports_no_mismatch() {
    let steps: usize = std::env::var("STEPS")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(40);
    let n: u64 = std::env::var("ITERATIONS")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(10);
    let seeds: Vec<u64> = (1..=n).map(|i| i * 104_729).collect();
    let total = run_seeds(&seeds, steps, true);
    eprintln!("verification totals: {total:?}");
    assert!(total.verified > 0, "nothing was verified: {total:?}");
}

// ───────────────────────────── targeted behaviour ─────────────────────────────

thread_local! {
    static LAYOUTS: Cell<u32> = const { Cell::new(0) };
    static PAINTS: Cell<u32> = const { Cell::new(0) };
}
fn layouts() -> u32 {
    LAYOUTS.with(Cell::get)
}
fn paints() -> u32 {
    PAINTS.with(Cell::get)
}

/// Counts its own layout and paint calls. A press emits `Bump(1)`; a loud probe also marks
/// itself dirty and animates for three ticks, a quiet one reports nothing at all.
struct Probe {
    quiet: bool,
}
impl DeclarativeWidget<Msg> for Probe {
    fn tag(&self) -> TypeId {
        TypeId::of::<u32>()
    }
    fn state(&self) -> Box<dyn Any> {
        Box::new(0u32)
    }
    fn size(&self) -> Size {
        Size::new(120., 40.)
    }
    fn layout(
        &self,
        t: &mut Tree,
        _: Constraints,
        _: &UiContext,
    ) -> Result<LayoutNode, LayoutError> {
        LAYOUTS.with(|c| c.set(c.get() + 1));
        Ok(LayoutNode::new(
            t.id(),
            "Probe",
            WidgetRole::Control,
            Rect::new(0., 0., 120., 40.),
        ))
    }
    fn event(
        &self,
        t: &mut Tree,
        l: &LayoutNode,
        e: &Event,
        _: &UiContext,
        out: &mut dyn MessageSink<Msg>,
    ) -> EventStatus {
        match e {
            Event::PointerDown { pos, .. } if l.bounds.contains(*pos) => {
                out.emit(Msg::Bump(1));
                if self.quiet {
                    return EventStatus::Ignored;
                }
                if let Some(left) = t.state_mut::<u32>() {
                    *left = 3;
                }
                t.request_tick(true);
                t.mark_dirty(Invalidation::PAINT);
                EventStatus::Captured
            }
            Event::Tick { .. } => {
                let more = match t.state_mut::<u32>() {
                    Some(left) if *left > 0 => {
                        *left -= 1;
                        *left > 0
                    }
                    _ => false,
                };
                t.request_tick(more);
                if !self.quiet {
                    t.mark_dirty(Invalidation::PAINT);
                }
                EventStatus::Ignored
            }
            _ => EventStatus::Ignored,
        }
    }
    fn draw(&self, t: &Tree, l: &LayoutNode, c: &mut Canvas, ctx: &UiContext) {
        PAINTS.with(|c| c.set(c.get() + 1));
        let left = t.state::<u32>().copied().unwrap_or(0);
        let p = &ctx.theme.palette;
        c.fill_rect(l.bounds, if left > 0 { p.accent } else { p.surface });
        if ctx.is_focus_visible(l.id) {
            c.stroke_rounded_rect(l.bounds.inflate(2.), Default::default(), 2., p.focus);
        }
    }
}

/// `[Text leaf reading vals[0], <probe>]` where the probe sits in a `Lazy` (and optionally in
/// a `Component` whose closure swallows the probe's press).
struct ProbeApp {
    gap: u32,
    vals: [u32; 2],
    dark: bool,
    quiet: bool,
    lazy: Lazy<u8, Msg>,
    local: Component<u32>,
}
impl ReactiveApp for ProbeApp {
    type Message = Msg;
    fn new() -> (Self, Task<Msg>) {
        let quiet = SEED.with(Cell::get) == 2;
        (
            Self {
                gap: 0,
                vals: [0; 2],
                dark: true,
                quiet,
                lazy: Lazy::default(),
                local: Component::new(0),
            },
            Task::none(),
        )
    }
    fn update(&mut self, msg: Msg) -> Task<Msg> {
        match msg {
            Msg::Click(i) | Msg::Bump(i) => self.vals[i] += 1,
            Msg::Dark(dark) => self.dark = dark,
            Msg::Grow(_) => self.gap += 1,
        }
        Task::none()
    }
    fn theme(&self, _: WindowId) -> Theme {
        if self.dark {
            Theme::default_dark()
        } else {
            Theme::default_light()
        }
    }
}
impl Application for ProbeApp {
    fn view(&self, _: WindowId) -> Element<'_, Msg> {
        let probe = self
            .lazy
            .view(0, || Element::new(Probe { quiet: self.quiet }));
        let probe = if self.quiet {
            self.local.view(probe, |n, msg| {
                *n += 1;
                // Swallow the press: the application never hears about it.
                matches!(msg, Msg::Dark(_)).then_some(msg)
            })
        } else {
            probe
        };
        Element::new(Stack {
            row: false,
            children: vec![
                Element::new(Gap(self.gap as f32 * 10.)),
                Element::new(Leaf {
                    kind: Kind::Text,
                    idx: 0,
                    text: format!("Side {}", self.vals[0]),
                }),
                probe,
            ],
        })
    }
}

const SIZE: View = View {
    w: 240,
    h: 160,
    scale: 1.,
    compact: false,
};

fn probe_host(quiet: bool) -> ApplicationHost<ProbeApp> {
    SEED.with(|s| s.set(if quiet { 2 } else { 1 }));
    LAYOUTS.with(|c| c.set(0));
    PAINTS.with(|c| c.set(0));
    ApplicationHost::with_driver(
        WindowId::next(),
        RuntimeDriver::with_fake_clock(FakeClock::new()),
    )
}
fn frame<A: Application>(h: &mut ApplicationHost<A>, v: View) -> rusty_gui::scene::Scene {
    h.scene(v.w, v.h, v.scale, v.compact).expect("scene")
}
fn replay(scene: &rusty_gui::scene::Scene, v: View) -> Vec<u8> {
    let mut surface = CpuSurface::new(v.w, v.h, v.scale);
    CpuRenderer::new()
        .render(&mut surface, scene, &Damage::Full)
        .expect("render");
    surface.pixmap.data
}
fn press(h: &mut ApplicationHost<ProbeApp>, p: Point) {
    let mods = Modifiers::default();
    h.dispatch(&Event::PointerMove(p));
    h.dispatch(&Event::PointerDown {
        pos: p,
        button: MouseButton::Left,
        modifiers: mods,
    });
    h.dispatch(&Event::PointerUp {
        pos: p,
        button: MouseButton::Left,
        modifiers: mods,
    });
}
fn tab(h: &mut ApplicationHost<ProbeApp>) {
    h.dispatch(&Event::KeyDown {
        keypad: false,
        key: Key::Tab,
        modifiers: Modifiers::default(),
    });
}
fn bump_side(h: &mut ApplicationHost<ProbeApp>) {
    h.sender().send(Msg::Bump(0));
    h.step();
}
/// Probe position: below the text leaf.
fn probe_point(h: &ApplicationHost<ProbeApp>) -> Point {
    let mut centers = Vec::new();
    if let Some(l) = h.layout_node() {
        interactive_centers(l, &mut centers);
    }
    *centers.last().expect("probe is interactive")
}

#[test]
fn key_hit_with_nothing_changed_reuses_layout_paint_and_reconcile() {
    let mut h = probe_host(false);
    let first = replay(&frame(&mut h, SIZE), SIZE);
    assert_eq!((layouts(), paints()), (1, 1));
    // A sibling changes; the lazy key does not.
    bump_side(&mut h);
    let second = replay(&frame(&mut h, SIZE), SIZE);
    assert_eq!(
        (layouts(), paints()),
        (1, 1),
        "no layout or paint call on the cached subtree"
    );
    let stats = h.last_frame_reuse_stats();
    assert!(
        stats.reconciles_skipped > 0 && stats.layouts_reused > 0 && stats.paints_reused > 0,
        "{stats:?}"
    );
    assert!(stats.commands_reused > 0);
    assert!(
        first != second,
        "the changed sibling text must still be drawn"
    );
    // An idle repeat frame reuses too.
    frame(&mut h, SIZE);
    assert_eq!((layouts(), paints()), (1, 1));
    // Output equals a reuse-free host in the same state.
    let mut reference = probe_host(false);
    reference.set_frame_reuse(false);
    frame(&mut reference, SIZE);
    bump_side(&mut reference);
    assert!(replay(&frame(&mut reference, SIZE), SIZE) == second);
}

#[test]
fn focus_entering_and_leaving_the_subtree_repaints_it() {
    let mut h = probe_host(false);
    frame(&mut h, SIZE);
    tab(&mut h); // focus the text leaf: outside the lazy subtree
    let outside = replay(&frame(&mut h, SIZE), SIZE);
    assert_eq!(paints(), 1, "focus elsewhere must not repaint the subtree");
    tab(&mut h); // focus enters the probe
    let inside = replay(&frame(&mut h, SIZE), SIZE);
    assert_eq!(paints(), 2, "focus entering repaints");
    assert!(inside != outside, "the focus ring must appear");
    assert_eq!(layouts(), 1, "focus never changes layout");
    tab(&mut h); // wraps back to the text leaf: focus leaves
    let left = replay(&frame(&mut h, SIZE), SIZE);
    assert_eq!(paints(), 3, "focus leaving repaints");
    assert!(left == outside);
    // Pointer focus (not :focus-visible) is repainted differently from keyboard focus.
    let p = probe_point(&h);
    press(&mut h, p);
    frame(&mut h, SIZE);
    assert!(paints() > 3);
}

#[test]
fn animation_ticks_repaint_every_frame_then_settle() {
    let mut h = probe_host(false);
    frame(&mut h, SIZE);
    let p = probe_point(&h);
    press(&mut h, p);
    for expected in 2..=4 {
        h.advance_time(Duration::from_millis(16));
        frame(&mut h, SIZE);
        assert_eq!(paints(), expected, "tick {expected} repaints");
    }
    // Final tick finished the animation (three ticks); the next frames are reused.
    let settled = paints();
    h.advance_time(Duration::from_millis(16));
    frame(&mut h, SIZE);
    frame(&mut h, SIZE);
    assert!(paints() <= settled + 1, "an idle subtree stops repainting");
    let after = paints();
    frame(&mut h, SIZE);
    assert_eq!(paints(), after);
    assert!(h.last_frame_reuse_stats().paints_reused > 0);
}

#[test]
fn resize_theme_scale_and_compact_changes_repaint() {
    let mut h = probe_host(false);
    frame(&mut h, SIZE);
    let wider = View { w: 300, ..SIZE };
    frame(&mut h, wider);
    // New constraints relayout; the probe's layout node is unchanged so its fragment is reused.
    assert_eq!((layouts(), paints()), (2, 1));
    frame(&mut h, wider);
    assert_eq!((layouts(), paints()), (2, 1));
    frame(&mut h, View { scale: 2., ..wider });
    assert_eq!(
        (layouts(), paints()),
        (3, 2),
        "scale change relayouts and repaints"
    );
    frame(
        &mut h,
        View {
            scale: 2.,
            compact: true,
            ..wider
        },
    );
    assert_eq!(
        (layouts(), paints()),
        (4, 3),
        "compact change relayouts and repaints"
    );
    h.sender().send(Msg::Dark(false));
    h.step();
    frame(
        &mut h,
        View {
            scale: 2.,
            compact: true,
            ..wider
        },
    );
    assert_eq!(
        (layouts(), paints()),
        (5, 4),
        "theme change relayouts and repaints"
    );
}

#[test]
fn refresh_bypasses_the_cache_once() {
    let mut h = probe_host(false);
    let before = replay(&frame(&mut h, SIZE), SIZE);
    frame(&mut h, SIZE);
    assert_eq!((layouts(), paints()), (1, 1));
    h.refresh();
    let forced = replay(&frame(&mut h, SIZE), SIZE);
    assert_eq!(
        (layouts(), paints()),
        (2, 2),
        "refresh repaints and relays out"
    );
    assert_eq!(h.last_frame_reuse_stats().paints_reused, 0);
    assert!(forced == before);
    bump_side(&mut h);
    frame(&mut h, SIZE);
    assert_eq!((layouts(), paints()), (2, 2), "bypass lasts a single frame");
    assert!(h.reuse_stats().paints_reused > 0);
}

#[test]
fn disabled_reuse_recomputes_every_frame() {
    let mut h = probe_host(false);
    h.set_frame_reuse(false);
    frame(&mut h, SIZE);
    bump_side(&mut h);
    frame(&mut h, SIZE);
    assert_eq!((layouts(), paints()), (2, 2));
    assert_eq!(h.reuse_stats(), rusty_gui::tree::ReuseStats::default());
}

#[test]
fn component_local_update_invalidates_the_cached_subtree() {
    let mut h = probe_host(true);
    frame(&mut h, SIZE);
    assert_eq!((layouts(), paints()), (1, 1));
    assert_eq!(h.app().local.revision(), 0);
    let p = probe_point(&h);
    // The quiet probe reports nothing; only the component's local update can invalidate.
    press(&mut h, p);
    assert_eq!(
        h.app().local.revision(),
        1,
        "the press reached the component once"
    );
    assert_eq!(h.app().local.read(|n| *n), 1);
    frame(&mut h, SIZE);
    assert_eq!(
        (layouts(), paints()),
        (2, 2),
        "local state change repaints and relays out"
    );
    frame(&mut h, SIZE);
    assert_eq!((layouts(), paints()), (2, 2));
}

#[test]
fn scene_fragments_remap_clips_and_refuse_moved_contexts() {
    use rusty_gui::{
        color::Color,
        geometry::CornerRadii,
        scene::{Primitive, Quad, SceneBuilder},
    };
    let rect = Rect::new(2., 3., 20., 10.);
    let draw = |b: &mut SceneBuilder| {
        b.with_clip(rect, |b| {
            b.quad(Quad::filled(
                Rect::new(0., 0., 50., 50.),
                CornerRadii::ZERO,
                Color::rgb(9, 9, 9),
            ))
        });
    };
    let mut b = SceneBuilder::new();
    b.quad(Quad::filled(
        Rect::new(0., 0., 5., 5.),
        CornerRadii::ZERO,
        Color::rgb(1, 2, 3),
    ));
    let mark = b.begin_group();
    draw(&mut b);
    let fragment = b.end_group(mark).expect("balanced group");
    assert_eq!(fragment.len(), 1);
    // Moved: a different translation is refused and records nothing.
    b.with_transform(Point::new(4., 0.), |b| {
        assert!(!b.insert_fragment(&fragment))
    });
    // Same context: re-inserted with its own remapped clip entry.
    assert!(b.insert_fragment(&fragment));
    draw(&mut b);
    let scene = b.finish();
    assert_eq!(scene.commands.len(), 4);
    let clips: Vec<_> = scene
        .commands
        .iter()
        .skip(1)
        .map(|c| scene.clip_rect(c.clip))
        .collect();
    assert!(clips.iter().all(|c| *c == Some(rect)), "{clips:?}");
    let ids: Vec<_> = scene.commands.iter().skip(1).map(|c| c.clip).collect();
    assert!(
        ids[0] != ids[1] && ids[1] != ids[2],
        "each replay owns its clip entry: {ids:?}"
    );
    assert!(
        scene.commands.windows(2).all(|w| w[0].order < w[1].order),
        "order stays monotonic"
    );
    assert!(matches!(scene.commands[2].primitive, Primitive::Quad(_)));
    // A group that clears the surface or leaves a clip open cannot be captured.
    let mut b = SceneBuilder::new();
    let mut canvas = Canvas::record(&mut b, 10., 10.);
    let mark = canvas.begin_group().expect("recording canvas");
    canvas.clear(Color::TRANSPARENT);
    assert!(canvas.end_group(mark).is_none());
}

#[test]
fn a_moved_subtree_reuses_layout_and_translates_its_fragment() {
    let mut h = probe_host(false);
    let first = replay(&frame(&mut h, SIZE), SIZE);
    assert_eq!((layouts(), paints()), (1, 1));
    let before = probe_point(&h);
    // A sibling above grows: the probe moves down but its description and size are unchanged.
    h.sender().send(Msg::Grow(0));
    h.step();
    let moved = replay(&frame(&mut h, SIZE), SIZE);
    assert_eq!(
        (layouts(), paints()),
        (1, 1),
        "neither layout nor paint ran for the moved subtree"
    );
    let stats = h.last_frame_reuse_stats();
    assert!(
        stats.paints_moved > 0 && stats.layouts_reused > 0,
        "{stats:?}"
    );
    assert!(probe_point(&h).y > before.y, "the probe really moved");
    assert!(first != moved);
    // Byte-identical to a reuse-free host in the same state.
    let mut reference = probe_host(false);
    reference.set_frame_reuse(false);
    frame(&mut reference, SIZE);
    reference.sender().send(Msg::Grow(0));
    reference.step();
    assert!(replay(&frame(&mut reference, SIZE), SIZE) == moved);
    // A moved subtree keeps its focus registration: Tab still reaches the probe.
    tab(&mut h);
    tab(&mut h);
    let mut flags = Vec::new();
    focus_order(h.layout_node().expect("layout"), h.focused(), &mut flags);
    assert_eq!(flags.last(), Some(&true), "{flags:?}");
    assert!(h.reuse_stats().registrations_spliced > 0);
}

#[test]
fn verification_flags_a_widget_that_changes_without_invalidating() {
    use std::cell::Cell;
    thread_local! { static SHADE: Cell<u8> = const { Cell::new(0) }; }
    /// Paints a colour read from outside the framework: no event, tick or dirty flag.
    struct Sneaky;
    impl DeclarativeWidget<Msg> for Sneaky {
        fn tag(&self) -> TypeId {
            TypeId::of::<u16>()
        }
        fn size(&self) -> Size {
            Size::new(40., 20.)
        }
        fn layout(
            &self,
            t: &mut Tree,
            _: Constraints,
            _: &UiContext,
        ) -> Result<LayoutNode, LayoutError> {
            Ok(LayoutNode::new(
                t.id(),
                "Sneaky",
                WidgetRole::Container,
                Rect::new(0., 0., 40., 20.),
            ))
        }
        fn event(
            &self,
            _: &mut Tree,
            _: &LayoutNode,
            _: &Event,
            _: &UiContext,
            _: &mut dyn MessageSink<Msg>,
        ) -> EventStatus {
            EventStatus::Ignored
        }
        fn draw(&self, _: &Tree, l: &LayoutNode, c: &mut Canvas, _: &UiContext) {
            let v = SHADE.with(Cell::get);
            c.fill_rect(l.bounds, rusty_gui::color::Color::rgb(v, v, v));
        }
    }
    struct SneakyApp(Lazy<u8, Msg>);
    impl ReactiveApp for SneakyApp {
        type Message = Msg;
        fn new() -> (Self, Task<Msg>) {
            (Self(Lazy::default()), Task::none())
        }
        fn update(&mut self, _: Msg) -> Task<Msg> {
            Task::none()
        }
    }
    impl Application for SneakyApp {
        fn view(&self, _: WindowId) -> Element<'_, Msg> {
            self.0.view(0, || Element::new(Sneaky))
        }
    }
    let mut h = ApplicationHost::<SneakyApp>::with_driver(
        WindowId::next(),
        RuntimeDriver::with_fake_clock(FakeClock::new()),
    );
    h.set_reuse_verification(true);
    h.scene(100, 60, 1., false).expect("scene");
    h.scene(100, 60, 1., false).expect("scene");
    assert!(h.take_reuse_mismatches().is_empty(), "stable frames match");
    SHADE.with(|s| s.set(200));
    h.scene(100, 60, 1., false).expect("scene");
    let found = h.take_reuse_mismatches();
    assert!(
        found
            .iter()
            .any(|m| m.kind == rusty_gui::tree::reuse::MismatchKind::Paint),
        "{found:?}"
    );
    // Without verification the stale recording would have been served.
    let mut plain = ApplicationHost::<SneakyApp>::with_driver(
        WindowId::next(),
        RuntimeDriver::with_fake_clock(FakeClock::new()),
    );
    SHADE.with(|s| s.set(10));
    plain.scene(100, 60, 1., false).expect("scene");
    SHADE.with(|s| s.set(220));
    plain.scene(100, 60, 1., false).expect("scene");
    assert!(plain.last_frame_reuse_stats().paints_reused > 0);
}

struct ScopeApp {
    lazy: Lazy<u8, Msg>,
}
impl ReactiveApp for ScopeApp {
    type Message = Msg;
    fn new() -> (Self, Task<Msg>) {
        (
            Self {
                lazy: Lazy::default(),
            },
            Task::none(),
        )
    }
    fn update(&mut self, _: Msg) -> Task<Msg> {
        Task::none()
    }
}
impl Application for ScopeApp {
    fn view(&self, _: WindowId) -> Element<'_, Msg> {
        use rusty_gui::input::{ActionId, KeyContext};
        let scoped = self.lazy.view(0, || {
            Element::new(
                rusty_gui::widgets::KeyScope::new(Element::new(Probe { quiet: true }))
                    .context(KeyContext::parse("Panel").expect("context"))
                    .on(ActionId("test::go"), || Msg::Bump(0)),
            )
        });
        Element::new(Stack {
            row: false,
            children: vec![scoped],
        })
    }
}

#[test]
fn key_scope_discovery_is_replayed_from_the_subtree_cache() {
    use rusty_gui::input::ActionId;
    for verify in [false, true] {
        let mut h = ApplicationHost::<ScopeApp>::with_driver(
            WindowId::next(),
            RuntimeDriver::with_fake_clock(FakeClock::new()),
        );
        h.set_reuse_verification(verify);
        h.scene(240, 160, 1., false).expect("scene");
        h.dispatch(&Event::KeyDown {
            keypad: false,
            key: Key::Tab,
            modifiers: Modifiers::default(),
        });
        let first = h.available_actions();
        assert_eq!(first, vec![ActionId("test::go")]);
        let before = h.reuse_stats();
        let second = h.available_actions();
        assert_eq!(first, second);
        let delta = h.reuse_stats().since(before);
        if verify {
            assert!(
                delta.verified > 0 && delta.operations_reused == 0,
                "{delta:?}"
            );
            assert!(h.take_reuse_mismatches().is_empty());
        } else {
            assert!(
                delta.operations_reused > 0,
                "replayed, not re-walked: {delta:?}"
            );
        }
    }
}

// ───────────────────────── what a phone draws over the window ─────────────────────────

/// Says how much of the lower edge it has to keep clear of.
struct Edge;
impl DeclarativeWidget<()> for Edge {
    fn tag(&self) -> TypeId {
        TypeId::of::<Self>()
    }
    fn state(&self) -> Box<dyn Any> {
        Box::new(())
    }
    fn size(&self) -> Size {
        Size::new(100., 20.)
    }
    fn layout(
        &self,
        tree: &mut Tree,
        c: Constraints,
        _: &UiContext,
    ) -> Result<LayoutNode, LayoutError> {
        let clear = rusty_gui::overlay::safe_area().bottom;
        let bounds = Rect::from_origin_size(Point::ZERO, c.constrain(Size::new(100., 20.)));
        Ok(LayoutNode::new(
            tree.id(),
            format!("clear of {clear}"),
            WidgetRole::Control,
            bounds,
        ))
    }
    fn event(
        &self,
        _: &mut Tree,
        _: &LayoutNode,
        _: &Event,
        _: &UiContext,
        _: &mut dyn MessageSink<()>,
    ) -> EventStatus {
        EventStatus::Ignored
    }
    fn draw(&self, _: &Tree, _: &LayoutNode, _: &mut Canvas, _: &UiContext) {}
}
#[derive(Default)]
struct EdgeApp<const KEPT: bool> {
    lazy: Lazy<u32, ()>,
}
impl<const KEPT: bool> ReactiveApp for EdgeApp<KEPT> {
    type Message = ();
    fn new() -> (Self, Task<()>) {
        (Self::default(), Task::none())
    }
    fn update(&mut self, (): ()) -> Task<()> {
        Task::none()
    }
}
impl<const KEPT: bool> Application for EdgeApp<KEPT> {
    fn view(&self, _: WindowId) -> Element<'_, ()> {
        if KEPT {
            self.lazy.view(1, || Element::new(Edge))
        } else {
            Element::new(Edge)
        }
    }
}
fn follows_the_edge<const KEPT: bool>() {
    use rusty_gui::platform::portable::PortableHost;
    let host = ApplicationHost::<EdgeApp<KEPT>>::with_driver(
        WindowId(1),
        RuntimeDriver::with_fake_clock(FakeClock::new()),
    );
    let mut app = PortableHost::new(host, Theme::default_dark()).edge_to_edge();
    app.resize(390., 844., 3., true);
    for bottom in [0., 34., 0.] {
        let safe = rusty_gui::Insets {
            bottom,
            ..rusty_gui::Insets::ZERO
        };
        app.insets(safe, 0.);
        app.frame();
        assert_eq!(app.host.layout().label, format!("clear of {bottom}"));
    }
}

#[test]
fn an_app_lays_out_again_when_the_phone_covers_another_part_of_it() {
    follows_the_edge::<false>();
}

#[test]
fn a_lazy_part_lays_out_again_when_the_phone_covers_another_part_of_it() {
    follows_the_edge::<true>();
}
