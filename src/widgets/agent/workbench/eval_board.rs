//! [`EvalBoard`]: test cases by models, with scores, their uncertainty and what got worse.
use super::super::common::{Chrome, Doc, Metrics, Model, Shell, Stop, metrics, model_widget};
use super::{
    MAX_TEXT, bounded, button_row, count, distinct, named, one_line, percent, status_line, unit,
    width_of,
};
use crate::{
    AccessRole, AccessSort, Canvas, CornerRadii, EventResponse, FontWeight, IconName, Point, Rect,
    Semantics, Theme, UiContext, font, widgets::ButtonVariant,
};
use std::{
    cmp::Ordering,
    collections::{HashMap, VecDeque},
    sync::{Mutex, OnceLock},
};

/// Most models compared.
const MAX_MODELS: usize = 8;
/// Cases shown before "Show more".
const PAGE: usize = 50;

const FILTER: u64 = 1;
const MORE: u64 = 2;
const STATUS: u64 = 3;
const DETAIL: u64 = 4;
const EMPTY: u64 = 5;
const COLUMN: u64 = 100;
const RUN: u64 = 200;
const MEAN: u64 = 300;
const OUTPUT: u64 = 400;
const ROW: u64 = 1 << 20;
const GROUP: u64 = 2 << 20;

/// How a score moved against its baseline.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScoreChange {
    /// No baseline, or the difference is within the uncertainty.
    Same,
    /// Better than the uncertainty explains.
    Better,
    /// Worse than the uncertainty explains: a regression.
    Worse,
}

/// The score of one model on one case, from 0 to 1.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EvalScore {
    value: Option<f32>,
    interval: Option<(f32, f32)>,
    baseline: Option<f32>,
}

impl EvalScore {
    /// A finished score. A value that is not a number is no score, like [`running`](Self::running).
    #[must_use]
    pub fn new(value: f32) -> Self {
        Self {
            value: (!value.is_nan()).then(|| unit(value)),
            interval: None,
            baseline: None,
        }
    }
    /// A case that has no score yet.
    #[must_use]
    pub fn running() -> Self {
        Self {
            value: None,
            interval: None,
            baseline: None,
        }
    }
    /// The range the true score is likely in, for example a 95% interval.
    #[must_use]
    pub fn with_interval(mut self, low: f32, high: f32) -> Self {
        let v = self.value.unwrap_or(0.);
        // The range always contains the score, whatever was passed.
        self.interval = Some((unit(low).min(v), unit(high).max(v)));
        self
    }
    /// The score of the version to compare with.
    #[must_use]
    pub fn with_baseline(mut self, baseline: f32) -> Self {
        self.baseline = baseline.is_finite().then(|| unit(baseline));
        self
    }
    /// How the score moved. A difference inside the interval is not a change.
    #[must_use]
    pub fn change(&self) -> ScoreChange {
        let (Some(v), Some(base)) = (self.value, self.baseline) else {
            return ScoreChange::Same;
        };
        let (low, high) = self.interval.unwrap_or((v, v));
        if base > high && self.points() != 0 {
            ScoreChange::Worse
        } else if base < low && self.points() != 0 {
            ScoreChange::Better
        } else {
            ScoreChange::Same
        }
    }
    /// Difference to the baseline in whole percentage points.
    fn points(&self) -> i32 {
        match (self.value, self.baseline) {
            (Some(v), Some(b)) => ((v - b) * 100.).round() as i32,
            _ => 0,
        }
    }
    fn spoken(&self, model: &str) -> String {
        let Some(v) = self.value else {
            return format!("{model} is still running");
        };
        let mut out = format!("{model} {}", percent(v));
        if let Some((low, high)) = self.interval {
            out.push_str(&format!(", between {} and {}", percent(low), percent(high)));
        }
        let by = self.points().unsigned_abs();
        match self.change() {
            ScoreChange::Worse => out.push_str(&format!(", down {by} points, a regression")),
            ScoreChange::Better => out.push_str(&format!(", up {by} points")),
            ScoreChange::Same if by > 0 => {
                out.push_str(", no clear change");
            }
            ScoreChange::Same => {}
        }
        out
    }
}

