//! [`HandoffGraph`]: agents and the work passing between them.
use super::super::common::{Chrome, Cmd, Doc, Metrics, Model, Shell, Stop, metrics, model_widget};
use super::{MAX_TEXT, bounded, count, named, one_line, status_line, target_gap, width_of};
use crate::{
    AccessRole, Canvas, Color, CornerRadii, Event, EventResponse, FontWeight, Insets, Key, Point,
    Rect, Semantics, Theme, UiContext, font,
    widgets::{ActivityState, ButtonVariant},
};
use std::collections::{HashMap, HashSet};

/// Most agents drawn. The widget says how many it leaves out.
const MAX_AGENTS: usize = 48;
/// Most handoffs kept; the oldest go first.
const MAX_HANDOFFS: usize = 400;
/// Most exchanges of one agent that are written out.
const EXCHANGES: usize = 6;
/// Time a parcel takes from one agent to the next.
const TRAVEL_MS: f32 = 2000.;

const STATUS: u64 = 1;
const OPEN: u64 = 2;
const NOTE: u64 = 3;
// One stable action per contributor so an update cannot redirect a press.
const INSPECT: u64 = 10;
const AGENT: u64 = 100;
const LINE: u64 = 1000;

/// How far a handoff is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HandoffState {
    /// Agreed on, but the work is not ready.
    Waiting,
    /// On its way to the other agent.
    Passing,
    /// The other agent has it.
    Accepted,
    /// `from` sends it back to `to` to be changed.
    Returned,
}

/// One agent of a [`HandoffGraph`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HandoffAgent {
    id: String,
    name: String,
    task: String,
    state: ActivityState,
}

impl HandoffAgent {
    /// An idle agent. `id` connects it to its handoffs.
    #[must_use]
    pub fn new(id: impl Into<String>, name: impl AsRef<str>) -> Self {
        Self {
            id: id.into(),
            name: named(name.as_ref(), "Unnamed agent"),
            task: String::new(),
            state: ActivityState::Idle,
        }
    }
    /// What the agent is doing, in a few words.
    #[must_use]
    pub fn with_task(mut self, task: impl AsRef<str>) -> Self {
        self.task = one_line(task.as_ref());
        self
    }
    /// Sets the agent's state.
    #[must_use]
    pub fn with_state(mut self, state: ActivityState) -> Self {
        self.state = state;
        self
    }
}

/// A piece of work one agent gives to another.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Handoff {
    from: String,
    to: String,
    what: String,
    state: HandoffState,
}

impl Handoff {
    /// Work on its way from one agent id to another.
    #[must_use]
    pub fn new(from: impl Into<String>, to: impl Into<String>, what: impl AsRef<str>) -> Self {
        Self {
            from: from.into(),
            to: to.into(),
            what: bounded(what.as_ref(), MAX_TEXT.min(2000)),
            state: HandoffState::Passing,
        }
    }
    /// Sets how far it is.
    #[must_use]
    pub fn with_state(mut self, state: HandoffState) -> Self {
        self.state = state;
        self
    }
}

/// Agents as a graph, with the work moving between them.
///
/// Work goes from left to right; what an agent sends back returns below. Where there is no room
/// for columns the agents form a list with the same connections in its margin. A parcel travels
/// along a connection while work is on its way, a dashed line waits, and a line with a crossed
/// end was returned. Selecting an agent, by click or arrow keys, brings out its connections and
/// lists what it got and gave.
///
/// ```
/// use rusty_gui::prelude::*;
/// let mut graph = HandoffGraph::new(
///     vec![HandoffAgent::new("plan", "Planner"), HandoffAgent::new("build", "Builder")],
///     vec![Handoff::new("plan", "build", "Endpoint plan")],
/// );
/// graph.set_agent("build", ActivityState::Working, "Adds the endpoint");
/// graph.set_handoff_state("plan", "build", HandoffState::Accepted);
/// if let Some(id) = graph.take_opened() {
///     // Show the agent's own page.
/// #   let _ = id;
/// }
/// ```
#[derive(Debug)]
pub struct HandoffGraph {
    shell: Shell,
    title: String,
    agents: Vec<HandoffAgent>,
    /// Ids of the agents there is no room for.
    left_out: HashSet<String>,
    handoffs: Vec<Handoff>,
    selected: Option<String>,
    opened: Option<String>,
    travel: f32,
    join: Option<Join>,
}

#[derive(Debug)]
struct Join {
    recipient: String,
    contributors: Vec<String>,
}

/// A connection between two agents with everything that went over it.
struct Wire {
    from: usize,
    to: usize,
    /// The newest handoff decides how it looks.
    last: usize,
    count: usize,
}

/// Something in a column: an agent, or a long wire passing by.
#[derive(Clone, Copy, PartialEq)]
enum Cell {
    Agent(usize),
    Wire(usize),
}

/// Where everything goes, relative to the graph's own corner.
struct Plan {
    boxes: Vec<Rect>,
    /// Points of a smooth line per wire.
    lines: Vec<Vec<Point>>,
    height: f32,
}

