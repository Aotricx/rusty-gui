//! Ordered reasoning steps with status glyphs and expandable evidence.
use super::common::{Doc, Model, Shell, Stop, metrics, model_widget, text_width};
use crate::{
    AccessRole, EventResponse, IconName, Point, Rect, Semantics, UiContext, widgets::ActivityState,
};

/// One step of a [`ChainOfThought`].
#[derive(Clone, Debug)]
pub struct ChainStep {
    /// Short description such as "Searching the docs".
    pub label: String,
    /// Lifecycle of the step.
    pub state: ActivityState,
    /// Optional explanation shown when expanded.
    pub detail: Option<String>,
    /// Search results or sources consulted, shown as chips when expanded.
    pub results: Vec<String>,
    /// Image attachment captions, shown as tiles when expanded.
    pub images: Vec<String>,
}

impl ChainStep {
    /// Creates a step without evidence.
    #[must_use]
    pub fn new(label: impl Into<String>, state: ActivityState) -> Self {
        Self {
            label: label.into(),
            state,
            detail: None,
            results: Vec::new(),
            images: Vec::new(),
        }
    }
    /// Adds an expandable explanation.
    #[must_use]
    pub fn with_detail(mut self, text: impl Into<String>) -> Self {
        self.detail = Some(text.into());
        self
    }
    /// Adds search-result chips.
    #[must_use]
    pub fn with_results<I, S>(mut self, results: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        self.results = results.into_iter().map(Into::into).collect();
        self
    }
    /// Adds image attachment tiles identified by caption.
    #[must_use]
    pub fn with_images<I, S>(mut self, images: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        self.images = images.into_iter().map(Into::into).collect();
        self
    }
    fn expandable(&self) -> bool {
        self.detail.is_some() || !self.results.is_empty() || !self.images.is_empty()
    }
}

/// Ordered steps on a connected rail; steps with evidence expand in place.
#[derive(Debug)]
pub struct ChainOfThought {
    shell: Shell,
    title: String,
    steps: Vec<ChainStep>,
    expanded: Vec<bool>,
    open: bool,
}

impl ChainOfThought {
    /// Creates an open chain.
    #[must_use]
    pub fn new(steps: Vec<ChainStep>) -> Self {
        Self {
            shell: Shell::new(),
            title: "Chain of thought".into(),
            expanded: vec![false; steps.len()],
            steps,
            open: true,
        }
    }
    /// Replaces the header title.
    #[must_use]
    pub fn with_title(mut self, title: impl Into<String>) -> Self {
        self.title = title.into();
        self
    }
    /// Sets whether the whole chain is visible.
    #[must_use]
    pub fn with_open(mut self, open: bool) -> Self {
        self.open = open;
        self
    }
    /// Expands one step, if it has evidence.
    #[must_use]
    pub fn with_step_expanded(mut self, index: usize, expanded: bool) -> Self {
        self.set_step_expanded(index, expanded);
        self
    }
    /// Appends a step.
    pub fn push_step(&mut self, step: ChainStep) {
        self.steps.push(step);
        self.expanded.push(false);
    }
    /// Updates a step's lifecycle.
    pub fn set_step_state(&mut self, index: usize, state: ActivityState) {
        if let Some(s) = self.steps.get_mut(index) {
            s.state = state;
        }
    }
    /// Expands or collapses a step that has evidence.
    pub fn set_step_expanded(&mut self, index: usize, expanded: bool) {
        if let (Some(s), Some(e)) = (self.steps.get(index), self.expanded.get_mut(index)) {
            *e = expanded && s.expandable();
        }
    }
    /// Whether a step shows its evidence.
    #[must_use]
    pub fn is_step_expanded(&self, index: usize) -> bool {
        self.expanded.get(index).copied().unwrap_or(false)
    }
    /// Whether the whole chain is visible.
    #[must_use]
    pub fn is_open(&self) -> bool {
        self.open
    }
    /// Opens or closes the whole chain.
    pub fn set_open(&mut self, open: bool) {
        self.open = open;
    }
    /// Number of steps.
    #[must_use]
    pub fn step_count(&self) -> usize {
        self.steps.len()
    }
}