/// One test case of an [`EvalBoard`].
#[derive(Clone, Debug, PartialEq)]
pub struct EvalCase {
    id: String,
    name: String,
    group: String,
    question: String,
    scores: Vec<EvalScore>,
    outputs: Vec<String>,
}

impl EvalCase {
    /// A case without scores. `id` comes back in events.
    #[must_use]
    pub fn new(id: impl Into<String>, name: impl AsRef<str>) -> Self {
        Self {
            id: id.into(),
            name: named(name.as_ref(), "Unnamed case"),
            group: String::new(),
            question: String::new(),
            scores: Vec::new(),
            outputs: Vec::new(),
        }
    }
    /// Puts the case under a heading. Cases of one group should follow each other.
    #[must_use]
    pub fn with_group(mut self, group: impl AsRef<str>) -> Self {
        self.group = one_line(group.as_ref());
        self
    }
    /// One score per model, in the order of the board's models.
    #[must_use]
    pub fn with_scores(mut self, scores: impl IntoIterator<Item = EvalScore>) -> Self {
        self.scores = scores.into_iter().take(MAX_MODELS).collect();
        self
    }
    /// What the models were asked, shown when the row is open.
    #[must_use]
    pub fn with_question(mut self, question: impl AsRef<str>) -> Self {
        self.question = bounded(question.as_ref(), MAX_TEXT);
        self
    }
    /// What one model answered, shown when the row is open.
    #[must_use]
    pub fn with_output(mut self, model: usize, output: impl AsRef<str>) -> Self {
        if model < MAX_MODELS {
            if self.outputs.len() <= model {
                self.outputs.resize(model + 1, String::new());
            }
            self.outputs[model] = bounded(output.as_ref(), MAX_TEXT);
        }
        self
    }
    fn score(&self, model: usize) -> Option<EvalScore> {
        self.scores.get(model).copied()
    }
    fn running(&self) -> usize {
        self.scores.iter().filter(|s| s.value.is_none()).count()
    }
    fn worse(&self) -> bool {
        self.scores.iter().any(|s| s.change() == ScoreChange::Worse)
    }
}

/// Something an [`EvalBoard`] asks the application to do.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EvalEvent {
    /// A case was opened; a good moment to load its question and answers.
    Opened(String),
    /// Show everything about one model's run of a case.
    OpenRun {
        /// Id of the case.
        case: String,
        /// Index of the model.
        model: usize,
    },
}

/// Test cases by models. Every score is drawn with the range it is likely in and a tick where the
/// earlier version stood, and only a difference larger than that range is called a regression.
///
/// Rows open to the question and the answers. The board can show regressions alone and sort by a
/// model. Where there is no room for columns the models stack below each case.
///
/// ```
/// use rusty_gui::prelude::*;
/// let mut board = EvalBoard::new(["Atlas 4", "Swift 3"]).with_cases(vec![
///     EvalCase::new("refund", "Refund after 30 days").with_scores([
///         EvalScore::new(0.92).with_interval(0.86, 0.96).with_baseline(0.90),
///         EvalScore::new(0.61).with_interval(0.50, 0.70).with_baseline(0.84),
///     ]),
/// ]);
/// assert_eq!(board.regressions(), 1);
/// board.set_score("refund", 1, EvalScore::new(0.88));
/// ```
#[derive(Debug)]
pub struct EvalBoard {
    shell: Shell,
    title: String,
    models: Vec<String>,
    cases: Vec<EvalCase>,
    // Names survive score updates. Only a font change or new cases change their widths.
    widest: Mutex<Option<(u64, f32, f32)>>,
    by_id: OnceLock<HashMap<String, usize>>,
    order: OnceLock<Vec<usize>>,
    means: [OnceLock<Option<EvalScore>>; MAX_MODELS],
    regressions: usize,
    running: usize,
    only_worse: bool,
    /// The model sorted by, and whether the highest score comes first.
    sort: Option<(usize, bool)>,
    open: Option<String>,
    shown: usize,
    events: VecDeque<EvalEvent>,
}