impl HandoffGraph {
    /// Draws `agents` and their `handoffs`. A handoff to an unknown agent appears with the agent.
    #[must_use]
    pub fn new(agents: Vec<HandoffAgent>, handoffs: Vec<Handoff>) -> Self {
        let mut this = Self {
            shell: Shell::new(),
            title: "Handoffs".into(),
            agents: Vec::new(),
            left_out: HashSet::new(),
            handoffs: Vec::new(),
            selected: None,
            opened: None,
            travel: 0.,
            join: None,
        };
        for a in agents {
            this.push_agent(a);
        }
        for h in handoffs {
            this.push_handoff(h);
        }
        this
    }
    /// Replaces the heading.
    #[must_use]
    pub fn with_title(mut self, title: impl AsRef<str>) -> Self {
        self.title = one_line(title.as_ref());
        self
    }
    /// Track one expected delivery from each distinct contributor. Only the newest
    /// retained handoff to this recipient counts. A missing handoff remains outstanding.
    /// The first outstanding contributor can be inspected directly from the heading.
    #[must_use]
    pub fn with_join(
        mut self,
        recipient: &str,
        contributors: impl IntoIterator<Item = impl AsRef<str>>,
    ) -> Self {
        let mut seen = HashSet::new();
        let contributors: Vec<_> = contributors
            .into_iter()
            .map(|id| id.as_ref().to_owned())
            .filter(|id| id != recipient && seen.insert(id.clone()))
            .collect();
        self.join = (!contributors.is_empty()).then(|| Join {
            recipient: recipient.to_owned(),
            contributors,
        });
        self
    }
    /// Selects an agent.
    #[must_use]
    pub fn with_selected(mut self, id: &str) -> Self {
        self.select(id);
        self
    }
    /// Selects an agent.
    pub fn select(&mut self, id: &str) {
        self.selected = self.agent(id).map(|_| id.to_owned());
    }
    /// The selected agent.
    #[must_use]
    pub fn selected(&self) -> Option<&str> {
        self.selected.as_deref()
    }
    /// Adds an agent, or replaces the one with the same id.
    pub fn push_agent(&mut self, agent: HandoffAgent) {
        if let Some(old) = self.agents.iter_mut().find(|a| a.id == agent.id) {
            *old = agent;
        } else if self.agents.len() < MAX_AGENTS {
            self.agents.push(agent);
        } else {
            self.left_out.insert(agent.id);
        }
    }
    /// Updates what an agent does.
    pub fn set_agent(&mut self, id: &str, state: ActivityState, task: impl AsRef<str>) {
        if let Some(a) = self.agents.iter_mut().find(|a| a.id == id) {
            a.state = state;
            a.task = one_line(task.as_ref());
        }
    }
    /// Adds a handoff.
    pub fn push_handoff(&mut self, handoff: Handoff) {
        if self.handoffs.len() >= MAX_HANDOFFS {
            self.handoffs.remove(0);
        }
        self.handoffs.push(handoff);
    }
    /// Changes the newest handoff between two agents.
    pub fn set_handoff_state(&mut self, from: &str, to: &str, state: HandoffState) {
        let mut newest = self.handoffs.iter_mut().rev();
        if let Some(h) = newest.find(|h| h.from == from && h.to == to) {
            h.state = state;
        }
    }
    /// The agent the person asked to see.
    pub fn take_opened(&mut self) -> Option<String> {
        self.opened.take()
    }

    fn agent(&self, id: &str) -> Option<usize> {
        self.agents.iter().position(|a| a.id == id)
    }
    fn wires(&self) -> Vec<Wire> {
        let ids: HashMap<&str, usize> = self
            .agents
            .iter()
            .enumerate()
            .map(|(i, a)| (a.id.as_str(), i))
            .collect();
        let mut at: HashMap<(usize, usize), usize> = HashMap::new();
        let mut out: Vec<Wire> = Vec::new();
        for (last, h) in self.handoffs.iter().enumerate() {
            let (Some(&from), Some(&to)) = (ids.get(h.from.as_str()), ids.get(h.to.as_str()))
            else {
                continue;
            };
            if from == to {
                continue;
            }
            let i = *at.entry((from, to)).or_insert_with(|| {
                out.push(Wire {
                    from,
                    to,
                    last,
                    count: 0,
                });
                out.len() - 1
            });
            out[i].last = last;
            out[i].count += 1;
        }
        out
    }

    /// Column of every agent: one to the right of whoever it gets work from. Work that goes back
    /// to an earlier agent does not count.
    fn layers(&self, wires: &[Wire]) -> Vec<usize> {
        let n = self.agents.len();
        let mut layer = vec![0; n];
        let mut left: Vec<usize> = (0..n)
            .map(|i| wires.iter().filter(|w| w.to == i).count())
            .collect();
        let mut done = vec![false; n];
        for _ in 0..n {
            // Without a free agent there is a circle, and the first one given breaks it.
            let free = (0..n).find(|&i| !done[i] && left[i] == 0);
            let Some(i) = free.or_else(|| (0..n).find(|&i| !done[i])) else {
                break;
            };
            done[i] = true;
            for w in wires.iter().filter(|w| w.from == i && !done[w.to]) {
                layer[w.to] = layer[w.to].max(layer[i] + 1);
                left[w.to] = left[w.to].saturating_sub(1);
            }
        }
        layer
    }