impl Model for ChainOfThought {
    fn shell(&self) -> &Shell {
        &self.shell
    }
    fn shell_mut(&mut self) -> &mut Shell {
        &mut self.shell
    }
    fn build(&self, o: Point, w: f32, ctx: &UiContext<'_>) -> Doc {
        let t = ctx.theme;
        let s = t.spacing;
        let p = &t.palette;
        let m = metrics(ctx);
        let mut d = Doc::new();
        let count = format!("{} steps", self.steps.len());
        let head = d.disclosure(
            Rect::new(o.x, o.y, w, m.row),
            0,
            &self.title,
            self.open,
            ctx,
        );
        let cw = text_width(&count, m.label);
        d.text(
            Rect::new(
                head.x,
                head.y,
                (head.width - cw - s.s2).max(0.),
                head.height,
            ),
            &self.title,
            m.copy,
            p.text,
        );
        d.text(
            Rect::new(
                (head.right() - cw).max(head.x),
                head.y,
                cw.min(head.width),
                head.height,
            ),
            &count,
            m.label,
            p.muted,
        );
        let mut y = o.y + m.row;
        if !self.open {
            d.height = y - o.y;
            return d;
        }
        y += m.gap;
        let rail_x = o.x + s.s2 + m.icon * 0.5;
        let tx = o.x + s.s2 + m.icon + s.s2;
        let n = self.steps.len();
        for (i, step) in self.steps.iter().enumerate() {
            let row = Rect::new(o.x, y, w, m.row);
            let key = 1 + i as u64;
            let name = format!("{}, {}", step.label, step.state.label());
            if step.expandable() {
                d.stop(
                    Stop::new(key, row, name)
                        .chrome(super::common::Chrome::Row)
                        .expanded(self.expanded[i])
                        .arrow(),
                );
            } else {
                d.stop(Stop::new(key, row, name).passive(AccessRole::ListItem));
            }
            d.status(Point::new(rail_x, row.center().y), step.state);
            let idle = matches!(step.state, ActivityState::Idle | ActivityState::Queued);
            let mut label = Rect::new(tx, row.y, (row.right() - tx - s.s2).max(0.), row.height);
            if step.expandable() {
                label.width = (label.width - m.icon - s.s2).max(0.);
                let a = Rect::new(
                    row.right() - s.s2 - m.icon,
                    row.center().y - m.icon * 0.5,
                    m.icon,
                    m.icon,
                );
                d.icon(
                    a,
                    if self.expanded[i] {
                        IconName::ChevronDown
                    } else {
                        IconName::ChevronRight
                    },
                    p.muted,
                );
            }
            d.text(
                label,
                &step.label,
                m.copy,
                if idle { p.muted } else { p.text },
            );
            y += m.row;
            if self.expanded[i] {
                let cw = (w - (tx - o.x) - s.s2).max(1.);
                if let Some(detail) = &step.detail {
                    y += d.para(tx, y, cw, detail, m.copy, p.muted) + s.s2;
                }
                if !step.results.is_empty() {
                    let chip_h = t.control_heights.xs;
                    let mut x = tx;
                    for r in &step.results {
                        let cwid = (text_width(r, m.label) + s.s3 * 2.).min(cw);
                        if x + cwid > tx + cw && x > tx {
                            x = tx;
                            y += chip_h + s.s1;
                        }
                        let chip = Rect::new(x, y, cwid, chip_h);
                        d.rect(chip, t.radii.pill, Some(p.surface_sunken), None);
                        d.text_center(chip, r, m.label, p.muted);
                        x += cwid + s.s1;
                    }
                    y += chip_h + s.s2;
                }
                if !step.images.is_empty() {
                    let tile_h = s.s8 * 2.;
                    let mut x = tx;
                    for cap in &step.images {
                        let tile_w = (text_width(cap, m.label) + s.s4 * 2.)
                            .max(s.s8 * 3.)
                            .min(cw);
                        if x + tile_w > tx + cw && x > tx {
                            x = tx;
                            y += tile_h + s.s2;
                        }
                        let r = Rect::new(x, y, tile_w, tile_h);
                        d.rect(
                            r,
                            t.radii.md,
                            Some(p.surface_sunken),
                            Some((t.focus_width * 0.5, p.border_subtle)),
                        );
                        let ic = Rect::new(r.center().x - s.s3, r.y + s.s2, s.s6, s.s6);
                        d.icon(ic, IconName::File, p.muted);
                        d.text_center(
                            Rect::new(
                                r.x + s.s1,
                                ic.bottom() + s.s1,
                                r.width - s.s2,
                                r.bottom() - ic.bottom() - s.s2,
                            ),
                            cap,
                            m.label,
                            p.muted,
                        );
                        x += tile_w + s.s2;
                    }
                    y += tile_h + s.s2;
                }
            }
            if i + 1 < n {
                d.line(
                    Point::new(rail_x, row.center().y + s.s2 + s.s1),
                    Point::new(rail_x, y + m.row * 0.5 - s.s2 - s.s1),
                    p.border_strong,
                );
            }
            y += m.gap;
        }
        d.height = (y - m.gap - o.y).max(m.row);
        d
    }
    fn semantics(&self) -> Semantics {
        Semantics::new(AccessRole::List).named(format!("{} steps", self.title))
    }
    fn node_name(&self) -> &'static str {
        "ChainOfThought"
    }
    fn activate(&mut self, key: u64, _ctx: &UiContext<'_>) -> EventResponse {
        if key == 0 {
            self.open = !self.open;
        } else if let Some(e) = self.expanded.get_mut((key - 1) as usize) {
            *e = !*e;
        }
        EventResponse::HANDLED_REPAINT
    }
}
model_widget!(ChainOfThought);