impl EvalBoard {
    /// A board for up to eight models.
    #[must_use]
    pub fn new<S: AsRef<str>>(models: impl IntoIterator<Item = S>) -> Self {
        Self {
            shell: Shell::new(),
            title: "Evaluation".into(),
            models: models
                .into_iter()
                .take(MAX_MODELS)
                .zip(1..)
                .map(|(m, n)| named(m.as_ref(), &format!("Model {n}")))
                .collect(),
            cases: Vec::new(),
            widest: Mutex::default(),
            by_id: OnceLock::new(),
            order: OnceLock::new(),
            means: Default::default(),
            regressions: 0,
            running: 0,
            only_worse: false,
            sort: None,
            open: None,
            shown: PAGE,
            events: VecDeque::new(),
        }
    }
    /// Replaces the heading.
    #[must_use]
    pub fn with_title(mut self, title: impl AsRef<str>) -> Self {
        self.title = one_line(title.as_ref());
        self
    }
    /// Sets the cases. An id counts once: the later of two cases takes the place of the earlier.
    #[must_use]
    pub fn with_cases(mut self, cases: Vec<EvalCase>) -> Self {
        self.cases = distinct(cases, |c| &c.id);
        self.widest = Mutex::default();
        self.by_id.take();
        self.order.take();
        self.means = Default::default();
        self.regressions = self.cases.iter().filter(|c| c.worse()).count();
        self.running = self.cases.iter().map(EvalCase::running).sum();
        self
    }
    /// Opens a case.
    #[must_use]
    pub fn with_open(mut self, id: &str) -> Self {
        self.open = Some(id.to_owned());
        self
    }
    /// Shows only the cases where a model got worse.
    #[must_use]
    pub fn with_only_regressions(mut self, only: bool) -> Self {
        self.order.take();
        self.only_worse = only;
        self
    }
    /// Sets one score as it comes in.
    pub fn set_score(&mut self, case: &str, model: usize, score: EvalScore) {
        if model >= self.models.len() {
            return;
        }
        let index = self.by_id.get_or_init(|| {
            self.cases
                .iter()
                .enumerate()
                .map(|(i, c)| (c.id.clone(), i))
                .collect()
        });
        if let Some(&i) = index.get(case) {
            let c = &mut self.cases[i];
            if c.score(model) == Some(score) {
                return;
            }
            let worse = c.worse();
            self.running -= c.running();
            if c.scores.len() <= model {
                c.scores.resize(model + 1, EvalScore::running());
            }
            c.scores[model] = score;
            self.running += c.running();
            self.means[model].take();
            let now = c.worse();
            self.regressions = self.regressions - usize::from(worse) + usize::from(now);
            if (self.only_worse && now != worse) || self.sort.is_some_and(|(k, _)| k == model) {
                self.order.take();
            }
        }
    }
    /// Number of cases where a model got worse.
    #[must_use]
    pub fn regressions(&self) -> usize {
        self.regressions
    }
    /// Ids of the cases shown, in the order they appear.
    #[must_use]
    pub fn visible_ids(&self) -> Vec<&str> {
        self.visible()
            .iter()
            .map(|&i| self.cases[i].id.as_str())
            .collect()
    }
    /// The next thing the person asked for.
    pub fn take_event(&mut self) -> Option<EvalEvent> {
        self.events.pop_front()
    }