    /// Columns from left to right, or `None` when they do not fit in `w`.
    fn columns(&self, wires: &[Wire], w: f32, box_h: f32, ctx: &UiContext<'_>) -> Option<Plan> {
        let s = ctx.theme.spacing;
        let layer = self.layers(wires);
        let n = layer.iter().max().map_or(0, |l| l + 1);
        let (least, most) = (s.s8 * 4.5, s.s8 * 7.);
        let gap = s.s8 * 2.;
        if n == 0 || (w - gap * (n - 1) as f32) / (n as f32) < least {
            return None;
        }
        let box_w = ((w - gap * 2. * (n - 1) as f32) / n as f32).clamp(least, most);
        let gap = if n > 1 {
            ((w - box_w * n as f32) / (n - 1) as f32).min(s.s8 * 6.)
        } else {
            0.
        };
        let used = box_w * n as f32 + gap * (n - 1) as f32;
        let left = (w - used).max(0.) * 0.5;

        let mut cells: Vec<Vec<Cell>> = vec![Vec::new(); n];
        for (i, l) in layer.iter().enumerate() {
            cells[*l].push(Cell::Agent(i));
        }
        for (k, wire) in wires.iter().enumerate() {
            for column in cells
                .iter_mut()
                .take(layer[wire.to])
                .skip(layer[wire.from] + 1)
            {
                column.push(Cell::Wire(k));
            }
        }
        // Order each column by where its connections come from, then once more from the right.
        let place = |column: &[Cell], cell: Cell| {
            let i = column.iter().position(|c| *c == cell)?;
            Some((i as f32 + 0.5) / column.len() as f32)
        };
        for pass in 0..2 {
            for step in 1..n {
                let l = if pass == 0 { step } else { n - 1 - step };
                let next = if pass == 0 { l - 1 } else { l + 1 };
                let beside = cells[next].clone();
                let weight = |cell: Cell| {
                    let mut sum = 0.;
                    let mut count = 0.;
                    for (k, w) in wires.iter().enumerate() {
                        let (here, there) = if pass == 0 {
                            (w.to, w.from)
                        } else {
                            (w.from, w.to)
                        };
                        if cell == Cell::Agent(here) || cell == Cell::Wire(k) {
                            let at = place(&beside, Cell::Wire(k))
                                .or_else(|| place(&beside, Cell::Agent(there)));
                            if let Some(at) = at {
                                sum += at;
                                count += 1.;
                            }
                        }
                    }
                    if count > 0. { sum / count } else { 0.5 }
                };
                let mut keyed: Vec<(f32, Cell)> =
                    cells[l].iter().map(|c| (weight(*c), *c)).collect();
                keyed.sort_by(|a, b| a.0.total_cmp(&b.0));
                cells[l] = keyed.into_iter().map(|(_, c)| c).collect();
            }
        }
        let row_gap = s.s4;
        let high = |c: &Cell| match c {
            Cell::Agent(_) => box_h,
            Cell::Wire(_) => s.s3,
        };
        let total = |column: &[Cell]| {
            column.iter().map(high).sum::<f32>() + row_gap * column.len().saturating_sub(1) as f32
        };
        let height = cells.iter().map(|c| total(c)).fold(0., f32::max);
        let mut boxes = vec![Rect::ZERO; self.agents.len()];
        let mut via: HashMap<(usize, usize), f32> = HashMap::new();
        for (l, column) in cells.iter().enumerate() {
            let mut y = (height - total(column)) * 0.5;
            let x = left + l as f32 * (box_w + gap);
            for cell in column {
                match cell {
                    Cell::Agent(i) => boxes[*i] = Rect::new(x, y, box_w, box_h),
                    Cell::Wire(k) => {
                        via.insert((*k, l), y + s.s3 * 0.5);
                    }
                }
                y += high(cell) + row_gap;
            }
        }
        // Several wires at one side of a box spread out instead of meeting in one point.
        let port = |k: usize, out: bool| {
            let w = &wires[k];
            let me = if out { w.from } else { w.to };
            let same: Vec<usize> = (0..wires.len())
                .filter(|&j| {
                    let o = &wires[j];
                    let forward = layer[o.from] < layer[o.to];
                    forward && if out { o.from == me } else { o.to == me }
                })
                .collect();
            let far = |j: usize| {
                boxes[if out { wires[j].to } else { wires[j].from }]
                    .center()
                    .y
            };
            let mut order = same;
            order.sort_by(|a, b| far(*a).total_cmp(&far(*b)));
            let i = order.iter().position(|j| *j == k).unwrap_or(0) as f32;
            let spread = (box_h * 0.5 / order.len().max(1) as f32).min(s.s3);
            boxes[me].center().y + (i - (order.len() as f32 - 1.) * 0.5) * spread
        };
        let mut lanes = 0;
        let lines = wires
            .iter()
            .enumerate()
            .map(|(k, wire)| {
                let (a, b) = (boxes[wire.from], boxes[wire.to]);
                if layer[wire.from] < layer[wire.to] {
                    let mut stops = vec![Point::new(a.right(), port(k, true))];
                    for l in layer[wire.from] + 1..layer[wire.to] {
                        if let Some(y) = via.get(&(k, l)) {
                            let x = left + l as f32 * (box_w + gap);
                            stops.push(Point::new(x, *y));
                            stops.push(Point::new(x + box_w, *y));
                        }
                    }
                    stops.push(Point::new(b.x, port(k, false)));
                    stops
                        .windows(2)
                        .flat_map(|p| sideways(p[0], p[1]))
                        .collect()
                } else {
                    // Back to an earlier agent: below everything, each in its own lane. Where
                    // another agent stands below, the wire keeps to the space between columns.
                    lanes += 1;
                    let y = height + s.s3 + lanes as f32 * s.s3;
                    let off = s.s4 + (lanes % 4) as f32 * s.s2;
                    let covered = |i: usize| {
                        let me = boxes[i];
                        boxes.iter().any(|b| b.x == me.x && b.y > me.y)
                    };
                    let aside = (gap * 0.5).min(s.s4 + (lanes % 3) as f32 * s.s1);
                    let p = Point::new;
                    let mut path = if covered(wire.from) {
                        let side = a.bottom() - s.s2;
                        vec![
                            p(a.right(), side),
                            p(a.right() + aside, side),
                            p(a.right() + aside, y),
                        ]
                    } else {
                        let x = a.center().x - off * 0.5;
                        vec![p(x, a.bottom()), p(x, y)]
                    };
                    if covered(wire.to) {
                        let side = b.bottom() - s.s2;
                        let x = b.right() + aside;
                        path.extend([p(x, y), p(x, side), p(b.right(), side)]);
                    } else {
                        let x = b.center().x + off * 0.5;
                        path.extend([p(x, y), p(x, b.bottom())]);
                    }
                    rounded(&path, s.s3)
                }
            })
            .collect();
        let height = height
            + if lanes > 0 {
                s.s3 * (lanes + 2) as f32
            } else {
                0.
            };
        Some(Plan {
            boxes,
            lines,
            height,
        })
    }

