use super::*;
use std::collections::VecDeque;

/// One box of a [`NodeFlow`], with its inputs on the left and its outputs on the right.
#[derive(Clone, Debug, PartialEq)]
pub struct FlowNode {
    id: String,
    title: String,
    text: String,
    icon: Option<IconName>,
    color: Option<usize>,
    inputs: Vec<String>,
    outputs: Vec<String>,
    at: Point,
}
impl FlowNode {
    /// A box with one input and one output. Its id is its own in the flow.
    #[must_use]
    pub fn new(id: impl Into<String>, title: impl Into<String>, at: Point) -> Self {
        Self {
            id: id.into(),
            title: title.into(),
            text: String::new(),
            icon: None,
            color: None,
            inputs: vec![String::new()],
            outputs: vec![String::new()],
            at,
        }
    }
    /// A quieter line below the title.
    #[must_use]
    pub fn with_text(mut self, text: impl Into<String>) -> Self {
        self.text = text.into();
        self
    }
    /// An icon before the title.
    #[must_use]
    pub fn with_icon(mut self, icon: IconName) -> Self {
        self.icon = Some(icon);
        self
    }
    /// A data color of the theme for its icon.
    #[must_use]
    pub fn with_color(mut self, color: usize) -> Self {
        self.color = Some(color);
        self
    }
    /// The names of its inputs. None makes it a beginning.
    #[must_use]
    pub fn with_inputs<T: Into<String>>(mut self, names: impl IntoIterator<Item = T>) -> Self {
        self.inputs = names.into_iter().map(Into::into).collect();
        self
    }
    /// The names of its outputs. None makes it an end.
    #[must_use]
    pub fn with_outputs<T: Into<String>>(mut self, names: impl IntoIterator<Item = T>) -> Self {
        self.outputs = names.into_iter().map(Into::into).collect();
        self
    }
    /// The id.
    #[must_use]
    pub fn id(&self) -> &str {
        &self.id
    }
    /// The title.
    #[must_use]
    pub fn title(&self) -> &str {
        &self.title
    }
    /// Its top left corner on the plane.
    #[must_use]
    pub fn at(&self) -> Point {
        self.at
    }
}
/// A line from an output to an input.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FlowWire {
    /// The box it comes from.
    pub from: String,
    /// Which of its outputs, from 0 on.
    pub output: usize,
    /// The box it goes to.
    pub to: String,
    /// Which of its inputs, from 0 on.
    pub input: usize,
}
impl FlowWire {
    /// A line from the first output of one box to the first input of another.
    #[must_use]
    pub fn new(from: impl Into<String>, to: impl Into<String>) -> Self {
        Self {
            from: from.into(),
            output: 0,
            to: to.into(),
            input: 0,
        }
    }
    /// Another output and input.
    #[must_use]
    pub fn with_ends(mut self, output: usize, input: usize) -> Self {
        (self.output, self.input) = (output, input);
        self
    }
}
/// What a person did on a [`NodeFlow`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FlowChange {
    /// Chose a box, or nothing.
    Chosen(Option<String>),
    /// Moved, connected or removed something, or went a step back or forth.
    Edited,
}
/// The words of a [`NodeFlow`], for other languages.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FlowWords {
    /// The name of the whole.
    pub name: String,
    /// The tools: back, again, remove, put in order, away, closer, all of it.
    pub tools: [String; 7],
    /// An output and an input: `{node}` and `{port}`.
    pub ports: [String; 2],
    /// A line: `{from}` and `{to}`.
    pub wire: String,
    /// Shown while a line hangs on the hand.
    pub hint: String,
}
impl Default for FlowWords {
    fn default() -> Self {
        Self {
            name: "Steps and lines".into(),
            tools: [
                "Undo",
                "Redo",
                "Remove",
                "Put in order",
                "Zoom out",
                "Zoom in",
                "Show all",
            ]
            .map(Into::into),
            ports: ["Out of {node} {port}", "Into {node} {port}"].map(Into::into),
            wire: "Line from {from} to {to}".into(),
            hint: "Choose where it goes".into(),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
struct Plan {
    nodes: Vec<FlowNode>,
    wires: Vec<FlowWire>,
}
/// Where the plane is seen from: the point in the middle and how large a unit is.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Eye {
    x: f32,
    y: f32,
    k: f32,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Chosen {
    Node(usize),
    Wire(usize),
}
#[derive(Clone, Debug)]
struct Pull {
    before: Plan,
    from: Point,
    chosen: Option<Chosen>,
    at: Point,
    moved: bool,
}

const UNDO: usize = 0;
const REDO: usize = 1;
const REMOVE: usize = 2;
const TIDY: usize = 3;
const AWAY: usize = 4;
const CLOSER: usize = 5;
const ALL: usize = 6;
const PLANE: usize = 9;
/// Outputs and inputs, 32 for each box and side.
const OUT: usize = 100_000;
const IN: usize = 1_000_000;
const WIRE: usize = 10_000;
const NODE: usize = 1000;
const PORTS: usize = 32;
/// The size of a box: how wide it is, its head and a line of ports.
const WIDE: f32 = 184.;
const HEAD: f32 = 56.;
const LINE: f32 = 24.;

/// Steps as boxes with lines between them: pull a box to move it, pull from an output to an input
/// to connect them, zoom with two fingers, and let it put itself in order.
///
/// A line can also be made without pulling: press an output and then an input, with a finger, a
/// mouse or Enter. An input takes one line, and a line that would run in a circle is refused until
/// [`with_circles`](Self::with_circles) allows it.
///
/// ```
/// use rusty_gui::prelude::*;
/// let mut flow = NodeFlow::new([
///     FlowNode::new("a", "New order", Point::new(0., 0.)),
///     FlowNode::new("b", "Send a mail", Point::new(260., 0.)),
/// ]);
/// assert!(flow.connect(FlowWire::new("a", "b")));
/// assert!(!flow.connect(FlowWire::new("b", "a")), "that would be a circle");
/// ```
pub struct NodeFlow {
    id: WidgetId,
    plan: Plan,
    steps: Steps<Plan>,
    words: FlowWords,
    high: f32,
    circles: bool,
    fixed: bool,
    running: bool,
    phase: f32,
    chosen: Option<Chosen>,
    /// The output a line hangs on, and where its loose end is.
    loose: Option<(usize, usize, Option<Point>)>,
    eye: Eye,
    way: Option<(Eye, Eye, Animated<f32>)>,
    fresh: bool,
    controls: Controls,
    tools: Tools,
    pull: Option<Pull>,
    pan: Option<(Point, Eye)>,
    changes: VecDeque<FlowChange>,
    field: Rect,
}
impl NodeFlow {
    /// A flow with these boxes and no lines yet.
    #[must_use]
    pub fn new(nodes: impl IntoIterator<Item = FlowNode>) -> Self {
        Self {
            id: WidgetId::next(),
            plan: Plan {
                nodes: nodes.into_iter().collect(),
                wires: Vec::new(),
            },
            steps: Steps::new(),
            words: FlowWords::default(),
            high: 380.,
            circles: false,
            fixed: false,
            running: false,
            phase: 0.,
            chosen: None,
            loose: None,
            eye: Eye {
                x: 0.,
                y: 0.,
                k: 1.,
            },
            way: None,
            fresh: true,
            controls: Controls::default(),
            tools: Tools::default(),
            pull: None,
            pan: None,
            changes: VecDeque::new(),
            field: Rect::ZERO,
        }
    }
    /// The lines between the boxes. One that does not fit is left out.
    #[must_use]
    pub fn with_wires(mut self, wires: impl IntoIterator<Item = FlowWire>) -> Self {
        for wire in wires {
            if self.fits(&wire) {
                self.join(wire);
            }
        }
        self
    }
    /// How high the plane is, 380 when nothing is said.
    #[must_use]
    pub fn with_height(mut self, height: f32) -> Self {
        self.high = height.max(120.);
        self
    }
    /// Lets lines run in circles, for a flow that repeats.
    #[must_use]
    pub fn with_circles(mut self, on: bool) -> Self {
        self.circles = on;
        self
    }
    /// Lets one finger scroll the page around the flow. Two fingers and the buttons still move it.
    #[must_use]
    pub fn with_page_scrolling(mut self, on: bool) -> Self {
        self.fixed = on;
        self
    }
    /// Words in another language.
    #[must_use]
    pub fn with_words(mut self, words: FlowWords) -> Self {
        self.words = words;
        self
    }
    /// The boxes as they lie.
    #[must_use]
    pub fn nodes(&self) -> &[FlowNode] {
        &self.plan.nodes
    }
    /// The lines.
    #[must_use]
    pub fn wires(&self) -> &[FlowWire] {
        &self.plan.wires
    }
    /// Shows that something runs along the lines.
    pub fn set_running(&mut self, running: bool) {
        self.running = running;
    }
    /// The next thing a person did.
    pub fn take_change(&mut self) -> Option<FlowChange> {
        self.changes.pop_front()
    }
    step_methods!(plan);

    fn restored(&mut self) {
        (self.chosen, self.loose, self.pull) = (None, None, None);
        self.changes.push_back(FlowChange::Edited);
    }
    fn edited(&mut self, before: Plan) -> bool {
        let changed = self.steps.keep(before, &self.plan);
        if changed {
            self.changes.push_back(FlowChange::Edited);
        }
        changed
    }
    /// Puts another box on the plane, in place of one with the same id.
    pub fn add(&mut self, node: FlowNode) {
        let before = self.plan.clone();
        match self.place(&node.id) {
            Some(i) => self.plan.nodes[i] = node,
            None => self.plan.nodes.push(node),
        }
        self.edited(before);
    }
    /// Connects two boxes. Says no when an end does not exist, or it would run in a circle.
    pub fn connect(&mut self, wire: FlowWire) -> bool {
        let before = self.plan.clone();
        self.fits(&wire) && {
            self.join(wire);
            self.edited(before)
        }
    }
    /// Chooses a box by its id, or none.
    pub fn choose(&mut self, id: Option<&str>) {
        self.chosen = id.and_then(|id| self.place(id)).map(Chosen::Node);
    }
    /// The id of the chosen box.
    #[must_use]
    pub fn chosen(&self) -> Option<&str> {
        match self.chosen? {
            Chosen::Node(i) => self.plan.nodes.get(i).map(|n| n.id.as_str()),
            Chosen::Wire(_) => None,
        }
    }
    fn place(&self, id: &str) -> Option<usize> {
        self.plan.nodes.iter().position(|n| n.id == id)
    }
    fn join(&mut self, wire: FlowWire) {
        let same = |w: &FlowWire| w.to == wire.to && w.input == wire.input;
        self.plan.wires.retain(|w| !same(w));
        self.plan.wires.push(wire);
    }
    fn fits(&self, wire: &FlowWire) -> bool {
        let (Some(from), Some(to)) = (self.place(&wire.from), self.place(&wire.to)) else {
            return false;
        };
        let nodes = &self.plan.nodes;
        let there = wire.output < nodes[from].outputs.len() && wire.input < nodes[to].inputs.len();
        there && (self.circles || !self.leads(&wire.to, &wire.from))
    }
    /// Whether one can get from one box to another along the lines.
    fn leads(&self, from: &str, to: &str) -> bool {
        let (mut open, mut seen) = (vec![from], std::collections::HashSet::from([from]));
        while let Some(at) = open.pop() {
            if at == to {
                return true;
            }
            for wire in self.plan.wires.iter().filter(|w| w.from == at) {
                if seen.insert(&wire.to) {
                    open.push(&wire.to);
                }
            }
        }
        false
    }
    /// Removes the chosen box with its lines, or the chosen line.
    pub fn remove(&mut self) -> bool {
        let before = self.plan.clone();
        match self.chosen.take() {
            Some(Chosen::Node(i)) if i < self.plan.nodes.len() => {
                let id = self.plan.nodes.remove(i).id;
                self.plan.wires.retain(|w| w.from != id && w.to != id);
                self.changes.push_back(FlowChange::Chosen(None));
            }
            Some(Chosen::Wire(i)) if i < self.plan.wires.len() => {
                self.plan.wires.remove(i);
            }
            _ => return false,
        }
        self.controls.set_focus(None);
        self.edited(before)
    }
    /// Puts the boxes in columns along the lines, with as few crossings as a few looks find.
    pub fn tidy(&mut self) {
        let before = self.plan.clone();
        let count = self.plan.nodes.len();
        let ends: Vec<(usize, usize)> = self
            .plan
            .wires
            .iter()
            .filter_map(|w| Some((self.place(&w.from)?, self.place(&w.to)?)))
            .collect();
        let mut column = vec![0_usize; count];
        // The longest way from a beginning. A circle ends after as many looks as there are boxes.
        for _ in 0..count {
            let mut still = true;
            for &(a, b) in &ends {
                if column[b] <= column[a] && column[a] + 1 < count.max(1) {
                    column[b] = column[a] + 1;
                    still = false;
                }
            }
            if still {
                break;
            }
        }
        let mut columns: Vec<Vec<usize>> = vec![Vec::new(); count];
        let mut order: Vec<usize> = (0..count).collect();
        order.sort_by(|a, b| {
            let y = |i: &usize| self.plan.nodes[*i].at.y;
            y(a).total_cmp(&y(b))
        });
        for i in order {
            columns[column[i]].push(i);
        }
        columns.retain(|c| !c.is_empty());
        let mut y = vec![0_f32; count];
        for _ in 0..4 {
            for column in &mut columns {
                let want = |i: usize, y: &[f32]| {
                    let near: Vec<f32> = ends
                        .iter()
                        .filter_map(|(a, b)| match (*a == i, *b == i) {
                            (true, _) => Some(y[*b]),
                            (_, true) => Some(y[*a]),
                            _ => None,
                        })
                        .collect();
                    if near.is_empty() {
                        y[i]
                    } else {
                        near.iter().sum::<f32>() / near.len() as f32
                    }
                };
                let wants: Vec<(usize, f32)> = column.iter().map(|i| (*i, want(*i, &y))).collect();
                let mut sorted = wants;
                sorted.sort_by(|a, b| a.1.total_cmp(&b.1));
                let highs = sorted.iter().map(|w| tall(&self.plan.nodes[w.0]) + 36.);
                let whole: f32 = highs.sum::<f32>() - 36.;
                let middle = sorted.iter().map(|w| w.1).sum::<f32>() / sorted.len().max(1) as f32;
                let mut top = middle - whole * 0.5;
                for (slot, (i, _)) in column.iter_mut().zip(&sorted) {
                    let high = tall(&self.plan.nodes[*i]);
                    *slot = *i;
                    y[*i] = top + high * 0.5;
                    top += high + 36.;
                }
            }
        }
        for (n, column) in columns.iter().enumerate() {
            for i in column {
                let node = &mut self.plan.nodes[*i];
                node.at = Point::new(n as f32 * (WIDE + 76.), (y[*i] - tall(node) * 0.5).round());
            }
        }
        self.edited(before);
    }
    fn bounds(&self) -> Rect {
        let mut all: Option<Rect> = None;
        for node in &self.plan.nodes {
            let r = Rect::new(node.at.x, node.at.y, WIDE, tall(node));
            all = Some(all.map_or(r, |a| {
                let (x, y) = (a.x.min(r.x), a.y.min(r.y));
                Rect::new(
                    x,
                    y,
                    a.right().max(r.right()) - x,
                    a.bottom().max(r.bottom()) - y,
                )
            }));
        }
        all.unwrap_or(Rect::new(0., 0., WIDE, HEAD))
    }
    /// The view that shows every box.
    fn all(&self, ctx: &UiContext<'_>) -> Eye {
        let (b, r) = (self.bounds(), self.field);
        let room = ctx.theme.spacing.s8;
        let k = ((r.width - room) / b.width).min((r.height - room) / b.height);
        let o = b.center();
        Eye {
            x: o.x,
            y: o.y,
            k: k.clamp(0.2, 1.),
        }
    }
    fn go(&mut self, to: Eye, t: &Theme) {
        if t.motion.reduced {
            (self.eye, self.way) = (to, None);
        } else if to != self.eye {
            let k = Animated::new(0., Pace::Normal, Easing::EaseOutCubic);
            self.way = Some((self.eye, to, k));
        }
    }
    fn zoom(&mut self, by: f32, at: Point) {
        self.way = None;
        let o = self.field.center();
        let k = (self.eye.k * by).clamp(0.2, 2.5);
        self.eye.x += (at.x - o.x) * (1. / self.eye.k - 1. / k);
        self.eye.y += (at.y - o.y) * (1. / self.eye.k - 1. / k);
        self.eye.k = k;
        self.hold();
    }
    /// Some of the boxes stay in view.
    fn hold(&mut self) {
        let b = self.bounds();
        self.eye.x = self.eye.x.clamp(b.x, b.right());
        self.eye.y = self.eye.y.clamp(b.y, b.bottom());
    }
    fn on(&self, x: f32, y: f32) -> Point {
        let o = self.field.center();
        Point::new(
            o.x + (x - self.eye.x) * self.eye.k,
            o.y + (y - self.eye.y) * self.eye.k,
        )
    }
    fn rect(&self, node: &FlowNode) -> Rect {
        let (o, k) = (self.on(node.at.x, node.at.y), self.eye.k);
        Rect::new(o.x, o.y, WIDE * k, tall(node) * k)
    }
    fn port(&self, node: usize, port: usize, out: bool) -> Point {
        let one = &self.plan.nodes[node];
        let x = one.at.x + if out { WIDE } else { 0. };
        let many = one.inputs.len().max(one.outputs.len()) > 1 || named(one);
        let y = one.at.y
            + if many {
                HEAD + LINE * (port as f32 + 0.5)
            } else {
                HEAD * 0.5
            };
        self.on(x, y)
    }
    fn ends(&self, wire: &FlowWire) -> Option<(Point, Point)> {
        let (a, b) = (self.place(&wire.from)?, self.place(&wire.to)?);
        Some((
            self.port(a, wire.output, true),
            self.port(b, wire.input, false),
        ))
    }
    fn act(&mut self, act: Act, ctx: &UiContext<'_>) {
        match act {
            Act::Press(UNDO) => {
                self.undo();
            }
            Act::Press(REDO) => {
                self.redo();
            }
            Act::Press(REMOVE) => {
                self.remove();
            }
            Act::Press(TIDY) => {
                self.tidy();
                let all = self.all(ctx);
                self.go(all, ctx.theme);
            }
            Act::Press(key @ (AWAY | CLOSER)) => {
                let from = self.way.as_ref().map_or(self.eye, |w| w.1);
                let by = if key == CLOSER { 1.4 } else { 1. / 1.4 };
                let k = (from.k * by).clamp(0.2, 2.5);
                self.go(Eye { k, ..from }, ctx.theme);
            }
            Act::Press(ALL) => {
                let all = self.all(ctx);
                self.go(all, ctx.theme);
            }
            Act::Press(key) if (WIRE..OUT).contains(&key) => {
                self.pick(Some(Chosen::Wire(key - WIRE)));
            }
            Act::Press(key) if key >= IN => {
                let (node, port) = ((key - IN) / PORTS, (key - IN) % PORTS);
                self.end_at(node, port);
            }
            Act::Drag(PLANE, at) => {
                let (from, eye) = *self.pan.get_or_insert((at, self.eye));
                self.way = None;
                self.eye.x = eye.x - (at.x - from.x) / eye.k;
                self.eye.y = eye.y - (at.y - from.y) / eye.k;
                self.hold();
            }
            Act::Drop(PLANE) => {
                let still = self.pan.take().is_some_and(|(_, eye)| eye == self.eye);
                if still {
                    self.loose = None;
                    self.pick(None);
                }
            }
            Act::Undo(PLANE) => {
                if let Some((_, eye)) = self.pan.take() {
                    self.eye = eye;
                }
            }
            // An output: a pull carries the line, and a press leaves it hanging for the next one.
            Act::Drag(key, at) if key >= OUT => {
                let (node, port) = ((key - OUT) / PORTS, (key - OUT) % PORTS);
                let before = (self.plan.clone(), self.chosen);
                let pull = self.pull.get_or_insert(Pull {
                    before: before.0,
                    from: at,
                    chosen: before.1,
                    at,
                    moved: false,
                });
                pull.moved |= (at.x - pull.from.x).hypot(at.y - pull.from.y) >= 6.;
                let end = pull.moved.then_some(at);
                self.loose = Some((node, port, end));
            }
            Act::Drop(key) if key >= OUT => {
                let moved = self.pull.take().is_some_and(|p| p.moved);
                if let (true, Some((_, _, Some(at)))) = (moved, self.loose) {
                    match self.near(at) {
                        Some((node, port)) => self.end_at(node, port),
                        None => self.loose = None,
                    }
                }
            }
            Act::Undo(key) if key >= OUT => (self.pull, self.loose) = (None, None),
            Act::Drag(key, at) => {
                let i = key - NODE;
                if self.pull.is_none() {
                    let chosen = self.chosen;
                    self.chosen = Some(Chosen::Node(i));
                    self.pull = Some(Pull {
                        before: self.plan.clone(),
                        from: at,
                        chosen,
                        at: self.plan.nodes[i].at,
                        moved: false,
                    });
                    return;
                }
                let Some(pull) = &mut self.pull else { return };
                let (dx, dy) = (at.x - pull.from.x, at.y - pull.from.y);
                pull.moved |= dx.hypot(dy) >= 4.;
                if pull.moved {
                    // Boxes catch on lines eight units apart, so that they stand straight.
                    let k = self.eye.k;
                    let to = |v: f32| (v / 8.).round() * 8.;
                    let at = Point::new(to(pull.at.x + dx / k), to(pull.at.y + dy / k));
                    self.plan.nodes[i].at = at;
                }
            }
            Act::Drop(key) => {
                if let Some(pull) = self.pull.take() {
                    if pull.chosen != self.chosen {
                        let id = self.chosen().map(Into::into);
                        self.changes.push_back(FlowChange::Chosen(id));
                    }
                    self.edited(pull.before);
                }
                // A press on a box while a line hangs ends it there.
                if let (Some(i), Some(_)) = (key.checked_sub(NODE), self.loose) {
                    self.end_at(i, 0);
                }
            }
            Act::Undo(_) => {
                if let Some(pull) = self.pull.take() {
                    (self.plan, self.chosen) = (pull.before, pull.chosen);
                }
            }
            _ => {}
        }
    }
    fn pick(&mut self, what: Option<Chosen>) {
        if self.chosen != what {
            self.chosen = what;
            let id = self.chosen().map(Into::into);
            self.changes.push_back(FlowChange::Chosen(id));
        }
    }
    fn end_at(&mut self, node: usize, port: usize) {
        let Some((from, output, _)) = self.loose.take() else {
            return;
        };
        let nodes = &self.plan.nodes;
        if let (Some(from), Some(to)) = (nodes.get(from), nodes.get(node)) {
            let wire = FlowWire::new(&from.id, &to.id).with_ends(output, port);
            self.connect(wire);
        }
    }
    /// The input next to a point, or the first of the box under it.
    fn near(&self, at: Point) -> Option<(usize, usize)> {
        let mut best: Option<(f32, (usize, usize))> = None;
        for (i, node) in self.plan.nodes.iter().enumerate() {
            for port in 0..node.inputs.len().min(PORTS) {
                let o = self.port(i, port, false);
                let far = (o.x - at.x).hypot(o.y - at.y);
                if far < 28. && best.is_none_or(|b| far < b.0) {
                    best = Some((far, (i, port)));
                }
            }
        }
        best.map(|b| b.1).or_else(|| {
            let i = self
                .plan
                .nodes
                .iter()
                .rposition(|n| self.rect(n).contains_half_open(at))?;
            (!self.plan.nodes[i].inputs.is_empty()).then_some((i, 0))
        })
    }
    fn takes(&self, node: usize, port: usize) -> bool {
        self.loose.is_none_or(|(from, output, _)| {
            let nodes = &self.plan.nodes;
            nodes.get(from).is_some_and(|a| {
                self.fits(&FlowWire::new(&a.id, &nodes[node].id).with_ends(output, port))
            })
        })
    }
    fn tool_list(&self) -> Vec<Tool> {
        let w = &self.words.tools;
        let icon = Glyph::Icon;
        vec![
            Tool::new(UNDO, icon(IconName::Undo), &w[0], self.can_undo()),
            Tool::new(REDO, icon(IconName::Redo), &w[1], self.can_redo()),
            Tool::new(REMOVE, icon(IconName::Trash), &w[2], self.chosen.is_some()).apart(),
            Tool::new(
                TIDY,
                icon(IconName::Sparkles),
                &w[3],
                self.plan.nodes.len() > 1,
            ),
            Tool::new(AWAY, ZOOM_OUT, &w[4], true).apart(),
            Tool::new(CLOSER, ZOOM_IN, &w[5], true),
            Tool::new(ALL, icon(IconName::Maximize), &w[6], true),
        ]
    }
    fn paint_wire(&self, c: &mut Canvas<'_>, (a, b): (Point, Point), width: f32, ink: Color) {
        let line = bent(a, b);
        trace(c, &line, width, ink);
    }
    fn paint_node(&self, c: &mut Canvas<'_>, i: usize, ctx: &UiContext<'_>) {
        let (t, p) = (ctx.theme, &ctx.theme.palette);
        let node = &self.plan.nodes[i];
        let (r, k) = (self.rect(node), self.eye.k);
        let look = self.controls.look(self.id, NODE + i, ctx);
        let on = self.chosen == Some(Chosen::Node(i));
        let round = CornerRadii::all(t.radii.lg * k.min(1.));
        let raised = if look.press && self.pull.as_ref().is_some_and(|p| p.moved) {
            3
        } else {
            1
        };
        c.draw_elevation_shadow(r, round, raised, t.mode);
        let fill = if look.hover && !on {
            p.surface_raised.mix(p.hover, 0.5)
        } else {
            p.surface_raised
        };
        c.fill_rounded_rect(r, round, fill);
        let (width, edge) = if on {
            (t.focus_width, p.accent)
        } else {
            (t.border_width(), p.border)
        };
        c.stroke_rounded_rect(r, round, width, edge);
        ring(c, r, round, look, t);
        let color = data_color(t, node.color.unwrap_or(i));
        let head = HEAD * k;
        let mut x = r.x + 12. * k;
        if let Some(icon) = node.icon {
            let side = 32. * k;
            let at = Rect::new(x, r.y + (head - side) * 0.5, side, side);
            c.fill_rounded_rect(
                at,
                CornerRadii::all(t.radii.md * k.min(1.)),
                color.mix(p.surface, 0.8),
            );
            glyph(
                c,
                middle(at, 18. * k),
                Glyph::Icon(icon),
                (1.6 * k).max(1.),
                color.mix(p.text, 0.2),
            );
            x = at.right() + 10. * k;
        }
        // Words that cannot be read any more are left out.
        let size = t.type_scale.copy * k.min(1.4);
        if size < 9. {
            let bar = Rect::new(x, r.y + head * 0.42, (r.right() - x) * 0.7, head * 0.16);
            c.fill_rounded_rect(bar, CornerRadii::all(2.), p.muted.with_alpha(0.5));
            return;
        }
        let small = t.type_scale.label * k.min(1.4);
        let (high, low) = (font::line_height(size), font::line_height(small));
        let wide = r.right() - x - 10. * k;
        let both = !node.text.is_empty();
        let top = r.y + (head - high - if both { low } else { 0. }) * 0.5;
        line_label(
            c,
            Rect::new(x, top, wide, high),
            &node.title,
            size,
            FontWeight::SemiBold,
            p.text,
            false,
        );
        if both {
            let at = Rect::new(x, top + high, wide, low);
            line_label(
                c,
                at,
                &node.text,
                small,
                FontWeight::Regular,
                p.muted,
                false,
            );
        }
        if named(node) || node.inputs.len().max(node.outputs.len()) > 1 {
            c.fill_rect(
                Rect::new(r.x + 1., r.y + head - 1., r.width - 2., 1.),
                p.border_subtle,
            );
            let half = r.width * 0.5 - 14. * k;
            for (n, name) in node.inputs.iter().enumerate() {
                let y = r.y + head + LINE * k * n as f32;
                let at = Rect::new(r.x + 12. * k, y, half, LINE * k);
                line_label(c, at, name, small, FontWeight::Regular, p.muted, false);
            }
            for (n, name) in node.outputs.iter().enumerate() {
                let y = r.y + head + LINE * k * n as f32;
                let at = Rect::new(r.center().x, y, half + 2. * k, LINE * k);
                text(c, t, at, name, (small, FontWeight::Regular), p.muted, 1.);
            }
        }
    }
    fn paint_ports(&self, c: &mut Canvas<'_>, i: usize, ctx: &UiContext<'_>) {
        let (t, p) = (ctx.theme, &ctx.theme.palette);
        let node = &self.plan.nodes[i];
        let far = (5.5 * self.eye.k).clamp(3., 8.);
        for (out, count) in [(false, node.inputs.len()), (true, node.outputs.len())] {
            for port in 0..count.min(PORTS) {
                let o = self.port(i, port, out);
                let key = if out { OUT } else { IN } + i * PORTS + port;
                let look = self.controls.look(self.id, key, ctx);
                let joined = self.plan.wires.iter().any(|w| {
                    if out {
                        w.from == node.id && w.output == port
                    } else {
                        w.to == node.id && w.input == port
                    }
                });
                let held = self.loose.is_some_and(|l| out && (l.0, l.1) == (i, port));
                let open = self.loose.is_some() && !out && self.takes(i, port);
                let more = if look.hover || held || open { 1.35 } else { 1. };
                let color = data_color(t, node.color.unwrap_or(i));
                let ink = if held || open {
                    p.accent
                } else if joined {
                    color
                } else {
                    p.border_strong
                };
                if open {
                    c.fill_circle(o, far * 2.2, p.accent.with_alpha(0.18));
                }
                c.fill_circle(o, far * more + 2., p.surface);
                c.fill_circle(o, far * more, ink);
                if !joined && !held {
                    c.fill_circle(o, far * more - 2., p.surface_raised);
                }
                ring(
                    c,
                    around(o, far * 2.8),
                    CornerRadii::all(far * 1.4),
                    look,
                    t,
                );
            }
        }
    }
}
fn named(node: &FlowNode) -> bool {
    node.inputs
        .iter()
        .chain(&node.outputs)
        .any(|n| !n.is_empty())
}
fn tall(node: &FlowNode) -> f32 {
    let lines = node.inputs.len().max(node.outputs.len());
    if lines > 1 || named(node) {
        HEAD + LINE * lines as f32 + 8.
    } else {
        HEAD
    }
}
/// The way of a line: out to the right, over, and in from the left.
fn bent(a: Point, b: Point) -> Vec<Point> {
    let far = ((b.x - a.x).abs() * 0.5).clamp(24., 140.) + if b.x < a.x { 30. } else { 0. };
    let (c, d) = (Point::new(a.x + far, a.y), Point::new(b.x - far, b.y));
    let length = (b.x - a.x).abs() + (b.y - a.y).abs() + far;
    let n = (length / 9.).clamp(10., 60.) as usize;
    (0..=n)
        .map(|i| {
            let k = i as f32 / n as f32;
            let m = 1. - k;
            let (w0, w1, w2, w3) = (m * m * m, 3. * m * m * k, 3. * m * k * k, k * k * k);
            Point::new(
                a.x * w0 + c.x * w1 + d.x * w2 + b.x * w3,
                a.y * w0 + c.y * w1 + d.y * w2 + b.y * w3,
            )
        })
        .collect()
}
impl Widget for NodeFlow {
    fn id(&self) -> WidgetId {
        self.id
    }
    fn measure(&self, c: Constraints, ctx: &UiContext<'_>) -> Size {
        let s = ctx.theme.spacing;
        let wide = c.max_width.min(s.s8 * 32.);
        let tools = Tools::height(&self.tool_list(), wide, ctx);
        c.constrain(Size::new(wide, tools + s.s2 + self.high))
    }
    fn fills_width(&self) -> bool {
        true
    }
    fn layout(&mut self, r: Rect, ctx: &UiContext<'_>) -> LayoutNode {
        let (p, s) = (&ctx.theme.palette, ctx.theme.spacing);
        self.controls.start();
        let list = self.tool_list();
        let tools = Rect::new(r.x, r.y, r.width, Tools::height(&list, r.width, ctx));
        let mut row = std::mem::take(&mut self.tools);
        row.lay(list, tools, &mut self.controls, ctx);
        self.tools = row;
        let top = tools.bottom() + s.s2;
        self.field = Rect::new(r.x, top, r.width, (r.bottom() - top).max(1.));
        if std::mem::take(&mut self.fresh) {
            self.eye = self.all(ctx);
            // On a phone words are more useful than the whole plan. It begins at the first box.
            let least = 0.72;
            if self.eye.k < least {
                let b = self.bounds();
                let half = self.field.width * 0.5 / least - s.s4 / least;
                self.eye = Eye {
                    x: b.x + half,
                    y: b.center().y,
                    k: least,
                };
            }
        }
        let field = self.field;
        let least = target(ctx);
        let seen: Vec<(usize, Rect)> = self
            .plan
            .nodes
            .iter()
            .enumerate()
            .filter_map(|(i, n)| Some((i, self.rect(n).intersection(&field)?)))
            .filter(|(_, r)| r.width > s.s2 && r.height > s.s2)
            .collect();
        // What lies on top comes first.
        for &(i, _) in seen.iter().rev() {
            let node = &self.plan.nodes[i];
            for (out, names) in [(true, &node.outputs), (false, &node.inputs)] {
                for (port, name) in names.iter().enumerate().take(PORTS) {
                    let o = self.port(i, port, out);
                    if !field.contains_half_open(o) {
                        continue;
                    }
                    let words = &self.words.ports[usize::from(!out)];
                    let words = words.replace("{node}", &node.title).replace("{port}", name);
                    let zone = kept(around(o, least), field);
                    let key = if out { OUT } else { IN } + i * PORTS + port;
                    let on = out || self.takes(i, port);
                    let deed = if out {
                        Deed::Turn([0., 0., 1., 1.], String::new())
                    } else {
                        Deed::Press
                    };
                    self.controls.add(key, zone, words.trim_end(), deed, on);
                    let side = (LINE * self.eye.k).clamp(s.s4, least);
                    self.controls.exact(around(o, side));
                    if out {
                        self.controls.grip(zone);
                    }
                }
            }
        }
        self.controls.next_row();
        for &(i, shown) in seen.iter().rev() {
            let node = &self.plan.nodes[i];
            let on = self.chosen == Some(Chosen::Node(i));
            let deed = Deed::Turn([0., 0., 1., 1.], String::new());
            let zone = kept(reach(shown, least), field);
            self.controls
                .add(NODE + i, zone, node.title.as_str(), deed, true);
            self.controls.exact(shown);
            self.controls.among(on);
            self.controls.grip(zone);
        }
        self.controls.next_row();
        for (i, wire) in self.plan.wires.iter().enumerate() {
            let Some((a, b)) = self.ends(wire) else {
                continue;
            };
            let line = bent(a, b);
            let o = line[line.len() / 2];
            if !field.contains_half_open(o) || i >= OUT - WIRE {
                continue;
            }
            let title = |id: &str| self.place(id).map_or("", |i| self.plan.nodes[i].title());
            let words = self.words.wire.replace("{from}", title(&wire.from));
            let words = words.replace("{to}", title(&wire.to));
            let zone = kept(around(o, least), field);
            self.controls.add(WIRE + i, zone, words, Deed::Press, true);
            self.controls.among(self.chosen == Some(Chosen::Wire(i)));
        }
        let text = format!("{:.0} %", self.eye.k * 100.);
        let deed = Deed::Turn([f64::from(self.eye.k), 0.2, 2.5, 0.2], text);
        self.controls
            .add(PLANE, field, self.words.name.as_str(), deed, true);
        // Whatever can be pressed comes before the plane below it.
        self.controls.exact(Rect::ZERO);
        if !self.fixed {
            self.controls.grip(field);
        }
        let nodes = self.controls.nodes();
        frame(self.id, &self.words.name, r, nodes).with_contrast(p.text, p.bg, false)
    }
    fn paint(&self, c: &mut Canvas<'_>, ctx: &UiContext<'_>) {
        let (t, p, s) = (ctx.theme, &ctx.theme.palette, ctx.theme.spacing);
        self.tools.paint(c, self.id, &self.controls, ctx);
        let r = self.field;
        well(c, r, t);
        let look = self.controls.look(self.id, PLANE, ctx);
        ring(c, r, CornerRadii::all(t.radii.md), look, t);
        c.push_clip(r.inset(Insets::all(1.)));
        // Dots that go along, and grow apart instead of getting thick.
        let mut step = 24. * self.eye.k;
        while step < 14. {
            step *= 2.;
        }
        let o = self.on(0., 0.);
        let first = |o: f32, from: f32| o + ((from - o) / step).ceil() * step;
        let mut y = first(o.y, r.y);
        while y < r.bottom() {
            let mut x = first(o.x, r.x);
            while x < r.right() {
                c.fill_rect(
                    Rect::new(x - 0.75, y - 0.75, 1.5, 1.5),
                    p.border_strong.with_alpha(0.55),
                );
                x += step;
            }
            y += step;
        }
        let k = self.eye.k.clamp(0.5, 1.3);
        for (i, wire) in self.plan.wires.iter().enumerate() {
            let Some((a, b)) = self.ends(wire) else {
                continue;
            };
            let away = a.x.max(b.x) + 150. < r.x
                || a.x.min(b.x) - 150. > r.right()
                || a.y.max(b.y) < r.y
                || a.y.min(b.y) > r.bottom();
            if away {
                continue;
            }
            let from = self.place(&wire.from).unwrap_or(0);
            let on = self.chosen == Some(Chosen::Wire(i));
            let look = self.controls.look(self.id, WIRE + i, ctx);
            let color = data_color(t, self.plan.nodes[from].color.unwrap_or(from));
            let ink = if on {
                p.accent
            } else {
                color.mix(p.surface, if look.hover { 0.1 } else { 0.3 })
            };
            let width = if on || look.hover { 3. } else { 2. };
            self.paint_wire(c, (a, b), width * k, ink);
            if self.running && !t.motion.reduced {
                let line = bent(a, b);
                for n in 0..2 {
                    let at = (self.phase + n as f32 * 0.5 + i as f32 * 0.13).fract();
                    let at = at * (line.len() - 1) as f32;
                    let (j, part) = (at as usize, at.fract());
                    let (a, b) = (line[j], line[(j + 1).min(line.len() - 1)]);
                    let o = Point::new(a.x + (b.x - a.x) * part, a.y + (b.y - a.y) * part);
                    c.fill_circle(o, 4. * k, p.surface);
                    c.fill_circle(o, 3. * k, color);
                }
            }
            if look.focus {
                let line = bent(a, b);
                ring(
                    c,
                    around(line[line.len() / 2], s.s5),
                    CornerRadii::all(s.s2),
                    look,
                    t,
                );
            }
        }
        for (i, node) in self.plan.nodes.iter().enumerate() {
            if self.rect(node).inflate(s.s4).intersection(&r).is_some() {
                self.paint_node(c, i, ctx);
                self.paint_ports(c, i, ctx);
            }
        }
        if let Some((node, port, end)) = self.loose {
            let from = self.port(node, port, true);
            if let Some(end) = end {
                let end = self
                    .near(end)
                    .filter(|(n, p)| self.takes(*n, *p))
                    .map_or(end, |(n, p)| self.port(n, p, false));
                self.paint_wire(c, (from, end), 2.5 * k, p.accent);
                c.fill_circle(end, 5. * k, p.accent);
            }
            let size = t.type_scale.label;
            let words = &self.words.hint;
            let wide = font::measure_text(words, size, FontWeight::Medium)
                .width
                .ceil()
                + s.s6;
            let high = font::line_height(size) + s.s2;
            let at = Rect::new(
                r.center().x - wide * 0.5,
                r.bottom() - high - s.s3,
                wide,
                high,
            );
            c.fill_rounded_rect(at, CornerRadii::all(high * 0.5), p.text);
            line_label(c, at, words, size, FontWeight::Medium, p.bg, true);
        }
        c.pop_clip();
    }
    fn wants_tick(&self) -> bool {
        self.way.is_some() || self.running
    }
    fn handle_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> EventResponse {
        const DONE: EventResponse = EventResponse::HANDLED_REPAINT;
        let mut response = match *e {
            Event::Tick { dt_ms } => {
                let moves = self.way.is_some() || self.running && !ctx.theme.motion.reduced;
                if let Some((from, to, k)) = &mut self.way {
                    k.set_target(1., &ctx.theme.motion);
                    k.advance(dt_ms, &ctx.theme.motion);
                    let v = k.value();
                    let mix = |a: f32, b: f32| a + (b - a) * v;
                    self.eye = Eye {
                        x: mix(from.x, to.x),
                        y: mix(from.y, to.y),
                        k: mix(from.k, to.k),
                    };
                    if v >= 1. {
                        self.eye = *to;
                        self.way = None;
                    }
                }
                self.phase = (self.phase + dt_ms / 1600.).fract();
                EventResponse {
                    needs_repaint: moves,
                    ..EventResponse::IGNORED
                }
            }
            Event::Magnify { pos, delta } if self.field.contains_half_open(pos) => {
                self.zoom((1. + delta).max(0.1), pos);
                DONE
            }
            Event::Scroll {
                pos,
                delta_x,
                delta_y,
                modifiers,
            } if self.field.contains_half_open(pos) => {
                if modifiers.primary() || modifiers.ctrl {
                    self.zoom((-delta_y * 0.01).exp2(), pos);
                    DONE
                } else if self.fixed {
                    EventResponse::IGNORED
                } else {
                    self.way = None;
                    self.eye.x += delta_x / self.eye.k;
                    self.eye.y += delta_y / self.eye.k;
                    self.hold();
                    DONE
                }
            }
            Event::KeyDown { .. } if self.key(e, ctx) => DONE,
            _ => {
                let (mut response, act) = self.controls.event(self.id, e, ctx);
                if let Some(act) = act {
                    self.act(act, ctx);
                }
                if let Event::PointerMove(pos) = *e {
                    if self.controls.at(pos) == Some(PLANE) && self.pull.is_none() {
                        response.cursor = Some(if self.pan.is_some() {
                            crate::input::CursorIcon::Grabbing
                        } else {
                            crate::input::CursorIcon::Grab
                        });
                    }
                }
                response
            }
        };
        response.request_tick |= self.wants_tick();
        response
    }
    craft_access!();
}
impl NodeFlow {
    fn key(&mut self, e: &Event, ctx: &UiContext<'_>) -> bool {
        let Event::KeyDown { key, modifiers, .. } = *e else {
            return false;
        };
        if !ctx.is_focused(self.id) {
            return false;
        }
        if let Some(back) = undo_key(e) {
            return if back { self.undo() } else { self.redo() };
        }
        if modifiers.primary() || modifiers.ctrl || modifiers.meta {
            return false;
        }
        match key {
            Key::Delete | Key::Backspace => return self.remove(),
            Key::Escape if self.loose.is_some() && self.pull.is_none() => {
                self.loose = None;
                return true;
            }
            Key::Character('+' | '=') => {
                self.act(Act::Press(CLOSER), ctx);
                return true;
            }
            Key::Character('-') => {
                self.act(Act::Press(AWAY), ctx);
                return true;
            }
            _ => {}
        }
        let enter = matches!(key, Key::Enter | Key::Character(' '));
        match self.controls.focused() {
            Some(at) if (OUT..IN).contains(&at) && enter => {
                self.loose = Some(((at - OUT) / PORTS, (at - OUT) % PORTS, None));
                true
            }
            Some(at) if (NODE..WIRE).contains(&at) => {
                let i = at - NODE;
                if enter {
                    if self.loose.is_some() {
                        self.end_at(i, 0);
                    } else {
                        self.pick(Some(Chosen::Node(i)));
                    }
                    return true;
                }
                let Some((dx, dy)) = arrow(key) else {
                    return false;
                };
                let (dx, dy) = (dx as f32, dy as f32);
                if modifiers.shift {
                    let before = self.plan.clone();
                    self.pick(Some(Chosen::Node(i)));
                    let node = &mut self.plan.nodes[i];
                    node.at = Point::new(node.at.x + dx * 8., node.at.y + dy * 8.);
                    self.edited(before);
                    return true;
                }
                // The box that is nearest in that direction.
                let here = self.plan.nodes[i].at;
                let far = |n: &FlowNode| {
                    let (x, y) = (n.at.x - here.x, n.at.y - here.y);
                    let (along, beside) = (x * dx + y * dy, (x * dy).abs() + (y * dx).abs());
                    (along > 1.).then_some(along + beside * 2.)
                };
                let all = self.plan.nodes.iter().enumerate();
                let next = all.filter_map(|(i, n)| Some((i, far(n)?)));
                if let Some((next, _)) = next.min_by(|a, b| a.1.total_cmp(&b.1)) {
                    self.pick(Some(Chosen::Node(next)));
                    self.controls.set_focus(Some(NODE + next));
                    let node = &self.plan.nodes[next];
                    let r = self.rect(node);
                    if r.intersection(&self.field) != Some(r) {
                        let (at, k) = (node.at, self.eye.k);
                        let to = Eye {
                            x: at.x + WIDE * 0.5,
                            y: at.y + tall(node) * 0.5,
                            k,
                        };
                        self.go(to, ctx.theme);
                    }
                }
                true
            }
            Some(PLANE) => {
                let Some((dx, dy)) = arrow(key) else {
                    return false;
                };
                self.way = None;
                self.eye.x += dx as f32 * 40. / self.eye.k;
                self.eye.y += dy as f32 * 40. / self.eye.k;
                self.hold();
                true
            }
            _ => false,
        }
    }
}