    fn visible(&self) -> &[usize] {
        self.order.get_or_init(|| self.ordered_cases())
    }
    fn ordered_cases(&self) -> Vec<usize> {
        let mut out: Vec<usize> = (0..self.cases.len())
            .filter(|&i| !self.only_worse || self.cases[i].worse())
            .collect();
        if let Some((model, high_first)) = self.sort {
            let value = |i: usize| self.cases[i].score(model).and_then(|s| s.value);
            out.sort_by(|&a, &b| match (value(a), value(b)) {
                (Some(a), Some(b)) if high_first => b.total_cmp(&a),
                (Some(a), Some(b)) => a.total_cmp(&b),
                // A case without a score stays at the end either way.
                (a, b) => b.is_some().cmp(&a.is_some()),
            });
        }
        out
    }
    /// `Atlas Large 90%`
    fn with_mean(&self, k: usize, name: &str) -> String {
        match self.mean(k).and_then(|m| m.value) {
            Some(mean) => format!("{name} {}", percent(mean)),
            None => name.to_owned(),
        }
    }
    /// Mean of a model over every case that has a score.
    fn mean(&self, model: usize) -> Option<EvalScore> {
        *self.means[model].get_or_init(|| self.compute_mean(model))
    }
    fn compute_mean(&self, model: usize) -> Option<EvalScore> {
        let all: Vec<f32> = self
            .cases
            .iter()
            .filter_map(|c| c.score(model).and_then(|s| s.value))
            .collect();
        if all.is_empty() {
            return None;
        }
        let n = all.len() as f32;
        let mean = all.iter().sum::<f32>() / n;
        let mut out = EvalScore::new(mean);
        if all.len() > 2 {
            let var = all.iter().map(|v| (v - mean).powi(2)).sum::<f32>() / (n - 1.);
            let half = 1.96 * (var / n).sqrt();
            out = out.with_interval(mean - half, mean + half);
        }
        Some(out)
    }
    /// The model with the clearly highest score of a case.
    fn best(&self, case: &EvalCase) -> Option<usize> {
        let mut all: Vec<(usize, f32)> = (0..self.models.len())
            .filter_map(|m| case.score(m).and_then(|s| s.value).map(|v| (m, v)))
            .collect();
        all.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(Ordering::Equal));
        match all[..] {
            [(m, a), (_, b), ..] if a > b => Some(m),
            _ => None,
        }
    }

    /// A score as number, change and range inside `r`.
    fn cell(
        &self,
        d: &mut Doc,
        r: Rect,
        score: Option<EvalScore>,
        best: bool,
        m: &Metrics,
        t: &Theme,
    ) {
        let (s, p) = (t.spacing, &t.palette);
        let line = font::line_height(m.copy);
        let plot_h = s.s2;
        let top = r.center().y - (line + s.s0_5 + plot_h) * 0.5;
        let text = Rect::new(r.x, top, r.width, line);
        let Some(score) = score else {
            d.text(text, "–", m.copy, p.muted);
            return;
        };
        let Some(v) = score.value else {
            d.text(text, "Running", m.label, p.muted);
            let track = Rect::new(r.x, top + line + s.s0_5, r.width, plot_h);
            d.draw(move |c, ctx| paint_range(c, track, None, ctx.theme));
            return;
        };
        let number = percent(v);
        let nw = width_of(&number, m.copy, FontWeight::SemiBold);
        if best {
            d.strong(text, &number, m.copy, p.text);
        } else {
            d.text(text, &number, m.copy, p.text);
        }
        let by = score.points();
        let (icon, ink) = match score.change() {
            ScoreChange::Worse => (Some(IconName::ArrowDown), p.danger),
            ScoreChange::Better => (Some(IconName::ArrowUp), p.success),
            ScoreChange::Same => (None, p.muted),
        };
        if let Some(icon) = icon {
            let side = s.s3;
            let x = r.x + nw + s.s1_5;
            let at = Rect::new(x, text.center().y - side * 0.5, side, side);
            d.icon(at, icon, ink);
            let tx = at.right() + s.s0_5;
            let label = by.unsigned_abs().to_string();
            d.text(
                Rect::new(tx, top, (r.right() - tx).max(0.), line),
                &label,
                m.label,
                ink,
            );
        }
        let track = Rect::new(r.x, top + line + s.s0_5, r.width, plot_h);
        d.draw(move |c, ctx| paint_range(c, track, Some(score), ctx.theme));
    }

    fn row_text(&self, case: &EvalCase) -> String {
        self.models
            .iter()
            .enumerate()
            .filter_map(|(m, name)| case.score(m).map(|s| s.spoken(name)))
            .collect::<Vec<_>>()
            .join("; ")
    }

    /// The question and every answer of an open case. Returns the height used.
    #[allow(clippy::too_many_arguments)]
    fn detail(
        &self,
        d: &mut Doc,
        case: &EvalCase,
        x: f32,
        y: f32,
        w: f32,
        m: &Metrics,
        ctx: &UiContext<'_>,
    ) -> f32 {
        let t = ctx.theme;
        let (s, p) = (t.spacing, &t.palette);
        let from = d.cmds.len();
        let (ix, iw) = (x + m.pad, (w - m.pad * 2.).max(1.));
        let mut yy = y + m.pad;
        let label_h = font::line_height(m.label);
        if !case.question.is_empty() {
            d.text(Rect::new(ix, yy, iw, label_h), "Asked", m.label, p.muted);
            yy += label_h + s.s0_5;
            let h = d.para(ix, yy, iw, &case.question, m.copy, p.text);
            let r = Rect::new(ix, yy, iw, h);
            d.stop(Stop::new(DETAIL, r, &case.question).passive(AccessRole::StaticText));
            yy += h + s.s3;
        }
        let mut any = false;
        for (k, name) in self.models.iter().enumerate() {
            let output = case.outputs.get(k).map_or("", String::as_str);
            let score = case.score(k).and_then(|s| s.value);
            if score.is_none() && output.is_empty() {
                continue;
            }
            any = true;
            let button = "Open run";
            let bw = super::button_width(button, m, ctx);
            let head = Rect::new(ix, yy, (iw - bw - s.s2).max(1.), m.row);
            let title = match score {
                Some(v) => format!("{name}, {}", percent(v)),
                None => format!("{name}, no score yet"),
            };
            d.strong(head, &title, m.copy, p.text);
            d.stop(
                Stop::new(
                    RUN + k as u64,
                    Rect::new(ix + iw - bw, yy, bw, m.row),
                    format!("Open the run of {name}"),
                )
                .labelled(button)
                .chrome(Chrome::Button(ButtonVariant::Ghost)),
            );
            yy += m.row;
            let (text, ink) = if output.is_empty() {
                ("The answer was not kept.", p.muted)
            } else {
                (output, p.text)
            };
            let h = d.para(ix, yy, iw, text, m.copy, ink);
            d.stop(
                Stop::new(
                    OUTPUT + k as u64,
                    Rect::new(ix, yy, iw, h),
                    format!("{name}: {text}"),
                )
                .passive(AccessRole::StaticText),
            );
            yy += h + s.s3.max(super::target_gap(ctx));
        }
        if !any && case.question.is_empty() {
            let line = Rect::new(ix, yy, iw, font::line_height(m.copy));
            d.text(
                line,
                "Nothing was recorded for this case yet.",
                m.copy,
                p.muted,
            );
            yy += line.height + s.s3;
        }
        yy += m.pad - s.s3;
        let r = Rect::new(x, y, w, yy - y);
        d.cmds.insert(
            from,
            super::super::common::Cmd::Rect {
                r,
                radius: t.radii.md,
                fill: Some(p.surface_sunken),
                stroke: None,
            },
        );
        r.height
    }
}