    /// A list with the connections as arcs in its left margin.
    fn list(&self, wires: &[Wire], w: f32, box_h: f32, ctx: &UiContext<'_>) -> Plan {
        let s = ctx.theme.spacing;
        let layer = self.layers(wires);
        let mut order: Vec<usize> = (0..self.agents.len()).collect();
        order.sort_by_key(|&i| (layer[i], i));
        let row_gap = target_gap(ctx).max(s.s3);
        let margin = if wires.is_empty() { 0. } else { s.s8 * 1.25 };
        let mut boxes = vec![Rect::ZERO; self.agents.len()];
        let mut place = vec![0; self.agents.len()];
        for (row, &i) in order.iter().enumerate() {
            let y = row as f32 * (box_h + row_gap);
            boxes[i] = Rect::new(margin, y, w - margin, box_h);
            place[i] = row;
        }
        let far = wires
            .iter()
            .map(|w| place[w.from].abs_diff(place[w.to]))
            .max()
            .unwrap_or(1)
            .max(1) as f32;
        let lines = wires
            .iter()
            .map(|wire| {
                let (a, b) = (boxes[wire.from], boxes[wire.to]);
                let span = place[wire.from].abs_diff(place[wire.to]) as f32;
                let depth = margin * (0.4 + 0.55 * span / far);
                // Leaving below the middle and arriving above it keeps both directions apart.
                let from = Point::new(a.x, a.center().y + s.s1_5);
                let to = Point::new(b.x, b.center().y - s.s1_5);
                let k = depth * 4. / 3.;
                curve(
                    from,
                    Point::new(from.x - k, from.y),
                    Point::new(to.x - k, to.y),
                    to,
                )
            })
            .collect();
        let rows = order.len() as f32;
        Plan {
            boxes,
            lines,
            height: rows * box_h + (rows - 1.).max(0.) * row_gap,
        }
    }

    fn describe(&self, i: usize) -> String {
        let a = &self.agents[i];
        let mut out = vec![a.state.label().to_owned()];
        if !a.task.is_empty() {
            out.push(a.task.clone());
        }
        let (skipped, last) = self.exchanges(i);
        if skipped > 0 {
            out.push(earlier(skipped));
        }
        out.extend(last.into_iter().map(|(_, text)| text));
        out.join(". ")
    }
    /// What agent `i` got and gave most recently, newest last, as sentences, and how many
    /// exchanges came before. This runs for every agent and frame, so it writes only what fits.
    fn exchanges(&self, i: usize) -> (usize, Vec<(HandoffState, String)>) {
        let id = &self.agents[i].id;
        let name = |id: &str| self.agent(id).map_or("an agent", |k| &self.agents[k].name);
        let mine = |h: &&Handoff| h.from != h.to && (h.from == *id || h.to == *id);
        let skipped = self.handoffs.iter().filter(mine).count();
        let skipped = skipped.saturating_sub(EXCHANGES);
        let last = self.handoffs.iter().filter(mine).skip(skipped);
        let last = last
            .map(|h| {
                let what = &h.what;
                let text = if h.from == *id {
                    let to = name(&h.to);
                    match h.state {
                        HandoffState::Waiting => format!("Will pass “{what}” to {to}"),
                        HandoffState::Passing => format!("Passing “{what}” to {to}"),
                        HandoffState::Accepted => format!("Passed “{what}” to {to}"),
                        HandoffState::Returned => format!("Returned “{what}” to {to}"),
                    }
                } else {
                    let from = name(&h.from);
                    match h.state {
                        HandoffState::Waiting => format!("Waits for “{what}” from {from}"),
                        HandoffState::Passing => format!("“{what}” is coming from {from}"),
                        HandoffState::Accepted => format!("Got “{what}” from {from}"),
                        HandoffState::Returned => format!("“{what}” returned by {from}"),
                    }
                };
                (h.state, text)
            })
            .collect();
        (skipped, last)
    }
    fn join_status(&self) -> Option<(String, Option<usize>)> {
        let join = self.join.as_ref()?;
        let target = &self.agents[self.agent(&join.recipient)?].name;
        let mut latest = HashMap::new();
        for h in &self.handoffs {
            if h.to == join.recipient {
                latest.insert(&h.from, h);
            }
        }
        let mut received = 0;
        let mut first = None;
        for source in &join.contributors {
            let delivery = latest.get(source).copied();
            if delivery.is_some_and(|h| h.state == HandoffState::Accepted) {
                received += 1;
            } else if first.is_none() {
                first = Some((self.agent(source), delivery));
            }
        }
        let mut text = format!(
            "{target} received {received} of {}.",
            join.contributors.len()
        );
        let Some((index, delivery)) = first else {
            return Some((text, None));
        };
        let name = index.map_or("a contributor", |i| self.agents[i].name.as_str());
        let reason = match delivery {
            Some(h) if h.state == HandoffState::Returned => {
                format!("{name} sent “{}” back.", h.what)
            }
            Some(h) if h.state == HandoffState::Passing => {
                format!("“{}” is on its way from {name}.", h.what)
            }
            Some(h) => format!("Waiting for “{}” from {name}.", h.what),
            None => format!("Waiting for {name}."),
        };
        text.push(' ');
        text.push_str(&reason);
        Some((text, index))
    }

    // The graph paints only the latest parcel per wire. Earlier parcels must not keep
    // a settled window alive or appear as the current work in the heading.
    fn moving(&self) -> Option<&Handoff> {
        let mut seen = HashSet::new();
        self.handoffs.iter().rev().find(|h| {
            seen.insert((&h.from, &h.to))
                && h.state == HandoffState::Passing
                && h.from != h.to
                && self.agent(&h.from).is_some()
                && self.agent(&h.to).is_some()
        })
    }
    fn summary(&self) -> String {
        if self.agents.is_empty() {
            return "No agents yet".into();
        }
        if let Some(h) = self.moving() {
            let name = |id| self.agent(id).map_or("", |i| &self.agents[i].name);
            return format!(
                "{} is passing “{}” to {}",
                name(&h.from),
                h.what,
                name(&h.to)
            );
        }
        let working = self
            .agents
            .iter()
            .filter(|a| a.state == ActivityState::Working)
            .count();
        let mut text = format!(
            "{}, {working} working",
            count(self.agents.len(), "agent", "agents")
        );
        let failed = self
            .agents
            .iter()
            .filter(|a| a.state == ActivityState::Failed)
            .count();
        if failed > 0 {
            text.push_str(&format!(", {failed} failed"));
        }
        text
    }

    fn paint_box(&self, d: &mut Doc, i: usize, r: Rect, m: &Metrics, t: &Theme) {
        let (s, p) = (t.spacing, &t.palette);
        let a = &self.agents[i];
        let key = AGENT + i as u64;
        let on = self.selected.as_deref() == Some(&a.id);
        let hot = self.shell.nav.hover == Some(key);
        let (line, edge) = if on {
            (t.input_border_width(), p.text)
        } else {
            (t.border_width(), p.control_border(hot))
        };
        let fill = if hot { p.hover } else { p.surface_raised };
        // The card's own color first: hover fills can be translucent.
        d.rect(r, t.radii.control(), Some(p.surface), None);
        d.rect(r, t.radii.control(), Some(fill), Some((line, edge)));
        d.status(Point::new(r.x + s.s3 + s.s1_5, r.center().y), a.state);
        let x = r.x + s.s3 + s.s3 + s.s2;
        let w = (r.right() - x - s.s2).max(1.);
        let (name_h, task_h) = (font::line_height(m.copy), font::line_height(m.label));
        let about = if a.task.is_empty() {
            a.state.label()
        } else {
            &a.task
        };
        let top = r.center().y - (name_h + task_h) * 0.5;
        d.strong(Rect::new(x, top, w, name_h), &a.name, m.copy, p.text);
        d.text(
            Rect::new(x, top + name_h, w, task_h),
            about,
            m.label,
            p.muted,
        );
        d.stop(
            Stop::new(key, r, &a.name)
                .described(self.describe(i))
                .semantics(Semantics::new(AccessRole::Button).pressed(on))
                .arrow(),
        );
    }

    /// The selected agent's exchanges. Returns the height used.
    #[allow(clippy::too_many_arguments)]
    fn detail(
        &self,
        d: &mut Doc,
        i: usize,
        x: f32,
        y: f32,
        w: f32,
        m: &Metrics,
        ctx: &UiContext<'_>,
    ) -> f32 {
        let t = ctx.theme;
        let (s, p) = (t.spacing, &t.palette);
        let a = &self.agents[i];
        let from = d.cmds.len();
        let (ix, iw) = (x + m.pad, (w - m.pad * 2.).max(1.));
        let mut yy = y + s.s2;
        let button = "Open";
        let bw = super::button_width(button, m, ctx);
        let title = format!("{}, {}", a.name, a.state.label().to_lowercase());
        let beside = (iw - bw - s.s2).max(1.);
        // A name too long to stand beside the button is shown whole, with the button below.
        let fits = width_of(&title, m.copy, FontWeight::SemiBold) <= beside;
        let open = if fits {
            d.strong(Rect::new(ix, yy, beside, m.row), &title, m.copy, p.text);
            Rect::new(ix + iw - bw, yy, bw, m.row)
        } else {
            yy += s.s1;
            yy += d.para(ix, yy, iw, &title, m.copy, p.text) + s.s1;
            Rect::new(ix, yy, bw, m.row)
        };
        d.stop(
            Stop::new(OPEN, open, format!("Open {}", a.name))
                .labelled(button)
                .chrome(Chrome::Button(if fits {
                    ButtonVariant::Ghost
                } else {
                    ButtonVariant::Secondary
                })),
        );
        yy += m.row + s.s1;
        if !a.task.is_empty() {
            yy += d.para(ix, yy, iw, &a.task, m.copy, p.muted) + s.s2;
        }
        let (skipped, all) = self.exchanges(i);
        if skipped > 0 {
            let line = Rect::new(ix, yy, iw, font::line_height(m.label));
            d.text(line, &earlier(skipped), m.label, p.muted);
            yy += line.height + s.s1_5;
        }
        for (k, (state, text)) in all.iter().enumerate() {
            let glyph = match state {
                HandoffState::Waiting => ActivityState::Queued,
                HandoffState::Passing => ActivityState::Working,
                HandoffState::Accepted => ActivityState::Done,
                HandoffState::Returned => ActivityState::Failed,
            };
            let tx = ix + s.s3 + s.s2;
            let h = d.para(tx, yy, (ix + iw - tx).max(1.), text, m.copy, p.text);
            let line = font::line_height(m.copy);
            d.status(Point::new(ix + s.s1_5, yy + line * 0.5), glyph);
            let r = Rect::new(ix, yy, iw, h);
            d.stop(Stop::new(LINE + k as u64, r, text).passive(AccessRole::ListItem));
            yy += h + s.s1_5;
        }
        if all.is_empty() {
            let line = Rect::new(ix, yy, iw, font::line_height(m.copy));
            d.text(line, "Nothing handed over yet.", m.copy, p.muted);
            yy += line.height + s.s1_5;
        }
        yy += m.pad - s.s1_5;
        let r = Rect::new(x, y, w, yy - y);
        let back = Cmd::Rect {
            r,
            radius: t.radii.md,
            fill: Some(p.surface_sunken),
            stroke: None,
        };
        d.cmds.insert(from, back);
        r.height
    }
}