/// The likely range as a band, the score as a dot and the baseline as a tick.
fn paint_range(c: &mut Canvas<'_>, r: Rect, score: Option<EvalScore>, t: &Theme) {
    let p = &t.palette;
    let dot = r.height * 0.5;
    let x = |v: f32| r.x + dot + v * (r.width - dot * 2.).max(0.);
    let mid = r.center().y;
    let line = |from: f32, to: f32, h: f32| Rect::new(from, mid - h * 0.5, (to - from).max(0.), h);
    let thin = t.border_width();
    c.fill_rect(line(r.x, r.right(), thin), p.border);
    let Some((score, v)) = score.and_then(|s| s.value.map(|v| (s, v))) else {
        return;
    };
    let worse = score.change() == ScoreChange::Worse;
    let ink = if worse { p.danger } else { p.text };
    if let Some((low, high)) = score.interval {
        let band = line(x(low), x(high), t.spacing.s1);
        c.fill_rounded_rect(
            band,
            CornerRadii::all(band.height * 0.5),
            ink.with_alpha(0.32),
        );
    }
    if let Some(b) = score.baseline {
        let tick = Rect::new(x(b) - thin * 0.75, r.y - 1., thin * 1.5, r.height + 2.);
        c.fill_rect(tick, p.muted);
    }
    let at = Point::new(x(v), mid);
    // A halo of the surface separates the dot from the band and the tick.
    c.fill_circle(at, dot + thin, p.surface);
    if worse {
        c.fill_circle(at, dot, ink);
        c.fill_circle(at, dot - thin * 1.5, p.surface);
    } else {
        c.fill_circle(at, dot, ink);
    }
}