fn earlier(n: usize) -> String {
    count(n, "earlier handoff", "earlier handoffs")
}

/// Points along a cubic curve, as many as its bend needs to look round.
fn curve(a: Point, b: Point, c: Point, d: Point) -> Vec<Point> {
    // How far the pieces may stray from the curve, in points.
    const STRAY: f32 = 0.06;
    let bend = |p: Point, q: Point, r: Point| (p.x - 2. * q.x + r.x).hypot(p.y - 2. * q.y + r.y);
    let n = (0.75 * bend(a, b, c).max(bend(b, c, d)) / STRAY).sqrt();
    let n = n.ceil().clamp(2., 64.) as usize;
    (0..=n)
        .map(|i| {
            let t = i as f32 / n as f32;
            let u = 1. - t;
            let k = [u * u * u, 3. * u * u * t, 3. * u * t * t, t * t * t];
            Point::new(
                k[0] * a.x + k[1] * b.x + k[2] * c.x + k[3] * d.x,
                k[0] * a.y + k[1] * b.y + k[2] * c.y + k[3] * d.y,
            )
        })
        .collect()
}

/// A line that leaves and arrives horizontally.
fn sideways(a: Point, b: Point) -> Vec<Point> {
    let k = (b.x - a.x) * 0.5;
    curve(a, Point::new(a.x + k, a.y), Point::new(b.x - k, b.y), b)
}

/// A path with round corners.
fn rounded(path: &[Point], r: f32) -> Vec<Point> {
    let mut out: Vec<Point> = path.first().copied().into_iter().collect();
    for three in path.windows(3) {
        let (a, b, c) = (three[0], three[1], three[2]);
        let toward = |q: Point| {
            let len = (q.x - b.x).hypot(q.y - b.y).max(0.01);
            let k = r.min(len * 0.5) / len;
            Point::new(b.x + (q.x - b.x) * k, b.y + (q.y - b.y) * k)
        };
        out.extend(curve(toward(a), b, b, toward(c)));
    }
    out.extend(path.last());
    out
}

/// The point at `share` of the line's length.
fn along(line: &[Point], share: f32) -> Point {
    let len = |p: &[Point]| (p[1].x - p[0].x).hypot(p[1].y - p[0].y);
    let total: f32 = line.windows(2).map(len).sum();
    let mut left = total * share.clamp(0., 1.);
    for pair in line.windows(2) {
        let l = len(pair);
        if l >= left && l > 0. {
            let f = left / l;
            return Point::new(
                pair[0].x + (pair[1].x - pair[0].x) * f,
                pair[0].y + (pair[1].y - pair[0].y) * f,
            );
        }
        left -= l;
    }
    line.last().copied().unwrap_or(Point::ZERO)
}

fn paint_wire(c: &mut Canvas<'_>, line: &[Point], state: HandoffState, strong: bool, t: &Theme) {
    let p = &t.palette;
    let ink = match (state, strong) {
        (HandoffState::Passing, _) => p.accent_ink,
        (HandoffState::Returned, _) => p.danger,
        (_, true) => p.text,
        _ => p.border_strong,
    };
    let w = if strong {
        t.focus_width
    } else {
        t.focus_width * 0.75
    };
    if state == HandoffState::Waiting {
        // Even dashes along the curve, whatever its pieces are.
        let len: f32 = line
            .windows(2)
            .map(|p| (p[1].x - p[0].x).hypot(p[1].y - p[0].y))
            .sum();
        let n = (len / t.spacing.s2).round().clamp(1., 200.);
        for i in 0..n as usize {
            let at = |f: f32| along(line, (i as f32 + f) / n);
            c.draw_line(at(0.2), at(0.8), w, ink);
        }
    } else {
        for pair in line.windows(2) {
            c.draw_line(pair[0], pair[1], w, ink);
        }
    }
    if let [.., from, to] = line {
        let from = line.get(line.len().saturating_sub(3)).unwrap_or(from);
        let len = (to.x - from.x).hypot(to.y - from.y).max(0.01);
        let (ux, uy) = ((to.x - from.x) / len, (to.y - from.y) / len);
        let k = t.spacing.s1_5;
        let end = |side: f32| {
            Point::new(
                to.x - ux * k - uy * side * k * 0.7,
                to.y - uy * k + ux * side * k * 0.7,
            )
        };
        c.draw_line(*to, end(1.), w, ink);
        c.draw_line(*to, end(-1.), w, ink);
        if state == HandoffState::Returned {
            // A cross on the line: returned is not only a color.
            let at = along(line, 0.5);
            let k = t.spacing.s1;
            c.fill_circle(at, k * 2., p.surface);
            c.draw_line(
                Point::new(at.x - k, at.y - k),
                Point::new(at.x + k, at.y + k),
                w,
                ink,
            );
            c.draw_line(
                Point::new(at.x - k, at.y + k),
                Point::new(at.x + k, at.y - k),
                w,
                ink,
            );
        }
    }
}