impl Model for EvalBoard {
    fn shell(&self) -> &Shell {
        &self.shell
    }
    fn shell_mut(&mut self) -> &mut Shell {
        &mut self.shell
    }
    fn node_name(&self) -> &'static str {
        "EvalBoard"
    }
    fn semantics(&self) -> Semantics {
        Semantics::new(AccessRole::Group)
            .named(&self.title)
            .described(self.summary())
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
        let n = self.models.len();
        let gap = super::target_gap(ctx);

        // Heading, summary and the filter.
        let worse = self.regressions();
        let filter = "Only regressions";
        let filtering = worse > 0 || self.only_worse;
        let fw = super::button_width(filter, &m, ctx);
        let line = font::line_height(m.copy);
        let label_h = font::line_height(m.label);
        let summary = self.summary();
        let needs = width_of(&self.title, m.copy, FontWeight::SemiBold).max(width_of(
            &summary,
            m.label,
            FontWeight::Medium,
        ));
        // Next to the heading, or below it where that would cut the heading off.
        let beside = needs + fw + s.s2 <= iw || iw >= s.s8 * 14.;
        let head_h = if filtering && beside {
            (line + label_h).max(m.row)
        } else {
            line + label_h
        };
        let room = if filtering && beside {
            iw - fw - s.s2
        } else {
            iw
        }
        .max(1.);
        d.strong(Rect::new(x, y, room, line), &self.title, m.copy, p.text);
        status_line(
            &mut d,
            STATUS,
            Rect::new(x, y + line, room, label_h),
            &summary,
            p.muted,
            &m,
        );
        if filtering {
            let r = if beside {
                Rect::new(x + iw - fw, y + (head_h - m.row) * 0.5, fw, m.row)
            } else {
                y += m.row + s.s2;
                Rect::new(x, y - m.row + head_h, fw, m.row)
            };
            d.stop(
                Stop::new(FILTER, r, filter)
                    .chrome(Chrome::Choice(self.only_worse))
                    .semantics(Semantics::new(AccessRole::Button).pressed(self.only_worse)),
            );
        }
        y += head_h + s.s3;

        // Columns while each has room for a readable range, otherwise models stack.
        let col_min = s.s8 * 3.;
        let col_gap = s.s4;
        // The names take what they need from what the ranges can spare.
        let least = (iw * 0.34).clamp(s.s8 * 4., s.s8 * 9.);
        let spare = iw - s.s2 - n as f32 * (s.s8 * 4. + col_gap);
        let fonts = font::tracking_key();
        let mut widest = self.widest.lock().unwrap_or_else(|e| e.into_inner());
        let longest = match *widest {
            Some((generation, size, width)) if (generation, size) == (fonts, m.copy) => width,
            _ => {
                let width = self
                    .cases
                    .iter()
                    .map(|c| width_of(&c.name, m.copy, FontWeight::Medium))
                    .fold(0., f32::max);
                *widest = Some((fonts, m.copy, width));
                width
            }
        };
        drop(widest);
        let name_w = (longest + m.icon + s.s2 * 3.).min(spare).max(least);
        let columns_w = iw - name_w - s.s2;
        let col_w = if n > 0 {
            columns_w / n as f32 - col_gap
        } else {
            0.
        };
        let wide = n > 0 && col_w >= col_min;
        let col = |k: usize| x + name_w + k as f32 * (col_w + col_gap) + col_gap * 0.5;
        if n > 0 && !self.cases.is_empty() {
            let sorted = |k: usize| match self.sort {
                Some((at, true)) if at == k => (AccessSort::Descending, Some(IconName::ArrowDown)),
                Some((at, false)) if at == k => (AccessSort::Ascending, Some(IconName::ArrowUp)),
                _ => (AccessSort::None, None),
            };
            let rects = if wide {
                (0..n)
                    .map(|k| Rect::new(col(k) - s.s2, y, col_w + col_gap - s.s1.max(gap), m.row))
                    .collect()
            } else {
                let widths = self.models.iter().enumerate().map(|(k, name)| {
                    // The mean has no row of its own here.
                    let text = self.with_mean(k, name);
                    super::button_width(&text, &m, ctx) + m.icon
                });
                let (rects, _) = super::super::kit::flow(Point::new(x, y), iw, m.row, gap, widths);
                rects
            };
            let bottom = rects.last().map_or(y, Rect::bottom);
            for (k, (r, name)) in rects.into_iter().zip(&self.models).enumerate() {
                let (sort, icon) = sorted(k);
                d.stop(
                    Stop::new(COLUMN + k as u64, r, name)
                        .chrome(if wide {
                            Chrome::Row
                        } else {
                            Chrome::Choice(icon.is_some())
                        })
                        .labelled("")
                        .semantics(
                            Semantics::new(AccessRole::ColumnHeader)
                                .sorted(sort)
                                .with_actions(&[
                                    crate::AccessActionKind::Press,
                                    crate::AccessActionKind::Focus,
                                ]),
                        ),
                );
                let iw = if icon.is_some() { m.icon + s.s1 } else { 0. };
                let text = Rect::new(
                    r.x + s.s2,
                    r.y,
                    (r.width - s.s2 * 2. - iw).max(1.),
                    r.height,
                );
                let name = &if wide {
                    name.clone()
                } else {
                    self.with_mean(k, name)
                };
                d.strong(text, name, m.label, p.text);
                if let Some(icon) = icon {
                    let nw = width_of(name, m.label, FontWeight::SemiBold).min(text.width);
                    let at = Rect::new(text.x + nw + s.s1, r.center().y - s.s1_5, s.s3, s.s3);
                    d.icon(at, icon, p.text);
                }
            }
            y = bottom + s.s1;
            if wide {
                // The mean of every model, on the same scale as the rows.
                let row = Rect::new(x, y, iw, line + s.s0_5 + s.s2 + s.s2);
                d.text(
                    Rect::new(x + s.s2, y, name_w - s.s2, row.height),
                    "Mean",
                    m.copy,
                    p.muted,
                );
                let mut spoken = Vec::new();
                for (k, name) in self.models.iter().enumerate() {
                    let mean = self.mean(k);
                    if let Some(mean) = mean {
                        spoken.push(mean.spoken(name));
                    }
                    let cell = Rect::new(col(k), y, col_w, row.height);
                    self.cell(&mut d, cell, mean, false, &m, t);
                }
                d.stop(
                    Stop::new(MEAN, row, format!("Mean: {}", spoken.join("; ")))
                        .passive(AccessRole::StaticText),
                );
                y = row.bottom() + s.s1;
            }
            d.line(Point::new(x, y), Point::new(x + iw, y), p.border);
            y += s.s1 + gap * 0.5;
        }

        let visible = self.visible();
        if visible.is_empty() {
            let text = if self.cases.is_empty() {
                "No cases yet."
            } else {
                "No regressions. Every model holds its baseline."
            };
            let r = Rect::new(x, y, iw, m.row);
            d.text(r, text, m.copy, p.muted);
            d.stop(Stop::new(EMPTY, r, text).passive(AccessRole::StaticText));
            y += m.row + gap;
        }
        let mut group = "";
        for (n_row, &i) in visible.iter().take(self.shown).enumerate() {
            let case = &self.cases[i];
            if self.sort.is_none() && case.group != group {
                group = &case.group;
                if !group.is_empty() {
                    let r = Rect::new(x + s.s2, y + s.s1, iw - s.s2, label_h);
                    d.text(r, group, m.label, p.muted);
                    let key = GROUP + n_row as u64;
                    d.stop(Stop::new(key, r, group).passive(AccessRole::Heading(4)));
                    y = r.bottom() + s.s1;
                }
            }
            let open = self.open.as_deref() == Some(&case.id);
            let best = self.best(case);
            let cell_h = line + s.s0_5 + s.s2;
            let h = if wide {
                (cell_h + s.s2 * 2.).max(m.row)
            } else {
                m.row + case.scores.len().min(n) as f32 * (cell_h + s.s2) + s.s1
            };
            let row = Rect::new(x, y, iw, h);
            d.stop(
                Stop::new(ROW + i as u64, row, &case.name)
                    .chrome(Chrome::Row)
                    .described(self.row_text(case))
                    .expanded(open)
                    .arrow(),
            );
            let title_h = if wide { h } else { m.row };
            let mark = Rect::new(x + s.s2, y + (title_h - m.icon) * 0.5, m.icon, m.icon);
            let chevron = if open {
                IconName::ChevronDown
            } else {
                IconName::ChevronRight
            };
            d.icon(mark, chevron, p.muted);
            let tx = mark.right() + s.s1_5;
            let end = if wide { x + name_w } else { x + iw - s.s2 };
            d.text(
                Rect::new(tx, y, (end - tx).max(1.), title_h),
                &case.name,
                m.copy,
                p.text,
            );
            for k in 0..n {
                if wide {
                    let cell = Rect::new(col(k), y, col_w, h);
                    self.cell(&mut d, cell, case.score(k), best == Some(k), &m, t);
                } else if let Some(score) = case.score(k) {
                    let cy = y + m.row + k as f32 * (cell_h + s.s2);
                    let half = (x + iw - s.s2 - tx) * 0.4;
                    let label = Rect::new(tx, cy, (half - s.s2).max(1.), line);
                    d.text(label, &self.models[k], m.label, p.muted);
                    let cell =
                        Rect::new(tx + half, cy, (x + iw - s.s2 - tx - half).max(1.), cell_h);
                    self.cell(&mut d, cell, Some(score), best == Some(k), &m, t);
                }
            }
            y += h;
            if open {
                y += s.s1.max(gap * 0.5);
                y += self.detail(&mut d, case, x, y, iw, &m, ctx);
                y += s.s1;
            }
            y += gap;
        }
        let hidden = visible.len().saturating_sub(self.shown);
        if hidden > 0 {
            let name = format!("Show {} more", hidden.min(PAGE));
            let (rects, used) = button_row(x, y, iw, &[&name], &m, ctx);
            if let Some(r) = rects.first() {
                let look = Chrome::Button(ButtonVariant::Ghost);
                d.stop(Stop::new(MORE, *r, &name).chrome(look).arrow());
            }
            y += used + gap;
        }
        y += m.pad - gap;
        d.height = y - o.y;
        d.card_behind(Rect::new(o.x, o.y, w, d.height), t);
        d
    }
    fn activate(&mut self, key: u64, _ctx: &UiContext<'_>) -> EventResponse {
        match key {
            FILTER => {
                self.order.take();
                self.only_worse = !self.only_worse;
                self.shown = PAGE;
            }
            MORE => self.shown += PAGE,
            COLUMN..RUN => {
                let k = (key - COLUMN) as usize;
                self.order.take();
                self.sort = match self.sort {
                    Some((at, false)) if at == k => Some((k, true)),
                    Some((at, true)) if at == k => None,
                    _ => Some((k, false)),
                };
            }
            RUN..MEAN => {
                if let Some(case) = self.open.clone() {
                    let model = (key - RUN) as usize;
                    self.events.push_back(EvalEvent::OpenRun { case, model });
                }
            }
            ROW..GROUP => {
                if let Some(case) = self.cases.get((key - ROW) as usize) {
                    if self.open.as_deref() == Some(&case.id) {
                        self.open = None;
                    } else {
                        self.open = Some(case.id.clone());
                        self.events.push_back(EvalEvent::Opened(case.id.clone()));
                    }
                }
            }
            _ => {}
        }
        EventResponse::HANDLED_REPAINT
    }
}
model_widget!(EvalBoard);

impl EvalBoard {
    fn summary(&self) -> String {
        let cases = count(self.cases.len(), "case", "cases");
        let left = self.running;
        let mut out = match self.regressions() {
            0 => format!("{cases}, no regressions"),
            n => format!("{cases}, {}", count(n, "regression", "regressions")),
        };
        if left > 0 {
            out.push_str(&format!(", {left} still running"));
        }
        out
    }
}