/// The parcel on its way. It grows out of the sender and shrinks into the receiver.
fn paint_parcel(c: &mut Canvas<'_>, line: &[Point], phase: f32, t: &Theme) {
    let share = phase * phase * (3. - 2. * phase);
    let grown = (phase.min(1. - phase) / 0.12).clamp(0., 1.);
    let side = t.spacing.s3 * grown;
    if side <= 0. {
        return;
    }
    let at = along(line, share);
    let p = &t.palette;
    let r = Rect::new(at.x - side * 0.5, at.y - side * 0.5, side, side);
    let radii = CornerRadii::all(side * 0.25);
    c.fill_rounded_rect(
        r.inflate(t.focus_width),
        CornerRadii::all(side * 0.4),
        p.surface,
    );
    c.fill_rounded_rect(r, radii, p.accent);
    // The string around it.
    let ink: Color = p.accent_text;
    let w = t.border_width() * grown;
    c.fill_rect(Rect::new(at.x - w * 0.5, r.y, w, side), ink);
    c.fill_rect(Rect::new(r.x, at.y - w * 0.5, side, w), ink);
}

impl Model for HandoffGraph {
    fn shell(&self) -> &Shell {
        &self.shell
    }
    fn shell_mut(&mut self) -> &mut Shell {
        &mut self.shell
    }
    fn node_name(&self) -> &'static str {
        "HandoffGraph"
    }
    fn semantics(&self) -> Semantics {
        Semantics::new(AccessRole::Group)
            .named(&self.title)
            .described(count(self.agents.len(), "agent", "agents"))
    }
    fn preferred_width(&self, ctx: &UiContext<'_>) -> f32 {
        ctx.theme.spacing.s8 * 22.
    }
    fn build(&self, o: Point, w: f32, ctx: &UiContext<'_>) -> Doc {
        let t = ctx.theme;
        let (s, p) = (t.spacing, &t.palette);
        let m = metrics(ctx);
        let mut d = Doc::new();
        let (x, iw) = (o.x + m.pad, (w - m.pad * 2.).max(1.));
        let mut y = o.y + m.pad;
        let line = font::line_height(m.copy);
        d.strong(Rect::new(x, y, iw, line), &self.title, m.copy, p.text);
        y += line;
        if let Some((text, inspect)) = self.join_status() {
            y += s.s1;
            let button = inspect.map(|i| (i, format!("Inspect {}", self.agents[i].name)));
            let bw = button
                .as_ref()
                .map_or(0., |(_, label)| super::button_width(label, &m, ctx).min(iw));
            let beside = button.is_some()
                && iw - bw - s.s3
                    >= (s.s8 * 10.).max(width_of(&self.title, m.copy, FontWeight::Medium));
            let width = if beside { iw - bw - s.s3 } else { iw };
            let h = d.para(x, y, width, &text, m.copy, p.muted);
            super::announce(&mut d, STATUS, Rect::new(x, y, width, h), &text);
            if let Some((i, label)) = button {
                let r = if beside {
                    Rect::new(x + iw - bw, y - line, bw, m.row)
                } else {
                    Rect::new(x, y + h + s.s2, if ctx.compact { iw } else { bw }, m.row)
                };
                d.stop(
                    Stop::new(INSPECT + i as u64, r, label)
                        .chrome(Chrome::Button(ButtonVariant::Secondary)),
                );
                y = (y + h).max(r.bottom());
            } else {
                y += h;
            }
            y += s.s4;
        } else {
            let status = Rect::new(x, y, iw, font::line_height(m.label));
            status_line(&mut d, STATUS, status, &self.summary(), p.muted, &m);
            y = status.bottom() + s.s4;
        }

        let wires = self.wires();
        let box_h = (line + font::line_height(m.label) + s.s2 * 2.).max(m.row);
        let wide = self.columns(&wires, iw, box_h, ctx);
        let beside = wide.is_some();
        let plan = wide.unwrap_or_else(|| self.list(&wires, iw, box_h, ctx));
        let picked = self.selected.as_deref().and_then(|id| self.agent(id));
        let shift = |q: Point| Point::new(q.x + x, q.y + y);
        let mut order: Vec<usize> = (0..wires.len()).collect();
        // The selected agent's wires lie on top.
        order.sort_by_key(|&k| picked == Some(wires[k].from) || picked == Some(wires[k].to));
        let mut labels: Vec<Rect> = Vec::new();
        let mut names: Vec<(Rect, String, bool)> = Vec::new();
        for k in order {
            let wire = &wires[k];
            let points: Vec<Point> = plan.lines[k].iter().map(|q| shift(*q)).collect();
            if points.len() < 2 {
                continue;
            }
            let last = &self.handoffs[wire.last];
            let state = last.state;
            let strong = picked == Some(wire.from) || picked == Some(wire.to);
            let phase = if t.motion.reduced { 0.5 } else { self.travel };
            let middle = along(&points, 0.5);
            let (first, end) = (points[0], points[points.len() - 1]);
            d.draw(move |c, ctx| {
                paint_wire(c, &points, state, strong, ctx.theme);
                if state == HandoffState::Passing {
                    paint_parcel(c, &points, phase, ctx.theme);
                }
            });
            // What it is, on the wire, where the gap has room and nothing else is written.
            let room = (end.x - first.x).abs() - s.s6;
            if beside && end.x > first.x {
                let mut text = last.what.replace('\n', " ");
                if wire.count > 1 {
                    text = format!("{} × {text}", wire.count);
                }
                let tw = width_of(&text, m.label, FontWeight::Medium) + s.s2 * 2.;
                let th = font::line_height(m.label) + s.s0_5 * 2.;
                let r = Rect::new(middle.x - tw * 0.5, middle.y - th * 0.5, tw, th);
                let clear = plan
                    .boxes
                    .iter()
                    .map(|b| Rect::new(b.x + x, b.y + y, b.width, b.height))
                    .chain(labels.iter().copied())
                    .all(|b| !b.overlaps(&r.inflate(s.s1), 0.));
                // Half a word says nothing; the agent's own list has the whole name.
                if clear && tw <= room {
                    labels.push(r);
                    names.push((r, text, strong));
                }
            }
        }
        // Above every line, so that none runs through a word.
        for (r, text, strong) in names {
            let edge = if strong { p.text } else { p.border };
            let line = (t.border_width(), edge);
            d.rect(r, r.height * 0.5, Some(p.surface_raised), Some(line));
            let ink = if strong { p.text } else { p.muted };
            d.text_center(r.inset(Insets::symmetric(s.s2, 0.)), &text, m.label, ink);
        }
        let mut stops: Vec<usize> = (0..self.agents.len()).collect();
        // Reading order: columns from the left, then from the top.
        stops.sort_by(|&a, &b| {
            let (a, b) = (plan.boxes[a], plan.boxes[b]);
            a.x.total_cmp(&b.x).then(a.y.total_cmp(&b.y))
        });
        for i in stops {
            let r = plan.boxes[i];
            self.paint_box(
                &mut d,
                i,
                Rect::new(r.x + x, r.y + y, r.width, r.height),
                &m,
                t,
            );
        }
        if self.agents.is_empty() {
            let r = Rect::new(x, y, iw, line);
            d.text(
                r,
                "Agents appear here as soon as they start.",
                m.copy,
                p.muted,
            );
            y += line;
        }
        y += plan.height;
        if !self.left_out.is_empty() {
            let text = match self.left_out.len() {
                1 => "1 more agent is not shown".to_owned(),
                n => format!("{n} more agents are not shown"),
            };
            let r = Rect::new(x, y + s.s2, iw, font::line_height(m.label));
            d.text(r, &text, m.label, p.muted);
            d.stop(Stop::new(NOTE, r, &text).passive(AccessRole::StaticText));
            y = r.bottom();
        }
        if let Some(i) = picked {
            y += s.s4;
            y += self.detail(&mut d, i, x, y, iw, &m, ctx);
        }
        y += m.pad;
        d.height = y - o.y;
        d.card_behind(Rect::new(o.x, o.y, w, d.height), t);
        d
    }
    fn pre_event(&mut self, e: &Event, ctx: &UiContext<'_>) -> Option<EventResponse> {
        let Event::KeyDown { key, modifiers, .. } = e else {
            return None;
        };
        if modifiers.alt || modifiers.ctrl || modifiers.meta {
            return None;
        }
        let at = self.shell.nav.focus_key(ctx, self.shell.id)?;
        let here = self.shell.nav.stop(at)?.rect;
        if at < AGENT {
            return None;
        }
        let boxes = self
            .shell
            .nav
            .stops()
            .iter()
            .filter(|s| s.key >= AGENT && !s.passive);
        let (cx, cy) = (here.center().x, here.center().y);
        let mut near: Vec<(f32, u64)> = boxes
            .filter_map(|s| {
                let (dx, dy) = (s.rect.center().x - cx, s.rect.center().y - cy);
                let (ahead, aside) = match key {
                    Key::ArrowRight => (dx, dy),
                    Key::ArrowLeft => (-dx, dy),
                    Key::ArrowDown => (dy, dx),
                    Key::ArrowUp => (-dy, dx),
                    Key::Home => (1. + s.rect.x + s.rect.y * 0.001, 0.),
                    Key::End => (1. - s.rect.x - s.rect.y * 0.001 + 1e6, 0.),
                    _ => return None,
                };
                // Something straight ahead wins over something close but aside.
                (ahead > 1.).then_some((ahead + aside.abs() * 2., s.key))
            })
            .collect();
        near.sort_by(|a, b| a.0.total_cmp(&b.0));
        if !matches!(
            key,
            Key::ArrowRight | Key::ArrowLeft | Key::ArrowDown | Key::ArrowUp | Key::Home | Key::End
        ) {
            return None;
        }
        let to = near.first().map_or(at, |n| n.1);
        self.shell.nav.focus_on(to);
        self.selected = self.agents.get((to - AGENT) as usize).map(|a| a.id.clone());
        Some(EventResponse::HANDLED_REPAINT)
    }
    fn activate(&mut self, key: u64, _ctx: &UiContext<'_>) -> EventResponse {
        if (INSPECT..AGENT).contains(&key) {
            let i = key - INSPECT;
            if let Some(agent) = self.agents.get(i as usize) {
                self.selected = Some(agent.id.clone());
                self.shell.nav.focus_on(AGENT + i);
            }
        } else if key == OPEN {
            self.opened.clone_from(&self.selected);
        } else if let Some(a) = key
            .checked_sub(AGENT)
            .and_then(|i| self.agents.get(i as usize))
        {
            // The first press shows the connections, the next one opens the agent.
            if self.selected.as_deref() == Some(&a.id) {
                self.opened = Some(a.id.clone());
            } else {
                self.selected = Some(a.id.clone());
            }
        }
        EventResponse::HANDLED_REPAINT
    }
    fn tick(&mut self, dt_ms: f32, ctx: &UiContext<'_>) -> EventResponse {
        if !self.animating(ctx) || !dt_ms.is_finite() || dt_ms <= 0. {
            return EventResponse::IGNORED;
        }
        self.travel = (self.travel + dt_ms / TRAVEL_MS).fract();
        EventResponse {
            needs_repaint: true,
            ..EventResponse::IGNORED
        }
    }
    fn animating(&self, ctx: &UiContext<'_>) -> bool {
        !ctx.theme.motion.reduced && self.moving().is_some()
    }
}
model_widget!(HandoffGraph);
